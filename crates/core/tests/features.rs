//! Merging, splitting, marks, the alias view and the "still mailing" check,
//! exercised on a database filled by hand (no mail server needed).

use aliassweep_core::db;
use rusqlite::{params, Connection};

fn setup() -> Connection {
    let path = std::env::temp_dir().join(format!("aliassweep-feat-{}-{:?}.sqlite", std::process::id(), std::thread::current().id()));
    let _ = std::fs::remove_file(&path);
    let conn = db::open(&path).unwrap();
    conn.execute_batch(
        "INSERT INTO accounts (id,name,email,username,imap_host,imap_port,imap_security,smtp_host,smtp_port,smtp_security) \
         VALUES (1,'t','me@t','me','h',1,'none','h',1,'none'); \
         INSERT INTO folders (id,account_id,name,enabled) VALUES (1,1,'INBOX',1);",
    )
    .unwrap();
    conn
}

fn add(conn: &Connection, uid: i64, addr: &str, name: &str, alias: &str, date: i64) {
    let domain = aliassweep_core::parse::registrable_domain(addr);
    let service = db::ServiceResolver::load(conn).unwrap().resolve(&domain, addr);
    conn.execute(
        "INSERT INTO messages (account_id,folder_id,uid,dedup_key,date,subject,from_name,from_addr,sender_domain,service,alias,unsub_http) \
         VALUES (1,1,?1,?1,?2,'s',?3,?4,?5,?6,?7,'https://x/u')",
        params![uid, date, name, addr, domain, service, alias],
    )
    .unwrap();
}

#[test]
fn merge_rename_and_separate() {
    let mut conn = setup();
    add(&conn, 1, "a@acme.com", "Acme", "one@x.test", 100);
    add(&conn, 2, "b@acme-mail.net", "Acme", "one@x.test", 100);
    add(&conn, 3, "c@acme-mail.net", "Acme", "two@x.test", 100);
    add(&conn, 4, "n@other.org", "Other", "two@x.test", 100);
    assert_eq!(db::list_services(&conn, None, "").unwrap().len(), 3);

    db::merge_services(&mut conn, &["acme.com".into(), "acme-mail.net".into()], "acme.com", Some("Acme Corp")).unwrap();
    let list = db::list_services(&conn, None, "").unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!((list[0].domain.as_str(), list[0].name.as_str(), list[0].messages, list[0].aliases), ("acme.com", "Acme Corp", 3, 2));
    let detail = db::service_detail(&conn, None, "acme.com").unwrap();
    assert_eq!(detail.merged, vec!["acme-mail.net".to_string()]);
    assert!(detail.custom_name);

    // Mail that arrives later from the merged domain lands in the merged service.
    add(&conn, 5, "d@acme-mail.net", "Acme", "one@x.test", 200);
    assert_eq!(db::service_detail(&conn, None, "acme.com").unwrap().messages, 4);
    // Searching by the custom name or the folded-in domain both find it.
    assert_eq!(db::list_services(&conn, None, "corp").unwrap().len(), 1);
    assert_eq!(db::list_services(&conn, None, "acme-mail").unwrap().len(), 1);

    db::separate_service(&conn, "acme-mail.net").unwrap();
    assert_eq!(db::list_services(&conn, None, "").unwrap().len(), 3);
    db::rename_service(&conn, "acme.com", "").unwrap();
    assert_eq!(db::service_detail(&conn, None, "acme.com").unwrap().name, "Acme");
}

#[test]
fn split_a_shared_domain() {
    let mut conn = setup();
    add(&conn, 1, "brand-a@sendgrid.net", "Brand A", "one@x.test", 100);
    add(&conn, 2, "brand-a@sendgrid.net", "Brand A", "one@x.test", 100);
    add(&conn, 3, "brand-b@sendgrid.net", "Brand B", "two@x.test", 100);
    assert_eq!(db::list_services(&conn, None, "").unwrap().len(), 1);
    db::split_domain(&mut conn, "sendgrid.net", true).unwrap();
    let list = db::list_services(&conn, None, "").unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!((list[0].domain.as_str(), list[0].name.as_str(), list[0].messages), ("brand-a@sendgrid.net", "Brand A", 2));
    assert!(db::service_detail(&conn, None, "brand-b@sendgrid.net").unwrap().is_split);
    add(&conn, 4, "brand-c@sendgrid.net", "Brand C", "one@x.test", 100);
    assert_eq!(db::list_services(&conn, None, "").unwrap().len(), 3);
    db::split_domain(&mut conn, "sendgrid.net", false).unwrap();
    let list = db::list_services(&conn, None, "").unwrap();
    assert_eq!((list.len(), list[0].domain.as_str(), list[0].messages), (1, "sendgrid.net", 4));
}

