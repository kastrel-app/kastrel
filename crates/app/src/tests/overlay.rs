//! The overlay over a game, on a made-up desktop: the key, the note after the start, pinning,
//! dragging, leaving for another program, the bar and the chat column.
use super::{bounds, demo_game, hint_bounds, staged, Mode, CHAT_W, MAIN_W, SIDE_GAP, SLIDE_OUT, TWO_COLUMNS};
use crate::companion::{overlay_options, overlay_window_opened, Companion, Detail, GameArt, OverlayChanged, Tab};
use crate::platform_win::Rect;
use crate::tests::ap_fakes::{calls, desktop, fake_desktop, h, Desktop, GAME, OTHER, OWN};
use crate::tests::harness::settle;
use crate::theme::Palette;
use gpui::{TestAppContext, VisualTestContext};
use gpui_kit::base::test_support::snapshots;
use gpui_kit::{div, px, size, AppContext as _, Bounds, Entity, InteractiveElement as _, Modifiers, WindowBounds};
use kastrel_core::archipelago::client::{Feed, LogLine, Part, PartKind, State, Target};
use kastrel_core::archipelago::proxy::Proxy;
use kastrel_core::settings::OverlaySettings;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

const HEIGHT: f32 = 900.;

struct Open {
    view: Entity<Companion>,
    vcx: VisualTestContext,
    /// How often the overlay said its settings changed.
    changed: Rc<Cell<usize>>,
    _keep: (tempfile::TempDir, Proxy),
}

impl Open {
    fn with<R>(&mut self, f: impl FnOnce(&mut Companion, &mut gpui_kit::Window, &mut gpui_kit::Context<Companion>) -> R) -> R {
        let view = self.view.clone();
        let out = self.vcx.update(|window, cx| view.update(cx, |c, cx| f(c, window, cx)));
        settle(&mut self.vcx);
        out
    }
    fn mode(&mut self) -> Mode {
        self.with(|c, _, _| c.overlay.as_ref().unwrap().mode)
    }
    fn prefs(&mut self) -> OverlaySettings {
        self.with(|c, _, _| c.overlay.as_ref().unwrap().prefs.clone())
    }
    fn key(&mut self, games: Option<Vec<u32>>) {
        self.with(|c, window, cx| c.overlay_hotkey(games, window, cx));
    }
    /// Where the control `id` is drawn, if it is.
    fn bounds(&mut self, id: &str) -> Option<gpui_kit::Bounds<gpui_kit::Pixels>> {
        let name = format!("Name(\"{id}\")");
        self.vcx.update(|window, _| snapshots(window).into_iter().find(|s| s.visible() && s.role().is_some() && s.path().last().is_some_and(|p| format!("{p:?}") == name)).map(|s| s.bounds()))
    }
    fn at(&mut self, id: &str) -> gpui_kit::Point<gpui_kit::Pixels> {
        self.bounds(id).unwrap_or_else(|| panic!("{id} is not shown")).center()
    }
    /// Click the control `id`.
    fn press(&mut self, id: &str) {
        let at = self.at(id);
        self.click_at(at);
    }
    fn click_at(&mut self, at: gpui_kit::Point<gpui_kit::Pixels>) {
        self.vcx.simulate_click(at, Modifiers::default());
        settle(&mut self.vcx);
    }
    /// Rest the mouse on the control `id` until its tooltip shows.
    fn hover(&mut self, id: &str) {
        let at = self.at(id);
        self.vcx.simulate_mouse_move(at, None, Modifiers::default());
        self.wait(Duration::from_secs(1));
    }
    fn wait(&mut self, d: Duration) {
        self.vcx.executor().advance_clock(d);
        settle(&mut self.vcx);
    }
    /// Let the slides end, and draw again.
    fn after_slide(&mut self) {
        for _ in 0..4 {
            self.vcx.executor().advance_clock(Duration::from_millis(200));
            settle(&mut self.vcx);
        }
    }
}

