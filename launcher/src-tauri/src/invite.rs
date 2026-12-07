//! Einladungen ersetzen das Steam-Overlay: Der Launcher liest aus dem ausgehenden gbe_fork-Verkehr des Spiels mit, ob es in einer
//! Lobby ist bzw. einen Rich-Presence-`connect`-String gesetzt hat (Friend-Nachrichten). Beim Einladen geht dieser Zustand über den
//! Server an den Freund. Nimmt der Freund an, spielt sein Launcher dieselbe Nachricht ein, die gbe_fork sonst vom Absender bekäme
//! (`Friend_Messages` LOBBY_INVITE / GAME_INVITE) – das Spiel erhält `LobbyInvite_t`/`GameLobbyJoinRequested_t` bzw.
//! `GameRichPresenceJoinRequested_t` also genau wie vom Overlay. Läuft das Spiel noch nicht, wird es mit `+connect_lobby <id>` bzw.
//! dem Connect-String als Startargumenten gestartet (wie bei Steam).
//! Die Protobuf-Nachrichten sind klein; Lesen/Schreiben ist hier von Hand umgesetzt (Schema: gbe_fork `dll/net.proto`).
use crate::{AppState, Lk};
use serde::Serialize;
use std::{net::Ipv4Addr, sync::{Mutex, OnceLock}};
use tauri::Emitter;
use warule_proto::WsClient;

const PORT: u16 = crate::steamemu::PORT;
/// Einladungen verfallen nach dieser Zeit.
const TTL_SECS: i64 = 15 * 60;
const MAX_PENDING: usize = 20;

/// Was das eigene Spiel gerade zum Beitreten anbietet.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct GameState { pub lobby: Option<u64>, pub connect: Option<String> }

// ---------- Protobuf (Handarbeit) ----------
fn get_varint(b: &[u8], p: &mut usize) -> Option<u64> {
    let (mut v, mut shift) = (0u64, 0);
    loop {
        let x = *b.get(*p)?; *p += 1;
        if shift > 63 { return None; }
        v |= u64::from(x & 0x7f) << shift;
        if x & 0x80 == 0 { return Some(v); }
        shift += 7;
    }
}
fn put_varint(o: &mut Vec<u8>, mut v: u64) { while v >= 0x80 { o.push((v as u8) | 0x80); v >>= 7; } o.push(v as u8); }
fn put_len(o: &mut Vec<u8>, field: u32, data: &[u8]) { put_varint(o, u64::from(field << 3 | 2)); put_varint(o, data.len() as u64); o.extend_from_slice(data); }
fn put_num(o: &mut Vec<u8>, field: u32, v: u64) { put_varint(o, u64::from(field << 3)); put_varint(o, v); }

enum Val<'a> { Num(u64), Bytes(&'a [u8]) }
/// Alle Felder einer Nachricht; bricht bei kaputten Daten ab (None).
fn fields(b: &[u8]) -> Option<Vec<(u32, Val<'_>)>> {
    let (mut p, mut out) = (0usize, vec![]);
    while p < b.len() {
        let tag = get_varint(b, &mut p)?;
        let f = (tag >> 3) as u32;
        match tag & 7 {
            0 => out.push((f, Val::Num(get_varint(b, &mut p)?))),
            1 => { p = p.checked_add(8).filter(|e| *e <= b.len())?; }
            2 => { let n = get_varint(b, &mut p)? as usize; let e = p.checked_add(n).filter(|e| *e <= b.len())?; out.push((f, Val::Bytes(&b[p..e]))); p = e; }
            5 => { p = p.checked_add(4).filter(|e| *e <= b.len())?; }
            _ => return None,
        }
    }
    Some(out)
}

/// `Common_Message` mit `Friend` (Feld 9) des Absenders: Lobby-ID und `connect`-Rich-Presence. None, wenn es keine solche Nachricht ist.
pub fn parse_friend(payload: &[u8]) -> Option<GameState> {
    let top = fields(payload)?;
    let source = top.iter().find_map(|(f, v)| match (f, v) { (1, Val::Num(n)) => Some(*n), _ => None }).unwrap_or(0);
    let friend = top.iter().find_map(|(f, v)| match (f, v) { (9, Val::Bytes(b)) => Some(*b), _ => None })?;
    let mut st = GameState::default();
    let mut id = 0;
    for (f, v) in fields(friend)? {
        match (f, v) {
            (1, Val::Num(n)) => id = n,
            (5, Val::Num(n)) => st.lobby = Some(n).filter(|n| *n != 0),
            (3, Val::Bytes(e)) => {
                let kv = fields(e)?;
                let key = kv.iter().find_map(|(f, v)| match (f, v) { (1, Val::Bytes(b)) => Some(*b), _ => None });
                if key == Some(b"connect") {
                    st.connect = kv.iter().find_map(|(f, v)| match (f, v) { (2, Val::Bytes(b)) => Some(String::from_utf8_lossy(b).trim_end_matches('\0').to_string()), _ => None }).filter(|c| !c.is_empty());
                }
            }
            _ => {}
        }
    }
    // nur Nachrichten über den Absender selbst (nicht weitergereichte Daten anderer)
    (source == 0 || id == source).then_some(st)
}

