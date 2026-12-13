use crate::model::*;
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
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
"#;

pub fn open(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.busy_timeout(std::time::Duration::from_secs(15))?;
    conn.execute_batch(SCHEMA)?;
    // Added after 0.1.0: when each SimpleLogin alias was last seen in a refresh.
    let has_seen_at = conn
        .prepare("SELECT 1 FROM pragma_table_info('sl_aliases') WHERE name='seen_at'")?
        .exists([])?;
    if !has_seen_at {
        conn.execute_batch("ALTER TABLE sl_aliases ADD COLUMN seen_at INTEGER NOT NULL DEFAULT 0")?;
    }
    Ok(conn)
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

// ---------- browsing ----------

/// "netflix.com" -> "Netflix", "mail.co.uk" -> "Mail".
pub fn service_name(domain: &str) -> String {
    let label = domain.split('.').next().unwrap_or(domain);
    let mut c = label.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => domain.to_string(),
    }
}

pub fn stats(conn: &Connection, account_id: Option<i64>) -> Result<Stats> {
    Ok(conn.query_row(
        "SELECT COUNT(DISTINCT dedup_key), COUNT(DISTINCT sender_domain), COUNT(DISTINCT alias) \
         FROM messages WHERE (?1 IS NULL OR account_id=?1)",
        [account_id],
        |r| Ok(Stats { messages: r.get(0)?, services: r.get(1)?, aliases: r.get(2)? }),
    )?)
}

pub fn list_services(
    conn: &Connection,
    account_id: Option<i64>,
    search: &str,
) -> Result<Vec<ServiceSummary>> {
    let like = format!("%{}%", search.trim().to_lowercase().replace('%', ""));
    let mut st = conn.prepare(
        "SELECT m.sender_domain, COUNT(DISTINCT m.dedup_key), COUNT(DISTINCT m.alias), MAX(m.date), \
           MAX(m.unsub_http IS NOT NULL OR m.unsub_mailto IS NOT NULL), \
           (SELECT COUNT(*) FROM unsubscribes u WHERE u.domain=m.sender_domain AND u.status IN ('done','sent')) \
         FROM messages m \
         WHERE (?1 IS NULL OR m.account_id=?1) \
           AND (?2='%%' OR m.sender_domain LIKE ?2 OR m.alias LIKE ?2 OR lower(m.from_name) LIKE ?2) \
         GROUP BY m.sender_domain ORDER BY 2 DESC, 1",
    )?;
    let rows = st
        .query_map(params![account_id, like], |r| {
            let domain: String = r.get(0)?;
            Ok(ServiceSummary {
                name: service_name(&domain),
                domain,
                messages: r.get(1)?,
                aliases: r.get(2)?,
                last_date: r.get(3)?,
                can_unsubscribe: r.get(4)?,
                unsubscribed_aliases: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn service_detail(conn: &Connection, account_id: Option<i64>, domain: &str) -> Result<ServiceDetail> {
    let mut st = conn.prepare(
        "SELECT m.alias, COUNT(DISTINCT m.dedup_key), MAX(m.date), MAX(m.via_sl), \
           MAX(m.unsub_http IS NOT NULL OR m.unsub_mailto IS NOT NULL), \
           u.at, u.status, \
           (SELECT s.enabled FROM sl_aliases s WHERE s.email=m.alias LIMIT 1), \
           (SELECT s.note FROM sl_aliases s WHERE s.email=m.alias LIMIT 1) \
         FROM messages m LEFT JOIN unsubscribes u ON u.domain=m.sender_domain AND u.alias=m.alias \
         WHERE m.sender_domain=?2 AND (?1 IS NULL OR m.account_id=?1) \
         GROUP BY m.alias ORDER BY 2 DESC, 1",
    )?;
    let aliases = st
        .query_map(params![account_id, domain], |r| {
            Ok(AliasSummary {
                alias: r.get(0)?,
                messages: r.get(1)?,
                last_date: r.get(2)?,
                via_simplelogin: r.get(3)?,
                can_unsubscribe: r.get(4)?,
                unsubscribed_at: r.get(5)?,
                unsubscribe_status: r.get(6)?,
                sl_enabled: r.get(7)?,
                sl_note: r.get(8)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut st = conn.prepare(
        "SELECT from_addr FROM messages WHERE sender_domain=?2 AND (?1 IS NULL OR account_id=?1) \
         GROUP BY from_addr ORDER BY COUNT(*) DESC LIMIT 6",
    )?;
    let senders = st
        .query_map(params![account_id, domain], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let messages = conn.query_row(
        "SELECT COUNT(DISTINCT dedup_key) FROM messages WHERE sender_domain=?2 AND (?1 IS NULL OR account_id=?1)",
        params![account_id, domain],
        |r| r.get(0),
    )?;
    Ok(ServiceDetail { domain: domain.to_string(), name: service_name(domain), messages, senders, aliases })
}

pub fn list_messages(
    conn: &Connection,
    account_id: Option<i64>,
    domain: &str,
    alias: Option<&str>,
    limit: i64,
) -> Result<Vec<MessageRow>> {
    let mut st = conn.prepare(
        "SELECT m.id, m.subject, m.from_name, m.from_addr, m.alias, m.date, f.name, m.seen \
         FROM messages m JOIN folders f ON f.id=m.folder_id \
         WHERE m.sender_domain=?2 AND (?3 IS NULL OR m.alias=?3) AND (?1 IS NULL OR m.account_id=?1) \
         GROUP BY m.dedup_key ORDER BY m.date DESC LIMIT ?4",
    )?;
    let rows = st
        .query_map(params![account_id, domain, alias, limit], |r| {
            Ok(MessageRow {
                id: r.get(0)?,
                subject: r.get(1)?,
                from_name: r.get(2)?,
                from_addr: r.get(3)?,
                alias: r.get(4)?,
                date: r.get(5)?,
                folder: r.get(6)?,
                seen: r.get(7)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}
