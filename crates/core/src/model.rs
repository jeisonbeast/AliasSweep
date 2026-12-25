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
    /// The service key: a sender domain, or a sender address for a split domain.
    pub domain: String,
    pub name: String,
    pub messages: i64,
    pub aliases: i64,
    pub last_date: i64,
    /// Date of the oldest email, or 0 when none has a readable date.
    pub first_date: i64,
    /// Space the emails take in the mailbox, in bytes (0 until sizes are read).
    pub bytes: i64,
    /// Known data breaches at this service (from the public breach list, when loaded).
    pub breaches: i64,
    pub can_unsubscribe: bool,
    pub unsubscribed_aliases: i64,
    /// "keep", "done" or nothing.
    pub mark: Option<String>,
    /// Emails that arrived after an unsubscribe should have taken effect.
    pub mail_after_unsubscribe: i64,
    /// Aliases of this service that are in a linked alias account and still on.
    pub aliases_on: i64,
}

/// One service writing to one alias. Shown as a row under a service
/// (one row per alias) and under an alias (one row per service).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pair {
    pub domain: String,
    pub name: String,
    pub alias: String,
    pub messages: i64,
    pub last_date: i64,
    pub via_simplelogin: bool,
    pub can_unsubscribe: bool,
    pub unsubscribed_at: Option<i64>,
    pub unsubscribe_status: Option<String>,
    pub mail_after_unsubscribe: i64,
    pub sender_blocked: bool,
    /// Some(true/false) when the alias is known to a linked SimpleLogin instance.
    pub sl_enabled: Option<bool>,
    pub sl_note: Option<String>,
    /// Which linked alias service owns the alias: "simplelogin", "addy" or nothing.
    pub alias_service: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceDetail {
    pub domain: String,
    pub name: String,
    pub custom_name: bool,
    pub messages: i64,
    pub bytes: i64,
    pub breaches: Vec<BreachInfo>,
    pub mark: Option<String>,
    pub senders: Vec<String>,
    /// Sender domains merged into this service, beyond its own.
    pub merged: Vec<String>,
    /// True when this service is one sender address carved out of a shared domain.
    pub is_split: bool,
    pub aliases: Vec<Pair>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AliasSummary {
    pub alias: String,
    /// "done" or nothing.
    pub mark: Option<String>,
    pub messages: i64,
    pub services: i64,
    pub last_date: i64,
    /// Date of the oldest email, or 0 when none has a readable date.
    pub first_date: i64,
    pub bytes: i64,
    pub sl_enabled: Option<bool>,
    pub sl_note: Option<String>,
    /// Which linked alias service owns the alias: "simplelogin", "addy" or nothing.
    pub alias_service: Option<String>,
    /// Breaches this address was found in, when it has been checked.
    pub breaches: i64,
    /// Senders that started writing to this alias after it was already in use, not yet dismissed.
    pub alerts: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AliasDetail {
    pub alias: String,
    pub mark: Option<String>,
    pub messages: i64,
    pub bytes: i64,
    pub sl_enabled: Option<bool>,
    pub sl_note: Option<String>,
    pub alias_service: Option<String>,
    pub breaches: Vec<BreachInfo>,
    /// When this address was last checked for breaches, if ever.
    pub breach_checked_at: Option<i64>,
    pub alerts: Vec<LeakAlert>,
    pub services: Vec<Pair>,
}

/// One known data breach, as Have I Been Pwned describes it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BreachInfo {
    pub name: String,
    pub title: String,
    pub domain: String,
    /// YYYY-MM-DD, or empty when unknown.
    pub date: String,
    pub accounts: i64,
    /// What was exposed: "Email addresses", "Passwords" and so on.
    pub data: Vec<String>,
}

/// A sender that began writing to an alias other senders already used.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeakAlert {
    pub service: String,
    pub name: String,
    /// Date of that sender's first email to the alias.
    pub since: i64,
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
    pub size: i64,
}

/// One email opened to look at before deciding. Read from the server when
/// asked for and never stored.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessagePreview {
    pub subject: String,
    pub from: String,
    pub to: String,
    pub date: i64,
    /// The message as plain text. Web formatting, images and links' targets are left out.
    pub text: String,
    /// True when the email was longer than what was read.
    pub truncated: bool,
    pub attachments: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub messages: i64,
    pub services: i64,
    pub aliases: i64,
    pub bytes: i64,
}

/// What an action applies to: a whole service, a whole alias, or one
/// service on one alias. At least one of the two must be set.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub alias: Option<String>,
}

impl Target {
    pub fn check(&self) -> anyhow::Result<()> {
        if self.domain.is_none() && self.alias.is_none() {
            anyhow::bail!("Nothing was selected.");
        }
        Ok(())
    }
}

/// Narrows a move to Trash to part of what the targets cover.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeleteOptions {
    /// Only mail dated before this moment (seconds since 1970). Mail without a
    /// readable date is never treated as old.
    pub before: Option<i64>,
    /// Leave the newest N emails of each target where they are.
    pub keep_newest: Option<u32>,
    /// Leave mail from services marked "keep" alone.
    pub spare_kept: bool,
}

/// What a move to Trash would do, worked out without touching anything.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletePreview {
    /// Emails that would be moved.
    pub selected: i64,
    pub bytes: i64,
    /// Emails the targets cover in all, before any narrowing.
    pub total: i64,
    /// Emails the targets cover that come from services marked "keep",
    /// whether or not the options spare them.
    pub spared: i64,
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
    /// "simplelogin" or "addy".
    #[serde(default = "default_kind")]
    pub kind: String,
    pub name: String,
    pub base_url: String,
    #[serde(default)]
    pub last_sync: Option<i64>,
    #[serde(default)]
    pub aliases: i64,
}

fn default_kind() -> String {
    "simplelogin".into()
}

/// What the user has done with the app so far.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub trashed: i64,
    pub unsubscribed: i64,
    pub links_opened: i64,
    pub aliases_off: i64,
    pub senders_blocked: i64,
    pub aliases_deleted: i64,
}
