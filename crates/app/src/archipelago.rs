//! Archipelago: the profile's connection dialog and the companion window.
use crate::i18n::tr;
use crate::state::Msg;
use crate::theme::Palette;
use crate::widgets::*;
use crate::workspace::Workspace;
use gpui_kit::assets::IconName;
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::{Sizable, TitleBar, WindowExt};
use gpui_kit::*;
use crate::companion::Companion;
use kastrel_core::archipelago::client::{self, Target};
use kastrel_core::archipelago::proxy::{self, Proxy};
use kastrel_core::archipelago::{self as ap, connect, ApProfile, CompanionForm, Delivery, Recipes, Role};
use kastrel_core::Error;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

// ====================================================================== checking a room

/// Result of "Check connection" in the dialog.
#[derive(Clone, Debug)]
pub struct CheckOutcome {
    pub host: String,
    pub port: u16,
    /// (slot name, game). Empty if the server did not reveal the players.
    pub players: Vec<(String, String)>,
    pub password_required: bool,
    pub logged_in: bool,
    pub from_link: bool,
}

/// Choices in the share dialog for an Archipelago profile.
#[derive(Clone, Copy)]
pub struct ShareOptions {
    /// Send the connection along at all.
    pub include: bool,
    pub password: bool,
    /// What the receiver will be.
    pub role: Role,
}

impl Default for ShareOptions {
    fn default() -> Self {
        Self { include: true, password: true, role: Role::Join }
    }
}

#[derive(Default)]
pub struct ApCheck {
    pub running: bool,
    pub outcome: Option<Result<CheckOutcome, Error>>,
}

fn run_check(address: &str, slot: &str, password: &str) -> Result<CheckOutcome, Error> {
    run_check_with(address, slot, password, client::fetch_room)
}

/// [`run_check`] with the room page read by `fetch_room`.
fn run_check_with(address: &str, slot: &str, password: &str, fetch_room: fn(&str) -> Result<client::RoomLink, Error>) -> Result<CheckOutcome, Error> {
    if client::parse_room_link(address).is_some() {
        let room = fetch_room(address)?;
        if room.port == 0 {
            return Err(Error::new("The room is not running", "The room page reports no port. Open the room page once to start the room."));
        }
        let password_required = client::probe(&Target { host: room.host.clone(), port: room.port, slot: String::new(), password: String::new() }).map(|p| p.password_required).unwrap_or(false);
        return Ok(CheckOutcome { host: room.host, port: room.port, players: room.players, password_required, logged_in: false, from_link: true });
    }
    let (host, port) = ap::parse_address(address).filter(|(_, p)| *p != 0).ok_or_else(|| Error::new("Invalid address", "Enter the server as host:port or paste the room link."))?;
    let p = client::probe(&Target { host: host.clone(), port, slot: slot.trim().to_string(), password: password.to_string() })?;
    Ok(CheckOutcome { host, port, players: p.players.into_iter().map(|x| (x.name, x.game)).collect(), password_required: p.password_required, logged_in: p.logged_in, from_link: false })
}

/// Core errors are English; the ones a player runs into here get a translated summary.
pub(crate) fn error_text(e: &Error) -> String {
    match e.title.as_str() {
        "Unknown slot name" => tr("No player with this name exists in this multiworld. The name must match the player yaml exactly.").into(),
        "Wrong password" => tr("The server did not accept the password.").into(),
        "Invalid address" => tr("Enter the server as host:port, for example archipelago.gg:38281, or paste the room link.").into(),
        "The room is not running" => tr("The room is not running. Open the room page in the browser once to start it.").into(),
        "Could not reach the Archipelago server" => format!("{} ({})", tr("The server is not reachable. Check the address and port, and that the room is still running."), e.message),
        _ => format!("{}: {}", e.title, e.message),
    }
}

impl Workspace {
    pub fn load_ap(&mut self) {
        self.ap = if self.game.is_some() { ap::load(&self.profile_dir()) } else { ApProfile::default() };
        self.ensure_proxy();
        self.register_overlay_key();
    }

    /// Have the local proxy running for the current Archipelago profile: Kastrel's connection to
    /// the room, for the companion, the overlay and the DeathLink notes. Where the game connects
    /// on this computer it is pointed at the proxy, which logs in at the real server with the
    /// profile's slot and password, so the slot has one connection. While no game is connected
    /// through it (not started yet, or this player only joins the host's lobby), the proxy logs
    /// in as a viewer for as long as someone watches.
    pub fn ensure_proxy(&mut self) {
        let Some(game) = self.game.clone() else { return };
        let recipes = Recipes::current();
        let wanted = self.ap.enabled && self.ap.is_complete();
        if let Some(p) = &self.proxy {
            let same = wanted && p.target == Target::of(&self.ap) && p.port == self.ap.proxy_port;
            // a game that is running keeps its connection, whatever is selected in Kastrel now
            if same || p.game_connected() || self.running.is_some() {
                return;
            }
            self.proxy = None;
        }
        if !wanted {
            return;
        }
        let cache = self.paths.archipelago_packages();
        let target = Target::of(&self.ap);
        // the profile's own port; a new one the first time or if something else took it
        let fixed = self.ap.proxy_port;
        let started = match (fixed != 0).then(|| Proxy::start(target.clone(), fixed, cache.clone())) {
            Some(Ok(p)) => Ok(p),
            _ => Proxy::start(target, 0, cache),
        };
        match started {
            Ok(p) => {
                if p.port != self.ap.proxy_port {
                    self.ap.proxy_port = p.port;
                    let dir = self.profile_dir();
                    let _ = ap::save(&dir, &self.ap);
                    let _ = ap::prepare_launch(&dir, &game, &self.ap, &recipes);
                }
                self.proxy = Some(p);
            }
            Err(e) => self.error(e),
        }
    }

