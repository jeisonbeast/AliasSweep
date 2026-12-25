// Hide the console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use aliassweep_core::model::*;
use aliassweep_core::{actions, bridge, db, export, hibp, leaks, reader, simplelogin, sync, unsubscribe as unsub};
use std::path::PathBuf;
use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::UpdaterExt;

struct AppState {
    db_path: PathBuf,
    /// Tasks the window still has running or waiting. While this is above
    /// zero, closing the app asks first.
    pending: AtomicUsize,
    /// Tasks the user asked to stop, by the id the window gave them.
    stopped: Arc<Mutex<HashSet<u64>>>,
}

/// Builds the "should I stop?" question a long task asks between steps.
fn stopper(state: &State<'_, AppState>, task_id: Option<u64>) -> impl Fn() -> bool + Send + Sync + 'static {
    let stopped = state.stopped.clone();
    move || match task_id {
        Some(id) => stopped.lock().map(|set| set.contains(&id)).unwrap_or(false),
        None => false,
    }
}

type CmdResult<T> = Result<T, String>;

/// Mail and database work blocks, so it runs off the UI thread.
async fn run<T, F>(f: F) -> CmdResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> aliassweep_core::Result<T> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{e:#}"))
}

// ---------- secrets: the operating system keychain ----------

const KEYCHAIN_SERVICE: &str = "AliasSweep";

fn secret_entry(kind: &str, id: i64) -> aliassweep_core::Result<keyring::Entry> {
    Ok(keyring::Entry::new(KEYCHAIN_SERVICE, &format!("{kind}:{id}"))?)
}

fn get_secret(kind: &str, id: i64) -> aliassweep_core::Result<String> {
    secret_entry(kind, id)?.get_password().map_err(|e| {
        aliassweep_core::Error::msg(format!(
            "The saved password is missing from your system keychain ({e}). Open the account and enter it again."
        ))
    })
}

fn set_secret(kind: &str, id: i64, value: &str) -> aliassweep_core::Result<()> {
    secret_entry(kind, id)?.set_password(value).map_err(|e| {
        aliassweep_core::Error::msg(format!("Couldn't save to your system keychain: {e}"))
    })
}

fn forget_secret(kind: &str, id: i64) {
    if let Ok(entry) = secret_entry(kind, id) {
        let _ = entry.delete_credential();
    }
}

fn account_password(id: i64) -> aliassweep_core::Result<String> {
    get_secret("account", id)
}

fn sl_key(id: i64) -> aliassweep_core::Result<String> {
    get_secret("simplelogin", id)
}

// ---------- accounts ----------

#[tauri::command]
async fn list_accounts(state: State<'_, AppState>) -> CmdResult<Vec<Account>> {
    let path = state.db_path.clone();
    run(move || db::list_accounts(&db::connect(&path)?)).await
}

/// Verifies the sign-in before anything is saved. `password` may be omitted
/// when editing an account to keep the stored one.
#[tauri::command]
async fn save_account(state: State<'_, AppState>, account: Account, password: Option<String>) -> CmdResult<i64> {
    let path = state.db_path.clone();
    run(move || {
        let password = match password.filter(|p| !p.is_empty()) {
            Some(p) => p,
            None if account.id != 0 => account_password(account.id)?,
            None => return Err(aliassweep_core::Error::msg("Enter the password for this account.")),
        };
        sync::test_connection(&account, &password)?;
        let conn = db::connect(&path)?;
        let id = db::save_account(&conn, &account)?;
        set_secret("account", id, &password)?;
        Ok(id)
    })
    .await
}

#[tauri::command]
async fn delete_account(state: State<'_, AppState>, account_id: i64) -> CmdResult<()> {
    let path = state.db_path.clone();
    run(move || {
        db::delete_account(&db::connect(&path)?, account_id)?;
        forget_secret("account", account_id);
        Ok(())
    })
    .await
}

#[tauri::command]
async fn list_folders(state: State<'_, AppState>, account_id: i64) -> CmdResult<Vec<Folder>> {
    let path = state.db_path.clone();
    run(move || db::list_folders(&db::connect(&path)?, account_id)).await
}

#[tauri::command]
async fn set_folder_enabled(state: State<'_, AppState>, folder_id: i64, enabled: bool) -> CmdResult<()> {
    let path = state.db_path.clone();
    run(move || db::set_folder_enabled(&db::connect(&path)?, folder_id, enabled)).await
}

#[tauri::command]
async fn sync_account(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: i64,
    task_id: Option<u64>,
    from_scratch: Option<bool>,
) -> CmdResult<sync::SyncSummary> {
    let path = state.db_path.clone();
    let stop = stopper(&state, task_id);
    run(move || {
        let mut conn = db::connect(&path)?;
        let account = db::get_account(&conn, account_id)?;
        let password = account_password(account_id)?;
        if from_scratch == Some(true) {
            // Forget what was read before, so every message is read again with today's rules.
            sync::forget_mail(&conn, account_id)?;
        }
        sync::sync_account(
            &mut conn,
            &account,
            &password,
            &|p| {
                let _ = app.emit("progress", p);
            },
            &stop,
        )
    })
    .await
}

/// Asks a running task to stop at its next safe point.
#[tauri::command]
async fn cancel_task(state: State<'_, AppState>, task_id: u64) -> CmdResult<()> {
    if let Ok(mut set) = state.stopped.lock() {
        set.insert(task_id);
    }
    Ok(())
}

// ---------- browsing ----------

#[tauri::command]
async fn stats(state: State<'_, AppState>, account_id: Option<i64>) -> CmdResult<Stats> {
    let path = state.db_path.clone();
    run(move || db::stats(&db::connect(&path)?, account_id)).await
}

#[tauri::command]
async fn activity(state: State<'_, AppState>) -> CmdResult<Activity> {
    let path = state.db_path.clone();
    run(move || db::activity(&db::connect(&path)?)).await
}

#[tauri::command]
async fn list_services(state: State<'_, AppState>, account_id: Option<i64>, search: String) -> CmdResult<Vec<ServiceSummary>> {
    let path = state.db_path.clone();
    run(move || db::list_services(&db::connect(&path)?, account_id, &search)).await
}

#[tauri::command]
async fn service_detail(state: State<'_, AppState>, account_id: Option<i64>, domain: String) -> CmdResult<ServiceDetail> {
    let path = state.db_path.clone();
    run(move || db::service_detail(&db::connect(&path)?, account_id, &domain)).await
}

#[tauri::command]
async fn list_messages(
    state: State<'_, AppState>,
    account_id: Option<i64>,
    domain: Option<String>,
    alias: Option<String>,
    oldest_first: Option<bool>,
) -> CmdResult<Vec<MessageRow>> {
    let path = state.db_path.clone();
    let oldest = oldest_first.unwrap_or(false);
    run(move || db::list_messages(&db::connect(&path)?, account_id, domain.as_deref(), alias.as_deref(), 500, oldest)).await
}

#[tauri::command]
async fn list_aliases(state: State<'_, AppState>, account_id: Option<i64>, search: String) -> CmdResult<Vec<AliasSummary>> {
    let path = state.db_path.clone();
    run(move || db::list_aliases(&db::connect(&path)?, account_id, &search)).await
}

#[tauri::command]
async fn alias_detail(state: State<'_, AppState>, account_id: Option<i64>, alias: String) -> CmdResult<AliasDetail> {
    let path = state.db_path.clone();
    run(move || db::alias_detail(&db::connect(&path)?, account_id, &alias)).await
}

// ---------- organising services ----------

#[tauri::command]
async fn set_mark(state: State<'_, AppState>, services: Vec<String>, mark: Option<String>) -> CmdResult<()> {
    let path = state.db_path.clone();
    run(move || db::set_mark(&db::connect(&path)?, &services, mark.as_deref())).await
}

#[tauri::command]
async fn set_alias_mark(state: State<'_, AppState>, aliases: Vec<String>, mark: Option<String>) -> CmdResult<()> {
    let path = state.db_path.clone();
    run(move || db::set_alias_mark(&db::connect(&path)?, &aliases, mark.as_deref())).await
}

#[tauri::command]
async fn rename_service(state: State<'_, AppState>, service: String, name: String) -> CmdResult<()> {
    let path = state.db_path.clone();
    run(move || db::rename_service(&db::connect(&path)?, &service, &name)).await
}

#[tauri::command]
async fn merge_services(
    state: State<'_, AppState>,
    sources: Vec<String>,
    target: String,
    name: Option<String>,
) -> CmdResult<()> {
    let path = state.db_path.clone();
    run(move || db::merge_services(&mut db::connect(&path)?, &sources, &target, name.as_deref())).await
}

#[tauri::command]
async fn separate_service(state: State<'_, AppState>, source: String) -> CmdResult<()> {
    let path = state.db_path.clone();
    run(move || db::separate_service(&db::connect(&path)?, &source)).await
}

#[tauri::command]
async fn split_domain(state: State<'_, AppState>, domain: String, on: bool) -> CmdResult<()> {
    let path = state.db_path.clone();
    run(move || db::split_domain(&mut db::connect(&path)?, &domain, on)).await
}

// ---------- actions ----------

#[tauri::command]
async fn delete_mail(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: Option<i64>,
    targets: Vec<Target>,
    message_ids: Vec<i64>,
    options: Option<DeleteOptions>,
    task_id: Option<u64>,
) -> CmdResult<u64> {
    let path = state.db_path.clone();
    let stop = stopper(&state, task_id);
    let options = options.unwrap_or_default();
    run(move || {
        let mut conn = db::connect(&path)?;
        // How many connections to use is the user's choice in Settings.
        let connections = db::get_setting(&conn, "move_connections")?
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(actions::DEFAULT_WORKERS);
        // Starting Proton Mail Bridge again when it gets stuck is something the user switches on.
        let restart_bridge = db::get_setting(&conn, "restart_bridge")?.as_deref() == Some("1");
        let restart: &(dyn Fn() -> aliassweep_core::Result<()> + Sync) = &bridge::restart;
        actions::delete(
            &mut conn,
            account_id,
            &targets,
            &message_ids,
            &options,
            &account_password,
            &|p| {
                let _ = app.emit("progress", p);
            },
            &stop,
            connections,
            restart_bridge.then_some(restart),
        )
    })
    .await
}

/// Works out what a move to Trash would do, so the confirmation can say so.
#[tauri::command]
async fn preview_delete(
    state: State<'_, AppState>,
    account_id: Option<i64>,
    targets: Vec<Target>,
    options: Option<DeleteOptions>,
) -> CmdResult<DeletePreview> {
    let path = state.db_path.clone();
    run(move || actions::preview(&db::connect(&path)?, account_id, &targets, &options.unwrap_or_default())).await
}

/// Reads one email's text from its mailbox, to look at before deciding. Not stored.
#[tauri::command]
async fn read_message(state: State<'_, AppState>, id: i64) -> CmdResult<MessagePreview> {
    let path = state.db_path.clone();
    run(move || reader::read_message(&db::connect(&path)?, id, &account_password)).await
}

/// Saves the list of services and aliases as a spreadsheet file in the
/// Downloads folder and returns where it went.
#[tauri::command]
async fn export_csv(app: AppHandle, state: State<'_, AppState>, account_id: Option<i64>) -> CmdResult<String> {
    let path = state.db_path.clone();
    let folder = app.path().download_dir().map_err(|e| format!("Couldn't find your Downloads folder: {e}"))?;
    run(move || {
        let csv = export::csv(&db::connect(&path)?, account_id)?;
        let day = export::date(aliassweep_core::now());
        // Never write over an earlier export.
        let mut file = folder.join(format!("AliasSweep export {day}.csv"));
        let mut n = 2;
        while file.exists() {
            file = folder.join(format!("AliasSweep export {day} ({n}).csv"));
            n += 1;
        }
        // The leading mark tells spreadsheet apps the text is UTF-8.
        std::fs::write(&file, format!("\u{FEFF}{csv}"))?;
        Ok(file.to_string_lossy().into_owned())
    })
    .await
}

/// Opens the folder an export was saved in. Only for files in Downloads.
#[tauri::command]
async fn show_export(app: AppHandle, path: String) -> CmdResult<()> {
    let folder = app.path().download_dir().map_err(|e| e.to_string())?;
    let file = PathBuf::from(&path);
    if file.parent() != Some(folder.as_path()) || file.extension().and_then(|e| e.to_str()) != Some("csv") {
        return Err("That isn't an AliasSweep export.".into());
    }
    open::that(folder).map_err(|e| e.to_string())
}

#[tauri::command]
async fn unsubscribe(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: Option<i64>,
    targets: Vec<Target>,
    task_id: Option<u64>,
) -> CmdResult<Vec<UnsubscribeResult>> {
    let path = state.db_path.clone();
    let stop = stopper(&state, task_id);
    run(move || {
        let conn = db::connect(&path)?;
        unsub::unsubscribe(
            &conn,
            account_id,
            &targets,
            &account_password,
            &|done, total| {
                let _ = app.emit(
                    "progress",
                    Progress { account_id: 0, phase: "unsubscribe".into(), folder: String::new(), done, total },
                );
            },
            &stop,
        )
    })
    .await
}

/// Opens an unsubscribe page in the default browser. Web links only.
#[tauri::command]
async fn open_url(url: String) -> CmdResult<()> {
    let lower = url.to_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return Err("Only web links can be opened.".into());
    }
    open::that(url).map_err(|e| e.to_string())
}

