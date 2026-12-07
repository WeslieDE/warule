import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api, on, errMsg } from "./api";
import { t as tr } from "./i18n";
import { reportError, reportInfo } from "../components/Toaster";
import type { GameErrorEvent, AppState, ChatMsg, DownloadItem, Friend, FriendRequest, GameInvite, GameMeta, InstalledGame } from "./types";

export type Page = "store" | "library" | "friends" | "downloads" | "gallery" | "runners" | "settings";
export const ACTIVE_STATES = ["queued", "downloading", "paused", "extracting", "installing"];

interface Ctx {
  app: AppState | null;
  ready: boolean;
  setApp: (a: AppState) => void;
  reloadApp: () => Promise<void>;
  games: GameMeta[];
  installed: InstalledGame[];
  running: string[];
  wishlist: string[];
  setWishlist: (w: string[]) => void;
  downloads: DownloadItem[];
  friends: Friend[];
  requests: FriendRequest[];
  chats: Record<number, ChatMsg[]>;
  unread: Record<number, number>;
  /** Einladungen von Freunden in ihr laufendes Spiel (ans Spiel geht sie erst nach Annehmen) */
  invites: GameInvite[];
  /** Das eigene laufende Spiel bietet Beitreten an (Lobby/Connect-String) -> Einladen möglich */
  inviteReady: boolean;
  dismissInvite: (id: number) => void;
  acceptInvite: (id: number, replace?: boolean) => Promise<"injected" | "launching">;
  /** Startet etwas, das ein Spiel startet; läuft schon ein anderes, wird erst nachgefragt (es läuft nur eins gleichzeitig). */
  withReplace: <T,>(call: (replace: boolean) => Promise<T>) => Promise<T | undefined>;
  replaceAsk: { id: string; go: () => void } | null;
  clearReplaceAsk: () => void;
  /** Freund, dessen Einladung zuletzt eintraf (Freunde-Tab wählt ihn vor) */
  inviteFrom: number | null;
  addOwnChat: (to: number, text: string) => void;
  setActiveChat: (id: number | null) => void;
  nav: { page: Page; gameId: string | null };
  go: (page: Page, gameId?: string | null) => void;
  /** Galerie öffnen, optional mit Spielfilter */
  galleryGame: string | null;
  openGallery: (gameId?: string | null) => void;
  bg: string | null;
  setBg: (u: string | null) => void;
  gameName: (id: string) => string;
  reloadGames: () => Promise<void>;
  /** Linux: ist ein Proton-Runner installiert? (Windows: immer true) */
  protonReady: boolean;
  needsProton: (g: { linux: boolean } | undefined) => boolean;
  gameError: GameErrorEvent | null;
  clearGameError: () => void;
  /** Lädt Spiele, Wunschliste und Installationen asynchron im Hintergrund neu (ohne Ladezustand). */
  refreshAll: () => void;
}

const C = createContext<Ctx>(null as unknown as Ctx);
export const useApp = () => useContext(C);

