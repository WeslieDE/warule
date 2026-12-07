use crate::Lk;
use crate::{config::*, downloads::{extract_zip, Job}, AppState};
use serde::Serialize;
use std::{path::{Path, PathBuf}, process::Stdio, sync::Arc};
use tauri::Emitter;
use warule_proto::{GameKind, GameMeta, PlaytimeReport};

#[derive(Serialize)]
pub struct InstalledGame { pub id: String, pub version: String, pub installed_at: i64, pub path: String, pub dlcs: Vec<String>, pub playtime_seconds: i64, pub last_played: Option<i64> }

/// Umgebungsvariablen für Kindprozesse bereinigen: Im AppImage zeigen PYTHONHOME, LD_LIBRARY_PATH, GST_* usw. auf den
/// Mount des AppImage und würden System-Programme (umu-run/Python, Proton, xdg-open) zerschießen.
pub fn env_fixups() -> Vec<(String, Option<String>)> {
    let Ok(appdir) = std::env::var("APPDIR") else { return vec![] };
    let mut out = vec![];
    for k in ["APPDIR", "APPIMAGE", "ARGV0", "OWD", "PYTHONHOME", "PYTHONPATH", "PERLLIB", "LD_PRELOAD"] {
        if std::env::var_os(k).is_some() { out.push((k.to_string(), None)); }
    }
    for (k, v) in std::env::vars() {
        if out.iter().any(|(x, _)| *x == k) || !v.contains(&appdir) { continue; }
        let kept: Vec<&str> = v.split(':').filter(|p| !p.contains(&appdir) && !p.is_empty()).collect();
        out.push((k, if kept.is_empty() { None } else { Some(kept.join(":")) }));
    }
    out
}
pub fn clean_tokio(c: &mut tokio::process::Command) {
    for (k, v) in env_fixups() { match v { Some(v) => { c.env(k, v); } None => { c.env_remove(k); } } }
}
pub fn clean_std(c: &mut std::process::Command) {
    for (k, v) in env_fixups() { match v { Some(v) => { c.env(k, v); } None => { c.env_remove(k); } } }
}

pub struct RunInfo { pub pid: u32, pub killed: bool }

#[derive(Serialize)]
pub struct SaveStatus { pub state: String, pub updated_at: Option<i64>, pub size: Option<u64> }

pub const IS_LINUX: bool = cfg!(target_os = "linux");

impl AppState {
    /// Spieleliste vom Server, ergänzt um alle installierten Spiele, die der Server nicht (mehr) kennt – aus dem lokalen Zwischenspeicher.
    pub async fn games(&self) -> Result<Vec<GameMeta>, String> {
        let (base, online) = match self.get::<Vec<GameMeta>>("/api/games").await {
            Ok(g) => (g, true),
            Err(e) => { let c = self.games_cache.lk().clone(); if c.is_empty() && self.cfg.lk().installed.is_empty() { return Err(e); } (c.into_iter().filter(|m| !m.removed).collect(), false) }
        };
        let merged = {
            let mut cfg = self.cfg.lk();
            let mut changed = false;
            if online {
                for i in cfg.installed.iter_mut() {
                    if let Some(m) = base.iter().find(|m| m.id == i.id) {
                        if i.meta.as_ref().map(|o| serde_json::to_string(o).ok() != serde_json::to_string(m).ok()).unwrap_or(true) { i.meta = Some(m.clone()); changed = true; }
                    }
                }
                if changed { cfg.save(); }
            }
            let mut out = base;
            for i in cfg.installed.iter() {
                if out.iter().any(|m| m.id == i.id) { continue; }
                let mut m = i.meta.clone().unwrap_or_else(|| fallback_meta(i));
                m.removed = online;
                out.push(m);
            }
            out
        };
        *self.games_cache.lk() = merged.clone();
        Ok(merged)
    }
    pub fn list_installed(&self) -> Vec<InstalledGame> {
        let c = self.cfg.lk();
        c.installed.iter().filter(|g| g.dependency.is_none()).map(|g| InstalledGame {
            id: g.id.clone(), version: g.version.clone(), installed_at: g.installed_at, path: g.path.clone(),
            dlcs: c.installed.iter().filter(|d| d.dependency.as_deref() == Some(&g.id)).map(|d| d.id.clone()).collect(),
            playtime_seconds: c.playtime.get(&g.id).copied().unwrap_or(0), last_played: c.last_played.get(&g.id).copied(),
        }).collect()
    }
}

