    use super::*;

    fn paths(dir: &std::path::Path) -> Paths {
        Paths::new(dir.join("data"), dir.join("app"))
    }

    const V1: &str = r#"{
        "gameDirectory": "D:\\Games\\Lethal Company",
        "installedDisablePosition": "LAST",
        "installedSortBy": "MOD_NAME",
        "installedSortDirection": "REVERSE",
        "lastSelectedProfile": "Archipelago",
        "launchParameters": "-screen-fullscreen 0",
        "linkedFiles": [],
        "launchType": "Auto",
        "lastSelectedPlatform": "steam",
        "companionForm": "window",
        "overlayHotkey": "Ctrl+F9",
        "deathlinkNotes": false
    }"#;

    #[test]
    fn version_1_file_is_migrated_and_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let p = paths(tmp.path());
        let file = GameSettings::file(&p, "LethalCompany");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, V1).unwrap();

        let s = GameSettings::load(&p, "LethalCompany");
        assert_eq!(s.settings_version, GAME_SETTINGS_VERSION);
        assert_eq!(s.overrides.companion_form.as_deref(), Some("window"));
        assert_eq!(s.overrides.overlay_hotkey.as_deref(), Some("Ctrl+F9"));
        assert_eq!(s.overrides.deathlink_notes, Some(false));
        assert_eq!((s.companion_form.clone(), s.overlay_hotkey.clone(), s.deathlink_notes), (None, None, None));
        // nothing else is lost
        assert_eq!(s.game_directory.as_deref(), Some("D:\\Games\\Lethal Company"));
        assert_eq!(s.installed_sort_by, SortBy::ModName);
        assert_eq!(s.installed_disable_position, DisabledPosition::Last);
        assert_eq!(s.installed_sort_direction, SortDirection::Reverse);
        assert_eq!(s.last_selected_profile, "Archipelago");
        assert_eq!(s.launch_parameters, "-screen-fullscreen 0");
        assert_eq!(s.last_selected_platform.as_deref(), Some("steam"));

        // written in the new layout, the old file kept beside it
        let written = std::fs::read_to_string(&file).unwrap();
        assert!(written.contains("\"overrides\"") && written.contains("\"settingsVersion\": 2"), "{written}");
        let top: serde_json::Value = serde_json::from_str(&written).unwrap();
        for old in ["companionForm", "overlayHotkey", "deathlinkNotes"] {
            assert!(top.get(old).is_none(), "{old} still at the top level: {written}");
        }
        assert_eq!(std::fs::read_to_string(file.with_extension("json.v1.bak")).unwrap(), V1);

        // loading again changes nothing
        let again = GameSettings::load(&p, "LethalCompany");
        assert_eq!(again, s);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), written);
        let mut m = again.clone();
        assert!(!m.migrate());
    }

    #[test]
    fn version_1_file_without_archipelago_choices() {
        let mut s: GameSettings = serde_json::from_str(r#"{"launchParameters": "-x"}"#).unwrap();
        assert_eq!(s.settings_version, 1);
        assert!(s.migrate());
        assert!(s.overrides.is_empty());
        assert_eq!(s.launch_parameters, "-x");
        assert!(!s.migrate());
    }

    #[test]
    fn new_choice_wins_over_leftover() {
        let mut s = GameSettings { companion_form: Some("off".into()), ..Default::default() };
        s.overrides.companion_form = Some("window".into());
        assert!(s.migrate());
        assert_eq!(s.overrides.companion_form.as_deref(), Some("window"));
        assert_eq!(s.companion_form, None);
    }

    #[test]
    fn missing_file_gives_defaults_without_writing() {
        let tmp = tempfile::tempdir().unwrap();
        let p = paths(tmp.path());
        let s = GameSettings::load(&p, "Nothing");
        assert_eq!(s, GameSettings::default());
        assert!(!GameSettings::file(&p, "Nothing").exists());
    }

    #[test]
    fn layers_resolve_profile_then_game_then_app() {
        let app = GlobalSettings { dark_theme: true, accent: "green".into(), ..Default::default() };
        let mut game = GameSettings::default();
        let mut prof = Overrides::default();
        assert_eq!(resolve(Key::Accent, Level::Profile, &app, Some(&game), Some(&prof)), (Value::Text("green".into()), Level::App));
        game.set(Key::Accent, Some(Value::Text("blue".into())));
        assert_eq!(resolve(Key::Accent, Level::Profile, &app, Some(&game), Some(&prof)), (Value::Text("blue".into()), Level::Game));
        prof.set(Key::Accent, Some(Value::Text("pink".into())));
        assert_eq!(resolve(Key::Accent, Level::Profile, &app, Some(&game), Some(&prof)), (Value::Text("pink".into()), Level::Profile));
        // the game itself does not see its profile's choice
        assert_eq!(resolve(Key::Accent, Level::Game, &app, Some(&game), Some(&prof)).1, Level::Game);
        assert_eq!(resolve(Key::Accent, Level::App, &app, Some(&game), Some(&prof)).1, Level::App);
        // a value of the wrong kind is ignored
        prof.set(Key::DarkTheme, Some(Value::Text("x".into())));
        assert!(!prof.is_set(Key::DarkTheme));
        prof.set(Key::Accent, None);
        assert_eq!(Effective::of(&app, Some(&game), Some(&prof)).accent, "blue");
    }

    #[test]
    fn launch_arguments_belong_to_the_game() {
        let app = GlobalSettings::default();
        let game = GameSettings { launch_parameters: "-a".into(), ..Default::default() };
        let mut prof = Overrides::default();
        assert_eq!(Effective::of(&app, Some(&game), Some(&prof)).launch_parameters, "-a");
        assert_eq!(resolve(Key::LaunchParameters, Level::Profile, &app, Some(&game), Some(&prof)).1, Level::Game);
        prof.launch_parameters = Some(String::new());
        assert_eq!(Effective::of(&app, Some(&game), Some(&prof)).launch_parameters, "");
        let mut app2 = app.clone();
        app2.set(Key::LaunchParameters, Value::Text("-no".into()));
        assert_eq!(app2, app);
    }

    #[test]
    fn app_values_round_trip() {
        let mut app = GlobalSettings::default();
        for k in Key::ALL {
            let v = app.get(k);
            app.set(k, v.clone());
            assert_eq!(app.get(k), v);
        }
        app.set(Key::OverlayHotkey, Value::Text("Ctrl+F8".into()));
        assert_eq!(app.overlay.hotkey, "Ctrl+F8");
    }

    #[test]
    fn profile_overrides_round_trip_and_clean_up() {
        let tmp = tempfile::tempdir().unwrap();
        let prof = tmp.path().join("Default");
        let mut o = Overrides::default();
        o.save_profile(&prof).unwrap();
        assert!(!Overrides::profile_file(&prof).exists());
        o.set(Key::TrayWhilePlaying, Some(Value::Bool(false)));
        o.set(Key::LaunchParameters, Some(Value::Text("-b".into())));
        o.save_profile(&prof).unwrap();
        assert_eq!(Overrides::load_profile(&prof), o);
        assert_eq!(o.count(), 2);
        let text = std::fs::read_to_string(Overrides::profile_file(&prof)).unwrap();
        assert!(!text.contains("accent"), "unset settings are not written: {text}");
        o = Overrides::default();
        o.save_profile(&prof).unwrap();
        assert!(!Overrides::profile_file(&prof).exists());
        assert_eq!(Overrides::load_profile(&prof), Overrides::default());
    }

    #[test]
    fn every_key_on_every_level() {
        let text = |k: Key| matches!(k, Key::Accent | Key::CompanionForm | Key::OverlayHotkey | Key::LaunchParameters);
        let mut o = Overrides::default();
        let mut g = GlobalSettings::default();
        for k in Key::ALL {
            let (right, wrong) = if text(k) { (Value::Text("x".into()), Value::Bool(true)) } else { (Value::Bool(true), Value::Text("x".into())) };
            o.set(k, Some(wrong.clone()));
            assert!(!o.is_set(k), "{k:?}: a value of the wrong kind is ignored");
            o.set(k, Some(right.clone()));
            assert_eq!(o.get(k), Some(right.clone()), "{k:?}");
            g.set(k, right.clone());
            if k != Key::LaunchParameters {
                assert_eq!(g.get(k), right, "{k:?}");
            }
            g.set(k, wrong);
        }
        assert_eq!(o.count(), Key::ALL.len());
        for k in Key::ALL {
            o.set(k, None);
        }
        assert!(o.is_empty());
        assert_eq!(Value::Bool(true).as_text(), "");
        assert!(!Value::Text("true".into()).as_bool());
        let mut gs = GameSettings::default();
        gs.set(Key::LaunchParameters, Some(Value::Text("-x".into())));
        assert_eq!(gs.get(Key::LaunchParameters), Some(Value::Text("-x".into())));
        gs.set(Key::LaunchParameters, None);
        assert_eq!(gs.launch_parameters, "");
        gs.set(Key::Accent, Some(Value::Text("red".into())));
        assert_eq!(gs.get(Key::Accent), Some(Value::Text("red".into())));
    }

    #[test]
    fn saving_game_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let p = paths(tmp.path());
        let mut s = GameSettings::default();
        s.launch_parameters = "-a".into();
        s.save(&p, "G").unwrap();
        assert_eq!(GameSettings::load(&p, "G").launch_parameters, "-a");
        // an old file whose backup already exists keeps that backup
        let file = GameSettings::file(&p, "Old");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, V1).unwrap();
        let backup = file.with_extension(format!("json.v{}.bak", legacy_version()));
        std::fs::write(&backup, "earlier backup").unwrap();
        GameSettings::load(&p, "Old");
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), "earlier backup");
        // the settings folder blocked by a file: saving fails
        let blocked = paths(&tmp.path().join("b"));
        std::fs::write(blocked.game_settings_dir(), "file").unwrap();
        assert!(s.save(&blocked, "G").is_err());
    }

    #[test]
    fn profile_settings_stay_out_of_exports() {
        // the export skips this folder; keep the file inside it
        let f = Overrides::profile_file(std::path::Path::new("p"));
        assert!(f.to_string_lossy().replace('\\', "/").starts_with(&format!("p/{}/", crate::archipelago::LOCAL_DIR)));
    }
