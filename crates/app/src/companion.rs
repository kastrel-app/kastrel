//! The Archipelago companion window: what the multiworld means for the own slot right now.
//!
//! What it can know comes from the server: everything about the own world (which item lies at
//! which of the own locations and for whom), what the own slot has received, the hints that
//! concern it, and the players. Where the own items lie in other worlds is only known through
//! hints, and which item unlocks what is the game's logic, which no client gets to see.
use crate::archipelago::error_text;
use crate::i18n::tr;
use crate::images::Images;
use crate::theme::Palette;
use crate::widgets::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::{Sizable, TitleBar};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kastrel_core::archipelago::art;
use kastrel_core::archipelago::client::{Feed, HintView, LogLine, PartKind, Session, State, Status, Target, WorldItem};
use kastrel_core::archipelago::proxy::Watch;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

mod overlay;
mod tree;
pub use overlay::OverlayChanged;
pub(crate) use overlay::{area_in, desk};
#[cfg(test)]
pub(crate) use overlay::{use_desk, Desk};

const LOG_LINES: usize = 300;
/// Rows of a group in "My world" before the rest is folded away.
const GROUP_ROWS: usize = 5;
const PAGE: f32 = 20.;
const RADIUS: f32 = 16.;
/// Height of the window's title bar in gpui-component, which does not export it.
const TITLE_BAR_HEIGHT: f32 = 34.;

/// What the detail pop-up shows.
#[derive(Clone, PartialEq, Debug)]
enum Detail {
    /// One of the own game's items, by name.
    Item(String),
    /// A place of the own world, by its id.
    Place(i64),
    Player(String),
    /// Everyone in the room.
    Players,
    /// The room's log and chat.
    Chat,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    Overview,
    Items,
    World,
    /// Who unlocks which of the own items, and who waits on the own world.
    Tree,
}

/// Pictures of the multiworld's games: cover art from Thunderstore where it knows the game,
/// otherwise from the Steam store, looked up by name once and remembered.
struct Art {
    images: Images,
    /// Cover art by game key.
    covers: HashMap<String, String>,
    /// Steam ids by game key; 0 = Steam has no such game.
    ids: HashMap<String, u64>,
    pending: HashSet<String>,
    file: PathBuf,
    tx: Sender<(String, Option<u64>)>,
    rx: Receiver<(String, Option<u64>)>,
    /// Card picture and thumbnail by Steam id, for games whose pictures are not where the id
    /// says; `None` = the store has none either.
    pictures: HashMap<u64, Option<(String, String)>>,
    asked: HashSet<u64>,
    pictures_file: PathBuf,
    ptx: Sender<(u64, Option<(String, String)>)>,
    prx: Receiver<(u64, Option<(String, String)>)>,
    /// Slots of the room's players by name: a player's face follows their slot.
    slots: HashMap<String, i64>,
    /// Asks the Steam store for a game by name, and where a game keeps its pictures.
    search: fn(&str) -> kastrel_core::Result<Option<u64>>,
    look_up: fn(u64) -> kastrel_core::Result<Option<(String, String)>>,
}

impl Art {
    fn new(image_cache: PathBuf, file: PathBuf, covers: HashMap<String, String>, known_ids: HashMap<String, u64>) -> Self {
        let (tx, rx) = channel();
        let mut ids = art::load_ids(&file);
        ids.extend(known_ids);
        let (ptx, prx) = channel();
        let pictures_file = file.with_file_name("steam-pictures.json");
        let pictures = art::load_pictures(&pictures_file).into_iter().map(|(id, p)| (id, Some(p))).collect();
        Self { images: Images::new(image_cache), covers, ids, pending: HashSet::new(), file, tx, rx, pictures, asked: HashSet::new(), pictures_file, ptx, prx, slots: HashMap::new(), search: art::steam_search, look_up: art::steam_pictures }
    }

    fn steam_id(&mut self, game: &str) -> Option<u64> {
        let key = art::game_key(game);
        if key.is_empty() {
            return None;
        }
        if let Some(id) = self.ids.get(&key) {
            return (*id != 0).then_some(*id);
        }
        if self.pending.insert(key.clone()) {
            let (tx, name, search) = (self.tx.clone(), game.to_string(), self.search);
            std::thread::spawn(move || {
                // an unreachable store is not an answer: ask again next time
                if let Ok(found) = search(&name) {
                    let _ = tx.send((key, found));
                }
            });
        }
        None
    }

    /// Small picture of a game and whether it is a wide one (Steam) or a square cover.
    fn thumb(&mut self, game: &str) -> Option<(PathBuf, bool)> {
        if let Some(url) = self.covers.get(&art::game_key(game)).cloned() {
            return self.images.get(&url).map(|p| (p, false));
        }
        let id = self.steam_id(game)?;
        self.store_picture(id, true).map(|p| (p, true))
    }

    /// The drawn face of a player.
    fn face(&mut self, name: &str) -> Option<PathBuf> {
        let slot = self.slots.get(name).copied();
        self.images.get(&art::avatar_url(name, slot))
    }

    /// Wide picture of a game.
    fn banner(&mut self, game: &str, large: bool) -> Option<PathBuf> {
        let id = self.steam_id(game)?;
        if large {
            return self.images.get(&art::hero_url(id));
        }
        self.store_picture(id, false)
    }

    /// A game's card picture or its thumbnail. First from where the id says; if there is
    /// nothing, the store is asked where this game keeps them.
    fn store_picture(&mut self, id: u64, small: bool) -> Option<PathBuf> {
        if let Some(known) = self.pictures.get(&id) {
            let (card, thumb) = known.clone()?;
            return self.images.get(if small { &thumb } else { &card });
        }
        let url = if small { art::capsule_url(id) } else { art::header_url(id) };
        if self.images.failed(&url) {
            if self.asked.insert(id) {
                let (tx, look_up) = (self.ptx.clone(), self.look_up);
                std::thread::spawn(move || {
                    // an unreachable store is not an answer: ask again next time
                    if let Ok(found) = look_up(id) {
                        let _ = tx.send((id, found));
                    }
                });
            }
            return None;
        }
        self.images.get(&url)
    }

    /// Take over finished lookups and downloads; true if something arrived.
    fn poll(&mut self) -> bool {
        let mut changed = self.images.poll();
        let mut learned = false;
        while let Ok((key, id)) = self.rx.try_recv() {
            self.ids.insert(key, id.unwrap_or(0));
            learned = true;
        }
        if learned {
            art::save_ids(&self.file, &self.ids);
            changed = true;
        }
        let mut pictured = false;
        while let Ok((id, found)) = self.prx.try_recv() {
            self.pictures.insert(id, found);
            pictured = true;
        }
        if pictured {
            let found: HashMap<u64, (String, String)> = self.pictures.iter().filter_map(|(id, p)| Some((*id, p.clone()?))).collect();
            art::save_pictures(&self.pictures_file, &found);
            changed = true;
        }
        changed
    }
}

pub struct Companion {
    feed: Feed,
    /// A viewer login of Kastrel's own, where the game does not connect on this computer.
    _viewer: Option<Session>,
    target: Target,
    /// Port of the local proxy, if the game of this profile connects through Kastrel. Without
    /// it, Kastrel's own login is the connection, not a stand-in until the game connects.
    proxy_port: Option<u16>,
    /// Tells the proxy that this window is open, so it keeps the data coming before the game runs.
    _watch: Option<Watch>,
    pal: Palette,
    title: String,
    tab: Tab,
    only_mine: bool,
    /// "My world": also list small stuff and traps, and locations already done.
    world_everything: bool,
    world_done: bool,
    /// The skill tree: which way round, branches shown in full, small stuff in "who waits on me".
    tree_side: tree::TreeSide,
    tree_open: HashSet<String>,
    tree_everything: bool,
    /// Groups in "My world" that are shown in full.
    expanded: HashSet<String>,
    chat: Entity<InputState>,
    search: Entity<InputState>,
    scroll: ScrollHandle,
    /// Scroll position of the current page.
    page_scroll: ScrollHandle,
    seen_revision: u64,
    seen_lines: usize,
    art: Art,
    detail: Option<Detail>,
    /// Counts openings of the detail pop-up, so each one fades in anew.
    detail_seq: usize,
    /// Pop-ups to return to with "back".
    back: Vec<Detail>,
    /// Chat messages already seen, for the dot on the chat button.
    chat_seen: usize,
    /// Set when this companion is the overlay over a game.
    overlay: Option<overlay::Overlay>,
    /// Takes the keys of the window (Esc).
    focus: FocusHandle,
    detail_scroll: ScrollHandle,
    /// The lines of the skill tree, drawn (and moving) by a view of their own.
    tree_edges: Entity<tree::EdgeLayer>,
}

/// What a companion window needs to know about games beyond their names.
pub struct GameArt {
    pub image_cache: PathBuf,
    pub ids_file: PathBuf,
    /// Cover art by [`art::game_key`].
    pub covers: HashMap<String, String>,
    /// Steam ids by [`art::game_key`].
    pub steam_ids: HashMap<String, u64>,
}

impl GameArt {
    pub fn from(eco: &kastrel_core::ecosystem::Ecosystem, paths: &kastrel_core::paths::Paths) -> Self {
        let mut covers = HashMap::new();
        let mut steam_ids = HashMap::new();
        for g in &eco.games {
            let key = art::game_key(&g.display_name);
            if let Some(url) = g.icon_cdn_url() {
                covers.entry(key.clone()).or_insert(url);
            }
            if let Some(id) = g.distribution("steam").and_then(|d| d.id().parse::<u64>().ok()) {
                steam_ids.entry(key).or_insert(id);
            }
        }
        Self { image_cache: paths.image_cache(), ids_file: paths.app_dir.join("archipelago").join("steam-ids.json"), covers, steam_ids }
    }
}

fn rgb3(r: u8, g: u8, b: u8) -> Hsla {
    Rgba { r: r as f32 / 255., g: g as f32 / 255., b: b as f32 / 255., a: 1. }.into()
}

/// Colours follow the Archipelago clients: progression plum, useful blue, trap salmon, filler cyan.
fn item_color(p: &Palette, flags: i64) -> Hsla {
    let pick = |dark: (u8, u8, u8), light: (u8, u8, u8)| if p.dark { rgb3(dark.0, dark.1, dark.2) } else { rgb3(light.0, light.1, light.2) };
    if flags & 0b001 != 0 {
        pick((196, 172, 255), (110, 70, 200))
    } else if flags & 0b100 != 0 {
        pick((252, 138, 124), (200, 55, 45))
    } else if flags & 0b010 != 0 {
        pick((126, 170, 255), (45, 85, 200))
    } else {
        pick((110, 214, 222), (0, 125, 145))
    }
}

fn item_icon(flags: i64) -> IconName {
    if flags & 0b001 != 0 {
        IconName::KeyRound
    } else if flags & 0b100 != 0 {
        IconName::Skull
    } else if flags & 0b010 != 0 {
        IconName::Star
    } else {
        IconName::Package
    }
}

/// Where a place of the own world stands in a list: what someone asked for comes first (urgent
/// requests before the others), then what lets someone go on, then what is handy, then the rest.
fn world_order(st: &State, w: &WorldItem) -> (u8, bool, bool) {
    let asked = st.hints.iter().filter(|h| h.in_my_world && !h.found && h.location == w.location && h.receiving == w.receiver).map(|h| if h.status == 30 { 0 } else { 1 }).min().unwrap_or(2);
    (if w.checked { 3 } else { asked }, w.flags & 1 == 0, w.flags & 2 == 0)
}

fn important(flags: i64) -> bool {
    flags & 0b011 != 0
}

