    use super::*;

    fn game(folder: &str) -> Game {
        Game {
            identifier: folder.to_lowercase(),
            display_name: folder.into(),
            internal_folder_name: folder.into(),
            settings_identifier: folder.into(),
            steam_folder_name: folder.into(),
            exe_names: vec![],
            data_folder_name: String::new(),
            package_index: String::new(),
            distributions: vec![],
            icon_url: String::new(),
            hidden: false,
            is_server: false,
            package_loader: "bepinex".into(),
            search_strings: vec![],
            install_rules: vec![],
            relative_file_exclusions: vec![],
        }
    }

    fn ap() -> ApProfile {
        ApProfile { enabled: true, host: "archipelago.gg".into(), port: 38281, slot: "Player One".into(), password: "pw = 1".into(), ..Default::default() }
    }

    #[test]
    fn addresses() {
        assert_eq!(parse_address("archipelago.gg:38281"), Some(("archipelago.gg".into(), 38281)));
        assert_eq!(parse_address(" /connect archipelago.gg:38281 "), Some(("archipelago.gg".into(), 38281)));
        assert_eq!(parse_address("wss://example.org:1234/"), Some(("example.org".into(), 1234)));
        assert_eq!(parse_address("localhost"), Some(("localhost".into(), 0)));
        assert_eq!(parse_address("host:abc"), None);
        assert_eq!(parse_address(""), None);
    }

    #[test]
    fn roundtrip_and_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(load(tmp.path()), ApProfile::default());
        save(tmp.path(), &ap()).unwrap();
        assert_eq!(load(tmp.path()), ap());
        assert!(tmp.path().join("_state/kastrel-local/archipelago.json").is_file());
    }

    #[test]
    fn repo_config_is_written_and_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg_file = tmp.path().join("BepInEx/config/Automagic.ArchipelagoREPO.cfg");
        fs::create_dir_all(cfg_file.parent().unwrap()).unwrap();
        fs::write(&cfg_file, "## header\n\n[Connection]\n\n## The address\n# Setting type: String\nAddress = archipelago.gg\n\nPort = \n\nPassword = \n\nSlot Name = \n\n[General]\n\nEnable death link = false\n").unwrap();
        let r = Recipes::bundled();
        let p = prepare_launch(tmp.path(), &game("REPO"), &ap(), &r).unwrap();
        assert!(p.config_written && p.bridge_active);
        let t = fs::read_to_string(&cfg_file).unwrap();
        assert!(t.contains("Port = 38281\n") && t.contains("Password = pw = 1\n") && t.contains("Slot Name = Player One\n"), "{t}");
        assert!(t.starts_with("## header") && t.contains("Enable death link = false"));
        assert!(tmp.path().join("BepInEx/plugins/Kastrel-ArchipelagoBridge/KastrelArchipelagoBridge.dll").is_file());
        let bridge = fs::read_to_string(tmp.path().join("_state/kastrel-local/archipelago-bridge.txt")).unwrap();
        assert!(bridge.contains("\nhost=archipelago.gg\n") && bridge.contains("\npassword=pw = 1\n") && bridge.contains("\nplugin=Automagic.ArchipelagoREPO\n"), "{bridge}");

        // what the mod has in its config can be read back (used to prefill the dialog)
        let repo = r.recipes.iter().find(|x| x.game == "REPO").unwrap();
        let back = read_mod_config(tmp.path(), repo).unwrap();
        assert_eq!((back.host.as_str(), back.port, back.slot.as_str(), back.password.as_str()), ("archipelago.gg", 38281, "Player One", "pw = 1"));

        // joining someone else's lobby: the game must not connect on its own
        let join = ApProfile { role: Role::Join, ..ap() };
        let p = prepare_launch(tmp.path(), &game("REPO"), &join, &r).unwrap();
        assert!(!p.bridge_active);
        assert!(!tmp.path().join("BepInEx/plugins/Kastrel-ArchipelagoBridge").exists());
        assert!(!tmp.path().join("_state/kastrel-local/archipelago-bridge.txt").exists());
        assert_eq!(delivery(&game("REPO"), &join, &r), Delivery::Manual);
        assert_eq!(delivery(&game("REPO"), &ap(), &r), Delivery::Automatic);
        assert_eq!(delivery(&game("REPO"), &ApProfile { auto_connect: false, ..ap() }, &r), Delivery::Prefilled);
        assert_eq!(delivery(&game("SomethingElse"), &ap(), &r), Delivery::Manual);
    }

    #[test]
    fn with_a_proxy_port_the_game_is_pointed_at_this_computer() {
        let tmp = tempfile::tempdir().unwrap();
        let r = Recipes::bundled();
        let proxied = ApProfile { proxy_port: 50123, ..ap() };
        prepare_launch(tmp.path(), &game("REPO"), &proxied, &r).unwrap();
        let t = fs::read_to_string(tmp.path().join("BepInEx/config/Automagic.ArchipelagoREPO.cfg")).unwrap();
        assert!(t.contains("Address = 127.0.0.1\n") && t.contains("Port = 50123\n") && t.contains("Slot Name = Player One\n"), "{t}");
        assert!(!t.contains("pw = 1") && !t.contains("archipelago.gg"), "the real server and password stay with Kastrel: {t}");
        let bridge = fs::read_to_string(tmp.path().join("_state/kastrel-local/archipelago-bridge.txt")).unwrap();
        assert!(bridge.contains("\nhost=127.0.0.1\n") && bridge.contains("\nport=50123\n") && bridge.contains("\npassword=\n"), "{bridge}");
        // nothing to take over from a config that points at the proxy
        let repo = r.recipes.iter().find(|x| x.game == "REPO").unwrap();
        assert_eq!(read_mod_config(tmp.path(), repo), None);
        // someone who only joins has no local connection, so no proxy address either
        let join = ApProfile { role: Role::Join, ..proxied.clone() };
        assert!(!connects_here(&game("REPO"), &join, &r) && connects_here(&game("REPO"), &proxied, &r));
        prepare_launch(tmp.path(), &game("REPO"), &join, &r).unwrap();
        assert!(fs::read_to_string(tmp.path().join("BepInEx/config/Automagic.ArchipelagoREPO.cfg")).unwrap().contains("Address = archipelago.gg\n"));
    }

    #[test]
    fn small_parts() {
        for f in [CompanionForm::Overlay, CompanionForm::Window, CompanionForm::Off] {
            assert_eq!(CompanionForm::from_name(f.name()), f);
        }
        assert_eq!(CompanionForm::from_name("?"), CompanionForm::Overlay);
        assert_eq!(ApProfile { host: " h ".into(), ..Default::default() }.address(), "h");
        assert_eq!(ap().address(), "archipelago.gg:38281");
        assert_eq!(parse_address(":38281"), None);
        assert_eq!(parse_address("host:"), Some(("host".into(), 0)));
        assert_eq!(parse_address("HTTP://Host:1/x"), Some(("Host".into(), 1)));
        // a game without a recipe or index entry counts as host only
        let join = ApProfile { role: Role::Join, ..ap() };
        assert!(!connects_here(&game("SomethingElse"), &join, &Recipes::default()));
        assert!(connects_here(&game("SomethingElse"), &ap(), &Recipes::default()));
        // a game of the Archipelago Connect index
        crate::tests::install_test_index();
        let mut g = game("ConnectTest");
        g.identifier = "connect-test-only".into();
        let r = Recipes::bundled();
        assert!(!connects_here(&g, &join, &r) && connects_here(&g, &ap(), &r));
        assert_eq!(delivery(&g, &ap(), &r), Delivery::Automatic);
        assert_eq!(delivery(&g, &join, &r), Delivery::Manual);
        assert_eq!(delivery(&g, &ApProfile { auto_connect: false, ..ap() }, &r), Delivery::Manual);
        let tmp = tempfile::tempdir().unwrap();
        assert!(prepare_launch(tmp.path(), &g, &ap(), &r).unwrap().connect_file);
    }

    #[test]
    fn recipes_with_gaps() {
        let mut r = Recipes::bundled();
        let repo = r.recipes.iter_mut().find(|x| x.game == "REPO").unwrap();
        repo.config.as_mut().unwrap().password.clear();
        let tmp = tempfile::tempdir().unwrap();
        let p = prepare_launch(tmp.path(), &game("REPO"), &ap(), &r).unwrap();
        assert!(p.config_written);
        let t = fs::read_to_string(tmp.path().join("BepInEx/config/Automagic.ArchipelagoREPO.cfg")).unwrap();
        assert!(!t.contains("Password"), "{t}");
        // the bridge plugin already in place is left as it is
        prepare_launch(tmp.path(), &game("REPO"), &ap(), &r).unwrap();
        // a config file outside the profile is never written
        let repo = r.recipes.iter_mut().find(|x| x.game == "REPO").unwrap();
        repo.config.as_mut().unwrap().file = "../outside.cfg".into();
        assert!(!prepare_launch(tmp.path(), &game("REPO"), &ap(), &r).unwrap().config_written);
        assert!(!tmp.path().parent().unwrap().join("outside.cfg").exists());
    }

    #[test]
    fn missing_config_file_is_created() {
        let tmp = tempfile::tempdir().unwrap();
        prepare_launch(tmp.path(), &game("REPO"), &ap(), &Recipes::bundled()).unwrap();
        let t = fs::read_to_string(tmp.path().join("BepInEx/config/Automagic.ArchipelagoREPO.cfg")).unwrap();
        assert!(t.starts_with("[Connection]\n") && t.contains("Address = archipelago.gg\n"), "{t}");
    }

    #[test]
    fn switching_off_removes_the_bridge() {
        let tmp = tempfile::tempdir().unwrap();
        let r = Recipes::bundled();
        assert!(prepare_launch(tmp.path(), &game("LethalCompany"), &ap(), &r).unwrap().bridge_active);
        let off = ApProfile { enabled: false, ..ap() };
        assert_eq!(prepare_launch(tmp.path(), &game("LethalCompany"), &off, &r).unwrap(), Prepared::default());
        assert!(!tmp.path().join("BepInEx/plugins/Kastrel-ArchipelagoBridge").exists());
        // a game without a recipe gets nothing
        assert_eq!(prepare_launch(tmp.path(), &game("SomethingElse"), &ap(), &r).unwrap(), Prepared::default());
    }

    #[test]
    fn exports_lose_the_connection_data() {
        let r = Recipes::bundled();
        let text = "[Connection]\n\nAddress = my.server\n\nPort = 1\n\nPassword = secret\n\nSlot Name = Me\n\n[General]\n\nEnable death link = true\n";
        let out = redact_for_export("BepInEx/config/Automagic.ArchipelagoREPO.cfg", text, &r, None).unwrap();
        assert!(!out.contains("secret") && !out.contains("my.server") && !out.contains("Me\n"), "{out}");
        assert!(out.contains("Enable death link = true"));
        assert_eq!(redact_for_export("BepInEx/config/Other.cfg", text, &r, None), None);
        // shared without the password: only that is blanked
        let mine = ApProfile { host: "my.server".into(), port: 1, slot: "Me".into(), password: "secret".into(), ..Default::default() };
        let no_pw = redact_for_export("BepInEx/config/Automagic.ArchipelagoREPO.cfg", text, &r, Some((&mine, Share { password: false, role: Role::Join }))).unwrap();
        assert!(!no_pw.contains("secret") && no_pw.contains("my.server") && no_pw.contains("Slot Name = Me"), "{no_pw}");
        // shared in full: nothing to change
        assert_eq!(redact_for_export("BepInEx/config/Automagic.ArchipelagoREPO.cfg", text, &r, Some((&mine, Share { password: true, role: Role::Host }))), None);
        // the file holds the proxy address: the receiver gets the real server instead
        let proxied = "[Connection]\n\nAddress = 127.0.0.1\n\nPort = 50123\n\nPassword = \n\nSlot Name = Me\n";
        let out = redact_for_export("BepInEx/config/Automagic.ArchipelagoREPO.cfg", proxied, &r, Some((&mine, Share { password: true, role: Role::Join }))).unwrap();
        assert!(out.contains("Address = my.server") && out.contains("Port = 1\n") && out.contains("Password = secret") && !out.contains("50123"), "{out}");
    }

    #[test]
    fn exported_profile_file_holds_no_connection_data() {
        use std::io::Read;
        let tmp = tempfile::tempdir().unwrap();
        let profile = tmp.path().join("profile");
        fs::create_dir_all(&profile).unwrap();
        let m = crate::manifest::InstalledMod { name: "Automagic-Archipelago_Randomizer_for_REPO".into(), ..Default::default() };
        crate::manifest::write_mod_list(&profile, &[m]).unwrap();
        let secret = ApProfile { host: "secret.host".into(), slot: "SecretSlot".into(), password: "SecretPassword".into(), ..ap() };
        save(&profile, &secret).unwrap();
        prepare_launch(&profile, &game("REPO"), &secret, &Recipes::bundled()).unwrap();
        fs::write(profile.join("BepInEx/config/Other.cfg"), "[General]\n\nKeep = yes\n").unwrap();

        let zip = tmp.path().join("out.r2z");
        crate::export::build_r2z(&profile, "P", &zip).unwrap();
        let mut archive = zip::ZipArchive::new(fs::File::open(&zip).unwrap()).unwrap();
        let mut names = vec![];
        for i in 0..archive.len() {
            let mut f = archive.by_index(i).unwrap();
            names.push(f.name().to_string());
            let mut bytes = vec![];
            f.read_to_end(&mut bytes).unwrap();
            let text = String::from_utf8_lossy(&bytes);
            for s in ["secret.host", "SecretSlot", "SecretPassword"] {
                assert!(!text.contains(s), "{} leaks {s}", f.name());
            }
        }
        assert!(names.contains(&"config/Automagic.ArchipelagoREPO.cfg".to_string()) && names.contains(&"config/Other.cfg".to_string()), "{names:?}");
        assert!(!names.iter().any(|n| n.contains("kastrel-local") || n.to_lowercase().ends_with(".dll")), "{names:?}");
        assert!(!names.contains(&SHARE_FILE.to_string()));

        // shared with the connection, for a friend who joins: everything but the role travels
        let zip2 = tmp.path().join("shared.r2z");
        crate::export::build_r2z_with(&profile, "P", &zip2, Some(Share { password: true, role: Role::Join })).unwrap();
        let friend = tmp.path().join("friend");
        fs::create_dir_all(&friend).unwrap();
        // a file planted in the private folder of an export must not be taken over
        crate::export::extract_configs(&zip2, &friend).unwrap();
        let got = adopt_shared(&friend).unwrap();
        assert_eq!((got.host.as_str(), got.slot.as_str(), got.password.as_str(), got.role, got.enabled), ("secret.host", "SecretSlot", "SecretPassword", Role::Join, true));
        assert_eq!(load(&friend), got);
        assert!(!friend.join(SHARE_FILE).exists());
        assert!(fs::read_to_string(friend.join("BepInEx/config/Automagic.ArchipelagoREPO.cfg")).unwrap().contains("SecretPassword"));
        // joining: the friend's game must not connect by itself
        assert!(!prepare_launch(&friend, &game("REPO"), &got, &Recipes::bundled()).unwrap().bridge_active);

        // shared without the password
        let zip3 = tmp.path().join("nopw.r2z");
        crate::export::build_r2z_with(&profile, "P", &zip3, Some(Share { password: false, role: Role::Host })).unwrap();
        let other = tmp.path().join("other");
        fs::create_dir_all(&other).unwrap();
        crate::export::extract_configs(&zip3, &other).unwrap();
        let got = adopt_shared(&other).unwrap();
        assert_eq!((got.host.as_str(), got.password.as_str(), got.role), ("secret.host", "", Role::Host));
        assert!(!fs::read_to_string(other.join("BepInEx/config/Automagic.ArchipelagoREPO.cfg")).unwrap().contains("SecretPassword"));
    }

    #[test]
    fn connect_index_replaces_recipe_and_bridge() {
        let tmp = tempfile::tempdir().unwrap();
        let profile = tmp.path();
        let mut lc = game("LethalCompany");
        lc.identifier = "lethal-company".into();
        let mut index = connect::Index { format: 1, ..Default::default() };
        index.games.insert(
            "lethal-company".into(),
            connect::Entry { archipelago_game: "Lethal Company".into(), mod_name: "APLC-APLC".into(), host_only: true, ..Default::default() },
        );
        // left over from the bridge
        let plugin = profile.join("BepInEx/plugins").join(BRIDGE_DIR);
        fs::create_dir_all(&plugin).unwrap();
        fs::write(plugin.join(BRIDGE_DLL), b"old").unwrap();

        let host = ApProfile { proxy_port: 40000, ..ap() };
        let out = prepare_launch_with(profile, &lc, &host, &Recipes::bundled(), &index).unwrap();
        assert!(out.connect_file && !out.bridge_active);
        assert!(!plugin.exists());
        let f: connect::ConnectFile = serde_json::from_str(&fs::read_to_string(connect::connect_file(profile)).unwrap()).unwrap();
        assert_eq!((f.host.as_str(), f.port, f.slot.as_str(), f.password.as_str()), ("127.0.0.1", 40000, "Player One", ""));
        // the real server, for mods that hand the connection on to players without Kastrel
        assert_eq!((f.server_host.as_str(), f.server_port), ("archipelago.gg", 38281));
        assert!(!fs::read_to_string(connect::connect_file(profile)).unwrap().contains("pw = 1"));

        // a game where every player connects (APLC): joining players get their own file too
        let mut every = index.clone();
        every.games.get_mut("lethal-company").unwrap().host_only = false;
        let joining = ApProfile { role: Role::Join, ..host.clone() };
        assert!(prepare_launch_with(profile, &lc, &joining, &Recipes::bundled(), &every).unwrap().connect_file);
        let f: connect::ConnectFile = serde_json::from_str(&fs::read_to_string(connect::connect_file(profile)).unwrap()).unwrap();
        assert_eq!((f.port, f.role), (40000, Role::Join));

        // joining a host-only game, or Archipelago off: no file
        let join = ApProfile { role: Role::Join, ..host.clone() };
        assert!(!prepare_launch_with(profile, &lc, &join, &Recipes::bundled(), &index).unwrap().connect_file);
        assert!(!connect::connect_file(profile).exists());
        prepare_launch_with(profile, &lc, &host, &Recipes::bundled(), &index).unwrap();
        let off = ApProfile { enabled: false, ..host.clone() };
        prepare_launch_with(profile, &lc, &off, &Recipes::bundled(), &index).unwrap();
        assert!(!connect::connect_file(profile).exists());

        // without an index entry the recipe is used and no connect file is left behind
        prepare_launch_with(profile, &lc, &host, &Recipes::bundled(), &index).unwrap();
        let out = prepare_launch_with(profile, &lc, &host, &Recipes::bundled(), &connect::Index::default()).unwrap();
        assert!(out.bridge_active && !out.connect_file);
        assert!(!connect::connect_file(profile).exists());
    }