fn line(kind: &str, text: &str, mine: bool) -> LogLine {
    LogLine { time: chrono::Local::now(), kind: kind.into(), parts: vec![Part { text: text.into(), kind: PartKind::Text }], mine }
}

/// The made-up room with a few lines of chat.
fn room() -> State {
    let mut st = crate::dev::demo_state();
    st.log = [line("Chat", "Mag: hello", false), line("ItemSend", "Mag sent Shovel to Justin", true), line("ServerChat", "[Server]: hi", false)].into_iter().collect();
    st
}

/// The companion as the overlay, `w` wide, over the room of a proxy nobody connects to.
fn open(cx: &mut TestAppContext, w: f32, prefs: OverlaySettings) -> Open {
    kastrel_core::sandbox::enable();
    cx.update(gpui_kit::init);
    let dir = tempfile::tempdir().unwrap();
    let paths = kastrel_core::paths::Paths::new(dir.path().join("data"), dir.path().join("app"));
    let eco = kastrel_core::ecosystem::Ecosystem::bundled();
    let (cache, art) = (paths.archipelago_packages(), GameArt::from(&eco, &paths));
    let target = Target { host: "127.0.0.1".into(), port: 1, slot: "Justin".into(), password: String::new() };
    let proxy = Proxy::start(target.clone(), 0, cache.clone()).unwrap();
    let through = Some((proxy.feed(), Some(proxy.port), proxy.watch()));
    let watcher = proxy.watcher();
    let pal = Palette::new(true, "", false);
    let (handle, view) = cx
        .update(|cx| {
            let mut opts = overlay_options(cx);
            opts.window_bounds = Some(WindowBounds::Windowed(Bounds::new(Default::default(), size(px(w), px(HEIGHT)))));
            gpui_kit::open_window(opts, cx, move |window, cx| {
                cx.new(|cx| {
                    let c = Companion::new(target, cache, through, pal, "Justin · Lethal Company".into(), art, window, cx).into_overlay(prefs, Some(watcher));
                    Companion { feed: Feed::fixed(room()), ..c }
                })
            })
        })
        .unwrap();
    cx.update(|cx| overlay_window_opened(handle, cx));
    let changed = Rc::new(Cell::new(0));
    let count = changed.clone();
    cx.update(|cx| cx.subscribe(&view, move |_, _: &OverlayChanged, _| count.set(count.get() + 1)).detach());
    let mut vcx = VisualTestContext::from_window(handle, cx);
    settle(&mut vcx);
    Open { view, vcx, changed, _keep: (dir, proxy) }
}

fn game_rect() -> Rect {
    Rect { left: 100, top: 50, right: 1700, bottom: 950 }
}

#[gpui::test]
fn the_key_brings_it_over_the_game_and_puts_it_away(cx: &mut TestAppContext) {
    fake_desktop(Desktop::default());
    let mut o = open(cx, 1300., OverlaySettings::default());
    assert_eq!(calls(), vec!["no_frame a0"]);
    assert_eq!(o.mode(), Mode::Hidden);

    // called up over the game in front: it covers the game's window and follows it
    o.key(None);
    assert_eq!(o.mode(), Mode::Active);
    let rect = game_rect();
    assert_eq!(calls(), vec!["follow b0 a0".to_string(), format!("place a0 {},{},{},{}", rect.left, rect.top, rect.right, rect.bottom), "click_through a0 false".into(), "activate a0".into()]);
    assert_eq!(desktop(|d| d.followed.clone()), vec![rect]);
    o.after_slide();

    // the key belongs to the game: with another program in front it does nothing
    desktop(|d| d.front = Some(OTHER));
    o.key(Some(vec![4242]));
    assert_eq!(o.mode(), Mode::Active);
    assert!(calls().is_empty());
    // the game in front: away again, the game gets the keyboard back
    desktop(|d| d.front = Some(GAME));
    o.with(|c, _, cx| c.open(Detail::Players, cx));
    o.key(Some(vec![4242]));
    assert_eq!(o.mode(), Mode::Hidden);
    assert_eq!(calls(), vec!["click_through a0 true", "give_back b0"]);
    assert_eq!(o.changed.get(), 1);
    // it slides out, then hides and forgets the pop-up
    o.wait(SLIDE_OUT);
    assert_eq!(calls(), vec!["hide a0"]);
    assert_eq!(o.with(|c, _, _| c.detail.clone()), None);

    // called up again before it was gone: it stays
    o.key(None);
    calls();
    o.key(None);
    o.key(None);
    o.wait(SLIDE_OUT);
    assert_eq!(o.mode(), Mode::Active);
    assert!(!calls().contains(&"hide a0".to_string()));
}

