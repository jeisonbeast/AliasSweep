// Sample data so the interface runs in a plain browser (`npm run dev`)
// without a mail server. The desktop app never uses this file's data.
import type {
  BreachInfo, CheckResult, HibpInfo, LeakAlert,
  Account, AliasDetail, AliasSummary, DeleteOptions, DeletePreview, Folder, Mark, MessagePreview, MessageRow, Pair,
  Progress, ServiceDetail, ServiceSummary, SlInstance, Stats, Target, UnsubscribeResult,
} from "./types";

const NOW = Math.floor(Date.now() / 1000);
const DAY = 86400;

// [service domain, emails per alias, offers unsubscribe]
const SEED: [string, number[], boolean][] = [
  ["linkedin.com", [412, 96, 31], true],
  ["amazon.com", [288, 140, 77, 12], true],
  ["netflix.com", [201, 64, 9], true],
  ["github.com", [356], true],
  ["spotify.com", [143, 51], true],
  ["medium.com", [187], true],
  ["nytimes.com", [161], true],
  ["paypal.com", [98, 44], false],
  ["uber.com", [121, 15], true],
  ["airbnb.com", [74, 22], true],
  ["substack.com", [133], true],
  ["ebay.com", [88, 37, 6], true],
  ["dropbox.com", [59], true],
  ["duolingo.com", [112], true],
  ["steampowered.com", [45, 41], true],
  ["bestbuy.com", [67], true],
  ["doordash.com", [83, 8], true],
  ["patreon.com", [39], true],
  ["zoom.us", [28], false],
  ["etsy.com", [52, 19], true],
  ["quora.com", [91], true],
  ["adobe.com", [33, 30], true],
  ["bbc.co.uk", [24], true],
  ["ikea.com", [17], true],
];
// One alias that ended up with several unrelated senders: the "leaked" case.
const LEAKED = "newsletter.signup77@aleeas.com";
const LEAK_SENDERS: [string, number][] = [["dealsdaily.io", 64], ["promo-hub.net", 41], ["quora.com", 12], ["winbig.biz", 9]];

const words = ["shop", "news", "main", "work", "alt", "deals"];
const SUBJECTS = [
  "Your weekly summary is ready", "New sign-in to your account", "Don't miss these picks for you",
  "Your receipt", "We've updated our terms", "Last chance: offer ends tonight",
  "Recommended for you", "Action needed on your account",
];
const cap = (s: string) => s[0].toUpperCase() + s.slice(1);
const derived = (key: string) => (key.includes("@") ? key : cap(key.split(".")[0]));

let pairs: Pair[] = [];
const names = new Map<string, string>();
const marks = new Map<string, Mark>();
const merged = new Map<string, string[]>();
const aliasDone = new Set<string>();

function pair(domain: string, alias: string, messages: number, age: number, canUnsubscribe: boolean, i = 0): Pair {
  return {
    domain, name: derived(domain), alias, messages, lastDate: NOW - age * DAY, viaSimplelogin: true, canUnsubscribe,
    unsubscribedAt: null, unsubscribeStatus: null, mailAfterUnsubscribe: 0, senderBlocked: false,
    slEnabled: i !== 2, slNote: null, aliasService: "simplelogin",
  };
}

SEED.forEach(([domain, counts, unsub], si) => {
  const label = domain.split(".")[0];
  counts.forEach((c, i) => {
    const alias = `${label}.${words[(si + i) % words.length]}${((si * 7 + i * 13) % 90) + 10}@${i % 2 ? "relay.example.org" : "aleeas.com"}`;
    const p = pair(domain, alias, c, si + i * 9, unsub, i);
    if (i === 0 && si % 3 === 0) p.slNote = "Main account";
    pairs.push(p);
  });
});
LEAK_SENDERS.forEach(([domain, c], i) => pairs.push(pair(domain, LEAKED, c, i * 2, true)));
// A sender that ignored an unsubscribe, and two marks, so every state shows up.
Object.assign(pairs.find((p) => p.domain === "medium.com")!, {
  unsubscribedAt: NOW - 20 * DAY, unsubscribeStatus: "done", mailAfterUnsubscribe: 6,
});
marks.set("paypal.com", "keep");
marks.set("zoom.us", "done");

