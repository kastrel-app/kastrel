//! The main window's own logic: installing, updating, switching mods, undo and redo, playing,
//! files dropped on it, the sidebar. A child of `workspace`, so private methods can be called.
use super::Workspace;
use crate::state::{JobState, Page, UndoAction};
use crate::tests::crawl::controls;
use crate::tests::harness::*;
use gpui::{TestAppContext, VisualTestContext};
use gpui_kit::{point, px, Entity, Modifiers, MouseButton, Pixels, Point};
use kastrel_core::launch::Mode;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn mods(vcx: &mut VisualTestContext, ws: &Entity<Workspace>) -> Vec<(String, String, bool)> {
    vcx.update(|_, cx| ws.read(cx).mods.iter().map(|m| (m.name.clone(), m.version.to_string(), m.enabled)).collect())
}

fn version_of(vcx: &mut VisualTestContext, ws: &Entity<Workspace>, name: &str) -> Option<String> {
    mods(vcx, ws).into_iter().find(|(n, _, _)| n == name).map(|(_, v, _)| v)
}

fn jobs_done(w: &Workspace) -> bool {
    !w.jobs.is_empty() && w.jobs.iter().all(|j| matches!(j.state, JobState::Done | JobState::Failed(_)))
}

#[gpui::test]
fn opens_on_the_last_game_with_its_profiles(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    vcx.update(|_, cx| {
        let w = ws.read(cx);
        assert_eq!(w.sid(), GAME);
        assert!(w.profiles.contains(&"Default".to_string()), "{:?}", w.profiles);
        assert!(w.profiles.contains(&"Friends".to_string()));
        assert_eq!(w.mods.len(), 3);
    });
    for page in [Page::Installed, Page::Browse, Page::Configs, Page::Downloads, Page::Settings, Page::Help, Page::Home] {
        vcx.update(|_, cx| ws.update(cx, |w, cx| w.navigate(page.clone(), cx)));
        settle(&mut vcx);
    }
}

#[gpui::test]
fn a_link_installs_the_mod_and_what_it_needs(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.install_from_link("ror2mm://v1/install/thunderstore.io/Friend/FriendsPack/1.0.0/", cx)));
    assert!(pump(&mut vcx, &ws, jobs_done), "the install did not finish");
    vcx.update(|_, cx| {
        let w = ws.read(cx);
        assert_eq!(w.current_page(), Page::Downloads);
        assert!(matches!(w.jobs[0].state, JobState::Done), "{}", w.jobs[0].state.short());
    });
    assert!(pump(&mut vcx, &ws, |w| w.mods.iter().any(|m| m.name == "Friend-FriendsPack")));
    assert_eq!(version_of(&mut vcx, &ws, "notnotnotswipez-MoreCompany").as_deref(), Some("1.10.0"));
}

#[gpui::test]
fn a_link_to_an_unknown_mod_says_so(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    vcx.update(|_, cx| {
        ws.update(cx, |w, cx| {
            w.install_from_link("ror2mm://v1/install/thunderstore.io/Nobody/Nothing/1.0.0/", cx);
            w.install_from_link("not a link at all", cx);
        })
    });
    vcx.update(|_, cx| {
        let w = ws.read(cx);
        assert!(w.jobs.is_empty());
        assert_eq!(w.pending_errors.len(), 1);
        assert_eq!(w.pending_errors[0].title, "Mod does not exist");
    });
    settle(&mut vcx);
    vcx.update(|_, cx| assert!(ws.read(cx).pending_errors.is_empty(), "the error is shown"));
}

#[gpui::test]
fn update_all_brings_every_mod_to_its_newest_version(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    assert_eq!(version_of(&mut vcx, &ws, "notnotnotswipez-MoreCompany").as_deref(), Some("1.9.1"));
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.update_all(cx)));
    assert!(pump(&mut vcx, &ws, jobs_done));
    assert!(pump(&mut vcx, &ws, |w| w.mods.iter().any(|m| m.name == "notnotnotswipez-MoreCompany" && m.version.to_string() == "1.10.0")));
    // nothing left to update: no second job
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.update_all(cx)));
    vcx.update(|_, cx| assert_eq!(ws.read(cx).jobs.len(), 1));
}

