//! The companion window over rooms the made-up one does not show: chat and every kind of log
//! line, every connection state, quiet rooms, pictures of the games and players, and the
//! debug previews.
use super::tests::{open, print};
use super::{demo_open, look, overlay, preview_open, start_tab, tree, Art, Companion, Demo, Detail, GameArt, Look, Preview, Tab};
use crate::tests::ap_fakes::{death, fake_desktop, room as ap_room, Desktop};
use crate::tests::crawl::{controls, crawl_with};
use crate::tests::harness::settle;
use gpui::{TestAppContext, VisualTestContext};
use gpui_kit::component::input::InputEvent;
use gpui_kit::{Context, Entity, Modifiers, Window};
use kastrel_core::archipelago::art as ap_art;
use kastrel_core::archipelago::client::{Feed, HintView, ItemView, LogLine, Part, PartKind, PlayerView, State, Status, WorldItem};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn view() -> Entity<Companion> {
    super::tests::VIEW.with(|v| v.borrow().clone().expect("a companion is open"))
}

/// Run `f` on the open companion and draw.
fn on<R>(vcx: &mut VisualTestContext, f: impl FnOnce(&mut Companion, &mut Window, &mut Context<Companion>) -> R) -> R {
    let view = view();
    let out = vcx.update(|window, cx| view.update(cx, |c, cx| f(c, window, cx)));
    settle(vcx);
    out
}

/// Show `st` instead of what the companion shows now.
fn show(vcx: &mut VisualTestContext, st: State) {
    on(vcx, |c, _, cx| {
        c.feed = Feed::fixed(st);
        cx.notify()
    });
}

fn click(vcx: &mut VisualTestContext, id: &str) {
    let at = controls(vcx).into_iter().find(|(k, _)| k.contains(id)).unwrap_or_else(|| panic!("no {id}")).1;
    vcx.simulate_click(at, Modifiers::default());
    settle(vcx);
}

fn part(text: &str, kind: PartKind) -> Part {
    Part { text: text.into(), kind }
}

fn text(t: &str) -> Part {
    part(t, PartKind::Text)
}

fn log(kind: &str, parts: Vec<Part>, mine: bool) -> LogLine {
    LogLine { time: chrono::Local::now(), kind: kind.into(), parts, mine }
}

#[allow(clippy::too_many_arguments)]
fn hint(find: &str, item: &str, location: &str, entrance: &str, found: bool, status: i64, for_me: bool, in_my_world: bool) -> HintView {
    HintView {
        receiving: if for_me { "Justin".into() } else { "Mag".into() },
        finding: find.into(),
        item: item.into(),
        location: location.into(),
        entrance: entrance.into(),
        found,
        flags: 1,
        status,
        for_me,
        in_my_world,
    }
}

