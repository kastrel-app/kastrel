//! "Import local mod" (zip or single file, e.g. a .dll).
use crate::install::{install_mod, uninstall_mod, Ctx};
use crate::manifest::{read_mod_list, write_mod_list, InstalledMod};
use crate::version::Version;
use crate::{fsutil, Error, Result};
use serde_json::{json, Value};
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LocalModInfo {
    pub name: String,
    pub author: String,
    pub description: String,
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub dependencies: Vec<String>,
    pub website: String,
}

fn sanitize_ver(p: &str) -> u64 {
    let d: String = p.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect();
    d.parse().unwrap_or(0)
}

fn from_file_name(path: &Path) -> LocalModInfo {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let hy: Vec<&str> = stem.split('-').collect();
    let us: Vec<&str> = stem.split('_').collect();
    let mut info = LocalModInfo { author: "Unknown".into(), ..Default::default() };
    let ver = |v: &str, info: &mut LocalModInfo| {
        let parts: Vec<&str> = v.split('.').collect();
        info.major = parts.first().map(|x| sanitize_ver(x)).unwrap_or(0);
        info.minor = parts.get(1).map(|x| sanitize_ver(x)).unwrap_or(0);
        info.patch = parts.get(2).map(|x| sanitize_ver(x)).unwrap_or(0);
    };
    if hy.len() == 3 {
        info.author = hy[0].into();
        info.name = hy[1].into();
        ver(hy[2], &mut info);
    } else if hy.len() == 2 {
        info.name = hy[0].into();
        ver(hy[1], &mut info);
    } else if us.len() == 3 {
        info.author = us[0].into();
        info.name = us[1].into();
        ver(us[2], &mut info);
    } else if us.len() == 2 {
        info.name = us[0].into();
        ver(us[1], &mut info);
    } else {
        info.name = stem;
    }
    info
}

/// Prefill the import form from the file.
pub fn inspect(path: &Path) -> LocalModInfo {
    let base = from_file_name(path);
    if !path.to_string_lossy().to_lowercase().ends_with(".zip") {
        return base;
    }
    let Ok(f) = std::fs::File::open(path) else { return base };
    let Ok(mut z) = zip::ZipArchive::new(f) else { return base };
    let Ok(mut e) = z.by_name("manifest.json") else { return base };
    let mut text = String::new();
    if e.read_to_string(&mut text).is_err() {
        return base;
    }
    let Ok(v) = serde_json::from_str::<Value>(text.trim().trim_start_matches('\u{feff}')) else { return base };
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).map(String::from);
    let ver = s("version_number").or_else(|| s("Version")).unwrap_or_default();
    let vv = Version::parse(&ver);
    let author = s("AuthorName").or_else(|| s("author")).unwrap_or(base.author.clone());
    LocalModInfo {
        name: s("name").or_else(|| s("DisplayName")).or_else(|| s("Name")).unwrap_or(base.name.clone()),
        author,
        description: s("description").or_else(|| s("Description")).unwrap_or_default(),
        major: vv.major,
        minor: vv.minor,
        patch: vv.patch,
        dependencies: v
            .get("dependencies")
            .or_else(|| v.get("Dependencies"))
            .and_then(|d| d.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
            .unwrap_or_default(),
        website: s("website_url").unwrap_or_default(),
    }
}

pub fn validate(info: &LocalModInfo) -> Option<&'static str> {
    if info.name.trim().is_empty() {
        return Some("The mod name must not be empty.");
    }
    if info.author.trim().is_empty() {
        return Some("The mod author must not be empty.");
    }
    None
}

/// Copy/extract into the cache and install into the profile.
pub fn import(ctx: &Ctx, path: &Path, info: &LocalModInfo) -> Result<Vec<InstalledMod>> {
    if let Some(msg) = validate(info) {
        return Err(Error::new("Invalid mod information", msg));
    }
    let name = format!("{}-{}", info.author.trim(), info.name.trim().replace(' ', "_"));
    let version = Version::new(info.major, info.minor, info.patch);
    let m = InstalledMod {
        manifest_version: 2,
        name: name.clone(),
        author_name: info.author.trim().into(),
        website_url: info.website.clone(),
        display_name: info.name.trim().into(),
        description: info.description.trim().into(),
        game_version: String::new(),
        network_mode: String::new(),
        package_type: String::new(),
        install_mode: String::new(),
        dependencies: info.dependencies.clone(),
        version,
        installed_at_time: chrono::Utc::now().timestamp_millis(),
        ..Default::default()
    };
    let cache = ctx.cache_of(&m);
    fsutil::remove_dir_if_exists(&cache)?;
    std::fs::create_dir_all(&cache)?;
    if path.to_string_lossy().to_lowercase().ends_with(".zip") {
        fsutil::extract_zip(path, &cache)?;
    } else {
        std::fs::copy(path, cache.join(fsutil::file_name(path)))?;
    }
    if !cache.join("manifest.json").exists() {
        let man = json!({"name": m.display_name, "description": m.description, "version_number": version.to_string(),
            "dependencies": m.dependencies, "website_url": ""});
        std::fs::write(cache.join("manifest.json"), serde_json::to_string_pretty(&man)?)?;
    }
    std::fs::write(cache.join("mm_v2_manifest.json"), serde_json::to_string(&m.to_value())?)?;
    let mut mods = read_mod_list(&ctx.profile)?;
    let pos = mods.iter().position(|x| x.name == m.name);
    if let Some(i) = pos {
        uninstall_mod(ctx, &mods[i])?;
    } else {
        uninstall_mod(ctx, &m)?;
    }
    install_mod(ctx, &m)?;
    match pos {
        Some(i) => mods[i] = m,
        None => mods.push(m),
    }
    write_mod_list(&ctx.profile, &mods)?;
    Ok(mods)
}

#[cfg(test)]
#[path = "tests/local_import.rs"]
mod tests;