#[gpui::test]
fn switching_a_mod_off_can_be_undone_and_redone(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    let more = "notnotnotswipez-MoreCompany".to_string();
    let dll = f.profile_dir("Default").join("BepInEx/plugins/notnotnotswipez-MoreCompany/MoreCompany.dll");
    vcx.update(|_, cx| ws.update(cx, |w, _| w.set_enabled(vec![more.clone()], false, true)));
    assert!(pump(&mut vcx, &ws, |w| w.undo.len() == 1));
    assert!(pump(&mut vcx, &ws, |_| !dll.exists()), "the mod's files are switched off on disk");
    vcx.simulate_keystrokes("ctrl-z");
    assert!(pump(&mut vcx, &ws, |w| w.redo.len() == 1 && w.mods.iter().any(|m| m.name == "notnotnotswipez-MoreCompany" && m.enabled)));
    assert!(pump(&mut vcx, &ws, |_| dll.exists()));
    vcx.simulate_keystrokes("ctrl-y");
    assert!(pump(&mut vcx, &ws, |w| w.mods.iter().any(|m| m.name == "notnotnotswipez-MoreCompany" && !m.enabled)));
    // the loader cannot be switched off, and a mod already off stays as it is
    let undo = vcx.update(|_, cx| ws.read(cx).undo.len());
    vcx.update(|_, cx| ws.update(cx, |w, _| w.set_enabled(vec!["BepInEx-BepInExPack".into(), "Owner-LethalLib".into()], false, true)));
    vcx.update(|_, cx| assert_eq!(ws.read(cx).undo.len(), undo));
}

#[gpui::test]
fn removing_and_reordering_can_be_undone(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    let names = |vcx: &mut VisualTestContext| mods(vcx, &ws).into_iter().map(|(n, _, _)| n).collect::<Vec<_>>();
    let before = names(&mut vcx);
    let mut order = before.clone();
    order.reverse();
    vcx.update(|_, cx| ws.update(cx, |w, _| w.reorder(order.clone(), true)));
    assert!(pump(&mut vcx, &ws, |w| w.undo.len() == 1));
    assert_eq!(names(&mut vcx), order);
    vcx.simulate_keystrokes("ctrl-z");
    assert!(pump(&mut vcx, &ws, |w| w.redo.len() == 1));
    assert_eq!(names(&mut vcx), before);
    // the same order again changes nothing
    vcx.update(|_, cx| ws.update(cx, |w, _| w.reorder(before.clone(), true)));
    vcx.update(|_, cx| assert_eq!(ws.read(cx).undo.len(), 0));

    vcx.update(|_, cx| ws.update(cx, |w, _| w.uninstall(vec!["notnotnotswipez-MoreCompany".into()])));
    assert!(pump(&mut vcx, &ws, |w| w.undo.len() == 1 && !w.mods.iter().any(|m| m.name == "notnotnotswipez-MoreCompany")));
    vcx.simulate_keystrokes("ctrl-z");
    assert!(pump(&mut vcx, &ws, |w| w.mods.iter().any(|m| m.name == "notnotnotswipez-MoreCompany")), "the mod came back from the cache");
    assert_eq!(names(&mut vcx), before, "at its old place");
    vcx.simulate_keystrokes("ctrl-y");
    assert!(pump(&mut vcx, &ws, |w| !w.mods.iter().any(|m| m.name == "notnotnotswipez-MoreCompany")));
}