/// The made-up room with everything a room can have: chat and every kind of log line, players
/// in every state, hints of every status, an item from two players, a long list in one world.
fn lively() -> State {
    let mut st = crate::dev::demo_state();
    st.players.push(PlayerView { slot: 5, name: "Kim".into(), game: "Hades".into(), status: 0, me: false });
    st.players.push(PlayerView { slot: 6, name: "Lou".into(), game: String::new(), status: 10, me: false });
    let colors = ["red", "green", "yellow", "blue", "magenta", "cyan", "bold", "plaid"].iter().map(|c| part(&format!("{c} "), PartKind::Color(c.to_string()))).collect();
    st.log = [
        log("Chat", vec![text("Mag: hello there")], false),
        log("Chat", vec![text("Justin: me again")], true),
        log("ServerChat", vec![text("no name: here")], false),
        log(
            "ItemSend",
            vec![
                part("Mag", PartKind::Player { me: false }),
                text(" sent "),
                part("Jetpack", PartKind::Item { flags: 1 }),
                text(" to "),
                part("Justin", PartKind::Player { me: true }),
                text(" ("),
                part("King's Pass", PartKind::Location),
                text(" via "),
                part("Door", PartKind::Entrance),
                text(") "),
                part("(priority)", PartKind::HintStatus(30)),
                part("Stranger", PartKind::Player { me: false }),
            ],
            true,
        ),
        log("Hint", colors, false),
        log("DeathLink", vec![text("Ana died")], false),
        log("ItemCheat", vec![text("cheat")], false),
        log("Join", vec![text("Kim joined")], false),
        log("Part", vec![text("Kim left")], false),
        log("TagsChanged", vec![text("tags")], false),
        log("Goal", vec![text("Robin finished")], false),
        log("Release", vec![text("release")], false),
        log("Collect", vec![text("collect")], false),
        log("", vec![text("something")], false),
    ]
    .into_iter()
    .collect();
    st.hints.push(hint("Robin", "Boombox", "Tower of Hera", "Big Door", false, 0, true, false));
    st.hints.push(hint("Ana", "Shovel", "Summit", "", true, 40, true, false));
    st.hints.push(hint("Justin", "Vow", "Vow: Scrap 1", "", false, 10, true, true));
    st.hints.push(hint("Justin", "Dash", "Experimentation: Scrap 9", "", false, 20, false, true));
    st.items.push(ItemView { name: "Shovel".into(), flags: 1, from: "Ana".into(), location: "Summit".into() });
    for i in 0..7 {
        st.world.push(WorldItem {
            location_id: 100 + i,
            location: format!("Rend: Scrap {i}"),
            item: format!("Rupee {i}"),
            flags: 1,
            receiver: "Robin".into(),
            receiver_game: "A Link to the Past".into(),
            mine: false,
            checked: i == 6,
        });
    }
    st
}

/// Connected, the players known, nothing else yet.
fn quiet() -> State {
    State { status: Status::Connected, slot: 1, game: "Lethal Company".into(), players: crate::dev::demo_state().players, item_names: vec!["Shovel".into()], ..Default::default() }
}

#[gpui::test]
fn a_lively_room_shows_on_every_page(cx: &mut TestAppContext) {
    let (_keep, mut vcx) = open(cx, 760., |c, _, _| c.tab = Tab::Overview);
    show(&mut vcx, lively());
    for tab in [Tab::Items, Tab::World, Tab::Tree, Tab::Overview] {
        on(&mut vcx, |c, _, cx| c.go(tab, cx));
    }
    // My world: the long list folds open and shut
    on(&mut vcx, |c, _, cx| {
        c.go(Tab::World, cx);
        c.world_done = true;
        c.expanded.insert("Robin".into());
    });
    on(&mut vcx, |c, _, _| c.expanded.clear());
    // every pop-up, and back through them
    for d in [
        Detail::Item("Vow".into()),
        Detail::Item("Boombox".into()),
        Detail::Item("Shovel".into()),
        Detail::Player("Kim".into()),
        Detail::Player("Lou".into()),
        Detail::Player("Justin".into()),
        Detail::Place(13),
        Detail::Place(10),
        Detail::Players,
        Detail::Chat,
    ] {
        on(&mut vcx, |c, _, cx| c.open(d, cx));
    }
    assert_eq!(on(&mut vcx, |c, _, _| c.back.len()), 9);
    // the chat: only what is about me, then everything again
    on(&mut vcx, |c, _, _| c.only_mine = true);
    on(&mut vcx, |c, _, _| c.only_mine = false);
    on(&mut vcx, |c, _, cx| c.go_back(cx));
    assert_eq!(on(&mut vcx, |c, _, _| c.detail.clone()), Some(Detail::Players));
    on(&mut vcx, |c, _, cx| {
        c.back.push(Detail::Chat);
        c.go_back(cx)
    });
    assert_eq!(on(&mut vcx, |c, _, _| c.detail.clone()), Some(Detail::Chat));
    // what is no longer there closes its pop-up
    on(&mut vcx, |c, _, cx| c.open(Detail::Place(9999), cx));
    assert_eq!(on(&mut vcx, |c, _, _| c.detail.clone()), None);
    on(&mut vcx, |c, _, cx| c.open(Detail::Player("Nobody".into()), cx));
    assert_eq!(on(&mut vcx, |c, _, _| c.detail.clone()), None);
    // the same pop-up again is no step back
    on(&mut vcx, |c, _, cx| {
        c.back.clear();
        c.open(Detail::Players, cx);
        c.open(Detail::Players, cx);
    });
    assert!(on(&mut vcx, |c, _, _| c.back.is_empty()));
    // Esc closes it; without one it does nothing
    on(&mut vcx, |c, window, cx| window.focus(&c.focus, cx));
    vcx.simulate_keystrokes("a escape");
    settle(&mut vcx);
    assert_eq!(on(&mut vcx, |c, _, _| c.detail.clone()), None);
    vcx.simulate_keystrokes("escape");
    // new chat while the chat is closed: a badge
    let mut st = lively();
    st.log.push_back(log("Chat", vec![text("Mag: news")], false));
    on(&mut vcx, |c, _, _| c.chat_seen = 1);
    show(&mut vcx, st);
    assert!(!print(&mut vcx).is_empty());
}