#[test]
fn marks_alias_view_and_still_mailing() {
    let conn = setup();
    let day = 86400;
    add(&conn, 1, "a@acme.com", "Acme", "shared@x.test", 10 * day);
    add(&conn, 2, "n@other.org", "Other", "shared@x.test", 10 * day);
    add(&conn, 3, "z@third.io", "Third", "shared@x.test", 10 * day);
    add(&conn, 4, "a@acme.com", "Acme", "solo@x.test", 10 * day);
    // Older mail, and one email whose date couldn't be read (stored as 0).
    add(&conn, 50, "a@acme.com", "Acme", "solo@x.test", 2 * day);
    add(&conn, 51, "a@acme.com", "Acme", "solo@x.test", 0);

    db::set_mark(&conn, &["other.org".into()], Some("keep")).unwrap();
    db::set_mark(&conn, &["third.io".into()], Some("done")).unwrap();
    let list = db::list_services(&conn, None, "").unwrap();
    let mark = |d: &str| list.iter().find(|s| s.domain == d).unwrap().mark.clone();
    assert_eq!((mark("acme.com"), mark("other.org"), mark("third.io")), (None, Some("keep".into()), Some("done".into())));
    db::set_mark(&conn, &["third.io".into()], None).unwrap();
    assert!(db::service_detail(&conn, None, "third.io").unwrap().mark.is_none());

    // The alias view: the alias three services write to comes first.
    let aliases = db::list_aliases(&conn, None, "").unwrap();
    assert_eq!((aliases[0].alias.as_str(), aliases[0].services, aliases[0].messages), ("shared@x.test", 3, 3));
    assert_eq!(aliases[1].services, 1);
    // The oldest email is known for each row, and undated mail doesn't count as oldest.
    assert_eq!((aliases[1].first_date, aliases[1].last_date), (2 * day, 10 * day));
    let acme = db::list_services(&conn, None, "").unwrap().into_iter().find(|s| s.domain == "acme.com").unwrap();
    assert_eq!((acme.first_date, acme.last_date), (2 * day, 10 * day));
    // Emails can be listed oldest first; undated ones go last either way.
    let dates = |oldest| -> Vec<i64> {
        db::list_messages(&conn, None, None, Some("solo@x.test"), 50, oldest).unwrap().iter().map(|m| m.date).collect()
    };
    assert_eq!(dates(false), vec![10 * day, 2 * day, 0]);
    assert_eq!(dates(true), vec![2 * day, 10 * day, 0]);
    assert_eq!(db::list_messages(&conn, None, None, Some("solo@x.test"), 1, true).unwrap()[0].date, 2 * day);
    let detail = db::alias_detail(&conn, None, "shared@x.test").unwrap();
    assert_eq!(detail.services.len(), 3);
    // An alias can be marked done, and cleared again.
    db::set_alias_mark(&conn, &["Shared@x.test".into()], Some("done")).unwrap();
    assert_eq!(db::list_aliases(&conn, None, "").unwrap()[0].mark.as_deref(), Some("done"));
    assert_eq!(db::alias_detail(&conn, None, "shared@x.test").unwrap().mark.as_deref(), Some("done"));
    db::set_alias_mark(&conn, &["shared@x.test".into()], None).unwrap();
    assert!(db::list_aliases(&conn, None, "").unwrap()[0].mark.is_none());
    assert_eq!(db::list_messages(&conn, None, None, Some("shared@x.test"), 50, false).unwrap().len(), 3);

    // Aliases the alias service knows but no mail was sent to are listed as unused.
    conn.execute_batch(
        "INSERT INTO sl_instances (id, name, base_url, kind) VALUES (1, 'SL', 'http://127.0.0.1:1', 'simplelogin'); \
         INSERT INTO sl_aliases (instance_id, alias_id, email, enabled, note, seen_at) VALUES \
           (1, 7, 'never@x.test', 1, 'old forum', 1), (1, 8, 'shared@x.test', 1, NULL, 1), (1, 9, 'quiet@x.test', 0, NULL, 1);",
    )
    .unwrap();
    let unused = db::list_unused_aliases(&conn, "").unwrap();
    let names: Vec<&str> = unused.iter().map(|a| a.alias.as_str()).collect();
    assert_eq!(names, vec!["never@x.test", "quiet@x.test"]);
    assert_eq!((unused[0].messages, unused[0].sl_enabled, unused[1].sl_enabled), (0, Some(true), Some(false)));
    assert_eq!(unused[0].alias_service.as_deref(), Some("simplelogin"));
    // Search reaches the description too.
    assert_eq!(db::list_unused_aliases(&conn, "forum").unwrap().len(), 1);
    assert_eq!(db::list_unused_aliases(&conn, "nothing-like-this").unwrap().len(), 0);
    // An unused alias still has a page: no services, but its state is known.
    let never = db::alias_detail(&conn, None, "never@x.test").unwrap();
    assert_eq!((never.services.len(), never.sl_enabled, never.sl_note.as_deref()), (0, Some(true), Some("old forum")));

    // The export has one line per service and alias, after the heading.
    let csv = aliassweep_core::export::csv(&conn, None).unwrap();
    let lines: Vec<&str> = csv.lines().collect();
    assert!(lines[0].starts_with("Service,Sender domain,Alias,Emails"));
    assert_eq!(lines.len(), 1 + 4, "acme+shared, other+shared, third+shared, acme+solo");
    let solo = lines.iter().find(|l| l.contains("solo@x.test")).unwrap();
    assert!(solo.starts_with("Acme,acme.com,solo@x.test,3,"), "{solo}");
    assert!(solo.contains(",1970-01-03,1970-01-11,"), "{solo}");
    assert!(lines.iter().any(|l| l.contains("other.org") && l.ends_with(",keep,")), "{csv}");

    // Unsubscribed on day 10. Mail on day 11 is inside the grace period; day 20 is not.
    conn.execute(
        "INSERT INTO unsubscribes (domain, alias, status, detail, at) VALUES ('acme.com','shared@x.test','done','', ?)",
        [10 * day],
    )
    .unwrap();
    add(&conn, 5, "a@acme.com", "Acme", "shared@x.test", 11 * day);
    assert_eq!(db::list_services(&conn, None, "acme").unwrap()[0].mail_after_unsubscribe, 0);
    add(&conn, 6, "a@acme.com", "Acme", "shared@x.test", 20 * day);
    add(&conn, 7, "a@acme.com", "Acme", "solo@x.test", 20 * day); // a different alias: not counted
    assert_eq!(db::list_services(&conn, None, "acme").unwrap()[0].mail_after_unsubscribe, 1);
    let pair = db::alias_detail(&conn, None, "shared@x.test").unwrap().services.into_iter().find(|p| p.domain == "acme.com").unwrap();
    assert_eq!((pair.mail_after_unsubscribe, pair.unsubscribe_status.as_deref()), (1, Some("done")));
}

