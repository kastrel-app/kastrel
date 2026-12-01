    use super::*;

    #[test]
    fn strips_verbatim_prefix() {
        let bs = '\u{5c}';
        assert_eq!(VERBATIM.len(), 4);
        assert_eq!(strip_verbatim(Path::new(&format!("{VERBATIM}C:{bs}a{bs}b.dll"))), PathBuf::from(format!("C:{bs}a{bs}b.dll")));
        assert_eq!(strip_verbatim(Path::new(&format!("{VERBATIM}UNC{bs}srv{bs}share{bs}x"))), PathBuf::from(format!("{bs}{bs}srv{bs}share{bs}x")));
        assert_eq!(strip_verbatim(Path::new(r"C:\plain")), PathBuf::from(r"C:\plain"));
    }

    #[test]
    fn resolves_existing_and_keeps_missing() {
        let dir = std::env::temp_dir();
        let r = real_path(&dir);
        assert!(r.exists());
        assert!(!r.to_string_lossy().starts_with(VERBATIM));
        if cfg!(windows) {
            assert!(std::fs::canonicalize(&dir).unwrap().to_string_lossy().starts_with(VERBATIM), "canonicalize yields verbatim paths on Windows");
        }
        let missing = dir.join("kastrel-definitely-missing-xyz").join("a.dll");
        assert_eq!(real_path(&missing), missing);
    }

    #[test]
    fn file_helpers() {
        let tmp = tempfile::tempdir().unwrap();
        let t = tmp.path();
        ensure_dir(&t.join("a/b")).unwrap();
        std::fs::write(t.join("a/b/f.txt"), "12345").unwrap();
        std::fs::write(t.join("a/G.TXT"), "1").unwrap();
        copy_file_or_folder(&t.join("a"), &t.join("c")).unwrap();
        copy_file_or_folder(&t.join("a/G.TXT"), &t.join("d/g.txt")).unwrap();
        assert!(t.join("c/b/f.txt").is_file() && t.join("d/g.txt").is_file());
        assert!(copy_folder(&t.join("missing"), &t.join("e")).is_err());
        assert_eq!(recursive_files(&t.join("c")).len(), 2);
        assert!(children(&t.join("missing")).is_empty());
        assert_eq!(find_child_ci(&t.join("a"), "g.txt"), Some(t.join("a").join("G.TXT")));
        assert_eq!(find_child_ci(&t.join("a"), "nope"), None);
        assert_eq!(file_name(Path::new("/")), "");
        assert_eq!(relative(Path::new("/x"), Path::new("/y/z")), PathBuf::from("/y/z"));
        assert_eq!(dir_size(&t.join("a")), 6);
        remove_file_if_exists(&t.join("d/g.txt")).unwrap();
        remove_file_if_exists(&t.join("d/g.txt")).unwrap();
        remove_file_if_exists(&t.join("a")).unwrap(); // a folder is no file
        assert!(t.join("a").is_dir());
        remove_dir_if_exists(&t.join("c")).unwrap();
        remove_dir_if_exists(&t.join("c")).unwrap();
        assert!(!t.join("c").exists());
        // a file in the way of a folder
        std::fs::write(t.join("blocker"), "").unwrap();
        assert!(ensure_dir(&t.join("blocker/x")).is_err());
        assert!(copy_file(&t.join("a/G.TXT"), &t.join("blocker/x/y")).is_err());
    }

    #[test]
    fn archive_entries_stay_inside() {
        let base = Path::new("/base");
        assert_eq!(safe_join(base, "a/./b\\c"), Some(base.join("a").join("b").join("c")));
        assert_eq!(safe_join(base, "../x"), None);
        assert_eq!(safe_join(base, "C:/x"), None);
        assert_eq!(safe_join(base, "/"), None);
        let tmp = tempfile::tempdir().unwrap();
        let z = tmp.path().join("x.zip");
        std::fs::write(&z, crate::tests::zip_bytes(&[("dir/", b""), ("dir\\sub\\f.txt", b"f"), ("../evil.txt", b"e"), ("top.txt", b"t")])).unwrap();
        let out = tmp.path().join("out");
        extract_zip(&z, &out).unwrap();
        assert!(out.join("dir").is_dir() && out.join("dir/sub/f.txt").is_file() && out.join("top.txt").is_file());
        assert!(!tmp.path().join("evil.txt").exists());
        assert!(extract_zip(&tmp.path().join("missing.zip"), &out).is_err());
        std::fs::write(&z, "not a zip").unwrap();
        assert!(extract_zip(&z, &out).is_err());
    }

    #[test]
    fn sizes_and_commands() {
        assert_eq!(human_size(5), "5 B");
        assert_eq!(human_size(2048), "2.0 KB");
        assert_eq!(human_size(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(human_size(u64::MAX), "16777216.0 TB");
        let args = |c: &std::process::Command| c.get_args().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>();
        let program = |c: &std::process::Command| c.get_program().to_string_lossy().into_owned();
        let opener = if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        // a folder: opened by the system's own file manager
        let o = open_path_command(Path::new("/x"));
        assert_eq!((program(&o), args(&o)), (opener.to_string(), vec!["/x".to_string()]));
        // a file: shown selected in it (Linux file managers have no common way: its folder)
        let r = reveal_command(Path::new("/x/f.txt")).unwrap();
        let want: Vec<String> = if cfg!(windows) {
            vec![format!("/select,{}", Path::new("/x/f.txt").display())]
        } else if cfg!(target_os = "macos") {
            vec!["-R".into(), "/x/f.txt".into()]
        } else {
            vec!["/x".into()]
        };
        assert_eq!(args(&r), want);
        assert_eq!(program(&r), opener);
        // a link: handed to the system, which picks the program (browser, Steam, ...)
        let u = open_url_command("steam://validate/1");
        if cfg!(windows) {
            assert_eq!((program(&u), args(&u)), ("cmd".to_string(), vec!["/C".to_string(), "start".into(), "".into(), "steam://validate/1".into()]));
        } else {
            assert_eq!((program(&u), args(&u)), (opener.to_string(), vec!["steam://validate/1".to_string()]));
        }
    }