// ---------- SimpleLogin ----------

#[tauri::command]
async fn sl_list(state: State<'_, AppState>) -> CmdResult<Vec<SlInstance>> {
    let path = state.db_path.clone();
    run(move || simplelogin::list_instances(&db::connect(&path)?)).await
}

#[tauri::command]
async fn sl_save(state: State<'_, AppState>, instance: SlInstance, api_key: Option<String>) -> CmdResult<i64> {
    let path = state.db_path.clone();
    run(move || {
        let key = match api_key.filter(|k| !k.is_empty()) {
            Some(k) => k,
            None if instance.id != 0 => sl_key(instance.id)?,
            None => return Err(aliassweep_core::Error::msg("Paste an API key from your alias service.")),
        };
        simplelogin::check_key(&instance.kind, &instance.base_url, &key)?;
        let id = simplelogin::save_instance(&db::connect(&path)?, &instance)?;
        set_secret("simplelogin", id, &key)?;
        Ok(id)
    })
    .await
}

#[tauri::command]
async fn sl_delete(state: State<'_, AppState>, instance_id: i64) -> CmdResult<()> {
    let path = state.db_path.clone();
    run(move || {
        simplelogin::delete_instance(&db::connect(&path)?, instance_id)?;
        forget_secret("simplelogin", instance_id);
        Ok(())
    })
    .await
}

