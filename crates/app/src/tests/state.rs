//! The words the app builds from its state: a job's progress, undo labels, plurals, time
//! played; in English and German.
use crate::i18n::set_test_locale;
use crate::state::*;

fn job_states() -> Vec<JobState> {
    vec![
        JobState::Queued,
        JobState::Downloading { name: "A".into(), pct: 50., total: 10, extracting: false },
        JobState::Downloading { name: "A".into(), pct: 100., total: 10, extracting: true },
        JobState::Installing { i: 2, n: 4, name: "A".into() },
        JobState::Installing { i: 9, n: 4, name: "A".into() },
        JobState::Done,
        JobState::Failed(kastrel_core::Error::new("x", "y")),
    ]
}

#[test]
fn a_job_says_how_far_it_is() {
    set_test_locale(Some(false));
    let p: Vec<f32> = job_states().iter().map(|s| s.progress()).collect();
    assert_eq!(p, vec![0., 40., 80., 90., 80. + 20. * 9. / 4., 100., 100.]);
    let s: Vec<String> = job_states().iter().map(|s| s.short()).collect();
    assert_eq!(s, vec!["Waiting…", "Downloading 50 %", "Extracting 100 %", "Installing 3/4", "Installing 4/4", "Download complete", "Failed"]);
    set_test_locale(Some(true));
    assert_eq!(JobState::Queued.short(), crate::i18n::tr("Waiting…"));
    set_test_locale(None);
}

#[test]
fn undo_labels_say_what_is_undone() {
    set_test_locale(Some(false));
    let g = || "G".to_string();
    let labels: Vec<String> = [
        UndoAction::Toggle { game: g(), profile: g(), names: vec!["a".into(), "b".into()], enabled: true },
        UndoAction::Toggle { game: g(), profile: g(), names: vec!["a".into()], enabled: false },
        UndoAction::Reorder { game: g(), profile: g(), before: vec![], after: vec![] },
        UndoAction::Uninstall { game: g(), profile: g(), mods: vec![] },
        UndoAction::ProfileDelete { game: g(), name: "P".into(), trashed: Default::default() },
        UndoAction::ProfileRename { game: g(), old: "A".into(), new: "B".into() },
        UndoAction::ProfileCreate { game: g(), name: "P".into() },
    ]
    .iter()
    .map(|a| a.label())
    .collect();
    assert_eq!(labels, vec!["Enable 2 mods", "Disable 1 mod", "Reorder mods", "Uninstall 0 mods", "Delete profile \"P\"", "Rename: \"A\" → \"B\"", "Create a profile \"P\""]);
    set_test_locale(None);
}

#[test]
fn plurals_and_time_played_in_both_languages() {
    set_test_locale(Some(false));
    assert_eq!(plural(1, "mod"), "1 mod");
    assert_eq!(plural(3, "game"), "3 games");
    assert_eq!(played_text(20), "under 1 min");
    assert_eq!(played_text(45 * 60), "45 min");
    assert_eq!(played_text(3 * 3600), "3 h");
    assert_eq!(played_text(3 * 3600 + 20 * 60), "3 h 20 min");
    set_test_locale(Some(true));
    let words = ["mod", "game", "file", "setting", "package", "profile", "download", "thing"];
    let one: Vec<String> = words.iter().map(|w| plural(1, w)).collect();
    let many: Vec<String> = words.iter().map(|w| plural(2, w)).collect();
    assert_eq!(one, vec!["1 Mod", "1 Spiel", "1 Datei", "1 Einstellung", "1 Paket", "1 Profil", "1 Download", "1 thing"]);
    assert_eq!(many, vec!["2 Mods", "2 Spiele", "2 Dateien", "2 Einstellungen", "2 Pakete", "2 Profile", "2 Downloads", "2 thing"]);
    assert_eq!(played_text(20), "unter 1 Min.");
    assert_eq!(played_text(3 * 3600 + 20 * 60), "3 Std. 20 Min.");
    set_test_locale(None);
}

#[test]
fn pages_inside_a_game() {
    assert!(Page::Installed.is_game_page() && Page::ConfigEdit(Default::default()).is_game_page());
    assert!(!Page::Home.is_game_page() && !Page::Settings.is_game_page());
}
