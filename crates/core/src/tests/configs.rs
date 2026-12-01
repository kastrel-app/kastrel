use super::*;

#[test]
fn finds_config_files_only() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path();
    let w = |rel: &str| {
        let f = p.join(rel);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, "x").unwrap();
    };
    w("BepInEx/config/a.cfg");
    w("BepInEx/config/b.dll");
    w("BepInEx/plugins/Mod/manifest.json");
    w("BepInEx/plugins/Mod/settings.json");
    w("dotnet/x.json");
    w("_state/y.yml");
    w("mods.yml");
    w("UE4SS-settings.ini");
    let mut names: Vec<String> = discover(p).into_iter().map(|c| c.name.replace('\\', "/")).collect();
    names.sort();
    assert_eq!(names, vec!["BepInEx/config/a.cfg", "BepInEx/plugins/Mod/settings.json", "UE4SS-settings.ini"]);
    let c = discover(p).into_iter().find(|c| c.name.ends_with("a.cfg")).unwrap();
    assert_eq!(c.size, 1);
    assert!(c.modified.is_some());
    assert!(discover(&p.join("missing")).is_empty());
}
