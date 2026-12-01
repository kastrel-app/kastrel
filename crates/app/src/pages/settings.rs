//! Settings page: the app's settings, and what a game, or a single profile of a game, sets
//! differently. The picker at the top right chooses whose settings are shown (app, a game,
//! or one of its profiles); each setting shows where its value comes from.
use crate::i18n::tr;
use crate::state::*;
use crate::widgets::*;
use crate::workspace::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::Sizable;
use gpui_kit::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::component::Disableable as _;
use kastrel_core::settings::{GameSettings, Key, Level, Overrides, Value};
use kastrel_core::{fsutil, misc, thunderstore, Error};
use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Category {
    /// Every general setting at once (the Archipelago section has a page of its own).
    Overview,
    Game,
    Profile,
    Appearance,
    Mods,
    Behaviour,
    Data,
    Debugging,
    /// The Archipelago section, shown as one page with the groups below.
    Archipelago,
    ApCompanion,
    ApDeathLink,
    ApConnection,
}

impl Category {
    /// The order of the groups on a page.
    const ORDER: [Category; 10] = [
        Category::Game,
        Category::Profile,
        Category::Appearance,
        Category::Mods,
        Category::Behaviour,
        Category::Data,
        Category::Debugging,
        Category::ApCompanion,
        Category::ApDeathLink,
        Category::ApConnection,
    ];

    fn label(&self) -> &'static str {
        match self {
            Category::Overview => tr("All settings"),
            Category::Game => tr("Game"),
            Category::Profile => tr("Profile"),
            Category::Appearance => tr("Appearance"),
            Category::Mods => tr("Mods & cache"),
            Category::Data => tr("Data & folders"),
            Category::Behaviour => tr("Behaviour"),
            Category::Debugging => tr("Debugging"),
            Category::Archipelago => tr("Archipelago"),
            Category::ApCompanion => tr("Companion & overlay"),
            Category::ApDeathLink => tr("DeathLink"),
            Category::ApConnection => tr("Connection"),
        }
    }

    fn icon(&self) -> IconName {
        match self {
            Category::Overview => IconName::LayoutDashboard,
            Category::Game => IconName::Gamepad2,
            Category::Profile => IconName::Layers,
            Category::Appearance => IconName::Palette,
            Category::Mods => IconName::Package,
            Category::Data => IconName::HardDrive,
            Category::Behaviour => IconName::SlidersHorizontal,
            Category::Debugging => IconName::Wrench,
            Category::Archipelago | Category::ApCompanion | Category::ApDeathLink | Category::ApConnection => IconName::Globe,
        }
    }

    fn is_archipelago(&self) -> bool {
        matches!(self, Category::Archipelago | Category::ApCompanion | Category::ApDeathLink | Category::ApConnection)
    }

    /// The entry of the navigation it belongs to.
    fn nav(&self) -> Category {
        if self.is_archipelago() { Category::Archipelago } else { *self }
    }

    /// Whether the navigation offers it for settings of `scope`.
    fn offered(&self, scope: Level) -> bool {
        match self {
            Category::Game => scope >= Level::Game,
            Category::Profile => scope == Level::Profile,
            _ => true,
        }
    }
}

/// A profile in the picker of whose settings are shown.
pub struct PickerProfile {
    pub name: String,
    pub emoji: Option<String>,
    pub thumb: Option<PathBuf>,
    /// How many settings the profile chose itself.
    pub changed: usize,
}

/// A game in the picker, with its profiles.
pub struct PickerGame {
    pub sid: String,
    pub profiles: Vec<PickerProfile>,
    pub changed: usize,
}

pub struct SettingsState {
    pub search: Entity<InputState>,
    pub category: Category,
    /// Whose settings are shown: the app's, the current game's or the current profile's.
    pub scope: Level,
    pub picker_open: bool,
    pub picker_search: Entity<InputState>,
    /// Games unfolded in the picker, by settings identifier.
    pub picker_expanded: HashSet<String>,
    /// Games and profiles as read when the picker was opened.
    pub picker: Vec<PickerGame>,
    pub exporting: bool,
    pub exported_code: Option<String>,
    pub import_pending: Option<(PathBuf, kastrel_core::export::ExportFormat)>,
    pub importing: Option<String>,
    pub local_import_pending: Option<PathBuf>,
}

impl SettingsState {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search settings  (Ctrl+F)")));
        cx.subscribe(&search, |_, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify()
            }
        })
        .detach();
        let picker_search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search games and profiles…")));
        cx.subscribe(&picker_search, |this: &mut Workspace, _, ev: &InputEvent, cx| match ev {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } => this.pick_first_found(cx),
            _ => {}
        })
        .detach();
        Self {
            search,
            category: Category::Overview,
            scope: Level::App,
            picker_open: false,
            picker_search,
            picker_expanded: HashSet::new(),
            picker: vec![],
            exporting: false,
            exported_code: None,
            import_pending: None,
            importing: None,
            local_import_pending: None,
        }
    }
}

/// Who may change a setting, and so where it can be changed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Owner {
    /// One value for the whole app (data folder, updates, ...).
    App,
    /// Belongs to the game (its folder, store, storage, ...).
    Game,
    /// Belongs to the profile (export, its mods, its Archipelago room, ...).
    Profile,
    /// Chosen for the app, and differently for a game or a profile if wanted.
    Layered(Key),
}

/// How a setting appears in the settings of a scope.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Shown {
    Hidden,
    Editable,
    /// Shown, but changed in the settings of the level named.
    Elsewhere(Level),
}

impl Owner {
    fn shown(&self, scope: Level) -> Shown {
        match (self, scope) {
            (Owner::App, Level::App) => Shown::Editable,
            (Owner::App, _) => Shown::Elsewhere(Level::App),
            (Owner::Game, Level::App) => Shown::Hidden,
            (Owner::Game, Level::Game) => Shown::Editable,
            (Owner::Game, Level::Profile) => Shown::Elsewhere(Level::Game),
            (Owner::Profile, Level::Profile) => Shown::Editable,
            (Owner::Profile, _) => Shown::Hidden,
            // launch arguments have no app value: they start at the game
            (Owner::Layered(Key::LaunchParameters), Level::App) => Shown::Hidden,
            (Owner::Layered(_), _) => Shown::Editable,
        }
    }
}

struct Entry {
    cat: Category,
    title: String,
    desc: String,
    control: AnyElement,
    owner: Owner,
    /// Shown as it is, filling the whole width, instead of in a row card.
    raw: bool,
}

impl Entry {
    fn new(cat: Category, owner: Owner, title: impl Into<String>, desc: impl Into<String>, control: impl IntoElement) -> Self {
        Self { cat, title: title.into(), desc: desc.into(), control: control.into_any_element(), owner, raw: false }
    }
}

/// Buttons side by side of which one is chosen.
fn segments(id: &'static str, p: &crate::theme::Palette, items: Vec<(String, bool, Box<dyn Fn(&mut Workspace, &mut Context<Workspace>)>)>, cx: &mut Context<Workspace>) -> Div {
    let mut row = div().flex().flex_wrap().items_center().gap_1().p_0p5().rounded(px(8.)).bg(p.surface);
    for (i, (label, on, pick)) in items.into_iter().enumerate() {
        row = row.child(Button::new((id, i)).small().when(on, |b| b.primary()).when(!on, |b| b.ghost()).label(label).on_click(cx.listener(move |this, _, _, cx| {
            pick(this, cx);
            cx.notify()
        })));
    }
    row
}

// ====================================================================== scope picker

impl Workspace {
    /// Read the games and their profiles for the picker (once, when it opens).
    pub fn load_scope_picker(&mut self) {
        let thumbs = self.paths.image_cache().join("thumbs");
        let cur = self.sid();
        self.set.picker = self
            .games
            .iter()
            .map(|e| {
                let g = &e.game;
                let dir = self.paths.profiles_dir(&g.internal_folder_name);
                let mut names = kastrel_core::profile::list(&dir);
                if !names.iter().any(|n| n == kastrel_core::profile::DEFAULT) {
                    names.insert(0, kastrel_core::profile::DEFAULT.to_string());
                }
                let profiles = names
                    .into_iter()
                    .map(|name| {
                        let pd = dir.join(&name);
                        let meta = kastrel_core::profile::load_meta(&pd);
                        let thumb = kastrel_core::profile::icon_path(&pd, &meta).and_then(|i| crate::profile_images::thumbnail(&i, 40, &thumbs));
                        let changed = if g.settings_identifier == cur && name == self.profile { self.profile_overrides.count() } else { Overrides::load_profile(&pd).count() };
                        PickerProfile { name, emoji: meta.emoji, thumb, changed }
                    })
                    .collect();
                let changed = if g.settings_identifier == cur { self.game_settings.overrides.count() } else { GameSettings::load(&self.paths, &g.settings_identifier).overrides.count() };
                PickerGame { sid: g.settings_identifier.clone(), profiles, changed }
            })
            .collect();
    }

