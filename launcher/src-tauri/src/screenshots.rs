//! Screenshots: Hotkey-Aufnahme (F12), Überwachung der Spiel-Screenshot-Ordner, lokale Galerie und Upload (max. 1080p, JPEG 75 %).
use crate::{config::*, AppState, Lk};
use image::{codecs::jpeg::JpegEncoder, imageops::FilterType, DynamicImage, ImageEncoder};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, path::{Path, PathBuf}, sync::{atomic::Ordering, Arc}, time::{Duration, SystemTime}};
use tauri::Emitter;
use tauri_plugin_global_shortcut::GlobalShortcutExt;
use warule_proto::ScreenshotUploaded;

pub const HOTKEY: &str = "F12";
const EXTS: [&str; 6] = ["png", "jpg", "jpeg", "bmp", "webp", "tga"];

#[derive(Clone, Serialize, Deserialize)]
pub struct Shot {
    pub id: String,
    pub game_id: String,
    pub taken_at: i64,
    /// "hotkey" | "folder"
    pub source: String,
    /// Bild in voller Auflösung (Hotkey: eigene PNG-Datei, Ordner: Originaldatei des Spiels)
    pub original: String,
    /// verkleinerte Version (max. 1080p, JPEG 75 %) – wird angezeigt und hochgeladen
    pub preview: String,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub server_id: Option<i64>,
    /// nicht hochladen (Teilen war beim Aufnehmen deaktiviert)
    #[serde(default)]
    pub private: bool,
}

pub fn dir() -> PathBuf { base_dir().join("screenshots") }
fn index_path() -> PathBuf { dir().join("index.json") }
pub fn load_index() -> Vec<Shot> {
    std::fs::read_to_string(index_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}
fn save_index(v: &[Shot]) {
    let p = index_path();
    let _ = std::fs::create_dir_all(p.parent().unwrap());
    let tmp = p.with_extension("tmp");
    if std::fs::write(&tmp, serde_json::to_vec(v).unwrap()).is_ok() { let _ = std::fs::rename(&tmp, &p); }
}

// ---------- Pfad-Platzhalter ----------
fn replace_ci(s: &str, token: &str, val: &str) -> String {
    let (ls, lt) = (s.to_ascii_lowercase(), token.to_ascii_lowercase());
    let mut out = String::new();
    let mut i = 0;
    while let Some(p) = ls[i..].find(&lt) {
        out.push_str(&s[i..i + p]);
        out.push_str(val);
        i += p + lt.len();
    }
    out.push_str(&s[i..]);
    out
}

/// Löst einen Ordner aus den Spiel-Metadaten auf. Platzhalter (ohne Beachtung der Groß-/Kleinschreibung):
/// %APPDATA%, %LOCALAPPDATA%, %DOCUMENTS%, %PICTURES%, %USERPROFILE%, %HOME%, %GAMEDIR%, führendes ~.
/// Unter Linux mit Proton zeigen sie ins Wine-Prefix des Spiels; Pfade ohne Platzhalter gelten relativ zum Spielordner.
pub fn resolve_dir(raw: &str, game_id: &str, game_dir: &str, native: bool) -> Option<PathBuf> {
    let raw = raw.trim().replace('\\', "/");
    if raw.is_empty() { return None; }
    let proton = cfg!(target_os = "linux") && !native;
    let home = dirs::home_dir()?;
    let user = prefixes_dir().join(game_id).join("pfx/drive_c/users/steamuser");
    let p = |real: Option<PathBuf>, sub: &str| -> Option<String> {
        Some((if proton { user.join(sub) } else { real? }).to_string_lossy().replace('\\', "/"))
    };
    let mut s = raw.clone();
    if let Some(rest) = s.strip_prefix('~') { s = format!("%HOME%{rest}"); }
    let has_ph = s.contains('%');
    for (tok, val) in [
        ("%APPDATA%", p(dirs::config_dir(), "AppData/Roaming")?),
        ("%LOCALAPPDATA%", p(dirs::data_local_dir(), "AppData/Local")?),
        ("%DOCUMENTS%", p(dirs::document_dir(), "Documents")?),
        ("%PICTURES%", p(dirs::picture_dir(), "Pictures")?),
        ("%USERPROFILE%", if proton { user.to_string_lossy().replace('\\', "/") } else { home.to_string_lossy().replace('\\', "/") }),
        ("%HOME%", if proton { user.to_string_lossy().replace('\\', "/") } else { home.to_string_lossy().replace('\\', "/") }),
        ("%GAMEDIR%", game_dir.replace('\\', "/")),
    ] { s = replace_ci(&s, tok, &val); }
    if s.contains('%') || s.split('/').any(|c| c == "..") { return None; }
    let path = PathBuf::from(&s);
    if has_ph || path.is_absolute() || s.chars().nth(1) == Some(':') { Some(path) } else { Some(Path::new(game_dir).join(s.trim_start_matches("./"))) }
}

// ---------- Bildverarbeitung ----------
fn make_preview(img: &DynamicImage) -> Result<Vec<u8>, String> {
    let rgb = if img.width() > 1920 || img.height() > 1080 { img.resize(1920, 1080, FilterType::Lanczos3).to_rgb8() } else { img.to_rgb8() };
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 75)
        .write_image(rgb.as_raw(), rgb.width(), rgb.height(), image::ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// Legt Original (nur bei Hotkey-Aufnahmen) und Vorschau an.
fn process(game_id: &str, img: DynamicImage, original: Option<PathBuf>, source: &str, taken_at: i64) -> Result<Shot, String> {
    if !safe_component(game_id) { return Err("invalid game id".into()); }
    let mut b = [0u8; 8]; rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut b);
    let id = hex::encode(b);
    let d = dir();
    std::fs::create_dir_all(d.join("previews")).map_err(|e| e.to_string())?;
    let original = match original {
        Some(p) => p,
        None => {
            let gd = d.join(game_id);
            std::fs::create_dir_all(&gd).map_err(|e| e.to_string())?;
            let p = gd.join(format!("{taken_at}-{id}.png"));
            img.save_with_format(&p, image::ImageFormat::Png).map_err(|e| e.to_string())?;
            p
        }
    };
    let preview = d.join("previews").join(format!("{id}.jpg"));
    std::fs::write(&preview, make_preview(&img)?).map_err(|e| e.to_string())?;
    Ok(Shot { id, game_id: game_id.into(), taken_at, source: source.into(), original: original.to_string_lossy().into(), preview: preview.to_string_lossy().into(),
        width: img.width(), height: img.height(), server_id: None, private: false })
}

// ---------- Aufnahme ----------
#[cfg(target_os = "linux")]
fn pgrp(pid: u32) -> Option<u32> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    s.rsplit_once(')')?.1.split_whitespace().nth(2)?.parse().ok()
}
fn belongs(wpid: u32, gpid: u32) -> bool {
    if wpid == gpid { return true; }
    #[cfg(target_os = "linux")] { return pgrp(wpid) == Some(gpid); }
    #[cfg(not(target_os = "linux"))] { false }
}

