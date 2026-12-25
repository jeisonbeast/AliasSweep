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
export function remember(key: string, value: string) {
  try {
    localStorage.setItem("aliassweep." + key, value);
  } catch {
    // Not being able to remember a sort order is harmless.
  }
}

export const n = (v: number) => num.format(v);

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
export const SECONDS = { unsubscribe: 40, trash: 2, aliasOff: 20, senderBlock: 30 };

export function secondsSaved(a: { trashed: number; unsubscribed: number; aliasesOff: number; sendersBlocked: number }): number {
  return a.unsubscribed * SECONDS.unsubscribe + a.trashed * SECONDS.trash
    + a.aliasesOff * SECONDS.aliasOff + a.sendersBlocked * SECONDS.senderBlock;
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
