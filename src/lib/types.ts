export type Security = "tls" | "starttls" | "none";

export interface Account {
  id: number;
  name: string;
  email: string;
  username: string;
  imapHost: string;
  imapPort: number;
  imapSecurity: Security;
  smtpHost: string;
  smtpPort: number;
  smtpSecurity: Security;
  acceptInvalidCerts: boolean;
  lastSync?: number | null;
}

export interface Folder {
  id: number;
  accountId: number;
  name: string;
  special: string | null;
  enabled: boolean;
  messages: number;
}

export type Mark = "keep" | "done" | null;

export interface ServiceSummary {
  /** The service key: a sender domain, or one sender address on a split domain. */
  domain: string;
  name: string;
  messages: number;
  aliases: number;
  lastDate: number;
  /** Date of the oldest email, 0 when unknown. */
  firstDate: number;
  /** Space the emails take, in bytes. 0 until a scan has read the sizes. */
  bytes: number;
  /** Known data breaches at this service, once the public breach list is loaded. */
  breaches: number;
  canUnsubscribe: boolean;
  unsubscribedAliases: number;
  mark: Mark;
  mailAfterUnsubscribe: number;
  /** Aliases of this service that are in a linked alias account and still on. */
  aliasesOn: number;
}

export interface SwitchResult {
  changed: number;
  already: number;
  remaining: number;
  stopped: string | null;
}

/** One service writing to one alias. */
export interface Pair {
  domain: string;
  name: string;
  alias: string;
  messages: number;
  lastDate: number;
  viaSimplelogin: boolean;
  canUnsubscribe: boolean;
  unsubscribedAt: number | null;
  unsubscribeStatus: string | null;
  mailAfterUnsubscribe: number;
  senderBlocked: boolean;
  slEnabled: boolean | null;
  slNote: string | null;
  /** Which linked alias service owns the alias. */
  aliasService: AliasServiceKind | null;
}

export interface ServiceDetail {
  domain: string;
  name: string;
  customName: boolean;
  messages: number;
  bytes: number;
  breaches: BreachInfo[];
  mark: Mark;
  senders: string[];
  merged: string[];
  isSplit: boolean;
  aliases: Pair[];
}

export interface AliasSummary {
  alias: string;
  mark: "done" | null;
  messages: number;
  services: number;
  lastDate: number;
  /** Date of the oldest email, 0 when unknown. */
  firstDate: number;
  bytes: number;
  slEnabled: boolean | null;
  slNote: string | null;
  aliasService: AliasServiceKind | null;
  /** Breaches this address was found in, when it has been checked. */
  breaches: number;
  /** Senders that started writing to this alias after it was already in use. */
  alerts: number;
}

/** One known data breach, as Have I Been Pwned describes it. */
export interface BreachInfo {
  name: string;
  title: string;
  domain: string;
  /** YYYY-MM-DD, or empty. */
  date: string;
  accounts: number;
  data: string[];
}

/** A sender that began writing to an alias other senders already used. */
export interface LeakAlert {
  service: string;
  name: string;
  since: number;
}

/** Where breach checking stands. */
export interface HibpInfo {
  catalog: number;
  catalogAt: number | null;
  addresses: number;
  unchecked: number;
  breached: number;
  hasKey: boolean;
  plan: string | null;
  rpm: number | null;
}

export interface CheckResult {
  checked: number;
  breached: number;
  fresh: number;
  remaining: number;
  stopped: string | null;
}

export interface AliasDetail {
  alias: string;
  mark: "done" | null;
  messages: number;
  bytes: number;
  slEnabled: boolean | null;
  slNote: string | null;
  aliasService: AliasServiceKind | null;
  breaches: BreachInfo[];
  breachCheckedAt: number | null;
  alerts: LeakAlert[];
  services: Pair[];
}

export interface MessageRow {
  id: number;
  subject: string;
  fromName: string;
  fromAddr: string;
  alias: string;
  date: number;
  folder: string;
  seen: boolean;
  size: number;
}

/** One email opened to look at. Read on demand, never stored. */
export interface MessagePreview {
  subject: string;
  from: string;
  to: string;
  date: number;
  text: string;
  truncated: boolean;
  attachments: string[];
}

export interface Stats {
  messages: number;
  services: number;
  aliases: number;
  bytes: number;
}

/** Narrows a move to Trash to part of what the targets cover. */
export interface DeleteOptions {
  /** Only mail dated before this moment (seconds since 1970). */
  before?: number | null;
  /** Leave the newest N emails of each target. */
  keepNewest?: number | null;
  /** Leave mail from services marked "keep" alone. */
  spareKept?: boolean;
}

export interface DeletePreview {
  selected: number;
  bytes: number;
  total: number;
  /** Emails covered that come from services marked "keep". */
  spared: number;
}

/** A whole service, a whole alias, or one service on one alias. */
export interface Target {
  domain?: string | null;
  alias?: string | null;
}

export interface Progress {
  accountId: number;
  phase: "folders" | "folder" | "sync" | "sizes" | "delete" | "delete-wait" | "unsubscribe" | "aliases" | "update" | "switch" | "describe" | "aliasDelete" | "breaches";
  folder: string;
  done: number;
  total: number;
}

export interface UnsubscribeResult {
  domain: string;
  alias: string;
  status: "done" | "sent" | "open" | "none" | "failed";
  detail: string;
  url: string | null;
}

export type AliasServiceKind = "simplelogin" | "addy";

export interface SlInstance {
  id: number;
  kind: AliasServiceKind;
  name: string;
  baseUrl: string;
  lastSync?: number | null;
  aliases: number;
}

export interface UpdateInfo {
  version: string;
  notes: string;
}

/** Running totals of what the user has done with the app. */
export interface Activity {
  trashed: number;
  unsubscribed: number;
  linksOpened: number;
  aliasesOff: number;
  sendersBlocked: number;
  aliasesDeleted: number;
}
