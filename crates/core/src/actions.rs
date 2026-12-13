//! Deleting mail. "Delete" always means "move to the account's Trash folder",
//! so anything removed by mistake can still be recovered in the mail app.

use crate::imap_client::{self, uid_sets};
use crate::model::{Progress, Target};
use crate::{db, with_session};
use anyhow::{anyhow, Result};
use imap::Session;
use rusqlite::{params, Connection};
use std::collections::BTreeMap;
use std::io::{Read, Write};

const MOVE_CHUNK: usize = 400;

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

fn move_to_trash<T: Read + Write>(
    s: &mut Session<T>,
    folder: &str,
    trash: &str,
    uids: &[u32],
    mut step: impl FnMut(usize),
) -> Result<()> {
    let caps = s.capabilities()?;
    let can_move = caps.has_str("MOVE");
    let uidplus = caps.has_str("UIDPLUS");
    drop(caps);
    s.select(folder)?;
    for (set, n) in uid_sets(uids, MOVE_CHUNK) {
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
        step(n);
    }
    Ok(())
}

/// Moves the selected mail to Trash on the server and forgets it locally.
/// Returns the number of messages moved.
pub fn delete(
    conn: &mut Connection,
    account_id: Option<i64>,
    targets: &[Target],
    message_ids: &[i64],
    password_for: &dyn Fn(i64) -> Result<String>,
    progress: &dyn Fn(Progress),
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

    // account -> folder -> rows
    let mut plan: BTreeMap<i64, BTreeMap<String, Vec<Row>>> = BTreeMap::new();
    for r in rows {
        plan.entry(r.account_id).or_default().entry(r.folder.clone()).or_default().push(r);
    }
    let total: u64 = plan.values().flat_map(|f| f.values()).map(|v| v.len() as u64).sum();
    let mut done = 0u64;

    for (acc_id, folders) in plan {
        let acc = db::get_account(conn, acc_id)?;
        let trash: Option<String> = conn
            .query_row("SELECT name FROM folders WHERE account_id=? AND special='trash' LIMIT 1", [acc_id], |r| r.get(0))
            .ok();
        let trash = trash.ok_or_else(|| {
            anyhow!("{} has no Trash folder AliasSweep can find, so nothing was deleted there.", acc.name)
        })?;
        let password = password_for(acc_id)?;
        let mut session = imap_client::connect(&acc, &password)?;
        for (folder, rows) in folders {
            if folder == trash {
                continue;
            }
            let uids: Vec<u32> = rows.iter().map(|r| r.uid).collect();
            let result = with_session!(&mut session, s => move_to_trash(s, &folder, &trash, &uids, |n| {
                done += n as u64;
                progress(Progress { account_id: acc_id, phase: "delete".into(), folder: folder.clone(), done, total });
            }));
            result.map_err(|e| e.context(format!("While moving mail out of the folder \"{folder}\"")))?;
            let tx = conn.transaction()?;
            for r in &rows {
                tx.execute("DELETE FROM messages WHERE id=?", [r.id])?;
            }
            db::bump(&tx, "trashed", rows.len() as u64)?;
            tx.commit()?;
        }
        with_session!(&mut session, s => { let _ = s.logout(); });
    }
    Ok(done)
}
