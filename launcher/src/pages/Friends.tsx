import { useEffect, useRef, useState } from "react";
import { UserPlus, Check, X, Trash2, Send, MessageSquare, Gamepad2 } from "lucide-react";
import { api, errMsg } from "../lib/api";
import { useApp } from "../lib/store";
import { useT } from "../lib/i18n";
import { Empty, ErrorBox } from "../components/ui";
import Connect from "../components/Connect";

export default function Friends() {
  const t = useT();
  const { friends, requests, chats, unread, addOwnChat, setActiveChat, gameName, setBg, invites, inviteReady, running, dismissInvite, acceptInvite, withReplace, inviteFrom } = useApp();
  const [name, setName] = useState("");
  const [sel, setSel] = useState<number | null>(null);
  const [text, setText] = useState("");
  const [err, setErr] = useState<string | null>(null);
  const [info, setInfo] = useState<string | null>(null);
  const endRef = useRef<HTMLDivElement>(null);
  const friend = friends.find((f) => f.user_id === sel) ?? null;
  const myGame = running[0] ?? null;
  const inviteBlock = !myGame ? null
    : !inviteReady ? t("invite.noLobby")
    : !friend?.online ? t("invite.offline") : null;
  const msgs = (sel !== null && chats[sel]) || [];

  useEffect(() => setBg(null), [setBg]);
  useEffect(() => { if (inviteFrom !== null) setSel(inviteFrom); }, [inviteFrom]);
  useEffect(() => { setActiveChat(sel); return () => setActiveChat(null); }, [sel, setActiveChat, msgs.length]);
  useEffect(() => { endRef.current?.scrollIntoView({ block: "end" }); }, [msgs.length, sel, invites.length]);

  const act = async (fn: () => Promise<unknown>, ok?: string) => {
    setErr(null); setInfo(null);
    try { await fn(); if (ok) setInfo(ok); } catch (e) { setErr(errMsg(e)); }
  };
  const add = (e: React.FormEvent) => {
    e.preventDefault();
    const n = name.trim();
    if (n) act(async () => { await api.friendAdd(n); setName(""); }, t("friends.requestSent"));
  };
  const send = (e: React.FormEvent) => {
    e.preventDefault();
    const body = text.trim();
    if (!body || sel === null) return;
    const to = sel;
    act(async () => { await api.sendChat(to, body); addOwnChat(to, body); setText(""); });
  };

  return (
    <div className="grid h-full grid-cols-[22rem_1fr] gap-6 p-8">
      <div className="flex min-h-0 flex-col gap-4 overflow-y-auto scrollbar-thin scrollbar-thumb-white/10">
        <h1 className="text-2xl font-bold tracking-tight text-white">{t("friends.title")}</h1>
        <form onSubmit={add} className="flex gap-2">
          <input className="input" placeholder={t("friends.addPlaceholder")} aria-label={t("friends.username")} value={name} onChange={(e) => setName(e.target.value)} />
          <button className="btn-primary px-3" aria-label={t("friends.add")} disabled={!name.trim()}><UserPlus size={18} /></button>
        </form>
        <ErrorBox msg={err} />
        {info && <p role="status" className="text-sm text-accent-hover">{info}</p>}

        {requests.length > 0 && (
          <section aria-label={t("friends.requests")}>
            <h2 className="mb-2 text-xs font-bold uppercase tracking-wider text-slate-400">{t("friends.pending")}</h2>
            <ul className="space-y-2">
              {requests.map((r) => (
                <li key={r.user_id} className="card flex items-center justify-between p-3">
                  <span className="truncate font-semibold">{r.username}</span>
                  <span className="flex gap-1">
                    <button className="btn-primary px-2.5 py-1.5" aria-label={t("friends.accept", { name: r.username })} onClick={() => act(() => api.friendAccept(r.user_id))}><Check size={16} /></button>
                    <button className="btn-ghost px-2.5 py-1.5" aria-label={t("friends.decline", { name: r.username })} onClick={() => act(() => api.friendRemove(r.user_id))}><X size={16} /></button>
                  </span>
                </li>
              ))}
            </ul>
          </section>
        )}

        {invites.length > 0 && (
          <section aria-label={t("invite.title")}>
            <h2 className="mb-2 text-xs font-bold uppercase tracking-wider text-slate-400">{t("invite.title")}</h2>
            <ul className="space-y-2">
              {invites.map((i) => (
                <li key={i.id} className="card flex items-center justify-between gap-2 p-3">
                  <span className="min-w-0">
                    <span className="block truncate font-semibold">{i.username}</span>
                    <span className="block truncate text-xs text-slate-400">{t("invite.to", { game: gameName(i.game) })}</span>
                  </span>
                  <span className="flex shrink-0 gap-1">
                    <button className="btn-primary px-2.5 py-1.5" aria-label={t("invite.accept", { name: i.username })} title={t("invite.acceptHint")}
                      onClick={() => act(async () => { const r = await withReplace((rep) => acceptInvite(i.id, rep)); if (r) setInfo(t(r === "launching" ? "invite.launching" : "invite.joined", { game: gameName(i.game) })); })}><Check size={16} /></button>
                    <button className="btn-ghost px-2.5 py-1.5" aria-label={t("invite.decline", { name: i.username })} onClick={() => dismissInvite(i.id)}><X size={16} /></button>
                  </span>
                </li>
              ))}
            </ul>
          </section>
        )}

        <section aria-label={t("friends.list")}>
          <h2 className="mb-2 text-xs font-bold uppercase tracking-wider text-slate-400">{t("friends.listCount", { n: friends.length })}</h2>
          {friends.length === 0 ? <Empty text={t("friends.none")} /> : (
            <ul className="space-y-1">
              {[...friends].sort((a, b) => Number(b.online) - Number(a.online)).map((f) => (
                <li key={f.user_id}>
                  <button onClick={() => setSel(f.user_id)} aria-current={f.user_id === sel} className={`flex w-full items-center gap-3 rounded-ctl p-3 text-left transition ${f.user_id === sel ? "bg-accent/20 ring-1 ring-accent/50" : "hover:bg-white/5"}`}>
                    <span className={`h-2.5 w-2.5 shrink-0 rounded-full ${f.online ? "bg-emerald-400" : "bg-slate-600"}`} aria-label={f.online ? t("friends.online") : t("friends.offline")} />
                    <span className="min-w-0 flex-1">
                      <span className="block truncate font-semibold text-white">{f.username}</span>
                      <span className="block truncate text-xs text-slate-400">{f.game ? t("friends.playing", { game: gameName(f.game) }) : f.online ? t("friends.online") : t("friends.offline")}</span>
                    </span>
                    {!!unread[f.user_id] && <span className="rounded-full bg-accent px-1.5 text-[11px] font-bold text-white" aria-label={t("friends.unread", { n: unread[f.user_id] })}>{unread[f.user_id]}</span>}
                  </button>
                </li>
              ))}
            </ul>
          )}
        </section>
      </div>

      <section className="card flex min-h-0 flex-col" aria-label={t("friends.chat")}>
        {!friend ? (
          <div className="grid flex-1 place-items-center text-sm text-slate-500"><span className="flex items-center gap-2"><MessageSquare size={16} />{t("friends.pick")}</span></div>
        ) : (
          <>
            <header className="flex items-center justify-between border-b border-white/5 p-4">
              <div><p className="font-bold text-white">{friend.username}</p><p className="text-xs text-slate-400">{friend.game ? t("friends.playing", { game: gameName(friend.game) }) : friend.online ? t("friends.online") : t("friends.offline")}</p></div>
              <span className="flex items-center gap-2">
                {myGame && (
                  <button className="btn-primary px-3 py-1.5" disabled={!!inviteBlock} title={inviteBlock ?? t("invite.sendHint", { game: gameName(myGame) })}
                    onClick={() => act(async () => { await api.inviteSend(friend.user_id); }, t("invite.sent", { name: friend.username }))}><Gamepad2 size={14} />{t("invite.send")}</button>
                )}
              <button className="btn-danger px-3 py-1.5" onClick={() => act(async () => { await api.friendRemove(friend.user_id); setSel(null); })}><Trash2 size={14} />{t("friends.remove")}</button>
              </span>
            </header>
            <Connect userId={friend.user_id} />
            <div className="flex-1 space-y-2 overflow-y-auto p-4 scrollbar-thin scrollbar-thumb-white/10" aria-live="polite">
              {msgs.length === 0 && <p className="text-sm text-slate-500">{t("friends.noMessages")}</p>}
              {msgs.map((m, i) => (
                <div key={i} className={`flex ${m.mine ? "justify-end" : ""}`}>
                  <span className={`max-w-[70%] break-words rounded-2xl px-3.5 py-2 text-sm ${m.mine ? "bg-accent text-white" : "bg-raised text-slate-200"}`}>{m.text}</span>
                </div>
              ))}
              {invites.filter((i) => i.from === friend.user_id).map((i) => (
                <div key={i.id} role="alertdialog" aria-label={t("invite.title")} className="mx-auto max-w-sm rounded-card border border-accent/40 bg-accent/10 p-4 text-center">
                  <p className="text-sm text-white">{t("invite.chatAsk", { name: i.username, game: gameName(i.game) })}</p>
                  <div className="mt-3 flex justify-center gap-2">
                    <button className="btn-primary px-4 py-1.5" onClick={() => act(async () => { const r = await withReplace((rep) => acceptInvite(i.id, rep)); if (r) setInfo(t(r === "launching" ? "invite.launching" : "invite.joined", { game: gameName(i.game) })); })}><Check size={16} />{t("invite.join")}</button>
                    <button className="btn-ghost px-4 py-1.5" onClick={() => dismissInvite(i.id)}><X size={16} />{t("invite.decline", { name: i.username })}</button>
                  </div>
                </div>
              ))}
              <div ref={endRef} />
            </div>
            <form onSubmit={send} className="flex gap-2 border-t border-white/5 p-3">
              <input className="input" placeholder={t("friends.msgPlaceholder")} aria-label={t("friends.message")} value={text} onChange={(e) => setText(e.target.value)} />
              <button className="btn-primary px-3" aria-label={t("friends.send")} disabled={!text.trim()}><Send size={18} /></button>
            </form>
          </>
        )}
      </section>
    </div>
  );
}
