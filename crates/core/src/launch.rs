//! Launch arguments per loader, game runners and the ModLinker (§5).
use crate::detect::{self, Installed};
use crate::ecosystem::Game;
use crate::{cfg, fsutil, Error, Result};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Modded,
    Vanilla,
}

pub fn doorstop_version(profile: &Path) -> u32 {
    std::fs::read_to_string(profile.join(".doorstop_version"))
        .ok()
        .and_then(|s| s.trim().split('.').next().and_then(|m| m.parse::<u32>().ok()))
        .filter(|m| *m > 3)
        .unwrap_or(3)
}

const PRELOADERS: &[&str] = &[
    "BepInEx.Unity.Mono.Preloader.dll",
    "BepInEx.Unity.IL2CPP.dll",
    "BepInEx.Preloader.dll",
    "BepInEx.IL2CPP.dll",
    "BepInEx.NET.CoreCLR.dll",
];

fn find_preloader(core: &Path, include_coreclr: bool) -> Option<PathBuf> {
    fsutil::children(core).into_iter().find(|p| {
        let n = fsutil::file_name(p);
        PRELOADERS.iter().any(|x| *x == n && (include_coreclr || *x != "BepInEx.NET.CoreCLR.dll"))
    })
}

fn s(x: impl AsRef<Path>) -> String {
    x.as_ref().to_string_lossy().into_owned()
}

/// Generated launch arguments (unquoted).
pub fn launch_args(game: &Game, profile: &Path, profile_name: &str, mode: Mode) -> Result<Vec<String>> {
    // like r2modman: hand the game the real on-disk location, not a redirected or linked name
    let real = fsutil::real_path(profile);
    let p = real.as_path();
    let modded = mode == Mode::Modded;
    let v = |a: &[&str]| a.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    if game.internal_folder_name == "AncientDungeonVR" {
        return Ok(if modded { vec!["--mods-path".into(), s(p.join("mods"))] } else { vec![] });
    }
    let preloader = || -> Result<String> {
        find_preloader(&p.join("BepInEx").join("core"), true)
            .map(s)
            .ok_or_else(|| Error::new("Failed to find preloader dll", "BepInEx preloader could not be found. Is BepInEx installed in this profile?")
                .with_solution("Install the BepInEx pack (mod loader) for this game."))
    };
    let mut args = match game.package_loader.as_str() {
        "bepinex" => {
            let dv = doorstop_version(p);
            match (dv, modded) {
                (4, true) => vec!["--doorstop-enabled".into(), "true".into(), "--doorstop-target-assembly".into(), preloader()?],
                (4, false) => v(&["--doorstop-enabled", "false"]), // r2modman passes "--doorstop-enable" (ignored by doorstop 4)
                (_, true) => vec!["--doorstop-enable".into(), "true".into(), "--doorstop-target".into(), preloader()?],
                (_, false) => v(&["--doorstop-enable", "false"]),
            }
        }
        "bepisloader" => {
            if modded {
                let r = find_preloader(&p.join("Renderer").join("BepInEx").join("core"), false).map(s).unwrap_or_default();
                vec![
                    "--hookfxr-enable".into(), "--bepinex-target".into(), s(p.join("BepInEx")),
                    "--doorstop-enabled".into(), "true".into(), "--doorstop-target-assembly".into(), r,
                ]
            } else {
                v(&["--hookfxr-disable", "--doorstop-enabled", "false"])
            }
        }
        "melonloader" | "recursive-melonloader" => {
            if modded {
                let mut a = vec!["--melonloader.basedir".to_string(), s(p)];
                let ml = p.join("MelonLoader");
                if !ml.join("Managed").join("Assembly-CSharp.dll").exists()
                    && !ml.join("Il2CppAssemblies").join("Assembly-CSharp.dll").exists()
                {
                    a.push("--melonloader.agfregenerate".into());
                }
                a
            } else {
                v(&["--no-mods"])
            }
        }
        "northstar" => {
            if modded { vec!["-northstar".into(), format!("-profile={}", s(p.join("R2Northstar")))] } else { v(&["-vanilla"]) }
        }
        "godotml" => {
            if modded {
                vec!["--script".into(), "res://addons/mod_loader/mod_loader_setup.gd".into(), "--enable-mods".into(), "--mods-path".into(), s(p.join("mods"))]
            } else {
                vec![]
            }
        }
        "shimloader" => {
            if modded {
                let sl = p.join("shimloader");
                vec![
                    "--mod-dir".into(), s(sl.join("mod")), "--pak-dir".into(), s(sl.join("pak")),
                    "--cfg-dir".into(), s(sl.join("cfg")), "--overlay-dir".into(), s(sl.join("overlay")),
                ]
            } else {
                vec![]
            }
        }
        "lovely" => if modded { vec!["--mod-dir".into(), s(p.join("mods"))] } else { v(&["--vanilla"]) },
        "return-of-modding" => if modded { vec!["--rom_modding_root_folder".into(), s(p)] } else { v(&["--rom_enabled", "false"]) },
        "gdweave" => if modded { vec![format!("--gdweave-folder-override={}", s(p.join("GDWeave")))] } else { v(&["--gdweave-disable"]) },
        "gdpatch" => if modded { vec![format!("--gdpatch-root-directory={}", s(p.join("GDPatch")))] } else { v(&["--gdpatch-disable"]) },
        "umm" => {
            let pre = s(p.join("UMM").join("Core").join("UnityModManager.dll"));
            match (doorstop_version(p), modded) {
                (4, true) => vec!["--doorstop-enabled".into(), "true".into(), "--doorstop-target-assembly".into(), pre],
                (4, false) => v(&["--doorstop-enabled", "false"]),
                (_, true) => vec!["--doorstop-enable".into(), "true".into(), "--doorstop-target".into(), pre],
                (_, false) => v(&["--doorstop-enable", "false"]),
            }
        }
        "rivet" => {
            if modded {
                vec!["-rivetEnable".into(), "true".into(), "-rivetTarget".into(), s(p.join("Rivet").join("Loader.dll")), "-rivetDirectory".into(), s(p.join("Rivet").join("Mods"))]
            } else {
                v(&["-rivetEnable", "false"])
            }
        }
        "mio" => if modded { vec!["--mods-path".into(), s(p.join("mods")), "--mods-config-path".into(), s(p.join("modconfig"))] } else { v(&["--vanilla"]) },
        _ => vec![],
    };
    let _ = profile_name;
    #[cfg(not(windows))]
    {
        if matches!(game.package_loader.as_str(), "bepinex" | "bepisloader" | "umm") {
            args.push("--r2profile".into());
            args.push(profile_name.into());
        }
        if matches!(game.package_loader.as_str(), "bepinex" | "bepisloader") && game.is_server {
            args.push("--server".into());
        }
    }
    args.retain(|_| true);
    Ok(args)
}

