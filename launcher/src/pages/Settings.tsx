import { useEffect, useState } from "react";
import { LogOut, Save } from "lucide-react";
import { api, errMsg } from "../lib/api";
import { useApp } from "../lib/store";
import { ErrorBox, PageShell } from "../components/ui";

export default function Settings() {
  const { app, reloadApp, setBg } = useApp();
  const [dir, setDir] = useState(app?.install_dir ?? "");
  const [msg, setMsg] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  useEffect(() => setBg(null), [setBg]);
  if (!app) return null;

  const act = async (fn: () => Promise<unknown>, ok?: string) => {
    setErr(null); setMsg(null);
    try { await fn(); await reloadApp(); if (ok) setMsg(ok); } catch (e) { setErr(errMsg(e)); }
  };
  const Row = ({ k, v }: { k: string; v: string }) => (
    <div className="flex justify-between gap-4 py-2 text-sm"><dt className="text-slate-400">{k}</dt><dd className="break-all text-right text-slate-200">{v}</dd></div>
  );

  return (
    <PageShell title="Einstellungen">
      <div className="max-w-2xl space-y-5">
        <ErrorBox msg={err} />
        {msg && <p role="status" className="text-sm text-accent-hover">{msg}</p>}
        <section className="card p-5">
          <label htmlFor="dir" className="text-sm font-semibold text-white">Installationsordner</label>
          <div className="mt-2 flex gap-2">
            <input id="dir" className="input" value={dir} onChange={(e) => setDir(e.target.value)} />
            <button className="btn-primary shrink-0" disabled={!dir.trim() || dir === app.install_dir} onClick={() => act(() => api.setInstallDir(dir.trim()), "Ordner gespeichert.")}><Save size={16} />Speichern</button>
          </div>
          <p className="mt-2 text-xs text-slate-500">Gilt für neue Installationen.</p>
        </section>
        <section className="card flex items-center justify-between p-5">
          <div><p className="text-sm font-semibold text-white" id="dc">Discord Rich Presence</p><p className="text-xs text-slate-500">Zeigt auf Discord, welches Spiel du spielst.</p></div>
          <button role="switch" aria-checked={app.discord_enabled} aria-labelledby="dc" onClick={() => act(() => api.setDiscordEnabled(!app.discord_enabled))}
            className={`relative h-6 w-11 rounded-full transition ${app.discord_enabled ? "bg-accent shadow-glow" : "bg-white/15"}`}>
            <span className={`absolute top-0.5 h-5 w-5 rounded-full bg-white transition-all ${app.discord_enabled ? "left-[1.375rem]" : "left-0.5"}`} />
          </button>
        </section>
        <section className="card p-5">
          <dl className="divide-y divide-white/5">
            <Row k="Version" v={app.version} />
            <Row k="Portable" v={app.portable ? "Ja" : "Nein"} />
            <Row k="Server" v={app.server_url ?? "-"} />
            <Row k="Angemeldet als" v={`${app.username ?? "-"}${app.is_admin ? " (Admin)" : ""}`} />
            <Row k="System" v={app.os === "linux" ? "Linux" : "Windows"} />
          </dl>
        </section>
        <button className="btn-danger" onClick={() => act(() => api.logout())}><LogOut size={16} />Abmelden</button>
      </div>
    </PageShell>
  );
}