#[gpui::test]
fn profiles_made_renamed_and_deleted_come_back_with_undo(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    let exists = |name: &str| f.profile_dir(name).exists();
    let step = |vcx: &mut VisualTestContext, a: UndoAction, forward: bool| {
        vcx.update(|_, cx| ws.update(cx, |w, cx| w.apply_undo(a, forward, cx)));
        settle(vcx);
    };
    let create = UndoAction::ProfileCreate { game: GAME.into(), name: "Fresh".into() };
    step(&mut vcx, create.clone(), true);
    assert!(exists("Fresh"));
    vcx.update(|_, cx| assert_eq!(ws.read(cx).profile, "Fresh"));
    step(&mut vcx, create, false);
    assert!(!exists("Fresh"));
    vcx.update(|_, cx| assert_eq!(ws.read(cx).profile, "Default"));

    let rename = UndoAction::ProfileRename { game: GAME.into(), old: "Friends".into(), new: "Pals".into() };
    step(&mut vcx, rename.clone(), true);
    assert!(exists("Pals") && !exists("Friends"));
    step(&mut vcx, rename, false);
    assert!(exists("Friends") && !exists("Pals"));
    // renaming onto a profile that is there fails and says so
    step(&mut vcx, UndoAction::ProfileRename { game: GAME.into(), old: "Friends".into(), new: "Default".into() }, true);
    assert!(exists("Friends"));

    let trash = vcx.update(|_, cx| ws.read(cx).paths.trash_dir());
    let trashed = kastrel_core::profile::delete_to_trash(&f.data().join(FOLDER).join("profiles"), "Friends", &trash).unwrap();
    step(&mut vcx, UndoAction::ProfileDelete { game: GAME.into(), name: "Friends".into(), trashed: trashed.clone() }, false);
    assert!(exists("Friends"), "restored from the trash");
    vcx.update(|_, cx| assert_eq!(ws.read(cx).profile, "Friends"));
    step(&mut vcx, UndoAction::ProfileDelete { game: GAME.into(), name: "Friends".into(), trashed }, true);
    assert!(!exists("Friends"));
    vcx.update(|_, cx| assert_eq!(ws.read(cx).profile, "Default"));

    // what belongs to another game is left alone
    for a in [
        UndoAction::ProfileCreate { game: "Other".into(), name: "X".into() },
        UndoAction::ProfileRename { game: "Other".into(), old: "Default".into(), new: "Y".into() },
        UndoAction::Toggle { game: "Other".into(), profile: "Default".into(), names: vec![], enabled: true },
        UndoAction::Reorder { game: "Other".into(), profile: "Default".into(), before: vec![], after: vec![] },
        UndoAction::Uninstall { game: "Other".into(), profile: "Default".into(), mods: vec![] },
    ] {
        step(&mut vcx, a, true);
    }
    assert!(!exists("X") && !exists("Y"));
}

#[gpui::test]
fn undo_in_another_profile_switches_to_it_first(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    vcx.update(|_, cx| ws.update(cx, |w, _| w.set_enabled(vec!["notnotnotswipez-MoreCompany".into()], false, true)));
    assert!(pump(&mut vcx, &ws, |w| w.undo.len() == 1));
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.select_profile("Friends", cx)));
    settle(&mut vcx);
    vcx.simulate_keystrokes("ctrl-z");
    assert!(pump(&mut vcx, &ws, |w| w.profile == "Default" && w.mods.iter().any(|m| m.name == "notnotnotswipez-MoreCompany" && m.enabled)));
}

#[gpui::test]
fn playing_runs_until_the_game_is_gone(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.launch(Mode::Modded, cx)));
    let started = pump(&mut vcx, &ws, |w| w.running.is_some() || !w.pending_errors.is_empty());
    let errors = vcx.update(|_, cx| ws.read(cx).pending_errors.iter().map(|e| format!("{}: {}", e.title, e.message)).collect::<Vec<_>>());
    assert!(started && errors.is_empty(), "the game counts as started: {errors:?}");
    // it was seen and is gone now: Kastrel notices on its next look
    vcx.update(|_, cx| {
        ws.update(cx, |w, _| {
            let r = w.running.as_mut().unwrap();
            r.seen = true;
            r.played = Duration::from_secs(90);
            r.last_check = Instant::now() - Duration::from_secs(5);
        })
    });
    assert!(pump(&mut vcx, &ws, |w| w.running.is_none()), "the game counts as closed");
    assert_eq!(kastrel_core::profile::playtime(&f.profile_dir("Default")), 90, "the time played is written down");

    // vanilla; a game that never shows up is given up after three minutes
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.launch(Mode::Vanilla, cx)));
    assert!(pump(&mut vcx, &ws, |w| w.running.is_some()));
    vcx.update(|_, cx| {
        ws.update(cx, |w, _| {
            let r = w.running.as_mut().unwrap();
            r.started = Instant::now() - Duration::from_secs(200);
            r.last_check = Instant::now() - Duration::from_secs(5);
        })
    });
    assert!(pump(&mut vcx, &ws, |w| w.running.is_none()));
    // no game folder: the start fails and says why
    std::fs::remove_dir_all(f.game_dir()).unwrap();
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.launch(Mode::Modded, cx)));
    assert!(pump(&mut vcx, &ws, |w| w.running.is_none()));
}

