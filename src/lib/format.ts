const num = new Intl.NumberFormat();
/** A small choice remembered between launches (sort order and the like). Storage can be unavailable; then the default stands. */
export function remembered<T extends string>(key: string, allowed: readonly T[], fallback: T): T {
  try {
    const v = localStorage.getItem("aliassweep." + key) as T | null;
    return v && allowed.includes(v) ? v : fallback;
  } catch {
    return fallback;
  }
}
/** Reads back free text kept with `remember`. */
export function recall(key: string): string | null {
  try {
    return localStorage.getItem("aliassweep." + key);
  } catch {
    return null;
  }
}
export function remember(key: string, value: string) {
  try {
    localStorage.setItem("aliassweep." + key, value);
  } catch {
    // Not being able to remember a sort order is harmless.
  }
}

export const n = (v: number) => num.format(v);

/** "640 KB", "48 MB", "1.2 GB". Empty for nothing, so callers can leave it out. */
export function size(bytes: number): string {
  if (!bytes || bytes <= 0) return "";
  const units = ["KB", "MB", "GB", "TB"];
  let v = bytes / 1024;
  let u = 0;
  while (v >= 1000 && u < units.length - 1) { v /= 1024; u++; }
  const shown = v >= 100 || u === 0 ? Math.round(v) : v >= 10 ? Math.round(v * 10) / 10 : Math.round(v * 100) / 100;
  return `${num.format(Math.max(1, shown))} ${units[u]}`;
}

export const plural = (count: number, one: string, many = one + "s") =>
  `${n(count)} ${count === 1 ? one : many}`;

const sameYear = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" });
const otherYear = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", year: "numeric" });

/** "Today", "Yesterday", "Dec 3" or "Dec 3, 2024". Pass `inline` for mid-sentence use ("today"). */
export function day(ts: number, inline = false): string {
  if (!ts) return inline ? "at an unknown date" : "No date";
  const d = new Date(ts * 1000);
  const now = new Date();
  const days = Math.floor((now.setHours(0, 0, 0, 0) - new Date(d).setHours(0, 0, 0, 0)) / 86400000);
  if (days === 0) return inline ? "today" : "Today";
  if (days === 1) return inline ? "yesterday" : "Yesterday";
  return (d.getFullYear() === new Date().getFullYear() ? sameYear : otherYear).format(d);
}

const withTime = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });
/** A full date and time, for one email: "Dec 3, 2026, 10:42 AM". */
export const moment = (ts: number) => (ts ? withTime.format(new Date(ts * 1000)) : "No date");

const compactNum = new Intl.NumberFormat(undefined, { notation: "compact", maximumFractionDigits: 1 });
/** "164.6M", "2.7M", "5": a big count at a glance. */
export const compact = (v: number) => compactNum.format(v);

const monthYear = new Intl.DateTimeFormat(undefined, { month: "long", year: "numeric", timeZone: "UTC" });
/** "May 2012" from "2012-05-05". Empty when the date is missing. */
export function monthOf(date: string): string {
  const d = new Date(`${date}T00:00:00Z`);
  return date && !Number.isNaN(d.getTime()) ? monthYear.format(d) : "";
}

/** A stable hue per service so monograms keep their colour between runs. */
export function hue(text: string): number {
  let h = 0;
  for (let i = 0; i < text.length; i++) h = (h * 31 + text.charCodeAt(i)) % 360;
  return h;
}

export function splitAddress(addr: string): [string, string] {
  const at = addr.lastIndexOf("@");
  return at < 0 ? [addr, ""] : [addr.slice(0, at), addr.slice(at)];
}

/**
 * A rough estimate of the time the same cleanup would take by hand:
 * opening a message and working through its unsubscribe page, deleting mail
 * one message at a time, and switching things in the SimpleLogin dashboard.
 */
/** Deleting an alias by hand takes about as long as switching one off, so both use `aliasOff`. */
export const SECONDS = { unsubscribe: 40, trash: 2, aliasOff: 20, senderBlock: 30 };

export function secondsSaved(a: {
  trashed: number; unsubscribed: number; aliasesOff: number; sendersBlocked: number; aliasesDeleted?: number;
}): number {
  return a.unsubscribed * SECONDS.unsubscribe + a.trashed * SECONDS.trash
    + (a.aliasesOff + (a.aliasesDeleted ?? 0)) * SECONDS.aliasOff + a.sendersBlocked * SECONDS.senderBlock;
}

/** "under a minute", "12 min", "3 h 5 min", "2 days 4 h". */
export function duration(seconds: number): string {
  const minutes = Math.round(seconds / 60);
  if (minutes < 1) return "under a minute";
  if (minutes < 60) return `${minutes} min`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return minutes % 60 ? `${hours} h ${minutes % 60} min` : `${hours} h`;
  const days = Math.floor(hours / 24);
  return hours % 24 ? `${days} ${days === 1 ? "day" : "days"} ${hours % 24} h` : `${days} ${days === 1 ? "day" : "days"}`;
}
