//! End-to-end sync and delete against scripts/fake_imap.py.
//! Run:  python3 scripts/fake_imap.py 11143 &
//!       ALIASSWEEP_TEST_IMAP=11143 cargo test -p aliassweep-core --test e2e

use aliassweep_core::model::{Account, DeleteOptions, Target};
use aliassweep_core::{actions, db, reader, sync};

#[test]
fn sync_group_and_delete() {
    let Ok(port) = std::env::var("ALIASSWEEP_TEST_IMAP") else {
        eprintln!("skipped: set ALIASSWEEP_TEST_IMAP to the fake server's port");
        return;
    };
    // The pauses a struggling server calls for are real seconds; run them 30 times faster here.
    std::env::set_var("ALIASSWEEP_TEST_HURRY", "30");
    let path = std::env::temp_dir().join(format!("aliassweep-e2e-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let mut conn = db::open(&path).unwrap();
    let mut acc = Account {
        id: 0,
        name: "Test".into(),
        email: "me@test".into(),
        username: "me".into(),
        imap_host: "127.0.0.1".into(),
        imap_port: port.parse().unwrap(),
        // ALIASSWEEP_TEST_SECURITY=tls or starttls exercises the encrypted paths.
        imap_security: std::env::var("ALIASSWEEP_TEST_SECURITY").unwrap_or_else(|_| "none".into()),
        smtp_host: "127.0.0.1".into(),
        smtp_port: 1025,
        smtp_security: "none".into(),
        accept_invalid_certs: true, // the test server's certificate is self-signed
        last_sync: None,
    };
    acc.id = db::save_account(&conn, &acc).unwrap();
    assert_eq!(sync::test_connection(&acc, "pw").unwrap(), 4);

    let summary = sync::sync_account(&mut conn, &acc, "pw", &|_| {}, &aliassweep_core::never).unwrap();
    assert_eq!(summary.added, 65, "INBOX (60) + Archive (5); Trash is skipped");
    // A folder the server lists but won't open is skipped, not fatal.
    assert_eq!(summary.skipped, vec!["Ghost".to_string()]);

    let services = db::list_services(&conn, None, "").unwrap();
    assert_eq!(services.len(), 2);
    assert_eq!((services[0].domain.as_str(), services[0].messages, services[0].aliases), ("netflix.com", 45, 3));
    assert_eq!((services[1].domain.as_str(), services[1].messages, services[1].aliases), ("acme.co.uk", 20, 1));
    assert!(services[0].can_unsubscribe && !services[1].can_unsubscribe);

    let detail = db::service_detail(&conn, None, "netflix.com").unwrap();
    assert_eq!(detail.aliases[0].alias, "netflix0@alias.test");
    assert_eq!(detail.aliases[0].messages, 13 + 5);

    // Nothing new on a second pass.
    assert_eq!(sync::sync_account(&mut conn, &acc, "pw", &|_| {}, &aliassweep_core::never).unwrap().added, 0);

    // Every email's size is recorded, and adds up per service.
    assert!(db::stats(&conn, None).unwrap().bytes > 65 * 1000);
    assert!(services[0].bytes > services[1].bytes && services[1].bytes > 20 * 1000);
    // Mail scanned by an older version has no size; the next scan fills it in without re-reading anything.
    conn.execute("UPDATE messages SET size=NULL", []).unwrap();
    assert_eq!(db::stats(&conn, None).unwrap().bytes, 0);
    assert_eq!(sync::sync_account(&mut conn, &acc, "pw", &|_| {}, &aliassweep_core::never).unwrap().added, 0);
    let unmeasured: i64 = conn.query_row("SELECT COUNT(*) FROM messages WHERE size IS NULL OR size=0", [], |r| r.get(0)).unwrap();
    assert_eq!(unmeasured, 0);

    // Opening one email reads its text from the server, without storing it.
    let first = db::list_messages(&conn, None, Some("acme.co.uk"), None, 1, true).unwrap().remove(0);
    let opened = reader::read_message(&conn, first.id, &|_| Ok("pw".into())).unwrap();
    assert_eq!(opened.subject, first.subject);
    assert!(opened.text.contains("Hello from the body") && opened.text.contains("Second line.") && !opened.truncated);
    assert!(opened.from.contains("Acme") && opened.date == first.date);

    // What a move would do, worked out first. Acme has 20 emails, minutes :41 to :59 and :00.
    let acme = [Target { domain: Some("acme.co.uk".into()), alias: None }];
    let all = DeleteOptions::default();
    let p = actions::preview(&conn, None, &acme, &all).unwrap();
    assert_eq!((p.selected, p.total, p.spared), (20, 20, 0));
    assert!(p.bytes > 20 * 1000);
    // Older than 10:50 that day: :41 to :49, and :00.
    let older = DeleteOptions { before: Some(1796122200), ..Default::default() };
    assert_eq!(actions::preview(&conn, None, &acme, &older).unwrap().selected, 10);
    let keep5 = DeleteOptions { keep_newest: Some(5), ..Default::default() };
    assert_eq!(actions::preview(&conn, None, &acme, &keep5).unwrap().selected, 15);
    // Keeping more than there is moves nothing.
    let keep99 = DeleteOptions { keep_newest: Some(99), ..Default::default() };
    assert_eq!(actions::preview(&conn, None, &acme, &keep99).unwrap().selected, 0);
    // A service marked "keep" is left out of a wider sweep when asked.
    db::set_mark(&conn, &["acme.co.uk".into()], Some("keep")).unwrap();
    let both = [Target { domain: Some("netflix.com".into()), alias: None }, Target { domain: Some("acme.co.uk".into()), alias: None }];
    let spare = DeleteOptions { spare_kept: true, ..Default::default() };
    let p = actions::preview(&conn, None, &both, &spare).unwrap();
    assert_eq!((p.selected, p.total, p.spared), (45, 65, 20));
    assert_eq!(actions::delete(&mut conn, None, &acme, &[], &spare, &|_| Ok("pw".into()), &|_| {}, &aliassweep_core::never, 3, None).unwrap(), 0);
    db::set_mark(&conn, &["acme.co.uk".into()], None).unwrap();
    // Keep the newest five: fifteen go, and the five left are the latest ones.
    assert_eq!(actions::delete(&mut conn, None, &acme, &[], &keep5, &|_| Ok("pw".into()), &|_| {}, &aliassweep_core::never, 3, None).unwrap(), 15);
    let left = db::list_messages(&conn, None, Some("acme.co.uk"), None, 50, true).unwrap();
    assert_eq!(left.len(), 5);
    assert!(left.iter().all(|m| m.date >= 1796122200 + 5 * 60), "the five newest are :55 to :59");

    // Delete one alias's mail: gone locally, moved to Trash on the server.
    // The server plays overloaded here (user "busy"): after the first batch it
    // refuses the next two with "try again later". The app pauses, says so,
    // and finishes the job instead of failing or hanging.
    acc.username = "busy".into();
    db::save_account(&conn, &acc).unwrap();
    let said = std::sync::Mutex::new(Vec::<String>::new());
    let note = |p: aliassweep_core::model::Progress| {
        if p.phase == "delete-wait" {
            said.lock().unwrap().push(p.folder);
        }
    };
    let target = Target { domain: Some("netflix.com".into()), alias: Some("netflix0@alias.test".into()) };
    let started = std::time::Instant::now();
    let moved = actions::delete(&mut conn, None, &[target], &[], &all, &|_| Ok("pw".into()), &note, &aliassweep_core::never, 3, None).unwrap();
    assert_eq!(moved, 18);
    assert!(started.elapsed().as_millis() >= 1400, "it paused twice, longer the second time");
    assert!(said.lock().unwrap().iter().any(|n| n.contains("busy")), "{:?}", said.lock().unwrap());
    acc.username = "me".into();
    db::save_account(&conn, &acc).unwrap();
    let after = sync::sync_account(&mut conn, &acc, "pw", &|_| {}, &aliassweep_core::never).unwrap();
    assert_eq!((after.added, after.removed), (0, 0));
    assert_eq!(db::stats(&conn, None).unwrap().messages, 32);
    assert_eq!(db::service_detail(&conn, None, "netflix.com").unwrap().aliases.len(), 2);

    // Delete a whole service.
    let target = Target { domain: Some("acme.co.uk".into()), alias: None };
    assert_eq!(actions::delete(&mut conn, None, &[target], &[], &all, &|_| Ok("pw".into()), &|_| {}, &aliassweep_core::never, 3, None).unwrap(), 5);
    assert_eq!(db::list_services(&conn, None, "").unwrap().len(), 1);

    // An alias-wide target clears what is left on that alias, whatever the service.
    let target = Target { domain: None, alias: Some("netflix1@alias.test".into()) };
    assert_eq!(actions::delete(&mut conn, None, &[target], &[], &all, &|_| Ok("pw".into()), &|_| {}, &aliassweep_core::never, 3, None).unwrap(), 14);
    // A target that names nothing is refused instead of matching everything.
    let nothing = Target { domain: None, alias: None };
    assert!(actions::delete(&mut conn, None, &[nothing], &[], &all, &|_| Ok("pw".into()), &|_| {}, &aliassweep_core::never, 3, None).is_err());
    assert_eq!(db::stats(&conn, None).unwrap().messages, 13);
    // Every email moved to Trash is counted: 15 + 18 + 5 + 14.
    assert_eq!(db::activity(&conn).unwrap().trashed, 52);

    // Rescan from scratch: forget what was read, then everything left comes back.
    sync::forget_mail(&conn, acc.id).unwrap();
    assert_eq!(db::stats(&conn, None).unwrap().messages, 0);
    let again = sync::sync_account(&mut conn, &acc, "pw", &|_| {}, &aliassweep_core::never).unwrap();
    assert_eq!((again.added, db::stats(&conn, None).unwrap().messages), (13, 13));

    // A connection that drops mid-move signs in again and finishes the job.
    // (The test server cuts the user "flaky" off on its first two moves: once
    // before moving anything, once after the move went through but before
    // saying so. The app has to notice the mail is already gone and count it.)
    acc.username = "flaky".into();
    db::save_account(&conn, &acc).unwrap();
    let target = Target { domain: None, alias: Some("netflix2@alias.test".into()) };
    let said = std::sync::Mutex::new(Vec::<String>::new());
    let note = |p: aliassweep_core::model::Progress| {
        if p.phase == "delete-wait" {
            said.lock().unwrap().push(p.folder);
        }
    };
    let moved = actions::delete(&mut conn, None, &[target], &[], &all, &|_| Ok("pw".into()), &note, &aliassweep_core::never, 3, None).unwrap();
    assert_eq!((moved, db::stats(&conn, None).unwrap().messages), (13, 0));
    // While it waited to try again, the status line said so.
    assert!(said.lock().unwrap().iter().any(|n| n.contains("busy")), "{:?}", said.lock().unwrap());
    assert_eq!(sync::sync_account(&mut conn, &acc, "pw", &|_| {}, &aliassweep_core::never).unwrap().added, 0);

    // A task told to stop gives up before doing more work.
    sync::forget_mail(&conn, acc.id).unwrap();
    let stopped = sync::sync_account(&mut conn, &acc, "pw", &|_| {}, &|| true).unwrap_err();
    assert!(aliassweep_core::was_stopped(&stopped));
    let target = Target { domain: None, alias: Some("netflix2@alias.test".into()) };
    let stopped = actions::delete(&mut conn, None, &[target], &[], &all, &|_| Ok("pw".into()), &|_| {}, &|| true, 3, None);
    assert!(stopped.is_ok() || aliassweep_core::was_stopped(&stopped.unwrap_err()));
    let _ = std::fs::remove_file(&path);
}
