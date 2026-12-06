import { useEffect } from "react";
import { Pause, Play, X, Info } from "lucide-react";
import { api } from "../lib/api";
import { ACTIVE_STATES, useApp } from "../lib/store";
import { fmtBytes, fmtSpeed } from "../lib/format";
import { Empty, PageShell, ProgressBar } from "../components/ui";
import type { DownloadState } from "../lib/types";

const LABEL: Record<DownloadState, string> = {
  queued: "In Warteschlange", downloading: "Lädt herunter", paused: "Pausiert", extracting: "Entpackt",
  installing: "Installiert", done: "Fertig", error: "Fehler", cancelled: "Abgebrochen",
};

export default function Downloads() {
  const { downloads, running, setBg } = useApp();
  useEffect(() => setBg(null), [setBg]);
  const ig = () => {};
  return (
    <PageShell title="Downloads">
      {running.length > 0 && (
        <div role="status" className="mb-5 flex items-center gap-2 rounded-ctl border border-accent/30 bg-accent/10 px-4 py-3 text-sm text-slate-200">
          <Info size={16} className="text-accent-hover" />Downloads pausieren, solange ein Spiel läuft.
        </div>
      )}
      {downloads.length === 0 ? <Empty text="Keine Downloads." /> : (
        <ul className="space-y-3">
          {downloads.map((d) => {
            const act = ACTIVE_STATES.includes(d.state);
            const pct = d.total ? d.received / d.total : 0;
            const left = Math.max(0, d.total - d.received);
            return (
              <li key={d.id} className="card p-4">
                <div className="flex items-center justify-between gap-4">
                  <div className="min-w-0">
                    <p className="truncate font-semibold text-white">{d.name}</p>
                    <p className={`text-xs ${d.state === "error" ? "text-red-300" : "text-slate-400"}`}>
                      {LABEL[d.state]}{d.error ? `: ${d.error}` : ""}
                      {d.state === "downloading" && ` · ${fmtSpeed(d.speed)} · noch ${fmtBytes(left)}`}
                      {d.state !== "downloading" && act && d.total > 0 && ` · noch ${fmtBytes(left)}`}
                    </p>
                  </div>
                  {act && (
                    <div className="flex shrink-0 gap-1">
                      {d.state === "paused"
                        ? <button className="btn-ghost px-2.5 py-2" aria-label={`${d.name} fortsetzen`} onClick={() => api.resumeDownload(d.id).catch(ig)}><Play size={16} /></button>
                        : (d.state === "downloading" || d.state === "queued") && <button className="btn-ghost px-2.5 py-2" aria-label={`${d.name} pausieren`} onClick={() => api.pauseDownload(d.id).catch(ig)}><Pause size={16} /></button>}
                      <button className="btn-danger px-2.5 py-2" aria-label={`${d.name} abbrechen`} onClick={() => api.cancelDownload(d.id).catch(ig)}><X size={16} /></button>
                    </div>
                  )}
                </div>
                {(act || d.state === "done") && <div className="mt-3"><ProgressBar value={d.state === "done" ? 1 : pct} paused={d.state === "paused"} /></div>}
              </li>
            );
          })}
        </ul>
      )}
    </PageShell>
  );
}
