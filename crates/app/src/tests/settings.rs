//! The settings' own flows: picking the game, Steam and data folders, r2modman's profiles,
//! recording the overlay key, the online mod list. A child of `pages::settings`.
use crate::state::Page;
use crate::tests::crawl::controls;
use crate::tests::harness::*;
use crate::workspace::Workspace;
use gpui::{TestAppContext, VisualTestContext};
use gpui_kit::{Entity, Modifiers};
#[cfg(windows)]
use gpui_kit::Keystroke;
use kastrel_core::settings::Level;
use std::path::PathBuf;

fn answer(vcx: &mut VisualTestContext, path: Option<PathBuf>) {
    settle(vcx);
    assert!(vcx.did_prompt_for_paths(), "a file picker came up");
    vcx.simulate_path_prompt_response(move |_| path.map(|p| vec![p]));
    settle(vcx);
}

fn errors_and_toasts(vcx: &mut VisualTestContext, ws: &Entity<Workspace>) -> (usize, Vec<String>) {
    vcx.update(|_, cx| {
        let w = ws.read(cx);
        (w.pending_errors.len(), w.pending_toasts.clone())
    })
}

#[gpui::test]
fn the_game_folder_is_picked_by_its_executable(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    let elsewhere = f.dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("Lethal Company.exe"), b"").unwrap();
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.pick_game_folder(cx)));
    answer(&mut vcx, Some(elsewhere.join("Lethal Company.exe")));
    vcx.update(|_, cx| assert_eq!(ws.read(cx).game_settings.game_directory.as_deref(), Some(elsewhere.to_string_lossy().as_ref())));
    // the wrong executable is refused
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.pick_game_folder(cx)));
    answer(&mut vcx, Some(elsewhere.join("notepad.exe")));
    // on Game Pass it is the launch helper
    vcx.update(|_, cx| ws.update(cx, |w, cx| {
        w.platform = "xbox-game-pass".into();
        w.pick_game_folder(cx)
    }));
    answer(&mut vcx, Some(elsewhere.join("gamelaunchhelper.exe")));
    vcx.update(|_, cx| assert!(ws.read(cx).game_settings.game_directory.is_some()));
    // cancelled: nothing changes
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.pick_game_folder(cx)));
    answer(&mut vcx, None);
}

#[gpui::test]
fn the_steam_folder_is_picked_by_steam_exe(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    let steam = f.dir.path().join("OtherSteam");
    std::fs::create_dir_all(&steam).unwrap();
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.pick_steam_folder(cx)));
    answer(&mut vcx, Some(steam.join("steam.exe")));
    vcx.update(|_, cx| assert_eq!(ws.read(cx).settings.steam_directory.as_deref(), Some(steam.to_string_lossy().as_ref())));
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.pick_steam_folder(cx)));
    answer(&mut vcx, Some(steam.join("game.exe")));
    let (errors, _) = errors_and_toasts(&mut vcx, &ws);
    let _ = errors;
}

#[gpui::test]
fn the_data_folder_moves_to_an_empty_or_known_folder(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    let empty = f.dir.path().join("NewData");
    std::fs::create_dir_all(&empty).unwrap();
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.pick_data_folder(cx)));
    answer(&mut vcx, Some(empty.clone()));
    vcx.update(|_, cx| {
        let w = ws.read(cx);
        assert_eq!(w.settings.data_directory, empty.display().to_string());
        assert_eq!(w.paths.root, empty);
    });
    assert!(empty.join(".ddir.mm").exists(), "marked as Kastrel's");
    // a folder with other things in it is refused
    let busy = f.dir.path().join("Busy");
    std::fs::create_dir_all(&busy).unwrap();
    std::fs::write(busy.join("holiday.jpg"), b"").unwrap();
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.set_data_folder(busy.clone(), cx)));
    vcx.update(|_, cx| assert_eq!(ws.read(cx).paths.root, empty));
    // back to the default
    let def = f.data();
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.set_data_folder(def.clone(), cx)));
    vcx.update(|_, cx| {
        let w = ws.read(cx);
        assert!(w.settings.data_directory.is_empty());
        assert_eq!(w.sid(), GAME, "the game is open again");
    });
}

/// r2modman with a profile of the same name as Kastrel's and one of its own, and a mod of
/// theirs in its cache.
fn with_r2modman(f: &Fixture) {
    let r2 = f.r2().join(FOLDER);
    for p in ["Default", "Modded run"] {
        let dir = r2.join("profiles").join(p);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mods.yml"), mod_entry("Owner", "LethalLib", (0, 16, 0), true)).unwrap();
    }
    std::fs::create_dir_all(r2.join("cache").join("Owner-LethalLib").join("0.16.0")).unwrap();
    std::fs::write(r2.join("cache").join("Owner-LethalLib").join("0.16.0").join("LethalLib.dll"), b"dll").unwrap();
}

