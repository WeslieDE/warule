use crate::{auth::*, error::*, state::AppState};
use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::header,
    response::Response,
    routing::{delete, get},
    Json, Router,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use warule_proto::*;

const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_DIM: i64 = 4096;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/screenshots", get(list))
        .route("/api/screenshots/{id}", delete(remove))
        .route("/api/screenshots/{id}/image", get(image))
        .route("/api/games/{id}/screenshots", get(game_list).post(upload))
        .route("/api/games/{id}/activity", get(activity))
}

fn valid_game(s: &str) -> bool { !s.is_empty() && s.len() <= 48 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-')) }

/// Liest Breite/Höhe aus einem JPEG (SOF-Marker); None, wenn keine gültige JPEG-Datei.
fn jpeg_size(b: &[u8]) -> Option<(i64, i64)> {
    if b.len() < 4 || b[0] != 0xFF || b[1] != 0xD8 { return None; }
    let mut i = 2;
    while i + 4 <= b.len() {
        if b[i] != 0xFF { i += 1; continue; }
        let m = b[i + 1];
        if m == 0xFF { i += 1; continue; }
        if (0xD0..=0xD9).contains(&m) || m == 0x01 { i += 2; continue; }
        let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        if matches!(m, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) {
            if i + 9 > b.len() { return None; }
            let h = u16::from_be_bytes([b[i + 5], b[i + 6]]) as i64;
            let w = u16::from_be_bytes([b[i + 7], b[i + 8]]) as i64;
            return Some((w, h));
        }
        i += 2 + len;
    }
    None
}

pub async fn friend_ids(st: &AppState, uid: i64) -> Result<Vec<i64>, sqlx::Error> {
    let r: Vec<(i64,)> = sqlx::query_as("SELECT CASE WHEN requester=?1 THEN addressee ELSE requester END FROM friendships WHERE accepted=1 AND (requester=?1 OR addressee=?1)").bind(uid).fetch_all(&st.db).await?;
    Ok(r.into_iter().map(|x| x.0).collect())
}

#[derive(Deserialize)]
struct UploadQ { taken_at: Option<i64> }

async fn upload(u: AuthUser, State(st): State<AppState>, Path(g): Path<String>, Query(q): Query<UploadQ>, body: Body) -> ApiResult<Json<ScreenshotUploaded>> {
    if !valid_game(&g) { return Err(ApiError::bad("Ungültige GameID (a-z 0-9 . _ -)")); }
    let e: Option<(String,)> = sqlx::query_as("SELECT id FROM games WHERE id=?").bind(&g).fetch_optional(&st.db).await?;
    if e.is_none() { return Err(ApiError::not_found()); }
    let bytes = axum::body::to_bytes(body, MAX_BYTES).await.map_err(|_| ApiError(axum::http::StatusCode::PAYLOAD_TOO_LARGE, "Bild zu groß".into()))?;
    let (w, h) = jpeg_size(&bytes).ok_or_else(|| ApiError::bad("Nur JPEG erlaubt"))?;
    if w <= 0 || h <= 0 || w > MAX_DIM || h > MAX_DIM { return Err(ApiError::bad("Bildgröße nicht erlaubt")); }
    let hash = hex::encode(Sha256::digest(&bytes));
    // Duplikat (gleicher Inhalt, gleicher Nutzer) -> vorhandene ID zurückgeben
    if let Some((id,)) = sqlx::query_as::<_, (i64,)>("SELECT id FROM screenshots WHERE user_id=? AND hash=?").bind(u.id).bind(&hash).fetch_optional(&st.db).await? {
        return Ok(Json(ScreenshotUploaded { id }));
    }
    let dir = format!("{}/screenshots", st.cfg.data_dir);
    tokio::fs::create_dir_all(&dir).await?;
    let path = format!("{dir}/{hash}");
    if tokio::fs::metadata(&path).await.is_err() {
        let tmp = format!("{dir}/tmp-{}", rand_token(8));
        tokio::fs::write(&tmp, &bytes).await?;
        tokio::fs::rename(&tmp, &path).await?;
    }
    let t = now();
    let taken = q.taken_at.filter(|x| *x > 0 && *x <= t + 86400).unwrap_or(t);
    let r = sqlx::query("INSERT INTO screenshots(user_id,game_id,hash,size,width,height,taken_at,created_at) VALUES(?,?,?,?,?,?,?,?)")
        .bind(u.id).bind(&g).bind(&hash).bind(bytes.len() as i64).bind(w).bind(h).bind(taken).bind(t).execute(&st.db).await?;
    let id = r.last_insert_rowid();
    sqlx::query("INSERT INTO activity(user_id,game_id,kind,ref_id,created_at) VALUES(?,?,'screenshot',?,?)").bind(u.id).bind(&g).bind(id).bind(t).execute(&st.db).await?;
    Ok(Json(ScreenshotUploaded { id }))
}

#[derive(Deserialize)]
struct ListQ { game: Option<String>, limit: Option<i64> }

type ShotRow = (i64, i64, String, String, i64, i64, i64);
async fn fetch(st: &AppState, uid: i64, game: Option<&str>, limit: i64) -> ApiResult<Vec<ScreenshotInfo>> {
    let mut ids = friend_ids(st, uid).await?;
    ids.push(uid);
    let list = ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(","); // nur Integer aus der DB
    let sql = format!("SELECT s.id,s.user_id,u.username,s.game_id,s.taken_at,s.width,s.height FROM screenshots s JOIN users u ON u.id=s.user_id WHERE s.user_id IN ({list}) {} ORDER BY s.taken_at DESC, s.id DESC LIMIT ?",
        if game.is_some() { "AND s.game_id=?" } else { "" });
    let mut q = sqlx::query_as::<_, ShotRow>(&sql);
    if let Some(g) = game { q = q.bind(g.to_string()); }
    let rows = q.bind(limit).fetch_all(&st.db).await?;
    Ok(rows.into_iter().map(|(id, user_id, username, game_id, taken_at, width, height)| ScreenshotInfo { id, user_id, username, game_id, taken_at, width, height, mine: user_id == uid }).collect())
}
async fn list(u: AuthUser, State(st): State<AppState>, Query(q): Query<ListQ>) -> ApiResult<Json<Vec<ScreenshotInfo>>> {
    Ok(Json(fetch(&st, u.id, q.game.as_deref(), q.limit.unwrap_or(200).clamp(1, 500)).await?))
}
async fn game_list(u: AuthUser, State(st): State<AppState>, Path(g): Path<String>) -> ApiResult<Json<Vec<ScreenshotInfo>>> {
    Ok(Json(fetch(&st, u.id, Some(&g), 100).await?))
}

async fn image(u: AuthUser, State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<Response> {
    let (owner, hash): (i64, String) = sqlx::query_as("SELECT user_id,hash FROM screenshots WHERE id=?").bind(id).fetch_optional(&st.db).await?.ok_or_else(ApiError::not_found)?;
    if owner != u.id && !friend_ids(&st, u.id).await?.contains(&owner) { return Err(ApiError::forbidden()); }
    let data = tokio::fs::read(format!("{}/screenshots/{}", st.cfg.data_dir, hash)).await.map_err(|_| ApiError::not_found())?;
    Ok(Response::builder().header(header::CONTENT_TYPE, "image/jpeg").header(header::CACHE_CONTROL, "private, max-age=31536000, immutable").body(Body::from(data)).unwrap())
}

async fn remove(u: AuthUser, State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<serde_json::Value>> {
    let r: Option<(String,)> = sqlx::query_as("SELECT hash FROM screenshots WHERE id=? AND user_id=?").bind(id).bind(u.id).fetch_optional(&st.db).await?;
    let (hash,) = r.ok_or_else(ApiError::not_found)?;
    sqlx::query("DELETE FROM screenshots WHERE id=?").bind(id).execute(&st.db).await?;
    sqlx::query("DELETE FROM activity WHERE kind='screenshot' AND ref_id=?").bind(id).execute(&st.db).await?;
    let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM screenshots WHERE hash=?").bind(&hash).fetch_one(&st.db).await?;
    if n == 0 { let _ = tokio::fs::remove_file(format!("{}/screenshots/{}", st.cfg.data_dir, hash)).await; }
    Ok(Json(serde_json::json!({"ok": true})))
}

async fn activity(u: AuthUser, State(st): State<AppState>, Path(g): Path<String>) -> ApiResult<Json<Vec<ActivityItem>>> {
    let mut ids = friend_ids(&st, u.id).await?;
    ids.push(u.id);
    let list = ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
    let rows: Vec<(i64, i64, String, String, Option<i64>, Option<i64>, i64)> = sqlx::query_as(&format!(
        "SELECT a.id,a.user_id,u.username,a.kind,a.ref_id,a.value,a.created_at FROM activity a JOIN users u ON u.id=a.user_id WHERE a.game_id=? AND a.user_id IN ({list}) ORDER BY a.created_at DESC, a.id DESC LIMIT 50"))
        .bind(&g).fetch_all(&st.db).await?;
    Ok(Json(rows.into_iter().map(|(id, user_id, username, kind, ref_id, value, created_at)| ActivityItem { id, user_id, username, game_id: g.clone(), kind, ref_id, value, created_at }).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn jpeg_dims() {
        // SOI, APP0(len 4), SOF0: len 11, prec 8, h=0x0438(1080), w=0x0780(1920)
        let b = [0xFF,0xD8, 0xFF,0xE0,0x00,0x04,0,0, 0xFF,0xC0,0x00,0x0B,0x08,0x04,0x38,0x07,0x80,0x01,0x01,0x11,0x00];
        assert_eq!(jpeg_size(&b), Some((1920, 1080)));
        assert_eq!(jpeg_size(b"\x89PNG"), None);
    }
}
