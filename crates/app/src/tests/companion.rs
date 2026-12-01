//! The companion window over the made-up room of `dev::demo_state`: every tab, both trees,
//! every pop-up, wide and narrow, crawled.
use super::{tree, Companion, Detail, GameArt, Tab};
use crate::tests::crawl::{controls, crawl_with};
use crate::tests::harness::settle;
use crate::theme::Palette;
use gpui::{TestAppContext, VisualTestContext};
use gpui_kit::{px, size, AppContext as _, Bounds, Context, Entity, Window, WindowBounds, WindowOptions};
use std::cell::RefCell;
use kastrel_core::archipelago::client::{Feed, Target};

type Setup = fn(&mut Companion, &mut Window, &mut Context<Companion>);

/// A companion window `w` wide on the made-up room, put into the state `setup` makes.
pub fn open(cx: &mut TestAppContext, w: f32, setup: Setup) -> (Box<dyn std::any::Any>, VisualTestContext) {
    kastrel_core::sandbox::enable();
    cx.update(gpui_kit::init);
    let dir = tempfile::tempdir().unwrap();
    let paths = kastrel_core::paths::Paths::new(dir.path().join("data"), dir.path().join("app"));
    let eco = kastrel_core::ecosystem::Ecosystem::bundled();
    let (cache, art) = (paths.archipelago_packages(), GameArt::from(&eco, &paths));
    let pal = Palette::new(true, "", false);
    // nobody listens there, and the made-up room takes its place anyway
    let target = Target { host: "127.0.0.1".into(), port: 1, slot: "Justin".into(), password: String::new() };
    let opts = WindowOptions { window_bounds: Some(WindowBounds::Windowed(Bounds::new(Default::default(), size(px(w), px(940.))))), ..Default::default() };
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(opts, cx, move |window, cx| {
                cx.new(|cx| {
                    let mut c = Companion::new(target, cache, None, pal, "Justin · Lethal Company".into(), art, window, cx);
                    c._viewer = None;
                    c.feed = Feed::fixed(crate::dev::demo_state());
                    setup(&mut c, window, cx);
                    c
                })
            })
        })
        .unwrap();
    VIEW.with(|v| *v.borrow_mut() = Some(view));
    let mut vcx = VisualTestContext::from_window(handle, cx);
    settle(&mut vcx);
    (Box::new(dir), vcx)
}

thread_local! {
    /// The companion the last [`open`] made, for [`print`].
    pub(super) static VIEW: RefCell<Option<Entity<Companion>>> = const { RefCell::new(None) };
}

/// What the companion shows: page, pop-up, what is folded open, the switches.
pub fn print(vcx: &mut VisualTestContext) -> String {
    let Some(view) = VIEW.with(|v| v.borrow().clone()) else { return String::new() };
    vcx.update(|_, cx| {
        let c = view.read(cx);
        let mut open: Vec<_> = c.tree_open.iter().chain(c.expanded.iter()).cloned().collect();
        open.sort();
        format!(
            "{:?} {:?} {:?} {:?} {} {} {} {} {} {}",
            c.tab, c.detail, c.tree_side, open, c.only_mine, c.world_everything, c.world_done, c.tree_everything, c.back.len(), c.overlay.is_some()
        )
    })
}

macro_rules! scene {
    ($name:ident, $w:expr, $depth:expr, |$c:ident, $window:ident, $cx:ident| $body:expr) => {
        #[gpui::test]
        fn $name(cx: &mut TestAppContext) {
            fn setup($c: &mut Companion, $window: &mut Window, $cx: &mut Context<Companion>) {
                let _ = (&$window, &$cx);
                $body;
            }
            let n = crawl_with(cx, stringify!($name), &|cx| open(cx, $w, setup), $depth);
            eprintln!("{}: {n} clicks", stringify!($name));
        }
    };
}

scene!(overview, 760., 2, |c, window, cx| c.tab = Tab::Overview);
scene!(overview_narrow, 552., 2, |c, window, cx| c.tab = Tab::Overview);
scene!(items, 760., 2, |c, window, cx| c.tab = Tab::Items);
scene!(world, 760., 2, |c, window, cx| c.tab = Tab::World);
scene!(world_everything, 760., 2, |c, window, cx| {
    c.tab = Tab::World;
    c.world_everything = true;
    c.world_done = true;
});
scene!(tree_needs, 760., 2, |c, window, cx| c.tab = Tab::Tree);
scene!(tree_needs_narrow, 552., 2, |c, window, cx| c.tab = Tab::Tree);
scene!(tree_waits, 760., 2, |c, window, cx| {
    c.tab = Tab::Tree;
    c.tree_side = tree::TreeSide::Waits;
});
scene!(tree_waits_narrow_everything, 552., 2, |c, window, cx| {
    c.tab = Tab::Tree;
    c.tree_side = tree::TreeSide::Waits;
    c.tree_everything = true;
});
scene!(tree_opened, 760., 2, |c, window, cx| {
    c.tab = Tab::Tree;
    for k in ["#start", "#me", "#unknown", "Mag", "Ana", "Robin"] {
        c.tree_open.insert(k.into());
    }
});
scene!(detail_item, 760., 2, |c, window, cx| c.open(Detail::Item("Jetpack".into()), cx));
scene!(detail_place, 760., 2, |c, window, cx| c.open(Detail::Place(11), cx));
scene!(detail_player, 760., 2, |c, window, cx| c.open(Detail::Player("Mag".into()), cx));
scene!(detail_players, 760., 2, |c, window, cx| c.open(Detail::Players, cx));
scene!(detail_chat, 760., 2, |c, window, cx| c.open(Detail::Chat, cx));

#[gpui::test]
fn the_tree_searches(cx: &mut TestAppContext) {
    let (_keep, mut vcx) = open(cx, 760., |c, window, cx| {
        c.tab = Tab::Tree;
        c.search.update(cx, |s, cx| s.set_value("jetpack", window, cx));
    });
    assert!(!controls(&mut vcx).is_empty());
    let (_keep, mut vcx) = open(cx, 760., |c, window, cx| {
        c.tab = Tab::Tree;
        c.search.update(cx, |s, cx| s.set_value("nothing like this", window, cx));
    });
    settle(&mut vcx);
}