    pub fn ap_recipe(&self) -> Option<ap::Recipe> {
        let g = self.game.as_ref()?;
        Recipes::current().for_game(g).cloned()
    }

    /// The game's entry in the Archipelago Connect index.
    pub fn ap_entry(&self) -> Option<connect::Entry> {
        let g = self.game.as_ref()?;
        connect::Index::current().entry_for(g).cloned()
    }

    /// The note for a game whose automatic connecting nobody has played yet.
    pub fn ap_untested_note(&self) -> Option<&'static str> {
        untested_note(self.ap_entry().as_ref())
    }

    /// What the settings row "Archipelago room" says about the profile's room.
    pub fn ap_room_desc(&self) -> String {
        let ap = &self.ap;
        let supported = self.ap_recipe().is_some() || self.ap_entry().is_some();
        let desc = if ap.enabled && !ap.host.is_empty() {
            format!("{} {}:{} · {} \"{}\"", tr("Plays in the room at"), ap.host, ap.port, tr("slot"), ap.slot)
        } else if supported {
            tr("This profile does not play in an Archipelago room. Set it up to connect the game and use the companion.").to_string()
        } else {
            tr("Kastrel does not know how to connect this game to Archipelago yet. You can still enter a room to follow it in the companion.").to_string()
        };
        match self.ap_untested_note() {
            Some(note) if desc.ends_with('.') => format!("{desc} {note}"),
            Some(note) => format!("{desc}. {note}"),
            None => desc,
        }
    }

    /// Thunderstore name of the game's Archipelago mod: from the Connect index, else the recipe.
    pub fn ap_mod_name(&self) -> Option<String> {
        self.ap_entry().map(|e| e.mod_name).or_else(|| self.ap_recipe().map(|r| r.package)).filter(|n| !n.is_empty())
    }

    /// The game's Archipelago mod, if Thunderstore has it and the profile lacks it.
    pub fn ap_mod_missing(&self) -> Option<String> {
        let name = self.ap_mod_name()?;
        let listed = self.packages().is_some_and(|l| l.get(&name).is_some());
        (listed && !self.mods.iter().any(|m| m.name == name)).then_some(name)
    }

    /// Install what the game's Connect entry pairs with its Archipelago mod and the profile lacks
    /// or has in another version: Thunderstore packages the usual way, ours from the Connect release.
    pub fn ensure_ap_companions(&mut self, cx: &mut Context<Self>) {
        if !self.ap.enabled {
            return;
        }
        let Some(entry) = self.ap_entry() else { return };
        for c in entry.companions {
            match c {
                connect::Companion::Thunderstore { package } => {
                    let busy = self.jobs.iter().any(|j| j.active() && j.profile == self.profile && j.combos.iter().any(|c| c.package.full_name == package));
                    let listed = self.packages().is_some_and(|l| l.get(&package).is_some());
                    if listed && !busy && !self.mods.iter().any(|m| m.name == package) {
                        self.install_package(&package, None, cx);
                    }
                }
                connect::Companion::Kastrel(pkg) => {
                    let current = self.mods.iter().any(|m| m.name == pkg.name && m.version.to_string() == pkg.version);
                    if current || self.ap_installing.contains(&pkg.name) {
                        continue;
                    }
                    self.ap_installing.insert(pkg.name.clone());
                    let dir = self.paths.archipelago_connect();
                    self.op(None, move |ctx| {
                        let zip = connect::fetch(&pkg, &dir)?;
                        let info = kastrel_core::local_import::inspect(&zip);
                        kastrel_core::local_import::import(ctx, &zip, &info)
                    });
                }
            }
        }
    }

    /// Mods that belong to the Archipelago setup of the current profile: the game's Archipelago
    /// mod and everything it depends on. They are shown as their own group and cannot be
    /// disabled or uninstalled while the profile is an Archipelago profile.
    pub fn ap_locked_mods(&self) -> std::collections::HashSet<String> {
        let mut out = std::collections::HashSet::new();
        if !self.ap.enabled {
            return out;
        }
        let (Some(name), Some(game)) = (self.ap_mod_name(), self.game.as_ref()) else { return out };
        let mut roots = vec![name];
        roots.extend(self.ap_entry().map(|e| e.companion_names()).unwrap_or_default());
        for root in roots {
            if let Some(m) = self.mods.iter().find(|m| m.name == root) {
                out.insert(m.name.clone());
                out.extend(kastrel_core::deps::dependencies(m, &self.mods).into_iter().filter(|d| !self.eco.is_modloader(game, &d.name)).map(|d| d.name.clone()));
            }
        }
        out
    }

    /// The bridge plugin is in use for the current profile (Kastrel puts it there itself). Games
    /// in the Connect index have real companion mods instead, shown like any other mod.
    pub fn ap_bridge_active(&self) -> bool {
        let Some(game) = self.game.as_ref() else { return false };
        self.ap_entry().is_none() && self.ap.enabled && self.ap.is_complete() && ap::delivery(game, &self.ap, &Recipes::current()) == Delivery::Automatic
    }

    /// What the share dialog's choices mean for the export of the current profile.
    pub fn ap_share_for_export(&self) -> Option<ap::Share> {
        (self.ap.enabled && self.ap.is_complete() && self.ap_share.include).then(|| ap::Share { password: self.ap_share.password, role: self.ap_share.role })
    }

    /// Store the profile's Archipelago settings and bring the profile's files in line with them.
    /// An Archipelago profile without the game's Archipelago mod makes no sense, so that is
    /// installed along with it.
    pub fn save_ap(&mut self, new: ApProfile, cx: &mut Context<Self>) {
        if new.enabled {
            if let Some(pkg) = self.ap_mod_missing() {
                // not while an earlier save is still installing it
                let busy = self.jobs.iter().any(|j| j.active() && j.profile == self.profile && j.combos.iter().any(|c| c.package.full_name == pkg));
                if !busy {
                    self.install_package(&pkg, None, cx);
                }
            }
        }
        // our companions only make sense in an Archipelago profile; they go with it
        if !new.enabled && self.ap.enabled {
            let ours: Vec<String> = self
                .ap_entry()
                .map(|e| e.companions.into_iter().filter_map(|c| if let connect::Companion::Kastrel(p) = c { Some(p.name) } else { None }).collect())
                .unwrap_or_default();
            let installed: Vec<String> = ours.into_iter().filter(|n| self.mods.iter().any(|m| &m.name == n)).collect();
            if !installed.is_empty() {
                let names = installed.clone();
                self.mods.retain(|m| !installed.contains(&m.name));
                self.op(None, move |ctx| kastrel_core::install::uninstall_names(ctx, &names));
            }
        }
        let dir = self.profile_dir();
        if let Err(e) = ap::save(&dir, &new) {
            self.error(e);
        }
        self.ap = new;
        self.ensure_ap_companions(cx);
        self.ensure_proxy();
        self.register_overlay_key();
        if let Some(g) = self.game.clone() {
            if let Err(e) = ap::prepare_launch(&dir, &g, &self.ap, &Recipes::current()) {
                self.error(e);
            }
        }
        cx.notify();
    }

    /// Called from the UI tick: run the automatic look at an address once typing has paused.
    pub fn poll_ap_autocheck(&mut self) {
        if self.ap_autocheck.as_ref().is_some_and(|(t, ..)| t.elapsed() > Duration::from_millis(900)) && !self.ap_check.running {
            if let Some((_, address, slot, password)) = self.ap_autocheck.take() {
                self.check_archipelago(address, slot, password);
                self.needs_refresh = true;
            }
        }
    }

    pub fn check_archipelago(&mut self, address: String, slot: String, password: String) {
        self.ap_autocheck = None;
        self.ap_check = ApCheck { running: true, outcome: self.ap_check.outcome.take() };
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::ApChecked(run_check(&address, &slot, &password)));
        });
    }

    pub fn on_ap_checked(&mut self, mut result: Result<CheckOutcome, Error>) {
        if let (Ok(new), Some(Ok(old))) = (&mut result, &self.ap_check.outcome) {
            if new.players.is_empty() && old.host == new.host && old.port == new.port {
                new.players = old.players.clone();
            }
        }
        self.ap_check = ApCheck { running: false, outcome: Some(result) };
        self.needs_refresh = true;
    }

    /// Where the game connects through `proxy`: its port, if the game connects on this computer
    /// at all (not when the player only joins the host's lobby).
    fn game_port(&self, proxy: &Proxy) -> Option<u16> {
        self.game.as_ref().filter(|g| ap::connects_here(g, &self.ap, &Recipes::current())).map(|_| proxy.port)
    }

    /// Open the companion window for the current profile (replacing an open one).
    pub fn open_companion(&mut self, cx: &mut Context<Self>) {
        let Some(game) = self.game.clone() else { return };
        if !self.ap.is_complete() {
            self.toast(tr("Enter the Archipelago connection first."));
            return;
        }
        if let Some(old) = self.companion.take() {
            let _ = old.update(cx, |_, window, _| window.remove_window());
        }
        let target = Target::of(&self.ap);
        let cache = self.paths.archipelago_packages();
        self.ensure_proxy();
        // the game's own connection where there is one, otherwise a viewer login
        let through_proxy = self.proxy.as_ref().filter(|p| p.target == target).map(|p| (p.feed(), self.game_port(p), p.watch()));
        let pal = self.pal;
        // pictures for the games of the multiworld
        let game_art = crate::companion::GameArt::from(&self.eco, &self.paths);
        let look = self.eff();
        let (transparent, dark) = (look.transparency, look.dark_theme);
        let title = format!("{} · {}", game.display_name, self.profile);
        let mut opts = TitleBar::window_options();
        opts.window_background = WindowBackgroundAppearance::MicaBackdrop;
        if let Some(t) = opts.titlebar.as_mut() {
            t.title = Some(format!("Archipelago · {title}").into());
        }
        opts.window_min_size = Some(size(px(560.), px(640.)));
        opts.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(None, size(px(700.), px(940.)), cx)));
        let opened = gpui_kit::open_window(opts, cx, move |window, cx| {
            window.on_next_frame(move |w, _| {
                crate::platform_win::apply_backdrop(w, if transparent { crate::platform_win::Backdrop::Acrylic } else { crate::platform_win::Backdrop::Mica }, dark)
            });
            cx.new(|cx| Companion::new(target, cache, through_proxy, pal, title, game_art, window, cx))
        });
        match opened {
            Ok((handle, _)) => self.companion = Some(handle),
            Err(e) => self.error(Error::new("Could not open the companion window", e.to_string())),
        }
    }
}

