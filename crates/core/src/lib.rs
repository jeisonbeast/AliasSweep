//! AliasSweep core: everything that talks to mail servers and the local
//! database. No UI code and no secret storage live here; passwords and API
//! keys are handed in by the caller.

pub mod actions;
pub mod bridge;
pub mod db;
pub mod export;
pub mod hibp;
pub mod imap_client;
pub mod leaks;
pub mod model;
pub mod parse;
pub mod reader;
pub mod simplelogin;
pub mod sync;
pub mod unsubscribe;

pub use anyhow::{Error, Result};

/// A question long tasks ask between steps: "has the user asked me to stop?"
pub type Cancel<'a> = &'a (dyn Fn() -> bool + Sync);

/// A `Cancel` that never stops, for short one-off calls.
pub fn never() -> bool {
    false
}

/// What a task reports when it was stopped on request.
pub const STOPPED: &str = "Stopped.";

/// Ends the current task if the user asked for that.
pub fn stop_if(cancel: Cancel) -> Result<()> {
    if cancel() {
        return Err(anyhow::anyhow!(STOPPED));
    }
    Ok(())
}

pub fn was_stopped(e: &Error) -> bool {
    e.to_string() == STOPPED
}

/// Waits, but wakes up early (with a "stopped" error) if the user asks to stop.
pub fn pause(cancel: Cancel, time: std::time::Duration) -> Result<()> {
    let until = std::time::Instant::now() + time;
    loop {
        stop_if(cancel)?;
        let left = until.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        std::thread::sleep(left.min(std::time::Duration::from_millis(200)));
    }
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
