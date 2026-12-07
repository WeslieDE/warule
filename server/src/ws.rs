use crate::{auth::AuthUser, state::{AppState, Conn}};
use axum::{
    extract::{ws::{Message, WebSocket, WebSocketUpgrade}, State},
    response::Response,
};
use futures_util::{SinkExt, StreamExt};
use std::sync::atomic::Ordering;
use tokio::sync::mpsc;
use warule_proto::*;

pub async fn friend_list(st: &AppState, uid: i64) -> Result<Vec<Friend>, sqlx::Error> {
    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT u.id,u.username FROM friendships f JOIN users u ON u.id=CASE WHEN f.requester=?1 THEN f.addressee ELSE f.requester END WHERE f.accepted=1 AND (f.requester=?1 OR f.addressee=?1) ORDER BY u.username")
        .bind(uid).fetch_all(&st.db).await?;
    let conns = st.hub.conns.lock().await;
    Ok(rows.into_iter().map(|(user_id, username)| {
        let c = conns.get(&user_id).filter(|v| !v.is_empty());
        Friend { user_id, username, online: c.is_some(), game: c.and_then(|v| v.iter().find_map(|c| c.game.clone())) }
    }).collect())
}

async fn send_to(st: &AppState, uid: i64, m: WsServer) {
    if let Some(v) = st.hub.conns.lock().await.get(&uid) { for c in v { let _ = c.tx.send(m.clone()); } }
}
pub async fn notify_changed(st: &AppState, ids: &[i64]) { for i in ids { send_to(st, *i, WsServer::FriendsChanged).await; } }

pub async fn broadcast_presence(st: &AppState, uid: i64) {
    let name: Option<(String,)> = sqlx::query_as("SELECT username FROM users WHERE id=?").bind(uid).fetch_optional(&st.db).await.ok().flatten();
    let Some((username,)) = name else { return };
    let (online, game) = {
        let c = st.hub.conns.lock().await;
        let v = c.get(&uid).filter(|v| !v.is_empty());
        (v.is_some(), v.and_then(|v| v.iter().find_map(|c| c.game.clone())))
    };
    let fr: Vec<(i64,)> = sqlx::query_as("SELECT CASE WHEN requester=?1 THEN addressee ELSE requester END FROM friendships WHERE accepted=1 AND (requester=?1 OR addressee=?1)").bind(uid).fetch_all(&st.db).await.unwrap_or_default();
    for (f,) in fr { send_to(st, f, WsServer::Presence { user_id: uid, username: username.clone(), online, game: game.clone() }).await; }
}

pub async fn handler(u: AuthUser, State(st): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |s| run(s, u, st))
}

async fn run(sock: WebSocket, u: AuthUser, st: AppState) {
    let (mut sink, mut stream) = sock.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<WsServer>();
    let id = st.hub.next_id.fetch_add(1, Ordering::Relaxed);
    st.hub.conns.lock().await.entry(u.id).or_default().push(Conn { id, tx: tx.clone(), game: None });
    if let Ok(f) = friend_list(&st, u.id).await { let _ = tx.send(WsServer::Snapshot { friends: f }); }
    broadcast_presence(&st, u.id).await;
    let writer = tokio::spawn(async move {
        while let Some(m) = rx.recv().await {
            if sink.send(Message::Text(serde_json::to_string(&m).unwrap().into())).await.is_err() { break; }
        }
    });
    let mut last_invite = std::time::Instant::now() - std::time::Duration::from_secs(60);
    while let Some(Ok(msg)) = stream.next().await {
        let Message::Text(t) = msg else { if matches!(msg, Message::Close(_)) { break } else { continue } };
        if t.len() > 8192 { continue; }
        match serde_json::from_str::<WsClient>(&t) {
            Ok(WsClient::Presence { game }) => {
                if let Some(v) = st.hub.conns.lock().await.get_mut(&u.id) { if let Some(c) = v.iter_mut().find(|c| c.id == id) { c.game = game; } }
                broadcast_presence(&st, u.id).await;
            }
            Ok(WsClient::Chat { to, text }) => {
                let text: String = text.chars().take(1000).collect();
                let f: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM friendships WHERE accepted=1 AND ((requester=?1 AND addressee=?2) OR (requester=?2 AND addressee=?1))").bind(u.id).bind(to).fetch_optional(&st.db).await.ok().flatten();
                if f.is_some() { send_to(&st, to, WsServer::Chat { from: u.id, username: u.username.clone(), text }).await; }
            }
            Ok(WsClient::Invite { to, game, lobby, connect }) => {
                let game: String = game.chars().take(64).collect();
                let connect: Option<String> = connect.map(|c| c.chars().take(255).collect()).filter(|c: &String| !c.is_empty());
                let lobby = lobby.filter(|l| *l != 0);
                if game.is_empty() || (lobby.is_none() && connect.is_none()) { continue; }
                // höchstens eine Einladung alle 3 s und nur für das Spiel, das der Absender gerade spielt
                if last_invite.elapsed() < std::time::Duration::from_secs(3) { continue; }
                let playing = st.hub.conns.lock().await.get(&u.id).map(|v| v.iter().any(|c| c.game.as_deref() == Some(game.as_str()))).unwrap_or(false);
                if !playing { continue; }
                last_invite = std::time::Instant::now();
                let f: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM friendships WHERE accepted=1 AND ((requester=?1 AND addressee=?2) OR (requester=?2 AND addressee=?1))").bind(u.id).bind(to).fetch_optional(&st.db).await.ok().flatten();
                if f.is_some() { send_to(&st, to, WsServer::Invite { from: u.id, username: u.username.clone(), game, lobby, connect }).await; }
            }
            Err(_) => {}
        }
    }
    {
        let mut c = st.hub.conns.lock().await;
        if let Some(v) = c.get_mut(&u.id) { v.retain(|c| c.id != id); if v.is_empty() { c.remove(&u.id); } }
    }
    writer.abort();
    broadcast_presence(&st, u.id).await;
}
