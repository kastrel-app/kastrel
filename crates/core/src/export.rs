//! Profile export/import: `.r2z` files and Thunderstore profile codes.
use crate::deps::{lookup, Combo};
use crate::manifest::{read_mod_list, InstalledMod};
use crate::thunderstore::{add_cdn_param, agent, PackageList};
use crate::version::Version;
use crate::{fsutil, yaml, Error, Result};
use base64::Engine;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const CODE_CREATE_URL: &str = "https://thunderstore.io/api/experimental/legacyprofile/create/";
pub const CODE_GET_URL: &str = "https://thunderstore.io/api/experimental/legacyprofile/get/";
pub const MAX_CODE_SIZE: u64 = 20_000_000;
pub const CONFIG_EXTS: &[&str] = &[".cfg", ".txt", ".json", ".yml", ".yaml", ".ini"];
const BLOCKED_EXTS: &[&str] = &[
    ".dll", ".exe", ".scr", ".com", ".pif", ".bat", ".cmd", ".ps1", ".vbs", ".vbe", ".js", ".jse", ".wsf", ".wsh",
    ".hta", ".msi", ".msix", ".sys", ".drv", ".cpl", ".ocx", ".lnk", ".reg", ".inf",
];

#[derive(Debug, Clone, PartialEq)]
pub struct ExportMod {
    pub name: String,
    pub version: Version,
    pub enabled: bool,
}

impl ExportMod {
    pub fn dependency_string(&self) -> String {
        format!("{}-{}", self.name, self.version)
    }
}

#[derive(Debug, Clone)]
pub struct ExportFormat {
    pub profile_name: String,
    pub mods: Vec<ExportMod>,
}

impl ExportFormat {
    pub fn to_yaml(&self) -> String {
        let v = json!({
            "profileName": self.profile_name,
            "mods": self.mods.iter().map(|m| json!({
                "name": m.name,
                "version": {"major": m.version.major, "minor": m.version.minor, "patch": m.version.patch},
                "enabled": m.enabled,
            })).collect::<Vec<_>>(),
        });
        yaml::to_string(&v)
    }

    pub fn parse(text: &str) -> Result<Self> {
        let v = yaml::parse(text).map_err(|_| Error::msg("Failed to parse yaml contents."))?;
        if v.is_null() {
            return Err(Error::msg("Failed to parse yaml contents."));
        }
        let profile_name = v
            .get("profileName")
            .and_then(|s| s.as_str())
            .ok_or_else(|| Error::new("Invalid profile", "Profile name is missing"))?
            .to_string();
        let mods_v = v
            .get("mods")
            .and_then(|m| m.as_array())
            .ok_or_else(|| Error::new("Invalid profile", "The mod list is invalid"))?;
        let num = |x: Option<&Value>| x.and_then(|n| n.as_u64().or_else(|| n.as_str().and_then(|s| s.parse().ok()))).unwrap_or(0);
        let mods = mods_v
            .iter()
            .map(|m| {
                let ver = m.get("version");
                ExportMod {
                    name: m.get("name").and_then(|s| s.as_str()).unwrap_or("").to_string(),
                    version: Version::new(
                        num(ver.and_then(|v| v.get("major"))),
                        num(ver.and_then(|v| v.get("minor"))),
                        num(ver.and_then(|v| v.get("patch"))),
                    ),
                    // missing => enabled (opposite of mods.yml)
                    enabled: m.get("enabled").map(|e| e.as_bool().unwrap_or(true)).unwrap_or(true),
                }
            })
            .collect();
        Ok(Self { profile_name, mods })
    }
}

fn has_config_ext(p: &str) -> bool {
    let l = p.to_lowercase();
    CONFIG_EXTS.iter().any(|e| l.ends_with(e)) && !l.ends_with("mods.yml")
}

/// Files of a profile that go into an export (excluding `BepInEx/config`, added separately).
pub fn export_file_list(profile: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    for f in fsutil::recursive_files(profile) {
        let rel = fsutil::relative(profile, &f);
        let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
        if parts.is_empty() {
            continue;
        }
        let top = parts[0].as_str();
        if matches!(top, "dotnet" | "_state" | "melonloader") {
            continue;
        }
        if top == "bepinex" && parts.len() > 1 && parts[1] == "config" {
            continue;
        }
        if top == "bepinex" && parts.len() == 4 && parts[1] == "plugins" && parts[3] == "manifest.json" {
            continue;
        }
        if top == "gdweave" && parts.len() > 1 && (parts[1] == "core" || parts[1] == "mods") {
            continue;
        }
        if has_config_ext(&rel.to_string_lossy()) {
            out.push(f);
        }
    }
    out
}

