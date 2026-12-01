    use super::*;
    #[test]
    fn r2x_roundtrip() {
        let f = ExportFormat {
            profile_name: "My Profile".into(),
            mods: vec![ExportMod { name: "a-b".into(), version: Version::new(1, 2, 3), enabled: false }],
        };
        let y = f.to_yaml();
        let back = ExportFormat::parse(&y).unwrap();
        assert_eq!(back.profile_name, "My Profile");
        assert_eq!(back.mods, f.mods);
        let missing_enabled = "profileName: x\nmods:\n  - name: a-b\n    version:\n      major: 1\n      minor: 0\n      patch: 0\n";
        assert!(ExportFormat::parse(missing_enabled).unwrap().mods[0].enabled);
    }
    #[test]
    fn codes() {
        assert!(is_valid_code("018f1b9c-1234-4abc-9def-0123456789ab"));
        assert!(!is_valid_code("nope"));
    }

    #[test]
    fn our_connect_companions_stay_out_of_exports() {
        // a community no other test uses, as the index is shared by the whole process
        crate::tests::install_test_index();

        let tmp = tempfile::tempdir().unwrap();
        let profile = tmp.path().join("p");
        std::fs::create_dir_all(&profile).unwrap();
        let m = |name: &str| InstalledMod { manifest_version: 2, name: name.into(), version: Version::new(1, 0, 0), enabled: true, ..Default::default() };
        crate::manifest::write_mod_list(&profile, &[m("Author-Mod"), m("Kastrel-Test_Autoconnect")]).unwrap();
        let out = tmp.path().join("p.r2z");
        build_r2z(&profile, "P", &out).unwrap();
        let mut z = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
        let mut text = String::new();
        z.by_name("export.r2x").unwrap().read_to_string(&mut text).unwrap();
        let back = ExportFormat::parse(&text).unwrap();
        assert_eq!(back.mods.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), vec!["Author-Mod"]);
    }

    use crate::tests::{http_server, installed, Response};

    fn entries(zip_path: &Path) -> Vec<String> {
        let z = zip::ZipArchive::new(std::fs::File::open(zip_path).unwrap()).unwrap();
        let mut v: Vec<String> = z.file_names().map(String::from).collect();
        v.sort();
        v
    }

    fn read_entry(zip_path: &Path, name: &str) -> String {
        let mut z = zip::ZipArchive::new(std::fs::File::open(zip_path).unwrap()).unwrap();
        let mut s = String::new();
        z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
        s
    }

    #[test]
    fn parse_errors_and_number_forms() {
        assert_eq!(ExportFormat::parse("a: [").unwrap_err().message, "Failed to parse yaml contents.");
        assert_eq!(ExportFormat::parse("~").unwrap_err().message, "Failed to parse yaml contents.");
        assert_eq!(ExportFormat::parse("mods: []").unwrap_err().message, "Profile name is missing");
        assert_eq!(ExportFormat::parse("profileName: x\nmods: 5").unwrap_err().message, "The mod list is invalid");
        let f = ExportFormat::parse("profileName: x\nmods:\n  - name: a-b\n    enabled: nope\n    version: {major: '2', minor: x}\n  - {}\n").unwrap();
        assert_eq!(f.mods[0].version, Version::new(2, 0, 0));
        assert!(f.mods[0].enabled);
        assert_eq!(f.mods[0].dependency_string(), "a-b-2.0.0");
        assert_eq!(f.mods[1].name, "");
    }

    fn write(p: &Path, rel: &str, text: &str) {
        let f = p.join(rel);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, text).unwrap();
    }

    #[test]
    fn export_files_and_archive() {
        let recipes = crate::tests::install_test_recipes();
        assert!(recipes.recipes.iter().any(|r| r.config.is_some()));
        crate::tests::install_test_index();
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("prof");
        for f in [
            "BepInEx/config/a.cfg", "BepInEx/plugins/M/manifest.json", "BepInEx/plugins/M/settings.json", "BepInEx/plugins/M/x.dll",
            "dotnet/a.json", "_state/b.yml", "MelonLoader/c.cfg", "GDWeave/core/d.json", "GDWeave/mods/e.json", "GDWeave/configs/f.json",
            "mods.yml", "notes.txt",
        ] {
            write(&p, f, "x");
        }
        let mut list: Vec<String> = export_file_list(&p).iter().map(|f| fsutil::relative(&p, f).to_string_lossy().replace('\\', "/")).collect();
        list.sort();
        assert_eq!(list, vec!["BepInEx/plugins/M/settings.json", "GDWeave/configs/f.json", "notes.txt"]);

        // an empty profile cannot be exported
        let out = tmp.path().join("out").join("p.r2z");
        std::fs::write(p.join("mods.yml"), "[]").unwrap();
        assert_eq!(build_r2z(&p, "P", &out).unwrap_err().title, "Profile is empty");

        crate::manifest::write_mod_list(&p, &[installed("A-Mod", "1.0.0", &[])]).unwrap();
        write(&p, "BepInEx/config/KastrelTest.cfg", "[Connection]\nHost = my.server\nPort = 1234\nSlot = Me\nPassword = secret\n");
        // without Archipelago data the connection values leave empty
        let size = build_r2z(&p, "P", &out).unwrap();
        assert_eq!(size, std::fs::metadata(&out).unwrap().len());
        let e = entries(&out);
        assert!(e.contains(&"config/a.cfg".to_string()) && e.contains(&"export.r2x".to_string()) && e.contains(&"notes.txt".to_string()));
        let cfg = read_entry(&out, "config/KastrelTest.cfg");
        assert!(!cfg.contains("my.server") && !cfg.contains("secret"), "{cfg}");
        assert!(!e.contains(&crate::archipelago::SHARE_FILE.to_string()));

        // shared with the connection, without the password
        let ap = crate::archipelago::ApProfile { enabled: true, host: "real.host".into(), port: 38281, slot: "Me".into(), password: "pw".into(), ..Default::default() };
        crate::archipelago::save(&p, &ap).unwrap();
        let share = crate::archipelago::Share { password: false, role: crate::archipelago::Role::Join };
        build_r2z_with(&p, "P", &out, Some(share)).unwrap();
        let cfg = read_entry(&out, "config/KastrelTest.cfg");
        assert!(cfg.contains("real.host") && !cfg.contains("pw"), "{cfg}");
        let shared = read_entry(&out, crate::archipelago::SHARE_FILE);
        assert!(shared.contains("real.host") && shared.contains("\"join\""));
        // a config that holds nothing private is copied as it is
        write(&p, "BepInEx/config/KastrelTest.cfg", "[Other]\nx = 1\n");
        build_r2z(&p, "P", &out).unwrap();
        assert_eq!(read_entry(&out, "config/KastrelTest.cfg"), "[Other]\nx = 1\n");
        let part = |dest: &Path| PathBuf::from(format!("{}.part", dest.display()));
        assert!(!part(&out).exists(), "only the finished file is left");
        // an export that fails leaves nothing behind, and keeps what was there
        let taken = tmp.path().join("out").join("taken.r2z");
        std::fs::create_dir_all(taken.join("inside")).unwrap();
        assert!(build_r2z(&p, "P", &taken).is_err());
        assert!(taken.join("inside").is_dir() && !part(&taken).exists());
    }

    #[test]
    fn profile_codes_upload_and_download() {
        let r2z_bytes = crate::tests::zip_bytes(&[("export.r2x", b"profileName: Shared\nmods: []\n")]);
        let b64 = base64::engine::general_purpose::STANDARD.encode(&r2z_bytes);
        let b64_nopad = base64::engine::general_purpose::STANDARD_NO_PAD.encode(b"abcde");
        let uploads = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
        let up2 = uploads.clone();
        let srv = http_server(move |r| {
            let path = r.path.split('?').next().unwrap().to_string();
            match path.as_str() {
                "/create/" => {
                    up2.lock().unwrap().push(String::from_utf8_lossy(&r.body).to_string());
                    Response::ok(r#"{"key":"0000-code"}"#)
                }
                "/nokey/" => Response::ok("{}"),
                "/notjson/" => Response::ok("x"),
                "/get/good/" => Response::ok(format!("#r2modman\n{}\n", b64)),
                "/get/nopad/" => Response::ok(format!("#r2modman{b64_nopad}")),
                "/get/other/" => Response::ok("<html>"),
                "/get/badb64/" => Response::ok("#r2modman!!!!"),
                "/get/down/" => Response::status(503, ""),
                _ => Response::status(404, ""),
            }
        });
        let tmp = tempfile::tempdir().unwrap();
        let r2z = tmp.path().join("p.r2z");
        std::fs::write(&r2z, &r2z_bytes).unwrap();
        assert_eq!(upload_code_to(&r2z, &format!("{srv}/create/")).unwrap(), "0000-code");
        assert!(uploads.lock().unwrap()[0].starts_with("#r2modman\n"));
        assert_eq!(upload_code_to(&r2z, &format!("{srv}/nokey/")).unwrap_err().message, "No code returned");
        assert_eq!(upload_code_to(&r2z, &format!("{srv}/notjson/")).unwrap_err().title, "Failed to export profile");
        assert_eq!(upload_code_to(&r2z, &format!("{srv}/missing/")).unwrap_err().title, "Failed to export profile");
        let big = tmp.path().join("big.r2z");
        std::fs::File::create(&big).unwrap().set_len(MAX_CODE_SIZE + 1).unwrap();
        assert!(upload_code_to(&big, &format!("{srv}/create/")).unwrap_err().title.contains("too large"));

        let w = Duration::from_millis(1);
        let dest = tmp.path().join("import");
        let got = download_code_from(" good ", &dest, &format!("{srv}/get/"), w).unwrap();
        assert_eq!(read_profile_file(&got).unwrap().profile_name, "Shared");
        assert_eq!(std::fs::read(dest.join("import.r2z")).unwrap(), r2z_bytes);
        download_code_from("nopad", &dest, &format!("{srv}/get/"), w).unwrap();
        assert_eq!(std::fs::read(dest.join("import.r2z")).unwrap(), b"abcde");
        assert_eq!(download_code_from("other", &dest, &format!("{srv}/get/"), w).unwrap_err().title, "Invalid profile data");
        assert_eq!(download_code_from("badb64", &dest, &format!("{srv}/get/"), w).unwrap_err().title, "Invalid profile data");
        assert!(download_code_from("gone", &dest, &format!("{srv}/get/"), w).unwrap_err().message.contains("404"));
        let e = download_code_from("down", &dest, &format!("{srv}/get/"), w).unwrap_err();
        assert_eq!(e.title, "Failed to download the profile");
        assert!(e.solution.unwrap().contains("CDN"));
    }

    #[test]
    fn reading_and_extracting_profile_files() {
        let tmp = tempfile::tempdir().unwrap();
        let r2x = tmp.path().join("p.r2x");
        std::fs::write(&r2x, "profileName: Bare\nmods: []\n").unwrap();
        assert_eq!(read_profile_file(&r2x).unwrap().profile_name, "Bare");
        std::fs::write(&r2x, "  ").unwrap();
        assert_eq!(read_profile_file(&r2x).unwrap_err().message, "export.r2x is empty");
        let q = tmp.path().join("q");
        extract_configs(&r2x, &q).unwrap();
        assert!(!q.exists(), "nothing to extract from a bare r2x");
        let nozip = tmp.path().join("x.r2z");
        std::fs::write(&nozip, crate::tests::zip_bytes(&[("a.txt", b"x")])).unwrap();
        assert_eq!(read_profile_file(&nozip).unwrap_err().message, "The file does not contain export.r2x");
        assert!(read_meta(&nozip).is_none());
        assert!(read_meta(&tmp.path().join("missing.r2z")).is_none());
        assert!(extract_meta_file(&nozip, "x.png", &tmp.path().join("x.png")).is_none());

        let z = tmp.path().join("full.r2z");
        std::fs::write(
            &z,
            crate::tests::zip_bytes(&[
                ("export.r2x", b"profileName: F\nmods: []\n"),
                ("mods.yml", b"- evil"),
                ("dir/", b""),
                ("BepInEx/plugins/x.dll", b"MZ"),
                ("_state/kastrel-local/archipelago.json", b"{}"),
                ("config/a.cfg", b"cfg"),
                ("config\\b.cfg", b"cfg2"),
                ("../evil.cfg", b"no"),
                ("notes.txt", b"n"),
            ]),
        )
        .unwrap();
        extract_configs(&z, &q).unwrap();
        assert!(q.join("BepInEx/config/a.cfg").is_file() && q.join("notes.txt").is_file());
        assert!(q.join("BepInEx").join("config").join("b.cfg").is_file());
        assert!(!q.join("mods.yml").exists() && !q.join("export.r2x").exists() && !q.join("BepInEx/plugins/x.dll").exists());
        assert!(!q.join("_state").exists() && !tmp.path().join("evil.cfg").exists());

        let list = crate::thunderstore::PackageList::new(vec![crate::tests::package("A-Mod", &[("1.0.0", &[])], &[])], None, None);
        let fmt = ExportFormat::parse("profileName: F\nmods:\n  - {name: B-Gone, version: {major: 1, minor: 0, patch: 0}}\n  - {name: A-Mod, version: {major: 1, minor: 0, patch: 0}}\n").unwrap();
        let plan = plan_import(fmt, &list);
        assert_eq!(plan.known.len(), 1);
        assert_eq!(plan.unknown, vec!["B-Gone-1.0.0"]);
        assert_eq!(plan.format.profile_name, "F");
        assert_eq!(dependency_strings(&[installed("A-Mod", "1.0.0", &[]), installed("B-X", "2.0.0", &[])]), "A-Mod-1.0.0\nB-X-2.0.0");
    }