/// `Common_Message` mit `Friend_Messages`, wie sie gbe_fork beim Einladen verschickt.
pub fn build_invite(src: u64, dst: u64, lobby: Option<u64>, connect: Option<&str>) -> Vec<u8> {
    let mut fm = vec![];
    match (lobby, connect) {
        (Some(l), _) => { put_num(&mut fm, 1, 0); put_num(&mut fm, 2, l); }
        (None, Some(c)) => { put_num(&mut fm, 1, 1); put_len(&mut fm, 3, c.as_bytes()); }
        _ => {}
    }
    let mut m = vec![];
    put_num(&mut m, 1, src); put_num(&mut m, 2, dst); put_len(&mut m, 11, &fm);
    m
}

/// `Common_Message` mit `Friend` (nur Id + Name, ohne AppID): macht den Freund in `GetFriendCount`/`GetFriendByIndex` sichtbar.
pub fn build_friend(id: u64, name: &str, appid: u32) -> Vec<u8> {
    let mut f = vec![]; put_num(&mut f, 1, id); put_len(&mut f, 2, name.as_bytes());
    if appid != 0 { put_num(&mut f, 4, u64::from(appid)); }
    let mut m = vec![]; put_num(&mut m, 1, id); put_len(&mut m, 9, &f);
    m
}

// ---------- IP-Pakete (Namespace-Helfer) ----------
/// IPv4/UDP-Paket (ohne UDP-Prüfsumme) von `src` an `dst`, Port jeweils der gbe-Port.
pub fn ip_packet(src: Ipv4Addr, dst: Ipv4Addr, payload: &[u8]) -> Vec<u8> {
    let total = 28 + payload.len();
    let mut h = vec![0x45, 0, (total >> 8) as u8, total as u8, 0, 0, 0x40, 0, 64, 17, 0, 0];
    h.extend_from_slice(&src.octets()); h.extend_from_slice(&dst.octets());
    let mut sum: u32 = h.chunks(2).map(|c| u32::from(u16::from_be_bytes([c[0], c[1]]))).sum();
    while sum > 0xffff { sum = (sum & 0xffff) + (sum >> 16); }
    let ck = !(sum as u16);
    h[10] = (ck >> 8) as u8; h[11] = ck as u8;
    let udp_len = 8 + payload.len();
    h.extend_from_slice(&PORT.to_be_bytes()); h.extend_from_slice(&PORT.to_be_bytes());
    h.extend_from_slice(&(udp_len as u16).to_be_bytes()); h.extend_from_slice(&[0, 0]);
    h.extend_from_slice(payload);
    h
}

/// Einladung, die ein Spiel selbst (ohne Launcher) per gbe an uns geschickt hat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GbeInvite { pub src: u64, pub lobby: Option<u64>, pub connect: Option<String> }

/// Ist der Frame eine Einladung (`Friend_Messages` mit Lobby-ID/connect)? Dann wird `dest_id` um ein Bit verändert (Länge bleibt gleich):
/// gbe reicht Nachrichten nur an Empfänger mit passender `dest_id` weiter, das Spiel bekommt die Einladung also nicht – der Launcher
/// fragt erst und spielt sie nach „Annehmen“ selbst ein.
fn neutralize(frame: &mut [u8]) -> Option<GbeInvite> {
    let (mut p, mut src, mut dest_off, mut fm) = (0usize, 0u64, None, None);
    while p < frame.len() {
        let tag = get_varint(frame, &mut p)?;
        match tag & 7 {
            0 => { let start = p; let v = get_varint(frame, &mut p)?; match tag >> 3 { 1 => src = v, 2 => dest_off = Some(start), _ => {} } }
            1 => p = p.checked_add(8).filter(|e| *e <= frame.len())?,
            2 => { let n = get_varint(frame, &mut p)? as usize; let e = p.checked_add(n).filter(|e| *e <= frame.len())?; if tag >> 3 == 11 { fm = Some((p, e)); } p = e; }
            5 => p = p.checked_add(4).filter(|e| *e <= frame.len())?,
            _ => return None,
        }
    }
    let ((a, b), d) = (fm?, dest_off?);
    let (mut lobby, mut connect) = (None, None);
    for (f, v) in fields(&frame[a..b])? {
        match (f, v) {
            (2, Val::Num(n)) => lobby = Some(n).filter(|n| *n != 0),
            (3, Val::Bytes(c)) => connect = Some(String::from_utf8_lossy(c).trim_end_matches('\0').to_string()).filter(|c| !c.is_empty()),
            _ => {}
        }
    }
    if lobby.is_none() && connect.is_none() { return None; }
    frame[d] ^= 1;
    Some(GbeInvite { src, lobby, connect })
}

