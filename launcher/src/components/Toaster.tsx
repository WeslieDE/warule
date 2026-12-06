import { useEffect, useState } from "react";
import { t, useT } from "../lib/i18n";
import { AlertTriangle, Camera, X } from "lucide-react";

export const reportInfo = (msg: string) => window.dispatchEvent(new CustomEvent("warule-info", { detail: msg }));
export const reportError = (msg: string) => window.dispatchEvent(new CustomEvent("warule-error", { detail: msg }));

/** Zeigt unerwartete Fehler als Meldung an (statt dass die Oberfläche stehen bleibt oder abstürzt). */
export default function Toaster() {
  const tr = useT();
  const [items, setItems] = useState<{ id: number; msg: string; info?: boolean }[]>([]);
  useEffect(() => {
    let n = 0;
    const add = (msg: string, info = false) => {
      const id = ++n;
      setItems((l) => [...l.slice(-3), { id, msg, info }]);
      setTimeout(() => setItems((l) => l.filter((x) => x.id !== id)), 8000);
    };
    const h = (e: Event) => add(String((e as CustomEvent).detail));
    const onErr = (e: ErrorEvent) => { console.error(e.error ?? e.message); add(e.message || t("common.unexpected")); };
    const onRej = (e: PromiseRejectionEvent) => { e.preventDefault(); console.error(e.reason); add(String((e.reason as Error)?.message ?? e.reason)); };
    const hi = (e: Event) => add(String((e as CustomEvent).detail), true);
    window.addEventListener("warule-info", hi);
    window.addEventListener("warule-error", h);
    window.addEventListener("error", onErr);
    window.addEventListener("unhandledrejection", onRej);
    return () => { window.removeEventListener("warule-info", hi); window.removeEventListener("warule-error", h); window.removeEventListener("error", onErr); window.removeEventListener("unhandledrejection", onRej); };
  }, []);
  return (
    <div className="pointer-events-none fixed bottom-4 right-4 z-50 flex w-96 flex-col gap-2" role="status" aria-live="polite">
      {items.map((i) => (
        <div key={i.id} className={`pointer-events-auto flex items-start gap-3 rounded-card border ${i.info ? "border-accent/40" : "border-red-500/30"} bg-surface/95 p-3 text-sm text-slate-200 shadow-card`}>
          {i.info ? <Camera size={16} className="mt-0.5 shrink-0 text-accent-hover" aria-hidden /> : <AlertTriangle size={16} className="mt-0.5 shrink-0 text-red-400" aria-hidden />}
          <span className="min-w-0 flex-1 break-words">{i.msg}</span>
          <button aria-label={tr("common.close")} className="text-slate-400 hover:text-white" onClick={() => setItems((l) => l.filter((x) => x.id !== i.id))}><X size={14} /></button>
        </div>
      ))}
    </div>
  );
}
