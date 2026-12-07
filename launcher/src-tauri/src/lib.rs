mod api; mod config; mod downloads; mod forward; mod games; mod invite; mod netns; mod runners; mod screenshots; mod social; mod steamemu; pub mod tunnel; mod wg;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use config::*;
use rand::RngCore;
use reqwest::Method;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{collections::HashMap, sync::{Arc, Mutex}};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpListener, sync::mpsc::UnboundedSender};
use warule_proto::*;

/// Mutex-Zugriff, der Poisoning ignoriert (ein Panic in einem Thread darf nicht alles andere lahmlegen).
pub trait Lk<T> { fn lk(&self) -> std::sync::MutexGuard<'_, T>; }
impl<T> Lk<T> for Mutex<T> { fn lk(&self) -> std::sync::MutexGuard<'_, T> { self.lock().unwrap_or_else(|e| e.into_inner()) } }

/// Schreibt eine Zeile in die Logdatei (logs/launcher.log); Fehler dabei werden ignoriert.
pub fn log(msg: &str) {
    use std::io::Write;
    let dir = base_dir().join("logs");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("launcher.log")) {
        let _ = writeln!(f, "[{}] {}", now(), msg);
    }
    eprintln!("{msg}");
}

/// Startet eine Dauer-Aufgabe und startet sie bei Panic automatisch neu.
fn supervised<F, Fut>(name: &'static str, f: F)
where F: Fn() -> Fut + Send + Sync + 'static, Fut: std::future::Future<Output = ()> + Send + 'static {
    tauri::async_runtime::spawn(async move {
        loop {
            match tauri::async_runtime::spawn(f()).await {
                Ok(()) => break,
                Err(e) => { log(&format!("Task '{name}' abgestürzt: {e} – Neustart")); tokio::time::sleep(std::time::Duration::from_secs(1)).await; }
            }
        }
    });
}

pub struct AppState {
    pub app: AppHandle,
    pub cfg: Mutex<Config>,
    pub http: reqwest::Client,
    pub refresh_lock: tokio::sync::Mutex<()>,
    pub downloads: Mutex<Vec<downloads::Dl>>,
    pub dl_notify: tokio::sync::Notify,
    pub running: Mutex<HashMap<String, games::RunInfo>>,
    pub saves_busy: Mutex<std::collections::HashSet<String>>,
    pub ws_tx: Mutex<Option<UnboundedSender<WsClient>>>,
    pub presence: Mutex<Option<String>>,
    pub friends: Mutex<Vec<Friend>>,
    pub games_cache: Mutex<Vec<GameMeta>>,
    pub discord: Mutex<Option<discord_rich_presence::DiscordIpcClient>>,
    pub shots: Mutex<Vec<screenshots::Shot>>,
    pub peers: Mutex<Vec<WgPeer>>,
    pub forwarders: Mutex<HashMap<String, forward::Forwarder>>,
    pub shots_busy: std::sync::atomic::AtomicBool,
}
type S<'a> = State<'a, Arc<AppState>>;
type R<T> = Result<T, String>;

#[derive(Serialize)]
struct AppInfo { server_url: Option<String>, logged_in: bool, username: Option<String>, is_admin: bool, os: &'static str, portable: bool, install_dir: String, discord_enabled: bool, share_screenshots: bool, version: &'static str }

fn info(st: &AppState) -> AppInfo {
    let c = st.cfg.lk();
    AppInfo { server_url: c.server_url.clone(), logged_in: c.access_token.is_some(), username: c.username.clone(), is_admin: c.is_admin,
        os: if cfg!(windows) { "windows" } else { "linux" }, portable: portable(), install_dir: c.games_dir().to_string_lossy().into(),
        discord_enabled: c.discord_enabled, share_screenshots: c.share_screenshots, version: env!("CARGO_PKG_VERSION") }
}

#[tauri::command] fn get_state(st: S) -> AppInfo { info(&st) }
#[tauri::command] fn set_server_url(st: S, url: String) -> R<()> {
    let u = url.trim().trim_end_matches('/').to_string();
    if !(u.starts_with("http://") || u.starts_with("https://")) { return Err(crate::config::tr("URL muss mit http:// oder https:// beginnen", "URL must start with http:// or https://")); }
    let mut c = st.cfg.lk();
    if c.server_url.as_deref() != Some(&u) { c.access_token = None; c.refresh_token = None; c.username = None; c.wg = None; }
    c.server_url = Some(u); c.save(); Ok(())
}

fn open_browser(url: &str) -> R<()> {
    #[cfg(target_os = "linux")]
    {
        let mut c = std::process::Command::new("xdg-open");
        games::clean_std(&mut c);
        return c.arg(url).spawn().map(|_| ()).map_err(|e| format!("{}: {e}", crate::config::tr("Browser konnte nicht geöffnet werden", "Could not open the browser")));
    }
    #[cfg(not(target_os = "linux"))]
    open::that(url).map_err(|e| format!("{}: {e}", crate::config::tr("Browser konnte nicht geöffnet werden", "Could not open the browser")))
}

#[tauri::command]
async fn login(st: S<'_>) -> R<AppInfo> {
    let st = st.inner().clone();
    let srv = st.server()?;
    let mut b = [0u8; 48]; rand::rngs::OsRng.fill_bytes(&mut b);
    let verifier = URL_SAFE_NO_PAD.encode(b);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let redirect = format!("http://127.0.0.1:{}/callback", listener.local_addr().unwrap().port());
    let url = format!("{srv}/?client_id={CLIENT_ID}&redirect_uri={}&code_challenge={challenge}", urlencoding::encode(&redirect));
    open_browser(&url)?;
    let code = tokio::time::timeout(std::time::Duration::from_secs(300), async {
        loop {
            let (mut s, _) = listener.accept().await.map_err(|e| e.to_string())?;
            let mut buf = vec![0u8; 4096];
            let n = s.read(&mut buf).await.map_err(|e| e.to_string())?;
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let line = req.lines().next().unwrap_or("");
            let code = line.split_whitespace().nth(1).and_then(|p| p.split_once('?')).and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("code=")).map(String::from));
            let body = format!("<html><head><meta charset='utf-8'></head><body style='background:#07090f;color:#e6ebf7;font-family:sans-serif;text-align:center;padding-top:20vh'><h2>{}</h2><p>{}</p></body></html>",
                config::tr("Angemeldet", "Signed in"),
                config::tr("Du kannst dieses Fenster schließen und zum Warule Game Launcher zurückkehren.", "You can close this window and return to the Warule Game Launcher."));
            let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).as_bytes()).await;
            if let Some(c) = code { return Ok::<String, String>(c); }
        }
    }).await.map_err(|_| "Anmeldung abgelaufen".to_string())??;
    let r = st.http.post(format!("{srv}/oauth/token")).json(&serde_json::json!({"grant_type":"authorization_code","code":code,"code_verifier":verifier,"redirect_uri":redirect})).send().await.map_err(|e| e.to_string())?;
    if !r.status().is_success() { return Err(crate::config::tr("Anmeldung fehlgeschlagen", "Sign-in failed")); }
    let t: TokenResponse = r.json().await.map_err(|e| e.to_string())?;
    st.store_tokens(&t);
    tokio::spawn(wg::ensure(st.clone()));
    Ok(info(&st))
}
#[tauri::command]
async fn logout(st: S<'_>) -> R<()> {
    let st = st.inner().clone();
    let (srv, tok) = { let c = st.cfg.lk(); (c.server_url.clone(), c.access_token.clone()) };
    if let (Some(s), Some(t)) = (srv, tok) { let _ = st.http.post(format!("{s}/oauth/revoke")).json(&serde_json::json!({"token": t})).send().await; }
    st.clear_session();
    invite::clear_invites();
    Ok(())
}
#[tauri::command] fn set_install_dir(st: S, path: String) -> R<()> {
    if !st.cfg.lk().installed.is_empty() { return Err(crate::config::tr("Es sind bereits Spiele installiert – bitte zuerst deinstallieren", "Games are already installed – please uninstall them first")); }
    let mut c = st.cfg.lk(); c.install_dir = Some(path); c.save(); Ok(())
}
#[tauri::command] fn set_discord_enabled(st: S, enabled: bool) { let mut c = st.cfg.lk(); c.discord_enabled = enabled; c.save(); }

