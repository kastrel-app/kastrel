//! The companion as an overlay over a running game, called up and put away with a key.
//!
//! Built the way Discord's current overlay and the graphics drivers' overlays are: a window
//! of its own that stays above the game, has a see-through background and follows the game's
//! window through Windows' window events. Nothing is loaded into the game, so anti-cheat has
//! nothing to object to. The price: a game in exclusive fullscreen covers it; windowed and
//! borderless fullscreen work.
//!
//! Three states (and, for a few seconds after the game started, a small note that names the
//! key):
//! - hidden;
//! - in use: it has the keyboard and the mouse, the game waits behind it;
//! - pinned: it stays in view over the game, but clicks and keys go to the game.
//!
//! The key goes from hidden to in use, and from in use back to hidden (or to pinned, when
//! "pin" is on). From pinned it goes back to in use. Esc and a click into the game do what
//! the key does while it is in use.
use super::*;
use crate::platform_win as win;
use kastrel_core::archipelago::proxy::Watcher;
use kastrel_core::settings::OverlaySettings;
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Mode {
    Hidden,
    /// A small note over the game that just started: which key calls up the overlay.
    Hint,
    Active,
    Pinned,
}

pub(super) struct Overlay {
    pub(super) mode: Mode,
    pub(super) prefs: OverlaySettings,
    /// The key that calls it up, to show on the overlay.
    pub(super) hotkey: String,
    hwnd: Option<win::HWND>,
    /// The game's window it lies over: it gets the keyboard back.
    give_back: Option<win::HWND>,
    watcher: Option<Watcher>,
    /// Keeps it on the game's window while it is in view.
    follower: Option<win::Follower>,
    /// The settings as the follower's thread sees them.
    shared: Arc<Mutex<OverlaySettings>>,
    /// When it last came into use, so the moment of taking the keyboard is not mistaken for
    /// the user leaving.
    shown_at: Instant,
    /// Rounds in a row in which another window had the keyboard.
    away: u8,
    /// The game's and the overlay's place at the last look, to notice the user dragging it.
    last: Option<(Option<win::Rect>, Option<win::Rect>)>,
    /// Counts slides in and out, so each one plays anew; true while sliding in.
    pub(super) slide: (usize, bool),
    /// Counts the chat being folded in or out (0: not since it opened, nothing to animate).
    fold: usize,
}

/// The overlay's settings changed (place, size, how see-through, pinned): to be saved.
pub struct OverlayChanged(pub OverlaySettings);

/// The calls into Windows that the overlay, the DeathLink note and the overlay key make, in
/// one place. Kastrel always uses [`WINDOWS`]; tests put a desktop of their own in its place
/// (with [`use_desk`]), so the overlay's decisions run without real windows.
#[derive(Clone, Copy)]
pub(crate) struct Desk {
    pub hwnd: fn(&Window) -> Option<win::HWND>,
    pub foreground: fn() -> Option<win::HWND>,
    pub pid_of: fn(win::HWND) -> u32,
    pub scale_of: fn(win::HWND) -> f32,
    pub client_rect: fn(win::HWND) -> Option<win::Rect>,
    pub window_rect: fn(win::HWND) -> Option<win::Rect>,
    pub monitor_of: fn(win::HWND) -> Option<win::Rect>,
    pub main_window_of: fn(&[u32]) -> Option<win::HWND>,
    pub place: fn(win::HWND, win::Rect),
    pub set_click_through: fn(win::HWND, bool),
    pub activate: fn(win::HWND),
    pub hide: fn(win::HWND),
    pub show_inactive: fn(win::HWND),
    pub give_back: fn(win::HWND),
    pub no_frame: fn(win::HWND),
    pub follow: fn(win::HWND, win::HWND, Box<dyn Fn(win::Rect) -> win::Rect + Send>) -> Option<win::Follower>,
    /// The window the overlay demo lies over (debug builds), see [`demo_game`].
    pub demo_game: fn() -> Option<win::HWND>,
}