#[test]
fn a_new_sender_on_a_used_alias_is_flagged() {
    use aliassweep_core::leaks;
    let mut conn = setup();
    let day = 86400;
    // The first scan is the starting point: nothing is flagged, whatever is there.
    add(&conn, 1, "a@acme.com", "Acme", "one@x.test", 5 * day);
    add(&conn, 2, "a@acme.com", "Acme", "two@x.test", 5 * day);
    add(&conn, 3, "n@other.org", "Other", "two@x.test", 5 * day);
    assert_eq!(leaks::detect(&conn).unwrap(), 0);
    assert!(db::list_aliases(&conn, None, "").unwrap().iter().all(|a| a.alerts == 0));

    // Later, someone else starts writing to an alias only Acme had.
    add(&conn, 4, "n@other.org", "Other", "one@x.test", 9 * day);
    // A brand-new alias with two senders at once, and the mailbox's own address, are not leaks.
    add(&conn, 5, "a@acme.com", "Acme", "fresh@x.test", 9 * day);
    add(&conn, 6, "z@third.io", "Third", "fresh@x.test", 9 * day);
    add(&conn, 7, "a@acme.com", "Acme", "me@t", 9 * day);
    add(&conn, 8, "z@third.io", "Third", "me@t", 9 * day);
    assert_eq!(leaks::detect(&conn).unwrap(), 1);
    let detail = db::alias_detail(&conn, None, "one@x.test").unwrap();
    assert_eq!(detail.alerts.len(), 1);
    assert_eq!((detail.alerts[0].service.as_str(), detail.alerts[0].name.as_str(), detail.alerts[0].since), ("other.org", "Other", 9 * day));
    let flagged: Vec<String> =
        db::list_aliases(&conn, None, "").unwrap().into_iter().filter(|a| a.alerts > 0).map(|a| a.alias).collect();
    assert_eq!(flagged, vec!["one@x.test".to_string()]);

    // It is reported once, not on every scan.
    assert_eq!(leaks::detect(&conn).unwrap(), 0);
    assert_eq!(db::alias_detail(&conn, None, "one@x.test").unwrap().alerts.len(), 1);

    // Regrouping services by hand creates new pairs, but no new senders.
    db::merge_services(&mut conn, &["acme.com".into(), "third.io".into()], "acme.com", None).unwrap();
    assert_eq!(leaks::detect(&conn).unwrap(), 0);

    // Dismissing clears it from the list; it does not come back.
    leaks::dismiss(&conn, &["One@x.test".into()]).unwrap();
    assert!(db::alias_detail(&conn, None, "one@x.test").unwrap().alerts.is_empty());
    assert!(db::list_aliases(&conn, None, "").unwrap().iter().all(|a| a.alerts == 0));
    assert_eq!(leaks::detect(&conn).unwrap(), 0);

    // A third sender on the same alias is a new alert, and goes when its mail does.
    add(&conn, 9, "x@spam.biz", "Spam", "one@x.test", 12 * day);
    assert_eq!(leaks::detect(&conn).unwrap(), 1);
    assert_eq!(db::alias_detail(&conn, None, "one@x.test").unwrap().alerts[0].service, "spam.biz");
    conn.execute("DELETE FROM messages WHERE uid=9", []).unwrap();
    assert_eq!(leaks::detect(&conn).unwrap(), 0);
    let left: i64 = conn.query_row("SELECT COUNT(*) FROM leak_alerts WHERE service='spam.biz'", [], |r| r.get(0)).unwrap();
    assert_eq!(left, 0);
}
