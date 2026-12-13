//! Optional link to SimpleLogin (hosted or self-hosted): learn which aliases
//! exist and switch one off at the source, which stops mail for good.

use crate::model::SlInstance;
use crate::unsubscribe::http_agent;
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection};
use serde::Deserialize;

#[derive(Deserialize)]
struct AliasPage {
    aliases: Vec<ApiAlias>,
}

#[derive(Deserialize)]
struct ApiAlias {
    id: i64,
    email: String,
    enabled: bool,
    #[serde(default)]
    note: Option<String>,
}

#[derive(Deserialize)]
struct Toggled {
    enabled: bool,
}

fn api_error(e: ureq::Error) -> anyhow::Error {
    match e {
        ureq::Error::StatusCode(401) => anyhow!("SimpleLogin rejected the API key."),
        ureq::Error::StatusCode(429) => anyhow!("SimpleLogin is rate-limiting requests. Try again in a minute."),
        ureq::Error::StatusCode(code) => anyhow!("SimpleLogin answered with an error ({code})."),
        other => anyhow!("Couldn't reach SimpleLogin: {other}"),
    }
}

fn base(url: &str) -> String {
    url.trim().trim_end_matches('/').to_string()
}

pub fn list_instances(conn: &Connection) -> Result<Vec<SlInstance>> {
    let mut st = conn.prepare(
        "SELECT i.id, i.name, i.base_url, i.last_sync, (SELECT COUNT(*) FROM sl_aliases a WHERE a.instance_id=i.id) \
         FROM sl_instances i ORDER BY i.id",
    )?;
    let v = st
        .query_map([], |r| {
            Ok(SlInstance { id: r.get(0)?, name: r.get(1)?, base_url: r.get(2)?, last_sync: r.get(3)?, aliases: r.get(4)? })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(v)
}

pub fn save_instance(conn: &Connection, i: &SlInstance) -> Result<i64> {
    if i.id == 0 {
        conn.execute("INSERT INTO sl_instances (name, base_url) VALUES (?,?)", params![i.name, base(&i.base_url)])?;
        Ok(conn.last_insert_rowid())
    } else {
        conn.execute("UPDATE sl_instances SET name=?, base_url=? WHERE id=?", params![i.name, base(&i.base_url), i.id])?;
        Ok(i.id)
    }
}

pub fn delete_instance(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM sl_instances WHERE id=?", [id])?;
    Ok(())
}

/// Checks an API key against an instance; returns the account's email.
pub fn check_key(base_url: &str, api_key: &str) -> Result<String> {
    let v: serde_json::Value = http_agent()?
        .get(&format!("{}/api/user_info", base(base_url)))
        .header("Authentication", api_key)
        .call()
        .map_err(api_error)?
        .body_mut().read_json()?;
    Ok(v.get("email").and_then(|e| e.as_str()).unwrap_or("").to_string())
}

/// Downloads the full alias list (20 per page). Returns how many were found.
pub fn sync_aliases(conn: &mut Connection, instance_id: i64, api_key: &str, step: &dyn Fn(u64)) -> Result<u64> {
    let base_url: String = conn.query_row("SELECT base_url FROM sl_instances WHERE id=?", [instance_id], |r| r.get(0))?;
    let agent = http_agent()?;
    let mut all = Vec::new();
    for page in 0.. {
        let res: AliasPage = agent
            .get(&format!("{base_url}/api/v2/aliases?page_id={page}"))
            .header("Authentication", api_key)
            .call()
            .map_err(api_error)?
            .body_mut().read_json()?;
        if res.aliases.is_empty() {
            break;
        }
        all.extend(res.aliases);
        step(all.len() as u64);
    }
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM sl_aliases WHERE instance_id=?", [instance_id])?;
    for a in &all {
        tx.execute(
            "INSERT OR REPLACE INTO sl_aliases (instance_id, alias_id, email, enabled, note) VALUES (?,?,?,?,?)",
            params![instance_id, a.id, a.email.to_lowercase(), a.enabled, a.note],
        )?;
    }
    tx.execute("UPDATE sl_instances SET last_sync=? WHERE id=?", params![crate::now(), instance_id])?;
    tx.commit()?;
    Ok(all.len() as u64)
}

/// Turns an alias on or off at SimpleLogin. Returns the state it ended in.
pub fn set_alias_enabled(
    conn: &Connection,
    email: &str,
    enabled: bool,
    key_for: &dyn Fn(i64) -> Result<String>,
) -> Result<bool> {
    let found: Option<(i64, i64, String)> = conn
        .query_row(
            "SELECT a.instance_id, a.alias_id, i.base_url FROM sl_aliases a JOIN sl_instances i ON i.id=a.instance_id \
             WHERE a.email=? LIMIT 1",
            [email.to_lowercase()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();
    let (instance_id, alias_id, base_url) = found
        .ok_or_else(|| anyhow!("{email} isn't in any linked SimpleLogin account. Refresh the alias list and try again."))?;
    let key = key_for(instance_id)?;
    let agent = http_agent()?;
    // The API only offers "toggle", so read the current state first.
    let current: ApiAlias = agent
        .get(&format!("{base_url}/api/aliases/{alias_id}"))
        .header("Authentication", &key)
        .call()
        .map_err(api_error)?
        .body_mut().read_json()?;
    let mut state = current.enabled;
    if state != enabled {
        let t: Toggled = agent
            .post(&format!("{base_url}/api/aliases/{alias_id}/toggle"))
            .header("Authentication", &key)
            .send_empty()
            .map_err(api_error)?
            .body_mut()
            .read_json()?;
        state = t.enabled;
    }
    conn.execute(
        "UPDATE sl_aliases SET enabled=? WHERE instance_id=? AND alias_id=?",
        params![state, instance_id, alias_id],
    )?;
    Ok(state)
}
