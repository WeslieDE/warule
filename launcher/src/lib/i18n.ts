import { useSyncExternalStore } from "react";
import de from "../locales/de";
import en from "../locales/en";
import { invoke } from "@tauri-apps/api/core";

export type Lang = "de" | "en";
export type Pref = "auto" | Lang;
const dicts: Record<Lang, Record<string, string>> = { de, en };

const KEY = "warule-lang";
const getPref = (): Pref => {
  try { const v = localStorage.getItem(KEY); if (v === "de" || v === "en") return v; } catch { /* ignore */ }
  return "auto";
};
/** Englisch ist Standard; Deutsch nur, wenn die System-/Browsersprache Deutsch ist. */
const detect = (): Lang => ((navigator.languages?.[0] ?? navigator.language ?? "en").toLowerCase().startsWith("de") ? "de" : "en");
const resolve = (p: Pref): Lang => (p === "auto" ? detect() : p);

let pref: Pref = getPref();
let lang: Lang = resolve(pref);
const subs = new Set<() => void>();
const sync = () => { invoke("set_lang", { lang }).catch(() => {}); };

export const getLang = () => lang;
export const getPrefLang = () => pref;
export function setPref(p: Pref) {
  pref = p; lang = resolve(p);
  try { p === "auto" ? localStorage.removeItem(KEY) : localStorage.setItem(KEY, p); } catch { /* ignore */ }
  document.documentElement.lang = lang;
  sync();
  subs.forEach((f) => f());
}
export function initLang() { document.documentElement.lang = lang; sync(); }

export type TFn = (key: string, vars?: Record<string, string | number>) => string;
/** Übersetzt einen Schlüssel; fehlt er in der aktuellen Sprache, wird Englisch bzw. der Schlüssel selbst genutzt. */
export const t: TFn = (key, vars) => {
  let s = dicts[lang][key] ?? dicts.en[key] ?? key;
  if (vars) for (const [k, v] of Object.entries(vars)) s = s.split(`{${k}}`).join(String(v));
  return s;
};
/** Hook: rendert neu, wenn die Sprache wechselt. */
export function useT(): TFn {
  useSyncExternalStore((cb) => { subs.add(cb); return () => subs.delete(cb); }, () => lang);
  return t;
}
export const useLang = () => useSyncExternalStore((cb) => { subs.add(cb); return () => subs.delete(cb); }, () => lang);
export const locale = () => (lang === "de" ? "de-DE" : "en-US");