/// Notbehelf für Spiele, die vor dem Zwischenspeicher installiert wurden: Metadaten aus dem Installationseintrag.
fn fallback_meta(i: &Installed) -> GameMeta {
    GameMeta {
        id: i.id.clone(), name: i.name.clone(), description: String::new(),
        kind: if i.dependency.is_some() { GameKind::Dlc } else { GameKind::Game }, dependency: i.dependency.clone(),
        save_path: i.save_path.clone(), screenshot_paths: i.screenshot_paths.clone(), net_ports: vec![], removed: false,
        windows: !(i.native && IS_LINUX), linux: i.native && IS_LINUX, exe_windows: i.exe.clone(), exe_linux: i.exe.clone(),
        install_subdir: String::new(), version: i.version.clone(), background_url: None, icon_url: None, trailer_url: None, screenshots: vec![],
        download_windows: None, download_linux: None, size_windows: 0, size_linux: 0, sha256_windows: String::new(), sha256_linux: String::new(),
    }
}

fn pick_build(m: &GameMeta) -> Result<(String, String, bool), String> {
    // (url, sha, native)
    if IS_LINUX {
        if let Some(u) = &m.download_linux { return Ok((u.clone(), m.sha256_linux.clone(), true)); }
        if let Some(u) = &m.download_windows { return Ok((u.clone(), m.sha256_windows.clone(), false)); }
    } else if let Some(u) = &m.download_windows { return Ok((u.clone(), m.sha256_windows.clone(), false)); }
    Err(crate::config::tr("Für dieses System ist keine Version verfügbar", "No version is available for this system"))
}

pub async fn install(st: &Arc<AppState>, id: &str) -> Result<(), String> {
    let games = st.games().await?;
    let meta = games.iter().find(|g| g.id == id).cloned().ok_or_else(|| crate::config::tr("Spiel nicht gefunden", "Game not found"))?;
    if !safe_component(&meta.id) { return Err(crate::config::tr("ungültige GameID", "Invalid game ID")); }
    let base = st.cfg.lk().games_dir();
    let target = match (&meta.kind, &meta.dependency) {
        (GameKind::Dlc, Some(dep)) => {
            if !safe_component(dep) { return Err(crate::config::tr("ungültige Abhängigkeit", "Invalid dependency")); }
            let installed = st.cfg.lk().installed.iter().any(|g| &g.id == dep);
            let queued = st.downloads.lk().iter().any(|d| &d.id == dep && !matches!(d.state, crate::downloads::DlState::Error | crate::downloads::DlState::Cancelled));
            if !installed && !queued { Box::pin(install(st, dep)).await?; }
            let sub: PathBuf = meta.install_subdir.split('/').filter(|s| !s.is_empty() && *s != "." && *s != ".." ).collect();
            base.join(dep).join(sub)
        }
        _ => base.join(&meta.id),
    };
    let (url, sha, native) = pick_build(&meta)?;
    st.enqueue(meta.id.clone(), meta.name.clone(), Job::Game { meta, url, sha, target, native });
    Ok(())
}

