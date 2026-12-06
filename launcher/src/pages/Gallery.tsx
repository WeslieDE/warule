import { useCallback, useEffect, useMemo, useState } from "react";
import { api } from "../lib/api";
import { on } from "../lib/api";
import { useApp } from "../lib/store";
import { useT } from "../lib/i18n";
import { Empty, PageShell } from "../components/ui";
import { ShotThumb, ShotViewer, type ShotItem } from "../components/Shots";

type Tab = "mine" | "friends";

export default function Gallery() {
  const t = useT();
  const { games, gameName, galleryGame, setBg } = useApp();
  const [tab, setTab] = useState<Tab>("mine");
  const [game, setGame] = useState<string | null>(galleryGame);
  const [items, setItems] = useState<ShotItem[]>([]);
  const [idx, setIdx] = useState<number | null>(null);
  useEffect(() => setBg(null), [setBg]);

  const load = useCallback(async () => {
    try {
      if (tab === "mine") {
        const l = await api.listScreenshots(game);
        setItems(l.map((s) => ({ key: s.id, game_id: s.game_id, taken_at: s.taken_at, username: "", mine: true, local: s, serverId: s.server_id ?? undefined })));
      } else {
        const l = await api.sharedScreenshots(game);
        setItems(l.filter((s) => !s.mine).map((s) => ({ key: `s${s.id}`, game_id: s.game_id, taken_at: s.taken_at, username: s.username, mine: false, serverId: s.id })));
      }
    } catch { setItems([]); }
  }, [tab, game]);
  useEffect(() => { load(); }, [load]);
  useEffect(() => on("screenshots-changed", load), [load]);

  const mainGames = useMemo(() => games.filter((g) => g.kind === "game"), [games]);

  return (
    <PageShell title={t("shots.title")} actions={
      <select aria-label={t("shots.gameFilter")} className="input w-56" value={game ?? ""} onChange={(e) => setGame(e.target.value || null)}>
        <option value="">{t("shots.allGames")}</option>
        {mainGames.map((g) => <option key={g.id} value={g.id}>{g.name}</option>)}
      </select>
    }>
      <div className="mb-5 flex gap-2" role="tablist">
        {(["mine", "friends"] as Tab[]).map((k) => (
          <button key={k} role="tab" aria-selected={tab === k} className={tab === k ? "btn-primary" : "btn-ghost"} onClick={() => setTab(k)}>{t(`shots.${k}`)}</button>
        ))}
      </div>
      {items.length === 0 ? <Empty text={t(tab === "mine" ? "shots.emptyMine" : "shots.emptyFriends")} /> : (
        <div className="grid grid-cols-[repeat(auto-fill,minmax(15rem,1fr))] gap-3">
          {items.map((it, i) => <ShotThumb key={it.key} item={it} onOpen={() => setIdx(i)} showGame={!game} gameName={gameName(it.game_id)} />)}
        </div>
      )}
      <ShotViewer items={items} index={idx} onIndex={setIdx} onClose={() => setIdx(null)} onDeleted={load} />
    </PageShell>
  );
}
