use crate::{auth::*, error::*, state::AppState};
use axum::{
    body::Body,
    extract::{Path, State},
    http::{header, StatusCode},
    response::Response,
    routing::{delete, get, post, put},
    Json, Router,
};
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use warule_proto::*;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/saves/{game}", get(save_info))
        .route("/api/saves/{game}/archive", get(save_get).put(save_put))
        .route("/api/playtime", post(playtime))
        .route("/api/games/{id}/stats", get(stats))
        .route("/api/wishlist", get(wish_list))
        .route("/api/wishlist/{id}", put(wish_add).delete(wish_del))
        .route("/api/friends", get(friends))
        .route("/api/friends/requests", get(requests))
        .route("/api/friends/add/{username}", post(friend_add))
        .route("/api/friends/accept/{id}", post(friend_accept))
        .route("/api/friends/{id}", delete(friend_remove))
        .route("/api/friends/{id}/games", get(friend_games))
        .route("/api/wishlist/{id}/friends", get(wish_friends))
}

fn valid_game(s: &str) -> bool { !s.is_empty() && s.len() <= 48 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-')) }
fn ok() -> Json<serde_json::Value> { Json(serde_json::json!({"ok": true})) }

// ---------- Saves ----------
async fn save_info(u: AuthUser, State(st): State<AppState>, Path(g): Path<String>) -> ApiResult<Json<Option<SaveInfo>>> {
    let r: Option<(String, i64, i64)> = sqlx::query_as("SELECT hash,size,updated_at FROM saves WHERE user_id=? AND game_id=?").bind(u.id).bind(&g).fetch_optional(&st.db).await?;
    Ok(Json(r.map(|(hash, size, updated_at)| SaveInfo { hash, size: size as u64, updated_at })))
}
async fn save_get(u: AuthUser, State(st): State<AppState>, Path(g): Path<String>) -> ApiResult<Response> {
    let (hash,): (String,) = sqlx::query_as("SELECT hash FROM saves WHERE user_id=? AND game_id=?").bind(u.id).bind(&g).fetch_optional(&st.db).await?.ok_or_else(ApiError::not_found)?;
    let f = tokio::fs::File::open(format!("{}/saves/{}/{}", st.cfg.data_dir, u.id, hash)).await?;
    let body = Body::from_stream(tokio_util::io::ReaderStream::new(f));
    Ok(Response::builder().header(header::CONTENT_TYPE, "application/zip").body(body).unwrap())
}
async fn save_put(u: AuthUser, State(st): State<AppState>, Path(g): Path<String>, body: Body) -> ApiResult<Json<SaveInfo>> {
    if !valid_game(&g) { return Err(ApiError::bad("game id")); }
    let exists: Option<(String,)> = sqlx::query_as("SELECT id FROM games WHERE id=?").bind(&g).fetch_optional(&st.db).await?;
    if exists.is_none() { return Err(ApiError::not_found()); }
    let dir = format!("{}/saves/{}", st.cfg.data_dir, u.id);
    tokio::fs::create_dir_all(&dir).await?;
    let tmp = format!("{dir}/tmp-{}", rand_token(8));
    let mut f = tokio::fs::File::create(&tmp).await?;
    let (mut h, mut size) = (Sha256::new(), 0u64);
    let mut s = body.into_data_stream();
    while let Some(c) = s.next().await {
        let c = c.map_err(|e| ApiError::bad(e.to_string()))?;
        size += c.len() as u64;
        if size > 512 * 1024 * 1024 { drop(f); let _ = tokio::fs::remove_file(&tmp).await; return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "Save zu groß".into())); }
        h.update(&c); f.write_all(&c).await?;
    }
    f.flush().await?; drop(f);
    let hash = hex::encode(h.finalize());
    let old: Option<(String,)> = sqlx::query_as("SELECT hash FROM saves WHERE user_id=? AND game_id=?").bind(u.id).bind(&g).fetch_optional(&st.db).await?;
    tokio::fs::rename(&tmp, format!("{dir}/{hash}")).await?;
    let t = now();
    sqlx::query("INSERT INTO saves(user_id,game_id,hash,size,updated_at) VALUES(?,?,?,?,?) ON CONFLICT(user_id,game_id) DO UPDATE SET hash=excluded.hash,size=excluded.size,updated_at=excluded.updated_at")
        .bind(u.id).bind(&g).bind(&hash).bind(size as i64).bind(t).execute(&st.db).await?;
    if let Some((o,)) = old { if o != hash {
        let still: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM saves WHERE user_id=? AND hash=?").bind(u.id).bind(&o).fetch_one(&st.db).await?;
        if still.0 == 0 { let _ = tokio::fs::remove_file(format!("{dir}/{o}")).await; }
    }}
    Ok(Json(SaveInfo { hash, size, updated_at: t }))
}

