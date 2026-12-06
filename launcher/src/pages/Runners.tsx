import { useCallback, useEffect, useState } from "react";
import { Download, Trash2, Star } from "lucide-react";
import { api, errMsg } from "../lib/api";
import { ACTIVE_STATES, useApp } from "../lib/store";
import type { RunnersInfo } from "../lib/types";
import { useT } from "../lib/i18n";
import { fmtBytes } from "../lib/format";
import { Empty, ErrorBox, PageShell, ProgressBar } from "../components/ui";

export default function Runners() {
  const t = useT();
  const { downloads, setBg } = useApp();
  const [info, setInfo] = useState<RunnersInfo | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const load = useCallback(() => api.listRunners().then(setInfo).catch((e) => setErr(errMsg(e))), []);
  useEffect(() => setBg(null), [setBg]);
  useEffect(() => { load(); }, [load]);
  // nach abgeschlossenem Runner-Download neu laden
  const doneKey = downloads.filter((d) => d.id.startsWith("runner:") && d.state === "done").map((d) => d.id).join(",");
  useEffect(() => { if (doneKey) load(); }, [doneKey, load]);

  const act = async (fn: () => Promise<unknown>) => {
    setErr(null);
    try { await fn(); await load(); } catch (e) { setErr(errMsg(e)); }
  };
  const dl = (name: string) => downloads.find((d) => d.id === `runner:${name}` && ACTIVE_STATES.includes(d.state));

  return (
    <PageShell title={t("runners.title")}>
      <ErrorBox msg={err} />
      {!info ? null : (
        <div className="grid gap-8 xl:grid-cols-2">
          <section>
            <h2 className="mb-3 text-lg font-bold text-white">{t("runners.installed")}</h2>
            {info.installed.length === 0 ? <Empty text={t("runners.none")} /> : (
              <ul className="space-y-2">
                {info.installed.map((n) => (
                  <li key={n} className="card flex items-center justify-between gap-3 p-4">
                    <span className="min-w-0 truncate font-semibold text-white">{n}{info.default === n && <span className="ml-2 rounded-full bg-accent px-2 py-0.5 text-[11px]">{t("common.default")}</span>}</span>
                    <span className="flex shrink-0 gap-1">
                      {info.default !== n && <button className="btn-ghost px-3 py-1.5" onClick={() => act(() => api.setDefaultRunner(n))}><Star size={14} />{t("common.default")}</button>}
                      <button className="btn-danger px-2.5 py-1.5" aria-label={t("runners.remove", { name: n })} onClick={() => act(() => api.removeRunner(n))}><Trash2 size={14} /></button>
                    </span>
                  </li>
                ))}
              </ul>
            )}
          </section>
          <section>
            <h2 className="mb-3 text-lg font-bold text-white">{t("runners.available")}</h2>
            <ul className="space-y-2">
              {info.available.filter((r) => !info.installed.includes(r.name)).map((r) => {
                const d = dl(r.name);
                return (
                  <li key={r.name} className="card p-4">
                    <div className="flex items-center justify-between gap-3">
                      <div className="min-w-0"><p className="truncate font-semibold text-white">{r.name}</p><p className="text-xs text-slate-400">{r.kind} · {fmtBytes(r.size)}</p></div>
                      <button className="btn-primary shrink-0 px-3 py-1.5" disabled={!!d} onClick={() => act(() => api.installRunner(r.name, r.url))}><Download size={14} />{d ? t("common.loading") : t("common.install")}</button>
                    </div>
                    {d && <div className="mt-3"><ProgressBar value={d.total ? d.received / d.total : 0} /></div>}
                  </li>
                );
              })}
            </ul>
          </section>
        </div>
      )}
    </PageShell>
  );
}
