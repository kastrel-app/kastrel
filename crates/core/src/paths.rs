//! Data directory layout (r2modman-compatible below `root`).
//!
//! ```text
//! root/
//!   latest-ecosystem-schema.json
//!   _import_cache/import.r2z
//!   <internalFolderName>/            (mod root)
//!     profiles/<name>/mods.yml ...
//!     cache/<Owner-Name>/<x.y.z>/ ...
//!     exports/
//! app_dir/                            (Kastrel's own settings, package DB, image cache)
//! ```
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Paths {
    /// Data folder holding per-game mod roots (may be r2modman's folder or a custom one).
    pub root: PathBuf,
    /// Kastrel's own app folder (settings, package DB, image cache, trash for undo).
    pub app_dir: PathBuf,
    /// Per-game mod-root overrides (internal folder name -> folder), e.g. on another drive.
    pub game_roots: std::collections::HashMap<String, PathBuf>,
}

impl Paths {
    pub fn default_app_dir() -> PathBuf {
        dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("Kastrel")
    }

    /// App folder of versions released as "JustModMan".
    pub fn legacy_app_dir() -> PathBuf {
        dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("JustModMan")
    }

    /// First start after the rename: move the old app folder (settings, profiles in the default
    /// data folder, caches) to the new one. Returns true if something was moved.
    /// Mod folders on other drives (`D:\JustModMan\<game>`) stay where they are; their full paths
    /// are stored in the settings and keep working.
    pub fn migrate_legacy_app_dir() -> std::io::Result<bool> {
        migrate_app_dir(&Self::legacy_app_dir(), &Self::default_app_dir())
    }

    /// r2modman's default data folder (`%APPDATA%/r2modmanPlus-local`).
    pub fn r2modman_dir() -> PathBuf {
        dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("r2modmanPlus-local")
    }

    pub fn new(root: PathBuf, app_dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&root);
        let _ = std::fs::create_dir_all(&app_dir);
        Self { root, app_dir, game_roots: Default::default() }
    }

    pub fn mod_root(&self, internal_folder: &str) -> PathBuf {
        match self.game_roots.get(internal_folder) {
            Some(p) => p.clone(),
            None => self.root.join(internal_folder),
        }
    }
    /// Default location of a game's mod root inside a data folder on `drive_root` (e.g. `D:`).
    pub fn suggested_root_on(drive_root: &Path, internal_folder: &str) -> PathBuf {
        drive_root.join("Kastrel").join(internal_folder)
    }
    pub fn profiles_dir(&self, internal_folder: &str) -> PathBuf {
        self.mod_root(internal_folder).join("profiles")
    }
    pub fn profile_dir(&self, internal_folder: &str, profile: &str) -> PathBuf {
        self.profiles_dir(internal_folder).join(profile)
    }
    pub fn cache_dir(&self, internal_folder: &str) -> PathBuf {
        self.mod_root(internal_folder).join("cache")
    }
    pub fn exports_dir(&self, internal_folder: &str) -> PathBuf {
        self.mod_root(internal_folder).join("exports")
    }
    pub fn import_cache(&self) -> PathBuf {
        self.root.join("_import_cache")
    }
    pub fn ecosystem_cache(&self) -> PathBuf {
        self.app_dir.join("latest-ecosystem-schema.json")
    }
    pub fn settings_file(&self) -> PathBuf {
        self.app_dir.join("settings.json")
    }
    pub fn game_settings_dir(&self) -> PathBuf {
        self.app_dir.join("games")
    }
    pub fn package_db_dir(&self) -> PathBuf {
        self.app_dir.join("packages")
    }
    pub fn image_cache(&self) -> PathBuf {
        self.app_dir.join("image-cache")
    }
    pub fn trash_dir(&self) -> PathBuf {
        self.app_dir.join("trash")
    }
    /// Downloaded Archipelago recipes (how each game's Archipelago mod gets its connection).
    pub fn archipelago_recipes(&self) -> PathBuf {
        self.app_dir.join("archipelago").join("recipes.json")
    }
    /// Archipelago Connect: the signed index and the packages from it.
    pub fn archipelago_connect(&self) -> PathBuf {
        self.app_dir.join("archipelago").join("connect")
    }
    /// Cached Archipelago data packages (id to name tables), one file per checksum.
    pub fn archipelago_packages(&self) -> PathBuf {
        self.app_dir.join("archipelago").join("datapackage")
    }
    pub fn log_file(&self) -> PathBuf {
        self.app_dir.join("log.txt")
    }

    /// `cache/<name>/<version>`
    pub fn package_cache(&self, internal_folder: &str, full_name: &str, version: &str) -> PathBuf {
        self.cache_dir(internal_folder).join(full_name).join(version)
    }
    pub fn online_marker(&self, internal_folder: &str, dep_string: &str) -> PathBuf {
        self.cache_dir(internal_folder).join("_state").join("online").join(dep_string)
    }
}