fn part_style(p: &Palette, kind: &PartKind) -> Option<HighlightStyle> {
    let pick = |dark: (u8, u8, u8), light: (u8, u8, u8)| if p.dark { rgb3(dark.0, dark.1, dark.2) } else { rgb3(light.0, light.1, light.2) };
    let color = |c: Hsla| HighlightStyle { color: Some(c), ..Default::default() };
    let bold = |c: Hsla| HighlightStyle { color: Some(c), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() };
    Some(match kind {
        PartKind::Text => return None,
        PartKind::Player { me: true } => bold(p.accent),
        PartKind::Player { me: false } => bold(pick((238, 200, 90), (150, 105, 0))),
        PartKind::Item { flags } => bold(item_color(p, *flags)),
        PartKind::Location => color(pick((100, 225, 150), (20, 125, 70))),
        PartKind::Entrance => color(pick((120, 180, 245), (40, 100, 190))),
        PartKind::HintStatus(s) => color(hint_color(p, *s)),
        PartKind::Color(name) => match name.as_str() {
            "red" => color(pick((248, 113, 113), (200, 40, 40))),
            "green" => color(pick((100, 225, 150), (20, 125, 70))),
            "yellow" => color(pick((238, 200, 90), (150, 105, 0))),
            "blue" => color(pick((120, 160, 255), (45, 85, 200))),
            "magenta" => color(pick((230, 140, 240), (160, 50, 170))),
            "cyan" => color(pick((90, 215, 225), (0, 125, 145))),
            "bold" => HighlightStyle { font_weight: Some(FontWeight::BOLD), ..Default::default() },
            _ => return None,
        },
    })
}

fn hint_color(p: &Palette, status: i64) -> Hsla {
    match status {
        40 => p.accent,
        30 => item_color(p, 0b001),
        20 => item_color(p, 0b100),
        _ => p.muted,
    }
}

/// What a hint's status means to the player, in plain words.
fn hint_label(status: i64) -> &'static str {
    match status {
        40 => tr("Found"),
        30 => tr("Needed"),
        20 => tr("Better not"),
        10 => tr("Not urgent"),
        _ => "",
    }
}

fn player_status(status: i64) -> &'static str {
    match status {
        30 => tr("Finished"),
        20 => tr("Playing"),
        10 => tr("Ready"),
        5 => tr("Online"),
        _ => tr("Offline"),
    }
}

fn name_hue(name: &str) -> f32 {
    let hash = name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    (hash % 360) as f32 / 360.
}

/// A card: translucent, soft border, the same corner radius everywhere.
fn glass(p: &Palette) -> Div {
    div().rounded(px(RADIUS)).bg(p.surface).border_1().border_color(p.border)
}

/// A card that opens something when clicked (a real control, see [`pressable`]).
fn glass_button(p: &Palette, id: impl Into<ElementId>) -> gpui_kit::base::Button {
    pressable(id).rounded(px(RADIUS)).bg(p.surface).border_1().border_color(p.border)
}

/// A small rounded label.
fn pill(text: impl Into<SharedString>, color: Hsla) -> Div {
    div().flex_shrink_0().h(px(22.)).px_2p5().rounded_full().bg(color.opacity(0.16)).text_color(color).text_xs().font_weight(FontWeight::SEMIBOLD).flex().items_center().child(text.into())
}

/// The square at the left of an item card: the item's kind as an icon on its colour.
fn item_badge(p: &Palette, flags: i64, size: f32) -> Div {
    let c = item_color(p, flags);
    div()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(size * 0.3))
        .bg(linear_gradient(145., linear_color_stop(c.opacity(0.30), 0.), linear_color_stop(c.opacity(0.10), 1.)))
        .border_1()
        .border_color(c.opacity(0.25))
        .flex()
        .items_center()
        .justify_center()
        .child(icon(item_icon(flags)).size(px(size * 0.48)).text_color(c))
}

/// A line of small text with an icon in front, both on one line.
fn fact(p: &Palette, ic: IconName, text: impl Into<SharedString>) -> Div {
    div().h(px(18.)).flex().items_center().gap_1p5().text_xs().text_color(p.muted).child(icon(ic).size(px(13.)).flex_shrink_0()).child(div().flex_1().min_w_0().truncate().child(text.into()))
}

fn heading(p: &Palette, title: &'static str, count: Option<usize>) -> Div {
    div()
        .pt_3()
        .h(px(40.))
        .flex()
        .items_center()
        .gap_2()
        .child(div().text_base().font_weight(FontWeight::SEMIBOLD).child(title))
        .when_some(count.filter(|c| *c > 0), |d, c| d.child(div().h(px(20.)).px_2().rounded_full().bg(p.surface_active).text_xs().text_color(p.muted).flex().items_center().child(c.to_string())))
}

fn hint_text(p: &Palette, text: impl Into<SharedString>) -> Div {
    div().text_sm().text_color(p.muted).child(text.into())
}

/// A friendly placeholder for a section that has nothing to show.
fn quiet(p: &Palette, ic: IconName, text: impl Into<SharedString>) -> Div {
    glass(p).px_4().py_3p5().flex().items_center().gap_3().child(div().size(px(36.)).flex_shrink_0().rounded_full().bg(p.surface_active).flex().items_center().justify_center().child(icon(ic).size_4().text_color(p.muted))).child(div().flex_1().min_w_0().text_sm().text_color(p.muted).child(text.into()))
}