/// The real desktop.
pub(crate) const WINDOWS: Desk = Desk {
    hwnd: win::hwnd,
    foreground: win::foreground,
    pid_of: win::pid_of,
    scale_of: win::scale_of,
    client_rect: win::client_rect,
    window_rect: win::window_rect,
    monitor_of: win::monitor_of,
    main_window_of: win::main_window_of,
    place: win::place,
    set_click_through: win::set_click_through,
    activate: win::activate,
    hide: win::hide,
    show_inactive: win::show_inactive,
    give_back: win::give_back,
    no_frame: win::no_frame,
    follow: win::Follower::start,
    demo_game,
};

thread_local! {
    static DESK: std::cell::Cell<&'static Desk> = const { std::cell::Cell::new(&WINDOWS) };
}

/// The desktop the overlay works on.
pub(crate) fn desk() -> &'static Desk {
    DESK.with(|d| d.get())
}

/// Tests: work on `d` instead of the real desktop, on this thread.
#[cfg(test)]
pub(crate) fn use_desk(d: &'static Desk) {
    DESK.with(|c| c.set(d));
}

impl EventEmitter<OverlayChanged> for Companion {}

/// Gap between the cards and the edges of the game's window, in layout pixels.
const SIDE_GAP: f32 = 12.;
/// Widths of the main card and the chat card in the side layout.
pub(super) const MAIN_W: f32 = 552.;
const CHAT_W: f32 = 420.;
/// From this width of the game's window on, the chat has a column of its own.
pub(super) const TWO_COLUMNS: f32 = MAIN_W + CHAT_W + 3. * SIDE_GAP + 160.;
/// How long it takes to come in and to go (the longest of the staggered parts).
const SLIDE_IN: Duration = Duration::from_millis(520);
const SLIDE_OUT: Duration = Duration::from_millis(320);

impl Companion {
    /// Turn this companion into an overlay. It starts hidden; [`Self::overlay_hotkey`] shows it.
    pub fn into_overlay(mut self, prefs: OverlaySettings, watcher: Option<Watcher>) -> Self {
        // it reads along only while it is in view
        self._watch = None;
        let hotkey = prefs.hotkey.clone();
        let mut prefs = prefs;
        // the small panel is not offered any more
        if prefs.layout != "full" {
            prefs.layout = "side".into();
        }
        let shared = Arc::new(Mutex::new(prefs.clone()));
        self.overlay = Some(Overlay { mode: Mode::Hidden, prefs, hotkey, hwnd: None, give_back: None, watcher, follower: None, shared, shown_at: Instant::now(), away: 0, last: None, slide: (0, true), fold: 0 });
        self
    }

    /// The profile now hosts or joins: whether its game connects through Kastrel, and where.
    pub fn set_game_port(&mut self, port: Option<u16>, cx: &mut Context<Self>) {
        if self.proxy_port != port {
            self.proxy_port = port;
            cx.notify();
        }
    }

    pub fn is_overlay(&self) -> bool {
        self.overlay.is_some()
    }

    /// The overlay key was pressed. `games`: the processes of the running game, if known;
    /// then the key only works while the game (or the overlay) is in front, as with other
    /// overlays. Unknown: it goes over whatever window is in front.
    pub fn overlay_hotkey(&mut self, games: Option<Vec<u32>>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(h) = self.overlay_hwnd(window) else { return };
        let d = desk();
        let front = (d.foreground)();
        if front != Some(h) {
            if let Some(pids) = &games {
                if !front.is_some_and(|f| pids.contains(&(d.pid_of)(f))) {
                    return;
                }
            }
        }
        self.overlay_key(window, cx)
    }

