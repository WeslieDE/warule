export interface GameMeta {
  id: string; name: string; description: string; kind: "game" | "dlc"; dependency: string | null;
  save_path: string; screenshot_paths?: string[]; removed?: boolean; net_ports?: { proto: "tcp" | "udp"; port: number }[]; windows: boolean; linux: boolean; exe_windows: string; exe_linux: string;
  install_subdir: string; version: string; background_url: string | null; icon_url?: string | null; trailer_url: string | null;
  screenshots: string[]; download_windows: string | null; download_linux: string | null;
  size_windows: number; size_linux: number;
}
export interface GameStats { total_seconds: number; my_seconds: number; friends: { username: string; seconds: number }[] }
export interface Friend { user_id: number; username: string; online: boolean; game: string | null }
export interface FriendRequest { user_id: number; username: string }
export interface InstalledGame { id: string; version: string; installed_at: number; path: string; dlcs: string[]; playtime_seconds: number; last_played: number | null }
export type DownloadState = "queued" | "downloading" | "paused" | "extracting" | "installing" | "done" | "error" | "cancelled";
export interface DownloadItem { id: string; name: string; state: DownloadState; received: number; total: number; speed: number; error: string | null }
export interface AppState {
  server_url: string | null; logged_in: boolean; username: string | null; is_admin: boolean;
  os: "windows" | "linux"; portable: boolean; install_dir: string; discord_enabled: boolean; share_screenshots: boolean; version: string;
}
export interface RunnerRelease { name: string; tag: string; kind: "GE-Proton" | "CachyOS"; url: string; size: number }
export interface RunnersInfo { available: RunnerRelease[]; installed: string[]; default: string | null }
export interface ChatEvent { from: number; username: string; text: string }
export interface GameInvite { id: number; from: number; username: string; game: string; at: number }
export interface ChatMsg { mine: boolean; text: string; ts: number }

export interface GameErrorEvent { id: string; name: string; message: string; log: string; log_path: string }

export type SaveState = "empty" | "local_only" | "synced" | "local_newer" | "cloud_newer" | "conflict" | "syncing" | "offline" | "unsupported";
export interface SaveStatus { state: SaveState; updated_at: number | null; size: number | null }

/** Lokaler Screenshot (Original in voller Auflösung, Vorschau max. 1080p) */
export interface Shot {
  id: string; game_id: string; taken_at: number; source: "hotkey" | "folder"; original: string; preview: string;
  width: number; height: number; server_id: number | null; private: boolean;
}
/** Hochgeladener Screenshot (eigener oder von Freunden) */
export interface ScreenshotInfo { id: number; user_id: number; username: string; game_id: string; taken_at: number; width: number; height: number; mine: boolean }
export interface ActivityItem { id: number; user_id: number; username: string; game_id: string; kind: "first_played" | "screenshot" | "milestone"; ref_id: number | null; value: number | null; created_at: number }

/** netns: Spiel läuft in eigenem Netz-Namespace mit VPN-Adresse; forward: lokale Port-Weiterleitung (127.77.0.N) */
export interface NetStatus { mode: "netns" | "forward"; reason: string | null }
export interface FriendAddr { user_id: number; username: string; vpn_ip: string; local_ip: string | null }
