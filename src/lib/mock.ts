// Sample data so the interface runs in a plain browser (`npm run dev`)
// without a mail server. The desktop app never uses this file's data.
import type {
  Account, AliasDetail, AliasSummary, Folder, Mark, MessageRow, Pair, Progress, ServiceDetail, ServiceSummary,
  SlInstance, Stats, Target, UnsubscribeResult,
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
const totals = { trashed: 4812, unsubscribed: 137, linksOpened: 9, aliasesOff: 21, sendersBlocked: 6 };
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
    date: p.lastDate - k * 3 * DAY, folder: "INBOX", seen: k % 3 !== 0,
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
    return { added: 0, removed: 0, skipped: [] };
  },
  stats: async (): Promise<Stats> => ({
    messages: sum(pairs),
    services: new Set(pairs.map((p) => p.domain)).size,
    aliases: new Set(pairs.map((p) => p.alias)).size,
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
      domain, name: nameOf(domain), customName: names.has(domain), messages: sum(list), mark: marks.get(domain) ?? null,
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
        firstDate: Math.min(...list.map(firstDateOf)),
        slEnabled: list[0].slEnabled, slNote: list[0].slNote,
      }))
      .sort((a, b) => b.services - a.services || b.messages - a.messages);
  },
  alias_detail: async ({ alias }): Promise<AliasDetail> => {
    const list = pairs.filter((p) => p.alias === alias).sort((a, b) => b.messages - a.messages);
    return {
      alias, mark: aliasDone.has(alias) ? "done" : null,
      messages: sum(list), slEnabled: list[0].slEnabled, slNote: list[0].slNote,
      services: list.map((p) => ({ ...p, name: nameOf(p.domain) })),
    };
  },
  list_messages: async ({ domain, alias, oldestFirst }): Promise<MessageRow[]> =>
    pairs.filter((p) => hit(p, { domain, alias })).flatMap(messagesFor)
      .sort((a, b) => (oldestFirst ? a.date - b.date : b.date - a.date)),
  delete_mail: async ({ targets, messageIds, taskId }) => {
    for (let i = 0; i < 10; i++) {
      await wait(250);
      if (stopped.has(taskId)) throw "Stopped.";
    }
    let moved = (messageIds as number[]).length;
    for (const t of targets as Target[]) {
      moved += sum(pairs.filter((p) => hit(p, t)));
      pairs = pairs.filter((p) => !hit(p, t));
    }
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
  app_version: async () => "0.7.1-beta.2",
  // Set ?update in the address bar to preview the update card with notes.
  check_update: async () => (location.search.includes("update")
    ? { version: "0.8.0", notes: "- Stop button for the task in progress.\n- A scan shows which folder it is on, so there is\n  always something to see.\n- Tidier sidebar footer." }
    : null),
  install_update: async () => { await wait(1500); },
  sl_set_alias: async ({ email, enabled }) => {
    await wait(400);
    pairs.forEach((p) => { if (p.alias === email) p.slEnabled = enabled; });
    return enabled;
  },
  sl_set_aliases: async ({ targets, enabled }) => {
    await wait(700);
    const touched = new Set<string>();
    for (const t of targets as Target[]) pairs.filter((p) => hit(p, t) && p.slEnabled !== enabled).forEach((p) => touched.add(p.alias));
    pairs.forEach((p) => { if (touched.has(p.alias)) p.slEnabled = enabled; });
    if (!enabled) totals.aliasesOff += touched.size;
    return { changed: touched.size, already: 0, remaining: 0, stopped: null };
  },
  sl_set_note: async ({ email, note }) => {
    await wait(300);
    pairs.forEach((p) => { if (p.alias === email) p.slNote = note.trim() || null; });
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
