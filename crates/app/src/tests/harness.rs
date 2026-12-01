//! A Kastrel window over a made-up app folder: one game with a few profiles and mods, nothing
//! from the real machine. The sandbox keeps every click from reaching outside.
use crate::workspace::Workspace;
use gpui::{TestAppContext, VisualTestContext};
use gpui_kit::{AppContext as _, Entity, Modifiers, MouseButton, Pixels, Point, WindowOptions};
use kastrel_core::detect::Installed;
use kastrel_core::settings::{GameSettings, GlobalSettings};
use std::path::{Path, PathBuf};

/// The game every fixture has: Lethal Company, set up by hand.
pub const GAME: &str = "LethalCompany";
pub const FOLDER: &str = "LethalCompany";

pub struct Fixture {
    pub dir: tempfile::TempDir,
}

impl Fixture {
    pub fn app_dir(&self) -> PathBuf {
        self.dir.path().join("app")
    }
    pub fn data(&self) -> PathBuf {
        self.app_dir().join("data")
    }
    pub fn game_dir(&self) -> PathBuf {
        self.dir.path().join("games").join("Lethal Company")
    }
    /// r2modman's data folder as this test sees it.
    pub fn r2(&self) -> PathBuf {
        kastrel_core::paths::Paths::r2modman_dir()
    }
    pub fn profile_dir(&self, profile: &str) -> PathBuf {
        self.data().join(FOLDER).join("profiles").join(profile)
    }
}

/// A mod as r2modman writes it into `mods.yml`.
pub fn mod_entry(owner: &str, name: &str, version: (u32, u32, u32), enabled: bool) -> String {
    let (a, b, c) = version;
    format!(
        "- manifestVersion: 1\n  name: {owner}-{name}\n  authorName: {owner}\n  websiteUrl: https://example.com/{name}\n  displayName: {name}\n  description: {name} does things\n  gameVersion: '0'\n  networkMode: both\n  packageType: other\n  installMode: managed\n  installedAtTime: 1700000000000\n  loaders: []\n  dependencies: []\n  incompatibilities: []\n  optionalDependencies: []\n  versionNumber:\n    major: {a}\n    minor: {b}\n    patch: {c}\n  enabled: {enabled}\n  icon: ''\n"
    )
}

/// The app folder with Lethal Company and the profiles `Default` (three mods, one switched off)
/// and `Friends`.
pub fn fixture() -> Fixture {
    kastrel_core::sandbox::enable();
    let f = Fixture { dir: tempfile::tempdir().unwrap() };
    // this test's own %APPDATA% (r2modman's folder lives there)
    kastrel_core::sandbox::set_config_dir(f.dir.path().join("config"));
    std::fs::create_dir_all(f.app_dir()).unwrap();
    std::fs::create_dir_all(f.game_dir()).unwrap();
    std::fs::write(f.game_dir().join("Lethal Company.exe"), b"").unwrap();
    let mut s = GlobalSettings::default();
    s.manual_games = vec![GAME.into()];
    s.last_selected_game = Some(GAME.into());
    s.save(&f.app_dir()).unwrap();
    let paths = kastrel_core::paths::Paths::new(f.data(), f.app_dir());
    let mut gs = GameSettings::default();
    gs.game_directory = Some(f.game_dir().to_string_lossy().into_owned());
    gs.last_selected_platform = Some("steam".into());
    gs.save(&paths, GAME).unwrap();
    for (profile, mods) in [
        ("Default", vec![mod_entry("BepInEx", "BepInExPack", (5, 4, 2100), true), mod_entry("notnotnotswipez", "MoreCompany", (1, 9, 1), true), mod_entry("Owner", "LethalLib", (0, 16, 0), false)]),
        ("Friends", vec![mod_entry("BepInEx", "BepInExPack", (5, 4, 2100), true)]),
    ] {
        let dir = f.profile_dir(profile);
        std::fs::create_dir_all(dir.join("BepInEx").join("config")).unwrap();
        std::fs::write(dir.join("mods.yml"), mods.concat()).unwrap();
        std::fs::write(dir.join("BepInEx").join("config").join("MoreCompany.cfg"), "[General]\n## How many players\n# Setting type: Int32\n# Default value: 32\nPlayerCount = 32\n").unwrap();
        // the files the mods put there, as an install leaves them (LethalLib switched off)
        let plugins = dir.join("BepInEx").join("plugins");
        for (rel, body) in [("BepInEx/core/BepInEx.dll", "dll"), ("BepInEx/core/BepInEx.Preloader.dll", "dll"), ("winhttp.dll", "dll"), ("doorstop_config.ini", "[UnityDoorstop]\nenabled=true\n")] {
            let p = dir.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, body).unwrap();
        }
        if profile == "Default" {
            std::fs::create_dir_all(plugins.join("notnotnotswipez-MoreCompany")).unwrap();
            std::fs::write(plugins.join("notnotnotswipez-MoreCompany").join("MoreCompany.dll"), "dll").unwrap();
            std::fs::create_dir_all(plugins.join("Owner-LethalLib")).unwrap();
            std::fs::write(plugins.join("Owner-LethalLib").join("LethalLib.dll.old"), "dll").unwrap();
        }
    }
    write_packages(&paths.package_db_dir());
    fill_cache(&paths);
    f
}