#[tauri::command]
async fn sl_sync(app: AppHandle, state: State<'_, AppState>, instance_id: i64, task_id: Option<u64>) -> CmdResult<u64> {
    let path = state.db_path.clone();
    let stop = stopper(&state, task_id);
    run(move || {
        let mut conn = db::connect(&path)?;
        let key = sl_key(instance_id)?;
        simplelogin::sync_aliases(
            &mut conn,
            instance_id,
            &key,
            &|done, total| {
                let _ = app.emit(
                    "progress",
                    Progress { account_id: 0, phase: "aliases".into(), folder: String::new(), done, total },
                );
            },
            &stop,
        )
    })
    .await
}

#[tauri::command]
async fn sl_set_alias(state: State<'_, AppState>, email: String, enabled: bool) -> CmdResult<bool> {
    let path = state.db_path.clone();
    run(move || simplelogin::set_alias_enabled(&db::connect(&path)?, &email, enabled, &sl_key)).await
}

/// Aliases a linked alias service lists that no scanned mail was sent to.
#[tauri::command]
async fn list_unused_aliases(state: State<'_, AppState>, search: String) -> CmdResult<Vec<AliasSummary>> {
    let path = state.db_path.clone();
    run(move || db::list_unused_aliases(&db::connect(&path)?, &search)).await
}

