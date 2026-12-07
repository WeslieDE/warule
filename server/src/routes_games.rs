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
use warule_proto::{GameKind, GameMeta, NetPort};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/games", get(list))
        .route("/api/games/{id}", get(one))
        .route("/dl/{hash}", get(download))
        .route("/api/admin/games", post(upsert))
        .route("/api/admin/games/{id}", delete(remove))
}

fn valid_id(s: &str) -> bool {
    (1..=48).contains(&s.len()) && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'))
}

#[derive(sqlx::FromRow)]
struct Row {
    id: String, name: String, description: String, kind: String, dependency: Option<String>, save_path: String, screenshot_paths: String, net_ports: String,
    exe_windows: String, exe_linux: String, install_subdir: String, version: String,
    background_file: Option<String>, icon_file: Option<String>, trailer_file: Option<String>, zip_windows: Option<String>, zip_linux: Option<String>,
    ext_zip_windows: Option<String>, ext_zip_linux: Option<String>,
    ext_sha_windows: Option<String>, ext_sha_linux: Option<String>, ext_size_windows: Option<i64>, ext_size_linux: Option<i64>,
}
const COLS: &str = "id,name,description,kind,dependency,save_path,screenshot_paths,net_ports,exe_windows,exe_linux,install_subdir,version,background_file,icon_file,trailer_file,zip_windows,zip_linux,ext_zip_windows,ext_zip_linux,ext_sha_windows,ext_sha_linux,ext_size_windows,ext_size_linux";

async fn fsize(db: &SqlitePool, h: &Option<String>) -> u64 {
    match h {
        Some(h) => sqlx::query_as::<_, (i64,)>("SELECT size FROM files WHERE hash=?").bind(h).fetch_optional(db).await.ok().flatten().map(|r| r.0 as u64).unwrap_or(0),
        None => 0,
    }
}
fn nz(s: &Option<String>) -> Option<String> { s.clone().filter(|x| !x.is_empty()) }

async fn to_meta(st: &AppState, r: Row) -> ApiResult<GameMeta> {
    let base = &st.cfg.public_url;
    let shots: Vec<(String,)> = sqlx::query_as("SELECT file FROM game_screenshots WHERE game_id=? ORDER BY id").bind(&r.id).fetch_all(&st.db).await?;
    let mut media_names: std::collections::HashMap<String, String> = Default::default();
    for h in r.background_file.iter().chain(r.icon_file.iter()).chain(r.trailer_file.iter()).chain(shots.iter().map(|s| &s.0)) {
        let m: Option<(String,)> = sqlx::query_as("SELECT mime FROM files WHERE hash=?").bind(h).fetch_optional(&st.db).await?;
        if let Some((m,)) = m { media_names.insert(h.clone(), media_name(h, &m)); }
    }
    let murl = |h: &String| media_names.get(h).map(|n| format!("{base}/media/{n}"));
    let media = |h: &Option<String>| h.as_ref().and_then(|h| murl(h));
    // ZIP: externe URL hat Vorrang, sonst hochgeladene Datei
    let dl = |ext: &Option<String>, file: &Option<String>| nz(ext).or_else(|| file.as_ref().map(|h| format!("{base}/dl/{h}")));
    let (zw, zl) = (dl(&r.ext_zip_windows, &r.zip_windows), dl(&r.ext_zip_linux, &r.zip_linux));
    let ext_w = nz(&r.ext_zip_windows).is_some();
    let ext_l = nz(&r.ext_zip_linux).is_some();
    Ok(GameMeta {
        background_url: media(&r.background_file), icon_url: media(&r.icon_file), trailer_url: media(&r.trailer_file),
        screenshots: shots.iter().filter_map(|s| murl(&s.0)).collect(),
        windows: zw.is_some(), linux: zl.is_some(), download_windows: zw, download_linux: zl,
        size_windows: if ext_w { r.ext_size_windows.unwrap_or(0) as u64 } else { fsize(&st.db, &r.zip_windows).await },
        size_linux: if ext_l { r.ext_size_linux.unwrap_or(0) as u64 } else { fsize(&st.db, &r.zip_linux).await },
        // Prüfsumme: bei externer URL nur, wenn angegeben (leer = keine Prüfung)
        sha256_windows: if ext_w { r.ext_sha_windows.clone().unwrap_or_default() } else { r.zip_windows.clone().unwrap_or_default() },
        sha256_linux: if ext_l { r.ext_sha_linux.clone().unwrap_or_default() } else { r.zip_linux.clone().unwrap_or_default() },
        kind: if r.kind == "dlc" { GameKind::Dlc } else { GameKind::Game },
        dependency: r.dependency.filter(|s| !s.is_empty()),
        id: r.id, name: r.name, description: r.description, save_path: r.save_path,
        net_ports: parse_ports(&r.net_ports), removed: false,
        screenshot_paths: r.screenshot_paths.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect(),
        exe_windows: r.exe_windows, exe_linux: r.exe_linux, install_subdir: r.install_subdir, version: r.version,
    })
}