    pub fn open_scope_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.load_scope_picker();
        // the current game shows its profiles right away
        if self.game.is_some() {
            self.set.picker_expanded.insert(self.sid());
        }
        self.set.picker_open = true;
        self.set.picker_search.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    fn close_scope_picker(&mut self, cx: &mut Context<Self>) {
        self.set.picker_open = false;
        cx.notify();
    }

    pub fn pick_scope_app(&mut self, cx: &mut Context<Self>) {
        self.set.scope = Level::App;
        self.close_scope_picker(cx);
    }

    pub fn pick_scope_game(&mut self, sid: &str, cx: &mut Context<Self>) {
        if self.activate_game_sid(sid, cx) {
            self.set.scope = Level::Game;
        }
        self.close_scope_picker(cx);
    }

    pub fn pick_scope_profile(&mut self, sid: &str, profile: &str, cx: &mut Context<Self>) {
        if self.activate_game_sid(sid, cx) {
            if self.profile != profile {
                self.refresh_profiles();
                if self.profiles.iter().any(|p| p == profile) {
                    self.select_profile(profile, cx);
                }
            }
            self.set.scope = Level::Profile;
        }
        self.close_scope_picker(cx);
    }

    /// What the picker lists for its search: (game index in `set.picker`, its profiles shown,
    /// unfolded).
    fn picker_rows(&self, cx: &App) -> Vec<(usize, Vec<usize>, bool)> {
        let q = self.set.picker_search.read(cx).value().to_string();
        let keys = thunderstore::search_keys(&q);
        let hit = |hay: &str| {
            let hay = hay.to_lowercase();
            keys.iter().all(|k| hay.contains(k.as_str()))
        };
        let mut out = vec![];
        for (gi, pg) in self.set.picker.iter().enumerate() {
            let Some(entry) = self.games.iter().find(|e| e.game.settings_identifier == pg.sid) else { continue };
            let game_hit = keys.is_empty() || hit(&entry.game.display_name);
            let prof_hits: Vec<usize> = (0..pg.profiles.len()).filter(|i| hit(&format!("{} {}", entry.game.display_name, pg.profiles[*i].name))).collect();
            let named: Vec<usize> = (0..pg.profiles.len()).filter(|i| !keys.is_empty() && hit(&pg.profiles[*i].name)).collect();
            if !game_hit && prof_hits.is_empty() {
                continue;
            }
            // a search that names a profile unfolds its game
            let open = self.set.picker_expanded.contains(&pg.sid) || !named.is_empty();
            let shown = if game_hit && named.is_empty() { (0..pg.profiles.len()).collect() } else { prof_hits };
            out.push((gi, shown, open));
        }
        out
    }

    /// Enter in the picker's search: take the first thing found.
    fn pick_first_found(&mut self, cx: &mut Context<Self>) {
        let rows = self.picker_rows(cx);
        let Some((gi, profs, open)) = rows.first().cloned() else { return };
        let sid = self.set.picker[gi].sid.clone();
        let q = self.set.picker_search.read(cx).value().trim().to_lowercase();
        let named = profs.iter().find(|i| !q.is_empty() && self.set.picker[gi].profiles[**i].name.to_lowercase().contains(&q)).copied();
        match named.filter(|_| open) {
            Some(i) => {
                let name = self.set.picker[gi].profiles[i].name.clone();
                self.pick_scope_profile(&sid, &name, cx)
            }
            None => self.pick_scope_game(&sid, cx),
        }
    }

    /// The button at the top right that shows whose settings these are, and opens the picker.
    fn render_scope_picker(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal;
        let scope = self.set.scope;
        let game_pic = self.game.clone().and_then(|g| g.icon_cdn_url()).and_then(|u| self.images.get(&u));
        let (pic, small, name): (AnyElement, String, String) = match (&self.game, scope) {
            (Some(g), Level::Game) => (thumb_box(game_pic, None, IconName::Gamepad2, 30., &p).into_any_element(), tr("Settings of the game").into(), g.display_name.clone()),
            (Some(g), Level::Profile) => {
                let thumbs = self.paths.image_cache().join("thumbs");
                let icon = kastrel_core::profile::icon_path(&self.profile_dir(), &self.meta).and_then(|i| crate::profile_images::thumbnail(&i, 40, &thumbs));
                (
                    div()
                        .relative()
                        .size(px(30.))
                        .child(thumb_box(game_pic, None, IconName::Gamepad2, 30., &p))
                        .child(div().absolute().right(px(-5.)).bottom(px(-5.)).child(thumb_box(icon, self.meta.emoji.clone(), IconName::Layers, 18., &p).border_1().border_color(p.window)))
                        .into_any_element(),
                    format!("{} · {}", tr("Settings of the profile"), g.display_name),
                    self.profile.clone(),
                )
            }
            _ => (
                div().size(px(30.)).rounded(px(8.)).bg(p.accent).flex().items_center().justify_center().text_color(p.accent_fg).font_weight(FontWeight::BLACK).child("K").into_any_element(),
                tr("Settings for").into(),
                tr("All games").into(),
            ),
        };
        let trigger = Button::new("scope-trigger")
            .outline()
            .h(px(46.))
            .px_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .child(pic)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_start()
                            .min_w(px(120.))
                            .max_w(px(240.))
                            .child(div().text_xs().text_color(p.dim).truncate().child(small))
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).truncate().child(name)),
                    )
                    .child(icon(IconName::ChevronsUpDown).size_4().text_color(p.muted)),
            );
        let ws = cx.entity();
        let list = self.render_picker_list(cx);
        // the popover moves focus to this handle when it opens: let it be the search field's
        let search_focus = self.set.picker_search.read(cx).focus_handle(cx);
        Popover::new("scope-picker")
            .anchor(Anchor::TopRight)
            .track_focus(&search_focus)
            .open(self.set.picker_open)
            .on_open_change(move |open, window, cx| {
                let open = *open;
                ws.update(cx, |this, cx| if open { this.open_scope_picker(window, cx) } else { this.close_scope_picker(cx) })
            })
            .trigger(trigger)
            .w(px(380.))
            .p_2()
            .child(list)
            .into_any_element()
    }

    fn render_picker_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal;
        let scope = self.set.scope;
        let cur_sid = self.sid();
        let cur_profile = self.profile.clone();
        let rows = self.picker_rows(cx);
        let searching = !self.set.picker_search.read(cx).value().trim().is_empty();
        let row_base = |id: SharedString, active: bool| {
            pressable(id)
                .flex()
                .items_center()
                .gap_2p5()
                .px_2()
                .py_1p5()
                .rounded(px(8.))
                .cursor_pointer()
                .when(active, |d| d.bg(p.accent_soft))
                .when(!active, |d| d.hover(|s| s.bg(p.surface_hover)))
        };
        let changed_tag = |n: usize| (n > 0).then(|| div().px_1p5().rounded(px(6.)).bg(p.accent_soft).text_xs().text_color(p.accent).child(n.to_string()));
        let mut items: Vec<AnyElement> = vec![];
        if !searching {
            let active = scope == Level::App || self.game.is_none();
            items.push(
                row_base("pick-app".into(), active)
                    .child(div().size(px(28.)).rounded(px(7.)).bg(p.accent).flex().items_center().justify_center().text_color(p.accent_fg).font_weight(FontWeight::BLACK).child("K"))
                    .child(div().flex().flex_col().flex_1().min_w_0().child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(tr("All games"))).child(div().text_xs().text_color(p.dim).child(tr("The app's settings"))))
                    .when(active, |d| d.child(icon(IconName::Check).size_4().text_color(p.accent)))
                    .on_click(cx.listener(|this, _, _, cx| this.pick_scope_app(cx)))
                    .into_any_element(),
            );
            items.push(div().mx_2().my_1().h(px(1.)).bg(p.border).into_any_element());
        }
        for (gi, profs, open) in rows {
            let pg = &self.set.picker[gi];
            let Some(entry) = self.games.iter().find(|e| e.game.settings_identifier == pg.sid) else { continue };
            let g = entry.game.clone();
            let sid = pg.sid.clone();
            let is_cur = sid == cur_sid;
            let game_active = is_cur && scope == Level::Game;
            let cover = g.icon_cdn_url().and_then(|u| self.images.get(&u));
            let n_prof = pg.profiles.len();
            let (sid_click, sid_fold) = (sid.clone(), sid.clone());
            items.push(
                // the fold arrow and the game are two buttons side by side, not one inside the other
                div()
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .px_2()
                    .py_1p5()
                    .rounded(px(8.))
                    .when(game_active, |d| d.bg(p.accent_soft))
                    .when(!game_active, |d| d.hover(|s| s.bg(p.surface_hover)))
                    .child(
                        pressable(SharedString::from(format!("fold-{sid}")))
                            .size(px(20.))
                            .flex_shrink_0()
                            .rounded(px(5.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(p.muted)
                            .hover(|s| s.bg(p.surface_active).text_color(p.text))
                            .child(icon(if open { IconName::ChevronDown } else { IconName::ChevronRight }).size_3p5())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.set.picker_expanded.remove(&sid_fold) {
                                    this.set.picker_expanded.insert(sid_fold.clone());
                                }
                                cx.notify()
                            })),
                    )
                    .child(
                        pressable(SharedString::from(format!("pick-g-{sid}")))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_2p5()
                            .cursor_pointer()
                    .child(thumb_box(cover, None, IconName::Gamepad2, 28., &p))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).truncate().child(g.display_name.clone()))
                            .child(div().text_xs().text_color(p.dim).child(plural(n_prof, "profile"))),
                    )
                    .children(changed_tag(pg.changed))
                    .when(game_active, |d| d.child(icon(IconName::Check).size_4().text_color(p.accent)))
                    .on_click(cx.listener(move |this, _, _, cx| this.pick_scope_game(&sid_click, cx)))
                    )
                    .into_any_element(),
            );
            if !open {
                continue;
            }
            let last = profs.len().saturating_sub(1);
            for (k, i) in profs.into_iter().enumerate() {
                let pp = &pg.profiles[i];
                let active = is_cur && scope == Level::Profile && pp.name == cur_profile;
                let (sid2, name2) = (sid.clone(), pp.name.clone());
                items.push(
                    div()
                        .flex()
                        .items_stretch()
                        // the line that hangs the profiles under their game
                        .child(div().w(px(32.)).flex_shrink_0().flex().justify_center().child(div().w(px(1.)).h(if k == last { relative(0.5) } else { relative(1.) }).bg(p.border)))
                        .child(
                            row_base(SharedString::from(format!("pick-p-{sid}-{}", pp.name)), active)
                                .flex_1()
                                .min_w_0()
                                .py_1()
                                .child(thumb_box(pp.thumb.clone(), pp.emoji.clone(), IconName::Layers, 22., &p))
                                .child(div().flex_1().min_w_0().text_sm().truncate().child(pp.name.clone()))
                                .children(changed_tag(pp.changed))
                                .when(active, |d| d.child(icon(IconName::Check).size_4().text_color(p.accent)))
                                .on_click(cx.listener(move |this, _, _, cx| this.pick_scope_profile(&sid2, &name2, cx))),
                        )
                        .into_any_element(),
                );
            }
        }
        if items.is_empty() {
            items.push(div().p_4().text_sm().text_color(p.dim).child(tr("No game or profile matches your search.")).into_any_element());
        }
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(Input::new(&self.set.picker_search).small().cleanable(true).prefix(icon(IconName::Search).size_4().text_color(p.dim)))
            .child(div().id("picker-scroll").max_h(px(440.)).overflow_y_scroll().child(div().flex().flex_col().gap_0p5().pt_1().children(items)))
            .child(div().pt_1().px_2().text_xs().text_color(p.dim).child(tr("The number shows how many settings a game or profile chose itself.")))
            .into_any_element()
    }
}

