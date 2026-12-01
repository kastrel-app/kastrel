//! Misc features: cache cleaning, log copy, troubleshooting info, reset installation.
use crate::ecosystem::Game;
use crate::manifest::read_mod_list;
use crate::paths::{mask_user, Paths};
use crate::{fsutil, profile, Error, Result};
use std::collections::HashSet;
use std::path::Path;

/// Remove cached versions not referenced by any profile. Returns freed bytes.
pub fn clean_cache(paths: &Paths, folder: &str) -> Result<u64> {
    let profiles_dir = paths.profiles_dir(folder);
    let mut keep: HashSet<(String, String)> = HashSet::new();
    let mut keep_names: HashSet<String> = HashSet::new();
    for p in profile::list(&profiles_dir) {
        if let Ok(mods) = read_mod_list(&profiles_dir.join(&p)) {
            for m in mods {
                keep_names.insert(m.name.clone());
                keep.insert((m.name, m.version.to_string()));
            }
        }
    }
    let cache = paths.cache_dir(folder);
    let mut freed = 0;
    for dir in fsutil::children(&cache).into_iter().filter(|p| p.is_dir()) {
        let name = fsutil::file_name(&dir);
        if name == "_state" {
            continue;
        }
        if !keep_names.contains(&name) {
            for v in fsutil::children(&dir) {
                let _ = std::fs::remove_file(paths.online_marker(folder, &format!("{name}-{}", fsutil::file_name(&v))));
            }
            freed += fsutil::dir_size(&dir);
            let _ = std::fs::remove_dir_all(&dir);
            continue;
        }
        for v in fsutil::children(&dir).into_iter().filter(|p| p.is_dir()) {
            let ver = fsutil::file_name(&v);
            if !keep.contains(&(name.clone(), ver.clone())) {
                let _ = std::fs::remove_file(paths.online_marker(folder, &format!("{name}-{ver}")));
                freed += fsutil::dir_size(&v);
                let _ = std::fs::remove_dir_all(&v);
            }
        }
    }
    Ok(freed)
}

pub fn log_path(loader: &str) -> Option<&'static str> {
    Some(match loader {
        "bepinex" | "bepisloader" => "BepInEx/LogOutput.log",
        "melonloader" | "recursive-melonloader" => "MelonLoader/Latest.log",
        "return-of-modding" => "ReturnOfModding/LogOutput.log",
        "gdweave" => "GDWeave/GDWeave.log",
        "gdpatch" => "GDPatch/output.log",
        "umm" => "UMM/Core/Log.txt",
        "rivet" => "Rivet/RivetLoader.log",
        _ => return None,
    })
}

/// Log text formatted for Discord.
pub fn log_for_clipboard(loader: &str, profile: &Path) -> Result<String> {
    let rel = log_path(loader).ok_or_else(|| Error::msg("Failed to copy the log to the clipboard"))?;
    let text = std::fs::read_to_string(profile.join(rel)).map_err(|e| {
        Error::new("Failed to copy the log to the clipboard", e.to_string()).with_solution("Start the game modded at least once.")
    })?;
    Ok(if text.len() >= 1992 { text } else { format!("```\n{text}\n```") })
}

#[allow(clippy::too_many_arguments)]
pub fn troubleshooting(
    game: &Game,
    platform: &str,
    steam_dir: Option<&Path>,
    game_dir: Option<&Path>,
    profile_dir: &Path,
    launch_params: &str,
    cache_count: usize,
    cache_updated: Option<String>,
) -> String {
    let p = |x: Option<&Path>| x.map(mask_user).unwrap_or_else(|| "-".into());
    format!(
        "```\nApp: {} v{}\nGame: {} ({})\nSteam path: {}\nGame path: {}\nProfile path: {}\nCustom launch arguments: {}\nMod list: {} mods, updated {}\n```",
        crate::APP_NAME,
        crate::APP_VERSION,
        game.display_name,
        platform,
        p(steam_dir),
        p(game_dir),
        mask_user(profile_dir),
        if launch_params.is_empty() { "-" } else { launch_params },
        cache_count,
        cache_updated.unwrap_or_else(|| "never".into()),
    )
}

/// Delete everything in the game dir (after a sanity check) and ask Steam to verify files.
pub fn reset_installation(game: &Game, game_dir: &Path, appid: &str) -> Result<()> {
    clear_game_dir(game, game_dir)?;
    fsutil::open_url(&format!("steam://validate/{appid}"));
    Ok(())
}

