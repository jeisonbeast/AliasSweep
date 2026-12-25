//! Deleting mail. "Delete" always means "move to the account's Trash folder",
//! so anything removed by mistake can still be recovered in the mail app.

use crate::imap_client::{self, uid_sets, MailSession};
use crate::model::{Account, DeleteOptions, DeletePreview, Progress, Target};
use crate::{db, stop_if, Cancel};
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};

struct Row {
    id: i64,
    account_id: i64,
    folder: String,
    uid: u32,
}

/// Everything a target covers: ?1 service, ?2 alias, ?3 mailbox.
const COVERED: &str = "(?1 IS NULL OR m.service=?1) AND (?2 IS NULL OR m.alias=?2) AND (?3 IS NULL OR m.account_id=?3)";
/// The part of it the options leave to move: ?4 "before" date, ?5 spare kept
/// services, ?6 how many of the newest to leave. "Newest" is counted over the
/// whole target, so "keep the newest 5" keeps the same five however the rest
/// is narrowed. Mail with no readable date (0) is never counted as old.
const CHOSEN: &str = "(?4 IS NULL OR (m.date > 0 AND m.date < ?4)) \
    AND (?5 = 0 OR m.service NOT IN (SELECT service FROM service_marks WHERE mark='keep')) \
    AND (?6 IS NULL OR m.dedup_key NOT IN ( \
        SELECT x.dedup_key FROM messages x \
        WHERE (?1 IS NULL OR x.service=?1) AND (?2 IS NULL OR x.alias=?2) AND (?3 IS NULL OR x.account_id=?3) \
        GROUP BY x.dedup_key ORDER BY MAX(x.date) DESC LIMIT ?6))";

