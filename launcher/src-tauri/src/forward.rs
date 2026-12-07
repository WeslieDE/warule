//! Port-Weiterleitung (Fallback ohne Netzwerk-Namespace): Userspace-Netzwerkstack (smoltcp) hinter dem WireGuard-Tunnel.
//! Ausgehend: pro Freund eine lokale Adresse 127.77.0.<N> (N = letzte Stelle der VPN-IP); Verbindungen dorthin gehen
//! durch den Tunnel zu <VPN-IP>:<gleicher Port>. Eingehend: Verbindungen der Freunde an unsere VPN-IP:<Port> werden
//! an 127.0.0.1:<Port> (das Spiel) weitergereicht.
use crate::tunnel::{self, Link, TunnelCfg};
use smoltcp::{
    iface::{Config, Interface, SocketHandle, SocketSet},
    phy::{self, Device, DeviceCapabilities, Medium},
    socket::{tcp, udp},
    time::Instant,
    wire::{HardwareAddress, IpAddress, IpCidr, IpEndpoint, Ipv4Address},
};
use std::{collections::{HashMap, VecDeque}, net::{Ipv4Addr, SocketAddr}, sync::Arc, time::Duration};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::{TcpListener, TcpStream, UdpSocket}, sync::{mpsc, Notify}, task::JoinHandle};
use warule_proto::{NetPort, WgPeer};

/// Lokale Adresse, unter der der Freund mit dieser VPN-IP erreichbar ist.
pub fn loopback_for(vpn_ip: &str) -> Option<String> {
    let last: u8 = vpn_ip.rsplit('.').next()?.parse().ok()?;
    Some(format!("127.77.0.{last}"))
}

/// Laufende Weiterleitung; beim Verwerfen werden alle Aufgaben beendet.
pub struct Forwarder { tasks: Vec<JoinHandle<()>> }
impl Drop for Forwarder { fn drop(&mut self) { for t in &self.tasks { t.abort(); } } }

/// Spielstart ohne Namespace: Weiterleitung für die Ports des Spiels starten.
pub async fn on_start(st: &std::sync::Arc<crate::AppState>, id: &str) {
    use crate::Lk;
    let mut ports = st.games_cache.lk().iter().find(|m| m.id == id).map(|m| { let mut p = m.net_ports.clone(); if crate::steamemu::has_lib(&std::path::PathBuf::from(st.cfg.lk().installed.iter().find(|g| g.id == id).map(|g| g.path.clone()).unwrap_or_default())) { p.push(NetPort { proto: "udp".into(), port: crate::steamemu::PORT }); p.push(NetPort { proto: "tcp".into(), port: crate::steamemu::PORT }); } p }).unwrap_or_default();
    ports.dedup_by(|a, b| a.proto == b.proto && a.port == b.port);
    let Some(cfg) = crate::wg::tunnel_cfg(st).await else { return };
    let peers = st.peers.lk().clone();
    st.forwarders.lk().insert(id.to_string(), start(cfg, peers, ports, Transport::Connect));
}

pub enum Transport { Connect, Serve(u16) }

struct Dev { rx: VecDeque<Vec<u8>>, tx: mpsc::Sender<Vec<u8>>, mtu: usize }
struct Rx(Vec<u8>);
struct Tx(mpsc::Sender<Vec<u8>>);
impl phy::RxToken for Rx { fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R { f(&self.0) } }
impl phy::TxToken for Tx {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, len: usize, f: F) -> R { let mut b = vec![0u8; len]; let r = f(&mut b); let _ = self.0.try_send(b); r }
}
impl Device for Dev {
    type RxToken<'a> = Rx;
    type TxToken<'a> = Tx;
    fn receive(&mut self, _: Instant) -> Option<(Rx, Tx)> { self.rx.pop_front().map(|p| (Rx(p), Tx(self.tx.clone()))) }
    fn transmit(&mut self, _: Instant) -> Option<Tx> { Some(Tx(self.tx.clone())) }
    fn capabilities(&self) -> DeviceCapabilities { let mut c = DeviceCapabilities::default(); c.medium = Medium::Ip; c.max_transmission_unit = self.mtu; c }
}

enum Cmd {
    Tcp { peer: Ipv4Addr, port: u16, to_app: mpsc::Sender<Vec<u8>>, from_app: mpsc::Receiver<Vec<u8>> },
    UdpOut { peer: Ipv4Addr, port: u16, src: SocketAddr, data: Vec<u8>, reply: mpsc::Sender<(SocketAddr, Vec<u8>)> },
    UdpIn { port: u16, remote: IpEndpoint, data: Vec<u8> },
}

