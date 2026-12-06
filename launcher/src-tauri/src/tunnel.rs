//! Userspace-WireGuard (boringtun): verschlüsselt/entschlüsselt IP-Pakete zwischen einem Gerät (TUN bzw. Netzwerk-Stack) und dem Server.
//! Keine Systemschnittstelle, keine Root-Rechte.
use base64::{engine::general_purpose::STANDARD, Engine};
use boringtun::noise::{Tunn, TunnResult};
use boringtun::x25519::{PublicKey, StaticSecret};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, net::Ipv4Addr, time::Duration};
use tokio::{net::UdpSocket, sync::mpsc};

#[derive(Clone, Serialize, Deserialize)]
pub struct TunnelCfg {
    pub private_key: String,
    pub server_public_key: String,
    pub endpoint: String,
    /// eigene VPN-Adresse als CIDR, z.B. "10.77.0.5/24"
    pub address: String,
    /// Absender-Adressen, von denen Pakete angenommen werden (Server + Freunde)
    pub allowed: Vec<String>,
}

impl TunnelCfg {
    pub fn ip(&self) -> Option<Ipv4Addr> { self.address.split('/').next()?.parse().ok() }
    pub fn prefix(&self) -> u8 { self.address.split('/').nth(1).and_then(|p| p.parse().ok()).unwrap_or(24) }
}

/// Verbindung zum Gerät: Klartext-IP-Pakete hinein/heraus.
pub struct Link {
    /// Pakete, die das Gerät senden will (werden verschlüsselt)
    pub from_dev: mpsc::Receiver<Vec<u8>>,
    /// entschlüsselte Pakete für das Gerät
    pub to_dev: mpsc::Sender<Vec<u8>>,
}

fn key32(b64: &str) -> Result<[u8; 32], String> {
    STANDARD.decode(b64.trim()).map_err(|e| e.to_string())?.try_into().map_err(|_| "Schlüssel hat falsche Länge".to_string())
}

pub fn new_tunn(cfg: &TunnelCfg) -> Result<Tunn, String> {
    let sk = StaticSecret::from(key32(&cfg.private_key)?);
    let pk = PublicKey::from(key32(&cfg.server_public_key)?);
    Ok(Tunn::new(sk, pk, None, Some(25), 0, None))
}

fn src_v4(p: &[u8]) -> Option<Ipv4Addr> {
    if p.len() >= 20 && p[0] >> 4 == 4 { Some(Ipv4Addr::new(p[12], p[13], p[14], p[15])) } else { None }
}

/// Läuft, bis der Link geschlossen wird oder ein Socket-Fehler auftritt.
pub async fn pump(cfg: &TunnelCfg, mut link: Link) -> Result<(), String> {
    let mut tunn = new_tunn(cfg)?;
    let ep = tokio::net::lookup_host(&cfg.endpoint).await.map_err(|e| format!("{}: {e}", cfg.endpoint))?
        .find(|a| a.is_ipv4()).ok_or_else(|| format!("{}: keine IPv4-Adresse", cfg.endpoint))?;
    let udp = UdpSocket::bind("0.0.0.0:0").await.map_err(|e| e.to_string())?;
    udp.connect(ep).await.map_err(|e| e.to_string())?;
    let allowed: HashSet<Ipv4Addr> = cfg.allowed.iter().filter_map(|a| a.parse().ok()).collect();
    let (mut rbuf, mut wbuf) = (vec![0u8; 65536], vec![0u8; 65536]);
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    if let TunnResult::WriteToNetwork(p) = tunn.format_handshake_initiation(&mut wbuf, false) { let _ = udp.send(p).await; }
    loop {
        tokio::select! {
            pkt = link.from_dev.recv() => {
                let Some(pkt) = pkt else { return Ok(()) };
                if let TunnResult::WriteToNetwork(p) = tunn.encapsulate(&pkt, &mut wbuf) { let _ = udp.send(p).await; }
            }
            r = udp.recv(&mut rbuf) => {
                let n = match r { Ok(n) => n, Err(_) => continue }; // z.B. ICMP "port unreachable", solange der Server nicht erreichbar ist
                let mut res = tunn.decapsulate(None, &rbuf[..n], &mut wbuf);
                loop {
                    match res {
                        TunnResult::WriteToNetwork(p) => { let out = p.to_vec(); let _ = udp.send(&out).await; res = tunn.decapsulate(None, &[], &mut wbuf); }
                        TunnResult::WriteToTunnelV4(p, _) => {
                            if src_v4(p).map(|s| allowed.contains(&s)).unwrap_or(false) && link.to_dev.send(p.to_vec()).await.is_err() { return Ok(()); }
                            break;
                        }
                        _ => break,
                    }
                }
            }
            _ = tick.tick() => {
                if let TunnResult::WriteToNetwork(p) = tunn.update_timers(&mut wbuf) { let _ = udp.send(p).await; }
            }
        }
    }
}

