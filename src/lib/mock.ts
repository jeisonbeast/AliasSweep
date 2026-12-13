// Sample data so the interface runs in a plain browser (`npm run dev`)
// without a mail server. The desktop app never uses this file's data.
import type {
  Account, AliasSummary, Folder, MessageRow, ServiceDetail, ServiceSummary,
  SlInstance, Stats, Target, UnsubscribeResult,
} from "./types";

const NOW = Math.floor(Date.now() / 1000);
const DAY = 86400;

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

const words = ["shop", "news", "main", "work", "alt", "deals"];
let nextId = 1;

interface Svc { domain: string; aliases: AliasSummary[]; messages: MessageRow[] }

const SUBJECTS = [
  "Your weekly summary is ready", "New sign-in to your account", "Don't miss these picks for you",
  "Your receipt", "We've updated our terms", "Last chance: offer ends tonight",
  "Recommended for you", "Action needed on your account",
];

function build(): Svc[] {
  return SEED.map(([domain, counts, unsub], si) => {
    const label = domain.split(".")[0];
    const aliases: AliasSummary[] = counts.map((c, i) => ({
      alias: `${label}.${words[(si + i) % words.length]}${(si * 7 + i * 13) % 90 + 10}@${i % 2 ? "relay.example.org" : "aleeas.com"}`,
      messages: c,
      lastDate: NOW - (si + i * 9) * DAY,
      viaSimplelogin: true,
      canUnsubscribe: unsub,
      unsubscribedAt: null,
      unsubscribeStatus: null,
      slEnabled: i === 2 ? false : true,
      slNote: i === 0 && si % 3 === 0 ? "Main account" : null,
    }));
    const messages: MessageRow[] = aliases.flatMap((a) =>
      Array.from({ length: Math.min(a.messages, 40) }, (_, k) => ({
        id: nextId++,
        subject: SUBJECTS[(k + si) % SUBJECTS.length],
        fromName: label[0].toUpperCase() + label.slice(1),
        fromAddr: `no-reply@${domain}`,
        alias: a.alias,
        date: a.lastDate - k * 3 * DAY,
        folder: "INBOX",
        seen: k % 3 !== 0,
      })),
    );
    return { domain, aliases, messages };
  });
}

let data = build();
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
  { id: 1, name: "SimpleLogin", baseUrl: "https://app.simplelogin.io", lastSync: NOW - 900, aliases: 2140 },
  { id: 2, name: "Self-hosted", baseUrl: "https://sl.example.org", lastSync: NOW - 900, aliases: 1012 },
];

const cap = (s: string) => s[0].toUpperCase() + s.slice(1);
const total = (s: Svc) => s.aliases.reduce((t, a) => t + a.messages, 0);
const wait = (ms = 250) => new Promise((r) => setTimeout(r, ms));

function matches(s: Svc, t: Target, fn: (a: AliasSummary) => void) {
  if (s.domain !== t.domain) return;
  s.aliases.filter((a) => !t.alias || a.alias === t.alias).forEach(fn);
}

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
  sync_account: async () => { await wait(900); return { added: 0, removed: 0 }; },
  stats: async (): Promise<Stats> => ({
    messages: data.reduce((t, s) => t + total(s), 0),
    services: data.length,
    aliases: data.reduce((t, s) => t + s.aliases.length, 0),
  }),
  list_services: async ({ search }): Promise<ServiceSummary[]> => {
    const q = (search as string).trim().toLowerCase();
    return data
      .filter((s) => !q || s.domain.includes(q) || s.aliases.some((a) => a.alias.includes(q)))
      .map((s) => ({
        domain: s.domain, name: cap(s.domain.split(".")[0]), messages: total(s), aliases: s.aliases.length,
        lastDate: Math.max(...s.aliases.map((a) => a.lastDate)),
        canUnsubscribe: s.aliases.some((a) => a.canUnsubscribe),
        unsubscribedAliases: s.aliases.filter((a) => a.unsubscribedAt).length,
      }))
      .sort((a, b) => b.messages - a.messages);
  },
  service_detail: async ({ domain }): Promise<ServiceDetail> => {
    const s = data.find((x) => x.domain === domain);
    if (!s) throw "That service has no mail left.";
    return {
      domain, name: cap(domain.split(".")[0]), messages: total(s),
      senders: [`no-reply@${domain}`, `news@mail.${domain}`], aliases: s.aliases,
    };
  },
  list_messages: async ({ domain, alias }): Promise<MessageRow[]> =>
    (data.find((x) => x.domain === domain)?.messages ?? []).filter((m) => !alias || m.alias === alias),
  delete_mail: async ({ targets, messageIds }) => {
    await wait(700);
    let moved = 0;
    for (const t of targets as Target[]) {
      for (const s of data) {
        matches(s, t, (a) => { moved += a.messages; a.messages = 0; });
        s.messages = s.messages.filter((m) => s.aliases.find((a) => a.alias === m.alias)!.messages > 0);
        s.aliases = s.aliases.filter((a) => a.messages > 0);
      }
    }
    for (const id of messageIds as number[]) {
      for (const s of data) {
        const m = s.messages.find((x) => x.id === id);
        if (!m) continue;
        s.messages = s.messages.filter((x) => x.id !== id);
        const a = s.aliases.find((x) => x.alias === m.alias)!;
        a.messages -= 1;
        moved += 1;
        s.aliases = s.aliases.filter((x) => x.messages > 0);
      }
    }
    data = data.filter((s) => s.aliases.length);
    return moved;
  },
  unsubscribe: async ({ targets }): Promise<UnsubscribeResult[]> => {
    await wait(900);
    const out: UnsubscribeResult[] = [];
    let i = 0;
    for (const t of targets as Target[]) {
      for (const s of data) {
        matches(s, t, (a) => {
          const kind = !a.canUnsubscribe ? "none" : (["done", "done", "sent", "open"] as const)[i++ % 4];
          if (kind !== "none") { a.unsubscribedAt = NOW; a.unsubscribeStatus = kind; }
          out.push({
            domain: s.domain, alias: a.alias, status: kind,
            detail: {
              done: "Unsubscribed with one click.",
              sent: `Unsubscribe email sent to unsubscribe@${s.domain}.`,
              open: "Finish in your browser.",
              none: "This sender doesn't include an unsubscribe option.",
            }[kind],
            url: kind === "open" ? `https://${s.domain}/unsubscribe` : null,
          });
        });
      }
    }
    return out;
  },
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
  app_version: async () => "0.2.0",
  check_update: async () => null,
  install_update: async () => { await wait(1500); },
  sl_set_alias: async ({ email, enabled }) => {
    await wait(400);
    data.forEach((s) => s.aliases.forEach((a) => { if (a.alias === email) a.slEnabled = enabled; }));
    return enabled;
  },
};
