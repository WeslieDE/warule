//! Selbsttest des Namespace-Tunnels ohne Server: Host-Peer (boringtun) beantwortet Pings aus einem pasta-Namespace.
//! Aufruf: cargo run -p warule-launcher --example nstest
use base64::{engine::general_purpose::STANDARD, Engine};
use boringtun::x25519::{PublicKey, StaticSecret};
use warule_launcher_lib::tunnel::{Link, TunnelCfg};

fn icmp_reply(p: &[u8]) -> Option<Vec<u8>> {
    if p.len() < 28 || p[0] >> 4 != 4 || p[9] != 1 || p[20] != 8 { return None; }
    let mut r = p.to_vec();
    let (s, d) = (p[12..16].to_vec(), p[16..20].to_vec());
    r[12..16].copy_from_slice(&d); r[16..20].copy_from_slice(&s);
    r[20] = 0; r[22] = 0; r[23] = 0;
    let mut sum: u32 = 0;
    for c in r[20..].chunks(2) { sum += u16::from_be_bytes([c[0], *c.get(1).unwrap_or(&0)]) as u32; }
    while sum >> 16 != 0 { sum = (sum & 0xffff) + (sum >> 16); }
    r[22..24].copy_from_slice(&(!(sum as u16)).to_be_bytes());
    // IP-Header-Prüfsumme neu
    r[10] = 0; r[11] = 0;
    let mut s2: u32 = 0;
    for c in r[..20].chunks(2) { s2 += u16::from_be_bytes([c[0], c[1]]) as u32; }
    while s2 >> 16 != 0 { s2 = (s2 & 0xffff) + (s2 >> 16); }
    r[10..12].copy_from_slice(&(!(s2 as u16)).to_be_bytes());
    Some(r)
}

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
fn main() {
    let a = std::env::args().collect::<Vec<_>>();
    if a.get(1).map(|s| s == "--ns-helper").unwrap_or(false) { warule_launcher_lib::ns_helper(a[2..].to_vec()); }
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(host());
}

#[cfg(target_os = "linux")]
async fn host() {
    let (ska, skb) = (StaticSecret::random_from_rng(rand::rngs::OsRng), StaticSecret::random_from_rng(rand::rngs::OsRng));
    let (pka, pkb) = (PublicKey::from(&ska), PublicKey::from(&skb));
    // Host-Peer B: lauscht auf 127.0.0.1:PORT; Pakete von A werden (wenn ICMP-Echo) beantwortet.
    // Hinweis: pump() verbindet aktiv zu einem Endpoint -> B nutzt einen Hilfs-UDP-Socket und leitet an A's Tunn weiter.
    let port = 41999u16;
    let bcfg = TunnelCfg { private_key: STANDARD.encode(skb.to_bytes()), server_public_key: STANDARD.encode(pka.as_bytes()), endpoint: String::new(), address: "10.77.0.6/24".into(), allowed: vec!["10.77.0.5".into()] };
    let (to_b, from_dev) = tokio::sync::mpsc::channel::<Vec<u8>>(64);
    let (to_dev, mut from_tunnel) = tokio::sync::mpsc::channel::<Vec<u8>>(64);
    tokio::spawn(async move { let _ = warule_launcher_lib::tunnel::serve(&bcfg, port, Link { from_dev, to_dev }).await; });
    tokio::spawn(async move { while let Some(p) = from_tunnel.recv().await { if let Some(r) = icmp_reply(&p) { let _ = to_b.send(r).await; } } });
    let acfg = TunnelCfg { private_key: STANDARD.encode(ska.to_bytes()), server_public_key: STANDARD.encode(pkb.as_bytes()), endpoint: format!("192.168.55.1:{port}"), address: "10.77.0.5/24".into(), allowed: vec!["10.77.0.6".into()] };
    let gw = std::env::var("NSTEST_GW").unwrap_or_default();
    let mut acfg = acfg; if !gw.is_empty() { acfg.endpoint = format!("{gw}:{port}"); }
    let conf = serde_json::json!({"tunnel": acfg, "uid": unsafe { libc_getuid() }, "gid": unsafe { libc_getgid() }, "env": []});
    let me = std::env::current_exe().unwrap();
    let st = tokio::process::Command::new("pasta").args(["--config-net","-t","none","-u","none","-T","none","-U","none","--"]).arg(me).args(["--ns-helper","--","sh","-c","id -u; ip -br addr show wr0; sleep 2; ping -c 3 -W 2 10.77.0.6"]).env("WARULE_NS_CONF", conf.to_string()).status().await.unwrap();
    println!("ping exit: {st}");
}
#[cfg(target_os = "linux")]
extern "C" { #[link_name = "getuid"] fn libc_getuid() -> u32; #[link_name = "getgid"] fn libc_getgid() -> u32; }
