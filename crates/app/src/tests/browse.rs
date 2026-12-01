//! Browsing Thunderstore: the search, each card's menu, the detail pop-up with its readme,
//! changelog and dependencies, and the page while the list is missing. A child of
//! `pages::browse`.
use crate::state::Page;
use crate::tests::crawl::controls;
use crate::tests::harness::*;
use crate::workspace::Workspace;
use gpui::{TestAppContext, VisualTestContext};
use gpui_kit::{point, px, Entity, Modifiers, MouseButton, Pixels, Point};

fn open_browse(f: &Fixture, cx: &mut TestAppContext) -> (Entity<Workspace>, VisualTestContext) {
    let (ws, mut vcx) = open(f, cx);
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.navigate(Page::Browse, cx)));
    settle(&mut vcx);
    (ws, vcx)
}

fn right_click(vcx: &mut VisualTestContext, at: Point<Pixels>) {
    vcx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    vcx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    settle(vcx);
    settle(vcx);
}

fn menu(vcx: &mut VisualTestContext) -> Vec<(String, Point<Pixels>)> {
    controls(vcx).into_iter().filter(|(k, _)| k.contains("Integer(")).collect()
}

#[gpui::test]
fn the_search_narrows_the_list(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open_browse(&f, cx);
    vcx.simulate_keystrokes("ctrl-f");
    vcx.simulate_input("company");
    settle(&mut vcx);
    vcx.update(|_, cx| assert_eq!(ws.read(cx).browse.filter.search, "company"));
    vcx.simulate_input(" nothing like it");
    settle(&mut vcx);
}

#[gpui::test]
fn every_entry_of_a_cards_menu(cx: &mut TestAppContext) {
    let f = fixture();
    let (_ws, mut vcx) = open_browse(&f, cx);
    // the first card, a control of its own
    let card = crate::tests::probe::bounds(&mut vcx, "pkg#0").expect("the first card").center();
    right_click(&mut vcx, card);
    let entries = menu(&mut vcx);
    assert!(entries.len() >= 5, "{entries:?}");
    for (_, entry) in entries {
        let f = fixture();
        let (ws, mut vcx) = open_browse(&f, cx);
        right_click(&mut vcx, card);
        vcx.simulate_click(entry, Modifiers::default());
        settle(&mut vcx);
        settle(&mut vcx);
        let _ = ws;
    }
}

#[gpui::test]
fn the_detail_shows_readme_changelog_and_dependencies(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open_browse(&f, cx);
    let name = "notnotnotswipez-MoreCompany";
    for (tab, doc) in [(0, Ok("# MoreCompany\nMore players.".to_string())), (1, Ok("<h1>Changes</h1><p>Fixed</p>".to_string())), (0, Err(kastrel_core::Error::new("x", "not found")))] {
        vcx.update(|window, cx| {
            ws.update(cx, |w, cx| {
                w.open_detail(name, window, cx);
                w.browse.tab = tab;
                let kind = if tab == 0 { "readme" } else { "changelog" };
                w.browse.readme.insert(format!("{name}/{kind}"), doc.clone());
            })
        });
        settle(&mut vcx);
    }
    // the dependencies tab, for a mod with and one without any
    for n in [name, "BepInEx-BepInExPack"] {
        vcx.update(|window, cx| ws.update(cx, |w, cx| {
            w.open_detail(n, window, cx);
            w.browse.tab = 2;
        }));
        settle(&mut vcx);
    }
    // the tabs fetch what they show (the sandbox has no network: the error is shown)
    for tab in controls(&mut vcx).into_iter().filter(|(k, _)| k.contains("tab")) {
        vcx.simulate_click(tab.1, Modifiers::default());
        settle(&mut vcx);
    }
    assert!(pump(&mut vcx, &ws, |w| w.browse.readme.keys().any(|k| k.ends_with("/changelog"))));
    // Esc closes it
    vcx.simulate_keystrokes("escape");
    settle(&mut vcx);
    vcx.update(|_, cx| assert!(ws.read(cx).browse.detail.is_none()));
    // a package that is not in the list shows nothing
    vcx.update(|window, cx| ws.update(cx, |w, cx| w.open_detail("Nobody-Nothing", window, cx)));
    settle(&mut vcx);
}

#[gpui::test]
fn without_a_list_the_page_waits_or_offers_to_try_again(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open_browse(&f, cx);
    vcx.update(|_, cx| ws.update(cx, |w, _| {
        w.packages.clear();
        w.sync.entry(GAME.into()).or_default().label = Some("Fetching the mod list".into());
    }));
    settle(&mut vcx);
    vcx.update(|_, cx| ws.update(cx, |w, _| {
        let s = w.sync.entry(GAME.into()).or_default();
        s.label = None;
        s.error = Some(kastrel_core::Error::new("offline", "no network"));
    }));
    settle(&mut vcx);
    let retry = controls(&mut vcx).into_iter().find(|(k, _)| k.contains("retry")).expect("a button to try again");
    vcx.simulate_click(retry.1, Modifiers::default());
    settle(&mut vcx);
    // a filter that matches nothing
    vcx.update(|_, cx| ws.update(cx, |w, _| {
        w.packages.clear();
    }));
    let (ws, mut vcx) = open_browse(&f, cx);
    vcx.update(|_, cx| ws.update(cx, |w, _| w.browse.filter.search = "no mod is called like this".into()));
    settle(&mut vcx);
}
