use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

/// Erro de API. Toda resposta de erro usa o mesmo envelope:
/// `{"error": {"code": "...", "message": "..."}}`.
///
/// As mensagens são fixas e não incluem dados de usuário, consulta ou segredo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiError {
    NotFound,
}

#[derive(Serialize)]
struct Envelope {
    error: Detail,
}

#[derive(Serialize)]
struct Detail {
    code: &'static str,
    message: &'static str,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code, message) = match self {
            ApiError::NotFound => (StatusCode::NOT_FOUND, "not_found", "rota não encontrada"),
        };
        let body = Envelope {
            error: Detail { code, message },
        };
        (status, Json(body)).into_response()
    }
}

/// Usado como fallback do roteador: qualquer rota desconhecida recebe o envelope.
pub async fn not_found() -> ApiError {
    ApiError::NotFound
}
