// `POST /tasks`: recebe o usuário e a pergunta, valida a entrada e executa a tarefa de forma
// síncrona. Erros usam o envelope {"error":{"code","message"}} com IDs de correlação.
//
// A identidade vem do corpo da tarefa (fixada pelo sistema que chama), nunca de argumento
// do modelo. A resposta ao cliente não entra na telemetria.

use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use opentelemetry::trace::TraceContextExt;
use serde::Deserialize;
use serde_json::json;
use tracing::Instrument;
use tracing_opentelemetry::OpenTelemetrySpanExt;
use uuid::Uuid;

use crate::agente::{self, Estado, Execucao, Status};
use crate::openrouter;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pedido {
    pub user_id: String,
    pub question: String,
}

pub fn rotas(estado: Estado) -> Router {
    Router::new()
        .route("/tasks", post(criar_tarefa))
        .with_state(estado)
}

async fn criar_tarefa(
    State(estado): State<Estado>,
    corpo: Result<Json<Pedido>, JsonRejection>,
) -> Response {
    let task_id = Uuid::new_v4();
    // Os campos vazios são preenchidos por `agente::executar` ao fim da tarefa.
    let span = tracing::info_span!(
        "agent.task",
        "ops.category" = "task",
        "task.id" = %task_id,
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
        let execucao = agente::executar(&estado, usuario, pergunta).await;
        resposta_da_execucao(task_id, &trace_id, execucao)
    };
    atender.instrument(span).await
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

    // Estado sem rede: estes testes só exercitam a validação, que roda antes de qualquer
    // chamada ao modelo ou à busca.
    fn estado() -> Estado {
        Estado {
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
