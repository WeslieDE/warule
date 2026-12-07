import { useEffect, useMemo, useState } from "react";
import { Search } from "lucide-react";
import { useApp } from "../lib/store";
import GameCard from "../components/GameCard";
import { useT } from "../lib/i18n";
import { Empty, PageShell } from "../components/ui";

export default function Store() {
  const t = useT();
  const { games, installed, go, setBg, refreshAll } = useApp();
  const [q, setQ] = useState("");
  useEffect(() => setBg(null), [setBg]);
  useEffect(() => { refreshAll(); }, [refreshAll]); // bei jedem Aufruf still im Hintergrund aktualisieren
  const list = useMemo(
    () => games.filter((g) => g.kind === "game" && !g.removed && g.name.toLowerCase().includes(q.trim().toLowerCase())),
    [games, q],
  );
  return (
    <PageShell title={t("store.title")} actions={
      <div className="relative w-72">
        <Search size={16} className="absolute left-3.5 top-3.5 text-slate-500" aria-hidden />
        <input className="input pl-10" placeholder={t("store.search")} aria-label={t("store.search")} value={q} onChange={(e) => setQ(e.target.value)} />
      </div>
    }>
      {list.length === 0 ? <Empty text={games.length ? t("store.noResults") : t("store.noGames")} /> : (
        <div className="grid grid-cols-[repeat(auto-fill,minmax(17rem,1fr))] gap-5">
          {list.map((g) => (
            <GameCard key={g.id} game={g} installed={installed.some((i) => i.id === g.id)} onOpen={() => go("store", g.id)} />
          ))}
        </div>
      )}
    </PageShell>
  );
}