impl Companion {
    #[allow(clippy::too_many_arguments)]
    /// `through_proxy`: the room as Kastrel's proxy sees it, with the port the game connects to
    /// if it connects on this computer (not when the player only joins the host's lobby).
    pub fn new(target: Target, cache: PathBuf, through_proxy: Option<(Feed, Option<u16>, Watch)>, pal: Palette, title: String, game_art: GameArt, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let chat = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Write to everyone…")));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search an item…")));
        cx.subscribe_in(&chat, window, |this, input, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                let text = input.read(cx).value().trim().to_string();
                if !text.is_empty() {
                    this.feed.say(text);
                    input.update(cx, |s, cx| s.set_value("", window, cx));
                }
            }
        })
        .detach();
        cx.subscribe_in(&search, window, |_, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify()
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(150)).await;
                let alive = this.update(cx, |this, cx| {
                    this.overlay_tick(cx);
                    let r = this.feed.revision();
                    if r != this.seen_revision || this.art.poll() {
                        this.seen_revision = r;
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        let (feed, viewer, proxy_port, watch) = match through_proxy {
            Some((feed, port, watch)) => (feed, None, port, Some(watch)),
            None => {
                let s = Session::start(target.clone(), cache);
                (s.feed(), Some(s), None, None)
            }
        };
        Self {
            feed,
            _viewer: viewer,
            target,
            proxy_port,
            _watch: watch,
            pal,
            title,
            tab: Tab::Overview,
            only_mine: false,
            world_everything: false,
            world_done: false,
            tree_side: Default::default(),
            tree_open: HashSet::new(),
            tree_everything: false,
            expanded: HashSet::new(),
            chat,
            search,
            scroll: ScrollHandle::new(),
            page_scroll: ScrollHandle::new(),
            seen_revision: 0,
            seen_lines: 0,
            art: Art::new(game_art.image_cache, game_art.ids_file, game_art.covers, game_art.steam_ids),
            detail: None,
            detail_seq: 0,
            back: vec![],
            chat_seen: 0,
            overlay: None,
            focus: cx.focus_handle(),
            detail_scroll: ScrollHandle::new(),
            tree_edges: cx.new(|_| tree::EdgeLayer::new()),
        }
    }

    fn go(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        self.page_scroll.set_offset(point(px(0.), px(0.)));
        cx.notify()
    }

    /// Open a pop-up. One opened from inside another remembers it, so "back" returns there.
    fn open(&mut self, detail: Detail, cx: &mut Context<Self>) {
        if let Some(previous) = self.detail.take() {
            if previous != detail {
                self.back.push(previous);
            }
        }
        if detail == Detail::Chat {
            // start at the newest line
            self.seen_lines = 0;
        }
        self.detail = Some(detail);
        self.detail_seq += 1;
        self.detail_scroll.set_offset(point(px(0.), px(0.)));
        cx.notify()
    }

    fn close_detail(&mut self, cx: &mut Context<Self>) {
        self.detail = None;
        self.back.clear();
        cx.notify()
    }

    fn go_back(&mut self, cx: &mut Context<Self>) {
        self.detail = self.back.pop();
        if self.detail == Some(Detail::Chat) {
            self.seen_lines = 0;
        }
        self.detail_seq += 1;
        self.detail_scroll.set_offset(point(px(0.), px(0.)));
        cx.notify()
    }

    /// Send what is typed in the chat, as Enter does.
    fn send_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.chat.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        self.feed.say(text);
        self.chat.update(cx, |s, cx| s.set_value("", window, cx));
    }

    /// Chat messages in the log, to tell how many arrived while the chat was closed.
    fn chat_count(st: &State) -> usize {
        st.log.iter().filter(|l| l.kind == "Chat" || l.kind == "ServerChat").count()
    }

    fn hint_price(st: &State) -> i64 {
        if st.hint_cost > 0 && st.locations > 0 { ((st.hint_cost as f32 / 100.) * st.locations as f32).floor().max(1.) as i64 } else { 0 }
    }

    /// The picture of a game as a small rounded thumbnail of the given height.
    fn game_thumb(&mut self, game: &str, height: f32) -> Option<Div> {
        let (path, wide) = self.art.thumb(game)?;
        // Steam's small picture is 231 by 87
        let width = if wide { (height * 231. / 87.).round() } else { height };
        Some(div().w(px(width)).h(px(height)).flex_shrink_0().rounded(px(height * 0.22)).overflow_hidden().border_1().border_color(hsla(0., 0., 1., 0.10)).child(img(path).w(px(width)).h(px(height)).object_fit(ObjectFit::Cover)))
    }

    /// A player's picture: a drawn face of their own, the same everywhere. Until it is loaded
    /// (or without a connection) their initial on a colour of their own stands in.
    fn avatar(&mut self, name: &str, size: f32) -> Div {
        let face = self.art.face(name);
        let c = art::avatar_color(name, self.art.slots.get(name).copied());
        let color: Hsla = rgb3((c >> 16) as u8, (c >> 8) as u8, c as u8);
        let initial: String = name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into());
        div()
            .size(px(size))
            .flex_shrink_0()
            .rounded_full()
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .map(|d| match face {
                Some(f) => d.child(img(f).size_full().rounded_full().object_fit(ObjectFit::Cover)),
                // the same colour the face will have, so nothing flashes when it arrives
                None => d.bg(color).text_color(hsla(0., 0., 0.08, 0.9)).text_size(px(size * 0.44)).font_weight(FontWeight::BOLD).child(initial),
            })
    }

    /// A small line of a card led by a player's face, where a plain line has an icon.
    fn fact_face(&mut self, name: &str, text: impl Into<SharedString>) -> Div {
        let p = self.pal;
        div().h(px(18.)).flex().items_center().gap_1p5().text_xs().text_color(p.muted).child(self.avatar(name, 16.)).child(div().flex_1().min_w_0().truncate().child(text.into()))
    }

    /// Up to three faces overlapping, for something several players had a hand in.
    fn faces(&mut self, names: &[String], size: f32) -> Div {
        let ring = self.pal.popover;
        let mut row = div().flex().items_center().flex_shrink_0();
        for (i, n) in names.iter().take(3).enumerate() {
            row = row.child(self.avatar(n, size).border_1().border_color(ring).when(i > 0, |d| d.ml(px(-size * 0.35))));
        }
        row
    }

    /// Name and game of a player next to their picture, both lines at fixed heights.
    fn player(&mut self, name: &str, game: &str, size: f32) -> Div {
        let p = self.pal;
        div()
            .flex()
            .items_center()
            .gap_3()
            .min_w_0()
            .child(self.avatar(name, size))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().h(px(20.)).flex().items_center().text_sm().font_weight(FontWeight::SEMIBOLD).child(div().truncate().child(name.to_string())))
                    .child(div().h(px(16.)).flex().items_center().text_xs().text_color(p.muted).child(div().truncate().child(game.to_string()))),
            )
    }

    // ------------------------------------------------------------------ top of the window

    fn render_hero(&mut self, st: &State, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let game = st.game.clone();
        let banner = self.art.banner(&game, true);
        let hue = name_hue(&self.target.slot);
        let viewer = self.proxy_port.is_some() && !st.through_game;
        let (dot, label, busy): (Hsla, String, bool) = match &st.status {
            Status::Connected if viewer => (p.info, tr("Watching").into(), false),
            Status::Connected => (p.accent, tr("Connected").into(), false),
            Status::Waiting if self.proxy_port.is_some() => (p.warning, tr("Waiting for the game").into(), true),
            // no game to wait for: Kastrel's own login is on its way
            Status::Waiting | Status::Connecting => (p.warning, tr("Connecting…").into(), true),
            Status::Reconnecting(_) => (p.warning, tr("Reconnecting…").into(), true),
            Status::Failed(_) => (p.danger, tr("Not connected").into(), false),
        };
        let problem = match &st.status {
            Status::Failed(e) => Some(error_text(e)),
            Status::Waiting => self.proxy_port.map(|port| format!("{} 127.0.0.1:{port}", tr("Start the game and host. It connects through Kastrel at"))),
            Status::Connected if viewer => Some(tr("Kastrel is watching for now. As soon as the game connects, it takes over.").to_string()),
            _ => None,
        };
        let slot = self.target.slot.clone();
        let dot_el = div().size(px(8.)).flex_shrink_0().rounded_full().bg(dot);
        // the room at a glance: a few faces of the others, the ones playing first
        let players = st.players.clone();
        let mut others: Vec<&kastrel_core::archipelago::client::PlayerView> = players.iter().filter(|pl| !pl.me).collect();
        others.sort_by_key(|pl| pl.status == 0);
        let names: Vec<String> = others.iter().take(3).map(|pl| pl.name.clone()).collect();
        let faces = self.faces(&names, 22.);
        // connected, ready or playing; "finished" stays after leaving, so it does not count
        let online = players.iter().filter(|pl| matches!(pl.status, 5 | 10 | 20)).count();
        div()
            .relative()
            .w_full()
            // the window's buttons lie over the top of the picture
            .h(px(if problem.is_some() { 196. } else { 168. } + TITLE_BAR_HEIGHT))
            .flex_shrink_0()
            .overflow_hidden()
            .bg(linear_gradient(120., linear_color_stop(hsla(hue, 0.55, 0.30, 1.), 0.), linear_color_stop(hsla((hue + 0.12) % 1., 0.5, 0.14, 1.), 1.)))
            .when_some(banner, |d, b| d.child(div().absolute().inset_0().child(img(b).size_full().object_fit(ObjectFit::Cover))))
            .child(div().absolute().inset_0().bg(linear_gradient(180., linear_color_stop(hsla(0., 0., 0., 0.10), 0.), linear_color_stop(hsla(0., 0., 0., 0.82), 1.))))
            // a little shade at the top, so the window's buttons stand out on any picture
            .child(div().absolute().top_0().left_0().right_0().h(px(64.)).bg(linear_gradient(180., linear_color_stop(hsla(0., 0., 0., 0.45), 0.), linear_color_stop(hsla(0., 0., 0., 0.), 1.))))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .px(px(PAGE))
                    .pb_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        // on a narrow window (the overlay) the two bubbles move below the name
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_x_4()
                            .gap_y_3()
                            .child(self.avatar(&slot, 64.).border_2().border_color(hsla(0., 0., 1., 0.18)).shadow_lg())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(150.))
                                    .flex()
                                    .flex_col()
                                    .child(div().h(px(34.)).flex().items_center().text_size(px(26.)).font_weight(FontWeight::BOLD).text_color(hsla(0., 0., 1., 0.98)).child(div().truncate().child(slot.clone())))
                                    .child(div().h(px(20.)).flex().items_center().text_sm().text_color(hsla(0., 0., 1., 0.72)).child(div().truncate().child(if game.is_empty() { self.title.clone() } else { game.clone() }))),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .flex_shrink_0()
                            .when(!players.is_empty(), |d| {
                                d.child(
                                    pressable("hero-players")
                                        .flex_shrink_0()
                                        .h(px(30.))
                                        .pl_1()
                                        .pr_3()
                                        .rounded_full()
                                        .bg(hsla(0., 0., 0., 0.5))
                                        .border_1()
                                        .border_color(hsla(0., 0., 1., 0.14))
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(hsla(0., 0., 0., 0.7)).border_color(hsla(0., 0., 1., 0.3)))
                                        .child(faces)
                                        .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(hsla(0., 0., 1., 0.92)).child(format!("{} {}", players.len(), tr("Players"))))
                                        // how many of them are in the room right now
                                        .child(div().h(px(14.)).w(px(1.)).bg(hsla(0., 0., 1., 0.2)))
                                        .child(div().flex().items_center().gap_1p5().child(div().size(px(7.)).rounded_full().bg(if online > 0 { p.accent } else { p.dim })).child(div().text_xs().text_color(hsla(0., 0., 1., 0.78)).child(format!("{online} {}", tr("online")))))
                                        .on_click(cx.listener(|this, _, _, cx| this.open(Detail::Players, cx))),
                                )
                            })
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .h(px(30.))
                                    .px_3()
                                    .rounded_full()
                                    .bg(hsla(0., 0., 0., 0.5))
                                    .border_1()
                                    .border_color(hsla(0., 0., 1., 0.14))
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .map(|d| {
                                        if busy {
                                            d.child(dot_el.with_animation("status-dot", Animation::new(Duration::from_millis(1400)).repeat().with_easing(pulsating_between(0.35, 1.)), |el, t| el.opacity(t)))
                                        } else {
                                            d.child(dot_el)
                                        }
                                    })
                                    .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(hsla(0., 0., 1., 0.92)).child(label)),
                            ),
                            ),
                    )
                    .when_some(problem, |d, text| d.child(div().text_xs().text_color(hsla(0., 0., 1., 0.78)).child(text))),
            )
    }

    fn render_progress(&self, st: &State) -> impl IntoElement {
        let p = self.pal;
        let pct = if st.locations == 0 { 0. } else { (st.checked as f32 / st.locations as f32).clamp(0., 1.) };
        glass(&p)
            .mx(px(PAGE))
            .mt_4()
            .px_4()
            .py_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .h(px(22.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(tr("Your progress")))
                    .child(div().text_sm().text_color(p.muted).child(format!("{} {} {} {}", st.checked, tr("of"), st.locations, tr("places done")))),
            )
            .child(
                div().h(px(10.)).w_full().rounded_full().bg(p.surface_active).overflow_hidden().child(
                    div()
                        .h_full()
                        .rounded_full()
                        .bg(linear_gradient(90., linear_color_stop(p.accent.opacity(0.75), 0.), linear_color_stop(p.accent, 1.)))
                        .with_animation("progress-fill", Animation::new(Duration::from_millis(800)).with_easing(ease_out_quint()), move |el, t| el.w(relative((pct * t).max(0.004)))),
                ),
            )
    }

    fn nav_item(&self, id: &'static str, tab: Tab, ic: IconName, label: &'static str, badge: Option<usize>, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let active = self.tab == tab;
        pressable(id)
            .role(Role::Tab)
            .selected(active)
            .relative()
            .flex_1()
            .h(px(54.))
            .rounded(px(12.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_1()
            .cursor_pointer()
            .text_color(if active { p.accent } else { p.muted })
            .when(active, |d| d.bg(p.accent_soft))
            .hover(|s| s.bg(if active { p.accent_soft } else { p.surface_hover }))
            .child(icon(ic).size_5())
            .child(div().h(px(16.)).flex().items_center().text_xs().when(active, |d| d.font_weight(FontWeight::SEMIBOLD)).child(label))
            .when_some(badge.filter(|b| *b > 0), |d, b| {
                d.child(div().absolute().top(px(5.)).right(px(14.)).h(px(17.)).min_w(px(17.)).px_1().rounded_full().bg(p.accent).text_color(p.accent_fg).text_size(px(10.)).font_weight(FontWeight::BOLD).flex().items_center().justify_center().child(b.to_string()))
            })
            .on_click(cx.listener(move |this, _, _, cx| this.go(tab, cx)))
    }

    // ------------------------------------------------------------------ cards

    /// A hint as a card: the item, who has it or who gets it, and where it lies.
    fn hint_card(&mut self, id: (&'static str, usize), h: &HintView, st: &State, cx: &mut Context<Self>) -> AnyElement {
        // an item of mine: about the item; something I hold for someone: about that place
        let detail = st.world.iter().find(|w| !h.for_me && w.location == h.location && w.receiver == h.receiving).map(|w| Detail::Place(w.location_id)).unwrap_or_else(|| Detail::Item(h.item.clone()));
        let p = self.pal;
        let other = if h.for_me { h.finding.clone() } else { h.receiving.clone() };
        let game = st.players.iter().find(|pl| pl.name == other).map(|pl| pl.game.clone()).unwrap_or_default();
        let own_world = h.for_me && h.in_my_world;
        let who = if own_world {
            tr("In your own world").to_string()
        } else if h.for_me {
            format!("{} {}", tr("With"), other)
        } else {
            format!("{} {}", tr("For"), other)
        };
        let place = if h.entrance.is_empty() { h.location.clone() } else { format!("{} ({})", h.location, h.entrance) };
        glass_button(&p, id)
            .p_3p5()
            .flex()
            .items_center()
            .gap_3p5()
            .cursor_pointer()
            .hover(|s| s.bg(p.surface_hover).border_color(p.accent.opacity(0.4)))
            .on_click(cx.listener(move |this, _, _, cx| this.open(detail.clone(), cx)))
            .when(h.found, |d| d.opacity(0.55))
            .child(item_badge(&p, h.flags, 48.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(div().h(px(22.)).flex().items_center().text_base().font_weight(FontWeight::SEMIBOLD).text_color(item_color(&p, h.flags)).child(div().truncate().child(h.item.clone())))
                    .child(if own_world { fact(&p, IconName::House, who) } else { self.fact_face(&other, who) })
                    .child(fact(&p, IconName::MapPin, place)),
            )
            .when_some(if own_world { None } else { self.game_thumb(&game, 34.) }, |d, t| d.child(t))
            .when(!hint_label(h.status).is_empty(), |d| d.child(pill(hint_label(h.status), hint_color(&p, h.status))))
            .into_any_element()
    }

    /// One place of the own world as a row.
    fn world_row(&self, id: (&'static str, usize), w: &WorldItem, asked: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal;
        let place = w.location_id;
        pressable(id)
            .h(px(52.))
            .px_2()
            .rounded(px(12.))
            .cursor_pointer()
            .hover(|s| s.bg(p.surface_hover))
            .on_click(cx.listener(move |this, _, _, cx| this.open(Detail::Place(place), cx)))
            .flex()
            .items_center()
            .gap_3()
            .when(w.checked, |d| d.opacity(0.5))
            .child(item_badge(&p, w.flags, 36.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().h(px(20.)).flex().items_center().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(item_color(&p, w.flags)).child(div().truncate().child(w.item.clone())))
                    .child(fact(&p, IconName::MapPin, w.location.clone())),
            )
            .when(asked && !w.checked, |d| d.child(pill(tr("Has a hint"), p.warning)))
            .when(w.checked, |d| d.child(icon(IconName::Check).size_4().text_color(p.accent)))
            .into_any_element()
    }

    fn stat(&self, id: &'static str, to: Tab, ic: IconName, color: Hsla, value: String, label: &'static str, detail: String, cx: &mut Context<Self>) -> gpui_kit::base::Button {
        let p = self.pal;
        glass_button(&p, id)
            .items_stretch()
            .cursor_pointer()
            .hover(|s| s.border_color(color.opacity(0.55)))
            .on_click(cx.listener(move |this, _, _, cx| this.go(to, cx)))
            .bg(linear_gradient(155., linear_color_stop(color.opacity(0.13), 0.), linear_color_stop(color.opacity(0.02), 1.)))
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().size(px(36.)).rounded(px(11.)).bg(color.opacity(0.18)).flex().items_center().justify_center().child(icon(ic).size_5().text_color(color)))
            .child(div().h(px(34.)).flex().items_center().text_size(px(28.)).font_weight(FontWeight::BOLD).child(value))
            .child(div().flex().flex_col().child(div().h(px(18.)).flex().items_center().text_sm().child(div().truncate().child(label))).child(div().h(px(16.)).flex().items_center().text_xs().text_color(p.muted).child(div().truncate().child(detail))))
    }

    // ------------------------------------------------------------------ overview

    fn render_overview(&mut self, st: &State, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal;
        let price = Self::hint_price(st);
        let hints_possible = if price > 0 { st.hint_points / price } else { 0 };
        let open: Vec<&WorldItem> = st.world.iter().filter(|w| !w.checked).collect();
        let for_others: Vec<&WorldItem> = open.iter().copied().filter(|w| !w.mine).collect();
        let own_open: Vec<&WorldItem> = open.iter().copied().filter(|w| w.mine && important(w.flags)).collect();
        let rank = |h: &HintView| match h.status {
            30 => 0,
            20 => 3,
            10 => 2,
            _ => 1,
        };
        let mut waiting: Vec<HintView> = st.hints.iter().filter(|h| h.for_me && !h.found).cloned().collect();
        waiting.sort_by_key(rank);
        let mut asked: Vec<HintView> = st.hints.iter().filter(|h| h.in_my_world && !h.for_me && !h.found).cloned().collect();
        asked.sort_by_key(rank);

        let mut col = div().px(px(PAGE)).pb_6().flex().flex_col().gap_2();
        col = col.child(
            div()
                .pt_3()
                .grid()
                .grid_cols(3)
                .gap_3()
                .child(self.stat(
                    "stat-hints",
                    Tab::Items,
                    IconName::Lightbulb,
                    p.warning,
                    hints_possible.to_string(),
                    tr("Hints available"),
                    if price > 0 { format!("{} {} · {} {}", st.hint_points, tr("points"), price, tr("each")) } else { tr("They are free here").to_string() },
                    cx,
                ))
                .child(self.stat("stat-items", Tab::Items, IconName::Gift, item_color(&p, 0b010), st.items.len().to_string(), tr("Items received"), format!("{} {}", st.items.iter().filter(|i| i.flags & 1 != 0).count(), tr("important ones")), cx))
                .child(self.stat("stat-others", Tab::World, IconName::HandHelping, item_color(&p, 0b001), for_others.len().to_string(), tr("For others, with you"), format!("{} {}", for_others.iter().filter(|w| w.flags & 1 != 0).count(), tr("important ones")), cx)),
        );

        col = col.child(heading(&p, tr("Where your items lie"), Some(waiting.len())));
        if waiting.is_empty() {
            col = col.child(
                quiet(&p, IconName::Hourglass, tr("No hint to one of your items yet. A hint tells you where one lies.")).child(Button::new("ov-ask").small().label(tr("Ask for a hint")).on_click(cx.listener(|this, _, _, cx| this.go(Tab::Items, cx)))),
            );
        }
        if !waiting.is_empty() {
            col = col.child(hint_text(&p, tr("The server only tells this through hints. This is what is known so far.")));
        }
        for (i, h) in waiting.iter().enumerate() {
            col = col.child(self.hint_card(("ov-wait", i), h, st, cx));
        }

        if !own_open.is_empty() {
            col = col.child(heading(&p, tr("You can fetch these yourself"), Some(own_open.len())));
            let mut list = glass(&p).p_1p5().flex().flex_col();
            for (i, w) in own_open.iter().take(4).enumerate() {
                list = list.child(self.world_row(("ov-own", i), w, false, cx));
            }
            col = col.child(list);
        }

        col = col.child(heading(&p, tr("Others know these lie with you"), Some(asked.len())));
        if asked.is_empty() {
            col = col.child(quiet(&p, IconName::HandHelping, tr("There is no hint to an item in your world right now.")));
        }
        for (i, h) in asked.iter().enumerate() {
            col = col.child(self.hint_card(("ov-ask-card", i), h, st, cx));
        }

        // who still has something lying in this world
        let mut by_player: Vec<(String, String, usize, usize)> = vec![];
        for w in &for_others {
            match by_player.iter_mut().find(|x| x.0 == w.receiver) {
                Some(x) => {
                    x.2 += 1;
                    x.3 += (w.flags & 1 != 0) as usize;
                }
                None => by_player.push((w.receiver.clone(), w.receiver_game.clone(), 1, (w.flags & 1 != 0) as usize)),
            }
        }
        by_player.sort_by(|a, b| b.3.cmp(&a.3).then(b.2.cmp(&a.2)));
        if !by_player.is_empty() {
            col = col.child(heading(&p, tr("Still in your world for"), None));
            let mut grid = div().grid().grid_cols(2).gap_2();
            for (i, (name, game, total, prog)) in by_player.iter().enumerate() {
                let who = name.clone();
                grid = grid.child(
                    glass_button(&p, ("ov-pl", i))
                        .p_2p5()
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .hover(|s| s.bg(p.surface_hover).border_color(p.accent.opacity(0.4)))
                        .child(div().flex_1().min_w_0().child(self.player(name, game, 36.)))
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .flex_col()
                                .items_end()
                                .child(div().h(px(20.)).flex().items_center().text_sm().font_weight(FontWeight::BOLD).child(total.to_string()))
                                .child(div().h(px(16.)).flex().items_center().text_xs().text_color(if *prog > 0 { item_color(&p, 0b001) } else { p.dim }).child(format!("{} {}", prog, tr("important")))),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.open(Detail::Player(who.clone()), cx))),
                );
            }
            col = col.child(grid);
        } else if st.world.is_empty() && st.status == Status::Connected {
            col = col.child(quiet(&p, IconName::Earth, tr("Looking at what lies in your world…")));
        }
        col.into_any_element()
    }

    // ------------------------------------------------------------------ items

    fn render_items(&mut self, st: &State, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal;
        let filter = self.search.read(cx).value().trim().to_lowercase();
        let matches = |name: &str| filter.is_empty() || name.to_lowercase().contains(&filter);
        // received, newest first, one card per item name
        let mut groups: Vec<(String, i64, usize, Vec<String>)> = vec![];
        for it in st.items.iter().rev() {
            match groups.iter_mut().find(|g| g.0 == it.name) {
                Some(g) => {
                    g.2 += 1;
                    if !g.3.contains(&it.from) {
                        g.3.push(it.from.clone());
                    }
                }
                None => groups.push((it.name.clone(), it.flags, 1, vec![it.from.clone()])),
            }
        }
        let price = Self::hint_price(st);
        let can_hint = st.status == Status::Connected && (price == 0 || st.hint_points >= price);
        let missing: Vec<&String> = st.item_names.iter().filter(|n| !groups.iter().any(|g| &g.0 == *n) && matches(n)).collect();
        let shown: Vec<&(String, i64, usize, Vec<String>)> = groups.iter().filter(|g| matches(&g.0)).collect();

        let mut col = div().px(px(PAGE)).pb_6().flex().flex_col().gap_2();
        col = col.child(div().pt_3().child(Input::new(&self.search)));

        col = col.child(heading(&p, tr("You have"), Some(st.items.len())));
        if shown.is_empty() {
            col = col.child(quiet(&p, IconName::Backpack, tr("Nothing here yet. Items appear as soon as someone finds them for you.")));
        }
        let mut grid = div().grid().grid_cols(2).gap_2();
        for (i, (name, flags, count, from)) in shown.iter().enumerate() {
            // everyone who sent one, once each, in the order they did
            let mut senders: Vec<String> = vec![];
            for f in from.iter().filter(|f| *f != "Archipelago") {
                if !senders.contains(f) {
                    senders.push(f.clone());
                }
            }
            let from_line = if senders.is_empty() {
                fact(&p, IconName::Gift, tr("From the start"))
            } else {
                let text = format!("{} {}", tr("From"), senders.join(", "));
                div().h(px(18.)).flex().items_center().gap_1p5().text_xs().text_color(p.muted).child(self.faces(&senders, 16.)).child(div().flex_1().min_w_0().truncate().child(text))
            };
            let item = (*name).clone();
            grid = grid.child(
                glass_button(&p, ("it-got", i))
                    .h(px(68.))
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_3()
                    .cursor_pointer()
                    .hover(|s| s.bg(p.surface_hover).border_color(p.accent.opacity(0.4)))
                    .on_click(cx.listener(move |this, _, _, cx| this.open(Detail::Item(item.clone()), cx)))
                    .child(item_badge(&p, *flags, 44.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().h(px(20.)).flex().items_center().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(item_color(&p, *flags)).child(div().truncate().child((*name).clone())))
                            .child(from_line),
                    )
                    .when(*count > 1, |d| d.child(div().flex_shrink_0().h(px(24.)).px_2p5().rounded_full().bg(p.surface_active).text_xs().font_weight(FontWeight::BOLD).flex().items_center().child(format!("×{count}")))),
            );
        }
        col = col.child(grid);

        col = col.child(heading(&p, tr("Still missing"), Some(missing.len())));
        col = col.child(hint_text(
            &p,
            if price > 0 {
                format!("{} {} {} {} {}", tr("A hint tells you where an item lies. It costs"), price, tr("points, you have"), st.hint_points, tr("and earn more by playing."))
            } else {
                tr("A hint tells you where an item lies.").to_string()
            },
        ));
        if !missing.is_empty() {
            let mut list = glass(&p).p_1p5().flex().flex_col();
            for (i, name) in missing.iter().take(120).enumerate() {
                let own = st.world.iter().find(|w| w.mine && !w.checked && &w.item == *name);
                let hint = st.hints.iter().find(|h| h.for_me && !h.found && &h.item == *name);
                let finder = hint.filter(|h| !h.in_my_world).map(|h| h.finding.clone());
                let where_text: Option<String> = match (hint, own) {
                    (Some(h), _) if !h.in_my_world => Some(format!("{} {} · {}", tr("With"), h.finding, h.location)),
                    (_, Some(w)) => Some(format!("{} · {}", tr("In your own world"), w.location)),
                    (Some(h), None) => Some(h.location.clone()),
                    _ => None,
                };
                let known = where_text.is_some();
                let where_line = where_text.map(|t| match &finder {
                    Some(f) => self.fact_face(f, t),
                    None => div().h(px(16.)).flex().items_center().text_xs().text_color(p.muted).child(div().truncate().child(t)),
                });
                let (feed, n2, item) = (self.feed.clone(), (*name).clone(), (*name).clone());
                list = list.child(
                    // the row opens the item; the hint button next to it is a control of its own
                    div()
                        .h(px(48.))
                        .rounded(px(12.))
                        .hover(|s| s.bg(p.surface_hover))
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            pressable(("it-miss", i))
                                .flex()
                                .items_center()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .px_2()
                                .gap_3()
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| this.open(Detail::Item(item.clone()), cx)))
                                .child(div().size(px(32.)).flex_shrink_0().rounded(px(10.)).bg(if known { p.accent_soft } else { p.surface_active }).flex().items_center().justify_center().child(icon(if known { IconName::MapPin } else { IconName::CircleQuestionMark }).size_4().text_color(if known { p.accent } else { p.dim })))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .child(div().h(px(20.)).flex().items_center().text_sm().child(div().truncate().child((*name).clone())))
                                        .when_some(where_line, |d, l| d.child(l)),
                                ),
                        )
                        .when(!known, |d| d.child(div().pr_2().child(Button::new(("it-hint", i)).small().ghost().icon(IconName::Lightbulb).label(tr("Hint")).disabled(!can_hint).on_click(move |_, _, _| feed.say(format!("!hint {n2}")))))),
                );
            }
            col = col.child(list);
        }
        if missing.len() > 120 {
            col = col.child(hint_text(&p, format!("+ {} {}", missing.len() - 120, tr("more. Use the search to narrow it down."))));
        }
        col.into_any_element()
    }

    // ------------------------------------------------------------------ my world

    fn render_world(&mut self, st: &State, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal;
        let mut col = div().px(px(PAGE)).pb_6().flex().flex_col().gap_2();
        if st.world.is_empty() {
            return col.child(div().pt_3().child(quiet(&p, IconName::Earth, tr("As soon as you are connected, you see here what lies in your world and who it is for.")))).into_any_element();
        }
        let (everything, done) = (self.world_everything, self.world_done);
        // what someone asked for is listed even if it is small stuff
        let rows: Vec<&WorldItem> = st.world.iter().filter(|w| (done || !w.checked) && (everything || important(w.flags) || world_order(st, w).0 < 2)).collect();
        // one group per receiver: others first, most important ones on top, own items last
        let mut groups: Vec<(String, String, bool, Vec<&WorldItem>)> = vec![];
        for w in rows {
            match groups.iter_mut().find(|g| g.0 == w.receiver) {
                Some(g) => g.3.push(w),
                None => groups.push((w.receiver.clone(), w.receiver_game.clone(), w.mine, vec![w])),
            }
        }
        for g in groups.iter_mut() {
            g.3.sort_by_key(|w| world_order(st, w));
        }
        let weight = |g: &(String, String, bool, Vec<&WorldItem>)| g.3.iter().filter(|w| w.flags & 1 != 0 && !w.checked).count();
        let requests = |g: &(String, String, bool, Vec<&WorldItem>)| g.3.iter().filter(|w| world_order(st, w).0 < 2).count();
        groups.sort_by(|a, b| a.2.cmp(&b.2).then(requests(b).cmp(&requests(a))).then(weight(b).cmp(&weight(a))).then(b.3.len().cmp(&a.3.len())));

        // a switch with its words, the words clickable too
        let toggle = |switch: Switch| div().h(px(28.)).flex().items_center().text_sm().text_color(p.muted).child(switch.small());
        col = col
            .child(div().pt_3().child(hint_text(&p, tr("These items wait in your world. When you collect a place, its item goes to whoever it is for."))))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_x_5()
                    .gap_y_1()
                    .child(toggle(Switch::new("w-all").checked(everything).label(tr("Show small stuff and traps too")).on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.world_everything = *on;
                        cx.notify()
                    }))))
                    .child(toggle(Switch::new("w-done").checked(done).label(tr("Show collected places too")).on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.world_done = *on;
                        cx.notify()
                    })))),
            );
        if groups.is_empty() {
            col = col.child(quiet(&p, IconName::CircleCheckBig, tr("Nothing important is left here. Switch on the options above to see the rest.")));
        }
        let mut row_id = 0usize;
        for (gi, (name, game, mine, items)) in groups.iter().enumerate() {
            let important_open = items.iter().filter(|w| w.flags & 1 != 0 && !w.checked).count();
            let asked_open = items.iter().filter(|w| world_order(st, w).0 < 2).count();
            let all = self.expanded.contains(name);
            let limit = if all { usize::MAX } else { GROUP_ROWS };
            let who = name.clone();
            let mut group = glass(&p).p_2().flex().flex_col().child(
                pressable(("w-head", gi))
                    .px_1p5()
                    .pt_1()
                    .pb_2()
                    .rounded(px(12.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.open(Detail::Player(who.clone()), cx)))
                    .child(div().flex_1().min_w_0().child(self.player(name, game, 40.)))
                    .when(*mine, |d| d.child(pill(tr("For you"), p.accent)))
                    .when(asked_open > 0, |d| d.child(pill(format!("{asked_open} {}", tr("with a hint")), p.warning)))
                    .when(important_open > 0 && !*mine, |d| d.child(pill(format!("{important_open} {}", tr("important")), item_color(&p, 0b001))))
                    .child(div().flex_shrink_0().h(px(22.)).px_2p5().rounded_full().bg(p.surface_active).text_xs().text_color(p.muted).flex().items_center().child(items.len().to_string())),
            );
            for w in items.iter().take(limit) {
                let asked = st.hints.iter().any(|h| h.in_my_world && !h.found && h.location == w.location && h.receiving == w.receiver);
                group = group.child(self.world_row(("w-row", row_id), w, asked, cx));
                row_id += 1;
            }
            if items.len() > GROUP_ROWS {
                let n = name.clone();
                group = group.child(
                    pressable(("w-more", gi))
                        .h(px(36.))
                        .rounded(px(12.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap_1p5()
                        .text_sm()
                        .text_color(p.accent)
                        .cursor_pointer()
                        .hover(|s| s.bg(p.surface_hover))
                        .child(if all { tr("Show less").to_string() } else { format!("{} {}", tr("Show all"), items.len()) })
                        .child(icon(if all { IconName::ChevronUp } else { IconName::ChevronDown }).size_4())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.expanded.remove(&n) {
                                this.expanded.insert(n.clone());
                            }
                            cx.notify()
                        })),
                );
            }
            col = col.child(group);
        }
        col.into_any_element()
    }

    // ------------------------------------------------------------------ players

    fn render_players(&mut self, st: &State, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal;
        // Steam's medium picture is 460 by 215: show all of it
        let banner_h = (((width - 12.) / 2.) * 215. / 460.).round().clamp(60., 180.);
        let mut players: Vec<_> = st.players.iter().collect();
        players.sort_by_key(|pl| (!pl.me, pl.status == 0));
        let mut grid = div().grid().grid_cols(2).gap_3();
        for (i, pl) in players.into_iter().enumerate() {
            let color = match pl.status {
                30 => p.accent,
                20 | 10 | 5 => p.info,
                _ => p.dim,
            };
            let here: Vec<&WorldItem> = st.world.iter().filter(|w| !w.checked && !w.mine && w.receiver == pl.name).collect();
            let here_important = here.iter().filter(|w| w.flags & 1 != 0).count();
            let i_wait = st.hints.iter().filter(|h| h.for_me && !h.found && h.finding == pl.name && !h.in_my_world).count();
            let they_wait = st.hints.iter().filter(|h| h.in_my_world && !h.found && h.receiving == pl.name && !h.for_me).count();
            let banner = self.art.banner(&pl.game, false);
            let hue = name_hue(&pl.name);
            let line = if pl.me {
                tr("That is you").to_string()
            } else if they_wait > 0 {
                format!("{} {}", they_wait, tr("hinted in your world"))
            } else if i_wait > 0 {
                format!("{} {}", i_wait, tr("of your items lie there"))
            } else if !here.is_empty() {
                format!("{} {} ({} {})", here.len(), tr("items with you"), here_important, tr("important"))
            } else {
                tr("Nothing open between you").to_string()
            };
            let line_icon = if pl.me {
                IconName::User
            } else if they_wait > 0 {
                IconName::HandHelping
            } else if i_wait > 0 {
                IconName::Hourglass
            } else {
                IconName::Boxes
            };
            let who = pl.name.clone();
            grid = grid.child(
                glass_button(&p, ("ap-player", i))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .items_stretch()
                    .cursor_pointer()
                    .when(pl.me, |d| d.border_color(p.accent.opacity(0.55)))
                    .hover(|s| s.bg(p.surface_hover).border_color(p.accent.opacity(0.4)))
                    .on_click(cx.listener(move |this, _, _, cx| this.open(Detail::Player(who.clone()), cx)))
                    .child(
                        div()
                            .relative()
                            .h(px(banner_h))
                            .w_full()
                            .overflow_hidden()
                            .bg(linear_gradient(120., linear_color_stop(hsla(hue, 0.5, 0.34, 1.), 0.), linear_color_stop(hsla((hue + 0.1) % 1., 0.5, 0.18, 1.), 1.)))
                            .when_some(banner, |d, b| d.child(img(b).absolute().top_0().left_0().w_full().h(px(banner_h)).object_fit(ObjectFit::Cover)))
                            .child(div().absolute().inset_0().bg(linear_gradient(180., linear_color_stop(hsla(0., 0., 0., 0.05), 0.), linear_color_stop(hsla(0., 0., 0., 0.55), 1.))))
                            .child(
                                div().absolute().top_2().right_2().child(
                                    div()
                                        .h(px(22.))
                                        .px_2p5()
                                        .rounded_full()
                                        .bg(hsla(0., 0., 0., 0.55))
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .child(div().size(px(7.)).rounded_full().bg(color))
                                        .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(hsla(0., 0., 1., 0.92)).child(player_status(pl.status))),
                                ),
                            ),
                    )
                    .child(div().px_3().py_3().flex().flex_col().gap_2().child(self.player(&pl.name, &pl.game, 36.)).child(fact(&p, line_icon, line))),
            );
        }
        grid.into_any_element()
    }

    // ------------------------------------------------------------------ chat and log

    fn render_line(&mut self, i: usize, l: &LogLine) -> AnyElement {
        let p = self.pal;
        let ic = match l.kind.as_str() {
            "Chat" | "ServerChat" => IconName::MessageSquare,
            "ItemSend" | "ItemCheat" => IconName::Gift,
            "Hint" => IconName::Lightbulb,
            "DeathLink" => IconName::Skull,
            "Join" | "Part" | "TagsChanged" => IconName::User,
            "Goal" | "Release" | "Collect" => IconName::Trophy,
            _ => IconName::Info,
        };
        // the line as pieces of text, each with its colour and whether it is a player's name;
        // a chat message names its writer only in plain text ("Name: message")
        let mut pieces: Vec<(String, Option<HighlightStyle>, bool)> = l.parts.iter().map(|part| (part.text.clone(), part_style(&p, &part.kind), matches!(part.kind, PartKind::Player { .. }))).collect();
        if !pieces.iter().any(|x| x.2) {
            let text = l.text();
            if let Some((name, rest)) = text.split_once(": ").filter(|(name, _)| self.art.slots.contains_key(*name)) {
                let me = *name == self.target.slot;
                pieces = vec![(name.to_string(), part_style(&p, &PartKind::Player { me }), true), (format!(": {rest}"), None, false)];
            }
        }
        // words that wrap as a whole; a player's name stays in one piece and gets their face
        let mut words: Vec<(Vec<(String, Option<HighlightStyle>)>, Option<String>)> = vec![(vec![], None)];
        for (text, style, player) in pieces {
            if player {
                let word = words.last_mut().expect("never empty");
                if word.1.is_none() && self.art.slots.contains_key(&text) {
                    word.1 = Some(text.clone());
                }
                word.0.push((text, style));
                continue;
            }
            for (n, bit) in text.split(' ').enumerate() {
                if n > 0 {
                    words.push((vec![], None));
                }
                if !bit.is_empty() {
                    words.last_mut().expect("never empty").0.push((bit.to_string(), style));
                }
            }
        }
        let mut flow = div().flex_1().min_w_0().flex().flex_wrap().items_center().gap_x(px(4.)).text_sm().line_height(px(22.));
        for (runs, face) in words.into_iter().filter(|w| !w.0.is_empty()) {
            let mut text = String::new();
            let mut highlights = vec![];
            for (run, style) in runs {
                let start = text.len();
                text.push_str(&run);
                if let Some(style) = style {
                    highlights.push((start..text.len(), style));
                }
            }
            let mut word = div().h(px(22.)).flex().items_center();
            if let Some(name) = face {
                word = word.gap_1().child(self.avatar(&name, 18.));
            }
            flow = flow.child(word.child(StyledText::new(text).with_highlights(highlights)));
        }
        div()
            .id(("ap-line", i))
            .px_3()
            .py_2()
            .rounded(px(12.))
            .flex()
            .items_start()
            .gap_3()
            .when(l.mine, |d| d.bg(p.accent_soft))
            .child(div().size(px(22.)).flex_shrink_0().flex().items_center().justify_center().child(icon(ic).size_4().text_color(if l.mine { p.accent } else { p.dim })))
            .child(flow)
            .child(div().flex_shrink_0().h(px(22.)).flex().items_center().text_xs().text_color(p.dim).child(l.time.format("%H:%M").to_string()))
            .into_any_element()
    }

    fn render_log(&mut self, st: &State, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal;
        let lines: Vec<&LogLine> = st.log.iter().filter(|l| !self.only_mine || l.mine).collect();
        let skip = lines.len().saturating_sub(LOG_LINES);
        // keep the newest line in view while new ones arrive
        if lines.len() != self.seen_lines {
            self.seen_lines = lines.len();
            self.scroll.scroll_to_bottom();
            cx.notify();
        }
        let only_mine = self.only_mine;
        let list: AnyElement = if lines.is_empty() {
            div().px(px(PAGE)).pt_3().child(quiet(&p, IconName::MessageSquare, tr("It is quiet. Found items and messages from everyone show up here."))).into_any_element()
        } else {
            div().px(px(PAGE - 8.)).py_2().flex().flex_col().gap_0p5().children(lines[skip..].iter().enumerate().map(|(i, l)| self.render_line(i, l)).collect::<Vec<_>>()).into_any_element()
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div().id("log-mine").px(px(PAGE)).pt_3().h(px(40.)).flex().items_center().text_sm().text_color(p.muted).child(
                    Switch::new("ap-mine").checked(only_mine).small().label(tr("Only what is about me")).on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.only_mine = *on;
                        this.seen_lines = 0;
                        cx.notify()
                    })),
                ),
            )
            .child(div().flex_1().min_h_0().relative().child(div().id("ap-log").size_full().overflow_y_scroll().track_scroll(&self.scroll).child(list)).child(vbar(&self.scroll)))
            .child(
                div()
                    .px(px(PAGE))
                    .py_3()
                    .border_t_1()
                    .border_color(p.border)
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(Input::new(&self.chat)))
                    .child(Button::new("chat-send").primary().icon(IconName::SendHorizontal).tooltip(tr("Send")).on_click(cx.listener(|this, _, window, cx| this.send_chat(window, cx)))),
            )
            .into_any_element()
    }
}

