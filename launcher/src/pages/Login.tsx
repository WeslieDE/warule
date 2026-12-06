import defaultBg from "../assets/bg-default.jpg";
import { useState } from "react";
import { LogIn, Globe } from "lucide-react";
import { api, errMsg } from "../lib/api";
import { useApp } from "../lib/store";
import { ErrorBox, Spinner } from "../components/ui";

export default function Login() {
  const { app, setApp, reloadApp } = useApp();
  const [url, setUrl] = useState(app?.server_url ?? "");
  const [editUrl, setEditUrl] = useState(!app?.server_url);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  async function saveUrl(e: React.FormEvent) {
    e.preventDefault();
    setErr(null); setBusy(true);
    try { await api.setServerUrl(url.trim()); await reloadApp(); setEditUrl(false); }
    catch (x) { setErr(errMsg(x)); } finally { setBusy(false); }
  }
  async function login() {
    setErr(null); setBusy(true);
    try { setApp(await api.login()); } catch (x) { setErr(errMsg(x)); } finally { setBusy(false); }
  }

  return (
    <div className="relative grid h-full grid-cols-[1.2fr_1fr] overflow-hidden">
      <img onError={(e) => (e.currentTarget.style.visibility = "hidden")} src={defaultBg} alt="" className="absolute inset-0 h-full w-full object-cover" />
      <div className="absolute inset-0 bg-gradient-to-r from-base/80 via-base/40 to-base/70" />
      <div className="absolute inset-0 bg-[radial-gradient(ellipse_at_20%_80%,rgba(47,107,255,.22),transparent_55%)]" />
      <section className="relative flex flex-col justify-end p-14">
        <p className="text-sm font-semibold uppercase tracking-[0.3em] text-accent-hover">Warule</p>
        <h1 className="mt-3 max-w-md text-5xl font-black leading-[1.05] text-white">Game Launcher</h1>
        <p className="mt-4 max-w-sm text-slate-400">Spiele installieren, mit Freunden spielen und alles an einem Ort verwalten.</p>
      </section>
      <section className="relative flex items-center p-10">
        <div className="card w-full max-w-sm p-7">
          <h2 className="text-xl font-bold text-white">{editUrl ? "Server einrichten" : "Willkommen zurück"}</h2>
          <div className="mt-5 space-y-4">
            {editUrl ? (
              <form onSubmit={saveUrl} className="space-y-4">
                <label className="block text-sm text-slate-400" htmlFor="srv">Server-URL</label>
                <div className="relative">
                  <Globe size={16} className="absolute left-3.5 top-3.5 text-slate-500" aria-hidden />
                  <input id="srv" className="input pl-10" placeholder="https://warule.example.com" value={url} onChange={(e) => setUrl(e.target.value)} autoFocus />
                </div>
                <ErrorBox msg={err} />
                <button className="btn-primary w-full" disabled={busy || !url.trim()}>{busy && <Spinner className="h-4 w-4" />}Speichern</button>
              </form>
            ) : (
              <>
                <p className="break-all text-sm text-slate-400">Server: <span className="text-slate-200">{app?.server_url}</span></p>
                <button className="btn-primary w-full" onClick={login} disabled={busy}>
                  {busy ? <Spinner className="h-4 w-4" /> : <LogIn size={16} />}Mit Warule anmelden
                </button>
                {busy && <p className="text-xs text-slate-400" role="status">Der Browser öffnet sich. Bitte dort anmelden und hierher zurückkehren.</p>}
                <ErrorBox msg={err} />
                <button className="text-xs text-slate-500 underline hover:text-slate-300" onClick={() => setEditUrl(true)} disabled={busy}>Server-URL ändern</button>
              </>
            )}
          </div>
        </div>
      </section>
    </div>
  );
}