#[gpui::test]
fn after_the_start_a_note_names_the_key(cx: &mut TestAppContext) {
    fake_desktop(Desktop::default());
    let mut o = open(cx, 1300., OverlaySettings::default());
    calls();
    // no window to go over: no note
    o.with(|c, window, cx| c.overlay_hint(h(OTHER), window, cx));
    assert_eq!(o.mode(), Mode::Hidden);
    o.with(|c, window, cx| c.overlay_hint(h(GAME), window, cx));
    assert_eq!(o.mode(), Mode::Hint);
    let r = hint_bounds(game_rect(), 1.);
    assert_eq!(calls(), vec!["follow b0 a0".to_string(), format!("place a0 {},{},{},{}", r.left, r.top, r.right, r.bottom), "click_through a0 true".into(), "show_inactive a0".into()]);
    // the note is all the window shows
    assert!(o.with(|c, _, _| c.render_overlay_hint().is_some()));
    // only once, while it is hidden
    o.with(|c, window, cx| c.overlay_hint(h(GAME), window, cx));
    assert!(calls().is_empty());
    // it goes by itself
    o.wait(Duration::from_secs(8));
    assert_eq!(o.mode(), Mode::Hidden);
    assert_eq!(calls(), vec!["hide a0"]);

    // the key while the note shows: the overlay comes, and the note's end leaves it alone
    o.with(|c, window, cx| c.overlay_hint(h(GAME), window, cx));
    o.key(None);
    assert_eq!(o.mode(), Mode::Active);
    o.wait(Duration::from_secs(8));
    assert_eq!(o.mode(), Mode::Active);
}

#[gpui::test]
fn pinned_it_stays_in_view_and_lets_the_game_have_the_keys(cx: &mut TestAppContext) {
    fake_desktop(Desktop::default());
    let mut o = open(cx, 1300., OverlaySettings { pinned: true, ..Default::default() });
    // hiding something hidden does nothing
    o.with(|c, _, cx| c.overlay_dismiss(cx));
    assert_eq!(o.changed.get(), 0);
    o.key(None);
    let slide = o.with(|c, _, _| c.overlay.as_ref().unwrap().slide);
    calls();
    o.key(None);
    assert_eq!(o.mode(), Mode::Pinned);
    assert_eq!(calls(), vec!["click_through a0 true", "give_back b0"]);
    o.after_slide();
    // the key takes it into use again, without sliding in anew and without moving it
    o.key(None);
    assert_eq!(o.mode(), Mode::Active);
    assert_eq!(o.with(|c, _, _| c.overlay.as_ref().unwrap().slide), slide);
    assert_eq!(calls(), vec!["click_through a0 false", "activate a0"]);
    // the X puts it away even when pinned, and pinning stays on
    o.with(|c, _, cx| c.overlay_dismiss(cx));
    assert_eq!(o.mode(), Mode::Hidden);
    assert!(o.prefs().pinned);
    // pinned, the X leaves the keyboard where it is
    o.key(None);
    o.key(None);
    calls();
    o.with(|c, _, cx| c.overlay_dismiss(cx));
    assert_eq!(calls(), vec!["click_through a0 true"]);
}

