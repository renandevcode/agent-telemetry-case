// Testes de desenvolvimento do loop. Usam um OpenRouter e uma search-api FALSOS, locais.
// Não são o experimento: servem para exercitar limites, erros e contratos de forma
// repetível, sem gastar crédito. O experimento real está no WORKLOG.
//
// O falso confere o contrato do pedido (modelo, provedor, raciocínio, seed) e a associação
// de tool_call_id. Se algo não bate, ele responde 400, e o teste falha.

use std::time::Duration;

use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use uuid::Uuid;

use crate::agente::{self, Estado, Status};
use crate::config::{self, config_de_teste};

const USUARIO_SEM_CRM: Uuid = Uuid::nil();

// Os testes que leem métricas somam diferenças do processo inteiro: rodam um de cada vez.
// Mutex assíncrono: o guard atravessa `.await` nos testes, o que um `std::sync::Mutex` não aceita.
pub(crate) async fn trava() -> tokio::sync::MutexGuard<'static, ()> {
    static TRAVA: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    TRAVA.lock().await
}

// Traceparent recebido pela busca falsa, em ordem. Permite provar a propagação de contexto.
pub(crate) static TRACEPARENTS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub(crate) fn usuario() -> Uuid {
    Uuid::from_u128(7)
}

pub(crate) async fn sobe(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("porta local");
    let endereco = listener.local_addr().expect("endereço local");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{endereco}")
}

// Contrato do pedido: se algo mudar, o falso responde 400 e a tarefa falha.
fn contrato_invalido(corpo: &Value) -> bool {
    !(corpo["model"] == config::MODELO
        && corpo["reasoning"]["effort"] == "none"
        && corpo["temperature"] == 0
        && corpo["seed"] == 42
        && corpo["tool_choice"] == "auto"
        && corpo["provider"]["only"][0] == config::PROVEDOR
        && corpo["provider"]["allow_fallbacks"] == false
        && corpo["provider"]["require_parameters"] == true
        && corpo["tools"][0]["function"]["name"] == "search_records")
}

// Cada tool_call do último assistente tem exatamente um resultado depois dele.
fn ids_conferem(mensagens: &[Value]) -> bool {
    let Some(pos) = mensagens.iter().rposition(|m| m["role"] == "assistant") else {
        return false;
    };
    let pedidos: Vec<&str> = mensagens[pos]["tool_calls"]
        .as_array()
        .map(|lista| lista.iter().filter_map(|c| c["id"].as_str()).collect())
        .unwrap_or_default();
    let resultados: Vec<&str> = mensagens[pos + 1..]
        .iter()
        .filter_map(|m| m["tool_call_id"].as_str())
        .collect();
    !pedidos.is_empty()
        && pedidos.len() == resultados.len()
        && pedidos.iter().all(|p| resultados.contains(p))
}

fn chamada(id: &str, args: Value) -> Value {
    json!({"id": id, "type": "function", "function": {"name": "search_records", "arguments": args.to_string()}})
}

fn resposta_com(mensagem: Value, usa_uso: bool, id: usize, motivo: &str) -> Response {
    let mut corpo = json!({"id": format!("gen-teste-{id}"), "choices": [{"message": mensagem, "finish_reason": motivo}]});
    if usa_uso {
        corpo["usage"] = json!({
            "prompt_tokens": 100,
            "completion_tokens": 20,
            "cost": 0.0001,
            "prompt_tokens_details": {"cached_tokens": 0},
            "completion_tokens_details": {"reasoning_tokens": 0}
        });
    }
    Json(corpo).into_response()
}

