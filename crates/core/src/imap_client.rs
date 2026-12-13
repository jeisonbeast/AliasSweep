use crate::model::Account;
use anyhow::{anyhow, Context, Result};
use imap::Session;
use native_tls::{TlsConnector, TlsStream};
use std::net::TcpStream;

/// A logged-in IMAP session over either TLS or a plain socket.
pub enum AnySession {
    Tls(Session<TlsStream<TcpStream>>),
    Plain(Session<TcpStream>),
}

/// Runs the same generic code against whichever kind of session we hold.
#[macro_export]
macro_rules! with_session {
    ($s:expr, $x:ident => $body:expr) => {
        match $s {
            $crate::imap_client::AnySession::Tls($x) => $body,
            $crate::imap_client::AnySession::Plain($x) => $body,
        }
    };
}

pub fn tls_connector(accept_invalid: bool) -> Result<TlsConnector> {
    Ok(TlsConnector::builder()
        .danger_accept_invalid_certs(accept_invalid)
        .danger_accept_invalid_hostnames(accept_invalid)
        .build()?)
}

pub fn connect(acc: &Account, password: &str) -> Result<AnySession> {
    let addr = (acc.imap_host.as_str(), acc.imap_port);
    let unreachable = || format!("Can't reach {}:{}. Check the server address and that it is running.", acc.imap_host, acc.imap_port);
    let login_failed = |e: imap::Error| anyhow!("Sign-in was refused for {}: {e}", acc.username);
    match acc.imap_security.as_str() {
        "tls" => {
            let tls = tls_connector(acc.accept_invalid_certs)?;
            let client = imap::connect(addr, &acc.imap_host, &tls).with_context(unreachable)?;
            Ok(AnySession::Tls(client.login(&acc.username, password).map_err(|e| login_failed(e.0))?))
        }
        "starttls" => {
            let tls = tls_connector(acc.accept_invalid_certs)?;
            let client = imap::connect_starttls(addr, &acc.imap_host, &tls).with_context(unreachable)?;
            Ok(AnySession::Tls(client.login(&acc.username, password).map_err(|e| login_failed(e.0))?))
        }
        _ => {
            let tcp = TcpStream::connect(addr).with_context(unreachable)?;
            let mut client = imap::Client::new(tcp);
            client.read_greeting().with_context(unreachable)?;
            Ok(AnySession::Plain(client.login(&acc.username, password).map_err(|e| login_failed(e.0))?))
        }
    }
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
