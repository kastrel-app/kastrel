    use super::*;
    use crate::tests::{game, installed};

    #[test]
    fn move_root() {
        let tmp = tempfile::tempdir().unwrap();
        let from = tmp.path().join("Kastrel").join("Game");
        std::fs::create_dir_all(from.join("profiles/Default/BepInEx/plugins/x")).unwrap();
        std::fs::write(from.join("profiles/Default/mods.yml"), "[]").unwrap();
        let to = tmp.path().join("other").join("Game");
        move_mod_root(&from, &to, &|_, _| {}).unwrap();
        assert!(to.join("profiles/Default/mods.yml").exists());
        assert!(to.join("profiles/Default/BepInEx/plugins/x").is_dir());
        assert!(!from.exists());
        assert!(!tmp.path().join("Kastrel").exists());
        // target not empty -> error
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(from.join("a"), "1").unwrap();
        assert!(move_mod_root(&from, &to, &|_, _| {}).is_err());
    }

    #[test]
    fn move_root_by_copy_and_from_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let from = tmp.path().join("JustModMan").join("Game");
        std::fs::create_dir_all(from.join("profiles/Default/empty")).unwrap();
        std::fs::write(from.join("profiles/Default/mods.yml"), "[]").unwrap();
        std::fs::write(from.join("cache.bin"), vec![0u8; 100]).unwrap();
        let to = tmp.path().join("D").join("Game");
        std::fs::create_dir_all(&to).unwrap(); // an empty target is fine
        let seen = std::sync::Mutex::new(vec![]);
        // a rename that fails as it does across drives
        move_mod_root_with(&from, &to, &|d, t| seen.lock().unwrap().push((d, t)), &|_, _| Err(std::io::Error::other("cross-device"))).unwrap();
        assert!(to.join("profiles/Default/mods.yml").is_file());
        assert!(to.join("profiles/Default/empty").is_dir());
        assert_eq!(std::fs::read(to.join("cache.bin")).unwrap().len(), 100);
        assert!(!from.exists() && !tmp.path().join("JustModMan").exists());
        let seen = seen.into_inner().unwrap();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen.last().unwrap(), &(102, 102));
        // nothing to move: the target is just created
        let new = tmp.path().join("E").join("Game");
        move_mod_root(&tmp.path().join("missing"), &new, &|_, _| {}).unwrap();
        assert!(new.is_dir());
    }

    #[test]
    fn cache_cleaning_keeps_what_profiles_use() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = Paths::new(tmp.path().join("root"), tmp.path().join("app"));
        let prof = paths.profile_dir("G", "Default");
        crate::manifest::write_mod_list(&prof, &[installed("A-Mod", "1.0.0", &[])]).unwrap();
        // a profile with a broken list keeps nothing alive but does not fail the cleaning
        let broken = paths.profile_dir("G", "Broken");
        std::fs::create_dir_all(&broken).unwrap();
        std::fs::write(broken.join("mods.yml"), "{ not: [ a list").unwrap();
        let w = |rel: &str, n: usize| {
            let f = paths.cache_dir("G").join(rel);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, vec![1u8; n]).unwrap();
        };
        w("A-Mod/1.0.0/a.dll", 10);
        w("A-Mod/0.9.0/a.dll", 20);
        w("A-Mod/stray.txt", 1);
        w("B-Unused/1.0.0/b.dll", 30);
        w("_state/online/A-Mod-0.9.0", 0);
        w("_state/online/B-Unused-1.0.0", 0);
        w("A-Mod-file.zip", 5);
        let freed = clean_cache(&paths, "G").unwrap();
        assert_eq!(freed, 50);
        let c = paths.cache_dir("G");
        assert!(c.join("A-Mod/1.0.0/a.dll").exists());
        assert!(!c.join("A-Mod/0.9.0").exists());
        assert!(!c.join("B-Unused").exists());
        assert!(!c.join("_state/online/A-Mod-0.9.0").exists());
        assert!(!c.join("_state/online/B-Unused-1.0.0").exists());
        assert!(c.join("_state").is_dir());
    }

    #[test]
    fn logs() {
        for l in ["bepinex", "bepisloader", "melonloader", "recursive-melonloader", "return-of-modding", "gdweave", "gdpatch", "umm", "rivet"] {
            assert!(log_path(l).is_some(), "{l}");
        }
        assert!(log_path("none").is_none());
        let tmp = tempfile::tempdir().unwrap();
        assert!(log_for_clipboard("none", tmp.path()).is_err());
        let e = log_for_clipboard("bepinex", tmp.path()).unwrap_err();
        assert!(e.solution.is_some());
        std::fs::create_dir_all(tmp.path().join("BepInEx")).unwrap();
        std::fs::write(tmp.path().join("BepInEx/LogOutput.log"), "short").unwrap();
        assert_eq!(log_for_clipboard("bepinex", tmp.path()).unwrap(), "```\nshort\n```");
        let long = "x".repeat(2000);
        std::fs::write(tmp.path().join("BepInEx/LogOutput.log"), &long).unwrap();
        assert_eq!(log_for_clipboard("bepinex", tmp.path()).unwrap(), long);
    }

    #[test]
    fn troubleshooting_text() {
        let g = game("bepinex");
        let t = troubleshooting(&g, "steam", None, Some(Path::new(r"C:\Users\bob\Games\X")), Path::new("/p"), "", 3, None);
        assert!(t.contains("Steam path: -"));
        assert!(t.contains(r"C:\Users\***\Games\X"));
        assert!(t.contains("Custom launch arguments: -"));
        assert!(t.contains("3 mods, updated never"));
        let t = troubleshooting(&g, "steam", Some(Path::new("/s")), None, Path::new("/p"), "-x", 0, Some("today".into()));
        assert!(t.contains("Custom launch arguments: -x") && t.contains("updated today") && t.contains("Game path: -"));
    }

    #[test]
    fn clearing_the_game_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let g = game("bepinex");
        let e = clear_game_dir(&g, tmp.path()).unwrap_err();
        assert_eq!(e.title, "Failed to reset the installation");
        std::fs::write(tmp.path().join("Game.exe"), "x").unwrap();
        std::fs::create_dir_all(tmp.path().join("Game_Data/sub")).unwrap();
        clear_game_dir(&g, tmp.path()).unwrap();
        assert!(fsutil::children(tmp.path()).is_empty());
    }

    #[test]
    fn drives_and_usage() {
        let all = drives();
        for d in &all {
            assert!(d.total > 0);
        }
        let list = vec![
            DriveInfo { name: "C".into(), mount: "C:\\".into(), total: 1, free: 1, removable: false },
            DriveInfo { name: "M".into(), mount: "C:\\mnt".into(), total: 1, free: 1, removable: true },
        ];
        assert_eq!(drive_of(Path::new("c:/mnt/x"), &list).unwrap().name, "M");
        assert_eq!(drive_of(Path::new("C:\\Users"), &list).unwrap().name, "C");
        assert!(drive_of(Path::new("D:\\x"), &list).is_none());
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join("profiles/a")).unwrap();
        std::fs::create_dir_all(tmp.path().join("cache")).unwrap();
        std::fs::write(tmp.path().join("profiles/a/f"), vec![0u8; 7]).unwrap();
        std::fs::write(tmp.path().join("cache/f"), vec![0u8; 3]).unwrap();
        std::fs::write(tmp.path().join("other"), vec![0u8; 1]).unwrap();
        let u = storage_usage(tmp.path());
        assert_eq!((u.profiles, u.cache, u.total), (7, 3, 11));
    }