const settings: Record<string, string> = {};
/** Sample progress reports, delivered the same way the desktop app's are. */
const emit = (p: Progress) => listeners.forEach((l) => l(p));
export const listeners = new Set<(p: Progress) => void>();
const stopped = new Set<number>();
const totals = { trashed: 4812, unsubscribed: 137, linksOpened: 9, aliasesOff: 21, sendersBlocked: 6, aliasesDeleted: 0 };
/** Aliases the alias service lists that never show up in the mail. */
let unused: AliasSummary[] = [
  ["old.forum22", "aleeas.com", true, "Forum I left in 2021"], ["trial.vpn", "aleeas.com", true, null],
  ["contest.entry9", "relay.example.org", true, null], ["wifi.cafe", "aleeas.com", false, "Cafe wifi sign-in"],
  ["conference.2023", "relay.example.org", true, null], ["temp.download4", "aleeas.com", true, null],
  ["survey.reward", "aleeas.com", false, null], ["parking.app", "relay.example.org", true, "Airport parking"],
  ["beta.signup61", "aleeas.com", true, null],
].map(([local, host, on, note]) => ({
  alias: `${local}@${host}`, mark: null, messages: 0, services: 0, lastDate: 0, firstDate: 0, bytes: 0,
  slEnabled: on as boolean, slNote: note as string | null, aliasService: "simplelogin" as const,
  breaches: 0, alerts: 0,
}));
/** A few well-known breaches, for the sample data. The real list comes from Have I Been Pwned. */
const BREACHES: BreachInfo[] = [
  { name: "LinkedIn", title: "LinkedIn", domain: "linkedin.com", date: "2012-05-05", accounts: 164611595, data: ["Email addresses", "Passwords"] },
  { name: "Adobe", title: "Adobe", domain: "adobe.com", date: "2013-10-04", accounts: 152445165, data: ["Email addresses", "Password hints", "Passwords", "Usernames"] },
  { name: "Dropbox", title: "Dropbox", domain: "dropbox.com", date: "2012-07-01", accounts: 68648009, data: ["Email addresses", "Passwords"] },
  { name: "Duolingo", title: "Duolingo", domain: "duolingo.com", date: "2023-01-24", accounts: 2676696, data: ["Email addresses", "Names", "Usernames"] },
];
const hibp = { catalog: 0, catalogAt: null as number | null, hasKey: false, plan: null as string | null, rpm: null as number | null };
const aliasBreaches = new Map<string, string[]>();
const breachChecked = new Map<string, number>();
const breachesAt = (domain: string) => (hibp.catalog ? BREACHES.filter((b) => b.domain === domain) : []);
/** Senders that began writing to an alias already in use. One to start with, so the state shows. */
const alerts = new Map<string, LeakAlert[]>([[LEAKED, [{ service: "winbig.biz", name: "Winbig", since: NOW - 6 * DAY }]]]);
let scans = 0;

/** Sample emails weigh between about 30 and 110 KB, steady per service. */
const weight = (p: Pair) => (30 + (hash(p.domain) % 80)) * 1024;
const bytesOf = (list: Pair[]) => list.reduce((t, p) => t + p.messages * weight(p), 0);
/**
 * How many emails of each pair a move would take, for the sample data: a
 * pair's emails are three days apart, counted back from its newest.
 */
function chosen(targets: Target[], options: DeleteOptions = {}): Map<Pair, number> {
  const out = new Map<Pair, number>();
  for (const t of targets) {
    let keep = options.keepNewest ?? 0;
    for (const p of pairs.filter((x) => hit(x, t)).sort((a, b) => b.lastDate - a.lastDate)) {
      if (options.spareKept && marks.get(p.domain) === "keep") continue;
      let count = p.messages;
      if (options.before != null) {
        const newer = Math.max(0, Math.ceil((p.lastDate - options.before + 1) / (3 * DAY)));
        count = Math.max(0, p.messages - newer);
      }
      const spared = Math.min(keep, p.messages);
      keep -= spared;
      count = Math.min(count, p.messages - spared);
      if (count > 0) out.set(p, Math.max(out.get(p) ?? 0, count));
    }
  }
  return out;
}
const nameOf = (domain: string) => names.get(domain) ?? derived(domain);
const wait = (ms = 250) => new Promise((r) => setTimeout(r, ms));
const hit = (p: Pair, t: Target) => (!t.domain || p.domain === t.domain) && (!t.alias || p.alias === t.alias);
const sum = (list: Pair[]) => list.reduce((t, p) => t + p.messages, 0);

