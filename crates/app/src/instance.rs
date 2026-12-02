//! Single-instance handling: a named mutex detects a running instance; the second
//! instance drops its argv into an inbox folder that the first instance polls.
use std::path::{Path, PathBuf};

pub fn inbox_dir(app_dir: &Path) -> PathBuf {
    app_dir.join("inbox")
}

/// The mutex every running Kastrel holds.
const MUTEX: &str = "Local\\Kastrel-SingleInstance";

/// Returns true if another instance is already running.
pub fn already_running() -> bool {
    already_running_named(MUTEX)
}

/// [`already_running`] for the mutex `name` (tests use names of their own).
#[cfg(windows)]
pub fn already_running_named(name: &str) -> bool {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // don't hold the other instance's mutex alive (matters for `wait_for_previous`)
            windows_sys::Win32::Foundation::CloseHandle(h);
            return true;
        }
        // ours: keep the handle open for the process lifetime
        false
    }
}
/// Elsewhere a lock on a file in the user's config folder plays the mutex: the system drops
/// it when the process ends, however it ends.
#[cfg(not(windows))]
pub fn already_running_named(name: &str) -> bool {
    use std::sync::Mutex;
    // the locks this process holds, kept open for its lifetime
    static HELD: Mutex<Vec<std::fs::File>> = Mutex::new(Vec::new());
    let file_name: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    // no lock to be had: better two windows than none
    let Some(dir) = kastrel_core::sandbox::config_dir().map(|d| d.join("Kastrel")) else { return false };
    let _ = std::fs::create_dir_all(&dir);
    let Ok(file) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join(format!("{file_name}.lock"))) else {
        return false;
    };
    match file.try_lock() {
        Ok(()) => {
            HELD.lock().unwrap_or_else(|e| e.into_inner()).push(file);
            false
        }
        Err(std::fs::TryLockError::WouldBlock) => true,
        Err(std::fs::TryLockError::Error(_)) => false,
    }
}

/// After an update the new process starts while the old one is still quitting: wait for it
/// (up to `timeout`) instead of handing our arguments to an instance that is going away.
/// Same result as [`already_running`], which must not be called again afterwards (a second call
/// would find this process's own mutex).
pub fn wait_for_previous(timeout: std::time::Duration) -> bool {
    wait_for_previous_named(MUTEX, timeout)
}

/// [`wait_for_previous`] for the mutex `name`.
pub fn wait_for_previous_named(name: &str, timeout: std::time::Duration) -> bool {
    let start = std::time::Instant::now();
    loop {
        if !already_running_named(name) {
            return false;
        }
        if start.elapsed() >= timeout {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// Hand our arguments to the running instance.
pub fn forward(app_dir: &Path, args: &[String]) {
    let dir = inbox_dir(app_dir);
    let _ = std::fs::create_dir_all(&dir);
    let payload = serde_json::to_string(args).unwrap_or_else(|_| "[]".into());
    let tmp = dir.join(format!("{}.tmp", uuid_like()));
    if std::fs::write(&tmp, payload).is_ok() {
        let _ = std::fs::rename(&tmp, tmp.with_extension("json"));
    }
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(u32::MAX);
    }
}

fn uuid_like() -> String {
    format!("{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0))
}

/// Collect pending messages (each is an argv list).
pub fn drain(app_dir: &Path) -> Vec<Vec<String>> {
    let dir = inbox_dir(app_dir);
    let mut out = vec![];
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.filter_map(|e| e.ok()) {
            let p = e.path();
            if p.extension().map(|x| x == "json").unwrap_or(false) {
                if let Ok(t) = std::fs::read_to_string(&p) {
                    if let Ok(v) = serde_json::from_str::<Vec<String>>(&t) {
                        out.push(v);
                    }
                }
                let _ = std::fs::remove_file(&p);
            }
        }
    }
    out
}