// Modelo falso: o comportamento depende de uma palavra-chave na pergunta.
async fn modelo_falso(Json(corpo): Json<Value>) -> Response {
    if contrato_invalido(&corpo) {
        return (StatusCode::BAD_REQUEST, "contrato").into_response();
    }
    let mensagens = corpo["messages"].as_array().cloned().unwrap_or_default();
    let pergunta = mensagens
        .get(1)
        .and_then(|m| m["content"].as_str())
        .unwrap_or("")
        .to_string();
    if pergunta.contains("TRANSITORIO") {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    if pergunta.contains("LENTO") {
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
    let ultima = mensagens.last().cloned().unwrap_or(Value::Null);
    if ultima["role"] == "tool" && !ids_conferem(&mensagens) {
        return (StatusCode::BAD_REQUEST, "tool_call_id não confere").into_response();
    }
    // Corpo de erro com marcador: não pode sair em log, trace nem métrica.
    if pergunta.contains("ERRO400") {
        return (StatusCode::BAD_REQUEST, "corpo com MARCA-ERRO-MODELO-3d7c").into_response();
    }
    let usa_uso = !pergunta.contains("SEMUSO");
    let n = mensagens.iter().filter(|m| m["role"] == "tool").count();
    let id_base = format!("call_{n}");

    let mensagem = if pergunta.contains("INVALIDO") {
        json!({"role": "assistant", "content": null, "tool_calls": [chamada(&id_base, json!({"status": "archived"}))]})
    } else if pergunta.contains("LIMITE") {
        json!({"role": "assistant", "content": null, "tool_calls": [chamada(&id_base, json!({"limite": 5}))]})
    } else if ultima["role"] == "tool" {
        let sem_registros = mensagens
            .iter()
            .rev()
            .take_while(|m| m["role"] == "tool")
            .any(|m| {
                m["content"]
                    .as_str()
                    .is_some_and(|c| c.contains("\"registros\":[]"))
            });
        let texto = if pergunta.contains("MARCADOR") {
            "MARCA-RESPOSTA-4f8a"
        } else if sem_registros {
            "nenhum registro"
        } else {
            "resposta final"
        };
        json!({"role": "assistant", "content": texto})
    } else if pergunta.contains("MARCADOR") {
        json!({"role": "assistant", "content": null, "tool_calls": [chamada(&id_base, json!({"texto": "MARCA-FILTRO-5c2d"}))]})
    } else if pergunta.contains("TODOS") {
        // Sem filtros: a busca examina candidatos de verdade, então a árvore de spans tem checks.
        json!({"role": "assistant", "content": null, "tool_calls": [chamada(&id_base, json!({}))]})
    } else if pergunta.contains("ERRO500") {
        json!({"role": "assistant", "content": null, "tool_calls": [chamada(&id_base, json!({"texto": "ERRO500-5c2d"}))]})
    } else if pergunta.contains("SEMRESULTADO") {
        json!({"role": "assistant", "content": null, "tool_calls": [chamada(&id_base, json!({"texto": "zzz_inexistente"}))]})
    } else if pergunta.contains("MULTI") {
        json!({"role": "assistant", "content": null, "tool_calls": [
            chamada(&format!("{id_base}_a"), json!({"status": "open"})),
            chamada(&format!("{id_base}_b"), json!({"status": "won"}))
        ]})
    } else {
        json!({"role": "assistant", "content": null, "tool_calls": [chamada(&id_base, json!({"texto": "proposta"}))]})
    };
    let motivo = if mensagem["tool_calls"].is_array() {
        "tool_calls"
    } else if pergunta.contains("TRUNCADA") {
        "length"
    } else {
        "stop"
    };
    resposta_com(mensagem, usa_uso, n, motivo)
}

// Busca falsa: o usuário nil não existe no CRM (403); "zzz_inexistente" não traz registros.
async fn busca_falsa(cabecalhos: HeaderMap, Json(corpo): Json<Value>) -> Response {
    if let Some(tp) = cabecalhos.get("traceparent").and_then(|v| v.to_str().ok()) {
        TRACEPARENTS
            .lock()
            .unwrap_or_else(|erro| erro.into_inner())
            .push(tp.to_string());
    }
    let texto = corpo["filtros"]["texto"].as_str().unwrap_or("").to_string();
    if texto.contains("ERRO500") {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            "corpo com MARCA-ERRO-BUSCA-1a2b",
        )
            .into_response();
    }
    let Some(valor) = cabecalhos.get("x-user-id").and_then(|v| v.to_str().ok()) else {
        return StatusCode::FORBIDDEN.into_response();
    };
    if valor == USUARIO_SEM_CRM.to_string() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let registros = if texto == "zzz_inexistente" {
        json!([])
    } else if texto.contains("MARCA-FILTRO") {
        json!([{"id": "00000000-0000-0000-0000-000000000002", "titulo": "MARCA-CRM-8e4f", "descricao": "MARCA-CRM-8e4f", "status": "open"}])
    } else {
        json!([{"id": "00000000-0000-0000-0000-000000000001", "titulo": "Registro de teste", "status": "open"}])
    };
    Json(json!({"registros": registros, "proximo_cursor": null, "interrompido_por_orcamento": false}))
        .into_response()
}

pub(crate) async fn sobe_modelo_falso() -> String {
    sobe(app_modelo()).await
}

fn app_modelo() -> Router {
    Router::new().route("/api/v1/chat/completions", post(modelo_falso))
}

fn app_busca() -> Router {
    Router::new().route("/records/search", post(busca_falsa))
}

// Estado de teste apontando para o falso do modelo e para a busca (ou uma porta fechada).
pub(crate) async fn estado_com(
    busca: &str,
    ajustar: impl FnOnce(&mut crate::config::Config),
) -> Estado {
    let modelo = sobe(app_modelo()).await;
    let mut config = config_de_teste(&format!("{modelo}/api/v1"), busca);
    ajustar(&mut config);
    Estado {
        registro: None,
        http: reqwest::Client::new(),
        config,
    }
}

pub(crate) async fn busca_no_falso() -> String {
    sobe(app_busca()).await
}

#[tokio::test]
async fn tarefa_com_busca_devolve_a_resposta_final() {
    let _trava = trava().await;
    let busca = busca_no_falso().await;
    let estado = estado_com(&busca, |_| {}).await;
    let exec = agente::executar(&estado, usuario(), "Quais propostas estão abertas?").await;
    assert_eq!(exec.status, Status::Ok);
    assert_eq!(exec.resposta.as_deref(), Some("resposta final"));
    assert_eq!(exec.contagem.buscas, 1);
    assert_eq!(exec.contagem.chamadas_modelo, 2);
    assert_eq!(exec.contagem.argumentos_invalidos, 0);
    assert_eq!(exec.contagem.totais.tokens_entrada, Some(200));
}

#[tokio::test]
async fn argumento_invalido_volta_uma_vez_e_a_segunda_encerra() {
    let _trava = trava().await;
    let busca = busca_no_falso().await;
    let estado = estado_com(&busca, |_| {}).await;
    let exec = agente::executar(&estado, usuario(), "INVALIDO").await;
    assert_eq!(exec.status, Status::ArgumentoInvalido);
    assert_eq!(exec.contagem.argumentos_invalidos, 2);
    assert_eq!(
        exec.contagem.buscas, 0,
        "argumento inválido não consome busca"
    );
}

#[tokio::test]
async fn limite_de_chamadas_encerra_a_tarefa() {
    let _trava = trava().await;
    let busca = busca_no_falso().await;
    let estado = estado_com(&busca, |_| {}).await;
    let exec = agente::executar(&estado, usuario(), "LIMITE").await;
    assert_eq!(exec.status, Status::LimiteChamadasModelo);
    assert_eq!(exec.contagem.chamadas_modelo, 6);
    assert_eq!(
        exec.contagem.buscas, 4,
        "o teto de buscas vale dentro do teto de chamadas"
    );
    assert!(exec.resposta.is_none());
}

#[tokio::test]
async fn multiplas_tool_calls_recebem_seus_resultados() {
    let _trava = trava().await;
    let busca = busca_no_falso().await;
    let estado = estado_com(&busca, |_| {}).await;
    // O falso confere os tool_call_id: se algum resultado faltar ou não bater, a tarefa falha.
    let exec = agente::executar(&estado, usuario(), "MULTI").await;
    assert_eq!(exec.status, Status::Ok);
    assert_eq!(exec.contagem.buscas, 2);
}

#[tokio::test]
async fn tarefa_sem_resultado_e_respondida_sem_inventar() {
    let _trava = trava().await;
    let busca = busca_no_falso().await;
    let estado = estado_com(&busca, |_| {}).await;
    let exec = agente::executar(&estado, usuario(), "SEMRESULTADO").await;
    assert_eq!(exec.status, Status::Ok);
    assert_eq!(exec.resposta.as_deref(), Some("nenhum registro"));
    assert_eq!(exec.contagem.buscas, 1);
}

#[tokio::test]
async fn falha_do_modelo_depois_das_retentativas() {
    let _trava = trava().await;
    let busca = busca_no_falso().await;
    let estado = estado_com(&busca, |_| {}).await;
    let exec = agente::executar(&estado, usuario(), "TRANSITORIO").await;
    assert_eq!(exec.status, Status::FalhaDependencia);
    // Uma tentativa e duas retentativas, todas contadas.
    assert_eq!(exec.contagem.chamadas_modelo, 3);
    assert_eq!(exec.contagem.retentativas, 2);
    assert_eq!(exec.motivo.as_deref(), Some("provedor respondeu 503"));
}

#[tokio::test]
async fn falha_da_busca_encerra_sem_resposta() {
    let _trava = trava().await;
    // Porta fechada: a conexão é recusada em toda tentativa.
    let estado = estado_com("http://127.0.0.1:9", |_| {}).await;
    let exec = agente::executar(&estado, usuario(), "PADRAO").await;
    assert_eq!(exec.status, Status::FalhaDependencia);
    assert!(exec.resposta.is_none());
    assert_eq!(exec.contagem.buscas, 1);
    assert_eq!(exec.contagem.retentativas, 2);
}

#[tokio::test]
async fn usuario_sem_crm_e_recusado_pela_busca() {
    let _trava = trava().await;
    let busca = busca_no_falso().await;
    let estado = estado_com(&busca, |_| {}).await;
    let exec = agente::executar(&estado, USUARIO_SEM_CRM, "PADRAO").await;
    assert_eq!(exec.status, Status::UsuarioInvalido);
}

#[tokio::test]
async fn tempo_total_encerra_a_tarefa() {
    let _trava = trava().await;
    let busca = busca_no_falso().await;
    let estado = estado_com(&busca, |c| c.timeout_total = Duration::from_secs(1)).await;
    let exec = agente::executar(&estado, usuario(), "LENTO").await;
    assert_eq!(exec.status, Status::TimeoutTotal);
    assert_eq!(
        exec.contagem.chamadas_modelo, 1,
        "a contagem sobrevive ao timeout"
    );
}

#[tokio::test]
async fn uso_ausente_fica_indisponivel_e_nao_zero() {
    let _trava = trava().await;
    let busca = busca_no_falso().await;
    let estado = estado_com(&busca, |_| {}).await;
    let exec = agente::executar(&estado, usuario(), "SEMUSO").await;
    assert_eq!(exec.status, Status::Ok);
    assert_eq!(exec.contagem.totais.tokens_entrada, None);
    assert_eq!(
        exec.contagem.totais.para_json()["tokens_entrada"],
        "indisponível"
    );
}