// ====================================================================== dialog

fn field_label(p: &Palette, text: &'static str) -> Div {
    div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.muted).child(text)
}

/// One of two choices as a card: a radio button with a title and a line about it.
fn choice(id: &'static str, p: &Palette, selected: bool, ic: IconName, title: &'static str, body: &'static str) -> gpui_kit::base::Button {
    pressable(id)
        .role(gpui_kit::Role::RadioButton)
        .selected(selected)
        .items_stretch()
        .flex_1()
        .min_w_0()
        .p_3()
        .rounded(px(10.))
        .border_1()
        .border_color(if selected { p.accent } else { p.border })
        .bg(if selected { p.accent_soft } else { p.surface })
        .hover(|s| s.bg(p.surface_hover))
        .cursor_pointer()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().flex().items_center().gap_2().child(icon(ic).size_4().text_color(if selected { p.accent } else { p.muted })).child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(title)))
        .child(div().text_xs().text_color(p.muted).child(body))
}

/// The note under automatic connecting when the game's Connect entry is untested, else none.
pub(crate) fn untested_note(entry: Option<&connect::Entry>) -> Option<&'static str> {
    entry.filter(|e| e.untested).map(|_| tr("Automatic connecting for this game has not been tried in the game yet. If it does not connect, connect in the game as usual."))
}