/// A square picture: an image, else an emoji, else an icon.
fn thumb_box(path: Option<PathBuf>, emoji: Option<String>, fallback: IconName, size: f32, p: &crate::theme::Palette) -> Div {
    div()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(size * 0.24))
        .overflow_hidden()
        .bg(p.surface_active)
        .flex()
        .items_center()
        .justify_center()
        .map(|d| match (path, emoji) {
            (Some(i), _) => d.child(img(i).size_full().object_fit(ObjectFit::Cover)),
            (None, Some(e)) => d.text_size(px(size * 0.6)).child(e),
            _ => d.child(icon(fallback).size(px(size * 0.55)).text_color(p.muted)),
        })
}

// ====================================================================== Archipelago and keys

impl Workspace {
    /// The Archipelago settings: how the companion shows up, its key and the DeathLink notes
    /// (for the app, or differently for a game or profile), and the profile's room.
    fn archipelago_entries(&mut self, cx: &mut Context<Self>) -> Vec<Entry> {
        use kastrel_core::archipelago::CompanionForm;
        let p = self.pal;
        let level = self.set.scope;
        let mut v = vec![];
        let form_name = |f: CompanionForm| match f {
            CompanionForm::Overlay => tr("Overlay"),
            CompanionForm::Window => tr("Window"),
            CompanionForm::Off => tr("Off"),
        };
        // the overlay (and with it its key and the DeathLink notes) exists on Windows only
        let overlay = crate::archipelago::OVERLAY_AVAILABLE;
        let shown = |f: CompanionForm| if f == CompanionForm::Overlay && !overlay { CompanionForm::Window } else { f };
        let forms: Vec<CompanionForm> = [CompanionForm::Overlay, CompanionForm::Window, CompanionForm::Off].into_iter().filter(|f| overlay || *f != CompanionForm::Overlay).collect();
        let cur = shown(CompanionForm::from_name(self.value_at(level, Key::CompanionForm).0.as_text()));
        v.push(Entry::new(
            Category::ApCompanion,
            Owner::Layered(Key::CompanionForm),
            tr("Companion while playing"),
            if overlay {
                tr("How the Archipelago companion shows up while you play: as an overlay over the game, called up with the key below, as a window of its own that opens with the game, or not by itself.")
            } else {
                tr("How the Archipelago companion shows up while you play: as a window of its own that opens with the game, or not by itself.")
            },
            segments(
                "ap-form",
                &p,
                forms
                    .iter()
                    .map(|f| {
                        let f = *f;
                        (form_name(f).to_string(), cur == f, Box::new(move |this: &mut Workspace, cx: &mut Context<Workspace>| this.set_value(level, Key::CompanionForm, Value::Text(f.name().into()), cx)) as Box<dyn Fn(&mut Workspace, &mut Context<Workspace>)>)
                    })
                    .collect(),
                cx,
            ),
        ));
        if overlay {
            let key = self.value_at(level, Key::OverlayHotkey).0.as_text().to_string();
            v.push(Entry::new(
                Category::ApCompanion,
                Owner::Layered(Key::OverlayHotkey),
                tr("Overlay key"),
                match &self.overlay_key_error {
                    Some(e) if self.overlay_key_recording.is_none() || self.overlay_key_recording == Some(level) => e.clone(),
                    _ => tr("Shows and hides the overlay over a running game. Click the key and press another combination to change it. Works when the game runs in a window or borderless fullscreen, not in exclusive fullscreen.").into(),
                },
                self.key_recorder(level, key, cx),
            ));
            let notes = self.value_at(level, Key::DeathlinkNotes).0.as_bool();
            v.push(Entry::new(
                Category::ApDeathLink,
                Owner::Layered(Key::DeathlinkNotes),
                tr("DeathLink notes"),
                tr("When someone in the Archipelago room dies with DeathLink, a short note shows who it was, in the bottom left corner of the game. It needs DeathLink to be on in your game."),
                Switch::new("deathlink-sw").checked(notes).on_click(cx.listener(move |this, c: &bool, _, cx| this.set_value(level, Key::DeathlinkNotes, Value::Bool(*c), cx))),
            ));
        }
        // ---- the profile's room
        if self.game.is_some() {
            let ap = self.ap.clone();
            let ready = ap.enabled && ap.is_complete();
            let supported = self.ap_recipe().is_some() || self.ap_entry().is_some();
            let desc = if ap.enabled && !ap.host.is_empty() {
                format!("{} {}:{} · {} \"{}\"", tr("Plays in the room at"), ap.host, ap.port, tr("slot"), ap.slot)
            } else if supported {
                tr("This profile does not play in an Archipelago room. Set it up to connect the game and use the companion.").to_string()
            } else {
                tr("Kastrel does not know how to connect this game to Archipelago yet. You can still enter a room to follow it in the companion.").to_string()
            };
            v.push(Entry::new(
                Category::ApConnection,
                Owner::Profile,
                tr("Archipelago room"),
                desc,
                div()
                    .flex()
                    .gap_2()
                    .when(ready, |d| d.child(Button::new("ap-open").small().ghost().icon(IconName::Globe).label(tr("Open companion")).on_click(cx.listener(|this, _, _, cx| this.open_companion(cx)))))
                    .child(Button::new("ap-edit").small().when(ap.enabled, |b| b.ghost()).when(!ap.enabled, |b| b.primary()).icon(IconName::Pencil).label(if ap.enabled { tr("Edit connection…") } else { tr("Set up…") }).on_click(cx.listener(|_, _, window, cx| crate::archipelago::dialog(cx.entity(), window, cx)))),
            ));
        }
        v
    }

