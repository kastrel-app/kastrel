use super::*;
use crate::tests::game;
use std::ffi::OsStr;

#[test]
fn split() {
    assert_eq!(split_extra(r#"-a "b c" d"#), vec!["-a", "b c", "d"]);
    assert_eq!(split_extra("  x   y  "), vec!["x", "y"]);
    assert!(split_extra("").is_empty());
}

fn touch(p: &Path) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, "x").unwrap();
}

fn args(loader: &str, profile: &Path, mode: Mode) -> Result<Vec<String>> {
    launch_args(&game(loader), profile, "P", mode)
}

#[test]
fn doorstop_versions() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(doorstop_version(tmp.path()), 3);
    std::fs::write(tmp.path().join(".doorstop_version"), "4.0.1\n").unwrap();
    assert_eq!(doorstop_version(tmp.path()), 4);
    std::fs::write(tmp.path().join(".doorstop_version"), "2.0").unwrap();
    assert_eq!(doorstop_version(tmp.path()), 3);
    std::fs::write(tmp.path().join(".doorstop_version"), "x").unwrap();
    assert_eq!(doorstop_version(tmp.path()), 3);
}

/// Elsewhere than on Windows, BepInEx, BepisLoader and UMM games also get the profile's name
/// (their start script reads it): checked here and taken off, the rest is the same everywhere.
fn same_everywhere(loader: &str, mut a: Vec<String>) -> Vec<String> {
    if !cfg!(windows) && matches!(loader, "bepinex" | "bepisloader" | "umm") {
        assert_eq!(a.split_off(a.len() - 2), vec!["--r2profile", "P"], "{loader}");
    }
    a
}

