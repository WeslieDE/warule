use crate::Lk;
use crate::AppState;
use discord_rich_presence::{activity, DiscordIpc, DiscordIpcClient};
use futures_util::{SinkExt, StreamExt};
use std::{sync::Arc, time::Duration};
use tauri::Emitter;
use tokio_tungstenite::tungstenite::Message;
use warule_proto::{Friend, WsClient, WsServer};

/// Discord-Application-ID (zur Build-Zeit per WARULE_DISCORD_APP_ID setzbar)
const DISCORD_APP_ID: &str = match option_env!("WARULE_DISCORD_APP_ID") { Some(v) => v, None => "" };

impl AppState {
    pub fn set_presence(&self, game: Option<String>, name: Option<String>) {
        *self.presence.lk() = game.clone();
        if let Some(tx) = self.ws_tx.lk().as_ref() { let _ = tx.send(WsClient::Presence { game: game.clone() }); }
        let icon = self.games_cache.lk().iter().find(|m| Some(&m.id) == game.as_ref())
            .and_then(|m| m.icon_url.clone().or_else(|| m.background_url.clone())).filter(|u| u.starts_with("https://"));
        self.discord_set(name, icon);
    }
    fn discord_set(&self, name: Option<String>, icon: Option<String>) {
        if DISCORD_APP_ID.is_empty() || !self.cfg.lk().discord_enabled { return; }
        let mut d = self.discord.lk();
        if name.is_none() {
            if let Some(c) = d.as_mut() { let _ = c.clear_activity(); }
            return;
        }
        if d.is_none() {
            let mut c = DiscordIpcClient::new(DISCORD_APP_ID);
            if c.connect().is_err() { return; }
            *d = Some(c);
        }
        let n = name.unwrap();
        let start = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        // Name überschreibt den App-Namen; status_display_type=Name zeigt "Spielt <Spielname>" statt "Spielt Warule"
        let mut a = activity::Activity::new().name(&n)
            .status_display_type(activity::StatusDisplayType::Name)
            .timestamps(activity::Timestamps::new().start(start));
        if let Some(u) = icon.as_deref() { a = a.assets(activity::Assets::new().large_image(u).large_text(&n)); }
        if let Some(c) = d.as_mut() { if c.set_activity(a).is_err() { *d = None; } }
    }
}

fn ws_url(srv: &str, token: &str) -> String {
    let base = if let Some(r) = srv.strip_prefix("https://") { format!("wss://{r}") } else { format!("ws://{}", srv.trim_start_matches("http://")) };
    format!("{base}/ws?token={}", urlencoding::encode(token))
}

/// Dauerhafte WebSocket-Verbindung (Presence/Chat) mit Reconnect.
pub async fn ws_loop(st: Arc<AppState>) {
    let mut backoff = 2u64;
    loop {
        let (srv, tok) = { let c = st.cfg.lk(); (c.server_url.clone(), c.access_token.clone()) };
        let (Some(srv), Some(_)) = (srv, tok) else { tokio::time::sleep(Duration::from_secs(2)).await; continue };
        // frischen Token sicherstellen
        if st.get::<serde_json::Value>("/api/me").await.is_err() { tokio::time::sleep(Duration::from_secs(backoff)).await; backoff = (backoff * 2).min(60); continue; }
        let tok = st.cfg.lk().access_token.clone().unwrap_or_default();
        match tokio_tungstenite::connect_async(ws_url(&srv, &tok)).await {
            Ok((sock, _)) => {
                backoff = 2;
                let (mut sink, mut stream) = sock.split();
                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<WsClient>();
                *st.ws_tx.lk() = Some(tx.clone());
                let cur = st.presence.lk().clone();
                if cur.is_some() { let _ = tx.send(WsClient::Presence { game: cur }); }
                st.flush_playtime().await;
                st.upload_pending_shots().await;
                let writer = tokio::spawn(async move {
                    while let Some(m) = rx.recv().await {
                        if sink.send(Message::Text(serde_json::to_string(&m).unwrap().into())).await.is_err() { break; }
                    }
                });
                let st2 = st.clone();
                let reader = async {
                    while let Some(Ok(m)) = stream.next().await {
                        let Message::Text(t) = m else { continue };
                        let Ok(msg) = serde_json::from_str::<WsServer>(&t) else { continue };
                        match msg {
                            WsServer::Snapshot { friends } => { *st2.friends.lk() = friends.clone(); let _ = st2.app.emit("friends", friends); }
                            WsServer::Presence { user_id, online, game, .. } => {
                                let list = { let mut f = st2.friends.lk(); if let Some(x) = f.iter_mut().find(|x| x.user_id == user_id) { x.online = online; x.game = game; } f.clone() };
                                let _ = st2.app.emit("friends", list);
                            }
                            WsServer::Chat { from, username, text } => { let _ = st2.app.emit("chat", serde_json::json!({"from": from, "username": username, "text": text})); }
                            WsServer::Invite { from, username, game, lobby, connect } => crate::invite::on_invite(from, username, game, lobby, connect),
                            WsServer::FriendsChanged => {
                                let _ = st2.app.emit("friend-requests-changed", ());
                                if let Ok(f) = st2.get::<Vec<Friend>>("/api/friends").await { *st2.friends.lk() = f.clone(); let _ = st2.app.emit("friends", f); }
                            }
                        }
                    }
                };
                reader.await;
                writer.abort();
                *st.ws_tx.lk() = None;
            }
            Err(e) => tracing::warn!("ws: {e}"),
        }
        tokio::time::sleep(Duration::from_secs(backoff)).await;
        backoff = (backoff * 2).min(60);
    }
}