// ---------- Spielzeit ----------
async fn playtime(u: AuthUser, State(st): State<AppState>, Json(r): Json<PlaytimeReport>) -> ApiResult<Json<serde_json::Value>> {
    if r.seconds <= 0 || r.seconds > 7 * 24 * 3600 { return Err(ApiError::bad("seconds")); }
    let e: Option<(String,)> = sqlx::query_as("SELECT id FROM games WHERE id=?").bind(&r.game_id).fetch_optional(&st.db).await?;
    if e.is_none() { return Err(ApiError::not_found()); }
    let (prev,): (i64,) = sqlx::query_as("SELECT COALESCE(SUM(seconds),0) FROM playtime WHERE user_id=? AND game_id=?").bind(u.id).bind(&r.game_id).fetch_one(&st.db).await?;
    sqlx::query("INSERT INTO playtime(user_id,game_id,seconds,reported_at) VALUES(?,?,?,?)").bind(u.id).bind(&r.game_id).bind(r.seconds).bind(now()).execute(&st.db).await?;
    // Aktivitäts-Feed: erstes Mal gespielt bzw. Stunden-Meilensteine
    if prev == 0 {
        sqlx::query("INSERT INTO activity(user_id,game_id,kind,created_at) VALUES(?,?,'first_played',?)").bind(u.id).bind(&r.game_id).bind(now()).execute(&st.db).await?;
    } else {
        let (a, b) = (prev / 3600, (prev + r.seconds) / 3600);
        for m in [10i64, 50, 100, 250, 500, 1000] {
            if a < m && b >= m {
                sqlx::query("INSERT INTO activity(user_id,game_id,kind,value,created_at) VALUES(?,?,'milestone',?,?)").bind(u.id).bind(&r.game_id).bind(m).bind(now()).execute(&st.db).await?;
            }
        }
    }
    Ok(ok())
}
async fn friend_ids(st: &AppState, uid: i64) -> Result<Vec<i64>, sqlx::Error> {
    let r: Vec<(i64,)> = sqlx::query_as("SELECT CASE WHEN requester=?1 THEN addressee ELSE requester END FROM friendships WHERE accepted=1 AND (requester=?1 OR addressee=?1)").bind(uid).fetch_all(&st.db).await?;
    Ok(r.into_iter().map(|x| x.0).collect())
}
async fn stats(u: AuthUser, State(st): State<AppState>, Path(g): Path<String>) -> ApiResult<Json<GameStats>> {
    let (total,): (i64,) = sqlx::query_as("SELECT COALESCE(SUM(seconds),0) FROM playtime WHERE game_id=?").bind(&g).fetch_one(&st.db).await?;
    let (mine,): (i64,) = sqlx::query_as("SELECT COALESCE(SUM(seconds),0) FROM playtime WHERE game_id=? AND user_id=?").bind(&g).bind(u.id).fetch_one(&st.db).await?;
    let mut friends = vec![];
    for f in friend_ids(&st, u.id).await? {
        let r: (String, i64) = sqlx::query_as("SELECT u.username, COALESCE((SELECT SUM(seconds) FROM playtime WHERE user_id=u.id AND game_id=?),0) FROM users u WHERE u.id=?").bind(&g).bind(f).fetch_one(&st.db).await?;
        if r.1 > 0 { friends.push(FriendPlaytime { username: r.0, seconds: r.1 }); }
    }
    Ok(Json(GameStats { total_seconds: total, my_seconds: mine, friends }))
}

