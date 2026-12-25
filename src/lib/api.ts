import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { listeners, mock } from "./mock";
import type {
  CheckResult, HibpInfo,
  Account, Activity, AliasDetail, AliasSummary, DeleteOptions, DeletePreview, Folder, Mark, MessagePreview, MessageRow,
  Progress, ServiceDetail, ServiceSummary, SlInstance, Stats, SwitchResult, Target, UnsubscribeResult, UpdateInfo,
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
  syncAccount: (accountId: number, taskId: number, fromScratch = false) =>
    call<{ added: number; removed: number; skipped: string[]; leaks: number }>("sync_account", { accountId, taskId, fromScratch }),
  /** Asks the running task to stop at its next safe point. */
  cancelTask: (taskId: number) => call<void>("cancel_task", { taskId }),
  stats: (accountId: number | null) => call<Stats>("stats", { accountId }),
  activity: () => call<Activity>("activity"),
  listServices: (accountId: number | null, search: string) =>
    call<ServiceSummary[]>("list_services", { accountId, search }),
  serviceDetail: (accountId: number | null, domain: string) =>
    call<ServiceDetail>("service_detail", { accountId, domain }),
  listMessages: (accountId: number | null, domain: string | null, alias: string | null, oldestFirst = false) =>
    call<MessageRow[]>("list_messages", { accountId, domain, alias, oldestFirst }),
  listAliases: (accountId: number | null, search: string) =>
    call<AliasSummary[]>("list_aliases", { accountId, search }),
  aliasDetail: (accountId: number | null, alias: string) =>
    call<AliasDetail>("alias_detail", { accountId, alias }),
  setMark: (services: string[], mark: Mark) => call<void>("set_mark", { services, mark }),
  setAliasMark: (aliases: string[], mark: "done" | null) => call<void>("set_alias_mark", { aliases, mark }),
  renameService: (service: string, name: string) => call<void>("rename_service", { service, name }),
  mergeServices: (sources: string[], target: string, name: string | null) =>
    call<void>("merge_services", { sources, target, name }),
  separateService: (source: string) => call<void>("separate_service", { source }),
  splitDomain: (domain: string, on: boolean) => call<void>("split_domain", { domain, on }),
  slSetAliases: (accountId: number | null, targets: Target[], enabled: boolean, taskId: number) =>
    call<SwitchResult>("sl_set_aliases", { accountId, targets, enabled, taskId }),
  slSetNote: (email: string, note: string) => call<void>("sl_set_note", { email, note }),
  slDescribeAliases: (
    accountId: number | null, targets: Target[], style: "name" | "website" | "custom", custom: string,
    onlyEmpty: boolean, taskId: number,
  ) => call<SwitchResult>("sl_describe_aliases", { accountId, targets, style, custom, onlyEmpty, taskId }),
  slBlockSender: (service: string, alias: string, blocked: boolean) =>
    call<number>("sl_block_sender", { service, alias, blocked }),
  deleteMail: (accountId: number | null, targets: Target[], messageIds: number[], taskId: number, options: DeleteOptions = {}) =>
    call<number>("delete_mail", { accountId, targets, messageIds, taskId, options }),
  /** What a move to Trash would do with these options, without doing it. */
  previewDelete: (accountId: number | null, targets: Target[], options: DeleteOptions) =>
    call<DeletePreview>("preview_delete", { accountId, targets, options }),
  /** Reads one email's text from the mailbox. Nothing is stored. */
  readMessage: (id: number) => call<MessagePreview>("read_message", { id }),
  /** Aliases the alias services list that no scanned mail was sent to. */
  listUnusedAliases: (search: string) => call<AliasSummary[]>("list_unused_aliases", { search }),
  slDeleteAliases: (emails: string[], taskId: number) => call<SwitchResult>("sl_delete_aliases", { emails, taskId }),
  /** Saves a spreadsheet of services and aliases; resolves to where it went. */
  exportCsv: (accountId: number | null) => call<string>("export_csv", { accountId }),
  showExport: (path: string) => call<void>("show_export", { path }),
  /** Clears the "new sender" alerts on these aliases. */
  dismissLeaks: (aliases: string[]) => call<void>("dismiss_leaks", { aliases }),
  hibpStatus: () => call<HibpInfo>("hibp_status"),
  hibpSaveKey: (key: string) => call<{ name: string; rpm: number }>("hibp_save_key", { key }),
  hibpForgetKey: () => call<void>("hibp_forget_key"),
  /** Downloads the public list of breaches. */
  hibpRefresh: () => call<number>("hibp_refresh"),
  /** Asks about these addresses, or every known one when `emails` is null. */
  hibpCheck: (emails: string[] | null, force: boolean, taskId: number) =>
    call<CheckResult>("hibp_check", { emails, force, taskId }),
  unsubscribe: (accountId: number | null, targets: Target[], taskId: number) =>
    call<UnsubscribeResult[]>("unsubscribe", { accountId, targets, taskId }),
  openUrl: (url: string) => call<void>("open_url", { url }),
  slList: () => call<SlInstance[]>("sl_list"),
  slSave: (instance: SlInstance, apiKey: string | null) => call<number>("sl_save", { instance, apiKey }),
  slDelete: (instanceId: number) => call<void>("sl_delete", { instanceId }),
  slSync: (instanceId: number, taskId: number) => call<number>("sl_sync", { instanceId, taskId }),
  slSetAlias: (email: string, enabled: boolean) => call<boolean>("sl_set_alias", { email, enabled }),
  getSettings: () => call<Record<string, string>>("get_settings"),
  setSetting: (key: string, value: string) => call<void>("set_setting", { key, value }),
  setPending: (count: number) => call<void>("set_pending", { count }),
  quit: () => call<void>("quit"),
  appVersion: () => call<string>("app_version"),
  checkUpdate: () => call<UpdateInfo | null>("check_update"),
  installUpdate: () => call<void>("install_update"),
};

export function onProgress(handler: (p: Progress) => void): () => void {
  if (!isDesktop) {
    listeners.add(handler);
    return () => { listeners.delete(handler); };
  }
  const unlisten = listen<Progress>("progress", (e) => handler(e.payload));
  return () => { unlisten.then((f) => f()); };
}

/** Fires when the user tried to close the app while tasks were unfinished. */
export function onCloseBlocked(handler: () => void): () => void {
  if (!isDesktop) return () => {};
  const unlisten = listen("close-blocked", () => handler());
  return () => { unlisten.then((f) => f()); };
}

export const RELEASES_URL = "https://github.com/jeisonbeast/AliasSweep/releases/latest";

export const errorText = (e: unknown) => (typeof e === "string" ? e : e instanceof Error ? e.message : String(e));