impl Render for Companion {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // the overlay's note after the game started is all the window shows then
        if let Some(hint) = self.render_overlay_hint() {
            return hint;
        }
        let p = self.pal;
        let st = self.feed.state();
        if self.art.slots.len() != st.players.len() {
            self.art.slots = st.players.iter().map(|pl| (pl.name.clone(), pl.slot)).collect();
        }
        let waiting = st.hints.iter().filter(|h| h.for_me && !h.found).count();
        let tab = self.tab;
        // width of the page: the window, or the overlay's column
        let win_w = f32::from(window.viewport_size().width);
        let page_w = match self.overlay.as_ref().map(|o| o.prefs.layout.as_str()) {
            Some("full") => win_w.min(820.),
            Some(_) => overlay::MAIN_W,
            None => win_w,
        };
        let body: AnyElement = match tab {
            Tab::Overview => self.render_overview(&st, cx),
            Tab::Items => self.render_items(&st, cx),
            Tab::World => self.render_world(&st, cx),
            Tab::Tree => self.render_tree(&st, page_w, cx),
        };
        // the page scrolls as a whole; a change of page fades and slides in
        let page: AnyElement = div()
            .size_full()
            .relative()
            .child(div().id(("page-scroll", tab as usize)).size_full().overflow_y_scroll().track_scroll(&self.page_scroll).child(div().pb(px(72.)).child(body).with_animation(("page", tab as usize), Animation::new(Duration::from_millis(260)).with_easing(ease_out_quint()), |el, t| el.opacity(t).pt(px(12. * (1. - t))))))
            .child(vbar(&self.page_scroll))
            .into_any_element();
        // while the chat is open, everything in it counts as seen
        let chats = Self::chat_count(&st);
        if self.detail == Some(Detail::Chat) {
            self.chat_seen = chats;
        }
        let unread = chats.saturating_sub(self.chat_seen);
        let chat_button = pressable("chat-fab")
            .accessibility_label(tr("Chat"))
            // the button lies over the list: a click is for the button alone
            .occlude()
            .absolute()
            .right(px(PAGE + 8.))
            .bottom(px(PAGE))
            .size(px(56.))
            .rounded_full()
            .bg(p.accent)
            .text_color(p.accent_fg)
            .shadow_lg()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.opacity(0.9))
            .child(icon(IconName::MessageSquare).size_6())
            .when(unread > 0, |d| {
                d.child(div().absolute().top(px(-2.)).right(px(-2.)).h(px(20.)).min_w(px(20.)).px_1().rounded_full().bg(p.danger).text_color(hsla(0., 0., 1., 1.)).border_2().border_color(p.content).text_size(px(10.)).font_weight(FontWeight::BOLD).flex().items_center().justify_center().child(unread.min(99).to_string()))
            })
            .on_click(cx.listener(|this, _, _, cx| this.open(Detail::Chat, cx)))
            .with_animation("chat-fab", Animation::new(Duration::from_millis(320)).with_easing(ease_out_quint()), |el, t| el.opacity(t).bottom(px(PAGE - 16. * (1. - t))));
        let sheet = self.render_detail(&st, window, cx);
        let overlay = self.overlay.as_ref().map(|o| (o.prefs.opacity, o.prefs.layout == "full", o.prefs.layout == "compact"));
        // the overlay over the game: the chat gets a column of its own where there is room
        let width = f32::from(window.viewport_size().width);
        let side = overlay.is_some_and(|(_, full, compact)| !full && !compact);
        let chat_column = side && width >= overlay::TWO_COLUMNS;
        if chat_column && self.overlay.as_ref().is_some_and(|o| o.prefs.chat_open) {
            self.chat_seen = chats;
        }
        let unread = chats.saturating_sub(self.chat_seen);
        let content = div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            // the overlay lets a little of the game shine through even at full strength
            .bg(if overlay.is_some() { p.content.opacity(0.94) } else { p.content })
            .child(self.render_hero(&st, cx))
            .child(self.render_progress(&st))
            .child(
                glass(&p)
                    .mx(px(PAGE))
                    .mt_3()
                    .p_1()
                    .flex()
                    .gap_1()
                    .child(self.nav_item("nav-ov", Tab::Overview, IconName::LayoutDashboard, tr("Overview"), Some(waiting), cx))
                    .child(self.nav_item("nav-items", Tab::Items, IconName::Backpack, tr("Items"), None, cx))
                    .child(self.nav_item("nav-world", Tab::World, IconName::Earth, tr("My world"), None, cx))
                    .child(self.nav_item("nav-tree", Tab::Tree, IconName::Network, tr("Skill tree"), None, cx)),
            )
            .child(div().flex_1().min_h_0().child(page))
            .when(!chat_column, |d| d.child(chat_button))
            .children(sheet);
        let root = div()
            .id("companion")
            .size_full()
            .relative()
            .text_color(p.text)
            .font_family(".SystemUIFont")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key != "escape" {
                    return;
                }
                // Esc closes a pop-up first, then puts the overlay away
                if this.detail.is_some() {
                    this.close_detail(cx);
                } else if this.is_overlay() {
                    this.overlay_key(window, cx);
                }
            }));
        match overlay {
            None => root
                .flex()
                .flex_col()
                .bg(p.window)
                .child(content)
                // only the window's buttons, like the main window: no title, no strip of its own;
                // the rest of the bar still moves the window
                .child(div().absolute().top_0().left_0().right_0().flex().flex_col().child(TitleBar::new().w_full().bg(hsla(0., 0., 0., 0.)).border_color(hsla(0., 0., 0., 0.)).text_color(hsla(0., 0., 1., 0.92))))
                .into_any_element(),
            Some((opacity, _, _)) if side => {
                let chat = chat_column.then(|| self.render_overlay_chat(&st, cx));
                self.render_overlay_side(root, content, chat, unread, opacity, width, cx)
            }
            Some((opacity, full, _)) => {
                let bar = self.render_overlay_bar(cx);
                let panel = div()
                    .relative()
                    .size_full()
                    .when(full, |d| d.max_w(px(820.)))
                    .rounded(px(16.))
                    .border_1()
                    .overflow_hidden()
                    .border_color(p.border)
                    .flex()
                    .flex_col()
                    .child(content)
                    .children(bar);
                let travel = f32::from(window.viewport_size().width);
                let panel = self.overlay_slide(panel, opacity, if full { 120. } else { travel });
                root.when(full, |d| d.bg(hsla(0., 0., 0., 0.45)).flex().justify_center().p(px(48.))).child(panel).into_any_element()
            }
        }
    }
}

