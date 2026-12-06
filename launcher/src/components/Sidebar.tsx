import { Store, Library, Users, Download, Cpu, Settings, type LucideIcon } from "lucide-react";
import { ACTIVE_STATES, useApp, type Page } from "../lib/store";

/** Bewusst außerhalb von Sidebar definiert: sonst entsteht pro Render ein neuer Komponententyp und die Buttons werden neu gemountet (Hover-Flackern). */
function Item({ page, icon: Icon, label, badge, current, onGo }: { page: Page; icon: LucideIcon; label: string; badge?: number; current: Page; onGo: (p: Page) => void }) {
  const on = current === page;
  return (
    <button aria-label={label} title={label} aria-current={on ? "page" : undefined} onClick={() => onGo(page)}
      className={`relative grid h-11 w-11 place-items-center rounded-ctl transition ${on ? "bg-accent text-white shadow-glow" : "text-slate-400 hover:bg-white/10 hover:text-white"}`}>
      <Icon size={20} />
      {!!badge && (
        <span className="absolute -right-1 -top-1 min-w-[1.1rem] rounded-full bg-accent-hover px-1 text-center text-[10px] font-bold leading-[1.1rem] text-white">{badge}</span>
      )}
    </button>
  );
}

export default function Sidebar() {
  const { nav, go, app, downloads, unread, requests } = useApp();
  const active = downloads.filter((d) => ACTIVE_STATES.includes(d.state)).length;
  const social = Object.values(unread).reduce((a, b) => a + b, 0) + requests.length;

  return (
    <nav aria-label="Hauptnavigation" className="z-10 flex w-[4.5rem] shrink-0 flex-col items-center gap-2 border-r border-white/5 bg-base/80 py-4 backdrop-blur">
      <div className="mb-3 grid h-10 w-10 place-items-center rounded-ctl bg-accent/20 text-lg font-black text-accent-hover" aria-hidden>W</div>
      <Item page="store" icon={Store} label="Store" current={nav.page} onGo={go} />
      <Item page="library" icon={Library} label="Bibliothek" current={nav.page} onGo={go} />
      <Item page="friends" icon={Users} label="Freunde" badge={social} current={nav.page} onGo={go} />
      <Item page="downloads" icon={Download} label="Downloads" badge={active} current={nav.page} onGo={go} />
      {app?.os === "linux" && <Item page="runners" icon={Cpu} label="Runner" current={nav.page} onGo={go} />}
      <div className="mt-auto"><Item page="settings" icon={Settings} label="Einstellungen" current={nav.page} onGo={go} /></div>
    </nav>
  );
}
