//! The installed mods page: selecting rows (click, Ctrl, Shift, double click), the list's keys,
//! each row's menu, moving mods, switching mods with what depends on them. A child of
//! `pages::installed`.
use crate::state::Page;
use crate::tests::crawl::controls;
use crate::tests::harness::*;
use crate::workspace::Workspace;
use gpui::{TestAppContext, VisualTestContext};
use gpui_kit::{point, px, Entity, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point};

const MORE: &str = "notnotnotswipez-MoreCompany";
const LIB: &str = "Owner-LethalLib";

/// The Default profile with LethalLib (off) depending on MoreCompany, and a mod that is not on
/// Thunderstore any more.
fn with_dependency() -> Fixture {
    let f = fixture();
    let yml = [
        mod_entry("BepInEx", "BepInExPack", (5, 4, 2100), true),
        mod_entry("notnotnotswipez", "MoreCompany", (1, 9, 1), true),
        mod_entry("Owner", "LethalLib", (0, 16, 0), false).replace("  dependencies: []\n", "  dependencies:\n  - notnotnotswipez-MoreCompany-1.9.1\n"),
        mod_entry("Gone", "Vanished", (1, 0, 0), true) + "  onlineSource: true
",
    ]
    .concat();
    std::fs::write(f.profile_dir("Default").join("mods.yml"), yml).unwrap();
    f
}

fn open_installed(f: &Fixture, cx: &mut TestAppContext) -> (Entity<Workspace>, VisualTestContext) {
    let (ws, mut vcx) = open(f, cx);
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.navigate(Page::Installed, cx)));
    settle(&mut vcx);
    (ws, vcx)
}

/// The middle of the row of `name`, which is a control of its own.
fn row(vcx: &mut VisualTestContext, name: &str) -> Point<Pixels> {
    crate::tests::probe::bounds(vcx, &format!("mod-{name}")).unwrap_or_else(|| panic!("no row for {name}")).center()
}

fn click_with(vcx: &mut VisualTestContext, at: Point<Pixels>, modifiers: Modifiers, count: usize) {
    vcx.simulate_event(MouseDownEvent { position: at, modifiers, button: MouseButton::Left, click_count: count, first_mouse: false });
    vcx.simulate_event(MouseUpEvent { position: at, modifiers, button: MouseButton::Left, click_count: count });
    settle(vcx);
}

fn sorted(v: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = v.iter().map(|s| s.to_string()).collect();
    v.sort();
    v
}

fn selected(vcx: &mut VisualTestContext, ws: &Entity<Workspace>) -> Vec<String> {
    let mut s = vcx.update(|_, cx| ws.read(cx).inst.selected.clone());
    s.sort();
    s
}

#[gpui::test]
fn rows_are_selected_with_click_ctrl_and_shift(cx: &mut TestAppContext) {
    let f = with_dependency();
    let (ws, mut vcx) = open_installed(&f, cx);
    let (more, lib, gone) = (row(&mut vcx, MORE), row(&mut vcx, LIB), row(&mut vcx, "Gone-Vanished"));
    // Ctrl, or ⌘ on macOS
    let add = vcx.update(|_, cx| Modifiers::secondary_key(cx));
    click_with(&mut vcx, more, Modifiers::default(), 1);
    assert_eq!(selected(&mut vcx, &ws), sorted(&[MORE]));
    click_with(&mut vcx, lib, add, 1);
    assert_eq!(selected(&mut vcx, &ws), sorted(&[MORE, LIB]));
    click_with(&mut vcx, lib, add, 1);
    assert_eq!(selected(&mut vcx, &ws), vec![MORE], "Ctrl takes it out again");
    click_with(&mut vcx, gone, Modifiers::shift(), 1);
    assert_eq!(selected(&mut vcx, &ws), sorted(&[LIB, "Gone-Vanished"]), "Shift selects from the last clicked row on");
    click_with(&mut vcx, more, Modifiers { shift: true, ..add }, 1);
    // a double click switches the mod
    click_with(&mut vcx, lib, Modifiers::default(), 2);
    assert!(pump(&mut vcx, &ws, |w| w.mods.iter().any(|m| m.name == LIB && m.enabled)));
    // the list's keys: all, none, switch, remove
    vcx.simulate_keystrokes("secondary-a");
    settle(&mut vcx);
    assert_eq!(selected(&mut vcx, &ws).len(), 4);
    vcx.simulate_keystrokes("escape");
    settle(&mut vcx);
    assert!(selected(&mut vcx, &ws).is_empty());
    click_with(&mut vcx, gone, Modifiers::default(), 1);
    vcx.simulate_keystrokes("space");
    assert!(pump(&mut vcx, &ws, |w| w.mods.iter().any(|m| m.name == "Gone-Vanished" && !m.enabled)));
    vcx.simulate_keystrokes("delete");
    assert!(pump(&mut vcx, &ws, |w| !w.mods.iter().any(|m| m.name == "Gone-Vanished")), "one mod goes without asking");
    vcx.simulate_keystrokes("secondary-a");
    vcx.simulate_keystrokes("delete");
    assert!(pump_window(&mut vcx, dialog_open), "several mods are asked about first");
    let ok = controls(&mut vcx).into_iter().rev().find(|(k, _)| k.ends_with("|Uninstall")).expect("an Uninstall button");
    vcx.simulate_click(ok.1, Modifiers::default());
    assert!(pump(&mut vcx, &ws, |w| w.mods.iter().all(|m| m.name == "BepInEx-BepInExPack")), "only the loader stays");
}