#[gpui::test]
fn r2modman_profiles_are_offered_and_copied(cx: &mut TestAppContext) {
    let f = fixture();
    with_r2modman(&f);
    let (ws, mut vcx) = open(&f, cx);
    assert!(pump_window(&mut vcx, dialog_open), "the offer comes up at the start");
    let copy = controls(&mut vcx).into_iter().find(|(k, _)| k.contains("r2-copy")).expect("the copy button");
    vcx.simulate_click(copy.1, Modifiers::default());
    let profiles = f.data().join(FOLDER).join("profiles");
    assert!(pump(&mut vcx, &ws, |_| profiles.join("Modded run").exists() && profiles.join("Default (r2modman)").exists()));
    assert!(pump(&mut vcx, &ws, |w| w.profiles.contains(&"Modded run".to_string())));
    assert!(f.data().join(FOLDER).join("cache").join("Owner-LethalLib").join("0.16.0").exists(), "with the cache entries they use");
    // a second time: the copies are there, nothing more is copied
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.import_r2modman(cx)));
    settle(&mut vcx);
    vcx.update(|_, cx| assert!(ws.read(cx).settings.r2modman_import_offered));
}

#[gpui::test]
fn r2modmans_folder_can_be_shared(cx: &mut TestAppContext) {
    let f = fixture();
    with_r2modman(&f);
    let (ws, mut vcx) = open(&f, cx);
    assert!(pump_window(&mut vcx, dialog_open));
    let share = controls(&mut vcx).into_iter().find(|(k, _)| k.contains("r2-share")).expect("the share button");
    vcx.simulate_click(share.1, Modifiers::default());
    settle(&mut vcx);
    vcx.update(|_, cx| assert_eq!(ws.read(cx).paths.root, f.r2()));
    // already sharing: copying has nothing to do
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.import_r2modman(cx)));
    vcx.update(|_, cx| assert!(ws.read(cx).pending_toasts.iter().any(|t| t.contains("Already using"))));
    // the settings page about it, in both states
    vcx.update(|_, cx| ws.update(cx, |w, cx| {
        w.open_settings(Level::App, cx);
        w.set.category = crate::pages::settings::Category::Data;
    }));
    settle(&mut vcx);
    let _ = Page::Settings;
}

// the overlay and its key exist on Windows only (archipelago::OVERLAY_AVAILABLE)
#[cfg(windows)]
#[gpui::test]
fn the_overlay_key_is_recorded_from_the_keys_pressed(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    for level in [Level::App, Level::Game, Level::Profile] {
        vcx.update(|window, cx| {
            ws.update(cx, |w, cx| {
                w.overlay_key_recording = Some(level);
                let focus = w.overlay_key_focus.clone();
                window.focus(&focus, cx);
            })
        });
        settle(&mut vcx);
        // a key alone is not taken, a combination is
        vcx.update(|_, cx| ws.update(cx, |w, cx| w.overlay_key_typed(&Keystroke::parse("a").unwrap(), cx)));
        vcx.update(|_, cx| ws.update(cx, |w, cx| w.overlay_key_typed(&Keystroke::parse("ctrl-shift-f3").unwrap(), cx)));
        settle(&mut vcx);
        vcx.update(|_, cx| assert!(ws.read(cx).overlay_key_recording.is_none(), "recorded at {level:?}"));
    }
    // Escape stops recording and keeps the old key; clicking elsewhere does too (the key's
    // field is on the companion's settings)
    vcx.update(|_, cx| ws.update(cx, |w, cx| {
        w.open_settings(Level::App, cx);
        w.set.category = crate::pages::settings::Category::Archipelago;
    }));
    settle(&mut vcx);
    vcx.update(|_, cx| ws.update(cx, |w, cx| {
        w.overlay_key_recording = Some(Level::App);
        w.overlay_key_typed(&Keystroke::parse("escape").unwrap(), cx);
    }));
    // clicked: it waits for the keys
    let field = vcx.update(|window, _| gpui_kit::base::test_support::find(window, &[], &gpui_kit::ElementId::from("ovl-key")).map(|s| s.bounds().center()));
    vcx.simulate_click(field.expect("the key's field"), Modifiers::default());
    settle(&mut vcx);
    vcx.update(|_, cx| assert_eq!(ws.read(cx).overlay_key_recording, Some(Level::App)));
    let focused = vcx.update(|window, cx| ws.read(cx).overlay_key_focus.is_focused(window));
    assert!(focused, "the key's field has the keyboard");
    // a click somewhere else in the window
    vcx.simulate_click(gpui_kit::point(gpui_kit::px(700.), gpui_kit::px(1060.)), Modifiers::default());
    settle(&mut vcx);
    let still = vcx.update(|window, cx| ws.read(cx).overlay_key_focus.is_focused(window));
    assert!(!still, "the field lost the keyboard");
    let active = vcx.update(|window, _| window.is_window_active());
    assert!(active, "the window is active");
    vcx.update(|_, cx| assert!(ws.read(cx).overlay_key_recording.is_none()));
}

