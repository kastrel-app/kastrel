//! The DeathLink note: where it goes, what it says, and that it leaves by itself.
use super::{show, GAP, H, SHOWN, SLIDE, W};
use crate::tests::ap_fakes::{calls, desktop, fake_desktop, h, Desktop, GAME, OTHER};
use crate::theme::Palette;
use gpui::{TestAppContext, VisualTestContext};
use gpui_kit::{AnyWindowHandle, App};
use kastrel_core::archipelago::client::Death;

fn death(source: &str, cause: &str, me: bool) -> Death {
    Death { source: source.into(), cause: cause.into(), me }
}

fn pal() -> Palette {
    Palette::new(true, "", false)
}

/// Draws the note's window once.
fn draw(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    let mut vcx = VisualTestContext::from_window(handle, cx);
    vcx.run_until_parked();
    vcx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

fn open(cx: &mut TestAppContext) -> usize {
    cx.update(|cx: &mut App| cx.windows().len())
}

#[gpui::test]
fn a_note_sits_in_the_games_corner_and_goes_by_itself(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    fake_desktop(Desktop::default());
    let first = cx.update(|cx| show(death("Mag", "fell into a pit", false), pal(), Some(h(GAME)), None, cx)).expect("a window");
    cx.run_until_parked();
    draw(cx, first);
    // the game's window is 1600 by 900 at (100, 50): bottom left corner, 24 px from the edges
    let placed = calls();
    let want = format!("place a0 {},{},{},{}", 100 + GAP as i32, 950 - GAP as i32 - H as i32, 100 + GAP as i32 + W as i32, 950 - GAP as i32);
    assert!(placed.contains(&want), "{placed:?}");
    assert!(placed.contains(&"click_through a0 true".to_string()) && placed.contains(&"show_inactive a0".to_string()), "{placed:?}");
    assert_eq!(open(cx), 1);

    // a new death replaces the note still showing; without a usable game window it goes on the screen
    desktop(|d| {
        d.client.insert(OTHER, gpui_kit_rect(0, 0, 200, 100));
        d.scale = 1.5;
    });
    let second = cx.update(|cx| show(death("Justin", "", true), pal(), Some(h(OTHER)), Some(first), cx)).expect("a window");
    cx.run_until_parked();
    draw(cx, second);
    assert_eq!(open(cx), 1);
    let s = |v: f32| (v * 1.5).round() as i32;
    assert!(calls().contains(&format!("place a0 {},{},{},{}", s(GAP), 1440 - s(GAP) - s(H), s(GAP) + s(W), 1440 - s(GAP))));

    // it stays a few seconds, then slides out and closes
    cx.executor().advance_clock(SHOWN);
    cx.run_until_parked();
    // sliding out
    assert_eq!(open(cx), 1);
    draw(cx, second);
    cx.executor().advance_clock(SLIDE);
    cx.run_until_parked();
    assert_eq!(open(cx), 0);
}

#[gpui::test]
fn without_a_window_handle_the_note_stays_where_it_opened(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    fake_desktop(Desktop { handles: false, ..Desktop::default() });
    let note = cx.update(|cx| show(death("Mag", "", false), pal(), None, None, cx)).expect("a window");
    cx.run_until_parked();
    draw(cx, note);
    assert!(calls().is_empty());
    // a game window too small to hold it: the screen it is on instead
    fake_desktop(Desktop::default());
    desktop(|d| d.client.insert(GAME, gpui_kit_rect(0, 0, 300, 200)));
    let note = cx.update(|cx| show(death("Mag", "", false), pal(), Some(h(GAME)), Some(note), cx)).expect("a window");
    cx.run_until_parked();
    draw(cx, note);
    assert!(calls().iter().any(|c| c.starts_with("place a0 24,")), "on the screen's left edge");
}

fn gpui_kit_rect(left: i32, top: i32, right: i32, bottom: i32) -> crate::platform_win::Rect {
    crate::platform_win::Rect { left, top, right, bottom }
}