#[gpui::test]
fn files_dropped_on_the_window_are_imported(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    let drop = |vcx: &mut VisualTestContext, files: Vec<PathBuf>| {
        vcx.update(|window, cx| ws.update(cx, |w, cx| w.on_files_dropped(files, window, cx)));
        settle(vcx);
    };
    // an exported profile: it is read and offered for import
    let r2z = f.dir.path().join("friends.r2z");
    kastrel_core::export::build_r2z_with(&f.profile_dir("Friends"), "Friends", &r2z, None).unwrap();
    drop(&mut vcx, vec![r2z]);
    // read in the background, then offered in a dialog
    let ok = pump_window(&mut vcx, dialog_open);
    assert!(ok, "the import dialog comes up");
    vcx.update(|window, cx| gpui_kit::component::WindowExt::close_all_dialogs(window, cx));
    // a mod as a zip: the local import dialog comes up
    let zip = f.dir.path().join("SomeMod.zip");
    std::fs::write(&zip, b"not really a zip").unwrap();
    drop(&mut vcx, vec![zip]);
    // with no game nothing can be imported
    vcx.update(|_, cx| ws.update(cx, |w, _| w.game = None));
    drop(&mut vcx, vec![PathBuf::from("x.r2z")]);
}

#[gpui::test]
fn ctrl_f_searches_on_every_page(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    for page in [Page::Installed, Page::Browse, Page::Configs, Page::Settings, Page::Home, Page::Downloads, Page::Help] {
        vcx.update(|_, cx| ws.update(cx, |w, cx| w.navigate(page.clone(), cx)));
        settle(&mut vcx);
        // as a click into the window does: the search of the page before is gone
        vcx.update(|window, cx| {
            let focus = ws.read(cx).focus.clone();
            window.focus(&focus, cx)
        });
        vcx.simulate_keystrokes("ctrl-f");
        settle(&mut vcx);
    }
    vcx.update(|_, cx| assert!(ws.read(cx).games_search_open, "pages without a search open the games search"));
}

fn right_click(vcx: &mut VisualTestContext, at: Point<Pixels>) {
    vcx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    vcx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    settle(vcx);
    settle(vcx);
}

fn menu_entries(vcx: &mut VisualTestContext) -> Vec<(String, Point<Pixels>)> {
    controls(vcx).into_iter().filter(|(k, _)| k.contains("Integer(")).collect()
}

/// The middle of the game's row in the sidebar.
fn game_row(vcx: &mut VisualTestContext) -> Point<Pixels> {
    crate::tests::probe::bounds(vcx, &format!("game-{GAME}")).expect("the game's row is a control").center()
}

#[gpui::test]
fn the_game_row_and_its_menu(cx: &mut TestAppContext) {
    let f = fixture();
    let (_ws, mut vcx) = open(&f, cx);
    let row = game_row(&mut vcx);
    right_click(&mut vcx, row);
    let entries = menu_entries(&mut vcx);
    assert!(entries.len() >= 5, "{entries:?}");
    for (label, at) in entries {
        let f = fixture();
        let (ws, mut vcx) = open(&f, cx);
        right_click(&mut vcx, row);
        vcx.simulate_click(at, Modifiers::default());
        settle(&mut vcx);
        if label.ends_with("|Hide from sidebar") {
            vcx.update(|_, cx| assert!(ws.read(cx).games.is_empty() && ws.read(cx).current_page() == Page::Home));
        }
        if label.ends_with("|Add to favourites") {
            vcx.update(|_, cx| assert_eq!(ws.read(cx).settings.favourite_games, vec![GAME.to_string()]));
        }
    }
    // the row opens the game; its gear opens the game's settings, its play button starts it
    for (id, page) in [(format!("game-{GAME}"), Page::Installed), (format!("gear-{GAME}"), Page::Settings), (format!("play-{GAME}"), Page::Installed)] {
        let f = fixture();
        let (ws, mut vcx) = open(&f, cx);
        vcx.update(|_, cx| ws.update(cx, |w, cx| w.navigate(Page::Home, cx)));
        settle(&mut vcx);
        // the gear and play buttons show while the pointer is over the row
        let at = game_row(&mut vcx);
        vcx.simulate_mouse_move(at, None, Modifiers::default());
        settle(&mut vcx);
        crate::tests::probe::click(&mut vcx, &id);
        vcx.update(|_, cx| assert_eq!(ws.read(cx).current_page(), page, "{id}"));
        if id.starts_with("play-") {
            assert!(pump(&mut vcx, &ws, |w| w.running.is_some()));
        }
    }
}

