//! Profiles = directories under `<modroot>/profiles`.
use crate::{fsutil, Error, Result};
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT: &str = "Default";
const UPDATE_TMP: &str = "_profile_update";

/// Profile names: "Default" first, then the rest sorted (code-unit order like JS `sort()`).
pub fn list(profiles_dir: &Path) -> Vec<String> {
    let mut rest: Vec<String> = fs::read_dir(profiles_dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| {
                    let l = n.to_lowercase();
                    l != "default" && l != UPDATE_TMP
                })
                .collect()
        })
        .unwrap_or_default();
    rest.sort();
    let mut out = vec![DEFAULT.to_string()];
    out.extend(rest);
    out
}

/// npm `sanitize-filename` equivalent, then trimmed.
pub fn sanitize(name: &str) -> String {
    let mut s: String = name
        .chars()
        .filter(|c| !matches!(c, '/' | '?' | '<' | '>' | '\\' | ':' | '*' | '|' | '"'))
        .filter(|c| !(('\u{0}'..='\u{1f}').contains(c) || ('\u{80}'..='\u{9f}').contains(c)))
        .collect();
    if s.chars().all(|c| c == '.') {
        s.clear();
    }
    let re = regex::Regex::new(r"(?i)^(con|prn|aux|nul|com[0-9]|lpt[0-9])(\..*)?$").unwrap();
    if re.is_match(&s) {
        s.clear();
    }
    while s.ends_with('.') || s.ends_with(' ') {
        s.pop();
    }
    if s.len() > 255 {
        let mut end = 255;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
    }
    s.trim().to_string()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameCheck {
    Empty,
    Valid(String),
    Invalid(String),
}

/// Same validation rule as r2modman's create/rename dialogs.
pub fn check_name(input: &str, existing: &[String]) -> NameCheck {
    if input.trim().is_empty() {
        return NameCheck::Empty;
    }
    let clean = sanitize(input);
    let re = regex::Regex::new(r"^([a-zA-Z0-9])(\s|[a-zA-Z0-9]|_|-|[.])*$").unwrap();
    if clean.is_empty() || !re.is_match(input) {
        return NameCheck::Invalid(clean);
    }
    if existing.iter().any(|e| e.to_lowercase() == clean.to_lowercase()) {
        return NameCheck::Invalid(clean);
    }
    NameCheck::Valid(clean)
}

pub fn create(profiles_dir: &Path, name: &str) -> Result<PathBuf> {
    let p = profiles_dir.join(name);
    fs::create_dir_all(&p)?;
    if !p.join("mods.yml").exists() {
        fs::write(p.join("mods.yml"), "[]")?;
    }
    Ok(p)
}

pub fn rename(profiles_dir: &Path, old: &str, new: &str) -> Result<()> {
    if old.eq_ignore_ascii_case(DEFAULT) {
        return Err(Error::msg("The Default profile cannot be renamed."));
    }
    fs::rename(profiles_dir.join(old), profiles_dir.join(new))
        .map_err(|e| Error::new("Failed to rename profile", e.to_string()))?;
    Ok(())
}

/// Moves the profile into `trash` (so it can be restored by undo). Returns the trash path.
pub fn delete_to_trash(profiles_dir: &Path, name: &str, trash: &Path) -> Result<PathBuf> {
    let src = profiles_dir.join(name);
    let dst = trash.join(format!("profile-{}-{}", name, uuid::Uuid::new_v4()));
    fs::create_dir_all(trash)?;
    if fs::rename(&src, &dst).is_err() {
        // cross-device: copy + delete
        fsutil::copy_folder(&src, &dst)?;
        fs::remove_dir_all(&src)?;
    }
    Ok(dst)
}

pub fn restore_from_trash(profiles_dir: &Path, name: &str, trashed: &Path) -> Result<()> {
    let dst = profiles_dir.join(name);
    if dst.exists() {
        return Err(Error::msg(format!("A profile named \"{name}\" already exists")));
    }
    if fs::rename(trashed, &dst).is_err() {
        fsutil::copy_folder(trashed, &dst)?;
        fs::remove_dir_all(trashed)?;
    }
    Ok(())
}

/// Duplicate a profile (Kastrel extra).
pub fn duplicate(profiles_dir: &Path, src: &str, dst: &str) -> Result<()> {
    fsutil::copy_folder(&profiles_dir.join(src), &profiles_dir.join(dst))
}

pub fn update_tmp_name() -> &'static str {
    UPDATE_TMP
}

