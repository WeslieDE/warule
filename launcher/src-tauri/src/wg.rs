//! WireGuard: vollautomatisch – Schlüssel erzeugen, beim Server anmelden, Tunnel hochfahren.
use crate::Lk;
use crate::{config::*, AppState};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::sync::Arc;
use warule_proto::{WgConfig, WgEnrollRequest};
use x25519_dalek::{PublicKey, StaticSecret};

fn conf_path() -> std::path::PathBuf { base_dir().join("warule-vpn.conf") }
#[cfg(windows)] const TUNNEL: &str = "warule-vpn";
#[cfg(not(windows))] const TUNNEL: &str = "warule-vpn";

pub async fn ensure(st: Arc<AppState>) {
    if let Err(e) = ensure_inner(&st).await { tracing::warn!("WireGuard: {e}"); }
}

async fn ensure_inner(st: &Arc<AppState>) -> Result<(), String> {
    if st.cfg.lk().access_token.is_none() { return Ok(()); }
    let have = st.cfg.lk().wg.clone();
    let wg = match have {
        Some(w) => w,
        None => {
            let secret = StaticSecret::random_from_rng(rand::rngs::OsRng);
            let public = STANDARD.encode(PublicKey::from(&secret).as_bytes());
            let private = STANDARD.encode(secret.to_bytes());
            let cfg: WgConfig = {
                let body = WgEnrollRequest { public_key: public };
                let r = st.send(move |c, s| c.post(format!("{s}/api/wg/enroll")).json(&body)).await?;
                r.json().await.map_err(|e| e.to_string())?
            };
            let w = WgLocal { private_key: private, address: cfg.address, server_public_key: cfg.server_public_key, endpoint: cfg.endpoint, allowed_ips: cfg.allowed_ips };
            let mut c = st.cfg.lk(); c.wg = Some(w.clone()); c.save();
            w
        }
    };
    if wg.server_public_key.is_empty() { return Err(crate::config::tr("Server hat WireGuard nicht aktiviert", "The server has WireGuard disabled")); }
    let conf = format!("[Interface]\nPrivateKey = {}\nAddress = {}\n\n[Peer]\nPublicKey = {}\nEndpoint = {}\nAllowedIPs = {}\nPersistentKeepalive = 25\n",
        wg.private_key, wg.address, wg.server_public_key, wg.endpoint, wg.allowed_ips);
    let p = conf_path();
    std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&p, conf).map_err(|e| e.to_string())?;
    #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600)); }
    up(&p).await
}

#[cfg(not(windows))]
fn which(n: &str) -> bool { std::env::var_os("PATH").map(|p| std::env::split_paths(&p).any(|d| d.join(n).is_file())).unwrap_or(false) }

/// wg-quick: System-Version bevorzugen, sonst die im AppImage mitgelieferte (nach ~/.local/warule/bin kopiert, damit root sie lesen kann).
#[cfg(not(windows))]
fn quick() -> (String, String) {
    let appdir = std::env::var("APPDIR").unwrap_or_default();
    let path = std::env::var("PATH").unwrap_or_default().split(':').filter(|p| appdir.is_empty() || !p.contains(&appdir)).collect::<Vec<_>>().join(":");
    if which("wg-quick") && which("wg") { return ("wg-quick".into(), path); }
    if let Ok(appdir) = std::env::var("APPDIR") {
        let (src, dst) = (std::path::Path::new(&appdir).join("usr/bin"), base_dir().join("bin"));
        let _ = std::fs::create_dir_all(&dst);
        for n in ["wg", "wg-quick"] {
            if std::fs::copy(src.join(n), dst.join(n)).is_ok() {
                #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; let _ = std::fs::set_permissions(dst.join(n), std::fs::Permissions::from_mode(0o755)); }
            }
        }
        if dst.join("wg-quick").exists() { return (dst.join("wg-quick").to_string_lossy().into(), format!("{}:{path}", dst.display())); }
    }
    ("wg-quick".into(), path)
}

#[cfg(not(windows))]
async fn quick_run(action: &str, conf: &std::path::Path) -> bool {
    let (bin, path) = quick();
    for elevate in [false, true] {
        let mut c = if elevate { let mut c = tokio::process::Command::new("pkexec"); c.arg("env"); c } else { tokio::process::Command::new("env") };
        crate::games::clean_tokio(&mut c);
        let o = c.arg(format!("PATH={path}")).arg(&bin).arg(action).arg(conf).output().await;
        if matches!(&o, Ok(o) if o.status.success()) { return true; }
    }
    false
}

#[cfg(not(windows))]
async fn up(p: &std::path::Path) -> Result<(), String> {
    // wg-quick erwartet <ifname>.conf
    let dir = base_dir().join("wg");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let target = dir.join(format!("{TUNNEL}.conf"));
    std::fs::copy(p, &target).map_err(|e| e.to_string())?;
    if tokio::process::Command::new("ip").args(["link", "show", TUNNEL]).output().await.map(|o| o.status.success()).unwrap_or(false) { return Ok(()); }
    if quick_run("up", &target).await { Ok(()) } else { Err(crate::config::tr("Tunnel konnte nicht gestartet werden (Root-Rechte/pkexec benötigt)", "Could not start the tunnel (root privileges/pkexec required)")) }
}
#[cfg(windows)]
async fn up(p: &std::path::Path) -> Result<(), String> {
    let dir = base_dir().join("wg");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let target = dir.join(format!("{TUNNEL}.conf"));
    std::fs::copy(p, &target).map_err(|e| e.to_string())?;
    let o = tokio::process::Command::new("wireguard.exe").arg("/installtunnelservice").arg(&target).output().await.map_err(|e| format!("WireGuard nicht installiert: {e}"))?;
    if o.status.success() { Ok(()) } else { Err(crate::config::tr("Tunnel-Dienst konnte nicht installiert werden", "Could not install the tunnel service")) }
}

pub async fn down() {
    #[cfg(not(windows))]
    { let t = base_dir().join("wg").join(format!("{TUNNEL}.conf")); quick_run("down", &t).await; }
    #[cfg(windows)]
    { let _ = tokio::process::Command::new("wireguard.exe").arg("/uninstalltunnelservice").arg(TUNNEL).output().await; }
}
