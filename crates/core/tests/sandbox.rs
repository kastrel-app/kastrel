//! With the sandbox on, everything that would reach outside the process stops at once. This
//! runs as a process of its own, since the sandbox stays on once enabled. Only the guards are
//! exercised here; nothing is called that would reach the internet, the registry or another
//! program if a guard failed.
use kastrel_core::*;

#[test]
fn guards_hold() {
    assert!(!sandbox::active());
    assert_ne!(sandbox::config_dir(), Some(std::env::temp_dir().join(format!("kastrel-sandbox-{}", std::process::id()))));
    sandbox::enable();
    assert!(sandbox::active());
    let dir = sandbox::config_dir().unwrap();
    assert!(dir.starts_with(std::env::temp_dir()));
    assert!(paths::Paths::default_app_dir().starts_with(&dir) || std::env::var_os("KASTREL_APP_DIR").is_some());
    assert!(paths::Paths::r2modman_dir().starts_with(&dir));
    assert!(!paths::Paths::migrate_legacy_app_dir().unwrap(), "no old app folder in the sandbox");
    assert_eq!(sandbox::refused("X").title, "Not in the sandbox");

    // web requests fail before a name is even looked up (a reserved name, never resolvable)
    assert!(thunderstore::agent().get("http://example.invalid/").call().is_err());
    // rooms on the internet are not even looked up
    let t = archipelago::client::Target { host: "example.invalid".into(), port: 38281, slot: String::new(), password: String::new() };
    assert!(archipelago::client::probe(&t).unwrap_err().title.contains("sandbox"));

    // no process, no file manager, no game folders of this machine
    update::cleanup();
    assert!(update::restart().is_err());
    let tmp = tempfile::tempdir().unwrap();
    fsutil::open_path(tmp.path());
    fsutil::reveal_path(tmp.path());
    fsutil::open_url("https://example.invalid");
    let found = detect::Installed::scan(None, true);
    assert!(found.steam_dir.is_none() && found.egs.is_empty() && found.xbox.is_empty());

    // resetting a game folder deletes it but asks Steam for nothing
    let mut game = ecosystem::Ecosystem::bundled().games[0].as_ref().clone();
    game.exe_names = vec!["Game.exe".into()];
    let gd = tmp.path().join("game");
    std::fs::create_dir_all(gd.join("data")).unwrap();
    std::fs::write(gd.join("Game.exe"), b"x").unwrap();
    misc::reset_installation(&game, &gd, "1").unwrap();
    assert!(fsutil::children(&gd).is_empty());
}
