//! Header-only mailbox sync. Message bodies are not downloaded here; the only
//! place one is read is `reader`, when the user opens a single email.

use crate::imap_client::{self, uid_sets, MailSession};
use crate::model::{Account, Progress};
use crate::{db, parse, stop_if, Cancel};
use anyhow::Result;
use imap::types::Flag;
use imap_proto::NameAttribute;
use rusqlite::{params, Connection};
use std::collections::HashSet;

/// Only the header lines the app reads. Asking for these instead of every
/// header makes the first scan of a large mailbox much lighter.
const WANTED_FIELDS: &str = "From To Cc Reply-To Subject Date Message-ID Delivered-To X-Original-To \
List-Unsubscribe List-Unsubscribe-Post X-SimpleLogin-Type X-SimpleLogin-Envelope-To \
X-SimpleLogin-Original-From X-AnonAddy-Original-Sender X-AnonAddy-Original-From-Header";
const FETCH_CHUNK: usize = 250;
/// Sizes alone are a tiny answer per message, so they are asked for in bigger runs.
const SIZE_CHUNK: usize = 2000;

fn fetch_query(only_wanted: bool) -> String {
    if only_wanted {
        format!("(UID FLAGS RFC822.SIZE BODY.PEEK[HEADER.FIELDS ({WANTED_FIELDS})])")
    } else {
        "(UID FLAGS RFC822.SIZE BODY.PEEK[HEADER])".to_string()
    }
}

#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct SyncSummary {
    pub added: u64,
    pub removed: u64,
    /// Folders the server listed but then refused to open. They are left out
    /// and the rest of the mailbox is still scanned.
    pub skipped: Vec<String>,
    /// Aliases that a new sender started writing to, found by this scan.
    pub leaks: u64,
}

