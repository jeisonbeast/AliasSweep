//! Optional link to SimpleLogin (hosted or self-hosted): learn which aliases
//! exist and switch one off at the source, which stops mail for good.

use crate::model::SlInstance;
use crate::unsubscribe::http_agent;
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection};
use serde::Deserialize;
use std::time::Duration;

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

/// SimpleLogin allows 50 alias-list requests a minute per account, 20 aliases
/// each, so a large account takes a few minutes. Stay just under that limit.
const PAGE_PAUSE: Duration = Duration::from_millis(1300);
const MAX_WAITS: u32 = 8;

/// GET that waits and tries again when the server says "too many requests".
fn get_json<T: serde::de::DeserializeOwned>(agent: &ureq::Agent, url: &str, api_key: &str) -> Result<T> {
    let mut waits = 0;
    loop {
        match agent.get(url).header("Authentication", api_key).call() {
            Ok(mut res) => return Ok(res.body_mut().read_json()?),
            Err(ureq::Error::StatusCode(429)) if waits < MAX_WAITS => {
                waits += 1;
                std::thread::sleep(Duration::from_secs(10 + 5 * waits as u64));
            }
            Err(e) => return Err(api_error(e)),
        }
    }
}

/// Downloads the full alias list, page by page, saving as it goes so an
/// interrupted run keeps what it already read. `step` gets (read so far, total).
/// Returns how many aliases were found.
pub fn sync_aliases(conn: &mut Connection, instance_id: i64, api_key: &str, step: &dyn Fn(u64, u64)) -> Result<u64> {
    let base_url: String = conn.query_row("SELECT base_url FROM sl_instances WHERE id=?", [instance_id], |r| r.get(0))?;
    let agent = http_agent()?;
    let total = get_json::<serde_json::Value>(&agent, &format!("{base_url}/api/stats"), api_key)
        .ok()
        .and_then(|v| v.get("nb_alias").and_then(|n| n.as_u64()))
        .unwrap_or(0);
    step(0, total);

    // Rows from this run carry the new stamp; anything older is gone from SimpleLogin.
    let stamp = crate::now();
    let mut found = 0u64;
    for page in 0.. {
        if page > 0 {
            std::thread::sleep(PAGE_PAUSE);
        }
        let res: AliasPage = get_json(&agent, &format!("{base_url}/api/v2/aliases?page_id={page}"), api_key)?;
        if res.aliases.is_empty() {
            break;
        }
        let tx = conn.transaction()?;
        for a in &res.aliases {
            tx.execute(
                "INSERT OR REPLACE INTO sl_aliases (instance_id, alias_id, email, enabled, note, seen_at) VALUES (?,?,?,?,?,?)",
                params![instance_id, a.id, a.email.to_lowercase(), a.enabled, a.note, stamp],
            )?;
        }
        tx.commit()?;
        found += res.aliases.len() as u64;
        step(found, total.max(found));
    }
    conn.execute("DELETE FROM sl_aliases WHERE instance_id=? AND seen_at<?", params![instance_id, stamp])?;
    conn.execute("UPDATE sl_instances SET last_sync=? WHERE id=?", params![crate::now(), instance_id])?;
    Ok(found)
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
    let current: ApiAlias = get_json(&agent, &format!("{base_url}/api/aliases/{alias_id}"), &key)?;
    let mut state = current.enabled;
    if state != enabled {
        let t: Toggled = agent
            .post(&format!("{base_url}/api/aliases/{alias_id}/toggle"))
            .header("Authentication", &key)
            .send_empty()
            .map_err(|e| match e {
                ureq::Error::StatusCode(429) => {
                    anyhow!("SimpleLogin allows about 100 alias switches an hour. Try again a little later.")
                }
                other => api_error(other),
            })?
            .body_mut()
            .read_json()?;
        state = t.enabled;
        if !state {
            crate::db::bump(conn, "aliases_off", 1)?;
        }
    }
    conn.execute(
        "UPDATE sl_aliases SET enabled=? WHERE instance_id=? AND alias_id=?",
        params![state, instance_id, alias_id],
    )?;
    Ok(state)
}

#[derive(Deserialize)]
struct ContactPage {
    contacts: Vec<ApiContact>,
}

#[derive(Deserialize)]
struct ApiContact {
    id: i64,
    contact: String,
    #[serde(default)]
    block_forward: bool,
}

#[derive(Deserialize)]
struct BlockToggled {
    block_forward: bool,
}

/// Blocks (or unblocks) one service on one alias: SimpleLogin stops forwarding
/// that sender's mail while the alias keeps working for everyone else.
/// Returns how many of the alias's contacts were switched.
pub fn set_sender_blocked(
    conn: &Connection,
    service: &str,
    alias: &str,
    blocked: bool,
    key_for: &dyn Fn(i64) -> Result<String>,
) -> Result<u64> {
    let alias = alias.to_lowercase();
    let found: Option<(i64, i64, String)> = conn
        .query_row(
            "SELECT a.instance_id, a.alias_id, i.base_url FROM sl_aliases a JOIN sl_instances i ON i.id=a.instance_id \
             WHERE a.email=? LIMIT 1",
            [&alias],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();
    let (instance_id, alias_id, base_url) = found
        .ok_or_else(|| anyhow!("{alias} isn't in any linked SimpleLogin account. Refresh the alias list and try again."))?;
    let key = key_for(instance_id)?;
    let agent = http_agent()?;

    // The addresses this service has used to write to this alias.
    let mut st = conn.prepare("SELECT DISTINCT from_addr, sender_domain FROM messages WHERE service=? AND alias=?")?;
    let seen: Vec<(String, String)> =
        st.query_map(params![service, alias], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let addresses: Vec<&str> = seen.iter().map(|s| s.0.as_str()).collect();
    let whole_domains: Vec<&str> =
        if service.contains('@') { Vec::new() } else { seen.iter().map(|s| s.1.as_str()).collect() };

    let mut matched = 0u64;
    let mut changed = 0u64;
    for page in 0.. {
        if page > 0 {
            std::thread::sleep(Duration::from_millis(300));
        }
        let res: ContactPage =
            get_json(&agent, &format!("{base_url}/api/aliases/{alias_id}/contacts?page_id={page}"), &key)?;
        if res.contacts.is_empty() {
            break;
        }
        for c in &res.contacts {
            let email = c.contact.to_lowercase();
            let ours = addresses.contains(&email.as_str())
                || whole_domains.contains(&crate::parse::registrable_domain(&email).as_str());
            if !ours {
                continue;
            }
            matched += 1;
            if c.block_forward != blocked {
                let t: BlockToggled = agent
                    .post(&format!("{base_url}/api/contacts/{}/toggle", c.id))
                    .header("Authentication", &key)
                    .send_empty()
                    .map_err(api_error)?
                    .body_mut()
                    .read_json()?;
                if t.block_forward == blocked {
                    changed += 1;
                }
            }
        }
    }
    if matched == 0 {
        return Err(anyhow!("SimpleLogin has no contact for this sender on {alias}, so there is nothing to block."));
    }
    if blocked {
        let already: bool =
            conn.prepare("SELECT 1 FROM sl_blocks WHERE service=? AND alias=?")?.exists(params![service, alias])?;
        if !already {
            crate::db::bump(conn, "senders_blocked", 1)?;
        }
        conn.execute(
            "INSERT OR REPLACE INTO sl_blocks (service, alias, at) VALUES (?,?,?)",
            params![service, alias, crate::now()],
        )?;
    } else {
        conn.execute("DELETE FROM sl_blocks WHERE service=? AND alias=?", params![service, alias])?;
    }
    Ok(changed)
}