/// What the debug previews take over from the app's settings.
#[cfg(debug_assertions)]
struct Look {
    paths: kastrel_core::paths::Paths,
    eco: kastrel_core::ecosystem::Ecosystem,
    pal: Palette,
    transparent: bool,
    dark: bool,
    prefs: kastrel_core::settings::OverlaySettings,
}

#[cfg(debug_assertions)]
fn look() -> Look {
    use kastrel_core::paths::Paths;
    let app_dir = Paths::default_app_dir();
    let settings = kastrel_core::settings::GlobalSettings::load(&app_dir);
    crate::i18n::set_locale(&settings.locale);
    let root = if settings.data_directory.is_empty() { app_dir.join("data") } else { PathBuf::from(&settings.data_directory) };
    let paths = Paths::new(root, app_dir);
    let eco = kastrel_core::ecosystem::load_cached(&paths.ecosystem_cache());
    let pal = Palette::new(settings.dark_theme, &settings.accent, settings.transparency);
    Look { paths, eco, pal, transparent: settings.transparency, dark: settings.dark_theme, prefs: settings.overlay.clone() }
}

/// The plain companion window of the debug previews.
#[cfg(debug_assertions)]
fn preview_window_options(title: &str, w: f32, cx: &App) -> WindowOptions {
    let mut opts = TitleBar::window_options();
    opts.window_background = WindowBackgroundAppearance::MicaBackdrop;
    if let Some(t) = opts.titlebar.as_mut() {
        t.title = Some(title.to_string().into());
    }
    opts.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(None, size(px(w), px(940.)), cx)));
    opts
}