/// Läuft über einen gbe-TCP-Strom Richtung Spiel (Längenpräfix + Frame) und entschärft Einladungen, die komplett in einem Stück liegen.
#[derive(Default)]
pub struct Walker { rem: usize, hdr: Vec<u8>, dead: bool }
impl Walker {
    pub fn run(&mut self, seg: &mut [u8], out: &mut Vec<GbeInvite>) {
        let mut p = 0;
        while p < seg.len() && !self.dead {
            if self.rem > 0 { let n = self.rem.min(seg.len() - p); self.rem -= n; p += n; continue; }
            if !self.hdr.is_empty() || seg.len() - p < 4 {
                let take = (4 - self.hdr.len()).min(seg.len() - p);
                self.hdr.extend_from_slice(&seg[p..p + take]); p += take;
                if self.hdr.len() == 4 { self.rem = u32::from_le_bytes([self.hdr[0], self.hdr[1], self.hdr[2], self.hdr[3]]) as usize; self.hdr.clear(); if self.rem > 1 << 20 { self.dead = true; } }
                continue;
            }
            let len = u32::from_le_bytes([seg[p], seg[p + 1], seg[p + 2], seg[p + 3]]) as usize;
            if len > 1 << 20 { self.dead = true; break; }
            let end = p + 4 + len;
            if end <= seg.len() { if let Some(i) = neutralize(&mut seg[p + 4..end]) { out.push(i); } p = end; }
            else { self.rem = end - seg.len(); p = seg.len(); }
        }
    }
}

fn tcp_checksum(pkt: &[u8], ihl: usize, total: usize) -> u16 {
    let seg = &pkt[ihl..total];
    let mut sum: u32 = 6 + seg.len() as u32;
    for c in pkt[12..20].chunks(2) { sum += u32::from(u16::from_be_bytes([c[0], c[1]])); }
    for (i, c) in seg.chunks(2).enumerate() {
        if i == 8 { continue; } // Prüfsummenfeld
        sum += u32::from(u16::from_be_bytes([c[0], *c.get(1).unwrap_or(&0)]));
    }
    while sum > 0xffff { sum = (sum & 0xffff) + (sum >> 16); }
    !(sum as u16)
}

/// Wie `Walker`, aber auf IP-Paketen (Richtung Spiel, TUN) mit TCP-Sequenzverfolgung; schreibt die Prüfsumme neu.
#[derive(Default)]
pub struct Gate { flows: std::collections::HashMap<(u32, u16, u32, u16), (u32, Walker)> }
impl Gate {
    pub fn packet(&mut self, pkt: &mut [u8]) -> Vec<GbeInvite> {
        let mut out = vec![];
        if pkt.len() < 40 || pkt[0] >> 4 != 4 || pkt[9] != 6 { return out; }
        let ihl = usize::from(pkt[0] & 15) * 4;
        let total = usize::from(u16::from_be_bytes([pkt[2], pkt[3]])).min(pkt.len());
        if total < ihl + 20 { return out; }
        let (sport, dport) = (u16::from_be_bytes([pkt[ihl], pkt[ihl + 1]]), u16::from_be_bytes([pkt[ihl + 2], pkt[ihl + 3]]));
        if sport != PORT && dport != PORT { return out; }
        let seq = u32::from_be_bytes([pkt[ihl + 4], pkt[ihl + 5], pkt[ihl + 6], pkt[ihl + 7]]);
        let (doff, flags) = (usize::from(pkt[ihl + 12] >> 4) * 4, pkt[ihl + 13]);
        let key = (u32::from_be_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]), sport, u32::from_be_bytes([pkt[16], pkt[17], pkt[18], pkt[19]]), dport);
        if self.flows.len() > 256 { self.flows.clear(); }
        if flags & 0x02 != 0 { self.flows.insert(key, (seq.wrapping_add(1), Walker::default())); return out; }
        if flags & 0x05 != 0 { self.flows.remove(&key); return out; }
        if ihl + doff >= total { return out; }
        let Some((next, w)) = self.flows.get_mut(&key) else { return out };
        let behind = next.wrapping_sub(seq) as i32;
        let len = (total - ihl - doff) as u32;
        if behind > 0 { return out; } // Wiederholung: unverändert durchlassen
        if behind < 0 { w.dead = true; return out; } // Lücke: nicht mehr zuverlässig
        *next = seq.wrapping_add(len);
        w.run(&mut pkt[ihl + doff..total], &mut out);
        if !out.is_empty() { let ck = tcp_checksum(pkt, ihl, total); pkt[ihl + 16..ihl + 18].copy_from_slice(&ck.to_be_bytes()); }
        out
    }
}

/// Setzt gbe-TCP-Strom (`u32` Länge little-endian + Protobuf, `send_buffer_tcp` in gbe `network.cpp`) wieder zu Nachrichten zusammen.
/// gbe verschickt seine Friend-Daten nur „reliable“, also ausschließlich per TCP.
#[derive(Default)]
pub struct Framer { buf: Vec<u8> }
impl Framer {
    /// Neuester Friend-Zustand aus den vollständigen Nachrichten (None, wenn keine dabei war).
    pub fn push(&mut self, data: &[u8]) -> Option<GameState> {
        self.buf.extend_from_slice(data);
        let mut last = None;
        while self.buf.len() >= 4 {
            let len = u32::from_le_bytes([self.buf[0], self.buf[1], self.buf[2], self.buf[3]]) as usize;
            if len > 1 << 20 { self.buf.clear(); break; }
            if self.buf.len() < 4 + len { break; }
            if let Some(s) = parse_friend(&self.buf[4..4 + len]) { last = Some(s); }
            self.buf.drain(..4 + len);
        }
        last
    }
}

