//! Header-only mailbox sync. Message bodies are never downloaded.

use crate::imap_client::{self, uid_sets};
use crate::model::{Account, Progress};
use crate::{db, parse, with_session};
use anyhow::Result;
use imap::types::{Flag, NameAttribute};
use imap::Session;
use rusqlite::{params, Connection};
use std::collections::HashSet;
use std::io::{Read, Write};

const FETCH_QUERY: &str = "(UID FLAGS BODY.PEEK[HEADER])";
const FETCH_CHUNK: usize = 250;

#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct SyncSummary {
    pub added: u64,
    pub removed: u64,
    /// Folders the server listed but then refused to open. They are left out
    /// and the rest of the mailbox is still scanned.
    pub skipped: Vec<String>,
}

fn special_use(name: &str, attrs: &[NameAttribute]) -> Option<&'static str> {
    for a in attrs {
        if let NameAttribute::Custom(c) = a {
            match c.to_lowercase().as_str() {
                "\\trash" => return Some("trash"),
                "\\junk" => return Some("junk"),
                "\\sent" => return Some("sent"),
                "\\drafts" => return Some("drafts"),
                "\\all" => return Some("all"),
                "\\archive" => return Some("archive"),
                "\\flagged" => return Some("flagged"),
                "\\important" => return Some("important"),
                _ => {}
            }
        }
    }
    let leaf = name.rsplit(['/', '.']).next().unwrap_or(name).to_lowercase();
    match leaf.as_str() {
        "trash" | "deleted items" | "deleted messages" | "bin" => Some("trash"),
        "spam" | "junk" | "junk email" | "junk e-mail" => Some("junk"),
        "sent" | "sent mail" | "sent items" | "sent messages" => Some("sent"),
        "drafts" => Some("drafts"),
        "all mail" => Some("all"),
        "starred" => Some("flagged"),
        _ => None,
    }
}

/// Folders scanned unless the user says otherwise: the inbox, archive and
/// ordinary folders. Label views and system folders would only repeat mail.
fn enabled_by_default(name: &str, special: Option<&str>) -> bool {
    if name.eq_ignore_ascii_case("INBOX") {
        return true;
    }
    if name.starts_with("Labels/") || name == "Labels" || name == "Folders" || name == "[Gmail]" {
        return false;
    }
    matches!(special, None | Some("archive"))
}