pub fn quote_args(args: &[String]) -> String {
    args.iter().map(|a| format!("\"{a}\"")).collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------- ModLinker

const EXCLUDED_DIRS: &[&str] = &[
    "bepinex", "bepinex_server", "mods", "melonloader", "plugins", "userdata", "_state", "userlibs", "qmods",
    "shimloader", "returnofmodding", "gdweave", "renderer", "umm", "rivet", "modconfig", "gdpatch",
];

fn identical(a: &Path, b: &Path) -> bool {
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(x), Ok(y)) => x.len() == y.len() && x.modified().ok() == y.modified().ok(),
        _ => false,
    }
}

fn copy_with_mtime(src: &Path, dst: &Path) -> Result<()> {
    if identical(src, dst) {
        return Ok(());
    }
    fsutil::copy_file(src, dst)?;
    if let Ok(m) = std::fs::metadata(src).and_then(|m| m.modified()) {
        if let Ok(f) = std::fs::OpenOptions::new().write(true).open(dst) {
            let _ = f.set_modified(m);
        }
    }
    Ok(())
}

/// Copy profile root files (+ non-mod dirs) into the game directory. Returns linked paths.
pub fn link_profile(game: &Game, profile: &Path, game_dir: &Path) -> Result<Vec<String>> {
    let mut linked = vec![];
    for entry in fsutil::children(profile) {
        let name = fsutil::file_name(&entry);
        let lname = name.to_lowercase();
        if entry.is_file() {
            if lname == "mods.yml" {
                continue;
            }
            let target_dir = match game.package_loader.as_str() {
                "shimloader" => {
                    if ["ue4ss.dll", "dwmapi.dll", "ue4ss-settings.ini"].contains(&lname.as_str()) {
                        game_dir.join(&game.data_folder_name).join("Binaries").join("Win64")
                    } else {
                        continue;
                    }
                }
                "rivet" => {
                    if lname == "version.dll" { game_dir.join("Release") } else { continue }
                }
                _ => game_dir.to_path_buf(),
            };
            let dst = target_dir.join(&name);
            copy_with_mtime(&entry, &dst)
                .map_err(|e| Error::new("Failed to copy mod loader files into the game folder", e.message)
                    .with_solution("Is the game still running? If so, close it and try again."))?;
            linked.push(s(dst));
        } else if entry.is_dir() && !EXCLUDED_DIRS.contains(&lname.as_str()) {
            for f in fsutil::recursive_files(&entry) {
                let dst = game_dir.join(fsutil::relative(profile, &f));
                copy_with_mtime(&f, &dst)?;
                linked.push(s(dst));
            }
        }
    }
    Ok(linked)
}