/// Passive Gegenstelle (lauscht auf `port`, antwortet an die zuletzt gesehene Adresse) – für Selbsttests.
pub async fn serve(cfg: &TunnelCfg, port: u16, mut link: Link) -> Result<(), String> {
    let mut tunn = new_tunn(cfg)?;
    let udp = UdpSocket::bind(("127.0.0.1", port)).await.map_err(|e| e.to_string())?;
    let mut peer: Option<std::net::SocketAddr> = None;
    let (mut rbuf, mut wbuf) = (vec![0u8; 65536], vec![0u8; 65536]);
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    loop {
        tokio::select! {
            pkt = link.from_dev.recv() => {
                let Some(pkt) = pkt else { return Ok(()) };
                if let (TunnResult::WriteToNetwork(p), Some(a)) = (tunn.encapsulate(&pkt, &mut wbuf), peer) { let _ = udp.send_to(p, a).await; }
            }
            r = udp.recv_from(&mut rbuf) => {
                let Ok((n, from)) = r else { continue };
                peer = Some(from);
                let mut res = tunn.decapsulate(None, &rbuf[..n], &mut wbuf);
                loop {
                    match res {
                        TunnResult::WriteToNetwork(p) => { let out = p.to_vec(); let _ = udp.send_to(&out, from).await; res = tunn.decapsulate(None, &[], &mut wbuf); }
                        TunnResult::WriteToTunnelV4(p, _) => { let _ = link.to_dev.send(p.to_vec()).await; break }
                        _ => break,
                    }
                }
            }
            _ = tick.tick() => {
                if let (TunnResult::WriteToNetwork(p), Some(a)) = (tunn.update_timers(&mut wbuf), peer) { let _ = udp.send_to(p, a).await; }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use boringtun::x25519::StaticSecret;

    fn pair() -> (Tunn, Tunn) {
        let (a, b) = (StaticSecret::random_from_rng(rand::rngs::OsRng), StaticSecret::random_from_rng(rand::rngs::OsRng));
        let (pa, pb) = (PublicKey::from(&a), PublicKey::from(&b));
        (Tunn::new(a, pb, None, None, 1, None), Tunn::new(b, pa, None, None, 2, None))
    }
    /// Zwei Tunnel handeln aus und tauschen ein IPv4-Paket aus.
    #[test]
    fn handshake_and_packet() {
        let (mut a, mut b) = pair();
        let mut buf = vec![0u8; 2048];
        let mut pkt = vec![0u8; 28];
        pkt[0] = 0x45; pkt[2] = 0; pkt[3] = 28; pkt[9] = 17; pkt[12..16].copy_from_slice(&[10, 77, 0, 5]); pkt[16..20].copy_from_slice(&[10, 77, 0, 6]);
        let mut to_b: Vec<Vec<u8>> = vec![];
        if let TunnResult::WriteToNetwork(p) = a.encapsulate(&pkt, &mut buf) { to_b.push(p.to_vec()); }
        let mut to_a: Vec<Vec<u8>> = vec![];
        let mut got = None;
        for _ in 0..8 {
            for w in std::mem::take(&mut to_b) {
                let mut res = b.decapsulate(None, &w, &mut buf);
                loop { match res {
                    TunnResult::WriteToNetwork(p) => { to_a.push(p.to_vec()); res = b.decapsulate(None, &[], &mut buf); }
                    TunnResult::WriteToTunnelV4(p, _) => { got = Some(p.to_vec()); break }
                    _ => break,
                } }
            }
            for w in std::mem::take(&mut to_a) {
                let mut res = a.decapsulate(None, &w, &mut buf);
                loop { match res {
                    TunnResult::WriteToNetwork(p) => { to_b.push(p.to_vec()); res = a.decapsulate(None, &[], &mut buf); }
                    _ => break,
                } }
            }
        }
        assert_eq!(got.as_deref(), Some(&pkt[..]));
        assert_eq!(src_v4(&pkt), Some(Ipv4Addr::new(10, 77, 0, 5)));
    }
}