/// The deleting half of [`reset_installation`].
pub(crate) fn clear_game_dir(game: &Game, game_dir: &Path) -> Result<()> {
    if !game.exe_names.iter().any(|e| game_dir.join(e).exists()) {
        return Err(Error::new("Failed to reset the installation", "The folder does not look like the game folder.")
            .with_solution("Check the game folder in the settings."));
    }
    for c in fsutil::children(game_dir) {
        if c.is_dir() {
            std::fs::remove_dir_all(&c)?;
        } else {
            std::fs::remove_file(&c)?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- Drives & storage

#[derive(Debug, Clone)]
pub struct DriveInfo {
    pub name: String,
    pub mount: std::path::PathBuf,
    pub total: u64,
    pub free: u64,
    pub removable: bool,
}

/// All mounted drives (fixed and removable), sorted by mount point.
pub fn drives() -> Vec<DriveInfo> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let mut v: Vec<DriveInfo> = disks
        .list()
        .iter()
        .filter(|d| d.total_space() > 0)
        .map(|d| DriveInfo {
            name: d.name().to_string_lossy().into_owned(),
            mount: d.mount_point().to_path_buf(),
            total: d.total_space(),
            free: d.available_space(),
            removable: d.is_removable(),
        })
        .collect();
    v.sort_by(|a, b| a.mount.cmp(&b.mount));
    v.dedup_by(|a, b| a.mount == b.mount);
    v
}

/// The drive a path lives on (longest matching mount point).
pub fn drive_of(path: &Path, drives: &[DriveInfo]) -> Option<DriveInfo> {
    let p = path.to_string_lossy().to_lowercase().replace('/', "\\");
    drives
        .iter()
        .filter(|d| p.starts_with(&d.mount.to_string_lossy().to_lowercase().replace('/', "\\")))
        .max_by_key(|d| d.mount.as_os_str().len())
        .cloned()
}

#[derive(Debug, Clone, Default)]
pub struct StorageUsage {
    pub profiles: u64,
    pub cache: u64,
    pub total: u64,
}

/// Disk usage of one game's mod root.
pub fn storage_usage(mod_root: &Path) -> StorageUsage {
    let profiles = fsutil::dir_size(&mod_root.join("profiles"));
    let cache = fsutil::dir_size(&mod_root.join("cache"));
    let total = fsutil::dir_size(mod_root);
    StorageUsage { profiles, cache, total }
}

/// Move a mod root to a new location (rename if possible, otherwise copy + delete).
/// `progress(copied_bytes, total_bytes)`.
pub fn move_mod_root(from: &Path, to: &Path, progress: &dyn Fn(u64, u64)) -> Result<()> {
    move_mod_root_with(from, to, progress, &|a, b| std::fs::rename(a, b))
}

/// [`move_mod_root`] with the rename step given (it fails across drives, then files are copied).
pub(crate) fn move_mod_root_with(
    from: &Path,
    to: &Path,
    progress: &dyn Fn(u64, u64),
    rename: &dyn Fn(&Path, &Path) -> std::io::Result<()>,
) -> Result<()> {
    if !from.exists() {
        std::fs::create_dir_all(to)?;
        return Ok(());
    }
    if to.exists() && std::fs::read_dir(to).map(|mut d| d.next().is_some()).unwrap_or(false) {
        return Err(Error::new("Target folder is not empty", format!("{} already contains files.", to.display()))
            .with_solution("Choose an empty folder or another drive."));
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let _ = std::fs::remove_dir(to);
    let cleanup_parent = |from: &Path| {
        if let Some(parent) = from.parent() {
            if parent.file_name().map(|n| n == "Kastrel" || n == "JustModMan").unwrap_or(false) {
                let _ = std::fs::remove_dir(parent); // only succeeds when empty
            }
        }
    };
    if rename(from, to).is_ok() {
        cleanup_parent(from);
        return Ok(());
    }
    let files = fsutil::recursive_files(from);
    let total: u64 = files.iter().filter_map(|f| std::fs::metadata(f).ok()).map(|m| m.len()).sum();
    let mut done = 0u64;
    for f in &files {
        let dst = to.join(fsutil::relative(from, f));
        fsutil::copy_file(f, &dst)?;
        done += std::fs::metadata(f).map(|m| m.len()).unwrap_or(0);
        progress(done, total);
    }
    // keep empty directories too
    for d in walkdir::WalkDir::new(from).into_iter().filter_map(|e| e.ok()).filter(|e| e.file_type().is_dir()) {
        let _ = std::fs::create_dir_all(to.join(fsutil::relative(from, d.path())));
    }
    std::fs::remove_dir_all(from)?;
    cleanup_parent(from);
    Ok(())
}

#[cfg(test)]
#[path = "tests/misc.rs"]
mod tests;
