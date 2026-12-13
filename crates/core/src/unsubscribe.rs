//! Unsubscribing, in order of preference:
//!   1. RFC 8058 one-click: an HTTPS POST, no browser needed.
//!   2. mailto: an unsubscribe email sent through the account's own SMTP server.
//!   3. A plain link, handed back so the UI can open it in the browser.
//!
//! Only the List-Unsubscribe header as delivered is used. SimpleLogin rewrites
//! that header so it never exposes the real mailbox; the X-SimpleLogin-Original-*
//! copies are deliberately ignored.

use crate::model::{Account, Target, UnsubscribeResult};
use crate::db;
use anyhow::{anyhow, Context, Result};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{Message, SmtpTransport, Transport};
use rusqlite::{params, Connection};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use std::time::Duration;

pub fn http_agent() -> Result<ureq::Agent> {
    // The operating system's TLS stack and certificate store, like the mail connections.
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    Ok(ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(25)))
        .user_agent(concat!("AliasSweep/", env!("CARGO_PKG_VERSION")))
        .build()
        .into())
}

fn one_click(url: &str) -> Result<()> {
    if !url.to_lowercase().starts_with("https://") {
        return Err(anyhow!("one-click needs an https link"));
    }
    http_agent()?
        .post(url)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send("List-Unsubscribe=One-Click")
        .map_err(|e| match e {
            ureq::Error::StatusCode(code) => anyhow!("the sender's server answered {code}"),
            other => anyhow!("{other}"),
        })?;
    Ok(())
}

pub struct Mailto {
    pub to: String,
    pub subject: String,
    pub body: String,
}

pub fn parse_mailto(link: &str) -> Result<Mailto> {
    let u = url::Url::parse(link).context("unreadable mailto link")?;
    let to = url::form_urlencoded::parse(u.path().as_bytes())
        .next()
        .map(|(k, _)| k.to_string())
        .unwrap_or_default();
    let to = to.split(',').next().unwrap_or("").trim().to_string();
    if !to.contains('@') {
        return Err(anyhow!("mailto link has no address"));
    }
    let mut subject = "unsubscribe".to_string();
    let mut body = "unsubscribe".to_string();
    for (k, v) in u.query_pairs() {
        match k.to_lowercase().as_str() {
            "subject" => subject = v.to_string(),
            "body" => body = v.to_string(),
            _ => {}
        }
    }
    Ok(Mailto { to, subject, body })
}

fn send_mail(acc: &Account, password: &str, m: &Mailto) -> Result<()> {
    let email = Message::builder()
        .from(acc.email.parse().context("the account's email address is not valid")?)
        .to(m.to.parse().context("the unsubscribe address is not valid")?)
        .subject(m.subject.clone())
        .body(m.body.clone())?;
    let params = TlsParameters::builder(acc.smtp_host.clone())
        .dangerous_accept_invalid_certs(acc.accept_invalid_certs)
        .dangerous_accept_invalid_hostnames(acc.accept_invalid_certs)
        .build_native()?;
    let tls = match acc.smtp_security.as_str() {
        "tls" => Tls::Wrapper(params),
        "starttls" => Tls::Required(params),
        _ => Tls::None,
    };
    SmtpTransport::builder_dangerous(acc.smtp_host.as_str())
        .port(acc.smtp_port)
        .tls(tls)
        .credentials(Credentials::new(acc.username.clone(), password.to_string()))
        .timeout(Some(Duration::from_secs(25)))
        .build()
        .send(&email)
        .with_context(|| format!("couldn't send through {}:{}", acc.smtp_host, acc.smtp_port))?;
    Ok(())
}

struct Candidate {
    account_id: i64,
    http: Option<String>,
    mailto: Option<String>,
    one_click: bool,
}

