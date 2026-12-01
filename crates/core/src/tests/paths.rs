    use super::*;

    #[test]
    fn moves_old_app_folder_and_rebases_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let old = tmp.path().join("JustModMan");
        let new = tmp.path().join("Kastrel");
        std::fs::create_dir_all(old.join("data").join("REPO").join("profiles").join("Default")).unwrap();
        let mut s = crate::settings::GlobalSettings::default();
        s.data_directory = old.join("data").display().to_string();
        s.game_storage.insert("REPO".into(), old.join("data").join("REPO").display().to_string());
        s.game_storage.insert("PEAK".into(), r"D:\JustModMan\PEAK".into());
        s.save(&old).unwrap();

        assert!(migrate_app_dir(&old, &new).unwrap());
        assert!(!old.exists());
        assert!(new.join("data").join("REPO").join("profiles").join("Default").is_dir());
        let s2 = crate::settings::GlobalSettings::load(&new);
        assert_eq!(s2.data_directory, new.join("data").display().to_string());
        assert_eq!(s2.game_storage["REPO"], new.join("data").join("REPO").display().to_string());
        assert_eq!(s2.game_storage["PEAK"], r"D:\JustModMan\PEAK", "other drives stay untouched");

        // second start: nothing to do
        assert!(!migrate_app_dir(&old, &new).unwrap());
    }

    #[test]
    fn keeps_existing_new_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let old = tmp.path().join("JustModMan");
        let new = tmp.path().join("Kastrel");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        assert!(!migrate_app_dir(&old, &new).unwrap());
        assert!(old.exists());
        // no old folder: nothing to do
        assert!(!migrate_app_dir(&tmp.path().join("none"), &tmp.path().join("new2")).unwrap());
    }

    /// A file held open inside the old folder stops the rename on Windows: the folder is copied.
    #[cfg(windows)]
    #[test]
    fn copies_when_the_folder_cannot_be_renamed() {
        let tmp = tempfile::tempdir().unwrap();
        let old = tmp.path().join("JustModMan");
        let new = tmp.path().join("Kastrel");
        std::fs::create_dir_all(old.join("data")).unwrap();
        std::fs::write(old.join("data/x.txt"), "x").unwrap();
        let held = std::fs::File::open(old.join("data/x.txt")).unwrap();
        assert!(migrate_app_dir(&old, &new).unwrap());
        drop(held);
        assert!(new.join("data/x.txt").is_file());
        assert!(old.join("data/x.txt").is_file(), "the old folder stays as it is");
    }

    #[test]
    fn layout() {
        let tmp = tempfile::tempdir().unwrap();
        let mut p = Paths::new(tmp.path().join("root"), tmp.path().join("app"));
        assert!(p.root.is_dir() && p.app_dir.is_dir());
        assert_eq!(p.mod_root("G"), tmp.path().join("root").join("G"));
        p.game_roots.insert("G".into(), tmp.path().join("elsewhere"));
        assert_eq!(p.mod_root("G"), tmp.path().join("elsewhere"));
        assert_eq!(p.profiles_dir("G"), tmp.path().join("elsewhere").join("profiles"));
        assert_eq!(p.profile_dir("G", "P"), tmp.path().join("elsewhere").join("profiles").join("P"));
        assert_eq!(p.exports_dir("G"), tmp.path().join("elsewhere").join("exports"));
        assert_eq!(p.import_cache(), tmp.path().join("root").join("_import_cache"));
        let app = tmp.path().join("app");
        assert_eq!(p.ecosystem_cache(), app.join("latest-ecosystem-schema.json"));
        assert_eq!(p.settings_file(), app.join("settings.json"));
        assert_eq!(p.game_settings_dir(), app.join("games"));
        assert_eq!(p.package_db_dir(), app.join("packages"));
        assert_eq!(p.image_cache(), app.join("image-cache"));
        assert_eq!(p.trash_dir(), app.join("trash"));
        assert_eq!(p.archipelago_recipes(), app.join("archipelago").join("recipes.json"));
        assert_eq!(p.archipelago_connect(), app.join("archipelago").join("connect"));
        assert_eq!(p.archipelago_packages(), app.join("archipelago").join("datapackage"));
        assert_eq!(p.log_file(), app.join("log.txt"));
        assert_eq!(Paths::suggested_root_on(Path::new("D:\\"), "G"), Path::new("D:\\").join("Kastrel").join("G"));
        // only computed, nothing is created or moved
        assert!(Paths::default_app_dir().ends_with("Kastrel") || std::env::var_os("KASTREL_APP_DIR").is_some());
        assert!(Paths::legacy_app_dir().ends_with("JustModMan"));
        assert!(Paths::r2modman_dir().ends_with("r2modmanPlus-local"));
        assert_eq!(mask_user(Path::new(r"C:\Users\bob\x")), r"C:\Users\***\x");
        assert_eq!(mask_user(Path::new(r"D:\Games")), r"D:\Games");
    }
