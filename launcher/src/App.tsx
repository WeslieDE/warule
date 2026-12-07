import { AnimatePresence, motion } from "framer-motion";
import { useApp } from "./lib/store";
import Sidebar from "./components/Sidebar";
import { ConfirmDialog, Modal, Spinner } from "./components/ui";
import Login from "./pages/Login";
import Store from "./pages/Store";
import GamePage from "./pages/GamePage";
import Library from "./pages/Library";
import Friends from "./pages/Friends";
import Downloads from "./pages/Downloads";
import Gallery from "./pages/Gallery";
import Runners from "./pages/Runners";
import Settings from "./pages/Settings";
import Toaster from "./components/Toaster";
import ErrorBoundary from "./components/ErrorBoundary";
import { useT } from "./lib/i18n";
import defaultBg from "./assets/bg-default.jpg";

export default function App() {
  const t = useT();
  const { app, ready, nav, bg, go, gameError, clearGameError, replaceAsk, clearReplaceAsk, gameName } = useApp();
  if (!ready) return <div className="grid h-full place-items-center"><Spinner className="text-accent" /></div>;
  if (!app?.logged_in) return <><Login /><Toaster /></>;

  const key = nav.gameId ? `game:${nav.gameId}` : nav.page;
  let page;
  if (nav.gameId) page = <GamePage id={nav.gameId} />;
  else if (nav.page === "store") page = <Store />;
  else if (nav.page === "library") page = <Library />;
  else if (nav.page === "friends") page = <Friends />;
  else if (nav.page === "gallery") page = <Gallery />;
  else if (nav.page === "downloads") page = <Downloads />;
  else if (nav.page === "runners" && app.os === "linux") page = <Runners />;
  else page = <Settings />;

  return (
    <div className="relative flex h-full">
      <img key={bg ?? "default"} src={bg ?? defaultBg} alt="" className="pointer-events-none absolute inset-0 h-full w-full animate-[fadein_.5s_ease] object-cover" />
      <div className={`pointer-events-none absolute inset-0 bg-gradient-to-r from-base ${bg ? "via-base/85 to-base/55" : "via-base/55 to-base/10"}`} />
      <div className="pointer-events-none absolute inset-0 bg-gradient-to-t from-base via-transparent to-base/40" />
      <ErrorBoundary onBack={() => go("store")}><Sidebar /></ErrorBoundary>
      <main className="relative z-0 min-w-0 flex-1">
        <AnimatePresence mode="wait">
          <motion.div key={key} className="h-full" initial={{ opacity: 0, y: 6 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0 }} transition={{ duration: 0.15 }}>
            <ErrorBoundary key={key} onBack={() => go("store")}>{page}</ErrorBoundary>
          </motion.div>
        </AnimatePresence>
      </main>
      <Toaster />
      <ConfirmDialog open={!!replaceAsk} title={t("replace.title")} text={t("replace.text", { running: replaceAsk ? gameName(replaceAsk.id) : "" })}
        confirmLabel={t("replace.confirm")} onClose={clearReplaceAsk} onConfirm={() => replaceAsk?.go()} />
      <Modal open={!!gameError} onClose={clearGameError} label={t("error.launchFailed")}>
        {gameError && (
          <div className="card w-[34rem] max-w-full p-6">
            <h2 className="text-lg font-bold text-white">{t("error.launchFailed")}</h2>
            <p className="mt-2 text-sm text-red-300">{gameError.message}</p>
            {gameError.log && <pre className="mt-3 max-h-56 overflow-auto rounded-ctl bg-black/40 p-3 text-xs text-slate-300 whitespace-pre-wrap">{gameError.log}</pre>}
            <p className="mt-2 break-all text-xs text-slate-500">{t("error.log", { path: gameError.log_path })}</p>
            <div className="mt-5 flex justify-end"><button className="btn-primary" onClick={clearGameError}>{t("common.close")}</button></div>
          </div>
        )}
      </Modal>
    </div>
  );
}
