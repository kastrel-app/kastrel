    use super::*;
    #[test]
    fn roundtrip_real_format() {
        let text = r#"- manifestVersion: 1
  name: Hamunii-DetourContext_Dispose_Fix
  authorName: Hamunii
  websiteUrl: >-
    https://thunderstore.io/c/lethal-company/p/Hamunii/DetourContext_Dispose_Fix/
  displayName: DetourContext_Dispose_Fix
  description: >-
    A BepInEx patcher to fix MonoMod.RuntimeDetour's DetourContext.Dispose not
    working.
  gameVersion: '0'
  networkMode: both
  packageType: other
  installMode: managed
  installedAtTime: 1795943520615
  loaders: []
  dependencies:
    - BepInEx-BepInExPack-5.4.2100
  incompatibilities: []
  optionalDependencies: []
  versionNumber:
    major: 1
    minor: 0
    patch: 9
  enabled: true
"#;
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("mods.yml"), text).unwrap();
        let mods = read_mod_list(dir.path()).unwrap();
        assert_eq!(mods.len(), 1);
        assert_eq!(mods[0].version, Version::new(1, 0, 9));
        assert!(mods[0].enabled);
        assert_eq!(mods[0].dependencies, vec!["BepInEx-BepInExPack-5.4.2100"]);
        write_mod_list(dir.path(), &mods).unwrap();
        let again = read_mod_list(dir.path()).unwrap();
        assert_eq!(mods, again);
    }

    #[test]
    fn loose_values_and_unknown_keys() {
        let v: Value = serde_json::from_str(r#"{"name": 7, "authorName": true, "versionNumber": {"major": "2", "minor": 1.0, "patch": null},
            "enabled": 1, "onlineSource": "yes", "trustedPackage": [], "installedAtTime": "x", "custom": {"a": 1}}"#).unwrap();
        let m = InstalledMod::from_value(&v).unwrap();
        assert_eq!((m.name.as_str(), m.author_name.as_str()), ("7", "true"));
        assert_eq!(m.version, Version::new(2, 1, 0));
        assert!(m.enabled && m.online_source && m.trusted_package);
        assert_eq!(m.installed_at_time, 0);
        assert_eq!(m.to_value()["custom"], json!({"a": 1}));
        let v: Value = serde_json::from_str(r#"{"versionNumber": {}, "enabled": 0, "onlineSource": "", "trustedPackage": null}"#).unwrap();
        let m = InstalledMod::from_value(&v).unwrap();
        assert!(!m.enabled && !m.online_source && !m.trusted_package);
        assert_eq!(m.dependency_string(), "-0.0.0");
        let e = InstalledMod::from_value(&json!({"name": "A-B"})).unwrap_err();
        assert_eq!(e.message, "Mod A-B has no versionNumber");
    }

    #[test]
    fn list_files_that_are_no_lists() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read_mod_list(&dir.path().join("new")).unwrap().is_empty());
        assert_eq!(fs::read_to_string(dir.path().join("new/mods.yml")).unwrap(), "[]");
        fs::write(dir.path().join("mods.yml"), "").unwrap();
        assert!(read_mod_list(dir.path()).unwrap().is_empty());
        fs::write(dir.path().join("mods.yml"), "a: 1").unwrap();
        assert_eq!(read_mod_list(dir.path()).unwrap_err().message, "mods.yml is not a list");
        fs::write(dir.path().join("mods.yml"), "- [").unwrap();
        assert_eq!(read_mod_list(dir.path()).unwrap_err().title, "Failed to read mod list");
        write_mod_list(dir.path(), &[]).unwrap();
        assert_eq!(fs::read_to_string(dir.path().join("mods.yml")).unwrap(), "[]\n");
    }