/// Deletes aliases at their alias service.
#[tauri::command]
async fn sl_delete_aliases(
    app: AppHandle,
    state: State<'_, AppState>,
    emails: Vec<String>,
    task_id: Option<u64>,
) -> CmdResult<simplelogin::SwitchResult> {
    let path = state.db_path.clone();
    let stop = stopper(&state, task_id);
    run(move || {
        simplelogin::delete_aliases(
            &db::connect(&path)?,
            &emails,
            &sl_key,
            &|done, total| {
                let _ = app.emit(
                    "progress",
                    Progress { account_id: 0, phase: "aliasDelete".into(), folder: String::new(), done, total },
                );
            },
            &stop,
        )
    })
    .await
}

// ---------- leaked aliases and breaches ----------

/// Clears the "new sender" alerts on these aliases.
#[tauri::command]
async fn dismiss_leaks(state: State<'_, AppState>, aliases: Vec<String>) -> CmdResult<()> {
    let path = state.db_path.clone();
    run(move || leaks::dismiss(&db::connect(&path)?, &aliases)).await
}

/// The Have I Been Pwned key lives in the system keychain, like every other secret.
fn hibp_key() -> aliassweep_core::Result<String> {
    secret_entry("hibp", 0)?
        .get_password()
        .map_err(|_| aliassweep_core::Error::msg("Add your Have I Been Pwned API key first."))
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct HibpInfo {
    #[serde(flatten)]
    status: hibp::Status,
    has_key: bool,
    /// The plan's name and searches per minute, as last read from the service.
    plan: Option<String>,
    rpm: Option<u32>,
}

#[tauri::command]
async fn hibp_status(state: State<'_, AppState>) -> CmdResult<HibpInfo> {
    let path = state.db_path.clone();
    run(move || {
        let conn = db::connect(&path)?;
        let has_key = hibp_key().is_ok();
        Ok(HibpInfo {
            status: hibp::status(&conn)?,
            has_key,
            plan: db::get_setting(&conn, "hibp_plan")?.filter(|p| has_key && !p.is_empty()),
            rpm: db::get_setting(&conn, "hibp_rpm")?.and_then(|v| v.parse().ok()).filter(|_| has_key),
        })
    })
    .await
}

/// Checks the key with the service, then keeps it.
#[tauri::command]
async fn hibp_save_key(state: State<'_, AppState>, key: String) -> CmdResult<hibp::Plan> {
    let path = state.db_path.clone();
    run(move || {
        let key = key.trim().to_string();
        if key.is_empty() {
            return Err(aliassweep_core::Error::msg("Paste your Have I Been Pwned API key."));
        }
        let plan = hibp::plan(hibp::API, &key)?;
        set_secret("hibp", 0, &key)?;
        let conn = db::connect(&path)?;
        db::set_setting(&conn, "hibp_plan", &plan.name)?;
        db::set_setting(&conn, "hibp_rpm", &plan.rpm.to_string())?;
        Ok(plan)
    })
    .await
}

#[tauri::command]
async fn hibp_forget_key(state: State<'_, AppState>) -> CmdResult<()> {
    let path = state.db_path.clone();
    run(move || {
        forget_secret("hibp", 0);
        let conn = db::connect(&path)?;
        db::set_setting(&conn, "hibp_plan", "")?;
        db::set_setting(&conn, "hibp_rpm", "")?;
        Ok(())
    })
    .await
}

/// Downloads the public list of breaches. Nothing about the user is sent.
#[tauri::command]
async fn hibp_refresh(state: State<'_, AppState>) -> CmdResult<u64> {
    let path = state.db_path.clone();
    run(move || hibp::refresh_catalog(&mut db::connect(&path)?, hibp::API)).await
}

/// Asks about the given addresses, or every known one, at the plan's pace.
#[tauri::command]
async fn hibp_check(
    app: AppHandle,
    state: State<'_, AppState>,
    emails: Option<Vec<String>>,
    force: Option<bool>,
    task_id: Option<u64>,
) -> CmdResult<hibp::CheckResult> {
    let path = state.db_path.clone();
    let stop = stopper(&state, task_id);
    run(move || {
        let key = hibp_key()?;
        hibp::check_addresses(
            &mut db::connect(&path)?,
            hibp::API,
            &key,
            emails.as_deref(),
            force.unwrap_or(false),
            None,
            &|done, total| {
                let _ = app.emit(
                    "progress",
                    Progress { account_id: 0, phase: "breaches".into(), folder: String::new(), done, total },
                );
            },
            &stop,
        )
    })
    .await
}

// ---------- updates from GitHub releases ----------

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateInfo {
    version: String,
    notes: String,
}

#[tauri::command]
async fn app_version(app: AppHandle) -> CmdResult<String> {
    Ok(app.package_info().version.to_string())
}

const STABLE_FEED: &str = "https://github.com/jeisonbeast/AliasSweep/releases/latest/download/latest.json";
/// A fixed release whose update file always describes the newest build, beta or not.
const BETA_FEED: &str = "https://github.com/jeisonbeast/AliasSweep/releases/download/channel-beta/latest.json";

/// The updater for the channel the user chose. Beta falls back to the stable
/// feed if the beta one can't be read.
fn updater_for(app: &AppHandle) -> CmdResult<tauri_plugin_updater::Updater> {
    let path = app.state::<AppState>().db_path.clone();
    let channel = db::connect(&path)
        .and_then(|c| db::get_setting(&c, "update_channel"))
        .ok()
        .flatten()
        .unwrap_or_default();
    let mut builder = app.updater_builder();
    if channel == "beta" {
        let feeds = [BETA_FEED, STABLE_FEED].iter().filter_map(|u| u.parse().ok()).collect();
        builder = builder.endpoints(feeds).map_err(|e| e.to_string())?;
    }
    builder.build().map_err(|e| e.to_string())
}

/// Asks the project's GitHub releases whether a newer version exists.
#[tauri::command]
async fn check_update(app: AppHandle) -> CmdResult<Option<UpdateInfo>> {
    let update = updater_for(&app)?
        .check()
        .await
        .map_err(|e| format!("Couldn't check GitHub for a new version: {e}"))?;
    Ok(update.map(|u| UpdateInfo { version: u.version.clone(), notes: u.body.clone().unwrap_or_default() }))
}

/// Downloads the new version, checks its signature, installs it and restarts.
#[tauri::command]
async fn install_update(app: AppHandle) -> CmdResult<()> {
    let update = updater_for(&app)?
        .check()
        .await
        .map_err(|e| format!("Couldn't check GitHub for a new version: {e}"))?
        .ok_or_else(|| "You already have the latest version.".to_string())?;
    let handle = app.clone();
    let mut done: u64 = 0;
    let mut reported: u64 = 0;
    update
        .download_and_install(
            move |chunk, total| {
                done += chunk as u64;
                // Report roughly every 200 KB so the progress bar moves without flooding the window.
                if done - reported >= 200_000 || Some(done) == total {
                    reported = done;
                    let _ = handle.emit(
                        "progress",
                        Progress { account_id: 0, phase: "update".into(), folder: String::new(), done, total: total.unwrap_or(0) },
                    );
                }
            },
            || {},
        )
        .await
        .map_err(|e| format!("The update couldn't be installed: {e}"))?;
    app.restart()
}

// ---------- settings ----------

const SETTING_KEYS: [&str; 5] = ["update_channel", "auto_scan", "hide_stats", "move_connections", "restart_bridge"];

#[tauri::command]
async fn get_settings(state: State<'_, AppState>) -> CmdResult<std::collections::HashMap<String, String>> {
    let path = state.db_path.clone();
    run(move || {
        let conn = db::connect(&path)?;
        let mut out = std::collections::HashMap::new();
        for key in SETTING_KEYS {
            if let Some(value) = db::get_setting(&conn, key)? {
                out.insert(key.to_string(), value);
            }
        }
        Ok(out)
    })
    .await
}

#[tauri::command]
async fn set_setting(state: State<'_, AppState>, key: String, value: String) -> CmdResult<()> {
    if !SETTING_KEYS.contains(&key.as_str()) {
        return Err("Unknown setting.".into());
    }
    let path = state.db_path.clone();
    run(move || db::set_setting(&db::connect(&path)?, &key, &value)).await
}

/// Turns on or off every linked alias the targets cover.
#[tauri::command]
async fn sl_set_aliases(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: Option<i64>,
    targets: Vec<Target>,
    enabled: bool,
    task_id: Option<u64>,
) -> CmdResult<simplelogin::SwitchResult> {
    let path = state.db_path.clone();
    let stop = stopper(&state, task_id);
    run(move || {
        simplelogin::set_aliases_enabled(
            &db::connect(&path)?,
            account_id,
            &targets,
            enabled,
            &sl_key,
            &|done, total| {
                let _ = app.emit(
                    "progress",
                    Progress { account_id: 0, phase: "switch".into(), folder: String::new(), done, total },
                );
            },
            &stop,
        )
    })
    .await
}

/// Sets or clears one alias's description at its alias service.
#[tauri::command]
async fn sl_set_note(state: State<'_, AppState>, email: String, note: String) -> CmdResult<()> {
    let path = state.db_path.clone();
    run(move || simplelogin::set_alias_note(&db::connect(&path)?, &email, &note, &sl_key)).await
}

/// Describes every linked alias the targets cover, after the service that writes to it.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn sl_describe_aliases(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: Option<i64>,
    targets: Vec<Target>,
    style: String,
    custom: String,
    only_empty: bool,
    task_id: Option<u64>,
) -> CmdResult<simplelogin::SwitchResult> {
    let path = state.db_path.clone();
    let stop = stopper(&state, task_id);
    run(move || {
        simplelogin::describe_aliases(
            &db::connect(&path)?,
            account_id,
            &targets,
            &style,
            &custom,
            only_empty,
            &sl_key,
            &|done, total| {
                let _ = app.emit(
                    "progress",
                    Progress { account_id: 0, phase: "describe".into(), folder: String::new(), done, total },
                );
            },
            &stop,
        )
    })
    .await
}

