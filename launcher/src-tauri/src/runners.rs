use crate::Lk;
use crate::{config::*, downloads::Job, AppState};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Serialize, Clone, Debug)]
pub struct RunnerRelease { pub name: String, pub tag: String, pub kind: String, pub url: String, pub size: u64, pub sha256: Option<String> }
#[derive(Serialize)]
pub struct RunnersInfo { pub available: Vec<RunnerRelease>, pub installed: Vec<String>, pub default: Option<String> }

#[derive(Deserialize)]
struct GhRelease { tag_name: String, assets: Vec<GhAsset> }
#[derive(Deserialize)]
struct GhAsset { name: String, browser_download_url: String, size: u64, digest: Option<String> }

async fn fetch(st: &AppState, repo: &str, kind: &str, pick: fn(&str) -> bool) -> Vec<RunnerRelease> {
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=8");
    let Ok(r) = st.http.get(url).header("User-Agent", "warule-launcher").send().await else { return vec![] };
    let Ok(rels) = r.json::<Vec<GhRelease>>().await else { return vec![] };
    let mut out = vec![];
    for rel in rels {
        if let Some(a) = rel.assets.into_iter().find(|a| pick(&a.name)) {
            let name = a.name.trim_end_matches(".tar.gz").trim_end_matches(".tar.xz").to_string();
            out.push(RunnerRelease { name, tag: rel.tag_name, kind: kind.into(), url: a.browser_download_url, size: a.size, sha256: a.digest.and_then(|d| d.strip_prefix("sha256:").map(String::from)) });
        }
    }
    out
}

pub fn installed() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(runners_dir()).map(|d| d.flatten().filter(|e| e.path().join("proton").exists() && {let n = e.file_name().to_string_lossy().to_lowercase(); !n.contains("aarch64") && !n.contains("arm64")}).map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    v.sort(); v.reverse(); v
}

pub async fn list(st: &Arc<AppState>) -> RunnersInfo {
    let mut available = fetch(st, "GloriousEggroll/proton-ge-custom", "GE-Proton", |n| n.ends_with(".tar.gz") && n.starts_with("GE-Proton") && !n.contains("aarch64") && !n.contains("arm64")).await;
    available.extend(fetch(st, "CachyOS/proton-cachyos", "CachyOS", |n| n.ends_with("-x86_64.tar.xz") && !n.contains("v3") && !n.contains("v4") && !n.contains("slr") && !n.contains("arm")).await);
    RunnersInfo { available, installed: installed(), default: st.cfg.lk().default_runner.clone() }
}

pub async fn install(st: &Arc<AppState>, name: &str, url: &str) -> Result<(), String> {
    if !safe_component(name) { return Err(crate::config::tr("ungültiger Runner-Name", "Invalid runner name")); }
    if !url.starts_with("https://github.com/") { return Err(crate::config::tr("Runner nur von GitHub erlaubt", "Runners are only allowed from GitHub")); }
    let info = list(st).await;
    let sha = info.available.iter().find(|r| r.name == name && r.url == url).and_then(|r| r.sha256.clone());
    st.enqueue(format!("runner:{name}"), name.into(), Job::Runner { name: name.into(), url: url.into(), sha });
    Ok(())
}
pub fn remove(st: &AppState, name: &str) -> Result<(), String> {
    if !safe_component(name) { return Err(crate::config::tr("ungültiger Name", "Invalid name")); }
    let _ = std::fs::remove_dir_all(runners_dir().join(name));
    let mut c = st.cfg.lk();
    if c.default_runner.as_deref() == Some(name) { c.default_runner = installed().into_iter().next(); c.save(); }
    Ok(())
}
