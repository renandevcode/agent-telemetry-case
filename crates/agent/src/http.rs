// `POST /tasks`: recebe o usuário e a pergunta, valida a entrada e executa a tarefa de forma
// síncrona. Erros usam o envelope {"error":{"code","message"}} com IDs de correlação.
//
// A identidade vem do corpo da tarefa (fixada pelo sistema que chama), nunca de argumento
// do modelo. A resposta ao cliente não entra na telemetria.

use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use opentelemetry::trace::TraceContextExt;
use serde::Deserialize;
use serde_json::json;
use tracing::Instrument;
use tracing_opentelemetry::OpenTelemetrySpanExt;
use uuid::Uuid;

use crate::agente::{self, Estado, Execucao, Status};
use crate::metricas;
use crate::openrouter;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pedido {
    pub user_id: String,
    pub question: String,
}

pub fn rotas(estado: Estado) -> Router {
    Router::new()
        .route("/", get(|| async { Html(include_str!("interface.html")) }))
        .route("/ready", get(prontidao))
        .route("/tasks", post(criar_tarefa))
        .with_state(estado)
}

async fn prontidao(State(estado): State<Estado>) -> Response {
    // Não chama o modelo pago. A chave já foi validada na inicialização; a busca
    // verifica banco, OpenFGA e o modelo de autorização efetivamente configurado.
    let pronto = tokio::time::timeout(std::time::Duration::from_secs(4), async {
        if let Some(registro) = &estado.registro
            && !registro.pronto().await
        {
            return false;
        }
        match estado
            .http
            .get(format!("{}/ready", estado.config.search_url))
            .timeout(std::time::Duration::from_secs(3))
            .send()
            .await
        {
            Ok(resposta) => resposta.status().is_success(),
            Err(_) => false,
        }
    })
    .await
    .unwrap_or(false);
    common::resposta_prontidao(pronto)
}

async fn criar_tarefa(
    State(estado): State<Estado>,
    cabecalhos: axum::http::HeaderMap,
    corpo: Result<Json<Pedido>, JsonRejection>,
) -> Response {
    let task_id = Uuid::new_v4();
    // Só UUID é aceito: nenhum valor livre do cliente entra na telemetria.
    let request_id = cabecalhos
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| Uuid::parse_str(v).ok())
        .unwrap_or_else(Uuid::new_v4);
    // Os campos vazios são preenchidos por `agente::executar` ao fim da tarefa.
    let span = tracing::info_span!(
        "agent.task",
        "ops.category" = "task",
        "task.id" = %task_id,
        "request.id" = %request_id,
        "task.status" = tracing::field::Empty,
        "task.llm_calls" = tracing::field::Empty,
        "task.search_calls" = tracing::field::Empty,
        "task.retries" = tracing::field::Empty,
        "otel.status_code" = tracing::field::Empty
    );
    // Lido antes de entrar no span instrumentado: o contexto OpenTelemetry já existe aqui.
    let trace_id = trace_id_do(&span);
    let atender = async move {
        let Ok(Json(pedido)) = corpo else {
            return envelope(
                StatusCode::BAD_REQUEST,
                task_id,
                &trace_id,
                "pedido_invalido",
                "corpo inválido: envie user_id e question",
            );
        };
        let Ok(usuario) = Uuid::parse_str(&pedido.user_id) else {
            return envelope(
                StatusCode::BAD_REQUEST,
                task_id,
                &trace_id,
                "usuario_invalido",
                "user_id deve ser um UUID",
            );
        };
        let pergunta = pedido.question.trim();
        if pergunta.is_empty() || pergunta.chars().count() > estado.config.max_pergunta_chars {
            return envelope(
                StatusCode::BAD_REQUEST,
                task_id,
                &trace_id,
                "pergunta_invalida",
                "question deve ter entre 1 e o limite de caracteres configurado",
            );
        }
        let mut ciclo = None;
        if let Some(registro) = &estado.registro {
            let span = tracing::info_span!(
                "registro.aceitar",
                "ops.category" = "task",
                "otel.status_code" = tracing::field::Empty
            );
            if registro
                .aceitar(task_id, request_id, &trace_id, estado.config.timeout_total)
                .instrument(span.clone())
                .await
                .is_err()
            {
                span.record("otel.status_code", "ERROR");
                return erro_registro(task_id, &trace_id, None);
            }
            ciclo = Some(metricas::TarefaAceita::nova());
        }
        let execucao = agente::executar(&estado, usuario, pergunta).await;
        if let Some(registro) = &estado.registro {
            let span = tracing::info_span!(
                "registro.concluir",
                "ops.category" = "task",
                "otel.status_code" = tracing::field::Empty
            );
            match registro
                .concluir(
                    task_id,
                    execucao.status.codigo(),
                    execucao.contagem.totais.para_json(),
                )
                .instrument(span.clone())
                .await
            {
                Ok(segundos) => {
                    if let Some(ciclo) = &mut ciclo {
                        ciclo.concluir(execucao.status.codigo(), segundos);
                    }
                }
                Err(_) => {
                    span.record("otel.status_code", "ERROR");
                    return erro_registro(task_id, &trace_id, Some(&execucao));
                }
            }
        }
        resposta_da_execucao(task_id, &trace_id, execucao)
    };
    let mut resposta = atender.instrument(span).await;
    if let Ok(valor) = request_id.to_string().parse() {
        resposta.headers_mut().insert("x-request-id", valor);
    }
    resposta
}