struct Conn { h: SocketHandle, to_app: Option<mpsc::Sender<Vec<u8>>>, from_app: mpsc::Receiver<Vec<u8>>, pending: Vec<u8>, app_closed: bool }

fn v4(a: Ipv4Addr) -> IpAddress { IpAddress::Ipv4(Ipv4Address::from(a)) }
fn tcp_socket() -> tcp::Socket<'static> { tcp::Socket::new(tcp::SocketBuffer::new(vec![0; 65536]), tcp::SocketBuffer::new(vec![0; 65536])) }
fn udp_socket() -> udp::Socket<'static> {
    udp::Socket::new(udp::PacketBuffer::new(vec![udp::PacketMetadata::EMPTY; 64], vec![0; 65536]), udp::PacketBuffer::new(vec![udp::PacketMetadata::EMPTY; 64], vec![0; 65536]))
}
fn now(t0: std::time::Instant) -> Instant { Instant::from_millis(t0.elapsed().as_millis() as i64) }

/// Kopiert zwischen einer lokalen TCP-Verbindung und dem Manager.
/// `sniff`: Strom des gbe-Ports mitlesen (Friend-Zustand für Einladungen)
async fn bridge(stream: TcpStream, to_mgr: mpsc::Sender<Vec<u8>>, mut from_mgr: mpsc::Receiver<Vec<u8>>, notify: Arc<Notify>, sniff: bool) {
    let _ = stream.set_nodelay(true);
    let (mut r, mut w) = stream.into_split();
    let n2 = notify.clone();
    let up = async move {
        let mut b = vec![0u8; 16384];
        let mut framer = crate::invite::Framer::default();
        loop {
            match r.read(&mut b).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if sniff { if let Some(s) = framer.push(&b[..n]) { crate::invite::set_state(Some(s)); } } if to_mgr.send(b[..n].to_vec()).await.is_err() { break } n2.notify_one(); }
            }
        }
        drop(to_mgr);
        n2.notify_one();
    };
    let down = async move {
        let mut walker = crate::invite::Walker::default();
        while let Some(mut d) = from_mgr.recv().await {
            // Einladungen, die das Spiel eines Freundes direkt per gbe schickt, entschärfen; der Launcher fragt erst nach
            if sniff { let mut inv = vec![]; walker.run(&mut d, &mut inv); for i in inv { crate::invite::on_gbe_invite(i); } }
            if w.write_all(&d).await.is_err() { break }
        }
        let _ = w.shutdown().await;
    };
    tokio::join!(up, down);
}

