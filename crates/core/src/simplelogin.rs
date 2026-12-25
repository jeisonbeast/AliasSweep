//! Optional links to alias services: SimpleLogin and addy.io (AnonAddy),
//! hosted or self-hosted. They tell the app which aliases exist, and let it
//! switch an alias off or block a sender at the source.
//!
//! Both services limit how fast their API may be called, so everything here
//! paces itself and waits when told "too many requests".
//!   SimpleLogin: 50 alias-list requests a minute, 20 aliases each;
//!                about 100 alias switches an hour.
//!   addy.io:     60 requests a minute for the whole API, 100 aliases a page.

use crate::model::SlInstance;
use crate::unsubscribe::http_agent;
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use std::time::Duration;

const SL_PAGE_PAUSE: Duration = Duration::from_millis(1300);
const ADDY_PAUSE: Duration = Duration::from_millis(1100);
const MAX_WAITS: u32 = 8;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    SimpleLogin,
    Addy,
}

impl Kind {
    fn parse(s: &str) -> Kind {
        if s == "addy" { Kind::Addy } else { Kind::SimpleLogin }
    }
    fn label(self) -> &'static str {
        match self {
            Kind::SimpleLogin => "SimpleLogin",
            Kind::Addy => "addy.io",
        }
    }
}

/// One linked account: where it lives and how to sign requests to it.
struct Remote<'a> {
    kind: Kind,
    base: String,
    key: String,
    agent: ureq::Agent,
    cancel: crate::Cancel<'a>,
}

enum Call {
    Get,
    Post(Option<serde_json::Value>),
    Patch(serde_json::Value),
    Delete,
}

impl<'a> Remote<'a> {
    fn new(kind: Kind, base: &str, key: &str, cancel: crate::Cancel<'a>) -> Result<Self> {
        Ok(Self {
            kind,
            base: base.trim().trim_end_matches('/').to_string(),
            key: key.to_string(),
            agent: http_agent()?,
            cancel,
        })
    }

    fn sign<B>(&self, req: ureq::RequestBuilder<B>) -> ureq::RequestBuilder<B> {
        match self.kind {
            Kind::SimpleLogin => req.header("Authentication", &self.key),
            Kind::Addy => req
                .header("Authorization", &format!("Bearer {}", self.key))
                .header("Accept", "application/json")
                .header("X-Requested-With", "XMLHttpRequest"),
        }
    }

    fn error(&self, e: ureq::Error) -> anyhow::Error {
        let name = self.kind.label();
        match e {
            ureq::Error::StatusCode(401) | ureq::Error::StatusCode(403) => anyhow!("{name} rejected the API key."),
            ureq::Error::StatusCode(429) => anyhow!("{name} is rate-limiting requests. Try again in a minute."),
            ureq::Error::StatusCode(code) => anyhow!("{name} answered with an error ({code})."),
            other => anyhow!("Couldn't reach {name}: {other}"),
        }
    }

    /// Sends one request, waiting and trying again while the service says
    /// "too many requests". Returns the raw status error for the caller to read.
    fn send(&self, call: &Call, path: &str) -> std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        self.send_with(call, path, MAX_WAITS)
    }

    /// Like `send`, but gives up at once on "too many requests". Used where the
    /// limit is counted per hour and waiting a few seconds would not help.
    fn send_once(&self, call: &Call, path: &str) -> std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        self.send_with(call, path, 0)
    }

    fn send_with(&self, call: &Call, path: &str, max_waits: u32) -> std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        let url = format!("{}{}", self.base, path);
        let mut waits = 0;
        loop {
            let result = match call {
                Call::Get => self.sign(self.agent.get(&url)).call(),
                Call::Delete => self.sign(self.agent.delete(&url)).call(),
                Call::Post(Some(body)) => self.sign(self.agent.post(&url)).send_json(body),
                Call::Post(None) => self.sign(self.agent.post(&url)).send_empty(),
                Call::Patch(body) => self.sign(self.agent.patch(&url)).send_json(body),
            };
            match result {
                Err(ureq::Error::StatusCode(429)) if waits < max_waits => {
                    waits += 1;
                    // Waiting out the limit; give up the wait if the user stops the task.
                    if crate::pause(self.cancel, Duration::from_secs(10 + 5 * waits as u64)).is_err() {
                        return Err(ureq::Error::StatusCode(429));
                    }
                }
                other => return other,
            }
        }
    }

    fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let mut res = self.send(&Call::Get, path).map_err(|e| self.error(e))?;
        Ok(res.body_mut().read_json()?)
    }
}

