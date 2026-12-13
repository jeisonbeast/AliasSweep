//! End-to-end sync and delete against scripts/fake_imap.py.
//! Run:  python3 scripts/fake_imap.py 11143 &
//!       ALIASSWEEP_TEST_IMAP=11143 cargo test -p aliassweep-core --test e2e

use aliassweep_core::model::{Account, Target};
use aliassweep_core::{actions, db, sync};

#[test]
fn sync_group_and_delete() {
    let Ok(port) = std::env::var("ALIASSWEEP_TEST_IMAP") else {
        eprintln!("skipped: set ALIASSWEEP_TEST_IMAP to the fake server's port");
        return;
    };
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

    // Delete one alias's mail: gone locally, moved to Trash on the server.
    let target = Target { domain: Some("netflix.com".into()), alias: Some("netflix0@alias.test".into()) };
    let moved = actions::delete(&mut conn, None, &[target], &[], &|_| Ok("pw".into()), &|_| {}, &aliassweep_core::never, 3).unwrap();
    assert_eq!(moved, 18);
    let after = sync::sync_account(&mut conn, &acc, "pw", &|_| {}, &aliassweep_core::never).unwrap();
    assert_eq!((after.added, after.removed), (0, 0));
    assert_eq!(db::stats(&conn, None).unwrap().messages, 47);
    assert_eq!(db::service_detail(&conn, None, "netflix.com").unwrap().aliases.len(), 2);

    // Delete a whole service.
    let target = Target { domain: Some("acme.co.uk".into()), alias: None };
    assert_eq!(actions::delete(&mut conn, None, &[target], &[], &|_| Ok("pw".into()), &|_| {}, &aliassweep_core::never, 3).unwrap(), 20);
    assert_eq!(db::list_services(&conn, None, "").unwrap().len(), 1);

    // An alias-wide target clears what is left on that alias, whatever the service.
    let target = Target { domain: None, alias: Some("netflix1@alias.test".into()) };
    assert_eq!(actions::delete(&mut conn, None, &[target], &[], &|_| Ok("pw".into()), &|_| {}, &aliassweep_core::never, 3).unwrap(), 14);
    // A target that names nothing is refused instead of matching everything.
    let nothing = Target { domain: None, alias: None };
    assert!(actions::delete(&mut conn, None, &[nothing], &[], &|_| Ok("pw".into()), &|_| {}, &aliassweep_core::never, 3).is_err());
    assert_eq!(db::stats(&conn, None).unwrap().messages, 13);
    // Every email moved to Trash is counted: 18 + 20 + 14.
    assert_eq!(db::activity(&conn).unwrap().trashed, 52);

    // Rescan from scratch: forget what was read, then everything left comes back.
    sync::forget_mail(&conn, acc.id).unwrap();
    assert_eq!(db::stats(&conn, None).unwrap().messages, 0);
    let again = sync::sync_account(&mut conn, &acc, "pw", &|_| {}, &aliassweep_core::never).unwrap();
    assert_eq!((again.added, db::stats(&conn, None).unwrap().messages), (13, 13));

    // A connection that drops mid-move signs in again and finishes the job.
    // (The test server cuts the user "flaky" off on its first two moves.)
    acc.username = "flaky".into();
    db::save_account(&conn, &acc).unwrap();
    let target = Target { domain: None, alias: Some("netflix2@alias.test".into()) };
    let moved = actions::delete(&mut conn, None, &[target], &[], &|_| Ok("pw".into()), &|_| {}, &aliassweep_core::never, 3).unwrap();
    assert_eq!((moved, db::stats(&conn, None).unwrap().messages), (13, 0));
    assert_eq!(sync::sync_account(&mut conn, &acc, "pw", &|_| {}, &aliassweep_core::never).unwrap().added, 0);

    // A task told to stop gives up before doing more work.
    sync::forget_mail(&conn, acc.id).unwrap();
    let stopped = sync::sync_account(&mut conn, &acc, "pw", &|_| {}, &|| true).unwrap_err();
    assert!(aliassweep_core::was_stopped(&stopped));
    let target = Target { domain: None, alias: Some("netflix2@alias.test".into()) };
    let stopped = actions::delete(&mut conn, None, &[target], &[], &|_| Ok("pw".into()), &|_| {}, &|| true, 3);
    assert!(stopped.is_ok() || aliassweep_core::was_stopped(&stopped.unwrap_err()));
    let _ = std::fs::remove_file(&path);
}
