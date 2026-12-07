import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppState, DownloadItem, Friend, FriendRequest, GameMeta, GameStats, InstalledGame, RunnersInfo, ChatEvent, GameErrorEvent, SaveStatus, Shot, ScreenshotInfo, ActivityItem, NetStatus, FriendAddr, GameInvite,
} from "./types";

export const api = {
  getState: () => invoke<AppState>("get_state"),
  protonReady: () => invoke<boolean>("proton_ready"),
  setServerUrl: (url: string) => invoke<void>("set_server_url", { url }),
  login: () => invoke<AppState>("login"),
  logout: () => invoke<void>("logout"),
  setInstallDir: (path: string) => invoke<void>("set_install_dir", { path }),
  netStatus: () => invoke<NetStatus>("net_status"),
  friendAddresses: () => invoke<FriendAddr[]>("friend_addresses"),
  setShareScreenshots: (enabled: boolean) => invoke<void>("set_share_screenshots", { enabled }),
  listScreenshots: (game: string | null) => invoke<Shot[]>("list_screenshots", { game }),
  takeScreenshot: (id: string) => invoke<void>("take_screenshot", { id }),
  deleteScreenshot: (id: string, deleteOriginal = false) => invoke<void>("delete_screenshot", { id, deleteOriginal }),
  openScreenshot: (id: string) => invoke<void>("open_screenshot", { id }),
  sharedScreenshots: (game: string | null) => invoke<ScreenshotInfo[]>("shared_screenshots", { game }),
  screenshotImage: (id: number) => invoke<string>("screenshot_image", { id }),
  gameActivity: (id: string) => invoke<ActivityItem[]>("game_activity", { id }),
  setDiscordEnabled: (enabled: boolean) => invoke<void>("set_discord_enabled", { enabled }),

  listGames: () => invoke<GameMeta[]>("list_games"),
  gameStats: (id: string) => invoke<GameStats>("game_stats", { id }),
  wishlist: () => invoke<string[]>("wishlist"),
  wishlistAdd: (id: string) => invoke<void>("wishlist_add", { id }),
  wishlistRemove: (id: string) => invoke<void>("wishlist_remove", { id }),
  wishlistFriends: (id: string) => invoke<string[]>("wishlist_friends", { id }),

  listInstalled: () => invoke<InstalledGame[]>("list_installed"),
  installedSizes: () => invoke<Record<string, number>>("installed_sizes"),
  installGame: (id: string) => invoke<void>("install_game", { id }),
  uninstallGame: (id: string) => invoke<void>("uninstall_game", { id }),
  killGame: (id: string) => invoke<void>("kill_game", { id }),
  saveStatus: (id: string) => invoke<SaveStatus>("save_status", { id }),
  launchGame: (id: string, replace = false) => invoke<void>("launch_game", { id, replace }),
  inviteSend: (userId: number) => invoke<void>("invite_send", { userId }),
  inviteAccept: (id: number, replace = false) => invoke<"injected" | "launching">("invite_accept", { id, replace }),
  inviteDismiss: (id: number) => invoke<void>("invite_dismiss", { id }),
  inviteList: () => invoke<GameInvite[]>("invite_list"),
  inviteReady: () => invoke<boolean>("invite_ready"),
  runningGames: () => invoke<string[]>("running_games"),

  listDownloads: () => invoke<DownloadItem[]>("list_downloads"),
  pauseDownload: (id: string) => invoke<void>("pause_download", { id }),
  resumeDownload: (id: string) => invoke<void>("resume_download", { id }),
  cancelDownload: (id: string) => invoke<void>("cancel_download", { id }),

  friends: () => invoke<Friend[]>("friends"),
  friendRequests: () => invoke<FriendRequest[]>("friend_requests"),
  friendAdd: (username: string) => invoke<void>("friend_add", { username }),
  friendAccept: (userId: number) => invoke<void>("friend_accept", { userId }),
  friendRemove: (userId: number) => invoke<void>("friend_remove", { userId }),
  friendGames: (userId: number) => invoke<[string, number][]>("friend_games", { userId }),
  sendChat: (to: number, text: string) => invoke<void>("send_chat", { to, text }),

  listRunners: () => invoke<RunnersInfo>("list_runners"),
  installRunner: (name: string, url: string) => invoke<void>("install_runner", { name, url }),
  removeRunner: (name: string) => invoke<void>("remove_runner", { name }),
  setDefaultRunner: (name: string) => invoke<void>("set_default_runner", { name }),
};

export interface EventMap {
  downloads: DownloadItem[];
  friends: Friend[];
  "friend-requests-changed": null;
  chat: ChatEvent;
  "game-error": GameErrorEvent;
  "games-changed": null;
  "screenshots-changed": null;
  "screenshot-taken": { id: string; game_id: string; source: string };
  "screenshot-error": string;
  "session-expired": null;
  invite: GameInvite;
  "invite-ready": boolean;
}

/** Event-Listener, der ohne Tauri-Runtime nicht crasht. Gibt Aufräumfunktion zurück. */
export function on<K extends keyof EventMap>(name: K, cb: (payload: EventMap[K]) => void): () => void {
  let un: UnlistenFn | null = null;
  let dead = false;
  listen<EventMap[K]>(name, (e) => cb(e.payload))
    .then((u) => { if (dead) u(); else un = u; })
    .catch(() => {});
  return () => { dead = true; un?.(); };
}

export const errMsg = (e: unknown): string => (typeof e === "string" ? e : e instanceof Error ? e.message : String(e));
