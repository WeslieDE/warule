use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    pub bind: String,
    pub data_dir: String,
    /// Öffentliche Basis-URL (für Download-Links), z.B. https://warule.example.org
    pub public_url: String,
    /// Release-Seite (GitHub) für den Launcher-Download auf der Startseite
    pub releases_url: String,
    pub wg: WgConfig,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct WgConfig {
    pub enabled: bool,
    pub interface: String,
    /// Subnetz, z.B. 10.77.0.0 (/24). Server = .1
    pub network: String,
    /// Öffentlicher Endpunkt host:port, den Clients nutzen
    pub endpoint: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            bind: "0.0.0.0:8080".into(),
            data_dir: "./data".into(),
            public_url: "http://127.0.0.1:8080".into(),
            releases_url: "https://github.com/WeslieDE/warule/releases".into(),
            wg: WgConfig::default(),
        }
    }
}
impl Default for WgConfig {
    fn default() -> Self {
        Self { enabled: false, interface: "wg0".into(), network: "10.77.0".into(), endpoint: "127.0.0.1:51820".into() }
    }
}

impl Config {
    pub fn load() -> Self {
        let path = std::env::var("WARULE_CONFIG").unwrap_or_else(|_| "config.toml".into());
        let mut c: Config = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default();
        if let Ok(v) = std::env::var("WARULE_BIND") { c.bind = v; }
        if let Ok(v) = std::env::var("WARULE_DATA_DIR") { c.data_dir = v; }
        if let Ok(v) = std::env::var("WARULE_PUBLIC_URL") { c.public_url = v.trim_end_matches('/').into(); }
        if let Ok(v) = std::env::var("WARULE_RELEASES_URL") { c.releases_url = v; }
        if let Ok(v) = std::env::var("WARULE_WG_ENABLED") { c.wg.enabled = v == "1" || v == "true"; }
        if let Ok(v) = std::env::var("WARULE_WG_ENDPOINT") { c.wg.endpoint = v; }
        c
    }
}