struct Flow { next: u32, framer: Framer, dead: bool }
/// Liest die vom Spiel ausgehenden IP-Pakete (TUN) mit und liefert den Friend-Zustand (UDP-Datagramme und TCP-Ströme am gbe-Port).
#[derive(Default)]
pub struct Sniffer { flows: std::collections::HashMap<(u32, u16, u32, u16), Flow> }
impl Sniffer {
    pub fn packet(&mut self, pkt: &[u8]) -> Option<GameState> {
        if pkt.len() < 28 || pkt[0] >> 4 != 4 { return None; }
        let ihl = usize::from(pkt[0] & 15) * 4;
        let total = usize::from(u16::from_be_bytes([pkt[2], pkt[3]])).min(pkt.len());
        let l4 = pkt.get(ihl..total)?;
        let (sport, dport) = (u16::from_be_bytes([l4[0], l4[1]]), u16::from_be_bytes([l4[2], l4[3]]));
        match pkt[9] {
            17 if dport == PORT && l4.len() >= 8 => parse_friend(&l4[8..]),
            6 if (sport == PORT || dport == PORT) && l4.len() >= 20 => {
                let seq = u32::from_be_bytes([l4[4], l4[5], l4[6], l4[7]]);
                let doff = usize::from(l4[12] >> 4) * 4;
                let flags = l4[13];
                let key = (u32::from_be_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]), sport, u32::from_be_bytes([pkt[16], pkt[17], pkt[18], pkt[19]]), dport);
                if self.flows.len() > 256 { self.flows.clear(); }
                if flags & 0x02 != 0 { self.flows.insert(key, Flow { next: seq.wrapping_add(1), framer: Framer::default(), dead: false }); return None; }
                if flags & 0x05 != 0 { self.flows.remove(&key); return None; } // FIN/RST
                let data = l4.get(doff..)?;
                if data.is_empty() { return None; }
                let f = self.flows.entry(key).or_insert(Flow { next: seq, framer: Framer::default(), dead: false });
                if f.dead { return None; }
                let behind = f.next.wrapping_sub(seq) as i32; // >0: Wiederholung
                if behind < 0 { f.dead = true; return None; } // Lücke: nicht mehr zuverlässig zusammensetzbar
                let skip = behind as usize;
                if skip >= data.len() { return None; }
                f.next = seq.wrapping_add(data.len() as u32);
                f.framer.push(&data[skip..])
            }
            _ => None,
        }
    }
}

/// Argumente für den Spielstart aus einem `connect`-String eines Freundes: nur `+key value`-Paare ohne Steuerzeichen/Optionen mit `-`
/// (sonst könnte ein Freund beliebige Startoptionen des Spiels setzen).
fn safe_args(connect: &str) -> Result<Vec<String>, String> {
    let t: Vec<String> = connect.split_whitespace().map(String::from).collect();
    let ok = !t.is_empty() && t.len() <= 8 && t.iter().all(|a| a.len() <= 200 && !a.starts_with('-') && !a.chars().any(|c| c.is_control() || c == '"' || c == '\'')) && t[0].starts_with('+');
    if ok { Ok(t) } else { Err(crate::config::tr("Der Beitritts-Link der Einladung wird nicht unterstützt", "The invitation's join link is not supported")) }
}

// ---------- Zustand ----------
static STATE: Mutex<Option<GameState>> = Mutex::new(None);
static SINK: Mutex<Option<Sink>> = Mutex::new(None);
static APP: OnceLock<tauri::AppHandle> = OnceLock::new();
static INVITES: Mutex<Vec<Incoming>> = Mutex::new(Vec::new());
static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
#[cfg(unix)] static NS_TASK: Mutex<Option<tokio::task::JoinHandle<()>>> = Mutex::new(None);

enum Sink {
    /// Ohne Namespace: UDP an 127.0.0.1:<gbe-Port>
    Udp,
    /// Namespace: Zeilen an den Helfer, der das Paket ins TUN schreibt
    Ns(tokio::sync::mpsc::UnboundedSender<String>),
}

pub fn init(app: tauri::AppHandle) { let _ = APP.set(app); }

/// Das Spiel eines Freundes hat uns direkt per gbe eingeladen (der Strom zum Spiel wurde entschärft): als Einladung zur Abfrage vormerken.
pub fn on_gbe_invite(i: GbeInvite) {
    use tauri::Manager;
    let Some(st) = APP.get().and_then(|a| a.try_state::<std::sync::Arc<AppState>>()) else { return };
    let Some(game) = st.presence.lk().clone() else { return };
    let peer = st.peers.lk().iter().find(|p| crate::steamemu::steam_id(&p.ip) == i.src).cloned();
    let Some(p) = peer else { return };
    on_invite(p.user_id, p.username, game, i.lobby, i.connect);
}
fn emit<S: Serialize + Clone>(ev: &str, v: S) { if let Some(a) = APP.get() { let _ = a.emit(ev, v); } }