/// Archipelago settings of the current profile.
pub fn dialog(ws: Entity<Workspace>, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |window, cx| dialog_now(ws, window, cx));
}

fn dialog_now(ws: Entity<Workspace>, window: &mut Window, cx: &mut App) {
    let saved = ws.read(cx).ap.clone();
    let saved_server = (saved.host.clone(), saved.port);
    // nothing entered yet: start from what the game's Archipelago mod already has in its config
    let mut cur = saved.clone();
    if !cur.has_server() && cur.slot.is_empty() {
        let w = ws.read(cx);
        if let Some(found) = w.ap_recipe().and_then(|r| ap::read_mod_config(&w.profile_dir(), &r)) {
            cur = ApProfile { host: found.host, port: found.port, slot: found.slot, password: found.password, ..cur };
        }
    }
    if cur.proxy_port == 0 {
        cur.proxy_port = proxy::free_port().unwrap_or(0);
    }

    let address = cx.new(|cx| InputState::new(window, cx).placeholder(tr("archipelago.gg:38281 or room link")).default_value(cur.address()));
    let slot = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Slot name")).default_value(cur.slot.clone()));
    let password = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Password (if the room has one)")).masked(true).default_value(cur.password.clone()));
    let form = Rc::new(RefCell::new(cur));
    // the player chose to type the slot name although a list is known
    let manual = Rc::new(std::cell::Cell::new(false));
    ws.update(cx, |this, _| {
        this.ap_check = ApCheck::default();
        this.ap_autocheck = None;
    });
    // Look at the room without a button press once typing pauses: a room link or an address
    // shows whether it is reachable, address plus slot name fetches the players.
    let schedule: Rc<dyn Fn(&mut App)> = {
        let (ws, form, address, slot, password) = (ws.clone(), form.clone(), address.clone(), slot.clone(), password.clone());
        Rc::new(move |cx: &mut App| {
            let text = address.read(cx).value().to_string();
            let usable = form.borrow().enabled && (client::parse_room_link(&text).is_some() || ap::parse_address(&text).is_some_and(|(_, port)| port != 0));
            let (s, pw) = (slot.read(cx).value().to_string(), password.read(cx).value().to_string());
            // Every login shows up in the multiworld chat as someone joining and leaving, so
            // there is none while the room's players are known and the slot is one of them.
            let known = {
                let w = ws.read(cx);
                let f = form.borrow();
                let here = ap::parse_address(&text);
                let from_check = matches!(&w.ap_check.outcome, Some(Ok(o)) if here == Some((o.host.clone(), o.port)) && o.players.iter().any(|(n, _)| *n == s.trim()));
                let remembered = here == Some((f.host.clone(), f.port)) && f.known_slots.iter().any(|(n, _)| *n == s.trim());
                from_check || remembered
            };
            ws.update(cx, |this, _| this.ap_autocheck = (usable && !known).then(|| (std::time::Instant::now(), text, s, pw)));
        })
    };
    for i in [&address, &slot, &password] {
        let schedule = schedule.clone();
        window
            .subscribe(i, cx, move |_, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::Change) {
                    schedule(cx);
                }
                window.refresh()
            })
            .detach();
    }
    if form.borrow().known_slots.is_empty() {
        schedule(cx);
    }
    // the settings as currently entered, or None while the address is unusable
    let collect: Rc<dyn Fn(&App) -> Option<ApProfile>> = {
        let (form, address, slot, password) = (form.clone(), address.clone(), slot.clone(), password.clone());
        let ws = ws.clone();
        Rc::new(move |cx: &App| {
            let mut out = form.borrow().clone();
            let addr = address.read(cx).value().to_string();
            if addr.trim().is_empty() {
                out.host.clear();
                out.port = 0;
            } else {
                let (h, p) = ap::parse_address(&addr).filter(|_| client::parse_room_link(&addr).is_none())?;
                out.host = h;
                out.port = p;
            }
            out.slot = slot.read(cx).value().trim().to_string();
            out.password = password.read(cx).value().to_string();
            // the room's players: from the last check, else what was remembered for this server
            match &ws.read(cx).ap_check.outcome {
                Some(Ok(o)) if !o.players.is_empty() && o.host == out.host && o.port == out.port => out.known_slots = o.players.clone(),
                _ if (out.host.clone(), out.port) != saved_server => out.known_slots.clear(),
                _ => {}
            }
            Some(out)
        })
    };
    window.open_dialog(cx, move |d, window, cx| {
        let w = ws.read(cx);
        let p = w.pal;
        let f = form.borrow().clone();
        let recipe = w.ap_recipe();
        let entry = w.ap_entry();
        let untested = untested_note(entry.as_ref());
        let game = w.game.clone();
        let running = w.ap_check.running;
        let outcome = w.ap_check.outcome.clone();
        let mod_missing = w.ap_mod_missing().is_some();
        let entered = collect(cx);
        let max_h = (f32::from(window.viewport_size().height) - 240.).max(240.);
        let address_empty = address.read(cx).value().trim().is_empty();

        // a checked room link turns into its address
        if let Some(Ok(o)) = &outcome {
            if o.from_link && client::parse_room_link(&address.read(cx).value()).is_some() {
                let text = format!("{}:{}", o.host, o.port);
                address.update(cx, |s, cx| s.set_value(text, window, cx));
            }
        }

        let mut body = div().flex().flex_col().gap_3().text_sm();
        body = body.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(tr("Archipelago profile")))
                        .child(div().text_xs().text_color(p.muted).child(tr("This profile plays in an Archipelago multiworld. When you share the profile, you decide whether the connection goes along."))),
                )
                .child(div().flex_shrink_0().child(Switch::new("ap-on").checked(f.enabled).on_click({
                    let (form, schedule) = (form.clone(), schedule.clone());
                    move |c: &bool, window, cx| {
                        form.borrow_mut().enabled = *c;
                        schedule(cx);
                        window.refresh()
                    }
                }))),
        );

        if f.enabled {
            if mod_missing {
                body = body.child(banner(&p, p.info, IconName::Info).child(div().flex_1().min_w_0().child(tr("The Archipelago mod for this game is installed when you save."))));
            }
            // The slot is a dropdown as soon as the room's players are known (from a room link,
            // a successful check, or remembered from last time); until then it has to be typed.
            let ap_game = recipe.as_ref().map(|r| r.ap_game.clone()).unwrap_or_default();
            let mut players: Vec<(String, String)> = match (&entered, &outcome) {
                (Some(e), _) if !e.known_slots.is_empty() => e.known_slots.clone(),
                (_, Some(Ok(o))) => o.players.clone(),
                _ => vec![],
            };
            players.sort_by_key(|(_, g)| *g != ap_game);
            let current = slot.read(cx).value().to_string();
            let slot_field: AnyElement = if players.is_empty() || manual.get() {
                Input::new(&slot).into_any_element()
            } else {
                let (slot2, manual2) = (slot.clone(), manual.clone());
                let dim = p.dim;
                let chosen = current.clone();
                Button::new("ap-slot")
                    .w_full()
                    .dropdown_caret(true)
                    .label(if current.is_empty() { tr("Pick your slot").to_string() } else { current.clone() })
                    .dropdown_menu(move |menu, _, _| {
                        let mut menu = menu.min_w(px(260.)).max_h(px(420.)).scrollable(true);
                        for (name, g) in &players {
                            let (slot3, name2) = (slot2.clone(), name.clone());
                            let (label, game_label) = (name.clone(), g.clone());
                            menu = menu.item(
                                PopupMenuItem::element(move |_, _| div().flex().items_center().gap_2().child(div().child(label.clone())).child(div().text_xs().text_color(dim).child(game_label.clone())))
                                    .checked(*name == chosen)
                                    .on_click(move |_, window, cx| slot3.update(cx, |s, cx| s.set_value(name2.clone(), window, cx))),
                            );
                        }
                        let manual3 = manual2.clone();
                        menu.separator().item(PopupMenuItem::new(tr("Type another name…")).icon(IconName::Pencil).on_click(move |_, window, _| {
                            manual3.set(true);
                            window.refresh()
                        }))
                    })
                    .into_any_element()
            };
            body = body
                .child(field_label(&p, tr("Server")))
                .child(Input::new(&address))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(div().flex_1().min_w_0().flex().flex_col().gap_1().child(field_label(&p, tr("Slot name"))).child(slot_field))
                        .child(div().flex_1().min_w_0().flex().flex_col().gap_1().child(field_label(&p, tr("Password"))).child(Input::new(&password))),
                );

            // check + result
            let (ws2, a2, s2, p2) = (ws.clone(), address.clone(), slot.clone(), password.clone());
            let status: AnyElement = if running {
                div().text_xs().text_color(p.muted).child(tr("Checking…")).into_any_element()
            } else {
                match &outcome {
                    None => div().text_xs().text_color(p.dim).child(tr("Paste the room link to pick your slot from a list. With only the address, type your slot name once and check; after that the list is known.")).into_any_element(),
                    Some(Err(e)) => div().text_xs().text_color(p.danger).child(error_text(e)).into_any_element(),
                    Some(Ok(o)) => {
                        let text = if o.logged_in {
                            format!("{} {}", tr("Login works. Players in this multiworld:"), o.players.len())
                        } else if !o.players.is_empty() && current.is_empty() {
                            tr("Room found. Pick your slot.").to_string()
                        } else if !o.players.is_empty() {
                            tr("Room found. Check again to test the login.").to_string()
                        } else if o.password_required {
                            tr("The server is reachable and needs a password. Enter your slot name to check the login.").to_string()
                        } else {
                            tr("The server is reachable. Enter your slot name to check the login.").to_string()
                        };
                        div().text_xs().text_color(p.accent).child(text).into_any_element()
                    }
                }
            };
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(Button::new("ap-check").small().icon(IconName::RefreshCw).label(tr("Check connection")).disabled(running || address_empty).on_click(move |_, window, cx| {
                        let (a, s, pw) = (a2.read(cx).value().to_string(), s2.read(cx).value().to_string(), p2.read(cx).value().to_string());
                        ws2.update(cx, |this, _| this.check_archipelago(a, s, pw));
                        window.refresh()
                    }))
                    .child(div().flex_1().min_w_0().child(status)),
            );

            // who connects
            let host_only = match &entry {
                Some(e) => e.host_only,
                None => recipe.as_ref().is_none_or(|r| r.host_only),
            };
            if host_only {
                let (f1, f2) = (form.clone(), form.clone());
                body = body.child(field_label(&p, tr("Who starts the lobby?"))).child(
                    div()
                        .flex()
                        .gap_2()
                        .child(choice("ap-host", &p, f.role == Role::Host, IconName::Crown, tr("I host"), tr("Your game connects to Archipelago. Your friends just join your lobby.")).on_click(move |_, window, _| {
                            f1.borrow_mut().role = Role::Host;
                            window.refresh()
                        }))
                        .child(choice("ap-join", &p, f.role == Role::Join, IconName::Users, tr("I join a friend"), tr("The host's game is connected. Yours stays out of it, so nothing is sent twice.")).on_click(move |_, window, _| {
                            f2.borrow_mut().role = Role::Join;
                            window.refresh()
                        })),
                );
            }

            // how the data reaches the game
            if let (Some(g), Some(e)) = (&game, &entered) {
                let recipes = Recipes::current();
                let delivery = ap::delivery(g, e, &recipes);
                // automatic: an Archipelago Connect entry, or a recipe with the bridge
                let has_bridge = entry.is_some() || recipe.as_ref().and_then(|r| r.bridge.as_ref()).is_some_and(|b| b.supports(g));
                let joining = e.role == Role::Join && host_only;
                let text = match (delivery, recipe.is_some(), joining) {
                    (_, _, true) => tr("You join a friend, so your game does not connect. The overlay and the companion window still show everything."),
                    (Delivery::Automatic, _, _) => tr("Kastrel connects the game by itself as soon as you host."),
                    (Delivery::Prefilled, _, _) => tr("The connection menu in the game is already filled in. You only click Connect there."),
                    (Delivery::Manual, true, _) => tr("Connect in the game yourself, with these values:"),
                    (Delivery::Manual, false, _) => tr("Kastrel has no recipe for this game yet. Connect in the game as its Archipelago mod describes. The companion window works anyway."),
                };
                let mut info = card(&p).p_3().flex().flex_col().gap_2().child(div().flex().items_start().gap_2().child(icon(IconName::Plug).size_4().flex_shrink_0().text_color(p.muted)).child(div().flex_1().min_w_0().text_xs().child(text)));
                if delivery == Delivery::Manual && !joining && e.is_complete() {
                    if let Some(r) = &recipe {
                        for (i, line) in r.manual_lines(&ap::game_side(e)).into_iter().enumerate() {
                            let copy = line.clone();
                            info = info.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(div().flex_1().px_2().py_1().rounded(px(6.)).bg(p.surface_active).font_family("Consolas").text_xs().child(line))
                                    .child(Button::new(("ap-copy", i)).ghost().xsmall().icon(IconName::Copy).on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copy.clone())))),
                            );
                        }
                    }
                }
                if !joining && e.proxy_port != 0 {
                    info = info.child(div().text_xs().text_color(p.dim).child(format!("{} 127.0.0.1:{}. {}", tr("The game connects through Kastrel at"), e.proxy_port, tr("Kastrel logs in with your slot and password and has to be running while you play."))));
                }
                if has_bridge && !joining {
                    let f3 = form.clone();
                    info = info.child(Checkbox::new("ap-auto").label(tr("Connect the game automatically")).checked(f.auto_connect).on_click(move |c, window, _| {
                        f3.borrow_mut().auto_connect = *c;
                        window.refresh()
                    }));
                    if entry.is_none() && recipe.as_ref().is_some_and(|r| !r.tested) && f.auto_connect {
                        info = info.child(div().text_xs().text_color(p.dim).child(tr("Automatic connecting for this game is new and not confirmed by players yet. If it does not work, connect in the game as usual.")));
                    }
                    if let Some(note) = untested.filter(|_| f.auto_connect) {
                        info = info.child(div().min_w_0().text_xs().text_color(p.dim).child(note).test_text(note));
                    }
                }
                body = body.child(info);
            }

        }

        let can_save = entered.is_some();
        let complete = entered.as_ref().is_some_and(|e| e.enabled && e.is_complete());
        let (ws_save, ws_open) = (ws.clone(), ws.clone());
        let (c_save, c_open) = (collect.clone(), collect.clone());
        let mut buttons: Vec<AnyElement> = vec![Button::new("ap-cancel").ghost().label(tr("Cancel")).on_click(|_, window, cx| window.close_dialog(cx)).into_any_element()];
        if complete {
            buttons.push(
                Button::new("ap-open")
                    .icon(IconName::AppWindow)
                    .label(tr("Save and open companion"))
                    .on_click(move |_, window, cx| {
                        if let Some(new) = c_open(cx) {
                            window.close_dialog(cx);
                            ws_open.update(cx, |this, cx| {
                                this.save_ap(new, cx);
                                this.open_companion(cx)
                            });
                        }
                    })
                    .into_any_element(),
            );
        }
        buttons.push(
            Button::new("ap-save")
                .primary()
                .label(tr("Save"))
                .disabled(!can_save)
                .on_click(move |_, window, cx| {
                    if let Some(new) = c_save(cx) {
                        window.close_dialog(cx);
                        ws_save.update(cx, |this, cx| this.save_ap(new, cx));
                    }
                })
                .into_any_element(),
        );
        d.w(px(580.))
            .title(div().flex().items_center().gap_2().child(icon(IconName::Globe).size_5().text_color(p.accent)).child("Archipelago"))
            .child(div().id("ap-dialog-scroll").max_h(px(max_h)).overflow_y_scroll().child(body))
            .footer(div().flex().justify_end().gap_2().pt_2().children(buttons))
    });
}


