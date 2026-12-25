//! Proton Mail Bridge is a mail server that runs on the user's own computer.
//! After a very large number of moves it can stop answering altogether, and
//! only starting it again helps. With the user's permission (a switch in
//! Settings), the app does that itself instead of leaving a move hanging.

use anyhow::{bail, Result};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// True for a mail server on this computer, which is where Bridge lives.
pub fn is_local(host: &str) -> bool {
    matches!(host.trim().to_ascii_lowercase().as_str(), "127.0.0.1" | "localhost" | "::1" | "[::1]")
}

fn command(program: &str) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        // No console window flashing up behind the app.
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

/// Runs a small helper program and returns what it printed, if it succeeded.
fn ask(program: &str, args: &[&str]) -> Option<String> {
    let out = command(program).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn wait_until(limit: Duration, done: impl Fn() -> bool) -> bool {
    let started = Instant::now();
    while started.elapsed() < limit {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    done()
}

const NOT_RUNNING: &str = "Proton Mail Bridge doesn't seem to be running on this computer.";
const NOT_FOUND: &str = "Couldn't find Proton Mail Bridge to start it again, so it was left alone.";

/// Stops Proton Mail Bridge and starts it again. Nothing is stopped unless
/// Bridge is running and the app knows how to start it afterwards.
#[cfg(target_os = "macos")]
pub fn restart() -> Result<()> {
    const INSIDE: &str = "Proton Mail Bridge.app/Contents/MacOS/";
    let running = || ask("pgrep", &["-f", INSIDE]).map(|s| !s.is_empty()).unwrap_or(false);
    if !running() {
        bail!(NOT_RUNNING);
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let places = ["/Applications/Proton Mail Bridge.app".to_string(), format!("{home}/Applications/Proton Mail Bridge.app")];
    let Some(app) = places.iter().find(|p| std::path::Path::new(p).exists()) else { bail!(NOT_FOUND) };
    // Ask politely first; a Bridge that is stuck may not listen.
    let _ = ask("pkill", &["-TERM", "-f", INSIDE]);
    if !wait_until(Duration::from_secs(10), || !running()) {
        let _ = ask("pkill", &["-KILL", "-f", INSIDE]);
        wait_until(Duration::from_secs(5), || !running());
    }
    std::thread::sleep(Duration::from_secs(1));
    if ask("open", &["-a", app, "--args", "--no-window"]).is_none() {
        bail!("Proton Mail Bridge was stopped but didn't start again. Open it yourself and this continues.");
    }
    Ok(())
}

#[cfg(windows)]
pub fn restart() -> Result<()> {
    const MINE: &str = "Get-Process bridge,bridge-gui,proton-bridge -ErrorAction SilentlyContinue | Where-Object { $_.Path -like '*Proton*' }";
    let shell = |script: String| ask("powershell", &["-NoProfile", "-NonInteractive", "-Command", &script]);
    let found = shell(format!("({MINE} | Select-Object -First 1).Path")).unwrap_or_default();
    if found.is_empty() {
        bail!(NOT_RUNNING);
    }
    let mut places = Vec::new();
    if let Some(folder) = std::path::Path::new(&found).parent() {
        places.push(folder.join("proton-bridge.exe"));
    }
    for root in ["ProgramFiles", "ProgramW6432"] {
        if let Ok(root) = std::env::var(root) {
            places.push(std::path::Path::new(&root).join("Proton AG").join("Proton Mail Bridge").join("proton-bridge.exe"));
        }
    }
    let Some(launcher) = places.into_iter().find(|p| p.exists()) else { bail!(NOT_FOUND) };
    let running = || shell(format!("({MINE}).Count")).map(|s| s != "0" && !s.is_empty()).unwrap_or(false);
    let _ = shell(format!("{MINE} | Stop-Process -Force"));
    wait_until(Duration::from_secs(10), || !running());
    std::thread::sleep(Duration::from_secs(1));
    let mut start = command(&launcher.to_string_lossy());
    start.arg("--no-window").stdout(Stdio::null());
    if start.spawn().is_err() {
        bail!("Proton Mail Bridge was stopped but didn't start again. Open it yourself and this continues.");
    }
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn restart() -> Result<()> {
    const FLATPAK: &str = "ch.protonmail.protonmail-bridge";
    const INSIDE: &str = "/protonmail/bridge/";
    let failed = "Proton Mail Bridge was stopped but didn't start again. Open it yourself and this continues.";
    // Installed from Flathub?
    if ask("flatpak", &["ps", "--columns=application"]).map(|s| s.lines().any(|l| l.trim() == FLATPAK)).unwrap_or(false) {
        let _ = ask("flatpak", &["kill", FLATPAK]);
        std::thread::sleep(Duration::from_secs(2));
        let mut start = command("flatpak");
        start.args(["run", FLATPAK, "--no-window"]).stdout(Stdio::null());
        if start.spawn().is_err() {
            bail!(failed);
        }
        return Ok(());
    }
    let running = || ask("pgrep", &["-f", INSIDE]).map(|s| !s.is_empty()).unwrap_or(false);
    if !running() {
        bail!(NOT_RUNNING);
    }
    let Some(launcher) = ["protonmail-bridge", "proton-bridge"].into_iter().find(|p| ask("which", &[p]).is_some()) else {
        bail!(NOT_FOUND)
    };
    let _ = ask("pkill", &["-TERM", "-f", INSIDE]);
    if !wait_until(Duration::from_secs(10), || !running()) {
        let _ = ask("pkill", &["-KILL", "-f", INSIDE]);
        wait_until(Duration::from_secs(5), || !running());
    }
    std::thread::sleep(Duration::from_secs(1));
    let mut start = command(launcher);
    start.arg("--no-window").stdout(Stdio::null());
    if start.spawn().is_err() {
        bail!(failed);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn knows_a_local_server() {
        assert!(super::is_local("127.0.0.1") && super::is_local(" LocalHost ") && super::is_local("::1"));
        assert!(!super::is_local("imap.gmail.com") && !super::is_local("192.168.1.5"));
    }
}