/// Neuer Zustand des eigenen Spiels (aus dem Verkehr); meldet dem UI, ob Einladen möglich ist.
pub fn set_state(s: Option<GameState>) {
    let s = s.filter(|s| s.lobby.is_some() || s.connect.is_some());
    let changed = { let mut g = STATE.lk(); let c = *g != s; *g = s.clone(); c };
    if changed { emit("invite-ready", s.is_some()); }
}

/// Ausgehendes UDP-Datagramm des Spiels an den gbe-Port (Weiterleitung ohne Namespace).
pub fn sniff_payload(payload: &[u8]) { if let Some(s) = parse_friend(payload) { set_state(Some(s)); } }

/// Spielstart ohne Namespace.
pub fn start_udp() { *SINK.lk() = Some(Sink::Udp); }

/// Spielstart im Namespace: Socket, über den der Helfer den Zustand meldet und Pakete entgegennimmt. Gibt den Pfad zurück.
#[cfg(unix)]
pub fn start_ns() -> Option<String> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    let path = std::env::temp_dir().join(format!("warule-inv-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let l = tokio::net::UnixListener::bind(&path).ok()?;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    *SINK.lk() = Some(Sink::Ns(tx));
    let p2 = path.clone();
    let h = tokio::spawn(async move {
        let Ok((s, _)) = l.accept().await else { return };
        let _ = std::fs::remove_file(&p2);
        let (r, mut w) = s.into_split();
        tokio::spawn(async move { while let Some(line) = rx.recv().await { if w.write_all(line.as_bytes()).await.is_err() || w.write_all(b"\n").await.is_err() { break } } });
        let mut lines = tokio::io::BufReader::new(r).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) {
                if let Some(i) = v.get("invite") { on_gbe_invite(GbeInvite { src: i["src"].as_u64().unwrap_or(0), lobby: i["lobby"].as_u64(), connect: i["connect"].as_str().map(String::from) }); continue; }
                set_state(Some(GameState { lobby: v["lobby"].as_u64(), connect: v["connect"].as_str().map(String::from) }));
            }
        }
    });
    *NS_TASK.lk() = Some(h);
    Some(path.to_string_lossy().into())
}
#[cfg(not(unix))]
pub fn start_ns() -> Option<String> { None }

/// Abmelden: offene Einladungen verwerfen.
pub fn clear_invites() { INVITES.lk().clear(); }

/// Spielende: Zustand und Kanäle verwerfen.
pub fn stop() {
    *SINK.lk() = None;
    #[cfg(unix)] { if let Some(h) = NS_TASK.lk().take() { h.abort(); } let _ = std::fs::remove_file(std::env::temp_dir().join(format!("warule-inv-{}.sock", std::process::id()))); }
    set_state(None);
}

/// Freundesliste des Launchers ins Spiel bringen: gbe kennt sonst nur Freunde, deren Spiel gerade verbunden ist. Wer dasselbe Spiel
/// spielt, meldet sich selbst (mit Lobby/Rich Presence) – diese Einträge würden wir nur überschreiben, also nur die übrigen einspielen.
/// Läuft, solange das Spiel läuft; wiederholt sich, weil gbe Freunde beim Trennen vergisst und das Spiel evtl. noch nicht lauscht.
pub fn start_sync(st: std::sync::Arc<AppState>, game: String) {
    tokio::spawn(async move {
        let mut once = std::collections::HashSet::new();
        let appid = crate::steamemu::app_id(&game);
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(4)).await;
            if SINK.lk().is_none() || !st.running.lk().contains_key(&game) { return; }
            let my = st.cfg.lk().wg.as_ref().map(|w| w.address.clone()).unwrap_or_default();
            let Ok(dst) = my.split('/').next().unwrap_or("").parse::<Ipv4Addr>() else { continue };
            let (peers, friends) = (st.peers.lk().clone(), st.friends.lk().clone());
            let forward = matches!(SINK.lk().as_ref(), Some(Sink::Udp));
            for p in peers {
                // nur Freunde, die online sind; wer ein anderes Spiel spielt, ist hier nicht erreichbar
                let Some(fr) = friends.iter().find(|f| f.user_id == p.user_id).filter(|f| f.online) else { continue };
                let same = fr.game.as_deref() == Some(game.as_str());
                if !same && fr.game.is_some() { continue; }
                // Ohne Namespace (z.B. Windows) kommen die Selbstmeldungen der Mitspieler evtl. nicht an (TCP): einmalig mit AppID einspielen
                if same && (!forward || !once.insert(p.user_id)) { continue; }
                if !same { once.remove(&p.user_id); }
                let Ok(src) = p.ip.parse::<Ipv4Addr>() else { continue };
                let _ = deliver(src, dst, build_friend(crate::steamemu::steam_id(&p.ip), &p.username, if same { appid } else { 0 })).await;
            }
        }
    });
}

