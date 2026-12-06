import { useCallback, useEffect, useState } from "react";
import { Cloud, CloudAlert, CloudOff, CloudUpload, CloudDownload } from "lucide-react";
import { api } from "../lib/api";
import { useApp } from "../lib/store";
import type { SaveStatus } from "../lib/types";
import { useT, locale } from "../lib/i18n";
import { fmtBytes } from "../lib/format";

const INFO: Record<string, { cls: string; Icon: typeof Cloud }> = {
  synced: { cls: "text-emerald-300", Icon: Cloud },
  local_newer: { cls: "text-amber-300", Icon: CloudUpload },
  local_only: { cls: "text-amber-300", Icon: CloudUpload },
  cloud_newer: { cls: "text-sky-300", Icon: CloudDownload },
  conflict: { cls: "text-amber-300", Icon: CloudAlert },
  syncing: { cls: "text-sky-300", Icon: CloudUpload },
  empty: { cls: "text-slate-400", Icon: Cloud },
  offline: { cls: "text-red-300", Icon: CloudOff },
};

/** Zeigt, ob der Spielstand eines Spiels in der Cloud liegt/synchron ist. */
export default function CloudSave({ id }: { id: string }) {
  const t = useT();
  const { running } = useApp();
  const [st, setSt] = useState<SaveStatus | null>(null);
  const load = useCallback(() => { api.saveStatus(id).then(setSt).catch(() => setSt(null)); }, [id]);
  const isRunning = running.includes(id);
  useEffect(() => {
    load();
    const iv = setInterval(load, isRunning ? 15000 : 60000);
    const h = () => load();
    window.addEventListener("warule-games-changed", h);
    return () => { clearInterval(iv); window.removeEventListener("warule-games-changed", h); };
  }, [load, isRunning]);
  // nach Start/Ende eines Spiels neu laden
  useEffect(() => { load(); }, [isRunning, load]);

  if (!st || st.state === "unsupported") return null;
  const key = INFO[st.state] ? st.state : "empty";
  const i = INFO[key];
  const when = st.updated_at ? ` · ${new Date(st.updated_at * 1000).toLocaleString(locale())}` : "";
  const size = st.size ? ` · ${fmtBytes(st.size)}` : "";
  return (
    <div className={`flex items-center gap-2 text-sm ${i.cls}`} title={t(`cloud.${key}.hint`)} role="status">
      <i.Icon size={16} aria-hidden /><span className="font-semibold">{t(`cloud.${key}`)}</span><span className="text-slate-400">{when}{size}</span>
    </div>
  );
}