    /// The key was pressed, or Esc in the overlay.
    pub(super) fn overlay_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mode) = self.overlay.as_ref().map(|o| o.mode) else { return };
        match mode {
            Mode::Hidden | Mode::Hint => self.overlay_show(true, window, cx),
            Mode::Pinned => self.overlay_show(false, window, cx),
            Mode::Active => self.overlay_leave(true, cx),
        }
    }

    fn overlay_hwnd(&mut self, window: &Window) -> Option<win::HWND> {
        let o = self.overlay.as_mut()?;
        if o.hwnd.is_none() {
            o.hwnd = (desk().hwnd)(window);
        }
        o.hwnd
    }

    /// Bring it up and give it the keyboard. `place`: it comes out of hiding, so it is put
    /// on the window in front (the game) and follows that from now on.
    fn overlay_show(&mut self, place: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(h) = self.overlay_hwnd(window) else { return };
        let d = desk();
        let mut rect = None;
        if let Some(o) = self.overlay.as_mut() {
            if place {
                // never one of Kastrel's own windows
                o.give_back = (d.demo_game)().or_else(d.foreground).filter(|f| *f != h && (d.pid_of)(*f) != std::process::id());
                let scale = (d.scale_of)(h);
                rect = area_of(o, h).map(|a| bounds(&o.prefs, a, scale));
                // from now on it moves with the game's window, hides while another program
                // is in front and comes back with the game
                o.follower = None;
                if let Some(game) = o.give_back {
                    let shared = o.shared.clone();
                    o.follower = (d.follow)(game, h, Box::new(move |inside| bounds(&shared.lock().unwrap_or_else(|e| e.into_inner()), inside, scale)));
                }
            }
            if o.mode != Mode::Pinned {
                self._watch = o.watcher.as_ref().map(|w| w.watch());
                // it comes into view: slide in from the right
                o.slide = (o.slide.0 + 1, true);
            }
            o.mode = Mode::Active;
            o.shown_at = Instant::now();
            o.away = 0;
            o.last = None;
        }
        // after this event is done: a window moved while GPUI handles one of its events
        // misses its new size
        cx.spawn(async move |_, _| {
            if let Some(r) = rect {
                (d.place)(h, r);
            }
            (d.set_click_through)(h, false);
            (d.activate)(h);
        })
        .detach();
        window.focus(&self.focus, cx);
        // whatever arrived while it was away
        self.seen_lines = 0;
        cx.notify();
    }

    /// Stop using it: it stays pinned over the game if "pin" is on, otherwise it hides.
    /// `give_back`: hand the keyboard back to the game (not needed when the user already
    /// clicked into the game or went to another program).
    fn overlay_leave(&mut self, give_back: bool, cx: &mut Context<Self>) {
        let Some(o) = self.overlay.as_mut() else { return };
        let Some(h) = o.hwnd else { return };
        let d = desk();
        remember_place(o, h);
        let game = o.give_back;
        if o.prefs.pinned {
            o.mode = Mode::Pinned;
            (d.set_click_through)(h, true);
        } else {
            o.mode = Mode::Hidden;
            // stop following first, or the game coming to the front would show it again
            o.follower = None;
            o.give_back = None;
            // slide out to the right; the game gets mouse and keyboard back at once
            o.slide = (o.slide.0 + 1, false);
            let seq = o.slide.0;
            (d.set_click_through)(h, true);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SLIDE_OUT).await;
                let _ = this.update(cx, |this, cx| {
                    // not called up again meanwhile
                    if this.overlay.as_ref().is_some_and(|o| o.mode == Mode::Hidden && o.slide.0 == seq) {
                        (d.hide)(h);
                        this._watch = None;
                        this.detail = None;
                        this.back.clear();
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        if let (true, Some(g)) = (give_back, game) {
            (d.give_back)(g);
        }
        let prefs = o.prefs.clone();
        cx.emit(OverlayChanged(prefs));
        cx.notify();
    }

    /// Put it away whatever "pin" says (the X on its bar, or the game was closed).
    pub fn overlay_dismiss(&mut self, cx: &mut Context<Self>) {
        let Some(o) = self.overlay.as_mut() else { return };
        if o.mode == Mode::Hidden {
            return;
        }
        let was_active = o.mode == Mode::Active;
        let pinned = std::mem::replace(&mut o.prefs.pinned, false);
        self.overlay_leave(was_active, cx);
        if let Some(o) = self.overlay.as_mut() {
            o.prefs.pinned = pinned;
        }
    }

    /// The game just started: show for a few seconds, in a corner of its window, which key
    /// calls up the overlay. It takes neither mouse nor keyboard.
    pub fn overlay_hint(&mut self, game: win::HWND, window: &mut Window, cx: &mut Context<Self>) {
        let Some(h) = self.overlay_hwnd(window) else { return };
        let Some(o) = self.overlay.as_mut() else { return };
        if o.mode != Mode::Hidden {
            return;
        }
        let d = desk();
        let Some(inside) = (d.client_rect)(game) else { return };
        let scale = (d.scale_of)(h);
        o.mode = Mode::Hint;
        o.give_back = Some(game);
        o.follower = (d.follow)(game, h, Box::new(move |inside| hint_bounds(inside, scale)));
        let rect = hint_bounds(inside, scale);
        cx.spawn(async move |this, cx| {
            (d.place)(h, rect);
            (d.set_click_through)(h, true);
            (d.show_inactive)(h);
            cx.background_executor().timer(Duration::from_secs(8)).await;
            let _ = this.update(cx, |this, cx| {
                let Some(o) = this.overlay.as_mut() else { return };
                // still the note: the key was not pressed meanwhile
                if o.mode == Mode::Hint {
                    o.mode = Mode::Hidden;
                    o.follower = None;
                    o.give_back = None;
                    (d.hide)(h);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// The note of [`Self::overlay_hint`], if that is what the window shows right now.
    pub(super) fn render_overlay_hint(&self) -> Option<AnyElement> {
        let o = self.overlay.as_ref().filter(|o| o.mode == Mode::Hint)?;
        let p = self.pal;
        Some(
            div()
                .size_full()
                .px_4()
                .rounded(px(14.))
                .bg(p.popover.opacity(0.94))
                .border_1()
                .border_color(p.border)
                .text_color(p.text)
                .font_family(".SystemUIFont")
                .flex()
                .items_center()
                .gap_3()
                .child(div().size(px(34.)).flex_shrink_0().rounded(px(10.)).bg(p.accent_soft).flex().items_center().justify_center().child(icon(IconName::Earth).size_5().text_color(p.accent)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().h(px(20.)).flex().items_center().text_sm().font_weight(FontWeight::SEMIBOLD).child(tr("Archipelago overlay")))
                        .child(div().h(px(16.)).flex().items_center().text_xs().text_color(p.muted).child(div().truncate().child(tr("Open it over the game with this key")))),
                )
                .child(div().flex_shrink_0().h(px(28.)).px_3().rounded(px(8.)).bg(p.surface_active).border_1().border_color(p.border).flex().items_center().text_sm().font_weight(FontWeight::BOLD).child(o.hotkey.clone()))
                .with_animation("overlay-hint", Animation::new(Duration::from_millis(280)).with_easing(ease_out_quint()), |el, t| el.opacity(t).left(px(60. * (1. - t))))
                .into_any_element(),
        )
    }

    /// Looked at a few times a second while it is in use: the user dragged it somewhere
    /// (remember the place), or clicked into the game or another program (stop using it).
    pub(super) fn overlay_tick(&mut self, cx: &mut Context<Self>) {
        let Some(o) = self.overlay.as_mut() else { return };
        let Some(h) = o.hwnd else { return };
        if o.mode != Mode::Active {
            return;
        }
        let d = desk();
        let now = (o.give_back.and_then(d.client_rect), (d.window_rect)(h));
        if let Some(before) = o.last {
            // the game stood still and the overlay moved: that was the user
            if before.0 == now.0 && before.1 != now.1 {
                remember_place(o, h);
            }
        }
        o.last = Some(now);
        let elsewhere = (d.foreground)().is_some_and(|f| f != h);
        o.away = if elsewhere && o.shown_at.elapsed() > Duration::from_millis(500) { o.away.saturating_add(1) } else { 0 };
        if o.away >= 2 {
            self.overlay_leave(false, cx);
        }
    }

    fn overlay_set(&mut self, window: &mut Window, cx: &mut Context<Self>, change: impl FnOnce(&mut OverlaySettings)) {
        let Some(h) = self.overlay_hwnd(window) else { return };
        let Some(o) = self.overlay.as_mut() else { return };
        let layout = o.prefs.layout.clone();
        change(&mut o.prefs);
        // the small panel does not start glued into the corner
        if o.prefs.layout == "compact" && layout != "compact" && o.prefs.right == 0 && o.prefs.top == 0 {
            o.prefs.right = 24;
            o.prefs.top = 24;
        }
        *o.shared.lock().unwrap_or_else(|e| e.into_inner()) = o.prefs.clone();
        if o.prefs.layout != layout {
            let d = desk();
            if let Some(r) = area_of(o, h).map(|a| bounds(&o.prefs, a, (d.scale_of)(h))) {
                cx.spawn(async move |_, _| (d.place)(h, r)).detach();
            }
        }
        let prefs = o.prefs.clone();
        cx.emit(OverlayChanged(prefs));
        cx.notify();
    }

    /// The panel sliding in from the right or out to it, with its strength fading along.
    /// `width`: how far it travels, the width of the window.
    pub(super) fn overlay_slide(&self, panel: Div, opacity: f32, width: f32) -> AnyElement {
        let Some((seq, entering)) = self.overlay.as_ref().map(|o| o.slide) else { return panel.into_any_element() };
        let (time, id) = if entering { (SLIDE_IN, "ov-slide-in") } else { (SLIDE_OUT, "ov-slide-out") };
        panel
            .with_animation((id, seq), Animation::new(time).with_easing(ease_out_quint()), move |el, t| {
                let shown = if entering { t } else { 1. - t };
                el.opacity(opacity * shown).left(px(width * (1. - shown)))
            })
            .into_any_element()
    }

    /// The chat as a card of its own, next to the main card.
    pub(super) fn render_overlay_chat(&mut self, st: &State, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        div()
            .occlude()
            .relative()
            .h_full()
            .w(px(CHAT_W))
            .flex_shrink_0()
            .rounded(px(16.))
            .border_1()
            .border_color(p.border)
            .overflow_hidden()
            .bg(p.content.opacity(0.94))
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(52.))
                    .flex_shrink_0()
                    .px(px(PAGE))
                    .flex()
                    .items_center()
                    .gap_2()
                    .border_b_1()
                    .border_color(p.border)
                    .child(icon(IconName::MessageSquare).size_4().text_color(p.accent))
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(tr("Chat"))),
            )
            .child(div().flex_1().min_h_0().flex().flex_col().child(self.render_log(st, cx)))
    }

    /// The side layout: the window covers the game's window. A black fade rolls out from the
    /// right, then the main card and the chat card fly in; when it goes, the other way round.
    /// A click on the see-through part goes back to the game.
    pub(super) fn render_overlay_side(&self, root: Stateful<Div>, content: Div, chat: Option<Div>, unread: usize, opacity: f32, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal;
        let Some(o) = self.overlay.as_ref() else { return root.into_any_element() };
        let (seq, entering) = o.slide;
        let active = o.mode == Mode::Active;
        let shown = move |t: f32| if entering { t } else { 1. - t };
        // (delay, duration) in ms of each part, coming in and going
        let (roll, main_t, chat_t) = if entering { ((0, 260), (110, 320), (200, 320)) } else { ((120, 200), (60, 180), (0, 180)) };
        // see-through at the left, a long fade that only turns fully black at the right edge,
        // behind the cards
        // a click on it goes back to the game (the X and the key do the same for the keyboard)
        let backdrop = pressable("ov-backdrop")
            .accessibility_label(tr("Hide"))
            .tab_stop(false)
            .disabled(!active)
            .absolute()
            .top_0()
            .bottom_0()
            .right_0()
            .w(px(width))
            .overflow_hidden()
            .child(div().absolute().top_0().bottom_0().right_0().w(px(width)).bg(linear_gradient(90., linear_color_stop(hsla(0., 0., 0., 0.), 0.), linear_color_stop(hsla(0., 0., 0., 0.92), 1.))))
            .on_click(cx.listener(|this, _, _, cx| this.overlay_leave(true, cx)))
            .with_animation((if entering { "ov-roll-in" } else { "ov-roll-out" }, seq), staged(roll), move |el, t| el.w(px(width * shown(t))).opacity(opacity));
        let fly = move |card: Div, id: &'static str, timing: (u64, u64)| {
            card.relative().h_full().with_animation((id, seq), staged(timing), move |el, t| {
                let s = shown(t);
                el.opacity(opacity * s).left(px(220. * (1. - s)))
            })
        };
        let has_chat = chat.is_some();
        let main = div()
            // clicks on a card are for the card, not for the fade behind it, which hides the overlay
            .occlude()
            .relative()
            .h_full()
            .w(px(MAIN_W))
            .flex_shrink_0()
            .rounded(px(16.))
            .border_1()
            .border_color(p.border)
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(content)
            .children(self.render_overlay_bar(cx));
        let columns = div()
            .absolute()
            .top_0()
            .bottom_0()
            .right_0()
            .p(px(SIDE_GAP))
            .flex()
            .gap(px(SIDE_GAP))
            .children(chat.map(|c| fly(div().child(self.overlay_chat_fold(c)), if entering { "ov-chat-in" } else { "ov-chat-out" }, chat_t)))
            .child(fly(main, if entering { "ov-main-in" } else { "ov-main-out" }, main_t))
            .when(has_chat, |d| d.child(self.overlay_chat_arrow(unread, cx).with_animation((if entering { "ov-arrow-in" } else { "ov-arrow-out" }, seq), staged(main_t), move |el, t| el.opacity(opacity * shown(t)))));
        root.child(backdrop).child(columns).into_any_element()

    }

    /// The chat card, folded in or out; it slides away towards the main card.
    fn overlay_chat_fold(&self, card: Div) -> AnyElement {
        let Some(o) = self.overlay.as_ref() else { return card.into_any_element() };
        let open = o.prefs.chat_open;
        let frame = div()
            .relative()
            .h_full()
            .overflow_hidden()
            .w(px(if open { CHAT_W } else { 0. }))
            .child(card.absolute().top_0().bottom_0().right_0());
        if o.fold == 0 {
            return frame.into_any_element();
        }
        frame
            .with_animation(("ov-fold", o.fold), Animation::new(Duration::from_millis(300)).with_easing(ease_out_quint()), move |el, t| {
                let s = if open { t } else { 1. - t };
                el.w(px(CHAT_W * s)).opacity(s)
            })
            .into_any_element()
    }

    /// The arrow between the chat and the main card that folds the chat in and out; with a
    /// dot while the chat is folded in and new messages came.
    fn overlay_chat_arrow(&self, unread: usize, cx: &mut Context<Self>) -> gpui_kit::base::Button {
        let p = self.pal;
        let open = self.overlay.as_ref().is_some_and(|o| o.prefs.chat_open);
        pressable("ov-chat-arrow")
            .accessibility_label(if open { tr("Fold the chat in") } else { tr("Show the chat") })
            .selected(open)
            .occlude()
            .absolute()
            .top_1_2()
            .mt(px(-28.))
            // in the middle of the gap between the two cards
            .right(px(SIDE_GAP + MAIN_W + SIDE_GAP / 2. - 12.))
            .w(px(24.))
            .h(px(56.))
            .rounded_full()
            .bg(p.popover)
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(p.surface_hover))
            .child(icon(if open { IconName::ChevronRight } else { IconName::ChevronLeft }).size_4().text_color(p.muted))
            .when(!open && unread > 0, |d| d.child(div().absolute().top(px(-3.)).right(px(-3.)).size(px(10.)).rounded_full().bg(p.danger).border_2().border_color(p.popover)))
            .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(if open { tr("Fold the chat in") } else { tr("Show the chat") }).build(window, cx))
            .on_click(cx.listener(|this, _, _, cx| {
                let Some(o) = this.overlay.as_mut() else { return };
                o.prefs.chat_open = !o.prefs.chat_open;
                o.fold += 1;
                *o.shared.lock().unwrap_or_else(|e| e.into_inner()) = o.prefs.clone();
                let prefs = o.prefs.clone();
                cx.emit(OverlayChanged(prefs));
                cx.notify();
            }))
    }

    /// The overlay's own bar: the key, over the whole game or not, pin and hide.
    pub(super) fn render_overlay_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let o = self.overlay.as_ref()?;
        let p = self.pal;
        let white = |a: f32| hsla(0., 0., 1., a);
        let tool = |id: &'static str, ic: IconName, on: bool, tip: &'static str| {
            pressable(id)
                .accessibility_label(tip)
                .selected(on)
                .size(px(28.))
                .flex_shrink_0()
                .rounded(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .when(on, |d| d.bg(p.accent.opacity(0.35)))
                .hover(|s| s.bg(hsla(0., 0., 1., 0.14)))
                .child(icon(ic).size_4().text_color(white(if on { 1. } else { 0.86 })))
                .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip).build(window, cx))
        };
        let pinned_now = o.mode == Mode::Pinned;
        let full = o.prefs.layout == "full";
        let layout = o.prefs.layout.clone();
        let bar = div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(40.))
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .child(
                // the free part of the bar moves the window
                div()
                    .id("overlay-drag")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .when(layout == "compact", |d| d.window_control_area(WindowControlArea::Drag))
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl_1()
                    .when(layout == "compact", |d| d.child(icon(IconName::Move).size_3p5().text_color(white(0.7))))
                    .child(
                        div()
                            .h(px(22.))
                            .px_2()
                            .rounded(px(6.))
                            .bg(hsla(0., 0., 0., 0.45))
                            .border_1()
                            .border_color(white(0.16))
                            .flex()
                            .items_center()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(white(0.9))
                            .child(o.hotkey.clone()),
                    )
                    .when(pinned_now, |d| d.child(div().truncate().text_xs().text_color(white(0.82)).child(tr("Pinned: the game has mouse and keyboard")))),
            )
            .when(!pinned_now, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_0p5()
                        .px_1()
                        .h(px(34.))
                        .rounded(px(10.))
                        .bg(hsla(0., 0., 0., 0.45))
                        .child(tool("ov-full", IconName::Fullscreen, full, tr("Over the whole game")).on_click(cx.listener(move |this, _, window, cx| this.overlay_set(window, cx, |s| s.layout = if full { "side".into() } else { "full".into() }))))
                        .child(div().w(px(1.)).h(px(16.)).mx_1().bg(white(0.2)))
                        .child(tool("ov-pin", if o.prefs.pinned { IconName::Pin } else { IconName::PinOff }, o.prefs.pinned, tr("Pin: stays in view while you play, the key brings back the mouse")).on_click(cx.listener(|this, _, window, cx| this.overlay_set(window, cx, |s| s.pinned = !s.pinned))))
                        .child(tool("ov-hide", IconName::X, false, tr("Hide")).on_click(cx.listener(|this, _, _, cx| this.overlay_dismiss(cx)))),
                )
            });
        Some(bar)
    }

    /// The key combination changed in the settings.
    pub fn set_overlay_hotkey(&mut self, key: String, cx: &mut Context<Self>) {
        if let Some(o) = self.overlay.as_mut() {
            o.hotkey = key.clone();
            o.prefs.hotkey = key;
            cx.notify();
        }
    }

}

