//! Deleting aliases at an alias service, against a tiny stand-in for its API.

use aliassweep_core::{db, simplelogin};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

/// Answers each request with what `reply` says for its first line, and keeps a
/// record of the lines it saw.
fn serve(reply: fn(&str) -> (u16, &'static str)) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let mut line = String::new();
            // Read the rest of the headers; these requests carry no body.
            while reader.read_line(&mut line).map(|n| n > 2).unwrap_or(false) {
                line.clear();
            }
            let first = first.trim().to_string();
            let (code, body) = reply(&first);
            log.lock().unwrap().push(first);
            let _ = write!(
                stream,
                "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (base, seen)
}

fn database(tag: &str, base: &str, kind: &str) -> rusqlite::Connection {
    let path = std::env::temp_dir().join(format!("aliassweep-alias-{tag}-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let conn = db::open(&path).unwrap();
    conn.execute("INSERT INTO sl_instances (id, name, base_url, kind) VALUES (1, 'x', ?, ?)", [base, kind]).unwrap();
    conn
}

#[test]
fn deletes_simplelogin_aliases() {
    let (base, seen) = serve(|line| match line {
        l if l.starts_with("DELETE /api/aliases/7 ") => (200, "{\"deleted\":true}"),
        l if l.starts_with("DELETE /api/aliases/8 ") => (404, "{\"error\":\"gone\"}"),
        _ => (500, "{}"),
    });
    let conn = database("sl", &base, "simplelogin");
    conn.execute_batch(
        "INSERT INTO sl_aliases (instance_id, alias_id, email, enabled, seen_at) VALUES \
           (1, 7, 'a@x.test', 1, 1), (1, 8, 'b@x.test', 1, 1), (1, 9, 'c@x.test', 1, 1);",
    )
    .unwrap();
    db::set_alias_mark(&conn, &["a@x.test".into()], Some("done")).unwrap();
    let key = |_: i64| -> aliassweep_core::Result<String> { Ok("k".into()) };

    // One alias: deleted there, forgotten here, counted.
    simplelogin::delete_alias(&conn, "A@x.test", &key).unwrap();
    let left = |c: &rusqlite::Connection| -> i64 { c.query_row("SELECT COUNT(*) FROM sl_aliases", [], |r| r.get(0)).unwrap() };
    assert_eq!(left(&conn), 2);
    assert_eq!(db::activity(&conn).unwrap().aliases_deleted, 1);
    let marks: i64 = conn.query_row("SELECT COUNT(*) FROM alias_marks", [], |r| r.get(0)).unwrap();
    assert_eq!(marks, 0);

    // Several: one the service no longer has (still forgotten here), one that
    // fails (the run stops and says so), and one that was never linked (skipped).
    let list = vec!["b@x.test".to_string(), "c@x.test".to_string(), "stranger@x.test".to_string()];
    let result = simplelogin::delete_aliases(&conn, &list, &key, &|_, _| {}, &aliassweep_core::never).unwrap();
    assert_eq!((result.changed, result.remaining, result.already), (1, 1, 1));
    assert!(result.stopped.unwrap().contains("500"));
    assert_eq!(left(&conn), 1);
    let lines = seen.lock().unwrap().clone();
    assert_eq!(lines.len(), 3);
    assert!(lines.iter().all(|l| l.starts_with("DELETE /api/aliases/")));
}

#[test]
fn deletes_addy_aliases_and_switches_unused_ones() {
    let (base, seen) = serve(|line| match line {
        l if l.starts_with("DELETE /api/v1/aliases/uuid-1 ") => (204, ""),
        l if l.starts_with("DELETE /api/v1/active-aliases/uuid-2 ") => (204, ""),
        _ => (500, "{}"),
    });
    let conn = database("addy", &base, "addy");
    conn.execute_batch(
        "INSERT INTO sl_aliases (instance_id, alias_id, remote_id, email, enabled, seen_at) VALUES \
           (1, 0, 'uuid-1', 'one@x.test', 1, 1), (1, 0, 'uuid-2', 'two@x.test', 1, 1);",
    )
    .unwrap();
    let key = |_: i64| -> aliassweep_core::Result<String> { Ok("k".into()) };
    simplelogin::delete_alias(&conn, "one@x.test", &key).unwrap();

    // An alias no mail was ever sent to can still be switched off by name.
    let target = aliassweep_core::model::Target { domain: None, alias: Some("two@x.test".into()) };
    let result =
        simplelogin::set_aliases_enabled(&conn, None, &[target], false, &key, &|_, _| {}, &aliassweep_core::never).unwrap();
    assert_eq!((result.changed, result.remaining), (1, 0));
    let on: bool = conn.query_row("SELECT enabled FROM sl_aliases WHERE email='two@x.test'", [], |r| r.get(0)).unwrap();
    assert!(!on);
    assert_eq!(seen.lock().unwrap().len(), 2);
}