#[gpui::test]
fn the_long_list_of_a_world_folds(cx: &mut TestAppContext) {
    fn setup(c: &mut Companion, _: &mut Window, _: &mut Context<Companion>) {
        c.tab = Tab::World;
        c.feed = Feed::fixed(lively());
    }
    let n = crawl_with(cx, "the_long_list_of_a_world_folds", &|cx| open(cx, 760., setup), 1);
    assert!(n > 0);
    // "Show all" opens the list in full, "Show less" folds it again
    let (_keep, mut vcx) = open(cx, 760., setup);
    // tall enough that the long list is in view
    vcx.simulate_resize(gpui_kit::size(gpui_kit::px(760.), gpui_kit::px(2400.)));
    settle(&mut vcx);
    click(&mut vcx, "w-more#");
    assert!(on(&mut vcx, |c, _, _| c.expanded.contains("Robin")));
    click(&mut vcx, "w-more#");
    assert!(on(&mut vcx, |c, _, _| c.expanded.is_empty()));
    // the switches above the list
    click(&mut vcx, "\"w-all\"");
    click(&mut vcx, "\"w-done\"");
    assert!(on(&mut vcx, |c, _, _| c.world_everything && c.world_done));
}

#[gpui::test]
fn every_card_and_tab_is_a_control(cx: &mut TestAppContext) {
    // what used to be a plain clickable area is a control now: the crawler reaches each
    let (_keep, mut vcx) = open(cx, 760., |c, _, _| c.tab = Tab::Overview);
    show(&mut vcx, lively());
    vcx.simulate_resize(gpui_kit::size(gpui_kit::px(760.), gpui_kit::px(2400.)));
    // (the chat button fades in)
    vcx.executor().advance_clock(Duration::from_millis(400));
    settle(&mut vcx);
    let keys: Vec<String> = controls(&mut vcx).into_iter().map(|(k, _)| k).collect();
    for id in ["hero-players", "nav-ov", "nav-tree", "stat-hints", "ov-wait", "ov-pl", "chat-fab"] {
        assert!(keys.iter().any(|k| k.contains(id)), "{id} in {keys:#?}");
    }
    click(&mut vcx, "\"nav-tree\"");
    assert_eq!(on(&mut vcx, |c, _, _| c.tab), Tab::Tree);
    click(&mut vcx, "\"tree-waits\"");
    assert_eq!(on(&mut vcx, |c, _, _| c.tree_side), tree::TreeSide::Waits);
    click(&mut vcx, "\"tree-all-sw\"");
    assert!(on(&mut vcx, |c, _, _| c.tree_everything));
    click(&mut vcx, "\"chat-fab\"");
    assert_eq!(on(&mut vcx, |c, _, _| c.detail.clone()), Some(Detail::Chat));
    click(&mut vcx, "\"ap-mine\"");
    assert!(on(&mut vcx, |c, _, _| c.only_mine));
}

