import { useEffect, useState } from "react";
import { ArrowLeft, Camera, Images, PlayCircle, Skull, Download, Play, Heart, Trash2, Monitor, Terminal, Clock, Users, Loader2 } from "lucide-react";
import { api, errMsg, on } from "../lib/api";
import { ACTIVE_STATES, useApp } from "../lib/store";
import type { ActivityItem, GameStats } from "../lib/types";
import { useT } from "../lib/i18n";
import { fmtAgo, fmtBytes, fmtPlaytime } from "../lib/format";
import { reportError } from "../components/Toaster";
import CloudSave from "../components/CloudSave";
import { ShotThumb, ShotViewer, type ShotItem } from "../components/Shots";
import { ConfirmDialog, ErrorBox, Lightbox, ProgressBar } from "../components/ui";

function Activity({ id }: { id: string }) {
  const t = useT();
  const { app, openGallery } = useApp();
  const [items, setItems] = useState<ActivityItem[]>([]);
  const [idx, setIdx] = useState<number | null>(null);
  useEffect(() => {
    const load = () => api.gameActivity(id).then(setItems).catch(() => setItems([]));
    load();
    return on("screenshots-changed", load);
  }, [id]);
  const shots: ShotItem[] = items.filter((a) => a.kind === "screenshot" && a.ref_id !== null)
    .map((a) => ({ key: `s${a.ref_id}`, game_id: a.game_id, taken_at: a.created_at, username: a.username, mine: a.username === app?.username, serverId: a.ref_id! }));
  return (
    <section>
      <div className="mb-3 flex items-center justify-between gap-3">
        <h2 className="text-lg font-bold text-white">{t("activity.title")}</h2>
        <button className="btn-ghost" onClick={() => openGallery(id)}><Images size={15} />{t("activity.allShots")}</button>
      </div>
      {items.length === 0 ? <p className="card p-4 text-sm text-slate-400">{t("activity.empty")}</p> : (
        <ul className="space-y-2">
          {items.map((a) => {
            const me = a.username === app?.username;
            const text = t(`activity.${a.kind}${me ? ".me" : ""}`, { name: a.username, n: a.value ?? 0 });
            const si = shots.findIndex((s) => s.serverId === a.ref_id);
            return (
              <li key={a.id} className="card p-3">
                <div className="flex items-baseline justify-between gap-3 text-sm"><span className="text-slate-200">{text}</span><span className="shrink-0 text-xs text-slate-500">{fmtAgo(a.created_at)}</span></div>
                {a.kind === "screenshot" && si >= 0 && <div className="mt-2 max-w-xs"><ShotThumb item={shots[si]} onOpen={() => setIdx(si)} /></div>}
              </li>
            );
          })}
        </ul>
      )}
      <ShotViewer items={shots} index={idx} onIndex={setIdx} onClose={() => setIdx(null)} />
    </section>
  );
}

