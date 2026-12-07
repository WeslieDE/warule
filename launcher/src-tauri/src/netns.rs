//! Rootloser Netzwerk-Namespace pro Spiel (Linux): Das Spiel sieht ein virtuelles Interface `wr0` mit seiner VPN-IP,
//! der Launcher-Helfer (dieses Programm mit `--ns-helper`) verschlüsselt den Verkehr per Userspace-WireGuard.
//! `pasta` liefert daneben das normale Internet; dem Host-System wird nichts hinzugefügt.
use crate::{tunnel::TunnelCfg, AppState};
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::{Arc, OnceLock}};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NetMode { Netns, Forward }

#[derive(Clone, Serialize)]
pub struct NetStatus { pub mode: NetMode, pub reason: Option<String> }

#[derive(Serialize, Deserialize)]
struct NsConf { tunnel: TunnelCfg, uid: u32, gid: u32, env: Vec<(String, Option<String>)> }

static PROBE: OnceLock<(NetStatus, Option<PathBuf>)> = OnceLock::new();

#[cfg(target_os = "linux")]
fn find_pasta() -> Option<PathBuf> {
    if let Ok(appdir) = std::env::var("APPDIR") {
        let p = PathBuf::from(appdir).join("usr/bin/pasta");
        if p.is_file() { return Some(p); }
    }
    std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join("pasta")).find(|p| p.is_file()))
}

/// Prüft einmalig, ob Namespaces + pasta + /dev/net/tun nutzbar sind.
pub fn status() -> NetStatus { PROBE.get_or_init(probe).0.clone() }

fn probe() -> (NetStatus, Option<PathBuf>) {
    #[cfg(not(target_os = "linux"))]
    { return (NetStatus { mode: NetMode::Forward, reason: Some(crate::config::tr("Netzwerk-Namespaces gibt es nur unter Linux", "Network namespaces are only available on Linux")) }, None); }
    #[cfg(target_os = "linux")]
    {
        let fwd = |r: String| (NetStatus { mode: NetMode::Forward, reason: Some(r) }, None);
        let Some(pasta) = find_pasta() else { return fwd(crate::config::tr("pasta nicht gefunden", "pasta not found")) };
        let mut c = std::process::Command::new(&pasta);
        c.args(["--config-net", "-t", "none", "-u", "none", "-T", "none", "-U", "none", "--", "sh", "-c", "test -w /dev/net/tun"]);
        // Im AppImage zeigt LD_LIBRARY_PATH auf mitgelieferte Bibliotheken, mit denen das System-`sh` abstürzt (z.B. readline) -> Prüfung scheitert fälschlich
        c.env_remove("LD_LIBRARY_PATH").env_remove("LD_PRELOAD");
        c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped());
        let Ok(mut child) = c.spawn() else { return fwd(crate::config::tr("pasta konnte nicht gestartet werden", "pasta could not be started")) };
        let t0 = std::time::Instant::now();
        let res = loop {
            match child.try_wait() {
                Ok(Some(s)) => break Some(s.success()),
                Ok(None) if t0.elapsed().as_secs() < 8 => std::thread::sleep(std::time::Duration::from_millis(30)),
                _ => { let _ = child.kill(); break None }
            }
        };
        match res {
            Some(true) => (NetStatus { mode: NetMode::Netns, reason: None }, Some(pasta)),
            _ => {
                let mut err = String::new();
                if let Some(mut e) = child.stderr.take() { use std::io::Read; let _ = e.read_to_string(&mut err); }
                let hint = if std::fs::read_to_string("/proc/sys/kernel/apparmor_restrict_unprivileged_userns").map(|s| s.trim() == "1").unwrap_or(false) {
                    crate::config::tr("Das System sperrt Benutzer-Namespaces (AppArmor)", "The system restricts user namespaces (AppArmor)")
                } else { crate::config::tr("Benutzer-Namespaces oder /dev/net/tun nicht verfügbar", "User namespaces or /dev/net/tun unavailable") };
                (NetStatus { mode: NetMode::Forward, reason: Some(if err.trim().is_empty() { hint } else { format!("{hint}: {}", err.trim().lines().last().unwrap_or("")) }) }, None)
            }
        }
    }
}