/// Write `<dest>` as an r2z export of `profile`. Archipelago connection data stays out.
pub fn build_r2z(profile: &Path, profile_name: &str, dest: &Path) -> Result<u64> {
    build_r2z_with(profile, profile_name, dest, None)
}

/// Like [`build_r2z`]; with `share` the export also carries the profile's Archipelago
/// connection, so the receiver gets a profile that is ready to play.
pub fn build_r2z_with(profile: &Path, profile_name: &str, dest: &Path, share: Option<crate::archipelago::Share>) -> Result<u64> {
    let ap = crate::archipelago::load(profile);
    let share = share.filter(|_| ap.enabled && ap.is_complete());
    let mods = read_mod_list(profile)?;
    if mods.is_empty() {
        return Err(Error::new("Profile is empty", "The profile must contain at least one mod to export it as a file."));
    }
    // our Archipelago Connect companions are not on Thunderstore; the receiver's Kastrel adds
    // them itself when the profile is an Archipelago profile there
    let ours = crate::archipelago::connect::Index::current().kastrel_package_names();
    let fmt = ExportFormat {
        profile_name: profile_name.to_string(),
        mods: mods.iter().filter(|m| !ours.contains(&m.name)).map(|m| ExportMod { name: m.name.clone(), version: m.version, enabled: m.enabled }).collect(),
    };
    if let Some(p) = dest.parent() {
        std::fs::create_dir_all(p)?;
    }
    let f = std::fs::File::create(dest)?;
    let mut zw = zip::ZipWriter::new(f);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zw.start_file("export.r2x", opts)?;
    zw.write_all(fmt.to_yaml().as_bytes())?;
    let recipes = crate::archipelago::Recipes::current();
    let cfg = profile.join("BepInEx").join("config");
    if cfg.is_dir() {
        for f in fsutil::recursive_files(&cfg) {
            let rel = fsutil::relative(&cfg, &f).to_string_lossy().replace('\\', "/");
            zw.start_file(format!("config/{rel}"), opts)?;
            // Archipelago connection data (address, slot, password) only leaves with `share`
            let private = recipes.recipes.iter().filter_map(|r| r.config.as_ref()).any(|c| c.file.eq_ignore_ascii_case(&format!("BepInEx/config/{rel}")));
            let redacted = if private { std::fs::read_to_string(&f).ok().and_then(|t| crate::archipelago::redact_for_export(&format!("BepInEx/config/{rel}"), &t, &recipes, share.map(|s| (&ap, s)))) } else { None };
            match redacted {
                Some(t) => zw.write_all(t.as_bytes())?,
                None => {
                    let mut r = std::fs::File::open(&f)?;
                    std::io::copy(&mut r, &mut zw)?;
                }
            }
        }
    }
    // Kastrel extras (emoji, icon, banner) - r2modman ignores these
    let meta = crate::profile::meta_dir(profile);
    if meta.is_dir() {
        for f in fsutil::recursive_files(&meta) {
            let rel = fsutil::relative(profile, &f).to_string_lossy().replace('\\', "/");
            zw.start_file(rel, opts)?;
            let mut r = std::fs::File::open(&f)?;
            std::io::copy(&mut r, &mut zw)?;
        }
    }
    if let Some(share) = share {
        zw.start_file(crate::archipelago::SHARE_FILE, opts)?;
        zw.write_all(crate::archipelago::shared_json(&ap, share).as_bytes())?;
    }
    for f in export_file_list(profile) {
        // r2modman writes OS separators here; we use forward slashes (both are accepted on import)
        let rel = fsutil::relative(profile, &f).to_string_lossy().replace('\\', "/");
        zw.start_file(rel, opts)?;
        let mut r = std::fs::File::open(&f)?;
        std::io::copy(&mut r, &mut zw)?;
    }
    zw.finish()?;
    Ok(std::fs::metadata(dest)?.len())
}