    /// A key combination to click and then press anew; Esc keeps the old one.
    fn key_recorder(&self, level: Level, current: String, cx: &mut Context<Self>) -> gpui_kit::base::Button {
        let p = self.pal;
        let recording = self.overlay_key_recording == Some(level);
        pressable("ovl-key")
            .track_focus(&self.overlay_key_focus)
            .h(px(30.))
            .min_w(px(150.))
            .px_3()
            .rounded(px(8.))
            .border_1()
            .border_color(if recording { p.accent } else { p.border })
            .bg(if recording { p.accent_soft } else { p.surface })
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .hover(|s| s.border_color(p.accent))
            .child(icon(IconName::Keyboard).size_4().text_color(if recording { p.accent } else { p.muted }))
            .child(if recording { tr("Press the keys…").to_string() } else { current })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.overlay_key_error = None;
                if this.overlay_key_recording == Some(level) {
                    this.overlay_key_recording = None;
                    this.register_overlay_key();
                } else {
                    this.overlay_key_recording = Some(level);
                    // or pressing the current combination would call up the overlay
                    this.overlay_key = None;
                    window.focus(&this.overlay_key_focus.clone(), cx);
                }
                cx.notify()
            }))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                if this.overlay_key_recording.is_some() {
                    cx.stop_propagation();
                    this.overlay_key_typed(&ev.keystroke, cx);
                }
            }))
    }
}

impl Workspace {
    fn path_row(&self, label: &str, path: Option<PathBuf>, id: &'static str) -> Div {
        let p = self.pal;
        let has = path.as_ref().map(|x| x.exists()).unwrap_or(false);
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().w(px(110.)).text_xs().text_color(p.dim).child(label.to_string()))
            .child(div().flex_1().min_w_0().px_2().py_1().rounded(px(6.)).bg(p.surface_active).text_xs().truncate().child(path.as_ref().map(|x| x.display().to_string()).unwrap_or_else(|| tr("Not set").into())))
            .when(has, |d| {
                let pth = path.clone().unwrap();
                d.child(Button::new(id).xsmall().ghost().icon(IconName::FolderOpen).tooltip(tr("Browse")).on_click(move |_, _, _| fsutil::open_path(&pth)))
            })
    }

    fn pick_game_folder(&mut self, cx: &mut Context<Self>) {
        let Some(g) = self.game.clone() else { return };
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(format!("Locate {} executable", g.display_name).into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(exe) = paths.into_iter().next() {
                    let _ = this.update(cx, |this, cx| {
                        let ok = if this.platform == "xbox-game-pass" {
                            fsutil::file_name(&exe).eq_ignore_ascii_case("gamelaunchhelper.exe")
                        } else {
                            kastrel_core::detect::validate_exe(&g, &exe)
                        };
                        if ok {
                            let dir = exe.parent().map(|p| p.to_path_buf()).unwrap_or_default();
                            this.game_settings.game_directory = Some(dir.display().to_string());
                            this.save_game_settings();
                            this.toast(tr("Game folder updated"));
                        } else {
                            this.error(Error::new(
                                format!("Failed to set the {} folder", g.display_name),
                                format!("The selected executable must be any of the following: {}", g.exe_names.join(", ")),
                            ));
                        }
                        cx.notify()
                    });
                }
            }
        })
        .detach();
    }

    fn pick_steam_folder(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(tr("Locate Steam executable").into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(exe) = paths.into_iter().next() {
                    let _ = this.update(cx, |this, cx| {
                        let n = fsutil::file_name(&exe).to_lowercase();
                        if n == "steam.exe" || n == "steam.sh" {
                            let dir = exe.parent().map(|p| p.display().to_string());
                            this.settings.steam_directory = dir.clone();
                            this.save_settings();
                            this.installed = std::sync::Arc::new(kastrel_core::detect::Installed::scan(dir.as_deref(), false));
                            this.rebuild_games();
                            this.toast(tr("Steam folder updated"));
                        } else {
                            this.error(Error::new(tr("Failed to set the Steam folder"), tr("The Steam executable (steam.exe) was not selected.")));
                        }
                        cx.notify()
                    });
                }
            }
        })
        .detach();
    }

    fn pick_data_folder(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(tr("Select data folder").into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(dir) = paths.into_iter().next() {
                    let _ = this.update(cx, |this, cx| this.set_data_folder(dir, cx));
                }
            }
        })
        .detach();
    }

    pub fn set_data_folder(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        let empty = std::fs::read_dir(&dir).map(|mut d| d.next().is_none()).unwrap_or(true);
        let marker = fsutil::find_child_ci(&dir, ".ddir.mm").is_some();
        let is_r2 = dir == kastrel_core::paths::Paths::r2modman_dir();
        let is_default = dir == self.paths.app_dir.join("data");
        if !(empty || marker || is_r2 || is_default) {
            self.error(Error::new(tr("Selected folder is not empty"), "Choose an empty folder, an existing Kastrel/r2modman data folder, or r2modman's folder."));
            cx.notify();
            return;
        }
        if !is_r2 && !is_default {
            let _ = std::fs::write(dir.join(".ddir.mm"), "");
        }
        self.settings.data_directory = if is_default { String::new() } else { dir.display().to_string() };
        self.save_settings();
        let roots = self.paths.game_roots.clone();
        self.paths = kastrel_core::paths::Paths::new(dir, self.paths.app_dir.clone());
        self.paths.game_roots = roots;
        self.packages.clear();
        if let Some(g) = self.game.clone() {
            self.game = None;
            if let Some(i) = self.games.iter().position(|e| e.game.settings_identifier == g.settings_identifier) {
                self.select_game(i, cx);
            }
        }
        self.toast(tr("Data folder changed"));
        cx.notify();
    }

    pub fn import_r2modman(&mut self, cx: &mut Context<Self>) {
        let src = kastrel_core::paths::Paths::r2modman_dir();
        let dst = self.paths.root.clone();
        if src == dst {
            self.toast("Already using r2modman's data folder");
            return;
        }
        let tx = self.tx.clone();
        let sid = self.sid();
        std::thread::spawn(move || {
            let mut n = 0;
            for game in fsutil::children(&src).into_iter().filter(|p| p.join("profiles").is_dir()) {
                let gname = fsutil::file_name(&game);
                for prof in fsutil::children(&game.join("profiles")).into_iter().filter(|p| p.is_dir()) {
                    let pname = fsutil::file_name(&prof);
                    let mut target = dst.join(&gname).join("profiles").join(&pname);
                    if target.exists() {
                        target = dst.join(&gname).join("profiles").join(format!("{pname} (r2modman)"));
                        if target.exists() {
                            continue;
                        }
                    }
                    if fsutil::copy_folder(&prof, &target).is_ok() {
                        n += 1;
                    }
                }
                // copy only the cache entries the profiles reference (the full cache can be huge)
                let cache = game.join("cache");
                for prof in fsutil::children(&game.join("profiles")).into_iter().filter(|p| p.is_dir()) {
                    for m in kastrel_core::manifest::read_mod_list(&prof).unwrap_or_default() {
                        let v = m.version.to_string();
                        let src_c = cache.join(&m.name).join(&v);
                        let dst_c = dst.join(&gname).join("cache").join(&m.name).join(&v);
                        if src_c.is_dir() && !dst_c.exists() {
                            let _ = fsutil::copy_folder(&src_c, &dst_c);
                        }
                    }
                }
            }
            let _ = tx.send(Msg::Toast(format!("Imported {n} profiles from r2modman")));
            let _ = tx.send(Msg::ProfilesChanged { game: sid, select: None });
        });
        self.toast("Copying r2modman profiles in the background…");
        cx.notify();
    }
}