/// Verpackt den Spielstart in `pasta` + Helfer. Gibt den Befehl unverändert zurück, wenn kein Namespace möglich ist.
/// Zweiter Wert: true, wenn der Namespace tatsächlich verwendet wird.
pub async fn wrap(st: &Arc<AppState>, cmd: tokio::process::Command) -> (tokio::process::Command, bool) {
    #[cfg(not(target_os = "linux"))]
    { let _ = st; return (cmd, false); }
    #[cfg(target_os = "linux")]
    {
        let Some(pasta) = tokio::task::spawn_blocking(|| PROBE.get_or_init(probe).1.clone()).await.ok().flatten() else { return (cmd, false) };
        let Some(tunnel) = crate::wg::tunnel_cfg(st).await else { return (cmd, false) };
        let Ok(me) = std::env::current_exe() else { return (cmd, false) };
        let std_cmd = cmd.as_std();
        let conf = NsConf {
            tunnel, uid: unsafe { libc::getuid() }, gid: unsafe { libc::getgid() },
            env: std_cmd.get_envs().map(|(k, v)| (k.to_string_lossy().into(), v.map(|v| v.to_string_lossy().into()))).collect(),
        };
        let Ok(conf_json) = serde_json::to_string(&conf) else { return (cmd, false) };
        let mut c = tokio::process::Command::new(pasta);
        c.args(["--config-net", "-t", "none", "-u", "none", "-T", "none", "-U", "none", "--"]).arg(me).arg("--ns-helper").arg("--")
            .arg(std_cmd.get_program()).args(std_cmd.get_args()).env("WARULE_NS_CONF", conf_json);
        if let Some(d) = std_cmd.get_current_dir() { c.current_dir(d); }
        (c, true)
    }
}

// ---------- Helfer (läuft im Namespace) ----------
#[cfg(target_os = "linux")]
mod tun {
    use std::{io, net::Ipv4Addr, os::fd::{AsRawFd, RawFd}};
    #[repr(C)] struct IfReq { name: [u8; 16], data: [u8; 24] }
    pub struct Tun(pub RawFd);
    impl AsRawFd for Tun { fn as_raw_fd(&self) -> RawFd { self.0 } }
    impl Drop for Tun { fn drop(&mut self) { unsafe { libc::close(self.0); } } }

    fn req(name: &str) -> IfReq { let mut r = IfReq { name: [0; 16], data: [0; 24] }; r.name[..name.len()].copy_from_slice(name.as_bytes()); r }
    fn sin(ip: Ipv4Addr) -> [u8; 24] { let mut d = [0u8; 24]; d[0..2].copy_from_slice(&(libc::AF_INET as u16).to_ne_bytes()); d[4..8].copy_from_slice(&ip.octets()); d }
    fn ioctl(fd: RawFd, code: u64, r: &mut IfReq) -> io::Result<()> {
        if unsafe { libc::ioctl(fd, code as _, r as *mut IfReq) } < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    /// Legt `name` an, setzt Adresse/Netzmaske/MTU und aktiviert das Interface (die Route ins Netz setzt der Kernel).
    pub fn create(name: &str, ip: Ipv4Addr, prefix: u8, mtu: i32) -> io::Result<Tun> {
        let fd = unsafe { libc::open(c"/dev/net/tun".as_ptr(), libc::O_RDWR | libc::O_CLOEXEC | libc::O_NONBLOCK) };
        if fd < 0 { return Err(io::Error::last_os_error()); }
        let tun = Tun(fd);
        let mut r = req(name);
        r.data[0..2].copy_from_slice(&((libc::IFF_TUN | libc::IFF_NO_PI) as i16).to_ne_bytes());
        ioctl(fd, 0x400454ca, &mut r)?; // TUNSETIFF
        let s = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0) };
        if s < 0 { return Err(io::Error::last_os_error()); }
        let res = (|| {
            let mut a = req(name); a.data = sin(ip); ioctl(s, 0x8916, &mut a)?; // SIOCSIFADDR
            let mask = Ipv4Addr::from(u32::MAX.checked_shl(32 - prefix as u32).unwrap_or(0));
            let mut m = req(name); m.data = sin(mask); ioctl(s, 0x891c, &mut m)?; // SIOCSIFNETMASK
            let mut u = req(name); u.data[0..4].copy_from_slice(&mtu.to_ne_bytes()); ioctl(s, 0x8922, &mut u)?; // SIOCSIFMTU
            let mut f = req(name); ioctl(s, 0x8913, &mut f)?; // SIOCGIFFLAGS
            let flags = i16::from_ne_bytes([f.data[0], f.data[1]]) | (libc::IFF_UP | libc::IFF_RUNNING) as i16;
            f.data[0..2].copy_from_slice(&flags.to_ne_bytes()); ioctl(s, 0x8914, &mut f) // SIOCSIFFLAGS
        })();
        unsafe { libc::close(s); }
        res.map(|_| tun)
    }
    pub fn read(t: &Tun, buf: &mut [u8]) -> io::Result<usize> {
        let n = unsafe { libc::read(t.0, buf.as_mut_ptr() as *mut _, buf.len()) };
        if n < 0 { Err(io::Error::last_os_error()) } else { Ok(n as usize) }
    }
    pub fn write(t: &Tun, buf: &[u8]) { unsafe { libc::write(t.0, buf.as_ptr() as *const _, buf.len()); } }
}

