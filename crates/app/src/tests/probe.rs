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

/// Clicks the control `id` and lets what it started run (menus come up a frame later).
pub fn click(vcx: &mut VisualTestContext, id: &str) {
    let Some(s) = find(vcx, id).into_iter().next() else { panic!("no control {id}; there are:\n{}", ids(vcx)) };
    vcx.simulate_click(s.bounds().center(), Modifiers::default());
    settle(vcx);
    settle(vcx);
}

/// Where the element `id` (a control, or an element registered for queries) was painted.
pub fn bounds(vcx: &mut VisualTestContext, id: &str) -> Option<Bounds<Pixels>> {
    find(vcx, id).first().map(|s| s.bounds())
}

/// Right-clicks the control `id` (opens its context menu).
pub fn right_click(vcx: &mut VisualTestContext, id: &str) {
    let b = bounds(vcx, id).unwrap_or_else(|| panic!("no control {id}; there are:
{}", ids(vcx)));
    vcx.simulate_mouse_down(b.center(), MouseButton::Right, Modifiers::default());
    vcx.simulate_mouse_up(b.center(), MouseButton::Right, Modifiers::default());
    settle(vcx);
    settle(vcx);
}

/// Clicks the menu entry (or any control) labelled `label`.
pub fn click_label(vcx: &mut VisualTestContext, label: &str) {
    let all: Vec<ElementSnapshot> = vcx.update(|window, _| snapshots(window));
    let Some(s) = all.into_iter().find(|s| s.visible() && s.label() == Some(label) && s.bounds().size.width > gpui_kit::px(1.)) else {
        panic!("no control labelled {label}; there are:\n{}", ids(vcx))
    };
    vcx.simulate_click(s.bounds().center(), Modifiers::default());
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

/// Types `text` into the focused input as keystrokes would (fires change events).
pub fn type_text(vcx: &mut VisualTestContext, text: &str) {
    vcx.simulate_input(text);
    settle(vcx);
}