#[test]
fn arguments_per_loader() {
    let tmp = tempfile::tempdir().unwrap();
    let p = fsutil::real_path(tmp.path());
    let args = |loader: &str, p: &Path, mode: Mode| args(loader, p, mode).map(|a| same_everywhere(loader, a));
    let ps = |x: &Path| x.to_string_lossy().into_owned();
    let m = Mode::Modded;
    let v = Mode::Vanilla;

    // BepInEx: doorstop 3 and 4, with and without the preloader
    assert_eq!(args("bepinex", &p, m).unwrap_err().title, "Failed to find preloader dll");
    assert_eq!(args("bepinex", &p, v).unwrap(), vec!["--doorstop-enable", "false"]);
    touch(&p.join("BepInEx/core/BepInEx.Preloader.dll"));
    touch(&p.join("BepInEx/core/Other.dll"));
    let pre = ps(&p.join("BepInEx").join("core").join("BepInEx.Preloader.dll"));
    assert_eq!(args("bepinex", &p, m).unwrap(), vec!["--doorstop-enable".to_string(), "true".into(), "--doorstop-target".into(), pre.clone()]);
    std::fs::write(p.join(".doorstop_version"), "4").unwrap();
    assert_eq!(args("bepinex", &p, m).unwrap(), vec!["--doorstop-enabled".to_string(), "true".into(), "--doorstop-target-assembly".into(), pre.clone()]);
    assert_eq!(args("bepinex", &p, v).unwrap(), vec!["--doorstop-enabled", "false"]);
    // UMM follows the same doorstop rules
    let umm = ps(&p.join("UMM").join("Core").join("UnityModManager.dll"));
    assert_eq!(args("umm", &p, m).unwrap(), vec!["--doorstop-enabled".to_string(), "true".into(), "--doorstop-target-assembly".into(), umm.clone()]);
    assert_eq!(args("umm", &p, v).unwrap(), vec!["--doorstop-enabled", "false"]);
    std::fs::remove_file(p.join(".doorstop_version")).unwrap();
    assert_eq!(args("umm", &p, m).unwrap(), vec!["--doorstop-enable".to_string(), "true".into(), "--doorstop-target".into(), umm]);
    assert_eq!(args("umm", &p, v).unwrap(), vec!["--doorstop-enable", "false"]);

    // BepisLoader: the renderer's preloader, CoreCLR excluded
    let a = args("bepisloader", &p, m).unwrap();
    assert_eq!(a[0], "--hookfxr-enable");
    assert_eq!(a.last().unwrap(), "");
    touch(&p.join("Renderer/BepInEx/core/BepInEx.NET.CoreCLR.dll"));
    touch(&p.join("Renderer/BepInEx/core/BepInEx.Unity.IL2CPP.dll"));
    assert!(args("bepisloader", &p, m).unwrap().last().unwrap().ends_with("BepInEx.Unity.IL2CPP.dll"));
    assert_eq!(args("bepisloader", &p, v).unwrap(), vec!["--hookfxr-disable", "--doorstop-enabled", "false"]);

    // MelonLoader regenerates assemblies until they exist
    assert_eq!(args("melonloader", &p, m).unwrap(), vec!["--melonloader.basedir".to_string(), ps(&p), "--melonloader.agfregenerate".into()]);
    touch(&p.join("MelonLoader/Il2CppAssemblies/Assembly-CSharp.dll"));
    assert_eq!(args("recursive-melonloader", &p, m).unwrap(), vec!["--melonloader.basedir".to_string(), ps(&p)]);
    assert_eq!(args("melonloader", &p, v).unwrap(), vec!["--no-mods"]);

    let modded = |l: &str| args(l, &p, m).unwrap();
    let vanilla = |l: &str| args(l, &p, v).unwrap();
    assert_eq!(modded("northstar"), vec!["-northstar".to_string(), format!("-profile={}", ps(&p.join("R2Northstar")))]);
    assert_eq!(vanilla("northstar"), vec!["-vanilla"]);
    assert_eq!(modded("godotml").len(), 5);
    assert!(vanilla("godotml").is_empty());
    assert_eq!(modded("shimloader").len(), 8);
    assert!(vanilla("shimloader").is_empty());
    assert_eq!(modded("lovely"), vec!["--mod-dir".to_string(), ps(&p.join("mods"))]);
    assert_eq!(vanilla("lovely"), vec!["--vanilla"]);
    assert_eq!(modded("return-of-modding"), vec!["--rom_modding_root_folder".to_string(), ps(&p)]);
    assert_eq!(vanilla("return-of-modding"), vec!["--rom_enabled", "false"]);
    assert_eq!(modded("gdweave"), vec![format!("--gdweave-folder-override={}", ps(&p.join("GDWeave")))]);
    assert_eq!(vanilla("gdweave"), vec!["--gdweave-disable"]);
    assert_eq!(modded("gdpatch"), vec![format!("--gdpatch-root-directory={}", ps(&p.join("GDPatch")))]);
    assert_eq!(vanilla("gdpatch"), vec!["--gdpatch-disable"]);
    assert_eq!(modded("rivet").len(), 6);
    assert_eq!(vanilla("rivet"), vec!["-rivetEnable", "false"]);
    assert_eq!(modded("mio").len(), 4);
    assert_eq!(vanilla("mio"), vec!["--vanilla"]);
    assert!(modded("none").is_empty());

    let mut adv = game("bepinex");
    adv.internal_folder_name = "AncientDungeonVR".into();
    // (its own arguments only, on every system)
    assert_eq!(launch_args(&adv, &p, "P", m).unwrap(), vec!["--mods-path".to_string(), ps(&p.join("mods"))]);
    assert!(launch_args(&adv, &p, "P", v).unwrap().is_empty());
    // a dedicated server is told so elsewhere than on Windows
    let mut server = game("bepinex");
    server.is_server = true;
    let a = launch_args(&server, &p, "P", v).unwrap();
    assert_eq!(a.last().map(String::as_str) == Some("--server"), !cfg!(windows), "{a:?}");
    assert_eq!(quote_args(&["a".into(), "b c".into()]), "\"a\" \"b c\"");
}

#[test]
fn links_profile_files_into_the_game_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let profile = tmp.path().join("profile");
    let gd = tmp.path().join("game");
    touch(&profile.join("winhttp.dll"));
    touch(&profile.join("mods.yml"));
    touch(&profile.join("ue4ss.dll"));
    touch(&profile.join("version.dll"));
    touch(&profile.join("BepInEx/plugins/a.dll"));
    touch(&profile.join("dotnet/x/y.dll"));
    let mut linked = link_profile(&game("bepinex"), &profile, &gd).unwrap();
    linked.sort();
    assert_eq!(linked.len(), 4, "{linked:?}");
    assert!(gd.join("winhttp.dll").is_file() && gd.join("dotnet/x/y.dll").is_file());
    assert!(!gd.join("mods.yml").exists() && !gd.join("BepInEx").exists());
    // unchanged files are not copied again
    assert_eq!(link_profile(&game("bepinex"), &profile, &gd).unwrap().len(), 4);
    assert_eq!(unlink(&linked), 4);
    assert_eq!(unlink(&linked), 0);

    let gd2 = tmp.path().join("game2");
    let linked = link_profile(&game("shimloader"), &profile, &gd2).unwrap();
    assert!(gd2.join("Game_Data/Binaries/Win64/ue4ss.dll").is_file());
    assert!(!gd2.join("winhttp.dll").exists());
    assert_eq!(linked.len(), 2, "ue4ss.dll and the dotnet folder");

    let gd3 = tmp.path().join("game3");
    link_profile(&game("rivet"), &profile, &gd3).unwrap();
    assert!(gd3.join("Release/version.dll").is_file());
    assert!(!gd3.join("winhttp.dll").exists());

    // a folder in the way of a file
    let gd4 = tmp.path().join("game4");
    std::fs::create_dir_all(gd4.join("winhttp.dll")).unwrap();
    let e = link_profile(&game("bepinex"), &profile, &gd4).unwrap_err();
    assert_eq!(e.title, "Failed to copy mod loader files into the game folder");
}