// ====================================================================== overlay

/// The overlay and the DeathLink notes are windows that sit on the game through Win32: they
/// are offered on Windows only. Elsewhere the companion opens as a window.
pub const OVERLAY_AVAILABLE: bool = cfg!(windows);

impl Workspace {
    /// How the companion shows up while the current game is played: the profile's setting,
    /// else the game's, else the app's.
    pub fn companion_form(&self) -> CompanionForm {
        let form = CompanionForm::from_name(&self.eff().companion_form);
        // the overlay exists on Windows only; elsewhere the window takes its place
        if form == CompanionForm::Overlay && !OVERLAY_AVAILABLE { CompanionForm::Window } else { form }
    }

    /// An Archipelago game is starting: Kastrel keeps up its connection to the room until the
    /// game closes, so the overlay and the DeathLink notes have it at once. Where the game
    /// connects through the proxy it takes over; where it does not (the player joins the
    /// host's lobby), Kastrel's viewer login stays. A login only while the overlay is in view
    /// would greet the whole multiworld with a join and a leave each time.
    pub fn ap_watch_while_playing(&self) -> Option<proxy::Watch> {
        self.proxy.as_ref().map(|p| p.watch())
    }

    /// The key that calls up the overlay for the current game and profile.
    pub fn overlay_hotkey(&self) -> String {
        self.eff().overlay_hotkey
    }

