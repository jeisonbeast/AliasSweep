//! Opening one email to look at before deciding what to do with it. The
//! message is read from the server when asked for, turned into plain text and
//! handed to the interface. Nothing of it is stored, and nothing in it is
//! loaded or run: no images, no links followed, no web formatting.

use crate::imap_client;
use crate::model::MessagePreview;
use anyhow::{anyhow, Result};
use mailparse::{DispositionType, MailHeaderMap, ParsedMail};
use rusqlite::Connection;

/// How much of a message is downloaded. Enough for the text of nearly any
/// email; a big attachment after it is not worth fetching just to look.
const READ_LIMIT: usize = 384 * 1024;
/// How much text is shown.
const TEXT_LIMIT: usize = 40_000;

fn entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "ndash" => '\u{2013}',
        "mdash" => '\u{2014}',
        "hellip" => '\u{2026}',
        "lsquo" => '\u{2018}',
        "rsquo" => '\u{2019}',
        "ldquo" => '\u{201C}',
        "rdquo" => '\u{201D}',
        "copy" => '\u{a9}',
        "reg" => '\u{ae}',
        "trade" => '\u{2122}',
        "euro" => '\u{20AC}',
        "pound" => '\u{a3}',
        "bull" | "middot" => '\u{b7}',
        "zwnj" | "zwj" | "shy" => '\u{200B}',
        _ => {
            let code = name.strip_prefix('#')?;
            let n = match code.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => code.parse().ok()?,
            };
            char::from_u32(n)?
        }
    })
}

/// Web formatting to readable text: tags go, block ends become line breaks,
/// and the contents of style, script and head are dropped altogether.
pub fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 3);
    let lower = html.to_ascii_lowercase();
    let mut i = 0;
    while i < html.len() {
        let rest = &html[i..];
        if rest.starts_with("<!--") {
            i += rest.find("-->").map(|n| n + 3).unwrap_or(rest.len());
        } else if rest.starts_with('<') && rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?')) {
            let end = rest.find('>').map(|n| n + 1).unwrap_or(rest.len());
            let tag = lower[i + 1..i + end].trim_end_matches('>').trim_end_matches('/').trim();
            let name = tag.trim_start_matches('/').split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("");
            i += end;
            if !tag.starts_with('/') && matches!(name, "style" | "script" | "head" | "title") {
                let close = format!("</{name}");
                i = lower[i..].find(&close).map(|n| i + n).unwrap_or(html.len());
            } else if matches!(name, "br" | "p" | "div" | "tr" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "table" | "ul" | "ol" | "blockquote" | "hr") {
                out.push('\n');
            } else if matches!(name, "td" | "th") {
                out.push(' ');
            }
        } else if let Some(after) = rest.strip_prefix('&') {
            let end = after.find(|c: char| !(c.is_ascii_alphanumeric() || c == '#')).unwrap_or(after.len());
            match entity(&after[..end]) {
                Some(c) if after[end..].starts_with(';') => {
                    out.push(c);
                    i += end + 2;
                }
                _ => {
                    out.push('&');
                    i += 1;
                }
            }
        } else {
            let c = rest.chars().next().unwrap_or(' ');
            // Raw line breaks in web formatting are only spacing.
            out.push(if c == '\n' || c == '\r' || c == '\t' { ' ' } else { c });
            i += c.len_utf8();
        }
    }
    tidy(&out)
}

/// Removes the filler mailers pad with: invisible characters, runs of spaces,
/// and more than one blank line in a row.
fn tidy(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blank = 0;
    for line in text.lines() {
        let line: String = line
            .chars()
            .filter(|c| !matches!(c, '\u{200B}'..='\u{200F}' | '\u{2060}' | '\u{FEFF}' | '\u{34F}' | '\u{AD}'))
            .map(|c| if c == '\u{a0}' { ' ' } else { c })
            .collect();
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            blank += 1;
            if blank > 1 || out.is_empty() {
                continue;
            }
        } else {
            blank = 0;
        }
        out.push_str(&line);
        out.push('\n');
    }
    out.trim_end().to_string()
}

struct Parts {
    plain: Option<String>,
    html: Option<String>,
    attachments: Vec<String>,
}

fn walk(part: &ParsedMail, found: &mut Parts) {
    if !part.subparts.is_empty() {
        for sub in &part.subparts {
            walk(sub, found);
        }
        return;
    }
    let disposition = part.get_content_disposition();
    let name = disposition.params.get("filename").cloned().or_else(|| part.ctype.params.get("name").cloned());
    let kind = part.ctype.mimetype.to_ascii_lowercase();
    if disposition.disposition == DispositionType::Attachment || (name.is_some() && !kind.starts_with("text/")) {
        found.attachments.push(name.unwrap_or_else(|| kind.clone()));
        return;
    }
    let Ok(body) = part.get_body() else { return };
    if kind == "text/plain" && found.plain.is_none() {
        found.plain = Some(body);
    } else if kind == "text/html" && found.html.is_none() {
        found.html = Some(body);
    }
}

