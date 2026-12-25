//! Have I Been Pwned, against a tiny stand-in for its API.

use aliassweep_core::{db, hibp};
use rusqlite::{params, Connection};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

const CATALOG: &str = r#"[
 {"Name":"Acme2019","Title":"Acme","Domain":"www.acme.co.uk","BreachDate":"2019-05-24","PwnCount":137000,"DataClasses":["Email addresses","Passwords"],"IsVerified":true},
 {"Name":"Acme2023","Title":"Acme (2023)","Domain":"acme.co.uk","BreachDate":"2023-01-02","PwnCount":5,"DataClasses":["Email addresses"]},
 {"Name":"Collection","Title":"A combo list","Domain":"","BreachDate":"2020-01-01","PwnCount":9,"DataClasses":["Email addresses"]},
 {"Name":"Other","Title":"Other","Domain":"other.org","BreachDate":"2021-03-04","PwnCount":77,"DataClasses":["Names"]}
]"#;

/// The requests the stand-in saw: each path with the key header that came with it.
type Seen = Arc<Mutex<Vec<(String, String)>>>;

/// Serves the stand-in API. Returns its base URL and what it was asked.
fn serve() -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let (mut key, mut line) = (String::new(), String::new());
            while reader.read_line(&mut line).map(|n| n > 2).unwrap_or(false) {
                if let Some(v) = line.to_lowercase().strip_prefix("hibp-api-key:") {
                    key = v.trim().to_string();
                }
                line.clear();
            }
            let path = first.split(' ').nth(1).unwrap_or("").to_string();
            let asked_before = log.lock().unwrap().iter().filter(|(p, _)| p == &path).count();
            log.lock().unwrap().push((path.clone(), key.clone()));
            let (code, extra, body): (u16, &str, &str) = if path == "/breaches" {
                (200, "", CATALOG)
            } else if key != "good" {
                (401, "", "")
            } else if path == "/subscription/status" {
                (200, "", r#"{"SubscriptionName":"Core 1","Rpm":10}"#)
            } else if path.starts_with("/breachedaccount/in-two%40x.test") {
                (200, "", r#"[{"Name":"Acme2019"},{"Name":"Collection"}]"#)
            } else if path.starts_with("/breachedaccount/slow%40x.test") && asked_before == 0 {
                // The first time, "too many requests": wait a second and ask again.
                (429, "Retry-After: 0\r\n", "")
            } else if path.starts_with("/breachedaccount/slow%40x.test") {
                (200, "", r#"[{"Name":"NotInTheList"}]"#)
            } else if path.starts_with("/breachedaccount/broken%40x.test") {
                (503, "", "")
            } else {
                (404, "", "")
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (base, seen)
}

fn database(tag: &str) -> Connection {
    let path = std::env::temp_dir().join(format!("aliassweep-hibp-{tag}-{}.sqlite", std::process::id()));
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

fn mail(conn: &Connection, uid: i64, domain: &str, alias: &str) {
    conn.execute(
        "INSERT INTO messages (account_id,folder_id,uid,dedup_key,date,subject,from_name,from_addr,sender_domain,service,alias) \
         VALUES (1,1,?1,?1,100,'s','n',?2,?3,?3,?4)",
        params![uid, format!("a@{domain}"), domain, alias],
    )
    .unwrap();
}

#[test]
fn the_public_list_marks_breached_services() {
    let (base, seen) = serve();
    let mut conn = database("list");
    mail(&conn, 1, "acme.co.uk", "in-two@x.test");
    mail(&conn, 2, "safe.io", "clean@x.test");
    mail(&conn, 3, "partner.net", "clean@x.test");
    // Before the list is loaded nothing is marked.
    assert!(db::list_services(&conn, None, "").unwrap().iter().all(|s| s.breaches == 0));

    assert_eq!(hibp::refresh_catalog(&mut conn, &base).unwrap(), 4);
    // The list is public: no key is sent for it.
    assert_eq!(seen.lock().unwrap().clone(), vec![("/breaches".to_string(), String::new())]);
    let count = |conn: &Connection, d: &str| db::list_services(conn, None, "").unwrap().into_iter().find(|s| s.domain == d).unwrap().breaches;
    // "www.acme.co.uk" in the list is the same company as mail from acme.co.uk.
    assert_eq!((count(&conn, "acme.co.uk"), count(&conn, "safe.io")), (2, 0));
    let detail = db::service_detail(&conn, None, "acme.co.uk").unwrap();
    let titles: Vec<&str> = detail.breaches.iter().map(|b| b.title.as_str()).collect();
    assert_eq!(titles, vec!["Acme (2023)", "Acme"], "newest first");
    assert_eq!(detail.breaches[1].data, vec!["Email addresses".to_string(), "Passwords".to_string()]);
    assert_eq!((detail.breaches[1].accounts, detail.breaches[1].date.as_str()), (137000, "2019-05-24"));
    // A service merged into another brings its breaches with it.
    mail(&conn, 4, "other.org", "clean@x.test");
    db::merge_services(&mut conn, &["safe.io".into(), "other.org".into()], "safe.io", None).unwrap();
    assert_eq!(count(&conn, "safe.io"), 1);
    let status = hibp::status(&conn).unwrap();
    assert_eq!((status.catalog, status.addresses, status.unchecked, status.breached), (4, 2, 2, 0));
    assert!(status.catalog_at.is_some());
}

#[test]
fn addresses_are_checked_at_the_plans_pace() {
    let (base, seen) = serve();
    let mut conn = database("check");
    mail(&conn, 1, "acme.co.uk", "in-two@x.test");
    mail(&conn, 2, "safe.io", "clean@x.test");
    mail(&conn, 3, "safe.io", "slow@x.test");

    // A wrong key is refused before anything is sent about the user.
    assert!(hibp::plan(&base, "bad").unwrap_err().to_string().contains("rejected the API key"));
    let plan = hibp::plan(&base, "good").unwrap();
    assert_eq!((plan.name.as_str(), plan.rpm), ("Core 1", 10));

    // Every known address, quickly for the test. One is found twice, one not at
    // all, and one makes the service say "too many requests" before it answers.
    let started = std::time::Instant::now();
    let r = hibp::check_addresses(&mut conn, &base, "good", None, false, Some(600), &|_, _| {}, &aliassweep_core::never).unwrap();
    assert_eq!((r.checked, r.breached, r.fresh, r.remaining, r.stopped.clone()), (3, 2, 0, 0, None), "{r:?}");
    assert!(started.elapsed().as_millis() >= 200, "requests are spaced out");
    let found = db::alias_detail(&conn, None, "in-two@x.test").unwrap();
    let names: Vec<&str> = found.breaches.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, vec!["Collection", "Acme2019"], "newest first");
    assert!(found.breach_checked_at.is_some());
    let clean = db::alias_detail(&conn, None, "clean@x.test").unwrap();
    assert!(clean.breaches.is_empty() && clean.breach_checked_at.is_some());
    // The address that had to wait still got its answer, asked twice.
    assert_eq!(db::alias_detail(&conn, None, "slow@x.test").unwrap().breaches.len(), 1);
    let lines = seen.lock().unwrap().clone();
    assert_eq!(lines.iter().filter(|(p, _)| p.starts_with("/breachedaccount/slow")).count(), 2);
    assert!(lines.iter().filter(|(p, _)| p.starts_with("/breachedaccount/")).all(|(_, k)| k == "good"));
    // A breach the app had no details for made it fetch the public list.
    assert!(lines.iter().any(|(p, _)| p == "/breaches"));
    assert_eq!(db::alias_detail(&conn, None, "in-two@x.test").unwrap().breaches[1].title, "Acme");
    let counts: Vec<i64> = db::list_aliases(&conn, None, "").unwrap().iter().map(|a| a.breaches).collect();
    assert_eq!(counts.iter().sum::<i64>(), 3);

    // Checked a moment ago: nothing is asked again unless forced.
    let before = seen.lock().unwrap().len();
    let again = hibp::check_addresses(&mut conn, &base, "good", None, false, Some(600), &|_, _| {}, &aliassweep_core::never).unwrap();
    assert_eq!((again.checked, again.fresh), (0, 3));
    assert_eq!(seen.lock().unwrap().len(), before);
    let one = ["Clean@x.test ".to_string()];
    let forced = hibp::check_addresses(&mut conn, &base, "good", Some(&one), true, Some(600), &|_, _| {}, &aliassweep_core::never).unwrap();
    assert_eq!(forced.checked, 1);

    // A failure part-way stops the run, says why, and keeps what was learned.
    let list = ["anew@x.test".to_string(), "broken@x.test".to_string(), "new2@x.test".to_string()];
    let cut = hibp::check_addresses(&mut conn, &base, "good", Some(&list), false, Some(600), &|_, _| {}, &aliassweep_core::never).unwrap();
    assert_eq!((cut.checked, cut.remaining), (1, 2));
    assert!(cut.stopped.unwrap().contains("unavailable"));
    // Told to stop, it stops before asking anything.
    let stop = hibp::check_addresses(&mut conn, &base, "good", Some(&list), true, Some(600), &|_, _| {}, &|| true).unwrap();
    assert_eq!((stop.checked, stop.stopped.as_deref()), (0, Some("You stopped it.")));
}
