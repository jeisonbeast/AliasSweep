const num = new Intl.NumberFormat();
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
