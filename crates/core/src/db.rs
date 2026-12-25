use crate::model::*;
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};
use std::path::Path;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS accounts (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  email TEXT NOT NULL,
  username TEXT NOT NULL,
  imap_host TEXT NOT NULL,
  imap_port INTEGER NOT NULL,
  imap_security TEXT NOT NULL,
  smtp_host TEXT NOT NULL,
  smtp_port INTEGER NOT NULL,
  smtp_security TEXT NOT NULL,
  accept_invalid_certs INTEGER NOT NULL DEFAULT 0,
  last_sync INTEGER
);
CREATE TABLE IF NOT EXISTS folders (
  id INTEGER PRIMARY KEY,
  account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  special TEXT,
  enabled INTEGER NOT NULL DEFAULT 1,
  uidvalidity INTEGER,
  UNIQUE(account_id, name)
);
CREATE TABLE IF NOT EXISTS messages (
  id INTEGER PRIMARY KEY,
  account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  folder_id INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
  uid INTEGER NOT NULL,
  dedup_key TEXT NOT NULL,
  date INTEGER NOT NULL,
  subject TEXT NOT NULL,
  from_name TEXT NOT NULL,
  from_addr TEXT NOT NULL,
  sender_domain TEXT NOT NULL,
  service TEXT NOT NULL DEFAULT '',
  alias TEXT NOT NULL,
  via_sl INTEGER NOT NULL DEFAULT 0,
  unsub_http TEXT,
  unsub_mailto TEXT,
  unsub_one_click INTEGER NOT NULL DEFAULT 0,
  seen INTEGER NOT NULL DEFAULT 0,
  UNIQUE(folder_id, uid)
);
CREATE INDEX IF NOT EXISTS idx_messages_domain ON messages(sender_domain, alias);
CREATE INDEX IF NOT EXISTS idx_messages_alias ON messages(alias);
CREATE TABLE IF NOT EXISTS unsubscribes (
  domain TEXT NOT NULL,
  alias TEXT NOT NULL,
  status TEXT NOT NULL,
  detail TEXT NOT NULL,
  at INTEGER NOT NULL,
  PRIMARY KEY(domain, alias)
);
CREATE TABLE IF NOT EXISTS sl_instances (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  base_url TEXT NOT NULL,
  last_sync INTEGER
);
CREATE TABLE IF NOT EXISTS sl_aliases (
  instance_id INTEGER NOT NULL REFERENCES sl_instances(id) ON DELETE CASCADE,
  alias_id INTEGER NOT NULL,
  email TEXT NOT NULL,
  enabled INTEGER NOT NULL,
  note TEXT,
  PRIMARY KEY(instance_id, email)
);
CREATE INDEX IF NOT EXISTS idx_sl_email ON sl_aliases(email);
-- A sender domain (or split sender address) folded into another service.
CREATE TABLE IF NOT EXISTS service_map (
  source TEXT PRIMARY KEY,
  service TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS service_names (
  service TEXT PRIMARY KEY,
  name TEXT NOT NULL
);
-- 'keep' or 'done'.
CREATE TABLE IF NOT EXISTS service_marks (
  service TEXT PRIMARY KEY,
  mark TEXT NOT NULL,
  at INTEGER NOT NULL
);
-- Aliases the user has finished with ('done').
CREATE TABLE IF NOT EXISTS alias_marks (
  alias TEXT PRIMARY KEY,
  mark TEXT NOT NULL,
  at INTEGER NOT NULL
);
-- Shared sending domains where every sender address is its own service.
CREATE TABLE IF NOT EXISTS split_domains (
  domain TEXT PRIMARY KEY
);
-- Running totals of what the user has done with the app.
CREATE TABLE IF NOT EXISTS activity (
  key TEXT PRIMARY KEY,
  value INTEGER NOT NULL
);
-- App settings, as text.
CREATE TABLE IF NOT EXISTS settings (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
-- Every alias-and-service pair seen so far. A new pair on an alias that
-- already had another sender is how a leaked alias is noticed.
CREATE TABLE IF NOT EXISTS known_pairs (
  alias TEXT NOT NULL,
  service TEXT NOT NULL,
  seen_at INTEGER NOT NULL,
  PRIMARY KEY(alias, service)
);
CREATE TABLE IF NOT EXISTS leak_alerts (
  alias TEXT NOT NULL,
  service TEXT NOT NULL,
  at INTEGER NOT NULL,
  dismissed INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY(alias, service)
);
-- The public list of data breaches from Have I Been Pwned.
CREATE TABLE IF NOT EXISTS breaches (
  name TEXT PRIMARY KEY,
  title TEXT NOT NULL,
  domain TEXT NOT NULL,
  date TEXT NOT NULL,
  pwned INTEGER NOT NULL,
  data TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_breaches_domain ON breaches(domain);
-- Which breaches each checked address was found in, and when it was checked.
CREATE TABLE IF NOT EXISTS alias_breaches (
  alias TEXT NOT NULL,
  breach TEXT NOT NULL,
  PRIMARY KEY(alias, breach)
);
CREATE TABLE IF NOT EXISTS alias_breach_checks (
  alias TEXT PRIMARY KEY,
  checked_at INTEGER NOT NULL
);
-- Senders blocked on one alias through SimpleLogin.
CREATE TABLE IF NOT EXISTS sl_blocks (
  service TEXT NOT NULL,
  alias TEXT NOT NULL,
  at INTEGER NOT NULL,
  PRIMARY KEY(service, alias)
);
"#;

/// Mail that shows up this long after an unsubscribe counts as "still mailing".
/// The gap allows for messages that were already on their way.
pub const UNSUBSCRIBE_GRACE_SECS: i64 = 3 * 86400;

fn has_column(conn: &Connection, table: &str, column: &str) -> Result<bool> {
    Ok(conn
        .prepare("SELECT 1 FROM pragma_table_info(?1) WHERE name=?2")?
        .exists(params![table, column])?)
}

/// A plain connection for everyday reads and writes. It changes nothing in the
/// file, so any number of these can be opened at the same moment (the window
/// asks for several lists at once when it loads).
pub fn connect(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(std::time::Duration::from_secs(30))?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    // Safe with the write-ahead log, and much quicker when a scan saves thousands of rows.
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    Ok(conn)
}

/// Opens the database and brings its layout up to date. Call once when the app
/// starts; use `connect` afterwards.
pub fn open(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(std::time::Duration::from_secs(30))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.execute_batch(SCHEMA)?;
    // Added after 0.1.0: when each SimpleLogin alias was last seen in a refresh.
    if !has_column(&conn, "sl_aliases", "seen_at")? {
        conn.execute_batch("ALTER TABLE sl_aliases ADD COLUMN seen_at INTEGER NOT NULL DEFAULT 0")?;
    }
    // Added in 0.4.0: addy.io alongside SimpleLogin. Its alias ids are text.
    if !has_column(&conn, "sl_instances", "kind")? {
        conn.execute_batch("ALTER TABLE sl_instances ADD COLUMN kind TEXT NOT NULL DEFAULT 'simplelogin'")?;
    }
    if !has_column(&conn, "sl_aliases", "remote_id")? {
        conn.execute_batch("ALTER TABLE sl_aliases ADD COLUMN remote_id TEXT")?;
    }
    // Added in 0.3.0: the service a message belongs to, separate from its sender domain.
    if !has_column(&conn, "messages", "service")? {
        conn.execute_batch("ALTER TABLE messages ADD COLUMN service TEXT NOT NULL DEFAULT ''")?;
    }
    // Added in 0.8.0: how much space each email takes. Empty until the next scan reads it.
    if !has_column(&conn, "messages", "size")? {
        conn.execute_batch("ALTER TABLE messages ADD COLUMN size INTEGER")?;
    }
    conn.execute_batch(
        "UPDATE messages SET service=sender_domain WHERE service=''; \
         CREATE INDEX IF NOT EXISTS idx_messages_service ON messages(service, alias); \
         CREATE INDEX IF NOT EXISTS idx_messages_dedup ON messages(dedup_key);",
    )?;
    // Added in 0.3.1: running totals. Unsubscribes made before then are still on
    // record, so start that total from them; earlier Trash moves were not counted.
    let fresh: bool = !conn.prepare("SELECT 1 FROM activity LIMIT 1")?.exists([])?;
    if fresh {
        conn.execute_batch(
            "INSERT OR IGNORE INTO activity (key, value) \
             SELECT 'unsubscribed', COUNT(*) FROM unsubscribes WHERE status IN ('done','sent'); \
             INSERT OR IGNORE INTO activity (key, value) \
             SELECT 'senders_blocked', COUNT(*) FROM sl_blocks;",
        )?;
    }
    Ok(conn)
}

// ---------- settings ----------

pub fn get_setting(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn.query_row("SELECT value FROM settings WHERE key=?", [key], |r| r.get(0)).optional()?)
}

pub fn set_setting(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute("INSERT OR REPLACE INTO settings (key, value) VALUES (?,?)", params![key, value])?;
    Ok(())
}

// ---------- activity totals ----------

/// Adds to one of the running totals shown in the sidebar.
pub fn bump(conn: &Connection, key: &str, by: u64) -> Result<()> {
    if by > 0 {
        conn.execute(
            "INSERT INTO activity (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = value + ?2",
            params![key, by as i64],
        )?;
    }
    Ok(())
}

pub fn activity(conn: &Connection) -> Result<Activity> {
    let get = |key: &str| -> Result<i64> {
        Ok(conn.query_row("SELECT value FROM activity WHERE key=?", [key], |r| r.get(0)).optional()?.unwrap_or(0))
    };
    Ok(Activity {
        trashed: get("trashed")?,
        unsubscribed: get("unsubscribed")?,
        links_opened: get("links_opened")?,
        aliases_off: get("aliases_off")?,
        senders_blocked: get("senders_blocked")?,
        aliases_deleted: get("aliases_deleted")?,
    })
}

// ---------- accounts ----------

fn account_from_row(r: &rusqlite::Row) -> rusqlite::Result<Account> {
    Ok(Account {
        id: r.get(0)?,
        name: r.get(1)?,
        email: r.get(2)?,
        username: r.get(3)?,
        imap_host: r.get(4)?,
        imap_port: r.get(5)?,
        imap_security: r.get(6)?,
        smtp_host: r.get(7)?,
        smtp_port: r.get(8)?,
        smtp_security: r.get(9)?,
        accept_invalid_certs: r.get(10)?,
        last_sync: r.get(11)?,
    })
}

const ACCOUNT_COLS: &str = "id, name, email, username, imap_host, imap_port, imap_security, \
     smtp_host, smtp_port, smtp_security, accept_invalid_certs, last_sync";

pub fn list_accounts(conn: &Connection) -> Result<Vec<Account>> {
    let mut st = conn.prepare(&format!("SELECT {ACCOUNT_COLS} FROM accounts ORDER BY id"))?;
    let rows = st.query_map([], account_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn get_account(conn: &Connection, id: i64) -> Result<Account> {
    conn.query_row(
        &format!("SELECT {ACCOUNT_COLS} FROM accounts WHERE id=?"),
        [id],
        account_from_row,
    )
    .optional()?
    .ok_or_else(|| anyhow::anyhow!("That account no longer exists."))
}

/// Inserts when `id` is 0, otherwise updates. Returns the account id.
pub fn save_account(conn: &Connection, a: &Account) -> Result<i64> {
    if a.id == 0 {
        conn.execute(
            "INSERT INTO accounts (name, email, username, imap_host, imap_port, imap_security, \
             smtp_host, smtp_port, smtp_security, accept_invalid_certs) VALUES (?,?,?,?,?,?,?,?,?,?)",
            params![
                a.name, a.email, a.username, a.imap_host, a.imap_port, a.imap_security,
                a.smtp_host, a.smtp_port, a.smtp_security, a.accept_invalid_certs
            ],
        )?;
        Ok(conn.last_insert_rowid())
    } else {
        conn.execute(
            "UPDATE accounts SET name=?, email=?, username=?, imap_host=?, imap_port=?, \
             imap_security=?, smtp_host=?, smtp_port=?, smtp_security=?, accept_invalid_certs=? WHERE id=?",
            params![
                a.name, a.email, a.username, a.imap_host, a.imap_port, a.imap_security,
                a.smtp_host, a.smtp_port, a.smtp_security, a.accept_invalid_certs, a.id
            ],
        )?;
        Ok(a.id)
    }
}

pub fn delete_account(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM accounts WHERE id=?", [id])?;
    Ok(())
}

// ---------- folders ----------

pub fn list_folders(conn: &Connection, account_id: i64) -> Result<Vec<Folder>> {
    let mut st = conn.prepare(
        "SELECT f.id, f.account_id, f.name, f.special, f.enabled, \
         (SELECT COUNT(*) FROM messages m WHERE m.folder_id=f.id) \
         FROM folders f WHERE f.account_id=? ORDER BY f.name COLLATE NOCASE",
    )?;
    let rows = st
        .query_map([account_id], |r| {
            Ok(Folder {
                id: r.get(0)?,
                account_id: r.get(1)?,
                name: r.get(2)?,
                special: r.get(3)?,
                enabled: r.get(4)?,
                messages: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn set_folder_enabled(conn: &Connection, folder_id: i64, enabled: bool) -> Result<()> {
    conn.execute("UPDATE folders SET enabled=? WHERE id=?", params![enabled, folder_id])?;
    if !enabled {
        conn.execute("DELETE FROM messages WHERE folder_id=?", [folder_id])?;
        conn.execute("UPDATE folders SET uidvalidity=NULL WHERE id=?", [folder_id])?;
    }
    Ok(())
}

// ---------- services: naming, merging, splitting, marks ----------

/// "netflix.com" -> "Netflix". A split sender address is shown as it is.
pub fn service_name(key: &str) -> String {
    if key.contains('@') {
        return key.to_string();
    }
    let label = key.split('.').next().unwrap_or(key);
    let mut c = label.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => key.to_string(),
    }
}

/// Works out which service a message belongs to, honouring merges and splits.
pub struct ServiceResolver {
    map: HashMap<String, String>,
    split: HashSet<String>,
}

impl ServiceResolver {
    pub fn load(conn: &Connection) -> Result<Self> {
        let mut st = conn.prepare("SELECT source, service FROM service_map")?;
        let map = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        let mut st = conn.prepare("SELECT domain FROM split_domains")?;
        let split = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(Self { map, split })
    }

    pub fn resolve(&self, sender_domain: &str, from_addr: &str) -> String {
        let base = if self.split.contains(sender_domain) && from_addr.contains('@') { from_addr } else { sender_domain };
        self.map.get(base).cloned().unwrap_or_else(|| base.to_string())
    }
}

/// Re-files every message after a merge, separation or split changed the rules.
fn reassign(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "UPDATE messages SET service = COALESCE( \
           (SELECT service FROM service_map WHERE source = \
              CASE WHEN sender_domain IN (SELECT domain FROM split_domains) AND instr(from_addr,'@')>0 THEN from_addr ELSE sender_domain END), \
           CASE WHEN sender_domain IN (SELECT domain FROM split_domains) AND instr(from_addr,'@')>0 THEN from_addr ELSE sender_domain END);",
    )?;
    // Services were just regrouped by the user. The pairs that result are not new senders.
    crate::leaks::learn(conn)?;
    Ok(())
}

pub fn rename_service(conn: &Connection, service: &str, name: &str) -> Result<()> {
    let name = name.trim();
    if name.is_empty() {
        conn.execute("DELETE FROM service_names WHERE service=?", [service])?;
    } else {
        conn.execute("INSERT OR REPLACE INTO service_names (service, name) VALUES (?,?)", params![service, name])?;
    }
    Ok(())
}

/// Folds `sources` into `target` so they show as one service. Unsubscribe
/// history and sender blocks move with them.
pub fn merge_services(conn: &mut Connection, sources: &[String], target: &str, name: Option<&str>) -> Result<()> {
    let tx = conn.transaction()?;
    for s in sources.iter().filter(|s| s.as_str() != target) {
        tx.execute("UPDATE service_map SET service=?1 WHERE service=?2", params![target, s])?;
        tx.execute("INSERT OR REPLACE INTO service_map (source, service) VALUES (?1, ?2)", params![s, target])?;
        tx.execute(
            "INSERT OR IGNORE INTO unsubscribes (domain, alias, status, detail, at) \
             SELECT ?1, alias, status, detail, at FROM unsubscribes WHERE domain=?2",
            params![target, s],
        )?;
        tx.execute("DELETE FROM unsubscribes WHERE domain=?", [s])?;
        tx.execute(
            "INSERT OR IGNORE INTO sl_blocks (service, alias, at) SELECT ?1, alias, at FROM sl_blocks WHERE service=?2",
            params![target, s],
        )?;
        tx.execute("DELETE FROM sl_blocks WHERE service=?", [s])?;
        tx.execute("DELETE FROM service_marks WHERE service=?", [s])?;
        tx.execute("DELETE FROM service_names WHERE service=?", [s])?;
    }
    // A target that was itself merged elsewhere stands on its own again.
    tx.execute("DELETE FROM service_map WHERE source=?", [target])?;
    if let Some(n) = name.map(str::trim).filter(|n| !n.is_empty()) {
        tx.execute("INSERT OR REPLACE INTO service_names (service, name) VALUES (?,?)", params![target, n])?;
    }
    reassign(&tx)?;
    tx.commit()?;
    Ok(())
}

/// Undoes one merge: `source` becomes its own service again.
pub fn separate_service(conn: &Connection, source: &str) -> Result<()> {
    conn.execute("DELETE FROM service_map WHERE source=?", [source])?;
    reassign(conn)
}

/// For a domain many brands send from: treat each sender address as its own
/// service (`on`), or put the domain back together.
pub fn split_domain(conn: &mut Connection, domain: &str, on: bool) -> Result<()> {
    let tx = conn.transaction()?;
    if on {
        tx.execute("INSERT OR IGNORE INTO split_domains (domain) VALUES (?)", [domain])?;
        // Name each new service after what the sender calls itself.
        tx.execute(
            "INSERT OR IGNORE INTO service_names (service, name) \
             SELECT from_addr, from_name FROM ( \
               SELECT from_addr, from_name, MAX(c) FROM ( \
                 SELECT from_addr, from_name, COUNT(*) c FROM messages \
                 WHERE sender_domain=?1 AND from_name<>'' AND instr(from_addr,'@')>0 \
                 GROUP BY from_addr, from_name) \
               GROUP BY from_addr)",
            [domain],
        )?;
    } else {
        tx.execute("DELETE FROM split_domains WHERE domain=?", [domain])?;
        for table in ["service_names", "service_marks"] {
            tx.execute(
                &format!("DELETE FROM {table} WHERE service LIKE '%@' || ?1 OR service LIKE '%@%.' || ?1"),
                [domain],
            )?;
        }
    }
    reassign(&tx)?;
    tx.commit()?;
    Ok(())
}

/// Marks services "keep" or "done"; `None` clears the mark.
pub fn set_mark(conn: &Connection, services: &[String], mark: Option<&str>) -> Result<()> {
    for s in services {
        match mark {
            Some(m) if m == "keep" || m == "done" => {
                conn.execute(
                    "INSERT OR REPLACE INTO service_marks (service, mark, at) VALUES (?,?,?)",
                    params![s, m, crate::now()],
                )?;
            }
            _ => {
                conn.execute("DELETE FROM service_marks WHERE service=?", [s])?;
            }
        }
    }
    Ok(())
}

/// Marks aliases "done" so they leave the review list; `None` clears the mark.
pub fn set_alias_mark(conn: &Connection, aliases: &[String], mark: Option<&str>) -> Result<()> {
    for a in aliases {
        match mark {
            Some("done") => {
                conn.execute(
                    "INSERT OR REPLACE INTO alias_marks (alias, mark, at) VALUES (?, 'done', ?)",
                    params![a.to_lowercase(), crate::now()],
                )?;
            }
            _ => {
                conn.execute("DELETE FROM alias_marks WHERE alias=?", [a.to_lowercase()])?;
            }
        }
    }
    Ok(())
}

// ---------- browsing ----------

pub fn stats(conn: &Connection, account_id: Option<i64>) -> Result<Stats> {
    Ok(conn.query_row(
        "SELECT COUNT(DISTINCT dedup_key), COUNT(DISTINCT service), COUNT(DISTINCT alias), COALESCE(SUM(size), 0) \
         FROM messages WHERE (?1 IS NULL OR account_id=?1)",
        [account_id],
        |r| Ok(Stats { messages: r.get(0)?, services: r.get(1)?, aliases: r.get(2)?, bytes: r.get(3)? }),
    )?)
}

fn like(search: &str) -> String {
    format!("%{}%", search.trim().to_lowercase().replace('%', ""))
}

pub fn list_services(conn: &Connection, account_id: Option<i64>, search: &str) -> Result<Vec<ServiceSummary>> {
    let mut st = conn.prepare(
        "SELECT m.service, COUNT(DISTINCT m.dedup_key), COUNT(DISTINCT m.alias), MAX(m.date), \
           MAX(m.unsub_http IS NOT NULL OR m.unsub_mailto IS NOT NULL), \
           (SELECT COUNT(*) FROM unsubscribes u WHERE u.domain=m.service AND u.status IN ('done','sent')), \
           (SELECT n.name FROM service_names n WHERE n.service=m.service), \
           (SELECT k.mark FROM service_marks k WHERE k.service=m.service), \
           (SELECT COUNT(*) FROM unsubscribes u JOIN messages x ON x.service=u.domain AND x.alias=u.alias \
              WHERE u.domain=m.service AND u.status IN ('done','sent') AND x.date > u.at + ?3), \
           (SELECT COUNT(DISTINCT x.alias) FROM messages x JOIN sl_aliases s ON s.email=x.alias \
              WHERE x.service=m.service AND s.enabled=1), \
           COALESCE(MIN(NULLIF(m.date, 0)), 0), COALESCE(SUM(m.size), 0) \
         FROM messages m \
         WHERE (?1 IS NULL OR m.account_id=?1) \
           AND (?2='%%' OR m.service LIKE ?2 OR m.sender_domain LIKE ?2 OR m.alias LIKE ?2 OR lower(m.from_name) LIKE ?2 \
                OR EXISTS (SELECT 1 FROM service_names n WHERE n.service=m.service AND lower(n.name) LIKE ?2)) \
         GROUP BY m.service ORDER BY 2 DESC, 1",
    )?;
    let rows = st
        .query_map(params![account_id, like(search), UNSUBSCRIBE_GRACE_SECS], |r| {
            let domain: String = r.get(0)?;
            let custom: Option<String> = r.get(6)?;
            Ok(ServiceSummary {
                name: custom.unwrap_or_else(|| service_name(&domain)),
                domain,
                messages: r.get(1)?,
                aliases: r.get(2)?,
                last_date: r.get(3)?,
                first_date: r.get(10)?,
                bytes: r.get(11)?,
                breaches: 0,
                can_unsubscribe: r.get(4)?,
                unsubscribed_aliases: r.get(5)?,
                mark: r.get(7)?,
                mail_after_unsubscribe: r.get(8)?,
                aliases_on: r.get(9)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut rows = rows;
    crate::hibp::count_for_services(conn, &mut rows)?;
    Ok(rows)
}

/// Every (service, alias) pair matching the filters, busiest first.
fn pairs(conn: &Connection, account_id: Option<i64>, service: Option<&str>, alias: Option<&str>) -> Result<Vec<Pair>> {
    let mut st = conn.prepare(
        "SELECT m.service, (SELECT n.name FROM service_names n WHERE n.service=m.service), m.alias, \
           COUNT(DISTINCT m.dedup_key), MAX(m.date), MAX(m.via_sl), \
           MAX(m.unsub_http IS NOT NULL OR m.unsub_mailto IS NOT NULL), u.at, u.status, \
           (SELECT COUNT(DISTINCT x.dedup_key) FROM messages x WHERE x.service=m.service AND x.alias=m.alias \
              AND u.status IN ('done','sent') AND x.date > u.at + ?4), \
           EXISTS (SELECT 1 FROM sl_blocks b WHERE b.service=m.service AND b.alias=m.alias), \
           (SELECT s.enabled FROM sl_aliases s WHERE s.email=m.alias LIMIT 1), \
           (SELECT s.note FROM sl_aliases s WHERE s.email=m.alias LIMIT 1), \
           (SELECT i.kind FROM sl_aliases s JOIN sl_instances i ON i.id=s.instance_id WHERE s.email=m.alias LIMIT 1) \
         FROM messages m LEFT JOIN unsubscribes u ON u.domain=m.service AND u.alias=m.alias \
         WHERE (?1 IS NULL OR m.account_id=?1) AND (?2 IS NULL OR m.service=?2) AND (?3 IS NULL OR m.alias=?3) \
         GROUP BY m.service, m.alias ORDER BY 4 DESC, 1, 3",
    )?;
    let rows = st
        .query_map(params![account_id, service, alias, UNSUBSCRIBE_GRACE_SECS], |r| {
            let domain: String = r.get(0)?;
            let custom: Option<String> = r.get(1)?;
            Ok(Pair {
                name: custom.unwrap_or_else(|| service_name(&domain)),
                domain,
                alias: r.get(2)?,
                messages: r.get(3)?,
                last_date: r.get(4)?,
                via_simplelogin: r.get(5)?,
                can_unsubscribe: r.get(6)?,
                unsubscribed_at: r.get(7)?,
                unsubscribe_status: r.get(8)?,
                mail_after_unsubscribe: r.get::<_, Option<i64>>(9)?.unwrap_or(0),
                sender_blocked: r.get(10)?,
                sl_enabled: r.get(11)?,
                sl_note: r.get(12)?,
                alias_service: r.get(13)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn service_detail(conn: &Connection, account_id: Option<i64>, service: &str) -> Result<ServiceDetail> {
    let aliases = pairs(conn, account_id, Some(service), None)?;
    let mut st = conn.prepare(
        "SELECT from_addr FROM messages WHERE service=?2 AND (?1 IS NULL OR account_id=?1) \
         GROUP BY from_addr ORDER BY COUNT(*) DESC LIMIT 6",
    )?;
    let senders = st
        .query_map(params![account_id, service], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut st = conn.prepare("SELECT source FROM service_map WHERE service=? ORDER BY source")?;
    let merged = st.query_map([service], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let (messages, bytes) = conn.query_row(
        "SELECT COUNT(DISTINCT dedup_key), COALESCE(SUM(size), 0) FROM messages \
         WHERE service=?2 AND (?1 IS NULL OR account_id=?1)",
        params![account_id, service],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let custom: Option<String> =
        conn.query_row("SELECT name FROM service_names WHERE service=?", [service], |r| r.get(0)).optional()?;
    let mark: Option<String> =
        conn.query_row("SELECT mark FROM service_marks WHERE service=?", [service], |r| r.get(0)).optional()?;
    Ok(ServiceDetail {
        domain: service.to_string(),
        custom_name: custom.is_some(),
        name: custom.unwrap_or_else(|| service_name(service)),
        messages,
        bytes,
        breaches: crate::hibp::for_service(conn, service)?,
        mark,
        senders,
        merged,
        is_split: service.contains('@'),
        aliases,
    })
}

pub fn list_aliases(conn: &Connection, account_id: Option<i64>, search: &str) -> Result<Vec<AliasSummary>> {
    let mut st = conn.prepare(
        "SELECT m.alias, COUNT(DISTINCT m.dedup_key), COUNT(DISTINCT m.service), MAX(m.date), \
           (SELECT s.enabled FROM sl_aliases s WHERE s.email=m.alias LIMIT 1), \
           (SELECT s.note FROM sl_aliases s WHERE s.email=m.alias LIMIT 1), \
           (SELECT k.mark FROM alias_marks k WHERE k.alias=m.alias), \
           COALESCE(MIN(NULLIF(m.date, 0)), 0), COALESCE(SUM(m.size), 0), \
           (SELECT i.kind FROM sl_aliases s JOIN sl_instances i ON i.id=s.instance_id WHERE s.email=m.alias LIMIT 1), \
           (SELECT COUNT(*) FROM alias_breaches b WHERE b.alias=m.alias), \
           (SELECT COUNT(*) FROM leak_alerts l WHERE l.alias=m.alias AND l.dismissed=0) \
         FROM messages m \
         WHERE (?1 IS NULL OR m.account_id=?1) \
           AND (?2='%%' OR m.alias LIKE ?2 OR m.service LIKE ?2 OR m.sender_domain LIKE ?2 \
                OR EXISTS (SELECT 1 FROM service_names n WHERE n.service=m.service AND lower(n.name) LIKE ?2) \
                OR EXISTS (SELECT 1 FROM sl_aliases s WHERE s.email=m.alias AND lower(s.note) LIKE ?2)) \
         GROUP BY m.alias ORDER BY 3 DESC, 2 DESC, 1",
    )?;
    let rows = st
        .query_map(params![account_id, like(search)], |r| {
            Ok(AliasSummary {
                alias: r.get(0)?,
                messages: r.get(1)?,
                services: r.get(2)?,
                last_date: r.get(3)?,
                first_date: r.get(7)?,
                bytes: r.get(8)?,
                alias_service: r.get(9)?,
                breaches: r.get(10)?,
                alerts: r.get(11)?,
                sl_enabled: r.get(4)?,
                sl_note: r.get(5)?,
                mark: r.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Aliases a linked alias service knows about that no scanned email was sent
/// to: never used, or long since emptied. They can't be found through mail, so
/// they are listed from the alias service's own list.
pub fn list_unused_aliases(conn: &Connection, search: &str) -> Result<Vec<AliasSummary>> {
    let mut st = conn.prepare(
        "SELECT s.email, MAX(s.enabled), MAX(s.note), MIN(i.kind), \
           (SELECT k.mark FROM alias_marks k WHERE k.alias=s.email), \
           (SELECT COUNT(*) FROM alias_breaches b WHERE b.alias=s.email) \
         FROM sl_aliases s JOIN sl_instances i ON i.id=s.instance_id \
         WHERE NOT EXISTS (SELECT 1 FROM messages m WHERE m.alias=s.email) \
           AND (?1='%%' OR s.email LIKE ?1 OR lower(COALESCE(s.note, '')) LIKE ?1) \
         GROUP BY s.email ORDER BY s.email",
    )?;
    let rows = st
        .query_map([like(search)], |r| {
            Ok(AliasSummary {
                alias: r.get(0)?,
                mark: r.get(4)?,
                messages: 0,
                services: 0,
                last_date: 0,
                first_date: 0,
                bytes: 0,
                sl_enabled: r.get(1)?,
                sl_note: r.get(2)?,
                alias_service: r.get(3)?,
                breaches: r.get(5)?,
                alerts: 0,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn alias_detail(conn: &Connection, account_id: Option<i64>, alias: &str) -> Result<AliasDetail> {
    let services = pairs(conn, account_id, None, Some(alias))?;
    let (messages, bytes) = conn.query_row(
        "SELECT COUNT(DISTINCT dedup_key), COALESCE(SUM(size), 0) FROM messages \
         WHERE alias=?2 AND (?1 IS NULL OR account_id=?1)",
        params![account_id, alias],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let sl: Option<(bool, Option<String>, String)> = conn
        .query_row(
            "SELECT s.enabled, s.note, i.kind FROM sl_aliases s JOIN sl_instances i ON i.id=s.instance_id \
             WHERE s.email=? LIMIT 1",
            [alias],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let mark: Option<String> =
        conn.query_row("SELECT mark FROM alias_marks WHERE alias=?", [alias], |r| r.get(0)).optional()?;
    Ok(AliasDetail {
        alias: alias.to_string(),
        mark,
        messages,
        bytes,
        sl_enabled: sl.as_ref().map(|s| s.0),
        alias_service: sl.as_ref().map(|s| s.2.clone()),
        sl_note: sl.and_then(|s| s.1),
        breaches: crate::hibp::for_alias(conn, alias)?,
        breach_checked_at: conn
            .query_row("SELECT checked_at FROM alias_breach_checks WHERE alias=?", [alias], |r| r.get(0))
            .optional()?,
        alerts: crate::leaks::for_alias(conn, alias)?,
        services,
    })
}

pub fn list_messages(
    conn: &Connection,
    account_id: Option<i64>,
    service: Option<&str>,
    alias: Option<&str>,
    limit: i64,
    oldest_first: bool,
) -> Result<Vec<MessageRow>> {
    // Oldest first leaves mail without a readable date (stored as 0) for the end.
    let order = if oldest_first { "m.date = 0, m.date ASC" } else { "m.date DESC" };
    let mut st = conn.prepare(&format!(
        "SELECT m.id, m.subject, m.from_name, m.from_addr, m.alias, m.date, f.name, m.seen, COALESCE(m.size, 0) \
         FROM messages m JOIN folders f ON f.id=m.folder_id \
         WHERE (?2 IS NULL OR m.service=?2) AND (?3 IS NULL OR m.alias=?3) AND (?1 IS NULL OR m.account_id=?1) \
         GROUP BY m.dedup_key ORDER BY {order} LIMIT ?4"
    ))?;
    let rows = st
        .query_map(params![account_id, service, alias, limit], |r| {
            Ok(MessageRow {
                id: r.get(0)?,
                subject: r.get(1)?,
                from_name: r.get(2)?,
                from_addr: r.get(3)?,
                alias: r.get(4)?,
                date: r.get(5)?,
                folder: r.get(6)?,
                seen: r.get(7)?,
                size: r.get(8)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}