#[gpui::test]
fn chat_and_search_answer_the_keyboard(cx: &mut TestAppContext) {
    let (_keep, mut vcx) = open(cx, 760., |c, _, _| c.tab = Tab::Items);
    on(&mut vcx, |c, window, cx| {
        // Enter sends what was typed, and nothing when nothing was
        c.chat.update(cx, |s, cx| {
            s.set_value("  ", window, cx);
            cx.emit(InputEvent::PressEnter { secondary: false, shift: false });
        });
        c.chat.update(cx, |s, cx| {
            s.set_value("hello", window, cx);
            cx.emit(InputEvent::PressEnter { secondary: false, shift: false });
        });
    });
    on(&mut vcx, |c, window, cx| {
        assert_eq!(c.chat.read(cx).value().to_string(), "");
        c.send_chat(window, cx);
        c.chat.update(cx, |s, cx| s.set_value("again", window, cx));
        c.send_chat(window, cx);
        // the item list follows the search as it is typed
        c.search.update(cx, |s, cx| {
            s.set_value("jet", window, cx);
            cx.emit(InputEvent::Change);
        });
    });
    assert_eq!(on(&mut vcx, |c, _, cx| c.chat.read(cx).value().to_string()), "");
    // the window looks for news a few times a second
    on(&mut vcx, |c, _, _| c.feed = Feed::fixed(lively()));
    vcx.executor().advance_clock(Duration::from_millis(400));
    settle(&mut vcx);
}

#[gpui::test]
fn every_connection_state_shows(cx: &mut TestAppContext) {
    let (_keep, mut vcx) = open(cx, 760., |c, _, _| c.tab = Tab::Overview);
    let err = kastrel_core::Error::new("Wrong password", "no");
    for (status, port, through) in [
        (Status::Connected, Some(4000), false),
        (Status::Connected, Some(4000), true),
        (Status::Waiting, Some(4000), false),
        (Status::Waiting, None, false),
        (Status::Connecting, None, false),
        (Status::Reconnecting("gone".into()), None, false),
        (Status::Failed(err.clone()), None, false),
    ] {
        on(&mut vcx, |c, _, _| c.proxy_port = port);
        show(&mut vcx, State { status, through_game: through, ..crate::dev::demo_state() });
    }
}

#[gpui::test]
fn a_quiet_room_says_so(cx: &mut TestAppContext) {
    let (_keep, mut vcx) = open(cx, 760., |c, _, _| c.tab = Tab::Overview);
    // connected, but nothing known yet: the overview asks for a hint
    show(&mut vcx, quiet());
    click(&mut vcx, "ov-ask");
    assert_eq!(on(&mut vcx, |c, _, _| c.tab), Tab::Items);
    // free hints: a missing item has a button for one
    click(&mut vcx, "it-hint");
    on(&mut vcx, |c, window, cx| c.search.update(cx, |s, cx| s.set_value("nothing like it", window, cx)));
    on(&mut vcx, |c, _, cx| c.go(Tab::World, cx));
    // the item's pop-up asks for a hint and opens the chat for the answer
    on(&mut vcx, |c, _, cx| c.open(Detail::Item("Shovel".into()), cx));
    click(&mut vcx, "d-hint");
    assert_eq!(on(&mut vcx, |c, _, _| c.detail.clone()), Some(Detail::Chat));
    on(&mut vcx, |c, _, cx| c.close_detail(cx));
    // a world where nothing important is left
    let mut st = quiet();
    st.world = vec![WorldItem { location_id: 1, location: "Vow: Scrap 1".into(), item: "Strawberry".into(), flags: 0, receiver: "Ana".into(), receiver_game: "Celeste".into(), mine: false, checked: false }];
    st.hint_cost = 50;
    st.locations = 4;
    show(&mut vcx, st.clone());
    on(&mut vcx, |c, _, cx| c.go(Tab::Items, cx));
    // a game with more item names than one list holds
    st.item_names = (0..130).map(|i| format!("Thing {i}")).collect();
    show(&mut vcx, st);
    on(&mut vcx, |c, _, cx| c.go(Tab::Overview, cx));
    // not connected yet
    show(&mut vcx, State { status: Status::Connecting, ..quiet() });
    on(&mut vcx, |c, _, cx| c.go(Tab::World, cx));
}

