//! Have I Been Pwned (haveibeenpwned.com): which services had a data breach,
//! and which of the user's addresses turned up in one.
//!
//! Two parts. The list of all known breaches is public and needs no key;
//! downloading it sends nothing about the user. Checking an address needs the
//! user's own API key, sends that one address to the service, and is limited
//! to so many searches a minute by their subscription, so it paces itself.

use crate::model::{BreachInfo, ServiceSummary};
use crate::unsubscribe::http_agent;
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use std::collections::HashMap;
use std::time::Duration;

pub const API: &str = "https://haveibeenpwned.com/api/v3";
/// Used when the subscription doesn't say: the smallest paid plan's rate.
const DEFAULT_RPM: u32 = 10;
/// An address checked this recently is not asked about again unless forced.
const FRESH_SECS: i64 = 7 * 86400;
const MAX_WAITS: u32 = 6;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ApiBreach {
    name: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    domain: String,
    #[serde(default)]
    breach_date: String,
    #[serde(default)]
    pwn_count: i64,
    #[serde(default)]
    data_classes: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ApiName {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ApiSubscription {
    #[serde(default)]
    subscription_name: String,
    #[serde(default)]
    rpm: u32,
}

/// What the user's key allows.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub name: String,
    /// Address searches allowed per minute.
    pub rpm: u32,
}

struct Answer {
    status: u16,
    retry_after: Option<u64>,
    body: String,
}

fn get(agent: &ureq::Agent, url: &str, key: Option<&str>) -> Result<Answer> {
    // Statuses are read here rather than treated as errors: 404 and 429 are ordinary answers.
    let mut req = agent.get(url).config().http_status_as_error(false).build();
    if let Some(key) = key {
        req = req.header("hibp-api-key", key);
    }
    let mut res = req.call().map_err(|e| anyhow!("Couldn't reach Have I Been Pwned: {e}"))?;
    let retry_after =
        res.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse().ok());
    let status = res.status().as_u16();
    // The full breach list is a few megabytes.
    let body = res.body_mut().with_config().limit(64 * 1024 * 1024).read_to_string().unwrap_or_default();
    Ok(Answer { status, retry_after, body })
}

fn refused(status: u16) -> anyhow::Error {
    match status {
        401 => anyhow!("Have I Been Pwned rejected the API key."),
        403 => anyhow!("Have I Been Pwned refused the request."),
        429 => anyhow!("Have I Been Pwned is rate-limiting requests. Try again in a minute."),
        503 => anyhow!("Have I Been Pwned is unavailable right now. Try again later."),
        other => anyhow!("Have I Been Pwned answered with an error ({other})."),
    }
}

/// Downloads the public list of breaches. Sends nothing about the user.
/// Returns how many breaches are now on record.
pub fn refresh_catalog(conn: &mut Connection, base: &str) -> Result<u64> {
    let answer = get(&http_agent()?, &format!("{base}/breaches"), None)?;
    if answer.status != 200 {
        return Err(refused(answer.status));
    }
    let list: Vec<ApiBreach> = serde_json::from_str(&answer.body)
        .map_err(|_| anyhow!("The breach list from Have I Been Pwned couldn't be read."))?;
    if list.is_empty() {
        return Err(anyhow!("Have I Been Pwned returned an empty breach list."));
    }
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM breaches", [])?;
    for b in &list {
        tx.execute(
            "INSERT OR REPLACE INTO breaches (name, title, domain, date, pwned, data) VALUES (?,?,?,?,?,?)",
            params![
                b.name,
                if b.title.is_empty() { &b.name } else { &b.title },
                // Stored the way services are keyed, so the two can be matched directly.
                if b.domain.is_empty() { String::new() } else { crate::parse::registrable_domain(&b.domain) },
                b.breach_date,
                b.pwn_count,
                b.data_classes.join("\n"),
            ],
        )?;
    }
    crate::db::set_setting(&tx, "hibp_catalog_at", &crate::now().to_string())?;
    tx.commit()?;
    Ok(list.len() as u64)
}

/// Checks the key and says what it allows.
pub fn plan(base: &str, key: &str) -> Result<Plan> {
    let answer = get(&http_agent()?, &format!("{base}/subscription/status"), Some(key))?;
    if answer.status != 200 {
        return Err(refused(answer.status));
    }
    let s: ApiSubscription = serde_json::from_str(&answer.body)
        .map_err(|_| anyhow!("Have I Been Pwned's answer about your plan couldn't be read."))?;
    Ok(Plan { name: s.subscription_name, rpm: if s.rpm == 0 { DEFAULT_RPM } else { s.rpm } })
}