pub async fn finish_install(st: &Arc<AppState>, meta: &GameMeta, target: &Path, native: bool) -> Result<(), String> {
    let script = target.join("install.cmd");
    if script.exists() {
        if cfg!(windows) { run_hidden_cmd(&script, target).await; }
        else if !native {
            if let Err(e) = run_proton(st, &meta.id, "cmd.exe", &["/c", "install.cmd"], target).await { tracing::warn!("install.cmd: {e}"); }
        }
    }
    let mut c = st.cfg.lk();
    c.installed.retain(|g| g.id != meta.id);
    c.installed.push(Installed {
        id: meta.id.clone(), name: meta.name.clone(), version: meta.version.clone(), installed_at: now(),
        path: target.to_string_lossy().into(), dependency: if meta.kind == GameKind::Dlc { meta.dependency.clone() } else { None },
        native, exe: if native && IS_LINUX { meta.exe_linux.clone() } else { meta.exe_windows.clone() }, save_path: meta.save_path.clone(), screenshot_paths: meta.screenshot_paths.clone(), meta: Some(meta.clone()),
    });
    c.save();
    Ok(())
}

async fn run_hidden_cmd(script: &Path, cwd: &Path) {
    let mut c = tokio::process::Command::new("cmd");
    c.args(["/c"]).arg(script).current_dir(cwd);
    #[cfg(windows)] { use std::os::windows::process::CommandExt; c.creation_flags(0x08000000); }
    let _ = c.status().await;
}

pub fn uninstall(st: &AppState, id: &str) -> Result<(), String> {
    let mut c = st.cfg.lk();
    let Some(g) = c.installed.iter().find(|g| g.id == id).cloned() else { return Err(crate::config::tr("nicht installiert", "Not installed")) };
    if st.running.lk().contains_key(id) { return Err(crate::config::tr("Spiel läuft noch", "The game is still running")); }
    let mut remove = vec![g.clone()];
    if g.dependency.is_none() { remove.extend(c.installed.iter().filter(|d| d.dependency.as_deref() == Some(id)).cloned()); }
    let games_dir = c.games_dir();
    for r in &remove {
        let p = PathBuf::from(&r.path);
        // nur innerhalb des Installationsordners löschen
        if p.starts_with(&games_dir) && p != games_dir { let _ = std::fs::remove_dir_all(&p); }
    }
    let ids: Vec<String> = remove.iter().map(|r| r.id.clone()).collect();
    c.installed.retain(|x| !ids.contains(&x.id));
    c.save();
    drop(c);
    let _ = st.app.emit("games-changed", ());
    Ok(())
}

// ---------- Savegames ----------
fn save_dir(st: &AppState, g: &Installed) -> Option<PathBuf> {
    if g.save_path.trim().is_empty() { return None; }
    let sp = g.save_path.replace('\\', "/");
    let game_dir = PathBuf::from(&g.path);
    if sp.contains("%") || sp.starts_with('~') || sp.starts_with('/') || sp.chars().nth(1) == Some(':') {
        let home = dirs::home_dir()?;
        let appdata = if cfg!(windows) { dirs::config_dir()? } else { prefix_dir(&g.id).join("pfx/drive_c/users/steamuser/AppData/Roaming") };
        let local = if cfg!(windows) { dirs::data_local_dir()? } else { prefix_dir(&g.id).join("pfx/drive_c/users/steamuser/AppData/Local") };
        let docs = if cfg!(windows) { dirs::document_dir()? } else { prefix_dir(&g.id).join("pfx/drive_c/users/steamuser/Documents") };
        let mut s = sp.clone();
        for (k, v) in [("%APPDATA%", &appdata), ("%LOCALAPPDATA%", &local), ("%DOCUMENTS%", &docs), ("%USERPROFILE%", &home), ("~", &home)] {
            if let Some(rest) = s.strip_prefix(k) { s = format!("{}{}", v.to_string_lossy(), rest); break; }
        }
        let p = PathBuf::from(s);
        if p.components().any(|c| matches!(c, std::path::Component::ParentDir)) { return None; }
        let _ = st; return Some(p);
    }
    let rel: PathBuf = sp.split('/').filter(|s| !s.is_empty() && *s != "." && *s != "..").collect();
    Some(game_dir.join(rel))
}
fn prefix_dir(id: &str) -> PathBuf { prefixes_dir().join(id) }