#[gpui::test]
fn it_follows_where_it_is_dragged_and_leaves_when_the_game_is_clicked(cx: &mut TestAppContext) {
    fake_desktop(Desktop::default());
    let mut o = open(cx, 1300., OverlaySettings::default());
    o.key(None);
    // the small panel starts a little away from the corner
    o.with(|c, window, cx| c.overlay_set(window, cx, |s| s.layout = "compact".into()));
    let p = o.prefs();
    assert_eq!((p.layout.as_str(), p.right, p.top), ("compact", 24, 24));
    let r = bounds(&p, game_rect(), 1.);
    assert!(calls().contains(&format!("place a0 {},{},{},{}", r.left, r.top, r.right, r.bottom)));
    assert_eq!(o.changed.get(), 1);
    // the same layout again: nothing moves
    o.with(|c, window, cx| c.overlay_set(window, cx, |s| s.opacity = 0.5));
    assert!(calls().is_empty());

    // the user drags it 100 px to the left and 30 down
    o.with(|c, _, cx| c.overlay_tick(cx));
    desktop(|d| d.window.insert(OWN, Rect { left: r.left - 100, top: r.top + 30, right: r.right - 100, bottom: r.bottom + 30 }));
    o.with(|c, _, cx| c.overlay_tick(cx));
    let p = o.prefs();
    assert_eq!((p.right, p.top), (124, 54));
    // the game moved along: that was not the user
    desktop(|d| {
        d.client.insert(GAME, Rect { left: 0, top: 0, right: 1600, bottom: 900 });
        d.window.insert(OWN, r);
    });
    o.with(|c, _, cx| c.overlay_tick(cx));
    assert_eq!((o.prefs().right, o.prefs().top), (124, 54));

    // a click into another program: after a moment it is put away, without taking the keyboard back
    desktop(|d| d.front = Some(OTHER));
    o.with(|c, _, cx| c.overlay_tick(cx));
    assert_eq!(o.mode(), Mode::Active, "just shown: that was the overlay taking the keyboard");
    o.with(|c, _, _| c.overlay.as_mut().unwrap().shown_at = std::time::Instant::now() - Duration::from_secs(1));
    o.with(|c, _, cx| c.overlay_tick(cx));
    assert_eq!(o.mode(), Mode::Active);
    calls();
    o.with(|c, _, cx| c.overlay_tick(cx));
    assert_eq!(o.mode(), Mode::Hidden);
    assert!(!calls().iter().any(|c| c.starts_with("give_back")));
    // hidden, there is nothing to look at; the window's own clock looks too
    o.with(|c, _, cx| c.overlay_tick(cx));
    o.wait(Duration::from_millis(400));
    assert_eq!(o.mode(), Mode::Hidden);

    // the small panel without a game window under it: the screen it is on
    desktop(|d| {
        d.front = Some(OTHER);
        d.client.clear();
    });
    o.key(None);
    let screen = desktop(|d| d.monitor.unwrap());
    let r = bounds(&o.prefs(), screen, 1.);
    assert!(calls().contains(&format!("place a0 {},{},{},{}", r.left, r.top, r.right, r.bottom)));
}