/// Every version of the package list already downloaded, so installs need no network.
pub fn fill_cache(paths: &kastrel_core::paths::Paths) {
    let put = |full: &str, v: &str, files: &[(&str, &str)]| {
        let dir = paths.package_cache(FOLDER, full, v);
        for (rel, body) in files {
            let p = dir.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, body).unwrap();
        }
        let (owner, name) = full.split_once('-').unwrap();
        let manifest = serde_json::json!({"name": name, "author": owner, "version_number": v, "website_url": "", "description": format!("{name} does things"), "dependencies": []});
        std::fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
    };
    put("BepInEx-BepInExPack", "5.4.2100", &[("BepInExPack/BepInEx/core/BepInEx.dll", "dll"), ("BepInExPack/BepInEx/core/BepInEx.Preloader.dll", "dll"), ("BepInExPack/winhttp.dll", "dll"), ("BepInExPack/doorstop_config.ini", "[UnityDoorstop]\nenabled=true\n")]);
    for v in ["1.10.0", "1.9.1"] {
        put("notnotnotswipez-MoreCompany", v, &[("MoreCompany.dll", "dll"), ("config/MoreCompany.cfg", "[General]\nPlayerCount = 32\n")]);
    }
    put("Owner-LethalLib", "0.16.0", &[("LethalLib.dll", "dll")]);
    put("Friend-FriendsPack", "1.0.0", &[("README.md", "a modpack")]);
    put("Old-Abandoned", "0.1.0", &[("Abandoned.dll", "dll")]);
    put("Spicy-NotSafe", "1.0.0", &[("NotSafe.dll", "dll")]);
}

fn version(name: &str, owner: &str, v: &str, deps: &[&str], downloads: u64) -> serde_json::Value {
    serde_json::json!({
        "name": name, "full_name": format!("{owner}-{name}-{v}"), "description": format!("{name} does things"),
        "icon": format!("https://gcdn.thunderstore.io/live/repository/icons/{owner}-{name}-{v}.png"), "version_number": v,
        "dependencies": deps, "downloads": downloads, "date_created": "2024-05-01T10:00:00Z", "website_url": "https://example.com", "is_active": true, "file_size": 123456
    })
}

fn package(owner: &str, name: &str, versions: Vec<serde_json::Value>, categories: &[&str], extra: serde_json::Value) -> serde_json::Value {
    let mut p = serde_json::json!({
        "name": name, "full_name": format!("{owner}-{name}"), "owner": owner, "package_url": format!("https://thunderstore.io/c/lethal-company/p/{owner}/{name}/"),
        "date_created": "2024-01-01T10:00:00Z", "date_updated": "2024-06-01T10:00:00Z", "rating_score": 42, "categories": categories, "versions": versions
    });
    if let (Some(o), Some(e)) = (p.as_object_mut(), extra.as_object()) {
        o.extend(e.clone());
    }
    p
}