fn dir_hash(dir: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let mut files: Vec<_> = walkdir::WalkDir::new(dir).into_iter().flatten().filter(|e| e.file_type().is_file()).map(|e| e.into_path()).collect();
    if files.is_empty() { return None; }
    files.sort();
    let mut h = Sha256::new();
    for f in files {
        h.update(f.strip_prefix(dir).unwrap().to_string_lossy().as_bytes());
        h.update(std::fs::read(&f).ok()?);
    }
    Some(hex::encode(h.finalize()))
}
fn newest_mtime(dir: &Path) -> i64 {
    walkdir::WalkDir::new(dir).into_iter().flatten().filter_map(|e| e.metadata().ok()).filter_map(|m| m.modified().ok())
        .filter_map(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).max().unwrap_or(0)
}

async fn sync_down(st: &Arc<AppState>, g: &Installed) {
    let Some(dir) = save_dir(st, g) else { return };
    let info: Option<warule_proto::SaveInfo> = st.get(&format!("/api/saves/{}", g.id)).await.ok().flatten();
    let Some(info) = info else { return };
    let known = st.cfg.lk().save_hash.get(&g.id).cloned();
    if known.as_deref() == Some(&info.hash) { return; }
    if dir.exists() && newest_mtime(&dir) > info.updated_at { return; } // lokal neuer
    let id = g.id.clone();
    let Ok(r) = st.send(move |c, s| c.get(format!("{s}/api/saves/{id}/archive"))).await else { return };
    let Ok(bytes) = r.bytes().await else { return };
    let tmp = downloads_dir().join(format!("save-{}.zip", g.id));
    let _ = std::fs::create_dir_all(downloads_dir());
    if std::fs::write(&tmp, &bytes).is_err() { return; }
    let (t, d) = (tmp.clone(), dir.clone());
    let ok = tokio::task::spawn_blocking(move || extract_zip(&t, &d)).await.map(|r| r.is_ok()).unwrap_or(false);
    let _ = std::fs::remove_file(&tmp);
    if ok {
        let mut c = st.cfg.lk();
        if let Some(h) = dir_hash(&dir) { c.save_hash.insert(format!("{}#dir", g.id), format!("dir:{h}")); }
        c.save_hash.insert(g.id.clone(), info.hash);
        c.save();
    }
}

fn zip_dir(dir: &Path) -> Result<Vec<u8>, String> {
    use std::io::Write;
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut buf);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for e in walkdir::WalkDir::new(dir).into_iter().flatten().filter(|e| e.file_type().is_file()) {
        let rel = e.path().strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
        z.start_file(rel, opt).map_err(|e| e.to_string())?;
        z.write_all(&std::fs::read(e.path()).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    }
    z.finish().map_err(|e| e.to_string())?;
    Ok(buf.into_inner())
}

async fn sync_up(st: &Arc<AppState>, g: &Installed) {
    let Some(dir) = save_dir(st, g) else { return };
    if !dir.exists() { return; }
    let d2 = dir.clone();
    let Ok(Some(h)) = tokio::task::spawn_blocking(move || dir_hash(&d2)).await else { return };
    let marker = format!("dir:{h}");
    if st.cfg.lk().save_hash.get(&format!("{}#dir", g.id)) == Some(&marker) { return; }
    let d3 = dir.clone();
    let Ok(Ok(data)) = tokio::task::spawn_blocking(move || zip_dir(&d3)).await else { return };
    let id = g.id.clone();
    let res = st.send(move |c, s| c.put(format!("{s}/api/saves/{id}/archive")).body(data.clone())).await;
    if let Ok(r) = res {
        if let Ok(info) = r.json::<warule_proto::SaveInfo>().await {
            let mut c = st.cfg.lk();
            c.save_hash.insert(g.id.clone(), info.hash);
            c.save_hash.insert(format!("{}#dir", g.id), marker);
            c.save();
        }
    }
}