#[gpui::test]
fn the_side_layout_has_a_chat_column_that_folds(cx: &mut TestAppContext) {
    assert!(1300. >= TWO_COLUMNS);
    fake_desktop(Desktop::default());
    let mut o = open(cx, 1300., OverlaySettings::default());
    o.key(None);
    o.after_slide();
    // the chat is open, so all of it counts as read
    assert_eq!(o.with(|c, _, _| c.chat_seen), 2);
    // the arrow in the middle between the two cards folds the chat in
    let arrow = o.at("ov-chat-arrow");
    assert_eq!((f32::from(arrow.x), f32::from(arrow.y)), (1300. - SIDE_GAP - MAIN_W - SIDE_GAP / 2., HEIGHT / 2.));
    o.press("ov-chat-arrow");
    assert!(!o.prefs().chat_open);
    assert_eq!(o.changed.get(), 1);
    o.after_slide();
    // a new message while it is folded in: a dot on the arrow
    o.with(|c, _, _| {
        let mut st = room();
        st.log.push_back(line("Chat", "Mag: anyone?", false));
        c.feed = Feed::fixed(st);
    });
    assert_eq!(o.with(|c, _, _| c.chat_seen), 2);
    o.press("ov-chat-arrow");
    assert!(o.prefs().chat_open);
    o.after_slide();
    assert_eq!(o.with(|c, _, _| c.chat_seen), 3);

    // the bar on the main card: over the whole game, pin, hide; each says what it does
    let bar = o.at("ov-hide");
    assert!(f32::from(bar.x) > 1300. - SIDE_GAP - 40. && f32::from(bar.y) < SIDE_GAP + 40., "top right of the card: {bar:?}");
    for id in ["ov-hide", "ov-pin", "ov-full", "ov-chat-arrow"] {
        o.hover(id);
    }
    o.with(|c, window, cx| c.overlay_set(window, cx, |s| s.chat_open = false));
    o.hover("ov-chat-arrow");
    o.with(|c, window, cx| c.overlay_set(window, cx, |s| s.chat_open = true));
    o.press("ov-pin");
    assert!(o.prefs().pinned, "the pin");
    o.press("ov-pin");
    assert!(!o.prefs().pinned);
    o.press("ov-full");
    assert_eq!(o.prefs().layout, "full");
    o.after_slide();
    // over the whole game the panel stands in the middle, at most 820 wide
    let full = o.at("ov-full");
    assert!(f32::from(full.x) < (1300. + 820.) / 2., "{full:?}");
    o.press("ov-full");
    assert_eq!(o.prefs().layout, "side");
    o.after_slide();
    o.press("ov-hide");
    assert_eq!(o.mode(), Mode::Hidden, "the X");

    // the see-through part left of the cards goes back to the game
    o.key(None);
    o.after_slide();
    calls();
    let fade = o.bounds("ov-backdrop").expect("the fade");
    assert!(f32::from(fade.size.width) > 1300. - CHAT_W - MAIN_W, "{fade:?}");
    o.click_at(gpui_kit::point(fade.origin.x + gpui_kit::px(20.), fade.center().y));
    assert_eq!(o.mode(), Mode::Hidden);
    assert!(calls().contains(&"give_back b0".to_string()));
    // hidden, the fade is no control any more
    o.after_slide();
}

#[gpui::test]
fn the_other_layouts_draw(cx: &mut TestAppContext) {
    fake_desktop(Desktop::default());
    // too narrow for the chat column: the chat button instead
    let mut o = open(cx, 900., OverlaySettings::default());
    o.key(None);
    o.with(|c, _, cx| c.go(Tab::Tree, cx));
    o.after_slide();
    o.with(|c, _, cx| c.go(Tab::World, cx));
    // pinned, the bar only says so
    o.with(|c, window, cx| c.overlay_set(window, cx, |s| s.pinned = true));
    o.key(None);
    assert_eq!(o.mode(), Mode::Pinned);
    o.with(|c, window, cx| c.overlay_set(window, cx, |s| s.layout = "compact".into()));
    o.after_slide();
    // over the whole game
    let mut o = open(cx, 1300., OverlaySettings { layout: "full".into(), ..Default::default() });
    o.key(None);
    o.with(|c, _, cx| c.go(Tab::Tree, cx));
    o.after_slide();
    // a key combination chosen in the settings shows on the bar
    o.with(|c, _, cx| c.set_overlay_hotkey("Ctrl+F9".into(), cx));
    assert_eq!(o.prefs().hotkey, "Ctrl+F9");
    assert_eq!(o.with(|c, _, _| c.overlay.as_ref().unwrap().hotkey.clone()), "Ctrl+F9");
}

