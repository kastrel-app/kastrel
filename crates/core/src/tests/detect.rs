    use super::*;
    #[test]
    fn vdf() {
        let t = r#""libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"apps" { "228980" "1" }
	}
	"1" { "path" "D:\\SteamLibrary" }
}"#;
        let v = parse_vdf(t).unwrap();
        let lf = v.get("libraryfolders").unwrap();
        assert_eq!(lf.get("1").unwrap().get("path").unwrap().as_str(), Some("D:\\SteamLibrary"));
        assert_eq!(lf.get("0").unwrap().get("path").unwrap().as_str(), Some("C:\\Program Files (x86)\\Steam"));
    }

    /// Runs against the real machine; prints what it finds.
    #[test]
    #[ignore]
    fn detect_real() {
        let eco = Ecosystem::bundled();
        let inst = Installed::scan(None, false);
        println!("steam: {:?}, apps: {}", inst.steam_dir, inst.steam_apps.len());
        for d in inst.detect_all(&eco) {
            println!("{} [{}] {}", d.game.display_name, d.platform, d.dir.display());
        }
    }

    use crate::tests::game;

    fn write(p: &Path, text: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    #[test]
    fn vdf_details() {
        let v = parse_vdf("// comment\n\"a\" \"x\\ny\\tz\\\"q\"\nbare value\n\"o\" { }\n\"open\" \"unterminated").unwrap();
        assert_eq!(v.get("A").unwrap().as_str(), Some("x\ny\tz\"q"));
        assert_eq!(v.get("bare").unwrap().as_str(), Some("value"));
        assert!(v.get("o").unwrap().as_str().is_none());
        assert!(v.get("o").unwrap().entries().is_empty());
        assert!(v.get("a").unwrap().get("x").is_none());
        assert!(v.get("a").unwrap().entries().is_empty());
        assert_eq!(v.get("open").unwrap().as_str(), Some("unterminated"));
        // a key may not start with a brace
        assert!(parse_vdf("{ }").is_none());
        // a key at the very end has an empty value
        assert_eq!(parse_vdf("\"k\"").unwrap().get("k").unwrap().as_str(), Some(""));
    }

    #[test]
    fn steam_libraries_and_apps() {
        let tmp = tempfile::tempdir().unwrap();
        let steam = tmp.path().join("Steam");
        let lib2 = tmp.path().join("Lib2");
        let lib3 = tmp.path().join("Lib3");
        std::fs::create_dir_all(steam.join("steamapps")).unwrap();
        std::fs::create_dir_all(lib2.join("steamapps")).unwrap();
        std::fs::create_dir_all(lib3.join("steamapps")).unwrap();
        let esc = |p: &Path| p.display().to_string().replace('\\', "\\\\");
        write(
            &steam.join("steamapps/LibraryFolders.vdf"),
            &format!(
                "\"LibraryFolders\" {{ \"TimeNextStatsReport\" \"1\" \"0\" {{ \"path\" \"{}\" }} \"1\" {{ \"path\" \"{}\" }} \"2\" \"{}\" \"3\" {{ \"path\" \"{}\" }} \"4\" {{ }} }}",
                esc(&steam),
                esc(&lib2),
                esc(&lib3),
                esc(&tmp.path().join("Missing"))
            ),
        );
        let libs = steam_libraries(&steam);
        assert_eq!(libs, vec![steam.join("steamapps"), lib2.join("steamapps"), lib3.join("steamapps")]);
        assert_eq!(steam_libraries(&tmp.path().join("nothing")), Vec::<PathBuf>::new());

        let apps = lib2.join("steamapps");
        write(&apps.join("appmanifest_100.acf"), "\"AppState\" { \"appid\" \"100\" \"installdir\" \"Game A\" }");
        std::fs::create_dir_all(apps.join("common/Game A")).unwrap();
        write(&apps.join("appmanifest_200.acf"), "\"AppState\" { \"installdir\" \"Game B\" }");
        std::fs::create_dir_all(apps.join("common/Game B")).unwrap();
        write(&apps.join("appmanifest_300.acf"), "\"AppState\" { \"appid\" \"300\" \"installdir\" \"Not There\" }");
        write(&apps.join("appmanifest_400.acf"), "\"Other\" { }");
        write(&apps.join("appmanifest_500.acf"), "{");
        write(&apps.join("appmanifest_600.acf"), "\"AppState\" { \"appid\" \"600\" }");
        write(&apps.join("readme.txt"), "x");
        let found = steam_installed_apps(&steam);
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(found["100"], apps.join("common").join("Game A"));
        assert_eq!(found["200"], apps.join("common").join("Game B"));

        let mut g = game("bepinex");
        assert_eq!(steam_game_dir(&g, &found, "100"), Some(apps.join("common").join("Game A")));
        assert_eq!(steam_game_dir(&g, &found, "999"), None);
        g.steam_folder_name = "Game A/Sub".into();
        assert_eq!(steam_game_dir(&g, &found, "100"), None);
        std::fs::create_dir_all(apps.join("common/Game A/Sub")).unwrap();
        assert_eq!(steam_game_dir(&g, &found, "100"), Some(apps.join("common").join("Game A").join("Sub")));
    }

    #[test]
    fn epic_and_xbox_lists() {
        let tmp = tempfile::tempdir().unwrap();
        let dat = tmp.path().join("LauncherInstalled.dat");
        assert!(egs_installed_from(&dat).is_empty());
        std::fs::write(&dat, "not json").unwrap();
        assert!(egs_installed_from(&dat).is_empty());
        std::fs::write(&dat, "{}").unwrap();
        assert!(egs_installed_from(&dat).is_empty());
        let here = tmp.path().display().to_string();
        std::fs::write(
            &dat,
            serde_json::json!({"InstallationList": [
                {"InstallLocation": here, "NamespaceId": "ns", "ItemId": "it", "ArtifactId": "ar", "AppName": "App"},
                {"InstallLocation": tmp.path().join("gone").display().to_string(), "AppName": "Gone"},
            ]})
            .to_string(),
        )
        .unwrap();
        let e = egs_installed_from(&dat);
        assert_eq!(e.len(), 1);
        assert_eq!((e[0].namespace_id.as_str(), e[0].app_name.as_str()), ("ns", "App"));

        let one = parse_appx(r#"{"Name":"Pub.Game","InstallLocation":"C:\\X"}"#);
        assert_eq!(one["pub.game"], PathBuf::from("C:\\X"));
        let many = parse_appx(r#"[{"Name":"A","InstallLocation":"C:\\A"},{"Name":"B"},{"InstallLocation":"x"}]"#);
        assert_eq!(many.len(), 1);
        assert!(parse_appx("").is_empty());
        #[cfg(windows)]
        assert_eq!(appx_command().get_program(), "powershell.exe");
    }

    #[test]
    fn steam_dir_setting_and_candidates() {
        assert_eq!(steam_dir(Some("D:/Steam")), Some(PathBuf::from("D:/Steam")));
        // registry entries (read only) and the default folder
        assert!(!steam_candidates().is_empty());
    }

    #[test]
    fn locate_and_detect() {
        let tmp = tempfile::tempdir().unwrap();
        let mut g = game("bepinex");
        g.distributions = vec![
            crate::ecosystem::Distribution { platform: "steam".into(), identifier: Some(serde_json::json!(1)) },
            crate::ecosystem::Distribution { platform: "steam".into(), identifier: Some(serde_json::json!(2)) },
            crate::ecosystem::Distribution { platform: "epic-games-store".into(), identifier: Some(serde_json::json!("EpicApp")) },
            crate::ecosystem::Distribution { platform: "xbox-game-pass".into(), identifier: Some(serde_json::json!("Pub.Game")) },
            crate::ecosystem::Distribution { platform: "other".into(), identifier: None },
        ];
        let mut inst = Installed::default();
        assert_eq!(inst.locate(&g, "steam"), None);
        inst.steam_apps.insert("2".into(), tmp.path().join("s"));
        inst.egs.push(EgsEntry { install_location: tmp.path().join("e"), namespace_id: String::new(), item_id: String::new(), artifact_id: String::new(), app_name: "epicapp".into() });
        inst.xbox.insert("pub.game".into(), tmp.path().join("x"));
        assert_eq!(inst.locate(&g, "steam"), Some(tmp.path().join("s")));
        assert_eq!(inst.locate(&g, "steam-direct"), None);
        assert_eq!(inst.locate(&g, "epic-games-store"), Some(tmp.path().join("e")));
        assert_eq!(inst.locate(&g, "xbox-game-pass"), Some(tmp.path().join("x")));
        assert_eq!(inst.locate(&g, "other"), None);
        let mut g2 = game("bepinex");
        g2.distributions[0].identifier = Some(serde_json::json!(77));
        let eco = Ecosystem { games: vec![std::sync::Arc::new(g.clone()), std::sync::Arc::new(g2)], ..Default::default() };
        let found = inst.detect_all(&eco);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].platform, "steam");
        assert!(validate_exe(&g, Path::new("C:/x/GAME.EXE")));
        assert!(!validate_exe(&g, Path::new("C:/x/other.exe")));
    }