/// Upload an r2z as profile code, returns the code.
pub fn upload_code(r2z: &Path) -> Result<String> {
    let size = std::fs::metadata(r2z)?.len();
    if size > MAX_CODE_SIZE {
        return Err(Error::new(
            "The profile is too large to be exported as a code",
            format!(
                "The profile is {} which exceeds the maximum of {}. Exports include the BepInEx/config folder and all {} files.",
                fsutil::human_size(size),
                fsutil::human_size(MAX_CODE_SIZE),
                CONFIG_EXTS.join(" ")
            ),
        )
        .with_solution("You can still export the profile as a file."));
    }
    let bytes = std::fs::read(r2z)?;
    let body = format!("#r2modman\n{}", base64::engine::general_purpose::STANDARD.encode(bytes));
    let resp = agent()
        .post(CODE_CREATE_URL)
        .timeout(Duration::from_secs(60))
        .set("Content-Type", "application/octet-stream")
        .send_string(&body)
        .map_err(|e| {
            let e: Error = e.into();
            Error::new("Failed to export profile", e.message)
        })?;
    let v: Value = resp.into_json().map_err(|e| Error::new("Failed to export profile", e.to_string()))?;
    v.get("key")
        .and_then(|k| k.as_str())
        .map(String::from)
        .ok_or_else(|| Error::new("Failed to export profile", "No code returned"))
}

pub fn is_valid_code(code: &str) -> bool {
    regex::Regex::new(r"(?i)^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$").unwrap().is_match(code.trim())
}

/// Download a profile code into `dest_dir/import.r2z`.
pub fn download_code(code: &str, dest_dir: &Path) -> Result<PathBuf> {
    let url = add_cdn_param(&format!("{CODE_GET_URL}{}/", code.trim()));
    let mut last = None;
    for _ in 0..5 {
        match agent().get(&url).timeout(Duration::from_secs(30)).call() {
            Ok(resp) => {
                let mut text = String::new();
                resp.into_reader()
                    .read_to_string(&mut text)
                    .map_err(|e| Error::new("Failed to download the profile", e.to_string()))?;
                if !text.starts_with("#r2modman") {
                    return Err(Error::new("Invalid profile data", "The code does not point to an r2modman profile."));
                }
                let b64: String = text["#r2modman".len()..].chars().filter(|c| !c.is_whitespace()).collect();
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(b64.trim_end_matches('='))
                    .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(b64.trim_end_matches('=')))
                    .map_err(|e| Error::new("Invalid profile data", e.to_string()))?;
                std::fs::create_dir_all(dest_dir)?;
                let p = dest_dir.join("import.r2z");
                std::fs::write(&p, bytes)?;
                return Ok(p);
            }
            Err(ureq::Error::Status(404, _)) => {
                return Err(Error::new("Failed to download the profile", "The profile code does not exist (404).")
                    .with_solution("Check the code for typos."));
            }
            Err(e) => {
                last = Some(e);
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    }
    let e: Error = last.unwrap().into();
    Err(Error::new("Failed to download the profile", e.message)
        .with_solution("Check your network connection or switch the CDN in the settings."))
}

/// Read `export.r2x` from an `.r2z` (or a bare `.r2x` file).
pub fn read_profile_file(path: &Path) -> Result<ExportFormat> {
    let name = path.to_string_lossy().to_lowercase();
    let text = if name.ends_with(".r2x") {
        std::fs::read_to_string(path)?
    } else {
        let f = std::fs::File::open(path)?;
        let mut z = zip::ZipArchive::new(std::io::BufReader::new(f))?;
        let mut e = z
            .by_name("export.r2x")
            .map_err(|_| Error::new("Invalid profile file", "The file does not contain export.r2x"))?;
        let mut s = String::new();
        e.read_to_string(&mut s).map_err(|e| Error::new("Invalid profile file", e.to_string()))?;
        s
    };
    if text.trim().is_empty() {
        return Err(Error::new("Invalid profile file", "export.r2x is empty"));
    }
    ExportFormat::parse(&text)
}

pub struct ImportPlan {
    pub format: ExportFormat,
    pub known: Vec<Combo>,
    pub unknown: Vec<String>,
}

pub fn plan_import(format: ExportFormat, list: &PackageList) -> ImportPlan {
    let deps: Vec<String> = format.mods.iter().map(|m| m.dependency_string()).collect();
    let (known, mut unknown) = lookup(list, &deps, false);
    unknown.sort();
    ImportPlan { format, known, unknown }
}

/// Extract configs (everything but executables) from the zip into the profile.
pub fn extract_configs(zip_path: &Path, profile: &Path) -> Result<()> {
    if zip_path.to_string_lossy().to_lowercase().ends_with(".r2x") {
        return Ok(());
    }
    let f = std::fs::File::open(zip_path)?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f))?;
    for i in 0..z.len() {
        let mut e = z.by_index(i)?;
        let name = e.name().to_string();
        let lname = name.to_lowercase();
        if lname == "export.r2x" || lname == "mods.yml" || e.is_dir() || name.ends_with('/') {
            continue;
        }
        if BLOCKED_EXTS.iter().any(|x| lname.ends_with(x)) {
            continue;
        }
        // data that only this computer writes (Archipelago settings, bridge instructions)
        if lname.replace('\\', "/").starts_with("_state/kastrel-local/") {
            continue;
        }
        let base = if name.starts_with("config/") || name.starts_with("config\\") { profile.join("BepInEx") } else { profile.to_path_buf() };
        let Some(out) = fsutil::safe_join(&base, &name) else { continue };
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p)?;
        }
        let mut w = std::fs::File::create(&out)?;
        std::io::copy(&mut e, &mut w)?;
    }
    Ok(())
}