// ====================================================================== the settings

impl Workspace {
    /// A switch for a layered setting at the shown scope.
    fn layered_switch(&self, id: &'static str, k: Key, cx: &mut Context<Self>) -> Switch {
        let level = self.set.scope;
        Switch::new(id).checked(self.value_at(level, k).0.as_bool()).on_click(cx.listener(move |this, c: &bool, _, cx| this.set_value(level, k, Value::Bool(*c), cx)))
    }

    fn entries(&mut self, cx: &mut Context<Self>) -> Vec<Entry> {
        let p = self.pal;
        let ws = cx.entity();
        let level = self.set.scope;
        let mut v: Vec<Entry> = vec![];
        let has_game = self.game.is_some();
        // ---------------- Game
        if let Some(g) = self.game.clone() {
            v.push(Entry { raw: true, ..Entry::new(Category::Game, Owner::Game, tr("Mod storage"), tr("Choose the drive for this game's profiles, mods and download cache."), self.render_storage_section(cx)) });
            let dir = self.game_dir();
            let platforms = g.platforms();
            let cur_platform = self.platform.clone();
            v.push(Entry::new(
                Category::Game,
                Owner::Game,
                tr("Game folder"),
                tr("Detected automatically. Change it only if the game is installed somewhere Kastrel cannot find."),
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(self.path_row(tr("Game folder"), dir.clone(), "br-game"))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(Button::new("set-game").small().ghost().label(tr("Change…")).on_click(cx.listener(|this, _, _, cx| this.pick_game_folder(cx))))
                            .when(self.game_settings.game_directory.is_some(), |d| {
                                d.child(Button::new("reset-game").small().ghost().label(tr("Use detected folder")).on_click(cx.listener(|this, _, _, cx| {
                                    this.game_settings.game_directory = None;
                                    this.save_game_settings();
                                    cx.notify()
                                })))
                            }),
                    ),
            ));
            v.push(Entry::new(
                Category::Game,
                Owner::Game,
                tr("Store / platform"),
                tr("Which store manages your game. This decides how the game is launched."),
                Button::new("platform").small().outline().label(kastrel_core::ecosystem::platform_label(&cur_platform)).icon(IconName::ChevronDown).dropdown_menu({
                    let ws = ws.clone();
                    move |menu, _, _| {
                        let mut menu = menu;
                        for pl in &platforms {
                            let ws = ws.clone();
                            let pl2 = pl.clone();
                            menu = menu.item(PopupMenuItem::new(format!("{}{}", kastrel_core::ecosystem::platform_label(pl), if pl == "steam-direct" { " (direct exe)" } else { "" })).checked(*pl == cur_platform).on_click(move |_, _, cx| {
                                ws.update(cx, |this, cx| {
                                    this.platform = pl2.clone();
                                    this.game_settings.last_selected_platform = Some(pl2.clone());
                                    this.save_game_settings();
                                    cx.notify()
                                })
                            }));
                        }
                        menu
                    }
                }),
            ));
            let modded = self.modded_args_string().unwrap_or_else(|| "(available after installing a mod loader)".into());
            let args = self.value_at(level, Key::LaunchParameters).0.as_text().to_string();
            v.push(Entry::new(
                Category::Game,
                Owner::Layered(Key::LaunchParameters),
                tr("Launch arguments"),
                format!("{} {}", tr("Custom arguments added when starting the game. Current:"), if args.is_empty() { tr("none") } else { &args }),
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().max_w(px(420.)).text_xs().text_color(p.dim).truncate().child(format!("Modded: {modded}")))
                    .child(Button::new("launch-args").small().ghost().icon(IconName::SquareTerminal).label(tr("Set launch arguments…")).on_click(cx.listener(move |_, _, window, cx| crate::dialogs::launch_args(cx.entity(), level, window, cx)))),
            ));
            let s = self.sync.get(&g.settings_identifier).cloned().unwrap_or_default();
            let status = if let Some(l) = &s.label {
                l.clone()
            } else if let Some(e) = &s.error {
                format!("Error refreshing the mod list: {}", e.message)
            } else if let Some(l) = self.packages() {
                format!("{} {} · {} {}", l.len(), tr("mods"), tr("last updated"), l.updated.map(|u| u.with_timezone(&chrono::Local).format("%d.%m.%Y %H:%M").to_string()).unwrap_or_else(|| "never".into()))
            } else {
                tr("No mod list available").into()
            };
            v.push(Entry::new(
                Category::Game,
                Owner::Game,
                tr("Online mod list"),
                format!("{} {status}", tr("Check for new mod releases, or clear the local copy.")),
                div()
                    .flex()
                    .gap_2()
                    .child(Button::new("ref-list").small().ghost().icon(IconName::RefreshCw).label(tr("Refresh")).loading(s.running).on_click(cx.listener(|this, _, _, cx| {
                        if let Some(g) = this.game.clone() {
                            this.start_sync(&g, true);
                        }
                        cx.notify()
                    })))
                    .child(Button::new("del-list").small().ghost().icon(IconName::Trash).label(tr("Delete copy")).disabled(s.running).on_click(cx.listener(|this, _, _, cx| {
                        if let Some(g) = this.game.clone() {
                            thunderstore::reset_local(&this.paths.package_db_dir(), &g.settings_identifier);
                            this.packages.remove(&g.settings_identifier);
                            this.start_sync(&g, true);
                        }
                        cx.notify()
                    }))),
            ));
            if self.platform.starts_with("steam") {
                v.push(Entry::new(
                    Category::Game,
                    Owner::Game,
                    tr("Reset installation"),
                    format!("{} ({})", tr("Fix problems caused by corrupted files or leftovers from manual modding. Deletes everything in the game folder and verifies the files through Steam."), g.steam_folder_name),
                    Button::new("reset-inst").small().danger().icon(IconName::RotateCw).label(tr("Reset installation…")).on_click(cx.listener(|_, _, window, cx| crate::dialogs::reset_installation(cx.entity(), window, cx))),
                ));
            }
        }
        // ---------------- Profile
        if has_game {
            let disabled = self.mods.iter().filter(|m| !m.enabled).count();
            let outdated = self.packages().map(|l| self.mods.iter().filter(|m| kastrel_core::deps::is_outdated(m, &l).is_some()).count()).unwrap_or(0);
            let is_default = self.profile == kastrel_core::profile::DEFAULT;
            let cur = self.profile.clone();
            v.push(Entry::new(
                Category::Profile,
                Owner::Profile,
                tr("Look of the profile"),
                tr("Emoji, icon and banner shown for this profile in the header and in lists."),
                div()
                    .flex()
                    .gap_2()
                    .child(Button::new("prof-look").small().ghost().icon(IconName::Palette).label(tr("Customise…")).on_click(cx.listener(|_, _, window, cx| crate::dialogs::profile_customize(cx.entity(), window, cx))))
                    .when(!is_default, |d| d.child(Button::new("prof-rename").small().ghost().icon(IconName::Pencil).label(tr("Rename…")).on_click(cx.listener(move |_, _, window, cx| crate::dialogs::profile_name(cx.entity(), Some(cur.clone()), window, cx)))))
                    .child(Button::new("prof-folder").small().ghost().icon(IconName::FolderOpen).tooltip(tr("Open folder")).on_click(cx.listener(|this, _, _, _| fsutil::open_path(&this.profile_dir())))),
            ));
            v.push(Entry::new(
                Category::Profile,
                Owner::Profile,
                tr("Export profile"),
                tr("Export your mod list and configs to share with friends, as a code or an .r2z file (compatible with r2modman)."),
                div()
                    .flex()
                    .gap_2()
                    .child(Button::new("exp-file").small().ghost().icon(IconName::File).label(tr("As a file…")).on_click(cx.listener(|this, _, _, cx| this.export_file(cx))))
                    .child(Button::new("exp-code").small().primary().icon(IconName::Share2).label(tr("As a code")).loading(self.set.exporting).on_click(cx.listener(|this, _, _, cx| this.export_code(cx)))),
            ));
            v.push(Entry::new(
                Category::Profile,
                Owner::Profile,
                tr("Change mod state"),
                match disabled {
                    0 => tr("All of your mods are currently enabled.").to_string(),
                    n if n == self.mods.len() => tr("All of your mods are currently disabled.").into(),
                    1 => "You have 1 mod disabled.".into(),
                    n => format!("You have {n} mods disabled."),
                },
                div()
                    .flex()
                    .gap_2()
                    .child(Button::new("en-all").small().ghost().label(tr("Enable all mods")).on_click(cx.listener(|this, _, _, cx| {
                        let n = this.mods.iter().map(|m| m.name.clone()).collect();
                        this.set_enabled(n, true, true);
                        this.navigate(Page::Installed, cx)
                    })))
                    .child(Button::new("dis-all").small().ghost().label(tr("Disable all mods")).on_click(cx.listener(|this, _, _, cx| {
                        let n = this.mods.iter().map(|m| m.name.clone()).collect();
                        this.set_enabled(n, false, true);
                        this.navigate(Page::Installed, cx)
                    }))),
            ));
            v.push(Entry::new(
                Category::Profile,
                Owner::Profile,
                tr("Update all mods"),
                match outdated {
                    0 => tr("All mods are up to date.").to_string(),
                    1 => "1 mod has an update available.".into(),
                    n => format!("{n} mods have an update available."),
                },
                Button::new("upd-all-s").small().primary().disabled(outdated == 0).label(tr("Update all mods")).on_click(cx.listener(|_, _, window, cx| crate::dialogs::update_all(cx.entity(), window, cx))),
            ));
            v.push(Entry::new(
                Category::Profile,
                Owner::Profile,
                tr("Import local mod"),
                tr("Install a mod offline from a .zip or .dll file. You can also drop files onto the window."),
                Button::new("imp-local-s").small().ghost().icon(IconName::Import).label(tr("Import local mod…")).on_click(cx.listener(|this, _, _, cx| this.pick_local_mod(cx))),
            ));
        }
        // ---------------- Mods & cache
        let ignore = self.value_at(level, Key::IgnoreCache).0.as_bool();
        let clean_label = if level == Level::App { tr("Clean all caches") } else { tr("Clean cache") };
        v.push(Entry::new(
            Category::Mods,
            Owner::Layered(Key::IgnoreCache),
            tr("Mod cache"),
            if ignore { tr("Disabled: ignores the cache and re-downloads each time (mods are still written to the cache).") } else { tr("Enabled: reusing cached downloads (recommended).") },
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(Switch::new("cache-sw").checked(!ignore).on_click(cx.listener(move |this, c: &bool, _, cx| this.set_value(level, Key::IgnoreCache, Value::Bool(!*c), cx))))
                .child(Button::new("clean-cache").small().ghost().icon(IconName::Trash).label(clean_label).tooltip(tr("Removes cached mods that aren't in any profile")).on_click(cx.listener(move |this, _, _, cx| {
                    // the app's settings clean every game, a game's or profile's its own
                    let folders: Vec<String> = if level == Level::App { this.games.iter().map(|e| e.game.internal_folder_name.clone()).collect() } else { vec![this.folder()] };
                    let paths = this.paths.clone();
                    let tx = this.tx.clone();
                    std::thread::spawn(move || {
                        let mut freed = 0;
                        for f in folders.iter().filter(|f| !f.is_empty()) {
                            match misc::clean_cache(&paths, f) {
                                Ok(b) => freed += b,
                                Err(e) => {
                                    let _ = tx.send(Msg::Error(e));
                                }
                            }
                        }
                        let _ = tx.send(Msg::Toast(format!("Cache cleaned, freed {}", fsutil::human_size(freed))));
                    });
                    cx.notify()
                }))),
        ));
        v.push(Entry::new(
            Category::Mods,
            Owner::App,
            tr("Preferred Thunderstore CDN"),
            format!("Switch the CDN until the app is restarted. This might bypass issues with downloading mods. Current: {}.", thunderstore::cdn_label()),
            Button::new("cdn").small().ghost().label(tr("Toggle preferred CDN")).on_click(cx.listener(|this, _, _, cx| {
                let h = thunderstore::toggle_cdn();
                this.toast(format!("Now using {h}"));
                cx.notify()
            })),
        ));
        // ---------------- Appearance
        let loc = self.settings.locale.clone();
        v.push(Entry::new(
            Category::Appearance,
            Owner::App,
            tr("Language"),
            tr("Language of the user interface."),
            Button::new("lang").small().outline().icon(IconName::Globe).label(crate::i18n::LOCALES.iter().find(|(c, _)| loc.starts_with(*c)).map(|(_, n)| *n).unwrap_or("English")).dropdown_menu({
                let ws = ws.clone();
                move |menu, _, _| {
                    let mut menu = menu;
                    for (code, name) in crate::i18n::LOCALES {
                        let ws = ws.clone();
                        menu = menu.item(PopupMenuItem::new(format!("{name} ({code})")).checked(loc.starts_with(*code)).on_click(move |_, _, cx| {
                            ws.update(cx, |this, cx| {
                                this.settings.locale = code.to_string();
                                crate::i18n::set_locale(code);
                                this.save_settings();
                                cx.notify()
                            })
                        }));
                    }
                    menu
                }
            }),
        ));
        let dark = self.value_at(level, Key::DarkTheme).0.as_bool();
        v.push(Entry::new(
            Category::Appearance,
            Owner::Layered(Key::DarkTheme),
            tr("Theme"),
            tr("Choose between a light or dark appearance."),
            div()
                .flex()
                .gap_1()
                .child(Button::new("th-dark").small().when(dark, |b| b.primary()).when(!dark, |b| b.ghost()).icon(IconName::Moon).label(tr("Dark")).on_click(cx.listener(move |this, _, _, cx| this.set_value(level, Key::DarkTheme, Value::Bool(true), cx))))
                .child(Button::new("th-light").small().when(!dark, |b| b.primary()).when(dark, |b| b.ghost()).icon(IconName::Sun).label(tr("Light")).on_click(cx.listener(move |this, _, _, cx| this.set_value(level, Key::DarkTheme, Value::Bool(false), cx)))),
        ));
        let accent = self.value_at(level, Key::Accent).0.as_text().to_string();
        v.push(Entry::new(
            Category::Appearance,
            Owner::Layered(Key::Accent),
            tr("Accent colour"),
            tr("Colour used for highlights and buttons."),
            div().flex().gap_2().children(["green", "blue", "purple", "teal", "orange", "pink"].into_iter().map(|a| {
                let (r, g, b) = crate::theme::accent_color(a);
                let sel = accent == a;
                pressable(SharedString::from(format!("acc-{a}")))
                    .size(px(24.))
                    .rounded_full()
                    .cursor_pointer()
                    .bg(rgb(((r as u32) << 16) | ((g as u32) << 8) | b as u32))
                    .when(sel, |d| d.border_2().border_color(p.text))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_value(level, Key::Accent, Value::Text(a.to_string()), cx)))
            })),
        ));
        v.push(Entry::new(Category::Appearance, Owner::Layered(Key::Transparency), tr("Transparency"), tr("Use the translucent Windows acrylic backdrop."), self.layered_switch("tr-sw", Key::Transparency, cx)));
        v.push(Entry::new(Category::Appearance, Owner::Layered(Key::ExpandedCards), tr("Expand cards by default"), tr("Show installed mod cards fully expanded rather than collapsed."), self.layered_switch("exp-sw", Key::ExpandedCards, cx)));
        v.push(Entry::new(Category::Appearance, Owner::Layered(Key::FunkyMode), tr("Enable funky mode"), tr("It's funky mode."), self.layered_switch("funky-sw", Key::FunkyMode, cx)));
        // ---------------- Behaviour
        let auto_update = self.settings.check_updates;
        let release_build = self.update_repo.is_some();
        let checking = matches!(self.update, UpdateState::Checking);
        v.push(Entry::new(
            Category::Behaviour,
            Owner::App,
            tr("Updates"),
            if release_build {
                format!("{} v{}. {}", tr("Installed version:"), kastrel_core::APP_VERSION, tr("Kastrel looks for a new release once a day and asks before installing it."))
            } else {
                format!("{} v{}. {}", tr("Installed version:"), kastrel_core::APP_VERSION, tr("This copy was built locally and does not update itself."))
            },
            div().flex().items_center().gap_3().when(release_build, |d| {
                d.child(Switch::new("upd-sw").checked(auto_update).label(tr("Automatically")).on_click(cx.listener(|this, c: &bool, _, cx| {
                    this.settings.check_updates = *c;
                    this.save_settings();
                    cx.notify()
                })))
                .child(Button::new("upd-check").small().ghost().icon(IconName::RefreshCw).label(tr("Check now")).loading(checking).on_click(cx.listener(|this, _, _, cx| {
                    this.check_for_update(true);
                    cx.notify()
                })))
            }),
        ));
        v.push(Entry::new(
            Category::Behaviour,
            Owner::Layered(Key::TrayWhilePlaying),
            tr("Minimise to tray while playing"),
            tr("Hide Kastrel in the system tray while the game runs and reopen it automatically when the game closes."),
            self.layered_switch("tray-sw", Key::TrayWhilePlaying, cx),
        ));
        let registered = self.proto_registered;
        v.push(Entry::new(
            Category::Behaviour,
            Owner::App,
            "\"Install with Mod Manager\" links",
            if registered { "Kastrel handles ror2mm:// links from thunderstore.io." } else { "Another app (e.g. r2modman) currently handles ror2mm:// links." },
            Button::new("reg-proto").small().when(registered, |b| b.ghost()).when(!registered, |b| b.primary()).label(if registered { tr("Registered ✓") } else { tr("Make Kastrel the handler") }).on_click(cx.listener(|this, _, _, cx| {
                if let Ok(exe) = std::env::current_exe() {
                    match kastrel_core::protocol::register(&exe) {
                        Ok(()) => {
                            this.proto_registered = true;
                            this.toast(tr("Kastrel now handles Thunderstore install links"))
                        }
                        Err(e) => this.error(Error::new(tr("Failed to register the link handler"), e.to_string())),
                    }
                }
                cx.notify()
            })),
        ));
        // ---------------- Data
        let root = self.paths.root.clone();
        let r2 = kastrel_core::paths::Paths::r2modman_dir();
        let r2_exists = r2.exists();
        v.push(Entry::new(
            Category::Data,
            Owner::App,
            tr("Data and profile folders"),
            tr("Where mods, profiles and the download cache are stored. Changing the folder does not move existing profiles."),
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(self.path_row(tr("Data folder"), Some(root.clone()), "br-data"))
                .when(has_game, |d| d.child(self.path_row(tr("Profile folder"), Some(self.profile_dir()), "br-prof")))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(Button::new("set-data").small().ghost().label(tr("Change…")).on_click(cx.listener(|this, _, _, cx| this.pick_data_folder(cx))))
                        .when(!self.settings.data_directory.is_empty(), |d| {
                            d.child(Button::new("def-data").small().ghost().label(tr("Use default")).on_click(cx.listener(|this, _, _, cx| {
                                let def = this.paths.app_dir.join("data");
                                this.set_data_folder(def, cx)
                            })))
                        }),
                ),
        ));
        v.push(Entry::new(
            Category::Data,
            Owner::App,
            tr("Steam folder"),
            tr("The folder containing steam.exe. Found automatically via the registry."),
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(self.path_row(tr("Steam folder"), self.installed.steam_dir.clone(), "br-steam"))
                .child(Button::new("set-steam").small().ghost().label(tr("Change…")).on_click(cx.listener(|this, _, _, cx| this.pick_steam_folder(cx)))),
        ));
        if r2_exists {
            let using_r2 = root == r2;
            v.push(Entry::new(
                Category::Data,
                Owner::App,
                tr("r2modman profiles"),
                "Copy your existing r2modman profiles into Kastrel, or use r2modman's data folder directly (both apps then share profiles).",
                div()
                    .flex()
                    .gap_2()
                    .child(Button::new("imp-r2").small().primary().icon(IconName::Import).label(tr("Copy r2modman profiles")).disabled(using_r2).on_click(cx.listener(|this, _, _, cx| this.import_r2modman(cx))))
                    .child(Button::new("use-r2").small().ghost().label(if using_r2 { tr("Using r2modman folder") } else { tr("Use r2modman folder") }).disabled(using_r2).on_click(cx.listener(move |this, _, _, cx| {
                        let r2 = kastrel_core::paths::Paths::r2modman_dir();
                        this.set_data_folder(r2, cx)
                    }))),
            ));
        }
        // ---------------- Debugging
        if let Some(g) = self.game.clone() {
            v.push(Entry::new(
                Category::Debugging,
                Owner::Profile,
                tr("Copy log to clipboard"),
                tr("Copy the contents of the mod loader log file, formatted for Discord."),
                Button::new("copy-log").small().ghost().icon(IconName::Copy).label(tr("Copy log")).on_click(cx.listener(move |this, _, _, cx| {
                    match misc::log_for_clipboard(&g.package_loader, &this.profile_dir()) {
                        Ok(t) => {
                            cx.write_to_clipboard(ClipboardItem::new_string(t));
                            this.toast(tr("Log copied to clipboard"))
                        }
                        Err(e) => this.error(e),
                    }
                    cx.notify()
                })),
            ));
            let g2 = self.game.clone().unwrap();
            v.push(Entry::new(
                Category::Debugging,
                Owner::Game,
                tr("Copy troubleshooting info"),
                tr("Copy settings and other information to your clipboard, formatted for Discord. Share this when requesting support."),
                Button::new("copy-ts").small().ghost().icon(IconName::Copy).label(tr("Copy troubleshooting info")).on_click(cx.listener(move |this, _, _, cx| {
                    let l = this.packages();
                    let t = misc::troubleshooting(
                        &g2,
                        &this.platform,
                        this.installed.steam_dir.as_deref(),
                        this.game_dir().as_deref(),
                        &this.profile_dir(),
                        &this.eff().launch_parameters,
                        l.as_ref().map(|l| l.len()).unwrap_or(0),
                        l.as_ref().and_then(|l| l.updated).map(|u| u.to_rfc2822()),
                    );
                    cx.write_to_clipboard(ClipboardItem::new_string(t));
                    this.toast(tr("Troubleshooting info copied"));
                    cx.notify()
                })),
            ));
            v.push(Entry::new(
                Category::Debugging,
                Owner::Profile,
                tr("Show dependency strings"),
                format!("List installed mods with their version strings, as used in a manifest.json. {} mod(s).", self.mods.len()),
                Button::new("dep-str").small().ghost().icon(IconName::ScrollText).label(tr("Show dependency strings")).on_click(cx.listener(|_, _, window, cx| crate::dialogs::dependency_strings(cx.entity(), window, cx))),
            ));
        }
        v.push(Entry::new(
            Category::Debugging,
            Owner::App,
            tr("App folder"),
            tr("Open Kastrel's own folder (settings, cached mod lists, images)."),
            Button::new("app-dir").small().ghost().icon(IconName::FolderOpen).label(tr("Open app folder")).on_click(cx.listener(|this, _, _, _| fsutil::open_path(&this.paths.app_dir))),
        ));
        v.extend(self.archipelago_entries(cx));
        v
    }

    /// Where a layered setting's value comes from, and the way back to the level above.
    fn origin_badge(&self, k: Key, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.pal;
        let level = self.set.scope;
        if level == Level::App || (level == Level::Game && k == Key::LaunchParameters) {
            return None;
        }
        let (_, from) = self.value_at(level, k);
        if from != level {
            let text = match from {
                Level::App => tr("As the app"),
                _ => tr("As the game"),
            };
            return Some(div().px_1p5().rounded(px(6.)).bg(p.surface_active).text_xs().text_color(p.dim).whitespace_nowrap().child(text).into_any_element());
        }
        let above = if level == Level::Profile && (k == Key::LaunchParameters || self.game_settings.get(k).is_some()) { tr("Use the game's setting") } else { tr("Use the app's setting") };
        let id = SharedString::from(format!("reset-{k:?}"));
        Some(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(div().px_1p5().rounded(px(6.)).bg(p.accent_soft).text_xs().text_color(p.accent).whitespace_nowrap().child(if level == Level::Game { tr("Set for this game") } else { tr("Set for this profile") }))
                .child(Button::new(id).xsmall().ghost().icon(IconName::Undo2).tooltip(above).on_click(cx.listener(move |this, _, _, cx| this.reset_value(level, k, cx))))
                .into_any_element(),
        )
    }

    fn entry_cards(&mut self, entries: Vec<Entry>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.pal;
        let scope = self.set.scope;
        let mut cards: Vec<AnyElement> = vec![];
        let mut last: Option<Category> = None;
        let mut sorted: Vec<(Entry, Shown)> = entries.into_iter().map(|e| {
            let s = e.owner.shown(scope);
            (e, s)
        }).collect();
        // by group (a profile's own group first in its settings); inside a group what is changed elsewhere comes last
        let order = |c: Category| if scope == Level::Profile && c == Category::Profile { 0 } else { Category::ORDER.iter().position(|o| *o == c).unwrap_or(0) + 1 };
        sorted.sort_by_key(|(e, s)| (order(e.cat), matches!(s, Shown::Elsewhere(_))));
        for (e, shown) in sorted {
            if last != Some(e.cat) {
                cards.push(div().pt_3().flex().items_center().gap_2().child(icon(e.cat.icon()).size_3p5().text_color(p.dim)).child(section_label(&p, e.cat.label())).into_any_element());
                last = Some(e.cat);
            }
            match shown {
                Shown::Hidden => {}
                Shown::Editable if e.raw => cards.push(e.control),
                Shown::Editable => {
                    let badge = match e.owner {
                        Owner::Layered(k) => self.origin_badge(k, cx),
                        _ => None,
                    };
                    cards.push(
                        card(&p)
                            .p_4()
                            .flex()
                            .items_center()
                            .gap_6()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(div().flex().items_center().gap_2().child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(e.title)).children(badge))
                                    .child(div().text_xs().text_color(p.muted).child(e.desc)),
                            )
                            .child(div().flex_shrink_0().max_w(px(460.)).child(e.control))
                            .into_any_element(),
                    );
                }
                Shown::Elsewhere(owner) => {
                    let (tag_text, go_text) = match owner {
                        Level::App => (tr("For all games"), tr("Change in the app's settings")),
                        _ => (tr("For the whole game"), tr("Change in the game's settings")),
                    };
                    let id = SharedString::from(format!("go-{}", e.title));
                    cards.push(
                        card(&p)
                            .px_4()
                            .py_3()
                            .flex()
                            .items_center()
                            .gap_6()
                            .opacity(0.72)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .child(div().flex().items_center().gap_2().child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(e.title)).child(div().px_1p5().rounded(px(6.)).bg(p.surface_active).text_xs().text_color(p.dim).whitespace_nowrap().child(tag_text)))
                                    .child(div().text_xs().text_color(p.dim).truncate().child(e.desc)),
                            )
                            .child(Button::new(id).small().ghost().icon(IconName::ArrowRight).label(go_text).on_click(cx.listener(move |this, _, _, cx| {
                                this.set.scope = owner;
                                cx.notify()
                            })))
                            .into_any_element(),
                    );
                }
            }
        }
        cards
    }

    /// Title and explanation above the settings, with the picker of whose settings they are.
    fn render_settings_header(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal;
        let scope = self.set.scope;
        let game_name = self.game.as_ref().map(|g| g.display_name.clone()).unwrap_or_default();
        let (title, text) = match scope {
            Level::App => (tr("Settings").to_string(), tr("Settings for Kastrel and every game. A game, or a single profile of a game, can choose differently: pick it at the top right.").to_string()),
            Level::Game => (game_name.clone(), tr("Settings of this game and all its profiles. Whatever is not chosen here follows the app's settings.").to_string()),
            Level::Profile => (format!("{game_name} · {}", self.profile), tr("Settings of this profile only. Whatever is not chosen here follows the game's settings, and those the app's.").to_string()),
        };
        let changed = match scope {
            Level::App => 0,
            Level::Game => self.game_settings.overrides.count(),
            Level::Profile => self.profile_overrides.count(),
        };
        let picker = self.render_scope_picker(cx);
        // title and picker share a row; the text below runs the whole width, like the
        // search field and the cards, so all of them end at the same right edge
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().flex().items_center().gap_6().child(div().flex_1().min_w_0().text_2xl().font_weight(FontWeight::BOLD).truncate().child(title)).child(div().flex_shrink_0().child(picker)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_sm().text_color(p.muted).child(text))
                    .when(changed > 0, |d| {
                        d.child(
                            div()
                                .pt_1()
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_xs()
                                .text_color(p.accent)
                                .child(format!("{} {}", plural(changed, "setting"), if scope == Level::Game { tr("chosen for this game") } else { tr("chosen for this profile") }))
                                .child(Button::new("reset-level").xsmall().ghost().icon(IconName::Undo2).label(tr("Reset all")).on_click(cx.listener(move |_, _, window, cx| {
                                    let ws = cx.entity();
                                    crate::dialogs::confirm(
                                        window,
                                        cx,
                                        tr("Reset these settings?").to_string(),
                                        format!("{} {}", plural(changed, "setting"), tr("go back to following the settings above. Folders, storage and the profile's mods are not touched.")),
                                        tr("Reset"),
                                        false,
                                        move |_, cx| ws.update(cx, |this, cx| this.reset_level(scope, cx)),
                                    );
                                }))),
                        )
                    }),
            )
            .into_any_element()
    }

    pub fn render_settings(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        if self.game.is_none() {
            self.set.scope = Level::App;
        }
        let scope = self.set.scope;
        let q = self.set.search.read(cx).value().to_string();
        let keys = thunderstore::search_keys(&q);
        if !self.set.category.offered(scope) {
            self.set.category = Category::Overview;
        }
        let cat = self.set.category;
        let header = self.render_settings_header(cx);
        let entries: Vec<Entry> = self
            .entries(cx)
            .into_iter()
            .filter(|e| e.owner.shown(scope) != Shown::Hidden)
            // a search looks through everything; otherwise the page shows its group(s)
            .filter(|e| {
                !keys.is_empty()
                    || match cat {
                        Category::Overview => !e.cat.is_archipelago(),
                        c => e.cat.nav() == c,
                    }
            })
            .filter(|e| {
                let hay = format!("{} {} {} {}", e.title, e.desc, e.cat.label(), e.cat.nav().label()).to_lowercase();
                keys.iter().all(|k| hay.contains(k.as_str()))
            })
            .collect();
        let mut cards = self.entry_cards(entries, cx);
        if cat == Category::Archipelago && keys.is_empty() {
            cards.insert(
                0,
                banner(&p, p.info, IconName::Globe)
                    .child(div().flex_1().min_w_0().whitespace_normal().child(tr("Archipelago links your game with other players in a multiworld room. How the companion shows up can differ per game or profile; the room itself is set for each profile.")))
                    .into_any_element(),
            );
        }
        let nav_item = |c: Category, cx: &mut Context<Self>| {
            let active = c == cat && keys.is_empty();
            pressable(SharedString::from(format!("cat-{c:?}")))
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .h(px(34.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_sm()
                .when(active, |d| d.bg(p.accent_soft).font_weight(FontWeight::SEMIBOLD))
                .when(!active, |d| d.text_color(p.muted).hover(|s| s.bg(p.surface_hover)))
                .child(icon(c.icon()).size_4().text_color(if active { p.accent } else { p.muted }))
                .child(c.label())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.set.category = c;
                    this.set.search.update(cx, |s, cx| s.set_value("", window, cx));
                    cx.notify()
                }))
        };
        let general: Vec<AnyElement> = [Category::Overview, Category::Game, Category::Profile, Category::Appearance, Category::Mods, Category::Behaviour, Category::Data, Category::Debugging]
            .into_iter()
            .filter(|c| c.offered(scope))
            .map(|c| nav_item(c, cx).into_any_element())
            .collect();
        div()
            .size_full()
            .flex()
            .child(
                div()
                    .w(px(210.))
                    .h_full()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .border_r_1()
                    .border_color(p.border)
                    .child(div().px_3().pb_1().child(section_label(&p, tr("General"))))
                    .children(general)
                    // Archipelago is a section of its own
                    .child(div().mx_3().my_3().h(px(1.)).bg(p.border))
                    .child(div().px_3().pb_1().child(section_label(&p, tr("Integrations"))))
                    .child(nav_item(Category::Archipelago, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(div().px_8().pt_5().pb_3().flex().flex_col().gap_4().child(header).child(div().w_full().child(Input::new(&self.set.search).cleanable(true).prefix(icon(IconName::Search).size_4().text_color(p.dim)))))
                    .child(
                        div()
                            .id("set-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .px_8()
                            .pb_8()
                            .child(div().w_full().flex().flex_col().gap_2().children(if cards.is_empty() {
                                vec![empty_state(&p, IconName::SearchX, tr("No settings found"), tr("Try a different search term.")).into_any_element()]
                            } else {
                                cards
                            })),
                    ),
            )
    }
}

#[cfg(test)]
#[path = "../tests/settings.rs"]
mod tests;