async fn list(_u: AuthUser, State(st): State<AppState>) -> ApiResult<Json<Vec<GameMeta>>> {
    let rows: Vec<Row> = sqlx::query_as::<_, Row>(&format!("SELECT {COLS} FROM games ORDER BY kind, name")).fetch_all(&st.db).await?;
    let mut out = vec![];
    for r in rows { out.push(to_meta(&st, r).await?); }
    Ok(Json(out))
}
async fn one(_u: AuthUser, State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<GameMeta>> {
    let r: Row = sqlx::query_as::<_, Row>(&format!("SELECT {COLS} FROM games WHERE id=?")).bind(id).fetch_optional(&st.db).await?.ok_or_else(ApiError::not_found)?;
    Ok(Json(to_meta(&st, r).await?))
}

fn valid_url(u: &str) -> bool { u.len() <= 2048 && (u.starts_with("https://") || u.starts_with("http://")) && !u.chars().any(|c| c.is_whitespace() || c.is_control()) }
/// Zeilen wie "7777" (TCP+UDP), "tcp:7777" oder "udp:27015"
fn parse_line(l: &str) -> Option<Vec<NetPort>> {
    let l = l.trim().to_lowercase();
    let (protos, p): (&[&str], &str) = match l.split_once(':') {
        Some(("tcp", p)) => (&["tcp"], p), Some(("udp", p)) => (&["udp"], p), Some(_) => return None, None => (&["tcp", "udp"], l.as_str()),
    };
    let port: u16 = p.trim().parse().ok().filter(|p| *p > 0)?;
    Some(protos.iter().map(|x| NetPort { proto: (*x).into(), port }).collect())
}
fn parse_ports(s: &str) -> Vec<NetPort> { s.lines().filter_map(parse_line).flatten().collect() }
fn ports_norm(s: &str) -> Result<String, ApiError> {
    let mut out = vec![];
    for l in s.lines().map(str::trim).filter(|l| !l.is_empty()) {
        parse_line(l).ok_or_else(|| ApiError::bad("Ungültiger Netzwerk-Port (z.B. 7777, tcp:7777, udp:27015)"))?;
        out.push(l.to_lowercase());
    }
    Ok(out.join("\n"))
}
/// Dateiname für Medien (Bilder/Videos): <sha256>.<endung>; werden direkt per ServeDir unter /media ausgeliefert.
pub fn media_name(hash: &str, mime: &str) -> String {
    let ext = match mime { "image/png" => "png", "image/jpeg" => "jpg", "image/webp" => "webp", "image/gif" => "gif", "video/mp4" => "mp4", "video/webm" => "webm", _ => "bin" };
    format!("{hash}.{ext}")
}
fn is_media(mime: &str) -> bool { mime.starts_with("image/") || mime.starts_with("video/") }

/// Einmalige Migration: bestehende Medien aus files/<hash> nach media/<hash>.<ext> verschieben.
pub async fn migrate_media(st: &AppState) {
    let Ok(rows) = sqlx::query_as::<_, (String, String)>("SELECT hash,mime FROM files").fetch_all(&st.db).await else { return };
    let dir = format!("{}/media", st.cfg.data_dir);
    let _ = tokio::fs::create_dir_all(&dir).await;
    for (h, m) in rows.into_iter().filter(|(_, m)| is_media(m)) {
        let old = format!("{}/files/{h}", st.cfg.data_dir);
        if tokio::fs::metadata(&old).await.is_ok() { let _ = tokio::fs::rename(&old, format!("{dir}/{}", media_name(&h, &m))).await; }
    }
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
    let mdir = format!("{}/media", st.cfg.data_dir);
    tokio::fs::create_dir_all(&dir).await?;
    tokio::fs::create_dir_all(&mdir).await?;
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
    let m = mime.unwrap();
    let target = if is_media(m) { format!("{mdir}/{}", media_name(&hash, m)) } else { format!("{dir}/{hash}") };
    tokio::fs::rename(&tmp, target).await?;
    sqlx::query("INSERT OR IGNORE INTO files(hash,mime,size) VALUES(?,?,?)").bind(&hash).bind(mime.unwrap()).bind(size as i64).execute(&st.db).await?;
    Ok(hash)
}

const IMG: &[&str] = &["image/png", "image/jpeg", "image/webp", "image/gif"];
const VID: &[&str] = &["video/mp4", "video/webm"];
const ZIP: &[&str] = &["application/zip"];

/// Multipart: Textfelder + Dateien (background, icon, trailer, screenshots*, zip_windows, zip_linux). Anlegen oder aktualisieren.
async fn upsert(AdminUser(_a): AdminUser, State(st): State<AppState>, mut mp: Multipart) -> ApiResult<Json<serde_json::Value>> {
    let mut t: std::collections::HashMap<String, String> = Default::default();
    let (mut bg, mut ic, mut tr, mut zw, mut zl) = (None, None, None, None, None);
    let mut shots = vec![];
    while let Some(f) = mp.next_field().await.map_err(|e| ApiError::bad(e.to_string()))? {
        let name = f.name().unwrap_or("").to_string();
        match name.as_str() {
            "background" => bg = Some(store_field(&st, f, IMG).await?),
            "icon" => ic = Some(store_field(&st, f, IMG).await?),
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
    sqlx::query("UPDATE games SET name=?,description=?,kind=?,dependency=?,save_path=?,screenshot_paths=?,net_ports=?,exe_windows=?,exe_linux=?,install_subdir=?,version=? WHERE id=?")
        .bind(g("name")).bind(g("description")).bind(kind).bind(if kind == "dlc" { Some(dep) } else { None })
        .bind(g("save_path")).bind(g("screenshot_paths").lines().map(|l| l.trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")).bind(ports_norm(&g("net_ports"))?).bind(g("exe_windows")).bind(g("exe_linux")).bind(g("install_subdir")).bind(g("version")).bind(&id)
        .execute(&st.db).await?;
    for (col, v) in [("background_file", bg), ("icon_file", ic), ("trailer_file", tr)] {
        if let Some(h) = v { sqlx::query(&format!("UPDATE games SET {col}=? WHERE id=?")).bind(h).bind(&id).execute(&st.db).await?; }
    }
    // ZIP je Plattform: Upload ODER externe URL (z.B. S3); das Setzen der einen Quelle leert die andere.
    for (up, file_col, ext_col, url_key, sha_key, sha_col, size_key, size_col) in [
        (zw, "zip_windows", "ext_zip_windows", "url_zip_windows", "sha256_windows", "ext_sha_windows", "size_windows", "ext_size_windows"),
        (zl, "zip_linux", "ext_zip_linux", "url_zip_linux", "sha256_linux", "ext_sha_linux", "size_linux", "ext_size_linux"),
    ] {
        if let Some(h) = up {
            sqlx::query(&format!("UPDATE games SET {file_col}=?, {ext_col}=NULL WHERE id=?")).bind(h).bind(&id).execute(&st.db).await?;
            continue;
        }
        let u = g(url_key); let u = u.trim();
        if u.is_empty() { continue; }
        if !valid_url(u) { return Err(ApiError::bad(format!("Ungültige URL ({url_key}): nur http(s) erlaubt"))); }
        let sha = g(sha_key).trim().to_lowercase();
        if !sha.is_empty() && !valid_hash(&sha) { return Err(ApiError::bad("SHA-256 muss 64 Hex-Zeichen haben")); }
        let size = g(size_key).trim().parse::<i64>().unwrap_or(0).max(0);
        sqlx::query(&format!("UPDATE games SET {ext_col}=?, {file_col}=NULL, {sha_col}=?, {size_col}=? WHERE id=?"))
            .bind(u).bind(sha).bind(size).bind(&id).execute(&st.db).await?;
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
    #[test]
    fn ports() {
        assert_eq!(super::parse_ports("7777\nudp:27015\nfoo").len(), 3);
        assert!(super::ports_norm("tcp:0").is_err());
        assert!(super::ports_norm("icmp:5").is_err());
    }
    use super::*;
    #[test]
    fn urls() {
        assert!(valid_url("https://bucket.s3.example.com/a.zip?X-Amz-Signature=abc"));
        assert!(!valid_url("file:///etc/passwd"));
        assert!(!valid_url("javascript:alert(1)"));
        assert!(!valid_url("https://a b"));
    }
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