#[gpui::test]
fn esc_closes_the_pop_up_first_then_the_overlay(cx: &mut TestAppContext) {
    fake_desktop(Desktop::default());
    let mut o = open(cx, 1300., OverlaySettings::default());
    o.key(None);
    o.with(|c, _, cx| c.open(Detail::Chat, cx));
    o.vcx.simulate_keystrokes("escape");
    settle(&mut o.vcx);
    assert_eq!(o.with(|c, _, _| c.detail.clone()), None);
    assert_eq!(o.mode(), Mode::Active);
    o.vcx.simulate_keystrokes("a");
    assert_eq!(o.mode(), Mode::Active);
    o.vcx.simulate_keystrokes("escape");
    settle(&mut o.vcx);
    assert_eq!(o.mode(), Mode::Hidden);
}

#[gpui::test]
fn without_a_window_handle_it_does_nothing(cx: &mut TestAppContext) {
    fake_desktop(Desktop { handles: false, ..Default::default() });
    let mut o = open(cx, 1300., OverlaySettings::default());
    o.key(None);
    o.with(|c, window, cx| {
        c.overlay_show(true, window, cx);
        c.overlay_set(window, cx, |s| s.pinned = true);
        c.overlay_leave(true, cx);
        c.overlay_hint(h(GAME), window, cx);
        c.overlay_tick(cx);
    });
    assert_eq!(o.mode(), Mode::Hidden);
    assert!(calls().is_empty());
    assert!(!o.prefs().pinned);
    // a companion that is no overlay: none of it applies
    o.with(|c, window, cx| {
        c.overlay = None;
        assert!(!c.is_overlay());
        c.overlay_key(window, cx);
        c.overlay_leave(true, cx);
        c.overlay_dismiss(cx);
        c.overlay_hint(h(GAME), window, cx);
        c.overlay_tick(cx);
        c.overlay_set(window, cx, |s| s.pinned = true);
        c.set_overlay_hotkey("F9".into(), cx);
        assert!(c.render_overlay_bar(cx).is_none());
        assert!(c.render_overlay_hint().is_none());
        let _ = c.overlay_slide(div(), 1., 100.);
        let _ = c.overlay_chat_fold(div());
        let _ = c.render_overlay_side(div().id("root"), div(), None, 0, 1., 100., cx);
    });
}

#[test]
fn the_overlay_stays_in_the_games_window() {
    let game = Rect { left: 1920, top: 40, right: 3840, bottom: 1080 };
    let mut prefs = OverlaySettings::default();
    // by default it covers the whole game's window, with the cards at the right
    assert_eq!(bounds(&prefs, game, 1.), game);
    // a remembered place of the small panel does not move it
    prefs.right = 5000;
    assert_eq!(bounds(&prefs, game, 1.5), game);
    prefs = OverlaySettings { layout: "compact".into(), right: 24, top: 24, ..prefs };
    let r = bounds(&prefs, game, 1.);
    assert_eq!((r.right, r.top, r.width(), r.height()), (3840 - 24, 64, 460, 760));
    prefs.top = 5000;
    let r = bounds(&prefs, game, 1.);
    assert!(r.top >= game.top && r.bottom <= game.bottom, "{r:?}");
    prefs.layout = "full".into();
    assert_eq!(bounds(&prefs, game, 1.), game);
    // the note after the start: top right, narrower in a small window
    let n = hint_bounds(game, 1.);
    assert_eq!((n.right, n.top, n.width(), n.height()), (3840 - 24, 64, 400, 60));
    let small = Rect { left: 0, top: 0, right: 300, bottom: 200 };
    let n = hint_bounds(small, 2.);
    assert!(n.left >= 0 && n.right <= 300, "{n:?}");
    let _ = staged((100, 200));
}

#[test]
fn the_demo_goes_over_the_window_it_names() {
    // SAFETY: no other test reads or writes this variable
    unsafe { std::env::remove_var("KASTREL_OVERLAY_ON") };
    assert_eq!(demo_game(), None);
    unsafe { std::env::set_var("KASTREL_OVERLAY_ON", "Kastrel test: no window has this title") };
    assert_eq!(demo_game(), None);
    unsafe { std::env::remove_var("KASTREL_OVERLAY_ON") };
}
