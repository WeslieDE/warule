import { useEffect, useMemo, useState } from "react";
import { ChevronDown, ChevronUp, Heart } from "lucide-react";
import { api } from "../lib/api";
import { useApp } from "../lib/store";
import { useT } from "../lib/i18n";
import { fmtAgo, fmtBytes, fmtPlaytime } from "../lib/format";
import { Empty } from "../components/ui";
import GameCard from "../components/GameCard";

type SortKey = "name" | "last" | "playtime" | "size";

export default function Library() {
  const t = useT();
  const { installed, games, running, wishlist, go, setBg, refreshAll } = useApp();
  const [sizes, setSizes] = useState<Record<string, number>>({});
  const [sort, setSort] = useState<{ key: SortKey; asc: boolean }>({ key: "last", asc: false });
  useEffect(() => setBg(null), [setBg]);
  useEffect(() => { refreshAll(); }, [refreshAll]); // bei jedem Aufruf still im Hintergrund aktualisieren
  useEffect(() => { api.installedSizes().then(setSizes).catch(() => {}); }, [installed.length]);

  const rows = useMemo(() => {
    const list = installed.filter((i) => games.find((g) => g.id === i.id)?.kind !== "dlc").map((i) => {
      const g = games.find((x) => x.id === i.id);
      return { i, name: g?.name ?? i.id, cover: g?.background_url ?? null, size: sizes[i.id] ?? 0 };
    });
    const val = (r: (typeof list)[number]): number | string => ({ name: r.name.toLowerCase(), last: r.i.last_played ?? 0, playtime: r.i.playtime_seconds, size: r.size })[sort.key];
    return list.sort((a, b) => {
      const [x, y] = [val(a), val(b)];
      const c = typeof x === "string" ? x.localeCompare(y as string) : (x as number) - (y as number);
      return (sort.asc ? c : -c) || a.name.localeCompare(b.name);
    });
  }, [installed, games, sizes, sort]);

  const wished = games.filter((g) => !g.removed && wishlist.includes(g.id));
  const Th = ({ k, label, right }: { k: SortKey; label: string; right?: boolean }) => (
    <th scope="col" aria-sort={sort.key === k ? (sort.asc ? "ascending" : "descending") : "none"} className={`px-4 py-3 font-semibold ${right ? "text-right" : "text-left"}`}>
      <button className={`inline-flex items-center gap-1 uppercase tracking-wider hover:text-white ${sort.key === k ? "text-white" : ""}`}
        onClick={() => setSort((s) => (s.key === k ? { key: k, asc: !s.asc } : { key: k, asc: k === "name" }))}>
        {label}{sort.key === k && (sort.asc ? <ChevronUp size={13} /> : <ChevronDown size={13} />)}
      </button>
    </th>
  );

  return (
    <div className="h-full overflow-y-auto scrollbar-thin scrollbar-thumb-white/10 scrollbar-track-transparent p-8">
      <h1 className="mb-6 text-2xl font-bold tracking-tight text-white">{t("library.title")}</h1>
      {rows.length === 0 ? <Empty text={t("library.empty")} /> : (
        <div className="card overflow-hidden">
          <table className="w-full text-sm" aria-label={t("library.installedGames")}>
            <thead className="border-b border-white/5 text-xs text-slate-400">
              <tr>
                <th scope="col" className="w-24 px-4 py-3"><span className="sr-only">{t("library.cover")}</span></th>
                <Th k="name" label={t("library.name")} />
                <Th k="last" label={t("library.lastPlayed")} />
                <Th k="playtime" label={t("library.playtime")} right />
                <Th k="size" label={t("library.size")} right />
              </tr>
            </thead>
            <tbody className="divide-y divide-white/5">
              {rows.map(({ i, name, cover, size }) => (
                <tr key={i.id} onClick={() => go("library", i.id)} className="cursor-pointer transition hover:bg-white/5">
                  <td className="px-4 py-2">
                    <span className="block h-10 w-16 overflow-hidden rounded-lg bg-raised">
                      {cover && <img onError={(e) => (e.currentTarget.style.visibility = "hidden")} src={cover} alt="" loading="lazy" className="h-full w-full object-cover" />}
                    </span>
                  </td>
                  <td className="px-4 py-2">
                    <button className="text-left font-semibold text-white hover:text-accent-hover" onClick={(e) => { e.stopPropagation(); go("library", i.id); }}>{name}</button>
                    {running.includes(i.id) && <span className="ml-2 rounded-full bg-accent/20 px-2 py-0.5 text-[11px] font-semibold text-accent-hover">{t("library.running")}</span>}
                  </td>
                  <td className="px-4 py-2 text-slate-300">{i.last_played ? fmtAgo(i.last_played) : <span className="text-slate-500">{t("library.never")}</span>}</td>
                  <td className="px-4 py-2 text-right tabular-nums text-slate-300">{fmtPlaytime(i.playtime_seconds)}</td>
                  <td className="px-4 py-2 text-right tabular-nums text-slate-300">{size ? fmtBytes(size) : "–"}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}

      <h2 className="mb-4 mt-12 flex items-center gap-2 text-lg font-bold text-white"><Heart size={18} />{t("library.wishlist")}</h2>
      {wished.length === 0 ? <Empty text={t("library.wishlistEmpty")} /> : (
        <div className="grid grid-cols-[repeat(auto-fill,minmax(14rem,1fr))] gap-4">
          {wished.map((g) => <GameCard key={g.id} game={g} onOpen={() => go("library", g.id)} />)}
        </div>
      )}
    </div>
  );
}
