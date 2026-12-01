    use super::*;
    use serde_json::json;
    #[test]
    fn roundtrip() {
        let v = json!([{"manifestVersion": 1, "name": "a-b", "gameVersion": "0", "loaders": [],
            "dependencies": ["x-y-1.0.0"], "versionNumber": {"major": 1, "minor": 0, "patch": 9},
            "description": "Fix: thing's # weird", "enabled": true}]);
        let s = to_string(&v);
        assert!(s.contains("  gameVersion: '0'\n"));
        assert!(s.contains("  dependencies:\n    - x-y-1.0.0\n"));
        assert!(s.contains("  versionNumber:\n    major: 1\n"));
        let back = parse(&s).unwrap();
        assert_eq!(back, v);
    }
    #[test]
    fn multiline() {
        let v = json!({"d": "line1\nline2", "e": "  lead"});
        let back = parse(&to_string(&v)).unwrap();
        assert_eq!(back, v);
    }
    #[test]
    fn scalars_and_nesting() {
        let v = json!({
            "null": null, "f": 1.5, "empty_list": [], "empty_map": {}, "t": "true", "num": "12", "hex": "0x1F", "oct": "0o17",
            "colon": "a: b", "hash": "a #b", "end": "x:", "space": "x ", "quote": "'it's'", "ctrl": "a\u{1}b",
            "keep": "a\n\n", "keep3": "a\nb\n\n\n", "breaks": "\n\n", "trail": "a\n", "lead": " a\nb", "nested": [[1, [2, 3]], [], {"k": [{"x": 1}, {}]}],
            "dash": "-x", "plain": "word",
        });
        let s = to_string(&v);
        assert!(s.contains("hex: '0x1F'") && s.contains("oct: '0o17'") && s.contains("quote: '''it''s'''"), "{s}");
        assert!(s.contains("ctrl: \"a\\u0001b\""), "{s}");
        assert_eq!(parse(&s).unwrap(), v, "{s}");
        // top-level scalars and the empty text
        assert_eq!(to_string(&json!(5)), "5\n");
        assert_eq!(to_string(&json!("a\nb")), "|-\n  a\n  b\n");
        assert_eq!(to_string(&json!([])), "[]\n");
        assert_eq!(parse("  ").unwrap(), Value::Null);
        assert!(parse("a: [").is_err());
    }