/** The sample emails of a pair are three days apart, newest on its last date. */
const firstDateOf = (p: Pair) => p.lastDate - (Math.min(p.messages, 40) - 1) * 3 * DAY;

function messagesFor(p: Pair): MessageRow[] {
  const label = p.domain.split(".")[0];
  return Array.from({ length: Math.min(p.messages, 40) }, (_, k) => ({
    id: Math.abs(hash(p.domain + p.alias)) * 100 + k,
    subject: SUBJECTS[(k + label.length) % SUBJECTS.length],
    fromName: nameOf(p.domain), fromAddr: `no-reply@${p.domain}`, alias: p.alias,
    date: p.lastDate - k * 3 * DAY, folder: "INBOX", seen: k % 3 !== 0, size: weight(p),
  }));
}
function hash(s: string) {
  let h = 0;
  for (let i = 0; i < s.length; i++) h = (h * 31 + s.charCodeAt(i)) % 100000;
  return h;
}

let accounts: Account[] = [
  {
    id: 1, name: "Proton Mail", email: "you@proton.me", username: "you@proton.me",
    imapHost: "127.0.0.1", imapPort: 1143, imapSecurity: "starttls",
    smtpHost: "127.0.0.1", smtpPort: 1025, smtpSecurity: "starttls",
    acceptInvalidCerts: true, lastSync: NOW - 600,
  },
  {
    id: 2, name: "Gmail", email: "you@gmail.com", username: "you@gmail.com",
    imapHost: "imap.gmail.com", imapPort: 993, imapSecurity: "tls",
    smtpHost: "smtp.gmail.com", smtpPort: 465, smtpSecurity: "tls",
    acceptInvalidCerts: false, lastSync: NOW - 4000,
  },
];
let instances: SlInstance[] = [
  { id: 1, kind: "simplelogin", name: "SimpleLogin", baseUrl: "https://app.simplelogin.io", lastSync: NOW - 900, aliases: 2140 },
  { id: 2, kind: "simplelogin", name: "Self-hosted", baseUrl: "https://sl.example.org", lastSync: NOW - 900, aliases: 1012 },
  { id: 3, kind: "addy", name: "addy.io", baseUrl: "https://app.addy.io", lastSync: NOW - 900, aliases: 318 },
];