fn erro_registro(task_id: Uuid, trace_id: &str, execucao: Option<&Execucao>) -> Response {
    tracing::Span::current().record("task.status", "falha_dependencia");
    tracing::Span::current().record("otel.status_code", "ERROR");
    tracing::warn!(
        erro.categoria = "registro_tarefa",
        "registro de tarefa indisponível"
    );
    let uso = execucao.map_or_else(
        || openrouter::Totais::zerado().para_json(),
        |e| e.contagem.totais.para_json(),
    );
    (StatusCode::SERVICE_UNAVAILABLE, Json(json!({
        "task_id": task_id, "trace_id": trace_id, "status": "falha_dependencia",
        "resultado_servidor_confirmado": false,
        "error": {"code": "registro_indisponivel", "message": "aceitação ou conclusão não confirmada no registro"},
        "uso": uso,
    }))).into_response()
}

// Código HTTP de cada resultado. Sucesso é 200; falhas expõem o motivo sem conteúdo.
fn codigo_http(status: Status) -> StatusCode {
    match status {
        Status::Ok => StatusCode::OK,
        Status::LimiteChamadasModelo | Status::ArgumentoInvalido => {
            StatusCode::UNPROCESSABLE_ENTITY
        }
        Status::FalhaDependencia => StatusCode::SERVICE_UNAVAILABLE,
        Status::TimeoutTotal => StatusCode::GATEWAY_TIMEOUT,
        Status::UsuarioInvalido => StatusCode::FORBIDDEN,
    }
}

fn resposta_da_execucao(task_id: Uuid, trace_id: &str, execucao: Execucao) -> Response {
    let status = execucao.status;
    let contagem = &execucao.contagem;
    let mut corpo = json!({
        "task_id": task_id,
        "trace_id": trace_id,
        "status": status.codigo(),
        "metricas": {
            "chamadas_modelo": contagem.chamadas_modelo,
            "buscas": contagem.buscas,
            "argumentos_invalidos": contagem.argumentos_invalidos,
            "retentativas": contagem.retentativas,
        },
        "uso": contagem.totais.para_json(),
    });
    match execucao.resposta {
        Some(texto) if status == Status::Ok => corpo["resposta"] = json!(texto),
        _ => {
            let mut erro = json!({"code": status.codigo(), "message": status.mensagem()});
            if let Some(motivo) = &execucao.motivo {
                erro["detail"] = json!(motivo);
            }
            corpo["error"] = erro;
        }
    }
    (codigo_http(status), axum::Json(corpo)).into_response()
}

fn envelope(
    codigo: StatusCode,
    task_id: Uuid,
    trace_id: &str,
    code: &str,
    message: &str,
) -> Response {
    let corpo = json!({
        "task_id": task_id,
        "trace_id": trace_id,
        "status": code,
        "error": {"code": code, "message": message},
        "uso": openrouter::Totais::zerado().para_json(),
    });
    (codigo, axum::Json(corpo)).into_response()
}