    /// Whether DeathLink deaths are noted in the corner of the current game.
    pub fn deathlink_notes(&self) -> bool {
        self.eff().deathlink_notes
    }

    /// Hold the overlay key while the current profile is an Archipelago profile that uses
    /// the overlay, and release it otherwise, so the combination stays free for other programs.
    pub fn register_overlay_key(&mut self) {
        let wanted = self.ap.enabled && self.companion_form() == CompanionForm::Overlay;
        // a game that is running keeps its overlay, whatever is selected in Kastrel now
        if !wanted && self.running.is_some() && self.overlay_key.is_some() {
            return;
        }
        self.overlay_key = None;
        self.overlay_key_error = None;
        if !wanted {
            return;
        }
        match crate::platform_win::Hotkey::register(&self.overlay_hotkey()) {
            Ok(k) => self.overlay_key = Some(k),
            Err(e) => self.overlay_key_error = Some(e),
        }
    }

    /// A new key combination for the app, the current game or the current profile.
    pub fn set_overlay_key(&mut self, level: kastrel_core::settings::Level, text: String, cx: &mut Context<Self>) {
        if crate::platform_win::parse_hotkey(&text).is_none() {
            self.overlay_key_error = Some(format!("{} {text}", tr("Not a key combination:")));
            cx.notify();
            return;
        }
        // takes the key and shows it on the overlay
        self.set_value(level, kastrel_core::settings::Key::OverlayHotkey, kastrel_core::settings::Value::Text(text), cx);
    }