export function AppProvider({ children }: { children: ReactNode }) {
  const [app, setApp] = useState<AppState | null>(null);
  const [ready, setReady] = useState(false);
  const [games, setGames] = useState<GameMeta[]>([]);
  const [installed, setInstalled] = useState<InstalledGame[]>([]);
  const [running, setRunning] = useState<string[]>([]);
  const [wishlist, setWishlist] = useState<string[]>([]);
  const [downloads, setDownloads] = useState<DownloadItem[]>([]);
  const [friends, setFriends] = useState<Friend[]>([]);
  const [requests, setRequests] = useState<FriendRequest[]>([]);
  const [chats, setChats] = useState<Record<number, ChatMsg[]>>({});
  const [unread, setUnread] = useState<Record<number, number>>({});
  const [nav, setNav] = useState<{ page: Page; gameId: string | null }>({ page: "store", gameId: null });
  const [bg, setBg] = useState<string | null>(null);
  const [galleryGame, setGalleryGame] = useState<string | null>(null);
  const [invites, setInvites] = useState<GameInvite[]>([]);
  const [inviteReady, setInviteReady] = useState(false);
  const [replaceAsk, setReplaceAsk] = useState<{ id: string; go: () => void } | null>(null);
  const [inviteFrom, setInviteFrom] = useState<number | null>(null);
  const gamesRef = useRef<GameMeta[]>([]);
  gamesRef.current = games;
  const activeChat = useRef<number | null>(null);
  const [protonReady, setProtonReady] = useState(true);
  const [gameError, setGameError] = useState<GameErrorEvent | null>(null);
  const refreshProton = useCallback(() => { api.protonReady().then(setProtonReady).catch(() => {}); }, []);

  const reloadApp = useCallback(async () => {
    try { setApp(await api.getState()); } catch { /* keine Tauri-Runtime */ }
    setReady(true);
  }, []);
  useEffect(() => { reloadApp(); }, [reloadApp]);

  const loggedIn = !!app?.logged_in;
  const reloadGames = useCallback(async () => {
    const [i, r] = await Promise.allSettled([api.listInstalled(), api.runningGames()]);
    if (i.status === "fulfilled") setInstalled(i.value);
    if (r.status === "fulfilled") setRunning(r.value);
    refreshProton();
  }, [refreshProton]);
  const refreshAll = useCallback(() => {
    api.listGames().then(setGames).catch(() => {});
    api.wishlist().then(setWishlist).catch(() => {});
    reloadGames();
  }, [reloadGames]);
  const reloadRequests = useCallback(() => api.friendRequests().then(setRequests).catch(() => {}), []);

  useEffect(() => {
    if (!loggedIn) return;
    api.listGames().then(setGames).catch(() => {});
    api.wishlist().then(setWishlist).catch(() => {});
    api.listDownloads().then(setDownloads).catch(() => {});
    api.friends().then(setFriends).catch(() => {});
    api.inviteList().then(setInvites).catch(() => {});
    api.inviteReady().then(setInviteReady).catch(() => {});
    reloadRequests();
    reloadGames();
  }, [loggedIn, reloadGames, reloadRequests]);

  useEffect(() => {
    const offs = [
      on("downloads", setDownloads),
      on("friends", setFriends),
      on("friend-requests-changed", reloadRequests),
      on("games-changed", reloadGames),
      on("game-error", setGameError),
      on("screenshot-taken", () => reportInfo(tr("shots.taken"))),
      on("screenshot-error", (m) => reportError(m)),
      on("session-expired", () => { setApp((a) => (a ? { ...a, logged_in: false } : a)); }),
      on("invite", (i) => {
        setInvites((l) => [...l.filter((x) => !(x.from === i.from && x.game === i.game)), i]);
        setNav({ page: "friends", gameId: null });
        setInviteFrom(i.from);
        reportInfo(tr("invite.received", { name: i.username, game: gamesRef.current.find((g) => g.id === i.game)?.name ?? i.game }));
      }),
      on("invite-ready", setInviteReady),
      on("chat", (m) => {
        setChats((c) => ({ ...c, [m.from]: [...(c[m.from] ?? []), { mine: false, text: m.text, ts: Date.now() }] }));
        if (activeChat.current !== m.from) setUnread((u) => ({ ...u, [m.from]: (u[m.from] ?? 0) + 1 }));
      }),
    ];
    return () => offs.forEach((f) => f());
  }, [reloadGames, reloadRequests]);

  const addOwnChat = useCallback((to: number, text: string) => {
    setChats((c) => ({ ...c, [to]: [...(c[to] ?? []), { mine: true, text, ts: Date.now() }] }));
  }, []);
  const setActiveChat = useCallback((id: number | null) => {
    activeChat.current = id;
    if (id !== null) setUnread((u) => (u[id] ? { ...u, [id]: 0 } : u));
  }, []);
  const dismissInvite = useCallback((id: number) => { setInvites((l) => l.filter((i) => i.id !== id)); api.inviteDismiss(id).catch(() => {}); }, []);
  const acceptInvite = useCallback(async (id: number, replace = false) => {
    try {
      const r = await api.inviteAccept(id, replace);
      setInvites((l) => l.filter((i) => i.id !== id));
      return r;
    } catch (e) {
      api.inviteList().then(setInvites).catch(() => {}); // abgelaufene Einladungen verschwinden auch im UI
      throw e;
    }
  }, []);
  const withReplace = useCallback(async <T,>(call: (replace: boolean) => Promise<T>): Promise<T | undefined> => {
    try { return await call(false); } catch (e) {
      const m = errMsg(e);
      if (!m.startsWith("OTHER_RUNNING:")) throw e;
      setReplaceAsk({ id: m.slice("OTHER_RUNNING:".length), go: () => { call(true).catch((x) => reportError(errMsg(x))); } });
      return undefined;
    }
  }, []);
  const go = useCallback((page: Page, gameId: string | null = null) => setNav({ page, gameId }), []);
  const openGallery = useCallback((g: string | null = null) => { setGalleryGame(g); setNav({ page: "gallery", gameId: null }); }, []);
  const gameName = useCallback((id: string) => games.find((g) => g.id === id)?.name ?? id, [games]);

  const value = useMemo<Ctx>(() => ({
    app, ready, setApp, reloadApp, games, installed, running, wishlist, setWishlist, downloads, friends, requests,
    chats, unread, inviteFrom, withReplace, replaceAsk, clearReplaceAsk: () => setReplaceAsk(null), invites, inviteReady, dismissInvite, acceptInvite, addOwnChat, setActiveChat, nav, go, galleryGame, openGallery, bg, setBg, gameName, reloadGames, refreshAll, protonReady, gameError, clearGameError: () => setGameError(null),
    needsProton: (g) => app?.os === "linux" && !!g && !g.linux,
  }), [app, ready, reloadApp, games, installed, running, wishlist, downloads, friends, requests, chats, unread, inviteFrom, withReplace, replaceAsk, invites, inviteReady, dismissInvite, acceptInvite,
    addOwnChat, setActiveChat, nav, go, galleryGame, openGallery, bg, gameName, reloadGames, refreshAll, protonReady, gameError]);

  return <C.Provider value={value}>{children}</C.Provider>;
}
