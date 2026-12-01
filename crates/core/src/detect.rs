//! Automatic detection of installed games (Steam, Epic Games Store, Xbox / Game Pass).
use crate::ecosystem::{Ecosystem, Game};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

// ---------------------------------------------------------------- VDF (KeyValues) parser

#[derive(Debug, Clone)]
pub enum Vdf {
    Str(String),
    Obj(Vec<(String, Vdf)>),
}

impl Vdf {
    pub fn get(&self, key: &str) -> Option<&Vdf> {
        match self {
            Vdf::Obj(items) => items.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Vdf::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn entries(&self) -> &[(String, Vdf)] {
        match self {
            Vdf::Obj(items) => items,
            _ => &[],
        }
    }
}

pub fn parse_vdf(text: &str) -> Option<Vdf> {
    let chars: Vec<char> = text.chars().collect();
    let mut pos = 0;
    let items = parse_obj(&chars, &mut pos)?;
    Some(Vdf::Obj(items))
}

fn skip_ws(c: &[char], p: &mut usize) {
    loop {
        while *p < c.len() && c[*p].is_whitespace() {
            *p += 1;
        }
        if *p + 1 < c.len() && c[*p] == '/' && c[*p + 1] == '/' {
            while *p < c.len() && c[*p] != '\n' {
                *p += 1;
            }
            continue;
        }
        break;
    }
}

fn parse_token(c: &[char], p: &mut usize) -> Option<String> {
    skip_ws(c, p);
    if *p >= c.len() {
        return None;
    }
    if c[*p] == '"' {
        *p += 1;
        let mut s = String::new();
        while *p < c.len() && c[*p] != '"' {
            if c[*p] == '\\' && *p + 1 < c.len() {
                *p += 1;
                match c[*p] {
                    'n' => s.push('\n'),
                    't' => s.push('\t'),
                    other => s.push(other),
                }
            } else {
                s.push(c[*p]);
            }
            *p += 1;
        }
        *p += 1;
        Some(s)
    } else {
        let mut s = String::new();
        while *p < c.len() && !c[*p].is_whitespace() && c[*p] != '{' && c[*p] != '}' && c[*p] != '"' {
            s.push(c[*p]);
            *p += 1;
        }
        if s.is_empty() { None } else { Some(s) }
    }
}

fn parse_obj(c: &[char], p: &mut usize) -> Option<Vec<(String, Vdf)>> {
    let mut items = vec![];
    loop {
        skip_ws(c, p);
        if *p >= c.len() {
            return Some(items);
        }
        if c[*p] == '}' {
            *p += 1;
            return Some(items);
        }
        let key = parse_token(c, p)?;
        skip_ws(c, p);
        if *p < c.len() && c[*p] == '{' {
            *p += 1;
            let sub = parse_obj(c, p)?;
            items.push((key, Vdf::Obj(sub)));
        } else {
            let val = parse_token(c, p).unwrap_or_default();
            items.push((key, Vdf::Str(val)));
        }
    }
}

// ---------------------------------------------------------------- Steam

#[cfg(windows)]
fn reg_str(root: winreg::HKEY, path: &str, name: &str) -> Option<String> {
    winreg::RegKey::predef(root).open_subkey(path).ok()?.get_value::<String, _>(name).ok()
}

/// Steam install dir: explicit setting, then registry (HKLM InstallPath, HKCU SteamPath), then default path.
pub fn steam_dir(setting: Option<&str>) -> Option<PathBuf> {
    if let Some(s) = setting.filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(s));
    }
    steam_candidates().into_iter().find(|p| p.exists())
}

/// Where Steam may be installed, most likely first (registry entries, then the default folder).
fn steam_candidates() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        use winreg::enums::*;
        let mut v: Vec<PathBuf> = [
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath"),
            (HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath"),
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\Valve\Steam", "InstallPath"),
        ]
        .into_iter()
        .filter_map(|(root, path, name)| reg_str(root, path, name))
        .map(|p| PathBuf::from(p.replace('/', "\\")))
        .collect();
        v.push(PathBuf::from(r"C:\Program Files (x86)\Steam"));
        v
    }
    #[cfg(not(windows))]
    {
        let home = dirs::home_dir();
        [".local/share/Steam", ".steam/steam", ".var/app/com.valvesoftware.Steam/data/Steam"]
            .iter()
            .filter_map(|c| home.as_ref().map(|h| h.join(c)))
            .collect()
    }
}