#[tauri::command] async fn list_games(st: S<'_>) -> R<Vec<GameMeta>> { st.games().await }
#[tauri::command] async fn game_stats(st: S<'_>, id: String) -> R<GameStats> { st.get(&format!("/api/games/{}/stats", enc(&id))).await }
#[tauri::command] async fn wishlist(st: S<'_>) -> R<Vec<String>> { st.get("/api/wishlist").await }
#[tauri::command] async fn wishlist_add(st: S<'_>, id: String) -> R<()> { st.simple(Method::PUT, &format!("/api/wishlist/{}", enc(&id))).await }
#[tauri::command] async fn wishlist_remove(st: S<'_>, id: String) -> R<()> { st.simple(Method::DELETE, &format!("/api/wishlist/{}", enc(&id))).await }
#[tauri::command] async fn wishlist_friends(st: S<'_>, id: String) -> R<Vec<String>> { st.get(&format!("/api/wishlist/{}/friends", enc(&id))).await }
fn enc(s: &str) -> String { urlencoding::encode(s).into_owned() }

#[tauri::command] fn set_share_screenshots(st: S, enabled: bool) { let mut c = st.cfg.lk(); c.share_screenshots = enabled; c.save(); }
#[tauri::command] fn list_screenshots(st: S, game: Option<String>) -> Vec<screenshots::Shot> { screenshots::list(&st, game) }
#[tauri::command] async fn take_screenshot(st: S<'_>, id: String) -> R<()> { screenshots::take(st.inner(), &id).await.map(|_| ()) }
#[tauri::command] async fn delete_screenshot(st: S<'_>, id: String, delete_original: bool) -> R<()> { screenshots::delete(&st, &id, delete_original).await }
#[tauri::command] fn open_screenshot(st: S, id: String) -> R<()> { screenshots::open_original(&st, &id) }
#[tauri::command] async fn shared_screenshots(st: S<'_>, game: Option<String>) -> R<Vec<ScreenshotInfo>> {
    let q = game.map(|g| format!("?game={}", enc(&g))).unwrap_or_default();
    st.get(&format!("/api/screenshots{q}")).await
}
#[tauri::command] async fn screenshot_image(st: S<'_>, id: i64) -> R<String> { screenshots::fetch_image(&st, id).await }
#[tauri::command] async fn game_activity(st: S<'_>, id: String) -> R<Vec<ActivityItem>> { st.get(&format!("/api/games/{}/activity", enc(&id))).await }

