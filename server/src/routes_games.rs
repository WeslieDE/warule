use crate::{auth::*, error::*, state::AppState};
use axum::{
    extract::{Multipart, Path, Request, State},
    response::Response,
    routing::{delete, get, post},
    Json, Router,
};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use tokio::io::AsyncWriteExt;
use tower::ServiceExt;
use tower_http::services::ServeFile;
use warule_proto::{GameKind, GameMeta};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/games", get(list))
        .route("/api/games/{id}", get(one))
        .route("/media/{hash}", get(media))
        .route("/dl/{hash}", get(download))
        .route("/api/admin/games", post(upsert))
        .route("/api/admin/games/{id}", delete(remove))
}

fn valid_id(s: &str) -> bool {
    (1..=48).contains(&s.len()) && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'))
}

type Row = (String, String, String, String, Option<String>, String, String, String, String, String, Option<String>, Option<String>, Option<String>, Option<String>);
const COLS: &str = "id,name,description,kind,dependency,save_path,exe_windows,exe_linux,install_subdir,version,background_file,trailer_file,zip_windows,zip_linux";

async fn fsize(db: &SqlitePool, h: &Option<String>) -> u64 {
    match h {
        Some(h) => sqlx::query_as::<_, (i64,)>("SELECT size FROM files WHERE hash=?").bind(h).fetch_optional(db).await.ok().flatten().map(|r| r.0 as u64).unwrap_or(0),
        None => 0,
    }
}

async fn to_meta(st: &AppState, r: Row) -> ApiResult<GameMeta> {
    let base = &st.cfg.public_url;
    let shots: Vec<(String,)> = sqlx::query_as("SELECT file FROM game_screenshots WHERE game_id=? ORDER BY id").bind(&r.0).fetch_all(&st.db).await?;
    let m = |h: &Option<String>| h.as_ref().map(|h| format!("{base}/media/{h}"));
    let d = |h: &Option<String>| h.as_ref().map(|h| format!("{base}/dl/{h}"));
    Ok(GameMeta {
        id: r.0, name: r.1, description: r.2,
        kind: if r.3 == "dlc" { GameKind::Dlc } else { GameKind::Game },
        dependency: r.4.filter(|s| !s.is_empty()), save_path: r.5,
        windows: r.12.is_some(), linux: r.13.is_some(),
        exe_windows: r.6, exe_linux: r.7, install_subdir: r.8, version: r.9,
        background_url: m(&r.10), trailer_url: m(&r.11),
        screenshots: shots.into_iter().map(|s| format!("{base}/media/{}", s.0)).collect(),
        download_windows: d(&r.12), download_linux: d(&r.13),
        size_windows: fsize(&st.db, &r.12).await, size_linux: fsize(&st.db, &r.13).await,
        sha256_windows: r.12.clone().unwrap_or_default(), sha256_linux: r.13.clone().unwrap_or_default(),
    })
}

async fn list(_u: AuthUser, State(st): State<AppState>) -> ApiResult<Json<Vec<GameMeta>>> {
    let rows: Vec<Row> = sqlx::query_as(&format!("SELECT {COLS} FROM games ORDER BY kind, name")).fetch_all(&st.db).await?;
    let mut out = vec![];
    for r in rows { out.push(to_meta(&st, r).await?); }
    Ok(Json(out))
}
async fn one(_u: AuthUser, State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<GameMeta>> {
    let r: Row = sqlx::query_as(&format!("SELECT {COLS} FROM games WHERE id=?")).bind(id).fetch_optional(&st.db).await?.ok_or_else(ApiError::not_found)?;
    Ok(Json(to_meta(&st, r).await?))
}

fn valid_hash(h: &str) -> bool { h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()) }

