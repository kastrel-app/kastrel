    #[test]
    fn parse() {
        assert_eq!(super::parse("ror2mm://v1/install/thunderstore.io/bbepis/BepInExPack/5.4.2117/").as_deref(), Some("bbepis-BepInExPack-5.4.2117"));
        assert_eq!(super::parse("ror2mm://v1/install/beta.thunderstore.io/a/b/1.0.0").as_deref(), Some("a-b-1.0.0"));
        assert!(super::parse("ror2mm://v1/install/evil.com/a/b/1.0.0").is_none());
        assert_eq!(super::parse("\"C:\\Kastrel.exe\" ROR2MM://v1/install/thunderstore.io/a/b/1.0.0").as_deref(), Some("a-b-1.0.0"));
        assert!(super::parse("ror2mm://v2/install/thunderstore.io/a/b/1.0.0").is_none());
        assert!(super::parse("ror2mm://v1/install/thunderstore.io").is_none());
        assert!(super::parse("ror2mm://v1/install/thunderstore.io/a/b").is_none());
        assert!(super::parse("https://thunderstore.io").is_none());
    }

    /// Text before the link whose lower case is longer than itself (`İ` becomes `i̇`) must not
    /// shift where the link is read from.
    #[test]
    fn parse_after_non_ascii_text() {
        assert_eq!(super::parse("İ ror2mm://v1/install/thunderstore.io/a/b/1.0.0").as_deref(), Some("a-b-1.0.0"));
        assert_eq!(super::parse("İİİ ror2mm://v1/install/thunderstore.io/Ö/b/1.0.0").as_deref(), Some("Ö-b-1.0.0"));
    }

    #[test]
    fn registry_values() {
        let v = super::register_values(std::path::Path::new("C:\\K\\Kastrel.exe"));
        assert_eq!(v.len(), 4);
        assert_eq!(v[0], (r"Software\Classes\ror2mm", "", "URL:ror2mm Protocol".to_string()));
        assert_eq!(v[3].2, "\"C:\\K\\Kastrel.exe\" \"%1\"");
        // reading only
        let _ = super::registered_command();
    }
