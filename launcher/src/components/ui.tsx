import { useEffect, type ReactNode } from "react";
import { motion, AnimatePresence } from "framer-motion";
import { useT } from "../lib/i18n";
import { Loader2, X } from "lucide-react";

export const Spinner = ({ className = "" }: { className?: string }) => (
  <Loader2 className={`animate-spin ${className}`} aria-hidden />
);

export function ProgressBar({ value, paused }: { value: number; paused?: boolean }) {
  const pct = Math.min(100, Math.max(0, value * 100));
  return (
    <div className="h-2 rounded-full bg-white/10 overflow-hidden" role="progressbar" aria-valuenow={Math.round(pct)} aria-valuemin={0} aria-valuemax={100}>
      <div className={`h-full rounded-full transition-[width] duration-300 ${paused ? "bg-slate-500" : "bg-accent shadow-glow"}`} style={{ width: `${pct}%` }} />
    </div>
  );
}

export function ErrorBox({ msg }: { msg: string | null }) {
  if (!msg) return null;
  return <div role="alert" className="rounded-ctl border border-red-500/30 bg-red-500/10 px-3.5 py-2.5 text-sm text-red-300">{msg}</div>;
}

export function Modal({ open, onClose, children, label }: { open: boolean; onClose: () => void; children: ReactNode; label: string }) {
  useEffect(() => {
    if (!open) return;
    const h = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", h);
    return () => window.removeEventListener("keydown", h);
  }, [open, onClose]);
  return (
    <AnimatePresence>
      {open && (
        <motion.div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-6" role="dialog" aria-modal aria-label={label}
          initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} onClick={onClose}>
          <motion.div onClick={(e) => e.stopPropagation()} initial={{ scale: 0.96, y: 8 }} animate={{ scale: 1, y: 0 }} exit={{ scale: 0.96 }}>
            {children}
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}

export function ConfirmDialog({ open, title, text, confirmLabel, onConfirm, onClose }: {
  open: boolean; title: string; text: string; confirmLabel: string; onConfirm: () => void; onClose: () => void;
}) {
  const t = useT();
  return (
    <Modal open={open} onClose={onClose} label={title}>
      <div className="card bg-surface w-[26rem] max-w-full p-6">
        <h3 className="text-lg font-bold text-white">{title}</h3>
        <p className="mt-2 text-sm text-slate-400">{text}</p>
        <div className="mt-6 flex justify-end gap-2">
          <button className="btn-ghost" onClick={onClose} autoFocus>{t("common.cancel")}</button>
          <button className="btn-danger" onClick={() => { onConfirm(); onClose(); }}>{confirmLabel}</button>
        </div>
      </div>
    </Modal>
  );
}

export function Lightbox({ images, index, onClose, onIndex }: { images: string[]; index: number | null; onClose: () => void; onIndex: (i: number) => void }) {
  const t = useT();
  useEffect(() => {
    if (index === null) return;
    const h = (e: KeyboardEvent) => {
      if (e.key === "ArrowRight") onIndex((index + 1) % images.length);
      if (e.key === "ArrowLeft") onIndex((index - 1 + images.length) % images.length);
    };
    window.addEventListener("keydown", h);
    return () => window.removeEventListener("keydown", h);
  }, [index, images.length, onIndex]);
  return (
    <Modal open={index !== null} onClose={onClose} label={t("ui.screenshotView")}>
      {index !== null && (
        <div className="relative">
          <img onError={(e) => (e.currentTarget.style.visibility = "hidden")} src={images[index]} alt={t("ui.screenshotN", { n: index + 1 })} className="max-h-[85vh] max-w-[90vw] rounded-card shadow-card" />
          <button aria-label={t("common.close")} onClick={onClose} className="absolute -top-3 -right-3 rounded-full bg-raised p-2 hover:bg-accent"><X size={16} /></button>
          {images.length > 1 && (
            <div className="absolute bottom-3 left-1/2 -translate-x-1/2 rounded-full bg-black/60 px-3 py-1 text-xs">{t("ui.arrowKeys", { i: index + 1, n: images.length })}</div>
          )}
        </div>
      )}
    </Modal>
  );
}

export const PageShell = ({ title, children, actions }: { title: string; children: ReactNode; actions?: ReactNode }) => (
  <div className="h-full overflow-y-auto scrollbar-thin scrollbar-thumb-white/10 scrollbar-track-transparent p-8">
    <div className="mb-6 flex items-center justify-between gap-4">
      <h1 className="text-2xl font-bold tracking-tight text-white">{title}</h1>
      {actions}
    </div>
    {children}
  </div>
);

export const Empty = ({ text }: { text: string }) => (
  <div className="card p-8 text-sm text-slate-400">{text}</div>
);