// ---------- Starten ----------
pub fn runner_name(st: &AppState) -> Option<String> {
    let installed = crate::runners::installed();
    let def = st.cfg.lk().default_runner.clone();
    def.filter(|d| installed.contains(d)).or_else(|| installed.into_iter().next())
}
fn runner_path(st: &AppState) -> Result<PathBuf, String> {
    let name = runner_name(st).ok_or_else(|| crate::config::tr("Kein Proton-Runner installiert – bitte im Runner-Manager einen installieren", "No Proton runner installed – please install one in the runner manager"))?;
    if !safe_component(&name) { return Err(crate::config::tr("ungültiger Runner", "Invalid runner")); }
    Ok(runners_dir().join(name))
}

async fn proton_command(st: &AppState, id: &str, exe: &str, args: &[&str], cwd: &Path) -> Result<tokio::process::Command, String> {
    let runner = runner_path(st)?;
    let prefix = prefix_dir(id);
    tokio::fs::create_dir_all(&prefix).await.map_err(|e| e.to_string())?;
    let mut c = if which("umu-run") {
        let mut c = tokio::process::Command::new("umu-run");
        c.env("PROTONPATH", &runner).env("WINEPREFIX", prefix.join("pfx")).env("GAMEID", "umu-0");
        c
    } else {
        let mut c = tokio::process::Command::new(runner.join("proton"));
        c.arg("run");
        c
    };
    clean_tokio(&mut c);
    c.arg(exe).args(args).current_dir(cwd)
        .env("STEAM_COMPAT_DATA_PATH", &prefix).env("STEAM_COMPAT_CLIENT_INSTALL_PATH", steam_root())
        .env("STEAM_COMPAT_INSTALL_PATH", cwd).env("STEAM_COMPAT_APP_ID", "0").env("SteamAppId", "0")
        .env("WINEDLLOVERRIDES", "lsteamclient=d");
    Ok(c)
}
fn steam_root() -> PathBuf {
    let h = dirs::home_dir().unwrap_or_default();
    [h.join(".local/share/Steam"), h.join(".steam/steam")].into_iter().find(|p| p.exists()).unwrap_or_else(base_dir)
}
fn which(n: &str) -> bool { std::env::var_os("PATH").map(|p| std::env::split_paths(&p).any(|d| d.join(n).is_file())).unwrap_or(false) }

async fn run_proton(st: &AppState, id: &str, exe: &str, args: &[&str], cwd: &Path) -> Result<(), String> {
    let mut c = proton_command(st, id, exe, args, cwd).await?;
    c.status().await.map_err(|e| e.to_string())?;
    Ok(())
}

/// Tunnel nur für Spiele, die Netzwerk-Ports angegeben haben.
fn netns_wanted(st: &AppState, g: &Installed) -> bool {
    st.games_cache.lk().iter().find(|m| m.id == g.id).map(|m| !m.net_ports.is_empty()).unwrap_or(false) || crate::steamemu::has_lib(&PathBuf::from(&g.path))
}

pub async fn launch(st: &Arc<AppState>, id: &str, replace: bool) -> Result<(), String> { launch_with(st, id, &[], replace).await }

