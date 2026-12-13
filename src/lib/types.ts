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

export interface ServiceSummary {
  domain: string;
  name: string;
  messages: number;
  aliases: number;
  lastDate: number;
  canUnsubscribe: boolean;
  unsubscribedAliases: number;
}

export interface AliasSummary {
  alias: string;
  messages: number;
  lastDate: number;
  viaSimplelogin: boolean;
  canUnsubscribe: boolean;
  unsubscribedAt: number | null;
  unsubscribeStatus: string | null;
  slEnabled: boolean | null;
  slNote: string | null;
}

export interface ServiceDetail {
  domain: string;
  name: string;
  messages: number;
  senders: string[];
  aliases: AliasSummary[];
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
}

export interface Stats {
  messages: number;
  services: number;
  aliases: number;
}

export interface Target {
  domain: string;
  alias?: string | null;
}

export interface Progress {
  accountId: number;
  phase: "folders" | "sync" | "delete" | "unsubscribe" | "aliases" | "update";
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

export interface SlInstance {
  id: number;
  name: string;
  baseUrl: string;
  lastSync?: number | null;
  aliases: number;
}

export interface UpdateInfo {
  version: string;
  notes: string;
}