fn refresh_folders<T: Read + Write>(s: &mut Session<T>, conn: &Connection, account_id: i64) -> Result<()> {
    let names = s.list(Some(""), Some("*"))?;
    let mut seen = Vec::new();
    for n in names.iter() {
        let unusable = n.attributes().iter().any(|a| match a {
            NameAttribute::NoSelect => true,
            NameAttribute::Custom(c) => c.eq_ignore_ascii_case("\\NonExistent") || c.eq_ignore_ascii_case("\\Noselect"),
            _ => false,
        });
        if unusable {
            continue;
        }
        let name = n.name().to_string();
        let special = special_use(&name, n.attributes());
        conn.execute(
            "INSERT INTO folders (account_id, name, special, enabled) VALUES (?,?,?,?) \
             ON CONFLICT(account_id, name) DO UPDATE SET special=excluded.special",
            params![account_id, name, special, enabled_by_default(&name, special)],
        )?;
        seen.push(name);
    }
    let mut st = conn.prepare("SELECT id, name FROM folders WHERE account_id=?")?;
    let existing: Vec<(i64, String)> =
        st.query_map([account_id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    for (id, name) in existing {
        if !seen.contains(&name) {
            conn.execute("DELETE FROM folders WHERE id=?", [id])?;
        }
    }
    Ok(())
}

fn sync_folder<T: Read + Write>(
    s: &mut Session<T>,
    conn: &mut Connection,
    acc: &Account,
    folder_id: i64,
    folder: &str,
    stored_validity: Option<i64>,
    progress: &dyn Fn(Progress),
    summary: &mut SyncSummary,
) -> Result<()> {
    let mailbox = s.select(folder)?;
    let validity = mailbox.uid_validity.map(|v| v as i64);
    if stored_validity.is_some() && stored_validity != validity {
        // The server renumbered this folder; everything we stored is stale.
        conn.execute("DELETE FROM messages WHERE folder_id=?", [folder_id])?;
    }
    conn.execute("UPDATE folders SET uidvalidity=? WHERE id=?", params![validity, folder_id])?;

    let on_server: HashSet<u32> = if mailbox.exists == 0 { HashSet::new() } else { s.uid_search("ALL")? };
    let stored: HashSet<u32> = {
        let mut st = conn.prepare("SELECT uid FROM messages WHERE folder_id=?")?;
        let v = st.query_map([folder_id], |r| r.get::<_, u32>(0))?.collect::<rusqlite::Result<_>>()?;
        v
    };

    let gone: Vec<u32> = stored.difference(&on_server).copied().collect();
    if !gone.is_empty() {
        let tx = conn.transaction()?;
        for uid in &gone {
            tx.execute("DELETE FROM messages WHERE folder_id=? AND uid=?", params![folder_id, uid])?;
        }
        tx.commit()?;
        summary.removed += gone.len() as u64;
    }

    let missing: Vec<u32> = on_server.difference(&stored).copied().collect();
    let total = missing.len() as u64;
    let mut done = 0u64;
    let resolver = db::ServiceResolver::load(conn)?;
    let report = |done: u64| {
        progress(Progress { account_id: acc.id, phase: "sync".into(), folder: folder.to_string(), done, total })
    };
    report(0);
    for (set, n) in uid_sets(&missing, FETCH_CHUNK) {
        let fetched = s.uid_fetch(&set, FETCH_QUERY)?;
        let tx = conn.transaction()?;
        {
            let mut ins = tx.prepare(
                "INSERT OR REPLACE INTO messages (account_id, folder_id, uid, dedup_key, date, subject, \
                 from_name, from_addr, sender_domain, service, alias, via_sl, unsub_http, unsub_mailto, unsub_one_click, seen) \
                 VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            )?;
            for f in fetched.iter() {
                let (Some(uid), Some(raw)) = (f.uid, f.header()) else { continue };
                let p = parse::parse_headers(raw, &acc.email);
                let dedup = match &p.message_id {
                    Some(id) => format!("{}:{}", acc.id, id),
                    None => format!("{}:{}:{}", acc.id, folder_id, uid),
                };
                let seen = f.flags().iter().any(|fl| matches!(fl, Flag::Seen));
                ins.execute(params![
                    acc.id, folder_id, uid, dedup, p.date.unwrap_or(0), p.subject, p.from_name, p.from_addr,
                    p.sender_domain, resolver.resolve(&p.sender_domain, &p.from_addr), p.alias, p.via_sl, p.unsub_http, p.unsub_mailto, p.unsub_one_click, seen
                ])?;
                summary.added += 1;
            }
        }
        tx.commit()?;
        done += n as u64;
        report(done);
    }
    Ok(())
}

fn run<T: Read + Write>(
    s: &mut Session<T>,
    conn: &mut Connection,
    acc: &Account,
    progress: &dyn Fn(Progress),
) -> Result<SyncSummary> {
    let mut summary = SyncSummary::default();
    progress(Progress { account_id: acc.id, phase: "folders".into(), folder: String::new(), done: 0, total: 0 });
    refresh_folders(s, conn, acc.id)?;
    let folders: Vec<(i64, String, Option<i64>)> = {
        let mut st = conn.prepare("SELECT id, name, uidvalidity FROM folders WHERE account_id=? AND enabled=1 ORDER BY name")?;
        let v = st.query_map([acc.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
        v
    };
    for (id, name, validity) in folders {
        match sync_folder(s, conn, acc, id, &name, validity, progress, &mut summary) {
            Ok(()) => {}
            // The server answered "no" for this one folder (it was removed, or is
            // only a container for other folders). Skip it and carry on.
            Err(e) if matches!(e.downcast_ref::<imap::Error>(), Some(imap::Error::No(_))) => {
                conn.execute("DELETE FROM messages WHERE folder_id=?", [id])?;
                summary.skipped.push(name);
            }
            Err(e) => return Err(e.context(format!("While scanning the folder \"{name}\""))),
        }
    }
    conn.execute("UPDATE accounts SET last_sync=? WHERE id=?", params![crate::now(), acc.id])?;
    let _ = s.logout();
    Ok(summary)
}

/// Checks the credentials and returns how many folders the server offers.
pub fn test_connection(acc: &Account, password: &str) -> Result<usize> {
    let mut session = imap_client::connect(acc, password)?;
    let n = with_session!(&mut session, s => {
        let n = s.list(Some(""), Some("*"))?.len();
        let _ = s.logout();
        n
    });
    Ok(n)
}

pub fn sync_account(
    conn: &mut Connection,
    acc: &Account,
    password: &str,
    progress: &dyn Fn(Progress),
) -> Result<SyncSummary> {
    let mut session = imap_client::connect(acc, password)?;
    with_session!(&mut session, s => run(s, conn, acc, progress))
}