#[test]
fn doorstop_config_for_epic() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path();
    set_doorstop_enabled(p, true).unwrap();
    assert!(!p.join("doorstop_config.ini").exists());
    std::fs::write(p.join("doorstop_config.ini"), "[UnityDoorstop]\nenabled=true\n").unwrap();
    touch(&p.join("BepInEx/core/BepInEx.Preloader.dll"));
    set_doorstop_enabled(p, false).unwrap();
    let t = std::fs::read_to_string(p.join("doorstop_config.ini")).unwrap();
    assert!(t.contains("enabled = false") || t.contains("enabled=false"), "{t}");
    assert!(t.contains("BepInEx.Preloader.dll"));
    std::fs::write(p.join(".doorstop_version"), "4").unwrap();
    std::fs::write(p.join("doorstop_config.ini"), "[General]\nenabled = false\n").unwrap();
    set_doorstop_enabled(p, true).unwrap();
    let t = std::fs::read_to_string(p.join("doorstop_config.ini")).unwrap();
    assert!(t.contains("enabled = true") && t.contains("target_assembly"), "{t}");
    std::fs::write(p.join(".doorstop_version"), "5").unwrap();
    assert_eq!(set_doorstop_enabled(p, true).unwrap_err().message, "Unsupported Doorstop version");
}

fn req<'a>(g: &'a Game, platform: &'a str, profile: &'a Path, gd: &'a Path, steam: Option<&'a Path>, mode: Mode) -> LaunchRequest<'a> {
    LaunchRequest { game: g, platform, profile, profile_name: "P", game_dir: gd, steam_dir: steam, extra_args: "-x \"y z\"", mode }
}

fn cmd_parts(c: &Command) -> (String, Vec<String>) {
    (
        c.get_program().to_string_lossy().into_owned(),
        c.get_args().map(|a: &OsStr| a.to_string_lossy().into_owned()).collect(),
    )
}

