// Camada HTTP da busca. A identidade do usuário vem do cabeçalho `x-user-id`, definido
// pelo agente. Nunca vem do corpo: o corpo recusa campos desconhecidos (inclui `user_id`).

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use tracing::Instrument;
use uuid::Uuid;

use crate::busca::{self, ErroBusca, Estado, Filtros};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pedido {
    pub filtros: Option<Filtros>,
    pub limite: Option<usize>,
    pub cursor: Option<String>,
}

pub fn rotas(estado: Estado) -> Router {
    Router::new()
        .route("/ready", get(prontidao))
        .route("/records/search", post(buscar_registros))
        .with_state(estado)
}

async fn prontidao(State(estado): State<Estado>) -> Response {
    let pronto = tokio::time::timeout(std::time::Duration::from_secs(3), async {
        // Consulta curta e sem instrumentação de tarefa: sonda não é carga experimental.
        if sqlx::query("SELECT 1").execute(&estado.pool).await.is_err() {
            return false;
        }
        estado
            .fga
            .modelo_disponivel(&estado.store, &estado.modelo)
            .await
    })
    .await
    .unwrap_or(false);
    common::resposta_prontidao(pronto)
}

// O span do pedido é filho do `traceparent` que veio do agente: um só trace cobre os dois serviços.
async fn buscar_registros(
    State(estado): State<Estado>,
    cabecalhos: HeaderMap,
    Json(pedido): Json<Pedido>,
) -> Response {
    let span = tracing::info_span!(
        "busca.requisicao",
        "ops.category" = "task",
        "otel.kind" = "server"
    );
    common::propagacao::span_do_pedido(&span, &cabecalhos);
    let resultado = async move {
        let usuario = cabecalhos
            .get("x-user-id")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| Uuid::parse_str(v).ok())
            .ok_or(ErroHttp(ErroBusca::UsuarioInvalido))?;
        let filtros = pedido.filtros.unwrap_or_default();
        let limite = pedido.limite.unwrap_or(busca::LIMITE_PADRAO);
        busca::buscar(
            &estado,
            usuario,
            &filtros,
            limite,
            pedido.cursor.as_deref(),
            busca::ORCAMENTO_PADRAO,
        )
        .await
        .map(Json)
        .map_err(ErroHttp)
    }
    .instrument(span.clone())
    .await;
    // A conversão do erro também emite log. Mantê-la no span evita logs de falha
    // sem trace_id depois que o future do handler deixou o contexto.
    span.in_scope(|| resultado.into_response())
}

// Envelope de erro igual ao do common: {"error":{"code","message"}}.
pub struct ErroHttp(pub ErroBusca);

impl IntoResponse for ErroHttp {
    fn into_response(self) -> Response {
        let (status, codigo, mensagem) = match &self.0 {
            ErroBusca::FiltroInvalido(motivo) => {
                (StatusCode::BAD_REQUEST, "filtro_invalido", *motivo)
            }
            ErroBusca::CursorInvalido => (
                StatusCode::BAD_REQUEST,
                "cursor_invalido",
                "cursor inválido",
            ),
            ErroBusca::UsuarioInvalido => (
                StatusCode::FORBIDDEN,
                "usuario_invalido",
                "usuário inválido",
            ),
            ErroBusca::Autorizacao => {
                // Falha do OpenFGA: nenhum resultado é devolvido. Só a categoria vai ao log.
                tracing::error!(
                    erro.categoria = "autorizacao",
                    "autorização indisponível; busca abortada"
                );
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "autorizacao_indisponivel",
                    "autorização indisponível; nenhum resultado foi liberado",
                )
            }
            ErroBusca::Banco => {
                // A mensagem do banco pode trazer valores: não entra em log.
                tracing::error!(erro.categoria = "banco", "falha de banco na busca");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "erro_interno",
                    "erro interno",
                )
            }
        };
        (
            status,
            Json(json!({ "error": { "code": codigo, "message": mensagem } })),
        )
            .into_response()
    }
}

// A identidade não pode vir do corpo: um `user_id` no pedido é recusado pelo deserializador.
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn banco_indisponivel_impede_ready_mas_nao_health() {
        use axum::body::Body;
        use axum::http::Request;
        use tower::ServiceExt;

        // Pool fechado falha imediatamente, sem acessar um PostgreSQL real.
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://atlas:teste@127.0.0.1:9/crm")
            .expect("pool lazy");
        pool.close().await;
        let estado = Estado {
            pool,
            fga: common::openfga::Client::new("http://127.0.0.1:9").expect("cliente"),
            store: "store".into(),
            modelo: "modelo".into(),
            chave: vec![0; 32],
        };
        let app = common::router().merge(rotas(estado));
        for (rota, codigo) in [
            ("/health", StatusCode::OK),
            ("/ready", StatusCode::SERVICE_UNAVAILABLE),
        ] {
            let resposta = app
                .clone()
                .oneshot(Request::get(rota).body(Body::empty()).expect("pedido"))
                .await
                .expect("resposta");
            assert_eq!(resposta.status(), codigo);
        }
    }

    #[test]
    fn user_id_no_corpo_e_recusado() {
        let corpo = format!(r#"{{"user_id":"{}"}}"#, Uuid::nil());
        assert!(serde_json::from_str::<Pedido>(&corpo).is_err());
    }
}