/// Remove previously linked files from the game dir (Kastrel extra, used by "clean game folder").
pub fn unlink(files: &[String]) -> usize {
    let mut n = 0;
    for f in files {
        if std::fs::remove_file(f).is_ok() {
            n += 1;
        }
    }
    n
}

// ---------------------------------------------------------------- Doorstop (EGS)

pub fn set_doorstop_enabled(profile: &Path, enabled: bool) -> Result<()> {
    let ini = profile.join("doorstop_config.ini");
    if !ini.exists() {
        return Ok(());
    }
    let text = std::fs::read_to_string(&ini)?;
    let pre = find_preloader(&profile.join("BepInEx").join("core"), true).map(s).unwrap_or_default();
    let out = match doorstop_version(profile) {
        3 => {
            let t = cfg::set_value(&text, "UnityDoorstop", "targetAssembly", &pre);
            cfg::set_value(&t, "UnityDoorstop", "enabled", if enabled { "true" } else { "false" })
        }
        4 => {
            let t = cfg::set_value(&text, "General", "target_assembly", &pre);
            cfg::set_value(&t, "General", "enabled", if enabled { "true" } else { "false" })
        }
        _ => return Err(Error::msg("Unsupported Doorstop version")),
    };
    std::fs::write(ini, out)?;
    Ok(())
}

// ---------------------------------------------------------------- Runners

#[derive(Debug, Clone)]
pub struct LaunchRequest<'a> {
    pub game: &'a Game,
    pub platform: &'a str,
    pub profile: &'a Path,
    pub profile_name: &'a str,
    pub game_dir: &'a Path,
    pub steam_dir: Option<&'a Path>,
    pub extra_args: &'a str,
    pub mode: Mode,
}

#[cfg(windows)]
fn spawn_detached(mut cmd: Command) -> Result<std::process::Child> {
    use std::os::windows::process::CommandExt;
    if crate::sandbox::active() {
        // a process that ends at once, in place of the game
        cmd = Command::new("cmd");
        cmd.args(["/C", "exit", "0"]).creation_flags(0x08000000);
        return cmd.spawn().map_err(|e| Error::new("Failed to start the game", e.to_string()));
    }
    cmd.creation_flags(0x00000008 | 0x00000200); // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
    cmd.spawn().map_err(|e| Error::new("Failed to start the game", e.to_string()))
}
#[cfg(not(windows))]
fn spawn_detached(mut cmd: Command) -> Result<std::process::Child> {
    if crate::sandbox::active() {
        // a process that ends at once, in place of the game
        cmd = Command::new("true");
    }
    cmd.spawn().map_err(|e| Error::new("Failed to start the game", e.to_string()))
}

