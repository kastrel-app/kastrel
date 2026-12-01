use super::*;
use crate::tests::zip_bytes;

#[test]
fn names() {
    let i = from_file_name(Path::new("C:/x/Author-Cool-1.2.3.zip"));
    assert_eq!((i.author.as_str(), i.name.as_str(), i.major, i.minor, i.patch), ("Author", "Cool", 1, 2, 3));
    let j = from_file_name(Path::new("MyMod.dll"));
    assert_eq!(j.name, "MyMod");
    assert_eq!(j.author, "Unknown");
    let k = from_file_name(Path::new("Cool-v2.x"));
    assert_eq!((k.name.as_str(), k.major, k.minor, k.patch), ("Cool", 2, 0, 0));
    let l = from_file_name(Path::new("Auth_Name_1.5.zip"));
    assert_eq!((l.author.as_str(), l.name.as_str(), l.major, l.minor), ("Auth", "Name", 1, 5));
    let m = from_file_name(Path::new("Name_3.dll"));
    assert_eq!((m.name.as_str(), m.major), ("Name", 3));
    assert_eq!(sanitize_ver("abc"), 0);
}

#[test]
fn inspecting_files() {
    let tmp = tempfile::tempdir().unwrap();
    let dll = tmp.path().join("A-B-1.0.0.dll");
    std::fs::write(&dll, "x").unwrap();
    assert_eq!(inspect(&dll).name, "B");
    // things that are not (usable) zips fall back to the file name
    let missing = tmp.path().join("Missing-Zip-1.0.0.zip");
    assert_eq!(inspect(&missing).name, "Zip");
    let bad = tmp.path().join("Bad-Zip-1.0.0.zip");
    std::fs::write(&bad, "not a zip").unwrap();
    assert_eq!(inspect(&bad).name, "Zip");
    let w = |name: &str, entries: &[(&str, &[u8])]| {
        let p = tmp.path().join(name);
        std::fs::write(&p, zip_bytes(entries)).unwrap();
        p
    };
    assert_eq!(inspect(&w("No-Manifest-1.0.0.zip", &[("a.txt", b"x")])).name, "Manifest");
    assert_eq!(inspect(&w("Bad-Json-1.0.0.zip", &[("manifest.json", b"{")])).name, "Json");
    assert_eq!(inspect(&w("Bad-Text-1.0.0.zip", &[("manifest.json", &[0xff, 0xfe, 0x00])])).name, "Text");
    let thunder = w(
        "x.zip",
        &[("manifest.json", "\u{feff}{\"name\":\"Cool\",\"version_number\":\"1.2.3\",\"description\":\"d\",\"dependencies\":[\"A-B-1.0.0\",5],\"website_url\":\"w\"}".as_bytes())],
    );
    let i = inspect(&thunder);
    assert_eq!((i.name.as_str(), i.author.as_str(), i.major, i.minor, i.patch), ("Cool", "Unknown", 1, 2, 3));
    assert_eq!((i.description.as_str(), i.website.as_str(), i.dependencies.clone()), ("d", "w", vec!["A-B-1.0.0".to_string()]));
    // the other manifest style (Unity Mod Manager / MelonLoader)
    let umm = w(
        "Auth-Pkg-0.0.1.zip",
        &[("manifest.json", br#"{"DisplayName":"Shown","Version":"2.0.0","AuthorName":"Me","Description":"D","Dependencies":["X-Y-1.0.0"]}"#)],
    );
    let i = inspect(&umm);
    assert_eq!((i.name.as_str(), i.author.as_str(), i.major, i.description.as_str()), ("Shown", "Me", 2, "D"));
    assert_eq!(i.dependencies, vec!["X-Y-1.0.0"]);
    let plain = w("Auth-Pkg-0.0.1.zip", &[("manifest.json", br#"{"Name":"N","author":"au"}"#)]);
    let i = inspect(&plain);
    assert_eq!((i.name.as_str(), i.author.as_str(), i.major), ("N", "au", 0));
    let empty = w("Auth-Pkg-0.0.1.zip", &[("manifest.json", b"{}")]);
    let i = inspect(&empty);
    assert_eq!((i.name.as_str(), i.author.as_str()), ("Pkg", "Auth"));
}

#[test]
fn validating() {
    let ok = LocalModInfo { name: "N".into(), author: "A".into(), ..Default::default() };
    assert_eq!(validate(&ok), None);
    assert!(validate(&LocalModInfo { name: " ".into(), ..ok.clone() }).is_some());
    assert!(validate(&LocalModInfo { author: "".into(), ..ok }).is_some());
}

#[test]
fn importing_into_a_profile() {
    let tmp = tempfile::tempdir().unwrap();
    let paths = crate::paths::Paths::new(tmp.path().join("root"), tmp.path().join("app"));
    let eco = crate::ecosystem::Ecosystem::default();
    let game = crate::tests::game("none");
    let ctx = Ctx::new(&paths, &eco, &game, "P");
    let info = LocalModInfo { name: " My Mod ".into(), author: "Me".into(), major: 1, description: " d ".into(), ..Default::default() };
    assert_eq!(import(&ctx, Path::new("x.dll"), &LocalModInfo::default()).unwrap_err().title, "Invalid mod information");

    let dll = tmp.path().join("my.dll");
    std::fs::write(&dll, "dll").unwrap();
    let mods = import(&ctx, &dll, &info).unwrap();
    assert_eq!(mods.len(), 1);
    assert_eq!((mods[0].name.as_str(), mods[0].display_name.as_str(), mods[0].description.as_str()), ("Me-My_Mod", "My Mod", "d"));
    let cache = ctx.cache_of(&mods[0]);
    assert!(cache.join("my.dll").is_file() && cache.join("manifest.json").is_file() && cache.join("mm_v2_manifest.json").is_file());
    assert!(ctx.profile.join("mods/Me-My_Mod/my.dll").is_file());

    // the same mod again from a zip with its own manifest replaces it in place
    let zip = tmp.path().join("my.zip");
    std::fs::write(&zip, zip_bytes(&[("manifest.json", br#"{"name":"x"}"#), ("new.dll", b"n")])).unwrap();
    std::fs::write(ctx.profile.join("other.txt"), "keep").unwrap();
    let mods = import(&ctx, &zip, &LocalModInfo { major: 2, ..info }).unwrap();
    assert_eq!(mods.len(), 1);
    assert_eq!(mods[0].version, Version::new(2, 0, 0));
    let cache = ctx.cache_of(&mods[0]);
    assert_eq!(std::fs::read_to_string(cache.join("manifest.json")).unwrap(), r#"{"name":"x"}"#);
    assert!(ctx.profile.join("mods/Me-My_Mod/new.dll").is_file() && !ctx.profile.join("mods/Me-My_Mod/my.dll").exists());
}
