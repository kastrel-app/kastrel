//! A switch that keeps Kastrel from reaching outside: no network, no processes started, no
//! registry written, no files opened in the file manager. The app's UI tests turn it on so
//! every button can be clicked without starting a game or changing the machine. Off unless
//! [`enable`] is called; nothing in the app calls it.
use std::sync::atomic::{AtomicBool, Ordering};

static ON: AtomicBool = AtomicBool::new(false);

/// Turns the sandbox on for the rest of the process.
pub fn enable() {
    ON.store(true, Ordering::SeqCst);
}

/// Whether the sandbox is on.
pub fn active() -> bool {
    ON.load(Ordering::SeqCst)
}

/// The error what the sandbox stopped answers with.
pub fn refused(what: &str) -> crate::Error {
    crate::Error::new("Not in the sandbox", format!("{what} is switched off while testing."))
}

/// Stands in for the user's own folders (`%APPDATA%`) while the sandbox is on: a folder of
/// this process in the temp folder, so nothing reads or writes the real Kastrel, JustModMan or
/// r2modman data.
pub fn config_dir() -> Option<std::path::PathBuf> {
    if active() {
        if let Some(d) = CONFIG.with(|c| c.borrow().clone()) {
            return Some(d);
        }
        return Some(std::env::temp_dir().join(format!("kastrel-sandbox-{}", std::process::id())));
    }
    dirs::config_dir()
}

/// The pause between retries of a request: none in the sandbox, where every request fails at
/// once and waiting would only slow the tests down.
pub fn retry_wait(normal: std::time::Duration) -> std::time::Duration {
    if active() { std::time::Duration::ZERO } else { normal }
}

thread_local! {
    static CONFIG: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Gives this thread (one test) its own stand-in for `%APPDATA%` while the sandbox is on, so
/// tests running side by side do not see each other's r2modman or Kastrel folders.
pub fn set_config_dir(dir: std::path::PathBuf) {
    CONFIG.with(|c| *c.borrow_mut() = Some(dir));
}

/// Name lookup in the sandbox: this machine (a test's own server) only, everything else fails.
pub fn resolve(addr: &str) -> std::io::Result<Vec<std::net::SocketAddr>> {
    let host = addr.rsplit_once(':').map(|(h, _)| h).unwrap_or(addr).trim_matches(['[', ']']);
    if matches!(host, "localhost" | "127.0.0.1" | "::1") {
        return std::net::ToSocketAddrs::to_socket_addrs(addr).map(|a| a.collect());
    }
    Err(std::io::Error::other("the sandbox reaches only this machine"))
}
