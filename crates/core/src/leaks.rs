//! Noticing a leaked alias. An alias given to one company should only ever
//! hear from that company. When a different sender starts writing to an alias
//! that was already in use, the address was shared, sold or stolen, and the
//! app says so after the scan that finds it.

use crate::model::LeakAlert;
use anyhow::Result;
use rusqlite::{params, Connection};

/// Records every alias-and-service pair now in the mail as known, raising
/// nothing. Used the first time, and after the user regroups services.
pub fn learn(conn: &Connection) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO known_pairs (alias, service, seen_at) SELECT DISTINCT alias, service, ?1 FROM messages",
        [crate::now()],
    )?;
    Ok(())
}

/// Run after a scan. A pair not seen before, on an alias that other senders
/// already wrote to, becomes an alert. Returns how many aliases got a new one.
pub fn detect(conn: &Connection) -> Result<u64> {
    let first_time: bool = !conn.prepare("SELECT 1 FROM known_pairs LIMIT 1")?.exists([])?;
    if first_time {
        // Nothing to compare with yet: what is here now is the starting point.
        learn(conn)?;
        return Ok(0);
    }
    // A mailbox's own address is not an alias; many senders writing to it is normal.
    let mut st = conn.prepare(
        "SELECT DISTINCT m.alias, m.service FROM messages m \
         WHERE NOT EXISTS (SELECT 1 FROM known_pairs k WHERE k.alias=m.alias AND k.service=m.service) \
           AND EXISTS (SELECT 1 FROM known_pairs k WHERE k.alias=m.alias AND k.service<>m.service) \
           AND m.alias NOT IN (SELECT lower(email) FROM accounts)",
    )?;
    let fresh: Vec<(String, String)> =
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let now = crate::now();
    let mut aliases = std::collections::HashSet::new();
    for (alias, service) in &fresh {
        conn.execute(
            "INSERT OR IGNORE INTO leak_alerts (alias, service, at) VALUES (?,?,?)",
            params![alias, service, now],
        )?;
        aliases.insert(alias.as_str());
    }
    learn(conn)?;
    // An alert about mail that has since been cleared away has nothing left to point at.
    conn.execute(
        "DELETE FROM leak_alerts WHERE NOT EXISTS \
           (SELECT 1 FROM messages m WHERE m.alias=leak_alerts.alias AND m.service=leak_alerts.service)",
        [],
    )?;
    Ok(aliases.len() as u64)
}

/// The open alerts on one alias, newest sender first.
pub fn for_alias(conn: &Connection, alias: &str) -> Result<Vec<LeakAlert>> {
    let mut st = conn.prepare(
        "SELECT l.service, (SELECT n.name FROM service_names n WHERE n.service=l.service), \
           COALESCE((SELECT MIN(NULLIF(m.date, 0)) FROM messages m WHERE m.alias=l.alias AND m.service=l.service), l.at) \
         FROM leak_alerts l WHERE l.alias=?1 AND l.dismissed=0 \
           AND EXISTS (SELECT 1 FROM messages m WHERE m.alias=l.alias AND m.service=l.service) \
         ORDER BY 3 DESC, 1",
    )?;
    let rows = st
        .query_map([alias], |r| {
            let service: String = r.get(0)?;
            let custom: Option<String> = r.get(1)?;
            Ok(LeakAlert { name: custom.unwrap_or_else(|| crate::db::service_name(&service)), service, since: r.get(2)? })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// The user has seen the alerts on these aliases and doesn't need reminding.
pub fn dismiss(conn: &Connection, aliases: &[String]) -> Result<()> {
    for alias in aliases {
        conn.execute("UPDATE leak_alerts SET dismissed=1 WHERE alias=?", params![alias.to_lowercase()])?;
    }
    Ok(())
}
