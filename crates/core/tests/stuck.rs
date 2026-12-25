//! A mail server that locks up mid-move and answers nobody until it is
//! restarted, which is what Proton Mail Bridge can do after a very large
//! number of moves. Needs scripts/fake_imap.py on the port in
//! ALIASSWEEP_TEST_IMAP_STUCK (its own copy, so other tests don't share it).

use aliassweep_core::model::{Account, DeleteOptions, Progress, Target};
use aliassweep_core::{actions, db, sync};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

fn port() -> Option<u16> {
    std::env::var("ALIASSWEEP_TEST_IMAP_STUCK").ok()?.parse().ok()
}

fn tell(port: u16, word: &str) {
    let mut tcp = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    tcp.write_all(format!("r {word}\r\n").as_bytes()).unwrap();
    let mut buf = [0u8; 256];
    let _ = tcp.read(&mut buf);
}

/// What restarting the server means here: one word to the test server.
fn restart_server(port: u16) {
    tell(port, "XREVIVE");
}

/// Makes the test server lock up on the next move.
fn arm(port: u16) {
    tell(port, "XARM");
}

fn mailbox(port: u16, name: &str) -> (rusqlite::Connection, Account) {
    let path = std::env::temp_dir().join(format!("aliassweep-stuck-{name}-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let mut conn = db::open(&path).unwrap();
    let mut acc = Account {
        id: 0, name: "T".into(), email: "me@test".into(), username: "me".into(), imap_host: "127.0.0.1".into(),
        imap_port: port, imap_security: "none".into(), smtp_host: "x".into(), smtp_port: 1, smtp_security: "none".into(),
        accept_invalid_certs: true, last_sync: None,
    };
    acc.id = db::save_account(&conn, &acc).unwrap();
    sync::sync_account(&mut conn, &acc, "pw", &|_| {}, &aliassweep_core::never).unwrap();
    acc.username = "wedge".into();
    db::save_account(&conn, &acc).unwrap();
    (conn, acc)
}

#[test]
fn a_stuck_server_is_restarted_and_the_move_finishes() {
    let Some(port) = port() else { return };
    // The waits involved are minutes long; run them 30 times faster.
    std::env::set_var("ALIASSWEEP_TEST_HURRY", "30");
    let all = DeleteOptions::default();
    let said = Mutex::new(Vec::<String>::new());
    let note = |p: Progress| {
        if p.phase == "delete-wait" {
            said.lock().unwrap().push(p.folder);
        }
    };

    // 1. Allowed to restart the server: it does, once, and finishes.
    let (mut conn, _) = mailbox(port, "a");
    arm(port);
    let restarts = AtomicU32::new(0);
    let revive = || -> aliassweep_core::Result<()> {
        restarts.fetch_add(1, Ordering::Relaxed);
        restart_server(port);
        Ok(())
    };
    let target = Target { domain: Some("netflix.com".into()), alias: Some("netflix0@alias.test".into()) };
    let started = Instant::now();
    let moved = actions::delete(&mut conn, None, &[target], &[], &all, &|_| Ok("pw".into()), &note, &aliassweep_core::never, 3, Some(&revive)).unwrap();
    assert!(moved > 0);
    assert_eq!(restarts.load(Ordering::Relaxed), 1, "{:?} after {:?}", said.lock().unwrap(), started.elapsed());
    // It waited the four (here: 8 s) minutes that tell stuck from slow, not the old twenty.
    assert!(started.elapsed() >= Duration::from_secs(7) && started.elapsed() < Duration::from_secs(30), "{:?}", started.elapsed());
    assert!(said.lock().unwrap().iter().any(|n| n.contains("restarting it")), "{:?}", said.lock().unwrap());
    let target = Target { domain: Some("netflix.com".into()), alias: Some("netflix0@alias.test".into()) };
    assert_eq!(actions::preview(&conn, None, &[target], &all).unwrap().selected, 0);

    // 2. Not allowed to restart it: the status says what to do, the job keeps
    // waiting, and when a person restarts the server it carries on by itself.
    said.lock().unwrap().clear();
    let (mut conn, _) = mailbox(port, "b");
    arm(port);
    let target = Target { domain: None, alias: Some("netflix2@alias.test".into()) };
    let person = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(14));
        restart_server(port);
    });
    let moved = actions::delete(&mut conn, None, &[target], &[], &all, &|_| Ok("pw".into()), &note, &aliassweep_core::never, 3, None).unwrap();
    person.join().unwrap();
    assert!(moved > 0);
    assert!(said.lock().unwrap().iter().any(|n| n.contains("Restart Bridge")), "{:?}", said.lock().unwrap());

    // 3. Stop is immediate even while the server is silent.
    let (mut conn, _) = mailbox(port, "c");
    arm(port);
    let target = Target { domain: None, alias: Some("acme@alias.test".into()) };
    let asked = Instant::now();
    let stop = move || asked.elapsed() > Duration::from_secs(2);
    let stopped = actions::delete(&mut conn, None, &[target], &[], &all, &|_| Ok("pw".into()), &|_| {}, &stop, 3, None);
    assert!(asked.elapsed() < Duration::from_secs(7), "stopping took {:?}", asked.elapsed());
    assert!(aliassweep_core::was_stopped(&stopped.unwrap_err()));
    restart_server(port);
}
