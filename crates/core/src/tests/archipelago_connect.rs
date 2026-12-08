    use super::*;

    const INDEX: &str = r#"{
  "format": 1,
  "games": {
    "lethal-company": {
      "archipelagoGame": "Lethal Company",
      "mod": "APLC-APLC",
      "hostOnly": true,
      "modVersion": "0.8.0",
      "companions": [
        { "source": "kastrel", "name": "Kastrel-APLC_Autoconnect", "version": "1.0.0", "url": "https://example.org/a.zip", "sha256": "00", "modVersion": "0.8.0" },
        { "source": "thunderstore", "package": "Someone-Other" }
      ]
    }
  }
}"#;

    fn key() -> ring::signature::Ed25519KeyPair {
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap()
    }

    #[test]
    fn only_signed_bytes_count() {
        use ring::signature::KeyPair;
        let k = key();
        let pk: [u8; 32] = k.public_key().as_ref().try_into().unwrap();
        let sig = k.sign(INDEX.as_bytes());
        assert!(verify(&pk, INDEX.as_bytes(), sig.as_ref()));
        let changed = INDEX.replace("APLC-APLC", "Evil-Mod");
        assert!(!verify(&pk, changed.as_bytes(), sig.as_ref()));
        assert!(!verify(&pk, INDEX.as_bytes(), &sig.as_ref()[..63]));
        // signed by another key than the one Kastrel trusts
        assert!(Index::parse_signed(INDEX.as_bytes(), sig.as_ref()).is_err());
    }

    #[test]
    fn index_format() {
        let i: Index = serde_json::from_str(INDEX).unwrap();
        let e = &i.games["lethal-company"];
        assert_eq!(e.mod_name, "APLC-APLC");
        assert!(e.host_only);
        assert_eq!(e.companion_names(), vec!["Kastrel-APLC_Autoconnect".to_string(), "Someone-Other".to_string()]);
        assert!(matches!(&e.companions[0], Companion::Kastrel(p) if p.version == "1.0.0"));
        assert!(!e.untested, "without the field the game is confirmed");
    }

    #[test]
    fn untested_games_are_marked() {
        let text = INDEX.replace("\"hostOnly\": true,", "\"hostOnly\": true,\n      \"untested\": true,");
        let i: Index = serde_json::from_str(&text).unwrap();
        let e = &i.games["lethal-company"];
        assert!(e.untested);
        assert!(e.host_only && e.mod_name == "APLC-APLC", "the other fields read as before");
        // round trip keeps it, and a confirmed game leaves the field out
        let back: Index = serde_json::from_str(&serde_json::to_string(&i).unwrap()).unwrap();
        assert_eq!(back, i);
        let confirmed: Index = serde_json::from_str(INDEX).unwrap();
        let json = serde_json::to_string(&confirmed).unwrap();
        assert!(!json.contains("untested"));
        assert_eq!(serde_json::from_str::<Index>(&json).unwrap(), confirmed);
        // the signature is over the bytes, the field changes nothing about that
        use ring::signature::KeyPair;
        let k = key();
        let pk: [u8; 32] = k.public_key().as_ref().try_into().unwrap();
        let sig = k.sign(text.as_bytes());
        assert_eq!(Index::parse_signed_with(&pk, text.as_bytes(), sig.as_ref()).unwrap(), i);
    }

    #[test]
    fn connect_file_has_no_password_through_the_proxy() {
        let tmp = tempfile::tempdir().unwrap();
        let ap = ApProfile { host: "127.0.0.1".into(), port: 38281, slot: "Player One".into(), password: String::new(), role: Role::Host, ..Default::default() };
        write_connect_file(tmp.path(), &ap, &ap, "Lethal Company").unwrap();
        assert!(!fs::read_to_string(connect_file(tmp.path())).unwrap().contains("serverHost"), "no proxy, no second address");
        let text = fs::read_to_string(connect_file(tmp.path())).unwrap();
        assert!(!text.contains("password"));
        let f: ConnectFile = serde_json::from_str(&text).unwrap();
        assert_eq!((f.protocol, f.port, f.slot.as_str(), f.game.as_str(), f.role), (1, 38281, "Player One", "Lethal Company", Role::Host));
        assert!(text.contains("\"role\": \"host\""));
        remove_connect_file(tmp.path()).unwrap();
        assert!(!connect_file(tmp.path()).exists());
    }

    #[test]
    fn package_names_stay_inside_the_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let bad = Package { name: "../evil".into(), version: "1.0.0".into(), url: "https://x/y.zip".into(), ..Default::default() };
        assert!(fetch(&bad, tmp.path()).is_err());
        let plain = Package { name: "Kastrel-A".into(), version: "1.0.0".into(), url: "http://x/y.zip".into(), ..Default::default() };
        assert!(fetch(&plain, tmp.path()).is_err());
    }

    /// Against the real release: `cargo test -p kastrel-core published_index -- --ignored`
    #[test]
    #[ignore]
    fn published_index_and_packages() {
        let tmp = tempfile::tempdir().unwrap();
        let index = Index::update(tmp.path()).unwrap().expect("a fresh folder takes the index");
        assert!(Index::load(tmp.path()).is_some());
        assert!(Index::update(tmp.path()).unwrap().is_none(), "unchanged index is not reported again");
        for entry in index.games.values() {
            for c in &entry.companions {
                if let Companion::Kastrel(p) = c {
                    assert!(fetch(p, tmp.path()).unwrap().is_file());
                }
            }
        }
    }

    /// The real adapter package installs like a mod: `cargo test -p kastrel-core companion_installs -- --ignored`
    #[test]
    #[ignore]
    fn companion_installs_into_a_profile() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = crate::paths::Paths::new(tmp.path().join("root"), tmp.path().join("app"));
        let eco = crate::ecosystem::Ecosystem::bundled();
        let game = eco.game("LethalCompany").expect("bundled game");
        let ctx = crate::install::Ctx::new(&paths, &eco, &game, "Default");
        fs::create_dir_all(&ctx.profile).unwrap();
        let index = Index::update(&tmp.path().join("connect")).unwrap().unwrap();
        let Companion::Kastrel(pkg) = &index.entry_for(&game).expect("lethal-company entry").companions[0] else { panic!() };
        let zip = fetch(pkg, &tmp.path().join("connect")).unwrap();
        let mods = crate::local_import::import(&ctx, &zip, &crate::local_import::inspect(&zip)).unwrap();
        let m = mods.iter().find(|m| m.name == pkg.name).expect("installed under the package name");
        assert_eq!(m.version.to_string(), pkg.version);
        let dll = walkdir::WalkDir::new(ctx.profile.join("BepInEx")).into_iter().filter_map(|e| e.ok()).find(|e| e.file_name() == "Kastrel.APLC_Autoconnect.dll");
        let dll = dll.expect("adapter DLL in the profile");
        println!("installed at {}", dll.path().strip_prefix(&ctx.profile).unwrap().display());
        assert!(dll.path().starts_with(ctx.profile.join("BepInEx").join("plugins")));
    }

    #[test]
    fn a_cached_package_with_the_right_sum_is_used() {
        let tmp = tempfile::tempdir().unwrap();
        let body = b"zip bytes";
        let pkg = Package { name: "Kastrel-A".into(), version: "1.0.0".into(), url: "https://unreachable.invalid/a.zip".into(), sha256: sha256_hex(body), ..Default::default() };
        fs::create_dir_all(tmp.path().join("packages")).unwrap();
        fs::write(tmp.path().join("packages/Kastrel-A-1.0.0.zip"), body).unwrap();
        assert!(fetch(&pkg, tmp.path()).is_ok());
    }

    use crate::tests::{http_server, Response};

    #[test]
    fn downloads_signed_indexes() {
        use ring::signature::KeyPair;
        let k = key();
        let pk: [u8; 32] = k.public_key().as_ref().try_into().unwrap();
        let sig = k.sign(INDEX.as_bytes()).as_ref().to_vec();
        let v2 = INDEX.replace("\"format\": 1", "\"format\": 2");
        let sig2 = k.sign(v2.as_bytes()).as_ref().to_vec();
        let srv = http_server(move |r| match r.path.as_str() {
            "/ok/index.json" => Response::ok(INDEX),
            "/ok/index.json.sig" => Response::ok(sig.clone()),
            "/v2/index.json" => Response::ok(v2.clone()),
            "/v2/index.json.sig" => Response::ok(sig2.clone()),
            "/badsig/index.json" => Response::ok(INDEX),
            "/badsig/index.json.sig" => Response::ok(vec![0u8; 64]),
            "/bigsig/index.json" => Response::ok(INDEX),
            "/bigsig/index.json.sig" => Response::ok(vec![0u8; 2000]),
            "/notjson/index.json" => Response::ok("[1, 2"),
            _ => Response::status(404, ""),
        });
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("connect");
        assert!(Index::load_with(&pk, &dir).is_none());
        let i = Index::update_with(&pk, &dir, &format!("{srv}/ok")).unwrap().unwrap();
        assert!(i.games.contains_key("lethal-company"));
        assert_eq!(Index::load_with(&pk, &dir), Some(i.clone()));
        assert!(Index::load(&dir).is_none(), "not signed with the real key");
        assert!(Index::update_with(&pk, &dir, &format!("{srv}/ok")).unwrap().is_none(), "unchanged");
        let e = Index::update_with(&pk, &dir, &format!("{srv}/v2")).unwrap_err();
        assert!(e.message.contains("format 2"));
        assert!(Index::update_with(&pk, &dir, &format!("{srv}/badsig")).unwrap_err().message.contains("no valid signature"));
        assert!(Index::update_with(&pk, &dir, &format!("{srv}/bigsig")).unwrap_err().message.contains("larger than expected"));
        assert!(Index::update_with(&pk, &dir, &format!("{srv}/gone")).is_err());
        assert!(Index::update_from(&dir, &format!("{srv}/ok")).is_err(), "the real key does not accept it");
        // a signed file that is no index
        let bad = b"[1, 2".to_vec();
        let bad_sig = k.sign(&bad);
        assert!(Index::parse_signed_with(&pk, &bad, bad_sig.as_ref()).is_err());

        // the index in use
        crate::tests::install_test_index();
        let names = Index::current().kastrel_package_names();
        assert!(names.contains("Kastrel-Test_Autoconnect"));
        let mut g = crate::tests::game("bepinex");
        g.identifier = "connect-test-only".into();
        assert!(Index::current().entry_for(&g).unwrap().host_only);
    }

    #[test]
    fn packages_are_checked_before_they_are_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let body = b"zip bytes".to_vec();
        let pkg = Package { name: "Kastrel-A".into(), version: "1.0.0".into(), url: "https://x.invalid/a.zip".into(), sha256: sha256_hex(&body).to_uppercase(), ..Default::default() };
        let wrong = |_: &str, _: u64| -> Result<Vec<u8>> { Ok(b"other".to_vec()) };
        assert!(fetch_with(&pkg, tmp.path(), &wrong).unwrap_err().message.contains("does not match its checksum"));
        let failing = |_: &str, _: u64| -> Result<Vec<u8>> { Err(Error::msg("offline")) };
        assert!(fetch_with(&pkg, tmp.path(), &failing).is_err());
        let b2 = body.clone();
        let right = move |url: &str, limit: u64| -> Result<Vec<u8>> {
            assert_eq!((url, limit), ("https://x.invalid/a.zip", MAX_PACKAGE));
            Ok(b2.clone())
        };
        let f = fetch_with(&pkg, tmp.path(), &right).unwrap();
        assert_eq!(fs::read(&f).unwrap(), body);
        // now cached: no download
        assert_eq!(fetch_with(&pkg, tmp.path(), &failing).unwrap(), f);
        // the download itself
        let srv = http_server(|r| if r.path == "/big" { Response::ok(vec![1u8; 20]) } else { Response::ok("small") });
        assert_eq!(get(&format!("{srv}/small"), 10).unwrap(), b"small");
        assert!(get(&format!("{srv}/big"), 10).is_err());
    }

    #[test]
    fn connect_file_names_the_real_server_behind_the_proxy() {
        let tmp = tempfile::tempdir().unwrap();
        let real = ApProfile { host: "archipelago.gg".into(), port: 38281, slot: "Me".into(), password: "pw".into(), role: Role::Join, ..Default::default() };
        let proxy = ApProfile { host: "127.0.0.1".into(), port: 50000, password: String::new(), ..real.clone() };
        write_connect_file(tmp.path(), &proxy, &real, "Game").unwrap();
        let before = fs::metadata(connect_file(tmp.path())).unwrap().modified().unwrap();
        let f: ConnectFile = serde_json::from_str(&fs::read_to_string(connect_file(tmp.path())).unwrap()).unwrap();
        assert_eq!((f.server_host.as_str(), f.server_port, f.port, f.role), ("archipelago.gg", 38281, 50000, Role::Join));
        // the same content is not written again
        write_connect_file(tmp.path(), &proxy, &real, "Game").unwrap();
        assert_eq!(fs::metadata(connect_file(tmp.path())).unwrap().modified().unwrap(), before);
    }
