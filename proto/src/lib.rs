//! Gemeinsame Typen zwischen Server und Launcher.
use serde::{Deserialize, Serialize};

pub const CLIENT_ID: &str = "warule-launcher";
/// Nach dieser Zeit ohne Aktivität wird die Sitzung ungültig (Sekunden).
pub const REFRESH_MAX_IDLE_SECS: i64 = 90 * 24 * 3600;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GameKind {
    Game,
    Dlc,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameMeta {
    pub id: String,
    pub name: String,
    pub description: String,
    pub kind: GameKind,
    /// GameID des Hauptspiels (nur DLC)
    pub dependency: Option<String>,
    /// Pfad der Spielstände relativ zum Spielordner (oder mit %APPDATA% etc.)
    pub save_path: String,
    /// Ordner, in denen das Spiel eigene Screenshots ablegt (Platzhalter wie %APPDATA%, %HOME%, %GAMEDIR%); mehrere möglich
    #[serde(default)]
    pub screenshot_paths: Vec<String>,
    /// Netzwerk-Ports, die das Spiel nutzt (für die Direktverbindung zu Freunden)
    #[serde(default)]
    pub net_ports: Vec<NetPort>,
    /// Nur im Launcher: Der Server kennt das Spiel nicht mehr (Daten aus dem lokalen Zwischenspeicher)
    #[serde(default)]
    pub removed: bool,
    pub windows: bool,
    pub linux: bool,
    pub exe_windows: String,
    pub exe_linux: String,
    /// Unterordner im Hauptspiel für DLC-Installation
    pub install_subdir: String,
    pub version: String,
    pub background_url: Option<String>,
    /// Quadratisches (1:1) Spiel-Icon, z.B. für Discord; fehlt es, wird das Cover (background_url) genutzt
    #[serde(default)]
    pub icon_url: Option<String>,
    pub trailer_url: Option<String>,
    pub screenshots: Vec<String>,
    pub download_windows: Option<String>,
    pub download_linux: Option<String>,
    pub size_windows: u64,
    pub size_linux: u64,
    pub sha256_windows: String,
    pub sha256_linux: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenResponse {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: i64,
    pub username: String,
    pub is_admin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Friend {
    pub user_id: i64,
    pub username: String,
    pub online: bool,
    pub game: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FriendRequest {
    pub user_id: i64,
    pub username: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FriendPlaytime {
    pub username: String,
    pub seconds: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameStats {
    pub total_seconds: i64,
    pub my_seconds: i64,
    pub friends: Vec<FriendPlaytime>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveInfo {
    pub hash: String,
    pub size: u64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WgEnrollRequest {
    pub public_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WgConfig {
    pub address: String,
    pub server_public_key: String,
    pub endpoint: String,
    pub allowed_ips: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaytimeReport {
    pub game_id: String,
    pub seconds: i64,
}

/// Client -> Server
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsClient {
    Presence { game: Option<String> },
    Chat { to: i64, text: String },
    /// Einladung ins laufende Spiel (lobby: Steam-Lobby-ID, connect: Rich-Presence-Connect-String; mindestens eines)
    Invite { to: i64, game: String, lobby: Option<u64>, connect: Option<String> },
}

/// Server -> Client
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsServer {
    Snapshot { friends: Vec<Friend> },
    Presence { user_id: i64, username: String, online: bool, game: Option<String> },
    Chat { from: i64, username: String, text: String },
    FriendsChanged,
    Invite { from: i64, username: String, game: String, lobby: Option<u64>, connect: Option<String> },
}

/// Ein auf den Server hochgeladener Screenshot (max. 1080p, JPEG)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScreenshotInfo {
    pub id: i64,
    pub user_id: i64,
    pub username: String,
    pub game_id: String,
    pub taken_at: i64,
    pub width: i64,
    pub height: i64,
    pub mine: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScreenshotUploaded { pub id: i64 }

/// Eintrag im Aktivitäts-Feed eines Spiels. kind: "first_played" | "screenshot" | "milestone"
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityItem {
    pub id: i64,
    pub user_id: i64,
    pub username: String,
    pub game_id: String,
    pub kind: String,
    /// screenshot: Screenshot-ID
    pub ref_id: Option<i64>,
    /// milestone: Stunden
    pub value: Option<i64>,
    pub created_at: i64,
}

/// Port + Protokoll ("tcp" | "udp") eines Spiels
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NetPort {
    pub proto: String,
    pub port: u16,
}

/// Freund mit VPN-Adresse (nur Freunde, die den Tunnel eingerichtet haben)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WgPeer {
    pub user_id: i64,
    pub username: String,
    pub ip: String,
}