pub fn start(cfg: TunnelCfg, peers: Vec<WgPeer>, ports: Vec<NetPort>, transport: Transport) -> Forwarder {
    let mut tasks: Vec<JoinHandle<()>> = vec![];
    let (to_tunnel, from_dev) = mpsc::channel::<Vec<u8>>(1024);
    let (to_dev, from_tunnel) = mpsc::channel::<Vec<u8>>(1024);
    let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>(1024);
    let notify = Arc::new(Notify::new());
    let c2 = cfg.clone();
    tasks.push(tokio::spawn(async move {
        let r = match transport { Transport::Connect => tunnel::pump(&c2, Link { from_dev, to_dev }).await, Transport::Serve(p) => tunnel::serve(&c2, p, Link { from_dev, to_dev }).await };
        if let Err(e) = r { crate::log(&format!("Tunnel beendet: {e}")); }
    }));
    let Some(my_ip) = cfg.ip() else { return Forwarder { tasks } };
    tasks.push(tokio::spawn(manager(my_ip, cfg.prefix(), ports.clone(), from_tunnel, to_tunnel, cmd_rx, notify.clone())));

    // Ausgehend: lokale Listener je Freund und Port
    for p in &peers {
        let (Ok(peer), Some(lo)) = (p.ip.parse::<Ipv4Addr>(), loopback_for(&p.ip)) else { continue };
        for np in &ports {
            let (cmd_tx, notify, lo, port) = (cmd_tx.clone(), notify.clone(), lo.clone(), np.port);
            if np.proto == "tcp" {
                tasks.push(tokio::spawn(async move {
                    let l = match TcpListener::bind((lo.as_str(), port)).await { Ok(l) => l, Err(e) => { crate::log(&format!("{lo}:{port} (TCP): {e}")); return } };
                    loop {
                        let Ok((s, _)) = l.accept().await else { continue };
                        let (a_tx, a_rx) = mpsc::channel(64);
                        let (m_tx, m_rx) = mpsc::channel(64);
                        if cmd_tx.send(Cmd::Tcp { peer, port, to_app: m_tx, from_app: a_rx }).await.is_err() { return }
                        notify.notify_one();
                        tokio::spawn(bridge(s, a_tx, m_rx, notify.clone(), port == crate::steamemu::PORT));
                    }
                }));
            } else {
                tasks.push(tokio::spawn(async move {
                    let sock = match UdpSocket::bind((lo.as_str(), port)).await { Ok(s) => Arc::new(s), Err(e) => { crate::log(&format!("{lo}:{port} (UDP): {e}")); return } };
                    let (r_tx, mut r_rx) = mpsc::channel::<(SocketAddr, Vec<u8>)>(256);
                    let s2 = sock.clone();
                    tokio::spawn(async move { while let Some((to, d)) = r_rx.recv().await { let _ = s2.send_to(&d, to).await; } });
                    let mut buf = vec![0u8; 65536];
                    loop {
                        let Ok((n, src)) = sock.recv_from(&mut buf).await else { continue };
                    if port == crate::steamemu::PORT { crate::invite::sniff_payload(&buf[..n]); }
                        if cmd_tx.send(Cmd::UdpOut { peer, port, src, data: buf[..n].to_vec(), reply: r_tx.clone() }).await.is_err() { return }
                        notify.notify_one();
                    }
                }));
            }
        }
    }
    drop(cmd_tx);
    Forwarder { tasks }
}