/// What `--companion-preview` was asked for.
#[cfg(debug_assertions)]
struct Preview {
    target: Target,
    as_overlay: bool,
    with_hint: bool,
    scroll: Option<f32>,
}

#[cfg(debug_assertions)]
impl Preview {
    fn parse(args: &[String]) -> Option<Self> {
        // `--overlay` anywhere: open it as the overlay, called up with the overlay key
        let as_overlay = args.iter().any(|a| a == "--overlay" || a == "--hint");
        // `--hint`: start with the note that names the key, over the window in front
        let with_hint = args.iter().any(|a| a == "--hint");
        // `scroll=<px>`: scrolled down that far (the plain window only)
        let scroll: Option<f32> = args.iter().find_map(|a| a.strip_prefix("scroll=")).and_then(|v| v.parse().ok());
        let args: Vec<String> = args.iter().filter(|a| *a != "--overlay" && *a != "--hint" && !a.starts_with("scroll=")).cloned().collect();
        if args.len() < 3 {
            return None;
        }
        let target = Target { host: args[0].clone(), port: args[1].parse().unwrap_or(0), slot: args[2].clone(), password: args.get(3).cloned().unwrap_or_default() };
        Some(Self { target, as_overlay, with_hint, scroll })
    }
}

/// Development aid: open only the companion window, as a viewer of the given room.
/// `Kastrel.exe --companion-preview <host> <port> <slot> [password]` (debug builds only).
#[cfg(debug_assertions)]
pub fn preview(args: &[String]) {
    let Some(p) = Preview::parse(args) else {
        eprintln!("usage: --companion-preview <host> <port> <slot> [password] [--overlay]");
        return;
    };
    let look = look();
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| preview_open(p, look, cx));
}