#[cfg(test)]
#[path = "tests/profile.rs"]
mod tests;

// ---------------------------------------------------------------- Kastrel profile extras

/// Extra profile data Kastrel keeps in `<profile>/_state/kastrel/` (ignored by r2modman,
/// excluded from game-folder linking, but included in exports so it travels with codes/files).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ProfileMeta {
    pub emoji: Option<String>,
    /// File name of the icon image inside the meta dir.
    pub icon: Option<String>,
    /// File name of the banner image inside the meta dir.
    pub banner: Option<String>,
    pub description: Option<String>,
}

/// Time played with a profile, in seconds. It is kept on this computer only and does not
/// travel with shared profiles.
pub fn playtime(profile: &Path) -> u64 {
    fs::read_to_string(playtime_file(profile))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("seconds").and_then(|s| s.as_u64()))
        .unwrap_or(0)
}

/// Add to the time played with a profile; returns the new total.
pub fn add_playtime(profile: &Path, seconds: u64) -> Result<u64> {
    let total = playtime(profile) + seconds;
    let file = playtime_file(profile);
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(&file, serde_json::json!({ "seconds": total }).to_string())?;
    Ok(total)
}

fn playtime_file(profile: &Path) -> PathBuf {
    // the folder of things that stay on this computer (see `archipelago::LOCAL_DIR`)
    profile.join("_state").join("kastrel-local").join("playtime.json")
}

pub const META_DIR: &str = "_state/kastrel";
/// Where versions released as "JustModMan" kept the extras. Still read from old profiles,
/// codes and `.r2z` files, and moved to [`META_DIR`] on first load.
pub const LEGACY_META_DIR: &str = "_state/justmodman";

pub fn meta_dir(profile: &Path) -> PathBuf {
    profile.join("_state").join("kastrel")
}

/// Moves extras written under the old name to the current folder (no-op if there are none).
pub fn migrate_meta(profile: &Path) {
    let old = profile.join("_state").join("justmodman");
    let new = meta_dir(profile);
    if old.is_dir() && !new.exists() {
        if fs::rename(&old, &new).is_err() && fsutil::copy_folder(&old, &new).is_ok() {
            let _ = fs::remove_dir_all(&old);
        }
    }
}

pub fn load_meta(profile: &Path) -> ProfileMeta {
    migrate_meta(profile);
    fs::read_to_string(meta_dir(profile).join("profile.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save_meta(profile: &Path, meta: &ProfileMeta) -> Result<()> {
    let d = meta_dir(profile);
    fs::create_dir_all(&d)?;
    fs::write(d.join("profile.json"), serde_json::to_string_pretty(meta)?)?;
    // drop images that are no longer referenced
    for f in fsutil::children(&d) {
        let n = fsutil::file_name(&f);
        if n != "profile.json" && Some(&n) != meta.icon.as_ref() && Some(&n) != meta.banner.as_ref() {
            let _ = fs::remove_file(f);
        }
    }
    Ok(())
}

pub fn icon_path(profile: &Path, meta: &ProfileMeta) -> Option<PathBuf> {
    meta.icon.as_ref().map(|n| meta_dir(profile).join(n)).filter(|p| p.is_file())
}

pub fn banner_path(profile: &Path, meta: &ProfileMeta) -> Option<PathBuf> {
    meta.banner.as_ref().map(|n| meta_dir(profile).join(n)).filter(|p| p.is_file())
}
