//! WireGuard: Server-Interface ohne Internet-Route; Clients bekommen automatisch eine IP.
use crate::{auth::AuthUser, error::*, state::AppState};
use axum::{extract::State, Json};
use std::process::Stdio;
use tokio::{io::AsyncWriteExt, process::Command};
use warule_proto::{WgConfig, WgEnrollRequest};

async fn run(cmd: &str, args: &[&str], stdin: Option<&str>) -> std::io::Result<String> {
    let mut c = Command::new(cmd).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    if let Some(s) = stdin { c.stdin.take().unwrap().write_all(s.as_bytes()).await?; } else { drop(c.stdin.take()); }
    let o = c.wait_with_output().await?;
    if !o.status.success() { return Err(std::io::Error::other(String::from_utf8_lossy(&o.stderr).to_string())); }
    Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// Erzeugt (falls nötig) den Server-Key, richtet wg0 ein und lädt vorhandene Peers. Gibt den Public Key zurück.
pub async fn setup(st_db: &sqlx::SqlitePool, cfg: &crate::config::Config) -> anyhow::Result<String> {
    if !cfg.wg.enabled { return Ok(String::new()); }
    let keyfile = format!("{}/wg-server.key", cfg.data_dir);
    let key = match std::fs::read_to_string(&keyfile) {
        Ok(k) => k.trim().to_string(),
        Err(_) => {
            let k = run("wg", &["genkey"], None).await?;
            std::fs::write(&keyfile, format!("{k}\n"))?;
            #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; std::fs::set_permissions(&keyfile, std::fs::Permissions::from_mode(0o600))?; }
            k
        }
    };
    let public = run("wg", &["pubkey"], Some(&key)).await?;
    let i = cfg.wg.interface.as_str();
    let _ = run("ip", &["link", "add", i, "type", "wireguard"], None).await;
    let addr = format!("{}.1/24", cfg.wg.network);
    let _ = run("ip", &["addr", "add", &addr, "dev", i], None).await;
    run("wg", &["set", i, "listen-port", "51820", "private-key", &keyfile], None).await?;
    run("ip", &["link", "set", i, "up"], None).await?;
    // Kein Internet: Client->Client-Verkehr nur innerhalb wg0, nichts raus (kein NAT, keine Default-Route).
    let _ = run("iptables", &["-A", "FORWARD", "-i", i, "!", "-o", i, "-j", "DROP"], None).await;
    let _ = run("iptables", &["-A", "FORWARD", "-o", i, "!", "-i", i, "-j", "DROP"], None).await;
    let _ = run("sysctl", &["-w", "net.ipv4.ip_forward=1"], None).await;
    let peers: Vec<(String, String)> = sqlx::query_as("SELECT public_key, ip FROM wg_peers").fetch_all(st_db).await?;
    for (pk, ip) in peers { let _ = run("wg", &["set", i, "peer", &pk, "allowed-ips", &format!("{ip}/32")], None).await; }
    Ok(public)
}

fn valid_wg_key(k: &str) -> bool {
    k.len() == 44 && k.ends_with('=') && k.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '='))
}

pub async fn enroll(u: AuthUser, State(st): State<AppState>, Json(r): Json<WgEnrollRequest>) -> ApiResult<Json<WgConfig>> {
    if !st.cfg.wg.enabled { return Err(ApiError(axum::http::StatusCode::SERVICE_UNAVAILABLE, "WireGuard deaktiviert".into())); }
    if !valid_wg_key(&r.public_key) { return Err(ApiError::bad("public_key")); }
    let existing: Option<(String, String)> = sqlx::query_as("SELECT public_key, ip FROM wg_peers WHERE user_id=?").bind(u.id).fetch_optional(&st.db).await?;
    let i = st.cfg.wg.interface.as_str();
    let ip = match existing {
        Some((old, ip)) => {
            if old != r.public_key {
                let _ = run("wg", &["set", i, "peer", &old, "remove"], None).await;
                sqlx::query("UPDATE wg_peers SET public_key=? WHERE user_id=?").bind(&r.public_key).bind(u.id).execute(&st.db).await?;
            }
            ip
        }
        None => {
            let used: Vec<(String,)> = sqlx::query_as("SELECT ip FROM wg_peers").fetch_all(&st.db).await?;
            let n = (2..255).find(|n| !used.iter().any(|(ip,)| ip.ends_with(&format!(".{n}")))).ok_or_else(|| ApiError::bad("Keine freien IPs"))?;
            let ip = format!("{}.{}", st.cfg.wg.network, n);
            sqlx::query("INSERT INTO wg_peers(user_id,public_key,ip) VALUES(?,?,?)").bind(u.id).bind(&r.public_key).bind(&ip).execute(&st.db).await?;
            ip
        }
    };
    run("wg", &["set", i, "peer", &r.public_key, "allowed-ips", &format!("{ip}/32")], None).await.map_err(|e| { tracing::error!("wg set: {e}"); ApiError::bad("wg error") })?;
    Ok(Json(WgConfig {
        address: format!("{ip}/24"),
        server_public_key: (*st.wg_pubkey).clone(),
        endpoint: st.cfg.wg.endpoint.clone(),
        allowed_ips: format!("{}.0/24", st.cfg.wg.network),
    }))
}