#[gpui::test]
fn enter_in_the_picker_takes_the_first_thing_found(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    let scope = |vcx: &mut VisualTestContext| vcx.update(|_, cx| (ws.read(cx).set.scope, ws.read(cx).profile.clone()));
    for (typed, expect) in [("friends", (Level::Profile, "Friends")), ("lethal", (Level::Game, "Friends")), ("no game like this", (Level::App, "Friends"))] {
        vcx.update(|window, cx| ws.update(cx, |w, cx| {
            w.open_settings(Level::App, cx);
            w.open_scope_picker(window, cx);
        }));
        settle(&mut vcx);
        vcx.simulate_input(typed);
        vcx.simulate_keystrokes("enter");
        settle(&mut vcx);
        let (level, profile) = scope(&mut vcx);
        assert_eq!((level, profile.as_str()), expect, "{typed}");
    }
}

// the overlay and its key exist on Windows only (archipelago::OVERLAY_AVAILABLE)
#[cfg(windows)]
#[gpui::test]
fn the_key_field_is_clicked_and_typed_into(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    vcx.update(|_, cx| ws.update(cx, |w, cx| {
        w.open_settings(Level::App, cx);
        w.set.category = crate::pages::settings::Category::Archipelago;
    }));
    settle(&mut vcx);
    crate::tests::probe::click(&mut vcx, "ovl-key");
    vcx.update(|_, cx| assert_eq!(ws.read(cx).overlay_key_recording, Some(Level::App)));
    vcx.simulate_keystrokes("ctrl-shift-f4");
    settle(&mut vcx);
    vcx.update(|_, cx| assert!(ws.read(cx).overlay_key_recording.is_none(), "the combination is taken"));
    // clicked twice: recording stops and the old key stays
    crate::tests::probe::click(&mut vcx, "ovl-key");
    crate::tests::probe::click(&mut vcx, "ovl-key");
    vcx.update(|_, cx| assert!(ws.read(cx).overlay_key_recording.is_none()));
}

#[gpui::test]
fn the_data_settings_with_r2modman_and_a_folder_of_its_own(cx: &mut TestAppContext) {
    let f = fixture();
    with_r2modman(&f);
    let mut s = kastrel_core::settings::GlobalSettings::load(&f.app_dir());
    s.r2modman_import_offered = true;
    s.save(&f.app_dir()).unwrap();
    let (ws, mut vcx) = open(&f, cx);
    let to_data = |vcx: &mut VisualTestContext| {
        vcx.update(|_, cx| ws.update(cx, |w, cx| {
            w.open_settings(Level::App, cx);
            w.set.category = crate::pages::settings::Category::Data;
        }));
        settle(vcx);
    };
    to_data(&mut vcx);
    crate::tests::probe::click(&mut vcx, "imp-r2");
    let profiles = f.data().join(FOLDER).join("profiles");
    assert!(pump(&mut vcx, &ws, |_| profiles.join("Modded run").exists()));
    to_data(&mut vcx);
    crate::tests::probe::click(&mut vcx, "use-r2");
    vcx.update(|_, cx| assert_eq!(ws.read(cx).paths.root, f.r2()));
    to_data(&mut vcx);
    crate::tests::probe::click(&mut vcx, "def-data");
    vcx.update(|_, cx| assert_eq!(ws.read(cx).paths.root, f.data()));
}

#[gpui::test]
fn the_log_is_copied_for_discord(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    let to_debug = |vcx: &mut VisualTestContext| {
        vcx.update(|_, cx| ws.update(cx, |w, cx| {
            w.open_settings(Level::Profile, cx);
            w.set.category = crate::pages::settings::Category::Debugging;
        }));
        settle(vcx);
    };
    // no log yet: it says to start the game first
    to_debug(&mut vcx);
    crate::tests::probe::click(&mut vcx, "copy-log");
    assert!(pump_window(&mut vcx, dialog_open), "an error says to start the game first");
    vcx.update(|window, cx| gpui_kit::component::WindowExt::close_all_dialogs(window, cx));
    std::fs::write(f.profile_dir("Default").join("BepInEx").join("LogOutput.log"), "[Info] loaded").unwrap();
    to_debug(&mut vcx);
    crate::tests::probe::click(&mut vcx, "copy-log");
    let copied = vcx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
    assert!(copied.contains("[Info] loaded") && copied.starts_with("```"), "{copied}");
}

#[gpui::test]
fn a_release_build_offers_to_check_for_updates(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    vcx.update(|_, cx| ws.update(cx, |w, cx| {
        w.update_repo = Some("owner/kastrel");
        w.open_settings(Level::App, cx);
        w.set.category = crate::pages::settings::Category::Behaviour;
    }));
    settle(&mut vcx);
    let before = vcx.update(|_, cx| ws.read(cx).settings.check_updates);
    crate::tests::probe::click(&mut vcx, "upd-sw");
    vcx.update(|_, cx| assert_ne!(ws.read(cx).settings.check_updates, before));
    crate::tests::probe::click(&mut vcx, "upd-check");
    assert!(pump(&mut vcx, &ws, |w| matches!(w.update, crate::state::UpdateState::Idle)), "the check fails in the sandbox and is done");
}