/// The windows of [`preview`], in a running app.
#[cfg(debug_assertions)]
fn preview_open(p: Preview, look: Look, cx: &mut App) {
    let Preview { target, as_overlay, with_hint, scroll } = p;
    let Look { paths, eco, pal, transparent, dark, prefs } = look;
    gpui_kit::init(cx);
    crate::theme::apply(&pal, cx);
    if as_overlay {
        let cache = paths.archipelago_packages();
        let game_art = GameArt::from(&eco, &paths);
        let title = format!("{} · Overlay", target.slot);
        let key = prefs.hotkey.clone();
        let (handle, view) = gpui_kit::open_window(overlay_options(cx), cx, move |window, cx| {
            cx.new(|cx| {
                let mut c = Companion::new(target, cache, None, pal, title, game_art, window, cx);
                start_tab(&mut c);
                c.into_overlay(prefs, None)
            })
        })
        .expect("failed to open window");
        overlay_window_opened(handle, cx);
        // DeathLink notes, as Kastrel shows them
        let deaths = view.read(cx).feed.clone();
        cx.spawn(async move |cx| {
            let (mut seen, mut note) = (deaths.deaths().0, None);
            loop {
                cx.background_executor().timer(Duration::from_millis(200)).await;
                let (total, latest) = deaths.deaths();
                if total > seen {
                    seen = total;
                    if let Some(d) = latest {
                        let desk = desk();
                        let front = (desk.foreground)().filter(|f| (desk.pid_of)(*f) != std::process::id());
                        let previous = note.take();
                        note = cx.update(|cx| crate::death_note::show(d, pal, front, previous, cx));
                    }
                }
            }
        })
        .detach();
        let _ = handle.update(cx, |_, window, cx| {
            view.update(cx, |v, cx| match (desk().foreground)().filter(|_| with_hint) {
                Some(front) => v.overlay_hint(front, window, cx),
                None => v.overlay_hotkey(None, window, cx),
            })
        });
        match crate::platform_win::Hotkey::register(&key) {
            Ok(hotkey) => {
                cx.spawn(async move |cx| loop {
                    cx.background_executor().timer(Duration::from_millis(50)).await;
                    while hotkey.presses.try_recv().is_ok() {
                        let _ = handle.update(cx, |_, window, cx| view.update(cx, |v, cx| v.overlay_hotkey(None, window, cx)));
                    }
                })
                .detach();
            }
            Err(e) => eprintln!("{e}"),
        }
        return;
    }
    let opts = preview_window_options("Archipelago · Preview", 700., cx);
    let cache = paths.archipelago_packages();
    let game_art = GameArt::from(&eco, &paths);
    let title = format!("{} · Preview", target.slot);
    let (handle, view) = gpui_kit::open_window(opts, cx, move |window, cx| {
        window.on_next_frame(move |w, _| crate::platform_win::apply_backdrop(w, if transparent { crate::platform_win::Backdrop::Acrylic } else { crate::platform_win::Backdrop::Mica }, dark));
        cx.new(|cx| {
            let mut c = Companion::new(target, cache, None, pal, title, game_art, window, cx);
            start_tab(&mut c);
            c
        })
    })
    .expect("failed to open window");
    // `scroll=<px>`: down the page once the room has come in, as a player would scroll
    if let Some(y) = scroll {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            let _ = handle.update(cx, |_, _, cx| {
                view.update(cx, |v, cx| {
                    v.page_scroll.set_offset(point(px(0.), px(-y)));
                    cx.notify()
                })
            });
        })
        .detach();
    }
    cx.on_window_closed(|cx, _| cx.quit()).detach();
}

/// What `--companion-demo` was asked for.
#[cfg(debug_assertions)]
struct Demo {
    tab: Tab,
    side: tree::TreeSide,
    narrow: bool,
    as_overlay: bool,
    full: bool,
    scroll: Option<f32>,
}

#[cfg(debug_assertions)]
impl Demo {
    fn parse(args: &[String]) -> Self {
        let has = |a: &str| args.iter().any(|x| x == a);
        let tab = if has("overview") { Tab::Overview } else if has("items") { Tab::Items } else if has("world") { Tab::World } else { Tab::Tree };
        let side = if has("waits") { tree::TreeSide::Waits } else { tree::TreeSide::Needs };
        // `overlay` (and `full` for the layout over the whole game): the overlay over the window
        // in front, brought up as the key does after two seconds
        let scroll: Option<f32> = args.iter().find_map(|a| a.strip_prefix("scroll=")).and_then(|v| v.parse().ok());
        Self { tab, side, narrow: has("narrow"), as_overlay: has("overlay"), full: has("full"), scroll }
    }
}

/// Debug builds: the companion window on a made-up room, for screenshots.
/// `--companion-demo [needs|waits] [narrow] [overview|items|world]`
#[cfg(debug_assertions)]
pub fn demo(args: &[String]) {
    let d = Demo::parse(args);
    let look = look();
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| demo_open(d, look, cx));
}

/// The window of [`demo`], in a running app.
#[cfg(debug_assertions)]
fn demo_open(d: Demo, look: Look, cx: &mut App) {
    let Demo { tab, side, narrow, as_overlay, full, scroll } = d;
    let Look { paths, eco, pal, transparent, dark, mut prefs } = look;
    if full {
        prefs.layout = "full".into();
    } else if as_overlay {
        prefs.layout = "side".into();
    }
    gpui_kit::init(cx);
    crate::theme::apply(&pal, cx);
    let cache = paths.archipelago_packages();
    let game_art = GameArt::from(&eco, &paths);
    // nobody listens there: the viewer gives up, the made-up room takes its place
    let target = Target { host: "127.0.0.1".into(), port: 1, slot: "Justin".into(), password: String::new() };
    let made_up = move |c: Companion| Companion { _viewer: None, feed: Feed::fixed(crate::dev::demo_state()), tab, tree_side: side, ..c };
    if as_overlay {
        let (handle, view) = gpui_kit::open_window(overlay_options(cx), cx, move |window, cx| {
            cx.new(|cx| made_up(Companion::new(target, cache, None, pal, "Justin · Lethal Company".into(), game_art, window, cx).into_overlay(prefs, None)))
        })
        .expect("failed to open window");
        overlay_window_opened(handle, cx);
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = handle.update(cx, |_, window, cx| view.update(cx, |v, cx| v.overlay_hotkey(None, window, cx)));
            // `scroll=<px>`: down the page once it is laid out, as a player would scroll
            if let Some(y) = scroll {
                cx.background_executor().timer(Duration::from_millis(900)).await;
                let _ = handle.update(cx, |_, _, cx| {
                    view.update(cx, |v, cx| {
                        v.page_scroll.set_offset(point(px(0.), px(-y)));
                        cx.notify()
                    })
                });
            }
        })
        .detach();
        return;
    }
    let opts = preview_window_options("Archipelago · Demo", if narrow { 552. } else { 760. }, cx);
    gpui_kit::open_window(opts, cx, move |window, cx| {
        window.on_next_frame(move |w, _| crate::platform_win::apply_backdrop(w, if transparent { crate::platform_win::Backdrop::Acrylic } else { crate::platform_win::Backdrop::Mica }, dark));
        cx.new(|cx| made_up(Companion::new(target, cache, None, pal, "Justin · Lethal Company".into(), game_art, window, cx)))
    })
    .expect("failed to open window");
    cx.on_window_closed(|cx, _| cx.quit()).detach();
}

/// The overlay's window: above everything, no frame, no taskbar button, see-through where
/// nothing is drawn. It opens hidden; [`Companion::overlay_key`] brings it up.
pub fn overlay_options(cx: &App) -> WindowOptions {
    WindowOptions {
        kind: WindowKind::PopUp,
        window_background: WindowBackgroundAppearance::Transparent,
        titlebar: None,
        show: false,
        focus: false,
        is_movable: true,
        is_resizable: false,
        is_minimizable: false,
        // it is mostly in view while the game has the keyboard: keep its frames smooth then
        inactive_frame_interval: None,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(460.), px(760.)), cx))),
        ..Default::default()
    }
}

/// Call once the overlay's window is open. The component library paints the theme's
/// background on every window's root; the overlay's root has to stay see-through, or that
/// background shows wherever the panel is not (around the start note, while sliding).
pub fn overlay_window_opened(handle: AnyWindowHandle, cx: &mut App) {
    let _ = handle.update(cx, |_, window, cx| {
        let d = desk();
        if let Some(h) = (d.hwnd)(window) {
            (d.no_frame)(h);
        }
        gpui_kit::base::Root::update(window, cx, |root, _, cx| {
            let style = std::mem::take(root.style());
            *root.style() = style.bg(hsla(0., 0., 0., 0.));
            cx.notify();
        })
    });
}

/// What an item's kind means, in plain words: (name, explanation).
fn kind_words(flags: i64) -> (&'static str, &'static str) {
    if flags & 0b001 != 0 {
        (tr("Important"), tr("This opens up something new. Someone cannot go on without it."))
    } else if flags & 0b100 != 0 {
        (tr("Trap"), tr("A trap. Nobody really wants to get this."))
    } else if flags & 0b010 != 0 {
        (tr("Useful"), tr("Handy to have, but nobody is stuck without it."))
    } else {
        (tr("Small stuff"), tr("A little extra. Nice, but not needed."))
    }
}

