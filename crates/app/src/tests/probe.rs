//! Finding and pressing what a window shows by its id: controls (buttons, checkboxes, inputs)
//! through the kit's registrations, and elements registered for queries. Used by the dialog,
//! profile, config and crop tests.
use super::harness::settle;
use crate::workspace::Workspace;
use gpui::VisualTestContext;
use gpui_kit::base::test_support::{snapshots, ElementSnapshot};
use gpui_kit::component::WindowExt as _;
use gpui_kit::{Bounds, ElementId, Entity, Modifiers, MouseButton, Pixels};

/// Whether the snapshot's own id (the last one of its path that is not a view) is `id`.
fn is(s: &ElementSnapshot, id: &str) -> bool {
    s.path()
        .iter()
        .rev()
        .find(|e| !matches!(e, ElementId::View(_)))
        .map(|e| match e {
            ElementId::Name(n) => n.as_ref() == id,
            ElementId::NamedInteger(n, i) => n.as_ref() == id || format!("{n}#{i}") == id,
            other => format!("{other:?}").contains(&format!("\"{id}\"")),
        })
        .unwrap_or(false)
}

/// Every painted, visible control called `id` (`name` or `name#index`).
pub fn find(vcx: &mut VisualTestContext, id: &str) -> Vec<ElementSnapshot> {
    let mut all: Vec<ElementSnapshot> = vcx.update(|window, _| snapshots(window));
    all.retain(|s| s.visible() && is(s, id) && s.bounds().size.width > gpui_kit::px(1.));
    all
}

pub fn has(vcx: &mut VisualTestContext, id: &str) -> bool {
    !find(vcx, id).is_empty()
}

/// Whether the control `id` is shown and can be used.
pub fn enabled(vcx: &mut VisualTestContext, id: &str) -> bool {
    find(vcx, id).first().map(|s| s.disabled() != Some(true)).unwrap_or(false)
}

fn ids(vcx: &mut VisualTestContext) -> String {
    super::crawl::controls(vcx).into_iter().map(|(k, _)| k).collect::<Vec<_>>().join("\n")
}

/// Where the control picked by `pick` stands once it stopped moving. Dialogs and menus slide
/// and scale in and out by the wall clock, not the test clock, so on a busy machine a control
/// can still be on its way when it is clicked; a click there would miss it.
fn steady(vcx: &mut VisualTestContext, what: &str, pick: impl Fn(&[ElementSnapshot]) -> Option<Bounds<Pixels>>) -> Bounds<Pixels> {
    let start = std::time::Instant::now();
    let mut last: Option<Bounds<Pixels>> = None;
    loop {
        let all: Vec<ElementSnapshot> = vcx.update(|window, _| snapshots(window));
        let now = pick(&all);
        match (now, last) {
            (Some(b), Some(l)) if b == l => return b,
            (None, _) if start.elapsed() > std::time::Duration::from_secs(10) => panic!("no control {what}; there are:\n{}", ids(vcx)),
            (Some(b), _) if start.elapsed() > std::time::Duration::from_secs(30) => return b,
            _ => {}
        }
        last = now;
        std::thread::sleep(std::time::Duration::from_millis(16));
        vcx.executor().advance_clock(std::time::Duration::from_millis(16));
        settle(vcx);
    }
}

/// Waits until nothing in the window moves any more (see [`steady`]), at most 30 seconds.
pub fn still(vcx: &mut VisualTestContext) {
    let start = std::time::Instant::now();
    let layout = |vcx: &mut VisualTestContext| -> Vec<Bounds<Pixels>> { vcx.update(|window, _| snapshots(window)).iter().filter(|s| s.visible()).map(|s| s.bounds()).collect() };
    let mut last = layout(vcx);
    while start.elapsed() < std::time::Duration::from_secs(30) {
        std::thread::sleep(std::time::Duration::from_millis(16));
        vcx.executor().advance_clock(std::time::Duration::from_millis(16));
        settle(vcx);
        let now = layout(vcx);
        if now == last {
            return;
        }
        last = now;
    }
}

fn steady_id(vcx: &mut VisualTestContext, id: &str) -> Bounds<Pixels> {
    steady(vcx, id, |all| all.iter().find(|s| s.visible() && is(s, id) && s.bounds().size.width > gpui_kit::px(1.)).map(|s| s.bounds()))
}

/// Clicks the control `id` and lets what it started run (menus come up a frame later).
pub fn click(vcx: &mut VisualTestContext, id: &str) {
    let b = steady_id(vcx, id);
    vcx.simulate_click(b.center(), Modifiers::default());
    settle(vcx);
    settle(vcx);
}

/// Where the element `id` (a control, or an element registered for queries) was painted.
pub fn bounds(vcx: &mut VisualTestContext, id: &str) -> Option<Bounds<Pixels>> {
    find(vcx, id).first().map(|s| s.bounds())
}

/// Right-clicks the control `id` (opens its context menu).
pub fn right_click(vcx: &mut VisualTestContext, id: &str) {
    let b = steady_id(vcx, id);
    vcx.simulate_mouse_down(b.center(), MouseButton::Right, Modifiers::default());
    vcx.simulate_mouse_up(b.center(), MouseButton::Right, Modifiers::default());
    settle(vcx);
    settle(vcx);
}

/// Clicks the menu entry (or any control) labelled `label`.
pub fn click_label(vcx: &mut VisualTestContext, label: &str) {
    let b = steady(vcx, &format!("labelled {label}"), |all| {
        all.iter().find(|s| s.visible() && s.label() == Some(label) && s.bounds().size.width > gpui_kit::px(1.)).map(|s| s.bounds())
    });
    vcx.simulate_click(b.center(), Modifiers::default());
    settle(vcx);
    settle(vcx);
}

/// Whether a dialog is open.
pub fn dialog_open(vcx: &mut VisualTestContext) -> bool {
    vcx.update(|window, cx| window.has_active_dialog(cx))
}

/// Whether the error dialog shows.
pub fn error_shown(vcx: &mut VisualTestContext) -> bool {
    has(vcx, "err-ok")
}

/// Runs the app clock (and so the workspace's message loop) until `done` holds or `secs` pass.
pub fn wait(vcx: &mut VisualTestContext, ws: &Entity<Workspace>, secs: u64, done: impl Fn(&Workspace) -> bool) -> bool {
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(secs) {
        vcx.executor().advance_clock(std::time::Duration::from_millis(60));
        settle(vcx);
        if vcx.update(|_, cx| done(ws.read(cx))) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    false
}

/// Runs the app clock until `done` holds for the window (or `secs` pass).
pub fn wait_ui(vcx: &mut VisualTestContext, secs: u64, done: impl Fn(&mut VisualTestContext) -> bool) -> bool {
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(secs) {
        vcx.executor().advance_clock(std::time::Duration::from_millis(60));
        settle(vcx);
        if done(vcx) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    false
}

/// Puts `text` into the input `input`.
pub fn type_into(vcx: &mut VisualTestContext, input: &Entity<gpui_kit::component::input::InputState>, text: &str) {
    let text = text.to_string();
    vcx.update(|window, cx| input.update(cx, |s, cx| s.set_value(text, window, cx)));
    settle(vcx);
}

