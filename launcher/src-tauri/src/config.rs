use serde::{Deserialize, Serialize};
use std::{collections::HashMap, path::PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Installed {
    pub id: String,
    pub name: String,
    pub version: String,
    pub installed_at: i64,
    /// Zielordner (Hauptspiel: Spielordner, DLC: Unterordner)
    pub path: String,
    pub dependency: Option<String>,
    pub native: bool,
    pub exe: String,
    pub save_path: String,
    #[serde(default)]
    pub screenshot_paths: Vec<String>,
    /// Metadaten des Spiels (Offline-Zwischenspeicher, damit es auch ohne Server bzw. nach Löschung dort nutzbar bleibt)
    #[serde(default)]
    pub meta: Option<warule_proto::GameMeta>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WgLocal {
    pub private_key: String,
    pub address: String,
    pub server_public_key: String,
    pub endpoint: String,
    pub allowed_ips: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub server_url: Option<String>,
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub username: Option<String>,
    pub is_admin: bool,
    pub install_dir: Option<String>,
    pub discord_enabled: bool,
    pub default_runner: Option<String>,
    pub installed: Vec<Installed>,
    pub playtime: HashMap<String, i64>,
    pub pending_playtime: Vec<(String, i64)>,
    pub save_hash: HashMap<String, String>,
    pub wg: Option<WgLocal>,
    #[serde(default = "yes")]
    pub share_screenshots: bool,
    /// Zeitpunkt des letzten Starts je Spiel (Unix-Sekunden)
    #[serde(default)]
    pub last_played: HashMap<String, i64>,
}
fn yes() -> bool { true }
impl Default for Config {
    fn default() -> Self {
        Self { server_url: None, access_token: None, refresh_token: None, username: None, is_admin: false, install_dir: None,
            discord_enabled: true, default_runner: None, installed: vec![], playtime: Default::default(),
            pending_playtime: vec![], save_hash: Default::default(), wg: None, share_screenshots: true, last_played: Default::default() }
    }
}

pub fn portable() -> bool {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("portable.flag").exists())).unwrap_or(false)
}

/// Basisordner: portable -> neben der Exe, sonst %APPDATA%/warule bzw. ~/.local/warule
pub fn base_dir() -> PathBuf {
    if portable() {
        return std::env::current_exe().unwrap().parent().unwrap().join("warule-data");
    }
    #[cfg(windows)] { dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("warule") }
    #[cfg(not(windows))] { dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join(".local").join("warule") }
}

impl Config {
    pub fn path() -> PathBuf { base_dir().join("config.json") }
    pub fn load() -> Self {
        std::fs::read_to_string(Self::path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        let p = Self::path();
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let tmp = p.with_extension("tmp");
        if std::fs::write(&tmp, serde_json::to_vec_pretty(self).unwrap()).is_ok() {
            #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600)); }
            let _ = std::fs::rename(&tmp, &p);
        }
    }
    pub fn games_dir(&self) -> PathBuf {
        self.install_dir.as_ref().map(PathBuf::from).unwrap_or_else(|| base_dir().join("games"))
    }
}
pub fn runners_dir() -> PathBuf { base_dir().join("runners") }
pub fn prefixes_dir() -> PathBuf { base_dir().join("prefixes") }
pub fn downloads_dir() -> PathBuf { base_dir().join("downloads") }
pub fn now() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64 }

/// Verhindert Pfad-Tricks in IDs/Namen, die in Dateipfade einfließen.
pub fn safe_component(s: &str) -> bool {
    !s.is_empty() && s.len() <= 100 && !s.starts_with('.') && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn safe_component_rejects_traversal() {
        assert!(safe_component("GE-Proton9-20"));
        assert!(!safe_component("../etc"));
        assert!(!safe_component(".hidden"));
        assert!(!safe_component("a/b"));
        assert!(!safe_component(""));
    }
}

static LANG_DE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn set_lang(l: &str) { LANG_DE.store(l == "de", std::sync::atomic::Ordering::Relaxed); }
pub fn is_de() -> bool { LANG_DE.load(std::sync::atomic::Ordering::Relaxed) }
/// Zweisprachige Meldung (Englisch ist Standard).
pub fn tr(de: &str, en: &str) -> String { if is_de() { de.to_string() } else { en.to_string() } }
