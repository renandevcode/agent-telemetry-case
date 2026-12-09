//! Peças compartilhadas pelos serviços HTTP: configuração, erros e rotas de saúde.

pub mod config;
pub mod error;
pub mod openfga;
pub mod propagacao;

use std::net::SocketAddr;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use opentelemetry::{KeyValue, global};
use serde::Serialize;
use tracing::Instrument;

#[derive(Serialize)]
pub struct Status {
    status: &'static str,
}

fn ok() -> Json<Status> {
    Json(Status { status: "ok" })
}

/// Saúde do processo. Cada serviço instala a própria `/ready` e verifica suas dependências.
pub fn router() -> Router {
    Router::new()
        .route("/health", get(liveness))
        .fallback(error::not_found)
}

async fn liveness() -> Json<Status> {
    let span = tracing::info_span!(
        "ops.probe",
        "ops.category" = "infra",
        "probe.kind" = "liveness"
    );
    async {
        record_probe("liveness");
        ok()
    }
    .instrument(span)
    .await
}

pub fn resposta_prontidao(pronto: bool) -> Response {
    let span = tracing::info_span!(
        "ops.probe",
        "ops.category" = "infra",
        "probe.kind" = "readiness"
    );
    span.in_scope(|| {
        record_probe("readiness");
        let (codigo, status) = if pronto {
            (StatusCode::OK, "ok")
        } else {
            (StatusCode::SERVICE_UNAVAILABLE, "indisponivel")
        };
        (codigo, Json(Status { status })).into_response()
    })
}

/// Healthcheck do Compose sem instalar curl nas imagens da aplicação.
pub async fn verificar_prontidao_local(porta: u16) -> Result<(), Box<dyn std::error::Error>> {
    let cliente = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .build()?;
    match cliente
        .get(format!("http://127.0.0.1:{porta}/ready"))
        .send()
        .await
    {
        Ok(resposta) if resposta.status().is_success() => Ok(()),
        _ => Err("serviço ainda não está pronto".into()),
    }
}

/// Conta as sondagens. O atributo `ops.category` separa esta métrica da de tarefas.
// O contador não fica num `OnceLock`: um instrumento criado antes de `set_meter_provider`
// não passa a usar o provedor depois (o OpenTelemetry não delega). Nos testes, outro teste
// pode sondar antes de a captura instalar o provedor; o contador guardado ficaria mudo.
// Criar a cada sondagem custa pouco (sondas são chamadas de segundos em segundos).
fn record_probe(kind: &'static str) {
    let counter = global::meter("atlas")
        .u64_counter("atlas.ops.probes")
        .build();
    counter.add(
        1,
        &[
            KeyValue::new("ops.category", "infra"),
            KeyValue::new("probe.kind", kind),
        ],
    );
}

/// Escuta em `addr` até Ctrl+C ou SIGTERM, e então termina as requisições em curso.
pub async fn serve(addr: SocketAddr, app: Router) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    let span = tracing::info_span!("ops.listen", "ops.category" = "infra");
    span.in_scope(|| tracing::info!(%addr, "escutando HTTP"));
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
}

async fn shutdown_signal() {
    // Erro ao instalar o tratador de Ctrl+C só ocorre sem suporte do sistema;
    // nesse caso, o SIGTERM abaixo ainda encerra o serviço.
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            signal.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    async fn get(path: &str) -> (StatusCode, serde_json::Value) {
        let response = router()
            .route(
                "/ready",
                axum::routing::get(|| async { resposta_prontidao(true) }),
            )
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn health_responde_ok() {
        let (status, body) = get("/health").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "ok");
    }

    #[tokio::test]
    async fn ready_responde_ok() {
        let (status, body) = get("/ready").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "ok");
    }

    #[tokio::test]
    async fn rota_desconhecida_usa_envelope_de_erro() {
        let (status, body) = get("/nao-existe").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"]["code"], "not_found");
        assert!(body["error"]["message"].is_string());
    }
}

#[cfg(test)]
mod testes_sondas {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    // Sondas de saúde são infraestrutura: o span leva `ops.category=infra` e a métrica de
    // sondas também. Nenhuma métrica de tarefa pode vir de uma sonda.
    #[tokio::test]
    async fn sondas_sao_infra_e_nao_entram_em_metricas_de_tarefa() {
        let (captura, _guarda) = telemetry::captura::Captura::iniciar();
        let app = router().route("/ready", get(|| async { resposta_prontidao(true) }));
        for caminho in ["/health", "/ready"] {
            let resposta = app
                .clone()
                .oneshot(Request::get(caminho).body(Body::empty()).expect("pedido"))
                .await
                .expect("resposta");
            assert_eq!(resposta.status(), 200, "{caminho}");
        }

        let spans = captura.spans.get_finished_spans().expect("spans");
        let sondas: Vec<_> = spans.iter().filter(|s| s.name == "ops.probe").collect();
        assert_eq!(sondas.len(), 2, "um span por sonda");
        for sonda in &sondas {
            let categoria = sonda
                .attributes
                .iter()
                .find(|kv| kv.key.as_str() == "ops.category")
                .map(|kv| kv.value.to_string());
            assert_eq!(categoria.as_deref(), Some("infra"));
        }

        let metricas = captura.atributos_de_metricas();
        assert!(
            metricas
                .iter()
                .any(|(n, k, v)| n == "atlas.ops.probes" && k == "ops.category" && v == "infra"),
            "contador de sondas com ops.category=infra"
        );
        assert!(
            !metricas
                .iter()
                .any(|(n, _, _)| n.starts_with("atlas.tarefa")),
            "sondas não geram métrica de tarefa"
        );
    }
}
