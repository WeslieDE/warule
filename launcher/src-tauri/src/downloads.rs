use crate::{config::*, AppState};
use futures_util::StreamExt;
use serde::Serialize;
use std::{io::Read, path::{Component, Path, PathBuf}, sync::Arc, time::{Duration, Instant}};
use tauri::Emitter;
use tokio::io::AsyncWriteExt;
use warule_proto::GameMeta;

#[derive(Clone, Serialize, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum DlState { Queued, Downloading, Paused, Extracting, Installing, Done, Error, Cancelled }

#[derive(Clone)]
pub enum Job {
    Game { meta: GameMeta, url: String, sha: String, target: PathBuf, native: bool },
    Runner { name: String, url: String, sha: Option<String> },
}

pub struct Dl {
    pub id: String, pub name: String, pub state: DlState, pub received: u64, pub total: u64, pub speed: f64,
    pub error: Option<String>, pub job: Job, pub auto_paused: bool, pub force: bool, pub cancel: bool, pub pause: bool,
}

#[derive(Serialize, Clone)]
pub struct DownloadItem { pub id: String, pub name: String, pub state: DlState, pub received: u64, pub total: u64, pub speed: f64, pub error: Option<String> }

impl AppState {
    pub fn dl_items(&self) -> Vec<DownloadItem> {
        self.downloads.lock().unwrap().iter().map(|d| DownloadItem { id: d.id.clone(), name: d.name.clone(), state: d.state.clone(), received: d.received, total: d.total, speed: d.speed, error: d.error.clone() }).collect()
    }
    pub fn emit_dl(&self) { let _ = self.app.emit("downloads", self.dl_items()); }

    pub fn enqueue(&self, id: String, name: String, job: Job) {
        let mut d = self.downloads.lock().unwrap();
        d.retain(|x| !(x.id == id && matches!(x.state, DlState::Done | DlState::Error | DlState::Cancelled)));
        if d.iter().any(|x| x.id == id) { return; }
        d.push(Dl { id, name, state: DlState::Queued, received: 0, total: 0, speed: 0.0, error: None, job, auto_paused: false, force: false, cancel: false, pause: false });
        drop(d);
        self.dl_notify.notify_one();
        self.emit_dl();
    }
    pub fn dl_pause(&self, id: &str) {
        if let Some(d) = self.downloads.lock().unwrap().iter_mut().find(|d| d.id == id) {
            d.pause = true; d.auto_paused = false;
            if d.state == DlState::Queued { d.state = DlState::Paused; }
        }
        self.emit_dl();
    }
    pub fn dl_resume(&self, id: &str) {
        let running = !self.running.lock().unwrap().is_empty();
        if let Some(d) = self.downloads.lock().unwrap().iter_mut().find(|d| d.id == id) {
            if matches!(d.state, DlState::Paused | DlState::Error) { d.state = DlState::Queued; d.error = None; }
            d.pause = false; d.auto_paused = false; d.force = running;
        }
        self.dl_notify.notify_one();
        self.emit_dl();
    }
    pub fn dl_cancel(&self, id: &str) {
        {
            let mut ds = self.downloads.lock().unwrap();
            if let Some(d) = ds.iter_mut().find(|d| d.id == id) {
                match d.state {
                    DlState::Downloading | DlState::Extracting | DlState::Installing => d.cancel = true,
                    _ => { d.state = DlState::Cancelled; }
                }
            }
        }
        let _ = std::fs::remove_file(part_path(id));
        self.emit_dl();
    }
    /// Beim Spielstart: laufende/wartende Downloads automatisch pausieren.
    pub fn pause_all_for_game(&self) {
        for d in self.downloads.lock().unwrap().iter_mut() {
            if matches!(d.state, DlState::Downloading | DlState::Queued) && !d.force { d.pause = true; d.auto_paused = true; if d.state == DlState::Queued { d.state = DlState::Paused; } }
        }
        self.emit_dl();
    }
    /// Wenn alle Spiele beendet sind: automatisch pausierte Downloads fortsetzen.
    pub fn resume_auto_paused(&self) {
        for d in self.downloads.lock().unwrap().iter_mut() {
            if d.auto_paused && d.state == DlState::Paused { d.state = DlState::Queued; d.pause = false; d.auto_paused = false; }
        }
        self.dl_notify.notify_one();
        self.emit_dl();
    }
    fn set_dl(&self, id: &str, f: impl FnOnce(&mut Dl)) { if let Some(d) = self.downloads.lock().unwrap().iter_mut().find(|d| d.id == id) { f(d) } }
}

pub fn part_path(id: &str) -> PathBuf {
    let safe: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '.' { c } else { '_' }).collect();
    downloads_dir().join(format!("{safe}.part"))
}

