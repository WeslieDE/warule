# Launcher: Tauri-Command-Vertrag (Frontend <-> Rust-Backend)

Alle Aufrufe per `invoke(name, args)` aus `@tauri-apps/api/core`; Events per `listen` aus `@tauri-apps/api/event`.
Argument-Namen in camelCase. Rückgabeobjekte: snake_case-Felder wie unten. Fehler = rejected Promise mit String.

## Typen
GameMeta { id, name, description, kind:"game"|"dlc", dependency:string|null, save_path, windows:bool, linux:bool,
  exe_windows, exe_linux, install_subdir, version, background_url:string|null, trailer_url:string|null,
  screenshots:string[], download_windows:string|null, download_linux:string|null, size_windows:number, size_linux:number }
GameStats { total_seconds, my_seconds, friends:[{username, seconds}] }
Friend { user_id, username, online:bool, game:string|null }   // game = GameID, das gerade gespielt wird
FriendRequest { user_id, username }
InstalledGame { id, version, installed_at:number(unix), path:string, dlcs:string[] , playtime_seconds:number }
DownloadItem { id:string, name:string, state:"queued"|"downloading"|"paused"|"extracting"|"installing"|"done"|"error"|"cancelled",
  received:number, total:number, speed:number(bytes/s), error:string|null }
AppState { server_url:string|null, logged_in:bool, username:string|null, is_admin:bool, os:"windows"|"linux", portable:bool,
  install_dir:string, discord_enabled:bool, version:string }
RunnerRelease { name:string, tag:string, kind:"GE-Proton"|"CachyOS", url:string, size:number }
RunnersInfo { available:RunnerRelease[], installed:string[], default:string|null }

## Commands
get_state() -> AppState
set_server_url(url) ; login() -> AppState   (öffnet Systembrowser für OAuth, wartet) ; logout()
set_install_dir(path) ; set_discord_enabled(enabled)
list_games() -> GameMeta[] ; game_stats(id) -> GameStats
wishlist() -> string[] ; wishlist_add(id) ; wishlist_remove(id) ; wishlist_friends(id) -> string[] (Namen)
list_installed() -> InstalledGame[] ; install_game(id) ; uninstall_game(id) ; launch_game(id) ; running_games() -> string[]
list_downloads() -> DownloadItem[] ; pause_download(id) ; resume_download(id) ; cancel_download(id)
friends() -> Friend[] ; friend_requests() -> FriendRequest[] ; friend_add(username) ; friend_accept(userId) ; friend_remove(userId)
friend_games(userId) -> [string, number][]  (GameID, Sekunden) ; send_chat(to:number, text)
list_runners() -> RunnersInfo (nur Linux) ; install_runner(name, url) ; remove_runner(name) ; set_default_runner(name)
  (Runner-Downloads erscheinen in list_downloads mit id "runner:<name>")

## Events
"downloads"  payload DownloadItem[]  (alle ~500ms solange aktiv, plus bei Änderung)
"friends"    payload Friend[]        (Snapshot bei jeder Änderung)
"friend-requests-changed"  payload null  (neu laden)
"chat"       payload { from:number, username:string, text:string }
"games-changed" payload null (Installations-/Laufstatus geändert -> list_installed/running_games neu laden)
"session-expired" payload null -> zurück zum Login