async fn manager(my_ip: Ipv4Addr, prefix: u8, ports: Vec<NetPort>, mut from_tunnel: mpsc::Receiver<Vec<u8>>, to_tunnel: mpsc::Sender<Vec<u8>>, mut cmds: mpsc::Receiver<Cmd>, notify: Arc<Notify>) {
    let t0 = std::time::Instant::now();
    let mut dev = Dev { rx: VecDeque::new(), tx: to_tunnel, mtu: 1420 };
    let mut iface = Interface::new(Config::new(HardwareAddress::Ip), &mut dev, now(t0));
    iface.update_ip_addrs(|a| { let _ = a.push(IpCidr::new(v4(my_ip), prefix)); });
    let mut sockets = SocketSet::new(vec![]);
    let mut tcp_listen: HashMap<u16, SocketHandle> = HashMap::new();
    let mut udp_socks: HashMap<u16, SocketHandle> = HashMap::new();
    for p in &ports {
        if p.proto == "tcp" {
            let mut s = tcp_socket();
            if s.listen(p.port).is_ok() { tcp_listen.insert(p.port, sockets.add(s)); }
        } else {
            let mut s = udp_socket();
            if s.bind(p.port).is_ok() { udp_socks.insert(p.port, sockets.add(s)); }
        }
    }
    let (inner_tx, mut inner_rx) = mpsc::channel::<Cmd>(1024); // UdpIn aus eingehenden Sitzungen
    let mut conns: Vec<Conn> = vec![];
    let mut out_udp: HashMap<(Ipv4Addr, u16), (SocketAddr, mpsc::Sender<(SocketAddr, Vec<u8>)>)> = HashMap::new();
    let mut in_udp: HashMap<(Ipv4Addr, u16, u16), mpsc::Sender<Vec<u8>>> = HashMap::new();
    let mut next_port: u16 = 49152;

    loop {
        while let Ok(p) = from_tunnel.try_recv() { dev.rx.push_back(p); }
        let mut batch = vec![];
        while let Ok(c) = cmds.try_recv() { batch.push(c); }
        while let Ok(c) = inner_rx.try_recv() { batch.push(c); }
        for c in batch {
            match c {
                Cmd::Tcp { peer, port, to_app, from_app } => {
                    let mut s = tcp_socket();
                    next_port = if next_port >= 65000 { 49152 } else { next_port + 1 };
                    if s.connect(iface.context(), (v4(peer), port), next_port).is_ok() {
                        conns.push(Conn { h: sockets.add(s), to_app: Some(to_app), from_app, pending: vec![], app_closed: false });
                    }
                }
                Cmd::UdpOut { peer, port, src, data, reply } => {
                    out_udp.insert((peer, port), (src, reply));
                    if let Some(h) = udp_socks.get(&port) { let _ = sockets.get_mut::<udp::Socket>(*h).send_slice(&data, IpEndpoint::new(v4(peer), port)); }
                }
                Cmd::UdpIn { port, remote, data } => {
                    if let Some(h) = udp_socks.get(&port) { let _ = sockets.get_mut::<udp::Socket>(*h).send_slice(&data, remote); }
                }
            }
        }
        iface.poll(now(t0), &mut dev, &mut sockets);

        // eingehende TCP-Verbindungen annehmen
        for (port, h) in tcp_listen.clone() {
            if sockets.get::<tcp::Socket>(h).is_active() {
                let (a_tx, a_rx) = mpsc::channel::<Vec<u8>>(64);
                let (m_tx, m_rx) = mpsc::channel::<Vec<u8>>(64);
                conns.push(Conn { h, to_app: Some(m_tx), from_app: a_rx, pending: vec![], app_closed: false });
                let n = notify.clone();
                tokio::spawn(async move { if let Ok(s) = TcpStream::connect(("127.0.0.1", port)).await { bridge(s, a_tx, m_rx, n, port == crate::steamemu::PORT).await; } });
                let mut s = tcp_socket();
                let _ = s.listen(port);
                tcp_listen.insert(port, sockets.add(s));
            }
        }
        // TCP-Verbindungen bedienen
        let mut dead = vec![];
        for (i, c) in conns.iter_mut().enumerate() {
            let s = sockets.get_mut::<tcp::Socket>(c.h);
            if let Some(tx) = &c.to_app {
                while s.can_recv() && tx.capacity() > 0 {
                    match s.recv(|b| { let n = b.len().min(16384); (n, b[..n].to_vec()) }) { Ok(v) if !v.is_empty() => { let _ = tx.try_send(v); } _ => break }
                }
                // Gegenseite hat geschlossen (FIN erhalten) und alles Empfangene ist ausgeliefert
                if matches!(s.state(), tcp::State::CloseWait | tcp::State::LastAck | tcp::State::Closing | tcp::State::TimeWait | tcp::State::Closed) && !s.can_recv() { c.to_app = None; }
            }
            loop {
                if c.pending.is_empty() && !c.app_closed {
                    match c.from_app.try_recv() { Ok(v) => c.pending = v, Err(mpsc::error::TryRecvError::Empty) => break, Err(_) => { c.app_closed = true; break } }
                }
                if c.pending.is_empty() || !s.can_send() { break }
                match s.send_slice(&c.pending) { Ok(n) if n > 0 => { c.pending.drain(..n); } _ => break }
            }
            if c.app_closed && c.pending.is_empty() && s.may_send() { s.close(); }
            if s.state() == tcp::State::Closed || (s.state() == tcp::State::TimeWait && c.to_app.is_none()) { dead.push(i); }
        }
        for i in dead.into_iter().rev() { let c = conns.swap_remove(i); sockets.remove(c.h); }
        // UDP
        for (port, h) in udp_socks.clone() {
            let mut got = vec![];
            { let s = sockets.get_mut::<udp::Socket>(h); let mut buf = vec![0u8; 65536]; while let Ok((n, meta)) = s.recv_slice(&mut buf) { got.push((meta.endpoint, buf[..n].to_vec())); } }
            for (remote, data) in got {
                let IpAddress::Ipv4(ra) = remote.addr else { continue };
                let rip = Ipv4Addr::from(ra);
                if let Some((src, reply)) = out_udp.get(&(rip, port)).filter(|_| remote.port == port) { let _ = reply.try_send((*src, data)); continue; }
                let key = (rip, remote.port, port);
                if in_udp.get(&key).map(|t| t.is_closed()).unwrap_or(true) {
                    let (tx, mut rx) = mpsc::channel::<Vec<u8>>(256);
                    let inner = inner_tx.clone();
                    let n = notify.clone();
                    tokio::spawn(async move {
                        let Ok(sock) = UdpSocket::bind("127.0.0.1:0").await else { return };
                        if sock.connect(("127.0.0.1", port)).await.is_err() { return }
                        let mut buf = vec![0u8; 65536];
                        loop {
                            tokio::select! {
                                d = rx.recv() => { let Some(d) = d else { return }; let _ = sock.send(&d).await; }
                                r = sock.recv(&mut buf) => { let Ok(len) = r else { return }; let _ = inner.send(Cmd::UdpIn { port, remote, data: buf[..len].to_vec() }).await; n.notify_one(); }
                                _ = tokio::time::sleep(Duration::from_secs(120)) => return,
                            }
                        }
                    });
                    in_udp.insert(key, tx);
                }
                if let Some(t) = in_udp.get(&key) { let _ = t.try_send(data); }
            }
        }
        iface.poll(now(t0), &mut dev, &mut sockets);

        let delay = iface.poll_delay(now(t0), &sockets).map(|d| Duration::from_micros(d.total_micros())).unwrap_or(Duration::from_millis(50)).min(Duration::from_millis(20));
        tokio::select! {
            p = from_tunnel.recv() => { match p { Some(p) => dev.rx.push_back(p), None => return } }
            _ = notify.notified() => {}
            _ = tokio::time::sleep(delay) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine};
    use boringtun::x25519::{PublicKey, StaticSecret};

    /// Zwei Weiterleitungen über einen echten Tunnel (loopback): TCP- und UDP-Echo durch "Freund" B.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn tcp_and_udp_through_tunnel() {
        let (ska, skb) = (StaticSecret::random_from_rng(rand::rngs::OsRng), StaticSecret::random_from_rng(rand::rngs::OsRng));
        let (pka, pkb) = (PublicKey::from(&ska), PublicKey::from(&skb));
        let (tport, uport, wg_port) = (47711u16, 47712u16, 47713u16);
        // Echo-Server (das "Spiel" von B)
        let l = TcpListener::bind(("127.0.0.1", tport)).await.unwrap();
        tokio::spawn(async move { loop { let (mut s, _) = l.accept().await.unwrap(); tokio::spawn(async move { let mut b = vec![0u8; 4096]; while let Ok(n) = s.read(&mut b).await { if n == 0 || s.write_all(&b[..n]).await.is_err() { break } } }); } });
        let u = UdpSocket::bind(("127.0.0.1", uport)).await.unwrap();
        tokio::spawn(async move { let mut b = vec![0u8; 4096]; loop { let (n, f) = u.recv_from(&mut b).await.unwrap(); let _ = u.send_to(&b[..n], f).await; } });
        let ports = vec![NetPort { proto: "tcp".into(), port: tport }, NetPort { proto: "udp".into(), port: uport }];
        let cfg_b = TunnelCfg { private_key: STANDARD.encode(skb.to_bytes()), server_public_key: STANDARD.encode(pka.as_bytes()), endpoint: String::new(), address: "10.77.0.6/24".into(), allowed: vec!["10.77.0.5".into()] };
        let _b = start(cfg_b, vec![], ports.clone(), Transport::Serve(wg_port));
        let cfg_a = TunnelCfg { private_key: STANDARD.encode(ska.to_bytes()), server_public_key: STANDARD.encode(pkb.as_bytes()), endpoint: format!("127.0.0.1:{wg_port}"), address: "10.77.0.5/24".into(), allowed: vec!["10.77.0.6".into()] };
        let peers = vec![WgPeer { user_id: 2, username: "b".into(), ip: "10.77.0.6".into() }];
        let _a = start(cfg_a, peers, ports, Transport::Connect);
        tokio::time::sleep(Duration::from_millis(500)).await;
        // TCP
        let c = tokio::time::timeout(Duration::from_secs(5), TcpStream::connect(("127.77.0.6", tport))).await.unwrap().unwrap();
        let msg = vec![7u8; 100_000]; // größer als ein Paket
        let (mut r, mut wr) = c.into_split();
        let m = msg.clone();
        tokio::spawn(async move { wr.write_all(&m).await.unwrap(); wr });
        let mut got = vec![0u8; msg.len()];
        tokio::time::timeout(Duration::from_secs(10), r.read_exact(&mut got)).await.expect("TCP-Echo Timeout").unwrap();
        assert_eq!(got, msg);
        // UDP
        let cu = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        cu.send_to(b"ping-udp", ("127.77.0.6", uport)).await.unwrap();
        let mut b = [0u8; 64];
        let (n, _) = tokio::time::timeout(Duration::from_secs(5), cu.recv_from(&mut b)).await.expect("UDP-Echo Timeout").unwrap();
        assert_eq!(&b[..n], b"ping-udp");
    }
}
