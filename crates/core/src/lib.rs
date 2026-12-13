//! AliasSweep core: everything that talks to mail servers and the local
//! database. No UI code and no secret storage live here; passwords and API
//! keys are handed in by the caller.

pub mod actions;
pub mod db;
pub mod imap_client;
pub mod model;
pub mod parse;
pub mod simplelogin;
pub mod sync;
pub mod unsubscribe;

pub use anyhow::{Error, Result};

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