/// Spielt `payload` ins laufende Spiel ein. `src`/`dst`: VPN-Adressen von Absender und uns (nur im Namespace nötig).
async fn deliver(src: Ipv4Addr, dst: Ipv4Addr, payload: Vec<u8>) -> Result<(), String> {
    enum Via { Udp, Ns(tokio::sync::mpsc::UnboundedSender<String>) }
    let via = match SINK.lk().as_ref() { Some(Sink::Udp) => Via::Udp, Some(Sink::Ns(t)) => Via::Ns(t.clone()), None => return Err(crate::config::tr("Das Spiel läuft nicht mit Steam-Ersatz", "The game is not running with the Steam replacement")) };
    match via {
        Via::Udp => {
            let s = tokio::net::UdpSocket::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
            s.send_to(&payload, ("127.0.0.1", PORT)).await.map_err(|e| e.to_string())?;
        }
        Via::Ns(t) => {
            let line = serde_json::json!({"src": src.to_string(), "dst": dst.to_string(), "data": hex::encode(&payload)}).to_string();
            t.send(line).map_err(|_| crate::config::tr("Verbindung zum Spiel verloren", "Lost the connection to the game"))?;
        }
    }
    Ok(())
}

// ---------- Eingehende Einladungen ----------
#[derive(Clone, Serialize)]
pub struct Incoming {
    pub id: u64, pub from: i64, pub username: String, pub game: String, pub at: i64,
    #[serde(skip)] lobby: Option<u64>,
    #[serde(skip)] connect: Option<String>,
}

fn now() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) }
fn pending() -> Vec<Incoming> { let mut v = INVITES.lk(); let t = now(); v.retain(|i| t - i.at < TTL_SECS); v.clone() }

/// Einladung vom Server: merken und dem UI melden (ans Spiel geht sie erst nach „Annehmen“).
pub fn on_invite(from: i64, username: String, game: String, lobby: Option<u64>, connect: Option<String>) {
    let inv = Incoming { id: NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed), from, username, game, at: now(), lobby, connect };
    {
        let mut v = INVITES.lk();
        v.retain(|i| !(i.from == from && i.game == inv.game) && now() - i.at < TTL_SECS); // neuere Einladung des Freunden ersetzt die alte
        v.push(inv.clone());
        while v.len() > MAX_PENDING { v.remove(0); }
    }
    emit("invite", inv);
    // Fenster in der Taskleiste hervorheben (ohne dem laufenden Spiel den Fokus zu stehlen)
    if let Some(w) = APP.get().and_then(|a| { use tauri::Manager; a.get_webview_window("main") }) { let _ = w.request_user_attention(Some(tauri::UserAttentionType::Informational)); }
}

pub fn list() -> Vec<Incoming> { pending() }
pub fn dismiss(id: u64) { INVITES.lk().retain(|i| i.id != id); }
pub fn ready() -> bool { STATE.lk().is_some() }

/// Freund in das laufende Spiel einladen.
pub fn send(st: &AppState, user_id: i64) -> Result<(), String> {
    let game = st.presence.lk().clone().ok_or_else(|| crate::config::tr("Es läuft kein Spiel", "No game is running"))?;
    let s = STATE.lk().clone().ok_or_else(|| crate::config::tr("Das Spiel bietet noch kein Beitreten an (keine Lobby)", "The game does not offer joining yet (no lobby)"))?;
    let f = st.friends.lk().iter().find(|f| f.user_id == user_id).cloned().ok_or_else(|| crate::config::tr("Unbekannter Freund", "Unknown friend"))?;
    if !f.online { return Err(crate::config::tr("Der Freund ist offline", "The friend is offline")); }
    st.ws_tx.lk().as_ref().ok_or_else(|| crate::config::tr("Nicht verbunden", "Not connected"))?
        .send(WsClient::Invite { to: user_id, game, lobby: s.lobby, connect: s.connect }).map_err(|e| e.to_string())
}

/// Einladung annehmen. "injected": ans laufende Spiel gemeldet; "launching": Spiel wird mit Beitritts-Argumenten gestartet.
pub async fn accept(st: &std::sync::Arc<AppState>, id: u64, replace: bool) -> Result<&'static str, String> {
    // Einladung sofort entnehmen (Doppelklick darf nicht zweimal starten); bei Fehler wieder zurücklegen
    let inv = { let t = now(); let mut v = INVITES.lk(); let p = v.iter().position(|i| i.id == id && t - i.at < TTL_SECS).ok_or_else(|| crate::config::tr("Einladung ist abgelaufen", "The invitation has expired"))?; v.remove(p) };
    let res = accept_inner(st, &inv, replace).await;
    if res.is_err() { INVITES.lk().push(inv); }
    res
}

