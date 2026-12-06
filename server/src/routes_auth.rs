use crate::{auth::*, error::*, state::AppState};
use axum::{extract::State, routing::{delete, get, post}, Json, Router};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use warule_proto::{TokenResponse, CLIENT_ID, REFRESH_MAX_IDLE_SECS};

const ACCESS_TTL: i64 = 3600;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/register", post(register))
        .route("/api/login", post(web_login))
        .route("/api/me", get(me))
        .route("/oauth/authorize", post(authorize))
        .route("/oauth/token", post(token))
        .route("/oauth/revoke", post(revoke))
        .route("/api/admin/invites", get(list_invites).post(create_invite))
        .route("/api/admin/invites/{code}", delete(delete_invite))
        .route("/api/admin/users", get(list_users))
        .route("/api/admin/users/{id}", post(update_user).delete(delete_user))
}

#[derive(Deserialize)]
struct Creds { username: String, password: String }

async fn check_creds(st: &AppState, c: &Creds) -> ApiResult<(i64, String, bool)> {
    let key = c.username.to_lowercase();
    {
        let mut m = st.login_fails.lock().await;
        if let Some((n, t)) = m.get(&key) {
            if t.elapsed() > Duration::from_secs(600) { m.remove(&key); }
            else if *n >= 8 { return Err(ApiError(axum::http::StatusCode::TOO_MANY_REQUESTS, "zu viele Versuche".into())); }
        }
    }
    let row: Option<(i64, String, String, i64, i64)> = sqlx::query_as("SELECT id, pass_hash, username, is_admin, disabled FROM users WHERE username=?")
        .bind(&c.username).fetch_optional(&st.db).await?;
    let ok = match &row {
        Some((_, h, _, _, d)) => *d == 0 && verify_pw(&c.password, h),
        None => { let _ = verify_pw(&c.password, "$argon2id$v=19$m=19456,t=2,p=1$c29tZXNhbHRzb21l$aGFzaGhhc2hoYXNoaGFzaGhhc2hoYXNoaGFzaGhhc2g"); false }
    };
    let mut m = st.login_fails.lock().await;
    if !ok {
        let e = m.entry(key).or_insert((0, Instant::now()));
        e.0 += 1;
        return Err(ApiError::unauth());
    }
    m.remove(&key);
    let (id, _, name, admin, _) = row.unwrap();
    Ok((id, name, admin != 0))
}

