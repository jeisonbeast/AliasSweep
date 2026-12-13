//! Turns raw message headers into the handful of facts AliasSweep cares about:
//! who really sent it, which alias it was addressed to, and how to unsubscribe.

use mailparse::{addrparse, MailAddr, MailHeaderMap};

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Parsed {
    pub message_id: Option<String>,
    pub date: Option<i64>,
    pub subject: String,
    pub from_name: String,
    pub from_addr: String,
    pub sender_domain: String,
    pub alias: String,
    pub via_sl: bool,
    pub unsub_http: Option<String>,
    pub unsub_mailto: Option<String>,
    pub unsub_one_click: bool,
}

fn first_addr(value: &str) -> Option<(String, String)> {
    let list = addrparse(value).ok()?;
    for a in list.iter() {
        match a {
            MailAddr::Single(s) => {
                return Some((s.display_name.clone().unwrap_or_default(), s.addr.to_lowercase()))
            }
            MailAddr::Group(g) => {
                if let Some(s) = g.addrs.first() {
                    return Some((s.display_name.clone().unwrap_or_default(), s.addr.to_lowercase()));
                }
            }
        }
    }
    None
}

/// The registrable domain ("mail.news.netflix.com" -> "netflix.com").
pub fn registrable_domain(addr: &str) -> String {
    let host = addr.rsplit('@').next().unwrap_or(addr).trim().trim_end_matches('.').to_lowercase();
    match psl::domain_str(&host) {
        Some(d) => d.to_string(),
        None => host,
    }
}

/// Older SimpleLogin forwards carry no Original-From header; the real sender
/// is only in the display name, e.g. `Netflix - info at netflix.com`.
fn sender_from_reverse_alias_name(name: &str) -> Option<(String, String)> {
    let clean = name.trim().trim_matches('"');
    for tok in clean.split_whitespace() {
        let t = tok.trim_matches(|c| c == '<' || c == '>' || c == '(' || c == ')' || c == '"');
        if t.contains('@') && t.contains('.') {
            let label = clean.split(" - ").next().unwrap_or("").trim().to_string();
            let label = if label.contains('@') { String::new() } else { label };
            return Some((label, t.to_lowercase()));
        }
    }
    let idx = clean.rfind(" at ")?;
    let local = clean[..idx].split_whitespace().last()?;
    let domain = clean[idx + 4..].split_whitespace().next()?;
    if !domain.contains('.') {
        return None;
    }
    let label = match clean.rfind(" - ") {
        Some(i) if i < idx => clean[..i].trim().to_string(),
        _ => String::new(),
    };
    Some((label, format!("{local}@{domain}").to_lowercase()))
}

/// Splits a List-Unsubscribe header into its first https and first mailto method.
pub fn parse_list_unsubscribe(value: &str) -> (Option<String>, Option<String>) {
    let mut http = None;
    let mut mailto = None;
    let mut rest = value;
    while let Some(start) = rest.find('<') {
        let Some(len) = rest[start..].find('>') else { break };
        let method: String = rest[start + 1..start + len].split_whitespace().collect();
        let lower = method.to_lowercase();
        if lower.starts_with("https://") || lower.starts_with("http://") {
            http.get_or_insert(method);
        } else if lower.starts_with("mailto:") {
            mailto.get_or_insert(method);
        }
        rest = &rest[start + len + 1..];
    }
    (http, mailto)
}

