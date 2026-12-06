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