// ---------------------------------------------------------------------------- pictures

/// Where the image cache keeps `url` (as `Images` names its files).
fn cached(dir: &Path, url: &str) -> PathBuf {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut h);
    let ext = url.rsplit('.').next().filter(|e| e.len() <= 4 && !e.contains('/')).unwrap_or("png");
    dir.join(format!("{:016x}.{ext}", h.finish()))
}

/// A one pixel PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1F, 0x15, 0xC4, 0x89, 0, 0, 0, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8,
    0xCF, 0xC0, 0xF0, 0x1F, 0, 0x05, 0, 0x01, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0, 0, 0, 0, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

fn put(dir: &Path, url: &str) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(cached(dir, url), PNG).unwrap();
}

fn found(_: &str) -> kastrel_core::Result<Option<u64>> {
    Ok(Some(4242))
}

fn pictures_found(id: u64) -> kastrel_core::Result<Option<(String, String)>> {
    Ok(Some((format!("https://example.invalid/{id}/card.jpg"), format!("https://example.invalid/{id}/thumb.jpg"))))
}

/// Waits (on the real clock) until `done` holds for `art`, polling it.
fn until(art: &mut Art, done: impl Fn(&mut Art) -> bool) {
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        art.poll();
        if done(art) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out");
}

#[test]
fn pictures_are_looked_up_once_and_remembered() {
    kastrel_core::sandbox::enable();
    let dir = tempfile::tempdir().unwrap();
    let (cache, ids) = (dir.path().join("images"), dir.path().join("archipelago").join("steam-ids.json"));
    std::fs::create_dir_all(ids.parent().unwrap()).unwrap();
    let mut art = Art::new(cache.clone(), ids.clone(), HashMap::from([(ap_art::game_key("Celeste"), "https://example.invalid/celeste.png".to_string())]), HashMap::from([(ap_art::game_key("Hollow Knight"), 367520), (ap_art::game_key("Nothing"), 0)]));
    art.search = found;
    art.look_up = pictures_found;
    // no name, no picture; a game Steam does not have, neither
    assert_eq!(art.steam_id(""), None);
    assert_eq!(art.steam_id("Nothing"), None);
    // a cover from Thunderstore, square, once it is downloaded
    put(&cache, "https://example.invalid/celeste.png");
    assert_eq!(art.thumb("Celeste").map(|(_, wide)| wide), Some(false));
    // a game nobody knew: the store is asked once
    assert_eq!(art.steam_id("Brand New"), None);
    assert_eq!(art.steam_id("Brand New"), None);
    until(&mut art, |a| a.ids.get(&ap_art::game_key("Brand New")) == Some(&4242));
    assert!(ap_art::load_ids(&ids).contains_key(&ap_art::game_key("Brand New")));
    // its pictures where the id says; when there are none, the store says where they are
    assert_eq!(art.thumb("Brand New"), None);
    until(&mut art, |a| a.images.failed(&ap_art::capsule_url(4242)));
    assert_eq!(art.store_picture(4242, true), None);
    until(&mut art, |a| a.pictures.contains_key(&4242));
    put(&cache, "https://example.invalid/4242/thumb.jpg");
    assert_eq!(art.thumb("Brand New").map(|(_, wide)| wide), Some(true));
    assert!(art.banner("Brand New", false).is_none());
    // a game whose store has no pictures either
    art.pictures.insert(7, None);
    assert_eq!(art.store_picture(7, false), None);
    // large pictures and faces come straight from where their address says
    put(&cache, &ap_art::hero_url(367520));
    assert!(art.banner("Hollow Knight", true).is_some());
    art.slots.insert("Mag".into(), 2);
    put(&cache, &ap_art::avatar_url("Mag", Some(2)));
    assert!(art.face("Mag").is_some());
}