/// All `steamapps` folders (main + libraries from libraryfolders.vdf).
pub fn steam_libraries(steam: &Path) -> Vec<PathBuf> {
    let main = steam.join("steamapps");
    let mut libs = vec![main.clone()];
    if let Some(vdf_path) = crate::fsutil::find_child_ci(&main, "libraryfolders.vdf") {
        if let Some(v) = std::fs::read_to_string(vdf_path).ok().and_then(|t| parse_vdf(&t)) {
            let root = v.get("libraryfolders").or_else(|| v.get("LibraryFolders"));
            if let Some(root) = root {
                for (k, val) in root.entries() {
                    if k.parse::<u32>().is_err() {
                        continue;
                    }
                    let path = match val {
                        Vdf::Str(s) => Some(s.clone()),
                        Vdf::Obj(_) => val.get("path").and_then(|p| p.as_str()).map(String::from),
                    };
                    if let Some(p) = path {
                        let lib = PathBuf::from(p).join("steamapps");
                        if !libs.iter().any(|l| same_path(l, &lib)) {
                            libs.push(lib);
                        }
                    }
                }
            }
        }
    }
    libs.into_iter().filter(|l| l.exists()).collect()
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase().replace('/', "\\") == b.to_string_lossy().to_lowercase().replace('/', "\\")
}

/// appid -> install dir for every installed Steam app.
pub fn steam_installed_apps(steam: &Path) -> HashMap<String, PathBuf> {
    let mut out = HashMap::new();
    for lib in steam_libraries(steam) {
        let Ok(rd) = std::fs::read_dir(&lib) else { continue };
        for e in rd.filter_map(|e| e.ok()) {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                continue;
            }
            let Some(v) = std::fs::read_to_string(e.path()).ok().and_then(|t| parse_vdf(&t)) else { continue };
            let Some(state) = v.get("AppState") else { continue };
            let appid = state.get("appid").and_then(|a| a.as_str()).map(String::from).unwrap_or_else(|| {
                name.trim_start_matches("appmanifest_").trim_end_matches(".acf").to_string()
            });
            if let Some(dir) = state.get("installdir").and_then(|d| d.as_str()) {
                let p = lib.join("common").join(dir);
                if p.exists() {
                    out.insert(appid, p);
                }
            }
        }
    }
    out
}

/// Resolve the game dir for a Steam game (handles nested steamFolderName "A/B").
pub fn steam_game_dir(game: &Game, apps: &HashMap<String, PathBuf>, appid: &str) -> Option<PathBuf> {
    let base = apps.get(appid)?;
    if game.steam_folder_name.contains('/') {
        let parent = base.parent()?;
        let mut p = parent.to_path_buf();
        for part in game.steam_folder_name.split('/') {
            p.push(part);
        }
        return p.exists().then_some(p);
    }
    Some(base.clone())
}

// ---------------------------------------------------------------- Epic

#[derive(Debug, Clone)]
pub struct EgsEntry {
    pub install_location: PathBuf,
    pub namespace_id: String,
    pub item_id: String,
    pub artifact_id: String,
    pub app_name: String,
}

pub fn egs_installed() -> Vec<EgsEntry> {
    egs_installed_from(Path::new(r"C:\ProgramData\Epic\UnrealEngineLauncher\LauncherInstalled.dat"))
}

