use crate::{error::ApiError, state::AppState};
use argon2::{password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString}, Argon2};
use axum::{extract::FromRequestParts, http::request::Parts};
use rand::RngCore;
use sha2::{Digest, Sha256};

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}
pub fn sha_hex(s: &str) -> String { hex::encode(Sha256::digest(s.as_bytes())) }
pub fn rand_token(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    rand::rngs::OsRng.fill_bytes(&mut b);
    hex::encode(b)
}
pub fn hash_pw(pw: &str) -> Result<String, ApiError> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default().hash_password(pw.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|_| ApiError::bad("hash error"))
}
pub fn verify_pw(pw: &str, hash: &str) -> bool {
    PasswordHash::new(hash).map(|h| Argon2::default().verify_password(pw.as_bytes(), &h).is_ok()).unwrap_or(false)
}

#[derive(Debug, Clone)]
pub struct AuthUser { pub id: i64, pub username: String, pub is_admin: bool }
pub struct AdminUser(pub AuthUser);

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, ApiError> {
        let token = parts.headers.get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(str::to_string)
            .or_else(|| parts.uri.query().and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("token=").map(str::to_string))))
            .ok_or_else(ApiError::unauth)?;
        let h = sha_hex(&token);
        let row: Option<(i64, i64, String, i64, i64)> = sqlx::query_as(
            "SELECT u.id, s.id, u.username, u.is_admin, u.disabled FROM sessions s JOIN users u ON u.id=s.user_id WHERE s.access_hash=? AND s.access_exp>?")
            .bind(&h).bind(now()).fetch_optional(&st.db).await?;
        let (uid, sid, username, admin, disabled) = row.ok_or_else(ApiError::unauth)?;
        if disabled != 0 { return Err(ApiError::unauth()); }
        sqlx::query("UPDATE sessions SET last_used=? WHERE id=?").bind(now()).bind(sid).execute(&st.db).await?;
        Ok(AuthUser { id: uid, username, is_admin: admin != 0 })
    }
}
impl FromRequestParts<AppState> for AdminUser {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, ApiError> {
        let u = AuthUser::from_request_parts(parts, st).await?;
        if !u.is_admin { return Err(ApiError::forbidden()); }
        Ok(AdminUser(u))
    }
}
