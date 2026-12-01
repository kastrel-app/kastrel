    use super::*;
    use std::io::Write;

    fn release_json(tag: &str, assets: &[&str]) -> String {
        let assets: Vec<String> = assets.iter().map(|a| format!(r#"{{"name":"{a}","browser_download_url":"https://example.invalid/{a}"}}"#)).collect();
        format!(r#"{{"tag_name":"{tag}","body":"notes","html_url":"https://example.invalid/r","draft":false,"prerelease":false,"assets":[{}]}}"#, assets.join(","))
    }

    #[test]
    fn newer_release_with_asset() {
        let json = release_json("v0.2.0", &["kastrel-windows-x86_64.zip", CHECKSUMS]);
        let r = parse_release(&json, Version::new(0, 1, 0), "kastrel-windows-x86_64.zip").unwrap().unwrap();
        assert_eq!(r.version, Version::new(0, 2, 0));
        assert_eq!(r.asset_url, "https://example.invalid/kastrel-windows-x86_64.zip");
        assert_eq!(r.checksums_url.as_deref(), Some("https://example.invalid/SHA256SUMS.txt"));
    }

    #[test]
    fn same_or_older_or_missing_asset_is_no_update() {
        let json = release_json("v0.1.0", &["kastrel-windows-x86_64.zip"]);
        assert_eq!(parse_release(&json, Version::new(0, 1, 0), "kastrel-windows-x86_64.zip").unwrap(), None);
        let json = release_json("v0.0.9", &["kastrel-windows-x86_64.zip"]);
        assert_eq!(parse_release(&json, Version::new(0, 1, 0), "kastrel-windows-x86_64.zip").unwrap(), None);
        let json = release_json("v9.0.0", &["kastrel-linux-x86_64.tar.gz"]);
        assert_eq!(parse_release(&json, Version::new(0, 1, 0), "kastrel-windows-x86_64.zip").unwrap(), None);
        let pre = release_json("v9.0.0", &["kastrel-windows-x86_64.zip"]).replace(r#""prerelease":false"#, r#""prerelease":true"#);
        assert_eq!(parse_release(&pre, Version::new(0, 1, 0), "kastrel-windows-x86_64.zip").unwrap(), None);
    }

    #[test]
    fn checksum_verification() {
        let data = b"kastrel";
        let sums = format!("{}  other.zip\n{}  kastrel-windows-x86_64.zip\n", "0".repeat(64), sha256_hex(data));
        assert!(verify(data, &sums, "kastrel-windows-x86_64.zip").is_ok());
        assert!(verify(b"tampered", &sums, "kastrel-windows-x86_64.zip").is_err());
        assert!(verify(data, &sums, "missing.zip").is_err());
        // `sha256sum --binary` style
        let star = format!("{} *kastrel-windows-x86_64.zip\n", sha256_hex(data));
        assert!(verify(data, &star, "kastrel-windows-x86_64.zip").is_ok());
    }

    #[test]
    fn extracts_exe_from_zip_and_tar() {
        let want = exe_in_archive();
        let mut zip_bytes = Vec::new();
        {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(&mut zip_bytes));
            let o = zip::write::SimpleFileOptions::default();
            z.start_file("README.txt", o).unwrap();
            z.write_all(b"readme").unwrap();
            z.start_file(want, o).unwrap();
            z.write_all(b"binary").unwrap();
            z.finish().unwrap();
        }
        assert_eq!(extract_exe(&zip_bytes, "x.zip").unwrap(), b"binary");

        let mut tgz = Vec::new();
        {
            let gz = flate2::write::GzEncoder::new(&mut tgz, flate2::Compression::fast());
            let mut t = tar::Builder::new(gz);
            let mut h = tar::Header::new_gnu();
            h.set_size(6);
            h.set_mode(0o755);
            h.set_cksum();
            t.append_data(&mut h, want, &b"binary"[..]).unwrap();
            t.into_inner().unwrap().finish().unwrap();
        }
        assert_eq!(extract_exe(&tgz, "x.tar.gz").unwrap(), b"binary");
        assert!(extract_exe(&zip_bytes[..10], "x.zip").is_err());
    }

    #[test]
    fn replaces_exe_and_cleans_up() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join(if cfg!(windows) { "Kastrel.exe" } else { "Kastrel" });
        std::fs::write(&exe, b"old").unwrap();
        replace_exe(&exe, b"new").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert!(!exe.with_extension("new").exists());
        if cfg!(windows) {
            assert_eq!(std::fs::read(exe.with_extension("old")).unwrap(), b"old");
        }
        std::fs::write(exe.with_extension("new"), b"x").unwrap();
        cleanup_at(&exe);
        assert!(!exe.with_extension("old").exists() && !exe.with_extension("new").exists());
        // nothing to replace
        assert!(replace_exe(&tmp.path().join("missing").join("Kastrel.exe"), b"x").is_err());
    }

    use crate::tests::{http_server, Response};

    fn exe_zip(content: &[u8]) -> Vec<u8> {
        crate::tests::zip_bytes(&[("Kastrel/", b""), ("Kastrel/readme.txt", b"r"), (&format!("Kastrel/{}", exe_in_archive()), content)])
    }

    /// The release archive this system downloads, as release.yml names it.
    const ASSET_HERE: &str = if cfg!(windows) {
        "kastrel-windows-x86_64.zip"
    } else if cfg!(target_os = "macos") {
        "kastrel-macos-universal.tar.gz"
    } else {
        "kastrel-linux-x86_64.tar.gz"
    };

    /// A release archive for this system holding `exe` where release.yml puts the executable.
    fn archive_here(exe: &[u8]) -> Vec<u8> {
        if ASSET_HERE.ends_with(".zip") {
            exe_zip(exe)
        } else {
            tgz(&[("readme.txt", &b"r"[..]), (exe_in_archive(), exe)])
        }
    }

    #[test]
    fn platform_names_and_restart_command() {
        assert_eq!(asset_name(), Some(ASSET_HERE));
        assert_eq!(exe_in_archive(), if cfg!(windows) { "Kastrel.exe" } else if cfg!(target_os = "macos") { "Kastrel.app/Contents/MacOS/Kastrel" } else { "Kastrel" });
        let _ = repo();
        let c = restart_command().unwrap();
        assert_eq!(c.get_args().collect::<Vec<_>>(), vec![AFTER_UPDATE_ARG]);
        #[cfg(windows)]
        {
            let tmp = tempfile::tempdir().unwrap();
            assert!(installed_dir(&tmp.path().join("Kastrel.exe")).is_none(), "a portable copy");
        }
        // macOS swaps the whole bundle, elsewhere the executable alone
        let bundle = app_bundle(Path::new("/Applications/Kastrel.app/Contents/MacOS/Kastrel"));
        assert_eq!(bundle, cfg!(target_os = "macos").then(|| std::path::PathBuf::from("/Applications/Kastrel.app")));
        assert_eq!(app_bundle(Path::new("/opt/kastrel/Kastrel")), None);
    }

    #[test]
    fn release_parsing_errors() {
        assert!(parse_release("{", Version::new(0, 1, 0), "x").is_err());
        let draft = release_json("v9.0.0", &["a"]).replace(r#""draft":false"#, r#""draft":true"#);
        assert_eq!(parse_release(&draft, Version::new(0, 1, 0), "a").unwrap(), None);
        let no_body = r#"{"tag_name":"V2.0.0","html_url":"h","assets":[{"name":"a","browser_download_url":"u"}]}"#;
        let r = parse_release(no_body, Version::new(0, 1, 0), "a").unwrap().unwrap();
        assert_eq!((r.notes.as_str(), r.checksums_url), ("", None));
        // archives without the executable
        let z = crate::tests::zip_bytes(&[("other.txt", b"x")]);
        assert_eq!(extract_exe(&z, "x.zip").unwrap_err().message, format!("{} was not found in x.zip.", exe_in_archive()));
        let mut tgz = Vec::new();
        {
            let gz = flate2::write::GzEncoder::new(&mut tgz, flate2::Compression::fast());
            let mut t = tar::Builder::new(gz);
            let mut h = tar::Header::new_gnu();
            h.set_size(1);
            h.set_cksum();
            t.append_data(&mut h, "other", &b"x"[..]).unwrap();
            t.into_inner().unwrap().finish().unwrap();
        }
        assert!(extract_exe(&tgz, "x.tar.gz").is_err());
        assert!(extract_exe(b"not gzip", "x.tar.gz").is_err());
    }

    #[test]
    fn checks_github() {
        let srv = http_server(|r| match r.path.as_str() {
            "/repos/o/new/releases/latest" => {
                assert_eq!(r.header("accept"), Some("application/vnd.github+json"));
                Response::ok(release_json("v99.0.0", &[ASSET_HERE, CHECKSUMS]))
            }
            "/repos/o/broken/releases/latest" => Response::ok("{"),
            "/repos/o/down/releases/latest" => Response::status(500, "x"),
            _ => Response::status(404, ""),
        });
        let r = check_at(&srv, "o/new", Version::new(0, 1, 0)).unwrap().unwrap();
        assert_eq!(r.tag, "v99.0.0");
        assert_eq!(check_at(&srv, "o/none", Version::new(0, 1, 0)).unwrap(), None);
        assert!(check_at(&srv, "o/broken", Version::new(0, 1, 0)).is_err());
        assert_eq!(check_at(&srv, "o/down", Version::new(0, 1, 0)).unwrap_err().title, "Update check failed: latest release");
    }

    #[test]
    fn installs_a_verified_release() {
        let good = archive_here(b"new exe");
        let sums = format!("{}  {ASSET_HERE}\n", sha256_hex(&good));
        let g2 = good.clone();
        let srv = http_server(move |r| match r.path.as_str() {
            "/good.zip" => Response::ok(g2.clone()),
            "/bad.zip" => Response::ok(b"tampered".to_vec()),
            "/sums" => Response::ok(sums.clone()),
            _ => Response::status(404, ""),
        });
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join(if cfg!(windows) { "Kastrel.exe" } else { "Kastrel" });
        std::fs::write(&exe, b"old exe").unwrap();
        let rel = |asset: &str, sums: Option<&str>| Release {
            version: Version::new(9, 0, 0),
            tag: "v9.0.0".into(),
            notes: String::new(),
            page: String::new(),
            asset_url: format!("{srv}{asset}"),
            checksums_url: sums.map(|s| format!("{srv}{s}")),
        };
        let mut seen = vec![];
        install_to(&rel("/good.zip", Some("/sums")), &exe, |d, t| seen.push((d, t))).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new exe");
        assert_eq!(seen.last().unwrap(), &(good.len() as u64, good.len() as u64));
        assert!(install_to(&rel("/good.zip", None), &exe, |_, _| {}).unwrap_err().message.contains(CHECKSUMS));
        assert_eq!(install_to(&rel("/gone.zip", Some("/sums")), &exe, |_, _| {}).unwrap_err().title, "Update check failed: download");
        assert_eq!(install_to(&rel("/good.zip", Some("/nosums")), &exe, |_, _| {}).unwrap_err().title, "Update check failed: checksums");
        assert!(install_to(&rel("/bad.zip", Some("/sums")), &exe, |_, _| {}).unwrap_err().message.contains("checksum mismatch"));
    }

    fn tgz(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let gz = flate2::write::GzEncoder::new(&mut out, flate2::Compression::fast());
            let mut t = tar::Builder::new(gz);
            for (name, data) in entries {
                let mut h = tar::Header::new_gnu();
                h.set_size(data.len() as u64);
                h.set_mode(0o755);
                h.set_cksum();
                t.append_data(&mut h, name, *data).unwrap();
            }
            t.into_inner().unwrap().finish().unwrap();
        }
        out
    }

    #[test]
    fn swaps_app_bundles() {
        let tmp = tempfile::tempdir().unwrap();
        let bundle = tmp.path().join("Kastrel.app");
        std::fs::create_dir_all(bundle.join("Contents")).unwrap();
        std::fs::write(bundle.join("Contents/old"), b"o").unwrap();
        let archive = tgz(&[("Kastrel.app/Contents/MacOS/Kastrel", b"new")]);
        replace_bundle(&bundle, &archive).unwrap();
        assert_eq!(std::fs::read(bundle.join("Contents/MacOS/Kastrel")).unwrap(), b"new");
        assert!(bundle_backup(&bundle).join("Contents/old").exists());
        assert!(!tmp.path().join(".kastrel-update").exists());
        let wrong = tgz(&[("Other.app/x", b"x")]);
        assert!(replace_bundle(&bundle, &wrong).unwrap_err().message.contains("Kastrel.app was not found"));
        assert!(replace_bundle(Path::new("/"), &archive).is_err());
        // the old bundle cannot be moved aside
        assert!(replace_bundle(&tmp.path().join("Missing.app"), &archive).is_err());
    }
