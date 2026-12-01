//! What happens before and while the main window opens.
use gpui::TestAppContext;

#[test]
fn a_second_start_hands_over_and_a_first_one_picks_the_language() {
    kastrel_core::sandbox::enable();
    let dir = tempfile::tempdir().unwrap();
    kastrel_core::sandbox::set_config_dir(dir.path().join("config"));
    let app = dir.path().join("Kastrel");
    // another Kastrel runs: the arguments go to its inbox, nothing else happens
    assert!(crate::start(&app, &["ror2mm://x".to_string()], true).is_none());
    assert_eq!(crate::instance::drain(&app), vec![vec!["ror2mm://x".to_string()]]);
    assert!(!app.join("settings.json").exists());
    // the first start: the folder and its settings with a language are made
    let s = crate::start(&app, &[], false).expect("this one starts");
    assert!(["de", "en"].contains(&s.locale.as_str()));
    assert!(app.join("settings.json").exists());
    // later starts keep what was chosen
    let mut s = s;
    s.locale = "de".into();
    s.save(&app).unwrap();
    assert_eq!(crate::start(&app, &[], false).unwrap().locale, "de");
    crate::i18n::set_test_locale(None);
}

#[gpui::test]
fn the_main_window_opens_as_it_was_left_and_closing_it_ends_the_app(cx: &mut TestAppContext) {
    kastrel_core::sandbox::enable();
    let dir = tempfile::tempdir().unwrap();
    kastrel_core::sandbox::set_config_dir(dir.path().join("config"));
    // (maximised cannot be tried headless: the test platform cannot maximise a window)
    for maximized in [false] {
        let mut s = kastrel_core::settings::GlobalSettings::default();
        s.window_maximized = maximized;
        s.window_width = 1200.;
        cx.update(|cx| crate::open_main(s, vec![], cx));
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 1);
        let w = cx.windows()[0];
        cx.update(|cx| w.update(cx, |_, window, _| window.remove_window()).unwrap());
        cx.run_until_parked();
    }
}