/// What the overlay goes over: the inside of the game's window, or the whole screen when
/// there is no usable game window (none, or a very small one).
fn area_of(o: &Overlay, h: win::HWND) -> Option<win::Rect> {
    area_in(o.give_back, h)
}

/// What a window of Kastrel's own over `game` goes over (the overlay, the DeathLink note):
/// the inside of the game's window, or the whole screen when there is no usable one.
pub(crate) fn area_in(game: Option<win::HWND>, own: win::HWND) -> Option<win::Rect> {
    let d = desk();
    game.and_then(d.client_rect).filter(|r| r.width() >= 320 && r.height() >= 240).or_else(|| (d.monitor_of)(game.unwrap_or(own)))
}

/// An animation that waits `delay` ms and then runs for `duration` ms, easing out: parts
/// that start together this way come in one after another.
fn staged((delay, duration): (u64, u64)) -> Animation {
    let total = (delay + duration).max(1);
    Animation::new(Duration::from_millis(total)).with_easing(move |x: f32| {
        let local = ((x * total as f32 - delay as f32) / duration.max(1) as f32).clamp(0., 1.);
        1. - (1. - local).powi(5)
    })
}

/// Where the start note goes: a strip in the top right corner of the game's window.
fn hint_bounds(area: win::Rect, scale: f32) -> win::Rect {
    let s = |v: f32| (v * scale).round() as i32;
    let w = s(400.).min(area.width() - 2 * s(8.));
    let left = area.right - s(24.).min((area.width() - w) / 2) - w;
    let top = area.top + s(24.);
    win::Rect { left, top, right: left + w, bottom: top + s(60.) }
}

