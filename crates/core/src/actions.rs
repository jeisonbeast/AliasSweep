//! Deleting mail. "Delete" always means "move to the account's Trash folder",
//! so anything removed by mistake can still be recovered in the mail app.

use crate::imap_client::{self, uid_sets, MailSession};
use crate::model::{Account, Progress, Target};
use crate::{db, stop_if, Cancel};
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::Instant;


struct Row {
    id: i64,
    account_id: i64,
    folder: String,
    uid: u32,
}

fn rows_for_target(conn: &Connection, account_id: Option<i64>, t: &Target) -> Result<Vec<Row>> {
    let mut st = conn.prepare(
        "SELECT m.id, m.account_id, f.name, m.uid FROM messages m JOIN folders f ON f.id=m.folder_id \
         WHERE (?1 IS NULL OR m.service=?1) AND (?2 IS NULL OR m.alias=?2) AND (?3 IS NULL OR m.account_id=?3)",
    )?;
    let v = st
        .query_map(params![t.domain, t.alias, account_id], |r| {
            Ok(Row { id: r.get(0)?, account_id: r.get(1)?, folder: r.get(2)?, uid: r.get(3)? })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(v)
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

/// One connection's share of the job: take a batch from the shared list, move
/// it, report it, repeat.
fn worker(
    acc: &Account,
    password: &str,
    trash: &str,
    list: &Mutex<VecDeque<(String, u32)>>,
    moved: &mpsc::Sender<Result<(String, Vec<u32>)>>,
    halt: &AtomicBool,
    cancel: Cancel,
) {
    let run = || -> Result<()> {
        let mut s: MailSession = imap_client::connect(acc, password)?;
        let caps = s.capabilities()?;
        let can_move = caps.has_str("MOVE");
        let uidplus = caps.has_str("UIDPLUS");
        drop(caps);
        let mut selected = String::new();
        let mut batch = FIRST_BATCH;
        loop {
            if halt.load(Ordering::Relaxed) {
                break;
            }
            stop_if(cancel)?;
            // Take the next run of messages that sit in the same folder.
            let (folder, uids) = {
                let mut list = list.lock().map_err(|_| anyhow!("another worker failed"))?;
                let Some((folder, _)) = list.front().cloned() else { break };
                let mut uids = Vec::new();
                while uids.len() < batch && list.front().map(|(f, _)| f == &folder).unwrap_or(false) {
                    uids.push(list.pop_front().map(|(_, uid)| uid).unwrap_or_default());
                }
                (folder, uids)
            };
            if folder != selected {
                s.select(&folder).map_err(|e| anyhow!(e).context(format!("While opening the folder \"{folder}\"")))?;
                selected = folder.clone();
            }
            let set = uid_sets(&uids, usize::MAX).remove(0).0;
            let started = Instant::now();
            let mut step = || -> Result<()> {
                if can_move {
                    s.uid_mv(&set, trash)?;
                } else {
                    s.uid_copy(&set, trash)?;
                    s.uid_store(&set, "+FLAGS.SILENT (\\Deleted)")?;
                    if uidplus {
                        s.uid_expunge(&set)?;
                    } else {
                        s.expunge()?;
                    }
                }
                Ok(())
            };
            step().map_err(|e| e.context(format!("While moving mail out of the folder \"{folder}\"")))?;
            let took = started.elapsed().as_secs_f32();
            if took < 2.0 {
                batch = (batch * 2).min(LARGEST_BATCH);
            } else if took > 8.0 {
                batch = (batch / 2).max(SMALLEST_BATCH);
            }
            let _ = moved.send(Ok((folder, uids)));
        }
        let _ = s.logout();
        Ok(())
    };
    if let Err(e) = run() {
        halt.store(true, Ordering::Relaxed);
        let _ = moved.send(Err(e));
    }
}

/// Moves the selected mail to Trash on the server and forgets it locally.
/// Several connections work at once. Returns the number of messages moved;
/// what was moved before an error or a stop stays moved and is counted.
pub fn delete(
    conn: &mut Connection,
    account_id: Option<i64>,
    targets: &[Target],
    message_ids: &[i64],
    password_for: &dyn Fn(i64) -> Result<String>,
    progress: &dyn Fn(Progress),
    cancel: Cancel,
    connections: usize,
) -> Result<u64> {
    let mut rows = Vec::new();
    for t in targets {
        t.check()?;
        rows.extend(rows_for_target(conn, account_id, t)?);
    }
    for id in message_ids {
        rows.extend(rows_for_id(conn, *id)?);
    }
    rows.sort_by_key(|r| r.id);
    rows.dedup_by_key(|r| r.id);

    // account -> rows
    let mut plan: BTreeMap<i64, Vec<Row>> = BTreeMap::new();
    for r in rows {
        plan.entry(r.account_id).or_default().push(r);
    }
    let total: u64 = plan.values().map(|v| v.len() as u64).sum();
    let mut done = 0u64;
    // Say how much there is to do straight away, before the first batch lands.
    progress(Progress { account_id: 0, phase: "delete".into(), folder: String::new(), done: 0, total });

    for (acc_id, rows) in plan {
        stop_if(cancel)?;
        let acc = db::get_account(conn, acc_id)?;
        let trash: Option<String> = conn
            .query_row("SELECT name FROM folders WHERE account_id=? AND special='trash' LIMIT 1", [acc_id], |r| r.get(0))
            .ok();
        let trash = trash.ok_or_else(|| {
            anyhow!("{} has no Trash folder AliasSweep can find, so nothing was deleted there.", acc.name)
        })?;
        let password = password_for(acc_id)?;

        // (folder, uid) -> the local rows to forget once the server has moved it.
        let mut local: HashMap<(String, u32), Vec<i64>> = HashMap::new();
        for r in rows.iter().filter(|r| r.folder != trash) {
            local.entry((r.folder.clone(), r.uid)).or_default().push(r.id);
        }
        let mut items: Vec<(String, u32)> = local.keys().cloned().collect();
        items.sort();
        let workers = connections.clamp(1, MAX_WORKERS).min(items.len().div_ceil(FIRST_BATCH)).max(1);
        let list = Mutex::new(VecDeque::from(items));
        let halt = AtomicBool::new(false);
        let (tx, rx) = mpsc::channel::<Result<(String, Vec<u32>)>>();
        let mut failure: Option<anyhow::Error> = None;

        std::thread::scope(|scope| -> Result<()> {
            for _ in 0..workers {
                let tx = tx.clone();
                let (acc, password, trash, list, halt) = (&acc, password.as_str(), trash.as_str(), &list, &halt);
                scope.spawn(move || worker(acc, password, trash, list, &tx, halt, cancel));
            }
            drop(tx);
            // This thread owns the database and the progress line; the workers only talk to the mail server.
            for message in rx {
                match message {
                    Ok((folder, uids)) => {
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
                        progress(Progress { account_id: acc_id, phase: "delete".into(), folder, done, total });
                    }
                    Err(e) => {
                        // Keep the first real error; a "stopped" is only reported if nothing else went wrong.
                        if failure.as_ref().map(crate::was_stopped).unwrap_or(true) {
                            failure = Some(e);
                        }
                    }
                }
            }
            Ok(())
        })?;
        if let Some(e) = failure {
            return Err(e);
        }
    }
    Ok(done)
}
