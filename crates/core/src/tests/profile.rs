    use super::*;

    #[test]
    fn playtime_adds_up_and_stays_on_this_computer() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(playtime(tmp.path()), 0);
        assert_eq!(add_playtime(tmp.path(), 90).unwrap(), 90);
        assert_eq!(add_playtime(tmp.path(), 30).unwrap(), 120);
        assert_eq!(playtime(tmp.path()), 120);
        assert!(playtime_file(tmp.path()).starts_with(tmp.path().join("_state").join("kastrel-local")));
    }
    #[test]
    fn names() {
        assert_eq!(check_name("", &[]), NameCheck::Empty);
        assert_eq!(check_name("My Profile", &[]), NameCheck::Valid("My Profile".into()));
        assert!(matches!(check_name("default", &["Default".into()]), NameCheck::Invalid(_)));
        assert!(matches!(check_name("_x", &[]), NameCheck::Invalid(_)));
        assert_eq!(sanitize("a:b*c. "), "abc");
        assert_eq!(sanitize("..."), "");
        assert_eq!(sanitize("CON.txt"), "");
        assert_eq!(sanitize("a\u{1}b\u{85}c"), "abc");
        let long = "é".repeat(200);
        let s = sanitize(&long);
        assert!(s.len() <= 255 && s.chars().all(|c| c == 'é'));
        assert!(matches!(check_name("...", &[]), NameCheck::Invalid(_)));
    }

    #[test]
    fn create_rename_trash_restore_duplicate() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("profiles");
        assert_eq!(list(&dir), vec!["Default"]);
        let a = create(&dir, "A").unwrap();
        assert_eq!(std::fs::read_to_string(a.join("mods.yml")).unwrap(), "[]");
        std::fs::write(a.join("mods.yml"), "- x").unwrap();
        create(&dir, "A").unwrap();
        assert_eq!(std::fs::read_to_string(a.join("mods.yml")).unwrap(), "- x", "an existing list is kept");
        create(&dir, "default").unwrap();
        std::fs::create_dir_all(dir.join(update_tmp_name())).unwrap();
        std::fs::write(dir.join("file.txt"), "").unwrap();
        create(&dir, "B").unwrap();
        assert_eq!(list(&dir), vec!["Default", "A", "B"]);

        assert!(rename(&dir, "Default", "X").is_err());
        assert_eq!(rename(&dir, "Missing", "X").unwrap_err().title, "Failed to rename profile");
        rename(&dir, "B", "C").unwrap();
        assert!(dir.join("C").is_dir());

        duplicate(&dir, "A", "A2").unwrap();
        assert!(dir.join("A2/mods.yml").is_file());

        let trash = tmp.path().join("trash");
        let t = delete_to_trash(&dir, "A2", &trash).unwrap();
        assert!(!dir.join("A2").exists() && t.join("mods.yml").is_file());
        assert!(t.file_name().unwrap().to_string_lossy().starts_with("profile-A2-"));
        create(&dir, "A2").unwrap();
        assert!(restore_from_trash(&dir, "A2", &t).unwrap_err().message.contains("already exists"));
        restore_from_trash(&dir, "A3", &t).unwrap();
        assert!(dir.join("A3/mods.yml").is_file() && !t.exists());
        // nothing to move
        assert!(delete_to_trash(&dir, "Missing", &trash).is_err());
        assert!(restore_from_trash(&dir, "A4", &trash.join("gone")).is_err());
    }

    #[test]
    fn meta_images_and_migration() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path();
        assert_eq!(load_meta(p), ProfileMeta::default());
        let old = p.join("_state").join("justmodman");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("profile.json"), r#"{"emoji":"x","icon":"i.png"}"#).unwrap();
        std::fs::write(old.join("i.png"), "png").unwrap();
        let m = load_meta(p);
        assert_eq!(m.emoji.as_deref(), Some("x"));
        assert!(!old.exists() && meta_dir(p).join("i.png").is_file());
        assert_eq!(icon_path(p, &m), Some(meta_dir(p).join("i.png")));
        assert_eq!(banner_path(p, &m), None);
        // saving drops images nothing points at any more
        std::fs::write(meta_dir(p).join("stale.png"), "x").unwrap();
        std::fs::write(meta_dir(p).join("b.png"), "x").unwrap();
        let m2 = ProfileMeta { banner: Some("b.png".into()), ..m.clone() };
        save_meta(p, &m2).unwrap();
        assert!(!meta_dir(p).join("stale.png").exists() && meta_dir(p).join("b.png").exists());
        assert_eq!(banner_path(p, &m2), Some(meta_dir(p).join("b.png")));
        // an old folder next to a new one stays where it is
        std::fs::create_dir_all(&old).unwrap();
        migrate_meta(p);
        assert!(old.exists());
        // an icon that is gone is no icon
        let m3 = ProfileMeta { icon: Some("missing.png".into()), ..Default::default() };
        assert_eq!(icon_path(p, &m3), None);
    }

    /// A file held open in the old folder stops the rename on Windows: the extras are copied.
    #[cfg(windows)]
    #[test]
    fn meta_migration_copies_when_the_folder_is_busy() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path();
        let old = p.join("_state").join("justmodman");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("profile.json"), r#"{"emoji":"y"}"#).unwrap();
        let held = std::fs::File::open(old.join("profile.json")).unwrap();
        migrate_meta(p);
        drop(held);
        assert!(meta_dir(p).join("profile.json").is_file());
    }