fn migrate_app_dir(old: &Path, new: &Path) -> std::io::Result<bool> {
    if new.exists() || !old.is_dir() {
        return Ok(false);
    }
    if std::fs::rename(old, new).is_err() {
        // e.g. a file is still open: copy instead and keep the old folder as it is
        crate::fsutil::copy_folder(old, new).map_err(|e| std::io::Error::other(e.to_string()))?;
    }
    // a custom data folder or per-game folder inside the old app folder moved along with it
    let mut s = crate::settings::GlobalSettings::load(new);
    let rebase = |p: &str| -> Option<String> { Path::new(p).strip_prefix(old).ok().map(|rest| new.join(rest).display().to_string()) };
    let mut changed = false;
    if let Some(d) = rebase(&s.data_directory) {
        s.data_directory = d;
        changed = true;
    }
    for v in s.game_storage.values_mut() {
        if let Some(d) = rebase(v) {
            *v = d;
            changed = true;
        }
    }
    if changed {
        s.save(new).map_err(|e| std::io::Error::other(e.to_string()))?;
    }
    Ok(true)
}

/// Mask the Windows user name in a path (troubleshooting info).
pub fn mask_user(p: &Path) -> String {
    let s = p.display().to_string();
    let re = regex::Regex::new(r"([A-Za-z]:)[\\/]Users[\\/][^\\/]+[\\/]").unwrap();
    re.replace(&s, "$1\\Users\\***\\").into_owned()
}

#[cfg(test)]
mod migrate_tests {
    use super::*;

    #[test]
    fn moves_old_app_folder_and_rebases_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let old = tmp.path().join("JustModMan");
        let new = tmp.path().join("Kastrel");
        std::fs::create_dir_all(old.join("data").join("REPO").join("profiles").join("Default")).unwrap();
        let mut s = crate::settings::GlobalSettings::default();
        s.data_directory = old.join("data").display().to_string();
        s.game_storage.insert("REPO".into(), old.join("data").join("REPO").display().to_string());
        s.game_storage.insert("PEAK".into(), r"D:\JustModMan\PEAK".into());
        s.save(&old).unwrap();

        assert!(migrate_app_dir(&old, &new).unwrap());
        assert!(!old.exists());
        assert!(new.join("data").join("REPO").join("profiles").join("Default").is_dir());
        let s2 = crate::settings::GlobalSettings::load(&new);
        assert_eq!(s2.data_directory, new.join("data").display().to_string());
        assert_eq!(s2.game_storage["REPO"], new.join("data").join("REPO").display().to_string());
        assert_eq!(s2.game_storage["PEAK"], r"D:\JustModMan\PEAK", "other drives stay untouched");

        // second start: nothing to do
        assert!(!migrate_app_dir(&old, &new).unwrap());
    }

    #[test]
    fn keeps_existing_new_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let old = tmp.path().join("JustModMan");
        let new = tmp.path().join("Kastrel");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        assert!(!migrate_app_dir(&old, &new).unwrap());
        assert!(old.exists());
    }
}
