//! Steamworks-Ersatz (Prototyp): tauscht die `steam_api`-Bibliothek eines Spiels gegen gbe_fork (siehe `emu/README.md`) aus.
//! Das Spiel sieht dadurch eine Steam-API (Freunde, Lobbys, P2P-Netzwerk); der Datenverkehr läuft direkt per UDP zu den
//! Freunden – über den WireGuard-Tunnel des Launchers, nicht über Steam. Die Freunde werden in `custom_broadcasts.txt`
//! eingetragen (nur Freunde stehen in der Peer-Liste des Servers). Nach dem Spiel wird alles zurückgesetzt.
use crate::{config::*, AppState, Lk};
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use std::{io::Read, path::{Path, PathBuf}, sync::Arc};

const DLL64: &[u8] = include_bytes!("../emu/steam_api64.dll.gz");
const DLL32: &[u8] = include_bytes!("../emu/steam_api.dll.gz");
const SO64: &[u8] = include_bytes!("../emu/libsteam_api.so.gz");
const MANIFEST: &str = ".warule-steamemu.json";
/// Standard-Port von gbe_fork (UDP); Freunde müssen denselben nutzen.
pub const PORT: u16 = 47584;

#[derive(Serialize, Deserialize, Default)]
struct Manifest {
    /// (Pfad relativ zum Spielordner, Original unter `<Pfad>.warule-orig` gesichert)
    files: Vec<(String, bool)>,
    dirs: Vec<String>,
}

fn unpack(gz: &[u8]) -> Vec<u8> { let mut v = Vec::new(); let _ = GzDecoder::new(gz).read_to_end(&mut v); v }

fn orig(p: &Path) -> PathBuf { let mut s = p.as_os_str().to_owned(); s.push(".warule-orig"); PathBuf::from(s) }

/// Schreibt `data` nach `path`; eine vorhandene Datei wird vorher gesichert.
fn put(root: &Path, path: &Path, data: &[u8], m: &mut Manifest) -> std::io::Result<()> {
    let had = path.is_file() && !orig(path).exists();
    if had { std::fs::rename(path, orig(path))?; }
    std::fs::write(path, data)?;
    let rel = path.strip_prefix(root).unwrap_or(path).to_string_lossy().to_string();
    m.files.push((rel, had));
    Ok(())
}

/// Stellt alle Originale wieder her (auch nach einem Absturz beim nächsten Start).
pub fn restore(dir: &Path) {
    let mp = dir.join(MANIFEST);
    let Ok(txt) = std::fs::read_to_string(&mp) else { return };
    if let Ok(m) = serde_json::from_str::<Manifest>(&txt) {
        for (rel, had) in &m.files {
            let p = dir.join(rel);
            let _ = std::fs::remove_file(&p);
            if *had { let _ = std::fs::rename(orig(&p), &p); }
        }
        for d in m.dirs.iter().rev() { let _ = std::fs::remove_dir(dir.join(d)); }
    }
    let _ = std::fs::remove_file(mp);
}

fn safe_name(s: &str) -> String {
    let n: String = s.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').take(32).collect();
    if n.is_empty() { "player".into() } else { n }
}

/// Steam-AppID aus der Warule-GameID: stabil und ohne zweite ID (Zahl aus dem SHA-256, im Bereich 1 000 000 – 4 294 967 295).
pub fn app_id(game_id: &str) -> u32 {
    use sha2::{Digest, Sha256};
    let h = Sha256::digest(game_id.as_bytes());
    let n = u32::from_be_bytes([h[0], h[1], h[2], h[3]]);
    n.max(1_000_000)
}

fn is_lib(e: &walkdir::DirEntry) -> bool {
    e.file_type().is_file() && matches!(e.file_name().to_string_lossy().to_lowercase().as_str(), "steam_api64.dll" | "steam_api.dll" | "libsteam_api.so")
}

/// Enthält der Spielordner eine Steam-API-Bibliothek (oder schon unseren Ersatz)?
pub fn has_lib(dir: &Path) -> bool {
    walkdir::WalkDir::new(dir).max_depth(8).into_iter().filter_map(|e| e.ok()).any(|e| is_lib(&e))
}

/// SteamID64 aus der VPN-Adresse (im Netz eindeutig): Individual/Public + Kontonummer.
pub fn steam_id(vpn_addr: &str) -> u64 {
    let ip = vpn_addr.split('/').next().unwrap_or("");
    let o: Vec<u64> = ip.split('.').filter_map(|x| x.parse().ok()).collect();
    let n = if o.len() == 4 { o[2] * 256 + o[3] } else { 1 };
    76561197960265728 + 1000 + n
}