/// Belegter Speicher je installiertem Hauptspiel (Bytes, rekursiv; DLCs liegen im Spielordner).
#[tauri::command] async fn installed_sizes(st: S<'_>) -> R<HashMap<String, u64>> {
    let dirs: Vec<(String, String)> = st.cfg.lk().installed.iter().filter(|g| g.dependency.is_none()).map(|g| (g.id.clone(), g.path.clone())).collect();
    tokio::task::spawn_blocking(move || dirs.into_iter().map(|(id, p)| {
        let n = walkdir::WalkDir::new(&p).into_iter().filter_map(|e| e.ok()).filter_map(|e| e.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum();
        (id, n)
    }).collect()).await.map_err(|e| e.to_string())
}
#[tauri::command] fn list_installed(st: S) -> Vec<games::InstalledGame> { st.list_installed() }
#[tauri::command] async fn install_game(st: S<'_>, id: String) -> R<()> { games::install(st.inner(), &id).await }
#[tauri::command] fn uninstall_game(st: S, id: String) -> R<()> { games::uninstall(&st, &id) }
#[tauri::command] fn invite_send(st: S<'_>, user_id: i64) -> R<()> { invite::send(st.inner(), user_id) }
#[tauri::command] async fn invite_accept(st: S<'_>, id: u64, replace: Option<bool>) -> R<&'static str> { invite::accept(st.inner(), id, replace.unwrap_or(false)).await }
#[tauri::command] fn invite_dismiss(id: u64) { invite::dismiss(id) }
#[tauri::command] fn invite_list() -> Vec<invite::Incoming> { invite::list() }
#[tauri::command] fn invite_ready() -> bool { invite::ready() }
#[tauri::command] async fn launch_game(st: S<'_>, id: String, replace: Option<bool>) -> R<()> { games::launch(st.inner(), &id, replace.unwrap_or(false)).await }
/// Linux: ist ein Proton-Runner installiert? (Windows: immer true)
#[tauri::command] fn set_lang(lang: String) { config::set_lang(&lang); }
#[tauri::command] fn proton_ready(st: S) -> bool { !cfg!(target_os = "linux") || games::runner_name(&st).is_some() }
#[tauri::command] async fn kill_game(st: S<'_>, id: String) -> R<()> { games::kill(st.inner(), &id).await }
#[tauri::command] async fn save_status(st: S<'_>, id: String) -> R<games::SaveStatus> { Ok(games::save_status(st.inner(), &id).await) }
#[tauri::command] fn running_games(st: S) -> Vec<String> { st.running.lk().keys().cloned().collect() }