#[gpui::test]
fn a_second_start_hands_its_arguments_over(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    // a second Kastrel started with a link, an exported profile and a mod file
    let r2z = f.dir.path().join("friends.r2z");
    kastrel_core::export::build_r2z_with(&f.profile_dir("Friends"), "Friends", &r2z, None).unwrap();
    let dll = f.dir.path().join("Local.dll");
    std::fs::write(&dll, b"MZ").unwrap();
    crate::instance::forward(&f.app_dir(), &["ror2mm://v1/install/thunderstore.io/Owner/LethalLib/0.16.0/".to_string(), r2z.display().to_string(), dll.display().to_string(), "--something-else".into()]);
    assert!(pump(&mut vcx, &ws, |w| !w.jobs.is_empty()), "the link is installed");
    assert!(pump_window(&mut vcx, dialog_open), "the profile and the mod are offered for import");
}

fn alive(_: &kastrel_core::ecosystem::Game, _: &mut sysinfo::System) -> Vec<u32> {
    vec![std::process::id()]
}

#[gpui::test]
fn a_running_game_counts_its_time(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    vcx.update(|_, cx| ws.update(cx, |w, cx| {
        w.game_pids = alive;
        w.settings.tray_while_playing = true;
        w.launch(Mode::Modded, cx);
    }));
    assert!(pump(&mut vcx, &ws, |w| w.running.is_some()));
    // seen running for a while: the time is written down once it reaches a minute
    for _ in 0..7 {
        vcx.update(|_, cx| ws.update(cx, |w, _| {
            let r = w.running.as_mut().unwrap();
            r.last_check = Instant::now() - Duration::from_secs(5);
            r.last_alive = Some(Instant::now() - Duration::from_secs(30));
            r.started = Instant::now() - Duration::from_secs(20);
        }));
        assert!(pump(&mut vcx, &ws, |w| w.running.as_ref().is_some_and(|r| r.seen && r.last_check.elapsed() < Duration::from_secs(1))));
    }
    vcx.update(|_, cx| assert!(ws.read(cx).running.as_ref().unwrap().hinted, "the note about the overlay key is not due for a profile without Archipelago"));
    assert!(kastrel_core::profile::playtime(&f.profile_dir("Default")) >= 20, "written down after a minute");
}

#[gpui::test]
fn back_and_forward_go_between_games_and_pages(cx: &mut TestAppContext) {
    let f = fixture();
    let mut s = kastrel_core::settings::GlobalSettings::load(&f.app_dir());
    s.manual_games.push("RiskOfRain2".into());
    s.save(&f.app_dir()).unwrap();
    let (ws, mut vcx) = open(&f, cx);
    let other = vcx.update(|_, cx| ws.read(cx).games.iter().position(|g| g.game.settings_identifier == "RiskOfRain2").unwrap());
    vcx.update(|_, cx| ws.update(cx, |w, cx| {
        w.navigate(Page::Browse, cx);
        w.select_game(other, cx);
        w.navigate(Page::Configs, cx);
    }));
    settle(&mut vcx);
    let at = |vcx: &mut VisualTestContext| vcx.update(|_, cx| (ws.read(cx).sid(), ws.read(cx).current_page()));
    vcx.simulate_keystrokes("alt-left");
    settle(&mut vcx);
    vcx.simulate_keystrokes("alt-left");
    settle(&mut vcx);
    assert_eq!(at(&mut vcx), (GAME.to_string(), Page::Browse), "back to the first game's page");
    vcx.simulate_keystrokes("alt-right");
    vcx.simulate_keystrokes("alt-right");
    settle(&mut vcx);
    assert_eq!(at(&mut vcx).0, "RiskOfRain2");
    // the window's other keys: refresh, the sidebar, the settings
    vcx.simulate_keystrokes("f5");
    vcx.simulate_keystrokes("ctrl-b");
    settle(&mut vcx);
    vcx.update(|_, cx| assert!(ws.read(cx).settings.sidebar_collapsed));
    vcx.simulate_keystrokes("ctrl-b");
    vcx.simulate_keystrokes("ctrl-,");
    settle(&mut vcx);
    vcx.update(|_, cx| assert_eq!(ws.read(cx).current_page(), Page::Settings));
}

#[gpui::test]
fn a_games_search_without_matches_offers_all_games(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    vcx.update(|window, cx| ws.update(cx, |w, cx| {
        w.open_games_search(window, cx);
        w.games_search.update(cx, |s, cx| s.set_value("zzz nothing", window, cx));
    }));
    settle(&mut vcx);
    crate::tests::probe::click(&mut vcx, "search-all-games");
    vcx.update(|_, cx| {
        let w = ws.read(cx);
        assert_eq!(w.current_page(), Page::Home);
        assert_eq!(w.home_search.read(cx).value(), "zzz nothing", "the search goes along to all games");
    });
}
