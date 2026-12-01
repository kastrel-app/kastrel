    use super::*;
    #[test]
    fn extras_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("prof");
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join("mods.yml"), "- manifestVersion: 1\n  name: a-b\n  versionNumber:\n    major: 1\n    minor: 0\n    patch: 0\n  enabled: true\n").unwrap();
        let meta = crate::profile::ProfileMeta { emoji: Some("🎮".into()), banner: Some("banner-1.jpg".into()), ..Default::default() };
        std::fs::create_dir_all(crate::profile::meta_dir(&p)).unwrap();
        std::fs::write(crate::profile::meta_dir(&p).join("banner-1.jpg"), b"jpg").unwrap();
        crate::profile::save_meta(&p, &meta).unwrap();
        let out = tmp.path().join("x.r2z");
        build_r2z(&p, "prof", &out).unwrap();
        assert_eq!(read_meta(&out), Some(meta));
        let q = tmp.path().join("imported");
        std::fs::create_dir_all(&q).unwrap();
        extract_configs(&out, &q).unwrap();
        let m2 = crate::profile::load_meta(&q);
        assert_eq!(m2.emoji.as_deref(), Some("🎮"));
        assert!(crate::profile::banner_path(&q, &m2).is_some());
    }

    /// Codes and files shared by versions named "JustModMan" keep their extras.
    #[test]
    fn legacy_extras_are_read_and_migrated() {
        use std::io::Write;
        let tmp = tempfile::tempdir().unwrap();
        let out = tmp.path().join("old.r2z");
        let mut zw = zip::ZipWriter::new(std::fs::File::create(&out).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        zw.start_file("export.r2x", opts).unwrap();
        zw.write_all(b"profileName: old\nmods: []\n").unwrap();
        zw.start_file("_state/justmodman/profile.json", opts).unwrap();
        zw.write_all(br#"{"emoji":"x","banner":"banner-1.jpg"}"#).unwrap();
        zw.start_file("_state/justmodman/banner-1.jpg", opts).unwrap();
        zw.write_all(b"jpg").unwrap();
        zw.finish().unwrap();

        let meta = read_meta(&out).expect("legacy extras found");
        assert_eq!(meta.banner.as_deref(), Some("banner-1.jpg"));
        let preview = tmp.path().join("prev.jpg");
        assert!(extract_meta_file(&out, "banner-1.jpg", &preview).is_some());

        let q = tmp.path().join("imported");
        std::fs::create_dir_all(&q).unwrap();
        extract_configs(&out, &q).unwrap();
        let m2 = crate::profile::load_meta(&q);
        assert_eq!(m2.banner.as_deref(), Some("banner-1.jpg"));
        assert!(crate::profile::banner_path(&q, &m2).is_some());
        assert!(crate::profile::meta_dir(&q).is_dir());
        assert!(!q.join("_state").join("justmodman").exists(), "legacy folder moved");
    }
