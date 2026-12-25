//! Deleting mail. "Delete" always means "move to the account's Trash folder",
//! so anything removed by mistake can still be recovered in the mail app.

use crate::imap_client::{self, uid_sets, MailSession};
use crate::model::{Account, DeleteOptions, DeletePreview, Progress, Target};
use crate::{db, stop_if, Cancel};
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant};

struct Row {
    id: i64,
    account_id: i64,
    folder: String,
    uid: u32,
}

/// Everything a target covers: ?1 service, ?2 alias, ?3 mailbox.
const COVERED: &str = "(?1 IS NULL OR m.service=?1) AND (?2 IS NULL OR m.alias=?2) AND (?3 IS NULL OR m.account_id=?3)";
/// The part of it the options leave to move: ?4 "before" date, ?5 spare kept
/// services, ?6 how many of the newest to leave. "Newest" is counted over the
/// whole target, so "keep the newest 5" keeps the same five however the rest
/// is narrowed. Mail with no readable date (0) is never counted as old.
const CHOSEN: &str = "(?4 IS NULL OR (m.date > 0 AND m.date < ?4)) \
    AND (?5 = 0 OR m.service NOT IN (SELECT service FROM service_marks WHERE mark='keep')) \
    AND (?6 IS NULL OR m.dedup_key NOT IN ( \
        SELECT x.dedup_key FROM messages x \
        WHERE (?1 IS NULL OR x.service=?1) AND (?2 IS NULL OR x.alias=?2) AND (?3 IS NULL OR x.account_id=?3) \
        GROUP BY x.dedup_key ORDER BY MAX(x.date) DESC LIMIT ?6))";