/// [`egs_installed`] from the launcher's list at `path`.
pub(crate) fn egs_installed_from(path: &Path) -> Vec<EgsEntry> {
    let Ok(text) = std::fs::read_to_string(path) else { return vec![] };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return vec![] };
    let s = |e: &serde_json::Value, k: &str| e.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    v.get("InstallationList")
        .and_then(|l| l.as_array())
        .map(|l| {
            l.iter()
                .map(|e| EgsEntry {
                    install_location: PathBuf::from(s(e, "InstallLocation")),
                    namespace_id: s(e, "NamespaceId"),
                    item_id: s(e, "ItemId"),
                    artifact_id: s(e, "ArtifactId"),
                    app_name: s(e, "AppName"),
                })
                .filter(|e| e.install_location.exists())
                .collect()
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------- Xbox

/// Package name -> install location of all installed Appx packages (slow: spawns PowerShell).
pub fn xbox_installed() -> HashMap<String, PathBuf> {
    #[cfg(windows)]
    {
        let Ok(out) = appx_command().output() else { return HashMap::new() };
        parse_appx(&String::from_utf8_lossy(&out.stdout))
    }
    #[cfg(not(windows))]
    HashMap::new()
}

/// The PowerShell call [`xbox_installed`] runs.
#[cfg(windows)]
pub(crate) fn appx_command() -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut c = std::process::Command::new("powershell.exe");
    c.args([
        "-NoProfile",
        "-Command",
        "Get-AppxPackage | Where-Object { -not $_.IsFramework } | Select-Object Name, InstallLocation | ConvertTo-Json -Compress",
    ])
    .creation_flags(0x08000000);
    c
}

/// What `Get-AppxPackage | ConvertTo-Json` prints (one object or a list): name -> folder.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn parse_appx(text: &str) -> HashMap<String, PathBuf> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return HashMap::new() };
    let arr = match v {
        serde_json::Value::Array(a) => a,
        o => vec![o],
    };
    arr.iter()
        .filter_map(|e| Some((e.get("Name")?.as_str()?.to_lowercase(), PathBuf::from(e.get("InstallLocation")?.as_str()?))))
        .collect()
}

// ---------------------------------------------------------------- Combined

#[derive(Debug, Clone)]
pub struct DetectedGame {
    pub game: Arc<Game>,
    pub platform: String,
    pub dir: PathBuf,
}

#[derive(Debug, Clone, Default)]
pub struct Installed {
    pub steam_dir: Option<PathBuf>,
    pub steam_apps: HashMap<String, PathBuf>,
    pub egs: Vec<EgsEntry>,
    pub xbox: HashMap<String, PathBuf>,
}

impl Installed {
    pub fn scan(steam_setting: Option<&str>, with_xbox: bool) -> Self {
        // the sandbox finds no games on the machine, so no real game folder is ever touched
        if crate::sandbox::active() {
            return Self::default();
        }
        let steam_dir = steam_dir(steam_setting);
        let steam_apps = steam_dir.as_deref().map(steam_installed_apps).unwrap_or_default();
        Self { steam_dir, steam_apps, egs: egs_installed(), xbox: if with_xbox { xbox_installed() } else { HashMap::new() } }
    }

    /// Where `game` is installed for `platform` (if detectable).
    pub fn locate(&self, game: &Game, platform: &str) -> Option<PathBuf> {
        for d in game.distributions.iter().filter(|d| d.platform == platform) {
            let id = d.id();
            let found = match platform {
                "steam" | "steam-direct" => steam_game_dir(game, &self.steam_apps, &id),
                "epic-games-store" => self
                    .egs
                    .iter()
                    .find(|e| e.app_name.eq_ignore_ascii_case(&id))
                    .map(|e| e.install_location.clone()),
                "xbox-game-pass" => self.xbox.get(&id.to_lowercase()).cloned(),
                _ => None,
            };
            if found.is_some() {
                return found;
            }
        }
        None
    }

    /// Every ecosystem game that is installed on this machine (first matching platform wins).
    pub fn detect_all(&self, eco: &Ecosystem) -> Vec<DetectedGame> {
        let mut out = vec![];
        for g in &eco.games {
            for p in g.platforms() {
                if let Some(dir) = self.locate(g, &p) {
                    out.push(DetectedGame { game: g.clone(), platform: p, dir });
                    break;
                }
            }
        }
        out
    }
}

/// Check that a chosen executable is one of the game's exe names.
pub fn validate_exe(game: &Game, exe: &Path) -> bool {
    let name = crate::fsutil::file_name(exe).to_lowercase();
    game.exe_names.iter().any(|e| e.to_lowercase() == name)
}

#[cfg(test)]
#[path = "tests/detect.rs"]
mod tests;
