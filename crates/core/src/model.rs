use serde::{Deserialize, Serialize};

/// "tls" (implicit TLS), "starttls" or "none".
pub type Security = String;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    #[serde(default)]
    pub id: i64,
    pub name: String,
    pub email: String,
    pub username: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub imap_security: Security,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_security: Security,
    /// Needed for Proton Bridge, which serves a self-signed certificate on localhost.
    pub accept_invalid_certs: bool,
    #[serde(default)]
    pub last_sync: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: i64,
    pub account_id: i64,
    pub name: String,
    pub special: Option<String>,
    pub enabled: bool,
    pub messages: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceSummary {
    pub domain: String,
    pub name: String,
    pub messages: i64,
    pub aliases: i64,
    pub last_date: i64,
    pub can_unsubscribe: bool,
    pub unsubscribed_aliases: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AliasSummary {
    pub alias: String,
    pub messages: i64,
    pub last_date: i64,
    pub via_simplelogin: bool,
    pub can_unsubscribe: bool,
    pub unsubscribed_at: Option<i64>,
    pub unsubscribe_status: Option<String>,
    /// Some(true/false) when the alias is known to a linked SimpleLogin instance.
    pub sl_enabled: Option<bool>,
    pub sl_note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceDetail {
    pub domain: String,
    pub name: String,
    pub messages: i64,
    pub senders: Vec<String>,
    pub aliases: Vec<AliasSummary>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageRow {
    pub id: i64,
    pub subject: String,
    pub from_name: String,
    pub from_addr: String,
    pub alias: String,
    pub date: i64,
    pub folder: String,
    pub seen: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub messages: i64,
    pub services: i64,
    pub aliases: i64,
}

/// What an action applies to: a whole service, or one alias within it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub domain: String,
    #[serde(default)]
    pub alias: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub account_id: i64,
    pub phase: String,
    pub folder: String,
    pub done: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnsubscribeResult {
    pub domain: String,
    pub alias: String,
    /// "done" (one-click accepted), "sent" (unsubscribe email sent),
    /// "open" (needs the browser, see `url`), "none" (sender offers nothing), "failed".
    pub status: String,
    pub detail: String,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlInstance {
    #[serde(default)]
    pub id: i64,
    pub name: String,
    pub base_url: String,
    #[serde(default)]
    pub last_sync: Option<i64>,
    #[serde(default)]
    pub aliases: i64,
}