fn special_use(name: &str, attrs: &[NameAttribute]) -> Option<&'static str> {
    for a in attrs {
        match a {
            NameAttribute::Trash => return Some("trash"),
            NameAttribute::Junk => return Some("junk"),
            NameAttribute::Sent => return Some("sent"),
            NameAttribute::Drafts => return Some("drafts"),
            NameAttribute::All => return Some("all"),
            NameAttribute::Archive => return Some("archive"),
            NameAttribute::Flagged => return Some("flagged"),
            NameAttribute::Extension(c) if c.eq_ignore_ascii_case("\\Important") => return Some("important"),
            _ => {}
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

fn refresh_folders(s: &mut MailSession, conn: &Connection, account_id: i64) -> Result<()> {
    let names = s.list(Some(""), Some("*"))?;
    let mut seen = Vec::new();
    for n in names.iter() {
        let unusable = n.attributes().iter().any(|a| match a {
            NameAttribute::NoSelect => true,
            NameAttribute::Extension(c) => c.eq_ignore_ascii_case("\\NonExistent"),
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
    // An empty answer is a server hiccup, not a mailbox with no folders. Stop
    // here instead of forgetting every folder and the mail read from it.
    if seen.is_empty() {
        anyhow::bail!("The mail server didn't list any folders. Try again in a moment.");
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

struct Scan<'a> {
    acc: &'a Account,
    progress: &'a dyn Fn(Progress),
    cancel: Cancel<'a>,
    summary: SyncSummary,
    /// Set to false if this server doesn't answer the lighter request properly.
    only_wanted: bool,
}

fn sync_folder(
    s: &mut MailSession,
    conn: &mut Connection,
    scan: &mut Scan,
    folder_id: i64,
    folder: &str,
    stored_validity: Option<i64>,
) -> Result<()> {
    let acc = scan.acc;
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
        scan.summary.removed += gone.len() as u64;
    }

    // Mail scanned before sizes were recorded: ask for the sizes alone, which is quick.
    let unmeasured: Vec<u32> = {
        let mut st = conn.prepare("SELECT uid FROM messages WHERE folder_id=? AND size IS NULL")?;
        let v: Vec<u32> = st.query_map([folder_id], |r| r.get::<_, u32>(0))?.collect::<rusqlite::Result<_>>()?;
        v.into_iter().filter(|uid| on_server.contains(uid)).collect()
    };
    let mut sized = 0u64;
    for chunk in unmeasured.chunks(SIZE_CHUNK) {
        stop_if(scan.cancel)?;
        (scan.progress)(Progress {
            account_id: acc.id,
            phase: "sizes".into(),
            folder: folder.to_string(),
            done: sized,
            total: unmeasured.len() as u64,
        });
        let set = uid_sets(chunk, usize::MAX).remove(0).0;
        let fetched = s.uid_fetch(&set, "(UID RFC822.SIZE)")?;
        let sizes: std::collections::HashMap<u32, i64> =
            fetched.iter().filter_map(|f| Some((f.uid?, f.size? as i64))).collect();
        let tx = conn.transaction()?;
        for uid in chunk {
            // A server that won't say gets 0, so the question isn't asked again on every scan.
            tx.execute(
                "UPDATE messages SET size=? WHERE folder_id=? AND uid=?",
                params![sizes.get(uid).copied().unwrap_or(0), folder_id, uid],
            )?;
        }
        tx.commit()?;
        sized += chunk.len() as u64;
    }

    let missing: Vec<u32> = on_server.difference(&stored).copied().collect();
    let total = missing.len() as u64;
    let mut done = 0u64;
    let resolver = db::ServiceResolver::load(conn)?;
    let report = |done: u64| {
        (scan.progress)(Progress { account_id: acc.id, phase: "sync".into(), folder: folder.to_string(), done, total })
    };
    if total > 0 {
        report(0);
    }
    for (set, n) in uid_sets(&missing, FETCH_CHUNK) {
        stop_if(scan.cancel)?;
        let mut fetched = s.uid_fetch(&set, fetch_query(scan.only_wanted))?;
        if scan.only_wanted && !fetched.is_empty() && fetched.iter().all(|f| f.header().is_none()) {
            // This server didn't return the lighter request in a form we can read.
            // Ask for the full headers instead, from here on.
            scan.only_wanted = false;
            fetched = s.uid_fetch(&set, fetch_query(false))?;
        }
        let tx = conn.transaction()?;
        {
            let mut ins = tx.prepare(
                "INSERT OR REPLACE INTO messages (account_id, folder_id, uid, dedup_key, date, subject, \
                 from_name, from_addr, sender_domain, service, alias, via_sl, unsub_http, unsub_mailto, unsub_one_click, seen, size) \
                 VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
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
                    p.sender_domain, resolver.resolve(&p.sender_domain, &p.from_addr), p.alias, p.via_sl,
                    p.unsub_http, p.unsub_mailto, p.unsub_one_click, seen, f.size.unwrap_or(0) as i64
                ])?;
                scan.summary.added += 1;
            }
        }
        tx.commit()?;
        done += n as u64;
        report(done);
    }
    Ok(())
}

/// Checks the credentials and returns how many folders the server offers.
pub fn test_connection(acc: &Account, password: &str) -> Result<usize> {
    let mut s = imap_client::connect(acc, password)?;
    let n = s.list(Some(""), Some("*"))?.len();
    let _ = s.logout();
    Ok(n)
}

/// Brings the local index up to date with the mailbox. Stops cleanly, keeping
/// what it has read so far, when `cancel` says so.
pub fn sync_account(
    conn: &mut Connection,
    acc: &Account,
    password: &str,
    progress: &dyn Fn(Progress),
    cancel: Cancel,
) -> Result<SyncSummary> {
    let mut s = imap_client::connect(acc, password)?;
    let mut scan = Scan { acc, progress, cancel, summary: SyncSummary::default(), only_wanted: true };
    progress(Progress { account_id: acc.id, phase: "folders".into(), folder: String::new(), done: 0, total: 0 });
    refresh_folders(&mut s, conn, acc.id)?;
    let folders: Vec<(i64, String, Option<i64>)> = {
        let mut st = conn.prepare("SELECT id, name, uidvalidity FROM folders WHERE account_id=? AND enabled=1 ORDER BY name")?;
        let v = st.query_map([acc.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
        v
    };
    let folder_count = folders.len() as u64;
    for (index, (id, name, validity)) in folders.into_iter().enumerate() {
        stop_if(cancel)?;
        // Which folder is being checked, so there is always something to see,
        // even when a folder turns out to have nothing new.
        progress(Progress {
            account_id: acc.id,
            phase: "folder".into(),
            folder: name.clone(),
            done: index as u64,
            total: folder_count,
        });
        match sync_folder(&mut s, conn, &mut scan, id, &name, validity) {
            Ok(()) => {}
            // The server answered "no" for this one folder (it was removed, or is
            // only a container for other folders). Skip it and carry on.
            Err(e) if matches!(e.downcast_ref::<imap::Error>(), Some(imap::Error::No(_))) => {
                conn.execute("DELETE FROM messages WHERE folder_id=?", [id])?;
                scan.summary.skipped.push(name);
            }
            Err(e) if crate::was_stopped(&e) => return Err(e),
            Err(e) => return Err(e.context(format!("While scanning the folder \"{name}\""))),
        }
    }
    conn.execute("UPDATE accounts SET last_sync=? WHERE id=?", params![crate::now(), acc.id])?;
    scan.summary.leaks = crate::leaks::detect(conn)?;
    let _ = s.logout();
    Ok(scan.summary)
}

/// Forgets everything read from this mailbox so the next scan starts over.
/// Marks, merges, names and unsubscribe history are kept.
pub fn forget_mail(conn: &Connection, account_id: i64) -> Result<()> {
    conn.execute("DELETE FROM messages WHERE account_id=?", [account_id])?;
    conn.execute("UPDATE folders SET uidvalidity=NULL WHERE account_id=?", [account_id])?;
    Ok(())
}