#[gpui::test]
fn games_and_players_show_their_pictures(cx: &mut TestAppContext) {
    let (_keep, mut vcx) = open(cx, 760., |c, _, _| c.tab = Tab::Overview);
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("images");
    let st = lively();
    // every game a Steam id with all its pictures, every player a face
    let mut ids = HashMap::new();
    for (i, pl) in st.players.iter().enumerate() {
        let id = 1000 + i as u64;
        ids.insert(ap_art::game_key(&pl.game), id);
        for url in [ap_art::hero_url(id), ap_art::capsule_url(id), ap_art::header_url(id), ap_art::avatar_url(&pl.name, Some(pl.slot))] {
            put(&cache, &url);
        }
    }
    let covers = HashMap::from([(ap_art::game_key("Celeste"), "https://example.invalid/celeste.png".to_string())]);
    put(&cache, "https://example.invalid/celeste.png");
    on(&mut vcx, |c, _, _| c.art = Art::new(cache.clone(), dir.path().join("ids.json"), covers, ids));
    show(&mut vcx, st);
    for d in [Detail::Players, Detail::Player("Mag".into()), Detail::Item("Boombox".into()), Detail::Place(11)] {
        on(&mut vcx, |c, _, cx| c.open(d, cx));
    }
    on(&mut vcx, |c, _, cx| {
        c.close_detail(cx);
        c.go(Tab::Items, cx)
    });
    on(&mut vcx, |c, _, cx| c.go(Tab::World, cx));
    // the ecosystem's own covers
    let mut eco = kastrel_core::ecosystem::Ecosystem::bundled();
    std::sync::Arc::make_mut(&mut eco.games[0]).icon_url = "game.png".into();
    let paths = kastrel_core::paths::Paths::new(dir.path().join("data"), dir.path().join("app"));
    assert!(!GameArt::from(&eco, &paths).covers.is_empty());
}

// ---------------------------------------------------------------------------- previews

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn windows(cx: &mut TestAppContext) -> usize {
    cx.update(|cx| cx.windows().len())
}

#[gpui::test]
fn the_preview_watches_a_room(cx: &mut TestAppContext) {
    kastrel_core::sandbox::enable();
    fake_desktop(Desktop::default());
    assert!(Preview::parse(&args(&["127.0.0.1", "1"])).is_none());
    let room = ap_room(vec![], vec![death("Mag", "fell"), death("Justin", "")]);
    let port = room.port.to_string();
    // as the overlay, with the note after the start
    let p = Preview::parse(&args(&["--hint", "127.0.0.1", &port, "Justin", "pw"])).unwrap();
    assert!(p.as_overlay && p.with_hint);
    cx.update(|cx| preview_open(p, look(), cx));
    cx.run_until_parked();
    let before = windows(cx);
    // DeathLink deaths of the room come up as notes
    let start = std::time::Instant::now();
    while windows(cx) == before && start.elapsed() < Duration::from_secs(10) {
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(windows(cx) > before, "a DeathLink note");
    for _ in 0..10 {
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(20));
    }
    // as the overlay, brought up by the key; a key Windows does not know is said so
    let p = Preview::parse(&args(&["--overlay", "127.0.0.1", &port, "Justin"])).unwrap();
    let mut l = plain();
    l.prefs.hotkey = "Shift+Nothing".into();
    cx.update(|cx| preview_open(p, l, cx));
    cx.run_until_parked();
    let p = Preview::parse(&args(&["--overlay", "127.0.0.1", &port, "Justin"])).unwrap();
    cx.update(|cx| preview_open(p, plain(), cx));
    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();
    // as a window, scrolled down after a moment
    let p = Preview::parse(&args(&["127.0.0.1", &port, "Justin", "scroll=300"])).unwrap();
    assert_eq!(p.scroll, Some(300.));
    cx.update(|cx| preview_open(p, plain(), cx));
    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();
    let p = Preview::parse(&args(&["127.0.0.1", "x", "Justin"])).unwrap();
    assert_eq!(p.target.port, 0);
}