fn base(url: &str) -> String {
    url.trim().trim_end_matches('/').to_string()
}

// ---------- linked accounts ----------

pub fn list_instances(conn: &Connection) -> Result<Vec<SlInstance>> {
    let mut st = conn.prepare(
        "SELECT i.id, i.kind, i.name, i.base_url, i.last_sync, (SELECT COUNT(*) FROM sl_aliases a WHERE a.instance_id=i.id) \
         FROM sl_instances i ORDER BY i.id",
    )?;
    let v = st
        .query_map([], |r| {
            Ok(SlInstance {
                id: r.get(0)?,
                kind: r.get(1)?,
                name: r.get(2)?,
                base_url: r.get(3)?,
                last_sync: r.get(4)?,
                aliases: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(v)
}

pub fn save_instance(conn: &Connection, i: &SlInstance) -> Result<i64> {
    let kind = if i.kind == "addy" { "addy" } else { "simplelogin" };
    if i.id == 0 {
        conn.execute(
            "INSERT INTO sl_instances (kind, name, base_url) VALUES (?,?,?)",
            params![kind, i.name, base(&i.base_url)],
        )?;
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

/// Checks an API key against a server before it is saved.
pub fn check_key(kind: &str, base_url: &str, api_key: &str) -> Result<()> {
    let remote = Remote::new(Kind::parse(kind), base_url, api_key, &crate::never)?;
    let path = match remote.kind {
        Kind::SimpleLogin => "/api/user_info",
        Kind::Addy => "/api/v1/api-token-details",
    };
    remote.get::<serde_json::Value>(path)?;
    Ok(())
}

fn remote_for<'a>(conn: &Connection, instance_id: i64, api_key: &str, cancel: crate::Cancel<'a>) -> Result<Remote<'a>> {
    let (kind, base_url): (String, String) =
        conn.query_row("SELECT kind, base_url FROM sl_instances WHERE id=?", [instance_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Remote::new(Kind::parse(&kind), &base_url, api_key, cancel)
}

// ---------- reading the alias list ----------

#[derive(Deserialize)]
struct SlAliasPage {
    aliases: Vec<SlAlias>,
}

#[derive(Deserialize)]
struct SlAlias {
    id: i64,
    email: String,
    enabled: bool,
    #[serde(default)]
    note: Option<String>,
}

#[derive(Deserialize)]
struct AddyAliasPage {
    data: Vec<AddyAlias>,
    #[serde(default)]
    meta: Option<AddyMeta>,
}

#[derive(Deserialize)]
struct AddyMeta {
    #[serde(default)]
    last_page: u64,
    #[serde(default)]
    total: u64,
}

#[derive(Deserialize)]
struct AddyAlias {
    id: String,
    email: String,
    active: bool,
    #[serde(default)]
    description: Option<String>,
}

struct Found {
    alias_id: i64,
    remote_id: Option<String>,
    email: String,
    enabled: bool,
    note: Option<String>,
}

/// Downloads the full alias list, page by page, saving as it goes so an
/// interrupted run keeps what it already read. `step` gets (read so far, total).
/// Returns how many aliases were found.
pub fn sync_aliases(
    conn: &mut Connection,
    instance_id: i64,
    api_key: &str,
    step: &dyn Fn(u64, u64),
    cancel: crate::Cancel,
) -> Result<u64> {
    let remote = remote_for(conn, instance_id, api_key, cancel)?;
    // Rows from this run carry the new stamp; anything older is gone from the service.
    let stamp = crate::now();
    let mut found = 0u64;
    let save = |conn: &mut Connection, rows: Vec<Found>| -> Result<()> {
        let tx = conn.transaction()?;
        for a in &rows {
            tx.execute(
                "INSERT OR REPLACE INTO sl_aliases (instance_id, alias_id, remote_id, email, enabled, note, seen_at) \
                 VALUES (?,?,?,?,?,?,?)",
                params![instance_id, a.alias_id, a.remote_id, a.email.to_lowercase(), a.enabled, a.note, stamp],
            )?;
        }
        tx.commit()?;
        Ok(())
    };

    match remote.kind {
        Kind::SimpleLogin => {
            let total = remote
                .get::<serde_json::Value>("/api/stats")
                .ok()
                .and_then(|v| v.get("nb_alias").and_then(|n| n.as_u64()))
                .unwrap_or(0);
            step(0, total);
            for page in 0.. {
                if page > 0 {
                    crate::pause(cancel, SL_PAGE_PAUSE)?;
                }
                crate::stop_if(cancel)?;
                let res: SlAliasPage = remote.get(&format!("/api/v2/aliases?page_id={page}"))?;
                if res.aliases.is_empty() {
                    break;
                }
                found += res.aliases.len() as u64;
                save(
                    conn,
                    res.aliases
                        .into_iter()
                        .map(|a| Found { alias_id: a.id, remote_id: None, email: a.email, enabled: a.enabled, note: a.note })
                        .collect(),
                )?;
                step(found, total.max(found));
            }
        }
        Kind::Addy => {
            step(0, 0);
            for page in 1.. {
                if page > 1 {
                    crate::pause(cancel, ADDY_PAUSE)?;
                }
                crate::stop_if(cancel)?;
                let res: AddyAliasPage =
                    remote.get(&format!("/api/v1/aliases?page%5Bnumber%5D={page}&page%5Bsize%5D=100"))?;
                if res.data.is_empty() {
                    break;
                }
                let (last_page, total) = res.meta.map(|m| (m.last_page, m.total)).unwrap_or((0, 0));
                found += res.data.len() as u64;
                save(
                    conn,
                    res.data
                        .into_iter()
                        .map(|a| Found {
                            alias_id: 0,
                            remote_id: Some(a.id),
                            email: a.email,
                            enabled: a.active,
                            note: a.description.filter(|d| !d.is_empty()),
                        })
                        .collect(),
                )?;
                step(found, total.max(found));
                if last_page > 0 && page >= last_page {
                    break;
                }
            }
        }
    }
    conn.execute("DELETE FROM sl_aliases WHERE instance_id=? AND seen_at<?", params![instance_id, stamp])?;
    conn.execute("UPDATE sl_instances SET last_sync=? WHERE id=?", params![crate::now(), instance_id])?;
    Ok(found)
}

// ---------- switching an alias on or off ----------

struct Owned {
    instance_id: i64,
    alias_id: i64,
    remote_id: Option<String>,
}

fn owner_of(conn: &Connection, email: &str) -> Result<Owned> {
    conn.query_row(
        "SELECT instance_id, alias_id, remote_id FROM sl_aliases WHERE email=? LIMIT 1",
        [email.to_lowercase()],
        |r| Ok(Owned { instance_id: r.get(0)?, alias_id: r.get(1)?, remote_id: r.get(2)? }),
    )
    .map_err(|_| anyhow!("{email} isn't in any linked alias account. Refresh the alias list and try again."))
}

#[derive(Deserialize)]
struct Toggled {
    enabled: bool,
}

/// Turns an alias on or off at its alias service. Returns the state it ended in.
pub fn set_alias_enabled(
    conn: &Connection,
    email: &str,
    enabled: bool,
    key_for: &dyn Fn(i64) -> Result<String>,
) -> Result<bool> {
    let owned = owner_of(conn, email)?;
    let remote = remote_for(conn, owned.instance_id, &key_for(owned.instance_id)?, &crate::never)?;
    let state = match remote.kind {
        Kind::SimpleLogin => {
            // The API only offers "toggle", so read the current state first.
            let current: SlAlias = remote.get(&format!("/api/aliases/{}", owned.alias_id))?;
            if current.enabled == enabled {
                enabled
            } else {
                let mut res = remote
                    .send_once(&Call::Post(None), &format!("/api/aliases/{}/toggle", owned.alias_id))
                    .map_err(|e| match e {
                        ureq::Error::StatusCode(429) => {
                            anyhow!("SimpleLogin allows about 100 alias switches an hour. Try again a little later.")
                        }
                        other => remote.error(other),
                    })?;
                res.body_mut().read_json::<Toggled>()?.enabled
            }
        }
        Kind::Addy => {
            let id = owned.remote_id.clone().unwrap_or_default();
            if enabled {
                remote
                    .send(&Call::Post(Some(serde_json::json!({ "id": id }))), "/api/v1/active-aliases")
                    .map_err(|e| remote.error(e))?;
            } else {
                remote.send(&Call::Delete, &format!("/api/v1/active-aliases/{id}")).map_err(|e| remote.error(e))?;
            }
            enabled
        }
    };
    let was: bool = conn
        .query_row("SELECT enabled FROM sl_aliases WHERE instance_id=? AND email=?", params![owned.instance_id, email.to_lowercase()], |r| r.get(0))
        .unwrap_or(true);
    if was && !state {
        crate::db::bump(conn, "aliases_off", 1)?;
    }
    conn.execute(
        "UPDATE sl_aliases SET enabled=? WHERE instance_id=? AND email=?",
        params![state, owned.instance_id, email.to_lowercase()],
    )?;
    Ok(state)
}

/// What a bulk on/off run achieved.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchResult {
    /// Aliases that were switched by this run.
    pub changed: u64,
    /// Aliases that were already in the wanted state.
    pub already: u64,
    /// Aliases that still need switching because the run was cut short.
    pub remaining: u64,
    /// Why the run stopped early, in plain words.
    pub stopped: Option<String>,
}

/// Turns on or off every linked alias a set of targets covers: all aliases a
/// service writes to, or the named aliases themselves. Aliases that aren't in
/// a linked SimpleLogin or addy.io account are left alone. Stops early, and
/// says so, when the service's limit is reached (SimpleLogin allows about 100
/// switches an hour).
pub fn set_aliases_enabled(
    conn: &Connection,
    account_id: Option<i64>,
    targets: &[crate::model::Target],
    enabled: bool,
    key_for: &dyn Fn(i64) -> Result<String>,
    step: &dyn Fn(u64, u64),
    cancel: crate::Cancel,
) -> Result<SwitchResult> {
    // alias -> (currently enabled, which kind of service)
    let mut found: std::collections::BTreeMap<String, (bool, String)> = Default::default();
    for t in targets {
        t.check()?;
        let mut st = conn.prepare(
            "SELECT DISTINCT m.alias, a.enabled, i.kind FROM messages m \
             JOIN sl_aliases a ON a.email=m.alias JOIN sl_instances i ON i.id=a.instance_id \
             WHERE (?1 IS NULL OR m.service=?1) AND (?2 IS NULL OR m.alias=?2) AND (?3 IS NULL OR m.account_id=?3)",
        )?;
        let rows = st.query_map(params![t.domain, t.alias, account_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?, r.get::<_, String>(2)?))
        })?;
        for row in rows {
            let (alias, on, kind) = row?;
            found.insert(alias, (on, kind));
        }
        // An alias named on its own counts even when no scanned mail was sent to it.
        if let (None, Some(alias)) = (&t.domain, &t.alias) {
            let known: Option<(bool, String)> = conn
                .query_row(
                    "SELECT a.enabled, i.kind FROM sl_aliases a JOIN sl_instances i ON i.id=a.instance_id \
                     WHERE a.email=? LIMIT 1",
                    [alias.to_lowercase()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .ok();
            if let Some(v) = known {
                found.entry(alias.to_lowercase()).or_insert(v);
            }
        }
    }
    let todo: Vec<(&String, &String)> = found.iter().filter(|(_, v)| v.0 != enabled).map(|(a, v)| (a, &v.1)).collect();
    let mut result =
        SwitchResult { changed: 0, already: (found.len() - todo.len()) as u64, remaining: 0, stopped: None };
    let total = todo.len() as u64;
    step(0, total);
    for (i, (alias, kind)) in todo.iter().enumerate() {
        let gap = if kind.as_str() == "addy" { ADDY_PAUSE } else { Duration::from_millis(350) };
        if cancel() || (i > 0 && crate::pause(cancel, gap).is_err()) {
            result.stopped = Some("You stopped it.".into());
            break;
        }
        match set_alias_enabled(conn, alias, enabled, key_for) {
            Ok(_) => result.changed += 1,
            Err(e) => {
                result.stopped = Some(e.to_string());
                break;
            }
        }
        step(result.changed, total);
    }
    result.remaining = total - result.changed;
    Ok(result)
}

// ---------- deleting an alias ----------

/// Deletes an alias at its alias service and forgets it here. What "deleted"
/// means is the service's business: SimpleLogin moves it to its own trash
/// unless the account is set to delete at once, and addy.io keeps it restorable.
pub fn delete_alias(conn: &Connection, email: &str, key_for: &dyn Fn(i64) -> Result<String>) -> Result<()> {
    let email = email.to_lowercase();
    let owned = owner_of(conn, &email)?;
    let remote = remote_for(conn, owned.instance_id, &key_for(owned.instance_id)?, &crate::never)?;
    let path = match remote.kind {
        Kind::SimpleLogin => format!("/api/aliases/{}", owned.alias_id),
        Kind::Addy => format!("/api/v1/aliases/{}", owned.remote_id.clone().unwrap_or_default()),
    };
    match remote.send(&Call::Delete, &path) {
        Ok(_) => {}
        // Already gone there: all that is left is to forget it here.
        Err(ureq::Error::StatusCode(404)) => {}
        Err(e) => return Err(remote.error(e)),
    }
    conn.execute("DELETE FROM sl_aliases WHERE instance_id=? AND email=?", params![owned.instance_id, email])?;
    conn.execute("DELETE FROM alias_marks WHERE alias=?", [&email])?;
    crate::db::bump(conn, "aliases_deleted", 1)?;
    Ok(())
}

/// Deletes many aliases, pacing itself to the services' limits. Aliases that
/// aren't in a linked account are skipped. Stops early, and says why, on the
/// first failure, keeping what was done.
pub fn delete_aliases(
    conn: &Connection,
    emails: &[String],
    key_for: &dyn Fn(i64) -> Result<String>,
    step: &dyn Fn(u64, u64),
    cancel: crate::Cancel,
) -> Result<SwitchResult> {
    let mut todo: Vec<(String, String)> = Vec::new();
    for email in emails {
        let email = email.to_lowercase();
        let kind: Option<String> = conn
            .query_row(
                "SELECT i.kind FROM sl_aliases a JOIN sl_instances i ON i.id=a.instance_id WHERE a.email=? LIMIT 1",
                [&email],
                |r| r.get(0),
            )
            .ok();
        if let Some(kind) = kind {
            if !todo.iter().any(|(e, _)| e == &email) {
                todo.push((email, kind));
            }
        }
    }
    let total = todo.len() as u64;
    let mut result = SwitchResult { changed: 0, already: emails.len() as u64 - total, remaining: 0, stopped: None };
    step(0, total);
    for (i, (email, kind)) in todo.iter().enumerate() {
        let gap = if kind == "addy" { ADDY_PAUSE } else { SL_PAGE_PAUSE };
        if cancel() || (i > 0 && crate::pause(cancel, gap).is_err()) {
            result.stopped = Some("You stopped it.".into());
            break;
        }
        match delete_alias(conn, email, key_for) {
            Ok(()) => result.changed += 1,
            Err(e) => {
                result.stopped = Some(e.to_string());
                break;
            }
        }
        step(result.changed, total);
    }
    result.remaining = total - result.changed;
    Ok(result)
}

// ---------- alias descriptions ----------

/// addy.io keeps descriptions to 200 characters; use the same limit everywhere.
const NOTE_LIMIT: usize = 200;

fn write_note(conn: &Connection, remote: &Remote, owned: &Owned, email: &str, note: &str) -> Result<()> {
    let note: String = note.trim().chars().take(NOTE_LIMIT).collect();
    match remote.kind {
        Kind::SimpleLogin => {
            remote
                .send(&Call::Patch(serde_json::json!({ "note": note })), &format!("/api/aliases/{}", owned.alias_id))
                .map_err(|e| remote.error(e))?;
        }
        Kind::Addy => {
            let id = owned.remote_id.clone().unwrap_or_default();
            let value = if note.is_empty() { serde_json::Value::Null } else { serde_json::Value::String(note.clone()) };
            remote
                .send(&Call::Patch(serde_json::json!({ "description": value })), &format!("/api/v1/aliases/{id}"))
                .map_err(|e| remote.error(e))?;
        }
    }
    conn.execute(
        "UPDATE sl_aliases SET note=? WHERE instance_id=? AND email=?",
        params![if note.is_empty() { None } else { Some(note) }, owned.instance_id, email.to_lowercase()],
    )?;
    Ok(())
}

/// Sets the description (SimpleLogin calls it a note) of one alias at its
/// alias service. An empty description clears it.
pub fn set_alias_note(conn: &Connection, email: &str, note: &str, key_for: &dyn Fn(i64) -> Result<String>) -> Result<()> {
    let owned = owner_of(conn, email)?;
    let remote = remote_for(conn, owned.instance_id, &key_for(owned.instance_id)?, &crate::never)?;
    write_note(conn, &remote, &owned, email, note)
}

/// Describes many aliases at once, each after the service that writes to it.
///
/// `style` is "name" (Netflix), "website" (netflix.com) or "custom" (the given
/// text for all of them). With `only_empty`, aliases that already have a
/// description are left alone. An alias several services write to is named
/// after the busiest one, unless the target names a service.
#[allow(clippy::too_many_arguments)]
pub fn describe_aliases(
    conn: &Connection,
    account_id: Option<i64>,
    targets: &[crate::model::Target],
    style: &str,
    custom: &str,
    only_empty: bool,
    key_for: &dyn Fn(i64) -> Result<String>,
    step: &dyn Fn(u64, u64),
    cancel: crate::Cancel,
) -> Result<SwitchResult> {
    struct Row {
        alias: String,
        service: String,
        current: Option<String>,
        kind: String,
    }
    let mut picked: std::collections::BTreeMap<String, Row> = Default::default();
    for t in targets {
        t.check()?;
        // Busiest service first, so the first row seen for an alias is the one to name it after.
        let mut st = conn.prepare(
            "SELECT m.alias, m.service, a.note, i.kind, COUNT(*) c FROM messages m \
             JOIN sl_aliases a ON a.email=m.alias JOIN sl_instances i ON i.id=a.instance_id \
             WHERE (?1 IS NULL OR m.service=?1) AND (?2 IS NULL OR m.alias=?2) AND (?3 IS NULL OR m.account_id=?3) \
             GROUP BY m.alias, m.service ORDER BY c DESC",
        )?;
        let rows = st.query_map(params![t.domain, t.alias, account_id], |r| {
            Ok(Row { alias: r.get(0)?, service: r.get(1)?, current: r.get(2)?, kind: r.get(3)? })
        })?;
        for row in rows {
            let row = row?;
            picked.entry(row.alias.clone()).or_insert(row);
        }
    }

    let wanted = |row: &Row| -> Result<String> {
        Ok(match style {
            "custom" => custom.trim().to_string(),
            "website" => row.service.rsplit('@').next().unwrap_or(&row.service).to_string(),
            _ => {
                let named: Option<String> = conn
                    .query_row("SELECT name FROM service_names WHERE service=?", [&row.service], |r| r.get(0))
                    .ok();
                named.unwrap_or_else(|| crate::db::service_name(&row.service))
            }
        })
    };

    let mut todo = Vec::new();
    let mut already = 0u64;
    for row in picked.values() {
        let has_note = row.current.as_deref().map(|n| !n.trim().is_empty()).unwrap_or(false);
        let note = wanted(row)?;
        if (only_empty && has_note) || row.current.as_deref() == Some(note.as_str()) {
            already += 1;
        } else {
            todo.push((row, note));
        }
    }

    let mut result = SwitchResult { changed: 0, already, remaining: 0, stopped: None };
    let total = todo.len() as u64;
    step(0, total);
    for (i, (row, note)) in todo.iter().enumerate() {
        let gap = if row.kind == "addy" { ADDY_PAUSE } else { Duration::from_millis(350) };
        if cancel() || (i > 0 && crate::pause(cancel, gap).is_err()) {
            result.stopped = Some("You stopped it.".into());
            break;
        }
        match set_alias_note(conn, &row.alias, note, key_for) {
            Ok(()) => result.changed += 1,
            Err(e) => {
                result.stopped = Some(e.to_string());
                break;
            }
        }
        step(result.changed, total);
    }
    result.remaining = total - result.changed;
    Ok(result)
}

// ---------- blocking a sender ----------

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

#[derive(Deserialize)]
struct AddyBlocklist {
    data: Vec<AddyBlocked>,
}

#[derive(Deserialize)]
struct AddyBlocked {
    id: serde_json::Value,
    value: String,
}

/// Blocks (or unblocks) a service's mail at the alias service.
///
/// SimpleLogin blocks per alias: that sender stops reaching this one alias.
/// addy.io has one blocklist for the whole account, so the sender is blocked
/// on every alias there. Returns how many entries were changed.
pub fn set_sender_blocked(
    conn: &Connection,
    service: &str,
    alias: &str,
    blocked: bool,
    key_for: &dyn Fn(i64) -> Result<String>,
) -> Result<u64> {
    let alias = alias.to_lowercase();
    let owned = owner_of(conn, &alias)?;
    let remote = remote_for(conn, owned.instance_id, &key_for(owned.instance_id)?, &crate::never)?;

    // The addresses this service has used to write to this alias.
    let mut st = conn.prepare("SELECT DISTINCT from_addr, sender_domain FROM messages WHERE service=? AND alias=?")?;
    let seen: Vec<(String, String)> =
        st.query_map(params![service, alias], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let addresses: Vec<&str> = seen.iter().map(|s| s.0.as_str()).filter(|a| a.contains('@')).collect();

    let mut changed = 0u64;
    // Which local (service, alias) rows the block now covers.
    let covered: Vec<String> = match remote.kind {
        Kind::SimpleLogin => {
            let whole_domains: Vec<&str> =
                if service.contains('@') { Vec::new() } else { seen.iter().map(|s| s.1.as_str()).collect() };
            let mut matched = 0u64;
            for page in 0.. {
                if page > 0 {
                    std::thread::sleep(Duration::from_millis(300));
                }
                let res: ContactPage = remote.get(&format!("/api/aliases/{}/contacts?page_id={page}", owned.alias_id))?;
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
                        let mut res = remote
                            .send(&Call::Post(None), &format!("/api/contacts/{}/toggle", c.id))
                            .map_err(|e| remote.error(e))?;
                        if res.body_mut().read_json::<BlockToggled>()?.block_forward == blocked {
                            changed += 1;
                        }
                    }
                }
            }
            if matched == 0 {
                return Err(anyhow!("SimpleLogin has no contact for this sender on {alias}, so there is nothing to block."));
            }
            vec![alias.clone()]
        }
        Kind::Addy => {
            if addresses.is_empty() {
                return Err(anyhow!("There is no sender address on record to block."));
            }
            for (i, addr) in addresses.iter().take(10).enumerate() {
                if i > 0 {
                    std::thread::sleep(ADDY_PAUSE);
                }
                if blocked {
                    let body = serde_json::json!({ "type": "email", "value": addr });
                    match remote.send(&Call::Post(Some(body)), "/api/v1/blocklist") {
                        Ok(_) => changed += 1,
                        Err(ureq::Error::StatusCode(422)) => {} // already on the blocklist
                        Err(e) => return Err(remote.error(e)),
                    }
                } else {
                    let query = url::form_urlencoded::byte_serialize(addr.as_bytes()).collect::<String>();
                    let list: AddyBlocklist = remote
                        .get(&format!("/api/v1/blocklist?filter%5Bsearch%5D={query}&filter%5Btype%5D=email"))?;
                    for entry in list.data.iter().filter(|e| e.value.eq_ignore_ascii_case(addr)) {
                        let id = match &entry.id {
                            serde_json::Value::String(s) => s.clone(),
                            other => other.to_string(),
                        };
                        std::thread::sleep(ADDY_PAUSE);
                        remote.send(&Call::Delete, &format!("/api/v1/blocklist/{id}")).map_err(|e| remote.error(e))?;
                        changed += 1;
                    }
                }
            }
            // The blocklist is account-wide: every alias of this service on that account is covered.
            let mut st = conn.prepare(
                "SELECT DISTINCT m.alias FROM messages m JOIN sl_aliases a ON a.email=m.alias \
                 WHERE m.service=? AND a.instance_id=?",
            )?;
            let all: Vec<String> =
                st.query_map(params![service, owned.instance_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            all
        }
    };

    for a in &covered {
        if blocked {
            let already: bool =
                conn.prepare("SELECT 1 FROM sl_blocks WHERE service=? AND alias=?")?.exists(params![service, a])?;
            if !already {
                crate::db::bump(conn, "senders_blocked", 1)?;
            }
            conn.execute(
                "INSERT OR REPLACE INTO sl_blocks (service, alias, at) VALUES (?,?,?)",
                params![service, a, crate::now()],
            )?;
        } else {
            conn.execute("DELETE FROM sl_blocks WHERE service=? AND alias=?", params![service, a])?;
        }
    }
    Ok(changed)
}