/// Startet das Spiel mit zusätzlichen Startargumenten (z.B. `+connect_lobby <id>` bei angenommener Einladung).
/// `replace`: ein anderes laufendes Spiel wird dafür beendet (es läuft nur eins gleichzeitig – gbe nutzt einen festen Port).
/// Ohne `replace` kommt der Fehler `OTHER_RUNNING:<GameID>`, damit die Oberfläche vorher nachfragen kann.
pub async fn launch_with(st: &Arc<AppState>, id: &str, extra: &[String], replace: bool) -> Result<(), String> {
    let others: Vec<String> = st.running.lk().keys().filter(|k| k.as_str() != id).cloned().collect();
    if !others.is_empty() {
        if !replace { return Err(format!("OTHER_RUNNING:{}", others[0])); }
        for o in &others { let _ = kill(st, o).await; }
        for _ in 0..200 {
            if !st.running.lk().keys().any(|k| k.as_str() != id) { break; }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        if st.running.lk().keys().any(|k| k.as_str() != id) { return Err(crate::config::tr("Das laufende Spiel konnte nicht beendet werden", "The running game could not be closed")); }
    }
    let g = st.cfg.lk().installed.iter().find(|g| g.id == id && g.dependency.is_none()).cloned().ok_or_else(|| crate::config::tr("Spiel ist nicht installiert", "The game is not installed"))?;
    if st.running.lk().contains_key(id) { return Err(crate::config::tr("Spiel läuft bereits", "The game is already running")); }
    let dir = PathBuf::from(&g.path);
    let exe_rel: PathBuf = g.exe.replace('\\', "/").split('/').filter(|s| !s.is_empty() && *s != ".." && *s != ".").collect();
    let exe = dir.join(&exe_rel);
    if !exe.is_file() { return Err(format!("{}: {}", crate::config::tr("Startdatei nicht gefunden", "Executable not found"), exe_rel.display())); }
    let cmd = if IS_LINUX && !g.native {
        let a: Vec<&str> = extra.iter().map(|s| s.as_str()).collect();
        proton_command(st, id, &exe.to_string_lossy(), &a, &dir).await?
    } else {
        #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; let _ = std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)); }
        let mut c = tokio::process::Command::new(&exe); clean_tokio(&mut c); c.current_dir(&dir); c.args(extra); c
    };
    let wanted = netns_wanted(st, &g);
    let steam_app = crate::steamemu::app_id(&g.id);
    let mut cmd = cmd;
    cmd.env("SteamAppId", steam_app.to_string()).env("SteamGameId", steam_app.to_string());
    let (mut cmd, in_ns) = if wanted { crate::netns::wrap(st, cmd).await } else { (cmd, false) };
    busy(st, &g.id, true);
    sync_down(st, &g).await;
    busy(st, &g.id, false);
    let emu = crate::steamemu::prepare(st, &dir, steam_app, in_ns).await > 0;
    let log_path = base_dir().join("logs").join(format!("game-{}.log", g.id));
    let _ = std::fs::create_dir_all(log_path.parent().unwrap());
    let log_out = std::fs::File::create(&log_path).map_err(|e| format!("{}: {e}", crate::config::tr("Logdatei", "Log file")))?;
    let log_err = log_out.try_clone().map_err(|e| e.to_string())?;
    if in_ns && emu { if let Some(p) = crate::invite::start_ns() { cmd.env("WARULE_INVITE_SOCK", p); } }
    cmd.stdin(Stdio::null()).stdout(Stdio::from(log_out)).stderr(Stdio::from(log_err));
    #[cfg(unix)] cmd.process_group(0); // eigene Prozessgruppe, damit "Spiel beenden" den ganzen Baum trifft
    let mut child = cmd.spawn().map_err(|e| {
        crate::invite::stop();
        let how = if IS_LINUX && !g.native { "Proton/umu-run konnte nicht gestartet werden" } else { "Start fehlgeschlagen" };
        format!("{how}: {e}")
    })?;
    st.running.lk().insert(id.to_string(), RunInfo { pid: child.id().unwrap_or(0), killed: false });
    { let mut c = st.cfg.lk(); c.last_played.insert(g.id.clone(), now()); c.save(); }
    st.pause_all_for_game();
    st.set_presence(Some(id.to_string()), Some(g.name.clone()));
    crate::screenshots::on_start(st, id);
    if wanted && !in_ns { crate::forward::on_start(st, id).await; if emu { crate::invite::start_udp(); } }
    if emu { crate::invite::start_sync(st.clone(), id.to_string()); }
    let _ = st.app.emit("games-changed", ());
    let st2 = st.clone();
    tokio::spawn(async move {
        let started = std::time::Instant::now();
        let status = child.wait().await;
        let secs = started.elapsed().as_secs() as i64;
        // Schnell und mit Fehlercode beendet = Start fehlgeschlagen -> Meldung mit letzter Ausgabe
        let killed = st2.running.lk().get(&g.id).map(|r| r.killed).unwrap_or(false);
        let failed = !killed && match &status { Ok(s) => !s.success() && secs < 60, Err(_) => true };
        if failed {
            let tail: Vec<String> = std::fs::read_to_string(&log_path).unwrap_or_default().lines().rev().take(12).map(String::from).collect::<Vec<_>>().into_iter().rev().collect();
            let how = match &status { Ok(s) => s.code().map(|c| format!("{} {c}", crate::config::tr("Exit-Code", "exit code"))).unwrap_or_else(|| crate::config::tr("durch Signal beendet", "terminated by signal")), Err(e) => e.to_string() };
            let via = if IS_LINUX && !g.native { " (Proton)" } else { "" };
            let msg = if crate::config::is_de() { format!("{} wurde sofort beendet{via}: {how}.", g.name) } else { format!("{} exited immediately{via}: {how}.", g.name) };
            crate::log(&format!("{msg}\n{}", tail.join("\n")));
            let _ = st2.app.emit("game-error", serde_json::json!({"id": g.id, "name": g.name, "message": msg, "log": tail.join("\n"), "log_path": log_path.to_string_lossy()}));
        }
        st2.running.lk().remove(&g.id);
        st2.forwarders.lk().remove(&g.id);
        crate::invite::stop();
        crate::steamemu::restore(&PathBuf::from(&g.path));
        crate::screenshots::on_stop(&st2);
        busy(&st2, &g.id, true);
        sync_up(&st2, &g).await;
        busy(&st2, &g.id, false);
        {
            let mut c = st2.cfg.lk();
            *c.playtime.entry(g.id.clone()).or_insert(0) += secs;
            if secs > 0 { c.pending_playtime.push((g.id.clone(), secs)); }
            c.save();
        }
        st2.flush_playtime().await;
        let empty = st2.running.lk().is_empty();
        if empty { st2.set_presence(None, None); st2.resume_auto_paused(); }
        let _ = st2.app.emit("games-changed", ());
    });
    Ok(())
}

impl AppState {
    pub async fn flush_playtime(&self) {
        let pending = self.cfg.lk().pending_playtime.clone();
        let mut left = vec![];
        for (g, s) in pending {
            if self.call(reqwest::Method::POST, "/api/playtime", Some(&PlaytimeReport { game_id: g.clone(), seconds: s })).await.is_err() { left.push((g, s)); }
        }
        let mut c = self.cfg.lk();
        c.pending_playtime = left;
        c.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn env_fixups_strip_appdir() {
        std::env::set_var("APPDIR", "/tmp/.mount_x");
        std::env::set_var("PYTHONHOME", "/tmp/.mount_x/usr/");
        std::env::set_var("WARULE_TEST_PATH", "/tmp/.mount_x/usr/bin:/usr/bin");
        std::env::set_var("WARULE_TEST_ONLY", "/tmp/.mount_x/lib");
        let f: std::collections::HashMap<_, _> = env_fixups().into_iter().collect();
        assert_eq!(f.get("PYTHONHOME"), Some(&None));
        assert_eq!(f.get("APPDIR"), Some(&None));
        assert_eq!(f.get("WARULE_TEST_PATH"), Some(&Some("/usr/bin".to_string())));
        assert_eq!(f.get("WARULE_TEST_ONLY"), Some(&None));
    }
}

fn busy(st: &AppState, id: &str, on: bool) {
    { let mut b = st.saves_busy.lk(); if on { b.insert(id.to_string()); } else { b.remove(id); } }
    let _ = st.app.emit("games-changed", ());
}

/// Spiel zwangsweise beenden (inkl. Proton/Wine-Kindprozesse).
pub async fn kill(st: &Arc<AppState>, id: &str) -> Result<(), String> {
    let pid = {
        let mut r = st.running.lk();
        let i = r.get_mut(id).ok_or_else(|| crate::config::tr("Das Spiel läuft nicht", "The game is not running"))?;
        i.killed = true;
        i.pid
    };
    let g = st.cfg.lk().installed.iter().find(|g| g.id == id).cloned();
    #[cfg(unix)]
    {
        if pid != 0 { let _ = tokio::process::Command::new("kill").args(["-9", "--", &format!("-{pid}")]).output().await; let _ = tokio::process::Command::new("kill").args(["-9", &pid.to_string()]).output().await; }
        if let Some(g) = g.filter(|g| IS_LINUX && !g.native) {
            // Wine-/Proton-Prozesse laufen oft in eigenen Sessions: über das Prefix in der Umgebung finden
            let needle = format!("STEAM_COMPAT_DATA_PATH={}\0", prefix_dir(&g.id).to_string_lossy());
            let me = std::process::id();
            let mut victims = vec![];
            if let Ok(rd) = std::fs::read_dir("/proc") {
                for e in rd.flatten() {
                    let Ok(p) = e.file_name().to_string_lossy().parse::<u32>() else { continue };
                    if p == me { continue; }
                    if let Ok(env) = std::fs::read(e.path().join("environ")) {
                        if env.windows(needle.len()).any(|w| w == needle.as_bytes()) { victims.push(p.to_string()); }
                    }
                }
            }
            if !victims.is_empty() { let _ = tokio::process::Command::new("kill").arg("-9").args(&victims).output().await; }
        }
    }
    #[cfg(windows)]
    {
        let _ = g;
        let mut c = tokio::process::Command::new("taskkill");
        c.args(["/F", "/T", "/PID", &pid.to_string()]);
        { use std::os::windows::process::CommandExt; c.creation_flags(0x08000000); }
        let _ = c.output().await;
    }
    Ok(())
}

/// Zustand des Cloud-Savegames: empty | local_only | synced | local_newer | cloud_newer | conflict | syncing | offline | unsupported
pub async fn save_status(st: &Arc<AppState>, id: &str) -> SaveStatus {
    let mk = |s: &str, i: Option<&warule_proto::SaveInfo>| SaveStatus { state: s.into(), updated_at: i.map(|i| i.updated_at), size: i.map(|i| i.size) };
    let Some(g) = st.cfg.lk().installed.iter().find(|g| g.id == id && g.dependency.is_none()).cloned() else { return mk("unsupported", None) };
    let Some(dir) = save_dir(st, &g) else { return mk("unsupported", None) };
    if st.saves_busy.lk().contains(id) { return mk("syncing", None); }
    let info: Option<warule_proto::SaveInfo> = match st.get::<Option<warule_proto::SaveInfo>>(&format!("/api/saves/{}", id)).await { Ok(i) => i, Err(_) => return mk("offline", None) };
    let d2 = dir.clone();
    let local = tokio::task::spawn_blocking(move || if d2.exists() { dir_hash(&d2) } else { None }).await.ok().flatten();
    let Some(info) = info else { return mk(if local.is_some() { "local_only" } else { "empty" }, None) };
    let (known, marker) = { let c = st.cfg.lk(); (c.save_hash.get(id).cloned(), c.save_hash.get(&format!("{id}#dir")).cloned()) };
    let cloud_changed = known.as_deref() != Some(&info.hash);
    let local_changed = local.as_ref().map(|h| marker.as_deref() != Some(&format!("dir:{h}"))).unwrap_or(false);
    let state = match (cloud_changed, local_changed) { (false, false) => "synced", (false, true) => "local_newer", (true, false) => "cloud_newer", (true, true) => "conflict" };
    mk(state, Some(&info))
}