// ID de trace do span, ou "indisponível" se o OpenTelemetry não estiver ativo.
fn trace_id_do(span: &tracing::Span) -> String {
    let contexto = span.context();
    let referencia = contexto.span().span_context().clone();
    if referencia.is_valid() {
        referencia.trace_id().to_string()
    } else {
        "indisponível".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::config_de_teste;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    #[tokio::test]
    async fn registro_indisponivel_impede_ready_e_nao_chama_modelo() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static CHAMADAS: AtomicUsize = AtomicUsize::new(0);
        CHAMADAS.store(0, Ordering::Relaxed);
        let modelo = crate::testes::sobe(Router::new().route(
            "/api/v1/chat/completions",
            axum::routing::post(|| async {
                CHAMADAS.fetch_add(1, Ordering::Relaxed);
                StatusCode::INTERNAL_SERVER_ERROR
            }),
        ))
        .await;
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://teste@127.0.0.1:9/teste")
            .expect("pool local");
        pool.close().await;
        let mut estado = estado();
        estado.config.openrouter_url = format!("{modelo}/api/v1");
        estado.registro = Some(crate::registro::Registro::de_pool_para_teste(pool));
        let app = common::router().merge(rotas(estado));
        let ready = app
            .clone()
            .oneshot(Request::get("/ready").body(Body::empty()).expect("pedido"))
            .await
            .expect("ready");
        assert_eq!(ready.status(), StatusCode::SERVICE_UNAVAILABLE);
        let health = app
            .clone()
            .oneshot(Request::get("/health").body(Body::empty()).expect("pedido"))
            .await
            .expect("health");
        assert_eq!(health.status(), StatusCode::OK);
        let resposta = app.oneshot(Request::post("/tasks").header("content-type","application/json")
            .body(Body::from(json!({"user_id":crate::testes::usuario(),"question":"MARCA-PERGUNTA-REGISTRO"}).to_string())).expect("pedido")).await.expect("resposta");
        assert_eq!(resposta.status(), StatusCode::SERVICE_UNAVAILABLE);
        let corpo = axum::body::to_bytes(resposta.into_body(), 1 << 20)
            .await
            .expect("corpo");
        let corpo: serde_json::Value = serde_json::from_slice(&corpo).expect("json");
        assert_eq!(corpo["error"]["code"], "registro_indisponivel");
        assert_eq!(corpo["resultado_servidor_confirmado"], false);
        assert_eq!(corpo["uso"]["custo"].as_f64(), Some(0.0));
        assert!(!corpo.to_string().contains("MARCA-"));
        assert_eq!(CHAMADAS.load(Ordering::Relaxed), 0);
    }

    #[tokio::test]
    async fn ready_reflete_a_busca_e_nao_chama_modelo() {
        for dependencia in [StatusCode::OK, StatusCode::SERVICE_UNAVAILABLE] {
            let busca = crate::testes::sobe(
                Router::new().route("/ready", get(move || async move { dependencia })),
            )
            .await;
            let mut estado = estado();
            estado.config.search_url = busca;
            let resposta = common::router()
                .merge(rotas(estado))
                .oneshot(Request::get("/ready").body(Body::empty()).expect("pedido"))
                .await
                .expect("resposta");
            assert_eq!(resposta.status(), dependencia);
        }
        let resposta = rotas(estado())
            .oneshot(Request::get("/ready").body(Body::empty()).expect("pedido"))
            .await
            .expect("resposta");
        assert_eq!(resposta.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn request_id_so_aceita_uuid_e_volta_no_cabecalho() {
        for valor in [
            "4bf92f35-77b3-4da6-a3ce-929d0e0e4736",
            "texto-livre-invalido",
        ] {
            let resposta = rotas(estado())
                .oneshot(
                    Request::post("/tasks")
                        .header("content-type", "application/json")
                        .header("x-request-id", valor)
                        .body(Body::from("{}"))
                        .expect("pedido"),
                )
                .await
                .expect("resposta");
            let devolvido = resposta.headers()["x-request-id"]
                .to_str()
                .expect("cabeçalho");
            assert!(Uuid::parse_str(devolvido).is_ok());
            if Uuid::parse_str(valor).is_ok() {
                assert_eq!(devolvido, valor);
            } else {
                assert_ne!(devolvido, valor);
            }
        }
    }

    // Estado sem rede: estes testes só exercitam a validação, que roda antes de qualquer
    // chamada ao modelo ou à busca.
    fn estado() -> Estado {
        Estado {
            registro: None,
            http: reqwest::Client::new(),
            config: config_de_teste("http://127.0.0.1:9", "http://127.0.0.1:9"),
        }
    }

    async fn post(corpo: &str) -> (StatusCode, serde_json::Value) {
        let pedido = Request::builder()
            .method("POST")
            .uri("/tasks")
            .header("content-type", "application/json")
            .body(Body::from(corpo.to_string()))
            .expect("pedido montado");
        let resposta = rotas(estado()).oneshot(pedido).await.expect("roteador");
        let codigo = resposta.status();
        let bytes = axum::body::to_bytes(resposta.into_body(), 1 << 20)
            .await
            .expect("corpo");
        (codigo, serde_json::from_slice(&bytes).expect("JSON"))
    }

    #[tokio::test]
    async fn pergunta_vazia_e_rejeitada_antes_do_modelo() {
        let uid = Uuid::nil();
        let (codigo, corpo) = post(&format!(r#"{{"user_id":"{uid}","question":"   "}}"#)).await;
        assert_eq!(codigo, StatusCode::BAD_REQUEST);
        assert_eq!(corpo["error"]["code"], "pergunta_invalida");
    }

    #[tokio::test]
    async fn user_id_que_nao_e_uuid_e_rejeitado() {
        let (codigo, corpo) = post(r#"{"user_id":"abc","question":"oi"}"#).await;
        assert_eq!(codigo, StatusCode::BAD_REQUEST);
        assert_eq!(corpo["error"]["code"], "usuario_invalido");
    }

    #[tokio::test]
    async fn campo_desconhecido_no_pedido_e_rejeitado() {
        let uid = Uuid::nil();
        let (codigo, corpo) = post(&format!(
            r#"{{"user_id":"{uid}","question":"oi","extra":1}}"#
        ))
        .await;
        assert_eq!(codigo, StatusCode::BAD_REQUEST);
        assert_eq!(corpo["error"]["code"], "pedido_invalido");
    }
}