async fn serve(st: &AppState, hash: String, req: Request) -> ApiResult<Response> {
    if !valid_hash(&hash) { return Err(ApiError::not_found()); }
    let (mime,): (String,) = sqlx::query_as("SELECT mime FROM files WHERE hash=?").bind(&hash).fetch_optional(&st.db).await?.ok_or_else(ApiError::not_found)?;
    let path = format!("{}/files/{}", st.cfg.data_dir, hash);
    let m: mime::Mime = mime.parse().map_err(|_| ApiError::not_found())?;
    let res = ServeFile::new_with_mime(path, &m).oneshot(req).await.map_err(|_| ApiError::not_found())?;
    Ok(res.map(axum::body::Body::new))
}

async fn media(State(st): State<AppState>, Path(hash): Path<String>, req: Request) -> ApiResult<Response> { serve(&st, hash, req).await }
async fn download(_u: AuthUser, State(st): State<AppState>, Path(hash): Path<String>, req: Request) -> ApiResult<Response> { serve(&st, hash, req).await }

fn sniff(head: &[u8]) -> Option<&'static str> {
    if head.starts_with(b"\x89PNG") { Some("image/png") }
    else if head.starts_with(&[0xFF, 0xD8, 0xFF]) { Some("image/jpeg") }
    else if head.len() > 12 && &head[0..4] == b"RIFF" && &head[8..12] == b"WEBP" { Some("image/webp") }
    else if head.starts_with(b"GIF8") { Some("image/gif") }
    else if head.len() > 8 && &head[4..8] == b"ftyp" { Some("video/mp4") }
    else if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) { Some("video/webm") }
    else if head.starts_with(b"PK\x03\x04") { Some("application/zip") }
    else { None }
}

/// Streamt ein Upload-Feld nach data/files/<sha256>; Dateiname/Typ des Clients werden ignoriert.
async fn store_field(st: &AppState, mut f: axum::extract::multipart::Field<'_>, allowed: &[&str]) -> ApiResult<String> {
    let dir = format!("{}/files", st.cfg.data_dir);
    tokio::fs::create_dir_all(&dir).await?;
    let tmp = format!("{dir}/tmp-{}", rand_token(8));
    let mut file = tokio::fs::File::create(&tmp).await?;
    let mut hasher = Sha256::new();
    let mut head = Vec::new();
    let mut size = 0u64;
    let res: ApiResult<()> = async {
        while let Some(chunk) = f.chunk().await.map_err(|e| ApiError::bad(e.to_string()))? {
            if head.len() < 16 { head.extend_from_slice(&chunk[..chunk.len().min(16 - head.len())]); }
            if size == 0 && sniff(&head).map(|m| allowed.contains(&m)) != Some(true) && head.len() >= 12 {
                return Err(ApiError::bad("Dateityp nicht erlaubt"));
            }
            hasher.update(&chunk); size += chunk.len() as u64;
            file.write_all(&chunk).await?;
        }
        Ok(())
    }.await;
    file.flush().await?; drop(file);
    let mime = sniff(&head).filter(|m| allowed.contains(m));
    if res.is_err() || mime.is_none() || size == 0 {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(res.err().unwrap_or_else(|| ApiError::bad("Dateityp nicht erlaubt")));
    }
    let hash = hex::encode(hasher.finalize());
    tokio::fs::rename(&tmp, format!("{dir}/{hash}")).await?;
    sqlx::query("INSERT OR IGNORE INTO files(hash,mime,size) VALUES(?,?,?)").bind(&hash).bind(mime.unwrap()).bind(size as i64).execute(&st.db).await?;
    Ok(hash)
}

const IMG: &[&str] = &["image/png", "image/jpeg", "image/webp", "image/gif"];
const VID: &[&str] = &["video/mp4", "video/webm"];
const ZIP: &[&str] = &["application/zip"];