/// Richtet das Spiel ein. Gibt die Anzahl getauschter Bibliotheken zurück (0 = Spiel nutzt keine Steam-API).
pub async fn prepare(st: &Arc<AppState>, dir: &Path, app_id: u32, in_ns: bool) -> usize {
    restore(dir);
    let peers = crate::wg::refresh_peers(st).await;
    let (name, addr) = { let c = st.cfg.lk(); (safe_name(c.username.as_deref().unwrap_or("")), c.wg.as_ref().map(|w| w.address.clone()).unwrap_or_default()) };
    let hosts: Vec<String> = peers.iter().filter_map(|p| if in_ns { Some(p.ip.clone()) } else { crate::forward::loopback_for(&p.ip) }).collect();
    let found = install(dir, app_id, &name, steam_id(&addr), is_de(), &hosts);
    if found == 0 { crate::log("Steam-Ersatz: keine steam_api-Bibliothek im Spielordner gefunden"); }
    else { crate::log(&format!("Steam-Ersatz: {found} Bibliothek(en) ersetzt, {} Freund(e) eingetragen", hosts.len())); }
    found
}

fn install(dir: &Path, app_id: u32, name: &str, sid: u64, german: bool, hosts: &[String]) -> usize {
    let mut m = Manifest::default();
    let mut found = 0;
    let libs: Vec<PathBuf> = walkdir::WalkDir::new(dir).max_depth(8).into_iter().filter_map(|e| e.ok()).filter(is_lib).map(|e| e.into_path()).collect();
    for lib in libs {
        let fname = lib.file_name().unwrap().to_string_lossy().to_lowercase();
        let data = unpack(match fname.as_str() { "steam_api64.dll" => DLL64, "steam_api.dll" => DLL32, _ => SO64 });
        if data.is_empty() { continue; }
        let parent = lib.parent().unwrap().to_path_buf();
        let sdir = parent.join("steam_settings");
        if !sdir.is_dir() {
            if std::fs::create_dir(&sdir).is_err() { continue; }
            m.dirs.push(sdir.strip_prefix(dir).unwrap_or(&sdir).to_string_lossy().to_string());
        }
        let user = format!("[user::general]\naccount_name={name}\naccount_steamid={sid}\nlanguage={}\n", if german { "german" } else { "english" });
        let main = format!("[main::connectivity]\nlisten_port={PORT}\n");
        let ok = put(dir, &lib, &data, &mut m).is_ok()
            && put(dir, &sdir.join("steam_appid.txt"), app_id.to_string().as_bytes(), &mut m).is_ok()
            && put(dir, &sdir.join("configs.user.ini"), user.as_bytes(), &mut m).is_ok()
            && put(dir, &sdir.join("configs.main.ini"), main.as_bytes(), &mut m).is_ok()
            && put(dir, &sdir.join("custom_broadcasts.txt"), hosts.join("\n").as_bytes(), &mut m).is_ok();
        if ok { found += 1; }
    }
    let _ = std::fs::write(dir.join(MANIFEST), serde_json::to_string(&m).unwrap_or_default());
    if found == 0 { restore(dir); }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn swap_and_restore() {
        let d = std::env::temp_dir().join(format!("warule-steamemu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let plug = d.join("Game_Data/Plugins/x86_64");
        std::fs::create_dir_all(&plug).unwrap();
        std::fs::write(plug.join("steam_api64.dll"), b"ORIGINAL").unwrap();
        std::fs::write(d.join("game.exe"), b"exe").unwrap();
        assert!(has_lib(&d));
        assert_eq!(install(&d, 480, "alice", 76561197960267000, true, &["10.77.0.5".into(), "10.77.0.9".into()]), 1);
        assert!(std::fs::metadata(plug.join("steam_api64.dll")).unwrap().len() > 1_000_000);
        assert_eq!(std::fs::read(orig(&plug.join("steam_api64.dll"))).unwrap(), b"ORIGINAL");
        assert_eq!(std::fs::read_to_string(plug.join("steam_settings/custom_broadcasts.txt")).unwrap(), "10.77.0.5\n10.77.0.9");
        assert!(std::fs::read_to_string(plug.join("steam_settings/configs.user.ini")).unwrap().contains("account_name=alice"));
        // zweiter Start ohne vorheriges Beenden (Absturz) darf das Original nicht überschreiben
        restore(&d);
        assert_eq!(install(&d, 480, "alice", 1, false, &[]), 1);
        restore(&d);
        assert_eq!(std::fs::read(plug.join("steam_api64.dll")).unwrap(), b"ORIGINAL");
        assert!(!plug.join("steam_settings").exists() && !d.join(MANIFEST).exists() && !orig(&plug.join("steam_api64.dll")).exists());
        // Spiel ohne Steam-Bibliothek: nichts verändert
        let e = d.join("empty"); std::fs::create_dir_all(&e).unwrap();
        assert_eq!(install(&e, 480, "a", 1, false, &[]), 0);
        assert!(!has_lib(&e));
        assert_eq!(app_id("hollowmere"), app_id("hollowmere"));
        assert_ne!(app_id("hollowmere"), app_id("zoomies"));
        assert!(app_id("x") >= 1_000_000);
        assert!(!e.join(MANIFEST).exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