impl Companion {
    /// A line in the detail pop-up: a round icon, a small caption and the value below it.
    fn detail_line(&self, ic: IconName, caption: impl Into<SharedString>, value: impl Into<SharedString>) -> Div {
        let p = self.pal;
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(div().size(px(38.)).flex_shrink_0().rounded_full().bg(p.surface_active).flex().items_center().justify_center().child(icon(ic).size_4().text_color(p.muted)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    // plain blocks, so a long place name wraps instead of running out of the card
                    .child(div().text_xs().text_color(p.muted).child(caption.into()))
                    .child(div().text_sm().child(value.into())),
            )
    }

    /// Like [`Self::detail_line`], led by a player's face.
    fn detail_line_face(&mut self, name: &str, caption: impl Into<SharedString>, value: impl Into<SharedString>) -> Div {
        let p = self.pal;
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(self.avatar(name, 38.))
            .child(div().flex_1().min_w_0().flex().flex_col().child(div().text_xs().text_color(p.muted).child(caption.into())).child(div().text_sm().child(value.into())))
    }

    /// A player as a tappable row with the picture of their game.
    fn detail_player(&mut self, id: (&'static str, usize), caption: &'static str, name: &str, st: &State, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal;
        let game = st.players.iter().find(|pl| pl.name == name).map(|pl| pl.game.clone()).unwrap_or_default();
        let who = name.to_string();
        let thumb = self.game_thumb(&game, 34.);
        glass_button(&p, id)
            .p_3()
            .flex()
            .items_center()
            .gap_3()
            .cursor_pointer()
            .hover(|s| s.bg(p.surface_hover).border_color(p.accent.opacity(0.4)))
            .child(div().flex_1().min_w_0().flex().flex_col().gap_1p5().child(div().h(px(16.)).flex().items_center().text_xs().text_color(p.muted).child(caption)).child(self.player(name, &game, 36.)))
            .children(thumb)
            .child(icon(IconName::ChevronRight).size_4().text_color(p.dim))
            .on_click(cx.listener(move |this, _, _, cx| this.open(Detail::Player(who.clone()), cx)))
            .into_any_element()
    }

    /// The top of an item's pop-up: big badge, name, kind and what that kind means.
    fn detail_item_head(&self, name: &str, flags: i64) -> Div {
        let p = self.pal;
        let (kind, words) = kind_words(flags);
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(item_badge(&p, flags, 64.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .child(div().text_size(px(22.)).line_height(px(28.)).font_weight(FontWeight::BOLD).text_color(item_color(&p, flags)).child(name.to_string()))
                            .child(div().flex().child(pill(kind, item_color(&p, flags)))),
                    ),
            )
            .child(div().text_sm().text_color(p.muted).child(words))
    }

    fn render_detail(&mut self, st: &State, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.pal;
        let detail = self.detail.clone()?;
        let mut col = div().flex().flex_col().gap_3();
        match &detail {
            Detail::Item(name) => {
                let got: Vec<_> = st.items.iter().filter(|i| &i.name == name).cloned().collect();
                let hints: Vec<HintView> = st.hints.iter().filter(|h| h.for_me && &h.item == name).cloned().collect();
                let own: Vec<WorldItem> = st.world.iter().filter(|w| w.mine && !w.checked && &w.item == name).cloned().collect();
                let flags = got.first().map(|i| i.flags).or(hints.first().map(|h| h.flags)).or(own.first().map(|w| w.flags)).unwrap_or(0);
                col = col.child(self.detail_item_head(name, flags));
                if !got.is_empty() {
                    col = col.child(heading(&p, tr("Already received"), Some(got.len())));
                    let mut list = glass(&p).p_3().flex().flex_col().gap_3();
                    for it in got.iter().rev().take(8) {
                        let from = if it.from == "Archipelago" { tr("From the start").to_string() } else { format!("{} {}", tr("Found by"), it.from) };
                        let line = if it.from == "Archipelago" { self.detail_line(IconName::Gift, from, it.location.clone()) } else { self.detail_line_face(&it.from, from, it.location.clone()) };
                        list = list.child(line);
                    }
                    col = col.child(list);
                }
                let open_hints: Vec<&HintView> = hints.iter().filter(|h| !h.found).collect();
                if !open_hints.is_empty() || !own.is_empty() {
                    col = col.child(heading(&p, tr("Not collected yet"), Some(open_hints.len() + own.len()))).child(hint_text(&p, tr("You get it as soon as that place is collected.")));
                    for (i, h) in open_hints.iter().enumerate() {
                        if h.in_my_world {
                            col = col.child(glass(&p).p_3().child(self.detail_line(IconName::House, tr("In your own world"), h.location.clone())));
                        } else {
                            col = col.child(self.detail_player(("d-with", i), tr("It lies with"), &h.finding, st, cx)).child(glass(&p).p_3().child(self.detail_line(IconName::MapPin, tr("Place"), h.location.clone())));
                        }
                    }
                    for w in &own {
                        col = col.child(glass(&p).p_3().child(self.detail_line(IconName::House, tr("In your own world"), w.location.clone())));
                    }
                }
                if got.is_empty() && open_hints.is_empty() && own.is_empty() {
                    let price = Self::hint_price(st);
                    let can_hint = st.status == Status::Connected && (price == 0 || st.hint_points >= price);
                    let (feed, item) = (self.feed.clone(), name.clone());
                    col = col.child(quiet(&p, IconName::CircleQuestionMark, tr("Nobody knows yet where this lies. A hint finds out, if the item is part of this round."))).child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(Button::new("d-hint").primary().icon(IconName::Lightbulb).label(tr("Ask for a hint")).disabled(!can_hint).on_click(cx.listener(move |this, _, _, cx| {
                                feed.say(format!("!hint {item}"));
                                // the server answers in the chat
                                this.open(Detail::Chat, cx)
                            })))
                            .child(div().flex_1().min_w_0().text_xs().text_color(p.muted).child(if price > 0 { format!("{} {} {}, {} {}", tr("Costs"), price, tr("points"), tr("you have"), st.hint_points) } else { tr("They are free here").to_string() })),
                    );
                }
            }
            Detail::Place(id) => {
                let Some(w) = st.world.iter().find(|w| w.location_id == *id).cloned() else {
                    self.detail = None;
                    return None;
                };
                let asked = st.hints.iter().any(|h| h.in_my_world && !h.found && h.location == w.location && h.receiving == w.receiver);
                col = col.child(self.detail_item_head(&w.item, w.flags));
                if w.mine {
                    col = col.child(glass(&p).p_3().child(self.detail_line(IconName::User, tr("For"), tr("You. This one is yours."))));
                } else {
                    col = col.child(self.detail_player(("d-for", 0), tr("It is for"), &w.receiver, st, cx));
                }
                col = col.child(
                    glass(&p)
                        .p_3()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(self.detail_line(IconName::MapPin, tr("Where it lies in your world"), w.location.clone()))
                        .child(self.detail_line(
                            if w.checked { IconName::Check } else { IconName::Hourglass },
                            tr("Status"),
                            if w.checked {
                                tr("You already collected this. It is on its way or has arrived.")
                            } else if asked {
                                tr("There is a hint for it, so whoever gets it knows it lies here. It waits for you to collect it.")
                            } else {
                                tr("It waits for you to collect it.")
                            },
                        )),
                );
            }
            Detail::Player(name) => {
                let Some(pl) = st.players.iter().find(|pl| &pl.name == name).cloned() else {
                    self.detail = None;
                    return None;
                };
                let banner = self.art.banner(&pl.game, true);
                let hue = name_hue(&pl.name);
                let color = match pl.status {
                    30 => p.accent,
                    20 | 10 | 5 => p.info,
                    _ => p.dim,
                };
                col = col.child(
                    div()
                        .relative()
                        .h(px(150.))
                        .w_full()
                        .rounded(px(RADIUS))
                        .overflow_hidden()
                        .bg(linear_gradient(120., linear_color_stop(hsla(hue, 0.5, 0.34, 1.), 0.), linear_color_stop(hsla((hue + 0.1) % 1., 0.5, 0.18, 1.), 1.)))
                        .when_some(banner, |d, b| d.child(img(b).absolute().top_0().left_0().w_full().h(px(150.)).object_fit(ObjectFit::Cover)))
                        .child(div().absolute().inset_0().bg(linear_gradient(180., linear_color_stop(hsla(0., 0., 0., 0.05), 0.), linear_color_stop(hsla(0., 0., 0., 0.78), 1.))))
                        .child(
                            div()
                                .absolute()
                                .left_4()
                                .right_4()
                                .bottom_3()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(self.avatar(&pl.name, 48.).border_2().border_color(hsla(0., 0., 1., 0.18)))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .child(div().h(px(26.)).flex().items_center().text_size(px(20.)).font_weight(FontWeight::BOLD).text_color(hsla(0., 0., 1., 0.98)).child(div().truncate().child(pl.name.clone())))
                                        .child(div().h(px(18.)).flex().items_center().text_sm().text_color(hsla(0., 0., 1., 0.74)).child(div().truncate().child(pl.game.clone()))),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .h(px(26.))
                                        .px_3()
                                        .rounded_full()
                                        .bg(hsla(0., 0., 0., 0.55))
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(div().size(px(7.)).rounded_full().bg(color))
                                        .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(hsla(0., 0., 1., 0.92)).child(if pl.me { tr("That is you") } else { player_status(pl.status) })),
                                ),
                        ),
                );
                let here: Vec<WorldItem> = st.world.iter().filter(|w| !w.checked && w.receiver == pl.name && (pl.me || !w.mine)).cloned().collect();
                let theirs: Vec<HintView> = st.hints.iter().filter(|h| h.for_me && !h.found && h.finding == pl.name && !h.in_my_world).cloned().collect();
                let asked: Vec<HintView> = st.hints.iter().filter(|h| h.in_my_world && !h.found && h.receiving == pl.name && !h.for_me).cloned().collect();
                if !asked.is_empty() {
                    col = col.child(heading(&p, tr("Hinted in your world"), Some(asked.len())));
                    for (i, h) in asked.iter().enumerate() {
                        col = col.child(self.hint_card(("d-asked", i), h, st, cx));
                    }
                }
                if !theirs.is_empty() {
                    col = col.child(heading(&p, tr("Your items there"), Some(theirs.len())));
                    for (i, h) in theirs.iter().enumerate() {
                        col = col.child(self.hint_card(("d-theirs", i), h, st, cx));
                    }
                }
                if !here.is_empty() {
                    let mut sorted = here.clone();
                    sorted.sort_by_key(|w| world_order(st, w));
                    col = col.child(heading(&p, if pl.me { tr("In your own world, for you") } else { tr("Waiting in your world") }, Some(here.len())));
                    let mut list = glass(&p).p_1p5().flex().flex_col();
                    for (i, w) in sorted.iter().take(30).enumerate() {
                        let asked = st.hints.iter().any(|h| h.in_my_world && !h.found && h.location == w.location && h.receiving == w.receiver);
                        list = list.child(self.world_row(("d-here", i), w, asked, cx));
                    }
                    col = col.child(list);
                }
                if asked.is_empty() && theirs.is_empty() && here.is_empty() {
                    col = col.child(quiet(&p, IconName::CircleCheckBig, tr("Nothing open between you")));
                }
            }
            Detail::Players => {
                let inner = (f32::from(window.viewport_size().width) - 40.).min(540.) - 2. * PAGE;
                col = col.child(self.render_players(st, inner, cx));
            }
            Detail::Chat => {}
        }
        let seq = self.detail_seq;
        // The pop-up is as tall as what it shows, up to what the window has room for; beyond
        // that its content scrolls. The height is given in pixels because a share of a height
        // that itself follows the content does not hold the content back.
        let room = (f32::from(window.viewport_size().height) - 140.).max(160.);
        let title = match &detail {
            Detail::Item(_) => tr("Item"),
            Detail::Place(_) => tr("In your world"),
            Detail::Player(_) => tr("Player"),
            Detail::Players => tr("Players"),
            Detail::Chat => tr("Chat"),
        };
        // the chat keeps its own layout: a list that sticks to the newest line, and the input
        let content: AnyElement = if detail == Detail::Chat {
            div().h(px(room)).child(self.render_log(st, cx)).into_any_element()
        } else {
            div()
                .relative()
                .child(div().id("sheet-scroll").w_full().max_h(px(room)).overflow_y_scroll().track_scroll(&self.detail_scroll).child(div().px(px(PAGE)).pb_6().child(col)))
                .child(vbar(&self.detail_scroll))
                .into_any_element()
        };
        let can_go_back = !self.back.is_empty();
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .p_5()
                .child(
                    // a click beside the pop-up closes it; the keyboard has the X for that
                    pressable("sheet-backdrop")
                        .accessibility_label(tr("Close"))
                        .tab_stop(false)
                        .absolute()
                        .inset_0()
                        .occlude()
                        .bg(hsla(0., 0., 0., 0.6))
                        .on_click(cx.listener(|this, _, _, cx| this.close_detail(cx)))
                        .with_animation(("sheet-fade", seq), Animation::new(Duration::from_millis(180)), |el, t| el.opacity(t)),
                )
                .child(
                    div()
                        .id("sheet")
                        .relative()
                        .w_full()
                        .max_w(px(540.))
                        .occlude()
                        .rounded(px(20.))
                        .bg(p.popover)
                        .border_1()
                        .border_color(p.border)
                        .shadow_lg()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .h(px(52.))
                                .flex_shrink_0()
                                .pl(px(if can_go_back { 10. } else { PAGE }))
                                .pr_3()
                                .flex()
                                .items_center()
                                .gap_1()
                                .when(can_go_back, |d| d.child(Button::new("sheet-back").ghost().small().icon(IconName::ArrowLeft).on_click(cx.listener(|this, _, _, cx| this.go_back(cx)))))
                                .child(div().flex_1().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.muted).child(title))
                                .child(Button::new("sheet-close").ghost().small().icon(IconName::X).on_click(cx.listener(|this, _, _, cx| this.close_detail(cx)))),
                        )
                        .child(content)
                        .with_animation(("sheet-pop", seq), Animation::new(Duration::from_millis(220)).with_easing(ease_out_quint()), |el, t| el.opacity(t).top(px(14. * (1. - t)))),
                )
                .into_any_element(),
        )
    }
}

/// `KASTREL_COMPANION_TAB=tree|waits|items|world`: the preview starts on that page (debug builds).
#[cfg(debug_assertions)]
fn start_tab(c: &mut Companion) {
    match std::env::var("KASTREL_COMPANION_TAB").unwrap_or_default().as_str() {
        "tree" => c.tab = Tab::Tree,
        "waits" => {
            c.tab = Tab::Tree;
            c.tree_side = tree::TreeSide::Waits;
        }
        "items" => c.tab = Tab::Items,
        "world" => c.tab = Tab::World,
        _ => {}
    }
    // `KASTREL_TREE_OPEN=<player>,…`: those branches start opened
    for name in std::env::var("KASTREL_TREE_OPEN").unwrap_or_default().split(',').filter(|s| !s.is_empty()) {
        c.tree_open.insert(name.to_string());
    }
}

#[cfg(test)]
#[path = "tests/companion.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/companion_live.rs"]
mod live_tests;