export default function GamePage({ id }: { id: string }) {
  const t = useT();
  const { games, installed, running, wishlist, setWishlist, downloads, app, go, setBg, reloadGames, nav, protonReady, needsProton, withReplace } = useApp();
  const game = games.find((g) => g.id === id);
  const [stats, setStats] = useState<GameStats | null>(null);
  const [wishFriends, setWishFriends] = useState<string[]>([]);
  const [shot, setShot] = useState<number | null>(null);
  const [confirm, setConfirm] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [trailer, setTrailer] = useState(false);
  const [killAsk, setKillAsk] = useState(false);
  useEffect(() => setTrailer(false), [id]);

  useEffect(() => { setBg(game?.background_url ?? null); return () => setBg(null); }, [game?.background_url, setBg]);
  useEffect(() => {
    api.gameStats(id).then(setStats).catch(() => setStats(null));
    api.wishlistFriends(id).then(setWishFriends).catch(() => setWishFriends([]));
  }, [id]);

  if (!game) return <div className="p-8 text-slate-400">{t("game.notFound")}</div>;

  const linux = app?.os === "linux";
  const noLinuxBuild = linux && !game.linux;
  const size = linux && game.linux ? game.size_linux : game.size_windows;
  const inst = installed.find((i) => i.id === id);
  const isRunning = running.includes(id);
  const dl = downloads.find((d) => d.id === id && ACTIVE_STATES.includes(d.state));
  const dlcs = games.filter((g) => g.kind === "dlc" && g.dependency === id);
  const wished = wishlist.includes(id);

  const run = async (fn: () => Promise<unknown>) => {
    setErr(null);
    try { await fn(); await reloadGames(); } catch (e) { setErr(errMsg(e)); }
  };
  const toggleWish = () => run(async () => {
    if (wished) { await api.wishlistRemove(id); setWishlist(wishlist.filter((w) => w !== id)); }
    else { await api.wishlistAdd(id); setWishlist([...wishlist, id]); }
  });

  const blocked = needsProton(game) && !protonReady;
  let main;
  if (isRunning) main = <><button className="btn-danger px-8 py-3 text-base" onClick={() => setKillAsk(true)}><Skull size={18} />{t("game.quit")}</button>
    <button className="btn-ghost py-3" title={t("shots.takeHint")} onClick={() => run(() => api.takeScreenshot(id))}><Camera size={18} />{t("shots.take")} <kbd className="rounded bg-white/10 px-1.5 text-xs">F12</kbd></button></>;
  else if (dl) main = <button className="btn-ghost px-8 py-3 text-base" onClick={() => go("downloads")}>{dl.state === "queued" ? t("game.queued") : t("game.downloading")} ({dl.total ? Math.round((dl.received / dl.total) * 100) : 0}%)</button>;
  else if (inst) main = <button className="btn-primary px-8 py-3 text-base disabled:cursor-not-allowed disabled:opacity-40" disabled={blocked} title={blocked ? t("common.noProton") : undefined} onClick={() => run(() => withReplace((r) => api.launchGame(id, r)))}><Play size={18} />{t("common.play")}</button>;
  else if (game.removed) main = null;
  else main = <button className="btn-primary px-8 py-3 text-base" onClick={() => run(() => api.installGame(id))}><Download size={18} />{t("game.install")}</button>;

  return (
    <div className="h-full overflow-y-auto scrollbar-thin scrollbar-thumb-white/10 scrollbar-track-transparent p-8">
      <button className="btn-ghost mb-6" onClick={() => go(nav.page)} aria-label={t("common.back")}><ArrowLeft size={16} />{t("common.back")}</button>
      <header className="max-w-3xl pt-16">
        <div className="flex flex-wrap gap-2 text-xs">
          {game.windows && <span className="flex items-center gap-1 rounded-full bg-white/10 px-2.5 py-1"><Monitor size={12} />Windows</span>}
          {game.linux && <span className="flex items-center gap-1 rounded-full bg-white/10 px-2.5 py-1"><Terminal size={12} />Linux</span>}
          <span className="rounded-full bg-white/10 px-2.5 py-1">v{game.version}</span>
          {!!size && <span className="rounded-full bg-white/10 px-2.5 py-1">{fmtBytes(size)}</span>}
        </div>
        <h1 className="mt-3 text-5xl font-black tracking-tight text-white">{game.name}</h1>
        {game.removed && <p className="mt-2 text-sm text-amber-300">{t("game.removed")}</p>}
        {noLinuxBuild && <p className="mt-2 text-sm text-accent-hover">{t("game.noLinuxBuild")}</p>}
        <p className="mt-4 whitespace-pre-line text-slate-300">{game.description}</p>
        <div className="mt-6 flex flex-wrap items-center gap-3">
          {main}
          {!game.removed && <button className={wished ? "btn-primary" : "btn-ghost"} aria-pressed={wished} onClick={toggleWish}>
            <Heart size={16} fill={wished ? "currentColor" : "none"} />{wished ? t("game.onWishlist") : t("game.wishlist")}
          </button>}
          {inst && !isRunning && <button className="btn-danger" onClick={() => setConfirm(true)}><Trash2 size={16} />{t("game.uninstall")}</button>}
        </div>
        {inst && <div className="mt-4"><CloudSave id={id} /></div>}
        {dl && <div className="mt-4 max-w-sm"><ProgressBar value={dl.total ? dl.received / dl.total : 0} paused={dl.state === "paused"} /></div>}
        {inst && blocked && (
          <p className="mt-3 text-sm text-amber-300">{t("common.needsProton")} <button className="underline" onClick={() => go("runners")}>{t("common.installInRunners")}</button></p>
        )}
        <div className="mt-3 max-w-xl"><ErrorBox msg={err} /></div>
        {wishFriends.length > 0 && (
          <p className="mt-4 text-sm text-slate-400"><Heart size={13} className="mr-1 inline" />{t("game.wishedBy")}: <span className="text-slate-200">{wishFriends.join(", ")}</span></p>
        )}
      </header>

      <div className="mt-10 grid gap-6 xl:grid-cols-[1fr_20rem]">
        <div className="space-y-6 min-w-0">
          {game.trailer_url && (
            <section className="card overflow-hidden">
              {trailer
                ? <video controls autoPlay preload="auto" src={game.trailer_url} onError={() => { setTrailer(false); reportError(t("error.trailer")); }} className="aspect-video w-full bg-black" aria-label={t("game.trailer")} />
                : (
                  <button onClick={() => setTrailer(true)} aria-label={t("game.playTrailer")} className="group relative block aspect-video w-full bg-black">
                    {game.background_url && <img onError={(e) => (e.currentTarget.style.visibility = "hidden")} src={game.background_url} alt="" className="absolute inset-0 h-full w-full object-cover opacity-70 transition group-hover:opacity-90" />}
                    <span className="absolute inset-0 grid place-items-center"><PlayCircle size={64} className="text-white drop-shadow-lg transition group-hover:scale-110" /></span>
                    <span className="absolute bottom-3 left-4 text-sm font-semibold text-white drop-shadow">{t("game.playTrailer")}</span>
                  </button>
                )}
            </section>
          )}
          {game.screenshots.length > 0 && (
            <section>
              <h2 className="mb-3 text-lg font-bold text-white">{t("game.screenshots")}</h2>
              <div className="grid grid-cols-[repeat(auto-fill,minmax(12rem,1fr))] gap-3">
                {game.screenshots.map((s, i) => (
                  <button key={s} onClick={() => setShot(i)} aria-label={t("game.enlarge", { n: i + 1 })} className="overflow-hidden rounded-card border border-white/5 hover:border-accent/60">
                    <img onError={(e) => (e.currentTarget.style.visibility = "hidden")} src={s} alt="" loading="lazy" className="aspect-video w-full object-cover transition hover:scale-105" />
                  </button>
                ))}
              </div>
            </section>
          )}
          <Activity id={id} />
          {dlcs.length > 0 && (
            <section>
              <h2 className="mb-3 text-lg font-bold text-white">{t("game.dlc")}</h2>
              <div className="space-y-2">
                {dlcs.map((d) => {
                  const have = inst?.dlcs.includes(d.id) || installed.some((i) => i.id === d.id);
                  const busy = downloads.some((x) => x.id === d.id && ACTIVE_STATES.includes(x.state));
                  return (
                    <div key={d.id} className="card flex items-center justify-between gap-4 p-4">
                      <div className="min-w-0"><p className="truncate font-semibold text-white">{d.name}</p><p className="truncate text-xs text-slate-400">{d.description}</p></div>
                      {have ? <span className="text-sm text-accent-hover">{t("common.installed")}</span>
                        : <button className="btn-primary shrink-0" disabled={busy} onClick={() => run(() => api.installGame(d.id))}><Download size={16} />{busy ? t("common.loading") : t("common.install")}</button>}
                    </div>
                  );
                })}
              </div>
            </section>
          )}
        </div>

        <aside className="card h-fit p-5">
          <h2 className="flex items-center gap-2 text-sm font-bold uppercase tracking-wider text-slate-400"><Clock size={14} />{t("game.playtime")}</h2>
          {stats ? (
            <>
              <dl className="mt-3 space-y-1 text-sm">
                <div className="flex justify-between"><dt className="text-slate-400">{t("game.you")}</dt><dd className="font-semibold text-white">{fmtPlaytime(stats.my_seconds)}</dd></div>
                <div className="flex justify-between"><dt className="text-slate-400">{t("game.allPlayers")}</dt><dd className="font-semibold text-white">{fmtPlaytime(stats.total_seconds)}</dd></div>
              </dl>
              <h3 className="mt-5 flex items-center gap-2 text-sm font-bold uppercase tracking-wider text-slate-400"><Users size={14} />{t("game.friends")}</h3>
              {stats.friends.length === 0 ? <p className="mt-2 text-sm text-slate-500">{t("game.noFriendsPlayed")}</p> : (
                <ul className="mt-2 space-y-1 text-sm">
                  {stats.friends.map((f) => <li key={f.username} className="flex justify-between"><span>{f.username}</span><span className="text-slate-400">{fmtPlaytime(f.seconds)}</span></li>)}
                </ul>
              )}
            </>
          ) : <p className="mt-3 text-sm text-slate-500">{t("game.noData")}</p>}
        </aside>
      </div>

      <Lightbox images={game.screenshots} index={shot} onClose={() => setShot(null)} onIndex={setShot} />
      <ConfirmDialog open={confirm} title={t("game.uninstallTitle", { name: game.name })}
        text={t("game.uninstallText")}
        confirmLabel={t("game.uninstall")} onClose={() => setConfirm(false)} onConfirm={() => run(() => api.uninstallGame(id))} />
      <ConfirmDialog open={killAsk} title={t("common.killTitle", { name: game.name })}
        text={t("common.killText")}
        confirmLabel={t("common.killGame")} onClose={() => setKillAsk(false)} onConfirm={() => run(() => api.killGame(id))} />
      <div className="h-8" />
    </div>
  );
}