/// Where the overlay goes in its area (the game's window or the screen), in physical pixels.
fn bounds(prefs: &OverlaySettings, screen: win::Rect, scale: f32) -> win::Rect {
    let s = |v: f32| (v * scale).round() as i32;
    match prefs.layout.as_str() {
        "full" => screen,
        "compact" => {
            let edge = s(24.);
            let w = s(460.).min(screen.width() - 2 * s(8.));
            let h = s(760.).min(screen.height() - 2 * edge);
            let right = s(prefs.right.max(0) as f32).min(screen.width() - w).max(0);
            let left = screen.right - right - w;
            let top = (screen.top + s(prefs.top.max(0) as f32)).min(screen.bottom - h).max(screen.top);
            win::Rect { left, top, right: left + w, bottom: top + h }
        }
        // the cards stand at the right edge over the full height, with a fade over the rest:
        // the window covers the whole game's window
        _ => screen,
    }
}

/// Keep where the user dragged it, as distance from the right and top edge of its area.
fn remember_place(o: &mut Overlay, h: win::HWND) {
    // only the small panel goes where it is dragged; the bar stays docked, the full one fills
    if o.prefs.layout != "compact" {
        return;
    }
    let d = desk();
    let (Some(r), Some(screen)) = ((d.window_rect)(h), area_of(o, h)) else { return };
    let scale = (d.scale_of)(h);
    o.prefs.right = ((screen.right - r.right) as f32 / scale).round().max(0.) as i32;
    o.prefs.top = ((r.top - screen.top) as f32 / scale).round().max(0.) as i32;
    *o.shared.lock().unwrap_or_else(|e| e.into_inner()) = o.prefs.clone();
}

#[cfg(test)]
#[path = "../tests/overlay.rs"]
mod tests;

/// Debug builds on Windows: the window the overlay demo lies over, named by its title in
/// `KASTREL_OVERLAY_ON` (a stand-in for the game in screenshots). Otherwise: none.
#[cfg(all(debug_assertions, windows))]
fn demo_game() -> Option<win::HWND> {
    let title = std::env::var("KASTREL_OVERLAY_ON").ok().filter(|t| !t.is_empty())?;
    let wide: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let h = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW(std::ptr::null(), wide.as_ptr()) };
    (!h.is_null()).then_some(h)
}

#[cfg(not(all(debug_assertions, windows)))]
fn demo_game() -> Option<win::HWND> {
    None
}