fn capture(gpid: u32) -> Result<image::RgbaImage, String> {
    let me = std::process::id();
    if let Ok(ws) = xcap::Window::all() {
        let cands: Vec<_> = ws.into_iter().filter(|w| !w.is_minimized().unwrap_or(false) && w.pid().map(|p| p != me).unwrap_or(false)).collect();
        let focused = |w: &xcap::Window| w.is_focused().unwrap_or(false);
        let mine = |w: &xcap::Window| w.pid().map(|p| belongs(p, gpid)).unwrap_or(false);
        let area = |w: &xcap::Window| w.width().unwrap_or(0) as u64 * w.height().unwrap_or(0) as u64;
        let mut pick = cands.iter().position(|w| focused(w) && mine(w));
        if pick.is_none() { pick = cands.iter().enumerate().filter(|(_, w)| mine(w)).max_by_key(|(_, w)| area(w)).map(|(i, _)| i); }
        // Windows: Spiel startet oft über einen Zwischenprozess -> aktives Fenster nehmen
        #[cfg(windows)] if pick.is_none() { pick = cands.iter().position(|w| focused(w)); }
        if let Some(i) = pick { if let Ok(img) = cands[i].capture_image() { return Ok(img); } }
    }
    let ms = xcap::Monitor::all().map_err(|e| e.to_string())?;
    let m = ms.iter().find(|m| m.is_primary().unwrap_or(false)).or(ms.first()).ok_or_else(|| tr("Kein Bildschirm gefunden", "No screen found"))?;
    m.capture_image().map_err(|e| e.to_string())
}

impl AppState {
    fn register_shot(self: &Arc<Self>, shot: Shot) {
        let mut shot = shot;
        shot.private = !self.cfg.lk().share_screenshots;
        {
            let mut v = self.shots.lk();
            v.push(shot.clone());
            save_index(&v);
        }
        let _ = self.app.emit("screenshots-changed", ());
        let _ = self.app.emit("screenshot-taken", serde_json::json!({"id": shot.id, "game_id": shot.game_id, "source": shot.source}));
        let st = self.clone();
        tokio::spawn(async move { st.upload_pending_shots().await });
    }