fn rows_for_target(conn: &Connection, account_id: Option<i64>, t: &Target, o: &DeleteOptions) -> Result<Vec<Row>> {
    let mut st = conn.prepare(&format!(
        "SELECT m.id, m.account_id, f.name, m.uid FROM messages m JOIN folders f ON f.id=m.folder_id \
         WHERE {COVERED} AND {CHOSEN}"
    ))?;
    let v = st
        .query_map(params![t.domain, t.alias, account_id, o.before, o.spare_kept, o.keep_newest], |r| {
            Ok(Row { id: r.get(0)?, account_id: r.get(1)?, folder: r.get(2)?, uid: r.get(3)? })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(v)
}

/// Says what a move to Trash would do with these options, without doing it.
pub fn preview(conn: &Connection, account_id: Option<i64>, targets: &[Target], o: &DeleteOptions) -> Result<DeletePreview> {
    let mut out = DeletePreview::default();
    let mut chosen = conn.prepare(&format!(
        "SELECT COUNT(DISTINCT m.dedup_key), COALESCE(SUM(m.size), 0) FROM messages m WHERE {COVERED} AND {CHOSEN}"
    ))?;
    let mut covered = conn.prepare(&format!("SELECT COUNT(DISTINCT m.dedup_key) FROM messages m WHERE {COVERED}"))?;
    let mut spared = conn.prepare(&format!(
        "SELECT COUNT(DISTINCT m.dedup_key) FROM messages m WHERE {COVERED} \
         AND m.service IN (SELECT service FROM service_marks WHERE mark='keep')"
    ))?;
    for t in targets {
        t.check()?;
        let (n, bytes): (i64, i64) = chosen
            .query_row(params![t.domain, t.alias, account_id, o.before, o.spare_kept, o.keep_newest], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        out.selected += n;
        out.bytes += bytes;
        out.total += covered.query_row(params![t.domain, t.alias, account_id], |r| r.get::<_, i64>(0))?;
        out.spared += spared.query_row(params![t.domain, t.alias, account_id], |r| r.get::<_, i64>(0))?;
    }
    Ok(out)
}

/// A message picked by hand, plus copies of the same message in other folders.
fn rows_for_id(conn: &Connection, id: i64) -> Result<Vec<Row>> {
    let mut st = conn.prepare(
        "SELECT m.id, m.account_id, f.name, m.uid FROM messages m JOIN folders f ON f.id=m.folder_id \
         WHERE m.dedup_key=(SELECT dedup_key FROM messages WHERE id=?1) \
           AND m.account_id=(SELECT account_id FROM messages WHERE id=?1)",
    )?;
    let v = st
        .query_map([id], |r| Ok(Row { id: r.get(0)?, account_id: r.get(1)?, folder: r.get(2)?, uid: r.get(3)? }))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(v)
}

/// How many connections move mail at the same time unless the user chooses
/// otherwise. Servers handle each connection separately, so several in parallel
/// finish a big job sooner than one.
pub const DEFAULT_WORKERS: usize = 3;
/// The most the app will open. Gmail allows 15 connections per account; Proton
/// Bridge sets no limit for an app like this one (its own code only caps Apple
/// Mail, at 60). Ten leaves room for the user's mail app.
pub const MAX_WORKERS: usize = 10;
/// A batch starts at this size and then grows or shrinks so each one takes a
/// few seconds: big enough to be efficient, small enough that the count moves.
const FIRST_BATCH: usize = 50;
const SMALLEST_BATCH: usize = 25;
const LARGEST_BATCH: usize = 1000;

/// How many times in a row one connection may fail before it gives up. A
/// connection that moved something since its last failure starts counting again.
const RETRIES: u32 = 5;

/// A batch slower than this means the server is struggling. (Proton Mail
/// Bridge, for one, passes every move on to Proton, which tells it to slow
/// down after a lot of them; Bridge then waits, and so does the move.)
const SLOW_BATCH: Duration = Duration::from_secs(30);
/// The pause after the first sign of trouble. It doubles each time, up to the limit.
const FIRST_PAUSE: Duration = Duration::from_secs(15);
const LONGEST_PAUSE: Duration = Duration::from_secs(120);
/// How long a connection waits for the answer to one batch before treating it as lost.
const PATIENCE: Duration = Duration::from_secs(300);
/// With no answer at all for this long (pauses not counted), the server is
/// treated as stuck rather than slow: every connection is dropped and opened
/// afresh, and Proton Mail Bridge is started again if the user allowed that.
const STUCK: Duration = Duration::from_secs(240);
/// While the server can't be reached at all (Bridge starting up, say), look again this often.
const KNOCK: Duration = Duration::from_secs(10);
/// How many times one job may start Bridge again.
const REVIVALS: u32 = 3;
/// Bridge keeps its whole mail store locked while it passes one move on to
/// Proton, so its connections take turns however many there are. More of them
/// only queue up behind each other; two is plenty.
const LOCAL_WORKERS: usize = 2;

/// Tests run the same pacing a great deal faster.
fn paced(d: Duration) -> Duration {
    static HURRY: OnceLock<u32> = OnceLock::new();
    let by = *HURRY.get_or_init(|| std::env::var("ALIASSWEEP_TEST_HURRY").ok().and_then(|v| v.parse().ok()).unwrap_or(1));
    d / by.max(1)
}

/// True for trouble with the connection itself (dropped, timed out), where
/// signing in again and repeating the batch is worth a try.
fn connection_trouble(e: &anyhow::Error) -> bool {
    e.chain().any(|cause| {
        cause.downcast_ref::<std::io::Error>().is_some()
            || matches!(cause.downcast_ref::<imap::Error>(), Some(imap::Error::Io(_) | imap::Error::ConnectionLost))
    })
}

/// True when the server answered "no" to a command. Once mail has been moving,
/// that means "not right now" far more often than "never".
fn refused(e: &anyhow::Error) -> bool {
    e.chain().any(|cause| matches!(cause.downcast_ref::<imap::Error>(), Some(imap::Error::No(_))))
}

/// How hard the job is pushing, shared by every connection. When the server
/// shows strain (a slow batch, a refusal, a lost connection) everyone pauses,
/// fewer connections carry on, and they speed up again only as the server does.
/// Pushing a struggling server harder is what makes a move hang.
struct Pace {
    most: usize,
    allowed: AtomicUsize,
    /// Seconds of the current pause; 0 when things are going well.
    pause: AtomicU64,
    resume_at: Mutex<Instant>,
    eased_at: Mutex<Option<Instant>>,
    quick_in_a_row: AtomicUsize,
    any_moved: AtomicBool,
}

impl Pace {
    fn new(most: usize) -> Self {
        Self {
            most,
            allowed: AtomicUsize::new(most),
            pause: AtomicU64::new(0),
            resume_at: Mutex::new(Instant::now()),
            eased_at: Mutex::new(None),
            quick_in_a_row: AtomicUsize::new(0),
            any_moved: AtomicBool::new(false),
        }
    }

    /// The server is struggling: halve the connections in use and pause, longer each time.
    /// Several connections usually notice the same trouble at once; that counts once.
    fn ease_off(&self) {
        let Ok(mut eased) = self.eased_at.lock() else { return };
        if eased.map(|at| at.elapsed() < paced(Duration::from_secs(10))).unwrap_or(false) || self.pausing().is_some() {
            return;
        }
        *eased = Some(Instant::now());
        drop(eased);
        let allowed = self.allowed.load(Ordering::Relaxed);
        self.allowed.store((allowed / 2).max(1), Ordering::Relaxed);
        let last = self.pause.load(Ordering::Relaxed);
        let next = if last == 0 { FIRST_PAUSE.as_secs() } else { (last * 2).min(LONGEST_PAUSE.as_secs()) };
        self.pause.store(next, Ordering::Relaxed);
        self.quick_in_a_row.store(0, Ordering::Relaxed);
        if let Ok(mut at) = self.resume_at.lock() {
            let until = Instant::now() + paced(Duration::from_secs(next));
            if until > *at {
                *at = until;
            }
        }
    }

    /// A batch went through quickly: forget the pause, and after a few of them let one more connection work.
    fn going_well(&self) {
        self.pause.store(0, Ordering::Relaxed);
        if self.quick_in_a_row.fetch_add(1, Ordering::Relaxed) + 1 >= 3 {
            self.quick_in_a_row.store(0, Ordering::Relaxed);
            let allowed = self.allowed.load(Ordering::Relaxed);
            if allowed < self.most {
                self.allowed.store(allowed + 1, Ordering::Relaxed);
            }
        }
    }

    /// Everyone waits this long, without counting it as the server struggling.
    fn hold(&self, d: Duration) {
        if let Ok(mut at) = self.resume_at.lock() {
            let until = Instant::now() + d;
            if until > *at {
                *at = until;
            }
        }
    }

    /// Start over gently after the connections were dropped: one connection, small steps.
    fn start_over(&self) {
        self.allowed.store(1, Ordering::Relaxed);
        self.quick_in_a_row.store(0, Ordering::Relaxed);
    }

    /// Time left of the current pause, if one is on.
    fn pausing(&self) -> Option<Duration> {
        let at = *self.resume_at.lock().ok()?;
        let left = at.saturating_duration_since(Instant::now());
        (!left.is_zero()).then_some(left)
    }

    /// Waits until this connection may work: the pause is over and it is one of
    /// the connections currently allowed. Returns early if the list runs dry.
    fn wait_turn(&self, index: usize, list: &Mutex<VecDeque<(String, u32)>>, cancel: Cancel) -> Result<()> {
        loop {
            stop_if(cancel)?;
            let empty = list.lock().map(|l| l.is_empty()).unwrap_or(true);
            if empty || (index < self.allowed.load(Ordering::Relaxed) && self.pausing().is_none()) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }
}

/// What a connection tells the thread that owns the database and the progress line.
enum Report {
    Moved(String, Vec<u32>),
    /// Something worth showing while nothing is moving, such as signing in again.
    Note(String),
    Failed(anyhow::Error),
}

struct Job<'a> {
    acc: &'a Account,
    password: &'a str,
    trash: &'a str,
    list: &'a Mutex<VecDeque<(String, u32)>>,
    pace: &'a Pace,
    /// Which connection this is, counted from 0. Lower numbers keep working when the job eases off.
    index: usize,
    report: mpsc::Sender<Report>,
    cancel: Cancel<'a>,
    /// A handle on each open connection, so the owning thread can hang up on a server that went silent.
    lines: &'a Mutex<Vec<Option<TcpStream>>>,
}

/// Hangs up every open connection. Whoever was waiting on one finds out at once.
fn hang_up(lines: &Mutex<Vec<Option<TcpStream>>>) {
    if let Ok(mut lines) = lines.lock() {
        for line in lines.iter_mut() {
            if let Some(tcp) = line.take() {
                let _ = tcp.shutdown(std::net::Shutdown::Both);
            }
        }
    }
}

/// One connection working through the shared list until it is empty: take a
/// batch, move it, report it, repeat. A batch that fails goes back on the list.
/// `after_trouble` is set when this connection replaces one that failed: it
/// starts gently, and first asks the server which messages of its batch are
/// still there, because the failed attempt's move may have gone through even
/// though its answer never arrived.
fn session(job: &Job, progressed: &mut bool, connected: &mut bool, after_trouble: bool) -> Result<()> {
    job.pace.wait_turn(job.index, job.list, job.cancel)?;
    if job.list.lock().map(|l| l.is_empty()).unwrap_or(true) {
        return Ok(());
    }
    let mut s: MailSession = imap_client::connect_held(job.acc, job.password, paced(PATIENCE), &|tcp| {
        if let Ok(mut lines) = job.lines.lock() {
            lines[job.index] = Some(tcp);
        }
    })?;
    *connected = true;
    let caps = s.capabilities()?;
    let can_move = caps.has_str("MOVE");
    let uidplus = caps.has_str("UIDPLUS");
    drop(caps);
    let mut selected = String::new();
    let mut batch = if after_trouble { SMALLEST_BATCH } else { FIRST_BATCH };
    let mut recheck = after_trouble;
    loop {
        job.pace.wait_turn(job.index, job.list, job.cancel)?;
        // Take the next run of messages that sit in the same folder.
        let (folder, uids) = {
            let mut list = job.list.lock().map_err(|_| anyhow!("another connection failed"))?;
            let Some((folder, _)) = list.front().cloned() else { break };
            let mut uids = Vec::new();
            while uids.len() < batch && list.front().map(|(f, _)| f == &folder).unwrap_or(false) {
                uids.push(list.pop_front().map(|(_, uid)| uid).unwrap_or_default());
            }
            (folder, uids)
        };
        let started = Instant::now();
        let mut step = || -> Result<()> {
            if folder != selected {
                s.select(&folder).map_err(|e| anyhow!(e).context(format!("While opening the folder \"{folder}\"")))?;
                selected = folder.clone();
            }
            let mut go = || -> Result<()> {
                let mut todo = uids.clone();
                if recheck {
                    let set = uid_sets(&todo, usize::MAX).remove(0).0;
                    let still_there = s.uid_search(format!("UID {set}"))?;
                    todo.retain(|uid| still_there.contains(uid));
                    recheck = false;
                }
                if todo.is_empty() {
                    return Ok(());
                }
                let set = uid_sets(&todo, usize::MAX).remove(0).0;
                if can_move {
                    s.uid_mv(&set, job.trash)?;
                } else {
                    s.uid_copy(&set, job.trash)?;
                    s.uid_store(&set, "+FLAGS.SILENT (\\Deleted)")?;
                    if uidplus {
                        s.uid_expunge(&set)?;
                    } else {
                        s.expunge()?;
                    }
                }
                Ok(())
            };
            go().map_err(|e| e.context(format!("While moving mail out of the folder \"{folder}\"")))
        };
        if let Err(e) = step() {
            // Hand the batch back so this or another connection can try it again.
            if let Ok(mut list) = job.list.lock() {
                for uid in uids.into_iter().rev() {
                    list.push_front((folder.clone(), uid));
                }
            }
            return Err(e);
        }
        let took = started.elapsed();
        if took >= paced(SLOW_BATCH) {
            // It went through, but only just. Give the server room before the next one.
            job.pace.ease_off();
            batch = SMALLEST_BATCH;
        } else if took.as_secs_f32() < 2.0 {
            job.pace.going_well();
            batch = (batch * 2).min(LARGEST_BATCH);
        } else if took.as_secs_f32() > 8.0 {
            batch = (batch / 2).max(SMALLEST_BATCH);
        } else {
            job.pace.going_well();
        }
        *progressed = true;
        job.pace.any_moved.store(true, Ordering::Relaxed);
        let _ = job.report.send(Report::Moved(folder, uids));
    }
    let _ = s.logout();
    Ok(())
}

/// Runs one connection. When the server drops it or says "not now", everyone
/// eases off, and after the pause this connection signs in and tries again.
fn worker(job: Job) {
    let mut failures = 0;
    loop {
        let (mut progressed, mut connected) = (false, false);
        let Err(e) = session(&job, &mut progressed, &mut connected, failures > 0) else { return };
        if progressed {
            failures = 0;
        }
        failures += 1;
        // A lost or silent connection is always worth another go; how long that
        // may go on is decided by the thread watching the whole job. A "no" is
        // retried a few times, and only once mail has moved: before that it is
        // a real refusal (wrong password, no Trash folder), not a busy server.
        let lost = connection_trouble(&e);
        let busy = lost || (refused(&e) && failures <= RETRIES && job.pace.any_moved.load(Ordering::Relaxed));
        if !busy || (job.cancel)() || crate::was_stopped(&e) {
            let _ = job.report.send(Report::Failed(e));
            return;
        }
        if lost && !connected {
            // Nobody home: the server is down or starting up. Knock again shortly.
            job.pace.hold(paced(KNOCK));
            let _ = job.report.send(Report::Note("Waiting for the mail server".into()));
        } else {
            job.pace.ease_off();
            let _ = job.report.send(Report::Note("Mail server is busy".into()));
        }
    }
}

/// With nothing moved for this long, the status line says the server is slow.
const QUIET: Duration = Duration::from_secs(20);
/// With nothing moved for this long, the job stops and says so. Long, because
/// by then the app has paused and retried several times on its own. What was
/// moved stays moved; the rest can be run again.
const STALLED: Duration = Duration::from_secs(20 * 60);

struct AccountPlan {
    acc: Account,
    trash: String,
    /// (folder, uid) -> the local rows to forget once the server has moved it.
    local: HashMap<(String, u32), Vec<i64>>,
}

/// Moves the selected mail to Trash on the server and forgets it locally.
/// Several connections work at once, and one that drops signs in again and
/// carries on. Returns the number of messages moved; what was moved before an
/// error or a stop stays moved and is counted.
#[allow(clippy::too_many_arguments)]
pub fn delete(
    conn: &mut Connection,
    account_id: Option<i64>,
    targets: &[Target],
    message_ids: &[i64],
    options: &DeleteOptions,
    password_for: &dyn Fn(i64) -> Result<String>,
    progress: &dyn Fn(Progress),
    cancel: Cancel,
    connections: usize,
    revive: Option<&(dyn Fn() -> Result<()> + Sync)>,
) -> Result<u64> {
    let mut rows = Vec::new();
    for t in targets {
        t.check()?;
        rows.extend(rows_for_target(conn, account_id, t, options)?);
    }
    for id in message_ids {
        rows.extend(rows_for_id(conn, *id)?);
    }
    rows.sort_by_key(|r| r.id);
    rows.dedup_by_key(|r| r.id);

    let mut by_account: BTreeMap<i64, Vec<Row>> = BTreeMap::new();
    for r in rows {
        by_account.entry(r.account_id).or_default().push(r);
    }
    // Work out everything first, so a mailbox without a Trash folder is
    // reported before anything is moved anywhere.
    let mut plans = Vec::new();
    for (acc_id, rows) in by_account {
        let acc = db::get_account(conn, acc_id)?;
        let trash: Option<String> = conn
            .query_row("SELECT name FROM folders WHERE account_id=? AND special='trash' LIMIT 1", [acc_id], |r| r.get(0))
            .ok();
        let trash = trash.ok_or_else(|| {
            anyhow!("{} has no Trash folder AliasSweep can find, so nothing was deleted there.", acc.name)
        })?;
        let mut local: HashMap<(String, u32), Vec<i64>> = HashMap::new();
        // Mail that already sits in Trash has nowhere to go.
        for r in rows.iter().filter(|r| r.folder != trash) {
            local.entry((r.folder.clone(), r.uid)).or_default().push(r.id);
        }
        if !local.is_empty() {
            plans.push(AccountPlan { acc, trash, local });
        }
    }
    let total: u64 = plans.iter().map(|p| p.local.values().map(|v| v.len() as u64).sum::<u64>()).sum();
    let mut done = 0u64;
    // Say how much there is to do straight away, before the first batch lands.
    progress(Progress { account_id: 0, phase: "delete".into(), folder: String::new(), done: 0, total });

    for AccountPlan { acc, trash, mut local } in plans {
        stop_if(cancel)?;
        let password = password_for(acc.id)?;
        let mut items: Vec<(String, u32)> = local.keys().cloned().collect();
        items.sort();
        let on_this_computer = crate::bridge::is_local(&acc.imap_host);
        let most = if on_this_computer { LOCAL_WORKERS } else { MAX_WORKERS };
        let workers = connections.clamp(1, most).min(items.len().div_ceil(FIRST_BATCH)).max(1);
        let lines: Mutex<Vec<Option<TcpStream>>> = Mutex::new((0..workers).map(|_| None).collect());
        let list = Mutex::new(VecDeque::from(items));
        let (tx, rx) = mpsc::channel::<Report>();
        let mut failure: Option<anyhow::Error> = None;
        // Set when the server has gone quiet for too long: the connections stop at their next step.
        let gave_up = AtomicBool::new(false);
        let stop = || cancel() || gave_up.load(Ordering::Relaxed);
        let pace = Pace::new(workers);

        std::thread::scope(|scope| -> Result<()> {
            for index in 0..workers {
                let job = Job {
                    acc: &acc,
                    password: &password,
                    trash: &trash,
                    list: &list,
                    pace: &pace,
                    index,
                    report: tx.clone(),
                    cancel: &stop,
                    lines: &lines,
                };
                scope.spawn(move || worker(job));
            }
            drop(tx);
            // This thread owns the database and the progress line; the workers only talk to the mail server.
            let mut last_move = Instant::now();
            // When the server last showed a sign of life, or was last given a fresh start.
            let mut last_sign = Instant::now();
            let mut stuck: Option<String> = None;
            let mut revived = 0;
            let mut hung_up_to_stop = false;
            loop {
                let report = match rx.recv_timeout(Duration::from_secs(2)) {
                    Ok(report) => report,
                    // Every connection has finished.
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        // Nothing has come back for a while. Say so, so a slow server doesn't look like a frozen app.
                        let quiet = last_move.elapsed();
                        // Asked to stop: don't sit out an answer that may never come.
                        if cancel() && !hung_up_to_stop {
                            hung_up_to_stop = true;
                            hang_up(&lines);
                        }
                        if pace.pausing().is_some() {
                            last_sign = Instant::now();
                        }
                        if !stop() && quiet < paced(STALLED) && last_sign.elapsed() >= paced(STUCK) {
                            // Not slow, stuck. Waiting longer on the same connections gets
                            // nowhere: drop them all and start again gently.
                            hang_up(&lines);
                            pace.start_over();
                            pace.hold(paced(KNOCK));
                            last_sign = Instant::now();
                            let mut said = if on_this_computer {
                                "Bridge stopped answering. Restart Bridge and this carries on".to_string()
                            } else {
                                "Server stopped answering, connecting again".to_string()
                            };
                            if let (true, Some(revive)) = (on_this_computer && revived < REVIVALS, revive) {
                                let note = "Bridge stopped answering, restarting it".to_string();
                                progress(Progress { account_id: acc.id, phase: "delete-wait".into(), folder: note, done, total });
                                if revive().is_ok() {
                                    revived += 1;
                                    said = "Bridge restarted, waiting for it".to_string();
                                }
                                last_sign = Instant::now();
                            }
                            stuck = Some(said);
                        }
                        if quiet >= paced(STALLED) && !gave_up.swap(true, Ordering::Relaxed) {
                            hang_up(&lines);
                            failure = Some(anyhow!(
                                "The mail server moved nothing for {} minutes, even after pausing, connecting again \
                                 and trying again, so this stopped. The rest is still where it was. If this is Proton \
                                 Mail Bridge, quit it, open it again and run this once more; AliasSweep can do the \
                                 restart for you if you switch that on in Settings.",
                                STALLED.as_secs() / 60
                            ));
                        }
                        // Say what is going on, so a struggling server doesn't look like a frozen app.
                        let note = if gave_up.load(Ordering::Relaxed) {
                            Some("Server not answering, stopping".to_string())
                        } else if let Some(said) = &stuck {
                            Some(said.clone())
                        } else if let Some(left) = pace.pausing() {
                            Some(format!("Server busy, retrying in {} s", left.as_secs() + 1))
                        } else if quiet >= QUIET {
                            Some(format!("Mail server is slow, {} s", quiet.as_secs()))
                        } else {
                            None
                        };
                        if let Some(note) = note {
                            progress(Progress { account_id: acc.id, phase: "delete-wait".into(), folder: note, done, total });
                        }
                        continue;
                    }
                };
                match report {
                    Report::Moved(folder, uids) => {
                        let dbtx = conn.transaction()?;
                        let mut count = 0u64;
                        for uid in uids {
                            for id in local.remove(&(folder.clone(), uid)).unwrap_or_default() {
                                dbtx.execute("DELETE FROM messages WHERE id=?", [id])?;
                                count += 1;
                            }
                        }
                        db::bump(&dbtx, "trashed", count)?;
                        dbtx.commit()?;
                        done += count;
                        last_move = Instant::now();
                        last_sign = last_move;
                        stuck = None;
                        progress(Progress { account_id: acc.id, phase: "delete".into(), folder, done, total });
                    }
                    Report::Note(note) => {
                        progress(Progress { account_id: acc.id, phase: "delete-wait".into(), folder: note, done, total });
                    }
                    Report::Failed(e) => {
                        // Keep the first real error; a "stopped" is only reported if nothing else went wrong.
                        if failure.as_ref().map(crate::was_stopped).unwrap_or(true) {
                            failure = Some(e);
                        }
                    }
                }
            }
            Ok(())
        })?;
        // One connection giving up doesn't matter if the others finished the job.
        if !local.is_empty() {
            // Asked to stop: say that, not whatever the hung-up connections complained about.
            stop_if(cancel)?;
            return Err(failure.unwrap_or_else(|| anyhow!("Some mail could not be moved to Trash. Try again.")));
        }
    }
    Ok(done)
}
