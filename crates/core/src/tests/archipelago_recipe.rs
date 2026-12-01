    use super::*;

    #[test]
    fn bundled_recipes_are_consistent() {
        let r = Recipes::bundled();
        assert!(r.revision >= 1);
        for x in &r.recipes {
            assert!(!x.game.is_empty() && !x.ap_game.is_empty() && x.package.contains('-'), "{x:?}");
            if let Some(b) = &x.bridge {
                assert!(!b.plugin.is_empty() && !b.steps.is_empty());
                assert!(b.trigger == "start" || b.trigger.starts_with("method:") || b.trigger.starts_with("scene:"), "{}", b.trigger);
                assert!(b.before.is_empty() || b.trigger.starts_with("method:"), "before steps need a method trigger");
                for c in b.wait.iter().chain(&b.guard).chain(&b.before_guard) {
                    for alternative in c.split(" || ") {
                        let op = alternative.trim().split(' ').next().unwrap();
                        assert!(["isnull", "notnull", "istrue", "isfalse", "equal", "notequal"].contains(&op), "{c}");
                        assert!(!op.ends_with("equal") || alternative.contains(" == "), "{c}");
                    }
                }
                for s in b.steps.iter().chain(&b.before) {
                    let op = s.split(' ').next().unwrap();
                    assert!(["set", "call", "new"].contains(&op), "{s}");
                }
            }
            if let Some(c) = &x.config {
                assert!(c.file.starts_with("BepInEx/config/") && !c.section.is_empty());
            }
        }
    }

    #[test]
    fn manual_lines_fill_placeholders() {
        let r = Recipes::bundled();
        let lc = r.recipes.iter().find(|x| x.game == "LethalCompany").unwrap();
        let mut ap = ApProfile { host: "archipelago.gg".into(), port: 38281, slot: "Me".into(), ..Default::default() };
        assert_eq!(lc.manual_lines(&ap), vec!["/connect archipelago.gg:38281", "Me", "n"]);
        ap.password = "pw".into();
        assert_eq!(lc.manual_lines(&ap)[2], "pw");
    }

    #[test]
    fn newer_cache_wins() {
        let tmp = tempfile::tempdir().unwrap();
        let f = tmp.path().join("recipes.json");
        assert_eq!(Recipes::load(&f), Recipes::bundled());
        std::fs::write(&f, r#"{"revision": 0, "recipes": []}"#).unwrap();
        assert_eq!(Recipes::load(&f), Recipes::bundled());
        std::fs::write(&f, r#"{"revision": 99999, "recipes": [{"game": "X", "ap_game": "X", "package": "A-B"}]}"#).unwrap();
        assert_eq!(Recipes::load(&f).recipes.len(), 1);
    }

    #[test]
    fn newer_lists_are_downloaded() {
        use crate::tests::{http_server, Response};
        let srv = http_server(|r| match r.path.as_str() {
            "/new" => Response::ok(r#"{"revision": 1000000, "recipes": []}"#),
            "/old" => Response::ok(r#"{"revision": 0, "recipes": []}"#),
            "/bad" => Response::ok("{"),
            _ => Response::status(404, ""),
        });
        let tmp = tempfile::tempdir().unwrap();
        let f = tmp.path().join("ap").join("recipes.json");
        assert!(Recipes::update_from(&f, &format!("{srv}/old")).unwrap().is_none());
        assert_eq!(Recipes::update_from(&f, &format!("{srv}/new")).unwrap().unwrap().revision, 1000000);
        assert_eq!(Recipes::load(&f).revision, 1000000);
        assert!(Recipes::update_from(&f, &format!("{srv}/new")).unwrap().is_none(), "already there");
        assert!(Recipes::update_from(&f, &format!("{srv}/bad")).is_err());
        assert!(Recipes::update_from(&f, &format!("{srv}/gone")).is_err());
    }