    /// Lädt noch nicht hochgeladene Vorschaubilder hoch (nur wenn Teilen aktiv und angemeldet).
    pub async fn upload_pending_shots(&self) {
        if !self.cfg.lk().share_screenshots || self.cfg.lk().access_token.is_none() { return; }
        if self.shots_busy.swap(true, Ordering::SeqCst) { return; }
        let todo: Vec<Shot> = self.shots.lk().iter().filter(|s| s.server_id.is_none() && !s.private).cloned().collect();
        let mut changed = false;
        for s in todo {
            let Ok(bytes) = std::fs::read(&s.preview) else { continue };
            let (g, t) = (s.game_id.clone(), s.taken_at);
            let r = self.send(move |c, srv| c.post(format!("{srv}/api/games/{g}/screenshots?taken_at={t}")).header("Content-Type", "image/jpeg").body(bytes.clone())).await;
            match r {
                Ok(resp) => {
                    if let Ok(u) = resp.json::<ScreenshotUploaded>().await {
                        let mut v = self.shots.lk();
                        if let Some(x) = v.iter_mut().find(|x| x.id == s.id) { x.server_id = Some(u.id); }
                        save_index(&v);
                        changed = true;
                    }
                }
                Err(e) => { crate::log(&format!("Screenshot-Upload fehlgeschlagen: {e}")); if e.contains(&tr("Server nicht erreichbar", "Server unreachable")) { break; } }
            }
        }
        self.shots_busy.store(false, Ordering::SeqCst);
        if changed { let _ = self.app.emit("screenshots-changed", ()); }
    }
}

/// F12 / Button: Screenshot des laufenden Spiels aufnehmen.
pub async fn take(st: &Arc<AppState>, game_id: &str) -> Result<Shot, String> {
    let pid = st.running.lk().get(game_id).map(|r| r.pid).ok_or_else(|| tr("Spiel läuft nicht", "The game is not running"))?;
    let img = tokio::task::spawn_blocking(move || capture(pid)).await.map_err(|e| e.to_string())??;
    let gid = game_id.to_string();
    let shot = tokio::task::spawn_blocking(move || process(&gid, DynamicImage::ImageRgba8(img), None, "hotkey", now())).await.map_err(|e| e.to_string())??;
    st.register_shot(shot.clone());
    Ok(shot)
}

/// Hotkey nur registrieren, solange ein Spiel läuft (sonst würde F12 anderen Programmen weggenommen).
pub fn sync_hotkey(st: &AppState) {
    let gs = st.app.global_shortcut();
    let want = !st.running.lk().is_empty();
    let have = gs.is_registered(HOTKEY);
    if want && !have { if let Err(e) = gs.register(HOTKEY) { crate::log(&format!("Hotkey {HOTKEY} nicht registrierbar: {e}")); } }
    if !want && have { let _ = gs.unregister(HOTKEY); }
}

// ---------- Ordner überwachen ----------
fn scan(dirs: &[PathBuf], since: SystemTime) -> Vec<(PathBuf, u64, i64)> {
    let mut out = vec![];
    for d in dirs {
        for e in walkdir::WalkDir::new(d).max_depth(3).into_iter().filter_map(|e| e.ok()).filter(|e| e.file_type().is_file()) {
            let ext = e.path().extension().and_then(|x| x.to_str()).map(|x| x.to_ascii_lowercase()).unwrap_or_default();
            if !EXTS.contains(&ext.as_str()) { continue; }
            let Ok(md) = e.metadata() else { continue };
            let Ok(mt) = md.modified() else { continue };
            if mt < since { continue; }
            let ts = mt.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or_else(|_| now());
            out.push((e.path().to_path_buf(), md.len(), ts));
        }
    }
    out
}

/// Überwacht die Screenshot-Ordner eines Spiels, solange es läuft (Abfrage alle 2 s; neue, vollständig geschriebene Bilder werden übernommen).
pub fn watch(st: &Arc<AppState>, id: &str) {
    let (st, gid) = (st.clone(), id.to_string());
    let since = SystemTime::now().checked_sub(Duration::from_secs(2)).unwrap_or(SystemTime::now());
    tokio::spawn(async move {
        let mut sizes: HashMap<PathBuf, u64> = HashMap::new();
        let mut tries: HashMap<PathBuf, u8> = HashMap::new();
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let alive = st.running.lk().contains_key(&gid);
            let (paths, gdir, native) = {
                let c = st.cfg.lk();
                let Some(g) = c.installed.iter().find(|g| g.id == gid) else { break };
                let fresh = st.games_cache.lk().iter().find(|m| m.id == gid).map(|m| m.screenshot_paths.clone()).filter(|p| !p.is_empty());
                (fresh.unwrap_or_else(|| g.screenshot_paths.clone()), g.path.clone(), g.native)
            };
            let dirs: Vec<PathBuf> = paths.iter().filter_map(|p| resolve_dir(p, &gid, &gdir, native)).collect();
            if !dirs.is_empty() {
                let found = tokio::task::spawn_blocking(move || scan(&dirs, since)).await.unwrap_or_default();
                for (p, size, ts) in found {
                    let known = st.shots.lk().iter().any(|s| s.original == p.to_string_lossy());
                    if known || tries.get(&p).copied().unwrap_or(0) >= 3 { continue; }
                    // erst importieren, wenn die Dateigröße stabil ist (Spiel schreibt evtl. noch)
                    if alive && sizes.get(&p) != Some(&size) { sizes.insert(p, size); continue; }
                    let (g2, p2) = (gid.clone(), p.clone());
                    let r = tokio::task::spawn_blocking(move || {
                        let img = image::open(&p2).map_err(|e| e.to_string())?;
                        process(&g2, img, Some(p2), "folder", ts)
                    }).await.map_err(|e| e.to_string()).and_then(|r| r);
                    match r {
                        Ok(shot) => st.register_shot(shot),
                        Err(e) => { *tries.entry(p.clone()).or_insert(0) += 1; crate::log(&format!("Screenshot {} nicht lesbar: {e}", p.display())); }
                    }
                }
            }
            if !alive { break; }
        }
    });
}