pub async fn worker(st: Arc<AppState>) {
    // periodisches UI-Update
    let s2 = st.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;
            if s2.downloads.lock().unwrap().iter().any(|d| d.state == DlState::Downloading) { s2.emit_dl(); }
        }
    });
    loop {
        let next = {
            let running = !st.running.lock().unwrap().is_empty();
            let mut ds = st.downloads.lock().unwrap();
            let pos = ds.iter().position(|d| d.state == DlState::Queued && (!running || d.force));
            pos.map(|i| { ds[i].state = DlState::Downloading; ds[i].pause = false; (ds[i].id.clone(), ds[i].job.clone()) })
        };
        let Some((id, job)) = next else {
            let _ = tokio::time::timeout(Duration::from_secs(1), st.dl_notify.notified()).await;
            continue;
        };
        st.emit_dl();
        let res = run_job(&st, &id, &job).await;
        match res {
            Ok(Outcome::Done) => st.set_dl(&id, |d| { d.state = DlState::Done; d.speed = 0.0; }),
            Ok(Outcome::Paused) => st.set_dl(&id, |d| { d.state = DlState::Paused; d.speed = 0.0; }),
            Ok(Outcome::Cancelled) => { let _ = std::fs::remove_file(part_path(&id)); st.set_dl(&id, |d| { d.state = DlState::Cancelled; d.speed = 0.0; }) }
            Err(e) => { tracing::error!("download {id}: {e}"); st.set_dl(&id, |d| { d.state = DlState::Error; d.error = Some(e); d.speed = 0.0; }) }
        }
        st.emit_dl();
        let _ = st.app.emit("games-changed", ());
    }
}

enum Outcome { Done, Paused, Cancelled }

async fn run_job(st: &Arc<AppState>, id: &str, job: &Job) -> Result<Outcome, String> {
    let (url, sha, with_auth) = match job {
        Job::Game { url, sha, .. } => (url.clone(), Some(sha.clone()), true),
        Job::Runner { url, sha, .. } => (url.clone(), sha.clone(), false),
    };
    let part = part_path(id);
    tokio::fs::create_dir_all(part.parent().unwrap()).await.map_err(|e| e.to_string())?;
    let mut have = tokio::fs::metadata(&part).await.map(|m| m.len()).unwrap_or(0);
    let srv = st.cfg.lock().unwrap().server_url.clone().unwrap_or_default();
    let auth = with_auth && url.starts_with(&srv);
    let mut resp = None;
    for attempt in 0..2 {
        let mut rb = st.http.get(&url);
        if have > 0 { rb = rb.header("Range", format!("bytes={have}-")); }
        if auth { if let Some(t) = st.cfg.lock().unwrap().access_token.clone() { rb = rb.bearer_auth(t); } }
        let r = rb.send().await.map_err(|e| e.to_string())?;
        if r.status() == reqwest::StatusCode::UNAUTHORIZED && auth && attempt == 0 { st.refresh().await?; continue; }
        if r.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE { have = 0; let _ = tokio::fs::remove_file(&part).await; continue; }
        if !r.status().is_success() { return Err(format!("HTTP {}", r.status())); }
        resp = Some(r); break;
    }
    let resp = resp.ok_or("Download fehlgeschlagen")?;
    let partial = resp.status() == reqwest::StatusCode::PARTIAL_CONTENT;
    if !partial { have = 0; }
    let total = have + resp.content_length().unwrap_or(0);
    st.set_dl(id, |d| { d.total = total; d.received = have; });
    let mut f = tokio::fs::OpenOptions::new().create(true).write(true).append(partial).truncate(!partial).open(&part).await.map_err(|e| e.to_string())?;
    let mut stream = resp.bytes_stream();
    let (mut win_start, mut win_bytes) = (Instant::now(), 0u64);
    let mut received = have;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;
        f.write_all(&chunk).await.map_err(|e| e.to_string())?;
        received += chunk.len() as u64; win_bytes += chunk.len() as u64;
        let running = !st.running.lock().unwrap().is_empty();
        let (cancel, pause) = {
            let mut ds = st.downloads.lock().unwrap();
            let d = ds.iter_mut().find(|d| d.id == id).unwrap();
            d.received = received;
            if win_start.elapsed() >= Duration::from_secs(1) { d.speed = win_bytes as f64 / win_start.elapsed().as_secs_f64(); win_start = Instant::now(); win_bytes = 0; }
            if running && !d.force && !d.pause { d.pause = true; d.auto_paused = true; }
            (d.cancel, d.pause)
        };
        if cancel { return Ok(Outcome::Cancelled); }
        if pause { f.flush().await.ok(); return Ok(Outcome::Paused); }
    }
    f.flush().await.map_err(|e| e.to_string())?; drop(f);
    if let Some(expect) = sha.filter(|s| !s.is_empty()) {
        st.set_dl(id, |d| d.state = DlState::Installing);
        let p = part.clone();
        let got = tokio::task::spawn_blocking(move || hash_file(&p)).await.map_err(|e| e.to_string())??;
        if !got.eq_ignore_ascii_case(&expect) { let _ = tokio::fs::remove_file(&part).await; return Err("Prüfsumme stimmt nicht überein".into()); }
    }
    st.set_dl(id, |d| { d.state = DlState::Extracting; d.speed = 0.0; });
    st.emit_dl();
    match job {
        Job::Game { meta, target, native, .. } => {
            let (p, t) = (part.clone(), target.clone());
            tokio::task::spawn_blocking(move || extract_zip(&p, &t)).await.map_err(|e| e.to_string())??;
            let _ = tokio::fs::remove_file(&part).await;
            st.set_dl(id, |d| d.state = DlState::Installing);
            st.emit_dl();
            crate::games::finish_install(st, meta, target, *native).await?;
        }
        Job::Runner { name, url, .. } => {
            let (p, n, u) = (part.clone(), name.clone(), url.clone());
            tokio::task::spawn_blocking(move || extract_tar(&p, &runners_dir().join(&n), &u)).await.map_err(|e| e.to_string())??;
            let _ = tokio::fs::remove_file(&part).await;
            let mut c = st.cfg.lock().unwrap();
            if c.default_runner.is_none() { c.default_runner = Some(name.clone()); c.save(); }
        }
    }
    Ok(Outcome::Done)
}