// ---------- Wishlist ----------
async fn wish_list(u: AuthUser, State(st): State<AppState>) -> ApiResult<Json<Vec<String>>> {
    let r: Vec<(String,)> = sqlx::query_as("SELECT game_id FROM wishlist WHERE user_id=?").bind(u.id).fetch_all(&st.db).await?;
    Ok(Json(r.into_iter().map(|x| x.0).collect()))
}
async fn wish_add(u: AuthUser, State(st): State<AppState>, Path(g): Path<String>) -> ApiResult<Json<serde_json::Value>> {
    let e: Option<(String,)> = sqlx::query_as("SELECT id FROM games WHERE id=?").bind(&g).fetch_optional(&st.db).await?;
    if e.is_none() { return Err(ApiError::not_found()); }
    sqlx::query("INSERT OR IGNORE INTO wishlist(user_id,game_id) VALUES(?,?)").bind(u.id).bind(&g).execute(&st.db).await?;
    Ok(ok())
}
async fn wish_del(u: AuthUser, State(st): State<AppState>, Path(g): Path<String>) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query("DELETE FROM wishlist WHERE user_id=? AND game_id=?").bind(u.id).bind(&g).execute(&st.db).await?;
    Ok(ok())
}
/// Freunde, die dasselbe Spiel auf der Wishlist haben
async fn wish_friends(u: AuthUser, State(st): State<AppState>, Path(g): Path<String>) -> ApiResult<Json<Vec<String>>> {
    let mut out = vec![];
    for f in friend_ids(&st, u.id).await? {
        let r: Option<(String,)> = sqlx::query_as("SELECT u.username FROM wishlist w JOIN users u ON u.id=w.user_id WHERE w.user_id=? AND w.game_id=?").bind(f).bind(&g).fetch_optional(&st.db).await?;
        if let Some(r) = r { out.push(r.0); }
    }
    Ok(Json(out))
}

// ---------- Freunde ----------
async fn friends(u: AuthUser, State(st): State<AppState>) -> ApiResult<Json<Vec<Friend>>> {
    Ok(Json(crate::ws::friend_list(&st, u.id).await?))
}
async fn requests(u: AuthUser, State(st): State<AppState>) -> ApiResult<Json<Vec<FriendRequest>>> {
    let r: Vec<(i64, String)> = sqlx::query_as("SELECT u.id,u.username FROM friendships f JOIN users u ON u.id=f.requester WHERE f.addressee=? AND f.accepted=0").bind(u.id).fetch_all(&st.db).await?;
    Ok(Json(r.into_iter().map(|(user_id, username)| FriendRequest { user_id, username }).collect()))
}
async fn friend_add(u: AuthUser, State(st): State<AppState>, Path(name): Path<String>) -> ApiResult<Json<serde_json::Value>> {
    let t: Option<(i64,)> = sqlx::query_as("SELECT id FROM users WHERE username=? AND disabled=0").bind(&name).fetch_optional(&st.db).await?;
    let (tid,) = t.ok_or_else(|| ApiError::bad("Benutzer nicht gefunden"))?;
    if tid == u.id { return Err(ApiError::bad("Du kannst dich nicht selbst hinzufügen")); }
    let rev: Option<(i64,)> = sqlx::query_as("SELECT accepted FROM friendships WHERE requester=? AND addressee=?").bind(tid).bind(u.id).fetch_optional(&st.db).await?;
    if rev.is_some() {
        sqlx::query("UPDATE friendships SET accepted=1 WHERE requester=? AND addressee=?").bind(tid).bind(u.id).execute(&st.db).await?;
    } else {
        sqlx::query("INSERT OR IGNORE INTO friendships(requester,addressee,accepted) VALUES(?,?,0)").bind(u.id).bind(tid).execute(&st.db).await?;
    }
    crate::wg::sync_friends(&st).await;
    crate::ws::notify_changed(&st, &[u.id, tid]).await;
    Ok(ok())
}
async fn friend_accept(u: AuthUser, State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query("UPDATE friendships SET accepted=1 WHERE requester=? AND addressee=?").bind(id).bind(u.id).execute(&st.db).await?;
    crate::ws::notify_changed(&st, &[u.id, id]).await;
    crate::ws::broadcast_presence(&st, u.id).await;
    crate::ws::broadcast_presence(&st, id).await;
    crate::wg::sync_friends(&st).await;
    Ok(ok())
}
async fn friend_remove(u: AuthUser, State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query("DELETE FROM friendships WHERE (requester=?1 AND addressee=?2) OR (requester=?2 AND addressee=?1)").bind(u.id).bind(id).execute(&st.db).await?;
    crate::wg::sync_friends(&st).await;
    crate::ws::notify_changed(&st, &[u.id, id]).await;
    Ok(ok())
}
/// Spielzeit des Freundes pro Spiel
async fn friend_games(u: AuthUser, State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Vec<(String, i64)>>> {
    if !friend_ids(&st, u.id).await?.contains(&id) { return Err(ApiError::forbidden()); }
    let r: Vec<(String, i64)> = sqlx::query_as("SELECT game_id, SUM(seconds) FROM playtime WHERE user_id=? GROUP BY game_id ORDER BY 2 DESC").bind(id).fetch_all(&st.db).await?;
    Ok(Json(r))
}
