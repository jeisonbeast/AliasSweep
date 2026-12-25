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
}

export interface AliasDetail {
  alias: string;
  mark: "done" | null;
  messages: number;
  bytes: number;
  slEnabled: boolean | null;
  slNote: string | null;
  aliasService: AliasServiceKind | null;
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
  phase: "folders" | "folder" | "sync" | "sizes" | "delete" | "unsubscribe" | "aliases" | "update" | "switch" | "describe" | "aliasDelete";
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