/// Beim Spielstart: Hotkey aktivieren und Ordner überwachen.
pub fn on_start(st: &Arc<AppState>, id: &str) { sync_hotkey(st); watch(st, id); }
/// Nach Spielende: Hotkey ggf. wieder freigeben.
pub fn on_stop(st: &AppState) { sync_hotkey(st); }

// ---------- Galerie-Befehle ----------
pub fn list(st: &AppState, game: Option<String>) -> Vec<Shot> {
    let mut v: Vec<Shot> = st.shots.lk().iter().filter(|s| game.as_deref().map(|g| g == s.game_id).unwrap_or(true)).cloned().collect();
    v.sort_by(|a, b| b.taken_at.cmp(&a.taken_at));
    v
}

pub async fn delete(st: &AppState, id: &str, delete_original: bool) -> Result<(), String> {
    let shot = st.shots.lk().iter().find(|s| s.id == id).cloned().ok_or_else(|| tr("Screenshot nicht gefunden", "Screenshot not found"))?;
    if let Some(sid) = shot.server_id { let _ = st.simple(reqwest::Method::DELETE, &format!("/api/screenshots/{sid}")).await; let _ = std::fs::remove_file(dir().join("cache").join(format!("{sid}.jpg"))); }
    let _ = std::fs::remove_file(&shot.preview);
    // Originale aus dem Spielordner werden nur auf ausdrücklichen Wunsch gelöscht, eigene Aufnahmen immer
    if shot.source == "hotkey" || delete_original { let _ = std::fs::remove_file(&shot.original); }
    let mut v = st.shots.lk();
    v.retain(|s| s.id != id);
    save_index(&v);
    drop(v);
    let _ = st.app.emit("screenshots-changed", ());
    Ok(())
}

pub fn open_original(st: &AppState, id: &str) -> Result<(), String> {
    let s = st.shots.lk().iter().find(|s| s.id == id).cloned().ok_or_else(|| tr("Screenshot nicht gefunden", "Screenshot not found"))?;
    let p = if Path::new(&s.original).is_file() { s.original } else { s.preview };
    #[cfg(target_os = "linux")]
    { let mut c = std::process::Command::new("xdg-open"); crate::games::clean_std(&mut c); c.arg(&p).spawn().map(|_| ()).map_err(|e| e.to_string()) }
    #[cfg(not(target_os = "linux"))]
    { open::that(&p).map_err(|e| e.to_string()) }
}

/// Lädt das Bild eines (Freundes-)Screenshots in den lokalen Cache und gibt den Dateipfad zurück.
pub async fn fetch_image(st: &AppState, id: i64) -> Result<String, String> {
    let p = dir().join("cache").join(format!("{id}.jpg"));
    if !p.is_file() {
        let bytes = st.send(move |c, s| c.get(format!("{s}/api/screenshots/{id}/image"))).await?.bytes().await.map_err(|e| e.to_string())?;
        std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        let tmp = p.with_extension("tmp");
        std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &p).map_err(|e| e.to_string())?;
    }
    Ok(p.to_string_lossy().into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn placeholders_case_insensitive() {
        let a = resolve_dir("%gamedir%/Shots", "x", "/g/x", true).unwrap();
        assert_eq!(a, PathBuf::from("/g/x/Shots"));
        let b = resolve_dir("Screens", "x", "/g/x", true).unwrap();
        assert_eq!(b, PathBuf::from("/g/x/Screens"));
        let h = resolve_dir("%Home%/pics", "x", "/g/x", true).unwrap();
        assert!(h.ends_with("pics") && h.is_absolute());
        assert!(resolve_dir("%GAMEDIR%/../x", "x", "/g/x", true).is_none());
        assert!(resolve_dir("%UNKNOWN%/x", "x", "/g/x", true).is_none());
        assert!(resolve_dir("", "x", "/g/x", true).is_none());
    }
}