    /// The key to use changed: take it, and show it on the overlay.
    pub fn overlay_key_changed(&mut self, cx: &mut Context<Self>) {
        self.register_overlay_key();
        let key = self.overlay_hotkey();
        if let Some((_, view, _)) = &self.overlay {
            view.update(cx, |v, cx| v.set_overlay_hotkey(key, cx));
        }
        cx.notify();
    }

    /// The overlay key was pressed: call up the overlay of the room the game plays in, or put
    /// it away. Without an Archipelago profile in use it does nothing.
    pub fn overlay_key_pressed(&mut self, cx: &mut Context<Self>) {
        if self.proxy.is_none() {
            return;
        }
        // with a game started from here, the key belongs to that game's window
        let games = match &self.running {
            Some(r) => {
                let game = r.game.clone();
                Some((self.game_pids)(&game, &mut self.sys)).filter(|pids| !pids.is_empty())
            }
            None => None,
        };
        let Some((handle, view)) = self.ensure_overlay(cx) else { return };
        let _ = handle.update(cx, |_, window, cx| view.update(cx, |v, cx| v.overlay_hotkey(games, window, cx)));
    }

    /// The overlay window for the room of the current proxy, opened (hidden) if need be.
    fn ensure_overlay(&mut self, cx: &mut Context<Self>) -> Option<(AnyWindowHandle, Entity<crate::companion::Companion>)> {
        let proxy = self.proxy.as_ref()?;
        let target = proxy.target.clone();
        let game_port = self.game_port(proxy);
        if let Some(o) = self.overlay.as_ref().filter(|o| o.2 == target) {
            // the same room; whether the game connects here may have changed (host or join)
            let (handle, view) = (o.0, o.1.clone());
            view.update(cx, |v, cx| v.set_game_port(game_port, cx));
            return Some((handle, view));
        }
        // another room than before: a fresh overlay for it
        if let Some((old, _, _)) = self.overlay.take() {
            let _ = old.update(cx, |_, window, _| window.remove_window());
        }
        let proxy = self.proxy.as_ref()?;
        let through = Some((proxy.feed(), game_port, proxy.watch()));
        let watcher = proxy.watcher();
        let cache = self.paths.archipelago_packages();
        let pal = self.pal;
        let game_art = crate::companion::GameArt::from(&self.eco, &self.paths);
        let title = self.game.as_ref().map(|g| format!("{} · {}", g.display_name, self.profile)).unwrap_or_default();
        let mut prefs = self.settings.overlay.clone();
        prefs.hotkey = self.overlay_hotkey();
        let t = target.clone();
        let (handle, view) = gpui_kit::open_window(crate::companion::overlay_options(cx), cx, move |window, cx| {
            cx.new(|cx| crate::companion::Companion::new(t, cache, through, pal, title, game_art, window, cx).into_overlay(prefs, Some(watcher)))
        })
        .ok()?;
        crate::companion::overlay_window_opened(handle, cx);
        cx.subscribe(&view, |this, _, ev: &crate::companion::OverlayChanged, _| {
            this.settings.overlay = ev.0.clone();
            this.save_settings();
        })
        .detach();
        self.overlay = Some((handle, view.clone(), target));
        Some((handle, view))
    }

