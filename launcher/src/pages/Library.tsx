import { useEffect, useState } from "react";
import { Play, Heart, Skull } from "lucide-react";
import { api, errMsg } from "../lib/api";
import { useApp } from "../lib/store";
import { fmtDate, fmtPlaytime } from "../lib/format";
import { Empty, ErrorBox } from "../components/ui";
import CloudSave from "../components/CloudSave";
import { ConfirmDialog } from "../components/ui";
import GameCard from "../components/GameCard";

export default function Library() {
  const { installed, games, running, wishlist, go, setBg, reloadGames, refreshAll, protonReady, needsProton } = useApp();
  const [sel, setSel] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [killAsk, setKillAsk] = useState(false);
  const list = installed.filter((i) => games.find((g) => g.id === i.id)?.kind !== "dlc");
  const cur = list.find((i) => i.id === sel) ?? list[0];
  const curGame = games.find((g) => g.id === cur?.id);
  useEffect(() => { setBg(curGame?.background_url ?? null); return () => setBg(null); }, [curGame?.background_url, setBg]);

  useEffect(() => { refreshAll(); }, [refreshAll]); // bei jedem Aufruf still im Hintergrund aktualisieren

  const blocked = needsProton(curGame) && !protonReady;
  const wished = games.filter((g) => wishlist.includes(g.id));
  const play = async () => {
    if (!cur) return;
    setErr(null);
    try { await api.launchGame(cur.id); await reloadGames(); } catch (e) { setErr(errMsg(e)); }
  };

  return (
    <div className="h-full overflow-y-auto scrollbar-thin scrollbar-thumb-white/10 scrollbar-track-transparent p-8">
      <h1 className="mb-6 text-2xl font-bold tracking-tight text-white">Bibliothek</h1>
      {list.length === 0 ? <Empty text="Noch keine Spiele installiert. Im Store findest du welche." /> : (
        <div className="grid min-h-[22rem] grid-cols-[16rem_1fr] gap-6">
          <ul className="space-y-1" aria-label="Installierte Spiele">
            {list.map((i) => {
              const g = games.find((x) => x.id === i.id);
              const on = i.id === cur?.id;
              return (
                <li key={i.id}>
                  <button onClick={() => setSel(i.id)} aria-current={on} className={`flex w-full items-center gap-3 rounded-ctl p-2 text-left text-sm transition ${on ? "bg-accent/20 text-white ring-1 ring-accent/50" : "text-slate-300 hover:bg-white/5"}`}>
                    <span className="h-9 w-14 shrink-0 overflow-hidden rounded-lg bg-raised">{g?.background_url && <img onError={(e) => (e.currentTarget.style.visibility = "hidden")} src={g.background_url} alt="" className="h-full w-full object-cover" />}</span>
                    <span className="truncate font-semibold">{g?.name ?? i.id}</span>
                  </button>
                </li>
              );
            })}
          </ul>
          {cur && (
            <section className="flex flex-col justify-end pt-24">
              <h2 className="text-4xl font-black tracking-tight text-white">{curGame?.name ?? cur.id}</h2>
              <dl className="mt-3 flex flex-wrap gap-x-8 gap-y-1 text-sm text-slate-300">
                <div><dt className="inline text-slate-500">Spielzeit </dt><dd className="inline font-semibold">{fmtPlaytime(cur.playtime_seconds)}</dd></div>
                <div><dt className="inline text-slate-500">Version </dt><dd className="inline font-semibold">{cur.version}</dd></div>
                <div><dt className="inline text-slate-500">Installiert am </dt><dd className="inline font-semibold">{fmtDate(cur.installed_at)}</dd></div>
              </dl>
              <div className="mt-5 flex gap-3">
                {running.includes(cur.id)
                  ? <button className="btn-danger px-10 py-3.5 text-lg" onClick={() => setKillAsk(true)}><Skull size={20} />Spiel beenden</button>
                  : <button className="btn-primary px-10 py-3.5 text-lg disabled:cursor-not-allowed disabled:opacity-40" onClick={play} disabled={blocked} title={blocked ? "Kein Proton-Runner installiert" : undefined}><Play size={20} />Spielen</button>}
                <button className="btn-ghost" onClick={() => go("library", cur.id)}>Spieleseite</button>
              </div>
              {blocked && <p className="mt-3 text-sm text-amber-300">Zum Starten ist ein Proton-Runner nötig. <button className="underline" onClick={() => go("runners")}>Im Runner-Manager installieren</button></p>}
              <div className="mt-4"><CloudSave id={cur.id} /></div>
              <div className="mt-3 max-w-md"><ErrorBox msg={err} /></div>
              <ConfirmDialog open={killAsk} title={`${curGame?.name ?? cur.id} beenden?`}
                text="Das Spiel wird zwangsweise beendet. Nicht gespeicherter Fortschritt geht verloren; der Spielstand wird danach wie üblich in die Cloud gesichert."
                confirmLabel="Spiel beenden" onClose={() => setKillAsk(false)}
                onConfirm={async () => { try { await api.killGame(cur.id); } catch (e) { setErr(errMsg(e)); } }} />
            </section>
          )}
        </div>
      )}

      <h2 className="mb-4 mt-12 flex items-center gap-2 text-lg font-bold text-white"><Heart size={18} />Wunschliste</h2>
      {wished.length === 0 ? <Empty text="Deine Wunschliste ist leer." /> : (
        <div className="grid grid-cols-[repeat(auto-fill,minmax(14rem,1fr))] gap-4">
          {wished.map((g) => <GameCard key={g.id} game={g} onOpen={() => go("library", g.id)} />)}
        </div>
      )}
    </div>
  );
}
