import { useEffect, useState } from "react";
import { Check, Copy, Network } from "lucide-react";
import { api } from "../lib/api";
import { useApp } from "../lib/store";
import { useT } from "../lib/i18n";
import type { FriendAddr, NetStatus } from "../lib/types";

/** Zeigt, unter welcher Adresse (inkl. Port) man sich mit einem Freund verbinden kann. */
export default function Connect({ userId }: { userId: number }) {
  const t = useT();
  const { games } = useApp();
  const [net, setNet] = useState<NetStatus | null>(null);
  const [addr, setAddr] = useState<FriendAddr | null>(null);
  const [copied, setCopied] = useState<string | null>(null);
  useEffect(() => { api.netStatus().then(setNet).catch(() => {}); }, []);
  useEffect(() => { setAddr(null); api.friendAddresses().then((l) => setAddr(l.find((a) => a.user_id === userId) ?? null)).catch(() => {}); }, [userId]);

  const netGames = games.filter((g) => g.kind === "game" && (g.net_ports?.length ?? 0) > 0);
  if (!net || netGames.length === 0) return null;
  // Mit Namespace sieht das Spiel die VPN-Adresse direkt, sonst leitet der Launcher eine lokale Adresse zum Freund weiter.
  const host = addr ? (net.mode === "netns" ? addr.vpn_ip : addr.local_ip ?? addr.vpn_ip) : null;
  const copy = (s: string) => { navigator.clipboard?.writeText(s).catch(() => {}); setCopied(s); setTimeout(() => setCopied(null), 1500); };

  return (
    <section className="border-b border-white/5 p-4" aria-label={t("connect.title")}>
      <h3 className="flex items-center gap-2 text-xs font-bold uppercase tracking-wider text-slate-400"><Network size={14} />{t("connect.title")}</h3>
      {!host ? <p className="mt-2 text-sm text-slate-500">{t("connect.noAddress")}</p> : (
        <>
          <ul className="mt-2 space-y-1.5">
            {netGames.map((g) => (
              <li key={g.id} className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
                <span className="w-40 shrink-0 truncate font-semibold text-white">{g.name}</span>
                {[...new Set(g.net_ports!.map((p) => p.port))].map((port) => {
                  const protos = g.net_ports!.filter((p) => p.port === port).map((p) => p.proto.toUpperCase()).join("/");
                  const a = `${host}:${port}`;
                  return (
                    <button key={port} onClick={() => copy(a)} title={t("connect.copy")} className="inline-flex items-center gap-1.5 rounded-ctl bg-white/5 px-2 py-1 font-mono text-xs text-slate-200 hover:bg-white/10">
                      {a} <span className="text-slate-500">{protos}</span>{copied === a ? <Check size={12} className="text-accent-hover" /> : <Copy size={12} className="text-slate-500" />}
                    </button>
                  );
                })}
              </li>
            ))}
          </ul>
          <p className="mt-2 text-xs text-slate-500">{net.mode === "netns" ? t("connect.hintNetns") : t("connect.hintForward")}</p>
          {net.mode === "forward" && net.reason && <p className="mt-1 text-xs text-amber-300/80">{t("connect.reason", { reason: net.reason })}</p>}
        </>
      )}
    </section>
  );
}