#[cfg(target_os = "linux")]
fn write_proc(path: &std::ffi::CStr, data: &[u8]) -> std::io::Result<()> {
    unsafe {
        let fd = libc::open(path.as_ptr(), libc::O_WRONLY);
        if fd < 0 { return Err(std::io::Error::last_os_error()); }
        let n = libc::write(fd, data.as_ptr() as *const _, data.len());
        libc::close(fd);
        if n < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
    }
}

/// Einstieg des Helfers: TUN anlegen, Tunnel starten, Spiel als normaler Benutzer starten, mit dessen Exit-Code beenden.
#[cfg(target_os = "linux")]
pub fn helper_main(args: Vec<String>) -> ! {
    
    let args: Vec<String> = args.into_iter().skip_while(|a| a == "--").collect();
    let fail = |m: String| -> ! { eprintln!("[warule-ns] {m}"); std::process::exit(125) };
    let Some(prog) = args.first().cloned() else { fail("kein Programm".into()) };
    let conf: NsConf = match std::env::var("WARULE_NS_CONF").ok().and_then(|s| serde_json::from_str(&s).ok()) { Some(c) => c, None => fail("Konfiguration fehlt".into()) };
    std::env::remove_var("WARULE_NS_CONF");
    let invite_sock = std::env::var("WARULE_INVITE_SOCK").ok();
    std::env::remove_var("WARULE_INVITE_SOCK");
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap_or_else(|e| fail(e.to_string()));
    let code = rt.block_on(async move {
        let tun = match conf.tunnel.ip().ok_or("ungültige VPN-Adresse".to_string()).and_then(|ip| tun::create("wr0", ip, conf.tunnel.prefix(), 1420).map_err(|e| format!("TUN: {e}"))) {
            Ok(t) => std::sync::Arc::new(tokio::io::unix::AsyncFd::new(t).unwrap_or_else(|e| fail(e.to_string()))),
            Err(e) => fail(e),
        };
        // Tunnel: TUN <-> boringtun <-> UDP
        let (to_tunnel, from_dev) = tokio::sync::mpsc::channel::<Vec<u8>>(256);
        let (to_dev, mut from_tunnel) = tokio::sync::mpsc::channel::<Vec<u8>>(256);
        // Einladungen: Zustand des Spiels an den Launcher melden, eingespielte Pakete ins TUN schreiben
        let (ev_tx, mut ev_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let mut invite_connected = false;
        if let Some(sock) = invite_sock {
            if let Ok(s) = tokio::net::UnixStream::connect(&sock).await {
                invite_connected = true;
                use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
                let (r, mut w) = s.into_split();
                tokio::spawn(async move { while let Some(l) = ev_rx.recv().await { if w.write_all(l.as_bytes()).await.is_err() || w.write_all(b"\n").await.is_err() { break } } });
                let t3 = tun.clone();
                tokio::spawn(async move {
                    let mut lines = tokio::io::BufReader::new(r).lines();
                    while let Ok(Some(l)) = lines.next_line().await {
                        let Ok(v) = serde_json::from_str::<serde_json::Value>(&l) else { continue };
                        let (Some(src), Some(dst), Some(data)) = (v["src"].as_str().and_then(|s| s.parse().ok()), v["dst"].as_str().and_then(|s| s.parse().ok()), v["data"].as_str().and_then(|s| hex::decode(s).ok())) else { continue };
                        tun::write(t3.get_ref(), &crate::invite::ip_packet(src, dst, &data));
                    }
                });
            }
        }
        let ev2 = ev_tx.clone();
        let gate_on = invite_connected;
        let t1 = tun.clone();
        tokio::spawn(async move {
            let mut buf = vec![0u8; 65536];
            let mut last: Option<crate::invite::GameState> = None;
            let mut sniffer = crate::invite::Sniffer::default();
            loop {
                let Ok(mut g) = t1.readable().await else { break };
                match g.try_io(|f| tun::read(f.get_ref(), &mut buf)) {
                    Ok(Ok(n)) => {
                        if let Some(s) = sniffer.packet(&buf[..n]) {
                            if last.as_ref() != Some(&s) {
                                let _ = ev_tx.send(serde_json::json!({"lobby": s.lobby, "connect": s.connect}).to_string());
                                last = Some(s);
                            }
                        }
                        if to_tunnel.send(buf[..n].to_vec()).await.is_err() { break }
                    }
                    Ok(Err(_)) => break,
                    Err(_) => continue,
                }
            }
        });
        let t2 = tun.clone();
        tokio::spawn(async move {
            // Einladungen, die das Spiel eines Freundes direkt per gbe schickt, werden entschärft und dem Launcher gemeldet (dort Abfrage)
            let mut gate = crate::invite::Gate::default();
            while let Some(mut p) = from_tunnel.recv().await {
                if gate_on { for i in gate.packet(&mut p) { let _ = ev2.send(serde_json::json!({"invite": {"src": i.src, "lobby": i.lobby, "connect": i.connect}}).to_string()); } }
                tun::write(t2.get_ref(), &p);
            }
        });
        let tcfg = conf.tunnel.clone();
        tokio::spawn(async move {
            if let Err(e) = crate::tunnel::pump(&tcfg, crate::tunnel::Link { from_dev, to_dev }).await { eprintln!("[warule-ns] Tunnel beendet: {e}"); }
        });
        // Spiel: eigener User-Namespace, der die ursprüngliche UID/GID wieder abbildet (Wine/pressure-vessel laufen nicht als root)
        let mut c = tokio::process::Command::new(&prog);
        c.args(&args[1..]);
        for (k, v) in &conf.env { match v { Some(v) => { c.env(k, v); } None => { c.env_remove(k); } } }
        let uid_map = std::ffi::CString::new(format!("{} 0 1", conf.uid)).unwrap();
        let gid_map = std::ffi::CString::new(format!("{} 0 1", conf.gid)).unwrap();
        unsafe {
            c.pre_exec(move || {
                if libc::unshare(libc::CLONE_NEWUSER) != 0 { return Err(std::io::Error::last_os_error()); }
                write_proc(c"/proc/self/setgroups", b"deny")?;
                write_proc(c"/proc/self/uid_map", uid_map.as_bytes())?;
                write_proc(c"/proc/self/gid_map", gid_map.as_bytes())
            });
        }
        match c.spawn() {
            Ok(mut ch) => match ch.wait().await { Ok(s) => s.code().unwrap_or(128 + std::os::unix::process::ExitStatusExt::signal(&s).unwrap_or(0)), Err(_) => 125 },
            Err(e) => { eprintln!("[warule-ns] Start fehlgeschlagen: {e}"); 127 }
        }
    });
    std::process::exit(code)
}
#[cfg(not(target_os = "linux"))]
pub fn helper_main(_args: Vec<String>) -> ! { std::process::exit(1) }