/// Plain text list of dependency strings.
pub fn dependency_strings(mods: &[InstalledMod]) -> String {
    mods.iter().map(|m| format!("{}-{}", m.name, m.version)).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn r2x_roundtrip() {
        let f = ExportFormat {
            profile_name: "My Profile".into(),
            mods: vec![ExportMod { name: "a-b".into(), version: Version::new(1, 2, 3), enabled: false }],
        };
        let y = f.to_yaml();
        let back = ExportFormat::parse(&y).unwrap();
        assert_eq!(back.profile_name, "My Profile");
        assert_eq!(back.mods, f.mods);
        let missing_enabled = "profileName: x\nmods:\n  - name: a-b\n    version:\n      major: 1\n      minor: 0\n      patch: 0\n";
        assert!(ExportFormat::parse(missing_enabled).unwrap().mods[0].enabled);
    }
    #[test]
    fn codes() {
        assert!(is_valid_code("018f1b9c-1234-4abc-9def-0123456789ab"));
        assert!(!is_valid_code("nope"));
    }

    #[test]
    fn our_connect_companions_stay_out_of_exports() {
        use crate::archipelago::connect::{Companion, Entry, Index, Package};
        let mut index = Index { format: 1, ..Default::default() };
        let pkg = Package { name: "Kastrel-Test_Autoconnect".into(), version: "1.0.0".into(), ..Default::default() };
        // a community no other test uses, as the index is shared by the whole process
        index.games.insert("export-test-only".into(), Entry { companions: vec![Companion::Kastrel(pkg)], ..Default::default() });
        Index::set_current(index);

        let tmp = tempfile::tempdir().unwrap();
        let profile = tmp.path().join("p");
        std::fs::create_dir_all(&profile).unwrap();
        let m = |name: &str| InstalledMod { manifest_version: 2, name: name.into(), version: Version::new(1, 0, 0), enabled: true, ..Default::default() };
        crate::manifest::write_mod_list(&profile, &[m("Author-Mod"), m("Kastrel-Test_Autoconnect")]).unwrap();
        let out = tmp.path().join("p.r2z");
        build_r2z(&profile, "P", &out).unwrap();
        let mut z = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
        let mut text = String::new();
        z.by_name("export.r2x").unwrap().read_to_string(&mut text).unwrap();
        let back = ExportFormat::parse(&text).unwrap();
        assert_eq!(back.mods.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), vec!["Author-Mod"]);
    }
}