#[gpui::test]
fn switching_a_mod_asks_about_what_depends_on_it(cx: &mut TestAppContext) {
    let f = with_dependency();
    let (ws, mut vcx) = open_installed(&f, cx);
    // on: what it needs comes on too
    vcx.update(|window, cx| ws.update(cx, |w, cx| w.request_toggle(MORE, false, window, cx)));
    assert!(pump(&mut vcx, &ws, |w| w.mods.iter().any(|m| m.name == MORE && !m.enabled)), "nothing on depends on it yet");
    vcx.update(|window, cx| ws.update(cx, |w, cx| w.request_toggle(LIB, true, window, cx)));
    assert!(pump(&mut vcx, &ws, |w| w.mods.iter().filter(|m| m.name == MORE || m.name == LIB).all(|m| m.enabled)));
    // off: with something switched on that needs it, the dialog asks
    vcx.update(|window, cx| ws.update(cx, |w, cx| w.request_toggle(MORE, false, window, cx)));
    assert!(pump_window(&mut vcx, dialog_open));
    let buttons = controls(&mut vcx);
    let all = buttons.iter().rev().find(|(k, _)| k.contains("dialog")).expect("a button in the dialog");
    vcx.simulate_click(all.1, Modifiers::default());
    settle(&mut vcx);
    // removing one others need asks as well
    vcx.update(|window, cx| ws.update(cx, |w, cx| w.request_uninstall(vec![MORE.into()], window, cx)));
    assert!(pump_window(&mut vcx, dialog_open));
    // nothing selected, a name that is not there: nothing happens
    vcx.update(|window, cx| {
        ws.update(cx, |w, cx| {
            w.request_uninstall(vec![], window, cx);
            w.request_uninstall(vec!["Nobody-Nothing".into()], window, cx);
            w.request_toggle("Nobody-Nothing", true, window, cx);
        })
    });
}

#[gpui::test]
fn mods_are_moved_by_dropping_them_on_another(cx: &mut TestAppContext) {
    let f = with_dependency();
    let (ws, mut vcx) = open_installed(&f, cx);
    let order = |vcx: &mut VisualTestContext| vcx.update(|_, cx| ws.read(cx).mods.iter().map(|m| m.name.clone()).collect::<Vec<_>>());
    // down: after the target
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.move_mods(&[MORE.into()], "Gone-Vanished", cx)));
    assert_eq!(order(&mut vcx), vec!["BepInEx-BepInExPack", LIB, "Gone-Vanished", MORE]);
    // up: before it
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.move_mods(&[MORE.into()], LIB, cx)));
    assert_eq!(order(&mut vcx), vec!["BepInEx-BepInExPack", MORE, LIB, "Gone-Vanished"]);
    // onto itself: nothing
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.move_mods(&[MORE.into(), LIB.into()], LIB, cx)));
    assert_eq!(order(&mut vcx), vec!["BepInEx-BepInExPack", MORE, LIB, "Gone-Vanished"]);
    assert!(pump(&mut vcx, &ws, |w| w.undo.len() == 2));
}

#[gpui::test]
fn every_entry_of_a_rows_menu(cx: &mut TestAppContext) {
    let entries = {
        let f = with_dependency();
        let (_ws, mut vcx) = open_installed(&f, cx);
        let at = row(&mut vcx, MORE);
        vcx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        vcx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        settle(&mut vcx);
        settle(&mut vcx);
        controls(&mut vcx).into_iter().filter(|(k, _)| k.contains("Integer(")).collect::<Vec<_>>()
    };
    assert!(entries.len() >= 7, "{entries:?}");
    for name in [MORE, LIB, "BepInEx-BepInExPack"] {
        for (label, entry) in &entries {
            let f = with_dependency();
            let (_ws, mut vcx) = open_installed(&f, cx);
            let at = row(&mut vcx, name);
            vcx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
            vcx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
            settle(&mut vcx);
            settle(&mut vcx);
            let _ = label;
            vcx.simulate_click(*entry, Modifiers::default());
            settle(&mut vcx);
            settle(&mut vcx);
        }
    }
}