/// The game's Thunderstore list as the last sync left it: the installed mods (MoreCompany with
/// a newer version), a modpack, a deprecated and an NSFW mod.
pub fn write_packages(dir: &Path) {
    let bep = "BepInEx-BepInExPack-5.4.2100";
    let list = serde_json::json!([
        package("BepInEx", "BepInExPack", vec![version("BepInExPack", "BepInEx", "5.4.2100", &[], 9_000_000)], &["Libraries"], serde_json::json!({"is_pinned": true})),
        package(
            "notnotnotswipez",
            "MoreCompany",
            vec![version("MoreCompany", "notnotnotswipez", "1.10.0", &[bep], 5_000_000), version("MoreCompany", "notnotnotswipez", "1.9.1", &[bep], 1_000_000)],
            &["Misc", "Client-side"],
            serde_json::json!({"donation_link": "https://ko-fi.com/example"})
        ),
        package("Owner", "LethalLib", vec![version("LethalLib", "Owner", "0.16.0", &[bep], 3_000_000)], &["Libraries"], serde_json::json!({})),
        package("Friend", "FriendsPack", vec![version("FriendsPack", "Friend", "1.0.0", &[bep, "notnotnotswipez-MoreCompany-1.10.0"], 1_000)], &["Modpacks"], serde_json::json!({})),
        package("Old", "Abandoned", vec![version("Abandoned", "Old", "0.1.0", &[], 10)], &["Misc"], serde_json::json!({"is_deprecated": true})),
        package("Spicy", "NotSafe", vec![version("NotSafe", "Spicy", "1.0.0", &[], 10)], &["Cosmetics"], serde_json::json!({"has_nsfw_content": true})),
    ]);
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join(format!("{GAME}.json")), list.to_string()).unwrap();
    std::fs::write(dir.join(format!("{GAME}.meta.json")), serde_json::json!({"hash": "test", "date_updated": "2024-06-01T10:00:00Z"}).to_string()).unwrap();
}

/// How long [`pump`] waits at most. The whole suite runs many windows side by side, so
/// threads can take a while; a condition that holds ends the wait at once.
const PUMP_SECS: u64 = 90;

/// Lets the app's clock run `ms` and the threads it started finish, until `done` holds (or
/// [`PUMP_SECS`] pass).
pub fn pump(cx: &mut VisualTestContext, ws: &Entity<Workspace>, done: impl Fn(&Workspace) -> bool) -> bool {
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(PUMP_SECS) {
        cx.executor().advance_clock(std::time::Duration::from_millis(60));
        settle(cx);
        if cx.update(|_, cx| done(ws.read(cx))) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    false
}

/// Kastrel's main window over `f`, drawn once.
pub fn open(f: &Fixture, cx: &mut TestAppContext) -> (Entity<Workspace>, VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::workspace::bind_keys(cx);
        crate::pages::configs::bind(cx);
        crate::pages::browse::bind(cx);
    });
    let app_dir = f.app_dir();
    // a Steam folder of its own, so starts through Steam get as far as starting it
    let steam = f.dir.path().join("Steam");
    std::fs::create_dir_all(&steam).unwrap();
    let installed = Installed { steam_dir: Some(steam), ..Default::default() };
    let (handle, ws) = cx
        .update(|cx| gpui_kit::open_window(WindowOptions::default(), cx, move |window, cx| cx.new(|cx| Workspace::boot(app_dir, installed, window, cx, vec![]))))
        .unwrap();
    let mut vcx = VisualTestContext::from_window(handle, cx);
    // as a window the user works in: focus changes are reported only for the active one
    vcx.update(|window, _| window.activate_window());
    vcx.run_until_parked();
    assert!(pump(&mut vcx, &ws, |w| w.packages().is_some() && w.sync.values().all(|s| !s.running)), "the package list did not load");
    (ws, vcx)
}


/// Draws the window again and lets everything waiting run.
pub fn settle(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    draw(cx);
    cx.run_until_parked();
}

/// Lays out and paints the window right now.
pub fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

pub fn click_at(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_click(at, Modifiers::default());
    settle(cx);
}

#[allow(dead_code)]
pub fn exists(p: &Path) -> bool {
    p.exists()
}

#[allow(dead_code)]
pub fn button() -> MouseButton {
    MouseButton::Left
}

/// Like [`pump`], with a condition on the whole window (a dialog that came up, say).
pub fn pump_window(cx: &mut VisualTestContext, done: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) -> bool) -> bool {
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(PUMP_SECS) {
        cx.executor().advance_clock(std::time::Duration::from_millis(60));
        settle(cx);
        if cx.update(|window, cx| done(window, cx)) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    false
}

/// Whether a dialog is open in the window.
pub fn dialog_open(window: &mut gpui_kit::Window, cx: &mut gpui_kit::App) -> bool {
    gpui_kit::component::WindowExt::has_active_dialog(window, cx)
}