fn valid_username(u: &str) -> bool {
    (3..=24).contains(&u.len()) && u.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

#[derive(Deserialize)]
struct RegisterReq { username: String, password: String, invite: Option<String> }

async fn register(State(st): State<AppState>, Json(r): Json<RegisterReq>) -> ApiResult<Json<serde_json::Value>> {
    if !valid_username(&r.username) { return Err(ApiError::bad("Benutzername: 3-24 Zeichen (a-z, 0-9, _ -)")); }
    if r.password.len() < 8 || r.password.len() > 256 { return Err(ApiError::bad("Passwort: mindestens 8 Zeichen")); }
    let mut tx = st.db.begin().await?;
    let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users").fetch_one(&mut *tx).await?;
    let first = count.0 == 0;
    let code = r.invite.as_deref().unwrap_or("").trim().to_string();
    if !first {
        let inv: Option<(String,)> = sqlx::query_as("SELECT code FROM invites WHERE code=? AND used_by IS NULL").bind(&code).fetch_optional(&mut *tx).await?;
        if inv.is_none() { return Err(ApiError::bad("Ungültiger Einladungscode")); }
    }
    let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM users WHERE username=?").bind(&r.username).fetch_optional(&mut *tx).await?;
    if exists.is_some() { return Err(ApiError::bad("Benutzername bereits vergeben")); }
    let ph = hash_pw(&r.password)?;
    let id = sqlx::query("INSERT INTO users(username,pass_hash,is_admin,created_at) VALUES(?,?,?,?)")
        .bind(&r.username).bind(ph).bind(first as i64).bind(now()).execute(&mut *tx).await?.last_insert_rowid();
    if !first {
        sqlx::query("UPDATE invites SET used_by=?, used_at=? WHERE code=?").bind(id).bind(now()).bind(&code).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(Json(serde_json::json!({"ok": true, "admin": first})))
}

async fn new_session(st: &AppState, uid: i64, kind: &str, username: String, admin: bool) -> ApiResult<TokenResponse> {
    let access = rand_token(32);
    let refresh = rand_token(32);
    sqlx::query("INSERT INTO sessions(user_id,kind,access_hash,access_exp,refresh_hash,last_used) VALUES(?,?,?,?,?,?)")
        .bind(uid).bind(kind).bind(sha_hex(&access)).bind(now() + ACCESS_TTL).bind(sha_hex(&refresh)).bind(now())
        .execute(&st.db).await?;
    Ok(TokenResponse { access_token: access, refresh_token: refresh, expires_in: ACCESS_TTL, username, is_admin: admin })
}

/// Direktes Login für die Admin-Website.
async fn web_login(State(st): State<AppState>, Json(c): Json<Creds>) -> ApiResult<Json<TokenResponse>> {
    let (id, name, admin) = check_creds(&st, &c).await?;
    Ok(Json(new_session(&st, id, "web", name, admin).await?))
}

#[derive(Deserialize)]
struct AuthorizeReq { username: String, password: String, client_id: String, redirect_uri: String, code_challenge: String }

fn redirect_ok(u: &str) -> bool {
    u.starts_with("http://127.0.0.1:") || u.starts_with("http://localhost:") || u.starts_with("http://[::1]:")
}

/// OAuth2 Authorization Code + PKCE (S256); Login-Formular der Website ruft dies auf.
async fn authorize(State(st): State<AppState>, Json(r): Json<AuthorizeReq>) -> ApiResult<Json<serde_json::Value>> {
    if r.client_id != CLIENT_ID || !redirect_ok(&r.redirect_uri) || r.code_challenge.len() < 20 {
        return Err(ApiError::bad("invalid_request"));
    }
    let (id, _, _) = check_creds(&st, &Creds { username: r.username, password: r.password }).await?;
    let code = rand_token(24);
    sqlx::query("INSERT INTO oauth_codes(code_hash,user_id,challenge,redirect_uri,expires_at) VALUES(?,?,?,?,?)")
        .bind(sha_hex(&code)).bind(id).bind(&r.code_challenge).bind(&r.redirect_uri).bind(now() + 120).execute(&st.db).await?;
    sqlx::query("DELETE FROM oauth_codes WHERE expires_at<?").bind(now()).execute(&st.db).await?;
    let sep = if r.redirect_uri.contains('?') { '&' } else { '?' };
    Ok(Json(serde_json::json!({"redirect": format!("{}{}code={}", r.redirect_uri, sep, code)})))
}

#[derive(Deserialize)]
struct TokenReq {
    grant_type: String,
    code: Option<String>,
    code_verifier: Option<String>,
    redirect_uri: Option<String>,
    refresh_token: Option<String>,
}

async fn token(State(st): State<AppState>, Json(r): Json<TokenReq>) -> ApiResult<Json<TokenResponse>> {
    match r.grant_type.as_str() {
        "authorization_code" => {
            let (code, ver, ru) = (r.code.ok_or_else(|| ApiError::bad("code"))?, r.code_verifier.ok_or_else(|| ApiError::bad("verifier"))?, r.redirect_uri.unwrap_or_default());
            let h = sha_hex(&code);
            let row: Option<(i64, String, String, i64)> = sqlx::query_as("SELECT user_id, challenge, redirect_uri, expires_at FROM oauth_codes WHERE code_hash=?")
                .bind(&h).fetch_optional(&st.db).await?;
            sqlx::query("DELETE FROM oauth_codes WHERE code_hash=?").bind(&h).execute(&st.db).await?; // single use
            let (uid, chal, ruri, exp) = row.ok_or_else(|| ApiError::bad("invalid_grant"))?;
            let calc = URL_SAFE_NO_PAD.encode(Sha256::digest(ver.as_bytes()));
            if exp < now() || chal != calc || ruri != ru { return Err(ApiError::bad("invalid_grant")); }
            let (name, admin): (String, i64) = sqlx::query_as("SELECT username, is_admin FROM users WHERE id=? AND disabled=0").bind(uid).fetch_one(&st.db).await?;
            Ok(Json(new_session(&st, uid, "oauth", name, admin != 0).await?))
        }
        "refresh_token" => {
            let rt = r.refresh_token.ok_or_else(|| ApiError::bad("refresh_token"))?;
            let h = sha_hex(&rt);
            let row: Option<(i64, i64, i64, String, i64, i64)> = sqlx::query_as(
                "SELECT s.id, s.user_id, s.last_used, u.username, u.is_admin, u.disabled FROM sessions s JOIN users u ON u.id=s.user_id WHERE s.refresh_hash=?")
                .bind(&h).fetch_optional(&st.db).await?;
            let (sid, _uid, last, name, admin, dis) = row.ok_or_else(ApiError::unauth)?;
            if now() - last > REFRESH_MAX_IDLE_SECS || dis != 0 {
                sqlx::query("DELETE FROM sessions WHERE id=?").bind(sid).execute(&st.db).await?;
                return Err(ApiError::unauth());
            }
            let access = rand_token(32);
            let refresh = rand_token(32);
            sqlx::query("UPDATE sessions SET access_hash=?, access_exp=?, refresh_hash=?, last_used=? WHERE id=?")
                .bind(sha_hex(&access)).bind(now() + ACCESS_TTL).bind(sha_hex(&refresh)).bind(now()).bind(sid).execute(&st.db).await?;
            Ok(Json(TokenResponse { access_token: access, refresh_token: refresh, expires_in: ACCESS_TTL, username: name, is_admin: admin != 0 }))
        }
        _ => Err(ApiError::bad("unsupported_grant_type")),
    }
}

#[derive(Deserialize)]
struct RevokeReq { token: String }
async fn revoke(State(st): State<AppState>, Json(r): Json<RevokeReq>) -> ApiResult<Json<serde_json::Value>> {
    let h = sha_hex(&r.token);
    sqlx::query("DELETE FROM sessions WHERE access_hash=? OR refresh_hash=?").bind(&h).bind(&h).execute(&st.db).await?;
    Ok(Json(serde_json::json!({"ok": true})))
}

async fn me(u: AuthUser) -> Json<serde_json::Value> {
    Json(serde_json::json!({"id": u.id, "username": u.username, "is_admin": u.is_admin}))
}

async fn list_invites(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let rows: Vec<(String, i64, Option<String>)> = sqlx::query_as(
        "SELECT i.code, i.created_at, u.username FROM invites i LEFT JOIN users u ON u.id=i.used_by ORDER BY i.created_at DESC").fetch_all(&st.db).await?;
    Ok(Json(serde_json::json!(rows.into_iter().map(|(c, t, u)| serde_json::json!({"code": c, "created_at": t, "used_by": u})).collect::<Vec<_>>())))
}
async fn create_invite(AdminUser(a): AdminUser, State(st): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let code = rand_token(6);
    sqlx::query("INSERT INTO invites(code,created_by,created_at) VALUES(?,?,?)").bind(&code).bind(a.id).bind(now()).execute(&st.db).await?;
    Ok(Json(serde_json::json!({"code": code})))
}
async fn delete_invite(_a: AdminUser, State(st): State<AppState>, axum::extract::Path(code): axum::extract::Path<String>) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query("DELETE FROM invites WHERE code=? AND used_by IS NULL").bind(code).execute(&st.db).await?;
    Ok(Json(serde_json::json!({"ok": true})))
}
async fn list_users(_a: AdminUser, State(st): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let rows: Vec<(i64, String, i64, i64, i64)> = sqlx::query_as("SELECT id, username, is_admin, disabled, created_at FROM users ORDER BY id").fetch_all(&st.db).await?;
    Ok(Json(serde_json::json!(rows.into_iter().map(|(i, n, a, d, c)| serde_json::json!({"id": i, "username": n, "is_admin": a != 0, "disabled": d != 0, "created_at": c})).collect::<Vec<_>>())))
}
#[derive(Deserialize)]
struct UpdateUser { is_admin: Option<bool>, disabled: Option<bool>, password: Option<String> }
async fn update_user(AdminUser(a): AdminUser, State(st): State<AppState>, axum::extract::Path(id): axum::extract::Path<i64>, Json(u): Json<UpdateUser>) -> ApiResult<Json<serde_json::Value>> {
    if id == a.id && (u.is_admin == Some(false) || u.disabled == Some(true)) { return Err(ApiError::bad("Eigenen Account nicht degradieren/sperren")); }
    if let Some(v) = u.is_admin { sqlx::query("UPDATE users SET is_admin=? WHERE id=?").bind(v as i64).bind(id).execute(&st.db).await?; }
    if let Some(v) = u.disabled {
        sqlx::query("UPDATE users SET disabled=? WHERE id=?").bind(v as i64).bind(id).execute(&st.db).await?;
        if v { sqlx::query("DELETE FROM sessions WHERE user_id=?").bind(id).execute(&st.db).await?; }
    }
    if let Some(p) = u.password {
        if p.len() < 8 { return Err(ApiError::bad("Passwort zu kurz")); }
        sqlx::query("UPDATE users SET pass_hash=? WHERE id=?").bind(hash_pw(&p)?).bind(id).execute(&st.db).await?;
        sqlx::query("DELETE FROM sessions WHERE user_id=?").bind(id).execute(&st.db).await?;
    }
    Ok(Json(serde_json::json!({"ok": true})))
}
async fn delete_user(AdminUser(a): AdminUser, State(st): State<AppState>, axum::extract::Path(id): axum::extract::Path<i64>) -> ApiResult<Json<serde_json::Value>> {
    if id == a.id { return Err(ApiError::bad("Eigenen Account nicht löschen")); }
    sqlx::query("DELETE FROM users WHERE id=?").bind(id).execute(&st.db).await?;
    for t in ["friendships WHERE requester=?1 OR addressee=?1", "wishlist WHERE user_id=?1", "saves WHERE user_id=?1", "wg_peers WHERE user_id=?1"] {
        sqlx::query(&format!("DELETE FROM {t}")).bind(id).execute(&st.db).await?;
    }
    Ok(Json(serde_json::json!({"ok": true})))
}