fn split_extra(extra: &str) -> Vec<String> {
    // simple shell-like split honoring double quotes
    let mut out = vec![];
    let mut cur = String::new();
    let mut q = false;
    for c in extra.chars() {
        match c {
            '"' => q = !q,
            c if c.is_whitespace() && !q => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Start the game. Returns the spawned child for direct launches (None for Steam/EGS URL launches).
pub fn launch(req: &LaunchRequest) -> Result<Option<std::process::Child>> {
    match plan(req, &detect::egs_installed)? {
        Plan::Steam(cmd) => {
            spawn_detached(cmd).map_err(|e| Error::new("Error starting Steam", e.message))?;
            Ok(None)
        }
        Plan::Url(url) => {
            fsutil::open_url(&url);
            Ok(None)
        }
        Plan::Direct(cmd) => spawn_detached(cmd).map(Some),
    }
}

/// How a game gets started.
#[derive(Debug)]
pub(crate) enum Plan {
    /// Steam starts it (`steam -applaunch`); the process is Steam's.
    Steam(Command),
    /// A launcher URL (Epic Games Launcher).
    Url(String),
    /// The game's own executable, watched as a child.
    Direct(Command),
}

/// Everything [`launch`] does except starting a process: links the profile into the game
/// folder, writes the doorstop config and builds the command. `egs` lists the Epic installs.
pub(crate) fn plan(req: &LaunchRequest, egs: &dyn Fn() -> Vec<detect::EgsEntry>) -> Result<Plan> {
    let game = req.game;
    if !req.game_dir.exists() {
        return Err(Error::new(
            format!("Failed to start {}", game.display_name),
            format!("The {} folder does not exist", game.display_name),
        )
        .with_solution(format!("Set the {} folder in the game settings.", game.display_name)));
    }
    if req.mode == Mode::Modded {
        link_profile(game, req.profile, req.game_dir)?;
    }
    let args = launch_args(game, req.profile, req.profile_name, req.mode)?;
    let extra = split_extra(req.extra_args);
    let dist_id = game.distribution(req.platform).map(|d| d.id()).unwrap_or_default();
    match req.platform {
        "steam" => {
            let steam = req.steam_dir.ok_or_else(|| {
                Error::new("Error starting Steam", "The Steam folder could not be found.").with_solution("Set the Steam folder in the settings.")
            })?;
            let exe = if cfg!(windows) { steam.join("steam.exe") } else { steam.join("steam.sh") };
            let mut cmd = Command::new(exe);
            cmd.arg("-applaunch").arg(&dist_id).args(&args).args(&extra);
            Ok(Plan::Steam(cmd))
        }
        "epic-games-store" => {
            if game.package_loader == "bepinex" {
                set_doorstop_enabled(req.profile, req.mode == Mode::Modded)?;
                link_profile(game, req.profile, req.game_dir)?;
            }
            let entry = egs()
                .into_iter()
                .find(|e| e.app_name.eq_ignore_ascii_case(&dist_id))
                .ok_or_else(|| Error::new("Failed to start the game", "The game was not found in the Epic Games Launcher."))?;
            Ok(Plan::Url(format!(
                "com.epicgames.launcher://apps/{}%3A{}%3A{}?action=launch&silent=true",
                entry.namespace_id, entry.item_id, entry.artifact_id
            )))
        }
        "xbox-game-pass" => {
            let exe = req.game_dir.join("gamelaunchhelper.exe");
            let mut cmd = Command::new(exe);
            cmd.current_dir(req.game_dir).args(&args).args(&extra);
            Ok(Plan::Direct(cmd))
        }
        _ => {
            let mut cmd = Command::new(find_exe(game, req.game_dir)?);
            cmd.current_dir(req.game_dir).args(&args).args(&extra);
            Ok(Plan::Direct(cmd))
        }
    }
}

/// Resolve the game folder: setting, else autodetect.
pub fn resolve_game_dir(game: &Game, platform: &str, setting: Option<&str>, installed: &Installed) -> Option<PathBuf> {
    if let Some(s) = setting.filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(s));
    }
    installed.locate(game, platform)
}

// ---------------------------------------------------------------- Process watch

/// PIDs of running processes whose exe matches the game's exe names (case-insensitive).
pub fn running_game_pids(game: &Game, sys: &mut sysinfo::System) -> Vec<u32> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, UpdateKind};
    sys.refresh_processes_specifics(ProcessesToUpdate::All, ProcessRefreshKind::new().with_exe(UpdateKind::OnlyIfNotSet).with_cmd(UpdateKind::OnlyIfNotSet));
    let names: Vec<String> = game.exe_names.iter().map(|e| e.to_lowercase()).collect();
    sys.processes()
        .iter()
        .filter(|(_, p)| is_game_process(&names, p.name(), p.exe(), p.cmd()))
        .map(|(pid, _)| pid.as_u32())
        .collect()
}

/// Whether a process is one of `names` (lowercase). The process name alone is not enough
/// elsewhere than on Windows: Linux keeps only its first 15 characters, and a game under
/// Proton or Wine runs as the Windows program named first on its command line.
fn is_game_process(names: &[String], name: &OsStr, exe: Option<&Path>, cmd: &[std::ffi::OsString]) -> bool {
    let file_name = |s: &str| s.rsplit(['/', '\\']).next().unwrap_or(s).to_lowercase();
    names.contains(&name.to_string_lossy().to_lowercase())
        || exe.is_some_and(|e| names.contains(&file_name(&e.to_string_lossy())))
        || cmd.first().is_some_and(|c| names.contains(&file_name(&c.to_string_lossy())))
}

#[cfg(test)]
#[path = "tests/launch.rs"]
mod tests;

/// The game's executable in its folder (first match of the ecosystem's exe names).
fn find_exe(game: &Game, game_dir: &Path) -> Result<PathBuf> {
    fsutil::children(game_dir)
        .into_iter()
        .find(|p| game.exe_names.iter().any(|e| *e == fsutil::file_name(p)))
        .ok_or_else(|| Error::new("Failed to start the game", format!("None of {} was found in the game folder.", game.exe_names.join(", "))))
}
