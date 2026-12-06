//! WireGuard-Anmeldung: Schlüssel erzeugen und beim Server einschreiben. Der Tunnel selbst läuft als Userspace-Implementierung
//! (siehe `tunnel.rs`) im Launcher – es wird nichts am System geändert.
use crate::Lk;
use crate::{config::*, tunnel::TunnelCfg, AppState};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::sync::Arc;
use warule_proto::{WgConfig, WgEnrollRequest, WgPeer};
use x25519_dalek::{PublicKey, StaticSecret};

pub async fn ensure(st: Arc<AppState>) {
    if let Err(e) = ensure_inner(&st).await { tracing::warn!("WireGuard: {e}"); }
}

async fn ensure_inner(st: &Arc<AppState>) -> Result<(), String> {
    if st.cfg.lk().access_token.is_none() || st.cfg.lk().wg.is_some() { return Ok(()); }
    let secret = StaticSecret::random_from_rng(rand::rngs::OsRng);
    let public = STANDARD.encode(PublicKey::from(&secret).as_bytes());
    let private = STANDARD.encode(secret.to_bytes());
    let body = WgEnrollRequest { public_key: public };
    let cfg: WgConfig = st.send(move |c, s| c.post(format!("{s}/api/wg/enroll")).json(&body)).await?.json().await.map_err(|e| e.to_string())?;
    let w = WgLocal { private_key: private, address: cfg.address, server_public_key: cfg.server_public_key, endpoint: cfg.endpoint, allowed_ips: cfg.allowed_ips };
    let mut c = st.cfg.lk(); c.wg = Some(w); c.save();
    Ok(())
}

/// Freunde mit VPN-Adresse (bei Serverausfall: letzter bekannter Stand).
pub async fn refresh_peers(st: &AppState) -> Vec<WgPeer> {
    match st.get::<Vec<WgPeer>>("/api/wg/peers").await {
        Ok(p) => { *st.peers.lk() = p.clone(); p }
        Err(_) => st.peers.lk().clone(),
    }
}

/// Tunnel-Konfiguration für ein Spiel; None, wenn nicht eingeschrieben oder der Server WireGuard nicht anbietet.
pub async fn tunnel_cfg(st: &Arc<AppState>) -> Option<TunnelCfg> {
    ensure(st.clone()).await;
    let w = st.cfg.lk().wg.clone().filter(|w| !w.server_public_key.is_empty())?;
    let peers = refresh_peers(st).await;
    let ip = w.address.split('/').next()?.to_string();
    let o: Vec<&str> = ip.split('.').collect();
    let server_ip = format!("{}.{}.{}.1", o.first()?, o.get(1)?, o.get(2)?);
    // Server-Adresse schon hier auflösen: im Namespace wird dann kein DNS benötigt
    let endpoint = match tokio::net::lookup_host(&w.endpoint).await {
        Ok(mut it) => it.find(|a| a.is_ipv4()).map(|a| a.to_string()).unwrap_or(w.endpoint.clone()),
        Err(_) => w.endpoint.clone(),
    };
    let mut allowed = vec![server_ip];
    allowed.extend(peers.into_iter().map(|p| p.ip));
    Some(TunnelCfg { private_key: w.private_key, server_public_key: w.server_public_key, endpoint, address: w.address, allowed })
}
