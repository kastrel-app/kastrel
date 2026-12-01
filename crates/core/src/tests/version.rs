    use super::*;
    #[test]
    fn parse_versions() {
        assert_eq!(Version::parse("5.4.2117"), Version::new(5, 4, 2117));
        assert_eq!(Version::parse("1.0"), Version::default());
        assert_eq!(Version::parse("01.2.x"), Version::default());
        assert!(Version::parse("1.10.0") > Version::parse("1.9.9"));
    }
    #[test]
    fn deps() {
        assert_eq!(
            split_dependency("bbepis-BepInExPack-5.4.2100"),
            Some(("bbepis-BepInExPack".into(), "5.4.2100".into()))
        );
        assert_eq!(dependency_name("a-b-c-1.0.0"), "a-b-c");
        assert!(split_dependency("foo-1.0.0").is_none());
    }
    #[test]
    fn odd_versions() {
        assert_eq!(Version::parse("1..2"), Version::new(1, 0, 2));
        assert_eq!(Version::parse("1.2.3e0"), Version::new(1, 2, 3));
        assert_eq!(Version::parse("1.2.-3"), Version::default());
        assert_eq!(Version::parse("1.2.0.5"), Version::default());
        assert_eq!(dependency_name("nodash"), "nodash");
        assert_eq!(Version::new(1, 2, 3).to_string(), "1.2.3");
    }