export const mock: Record<string, (args: any) => Promise<unknown>> = {
  list_accounts: async () => accounts,
  save_account: async ({ account }) => {
    await wait(600);
    if (account.id) accounts = accounts.map((a) => (a.id === account.id ? account : a));
    else accounts = [...accounts, { ...account, id: accounts.length + 1 }];
    return account.id || accounts.length;
  },
  delete_account: async ({ accountId }) => { accounts = accounts.filter((a) => a.id !== accountId); },
  list_folders: async ({ accountId }): Promise<Folder[]> =>
    ["INBOX", "Archive", "Folders/Receipts", "Labels/Newsletters", "Sent", "Spam", "Trash"].map((name, i) => ({
      id: accountId * 100 + i, accountId, name,
      special: ({ Sent: "sent", Spam: "junk", Trash: "trash", Archive: "archive" } as Record<string, string>)[name] ?? null,
      enabled: i < 3, messages: i < 3 ? 1200 - i * 400 : 0,
    })),
  set_folder_enabled: async () => undefined,
  sync_account: async ({ accountId }) => {
    const folders = ["Archive", "Folders/Receipts", "INBOX"];
    for (let i = 0; i < folders.length; i++) {
      emit({ accountId, phase: "folder", folder: folders[i], done: i, total: folders.length });
      await wait(500);
    }
    for (let done = 0; done <= 1000; done += 250) {
      emit({ accountId, phase: "sync", folder: "INBOX", done, total: 1000 });
      await wait(350);
    }
    // The first sample scan finds a new sender on an alias only Amazon used, to show the alert.
    let leaks = 0;
    const target = pairs.find((p) => p.domain === "amazon.com");
    if (scans++ === 0 && target && !pairs.some((p) => p.alias === target.alias && p.domain === "promo-hub.net")) {
      pairs.push(pair("promo-hub.net", target.alias, 3, 0, true));
      alerts.set(target.alias, [{ service: "promo-hub.net", name: "Promo-hub", since: NOW - DAY }]);
      leaks = 1;
    }
    return { added: leaks ? 3 : 0, removed: 0, skipped: [], leaks };
  },
  dismiss_leaks: async ({ aliases }) => { (aliases as string[]).forEach((a) => alerts.delete(a)); },
  hibp_status: async (): Promise<HibpInfo> => {
    const all = new Set([...pairs.map((p) => p.alias), ...unused.map((u) => u.alias)]);
    return {
      ...hibp, addresses: all.size, unchecked: [...all].filter((a) => !breachChecked.has(a)).length,
      breached: [...aliasBreaches.values()].filter((v) => v.length).length,
    };
  },
  hibp_save_key: async ({ key }) => {
    await wait(600);
    if ((key as string).trim().length < 8) throw "Have I Been Pwned rejected the API key.";
    Object.assign(hibp, { hasKey: true, plan: "Core 1", rpm: 10 });
    return { name: "Core 1", rpm: 10 };
  },
  hibp_forget_key: async () => { Object.assign(hibp, { hasKey: false, plan: null, rpm: null }); },
  hibp_refresh: async () => {
    await wait(900);
    Object.assign(hibp, { catalog: 914, catalogAt: NOW });
    return 914;
  },
  hibp_check: async ({ emails, force, taskId }): Promise<CheckResult> => {
    const all = [...new Set([...pairs.map((p) => p.alias), ...unused.map((u) => u.alias)])].sort();
    const asked = ((emails as string[] | null) ?? all);
    const todo = asked.filter((a) => force || !breachChecked.has(a));
    const out: CheckResult = { checked: 0, breached: 0, fresh: asked.length - todo.length, remaining: 0, stopped: null };
    for (const alias of todo) {
      emit({ accountId: 0, phase: "breaches", folder: "", done: out.checked, total: todo.length });
      await wait(140);
      if (stopped.has(taskId)) { out.stopped = "You stopped it."; break; }
      // In the sample, an address is "found" where its service had a breach, plus the odd other one.
      const found = new Set(pairs.filter((p) => p.alias === alias).flatMap((p) => BREACHES.filter((b) => b.domain === p.domain).map((b) => b.name)));
      if (hash(alias) % 9 === 0) found.add("Adobe");
      aliasBreaches.set(alias, [...found]);
      breachChecked.set(alias, NOW);
      out.checked += 1;
      if (found.size) out.breached += 1;
    }
    out.remaining = todo.length - out.checked;
    if (!hibp.catalog) Object.assign(hibp, { catalog: 914, catalogAt: NOW });
    return out;
  },
  stats: async (): Promise<Stats> => ({
    messages: sum(pairs),
    services: new Set(pairs.map((p) => p.domain)).size,
    aliases: new Set(pairs.map((p) => p.alias)).size,
    bytes: bytesOf(pairs),
  }),
  activity: async () => ({ ...totals }),
  list_services: async ({ search }): Promise<ServiceSummary[]> => {
    const q = (search as string).trim().toLowerCase();
    const by = new Map<string, Pair[]>();
    pairs.forEach((p) => by.set(p.domain, [...(by.get(p.domain) ?? []), p]));
    return [...by.entries()]
      .filter(([d, list]) => !q || d.includes(q) || nameOf(d).toLowerCase().includes(q) || list.some((p) => p.alias.includes(q)))
      .map(([domain, list]) => ({
        domain, name: nameOf(domain), messages: sum(list), aliases: list.length,
        lastDate: Math.max(...list.map((p) => p.lastDate)),
        firstDate: Math.min(...list.map(firstDateOf)),
        bytes: bytesOf(list), breaches: breachesAt(domain).length,
        canUnsubscribe: list.some((p) => p.canUnsubscribe),
        unsubscribedAliases: list.filter((p) => p.unsubscribedAt).length,
        mark: marks.get(domain) ?? null,
        mailAfterUnsubscribe: sum(list.map((p) => ({ ...p, messages: p.mailAfterUnsubscribe }))),
        aliasesOn: list.filter((p) => p.slEnabled).length,
      }))
      .sort((a, b) => b.messages - a.messages);
  },
  service_detail: async ({ domain }): Promise<ServiceDetail> => {
    const list = pairs.filter((p) => p.domain === domain).sort((a, b) => b.messages - a.messages);
    return {
      domain, name: nameOf(domain), customName: names.has(domain), messages: sum(list), bytes: bytesOf(list),
      breaches: breachesAt(domain),
      mark: marks.get(domain) ?? null,
      senders: [`no-reply@${domain}`, `news@mail.${domain}`], merged: merged.get(domain) ?? [], isSplit: domain.includes("@"),
      aliases: list.map((p) => ({ ...p, name: nameOf(domain) })),
    };
  },
  list_aliases: async ({ search }): Promise<AliasSummary[]> => {
    const q = (search as string).trim().toLowerCase();
    const by = new Map<string, Pair[]>();
    pairs.forEach((p) => by.set(p.alias, [...(by.get(p.alias) ?? []), p]));
    return [...by.entries()]
      .filter(([a, list]) => !q || a.includes(q) || list.some((p) => p.domain.includes(q)))
      .map(([alias, list]) => ({
        alias, mark: aliasDone.has(alias) ? "done" as const : null,
        messages: sum(list), services: list.length, lastDate: Math.max(...list.map((p) => p.lastDate)),
        firstDate: Math.min(...list.map(firstDateOf)), bytes: bytesOf(list), aliasService: list[0].aliasService,
        slEnabled: list[0].slEnabled, slNote: list[0].slNote,
        breaches: aliasBreaches.get(alias)?.length ?? 0, alerts: alerts.get(alias)?.length ?? 0,
      }))
      .sort((a, b) => b.services - a.services || b.messages - a.messages);
  },
  alias_detail: async ({ alias }): Promise<AliasDetail> => {
    const list = pairs.filter((p) => p.alias === alias).sort((a, b) => b.messages - a.messages);
    const idle = unused.find((u) => u.alias === alias);
    const known = list[0] ?? idle;
    return {
      alias, mark: aliasDone.has(alias) ? "done" : null, bytes: bytesOf(list),
      messages: sum(list), slEnabled: known?.slEnabled ?? null, slNote: known?.slNote ?? null,
      aliasService: known?.aliasService ?? null,
      breaches: (aliasBreaches.get(alias) ?? []).map((name) => BREACHES.find((b) => b.name === name)!).filter(Boolean),
      breachCheckedAt: breachChecked.get(alias) ?? null,
      alerts: (alerts.get(alias) ?? []).filter((a) => list.some((p) => p.domain === a.service)),
      services: list.map((p) => ({ ...p, name: nameOf(p.domain) })),
    };
  },
  list_unused_aliases: async ({ search }): Promise<AliasSummary[]> => {
    const q = (search as string).trim().toLowerCase();
    return unused
      .filter((u) => !q || u.alias.includes(q) || (u.slNote ?? "").toLowerCase().includes(q))
      .map((u) => ({ ...u, mark: aliasDone.has(u.alias) ? "done" as const : null, breaches: aliasBreaches.get(u.alias)?.length ?? 0 }))
      .sort((a, b) => a.alias.localeCompare(b.alias));
  },
  preview_delete: async ({ targets, options }): Promise<DeletePreview> => {
    const all = chosen(targets);
    const picked = chosen(targets, options);
    const count = (m: Map<Pair, number>) => [...m.values()].reduce((t, v) => t + v, 0);
    return {
      selected: count(picked), total: count(all),
      bytes: [...picked].reduce((t, [p, c]) => t + c * weight(p), 0),
      spared: [...all].filter(([p]) => marks.get(p.domain) === "keep").reduce((t, [, c]) => t + c, 0),
    };
  },
  read_message: async ({ id }): Promise<MessagePreview> => {
    await wait(700);
    const row = pairs.flatMap(messagesFor).find((m) => m.id === id);
    if (!row) throw "That email is no longer in the list. Check for new mail and try again.";
    return {
      subject: row.subject, from: `${row.fromName} <${row.fromAddr}>`, to: row.alias, date: row.date,
      truncated: false, attachments: row.id % 5 === 0 ? ["invoice.pdf"] : [],
      text: `Hi there,\n\n${row.subject}. This is what the email says once the web formatting, pictures and tracking `
        + `links are taken out, so you can tell what it is before it goes.\n\nYou are receiving this because you signed up `
        + `at ${row.fromAddr.split("@")[1]} with ${row.alias}.\n\nManage your preferences or unsubscribe at any time.\n\n`
        + `${row.fromName}\n123 Example Street, Springfield`,
    };
  },
  sl_delete_aliases: async ({ emails, taskId }) => {
    const list = emails as string[];
    let changed = 0;
    for (const email of list) {
      emit({ accountId: 0, phase: "aliasDelete", folder: "", done: changed, total: list.length });
      await wait(450);
      if (stopped.has(taskId)) return { changed, already: 0, remaining: list.length - changed, stopped: "You stopped it." };
      unused = unused.filter((u) => u.alias !== email);
      pairs.forEach((p) => { if (p.alias === email) { p.slEnabled = null; p.aliasService = null; p.slNote = null; } });
      aliasDone.delete(email);
      changed += 1;
    }
    totals.aliasesDeleted += changed;
    return { changed, already: 0, remaining: 0, stopped: null };
  },
  export_csv: async () => {
    const rows = [["Service", "Sender domain", "Alias", "Emails"], ...pairs.map((p) => [nameOf(p.domain), p.domain, p.alias, String(p.messages)])];
    const link = document.createElement("a");
    link.href = URL.createObjectURL(new Blob([rows.map((r) => r.join(",")).join("\r\n")], { type: "text/csv" }));
    link.download = "AliasSweep export.csv";
    link.click();
    return "Downloads/AliasSweep export.csv";
  },
  show_export: async () => undefined,
  list_messages: async ({ domain, alias, oldestFirst }): Promise<MessageRow[]> =>
    pairs.filter((p) => hit(p, { domain, alias })).flatMap(messagesFor)
      .sort((a, b) => (oldestFirst ? a.date - b.date : b.date - a.date)),
  delete_mail: async ({ targets, messageIds, taskId, options }) => {
    const picked = chosen(targets as Target[], options as DeleteOptions);
    let moved = (messageIds as number[]).length;
    picked.forEach((count) => { moved += count; });
    for (let i = 0; i <= 10; i++) {
      emit({ accountId: 0, phase: "delete", folder: "", done: Math.round((moved * i) / 10), total: moved });
      await wait(220);
      if (stopped.has(taskId)) throw "Stopped.";
    }
    picked.forEach((count, p) => { p.messages -= count; });
    pairs = pairs.filter((p) => p.messages > 0);
    totals.trashed += moved;
    return moved;
  },
  unsubscribe: async ({ targets }): Promise<UnsubscribeResult[]> => {
    await wait(900);
    const out: UnsubscribeResult[] = [];
    let i = 0;
    for (const t of targets as Target[]) {
      for (const p of pairs.filter((x) => hit(x, t))) {
        const kind = !p.canUnsubscribe ? "none" : (["done", "done", "sent", "open"] as const)[i++ % 4];
        if (kind !== "none") Object.assign(p, { unsubscribedAt: NOW, unsubscribeStatus: kind, mailAfterUnsubscribe: 0 });
        if (kind === "done" || kind === "sent") totals.unsubscribed += 1;
        if (kind === "open") totals.linksOpened += 1;
        out.push({
          domain: p.domain, alias: p.alias, status: kind,
          detail: {
            done: "Unsubscribed with one click.",
            sent: `Unsubscribe email sent to unsubscribe@${p.domain}.`,
            open: "Finish in your browser.",
            none: "This sender doesn't include an unsubscribe option.",
          }[kind],
          url: kind === "open" ? `https://${p.domain}/unsubscribe` : null,
        });
      }
    }
    return out;
  },
  set_mark: async ({ services, mark }) => {
    (services as string[]).forEach((s) => (mark ? marks.set(s, mark) : marks.delete(s)));
  },
  set_alias_mark: async ({ aliases, mark }) => {
    (aliases as string[]).forEach((a) => (mark ? aliasDone.add(a) : aliasDone.delete(a)));
  },
  rename_service: async ({ service, name }) => { name.trim() ? names.set(service, name.trim()) : names.delete(service); },
  merge_services: async ({ sources, target, name }) => {
    const others = (sources as string[]).filter((s) => s !== target);
    pairs.forEach((p) => { if (others.includes(p.domain)) p.domain = target; });
    // Two rows for the same alias collapse into one.
    const seen = new Map<string, Pair>();
    for (const p of pairs) {
      const k = p.domain + "|" + p.alias;
      const first = seen.get(k);
      if (first) first.messages += p.messages; else seen.set(k, p);
    }
    pairs = [...seen.values()];
    merged.set(target, [...(merged.get(target) ?? []), ...others]);
    if (name) names.set(target, name);
  },
  separate_service: async () => undefined,
  split_domain: async () => undefined,
  open_url: async ({ url }) => { window.open(url, "_blank", "noopener"); },
  sl_list: async () => instances,
  sl_save: async ({ instance }) => {
    await wait(500);
    if (instance.id) instances = instances.map((i) => (i.id === instance.id ? { ...i, ...instance } : i));
    else instances = [...instances, { ...instance, id: instances.length + 1, aliases: 0 }];
    return instance.id || instances.length;
  },
  sl_delete: async ({ instanceId }) => { instances = instances.filter((i) => i.id !== instanceId); },
  sl_sync: async () => { await wait(800); return 3152; },
  get_settings: async () => ({ ...settings }),
  set_setting: async ({ key, value }) => { settings[key] = value; },
  cancel_task: async ({ taskId }) => { stopped.add(taskId); },
  set_pending: async () => undefined,
  quit: async () => undefined,
  app_version: async () => "0.8.0-beta.3",
  // Set ?update in the address bar to preview the update card with notes.
  check_update: async () => (location.search.includes("update")
    ? { version: "0.8.0", notes: "- Stop button for the task in progress.\n- A scan shows which folder it is on, so there is\n  always something to see.\n- Tidier sidebar footer." }
    : null),
  install_update: async () => { await wait(1500); },
  sl_set_alias: async ({ email, enabled }) => {
    await wait(400);
    pairs.forEach((p) => { if (p.alias === email) p.slEnabled = enabled; });
    unused.forEach((u) => { if (u.alias === email) u.slEnabled = enabled; });
    return enabled;
  },
  sl_set_aliases: async ({ targets, enabled }) => {
    await wait(700);
    const touched = new Set<string>();
    for (const t of targets as Target[]) {
      pairs.filter((p) => hit(p, t) && p.slEnabled !== enabled).forEach((p) => touched.add(p.alias));
      unused.filter((u) => !t.domain && u.alias === t.alias && u.slEnabled !== enabled).forEach((u) => touched.add(u.alias));
    }
    pairs.forEach((p) => { if (touched.has(p.alias)) p.slEnabled = enabled; });
    unused.forEach((u) => { if (touched.has(u.alias)) u.slEnabled = enabled; });
    if (!enabled) totals.aliasesOff += touched.size;
    return { changed: touched.size, already: 0, remaining: 0, stopped: null };
  },
  sl_set_note: async ({ email, note }) => {
    await wait(300);
    pairs.forEach((p) => { if (p.alias === email) p.slNote = note.trim() || null; });
    unused.forEach((u) => { if (u.alias === email) u.slNote = note.trim() || null; });
  },
  sl_describe_aliases: async ({ targets, style, custom, onlyEmpty }) => {
    await wait(900);
    const done = new Set<string>();
    for (const t of targets as Target[]) {
      for (const p of [...pairs].sort((a, b) => b.messages - a.messages).filter((x) => hit(x, t))) {
        if (done.has(p.alias) || (onlyEmpty && p.slNote)) continue;
        const note = style === "custom" ? custom : style === "website" ? p.domain : nameOf(p.domain);
        pairs.forEach((x) => { if (x.alias === p.alias) x.slNote = note; });
        done.add(p.alias);
      }
    }
    return { changed: done.size, already: 0, remaining: 0, stopped: null };
  },
  sl_block_sender: async ({ service, alias, blocked }) => {
    await wait(400);
    pairs.forEach((p) => { if (p.domain === service && p.alias === alias) p.senderBlocked = blocked; });
    return 1;
  },
};