fn info(r: &rusqlite::Row) -> rusqlite::Result<BreachInfo> {
    let name: String = r.get(0)?;
    let data: Option<String> = r.get(5)?;
    Ok(BreachInfo {
        title: r.get::<_, Option<String>>(1)?.unwrap_or_else(|| name.clone()),
        name,
        domain: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
        date: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
        accounts: r.get::<_, Option<i64>>(4)?.unwrap_or(0),
        data: data.map(|d| d.lines().filter(|l| !l.is_empty()).map(str::to_string).collect()).unwrap_or_default(),
    })
}

/// The sender domains that make up a service: its own, and any merged into it.
fn domains_of(service: &str, merged: &HashMap<String, Vec<String>>) -> Vec<String> {
    let own = |key: &str| key.rsplit('@').next().unwrap_or(key).to_lowercase();
    let mut out = vec![own(service)];
    for source in merged.get(service).into_iter().flatten() {
        let d = own(source);
        if !out.contains(&d) {
            out.push(d);
        }
    }
    out
}

fn merged_sources(conn: &Connection) -> Result<HashMap<String, Vec<String>>> {
    let mut merged: HashMap<String, Vec<String>> = HashMap::new();
    let mut st = conn.prepare("SELECT service, source FROM service_map")?;
    for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (service, source) = row?;
        merged.entry(service).or_default().push(source);
    }
    Ok(merged)
}

/// Fills in how many known breaches each listed service has had.
pub fn count_for_services(conn: &Connection, services: &mut [ServiceSummary]) -> Result<()> {
    let mut per_domain: HashMap<String, i64> = HashMap::new();
    let mut st = conn.prepare("SELECT domain, COUNT(*) FROM breaches WHERE domain<>'' GROUP BY domain")?;
    for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
        let (domain, count) = row?;
        per_domain.insert(domain, count);
    }
    if per_domain.is_empty() {
        return Ok(());
    }
    let merged = merged_sources(conn)?;
    for s in services {
        s.breaches = domains_of(&s.domain, &merged).iter().filter_map(|d| per_domain.get(d)).sum();
    }
    Ok(())
}

/// The known breaches at one service, newest first.
pub fn for_service(conn: &Connection, service: &str) -> Result<Vec<BreachInfo>> {
    let merged = merged_sources(conn)?;
    let mut out = Vec::new();
    let mut st = conn.prepare("SELECT name, title, domain, date, pwned, data FROM breaches WHERE domain=?")?;
    for domain in domains_of(service, &merged) {
        for row in st.query_map([&domain], info)? {
            out.push(row?);
        }
    }
    out.sort_by(|a, b| b.date.cmp(&a.date));
    Ok(out)
}

/// The breaches one address was found in, newest first.
pub fn for_alias(conn: &Connection, alias: &str) -> Result<Vec<BreachInfo>> {
    let mut st = conn.prepare(
        "SELECT a.breach, b.title, b.domain, b.date, b.pwned, b.data FROM alias_breaches a \
         LEFT JOIN breaches b ON b.name=a.breach WHERE a.alias=? ORDER BY b.date DESC, a.breach",
    )?;
    let rows = st.query_map([alias], info)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Every address the app knows: those mail was sent to, and those the alias services list.
pub fn all_addresses(conn: &Connection) -> Result<Vec<String>> {
    let mut st =
        conn.prepare("SELECT alias FROM messages WHERE alias<>'' UNION SELECT email FROM sl_aliases ORDER BY 1")?;
    let rows = st.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Where things stand, for the dialog.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// Breaches in the public list on record (0 when it was never downloaded).
    pub catalog: i64,
    pub catalog_at: Option<i64>,
    /// Addresses the app knows, how many still need checking, and how many were found in a breach.
    pub addresses: i64,
    pub unchecked: i64,
    pub breached: i64,
}

pub fn status(conn: &Connection) -> Result<Status> {
    let count = |sql: &str| -> Result<i64> { Ok(conn.query_row(sql, [], |r| r.get(0))?) };
    // Counted in the database: this runs every time the lists are refreshed.
    let addresses = count(
        "SELECT COUNT(*) FROM (SELECT alias FROM messages WHERE alias<>'' UNION SELECT email FROM sl_aliases)",
    )?;
    let fresh: i64 = conn.query_row(
        "SELECT COUNT(*) FROM alias_breach_checks c WHERE c.checked_at>=?1 AND \
           (EXISTS (SELECT 1 FROM messages m WHERE m.alias=c.alias) OR EXISTS (SELECT 1 FROM sl_aliases s WHERE s.email=c.alias))",
        [crate::now() - FRESH_SECS],
        |r| r.get(0),
    )?;
    Ok(Status {
        catalog: count("SELECT COUNT(*) FROM breaches")?,
        catalog_at: crate::db::get_setting(conn, "hibp_catalog_at")?.and_then(|v| v.parse().ok()),
        addresses,
        unchecked: (addresses - fresh).max(0),
        breached: count("SELECT COUNT(DISTINCT alias) FROM alias_breaches")?,
    })
}

/// What a run of address checks achieved.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckResult {
    /// Addresses asked about in this run.
    pub checked: u64,
    /// How many of them were found in at least one breach.
    pub breached: u64,
    /// Addresses left out because they were checked in the last week.
    pub fresh: u64,
    /// Addresses still to ask about because the run was cut short.
    pub remaining: u64,
    pub stopped: Option<String>,
}

