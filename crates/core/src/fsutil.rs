//! File-system helpers.
use crate::Result;
use std::fs;
use std::path::{Path, PathBuf};

pub fn ensure_dir(p: &Path) -> Result<()> {
    fs::create_dir_all(p)?;
    Ok(())
}

pub fn remove_dir_if_exists(p: &Path) -> Result<()> {
    if p.exists() {
        fs::remove_dir_all(p)?;
    }
    Ok(())
}

pub fn remove_file_if_exists(p: &Path) -> Result<()> {
    if p.is_file() {
        fs::remove_file(p)?;
    }
    Ok(())
}

/// Recursive merge copy (creates dirs, overwrites files).
pub fn copy_folder(from: &Path, to: &Path) -> Result<()> {
    ensure_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let src = entry.path();
        let dst = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&src, &dst)?;
        } else {
            copy_file(&src, &dst)?;
        }
    }
    Ok(())
}

pub fn copy_file(src: &Path, dst: &Path) -> Result<()> {
    if let Some(parent) = dst.parent() {
        ensure_dir(parent)?;
    }
    fs::copy(src, dst)?;
    Ok(())
}

pub fn copy_file_or_folder(src: &Path, dst: &Path) -> Result<()> {
    if src.is_file() { copy_file(src, dst) } else { copy_folder(src, dst) }
}

/// All regular files below `dir` (recursive), in directory-listing order.
pub fn recursive_files(dir: &Path) -> Vec<PathBuf> {
    walkdir::WalkDir::new(dir)
        .sort_by_file_name()
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .collect()
}

/// Direct children (files and dirs).
pub fn children(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = match fs::read_dir(dir) {
        Ok(rd) => rd.filter_map(|e| e.ok()).map(|e| e.path()).collect(),
        Err(_) => vec![],
    };
    v.sort();
    v
}

/// Case-insensitive lookup of a child by name.
pub fn find_child_ci(dir: &Path, name: &str) -> Option<PathBuf> {
    let lower = name.to_lowercase();
    children(dir).into_iter().find(|p| {
        p.file_name().map(|f| f.to_string_lossy().to_lowercase() == lower).unwrap_or(false)
    })
}

pub fn file_name(p: &Path) -> String {
    p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Make `p` relative to `base` (string-based, no fs access).
pub fn relative(base: &Path, p: &Path) -> PathBuf {
    p.strip_prefix(base).map(|r| r.to_path_buf()).unwrap_or_else(|_| p.to_path_buf())
}

/// Directory size in bytes (recursive).
pub fn dir_size(p: &Path) -> u64 {
    walkdir::WalkDir::new(p)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

/// Safe join of an archive entry name under `base`; rejects zip-slip paths. Accepts `/` and `\`.
pub fn safe_join(base: &Path, entry: &str) -> Option<PathBuf> {
    let mut out = base.to_path_buf();
    for part in entry.split(['/', '\\']) {
        match part {
            "" | "." => continue,
            ".." => return None,
            p if p.contains(':') => return None,
            p => out.push(p),
        }
    }
    if out == base { None } else { Some(out) }
}

/// Extract a zip completely into `dest` (zip-slip guarded, both separators accepted).
pub fn extract_zip(zip_path: &Path, dest: &Path) -> Result<()> {
    let f = fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(std::io::BufReader::new(f))?;
    ensure_dir(dest)?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let name = entry.name().to_string();
        let Some(out) = safe_join(dest, &name) else { continue };
        if entry.is_dir() || name.ends_with('/') || name.ends_with('\\') {
            ensure_dir(&out)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            ensure_dir(parent)?;
        }
        let mut w = fs::File::create(&out)?;
        std::io::copy(&mut entry, &mut w)?;
    }
    Ok(())
}

/// Open a path (file or folder) with the OS default handler.
pub fn open_path(p: &Path) {
    if crate::sandbox::active() {
        return;
    }
    let _ = open_path_command(p).spawn();
}

/// The command [`open_path`] runs.
pub(crate) fn open_path_command(p: &Path) -> std::process::Command {
    let mut c = std::process::Command::new(OPENER);
    c.arg(p);
    c
}

/// The program that opens a file, folder or link the way a double click would.
const OPENER: &str = if cfg!(windows) {
    "explorer"
} else if cfg!(target_os = "macos") {
    "open"
} else {
    "xdg-open"
};

/// Reveal a file in the OS file manager (selected).
pub fn reveal_path(p: &Path) {
    if crate::sandbox::active() {
        return;
    }
    if let Some(mut c) = reveal_command(p) {
        let _ = c.spawn();
    }
}

/// The command [`reveal_path`] runs (on Linux, where file managers differ: opens the parent folder).
pub(crate) fn reveal_command(p: &Path) -> Option<std::process::Command> {
    #[cfg(windows)]
    {
        let mut c = std::process::Command::new("explorer");
        c.arg(format!("/select,{}", p.display()));
        Some(c)
    }
    #[cfg(target_os = "macos")]
    {
        let mut c = std::process::Command::new("open");
        c.arg("-R").arg(p);
        Some(c)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        p.parent().map(open_path_command)
    }
}

pub fn open_url(url: &str) {
    if crate::sandbox::active() {
        return;
    }
    let _ = open_url_command(url).spawn();
}

/// The command [`open_url`] runs.
pub(crate) fn open_url_command(url: &str) -> std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", "", url]).creation_flags(0x08000000);
        c
    }
    #[cfg(not(windows))]
    {
        let mut c = std::process::Command::new(OPENER);
        c.arg(url);
        c
    }
}

pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{bytes} B") } else { format!("{v:.1} {}", UNITS[i]) }
}

/// The path as it really exists on disk (like Node's `realpath`, which r2modman uses before launching).
///
/// Resolves junctions/symlinks and, important on Windows, file-system redirection: when the manager
/// runs inside a packaged app's context, `%APPDATA%\X` silently lives in
/// `%LOCALAPPDATA%\Packages\<pkg>\LocalCache\Roaming\X`, and a game started by Steam (outside that
/// context) cannot see the redirected name. Falls back to the input if it cannot be resolved.
pub fn real_path(p: &Path) -> PathBuf {
    match std::fs::canonicalize(p) {
        Ok(c) => strip_verbatim(&c),
        Err(_) => p.to_path_buf(),
    }
}

/// Verbatim prefix of extended-length paths (backslash backslash question-mark backslash).
const VERBATIM: &str = "\u{5c}\u{5c}?\u{5c}";

/// Drops the verbatim prefix: drive paths become plain `C:\x`, UNC ones a normal double-backslash
/// share path (games and mod loaders choke on verbatim paths).
fn strip_verbatim(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    let unc = format!("{VERBATIM}UNC\u{5c}");
    if let Some(rest) = s.strip_prefix(unc.as_str()) {
        PathBuf::from(format!("\u{5c}\u{5c}{rest}"))
    } else if let Some(rest) = s.strip_prefix(VERBATIM) {
        PathBuf::from(rest)
    } else {
        p.to_path_buf()
    }
}

#[cfg(test)]
#[path = "tests/fsutil.rs"]
mod real_path_tests;