#[gpui::test]
fn the_demo_shows_the_made_up_room(cx: &mut TestAppContext) {
    kastrel_core::sandbox::enable();
    fake_desktop(Desktop::default());
    for a in [&["overview", "narrow"][..], &["items"], &["world", "waits"], &[]] {
        let d = Demo::parse(&args(a));
        cx.update(|cx| demo_open(d, plain(), cx));
        cx.run_until_parked();
    }
    for a in [&["overlay", "scroll=200"][..], &["overlay", "full"]] {
        let d = Demo::parse(&args(a));
        cx.update(|cx| demo_open(d, plain(), cx));
        cx.executor().advance_clock(Duration::from_secs(3));
        cx.run_until_parked();
    }
}

#[gpui::test]
fn the_preview_starts_on_the_page_asked_for(cx: &mut TestAppContext) {
    let (_keep, mut vcx) = open(cx, 760., |_, _, _| {});
    // SAFETY: only start_tab reads these variables; other tests that reach it run with them unset or set, either is fine
    for (page, want) in [("tree", Tab::Tree), ("waits", Tab::Tree), ("items", Tab::Items), ("world", Tab::World), ("", Tab::World)] {
        unsafe {
            std::env::set_var("KASTREL_COMPANION_TAB", page);
            std::env::set_var("KASTREL_TREE_OPEN", "Mag,,Ana");
        }
        on(&mut vcx, |c, _, _| start_tab(c));
        assert_eq!(on(&mut vcx, |c, _, _| c.tab), want);
    }
    unsafe {
        std::env::remove_var("KASTREL_COMPANION_TAB");
        std::env::remove_var("KASTREL_TREE_OPEN");
    }
    assert!(on(&mut vcx, |c, _, _| c.tree_open.contains("Mag") && c.tree_side == tree::TreeSide::Waits));
    let _ = overlay::MAIN_W;
}

/// What [`look`] takes from the settings, without touching the app's language (a global).
fn plain() -> Look {
    let dir = std::env::temp_dir().join(format!("kastrel-look-{}", std::process::id()));
    let paths = kastrel_core::paths::Paths::new(dir.join("data"), dir.join("app"));
    Look { paths, eco: kastrel_core::ecosystem::Ecosystem::bundled(), pal: crate::theme::Palette::new(true, "", false), transparent: true, dark: true, prefs: Default::default() }
}

#[gpui::test]
fn the_controls_keep_the_cards_shape(cx: &mut TestAppContext) {
    // the cards became buttons: they still fill their place, as the plain blocks did
    let (_keep, mut vcx) = open(cx, 760., |c, _, _| c.tab = Tab::Overview);
    show(&mut vcx, lively());
    let all = vcx.update(|window, _| gpui_kit::base::test_support::snapshots(window));
    let of = |id: &str| -> Vec<gpui_kit::Bounds<gpui_kit::Pixels>> {
        all.iter().filter(|s| s.path().last().is_some_and(|p| format!("{p:?}").contains(&format!("\"{id}\"")))).map(|s| s.bounds()).collect()
    };
    let w = |b: &gpui_kit::Bounds<gpui_kit::Pixels>| f32::from(b.size.width);
    let h = |b: &gpui_kit::Bounds<gpui_kit::Pixels>| f32::from(b.size.height);
    // four tabs of one width side by side, 54 high
    let tabs: Vec<_> = ["nav-ov", "nav-items", "nav-world", "nav-tree"].iter().flat_map(|id| of(id)).collect();
    assert_eq!(tabs.len(), 4);
    assert!(tabs.iter().all(|t| (w(t) - w(&tabs[0])).abs() < 1. && h(t) == 54.), "{tabs:?}");
    // three stat cards in a row, as tall as their three lines
    let stats: Vec<_> = ["stat-hints", "stat-items", "stat-others"].iter().flat_map(|id| of(id)).collect();
    assert_eq!(stats.len(), 3);
    assert!(stats.iter().all(|s| (w(s) - w(&stats[0])).abs() < 1. && h(s) > 120. && s.origin.y == stats[0].origin.y), "{stats:?}");
    // a hint card spans the page
    let card = all.iter().find(|s| s.path().last().is_some_and(|p| format!("{p:?}").contains("ov-wait"))).expect("a hint card").bounds();
    assert!((w(&card) - (760. - 40.)).abs() < 2., "{card:?}");
}
