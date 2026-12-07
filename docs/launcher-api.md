# Launcher: Tauri-Command-Vertrag (Frontend <-> Rust-Backend)

Alle Aufrufe per `invoke(name, args)` aus `@tauri-apps/api/core`; Events per `listen` aus `@tauri-apps/api/event`.
Argument-Namen in camelCase. Rückgabeobjekte: snake_case-Felder wie unten. Fehler = rejected Promise mit String.

## Typen
GameMeta { id, name, description, kind:"game"|"dlc", dependency:string|null, save_path, screenshot_paths:string[], windows:bool, linux:bool,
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
invite_send(userId) ; invite_accept(id) -> "injected"|"launching" ; invite_dismiss(id) ; invite_list() -> {id,from,username,game,at}[] ; invite_ready() -> bool
list_runners() -> RunnersInfo (nur Linux) ; install_runner(name, url) ; remove_runner(name) ; set_default_runner(name)
  (Runner-Downloads erscheinen in list_downloads mit id "runner:<name>")

## Screenshots
Shot { id, game_id, taken_at, source:"hotkey"|"folder", original, preview, width, height, server_id:number|null, private:bool }
ScreenshotInfo { id, user_id, username, game_id, taken_at, width, height, mine:bool }
ActivityItem { id, user_id, username, game_id, kind:"first_played"|"screenshot"|"milestone", ref_id:number|null, value:number|null, created_at }
list_screenshots(game|null) -> Shot[] (lokal) ; take_screenshot(id) ; delete_screenshot(id, deleteOriginal) ; open_screenshot(id)
shared_screenshots(game|null) -> ScreenshotInfo[] (eigene + Freunde) ; screenshot_image(id:number) -> lokaler Dateipfad (Cache) ; game_activity(id) -> ActivityItem[]
set_share_screenshots(enabled)
Bilder anzeigen: `convertFileSrc(path)` (Asset-Protokoll, Scope = <base>/screenshots). F12 ist nur registriert, solange ein Spiel läuft.
Hochgeladen wird nur `preview` (max. 1920x1080, JPEG 75 %); das Original bleibt lokal.
Spiel-Metadaten `screenshot_paths`: Ordner (einer pro Eintrag) mit Platzhaltern %APPDATA% %LOCALAPPDATA% %DOCUMENTS% %PICTURES% %USERPROFILE% %HOME% %GAMEDIR% ~ (Groß/Klein egal; unter Proton im Wine-Prefix).

## Netzwerk
net_status() -> { mode:"netns"|"forward", reason:string|null } ; friend_addresses() -> [{ user_id, username, vpn_ip, local_ip:string|null }]
GameMeta.net_ports: [{ proto:"tcp"|"udp", port }] – nur Spiele mit Ports bekommen Tunnel (Namespace bzw. Port-Weiterleitung).
Namespace-Helfer: `warule --ns-helper -- <programm> <args>` (intern; Konfiguration per Env WARULE_NS_CONF).

## Events
"downloads"  payload DownloadItem[]  (alle ~500ms solange aktiv, plus bei Änderung)
"friends"    payload Friend[]        (Snapshot bei jeder Änderung)
"friend-requests-changed"  payload null  (neu laden)
"chat"       payload { from:number, username:string, text:string }
"invite"     payload { id, from, username, game, at }  (Einladung eines Freundes; ans Spiel erst nach invite_accept)
"invite-ready" payload bool  (das eigene Spiel bietet Beitreten an -> invite_send möglich)
"screenshots-changed" payload null (Galerie neu laden) ; "screenshot-taken" { id, game_id, source } ; "screenshot-error" string
"games-changed" payload null (Installations-/Laufstatus geändert -> list_installed/running_games neu laden)
"session-expired" payload null -> zurück zum Login
