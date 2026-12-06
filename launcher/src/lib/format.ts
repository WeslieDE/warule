import { t, locale } from "./i18n";
export function fmtBytes(n: number): string {
  if (!n || n < 0) return "0 B";
  const u = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  while (n >= 1024 && i < u.length - 1) { n /= 1024; i++; }
  return `${n.toFixed(i > 1 ? 1 : 0)} ${u[i]}`;
}
export const fmtSpeed = (bps: number) => `${(bps / 1048576).toFixed(1)} MB/s`;
export function fmtPlaytime(sec: number): string {
  if (!sec) return `0 ${t("fmt.min")}`;
  const h = Math.floor(sec / 3600), m = Math.floor((sec % 3600) / 60);
  return h > 0 ? `${h} ${t("fmt.hours")} ${m} ${t("fmt.min")}` : `${Math.max(m, 1)} ${t("fmt.min")}`;
}
export const fmtDate = (unix: number) => new Date(unix * 1000).toLocaleDateString(locale());
export function fmtAgo(unix: number): string {
  const d = unix - Date.now() / 1000;
  const rtf = new Intl.RelativeTimeFormat(locale(), { numeric: "auto" });
  const a = Math.abs(d);
  if (a < 60) return rtf.format(0, "minute");
  if (a < 3600) return rtf.format(Math.round(d / 60), "minute");
  if (a < 86400) return rtf.format(Math.round(d / 3600), "hour");
  if (a < 86400 * 30) return rtf.format(Math.round(d / 86400), "day");
  return fmtDate(unix);
}