/// Kastrel extras inside an `.r2z` (None for plain r2modman/Thunderstore profiles).
/// Files exported by versions named "JustModMan" keep them under the legacy folder.
pub fn read_meta(zip_path: &Path) -> Option<crate::profile::ProfileMeta> {
    let f = std::fs::File::open(zip_path).ok()?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f)).ok()?;
    let dir = meta_dir_in(&mut z)?;
    let mut e = z.by_name(&format!("{dir}/profile.json")).ok()?;
    let mut s = String::new();
    e.read_to_string(&mut s).ok()?;
    serde_json::from_str(&s).ok()
}

/// Extract one image of the extras to `dest` (for previews in the import dialog).
pub fn extract_meta_file(zip_path: &Path, name: &str, dest: &Path) -> Option<PathBuf> {
    let f = std::fs::File::open(zip_path).ok()?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f)).ok()?;
    let dir = meta_dir_in(&mut z)?;
    let mut e = z.by_name(&format!("{dir}/{name}")).ok()?;
    std::fs::create_dir_all(dest.parent()?).ok()?;
    let mut w = std::fs::File::create(dest).ok()?;
    std::io::copy(&mut e, &mut w).ok()?;
    Some(dest.to_path_buf())
}

/// Folder of the extras inside an archive: current name first, then the legacy one.
fn meta_dir_in<R: std::io::Read + std::io::Seek>(z: &mut zip::ZipArchive<R>) -> Option<&'static str> {
    use crate::profile::{LEGACY_META_DIR, META_DIR};
    [META_DIR, LEGACY_META_DIR].into_iter().find(|d| z.by_name(&format!("{d}/profile.json")).is_ok())
}

#[cfg(test)]
mod meta_tests {
    use super::*;
    #[test]
    fn extras_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("prof");
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join("mods.yml"), "- manifestVersion: 1\n  name: a-b\n  versionNumber:\n    major: 1\n    minor: 0\n    patch: 0\n  enabled: true\n").unwrap();
        let meta = crate::profile::ProfileMeta { emoji: Some("🎮".into()), banner: Some("banner-1.jpg".into()), ..Default::default() };
        std::fs::create_dir_all(crate::profile::meta_dir(&p)).unwrap();
        std::fs::write(crate::profile::meta_dir(&p).join("banner-1.jpg"), b"jpg").unwrap();
        crate::profile::save_meta(&p, &meta).unwrap();
        let out = tmp.path().join("x.r2z");
        build_r2z(&p, "prof", &out).unwrap();
        assert_eq!(read_meta(&out), Some(meta));
        let q = tmp.path().join("imported");
        std::fs::create_dir_all(&q).unwrap();
        extract_configs(&out, &q).unwrap();
        let m2 = crate::profile::load_meta(&q);
        assert_eq!(m2.emoji.as_deref(), Some("🎮"));
        assert!(crate::profile::banner_path(&q, &m2).is_some());
    }

    /// Codes and files shared by versions named "JustModMan" keep their extras.
    #[test]
    fn legacy_extras_are_read_and_migrated() {
        use std::io::Write;
        let tmp = tempfile::tempdir().unwrap();
        let out = tmp.path().join("old.r2z");
        let mut zw = zip::ZipWriter::new(std::fs::File::create(&out).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        zw.start_file("export.r2x", opts).unwrap();
        zw.write_all(b"profileName: old\nmods: []\n").unwrap();
        zw.start_file("_state/justmodman/profile.json", opts).unwrap();
        zw.write_all(br#"{"emoji":"x","banner":"banner-1.jpg"}"#).unwrap();
        zw.start_file("_state/justmodman/banner-1.jpg", opts).unwrap();
        zw.write_all(b"jpg").unwrap();
        zw.finish().unwrap();

        let meta = read_meta(&out).expect("legacy extras found");
        assert_eq!(meta.banner.as_deref(), Some("banner-1.jpg"));
        let preview = tmp.path().join("prev.jpg");
        assert!(extract_meta_file(&out, "banner-1.jpg", &preview).is_some());

        let q = tmp.path().join("imported");
        std::fs::create_dir_all(&q).unwrap();
        extract_configs(&out, &q).unwrap();
        let m2 = crate::profile::load_meta(&q);
        assert_eq!(m2.banner.as_deref(), Some("banner-1.jpg"));
        assert!(crate::profile::banner_path(&q, &m2).is_some());
        assert!(crate::profile::meta_dir(&q).is_dir());
        assert!(!q.join("_state").join("justmodman").exists(), "legacy folder moved");
    }
}