/// Turns the raw bytes of a message (possibly cut short) into a preview.
pub fn preview(raw: &[u8], truncated: bool) -> Result<MessagePreview> {
    let mail = mailparse::parse_mail(raw).map_err(|_| anyhow!("This email couldn't be read."))?;
    let header = |name: &str| mail.headers.get_first_value(name).unwrap_or_default();
    let mut found = Parts { plain: None, html: None, attachments: Vec::new() };
    walk(&mail, &mut found);
    // The plain version is what the sender meant to be read as text. Some
    // mailers put only "view this in a browser" there; then the web version says more.
    let plain = found.plain.map(|p| tidy(&p)).filter(|p| !p.is_empty());
    let html = found.html.map(|h| html_to_text(&h)).filter(|h| !h.is_empty());
    let mut text = match (plain, html) {
        (Some(p), Some(h)) if p.len() < 200 && h.len() > p.len() * 3 => h,
        (Some(p), _) => p,
        (None, Some(h)) => h,
        (None, None) => String::new(),
    };
    let mut cut = truncated;
    if text.len() > TEXT_LIMIT {
        let mut end = TEXT_LIMIT;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        cut = true;
    }
    Ok(MessagePreview {
        subject: header("Subject"),
        from: header("From"),
        to: header("To"),
        date: mailparse::dateparse(&header("Date")).unwrap_or(0),
        text,
        truncated: cut,
        attachments: found.attachments,
    })
}

/// Reads one email from its mailbox. `id` is a row of the local index.
pub fn read_message(conn: &Connection, id: i64, password_for: &dyn Fn(i64) -> Result<String>) -> Result<MessagePreview> {
    let (account_id, folder, uid): (i64, String, u32) = conn
        .query_row(
            "SELECT m.account_id, f.name, m.uid FROM messages m JOIN folders f ON f.id=m.folder_id WHERE m.id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|_| anyhow!("That email is no longer in the list. Check for new mail and try again."))?;
    let acc = crate::db::get_account(conn, account_id)?;
    let mut s = imap_client::connect(&acc, &password_for(account_id)?)?;
    // Read-only: looking at an email must not mark it as read.
    s.examine(&folder).map_err(|e| anyhow!(e).context(format!("While opening the folder \"{folder}\"")))?;
    let fetched = s.uid_fetch(uid.to_string(), format!("(UID BODY.PEEK[]<0.{READ_LIMIT}>)"))?;
    let raw = fetched
        .iter()
        .find_map(|f| f.body())
        .ok_or_else(|| anyhow!("That email is no longer in the mailbox. Check for new mail to refresh the list."))?;
    let out = preview(raw, raw.len() >= READ_LIMIT);
    let _ = s.logout();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_formatting_becomes_text() {
        let html = "<html><head><title>x</title><style>p{color:red}</style></head><body>\
            <!-- hidden --><p>Hello&nbsp;<b>Jo</b> &amp; co.</p><script>alert(1)</script>\
            <div>Save 20&#37; &mdash; today</div><br><br><br><a href=\"https://x.test/t?u=1\">Shop now</a>&zwnj;&zwnj;</body></html>";
        assert_eq!(html_to_text(html), "Hello Jo & co.\n\nSave 20% \u{2014} today\n\nShop now");
        assert_eq!(html_to_text("a < b &unknown; c &amp d"), "a < b &unknown; c &amp d");
    }

    #[test]
    fn picks_the_readable_part_and_lists_attachments() {
        let raw = b"From: Shop <news@shop.test>\r\nTo: me@alias.test\r\nSubject: Hi\r\nDate: Tue, 01 Dec 2026 10:00:00 +0000\r\n\
            MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n\
            --b\r\nContent-Type: multipart/alternative; boundary=\"c\"\r\n\r\n\
            --c\r\nContent-Type: text/plain\r\n\r\nPlain words here.\r\n\
            --c\r\nContent-Type: text/html\r\n\r\n<p>Web words</p>\r\n--c--\r\n\
            --b\r\nContent-Type: application/pdf; name=\"bill.pdf\"\r\nContent-Disposition: attachment; filename=\"bill.pdf\"\r\n\r\nJVBERi0=\r\n--b--\r\n";
        let p = preview(raw, false).unwrap();
        assert_eq!((p.subject.as_str(), p.text.as_str(), p.truncated), ("Hi", "Plain words here.", false));
        assert_eq!(p.attachments, vec!["bill.pdf".to_string()]);
        assert_eq!(p.from, "Shop <news@shop.test>");
        assert!(p.date > 0);
        // A message cut off part-way still shows what arrived.
        let cut = preview(&raw[..raw.len() - 60], true).unwrap();
        assert!(cut.truncated && cut.text.starts_with("Plain words"));
    }
}