fn rows_for_target(conn: &Connection, account_id: Option<i64>, t: &Target, o: &DeleteOptions) -> Result<Vec<Row>> {
    let mut st = conn.prepare(&format!(
        "SELECT m.id, m.account_id, f.name, m.uid FROM messages m JOIN folders f ON f.id=m.folder_id \
         WHERE {COVERED} AND {CHOSEN}"
    ))?;
    let v = st
        .query_map(params![t.domain, t.alias, account_id, o.before, o.spare_kept, o.keep_newest], |r| {
            Ok(Row { id: r.get(0)?, account_id: r.get(1)?, folder: r.get(2)?, uid: r.get(3)? })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(v)
}

/// Says what a move to Trash would do with these options, without doing it.
pub fn preview(conn: &Connection, account_id: Option<i64>, targets: &[Target], o: &DeleteOptions) -> Result<DeletePreview> {
    let mut out = DeletePreview::default();
    let mut chosen = conn.prepare(&format!(
        "SELECT COUNT(DISTINCT m.dedup_key), COALESCE(SUM(m.size), 0) FROM messages m WHERE {COVERED} AND {CHOSEN}"
    ))?;
    let mut covered = conn.prepare(&format!("SELECT COUNT(DISTINCT m.dedup_key) FROM messages m WHERE {COVERED}"))?;
    let mut spared = conn.prepare(&format!(
        "SELECT COUNT(DISTINCT m.dedup_key) FROM messages m WHERE {COVERED} \
         AND m.service IN (SELECT service FROM service_marks WHERE mark='keep')"
    ))?;
    for t in targets {
        t.check()?;
        let (n, bytes): (i64, i64) = chosen
            .query_row(params![t.domain, t.alias, account_id, o.before, o.spare_kept, o.keep_newest], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        out.selected += n;
        out.bytes += bytes;
        out.total += covered.query_row(params![t.domain, t.alias, account_id], |r| r.get::<_, i64>(0))?;
        out.spared += spared.query_row(params![t.domain, t.alias, account_id], |r| r.get::<_, i64>(0))?;
    }
    Ok(out)
}

/// A message picked by hand, plus copies of the same message in other folders.
fn rows_for_id(conn: &Connection, id: i64) -> Result<Vec<Row>> {
    let mut st = conn.prepare(
        "SELECT m.id, m.account_id, f.name, m.uid FROM messages m JOIN folders f ON f.id=m.folder_id \
         WHERE m.dedup_key=(SELECT dedup_key FROM messages WHERE id=?1) \
           AND m.account_id=(SELECT account_id FROM messages WHERE id=?1)",
    )?;
    let v = st
        .query_map([id], |r| Ok(Row { id: r.get(0)?, account_id: r.get(1)?, folder: r.get(2)?, uid: r.get(3)? }))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(v)
}

/// How many connections move mail at the same time unless the user chooses
/// otherwise. Servers handle each connection separately, so several in parallel
/// finish a big job sooner than one.
pub const DEFAULT_WORKERS: usize = 3;
/// The most the app will open. Gmail allows 15 connections per account; Proton
/// Bridge sets no limit for an app like this one (its own code only caps Apple
/// Mail, at 60). Ten leaves room for the user's mail app.
pub const MAX_WORKERS: usize = 10;
/// A batch starts at this size and then grows or shrinks so each one takes a
/// few seconds: big enough to be efficient, small enough that the count moves.
const FIRST_BATCH: usize = 100;
const SMALLEST_BATCH: usize = 50;
const LARGEST_BATCH: usize = 1000;

/// How many times in a row one connection may drop before it gives up. A
/// connection that moved something since its last drop starts counting again.
const RECONNECTS: u32 = 2;

/// True for trouble with the connection itself (dropped, timed out), where
/// signing in again and repeating the batch is worth a try. A plain "no" from
/// the server would only be refused again.
fn connection_trouble(e: &anyhow::Error) -> bool {
    e.chain().any(|cause| {
        cause.downcast_ref::<std::io::Error>().is_some()
            || matches!(cause.downcast_ref::<imap::Error>(), Some(imap::Error::Io(_) | imap::Error::ConnectionLost))
    })
}

/// What a connection tells the thread that owns the database and the progress line.
enum Report {
    Moved(String, Vec<u32>),
    /// Something worth showing while nothing is moving, such as signing in again.
    Note(String),
    Failed(anyhow::Error),
}

struct Job<'a> {
    acc: &'a Account,
    password: &'a str,
    trash: &'a str,
    list: &'a Mutex<VecDeque<(String, u32)>>,
    report: mpsc::Sender<Report>,
    cancel: Cancel<'a>,
}

/// One connection working through the shared list until it is empty: take a
/// batch, move it, report it, repeat. A batch that fails goes back on the list.
/// `after_drop` is set when this connection is a replacement for one that was
/// lost: it starts gently, and first asks the server which messages of its
/// batch are still there, because the lost connection's last move may have gone
/// through even though its answer never arrived.
fn session(job: &Job, progressed: &mut bool, after_drop: bool) -> Result<()> {
    let mut s: MailSession = imap_client::connect(job.acc, job.password)?;
    let caps = s.capabilities()?;
    let can_move = caps.has_str("MOVE");
    let uidplus = caps.has_str("UIDPLUS");
    drop(caps);
    let mut selected = String::new();
    let mut batch = if after_drop { SMALLEST_BATCH } else { FIRST_BATCH };
    let mut recheck = after_drop;
    loop {
        stop_if(job.cancel)?;
        // Take the next run of messages that sit in the same folder.
        let (folder, uids) = {
            let mut list = job.list.lock().map_err(|_| anyhow!("another connection failed"))?;
            let Some((folder, _)) = list.front().cloned() else { break };
            let mut uids = Vec::new();
            while uids.len() < batch && list.front().map(|(f, _)| f == &folder).unwrap_or(false) {
                uids.push(list.pop_front().map(|(_, uid)| uid).unwrap_or_default());
            }
            (folder, uids)
        };
        let started = Instant::now();
        let mut step = || -> Result<()> {
            if folder != selected {
                s.select(&folder).map_err(|e| anyhow!(e).context(format!("While opening the folder \"{folder}\"")))?;
                selected = folder.clone();
            }
            let mut go = || -> Result<()> {
                let mut todo = uids.clone();
                if recheck {
                    let set = uid_sets(&todo, usize::MAX).remove(0).0;
                    let still_there = s.uid_search(format!("UID {set}"))?;
                    todo.retain(|uid| still_there.contains(uid));
                    recheck = false;
                }
                if todo.is_empty() {
                    return Ok(());
                }
                let set = uid_sets(&todo, usize::MAX).remove(0).0;
                if can_move {
                    s.uid_mv(&set, job.trash)?;
                } else {
                    s.uid_copy(&set, job.trash)?;
                    s.uid_store(&set, "+FLAGS.SILENT (\\Deleted)")?;
                    if uidplus {
                        s.uid_expunge(&set)?;
                    } else {
                        s.expunge()?;
                    }
                }
                Ok(())
            };
            go().map_err(|e| e.context(format!("While moving mail out of the folder \"{folder}\"")))
        };
        if let Err(e) = step() {
            // Hand the batch back so this or another connection can try it again.
            if let Ok(mut list) = job.list.lock() {
                for uid in uids.into_iter().rev() {
                    list.push_front((folder.clone(), uid));
                }
            }
            return Err(e);
        }
        let took = started.elapsed().as_secs_f32();
        if took < 2.0 {
            batch = (batch * 2).min(LARGEST_BATCH);
        } else if took > 8.0 {
            batch = (batch / 2).max(SMALLEST_BATCH);
        }
        *progressed = true;
        let _ = job.report.send(Report::Moved(folder, uids));
    }
    let _ = s.logout();
    Ok(())
}

/// Runs one connection, signing in again if the connection drops part-way.
fn worker(job: Job) {
    let mut drops = 0;
    loop {
        let mut progressed = false;
        let Err(e) = session(&job, &mut progressed, drops > 0) else { return };
        if progressed {
            drops = 0;
        }
        drops += 1;
        let retry = connection_trouble(&e) && drops <= RECONNECTS && !(job.cancel)();
        if retry {
            let _ = job.report.send(Report::Note("Signing in again".into()));
        }
        if !retry || crate::pause(job.cancel, Duration::from_secs(2 * drops as u64)).is_err() {
            let _ = job.report.send(Report::Failed(e));
            return;
        }
    }
}

/// With nothing moved for this long, the status line says the server is slow.
const QUIET: Duration = Duration::from_secs(20);
/// With nothing moved for this long, the job stops and says so, instead of
/// sitting there. What was moved stays moved; the rest can be run again.
const STALLED: Duration = Duration::from_secs(300);

struct AccountPlan {
    acc: Account,
    trash: String,
    /// (folder, uid) -> the local rows to forget once the server has moved it.
    local: HashMap<(String, u32), Vec<i64>>,
}

/// Moves the selected mail to Trash on the server and forgets it locally.
/// Several connections work at once, and one that drops signs in again and
/// carries on. Returns the number of messages moved; what was moved before an
/// error or a stop stays moved and is counted.
#[allow(clippy::too_many_arguments)]
pub fn delete(
    conn: &mut Connection,
    account_id: Option<i64>,
    targets: &[Target],
    message_ids: &[i64],
    options: &DeleteOptions,
    password_for: &dyn Fn(i64) -> Result<String>,
    progress: &dyn Fn(Progress),
    cancel: Cancel,
    connections: usize,
) -> Result<u64> {
    let mut rows = Vec::new();
    for t in targets {
        t.check()?;
        rows.extend(rows_for_target(conn, account_id, t, options)?);
    }
    for id in message_ids {
        rows.extend(rows_for_id(conn, *id)?);
    }
    rows.sort_by_key(|r| r.id);
    rows.dedup_by_key(|r| r.id);

    let mut by_account: BTreeMap<i64, Vec<Row>> = BTreeMap::new();
    for r in rows {
        by_account.entry(r.account_id).or_default().push(r);
    }
    // Work out everything first, so a mailbox without a Trash folder is
    // reported before anything is moved anywhere.
    let mut plans = Vec::new();
    for (acc_id, rows) in by_account {
        let acc = db::get_account(conn, acc_id)?;
        let trash: Option<String> = conn
            .query_row("SELECT name FROM folders WHERE account_id=? AND special='trash' LIMIT 1", [acc_id], |r| r.get(0))
            .ok();
        let trash = trash.ok_or_else(|| {
            anyhow!("{} has no Trash folder AliasSweep can find, so nothing was deleted there.", acc.name)
        })?;
        let mut local: HashMap<(String, u32), Vec<i64>> = HashMap::new();
        // Mail that already sits in Trash has nowhere to go.
        for r in rows.iter().filter(|r| r.folder != trash) {
            local.entry((r.folder.clone(), r.uid)).or_default().push(r.id);
        }
        if !local.is_empty() {
            plans.push(AccountPlan { acc, trash, local });
        }
    }
    let total: u64 = plans.iter().map(|p| p.local.values().map(|v| v.len() as u64).sum::<u64>()).sum();
    let mut done = 0u64;
    // Say how much there is to do straight away, before the first batch lands.
    progress(Progress { account_id: 0, phase: "delete".into(), folder: String::new(), done: 0, total });

    for AccountPlan { acc, trash, mut local } in plans {
        stop_if(cancel)?;
        let password = password_for(acc.id)?;
        let mut items: Vec<(String, u32)> = local.keys().cloned().collect();
        items.sort();
        let workers = connections.clamp(1, MAX_WORKERS).min(items.len().div_ceil(FIRST_BATCH)).max(1);
        let list = Mutex::new(VecDeque::from(items));
        let (tx, rx) = mpsc::channel::<Report>();
        let mut failure: Option<anyhow::Error> = None;
        // Set when the server has gone quiet for too long: the connections stop at their next step.
        let gave_up = AtomicBool::new(false);
        let stop = || cancel() || gave_up.load(Ordering::Relaxed);

        std::thread::scope(|scope| -> Result<()> {
            for _ in 0..workers {
                let job = Job { acc: &acc, password: &password, trash: &trash, list: &list, report: tx.clone(), cancel: &stop };
                scope.spawn(move || worker(job));
            }
            drop(tx);
            // This thread owns the database and the progress line; the workers only talk to the mail server.
            let mut last_move = Instant::now();
            loop {
                let report = match rx.recv_timeout(Duration::from_secs(5)) {
                    Ok(report) => report,
                    // Every connection has finished.
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        // Nothing has come back for a while. Say so, so a slow server doesn't look like a frozen app.
                        let quiet = last_move.elapsed();
                        if quiet >= STALLED && !gave_up.swap(true, Ordering::Relaxed) {
                            failure = Some(anyhow!(
                                "The mail server stopped answering for {} minutes, so this stopped. The rest is still where \
                                 it was: run it again in a few minutes. With Proton Mail Bridge this usually means it is \
                                 still sending earlier changes to Proton.",
                                STALLED.as_secs() / 60
                            ));
                        }
                        if quiet >= QUIET {
                            let note = if gave_up.load(Ordering::Relaxed) {
                                "Server not answering, stopping".to_string()
                            } else {
                                format!("Mail server is slow, {} s", quiet.as_secs())
                            };
                            progress(Progress { account_id: acc.id, phase: "delete-wait".into(), folder: note, done, total });
                        }
                        continue;
                    }
                };
                match report {
                    Report::Moved(folder, uids) => {
                        let dbtx = conn.transaction()?;
                        let mut count = 0u64;
                        for uid in uids {
                            for id in local.remove(&(folder.clone(), uid)).unwrap_or_default() {
                                dbtx.execute("DELETE FROM messages WHERE id=?", [id])?;
                                count += 1;
                            }
                        }
                        db::bump(&dbtx, "trashed", count)?;
                        dbtx.commit()?;
                        done += count;
                        last_move = Instant::now();
                        progress(Progress { account_id: acc.id, phase: "delete".into(), folder, done, total });
                    }
                    Report::Note(note) => {
                        progress(Progress { account_id: acc.id, phase: "delete-wait".into(), folder: note, done, total });
                    }
                    Report::Failed(e) => {
                        // Keep the first real error; a "stopped" is only reported if nothing else went wrong.
                        if failure.as_ref().map(crate::was_stopped).unwrap_or(true) {
                            failure = Some(e);
                        }
                    }
                }
            }
            Ok(())
        })?;
        // One connection giving up doesn't matter if the others finished the job.
        if !local.is_empty() {
            return Err(failure.unwrap_or_else(|| anyhow!("Some mail could not be moved to Trash. Try again.")));
        }
    }
    Ok(done)
}