pub fn parse_headers(raw: &[u8], account_email: &str) -> Parsed {
    let Ok((headers, _)) = mailparse::parse_headers(raw) else {
        return Parsed {
            alias: account_email.to_lowercase(),
            sender_domain: "unknown".into(),
            ..Default::default()
        };
    };
    let get = |name: &str| headers.get_first_value(name).filter(|v| !v.trim().is_empty());

    let via_sl = get("X-SimpleLogin-Type").is_some() || get("X-SimpleLogin-Envelope-To").is_some();

    let from = get("From").and_then(|v| first_addr(&v));
    let mut sender = get("X-SimpleLogin-Original-From").and_then(|v| first_addr(&v));
    if sender.is_none() && via_sl {
        if let Some((name, _)) = &from {
            sender = sender_from_reverse_alias_name(name);
        }
    }
    let (from_name, from_addr) = sender.or(from).unwrap_or_default();

    let alias = get("X-SimpleLogin-Envelope-To")
        .or_else(|| get("X-Original-To"))
        .or_else(|| get("Delivered-To"))
        .or_else(|| get("To"))
        .and_then(|v| first_addr(&v).map(|(_, a)| a))
        .filter(|a| a.contains('@'))
        .unwrap_or_else(|| account_email.to_lowercase());

    let (unsub_http, unsub_mailto) =
        get("List-Unsubscribe").map(|v| parse_list_unsubscribe(&v)).unwrap_or((None, None));
    let unsub_one_click = get("List-Unsubscribe-Post")
        .map(|v| v.to_lowercase().contains("one-click"))
        .unwrap_or(false)
        && unsub_http.as_deref().map(|u| u.to_lowercase().starts_with("https://")).unwrap_or(false);

    let sender_domain = if from_addr.contains('@') {
        registrable_domain(&from_addr)
    } else {
        "unknown".to_string()
    };

    Parsed {
        message_id: get("Message-ID").map(|v| v.trim().to_string()),
        date: get("Date").and_then(|v| mailparse::dateparse(&v).ok()),
        subject: get("Subject").unwrap_or_default().trim().to_string(),
        from_name: from_name.trim().trim_matches('"').to_string(),
        from_addr,
        sender_domain,
        alias,
        via_sl,
        unsub_http,
        unsub_mailto,
        unsub_one_click,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simplelogin_forward() {
        let raw = b"From: \"Netflix - info at mailer.netflix.com\" <ra+abc@simplelogin.co>\r\n\
To: netflix.shop42@aleeas.com\r\n\
Subject: =?UTF-8?Q?New_on_Netflix_=E2=9C=A8?=\r\n\
Date: Tue, 01 Dec 2026 10:00:00 +0000\r\n\
Message-ID: <1@netflix.com>\r\n\
X-SimpleLogin-Type: Forward\r\n\
X-SimpleLogin-Envelope-To: netflix.shop42@aleeas.com\r\n\
X-SimpleLogin-Original-From: Netflix <info@mailer.netflix.com>\r\n\
List-Unsubscribe: <https://app.simplelogin.io/dashboard/unsubscribe/encoded?data=x>\r\n\
\r\n";
        let p = parse_headers(raw, "me@proton.me");
        assert!(p.via_sl);
        assert_eq!(p.alias, "netflix.shop42@aleeas.com");
        assert_eq!(p.from_addr, "info@mailer.netflix.com");
        assert_eq!(p.sender_domain, "netflix.com");
        assert_eq!(p.from_name, "Netflix");
        assert!(p.subject.starts_with("New on Netflix"));
        assert!(p.unsub_http.is_some() && !p.unsub_one_click);
    }

    #[test]
    fn old_simplelogin_forward_without_original_from() {
        let raw = b"From: \"Shop News - news at shop.co.uk\" <ra+x@sl.example.org>\r\n\
To: a1@my.example.org\r\nX-SimpleLogin-Type: Forward\r\n\r\n";
        let p = parse_headers(raw, "me@x.com");
        assert_eq!(p.from_addr, "news@shop.co.uk");
        assert_eq!(p.sender_domain, "shop.co.uk");
        assert_eq!(p.from_name, "Shop News");
        assert_eq!(p.alias, "a1@my.example.org");
    }

    #[test]
    fn direct_mail_with_one_click() {
        let raw = b"From: Acme <news@e.acme.com>\r\nTo: Me <me+acme@gmail.com>\r\n\
Delivered-To: me+acme@gmail.com\r\n\
List-Unsubscribe: <mailto:u@acme.com?subject=unsub>,\r\n <https://acme.com/u/1>\r\n\
List-Unsubscribe-Post: List-Unsubscribe=One-Click\r\n\r\n";
        let p = parse_headers(raw, "me@gmail.com");
        assert!(!p.via_sl);
        assert_eq!(p.alias, "me+acme@gmail.com");
        assert_eq!(p.unsub_http.as_deref(), Some("https://acme.com/u/1"));
        assert_eq!(p.unsub_mailto.as_deref(), Some("mailto:u@acme.com?subject=unsub"));
        assert!(p.unsub_one_click);
    }

    #[test]
    fn falls_back_to_account_address() {
        let p = parse_headers(b"From: a@b.com\r\nTo: undisclosed-recipients:;\r\n\r\n", "Me@X.com");
        assert_eq!(p.alias, "me@x.com");
    }
}
