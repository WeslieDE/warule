import { useEffect, useState } from "react";
import { ArrowLeft, PlayCircle, Skull, Download, Play, Heart, Trash2, Monitor, Terminal, Clock, Users, Loader2 } from "lucide-react";
import { api, errMsg } from "../lib/api";
import { ACTIVE_STATES, useApp } from "../lib/store";
import type { GameStats } from "../lib/types";
import { fmtBytes, fmtPlaytime } from "../lib/format";
import { reportError } from "../components/Toaster";
import CloudSave from "../components/CloudSave";
import { ConfirmDialog, ErrorBox, Lightbox, ProgressBar } from "../components/ui";

export default function GamePage({ id }: { id: string }) {
  const { games, installed, running, wishlist, setWishlist, downloads, app, go, setBg, reloadGames, nav, protonReady, needsProton } = useApp();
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

  if (!game) return <div className="p-8 text-slate-400">Spiel nicht gefunden.</div>;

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
  if (isRunning) main = <button className="btn-danger px-8 py-3 text-base" onClick={() => setKillAsk(true)}><Skull size={18} />Spiel beenden</button>;
  else if (dl) main = <button className="btn-ghost px-8 py-3 text-base" onClick={() => go("downloads")}>{dl.state === "queued" ? "In Warteschlange" : "Wird geladen"} ({dl.total ? Math.round((dl.received / dl.total) * 100) : 0}%)</button>;
  else if (inst) main = <button className="btn-primary px-8 py-3 text-base disabled:cursor-not-allowed disabled:opacity-40" disabled={blocked} title={blocked ? "Kein Proton-Runner installiert" : undefined} onClick={() => run(() => api.launchGame(id))}><Play size={18} />Spielen</button>;
  else main = <button className="btn-primary px-8 py-3 text-base" onClick={() => run(() => api.installGame(id))}><Download size={18} />Installieren</button>;

  return (
    <div className="h-full overflow-y-auto scrollbar-thin scrollbar-thumb-white/10 scrollbar-track-transparent p-8">
      <button className="btn-ghost mb-6" onClick={() => go(nav.page)} aria-label="Zurück"><ArrowLeft size={16} />Zurück</button>
      <header className="max-w-3xl pt-16">
        <div className="flex flex-wrap gap-2 text-xs">
          {game.windows && <span className="flex items-center gap-1 rounded-full bg-white/10 px-2.5 py-1"><Monitor size={12} />Windows</span>}
          {game.linux && <span className="flex items-center gap-1 rounded-full bg-white/10 px-2.5 py-1"><Terminal size={12} />Linux</span>}
          <span className="rounded-full bg-white/10 px-2.5 py-1">v{game.version}</span>
          {!!size && <span className="rounded-full bg-white/10 px-2.5 py-1">{fmtBytes(size)}</span>}
        </div>
        <h1 className="mt-3 text-5xl font-black tracking-tight text-white">{game.name}</h1>
        {noLinuxBuild && <p className="mt-2 text-sm text-accent-hover">Kein Linux-Build, läuft über Proton.</p>}
        <p className="mt-4 whitespace-pre-line text-slate-300">{game.description}</p>
        <div className="mt-6 flex flex-wrap items-center gap-3">
          {main}
          <button className={wished ? "btn-primary" : "btn-ghost"} aria-pressed={wished} onClick={toggleWish}>
            <Heart size={16} fill={wished ? "currentColor" : "none"} />{wished ? "Auf der Wunschliste" : "Wunschliste"}
          </button>
          {inst && !isRunning && <button className="btn-danger" onClick={() => setConfirm(true)}><Trash2 size={16} />Deinstallieren</button>}
        </div>
        {inst && <div className="mt-4"><CloudSave id={id} /></div>}
        {dl && <div className="mt-4 max-w-sm"><ProgressBar value={dl.total ? dl.received / dl.total : 0} paused={dl.state === "paused"} /></div>}
        {inst && blocked && (
          <p className="mt-3 text-sm text-amber-300">Zum Starten ist ein Proton-Runner nötig. <button className="underline" onClick={() => go("runners")}>Im Runner-Manager installieren</button></p>
        )}
        <div className="mt-3 max-w-xl"><ErrorBox msg={err} /></div>
        {wishFriends.length > 0 && (
          <p className="mt-4 text-sm text-slate-400"><Heart size={13} className="mr-1 inline" />Auf der Wunschliste von: <span className="text-slate-200">{wishFriends.join(", ")}</span></p>
        )}
      </header>

      <div className="mt-10 grid gap-6 xl:grid-cols-[1fr_20rem]">
        <div className="space-y-6 min-w-0">
          {game.trailer_url && (
            <section className="card overflow-hidden">
              {trailer
                ? <video controls autoPlay preload="auto" src={game.trailer_url} onError={() => { setTrailer(false); reportError("Trailer konnte nicht abgespielt werden."); }} className="aspect-video w-full bg-black" aria-label="Trailer" />
                : (
                  <button onClick={() => setTrailer(true)} aria-label="Trailer abspielen" className="group relative block aspect-video w-full bg-black">
                    {game.background_url && <img onError={(e) => (e.currentTarget.style.visibility = "hidden")} src={game.background_url} alt="" className="absolute inset-0 h-full w-full object-cover opacity-70 transition group-hover:opacity-90" />}
                    <span className="absolute inset-0 grid place-items-center"><PlayCircle size={64} className="text-white drop-shadow-lg transition group-hover:scale-110" /></span>
                    <span className="absolute bottom-3 left-4 text-sm font-semibold text-white drop-shadow">Trailer abspielen</span>
                  </button>
                )}
            </section>
          )}
          {game.screenshots.length > 0 && (
            <section>
              <h2 className="mb-3 text-lg font-bold text-white">Screenshots</h2>
              <div className="grid grid-cols-[repeat(auto-fill,minmax(12rem,1fr))] gap-3">
                {game.screenshots.map((s, i) => (
                  <button key={s} onClick={() => setShot(i)} aria-label={`Screenshot ${i + 1} vergrößern`} className="overflow-hidden rounded-card border border-white/5 hover:border-accent/60">
                    <img onError={(e) => (e.currentTarget.style.visibility = "hidden")} src={s} alt="" loading="lazy" className="aspect-video w-full object-cover transition hover:scale-105" />
                  </button>
                ))}
              </div>
            </section>
          )}
          {dlcs.length > 0 && (
            <section>
              <h2 className="mb-3 text-lg font-bold text-white">Zusatzinhalte</h2>
              <div className="space-y-2">
                {dlcs.map((d) => {
                  const have = inst?.dlcs.includes(d.id) || installed.some((i) => i.id === d.id);
                  const busy = downloads.some((x) => x.id === d.id && ACTIVE_STATES.includes(x.state));
                  return (
                    <div key={d.id} className="card flex items-center justify-between gap-4 p-4">
                      <div className="min-w-0"><p className="truncate font-semibold text-white">{d.name}</p><p className="truncate text-xs text-slate-400">{d.description}</p></div>
                      {have ? <span className="text-sm text-accent-hover">Installiert</span>
                        : <button className="btn-primary shrink-0" disabled={busy} onClick={() => run(() => api.installGame(d.id))}><Download size={16} />{busy ? "Lädt…" : "Installieren"}</button>}
                    </div>
                  );
                })}
              </div>
            </section>
          )}
        </div>

        <aside className="card h-fit p-5">
          <h2 className="flex items-center gap-2 text-sm font-bold uppercase tracking-wider text-slate-400"><Clock size={14} />Spielzeit</h2>
          {stats ? (
            <>
              <dl className="mt-3 space-y-1 text-sm">
                <div className="flex justify-between"><dt className="text-slate-400">Du</dt><dd className="font-semibold text-white">{fmtPlaytime(stats.my_seconds)}</dd></div>
                <div className="flex justify-between"><dt className="text-slate-400">Alle Spieler</dt><dd className="font-semibold text-white">{fmtPlaytime(stats.total_seconds)}</dd></div>
              </dl>
              <h3 className="mt-5 flex items-center gap-2 text-sm font-bold uppercase tracking-wider text-slate-400"><Users size={14} />Freunde</h3>
              {stats.friends.length === 0 ? <p className="mt-2 text-sm text-slate-500">Noch keiner deiner Freunde hat gespielt.</p> : (
                <ul className="mt-2 space-y-1 text-sm">
                  {stats.friends.map((f) => <li key={f.username} className="flex justify-between"><span>{f.username}</span><span className="text-slate-400">{fmtPlaytime(f.seconds)}</span></li>)}
                </ul>
              )}
            </>
          ) : <p className="mt-3 text-sm text-slate-500">Keine Daten.</p>}
        </aside>
      </div>

      <Lightbox images={game.screenshots} index={shot} onClose={() => setShot(null)} onIndex={setShot} />
      <ConfirmDialog open={confirm} title={`${game.name} deinstallieren?`}
        text="Das Spiel wird von diesem Rechner entfernt. Installierte DLCs werden dabei ebenfalls entfernt. Cloud-Spielstände bleiben erhalten."
        confirmLabel="Deinstallieren" onClose={() => setConfirm(false)} onConfirm={() => run(() => api.uninstallGame(id))} />
      <ConfirmDialog open={killAsk} title={`${game.name} beenden?`}
        text="Das Spiel wird zwangsweise beendet. Nicht gespeicherter Fortschritt geht verloren; der Spielstand wird danach wie üblich in die Cloud gesichert."
        confirmLabel="Spiel beenden" onClose={() => setKillAsk(false)} onConfirm={() => run(() => api.killGame(id))} />
      <div className="h-8" />
    </div>
  );
}
