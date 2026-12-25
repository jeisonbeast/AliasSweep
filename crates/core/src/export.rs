//! A spreadsheet-friendly record of what the mailbox holds: one line per
//! service and alias, saying which address each company writes to.

use anyhow::Result;
use rusqlite::{params, Connection};

fn cell(value: &str) -> String {
    // Spreadsheets run a cell that starts with one of these as a formula. Email
    // subjects and sender names come from strangers, so defuse them.
    let risky = value.starts_with(['=', '+', '-', '@', '\t', '\r']);
    let value = if risky { format!("'{value}") } else { value.to_string() };
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value
    }
}

/// A day as YYYY-MM-DD (UTC); empty for "no date".
pub fn date(secs: i64) -> String {
    if secs <= 0 {
        return String::new();
    }
    // Days since 1970 to a calendar date (the civil-from-days method), in UTC.
    let z = secs.div_euclid(86400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The whole index as CSV text, largest first.
pub fn csv(conn: &Connection, account_id: Option<i64>) -> Result<String> {
    let mut st = conn.prepare(
        "SELECT m.service, (SELECT n.name FROM service_names n WHERE n.service=m.service), m.alias, \
           COUNT(DISTINCT m.dedup_key), COALESCE(SUM(m.size), 0), \
           COALESCE(MIN(NULLIF(m.date, 0)), 0), MAX(m.date), \
           (SELECT u.status FROM unsubscribes u WHERE u.domain=m.service AND u.alias=m.alias), \
           (SELECT s.enabled FROM sl_aliases s WHERE s.email=m.alias LIMIT 1), \
           (SELECT s.note FROM sl_aliases s WHERE s.email=m.alias LIMIT 1), \
           (SELECT k.mark FROM service_marks k WHERE k.service=m.service), \
           (SELECT k.mark FROM alias_marks k WHERE k.alias=m.alias) \
         FROM messages m WHERE (?1 IS NULL OR m.account_id=?1) \
         GROUP BY m.service, m.alias ORDER BY 4 DESC, 1, 3",
    )?;
    let mut out = String::from(
        "Service,Sender domain,Alias,Emails,Size (KB),Oldest email,Newest email,Unsubscribed,Alias status,Alias description,Service mark,Alias mark\r\n",
    );
    let rows = st.query_map(params![account_id], |r| {
        let service: String = r.get(0)?;
        let custom: Option<String> = r.get(1)?;
        let status: Option<String> = r.get(7)?;
        let enabled: Option<bool> = r.get(8)?;
        Ok([
            cell(&custom.unwrap_or_else(|| crate::db::service_name(&service))),
            cell(&service),
            cell(&r.get::<_, String>(2)?),
            r.get::<_, i64>(3)?.to_string(),
            ((r.get::<_, i64>(4)? + 512) / 1024).to_string(),
            date(r.get(5)?),
            date(r.get(6)?),
            match status.as_deref() {
                Some("done") | Some("sent") => "yes".to_string(),
                _ => String::new(),
            },
            match enabled {
                Some(true) => "on".to_string(),
                Some(false) => "off".to_string(),
                None => String::new(),
            },
            cell(&r.get::<_, Option<String>>(9)?.unwrap_or_default()),
            r.get::<_, Option<String>>(10)?.unwrap_or_default(),
            r.get::<_, Option<String>>(11)?.unwrap_or_default(),
        ])
    })?;
    for row in rows {
        out.push_str(&row?.join(","));
        out.push_str("\r\n");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_cells() {
        assert_eq!(date(0), "");
        assert_eq!(date(86400 * 365), "1971-01-01");
        assert_eq!(date(1_798_156_800), "2026-12-25");
        assert_eq!(date(951_782_400), "2000-02-29");
        assert_eq!(cell("plain"), "plain");
        assert_eq!(cell("a, \"b\""), "\"a, \"\"b\"\"\"");
        assert_eq!(cell("=HYPERLINK(1)"), "'=HYPERLINK(1)");
    }
}