/// Every (service, alias) pair a target covers.
fn pairs_for(conn: &Connection, account_id: Option<i64>, t: &Target) -> Result<Vec<(String, String)>> {
    t.check()?;
    let mut st = conn.prepare(
        "SELECT DISTINCT service, alias FROM messages \
         WHERE (?1 IS NULL OR service=?1) AND (?2 IS NULL OR alias=?2) AND (?3 IS NULL OR account_id=?3) ORDER BY 1, 2",
    )?;
    let v = st
        .query_map(params![t.domain, t.alias, account_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(v)
}

/// The newest message from this sender to this alias that offers a way out.
fn candidate(conn: &Connection, account_id: Option<i64>, domain: &str, alias: &str) -> Result<Option<Candidate>> {
    let mut st = conn.prepare(
        "SELECT account_id, unsub_http, unsub_mailto, unsub_one_click FROM messages \
         WHERE service=?1 AND alias=?2 AND (?3 IS NULL OR account_id=?3) \
           AND (unsub_http IS NOT NULL OR unsub_mailto IS NOT NULL) \
         ORDER BY unsub_one_click DESC, date DESC LIMIT 1",
    )?;
    let mut rows = st.query(params![domain, alias, account_id])?;
    Ok(match rows.next()? {
        Some(r) => Some(Candidate { account_id: r.get(0)?, http: r.get(1)?, mailto: r.get(2)?, one_click: r.get(3)? }),
        None => None,
    })
}

fn attempt(
    conn: &Connection,
    c: &Candidate,
    password_for: &dyn Fn(i64) -> Result<String>,
) -> (String, String, Option<String>) {
    let mut notes = Vec::new();
    if c.one_click {
        if let Some(url) = &c.http {
            match one_click(url) {
                Ok(()) => return ("done".into(), "Unsubscribed with one click.".into(), None),
                Err(e) => notes.push(format!("One-click didn't work ({e}).")),
            }
        }
    }
    if let Some(link) = &c.mailto {
        let sent = (|| -> Result<String> {
            let m = parse_mailto(link)?;
            let acc = db::get_account(conn, c.account_id)?;
            send_mail(&acc, &password_for(c.account_id)?, &m)?;
            Ok(m.to)
        })();
        match sent {
            Ok(to) => return ("sent".into(), format!("Unsubscribe email sent to {to}."), None),
            Err(e) => notes.push(format!("Unsubscribe email failed: {e:#}.")),
        }
    }
    if let Some(url) = &c.http {
        notes.push("Finish in your browser.".into());
        return ("open".into(), notes.join(" "), Some(url.clone()));
    }
    ("failed".into(), notes.join(" "), None)
}

pub fn unsubscribe(
    conn: &Connection,
    account_id: Option<i64>,
    targets: &[Target],
    password_for: &dyn Fn(i64) -> Result<String>,
    step: &dyn Fn(u64, u64),
    cancel: crate::Cancel,
) -> Result<Vec<UnsubscribeResult>> {
    let mut work = Vec::new();
    for t in targets {
        work.extend(pairs_for(conn, account_id, t)?);
    }
    work.sort();
    work.dedup();
    let total = work.len() as u64;
    let mut out = Vec::new();
    for (i, (domain, alias)) in work.into_iter().enumerate() {
        // Stopping keeps the requests already sent and returns their results.
        if cancel() {
            break;
        }
        step(i as u64, total);
        let (status, detail, url) = match candidate(conn, account_id, &domain, &alias)? {
            Some(c) => attempt(conn, &c, password_for),
            None => ("none".into(), "This sender doesn't include an unsubscribe option.".into(), None),
        };
        if status != "none" {
            conn.execute(
                "INSERT OR REPLACE INTO unsubscribes (domain, alias, status, detail, at) VALUES (?,?,?,?,?)",
                params![domain, alias, status, detail, crate::now()],
            )?;
            match status.as_str() {
                "done" | "sent" => db::bump(conn, "unsubscribed", 1)?,
                "open" => db::bump(conn, "links_opened", 1)?,
                _ => {}
            }
        }
        out.push(UnsubscribeResult { domain, alias, status, detail, url });
    }
    step(total, total);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::parse_mailto;
    #[test]
    fn mailto_parts() {
        let m = parse_mailto("mailto:unsubscribe@sl.example.org?subject=123%3D&body=bye%20now").unwrap();
        assert_eq!(m.to, "unsubscribe@sl.example.org");
        assert_eq!(m.subject, "123=");
        assert_eq!(m.body, "bye now");
        let m = parse_mailto("mailto:a%2Bb@x.com").unwrap();
        assert_eq!(m.to, "a+b@x.com");
        assert_eq!(m.subject, "unsubscribe");
    }
}