    /// The game is running: once its window is up and in front, show which key calls up the
    /// overlay. Returns true when there is nothing more to do for this start of the game.
    pub fn overlay_start_hint(&mut self, pids: &[u32], cx: &mut Context<Self>) -> bool {
        if self.overlay_key.is_none() || self.proxy.is_none() {
            return true;
        }
        let desk = crate::companion::desk();
        let Some(game) = (desk.main_window_of)(pids) else { return false };
        // wait until the player looks at the game
        if (desk.foreground)() != Some(game) {
            return false;
        }
        let Some((handle, view)) = self.ensure_overlay(cx) else { return true };
        let _ = handle.update(cx, |_, window, cx| view.update(cx, |v, cx| v.overlay_hint(game, window, cx)));
        true
    }

    /// A key combination pressed in the settings while the overlay key is being chosen.
    pub fn overlay_key_typed(&mut self, k: &Keystroke, cx: &mut Context<Self>) {
        let Some(scope) = self.overlay_key_recording else { return };
        let key = k.key.as_str();
        if key == "escape" {
            self.overlay_key_recording = None;
            self.register_overlay_key();
            cx.notify();
            return;
        }
        let mut parts: Vec<String> = vec![];
        for (on, name) in [(k.modifiers.control, "Ctrl"), (k.modifiers.alt, "Alt"), (k.modifiers.shift, "Shift"), (k.modifiers.platform, "Win")] {
            if on {
                parts.push(name.into());
            }
        }
        let mut name = key.to_string();
        if let Some(first) = name.get(0..1) {
            name = format!("{}{}", first.to_uppercase(), &name[1..]);
        }
        parts.push(name);
        let combo = parts.join("+");
        match crate::platform_win::parse_hotkey(&combo) {
            None => self.overlay_key_error = Some(format!("{} {combo}", tr("This key cannot be used:"))),
            // a single letter or digit would swallow that key in every program
            Some((0, vk)) if !(0x70..=0x87).contains(&vk) => self.overlay_key_error = Some(tr("Hold Ctrl, Alt or Shift with it, or use one of the F keys.").into()),
            Some(_) => {
                self.overlay_key_recording = None;
                self.set_overlay_key(scope, combo, cx);
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
#[path = "tests/archipelago.rs"]
mod tests;