/// Multipart: Textfelder + Dateien (background, trailer, screenshots*, zip_windows, zip_linux). Anlegen oder aktualisieren.
async fn upsert(AdminUser(_a): AdminUser, State(st): State<AppState>, mut mp: Multipart) -> ApiResult<Json<serde_json::Value>> {
    let mut t: std::collections::HashMap<String, String> = Default::default();
    let (mut bg, mut tr, mut zw, mut zl) = (None, None, None, None);
    let mut shots = vec![];
    while let Some(f) = mp.next_field().await.map_err(|e| ApiError::bad(e.to_string()))? {
        let name = f.name().unwrap_or("").to_string();
        match name.as_str() {
            "background" => bg = Some(store_field(&st, f, IMG).await?),
            "trailer" => tr = Some(store_field(&st, f, VID).await?),
            "screenshots" => shots.push(store_field(&st, f, IMG).await?),
            "zip_windows" => zw = Some(store_field(&st, f, ZIP).await?),
            "zip_linux" => zl = Some(store_field(&st, f, ZIP).await?),
            _ => { t.insert(name, f.text().await.map_err(|e| ApiError::bad(e.to_string()))?); }
        }
    }
    let g = |k: &str| t.get(k).cloned().unwrap_or_default();
    let id = g("id");
    if !valid_id(&id) { return Err(ApiError::bad("Ungültige GameID (a-z 0-9 . _ -)")); }
    let kind = if g("kind") == "dlc" { "dlc" } else { "game" };
    let dep = g("dependency");
    if kind == "dlc" {
        let ok: Option<(String,)> = sqlx::query_as("SELECT id FROM games WHERE id=? AND kind='game'").bind(&dep).fetch_optional(&st.db).await?;
        if ok.is_none() { return Err(ApiError::bad("DLC braucht ein existierendes Hauptspiel als Abhängigkeit")); }
        let sub = g("install_subdir");
        if sub.contains("..") || sub.starts_with('/') || sub.contains('\\') { return Err(ApiError::bad("Ungültiger Unterordner")); }
    }
    if g("name").trim().is_empty() { return Err(ApiError::bad("Name fehlt")); }
    let exists: Option<(String,)> = sqlx::query_as("SELECT id FROM games WHERE id=?").bind(&id).fetch_optional(&st.db).await?;
    if exists.is_none() {
        sqlx::query("INSERT INTO games(id,name,created_at) VALUES(?,?,?)").bind(&id).bind(g("name")).bind(now()).execute(&st.db).await?;
    }
    sqlx::query("UPDATE games SET name=?,description=?,kind=?,dependency=?,save_path=?,exe_windows=?,exe_linux=?,install_subdir=?,version=? WHERE id=?")
        .bind(g("name")).bind(g("description")).bind(kind).bind(if kind == "dlc" { Some(dep) } else { None })
        .bind(g("save_path")).bind(g("exe_windows")).bind(g("exe_linux")).bind(g("install_subdir")).bind(g("version")).bind(&id)
        .execute(&st.db).await?;
    for (col, v) in [("background_file", bg), ("trailer_file", tr), ("zip_windows", zw), ("zip_linux", zl)] {
        if let Some(h) = v { sqlx::query(&format!("UPDATE games SET {col}=? WHERE id=?")).bind(h).bind(&id).execute(&st.db).await?; }
    }
    if !shots.is_empty() || g("clear_screenshots") == "1" {
        sqlx::query("DELETE FROM game_screenshots WHERE game_id=?").bind(&id).execute(&st.db).await?;
        for h in shots { sqlx::query("INSERT INTO game_screenshots(game_id,file) VALUES(?,?)").bind(&id).bind(h).execute(&st.db).await?; }
    }
    Ok(Json(serde_json::json!({"ok": true, "id": id})))
}

async fn remove(_a: AdminUser, State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query("DELETE FROM games WHERE id=? OR dependency=?").bind(&id).bind(&id).execute(&st.db).await?;
    sqlx::query("DELETE FROM wishlist WHERE game_id=?").bind(&id).execute(&st.db).await?;
    Ok(Json(serde_json::json!({"ok": true})))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn game_ids() {
        assert!(valid_id("my-game_1.0"));
        assert!(!valid_id("../x"));
        assert!(!valid_id("Upper"));
        assert!(!valid_id(""));
    }
    #[test]
    fn sniff_rejects_exe() {
        assert_eq!(sniff(b"PK\x03\x04restofzip"), Some("application/zip"));
        assert_eq!(sniff(b"MZ\x90\x00\x03\x00\x00\x00\x04\x00"), None);
    }
}
