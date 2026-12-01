//! Config file discovery for the config editor.
use crate::fsutil;
use std::path::{Path, PathBuf};

pub const EXTS: &[&str] = &["cfg", "txt", "json", "yml", "yaml", "ini"];

#[derive(Debug, Clone)]
pub struct ConfigFile {
    /// Path relative to the profile (OS separators).
    pub name: String,
    pub path: PathBuf,
    pub modified: Option<std::time::SystemTime>,
    pub size: u64,
}

pub fn discover(profile: &Path) -> Vec<ConfigFile> {
    let mut out = vec![];
    for top in fsutil::children(profile).into_iter().filter(|p| p.is_dir()) {
        let tn = fsutil::file_name(&top).to_lowercase();
        if tn == "dotnet" || tn == "_state" {
            continue;
        }
        for f in fsutil::recursive_files(&top) {
            let rel = fsutil::relative(profile, &f);
            let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
            if parts.len() == 4 && parts[0] == "bepinex" && parts[1] == "plugins" && parts[3] == "manifest.json" {
                continue;
            }
            let ext = f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if !EXTS.contains(&ext.as_str()) {
                continue;
            }
            out.push(make(profile, &f));
        }
    }
    if let Some(ue) = fsutil::children(profile)
        .into_iter()
        .find(|p| p.is_file() && fsutil::file_name(p).to_lowercase().ends_with("ue4ss-settings.ini"))
    {
        let mut c = make(profile, &ue);
        c.name = "UE4SS-settings.ini".into();
        out.push(c);
    }
    out
}

fn make(profile: &Path, f: &Path) -> ConfigFile {
    let md = std::fs::metadata(f).ok();
    ConfigFile {
        name: fsutil::relative(profile, f).to_string_lossy().into_owned(),
        path: f.to_path_buf(),
        modified: md.as_ref().and_then(|m| m.modified().ok()),
        size: md.map(|m| m.len()).unwrap_or(0),
    }
}

#[cfg(test)]
#[path = "tests/configs.rs"]
mod tests;
