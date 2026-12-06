import { Check } from "lucide-react";
import { useT } from "../lib/i18n";
import type { GameMeta } from "../lib/types";

export default function GameCard({ game, installed, onOpen }: { game: GameMeta; installed?: boolean; onOpen: () => void }) {
  const t = useT();
  return (
    <button onClick={onOpen} aria-label={game.name}
      className="group relative aspect-[16/10] overflow-hidden rounded-card border border-white/5 bg-surface text-left shadow-card transition hover:border-accent/60 hover:shadow-glow">
      {game.background_url && (
        <img onError={(e) => (e.currentTarget.style.visibility = "hidden")} src={game.background_url} alt="" loading="lazy" className="absolute inset-0 h-full w-full object-cover transition duration-500 group-hover:scale-105" />
      )}
      <div className="absolute inset-0 bg-gradient-to-t from-base via-base/50 to-transparent" />
      {installed && (
        <span className="absolute right-3 top-3 flex items-center gap-1 rounded-full bg-accent px-2 py-0.5 text-[11px] font-semibold text-white"><Check size={12} />{t("common.installed")}</span>
      )}
      <span className="absolute bottom-3 left-4 right-4 truncate text-lg font-bold text-white [text-shadow:0_2px_8px_rgba(0,0,0,.8)]">{game.name}</span>
    </button>
  );
}
