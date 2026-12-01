    use super::*;
    use std::collections::HashSet;

    #[test]
    fn store_pictures_are_read_without_their_cache_stamp() {
        let v: Value = serde_json::from_str(r#"{"7":{"success":true,"data":{"header_image":"https://x.test/a/header.jpg?t=1","capsule_image":"https://x.test/a/capsule_231x87.jpg?t=1"}}}"#).unwrap();
        assert_eq!(pictures_of(&v, 7), Some(("https://x.test/a/header.jpg".to_string(), "https://x.test/a/capsule_231x87.jpg".to_string())));
        assert_eq!(pictures_of(&v, 8), None);
        assert_eq!(pictures_of(&serde_json::from_str(r#"{"7":{"success":false}}"#).unwrap(), 7), None);
    }

    #[test]
    fn a_face_belongs_to_a_name_without_naming_it() {
        assert_eq!(avatar_url("Mag", None), avatar_url(" mag ", None));
        assert_eq!(avatar_url("Mag", Some(3)), avatar_url("Mag", Some(3)));
        assert_ne!(avatar_url("Mag", Some(3)), avatar_url("Tim", Some(3)));
        assert!(!avatar_url("Secret Name", Some(2)).to_lowercase().contains("secret"));
        assert_eq!(avatar_url("", Some(1)), "https://api.dicebear.com/9.x/pixel-art/png?seed=cbf29ce484222325&size=128&backgroundColor=fb923c&backgroundType=solid");
    }

    #[test]
    fn players_of_a_room_look_different() {
        let looks: HashSet<(&str, u32)> = (1..=44).map(|s| face_look("x", Some(s))).collect();
        assert_eq!(looks.len(), 44);
        for s in 1..44 {
            let (a, b) = (face_look("x", Some(s)), face_look("x", Some(s + 1)));
            assert!(a.0 != b.0 && a.1 != b.1, "slots {s} and {} look alike", s + 1);
        }
        assert_eq!(avatar_color("x", Some(5)), face_look("y", Some(5)).1);
    }

    #[test]
    fn keys_ignore_punctuation() {
        assert_eq!(game_key("R.E.P.O."), game_key("R.E.P.O"));
        assert_eq!(game_key("Monster Hunter: World"), game_key("Monster Hunter World"));
    }

    #[test]
    fn only_the_same_game_is_picked() {
        let r = |v: &[(u64, &str)]| -> Vec<(u64, String)> { v.iter().map(|(i, n)| (*i, n.to_string())).collect() };
        assert_eq!(pick_app(&game_key("Factorio"), &r(&[(1, "Factorio: Space Age"), (2, "Factorio")])), Some(2));
        assert_eq!(pick_app(&game_key("Sekiro: Shadows Die Twice"), &r(&[(3, "Sekiro™: Shadows Die Twice - GOTY Edition")])), Some(3));
        assert_eq!(pick_app(&game_key("Resident Evil 4 Remake"), &r(&[(5, "Resident Evil 4"), (6, "Resident Evil 4 (2005)")])), Some(5));
        // another game of the series is not this game
        assert_eq!(pick_app(&game_key("Ratchet & Clank 2"), &r(&[(7, "Ratchet & Clank: Rift Apart")])), None);
        assert_eq!(pick_app(&game_key("Twilight Princess"), &r(&[(8, "Princess Maker 2")])), None);
        // very short names need an exact match
        assert_eq!(pick_app(&game_key("FTL"), &r(&[(9, "FTL: Faster Than Light")])), None);
        assert_eq!(pick_app(&game_key("FTL"), &r(&[(9, "F.T.L.")])), Some(9));
        // of two longer names the closer one wins, whatever the order
        assert_eq!(pick_app(&game_key("Factorio"), &r(&[(1, "Factorio Demo Edition"), (2, "Factorio Demo")])), Some(2));
        assert_eq!(pick_app(&game_key("Factorio"), &r(&[(2, "Factorio Demo"), (1, "Factorio Demo Edition")])), Some(2));
    }

    use crate::tests::{http_server, Response};

    #[test]
    fn asks_the_store() {
        let srv = http_server(|r| {
            if r.path.starts_with("/api/storesearch/") {
                if r.path.contains("term=Factorio") {
                    Response::ok(r#"{"items":[{"id":1,"name":"Factorio: Space Age"},{"id":2,"name":"Factorio"},{"name":"broken"}]}"#)
                } else if r.path.contains("term=Bad") {
                    Response::ok("<html>")
                } else {
                    Response::ok("{}")
                }
            } else if r.path.starts_with("/api/appdetails") {
                if r.path.contains("appids=7") {
                    Response::ok(r#"{"7":{"data":{"header_image":"https://h/x.jpg?t=1","capsule_image":"https://c/y.jpg"}}}"#)
                } else if r.path.contains("appids=9") {
                    Response::ok("nope")
                } else {
                    Response::ok("{}")
                }
            } else {
                Response::status(404, "")
            }
        });
        assert_eq!(steam_search_at(&srv, "Factorio").unwrap(), Some(2));
        assert_eq!(steam_search_at(&srv, "Unknown Game").unwrap(), None);
        assert_eq!(steam_search_at(&srv, "Bad").unwrap_err().title, "Steam search");
        assert!(steam_search_at(&format!("{srv}/gone"), "x").is_err());
        assert_eq!(steam_pictures_at(&srv, 7).unwrap(), Some(("https://h/x.jpg".into(), "https://c/y.jpg".into())));
        assert_eq!(steam_pictures_at(&srv, 8).unwrap(), None);
        assert_eq!(steam_pictures_at(&srv, 9).unwrap_err().title, "Steam pictures");
        assert!(steam_pictures_at(&format!("{srv}/gone"), 7).is_err());
    }

    #[test]
    fn remembered_answers_and_addresses() {
        let tmp = tempfile::tempdir().unwrap();
        let ids_file = tmp.path().join("sub").join("ids.json");
        assert!(load_ids(&ids_file).is_empty());
        let ids: std::collections::HashMap<String, u64> = [("factorio".to_string(), 427520), ("none".to_string(), 0)].into();
        save_ids(&ids_file, &ids);
        assert_eq!(load_ids(&ids_file), ids);
        let pics_file = tmp.path().join("sub").join("pics.json");
        assert!(load_pictures(&pics_file).is_empty());
        let pics: std::collections::HashMap<u64, (String, String)> = [(7, ("h".to_string(), "c".to_string()))].into();
        save_pictures(&pics_file, &pics);
        assert_eq!(load_pictures(&pics_file), pics);
        assert!(hero_url(7).ends_with("/7/library_hero.jpg"));
        assert!(capsule_url(7).ends_with("/7/capsule_231x87.jpg"));
        assert!(header_url(7).ends_with("/7/header.jpg"));
    }