#[test]
fn plans_per_platform() {
    let tmp = tempfile::tempdir().unwrap();
    let profile = tmp.path().join("profile");
    let gd = tmp.path().join("game");
    let steam = tmp.path().join("steam");
    touch(&profile.join("winhttp.dll"));
    touch(&profile.join("BepInEx/core/BepInEx.Preloader.dll"));
    let none = || vec![];
    let g = game("bepinex");

    let e = plan(&req(&g, "steam", &profile, &gd, None, Mode::Vanilla), &none).unwrap_err();
    assert_eq!(e.title, "Failed to start Test Game");
    std::fs::create_dir_all(&gd).unwrap();
    let e = plan(&req(&g, "steam", &profile, &gd, None, Mode::Vanilla), &none).unwrap_err();
    assert_eq!(e.title, "Error starting Steam");
    match plan(&req(&g, "steam", &profile, &gd, Some(&steam), Mode::Modded), &none).unwrap() {
        Plan::Steam(c) => {
            let (prog, a) = cmd_parts(&c);
            assert!(prog.ends_with("steam.exe") || prog.ends_with("steam.sh"));
            assert_eq!(&a[..3], &["-applaunch", "4242", "--doorstop-enable"]);
            assert_eq!(&a[a.len() - 2..], &["-x", "y z"]);
        }
        p => panic!("{p:?}"),
    }
    assert!(gd.join("winhttp.dll").is_file(), "modded start links the profile");

    // Epic: doorstop config and a launcher link
    let mut eg = game("bepinex");
    eg.distributions.push(crate::ecosystem::Distribution { platform: "epic-games-store".into(), identifier: Some(serde_json::json!("AppX")) });
    std::fs::write(profile.join("doorstop_config.ini"), "[UnityDoorstop]\nenabled=true\n").unwrap();
    let e = plan(&req(&eg, "epic-games-store", &profile, &gd, None, Mode::Vanilla), &none).unwrap_err();
    assert_eq!(e.message, "The game was not found in the Epic Games Launcher.");
    let entries = || {
        vec![crate::detect::EgsEntry { install_location: PathBuf::new(), namespace_id: "ns".into(), item_id: "it".into(), artifact_id: "ar".into(), app_name: "appx".into() }]
    };
    match plan(&req(&eg, "epic-games-store", &profile, &gd, None, Mode::Vanilla), &entries).unwrap() {
        Plan::Url(u) => assert_eq!(u, "com.epicgames.launcher://apps/ns%3Ait%3Aar?action=launch&silent=true"),
        p => panic!("{p:?}"),
    }
    assert!(std::fs::read_to_string(profile.join("doorstop_config.ini")).unwrap().contains("false"));
    let mut eg2 = eg.clone();
    eg2.package_loader = "melonloader".into();
    assert!(matches!(plan(&req(&eg2, "epic-games-store", &profile, &gd, None, Mode::Vanilla), &entries).unwrap(), Plan::Url(_)));

    // Xbox: the launch helper in the game folder
    match plan(&req(&g, "xbox-game-pass", &profile, &gd, None, Mode::Vanilla), &none).unwrap() {
        Plan::Direct(c) => {
            assert!(cmd_parts(&c).0.ends_with("gamelaunchhelper.exe"));
            assert_eq!(c.get_current_dir(), Some(gd.as_path()));
        }
        p => panic!("{p:?}"),
    }
    // anything else: the game's executable
    let e = plan(&req(&g, "other", &profile, &gd, None, Mode::Vanilla), &none).unwrap_err();
    assert!(e.message.contains("Game.exe"));
    touch(&gd.join("Game.exe"));
    match plan(&req(&g, "other", &profile, &gd, None, Mode::Vanilla), &none).unwrap() {
        Plan::Direct(c) => assert!(cmd_parts(&c).0.ends_with("Game.exe")),
        p => panic!("{p:?}"),
    }
    // a launch argument error stops the start
    let empty = tmp.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    assert!(plan(&req(&g, "other", &empty, &gd, None, Mode::Modded), &none).is_err());
}

#[test]
fn game_processes_on_every_system() {
    let names = vec!["lethal company.exe".to_string()];
    let none: &[std::ffi::OsString] = &[];
    // Windows: the process name is the program's
    assert!(is_game_process(&names, OsStr::new("Lethal Company.exe"), None, none));
    // Linux keeps 15 characters of the name; under Proton the program is the first argument
    let cmd = ["Z:\\home\\me\\Steam\\steamapps\\common\\Lethal Company\\Lethal Company.exe".into()];
    assert!(is_game_process(&names, OsStr::new("Lethal Company."), Some(Path::new("/usr/lib/wine/wine64-preloader")), &cmd));
    // a native program: its file
    assert!(is_game_process(&names, OsStr::new("Lethal Company."), Some(Path::new("/games/LC/Lethal Company.exe")), none));
    // anything else is not the game
    let other = ["/usr/bin/bash".into(), "Lethal Company.exe".into()];
    assert!(!is_game_process(&names, OsStr::new("bash"), Some(Path::new("/usr/bin/bash")), &other));
    assert!(!is_game_process(&names, OsStr::new("Lethal Company."), None, none));
}

#[test]
fn game_dir_and_processes() {
    let g = game("bepinex");
    let inst = crate::detect::Installed::default();
    assert_eq!(resolve_game_dir(&g, "steam", Some("D:/x"), &inst), Some(PathBuf::from("D:/x")));
    assert_eq!(resolve_game_dir(&g, "steam", Some(""), &inst), None);
    assert_eq!(resolve_game_dir(&g, "steam", None, &inst), None);
    let mut nobody = game("bepinex");
    nobody.exe_names = vec!["kastrel-no-such-process-xyz.exe".into()];
    let mut sys = sysinfo::System::new();
    assert!(running_game_pids(&nobody, &mut sys).is_empty());
    // this test process stands in for a running game (its name is longer than Linux keeps)
    let mut me = game("bepinex");
    me.exe_names = vec![std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().to_uppercase()];
    assert!(me.exe_names[0].len() > 15, "{:?}", me.exe_names);
    assert!(running_game_pids(&me, &mut sys).contains(&std::process::id()));
}
