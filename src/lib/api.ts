import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { mock } from "./mock";
import type {
  Account, Folder, MessageRow, Progress, ServiceDetail, ServiceSummary,
  SlInstance, Stats, Target, UnsubscribeResult, UpdateInfo,
} from "./types";

/** True inside the desktop app; false when the UI runs in a plain browser with sample data. */
export const isDesktop = "__TAURI_INTERNALS__" in window;

function call<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  return isDesktop ? invoke<T>(cmd, args) : (mock[cmd](args) as Promise<T>);
}

export const api = {
  listAccounts: () => call<Account[]>("list_accounts"),
  saveAccount: (account: Account, password: string | null) => call<number>("save_account", { account, password }),
  deleteAccount: (accountId: number) => call<void>("delete_account", { accountId }),
  listFolders: (accountId: number) => call<Folder[]>("list_folders", { accountId }),
  setFolderEnabled: (folderId: number, enabled: boolean) => call<void>("set_folder_enabled", { folderId, enabled }),
  syncAccount: (accountId: number) => call<{ added: number; removed: number }>("sync_account", { accountId }),
  stats: (accountId: number | null) => call<Stats>("stats", { accountId }),
  listServices: (accountId: number | null, search: string) =>
    call<ServiceSummary[]>("list_services", { accountId, search }),
  serviceDetail: (accountId: number | null, domain: string) =>
    call<ServiceDetail>("service_detail", { accountId, domain }),
  listMessages: (accountId: number | null, domain: string, alias: string | null) =>
    call<MessageRow[]>("list_messages", { accountId, domain, alias }),
  deleteMail: (accountId: number | null, targets: Target[], messageIds: number[] = []) =>
    call<number>("delete_mail", { accountId, targets, messageIds }),
  unsubscribe: (accountId: number | null, targets: Target[]) =>
    call<UnsubscribeResult[]>("unsubscribe", { accountId, targets }),
  openUrl: (url: string) => call<void>("open_url", { url }),
  slList: () => call<SlInstance[]>("sl_list"),
  slSave: (instance: SlInstance, apiKey: string | null) => call<number>("sl_save", { instance, apiKey }),
  slDelete: (instanceId: number) => call<void>("sl_delete", { instanceId }),
  slSync: (instanceId: number) => call<number>("sl_sync", { instanceId }),
  slSetAlias: (email: string, enabled: boolean) => call<boolean>("sl_set_alias", { email, enabled }),
  appVersion: () => call<string>("app_version"),
  checkUpdate: () => call<UpdateInfo | null>("check_update"),
  installUpdate: () => call<void>("install_update"),
};

export function onProgress(handler: (p: Progress) => void): () => void {
  if (!isDesktop) return () => {};
  const unlisten = listen<Progress>("progress", (e) => handler(e.payload));
  return () => { unlisten.then((f) => f()); };
}

export const RELEASES_URL = "https://github.com/jeisonbeast/AliasSweep/releases/latest";

export const errorText = (e: unknown) => (typeof e === "string" ? e : e instanceof Error ? e.message : String(e));
