// Camada HTTP da busca. A identidade do usuário vem do cabeçalho `x-user-id`, definido
// pelo agente. Nunca vem do corpo: o corpo recusa campos desconhecidos (inclui `user_id`).

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use tracing::Instrument;
use uuid::Uuid;

use crate::busca::{self, ErroBusca, Estado, Filtros, Resposta};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pedido {
    pub filtros: Option<Filtros>,
    pub limite: Option<usize>,
    pub cursor: Option<String>,
}

pub fn rotas(estado: Estado) -> Router {
    Router::new()
        .route("/records/search", post(buscar_registros))
        .with_state(estado)
}

// O span do pedido é filho do `traceparent` que veio do agente: um só trace cobre os dois serviços.
async fn buscar_registros(
    State(estado): State<Estado>,
    cabecalhos: HeaderMap,
    Json(pedido): Json<Pedido>,
) -> Result<Json<Resposta>, ErroHttp> {
    let span = tracing::info_span!(
        "busca.requisicao",
        "ops.category" = "task",
        "otel.kind" = "server"
    );
    common::propagacao::span_do_pedido(&span, &cabecalhos);
    async move {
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
    .instrument(span)
    .await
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

    #[test]
    fn user_id_no_corpo_e_recusado() {
        let corpo = format!(r#"{{"user_id":"{}"}}"#, Uuid::nil());
        assert!(serde_json::from_str::<Pedido>(&corpo).is_err());
    }
}