#[tauri::command] fn list_downloads(st: S) -> Vec<downloads::DownloadItem> { st.dl_items() }
#[tauri::command] fn pause_download(st: S, id: String) { st.dl_pause(&id) }
#[tauri::command] fn resume_download(st: S, id: String) { st.dl_resume(&id) }
#[tauri::command] fn cancel_download(st: S, id: String) { st.dl_cancel(&id) }

#[tauri::command] async fn friends(st: S<'_>) -> R<Vec<Friend>> {
    let cached = st.friends.lk().clone();
    if !cached.is_empty() { return Ok(cached); }
    let f: Vec<Friend> = st.get("/api/friends").await?;
    *st.friends.lk() = f.clone(); Ok(f)
}
#[tauri::command] async fn friend_requests(st: S<'_>) -> R<Vec<FriendRequest>> { st.get("/api/friends/requests").await }
#[tauri::command] async fn friend_add(st: S<'_>, username: String) -> R<()> { st.simple(Method::POST, &format!("/api/friends/add/{}", enc(&username))).await }
#[tauri::command] async fn friend_accept(st: S<'_>, user_id: i64) -> R<()> { st.simple(Method::POST, &format!("/api/friends/accept/{user_id}")).await }
#[tauri::command] async fn friend_remove(st: S<'_>, user_id: i64) -> R<()> { st.simple(Method::DELETE, &format!("/api/friends/{user_id}")).await }
#[tauri::command] async fn friend_games(st: S<'_>, user_id: i64) -> R<Vec<(String, i64)>> { st.get(&format!("/api/friends/{user_id}/games")).await }
#[tauri::command] fn send_chat(st: S, to: i64, text: String) -> R<()> {
    st.ws_tx.lk().as_ref().ok_or_else(|| crate::config::tr("Nicht verbunden", "Not connected"))?.send(WsClient::Chat { to, text }).map_err(|e| e.to_string())
}

#[tauri::command] async fn list_runners(st: S<'_>) -> R<runners::RunnersInfo> { Ok(runners::list(st.inner()).await) }
#[tauri::command] async fn install_runner(st: S<'_>, name: String, url: String) -> R<()> { runners::install(st.inner(), &name, &url).await }
#[tauri::command] fn remove_runner(st: S, name: String) -> R<()> { runners::remove(&st, &name) }
#[tauri::command] fn set_default_runner(st: S, name: String) -> R<()> {
    if !safe_component(&name) { return Err(crate::config::tr("ungültig", "Invalid")); }
    let mut c = st.cfg.lk(); c.default_runner = Some(name); c.save(); Ok(())
}

/// Einstieg für den Namespace-Helfer (`warule --ns-helper -- <spiel>`).
pub fn ns_helper(args: Vec<String>) -> ! { netns::helper_main(args) }

