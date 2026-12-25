//! Connecting to a mailbox. Every connection has time limits, so a server
//! that stops answering can never leave a task hanging forever.

use crate::model::Account;
use anyhow::{anyhow, bail, Context, Result};
use native_tls::TlsConnector;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

/// How long to wait for the server to accept the connection.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
/// How long the server may stay silent mid-conversation. Generous, because a
/// search of a very large folder can take a while to come back.
const READ_TIMEOUT: Duration = Duration::from_secs(120);
const WRITE_TIMEOUT: Duration = Duration::from_secs(60);

/// A plain or encrypted connection; the rest of the code doesn't care which.
pub trait Wire: Read + Write + Send {}
impl<T: Read + Write + Send> Wire for T {}

/// A logged-in mailbox session.
pub type MailSession = imap::Session<Box<dyn Wire>>;

pub fn tls_connector(accept_invalid: bool) -> Result<TlsConnector> {
    Ok(TlsConnector::builder()
        .danger_accept_invalid_certs(accept_invalid)
        .danger_accept_invalid_hostnames(accept_invalid)
        .build()?)
}

fn open_socket(host: &str, port: u16) -> Result<TcpStream> {
    let mut last = None;
    for addr in (host, port).to_socket_addrs()? {
        match TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT) {
            Ok(tcp) => {
                tcp.set_read_timeout(Some(READ_TIMEOUT))?;
                tcp.set_write_timeout(Some(WRITE_TIMEOUT))?;
                return Ok(tcp);
            }
            Err(e) => last = Some(e),
        }
    }
    Err(match last {
        Some(e) => e.into(),
        None => anyhow!("the server name could not be found"),
    })
}

/// Reads one line the server sent, a byte at a time so nothing past the line
/// is swallowed before encryption starts.
fn read_line(tcp: &mut TcpStream) -> Result<String> {
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    while line.len() < 8192 {
        if tcp.read(&mut byte)? == 0 {
            bail!("the server closed the connection");
        }
        if byte[0] == b'\n' {
            break;
        }
        line.push(byte[0]);
    }
    Ok(String::from_utf8_lossy(&line).trim().to_string())
}

/// Asks a plain connection to switch to encryption (STARTTLS).
fn start_tls(tcp: &mut TcpStream) -> Result<()> {
    read_line(tcp)?; // the server's greeting
    tcp.write_all(b"A0 STARTTLS\r\n")?;
    loop {
        let line = read_line(tcp)?;
        if let Some(rest) = line.strip_prefix("A0 ") {
            if rest.to_uppercase().starts_with("OK") {
                return Ok(());
            }
            bail!("the server refused to start encryption: {rest}");
        }
    }
}

pub fn connect(acc: &Account, password: &str) -> Result<MailSession> {
    connect_patient(acc, password, READ_TIMEOUT)
}

/// Like `connect`, with a chosen limit on how long the server may stay silent.
/// Moving mail uses a longer one: a busy server can take minutes over a batch,
/// and hanging up on it only means asking for the same work again.
pub fn connect_patient(acc: &Account, password: &str, silence: Duration) -> Result<MailSession> {
    connect_held(acc, password, silence, &|_| {})
}

/// Like `connect_patient`, and hands the caller a second handle on the
/// connection as soon as it is open. Shutting that handle down from another
/// thread ends a wait at once, which is how a stop or a stuck server is
/// handled without sitting out the whole time limit.
pub fn connect_held(acc: &Account, password: &str, silence: Duration, opened: &dyn Fn(TcpStream)) -> Result<MailSession> {
    let unreachable = || {
        format!("Can't reach {}:{}. Check the server address and that it is running.", acc.imap_host, acc.imap_port)
    };
    let mut tcp = open_socket(&acc.imap_host, acc.imap_port).with_context(unreachable)?;
    tcp.set_read_timeout(Some(silence))?;
    if let Ok(handle) = tcp.try_clone() {
        opened(handle);
    }
    let (wire, greeted): (Box<dyn Wire>, bool) = match acc.imap_security.as_str() {
        "tls" | "starttls" => {
            let starttls = acc.imap_security == "starttls";
            if starttls {
                start_tls(&mut tcp).with_context(unreachable)?;
            }
            let tls = tls_connector(acc.accept_invalid_certs)?
                .connect(&acc.imap_host, tcp)
                .map_err(|e| anyhow!("Couldn't set up an encrypted connection to {}: {e}", acc.imap_host))?;
            (Box::new(tls), starttls)
        }
        _ => (Box::new(tcp), false),
    };
    let mut client = imap::Client::new(wire);
    if !greeted {
        client.read_greeting().with_context(unreachable)?;
    }
    client
        .login(&acc.username, password)
        .map_err(|e| anyhow!(e.0).context(format!("Sign-in was refused for {}", acc.username)))
}

/// Turns a list of UIDs into compact IMAP sets ("1:4,9,12:15"), at most
/// `chunk` messages per set so no single command gets too large.
pub fn uid_sets(uids: &[u32], chunk: usize) -> Vec<(String, usize)> {
    let mut sorted = uids.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    sorted
        .chunks(chunk.max(1))
        .map(|part| {
            let mut out = String::new();
            let mut i = 0;
            while i < part.len() {
                let start = part[i];
                let mut end = start;
                while i + 1 < part.len() && part[i + 1] == end + 1 {
                    i += 1;
                    end = part[i];
                }
                if !out.is_empty() {
                    out.push(',');
                }
                if start == end {
                    out.push_str(&start.to_string());
                } else {
                    out.push_str(&format!("{start}:{end}"));
                }
                i += 1;
            }
            (out, part.len())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::uid_sets;
    #[test]
    fn compacts_ranges() {
        assert_eq!(uid_sets(&[5, 1, 2, 3, 9, 10, 12], 100), vec![("1:3,5,9:10,12".to_string(), 7)]);
        assert_eq!(uid_sets(&[1, 2, 3], 2), vec![("1:2".to_string(), 2), ("3".to_string(), 1)]);
    }
}
