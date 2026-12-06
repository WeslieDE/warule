//! WireGuard: vollautomatisch – Schlüssel erzeugen, beim Server anmelden, Tunnel hochfahren.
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
    if st.cfg.lock().unwrap().access_token.is_none() { return Ok(()); }
    let have = st.cfg.lock().unwrap().wg.clone();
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
            let mut c = st.cfg.lock().unwrap(); c.wg = Some(w.clone()); c.save();
            w
        }
    };
    if wg.server_public_key.is_empty() { return Err("Server hat WireGuard nicht aktiviert".into()); }
    let conf = format!("[Interface]\nPrivateKey = {}\nAddress = {}\n\n[Peer]\nPublicKey = {}\nEndpoint = {}\nAllowedIPs = {}\nPersistentKeepalive = 25\n",
        wg.private_key, wg.address, wg.server_public_key, wg.endpoint, wg.allowed_ips);
    let p = conf_path();
    std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&p, conf).map_err(|e| e.to_string())?;
    #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600)); }
    up(&p).await
}

#[cfg(not(windows))]
async fn up(p: &std::path::Path) -> Result<(), String> {
    // wg-quick erwartet <ifname>.conf
    let dir = base_dir().join("wg");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let target = dir.join(format!("{TUNNEL}.conf"));
    std::fs::copy(p, &target).map_err(|e| e.to_string())?;
    if tokio::process::Command::new("ip").args(["link", "show", TUNNEL]).output().await.map(|o| o.status.success()).unwrap_or(false) { return Ok(()); }
    for prog in [vec!["wg-quick"], vec!["pkexec", "wg-quick"]] {
        let mut c = tokio::process::Command::new(prog[0]);
        for a in &prog[1..] { c.arg(a); }
        let st = c.arg("up").arg(&target).output().await;
        if matches!(&st, Ok(o) if o.status.success()) { return Ok(()); }
    }
    Err("Tunnel konnte nicht gestartet werden (wg-quick/pkexec benötigt)".into())
}
#[cfg(windows)]
async fn up(p: &std::path::Path) -> Result<(), String> {
    let dir = base_dir().join("wg");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let target = dir.join(format!("{TUNNEL}.conf"));
    std::fs::copy(p, &target).map_err(|e| e.to_string())?;
    let o = tokio::process::Command::new("wireguard.exe").arg("/installtunnelservice").arg(&target).output().await.map_err(|e| format!("WireGuard nicht installiert: {e}"))?;
    if o.status.success() { Ok(()) } else { Err("Tunnel-Dienst konnte nicht installiert werden".into()) }
}

pub async fn down() {
    #[cfg(not(windows))]
    {
        let t = base_dir().join("wg").join(format!("{TUNNEL}.conf"));
        for prog in [vec!["wg-quick"], vec!["pkexec", "wg-quick"]] {
            let mut c = tokio::process::Command::new(prog[0]);
            for a in &prog[1..] { c.arg(a); }
            if matches!(c.arg("down").arg(&t).output().await, Ok(o) if o.status.success()) { return; }
        }
    }
    #[cfg(windows)]
    { let _ = tokio::process::Command::new("wireguard.exe").arg("/uninstalltunnelservice").arg(TUNNEL).output().await; }
}