#[derive(Serialize)]
struct FriendAddr { user_id: i64, username: String, vpn_ip: String, local_ip: Option<String> }
/// Adressen, unter denen Freunde erreichbar sind (VPN-Adresse; ohne Namespace zusätzlich die lokale Weiterleitungs-Adresse).
#[tauri::command] async fn friend_addresses(st: S<'_>) -> R<Vec<FriendAddr>> {
    Ok(wg::refresh_peers(&st).await.into_iter().map(|p| FriendAddr { local_ip: forward::loopback_for(&p.ip), user_id: p.user_id, username: p.username, vpn_ip: p.ip }).collect())
}
#[tauri::command] fn net_status() -> netns::NetStatus { netns::status() }

pub fn run() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    std::panic::set_hook(Box::new(|info| log(&format!("PANIC: {info}"))));
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().with_handler(|app, _sc, ev| {
            if ev.state() != tauri_plugin_global_shortcut::ShortcutState::Pressed { return; }
            let st = app.state::<Arc<AppState>>().inner().clone();
            let id = st.running.lk().keys().next().cloned();
            if let Some(id) = id {
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = screenshots::take(&st, &id).await {
                        log(&format!("Screenshot fehlgeschlagen: {e}"));
                        let _ = st.app.emit("screenshot-error", e);
                    }
                });
            }
        }).build())
        .setup(|app| {
            let st = Arc::new(AppState {
                app: app.handle().clone(), cfg: Mutex::new(Config::load()),
                http: reqwest::Client::builder().user_agent("warule-launcher").connect_timeout(std::time::Duration::from_secs(15)).build().unwrap(),
                refresh_lock: Default::default(), downloads: Default::default(), dl_notify: Default::default(), running: Default::default(), saves_busy: Default::default(),
                ws_tx: Default::default(), presence: Default::default(), friends: Default::default(), games_cache: Default::default(), discord: Default::default(),
                shots: Mutex::new(screenshots::load_index()), peers: Default::default(), forwarders: Default::default(), shots_busy: Default::default(),
            });
            let _ = std::fs::create_dir_all(screenshots::dir());
            let _ = app.asset_protocol_scope().allow_directory(screenshots::dir(), true);
            app.manage(st.clone());
            invite::init(app.handle().clone());
            { let s = st.clone(); supervised("downloads", move || downloads::worker(s.clone())); }
            { let s = st.clone(); supervised("websocket", move || social::ws_loop(s.clone())); }
            tauri::async_runtime::spawn(wg::ensure(st.clone()));
            // Stürzt der WebKit-Prozess ab (z.B. Medien-Plugin fehlt), Seite neu laden statt das Programm zu beenden.
            #[cfg(target_os = "linux")]
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.with_webview(|wv| {
                    use webkit2gtk::WebViewExt;
                    wv.inner().connect_web_process_terminated(|v, reason| {
                        log(&format!("WebKit-Prozess beendet ({reason:?}) – lade Oberfläche neu"));
                        v.reload();
                    });
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_state, net_status, friend_addresses, installed_sizes, set_lang, proton_ready, kill_game, save_status, set_server_url, login, logout, set_install_dir, set_discord_enabled, list_games, game_stats,
            wishlist, wishlist_add, wishlist_remove, wishlist_friends, list_installed, install_game, uninstall_game, launch_game, invite_send, invite_accept, invite_dismiss, invite_list, invite_ready, running_games,
            list_downloads, pause_download, resume_download, cancel_download, friends, friend_requests, friend_add, friend_accept, friend_remove,
            friend_games, send_chat, set_share_screenshots, list_screenshots, take_screenshot, delete_screenshot, open_screenshot, shared_screenshots, screenshot_image, game_activity, list_runners, install_runner, remove_runner, set_default_runner
        ])
        .build(tauri::generate_context!())
        .expect("Tauri-Start fehlgeschlagen")
        .run(|app, ev| {
            if let tauri::RunEvent::Exit = ev {
                // Tunnel wird bewusst nur beim Abmelden getrennt.
                let _ = app;
            }
        });
}
