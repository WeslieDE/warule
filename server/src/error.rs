use axum::{http::StatusCode, response::{IntoResponse, Response}, Json};

#[derive(Debug)]
pub struct ApiError(pub StatusCode, pub String);
pub type ApiResult<T> = Result<T, ApiError>;

impl ApiError {
    pub fn bad(m: impl Into<String>) -> Self { Self(StatusCode::BAD_REQUEST, m.into()) }
    pub fn unauth() -> Self { Self(StatusCode::UNAUTHORIZED, "unauthorized".into()) }
    pub fn forbidden() -> Self { Self(StatusCode::FORBIDDEN, "forbidden".into()) }
    pub fn not_found() -> Self { Self(StatusCode::NOT_FOUND, "not found".into()) }
}
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(serde_json::json!({"error": self.1}))).into_response()
    }
}
impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        tracing::error!("db: {e}");
        Self(StatusCode::INTERNAL_SERVER_ERROR, "database error".into())
    }
}
impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> Self {
        tracing::error!("io: {e}");
        Self(StatusCode::INTERNAL_SERVER_ERROR, "io error".into())
    }
}