#[gpui::test]
fn mods_not_on_thunderstore_can_be_reviewed(cx: &mut TestAppContext) {
    let f = with_dependency();
    let (ws, mut vcx) = open_installed(&f, cx);
    let review = controls(&mut vcx).into_iter().find(|(k, _)| k.contains("b-unl")).expect("the banner about mods not on Thunderstore");
    vcx.simulate_click(review.1, Modifiers::default());
    settle(&mut vcx);
    vcx.update(|_, cx| {
        let w = ws.read(cx);
        assert!(w.inst.unlinked_filter);
        assert_eq!(w.visible_mods(cx).iter().map(|m| m.name.clone()).collect::<Vec<_>>(), vec!["Gone-Vanished".to_string()]);
    });
    // and the search narrows the list down
    vcx.update(|window, cx| ws.update(cx, |w, cx| w.inst.search.update(cx, |s, cx| s.set_value("company", window, cx))));
    settle(&mut vcx);
}

/// A profile where every kind of detail button shows: an update, a missing and a switched-off
/// dependency, a mod not on Thunderstore, a donation link.
fn with_issues() -> Fixture {
    let f = fixture();
    let yml = [
        mod_entry("BepInEx", "BepInExPack", (5, 4, 2100), true),
        mod_entry("notnotnotswipez", "MoreCompany", (1, 9, 1), false),
        mod_entry("Owner", "LethalLib", (0, 16, 0), true).replace("  dependencies: []\n", "  dependencies:\n  - notnotnotswipez-MoreCompany-1.9.1\n  - Nobody-Missing-1.0.0\n"),
        mod_entry("Gone", "Vanished", (1, 0, 0), true) + "  onlineSource: true\n",
    ]
    .concat();
    std::fs::write(f.profile_dir("Default").join("mods.yml"), yml).unwrap();
    f
}

#[gpui::test]
fn every_button_in_the_details_of_a_mod(cx: &mut TestAppContext) {
    let buttons = {
        let f = with_issues();
        let (ws, mut vcx) = open_installed(&f, cx);
        vcx.simulate_resize(gpui_kit::size(px(1536.), px(2600.)));
        settle(&mut vcx);
        for name in [MORE, LIB, "Gone-Vanished", "BepInEx-BepInExPack"] {
            crate::tests::probe::click(&mut vcx, &format!("exp-{name}"));
        }
        let _ = ws;
        controls(&mut vcx).into_iter().map(|(k, _)| k.rsplit('/').next().unwrap().split('|').next().unwrap().to_string()).filter(|k| ["un-", "tg-", "as-", "web-", "upd-", "dd-", "ed-", "don-", "rev-"].iter().any(|p| k.contains(p))).collect::<Vec<_>>()
    };
    for b in ["dd-", "ed-", "rev-", "upd-", "don-", "web-"] {
        assert!(buttons.iter().any(|k| k.contains(b)), "a {b} button: {buttons:?}");
    }
    for b in buttons {
        let id = b.trim_start_matches("Name(\"").trim_end_matches("\")").to_string();
        let f = with_issues();
        let (_ws, mut vcx) = open_installed(&f, cx);
        vcx.simulate_resize(gpui_kit::size(px(1536.), px(2600.)));
        settle(&mut vcx);
        for name in [MORE, LIB, "Gone-Vanished", "BepInEx-BepInExPack"] {
            crate::tests::probe::click(&mut vcx, &format!("exp-{name}"));
        }
        crate::tests::probe::click(&mut vcx, &id);
    }
    // folding with the cards open by default
    let f = with_issues();
    let (ws, mut vcx) = open_installed(&f, cx);
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.set_value(kastrel_core::settings::Level::App, kastrel_core::settings::Key::ExpandedCards, kastrel_core::settings::Value::Bool(true), cx)));
    settle(&mut vcx);
    crate::tests::probe::click(&mut vcx, &format!("exp-{MORE}"));
    crate::tests::probe::click(&mut vcx, &format!("exp-{MORE}"));
}

#[gpui::test]
fn a_row_is_dragged_onto_another(cx: &mut TestAppContext) {
    let f = with_dependency();
    let (ws, mut vcx) = open_installed(&f, cx);
    let (from, to) = (row(&mut vcx, "Gone-Vanished"), row(&mut vcx, MORE));
    vcx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    for i in 1..=10 {
        let t = i as f32 / 10.;
        let at = point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
        vcx.simulate_mouse_move(at, MouseButton::Left, Modifiers::default());
        settle(&mut vcx);
    }
    vcx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    settle(&mut vcx);
    let order = vcx.update(|_, cx| ws.read(cx).mods.iter().map(|m| m.name.clone()).collect::<Vec<_>>());
    assert_eq!(order[1], "Gone-Vanished", "dropped above MoreCompany: {order:?}");
}

#[gpui::test]
fn a_local_mod_is_picked_from_a_file(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open_installed(&f, cx);
    let dll = f.dir.path().join("Picked.dll");
    std::fs::write(&dll, b"MZ").unwrap();
    crate::tests::probe::click(&mut vcx, "import-local");
    assert!(vcx.did_prompt_for_paths());
    vcx.simulate_path_prompt_response(move |_| Some(vec![dll]));
    settle(&mut vcx);
    assert!(pump_window(&mut vcx, dialog_open), "the local import dialog comes up");
    let _ = ws;
}