async fn accept_inner(st: &std::sync::Arc<AppState>, inv: &Incoming, replace: bool) -> Result<&'static str, String> {
    let result = if st.running.lk().contains_key(&inv.game) {
        let peers = crate::wg::refresh_peers(st).await;
        let peer = peers.iter().find(|p| p.user_id == inv.from).ok_or_else(|| crate::config::tr("Der Freund hat keinen Tunnel", "The friend has no tunnel"))?;
        let my = st.cfg.lk().wg.as_ref().map(|w| w.address.clone()).unwrap_or_default();
        let (src_ip, dst_ip) = (peer.ip.parse::<Ipv4Addr>().map_err(|e| e.to_string())?, my.split('/').next().unwrap_or("").parse::<Ipv4Addr>().map_err(|e| e.to_string())?);
        let payload = build_invite(crate::steamemu::steam_id(&peer.ip), crate::steamemu::steam_id(&my), inv.lobby, inv.connect.as_deref());
        deliver(src_ip, dst_ip, payload).await?;
        "injected"
    } else {
        let args: Vec<String> = match (inv.lobby, &inv.connect) {
            (Some(l), _) => vec!["+connect_lobby".into(), l.to_string()],
            (None, Some(c)) => safe_args(c)?,
            _ => vec![],
        };
        crate::games::launch_with(st, &inv.game, &args, replace).await?;
        "launching"
    };
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Common_Message{source_id, friend{id, rich_presence{connect}, lobby_id}}` wie von gbe_fork gesendet.
    fn friend_msg(id: u64, connect: Option<&str>, lobby: u64) -> Vec<u8> {
        let mut f = vec![]; put_num(&mut f, 1, id);
        if let Some(c) = connect { let mut e = vec![]; put_len(&mut e, 1, b"connect"); put_len(&mut e, 2, c.as_bytes()); put_len(&mut f, 3, &e); }
        put_num(&mut f, 4, 1234); put_num(&mut f, 5, lobby);
        let mut m = vec![]; put_num(&mut m, 1, id); put_len(&mut m, 9, &f); m
    }

    #[test]
    fn parses_friend_state() {
        let s = parse_friend(&friend_msg(76561198000000001, Some("+connect_lobby 42"), 109775240000000001)).unwrap();
        assert_eq!(s, GameState { lobby: Some(109775240000000001), connect: Some("+connect_lobby 42".into()) });
        let s = parse_friend(&friend_msg(5, None, 0)).unwrap();
        assert_eq!(s, GameState::default());
        // Daten eines anderen Spielers (id != source) oder Müll werden ignoriert
        let mut f = vec![]; put_num(&mut f, 1, 7); put_num(&mut f, 5, 9);
        let mut m = vec![]; put_num(&mut m, 1, 8); put_len(&mut m, 9, &f);
        assert!(parse_friend(&m).is_none());
        assert!(parse_friend(&[0xff, 0xff, 0xff]).is_none());
        assert!(parse_friend(&[]).is_none());
    }

    #[test]
    fn builds_invites_gbe_understands() {
        let m = build_invite(11, 22, Some(333), None);
        let top = fields(&m).unwrap();
        assert!(matches!(top[0], (1, Val::Num(11))) && matches!(top[1], (2, Val::Num(22))));
        let Val::Bytes(fm) = &top[2].1 else { panic!() };
        assert_eq!(top[2].0, 11);
        let fm = fields(fm).unwrap();
        assert!(matches!(fm[0], (1, Val::Num(0))) && matches!(fm[1], (2, Val::Num(333))));
        let m = build_invite(11, 22, None, Some("join=abc"));
        let Val::Bytes(fm) = &fields(&m).unwrap()[2].1 else { panic!() };
        let fm = fields(fm).unwrap();
        assert!(matches!(fm[0], (1, Val::Num(1))) && matches!(fm[1], (3, Val::Bytes(b"join=abc"))));
    }

    #[test]
    fn friend_entry_roundtrip() {
        let m = build_friend(76561197960267001, "alice", 480);
        let s = parse_friend(&m).unwrap();
        assert_eq!(s, GameState::default());
        let top = fields(&m).unwrap();
        let Val::Bytes(f) = &top[1].1 else { panic!() };
        assert!(fields(f).unwrap().iter().any(|(n, v)| *n == 2 && matches!(v, Val::Bytes(b"alice"))));
    }

    /// gbe-TCP: Längenpräfix + Friend-Nachricht, über Segmentgrenzen, mit Wiederholung
    #[test]
    fn tcp_stream_framing() {
        let msg = friend_msg(5, Some("+join x"), 99);
        let mut stream = (msg.len() as u32).to_le_bytes().to_vec();
        stream.extend_from_slice(&msg);
        let mut f = Framer::default();
        assert!(f.push(&stream[..3]).is_none());
        assert!(f.push(&stream[3..10]).is_none());
        let s = f.push(&stream[10..]).unwrap();
        assert_eq!((s.lobby, s.connect.as_deref()), (Some(99), Some("+join x")));

        let tcp = |seq: u32, flags: u8, data: &[u8]| {
            let total = 40 + data.len();
            let mut p = vec![0x45, 0, (total >> 8) as u8, total as u8, 0, 0, 0, 0, 64, 6, 0, 0, 10, 77, 0, 2, 10, 77, 0, 3];
            p.extend_from_slice(&40000u16.to_be_bytes()); p.extend_from_slice(&PORT.to_be_bytes());
            p.extend_from_slice(&seq.to_be_bytes()); p.extend_from_slice(&[0; 4]);
            p.extend_from_slice(&[0x50, flags, 0, 0, 0, 0, 0, 0]);
            p.extend_from_slice(data); p
        };
        let mut sn = Sniffer::default();
        assert!(sn.packet(&tcp(1000, 0x02, &[])).is_none());
        assert!(sn.packet(&tcp(1001, 0x10, &stream[..6])).is_none());
        assert!(sn.packet(&tcp(1001, 0x10, &stream[..6])).is_none()); // Wiederholung
        let s = sn.packet(&tcp(1007, 0x10, &stream[6..])).unwrap();
        assert_eq!(s.lobby, Some(99));
    }

    #[test]
    fn game_invites_are_neutralized() {
        let (src, dst) = (76561197960267001u64, 76561197960267000u64);
        let mut frame = build_invite(src, dst, Some(4242), None);
        let orig = frame.clone();
        let i = neutralize(&mut frame).unwrap();
        assert_eq!(i, GbeInvite { src, lobby: Some(4242), connect: None });
        assert_eq!(frame.len(), orig.len());
        assert_eq!(orig.iter().zip(&frame).filter(|(a, b)| a != b).count(), 1); // genau ein Byte (dest_id)
        // Friend-Daten (keine Einladung) bleiben unberührt
        let mut f = friend_msg(5, Some("+x"), 9); let o = f.clone();
        assert!(neutralize(&mut f).is_none() && f == o);
        // Strom: zwei Frames in einem Segment
        let mut stream = vec![];
        for m in [friend_msg(5, None, 0), build_invite(src, dst, None, Some("+join 7"))] { stream.extend_from_slice(&(m.len() as u32).to_le_bytes()); stream.extend_from_slice(&m); }
        let mut out = vec![];
        Walker::default().run(&mut stream, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].connect.as_deref(), Some("+join 7"));
    }

    #[test]
    fn gate_rewrites_packet_and_checksum() {
        let (src, dst) = (76561197960267001u64, 76561197960267000u64);
        let m = build_invite(src, dst, Some(77), None);
        let mut data = (m.len() as u32).to_le_bytes().to_vec(); data.extend_from_slice(&m);
        let mk = |seq: u32, flags: u8, data: &[u8]| {
            let total = 40 + data.len();
            let mut p = vec![0x45, 0, (total >> 8) as u8, total as u8, 0, 0, 0, 0, 64, 6, 0, 0, 10, 77, 0, 3, 10, 77, 0, 2];
            p.extend_from_slice(&PORT.to_be_bytes()); p.extend_from_slice(&40000u16.to_be_bytes());
            p.extend_from_slice(&seq.to_be_bytes()); p.extend_from_slice(&[0; 4]);
            p.extend_from_slice(&[0x50, flags, 0, 0, 0, 0, 0, 0]);
            p.extend_from_slice(data);
            let ck = tcp_checksum(&p, 20, total); p[36..38].copy_from_slice(&ck.to_be_bytes()); p
        };
        let mut g = Gate::default();
        assert!(g.packet(&mut mk(500, 0x12, &[])).is_empty());
        let mut pkt = mk(501, 0x18, &data);
        let orig = pkt.clone();
        let inv = g.packet(&mut pkt);
        assert_eq!(inv.len(), 1);
        assert_ne!(pkt, orig);
        // gültige Prüfsumme: Summe über alles inkl. Prüfsumme == 0xffff
        assert_eq!(tcp_checksum(&pkt, 20, pkt.len()), u16::from_be_bytes([pkt[36], pkt[37]]));
        // Wiederholung wird nicht erneut gemeldet
        assert!(g.packet(&mut orig.clone()).is_empty());
    }

    #[test]
    fn join_args_are_restricted() {
        assert_eq!(safe_args("+connect_lobby 42").unwrap(), vec!["+connect_lobby", "42"]);
        assert!(safe_args("-insecure +exec x").is_err());
        assert!(safe_args("+join -batchmode").is_err());
        assert!(safe_args("+a \"b").is_err());
        assert!(safe_args("").is_err());
    }

    #[test]
    fn ip_packet_roundtrip_and_checksum() {
        let payload = friend_msg(5, Some("x"), 77);
        let p = ip_packet(Ipv4Addr::new(10, 77, 0, 5), Ipv4Addr::new(10, 77, 0, 6), &payload);
        assert_eq!(p.len(), 28 + payload.len());
        let sum: u32 = p[..20].chunks(2).map(|c| u32::from(u16::from_be_bytes([c[0], c[1]]))).sum();
        let folded = (sum & 0xffff) + (sum >> 16);
        assert_eq!(folded & 0xffff, 0xffff, "IPv4-Prüfsumme");
        assert_eq!(Sniffer::default().packet(&p).unwrap().lobby, Some(77));
    }
}
