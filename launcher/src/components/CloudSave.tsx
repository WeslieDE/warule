import { useCallback, useEffect, useState } from "react";
import { Cloud, CloudAlert, CloudOff, CloudUpload, CloudDownload } from "lucide-react";
import { api } from "../lib/api";
import { useApp } from "../lib/store";
import type { SaveStatus } from "../lib/types";
import { fmtBytes } from "../lib/format";

const INFO: Record<string, { text: string; hint: string; cls: string; Icon: typeof Cloud }> = {
  synced: { text: "Cloud-Save synchronisiert", hint: "Lokaler Spielstand und Cloud sind identisch.", cls: "text-emerald-300", Icon: Cloud },
  local_newer: { text: "Lokal neuer", hint: "Der lokale Spielstand wird nach dem Beenden hochgeladen.", cls: "text-amber-300", Icon: CloudUpload },
  local_only: { text: "Noch nicht in der Cloud", hint: "Der Spielstand wird nach dem Beenden des Spiels hochgeladen.", cls: "text-amber-300", Icon: CloudUpload },
  cloud_newer: { text: "Cloud neuer", hint: "Der Cloud-Spielstand wird beim Start geladen.", cls: "text-sky-300", Icon: CloudDownload },
  conflict: { text: "Abweichender Stand", hint: "Lokal und Cloud unterscheiden sich; beim Start gewinnt der neuere Stand.", cls: "text-amber-300", Icon: CloudAlert },
  syncing: { text: "Synchronisiert…", hint: "Spielstand wird gerade übertragen.", cls: "text-sky-300", Icon: CloudUpload },
  empty: { text: "Kein Spielstand", hint: "Es gibt noch keinen Spielstand (lokal oder in der Cloud).", cls: "text-slate-400", Icon: Cloud },
  offline: { text: "Cloud nicht erreichbar", hint: "Server nicht erreichbar – Status unbekannt.", cls: "text-red-300", Icon: CloudOff },
};

/** Zeigt, ob der Spielstand eines Spiels in der Cloud liegt/synchron ist. */
export default function CloudSave({ id }: { id: string }) {
  const { running } = useApp();
  const [st, setSt] = useState<SaveStatus | null>(null);
  const load = useCallback(() => { api.saveStatus(id).then(setSt).catch(() => setSt(null)); }, [id]);
  const isRunning = running.includes(id);
  useEffect(() => {
    load();
    const t = setInterval(load, isRunning ? 15000 : 60000);
    const h = () => load();
    window.addEventListener("warule-games-changed", h);
    return () => { clearInterval(t); window.removeEventListener("warule-games-changed", h); };
  }, [load, isRunning]);
  // nach Start/Ende eines Spiels neu laden
  useEffect(() => { load(); }, [isRunning, load]);

  if (!st || st.state === "unsupported") return null;
  const i = INFO[st.state] ?? INFO.empty;
  const when = st.updated_at ? ` · ${new Date(st.updated_at * 1000).toLocaleString("de-DE")}` : "";
  const size = st.size ? ` · ${fmtBytes(st.size)}` : "";
  return (
    <div className={`flex items-center gap-2 text-sm ${i.cls}`} title={i.hint} role="status">
      <i.Icon size={16} aria-hidden /><span className="font-semibold">{i.text}</span><span className="text-slate-400">{when}{size}</span>
    </div>
  );
}
