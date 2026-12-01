//! Clicks every control a view shows, each from a fresh window, and then every control that
//! click brought up (a dialog, a menu). It asserts nothing but that nothing panics; the
//! targeted tests check what the clicks do.
use super::harness::*;
use crate::workspace::Workspace;
use gpui::{TestAppContext, VisualTestContext};
use gpui_kit::base::test_support::{snapshots, ElementSnapshot};
use gpui_kit::{Context, ElementId, Entity, Modifiers, Point, Pixels, Window};
use std::collections::BTreeSet;

/// Puts a fresh window into the state the crawl starts from.
pub type Setup = fn(&mut Workspace, &mut Window, &mut Context<Workspace>);

/// A control, named by its place in the element tree (without view ids, which change from
/// window to window) and its label.
fn key(s: &ElementSnapshot) -> String {
    let path: Vec<String> = s
        .path()
        .iter()
        .filter(|id| !matches!(id, ElementId::View(_)))
        // numbered ids (inputs) count differently in every window
        .map(|id| match id {
            ElementId::NamedInteger(name, _) => format!("{name}#"),
            other => format!("{other:?}"),
        })
        .collect();
    format!("{}|{}", path.join("/"), s.label().unwrap_or_default())
}

/// The visible controls of the window, top to bottom.
pub fn controls(vcx: &mut VisualTestContext) -> Vec<(String, Point<Pixels>)> {
    let mut all: Vec<ElementSnapshot> = vcx.update(|window, _| snapshots(window));
    all.retain(|s| s.visible() && s.role().is_some() && s.disabled() != Some(true) && s.bounds().size.width > gpui_kit::px(1.) && s.bounds().size.height > gpui_kit::px(1.));
    all.sort_by(|a, b| (a.bounds().origin.y, a.bounds().origin.x).partial_cmp(&(b.bounds().origin.y, b.bounds().origin.x)).unwrap());
    let mut seen = BTreeSet::new();
    all.into_iter().filter_map(|s| seen.insert(key(&s)).then(|| (key(&s), s.bounds().center()))).collect()
}

/// A fresh fixture and window in the state `setup` puts it.
pub fn fresh(cx: &mut TestAppContext, setup: Setup) -> (Fixture, Entity<Workspace>, VisualTestContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    vcx.update(|window, cx| ws.update(cx, |w, cx| setup(w, window, cx)));
    settle(&mut vcx);
    (f, ws, vcx)
}

fn close(mut vcx: VisualTestContext) {
    vcx.update(|window, _| window.remove_window());
    vcx.run_until_parked();
}

fn click(vcx: &mut VisualTestContext, at: Point<Pixels>) {
    // what was clicked before may still be sliding in or out (by the wall clock)
    super::probe::still(vcx);
    vcx.simulate_click(at, Modifiers::default());
    // menus and popovers come up a frame later
    settle(vcx);
    settle(vcx);
    super::probe::still(vcx);
}

/// Clicks every control of the view `setup` makes, and down to `depth` levels every control
/// a click brings up (1: the view only; 3: a menu, its entry, the dialog that opens).
/// Returns how many clicks it made.
pub fn crawl(cx: &mut TestAppContext, name: &str, setup: Setup, depth: usize) -> usize {
    crawl_with(
        cx,
        name,
        &move |cx| {
            let (f, ws, vcx) = fresh(cx, setup);
            (Box::new((f, ws)) as Box<dyn std::any::Any>, vcx)
        },
        depth,
    )
}

/// Opens a fresh window of any kind, with whatever has to live as long as it.
pub type Make<'a> = &'a dyn Fn(&mut TestAppContext) -> (Box<dyn std::any::Any>, VisualTestContext);

/// Like [`crawl`], for a window `make` opens.
pub fn crawl_with(cx: &mut TestAppContext, name: &str, make: Make, depth: usize) -> usize {
    let mut clicks = 0;
    explore(cx, name, make, &[], &BTreeSet::new(), depth, &mut clicks);
    clicks
}

fn explore(cx: &mut TestAppContext, name: &str, setup: Make, path: &[(String, Point<Pixels>)], known: &BTreeSet<String>, depth: usize, clicks: &mut usize) {
    let (_keep, mut vcx) = setup(cx);
    for (_, at) in path {
        click(&mut vcx, *at);
    }
    let here = controls(&mut vcx);
    close(vcx);
    let here_keys: BTreeSet<String> = here.iter().map(|(k, _)| k.clone()).collect();
    for (k, at) in here.iter().filter(|(k, _)| !known.contains(k)) {
        let trail: Vec<&str> = path.iter().map(|(k, _)| k.rsplit('/').next().unwrap_or(k)).chain([k.rsplit('/').next().unwrap_or(k)]).collect();
        eprintln!("[{name}] {}", trail.join(" > "));
        let (_keep, mut vcx) = setup(cx);
        for (_, at) in path {
            click(&mut vcx, *at);
        }
        click(&mut vcx, *at);
        *clicks += 1;
        let opened = controls(&mut vcx).iter().any(|(k2, _)| !here_keys.contains(k2));
        close(vcx);
        if depth > 1 && opened {
            let mut next = path.to_vec();
            next.push((k.clone(), *at));
            explore(cx, name, setup, &next, &here_keys, depth - 1, clicks);
        }
    }
}