fn encode(email: &str) -> String {
    url::form_urlencoded::byte_serialize(email.trim().to_lowercase().as_bytes()).collect()
}

/// Asks Have I Been Pwned about each address, one at a time, no faster than
/// the plan allows. Each answer is saved as it arrives, so a run that is
/// stopped keeps what it learned. `emails` of None means every known address.
/// `rpm` overrides the plan's rate (tests use it; the app passes None).
#[allow(clippy::too_many_arguments)]
pub fn check_addresses(
    conn: &mut Connection,
    base: &str,
    key: &str,
    emails: Option<&[String]>,
    force: bool,
    rpm: Option<u32>,
    step: &dyn Fn(u64, u64),
    cancel: crate::Cancel,
) -> Result<CheckResult> {
    let agent = http_agent()?;
    let mut wanted: Vec<String> = match emails {
        Some(list) => list.iter().map(|e| e.trim().to_lowercase()).filter(|e| e.contains('@')).collect(),
        None => all_addresses(conn)?,
    };
    wanted.sort();
    wanted.dedup();
    let asked = wanted.len() as u64;
    let cutoff = crate::now() - FRESH_SECS;
    let mut todo = Vec::new();
    for email in wanted {
        let last: Option<i64> = conn
            .query_row("SELECT checked_at FROM alias_breach_checks WHERE alias=?", [&email], |r| r.get(0))
            .optional()?;
        if force || last.map(|at| at < cutoff).unwrap_or(true) {
            todo.push(email);
        }
    }
    let total = todo.len() as u64;
    let mut result = CheckResult { checked: 0, breached: 0, fresh: asked - total, remaining: 0, stopped: None };
    step(0, total);
    if total == 0 {
        return Ok(result);
    }
    // The plan decides the pace. A little slack keeps us under the limit rather than on it.
    let rpm = match rpm {
        Some(v) => v,
        None => plan(base, key)?.rpm,
    }
    .max(1) as u64;
    let gap = Duration::from_millis(60_000 / rpm + 60_000 / rpm / 20);
    let mut unknown = false;

    'each: for (i, email) in todo.iter().enumerate() {
        if cancel() || (i > 0 && crate::pause(cancel, gap).is_err()) {
            result.stopped = Some("You stopped it.".into());
            break;
        }
        let url = format!("{base}/breachedaccount/{}?truncateResponse=true", encode(email));
        let mut waits = 0;
        let names: Vec<String> = loop {
            let answer = match get(&agent, &url, Some(key)) {
                Ok(a) => a,
                Err(e) => {
                    result.stopped = Some(e.to_string());
                    break 'each;
                }
            };
            match answer.status {
                200 => match serde_json::from_str::<Vec<ApiName>>(&answer.body) {
                    Ok(list) => break list.into_iter().map(|b| b.name).collect(),
                    Err(_) => {
                        result.stopped = Some("An answer from Have I Been Pwned couldn't be read.".into());
                        break 'each;
                    }
                },
                // Not found in any breach that can be disclosed.
                404 => break Vec::new(),
                429 if waits < MAX_WAITS => {
                    waits += 1;
                    let wait = Duration::from_secs(answer.retry_after.unwrap_or(6).min(120) + 1);
                    if crate::pause(cancel, wait).is_err() {
                        result.stopped = Some("You stopped it.".into());
                        break 'each;
                    }
                }
                other => {
                    result.stopped = Some(refused(other).to_string());
                    break 'each;
                }
            }
        };
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM alias_breaches WHERE alias=?", [email])?;
        for name in &names {
            tx.execute("INSERT OR IGNORE INTO alias_breaches (alias, breach) VALUES (?,?)", params![email, name])?;
            unknown |= !tx.prepare("SELECT 1 FROM breaches WHERE name=?")?.exists([name])?;
        }
        tx.execute(
            "INSERT OR REPLACE INTO alias_breach_checks (alias, checked_at) VALUES (?,?)",
            params![email, crate::now()],
        )?;
        tx.commit()?;
        result.checked += 1;
        if !names.is_empty() {
            result.breached += 1;
        }
        step(result.checked, total);
    }
    result.remaining = total - result.checked;
    // A breach we have no details for means the list on record is out of date (or was never loaded).
    if unknown {
        let _ = refresh_catalog(conn, base);
    }
    Ok(result)
}
