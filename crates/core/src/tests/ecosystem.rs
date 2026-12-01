    use super::*;
    use crate::tests::{http_server, Response};
    use serde_json::json;

    #[test]
    fn bundled_parses() {
        let e = Ecosystem::bundled();
        assert!(e.games.len() > 300);
        let lc = e.games.iter().find(|g| g.internal_folder_name == "LethalCompany").unwrap();
        assert_eq!(lc.package_loader, "bepinex");
        assert_eq!(lc.community(), "lethal-company");
        assert!(e.is_modloader(lc, "BepInEx-BepInExPack"));
        assert_eq!(e.game(&lc.settings_identifier).unwrap().internal_folder_name, "LethalCompany");
        assert!(e.game("no such game").is_none());
    }

    fn entry(name: &str, loader: &str, platforms: &[&str]) -> Value {
        json!({
            "meta": {"displayName": name, "iconUrl": "x/icon.png"},
            "internalFolderName": name,
            "settingsIdentifier": name,
            "packageIndex": format!("https://thunderstore.io/c/{}/api/v1/package-listing-index/", name.to_lowercase()),
            "packageLoader": loader,
            "gameSelectionDisplayMode": "hidden",
            "gameInstanceType": "server",
            "additionalSearchStrings": ["Alias"],
            "distributions": platforms.iter().map(|p| json!({"platform": p, "identifier": "1"})).collect::<Vec<_>>(),
        })
    }

    fn schema() -> Value {
        json!({
            "schemaVersion": "9.9.9",
            "games": {
                "good": {"r2modman": [entry("Good", "bepinex", &["steam", "steam", "xbox-game-pass", "unknown-store"])]},
                "noentries": {"label": "x"},
                "badloader": {"r2modman": [entry("Bad", "unknown-loader", &["steam"])]},
                "noplatform": {"r2modman": [entry("NoPlat", "bepinex", &["unknown-store"])]},
                "broken": {"r2modman": [{"meta": 5}]},
            },
            "modloaderPackages": [
                {"packageId": "A-Loader", "rootFolder": "x", "loader": "bepinex"},
                {"packageId": "B-Loader", "loader": "weird"},
                {"nonsense": true},
            ],
        })
    }

    #[test]
    fn schema_parsing_and_game_helpers() {
        let e = Ecosystem::from_value(&schema()).unwrap();
        assert_eq!(e.schema_version, "9.9.9");
        assert_eq!(e.games.len(), 1);
        let g = &e.games[0];
        assert!(g.hidden && g.is_server);
        assert_eq!(g.platforms(), vec!["steam".to_string(), "xbox-game-pass".into()]);
        assert_eq!(g.distribution("steam").unwrap().id(), "1");
        assert!(g.distribution("origin").is_none());
        assert_eq!(g.community(), "good");
        assert_eq!(g.icon_cdn_url().as_deref(), Some("https://gcdn.thunderstore.io/assets/x/icon.png"));
        assert!(g.matches("goo") && g.matches("alias") && !g.matches("zzz"));
        assert_eq!(e.modloader_packages.len(), 1);
        assert!(e.is_modloader(g, "a-loader"));
        assert_eq!(e.modloader_for(g, "A-Loader").unwrap().root_folder, "x");
        assert!(Ecosystem::from_value(&json!({})).is_err());
        let empty = Ecosystem::from_value(&json!({"games": {}})).unwrap();
        assert_eq!(empty.schema_version, "");

        let mut g2 = (**g).clone();
        g2.icon_url.clear();
        g2.package_index = "elsewhere".into();
        assert_eq!(g2.icon_cdn_url(), None);
        assert_eq!(g2.community(), "good");
        let ids = [json!("abc"), json!(42), json!(true)];
        let got: Vec<String> = ids.iter().map(|i| Distribution { platform: "x".into(), identifier: Some(i.clone()) }.id()).collect();
        assert_eq!(got, vec!["abc", "42", ""]);
        assert_eq!(Distribution { platform: "x".into(), identifier: None }.id(), "");
        for (p, l) in [("steam", "Steam"), ("steam-direct", "Steam"), ("epic-games-store", "Epic Games Store"), ("oculus-store", "Oculus / Meta Store"), ("origin", "Origin / EA App"), ("xbox-game-pass", "Xbox Game Pass"), ("other", "Other")] {
            assert_eq!(platform_label(p), l);
        }
    }

    #[test]
    fn merging_latest_over_bundled() {
        let bundled = json!({
            "schemaVersion": "1",
            "games": {"a": 1, "b": 1},
            "communities": {"a": 1},
            "modloaderPackages": [{"packageId": "X", "v": 1}, {"packageId": "Y", "v": 1}, {"noid": 1}],
        });
        let latest = json!({
            "schemaVersion": "2",
            "games": {"b": 2, "c": 2},
            "packageInstallers": {"p": 2},
            "modloaderPackages": [{"packageId": "Y", "v": 2}, {"packageId": "Z", "v": 2}],
        });
        let m = merge(&bundled, &latest);
        assert_eq!(m["schemaVersion"], "2");
        assert_eq!(m["games"], json!({"a": 1, "b": 2, "c": 2}));
        assert_eq!(m["communities"], json!({"a": 1}));
        assert_eq!(m["packageInstallers"], json!({"p": 2}), "keys only the latest schema has are kept");
        assert_eq!(m["modloaderPackages"], json!([{"packageId": "X", "v": 1}, {"packageId": "Y", "v": 2}, {"noid": 1}, {"packageId": "Z", "v": 2}]));
        let same = merge(&bundled, &json!({}));
        assert_eq!(same["schemaVersion"], "1");
    }

    #[test]
    fn cached_schema_and_updates() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = tmp.path().join("app").join("schema.json");
        // nothing cached: bundled
        assert!(load_cached(&cache).games.len() > 300);
        let calls = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
        let c2 = calls.clone();
        let srv = http_server(move |r| {
            c2.lock().unwrap().push(r.header("If-Modified-Since").map(String::from));
            match r.path.as_str() {
                "/schema" if r.header("If-Modified-Since").is_some() => Response::status(304, ""),
                "/schema" => Response::ok(schema().to_string()).header("Last-Modified", "Mon, 01 Jan 2024 00:00:00 GMT"),
                "/nogames" => Response::ok("{}"),
                "/notjson" => Response::ok("<html>"),
                _ => Response::status(500, ""),
            }
        });
        match update_from(&cache, &format!("{srv}/schema")).unwrap() {
            UpdateResult::Updated(e) => {
                assert_eq!(e.schema_version, "9.9.9");
                assert!(e.games.iter().any(|g| g.internal_folder_name == "Good"));
            }
            UpdateResult::NotModified => panic!("first fetch"),
        }
        let loaded = load_cached(&cache);
        assert!(loaded.games.iter().any(|g| g.internal_folder_name == "Good"));
        assert!(matches!(update_from(&cache, &format!("{srv}/schema")).unwrap(), UpdateResult::NotModified));
        assert_eq!(calls.lock().unwrap()[1].as_deref(), Some("Mon, 01 Jan 2024 00:00:00 GMT"));
        assert_eq!(update_from(&cache, &format!("{srv}/nogames")).err().unwrap().message, "missing games");
        assert_eq!(update_from(&cache, &format!("{srv}/notjson")).err().unwrap().title, "Failed to update game list");
        assert!(update_from(&cache, &format!("{srv}/down")).is_err());
        // a cache of another app version or a broken one falls back to bundled
        std::fs::write(&cache, json!({"lastModified": null, "version": "0.0.0-other", "schema": schema()}).to_string()).unwrap();
        assert!(load_cached(&cache).games.len() > 300);
        std::fs::write(&cache, json!({"lastModified": null, "version": crate::APP_VERSION, "schema": {}}).to_string()).unwrap();
        assert!(load_cached(&cache).games.len() > 300);
    }