#[tauri::command]
async fn sl_block_sender(state: State<'_, AppState>, service: String, alias: String, blocked: bool) -> CmdResult<u64> {
    let path = state.db_path.clone();
    run(move || simplelogin::set_sender_blocked(&db::connect(&path)?, &service, &alias, blocked, &sl_key)).await
}

// ---------- closing while work is unfinished ----------

/// The window reports how many tasks are running or waiting.
#[tauri::command]
async fn set_pending(state: State<'_, AppState>, count: usize) -> CmdResult<()> {
    state.pending.store(count, Ordering::Relaxed);
    Ok(())
}

/// Closes the app for good, after the user confirmed it.
#[tauri::command]
async fn quit(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    state.pending.store(0, Ordering::Relaxed);
    app.exit(0);
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let db_path = dir.join("aliassweep.sqlite");
            db::open(&db_path).map_err(|e| e.to_string())?;
            app.manage(AppState { db_path, pending: AtomicUsize::new(0), stopped: Default::default() });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_accounts,
            save_account,
            delete_account,
            list_folders,
            set_folder_enabled,
            sync_account,
            cancel_task,
            stats,
            activity,
            list_services,
            service_detail,
            list_messages,
            delete_mail,
            unsubscribe,
            open_url,
            sl_list,
            sl_save,
            sl_delete,
            sl_sync,
            sl_set_alias,
            sl_block_sender,
            sl_set_note,
            sl_describe_aliases,
            sl_set_aliases,
            list_aliases,
            list_unused_aliases,
            dismiss_leaks,
            hibp_status,
            hibp_save_key,
            hibp_forget_key,
            hibp_refresh,
            hibp_check,
            sl_delete_aliases,
            preview_delete,
            read_message,
            export_csv,
            show_export,
            alias_detail,
            set_mark,
            set_alias_mark,
            rename_service,
            merge_services,
            separate_service,
            split_domain,
            app_version,
            check_update,
            install_update,
            get_settings,
            set_setting,
            set_pending,
            quit
        ])
        // Closing the window with tasks unfinished: hold the window open and
        // let it ask the user first.
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let pending = window.state::<AppState>().pending.load(Ordering::Relaxed);
                if pending > 0 {
                    api.prevent_close();
                    let _ = window.emit("close-blocked", pending);
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("AliasSweep failed to start")
        // The same check for quitting the whole app (Cmd+Q on a Mac).
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
                let pending = app.state::<AppState>().pending.load(Ordering::Relaxed);
                if code.is_none() && pending > 0 {
                    api.prevent_exit();
                    let _ = app.emit("close-blocked", pending);
                }
            }
        });
}
