    use super::*;
    use crate::ecosystem::Ecosystem;

    fn fake_pkg(cache: &Path, name: &str, ver: &str, files: &[&str]) {
        let d = cache.join(name).join(ver);
        for f in files {
            let p = rel_to_path(&d, f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, f.as_bytes()).unwrap();
        }
    }

    fn mk(name: &str, ver: &str) -> InstalledMod {
        InstalledMod { name: name.into(), version: Version::parse(ver), display_name: name.into(), ..Default::default() }
    }

    #[test]
    fn bepinex_install_toggle_uninstall() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = Paths::new(tmp.path().join("root"), tmp.path().join("app"));
        let eco = Ecosystem::bundled();
        let game = eco.games.iter().find(|g| g.internal_folder_name == "LethalCompany").unwrap().clone();
        let ctx = Ctx::new(&paths, &eco, &game, "Test");
        let cache = paths.cache_dir("LethalCompany");
        fake_pkg(&cache, "BepInEx-BepInExPack", "5.4.2100", &[
            "manifest.json", "icon.png", "BepInExPack/winhttp.dll", "BepInExPack/doorstop_config.ini",
            "BepInExPack/BepInEx/core/BepInEx.Preloader.dll",
        ]);
        fake_pkg(&cache, "Foo-Bar", "1.0.0", &["manifest.json", "icon.png", "Bar.dll", "Bar.mm.dll", "config/bar.cfg", "plugins/sub/x.dll"]);
        let loader = mk("BepInEx-BepInExPack", "5.4.2100");
        let plugin = mk("Foo-Bar", "1.0.0");
        install_mod(&ctx, &loader).unwrap();
        install_mod(&ctx, &plugin).unwrap();
        let p = &ctx.profile;
        assert!(p.join("winhttp.dll").exists());
        assert!(p.join("BepInEx/core/BepInEx.Preloader.dll").exists());
        assert!(p.join("BepInEx/plugins/Foo-Bar/Bar.dll").exists());
        assert!(p.join("BepInEx/plugins/Foo-Bar/manifest.json").exists());
        assert!(p.join("BepInEx/monomod/Foo-Bar/Bar.mm.dll").exists());
        assert!(p.join("BepInEx/config/bar.cfg").exists());
        assert!(p.join("BepInEx/plugins/Foo-Bar/sub/x.dll").exists());
        set_enabled(&ctx, &plugin, false).unwrap();
        assert!(p.join("BepInEx/plugins/Foo-Bar/Bar.dll.old").exists());
        let mut disabled = plugin.clone();
        disabled.enabled = false;
        set_enabled(&ctx, &disabled, true).unwrap();
        assert!(p.join("BepInEx/plugins/Foo-Bar/Bar.dll").exists());
        uninstall_mod(&ctx, &plugin).unwrap();
        assert!(!p.join("BepInEx/plugins/Foo-Bar").exists());
        assert!(!p.join("BepInEx/monomod/Foo-Bar").exists());
        assert!(p.join("BepInEx/config/bar.cfg").exists());
        uninstall_mod(&ctx, &loader).unwrap();
        assert!(!p.join("winhttp.dll").exists());
    }

    use crate::ecosystem::ModloaderPackage;

    struct Env {
        _tmp: tempfile::TempDir,
        paths: Paths,
        eco: Ecosystem,
        game: Game,
    }

    impl Env {
        fn new(loader: &str, mappings: &[(&str, &str, &str)]) -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let paths = Paths::new(tmp.path().join("root"), tmp.path().join("app"));
            let eco = Ecosystem {
                modloader_packages: mappings
                    .iter()
                    .map(|(id, root, l)| ModloaderPackage { package_id: id.to_string(), root_folder: root.to_string(), loader: l.to_string() })
                    .collect(),
                ..Default::default()
            };
            Self { _tmp: tmp, paths, eco, game: crate::tests::game(loader) }
        }
        fn ctx(&self) -> Ctx<'_> {
            Ctx::new(&self.paths, &self.eco, &self.game, "P")
        }
        fn pkg(&self, name: &str, ver: &str, files: &[&str]) -> InstalledMod {
            fake_pkg(&self.paths.cache_dir("TestGame"), name, ver, files);
            mk(name, ver)
        }
    }

    fn has(p: &Path, rel: &str) -> bool {
        rel_to_path(p, rel).exists()
    }

    fn rule(route: &str, tracking: &str, exts: &[&str], default: bool, sub: Vec<InstallRule>) -> InstallRule {
        InstallRule {
            route: route.into(),
            tracking_method: tracking.into(),
            sub_routes: sub,
            default_file_extensions: exts.iter().map(|e| e.to_string()).collect(),
            is_default_location: default,
        }
    }

    #[test]
    fn routes_and_helpers() {
        let sep = MAIN_SEPARATOR.to_string();
        assert_eq!(os_route("a//b\\c/"), format!("a{sep}b{sep}c"));
        assert_eq!(route_basename("a/b\\c"), "c");
        assert_eq!(route_basename("c"), "c");
        let tmp = tempfile::tempdir().unwrap();
        assert!(read_mod_state(tmp.path(), "x").is_none());
        fs::create_dir_all(tmp.path().join("_state")).unwrap();
        fs::write(state_path(tmp.path(), "x"), "files: [[a, b], [c], 5]\n").unwrap();
        assert_eq!(read_mod_state(tmp.path(), "x").unwrap().files, vec![("a".to_string(), "b".to_string())]);
        fs::write(state_path(tmp.path(), "x"), ": : bad").unwrap();
        assert!(read_mod_state(tmp.path(), "x").is_none());
        fs::write(installation_state_path(tmp.path()), ": : bad").unwrap();
        assert!(read_installation_state(tmp.path()).is_empty());
        fs::write(installation_state_path(tmp.path()), "other: 1\n").unwrap();
        assert!(read_installation_state(tmp.path()).is_empty());
    }

    #[test]
    fn rule_based_install_toggle_uninstall() {
        let mut env = Env::new("bepinex", &[]);
        env.game.install_rules = vec![
            rule("BepInEx/plugins", "subdir", &[".dll"], true, vec![rule("sub", "none", &[], false, vec![])]),
            rule("BepInEx/monomod", "subdir", &[".mm.dll"], false, vec![]),
            rule("BepInEx/config", "none", &[".cfg"], false, vec![]),
            rule("BepInEx/patchers", "subdir-no-flatten", &[".patch"], false, vec![]),
            rule("BepInEx/zips", "package-zip", &[".zipme"], false, vec![]),
            rule("BepInEx/state", "state", &[".state"], false, vec![]),
            rule("BepInEx/weird", "unknown", &[".weird"], false, vec![]),
            rule("shimloader/plugins", "subdir", &[], false, vec![]),
        ];
        env.game.relative_file_exclusions = vec!["excluded.state".into(), "skip.txt".into()];
        let files = [
            "manifest.json", "a.dll", "b.mm.dll", "c.cfg", "d.patch", "nested/e.patch", "nested/deeper/z.dll", "f.zipme", "g.zipme",
            "s.state", "excluded.state", "state/x.txt", "state/skip.txt", "w.weird", "plugins/p.dll", "sub/sub.txt", "patchers/q.txt",
        ];
        let m = env.pkg("Foo-Bar", "1.0.0", &files);
        let ctx = env.ctx();
        let p = ctx.profile.clone();
        install_mod(&ctx, &m).unwrap();
        for f in [
            "BepInEx/plugins/Foo-Bar/manifest.json", "BepInEx/plugins/Foo-Bar/a.dll", "BepInEx/plugins/Foo-Bar/p.dll",
            "BepInEx/plugins/Foo-Bar/z.dll", "BepInEx/monomod/Foo-Bar/b.mm.dll", "BepInEx/config/c.cfg",
            "BepInEx/patchers/Foo-Bar/d.patch", "BepInEx/patchers/Foo-Bar/nested/e.patch", "BepInEx/patchers/Foo-Bar/q.txt",
            "BepInEx/zips/Foo-Bar.ts.zip", "BepInEx/state/s.state", "BepInEx/state/x.txt", "BepInEx/plugins/sub/sub.txt",
        ] {
            assert!(has(&p, f), "{f}");
        }
        assert!(!has(&p, "BepInEx/state/excluded.state") && !has(&p, "BepInEx/state/skip.txt") && !has(&p, "BepInEx/weird"));
        let st = read_mod_state(&p, "Foo-Bar").unwrap();
        assert_eq!(st.files.len(), 2);
        assert!(is_file_active(&p, "Foo-Bar", &os_route("BepInEx/state/s.state")));

        // disable: subdir files renamed, state files taken away; enable brings both back
        set_enabled(&ctx, &m, false).unwrap();
        assert!(has(&p, "BepInEx/plugins/Foo-Bar/a.dll.old") && has(&p, "BepInEx/patchers/Foo-Bar/d.patch.old"));
        assert!(!has(&p, "BepInEx/state/s.state"));
        let mut off = m.clone();
        off.enabled = false;
        set_enabled(&ctx, &off, false).unwrap(); // already off: nothing happens
        set_enabled(&ctx, &off, true).unwrap();
        assert!(has(&p, "BepInEx/plugins/Foo-Bar/a.dll") && has(&p, "BepInEx/state/s.state"));

        // installing again keeps the state entries unique
        install_mod(&ctx, &m).unwrap();
        assert_eq!(read_mod_state(&p, "Foo-Bar").unwrap().files.len(), 2);

        // a legacy folder of the mod elsewhere in BepInEx goes too, config stays
        fs::create_dir_all(p.join("BepInEx/other/Foo-Bar")).unwrap();
        fs::create_dir_all(p.join("BepInEx/config/Foo-Bar")).unwrap();
        uninstall_mod(&ctx, &m).unwrap();
        assert!(!has(&p, "BepInEx/plugins/Foo-Bar") && !has(&p, "BepInEx/monomod/Foo-Bar") && !has(&p, "BepInEx/patchers/Foo-Bar"));
        assert!(!has(&p, "BepInEx/zips/Foo-Bar.ts.zip") && !has(&p, "BepInEx/state") && !has(&p, "BepInEx/other/Foo-Bar"));
        assert!(has(&p, "BepInEx/config/Foo-Bar") && has(&p, "BepInEx/config/c.cfg"));
        assert!(read_mod_state(&p, "Foo-Bar").is_none());
    }

    #[test]
    fn rule_classification_details() {
        let rules = flatten(&[
            rule("A/plugins", "subdir", &[".dll"], false, vec![]),
            rule("B/plugins", "subdir", &[".dll"], false, vec![]),
            rule("C/x", "subdir", &[".x.dll"], false, vec![]),
        ]);
        let tmp = tempfile::tempdir().unwrap();
        let pkg = tmp.path().join("pkg");
        for f in ["B/plugins/one.dll", "two.dll", "three.x.dll", "nothing.txt"] {
            let p = rel_to_path(&pkg, f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, "x").unwrap();
        }
        let mut out = vec![];
        classify(&pkg, &rules, &mut out);
        let by = |name: &str| out.iter().find(|(_, p)| file_name(p) == name).map(|(i, _)| *i);
        assert_eq!(by("plugins"), Some(1), "the route that matches more of the path");
        assert_eq!(by("two.dll"), Some(1), "ties go to the later rule");
        assert_eq!(by("three.x.dll"), Some(2), "the longer extension wins");
        assert_eq!(by("nothing.txt"), None, "no default rule");
    }

    #[test]
    fn conflicts_later_mods_win() {
        let mut env = Env::new("bepinex", &[]);
        env.game.install_rules = vec![rule("BepInEx/state", "state", &[".state"], true, vec![])];
        let a = env.pkg("A-One", "1.0.0", &["shared.state", "a.state"]);
        let b = env.pkg("B-Two", "1.0.0", &["shared.state"]);
        fs::write(env.paths.package_cache("TestGame", "B-Two", "1.0.0").join("shared.state"), "from b").unwrap();
        let ctx = env.ctx();
        let p = ctx.profile.clone();
        install_mod(&ctx, &a).unwrap();
        install_mod(&ctx, &b).unwrap();
        let shared = rel_to_path(&p, "BepInEx/state/shared.state");
        assert_eq!(fs::read_to_string(&shared).unwrap(), "from b");
        // order a, b: b wins; order b, a: a wins and its file is copied back
        resolve_conflicts(&p, &[b.clone(), a.clone()]).unwrap();
        assert_eq!(fs::read_to_string(&shared).unwrap(), "shared.state");
        let mut b_off = b.clone();
        b_off.enabled = false;
        resolve_conflicts(&p, &[a.clone(), b_off]).unwrap();
        assert_eq!(fs::read_to_string(&shared).unwrap(), "shared.state");
        let cur = read_installation_state(&p);
        assert!(cur.iter().any(|(r, o)| r.ends_with(".manager.disabled") && o == "B-Two"));
        // a deleted file is restored
        fs::remove_file(&shared).unwrap();
        resolve_conflicts(&p, &[a.clone(), b.clone()]).unwrap();
        assert_eq!(fs::read_to_string(&shared).unwrap(), "from b");
        // nothing tracked and no state file: nothing written
        let empty = tempfile::tempdir().unwrap();
        resolve_conflicts(empty.path(), &[a]).unwrap();
        assert!(!installation_state_path(empty.path()).exists());
    }

    #[test]
    fn loader_packages_per_loader() {
        // (loader, package files, expected in the profile after install)
        // (loader, package files, expected after install, removed again by uninstall)
        type Case<'a> = (&'a str, &'a [&'a str], &'a [&'a str], &'a [&'a str]);
        let cases: &[Case] = &[
            ("bepisloader", &["manifest.json", "Icon.png", "BepInEx/core/x.dll", "root.dll"], &["BepInEx/core/x.dll", "root.dll"], &[]),
            ("melonloader", &["MelonLoader/x.dll", "version.dll", "README.md"], &["MelonLoader/x.dll", "version.dll"], &["version.dll"]),
            ("godotml", &["addons/mod_loader/a.gd", "addons/JSON_Schema_Validator/b.gd", "addons/other/c.gd"], &["addons/mod_loader/a.gd", "addons/JSON_Schema_Validator/b.gd"], &[]),
            ("shimloader", &["dwmapi.dll", "UE4SS/UE4SS.dll", "UE4SS/ue4ss-settings.ini", "UE4SS/Mods/m/main.lua"], &["dwmapi.dll", "ue4ss.dll", "UE4SS-settings.ini", "shimloader/mod/m/main.lua", "shimloader/cfg"], &["dwmapi.dll", "ue4ss.dll", "UE4SS-settings.ini"]),
            ("lovely", &["version.dll", "lovely/a/b.toml"], &["version.dll", "mods/lovely/a/b.toml"], &["version.dll", "mods/lovely/a/b.toml"]),
            ("gdpatch", &["winmm.dll", "libgdpatch_loader.so"], &["winmm.dll", "libgdpatch_loader.so"], &["winmm.dll", "libgdpatch_loader.so"]),
            ("rivet", &["RivetPack/version.dll", "RivetPack/Rivet.ini", "RivetPack/Rivet/Loader.dll"], &["version.dll", "Rivet.ini", "Rivet/Loader.dll"], &["version.dll", "Rivet.ini", "Rivet/Loader.dll"]),
            ("umm", &["UMM/Core/UnityModManager.dll", "doorstop_config.ini", "winhttp.dll", ".doorstop_version", "doorstop_libs/x.so", "run_umm.sh"], &["UMM/Core/UnityModManager.dll", "doorstop_config.ini", "winhttp.dll", ".doorstop_version", "doorstop_libs/x.so", "run_umm.sh"], &["UMM/Core", "doorstop_config.ini", "winhttp.dll", ".doorstop_version", "doorstop_libs", "run_umm.sh"]),
            ("recursive-melonloader", &["MelonLoader/net6/a.dll", "version.dll"], &["MelonLoader/net6/a.dll", "version.dll"], &["MelonLoader", "version.dll"]),
            ("none", &["x.txt"], &[], &[]),
        ];
        for (loader, files, expect, gone) in cases {
            let env = Env::new(loader, &[("L-Loader", "", loader)]);
            let m = env.pkg("L-Loader", "0.7.0", files);
            let ctx = env.ctx();
            assert!(ctx.is_modloader(&m));
            install_mod(&ctx, &m).unwrap_or_else(|e| panic!("{loader}: {e}"));
            for f in *expect {
                assert!(has(&ctx.profile, f), "{loader}: {f}");
            }
            fs::write(ctx.profile.join("mods.yml"), "[]").unwrap();
            uninstall_mod(&ctx, &m).unwrap();
            for f in *gone {
                assert!(!has(&ctx.profile, f), "{loader} uninstall: {f}");
            }
            assert!(has(&ctx.profile, "mods.yml") || *loader == "none");
            // loaders cannot be toggled
            set_enabled(&ctx, &m, false).unwrap();
        }
    }

    #[test]
    fn loaders_with_root_folders_and_requirements() {
        // northstar and return-of-modding insist on a package of their own loader
        for (loader, files, expect) in [
            ("northstar", vec!["Northstar/R2Northstar/mods/x.txt", "Northstar/NorthstarLauncher.exe"], vec!["R2Northstar/mods/x.txt", "NorthstarLauncher.exe"]),
            ("return-of-modding", vec!["ReturnOfModdingPack/version.dll", "ReturnOfModdingPack/icon.png", "ReturnOfModdingPack/README.md"], vec!["version.dll", "README.md"]),
            ("gdweave", vec!["GDWeave/winmm.dll", "GDWeave/GDWeave/core/a.dll"], vec!["winmm.dll", "GDWeave/core/a.dll"]),
            ("mio", vec!["pack/winhttp.dll", "pack/mio-mod-loader/x.dll"], vec!["winhttp.dll", "mio-mod-loader/x.dll"]),
        ] {
            let root = files[0].split('/').next().unwrap().to_string();
            let env = Env::new(loader, &[("L-Loader", &root, loader)]);
            let m = env.pkg("L-Loader", "1.0.0", &files);
            let ctx = env.ctx();
            install_mod(&ctx, &m).unwrap_or_else(|e| panic!("{loader}: {e}"));
            for f in &expect {
                assert!(has(&ctx.profile, f), "{loader}: {f}");
            }
            if loader == "return-of-modding" {
                assert!(!has(&ctx.profile, "icon.png"), "base files are matched case-sensitively");
            }
            uninstall_mod(&ctx, &m).unwrap();
            if loader == "gdweave" {
                assert!(!has(&ctx.profile, "GDWeave/core") && !has(&ctx.profile, "winmm.dll"));
            }
            if loader == "mio" {
                assert!(!has(&ctx.profile, "mio-mod-loader"));
            }
            // the same package mapped to another loader is refused
            let wrong = Env::new(loader, &[("L-Loader", "", "bepinex")]);
            let m = wrong.pkg("L-Loader", "1.0.0", &files);
            if loader != "mio" {
                let e = install_mod(&wrong.ctx(), &m).unwrap_err();
                assert!(e.message.contains(&format!("is not a {loader} package")), "{loader}: {}", e.message);
            }
        }
        // MelonLoader below 0.7.0 cannot be used recursively
        let env = Env::new("recursive-melonloader", &[("L-Loader", "", "recursive-melonloader")]);
        let m = env.pkg("L-Loader", "0.6.9", &["version.dll"]);
        assert!(install_mod(&env.ctx(), &m).unwrap_err().message.contains("v0.7.0"));
        // rivet keeps the mods folder when the loader goes
        let env = Env::new("rivet", &[("L-Loader", "", "rivet")]);
        let m = env.pkg("L-Loader", "1.0.0", &["RivetPack/Rivet/Loader.dll", "RivetPack/Rivet/sub/x.dll"]);
        let ctx = env.ctx();
        install_mod(&ctx, &m).unwrap();
        fs::create_dir_all(ctx.profile.join("Rivet/Mods/a")).unwrap();
        uninstall_mod(&ctx, &m).unwrap();
        assert!(has(&ctx.profile, "Rivet/Mods/a") && !has(&ctx.profile, "Rivet/Loader.dll") && !has(&ctx.profile, "Rivet/sub"));
        // BONEWORKS only knows MelonLoader
        let mut env = Env::new("melonloader", &[("BepInEx-BepInExPack", "", "bepinex")]);
        env.game.internal_folder_name = "BONEWORKS".into();
        assert!(env.eco.is_modloader(&env.game, "lavagang-melonloader"));
        assert!(!env.eco.is_modloader(&env.game, "BepInEx-BepInExPack"));
        assert_eq!(env.eco.recommended_version(&env.game, "LavaGang-MelonLoader").as_deref(), Some("0.5.4"));
        assert_eq!(env.eco.recommended_version(&env.game, "Other-Pkg"), None);
    }

    #[test]
    fn plugins_of_non_rule_loaders() {
        // (loader, package files, installed files, disabled marker)
        let cases: &[(&str, &[&str], &[&str], &str)] = &[
            ("none", &["a.txt", "d/b.txt"], &["mods/M-Mod/a.txt", "mods/M-Mod/d/b.txt"], "mods/M-Mod/a.txt.old"),
            ("lovely", &["a.lua", "d/b.lua"], &["mods/M-Mod/a.lua", "mods/M-Mod/d/b.lua"], ""),
            ("gdweave", &["manifest.json", "M/manifest.json", "M/m.dll"], &["GDWeave/mods/M-Mod/m.dll"], "GDWeave/mods/M-Mod/m.dll.old"),
            ("gdpatch", &["x/gdpatch_mod.toml", "x/a.gd"], &["GDPatch/mods/M-Mod/a.gd"], "GDPatch/mods/M-Mod/gdpatch_disabled"),
            ("mio", &["mod.json", "a.js"], &["mods/M-Mod/a.js"], "mods/M-Mod/a.js.old"),
            ("recursive-melonloader", &["Mods/a.dll", "UserData/c.cfg"], &["Mods/M-Mod/Mods/a.dll", "UserData/M-Mod/c.cfg"], "Mods/M-Mod/Mods/a.dll.old"),
            ("rivet", &["a.dll"], &["Rivet/Mods/M-Mod/a.dll"], "Rivet/Mods/M-Mod/a.dll.old"),
            ("return-of-modding", &["main.lua", "config/c.cfg", "plugins_data/d.txt"], &["ReturnOfModding/plugins/M-Mod/main.lua", "ReturnOfModding/config/M-Mod/c.cfg", "ReturnOfModding/plugins_data/M-Mod/d.txt"], "ReturnOfModding/plugins/M-Mod/main.lua.old"),
        ];
        for (loader, files, expect, marker) in cases {
            let env = Env::new(loader, &[]);
            let m = env.pkg("M-Mod", "1.0.0", files);
            let ctx = env.ctx();
            install_mod(&ctx, &m).unwrap_or_else(|e| panic!("{loader}: {e}"));
            for f in *expect {
                assert!(has(&ctx.profile, f), "{loader}: {f}");
            }
            set_enabled(&ctx, &m, false).unwrap();
            if !marker.is_empty() {
                assert!(has(&ctx.profile, marker), "{loader}: {marker}");
            } else {
                assert!(!has(&ctx.profile, expect[0]), "{loader}: state files leave");
            }
            let mut off = m.clone();
            off.enabled = false;
            set_enabled(&ctx, &off, true).unwrap();
            for f in *expect {
                assert!(has(&ctx.profile, f), "{loader} re-enabled: {f}");
            }
            uninstall_mod(&ctx, &m).unwrap();
            for f in *expect {
                // Return of Modding keeps a plugin's config (as r2modman does)
                if !f.starts_with("ReturnOfModding/config") {
                    assert!(!has(&ctx.profile, f), "{loader} uninstall: {f}");
                }
            }
        }
        // packages without the marker file install nothing
        for loader in ["gdweave", "gdpatch", "mio"] {
            let env = Env::new(loader, &[]);
            let m = env.pkg("M-Mod", "1.0.0", &["a.txt"]);
            install_mod(&env.ctx(), &m).unwrap();
            assert_eq!(fsutil::recursive_files(&env.ctx().profile).len(), 0, "{loader}");
        }
        // return of modding keeps a plugin's cache folder
        let env = Env::new("return-of-modding", &[]);
        let m = env.pkg("M-Mod", "1.0.0", &["main.lua"]);
        let ctx = env.ctx();
        install_mod(&ctx, &m).unwrap();
        let data = ctx.profile.join("ReturnOfModding/plugins_data/M-Mod");
        fs::create_dir_all(data.join("cache")).unwrap();
        fs::create_dir_all(data.join("tmp")).unwrap();
        fs::write(data.join("f.txt"), "x").unwrap();
        uninstall_mod(&ctx, &m).unwrap();
        assert!(data.join("cache").is_dir() && !data.join("tmp").exists() && !data.join("f.txt").exists());
    }

    fn combo(name: &str, ver: &str, deps: &[&str]) -> Combo {
        let p = std::sync::Arc::new(crate::tests::package(name, &[(ver, deps)], &[]));
        Combo { version: p.versions[0].clone(), package: p }
    }

    #[test]
    fn profile_level_operations() {
        let env = Env::new("none", &[]);
        let ctx = env.ctx();
        let p = ctx.profile.clone();
        for (n, v) in [("A-One", "1.0.0"), ("B-Two", "1.0.0"), ("C-Three", "1.0.0"), ("A-One", "2.0.0")] {
            env.pkg(n, v, &["f.txt"]);
        }
        let marker = env.paths.online_marker("TestGame", "A-One-1.0.0");
        fs::create_dir_all(marker.parent().unwrap()).unwrap();
        fs::write(&marker, "").unwrap();
        let steps = std::sync::Mutex::new(vec![]);
        let mods = install_combos(&ctx, &[combo("A-One", "1.0.0", &[]), combo("B-Two", "1.0.0", &["A-One-1.0.0"])], None, &|i, n, s| steps.lock().unwrap().push((i, n, s.to_string()))).unwrap();
        assert_eq!(mods.len(), 2);
        assert!(mods[0].online_source && !mods[1].online_source);
        assert_eq!(mods[1].description, "Two 1.0.0");
        assert_eq!(steps.lock().unwrap().last().unwrap(), &(2, 2, String::new()));
        assert!(has(&p, "mods/A-One/f.txt"));
        // the same versions again: skipped; a disabled override disables the new one
        let mods = install_combos(&ctx, &[combo("A-One", "1.0.0", &[]), combo("C-Three", "1.0.0", &[])], Some(&["C-Three".to_string()]), &|_, _, _| {}).unwrap();
        assert_eq!(mods.len(), 3);
        assert!(!mods[2].enabled && has(&p, "mods/C-Three/f.txt.old"));
        // an update keeps the position and the disabled state, and clears the trusted flag
        let mods = set_trusted(&ctx, "A-One").unwrap();
        assert!(mods[0].trusted_package);
        set_enabled_names(&ctx, &["A-One".to_string(), "Missing-Mod".to_string()], false).unwrap();
        let mods = install_combos(&ctx, &[combo("A-One", "2.0.0", &[])], None, &|_, _, _| {}).unwrap();
        assert_eq!((mods[0].name.as_str(), mods[0].version.to_string(), mods[0].enabled, mods[0].trusted_package), ("A-One", "2.0.0".to_string(), false, false));
        assert!(has(&p, "mods/A-One/f.txt.old"));
        let mods = set_enabled_names(&ctx, &["A-One".to_string()], true).unwrap();
        assert!(mods[0].enabled && has(&p, "mods/A-One/f.txt"));
        // a package missing from the cache stops the run but the list is saved
        let e = install_combos(&ctx, &[combo("Z-Missing", "1.0.0", &[])], None, &|_, _, _| {}).unwrap_err();
        assert!(e.title.contains("Z-Missing"));
        assert_eq!(read_mod_list(&p).unwrap().len(), 3);
        // order, unknown names ignored, missing names kept at the end
        let mods = reorder(&ctx, &["C-Three".to_string(), "Nope".to_string(), "A-One".to_string()]).unwrap();
        assert_eq!(mods.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), vec!["C-Three", "A-One", "B-Two"]);
        let mods = uninstall_names(&ctx, &["B-Two".to_string(), "Nope".to_string()]).unwrap();
        assert_eq!(mods.len(), 2);
        assert!(!has(&p, "mods/B-Two"));
        // icons: plugin folder first, then the cache
        let a = &mods[1];
        assert_eq!(icon_path(&ctx, a), None);
        fs::write(ctx.cache_of(a).join("icon.png"), "png").unwrap();
        assert_eq!(icon_path(&ctx, a), Some(ctx.cache_of(a).join("icon.png")));
        fs::create_dir_all(p.join("BepInEx/plugins/A-One")).unwrap();
        fs::write(p.join("BepInEx/plugins/A-One/icon.png"), "png").unwrap();
        assert_eq!(icon_path(&ctx, a), Some(p.join("BepInEx/plugins/A-One/icon.png")));
        // a loader in the list is not toggled by name
        let env2 = Env::new("none", &[("L-Loader", "", "none")]);
        let ctx2 = env2.ctx();
        write_mod_list(&ctx2.profile, &[mk("L-Loader", "1.0.0")]).unwrap();
        assert!(set_enabled_names(&ctx2, &["L-Loader".to_string()], false).unwrap()[0].enabled);
    }

    #[test]
    fn failed_steps_stop_and_still_save() {
        // GDPatch disables a mod with a marker file; a folder of that name makes it fail
        let env = Env::new("gdpatch", &[]);
        let ctx = env.ctx();
        env.pkg("A-One", "1.0.0", &["x/gdpatch_mod.toml", "x/gdpatch_disabled/a.txt"]);
        env.pkg("B-Two", "1.0.0", &["x/gdpatch_mod.toml"]);
        let e = install_combos(&ctx, &[combo("A-One", "1.0.0", &[]), combo("B-Two", "1.0.0", &[])], Some(&["A-One".to_string()]), &|_, _, _| {}).unwrap_err();
        assert_eq!(e.title, "File system error");
        let saved = read_mod_list(&ctx.profile).unwrap();
        assert_eq!(saved.len(), 1, "the run stopped after the failing mod");
        assert!(!saved[0].enabled);
        let mut on = saved[0].clone();
        on.enabled = true;
        write_mod_list(&ctx.profile, &[on]).unwrap();
        let e = set_enabled_names(&ctx, &["A-One".to_string()], false).unwrap_err();
        assert_eq!(e.title, "Failed to disable A-One");
        assert!(e.solution.is_some());

        // a file where the mod folder should be cannot be removed as a folder
        let env = Env::new("none", &[]);
        let ctx = env.ctx();
        let m = env.pkg("A-One", "1.0.0", &["f.txt"]);
        write_mod_list(&ctx.profile, &[m.clone(), mk("B-Two", "1.0.0")]).unwrap();
        fs::create_dir_all(ctx.profile.join("mods")).unwrap();
        fs::write(ctx.profile.join("mods/A-One"), "not a folder").unwrap();
        let e = uninstall_names(&ctx, &["A-One".to_string(), "B-Two".to_string()]).unwrap_err();
        assert_eq!(e.title, "Failed to remove files of A-One");
        assert_eq!(read_mod_list(&ctx.profile).unwrap().len(), 2, "nothing was removed from the list");
        let e = install_combos(&ctx, &[combo("A-One", "1.0.0", &[])], None, &|_, _, _| {});
        assert!(e.is_ok(), "the same version is not installed again");
        env.pkg("A-One", "2.0.0", &["f.txt"]);
        assert!(install_combos(&ctx, &[combo("A-One", "2.0.0", &[])], None, &|_, _, _| {}).is_err());
    }

    #[test]
    fn failures_are_reported_per_mod() {
        let env = Env::new("none", &[]);
        let ctx = env.ctx();
        let m = mk("A-Gone", "1.0.0");
        let e = install_mod(&ctx, &m).unwrap_err();
        assert_eq!(e.message, "The mod is not in the download cache.");
        // a file where the mod folder should be makes removing it fail
        let m = env.pkg("A-One", "1.0.0", &["f.txt"]);
        install_mod(&ctx, &m).unwrap();
        write_mod_list(&ctx.profile, &[m.clone()]).unwrap();
        fs::remove_dir_all(ctx.profile.join("mods/A-One")).unwrap();
        fs::create_dir_all(ctx.profile.join("mods/A-One/f.txt")).unwrap();
        fs::create_dir_all(ctx.profile.join("mods/A-One/f.txt/inner")).unwrap();
        let e = set_enabled_names(&ctx, &["A-One".to_string()], false);
        assert!(e.is_ok() || e.unwrap_err().title.starts_with("Failed to disable"));
        // the profile folder blocked by a file
        let blocked = Env::new("none", &[]);
        let ctx = blocked.ctx();
        let m = blocked.pkg("A-One", "1.0.0", &["f.txt"]);
        fs::create_dir_all(ctx.profile.parent().unwrap()).unwrap();
        fs::write(&ctx.profile, "file").unwrap();
        assert!(install_mod(&ctx, &m).is_err());
    }