pub fn hash_file(p: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let mut f = std::fs::File::open(p).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop { let n = f.read(&mut buf).map_err(|e| e.to_string())?; if n == 0 { break; } h.update(&buf[..n]); }
    Ok(hex::encode(h.finalize()))
}

pub fn extract_zip(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let f = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    for i in 0..z.len() {
        let mut e = z.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = e.enclosed_name() else { continue };
        let out = dest.join(rel);
        if e.is_dir() { std::fs::create_dir_all(&out).map_err(|e| e.to_string())?; continue; }
        if let Some(p) = out.parent() { std::fs::create_dir_all(p).map_err(|e| e.to_string())?; }
        let mut o = std::fs::File::create(&out).map_err(|e| e.to_string())?;
        std::io::copy(&mut e, &mut o).map_err(|e| e.to_string())?;
        #[cfg(unix)] if let Some(m) = e.unix_mode() { use std::os::unix::fs::PermissionsExt; let _ = std::fs::set_permissions(&out, std::fs::Permissions::from_mode(m)); }
    }
    Ok(())
}

/// Entpackt .tar.gz/.tar.xz und entfernt die oberste Ordnerebene.
pub fn extract_tar(archive: &Path, dest: &Path, url: &str) -> Result<(), String> {
    let f = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    let rd: Box<dyn Read> = if url.ends_with(".xz") { Box::new(xz2::read::XzDecoder::new(f)) } else { Box::new(flate2::read::GzDecoder::new(f)) };
    let mut ar = tar::Archive::new(rd);
    let _ = std::fs::remove_dir_all(dest);
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    for e in ar.entries().map_err(|e| e.to_string())? {
        let mut e = e.map_err(|e| e.to_string())?;
        let path = e.path().map_err(|e| e.to_string())?.into_owned();
        let mut comps = path.components();
        comps.next();
        let rel: PathBuf = comps.collect();
        if rel.as_os_str().is_empty() { continue; }
        if rel.components().any(|c| !matches!(c, Component::Normal(_))) { continue; }
        let out = dest.join(&rel);
        if let Some(p) = out.parent() { std::fs::create_dir_all(p).map_err(|e| e.to_string())?; }
        e.unpack(&out).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn extract_zip_blocks_path_traversal() {
        let dir = std::env::temp_dir().join(format!("warule-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let zp = dir.join("t.zip");
        {
            let mut z = zip::ZipWriter::new(std::fs::File::create(&zp).unwrap());
            let o = zip::write::SimpleFileOptions::default();
            z.start_file("ok/game.exe", o).unwrap(); z.write_all(b"x").unwrap();
            z.start_file("../evil.txt", o).unwrap(); z.write_all(b"x").unwrap();
            z.finish().unwrap();
        }
        let out = dir.join("out");
        extract_zip(&zp, &out).unwrap();
        assert!(out.join("ok/game.exe").exists());
        assert!(!dir.join("evil.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
