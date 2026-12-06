import { useEffect, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { ChevronLeft, ChevronRight, ExternalLink, ImageOff, Trash2, X, CloudOff } from "lucide-react";
import { api, errMsg } from "../lib/api";
import { useT } from "../lib/i18n";
import { fmtAgo } from "../lib/format";
import { useApp } from "../lib/store";
import type { Shot } from "../lib/types";
import { ConfirmDialog, Modal } from "./ui";
import { reportError } from "./Toaster";

/** Einheitliches Anzeige-Modell für eigene (lokale) und geteilte Screenshots. */
export interface ShotItem {
  key: string; game_id: string; taken_at: number; username: string; mine: boolean;
  local?: Shot; serverId?: number;
}

/** Löst die Bild-URL auf: lokal direkt, Server-Screenshots werden erst in den Cache geladen. */
export function useShotUrl(item: ShotItem | null, lazy = false): { url: string | null; ref: React.RefObject<HTMLDivElement>; failed: boolean } {
  const ref = useRef<HTMLDivElement>(null);
  const [url, setUrl] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  const [seen, setSeen] = useState(!lazy);
  useEffect(() => {
    if (seen || !ref.current) return;
    const io = new IntersectionObserver((e) => { if (e.some((x) => x.isIntersecting)) { setSeen(true); io.disconnect(); } }, { rootMargin: "300px" });
    io.observe(ref.current);
    return () => io.disconnect();
  }, [seen]);
  useEffect(() => {
    setUrl(null); setFailed(false);
    if (!item || !seen) return;
    if (item.local) { setUrl(convertFileSrc(item.local.preview)); return; }
    if (item.serverId === undefined) return;
    let dead = false;
    api.screenshotImage(item.serverId).then((p) => { if (!dead) setUrl(convertFileSrc(p)); }).catch(() => { if (!dead) setFailed(true); });
    return () => { dead = true; };
  }, [item?.key, seen]); // eslint-disable-line react-hooks/exhaustive-deps
  return { url, ref, failed };
}

export function ShotThumb({ item, onOpen, showGame, gameName }: { item: ShotItem; onOpen: () => void; showGame?: boolean; gameName?: string }) {
  const t = useT();
  const { url, ref, failed } = useShotUrl(item, true);
  const status = item.local ? (item.local.private ? t("shots.private") : item.local.server_id === null ? t("shots.pending") : null) : null;
  return (
    <div ref={ref} className="group relative overflow-hidden rounded-card border border-white/5 bg-black/30 hover:border-accent/60">
      <button onClick={onOpen} aria-label={t("shots.open")} className="block aspect-video w-full">
        {url ? <img src={url} alt="" loading="lazy" className="h-full w-full object-cover transition group-hover:scale-105" />
          : <span className="grid h-full w-full place-items-center text-slate-600">{failed ? <ImageOff size={20} /> : <span className="h-5 w-5 animate-pulse rounded-full bg-white/10" />}</span>}
      </button>
      <div className="pointer-events-none absolute inset-x-0 bottom-0 flex items-end justify-between gap-2 bg-gradient-to-t from-black/80 to-transparent p-2 text-xs text-slate-200">
        <span className="min-w-0 truncate">{showGame && gameName ? `${gameName} · ` : ""}{item.mine ? "" : `${item.username} · `}{fmtAgo(item.taken_at)}</span>
        {status && <span className="flex shrink-0 items-center gap-1 text-slate-400"><CloudOff size={12} />{status}</span>}
      </div>
    </div>
  );
}

export function ShotViewer({ items, index, onIndex, onClose, onDeleted }: { items: ShotItem[]; index: number | null; onIndex: (i: number) => void; onClose: () => void; onDeleted?: () => void }) {
  const t = useT();
  const { gameName } = useApp();
  const item = index !== null ? items[index] ?? null : null;
  const { url, failed } = useShotUrl(item);
  const [ask, setAsk] = useState(false);
  useEffect(() => {
    if (index === null) return;
    const h = (e: KeyboardEvent) => {
      if (e.key === "ArrowRight") onIndex((index + 1) % items.length);
      if (e.key === "ArrowLeft") onIndex((index - 1 + items.length) % items.length);
    };
    window.addEventListener("keydown", h);
    return () => window.removeEventListener("keydown", h);
  }, [index, items.length, onIndex]);

  const del = async () => {
    if (!item?.local) return;
    try { await api.deleteScreenshot(item.local.id, false); onClose(); onDeleted?.(); } catch (e) { reportError(errMsg(e)); }
  };
  return (
    <>
      <Modal open={item !== null} onClose={onClose} label={t("ui.screenshotView")}>
        {item && (
          <div className="relative">
            {url ? <img src={url} alt={t("ui.screenshotN", { n: (index ?? 0) + 1 })} className="max-h-[80vh] max-w-[90vw] rounded-card shadow-card" />
              : <div className="grid h-[50vh] w-[70vw] place-items-center rounded-card bg-black/40 text-sm text-slate-400">{failed ? t("shots.loadFailed") : "…"}</div>}
            <button aria-label={t("common.close")} onClick={onClose} className="absolute -right-3 -top-3 rounded-full bg-raised p-2 hover:bg-accent"><X size={16} /></button>
            {items.length > 1 && (
              <>
                <button aria-label="‹" onClick={() => onIndex((index! - 1 + items.length) % items.length)} className="absolute left-2 top-1/2 -translate-y-1/2 rounded-full bg-black/60 p-2 hover:bg-accent"><ChevronLeft size={18} /></button>
                <button aria-label="›" onClick={() => onIndex((index! + 1) % items.length)} className="absolute right-2 top-1/2 -translate-y-1/2 rounded-full bg-black/60 p-2 hover:bg-accent"><ChevronRight size={18} /></button>
              </>
            )}
            <div className="mt-3 flex items-center justify-between gap-3 text-sm text-slate-300">
              <span className="min-w-0 truncate">{gameName(item.game_id)}{item.mine ? "" : ` · ${t("shots.by", { name: item.username })}`} · {fmtAgo(item.taken_at)}</span>
              {item.local && (
                <span className="flex shrink-0 gap-2">
                  <button className="btn-ghost" onClick={() => api.openScreenshot(item.local!.id).catch((e) => reportError(errMsg(e)))}><ExternalLink size={15} />{t("shots.openOriginal")}</button>
                  <button className="btn-danger" onClick={() => setAsk(true)}><Trash2 size={15} />{t("shots.delete")}</button>
                </span>
              )}
            </div>
          </div>
        )}
      </Modal>
      <ConfirmDialog open={ask} title={t("shots.deleteTitle")} text={t("shots.deleteText")} confirmLabel={t("shots.delete")} onClose={() => setAsk(false)} onConfirm={del} />
    </>
  );
}
