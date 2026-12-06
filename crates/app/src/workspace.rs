//! Root view: owns all state, background message pump, navigation and the window shell.
use crate::i18n::tr;
use crate::images::Images;
use crate::pages::{browse::BrowseState, configs::ConfigState, installed::InstalledState, settings::SettingsState};
use crate::state::*;
use crate::theme::{self, Palette};
use crate::tray::{Tray, TrayAction};
use crate::widgets::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{Sizable, TitleBar, WindowExt};
use gpui_kit::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::component::Disableable as _;
use kastrel_core::deps::{self, Combo, InstallMode};
use kastrel_core::detect::Installed;
use kastrel_core::ecosystem::{Ecosystem, Game};
use kastrel_core::install::Ctx;
use kastrel_core::launch::Mode;
use kastrel_core::manifest::{read_mod_list, InstalledMod};
use kastrel_core::paths::Paths;
use kastrel_core::settings::{Effective, GameSettings, GlobalSettings, Key, Level, Overrides, Value};
use kastrel_core::thunderstore::PackageList;
use kastrel_core::{profile, thunderstore, Error};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

const SIDEBAR_W: f32 = 272.;
const SIDEBAR_RAIL: f32 = 68.;
const SIDEBAR_ANIM_SECS: f32 = 0.24;
/// How long the games search takes to open out of its icon (and fold back).
const SEARCH_ANIM_SECS: f32 = 0.22;

actions!(
    kastrel,
    [Undo, Redo, GoBack, GoForward, SelectAll, DeleteSelected, ToggleSelected, Refresh, FocusSearch, Escape, OpenSettings, ToggleSidebar]
);

/// A key binding written the way every system reads it: `secondary-` is ⌘ on macOS and Ctrl
/// elsewhere (`KeyBinding::new` would take it literally).
pub fn key<A: Action>(keys: &str, action: A, context: &str, cx: &App) -> KeyBinding {
    let predicate = KeyBindingContextPredicate::parse(context).ok().map(Into::into);
    KeyBinding::load(keys, Box::new(action), predicate, false, None, cx).unwrap_or_else(|e| panic!("key binding {keys}: {e:?}"))
}

pub fn bind_keys(cx: &mut App) {
    let mut keys = vec![
        key("secondary-z", Undo, "Workspace", cx),
        key("secondary-y", Redo, "Workspace", cx),
        key("secondary-shift-z", Redo, "Workspace", cx),
        key("alt-left", GoBack, "Workspace", cx),
        key("alt-right", GoForward, "Workspace", cx),
        key("secondary-f", FocusSearch, "Workspace", cx),
        key("f5", Refresh, "Workspace", cx),
        key("secondary-,", OpenSettings, "Workspace", cx),
        key("secondary-b", ToggleSidebar, "Workspace", cx),
        key("secondary-a", SelectAll, "ModList", cx),
        key("delete", DeleteSelected, "ModList", cx),
        key("space", ToggleSelected, "ModList", cx),
        key("escape", Escape, "ModList", cx),
    ];
    // and what Mac users press for the same: back and forward like Finder and Safari, reload,
    // and deleting with ⌘⌫ (their keyboards have no Delete key)
    if cx.platform_info().is_mac() {
        keys.extend([
            key("cmd-[", GoBack, "Workspace", cx),
            key("cmd-]", GoForward, "Workspace", cx),
            key("cmd-r", Refresh, "Workspace", cx),
            key("cmd-backspace", DeleteSelected, "ModList", cx),
        ]);
    }
    cx.bind_keys(keys);
}

#[derive(Clone)]
pub struct GameEntry {
    pub game: Arc<Game>,
    pub platform: String,
    pub detected: bool,
}

#[derive(Default, Clone)]
pub struct SyncInfo {
    pub running: bool,
    pub label: Option<String>,
    pub error: Option<Error>,
    pub loading_local: bool,
}

pub struct RunningGame {
    pub game: Arc<Game>,
    pub started: Instant,
    pub seen: bool,
    pub hidden: bool,
    pub last_check: Instant,
    /// The note about the overlay key was shown (or is not due) for this start of the game.
    pub hinted: bool,
    /// The profile it was started with, for its time played.
    pub profile: String,
    pub profile_dir: PathBuf,
    /// Time played that is not written down yet, and when the game was last seen running.
    pub played: Duration,
    pub last_alive: Option<Instant>,
    /// Keeps Kastrel's connection to the room up while an Archipelago game runs (see
    /// [`Workspace::ap_watch_while_playing`]).
    pub _ap_watch: Option<kastrel_core::archipelago::proxy::Watch>,
}

pub struct Workspace {
    pub focus: FocusHandle,
    pub list_focus: FocusHandle,
    pub paths: Paths,
    pub eco: Arc<Ecosystem>,
    pub settings: GlobalSettings,
    pub installed: Arc<Installed>,
    pub games: Vec<GameEntry>,
    pub game: Option<Arc<Game>>,
    pub game_settings: GameSettings,
    /// Settings the current profile chose differently from its game and the app.
    pub profile_overrides: Overrides,
    /// Theme, accent and transparency the palette was last built from.
    look: (bool, String, bool),
    /// The window's backdrop has to follow a changed theme or transparency.
    backdrop_dirty: bool,
    pub platform: String,
    pub profiles: Vec<String>,
    pub profile: String,
    pub mods: Vec<InstalledMod>,
    pub packages: HashMap<String, Arc<PackageList>>,
    pub sync: HashMap<String, SyncInfo>,
    pub jobs: Vec<Job>,
    pub next_job: usize,
    pub history: History,
    pub undo: Vec<UndoAction>,
    pub redo: Vec<UndoAction>,
    pub tx: Sender<Msg>,
    rx: Receiver<Msg>,
    pub worker: Worker,
    pub images: Images,
    pub pal: Palette,
    pub hwnd: Option<isize>,
    pub running: Option<RunningGame>,
    pub tray: Option<Tray>,
    pub sys: sysinfo::System,
    /// The processes of a game that are running (the process list of the machine; tests
    /// hand in their own).
    pub game_pids: fn(&Game, &mut sysinfo::System) -> Vec<u32>,
    pub launch_mode: Mode,
    pub cdn: Option<String>,
    pub last_sync: Instant,
    pub inst: InstalledState,
    pub browse: BrowseState,
    pub cfg: ConfigState,
    pub set: SettingsState,
    pub update: UpdateState,
    /// The repository releases come from (`owner/name`); none for a local build, which never
    /// updates itself.
    pub update_repo: Option<&'static str>,
    pub home_search: Entity<InputState>,
    /// Search over the games in the sidebar; it opens out of its icon.
    pub games_search: Entity<InputState>,
    pub games_search_open: bool,
    pub games_search_anim: Option<(f32, Instant)>,
    pub(crate) pending_errors: Vec<Error>,
    pub(crate) pending_toasts: Vec<String>,
    /// Toasts with a button that opens a profile: (text, game, profile).
    pending_profile_toasts: Vec<(String, String, String)>,
    pending_args: Vec<String>,
    pub show_all_games: bool,
    pub profile_counts: HashMap<String, usize>,
    /// Time played per profile of the current game, in seconds.
    pub playtimes: HashMap<String, u64>,
    inbox_tick: u32,
    pub proto_registered: bool,
    offered_r2: bool,
    bounds_dirty: bool,
    last_title: String,
    pub bundled_ids: std::collections::HashSet<String>,
    pub drives: Vec<kastrel_core::misc::DriveInfo>,
    pub usage: HashMap<String, kastrel_core::misc::StorageUsage>,
    pub moving: Option<(u64, u64)>,
    storage_dirty: bool,
    storage_last: Instant,
    pub hero_scroll: ScrollHandle,
    /// Snapping hero: target state + animation start (progress value it started from, when).
    pub hero_collapsed: bool,
    pub hero_anim: Option<(f32, Instant)>,
    /// Widths of the hero's profile row and of its profile button, as last laid out.
    pub hero_row_w: std::rc::Rc<std::cell::Cell<f32>>,
    pub hero_switch_w: std::rc::Rc<std::cell::Cell<f32>>,
    pub sidebar_anim: Option<(f32, Instant)>,
    pub meta: kastrel_core::profile::ProfileMeta,
    pub metas: HashMap<String, kastrel_core::profile::ProfileMeta>,
    /// Archipelago settings of the current profile.
    pub ap: kastrel_core::archipelago::ApProfile,
    pub ap_check: crate::archipelago::ApCheck,
    /// What of the Archipelago settings goes along when the profile is shared.
    pub ap_share: crate::archipelago::ShareOptions,
    /// Address typed in the Archipelago dialog that is checked once typing pauses.
    pub ap_autocheck: Option<(Instant, String, String, String)>,
    /// Companion mods of Archipelago Connect being installed right now, so they are not queued twice.
    pub ap_installing: std::collections::HashSet<String>,
    pub companion: Option<AnyWindowHandle>,
    /// Local proxy the game of the current Archipelago profile connects through.
    pub proxy: Option<kastrel_core::archipelago::proxy::Proxy>,
    /// The key that calls up the overlay, while it is registered.
    pub overlay_key: Option<crate::platform_win::Hotkey>,
    /// Why the overlay key could not be registered.
    pub overlay_key_error: Option<String>,
    /// The settings are waiting for a new key combination to be pressed, for the app, the
    /// game or the profile.
    pub overlay_key_recording: Option<Level>,
    pub overlay_key_focus: FocusHandle,
    /// The DeathLink note showing right now, and the deaths already noted (whose proxy, count).
    pub death_note: Option<AnyWindowHandle>,
    pub deaths_seen: (Option<kastrel_core::archipelago::client::Feed>, usize),
    /// The overlay over the game, and the room it shows.
    pub overlay: Option<(AnyWindowHandle, Entity<crate::companion::Companion>, kastrel_core::archipelago::client::Target)>,
    /// Redraw the whole window (open dialogs included) on the next frame.
    pub needs_refresh: bool,
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, args: Vec<String>) -> Self {
        let app_dir = Paths::default_app_dir();
        let settings = GlobalSettings::load(&app_dir);
        let installed = Installed::scan(settings.steam_directory.as_deref(), false);
        Self::boot(app_dir, installed, window, cx, args)
    }

    /// The window over the app folder `app_dir`, with the games `installed` found on the machine.
    pub fn boot(app_dir: PathBuf, installed: Installed, window: &mut Window, cx: &mut Context<Self>, args: Vec<String>) -> Self {
        let settings = GlobalSettings::load(&app_dir);
        let root = if settings.data_directory.is_empty() {
            app_dir.join("data")
        } else {
            PathBuf::from(&settings.data_directory)
        };
        let mut paths = Paths::new(root, app_dir);
        paths.game_roots = settings.game_storage.iter().map(|(k, v)| (k.clone(), PathBuf::from(v))).collect();
        let eco = Arc::new(kastrel_core::ecosystem::load_cached(&paths.ecosystem_cache()));
        let installed = Arc::new(installed);
        let pal = Palette::new(settings.dark_theme, &settings.accent, settings.transparency);
        theme::apply(&pal, cx);
        let (tx, rx) = channel();
        let home_search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search all supported games…")));
        cx.subscribe(&home_search, |_, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let games_search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search games…")));
        cx.subscribe_in(&games_search, window, |this: &mut Self, input, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => cx.notify(),
            // leaving the empty field folds the search back into its icon
            InputEvent::Blur if input.read(cx).value().trim().is_empty() => this.close_games_search(window, cx),
            // Enter opens the first game found
            InputEvent::PressEnter { .. } => {
                if let Some(i) = this.visible_games(cx).first().copied() {
                    this.select_game(i, cx);
                }
            }
            _ => {}
        })
        .detach();
        let images = Images::new(paths.image_cache());
        let overlay_key_focus = cx.focus_handle();
        // clicked elsewhere while the settings waited for the key: keep the old one
        cx.on_blur(&overlay_key_focus, window, |this: &mut Self, _, cx| {
            if this.overlay_key_recording.take().is_some() {
                this.register_overlay_key();
                cx.notify();
            }
        })
        .detach();
        let look = (settings.dark_theme, settings.accent.clone(), settings.transparency);
        let mut ws = Self {
            focus: cx.focus_handle(),
            list_focus: cx.focus_handle(),
            paths,
            eco,
            settings,
            installed,
            games: vec![],
            game: None,
            game_settings: GameSettings::default(),
            profile_overrides: Overrides::default(),
            look,
            backdrop_dirty: false,
            platform: String::new(),
            profiles: vec![],
            profile: profile::DEFAULT.into(),
            mods: vec![],
            packages: HashMap::new(),
            sync: HashMap::new(),
            jobs: vec![],
            next_job: 1,
            history: History::default(),
            undo: vec![],
            redo: vec![],
            tx,
            rx,
            worker: Worker::new(),
            images,
            pal,
            hwnd: None,
            running: None,
            tray: None,
            sys: sysinfo::System::new(),
            game_pids: kastrel_core::launch::running_game_pids,
            launch_mode: Mode::Modded,
            cdn: None,
            last_sync: Instant::now(),
            inst: InstalledState::new(window, cx),
            browse: BrowseState::new(window, cx),
            cfg: ConfigState::new(window, cx),
            set: SettingsState::new(window, cx),
            update: UpdateState::Idle,
            update_repo: kastrel_core::update::repo(),
            home_search,
            games_search,
            games_search_open: false,
            games_search_anim: None,
            pending_errors: vec![],
            pending_toasts: vec![],
            pending_profile_toasts: vec![],
            pending_args: args,
            show_all_games: false,
            profile_counts: HashMap::new(),
            playtimes: HashMap::new(),
            inbox_tick: 0,
            proto_registered: false,
            offered_r2: false,
            bounds_dirty: false,
            last_title: String::new(),
            bundled_ids: Ecosystem::bundled().games.iter().map(|g| g.settings_identifier.clone()).collect(),
            drives: vec![],
            usage: HashMap::new(),
            moving: None,
            storage_dirty: false,
            storage_last: Instant::now(),
            hero_scroll: ScrollHandle::new(),
            hero_collapsed: false,
            hero_anim: None,
            hero_row_w: Default::default(),
            hero_switch_w: Default::default(),
            sidebar_anim: None,
            meta: Default::default(),
            metas: HashMap::new(),
            ap: Default::default(),
            ap_check: Default::default(),
            ap_share: Default::default(),
            ap_autocheck: None,
            ap_installing: Default::default(),
            companion: None,
            proxy: None,
            overlay_key: None,
            overlay_key_error: None,
            overlay_key_recording: None,
            overlay_key_focus,
            overlay: None,
            death_note: None,
            deaths_seen: (None, 0),
            needs_refresh: false,
        };
        cx.observe_window_bounds(window, |this, window, _| {
            match window.window_bounds() {
                WindowBounds::Windowed(b) => {
                    this.settings.window_width = f32::from(b.size.width);
                    this.settings.window_height = f32::from(b.size.height);
                    this.settings.window_maximized = false;
                }
                WindowBounds::Maximized(_) | WindowBounds::Fullscreen(_) => this.settings.window_maximized = true,
            }
            this.bounds_dirty = true;
        })
        .detach();
        ws.hwnd = crate::platform_win::hwnd(window).map(|h| h as isize);
        // the window starts with the app's look; the last game or profile may have its own
        ws.backdrop_dirty = true;
        ws.check_updates_if_due();
        ws.rebuild_games();
        // start-up page: last game if known
        let last = ws.settings.last_selected_game.clone();
        let start = last.and_then(|sid| ws.games.iter().position(|g| g.game.settings_identifier == sid));
        match start {
            Some(i) => ws.select_game(i, cx),
            None if ws.games.len() == 1 => ws.select_game(0, cx),
            None => ws.navigate(Page::Home, cx),
        }
        ws.start_background(cx);
        // the window's keys (Ctrl+Z, Ctrl+F, F5, …) work from the start, not only after a click
        window.focus(&ws.focus, cx);
        #[cfg(debug_assertions)]
        if let Some(scene) = crate::dev::scene() {
            ws.apply_scene(&scene, window, cx);
        }
        ws
    }

    // ------------------------------------------------------------------ background

    fn start_background(&mut self, cx: &mut Context<Self>) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let cdn = thunderstore::check_cdn().ok();
            let _ = tx.send(Msg::Cdn(cdn));
            thunderstore::refresh_exclusions();
        });
        // Archipelago recipes: the newer of bundled and downloaded now, a fresh download in the background
        let recipes_file = self.paths.archipelago_recipes();
        kastrel_core::archipelago::Recipes::set_current(kastrel_core::archipelago::Recipes::load(&recipes_file));
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            if let Ok(Some(r)) = kastrel_core::archipelago::Recipes::update(&recipes_file) {
                kastrel_core::archipelago::Recipes::set_current(r);
                let _ = tx.send(Msg::ApRecipes);
            }
        });
        // Archipelago Connect: the last verified index now, the current one in the background
        let connect_dir = self.paths.archipelago_connect();
        if let Some(i) = kastrel_core::archipelago::connect::Index::load(&connect_dir) {
            kastrel_core::archipelago::connect::Index::set_current(i);
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || match kastrel_core::archipelago::connect::Index::update(&connect_dir) {
            Ok(Some(i)) => {
                kastrel_core::archipelago::connect::Index::set_current(i);
                let _ = tx.send(Msg::ApRecipes);
            }
            Ok(None) => {}
            Err(e) => log::warn!("Archipelago Connect index: {} {}", e.title, e.message),
        });
        let tx = self.tx.clone();
        let cache = self.paths.ecosystem_cache();
        std::thread::spawn(move || {
            if let Ok(kastrel_core::ecosystem::UpdateResult::Updated(e)) = kastrel_core::ecosystem::update(&cache) {
                let _ = tx.send(Msg::Ecosystem(Arc::new(e)));
            }
        });
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(50)).await;
                if this.update(cx, |this, cx| this.tick(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let presses = self.overlay_key.as_ref().map(|k| k.presses.try_iter().count()).unwrap_or(0);
        for _ in 0..presses {
            self.overlay_key_pressed(cx);
        }
        self.note_deaths(cx);
        let mut changed = self.images.poll();
        while let Ok(msg) = self.rx.try_recv() {
            changed = true;
            self.handle(msg, cx);
        }
        self.inbox_tick += 1;
        if self.bounds_dirty && self.inbox_tick % 40 == 0 {
            self.bounds_dirty = false;
            self.save_settings();
        }
        let inbox = if self.inbox_tick % 10 == 0 { crate::instance::drain(&self.paths.app_dir) } else { vec![] };
        for args in inbox {
            self.bring_to_front();
            self.pending_args.extend(args);
            changed = true;
        }
        if !self.pending_args.is_empty() && self.game.is_some() && self.packages.contains_key(&self.sid()) {
            let args = std::mem::take(&mut self.pending_args);
            for a in args {
                let l = a.to_lowercase();
                if l.starts_with("ror2mm://") {
                    self.install_from_link(&a, cx);
                } else if l.ends_with(".r2z") || l.ends_with(".r2x") {
                    self.load_import_file(PathBuf::from(&a));
                } else if (l.ends_with(".zip") || l.ends_with(".dll")) && std::path::Path::new(&a).is_file() {
                    self.set.local_import_pending = Some(PathBuf::from(&a));
                }
            }
        }
        if let Some(t) = &self.tray {
            match t.poll() {
                Some(TrayAction::Show) => {
                    self.bring_to_front();
                    if let Some(r) = &mut self.running {
                        r.hidden = false;
                    }
                    self.tray = None;
                    changed = true;
                }
                Some(TrayAction::Quit) => cx.quit(),
                None => {}
            }
        }
        self.watch_game(cx);
        self.poll_ap_autocheck();
        changed |= self.needs_refresh;
        if self.storage_dirty && self.storage_last.elapsed() > Duration::from_secs(2) {
            self.storage_dirty = false;
            self.storage_last = Instant::now();
            self.refresh_storage();
        }
        // background refresh every 5 minutes
        if self.last_sync.elapsed() > Duration::from_secs(300) {
            self.last_sync = Instant::now();
            if let Some(g) = self.game.clone() {
                if !self.jobs.iter().any(|j| j.active()) {
                    self.start_sync(&g, false);
                }
            }
        }
        if changed {
            cx.notify();
        }
    }

    fn handle(&mut self, msg: Msg, cx: &mut Context<Self>) {
        match msg {
            Msg::PackagesLoaded { sid, list } => {
                if let Some(s) = self.sync.get_mut(&sid) {
                    s.loading_local = false;
                }
                self.packages.insert(sid, list);
                self.browse.invalidate();
            }
            Msg::SyncStatus { sid, label } => {
                let s = self.sync.entry(sid).or_default();
                s.running = label.is_some();
                s.label = label;
                if !s.running {
                    s.error = None;
                }
            }
            Msg::SyncFailed { sid, error } => {
                let s = self.sync.entry(sid).or_default();
                s.running = false;
                s.loading_local = false;
                s.label = None;
                s.error = Some(error);
            }
            Msg::JobState { id, state } => {
                if let Some(j) = self.jobs.iter_mut().find(|j| j.id == id) {
                    j.state = state;
                }
                // progress also shows in menus that are open (the profile list)
                self.needs_refresh = true;
            }
            Msg::JobFinished { id, game, profile, result } => {
                self.storage_dirty = true;
                let title = self.jobs.iter().find(|j| j.id == id).map(|j| j.title.clone()).unwrap_or_default();
                match result {
                    Ok(mods) => {
                        if let Some(j) = self.jobs.iter_mut().find(|j| j.id == id) {
                            j.state = JobState::Done;
                        }
                        self.apply_mods(&game, &profile, mods);
                        // watched on the downloads page: offer the way back to the profile
                        if self.current_page() == Page::Downloads {
                            self.pending_profile_toast(format!("Installed {title}"), game.clone(), profile.clone());
                        } else {
                            self.pending_toasts.push(format!("Installed {title}"));
                        }
                    }
                    Err(e) => {
                        if let Some(j) = self.jobs.iter_mut().find(|j| j.id == id) {
                            j.state = JobState::Failed(e.clone());
                        }
                        self.reload_mods();
                        self.pending_errors.push(e);
                    }
                }
            }
            Msg::Mods { game, profile, mods, undo } => {
                self.storage_dirty = true;
                self.ap_installing.retain(|n| !mods.iter().any(|m| &m.name == n));
                self.apply_mods(&game, &profile, mods);
                if let Some(u) = undo {
                    self.undo.push(u);
                    self.redo.clear();
                }
            }
            Msg::Error(e) => {
                self.ap_installing.clear();
                self.reload_mods();
                self.pending_errors.push(e);
            }
            Msg::Toast(t) => self.pending_toasts.push(t),
            Msg::Ecosystem(e) => {
                self.eco = e;
                self.rebuild_games();
            }
            Msg::Readme { key, text } => {
                self.browse.readme.insert(key, text);
            }
            Msg::CodeExported(r) => match r {
                Ok(code) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(code.clone()));
                    self.set.exported_code = Some(code);
                    self.set.exporting = false;
                }
                Err(e) => {
                    self.set.exporting = false;
                    self.pending_errors.push(e);
                }
            },
            Msg::ImportLoaded(r) => match r {
                Ok((path, fmt)) => self.set.import_pending = Some((path, fmt)),
                Err(e) => self.pending_errors.push(e),
            },
            Msg::ImportDone { game, profile, result } => {
                self.set.importing = None;
                match result {
                    Ok(()) => {
                        if self.sid() == game {
                            self.refresh_profiles();
                            self.select_profile(&profile, cx);
                        }
                        self.pending_profile_toast(format!("{} \"{profile}\"", tr("Profile imported:")), game.clone(), profile.clone());
                    }
                    Err(e) => self.pending_errors.push(e),
                }
            }
            Msg::ProfilesChanged { game, select } => {
                if self.sid() == game {
                    self.refresh_profiles();
                    if let Some(s) = select {
                        self.select_profile(&s, cx);
                    }
                }
            }
            Msg::GameLaunched { game } => {
                let ap_watch = self.ap_watch_while_playing();
                self.running = Some(RunningGame { game, started: Instant::now(), seen: false, hidden: false, last_check: Instant::now(), hinted: false, profile: self.profile.clone(), profile_dir: self.profile_dir(), played: Duration::ZERO, last_alive: None, _ap_watch: ap_watch });
                if self.eff().tray_while_playing {
                    self.hide_to_tray();
                }
                // only in the form chosen for the profile; the overlay waits for its key
                if self.ap.enabled && self.ap.is_complete() && self.companion_form() == kastrel_core::archipelago::CompanionForm::Window {
                    self.open_companion(cx);
                }
            }
            Msg::ApChecked(result) => self.on_ap_checked(result),
            Msg::ApRecipes => {
                self.needs_refresh = true;
                // a newer index may bring a new companion version
                self.ensure_ap_companions(cx);
                let (dir, game) = (self.profile_dir(), self.game.clone());
                if let Some(g) = game {
                    let _ = kastrel_core::archipelago::prepare_launch(&dir, &g, &self.ap, &kastrel_core::archipelago::Recipes::current());
                }
            }
            Msg::UpdateChecked { manual, result } => self.on_update_checked(manual, result),
            Msg::UpdateProgress { done, total } => self.on_update_progress(done, total),
            Msg::UpdateInstalled(result) => self.on_update_installed(result),
            Msg::Installed(i) => {
                self.installed = i;
                self.rebuild_games();
                let n = self.games.iter().filter(|g| g.detected).count();
                self.pending_toasts.push(format!("{} {}", n, tr("installed games found")));
            }
            Msg::Storage { folder, usage, drives } => {
                self.usage.insert(folder, usage);
                self.drives = drives;
            }
            Msg::MoveProgress { done, total } => self.moving = Some((done, total)),
            Msg::MoveDone { folder, target, result } => {
                self.moving = None;
                match result {
                    Ok(()) => {
                        self.finish_move(folder, target.clone());
                        self.pending_toasts.push(format!("{} {}", tr("Mods moved to"), target.display()));
                    }
                    Err(e) => self.pending_errors.push(e),
                }
            }
            Msg::Cdn(c) => {
                self.cdn = c;
                if self.cdn.is_none() {
                    self.pending_toasts.push(tr("Can't reach Thunderstore's content delivery networks. Using the cached mod list.").into());
                }
            }
        }
    }

    pub fn flush_ui(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.needs_refresh) {
            window.refresh();
        }
        if !self.offered_r2 {
            self.offered_r2 = true;
            let r2 = Paths::r2modman_dir();
            if !self.settings.r2modman_import_offered && r2 != self.paths.root {
                let n: usize = kastrel_core::fsutil::children(&r2).iter().map(|g| profile::list(&g.join("profiles")).len().saturating_sub(if g.join("profiles").join("Default").exists() { 0 } else { 1 })).sum();
                if n > 0 {
                    crate::dialogs::r2modman_offer(cx.entity(), n, window, cx);
                }
            }
        }
        for t in std::mem::take(&mut self.pending_toasts) {
            window.push_notification(Notification::success(t), cx);
        }
        for (t, game, profile) in std::mem::take(&mut self.pending_profile_toasts) {
            let ws = cx.entity();
            window.push_notification(
                Notification::success(t).action(move |_, _, cx| {
                    let note = cx.entity();
                    let (ws, game, profile) = (ws.clone(), game.clone(), profile.clone());
                    Button::new("open-profile").primary().small().icon(IconName::Layers).label(tr("Open profile")).on_click(move |_, window, cx| {
                        ws.update(cx, |this, cx| this.open_profile(&game, &profile, cx));
                        note.update(cx, |n, cx| n.dismiss(window, cx));
                    })
                }),
                cx,
            );
        }
        for e in std::mem::take(&mut self.pending_errors) {
            self.show_error(e, window, cx);
        }
        if let Some(code) = self.set.exported_code.take() {
            crate::dialogs::exported_code(code, window, cx);
        }
        if let Some((path, fmt)) = self.set.import_pending.take() {
            let ws = cx.entity();
            crate::dialogs::import_review(ws, path, fmt, window, cx);
        }
        if let Some(path) = self.set.local_import_pending.take() {
            let ws = cx.entity();
            crate::dialogs::local_import(ws, path, window, cx);
        }
    }

    pub fn show_error(&mut self, e: Error, window: &mut Window, cx: &mut Context<Self>) {
        crate::dialogs::error(e, window, cx);
    }

    pub fn error(&mut self, e: Error) {
        self.pending_errors.push(e);
    }
    pub fn toast(&mut self, t: impl Into<String>) {
        self.pending_toasts.push(t.into());
    }

    // ------------------------------------------------------------------ games

    pub fn rebuild_games(&mut self) {
        let mut out: Vec<GameEntry> = vec![];
        for d in self.installed.detect_all(&self.eco) {
            if self.settings.hidden_games.contains(&d.game.settings_identifier) {
                continue;
            }
            out.push(GameEntry { game: d.game, platform: d.platform, detected: true });
        }
        for sid in self.settings.manual_games.clone() {
            if out.iter().any(|g| g.game.settings_identifier == sid) {
                continue;
            }
            if let Some(g) = self.eco.game(&sid) {
                let gs = GameSettings::load(&self.paths, &sid);
                let platform = gs.last_selected_platform.clone().unwrap_or_else(|| g.platforms()[0].clone());
                out.push(GameEntry { game: g, platform, detected: false });
            }
        }
        let favs = self.settings.favourite_games.clone();
        out.sort_by(|a, b| {
            let fa = favs.contains(&a.game.settings_identifier);
            let fb = favs.contains(&b.game.settings_identifier);
            fb.cmp(&fa).then(a.game.display_name.to_lowercase().cmp(&b.game.display_name.to_lowercase()))
        });
        self.games = out;
    }

    pub fn sid(&self) -> String {
        self.game.as_ref().map(|g| g.settings_identifier.clone()).unwrap_or_default()
    }

    pub fn folder(&self) -> String {
        self.game.as_ref().map(|g| g.internal_folder_name.clone()).unwrap_or_default()
    }

    pub fn packages(&self) -> Option<Arc<PackageList>> {
        self.packages.get(&self.sid()).cloned()
    }

    pub fn game_dir(&self) -> Option<PathBuf> {
        let g = self.game.as_ref()?;
        kastrel_core::launch::resolve_game_dir(g, &self.platform, self.game_settings.game_directory.as_deref(), &self.installed)
    }

    pub fn select_game_sid(&mut self, sid: &str, cx: &mut Context<Self>) {
        if let Some(i) = self.games.iter().position(|g| g.game.settings_identifier == sid) {
            self.select_game(i, cx);
        } else if let Some(g) = self.eco.game(sid) {
            // add manually
            if !self.settings.manual_games.contains(&g.settings_identifier) {
                self.settings.manual_games.push(g.settings_identifier.clone());
                self.save_settings();
            }
            self.rebuild_games();
            if let Some(i) = self.games.iter().position(|x| x.game.settings_identifier == sid) {
                self.select_game(i, cx);
            }
        }
    }

    pub fn select_game(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.activate_game(idx, cx) {
            self.navigate(Page::Installed, cx);
        }
    }

    /// Make a game (of `self.games`) the current one without leaving the page, as the
    /// settings do when another game is picked there. Returns false for an unknown index.
    pub fn activate_game(&mut self, idx: usize, cx: &mut Context<Self>) -> bool {
        let Some(entry) = self.games.get(idx).cloned() else { return false };
        let g = entry.game.clone();
        let same = self.game.as_ref().map(|x| x.settings_identifier == g.settings_identifier).unwrap_or(false);
        if !same {
            self.game = Some(g.clone());
            self.game_settings = GameSettings::load(&self.paths, &g.settings_identifier);
            self.platform = self.game_settings.last_selected_platform.clone().filter(|p| g.platforms().contains(p)).unwrap_or(entry.platform.clone());
            if entry.detected && self.game_settings.last_selected_platform.is_none() {
                self.platform = entry.platform.clone();
            }
            self.game_settings.last_selected_platform = Some(self.platform.clone());
            let _ = self.game_settings.save(&self.paths, &g.settings_identifier);
            self.settings.last_selected_game = Some(g.settings_identifier.clone());
            self.save_settings();
            self.refresh_profiles();
            let p = self.game_settings.last_selected_profile.clone();
            self.profile = if self.profiles.contains(&p) { p } else { profile::DEFAULT.into() };
            self.meta = self.metas.get(&self.profile).cloned().unwrap_or_default();
            // the profile is only known now: its settings, Archipelago settings and proxy
            self.load_profile_settings(cx);
            self.load_ap();
            let _ = std::fs::create_dir_all(self.profile_dir());
            self.reload_mods();
            self.inst.reset();
            self.browse.reset();
            self.cfg.reset();
            self.load_packages(&g);
            self.refresh_storage();
        }
        true
    }

    /// A toast with an "Open profile" button.
    pub fn pending_profile_toast(&mut self, text: String, game: String, profile: String) {
        self.pending_profile_toasts.push((text, game, profile));
    }

    /// Go to the mods of a profile of a game (after an import or install, from Downloads).
    pub fn open_profile(&mut self, sid: &str, profile: &str, cx: &mut Context<Self>) {
        if !self.activate_game_sid(sid, cx) {
            return;
        }
        if self.profile != profile {
            self.refresh_profiles();
            if self.profiles.iter().any(|p| p == profile) {
                self.select_profile(profile, cx);
            }
        }
        self.navigate(Page::Installed, cx);
    }

    /// Progress of what is being downloaded and installed for a game, or for one profile of it.
    pub fn progress_of(&self, sid: &str, profile: Option<&str>) -> Option<(f32, String)> {
        jobs_progress(self.jobs.iter().filter(|j| j.game == sid && profile.is_none_or(|p| j.profile == p)))
    }

    /// Activate a game by its settings identifier, without leaving the page.
    pub fn activate_game_sid(&mut self, sid: &str, cx: &mut Context<Self>) -> bool {
        match self.games.iter().position(|g| g.game.settings_identifier == sid) {
            Some(i) => self.activate_game(i, cx),
            None => false,
        }
    }

    // ------------------------------------------------------------------ layered settings

    /// The settings as they apply right now: the current profile's choices, else its game's,
    /// else the app's.
    pub fn eff(&self) -> Effective {
        match self.game {
            Some(_) => Effective::of(&self.settings, Some(&self.game_settings), Some(&self.profile_overrides)),
            None => Effective::of(&self.settings, None, None),
        }
    }

    /// Read the current profile's own settings and follow them (look, overlay key).
    fn load_profile_settings(&mut self, cx: &mut Context<Self>) {
        self.profile_overrides = if self.game.is_some() { Overrides::load_profile(&self.profile_dir()) } else { Overrides::default() };
        self.refresh_appearance(cx);
    }

    /// Value of a layered setting as seen at `level` for the current game and profile, and
    /// the level it comes from.
    pub fn value_at(&self, level: Level, k: Key) -> (Value, Level) {
        let level = if self.game.is_none() { Level::App } else { level };
        kastrel_core::settings::resolve(k, level, &self.settings, Some(&self.game_settings), Some(&self.profile_overrides))
    }

    /// Choose a layered setting for the app, the current game or the current profile.
    pub fn set_value(&mut self, level: Level, k: Key, v: Value, cx: &mut Context<Self>) {
        match level {
            Level::App => {
                self.settings.set(k, v);
                self.save_settings();
            }
            Level::Game if self.game.is_some() => {
                self.game_settings.set(k, Some(v));
                self.save_game_settings();
            }
            Level::Profile if self.game.is_some() => {
                self.profile_overrides.set(k, Some(v));
                self.save_profile_settings();
            }
            _ => return,
        }
        self.layered_changed(k, cx);
    }

    /// Let the game or profile follow the level above again for this setting.
    pub fn reset_value(&mut self, level: Level, k: Key, cx: &mut Context<Self>) {
        match level {
            Level::Game if self.game.is_some() => {
                self.game_settings.set(k, None);
                self.save_game_settings();
            }
            Level::Profile if self.game.is_some() => {
                self.profile_overrides.set(k, None);
                self.save_profile_settings();
            }
            _ => return,
        }
        self.layered_changed(k, cx);
    }

    /// Everything a game or profile chose itself goes back to following the level above.
    pub fn reset_level(&mut self, level: Level, cx: &mut Context<Self>) {
        for k in Key::ALL {
            // the game's launch arguments are its own, not a choice over the app's
            if !(level == Level::Game && k == Key::LaunchParameters) {
                self.reset_value(level, k, cx);
            }
        }
    }

    fn layered_changed(&mut self, k: Key, cx: &mut Context<Self>) {
        match k {
            Key::DarkTheme | Key::Accent | Key::Transparency => self.refresh_appearance(cx),
            Key::CompanionForm => self.register_overlay_key(),
            Key::OverlayHotkey => self.overlay_key_changed(cx),
            _ => {}
        }
        cx.notify();
    }

    pub fn save_profile_settings(&mut self) {
        if let Err(e) = self.profile_overrides.save_profile(&self.profile_dir()) {
            self.error(Error::new(tr("Could not save the profile's settings"), e.to_string()));
        }
    }

    /// Rebuild the colours when the theme, accent or transparency that applies changed
    /// (another game or profile, or a new choice); the window's backdrop follows on the next frame.
    pub fn refresh_appearance(&mut self, cx: &mut Context<Self>) {
        let e = self.eff();
        let look = (e.dark_theme, e.accent.clone(), e.transparency);
        if look == self.look {
            return;
        }
        if look.0 != self.look.0 || look.2 != self.look.2 {
            self.backdrop_dirty = true;
        }
        self.pal = Palette::new(look.0, &look.1, look.2);
        theme::apply(&self.pal, cx);
        self.look = look;
        self.needs_refresh = true;
        cx.notify();
    }

    fn load_packages(&mut self, g: &Arc<Game>) {
        let sid = g.settings_identifier.clone();
        if self.packages.contains_key(&sid) {
            return;
        }
        let db = self.paths.package_db_dir();
        let tx = self.tx.clone();
        let has_local = thunderstore::has_local_cache(&db, &sid);
        self.sync.entry(sid.clone()).or_default().loading_local = has_local;
        if has_local {
            let sid2 = sid.clone();
            let db2 = db.clone();
            let tx2 = tx.clone();
            std::thread::spawn(move || {
                if let Some(list) = thunderstore::load_local(&db2, &sid2) {
                    let _ = tx2.send(Msg::PackagesLoaded { sid: sid2, list: Arc::new(list) });
                }
            });
        }
        self.start_sync(g, false);
    }

    pub fn start_sync(&mut self, g: &Arc<Game>, force: bool) {
        let sid = g.settings_identifier.clone();
        if self.sync.get(&sid).map(|s| s.running).unwrap_or(false) {
            return;
        }
        self.sync.entry(sid.clone()).or_default().running = true;
        let db = self.paths.package_db_dir();
        let tx = self.tx.clone();
        let index = g.package_index.clone();
        std::thread::spawn(move || {
            let tx2 = tx.clone();
            let sid2 = sid.clone();
            let r = thunderstore::sync(&db, &sid, &index, force, &move |p| {
                let _ = tx2.send(Msg::SyncStatus { sid: sid2.clone(), label: Some(p.label()) });
            });
            match r {
                Ok(Some(list)) => {
                    let _ = tx.send(Msg::PackagesLoaded { sid: sid.clone(), list: Arc::new(list) });
                    let _ = tx.send(Msg::SyncStatus { sid, label: None });
                }
                Ok(None) => {
                    // index unchanged: make sure something is loaded
                    let _ = tx.send(Msg::SyncStatus { sid: sid.clone(), label: None });
                    if let Some(list) = thunderstore::load_local(&db, &sid) {
                        let _ = tx.send(Msg::PackagesLoaded { sid, list: Arc::new(list) });
                    }
                }
                Err(e) => {
                    let _ = tx.send(Msg::SyncFailed { sid, error: e });
                }
            }
        });
    }

    // ------------------------------------------------------------------ profiles & mods

    pub fn profile_dir(&self) -> PathBuf {
        self.paths.profile_dir(&self.folder(), &self.profile)
    }

    pub fn refresh_profiles(&mut self) {
        let dir = self.paths.profiles_dir(&self.folder());
        let _ = std::fs::create_dir_all(dir.join(profile::DEFAULT));
        self.profiles = profile::list(&dir);
        self.profile_counts = self.profiles.iter().map(|p| (p.clone(), read_mod_list(&dir.join(p)).map(|m| m.len()).unwrap_or(0))).collect();
        self.metas = self.profiles.iter().map(|p| (p.clone(), profile::load_meta(&dir.join(p)))).collect();
        self.playtimes = self.profiles.iter().map(|p| (p.clone(), profile::playtime(&dir.join(p)))).collect();
        self.meta = self.metas.get(&self.profile).cloned().unwrap_or_default();
        self.profile_overrides = Overrides::load_profile(&self.profile_dir());
        self.load_ap();
    }

    pub fn select_profile(&mut self, name: &str, cx: &mut Context<Self>) {
        self.profile = name.to_string();
        self.meta = self.metas.get(name).cloned().unwrap_or_default();
        self.load_profile_settings(cx);
        self.load_ap();
        self.hero_scroll.set_offset(point(px(0.), px(0.)));
        self.game_settings.last_selected_profile = name.to_string();
        let _ = self.game_settings.save(&self.paths, &self.sid());
        self.reload_mods();
        self.inst.reset();
        self.cfg.reset();
        cx.notify();
    }

    pub fn reload_mods(&mut self) {
        if self.game.is_none() {
            self.mods.clear();
            return;
        }
        match read_mod_list(&self.profile_dir()) {
            Ok(m) => self.mods = m,
            Err(e) => {
                self.mods.clear();
                self.pending_errors.push(e);
            }
        }
    }

    fn apply_mods(&mut self, game: &str, profile: &str, mods: Vec<InstalledMod>) {
        if self.sid() == game {
            self.profile_counts.insert(profile.to_string(), mods.len());
        }
        if self.sid() == game && self.profile == profile {
            self.mods = mods;
            self.inst.selected.retain(|n| self.mods.iter().any(|m| &m.name == n));
        }
    }

    /// Sidebar collapse progress: 0 = full width, 1 = icon rail (eased while animating).
    pub fn sidebar_progress(&self) -> f32 {
        let target = if self.settings.sidebar_collapsed { 1. } else { 0. };
        match self.sidebar_anim {
            None => target,
            Some((from, start)) => {
                let x = (start.elapsed().as_secs_f32() / SIDEBAR_ANIM_SECS).min(1.);
                from + (target - from) * (1. - (1. - x).powi(3))
            }
        }
    }

    /// Width of the area right of the sidebar (drives responsive layout).
    pub fn content_width(&self, window: &Window) -> f32 {
        let sidebar = SIDEBAR_W - (SIDEBAR_W - SIDEBAR_RAIL) * self.sidebar_progress();
        (f32::from(window.viewport_size().width) - sidebar).max(0.)
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        let from = self.sidebar_progress();
        self.settings.sidebar_collapsed = !self.settings.sidebar_collapsed;
        self.sidebar_anim = Some((from, Instant::now()));
        self.save_settings();
        cx.notify()
    }

    pub fn save_settings(&self) {
        let _ = self.settings.save(&self.paths.app_dir);
    }
    pub fn save_game_settings(&self) {
        let _ = self.game_settings.save(&self.paths, &self.sid());
    }

    /// Run an operation on the current profile in the worker; the result replaces the mod list.
    pub fn op(
        &self,
        undo: Option<UndoAction>,
        f: impl FnOnce(&Ctx) -> kastrel_core::Result<Vec<InstalledMod>> + Send + 'static,
    ) {
        let Some(game) = self.game.clone() else { return };
        let paths = self.paths.clone();
        let eco = self.eco.clone();
        let profile = self.profile.clone();
        let tx = self.tx.clone();
        self.worker.run(move || {
            let ctx = Ctx::new(&paths, &eco, &game, &profile);
            match f(&ctx) {
                Ok(mods) => {
                    let _ = tx.send(Msg::Mods { game: game.settings_identifier.clone(), profile, mods, undo });
                }
                Err(e) => {
                    let _ = tx.send(Msg::Error(e));
                }
            }
        });
    }

    pub fn set_enabled(&mut self, names: Vec<String>, enable: bool, record: bool) {
        // mods of the Archipelago setup stay on
        let locked = if enable { Default::default() } else { self.ap_locked_mods() };
        let names: Vec<String> = names
            .into_iter()
            .filter(|n| !locked.contains(n))
            .filter(|n| self.mods.iter().any(|m| &m.name == n && m.enabled != enable && !self.eco.is_modloader(self.game.as_ref().unwrap(), n)))
            .collect();
        if names.is_empty() {
            return;
        }
        // optimistic UI
        for m in &mut self.mods {
            if names.contains(&m.name) {
                m.enabled = enable;
            }
        }
        let undo = record.then(|| UndoAction::Toggle { game: self.sid(), profile: self.profile.clone(), names: names.clone(), enabled: enable });
        self.op(undo, move |ctx| kastrel_core::install::set_enabled_names(ctx, &names, enable));
    }

    pub fn uninstall(&mut self, names: Vec<String>) {
        // mods of the Archipelago setup stay installed
        let locked = self.ap_locked_mods();
        let names: Vec<String> = names.into_iter().filter(|n| !locked.contains(n)).collect();
        let removed: Vec<(usize, InstalledMod)> =
            self.mods.iter().enumerate().filter(|(_, m)| names.contains(&m.name)).map(|(i, m)| (i, m.clone())).collect();
        if removed.is_empty() {
            return;
        }
        self.mods.retain(|m| !names.contains(&m.name));
        let undo = Some(UndoAction::Uninstall { game: self.sid(), profile: self.profile.clone(), mods: removed });
        self.op(undo, move |ctx| kastrel_core::install::uninstall_names(ctx, &names));
    }

    pub fn reorder(&mut self, new_order: Vec<String>, record: bool) {
        let before: Vec<String> = self.mods.iter().map(|m| m.name.clone()).collect();
        if before == new_order {
            return;
        }
        let mut by: HashMap<String, InstalledMod> = self.mods.drain(..).map(|m| (m.name.clone(), m)).collect();
        for n in &new_order {
            if let Some(m) = by.remove(n) {
                self.mods.push(m);
            }
        }
        self.mods.extend(by.into_values());
        let undo = record.then(|| UndoAction::Reorder { game: self.sid(), profile: self.profile.clone(), before, after: new_order.clone() });
        self.op(undo, move |ctx| kastrel_core::install::reorder(ctx, &new_order));
    }

    /// Queue a download+install job for `combos` (already resolved incl. dependencies).
    pub fn install_job(&mut self, title: String, combos: Vec<Combo>, cx: &mut Context<Self>) {
        let Some(game) = self.game.clone() else { return };
        let id = self.next_job;
        self.next_job += 1;
        self.jobs.push(Job { id, title, game: game.settings_identifier.clone(), profile: self.profile.clone(), combos: combos.clone(), state: JobState::Queued });
        let paths = self.paths.clone();
        let eco = self.eco.clone();
        let profile = self.profile.clone();
        let tx = self.tx.clone();
        let ignore_cache = self.eff().ignore_cache;
        let game_dir = self.game_dir();
        self.worker.run(move || {
            let cancel = AtomicBool::new(false);
            let folder = game.internal_folder_name.clone();
            let tx2 = tx.clone();
            let r = kastrel_core::download::download_all(&paths, &folder, &combos, ignore_cache, &cancel, &move |p| {
                let _ = tx2.send(Msg::JobState {
                    id,
                    state: JobState::Downloading { name: p.current.clone(), pct: p.percent(), total: p.total, extracting: p.extracting },
                });
            })
            .and_then(|_| {
                let ctx = Ctx::new(&paths, &eco, &game, &profile);
                let tx3 = tx.clone();
                let mods = kastrel_core::install::install_combos(&ctx, &combos, None, &move |i, n, name| {
                    let _ = tx3.send(Msg::JobState { id, state: JobState::Installing { i, n, name: name.to_string() } });
                })?;
                kastrel_core::install::resolve_conflicts(&ctx.profile, &mods)?;
                if let Some(d) = &game_dir {
                    if d.exists() {
                        let _ = kastrel_core::launch::link_profile(&game, &ctx.profile, d);
                    }
                }
                Ok(mods)
            });
            let _ = tx.send(Msg::JobFinished { id, game: game.settings_identifier.clone(), profile, result: r });
        });
        cx.notify();
    }

    /// Install a specific version of a package with dependencies.
    pub fn install_package(&mut self, full_name: &str, version: Option<String>, cx: &mut Context<Self>) {
        let Some(list) = self.packages() else {
            self.error(Error::new(tr("Mod list not loaded"), tr("Please wait until the online mod list has been loaded.")));
            return;
        };
        let Some(pkg) = list.get(full_name).cloned() else {
            self.error(Error::new(format!("{full_name} could not be found"), tr("You may be offline, or the mod was removed from Thunderstore.")));
            return;
        };
        let v = version.and_then(|v| pkg.version(&v).cloned()).unwrap_or_else(|| pkg.latest().clone());
        let combo = Combo { package: pkg.clone(), version: v };
        let all = deps::full_dependency_list(&list, &[combo], &self.mods, InstallMode::Specific);
        self.install_job(pkg.name.clone(), all, cx);
    }

    pub fn update_all(&mut self, cx: &mut Context<Self>) {
        let Some(list) = self.packages() else { return };
        let outdated: Vec<Combo> =
            self.mods.iter().filter_map(|m| deps::is_outdated(m, &list)).map(|p| Combo::latest(&p)).collect();
        if outdated.is_empty() {
            return;
        }
        let n = outdated.len();
        let all = deps::full_dependency_list(&list, &outdated, &self.mods, InstallMode::UpdateAll);
        self.install_job(format!("Update {}", plural(n, "mod")), all, cx);
    }

    pub fn install_from_link(&mut self, url: &str, cx: &mut Context<Self>) {
        let Some(dep) = kastrel_core::protocol::parse(url) else { return };
        let Some(list) = self.packages() else { return };
        let (found, _) = deps::lookup(&list, std::slice::from_ref(&dep), false);
        match found.into_iter().next() {
            Some(c) => {
                let title = c.package.name.clone();
                let all = deps::full_dependency_list(&list, &[c], &self.mods, InstallMode::Specific);
                self.install_job(title, all, cx);
                self.navigate(Page::Downloads, cx);
            }
            None => self.error(
                Error::new(tr("Mod does not exist"), format!("Unable to resolve {dep} to a suitable Thunderstore mod or version"))
                    .with_solution(tr("Ensure the correct game and profile is selected before opening the link.")),
            ),
        }
    }

    // ------------------------------------------------------------------ undo / redo

    pub fn apply_undo(&mut self, a: UndoAction, forward: bool, cx: &mut Context<Self>) {
        let game_matches = |g: &str| self.sid() == g;
        match a.clone() {
            UndoAction::Toggle { game, profile, names, enabled } => {
                if !game_matches(&game) {
                    return;
                }
                if self.profile != profile {
                    self.select_profile(&profile, cx);
                }
                self.set_enabled(names, if forward { enabled } else { !enabled }, false);
            }
            UndoAction::Reorder { game, profile, before, after } => {
                if !game_matches(&game) {
                    return;
                }
                if self.profile != profile {
                    self.select_profile(&profile, cx);
                }
                self.reorder(if forward { after } else { before }, false);
            }
            UndoAction::Uninstall { game, profile, mods } => {
                if !game_matches(&game) {
                    return;
                }
                if self.profile != profile {
                    self.select_profile(&profile, cx);
                }
                if forward {
                    self.uninstall_no_record(mods.iter().map(|(_, m)| m.name.clone()).collect());
                } else {
                    // reinstall from cache at the original positions
                    self.op(None, move |ctx| {
                        let mut list = read_mod_list(&ctx.profile)?;
                        for (pos, m) in &mods {
                            kastrel_core::install::install_mod(ctx, m)?;
                            if !m.enabled {
                                let mut en = m.clone();
                                en.enabled = true;
                                kastrel_core::install::set_enabled(ctx, &en, false)?;
                            }
                            let at = (*pos).min(list.len());
                            list.insert(at, m.clone());
                        }
                        kastrel_core::manifest::write_mod_list(&ctx.profile, &list)?;
                        kastrel_core::install::resolve_conflicts(&ctx.profile, &list)?;
                        Ok(list)
                    });
                }
            }
            UndoAction::ProfileDelete { game, name, trashed } => {
                if forward {
                    let dir = self.paths.profiles_dir(&self.folder());
                    if let Ok(t) = profile::delete_to_trash(&dir, &name, &self.paths.trash_dir()) {
                        // keep stack consistent with new trash path
                        if let Some(UndoAction::ProfileDelete { trashed, .. }) = self.undo.last_mut() {
                            *trashed = t;
                        }
                    }
                } else {
                    let dir = self.paths.profiles_dir(&self.folder());
                    if game_matches(&game) {
                        if let Err(e) = profile::restore_from_trash(&dir, &name, &trashed) {
                            self.error(e);
                        }
                    }
                }
                self.refresh_profiles();
                if !forward {
                    self.select_profile(&name, cx);
                } else if self.profile == name {
                    self.select_profile(profile::DEFAULT, cx);
                }
            }
            UndoAction::ProfileRename { game, old, new } => {
                if !game_matches(&game) {
                    return;
                }
                let dir = self.paths.profiles_dir(&self.folder());
                let (from, to) = if forward { (old, new) } else { (new, old) };
                match profile::rename(&dir, &from, &to) {
                    Ok(()) => {
                        self.refresh_profiles();
                        self.select_profile(&to, cx);
                    }
                    Err(e) => self.error(e),
                }
            }
            UndoAction::ProfileCreate { game, name } => {
                if !game_matches(&game) {
                    return;
                }
                let dir = self.paths.profiles_dir(&self.folder());
                if forward {
                    let _ = profile::create(&dir, &name);
                    self.refresh_profiles();
                    self.select_profile(&name, cx);
                } else {
                    let _ = profile::delete_to_trash(&dir, &name, &self.paths.trash_dir());
                    self.refresh_profiles();
                    if self.profile == name {
                        self.select_profile(profile::DEFAULT, cx);
                    }
                }
            }
        }
        if forward {
            self.undo.push(a);
        } else {
            self.redo.push(a);
        }
    }

    fn uninstall_no_record(&mut self, names: Vec<String>) {
        self.mods.retain(|m| !names.contains(&m.name));
        self.op(None, move |ctx| kastrel_core::install::uninstall_names(ctx, &names));
    }

    fn do_undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(a) = self.undo.pop() {
            let label = a.label();
            self.apply_undo(a, false, cx);
            window.push_notification(Notification::info(format!("Undone: {label}")), cx);
        }
    }
    fn do_redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(a) = self.redo.pop() {
            let label = a.label();
            self.apply_undo(a, true, cx);
            window.push_notification(Notification::info(format!("Redone: {label}")), cx);
        }
    }

    pub fn record(&mut self, a: UndoAction) {
        self.undo.push(a);
        self.redo.clear();
    }

    // ------------------------------------------------------------------ navigation

    pub fn current_page(&self) -> Page {
        self.history.current().map(|l| l.page.clone()).unwrap_or(Page::Home)
    }

    pub fn navigate(&mut self, page: Page, cx: &mut Context<Self>) {
        self.hero_scroll.set_offset(point(px(0.), px(0.)));
        self.browse.scroll.0.borrow_mut().base_handle.set_offset(point(px(0.), px(0.)));
        self.hero_collapsed = false;
        self.hero_anim = None;
        self.browse.detail = None;
        let loc = Location { game: self.game.as_ref().map(|g| g.settings_identifier.clone()), page: page.clone() };
        self.history.push(loc);
        self.on_page_enter(&page);
        cx.notify();
    }

    /// Open the settings for the app, or for the current game or profile.
    pub fn open_settings(&mut self, level: Level, cx: &mut Context<Self>) {
        self.set.scope = if self.game.is_none() { Level::App } else { level };
        self.set.category = crate::pages::settings::Category::Overview;
        self.set.picker_open = false;
        self.navigate(Page::Settings, cx);
    }

    /// Open the settings of a game from the sidebar, without leaving for its mod list first.
    pub fn open_game_settings(&mut self, sid: &str, cx: &mut Context<Self>) {
        if self.activate_game_sid(sid, cx) {
            self.open_settings(Level::Game, cx);
        }
    }

    fn on_page_enter(&mut self, page: &Page) {
        match page {
            Page::Configs => self.cfg.refresh(&self.profile_dir()),
            Page::ConfigEdit(p) => self.cfg.open_pending = Some(p.clone()),
            Page::Settings => {
                self.proto_registered = kastrel_core::protocol::registered_command().map(|c| c.to_lowercase().contains("kastrel")).unwrap_or(false)
            }
            _ => {}
        }
    }

    fn go_to_history(&mut self, cx: &mut Context<Self>) {
        let Some(loc) = self.history.current().cloned() else { return };
        if let Some(g) = &loc.game {
            if self.sid() != *g {
                if let Some(i) = self.games.iter().position(|e| &e.game.settings_identifier == g) {
                    let idx = self.history.index;
                    let entries = self.history.entries.clone();
                    self.select_game(i, cx);
                    self.history.entries = entries;
                    self.history.index = idx;
                }
            }
        }
        self.on_page_enter(&loc.page);
        cx.notify();
    }

    pub fn back(&mut self, cx: &mut Context<Self>) {
        if self.history.can_back() {
            self.history.index -= 1;
            self.go_to_history(cx);
        }
    }
    pub fn forward(&mut self, cx: &mut Context<Self>) {
        if self.history.can_forward() {
            self.history.index += 1;
            self.go_to_history(cx);
        }
    }

    // ------------------------------------------------------------------ launching & tray

    pub fn launch(&mut self, mode: Mode, cx: &mut Context<Self>) {
        let Some(game) = self.game.clone() else { return };
        let Some(dir) = self.game_dir() else {
            self.error(
                Error::new(format!("Failed to start {}", game.display_name), format!("The {} folder could not be found", game.display_name))
                    .with_solution("Set the game folder in Settings → Game."),
            );
            return;
        };
        if self.game_settings.game_directory.is_none() {
            self.game_settings.game_directory = Some(dir.display().to_string());
            self.save_game_settings();
        }
        let profile = self.profile_dir();
        let pname = self.profile.clone();
        let platform = self.platform.clone();
        let via = if platform == "steam" { " via Steam" } else { "" };
        let steam = self.installed.steam_dir.clone();
        // the profile's own launch arguments, else the game's
        let extra = self.eff().launch_parameters;
        let tx = self.tx.clone();
        let g2 = game.clone();
        // companions of the Archipelago setup (queued on the same worker, so in place before the start)
        if mode == Mode::Modded {
            self.ensure_ap_companions(cx);
        }
        // the game connects through Kastrel: have the proxy listening before it starts
        self.ensure_proxy();
        let ap = self.ap.clone();
        self.worker.run(move || {
            if mode == Mode::Modded {
                // Archipelago: fill in the config of the game's mod and instruct the bridge (or remove both)
                if let Err(e) = kastrel_core::archipelago::prepare_launch(&profile, &g2, &ap, &kastrel_core::archipelago::Recipes::current()) {
                    let _ = tx.send(Msg::Error(e));
                }
            }
            let req = kastrel_core::launch::LaunchRequest {
                game: &g2,
                platform: &platform,
                profile: &profile,
                profile_name: &pname,
                game_dir: &dir,
                steam_dir: steam.as_deref(),
                extra_args: &extra,
                mode,
            };
            match kastrel_core::launch::launch(&req) {
                Ok(_) => {
                    let _ = tx.send(Msg::GameLaunched { game: g2.clone() });
                }
                Err(e) => {
                    let _ = tx.send(Msg::Error(e));
                }
            }
        });
        self.toast(format!("{} is starting{via}{}", game.display_name, if mode == Mode::Vanilla { " (vanilla)" } else { "" }));
        cx.notify();
    }

    fn hide_to_tray(&mut self) {
        if let Some(h) = self.hwnd {
            let (r, g, b) = theme::accent_color(&self.look.1);
            self.tray = Tray::new(tr("Kastrel is waiting for the game to close"), (r, g, b));
            if self.tray.is_some() {
                crate::platform_win::hide(h as _);
                if let Some(rg) = &mut self.running {
                    rg.hidden = true;
                }
            }
        }
    }

    pub fn bring_to_front(&mut self) {
        if let Some(h) = self.hwnd {
            crate::platform_win::show(h as _);
        }
    }

    fn watch_game(&mut self, cx: &mut Context<Self>) {
        let Some(r) = &mut self.running else { return };
        if r.last_check.elapsed() < Duration::from_millis(1500) {
            return;
        }
        r.last_check = Instant::now();
        let pids = (self.game_pids)(&r.game, &mut self.sys);
        if !pids.is_empty() {
            r.seen = true;
            // time played: what passed since the last look, written down once a minute
            let now = Instant::now();
            if let Some(last) = r.last_alive {
                r.played += now.duration_since(last).min(Duration::from_secs(10));
            }
            r.last_alive = Some(now);
            let (save, hint_due) = (r.played >= Duration::from_secs(60), !r.hinted && r.started.elapsed() > Duration::from_secs(10));
            if save {
                self.save_playtime();
            }
            // a little after the start, so it lands on the game's window and not on a splash screen
            if hint_due && self.overlay_start_hint(&pids, cx) {
                if let Some(r) = &mut self.running {
                    r.hinted = true;
                }
            }
            return;
        }
        // not running: either exited, or never started (give it 3 minutes)
        if r.seen || r.started.elapsed() > Duration::from_secs(180) {
            let name = r.game.display_name.clone();
            let was_hidden = r.hidden;
            self.save_playtime();
            self.running = None;
            // the game is gone: nothing left to lie over
            if let Some((_, view, _)) = &self.overlay {
                view.update(cx, |v, cx| v.overlay_dismiss(cx));
            }
            if was_hidden {
                self.tray = None;
                self.bring_to_front();
            }
            self.toast(format!("{name} has been closed"));
            self.reload_mods();
            cx.notify();
        }
    }

    /// Someone died with DeathLink since the last look: show it in the corner of the game.
    fn note_deaths(&mut self, cx: &mut Context<Self>) {
        if !crate::archipelago::OVERLAY_AVAILABLE {
            return;
        }
        let Some(proxy) = &self.proxy else { return };
        let feed = proxy.feed();
        let (total, latest) = feed.deaths();
        // another proxy (another profile or room): what it saw before does not count as new
        if !self.deaths_seen.0.as_ref().is_some_and(|f| f.same_as(&feed)) {
            self.deaths_seen = (Some(feed), total);
            return;
        }
        if total <= self.deaths_seen.1 {
            return;
        }
        self.deaths_seen.1 = total;
        let Some(death) = latest.filter(|_| self.deathlink_notes()) else { return };
        // over the game started from here, else over the window in front if it is not Kastrel
        let game = match &self.running {
            Some(r) => {
                let g = r.game.clone();
                crate::platform_win::main_window_of(&(self.game_pids)(&g, &mut self.sys))
            }
            None => crate::platform_win::foreground().filter(|f| crate::platform_win::pid_of(*f) != std::process::id()),
        };
        let previous = self.death_note.take();
        self.death_note = crate::death_note::show(death, self.pal, game, previous, cx);
    }

    /// Write down the time played with the running game's profile that is not written yet.
    fn save_playtime(&mut self) {
        let Some(r) = &mut self.running else { return };
        let secs = r.played.as_secs();
        if secs == 0 {
            return;
        }
        r.played -= Duration::from_secs(secs);
        let (name, dir) = (r.profile.clone(), r.profile_dir.clone());
        match profile::add_playtime(&dir, secs) {
            // shown for the profiles of the game that is selected in Kastrel
            Ok(total) if self.profile_dir().parent() == dir.parent() => {
                self.playtimes.insert(name, total);
            }
            Ok(_) => {}
            Err(e) => log::warn!("could not save the time played: {e}"),
        }
    }
}

// ====================================================================== rendering: shell

impl Workspace {
    fn render_titlebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let nav_btn = |id: &'static str, ic: IconName, enabled: bool| {
            Button::new(id).icon(ic).ghost().small().disabled(!enabled)
        };
        TitleBar::new().child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .w_full()
                .pr_2()
                .child(
                    div()
                        .occlude()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            nav_btn("sidebar", if self.settings.sidebar_collapsed { IconName::PanelLeftOpen } else { IconName::PanelLeftClose }, true)
                                .tooltip(if self.settings.sidebar_collapsed { tr("Expand sidebar (Ctrl+B)") } else { tr("Collapse sidebar (Ctrl+B)") })
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_sidebar(cx))),
                        )
                        .child(nav_btn("back", IconName::ArrowLeft, self.history.can_back()).tooltip(tr("Back (Alt+Left)")).on_click(cx.listener(|this, _, _, cx| this.back(cx))))
                        .child(nav_btn("fwd", IconName::ArrowRight, self.history.can_forward()).tooltip(tr("Forward (Alt+Right)")).on_click(cx.listener(|this, _, _, cx| this.forward(cx))))
                ),
        )
    }

    /// `compact`: short label for narrow layouts.
    pub fn render_play_button(&mut self, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal;
        let Some(g) = self.game.clone() else { return div().into_any_element() };
        if let Some(r) = &self.running {
            if r.game.settings_identifier == g.settings_identifier {
                return div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_1()
                    .rounded_full()
                    .bg(p.accent_soft)
                    .text_sm()
                    .text_color(p.accent)
                    .child(icon(IconName::Gamepad2).size_4())
                    .child(tr("Running"))
                    .into_any_element();
            }
        }
        let mode = self.launch_mode;
        let label = match (compact, mode) {
            (true, Mode::Modded) => tr("Play"),
            (true, _) => tr("Vanilla"),
            (false, Mode::Modded) => tr("Play modded"),
            (false, _) => tr("Play vanilla"),
        };
        div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .child(
                Button::new("play")
                    .primary()
                    .h(px(40.))
                    .map(|b| if compact { b.px_3() } else { b.px_5() })
                    .font_weight(FontWeight::SEMIBOLD)
                    .icon(IconName::Play)
                    .label(label)
                    .tooltip(format!("Start {} with the profile \"{}\"", g.display_name, self.profile))
                    .on_click(cx.listener(move |this, _, _, cx| this.launch(mode, cx))),
            )
            .child(
                Button::new("play-mode")
                    .primary()
                    .h(px(40.))
                    .w(px(36.))
                    .icon(IconName::ChevronDown)
                    .ml(px(2.))
                    .dropdown_menu({
                        let ws = cx.entity();
                        move |menu, _, _| {
                            let a = ws.clone();
                            let b = ws.clone();
                            menu.item(PopupMenuItem::new(tr("Play modded")).checked(mode == Mode::Modded).on_click(move |_, _, cx| {
                                a.update(cx, |this, cx| {
                                    this.launch_mode = Mode::Modded;
                                    cx.notify()
                                })
                            }))
                            .item(PopupMenuItem::new(tr("Play vanilla")).checked(mode == Mode::Vanilla).on_click(move |_, _, cx| {
                                b.update(cx, |this, cx| {
                                    this.launch_mode = Mode::Vanilla;
                                    cx.notify()
                                })
                            }))
                        }
                    }),
            )
            .into_any_element()
    }

    fn nav_item(&self, id: &'static str, ic: IconName, label: &str, page: Page, badge: Option<String>, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let s = self.sidebar_progress();
        let text_op = (1. - 2. * s).clamp(0., 1.);
        let tip: SharedString = label.to_string().into();
        let current = self.current_page();
        let active = current == page || (page == Page::Configs && matches!(current, Page::ConfigEdit(_)));
        pressable(id)
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .h(px(38.))
            .rounded(px(10.))
            .cursor_pointer()
            .text_sm()
            .when(active, |d| d.bg(p.accent_soft).text_color(p.text).font_weight(FontWeight::SEMIBOLD))
            .when(!active, |d| d.text_color(p.muted).hover(|s| s.bg(p.surface_hover).text_color(p.text)))
            .child(icon(ic).size_4().flex_shrink_0().text_color(if active { p.accent } else { p.muted }))
            .child(div().flex_1().min_w_0().whitespace_nowrap().opacity(text_op).child(label.to_string()))
            .when_some(badge, |d, b| d.child(div().text_xs().text_color(p.dim).opacity(text_op).child(b)))
            .when(s > 0.5, |d| d.tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)))
            .on_click(cx.listener(move |this, _, _, cx| {
                if page == Page::Settings {
                    // the main settings button shows the settings of the whole app
                    this.open_settings(Level::App, cx);
                } else if this.game.is_none() && page != Page::Help {
                    this.navigate(Page::Home, cx);
                } else {
                    this.navigate(page.clone(), cx);
                }
            }))
    }

    fn game_row(&mut self, idx: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let e = self.games[idx].clone();
        let g = e.game.clone();
        let page = self.current_page();
        let in_settings = page == Page::Settings && self.set.scope != Level::App;
        let selected = self.game.as_ref().map(|x| x.settings_identifier == g.settings_identifier).unwrap_or(false) && (page.is_game_page() || in_settings);
        let running = self.running.as_ref().map(|r| r.game.settings_identifier == g.settings_identifier).unwrap_or(false);
        let cover = g.icon_cdn_url().and_then(|u| self.images.get(&u));
        let fav = self.settings.favourite_games.contains(&g.settings_identifier);
        // downloads and installs for this game: a line and a thin bar under its name
        let busy = self.progress_of(&g.settings_identifier, None);
        let subtitle = if let Some((_, line)) = &busy {
            line.clone()
        } else if running {
            tr("Running").to_string()
        } else if selected {
            format!("{} · {}", self.profile, plural(self.mods.len(), "mod"))
        } else if e.detected {
            format!("{}{}", kastrel_core::ecosystem::platform_label(&e.platform), if g.is_server { " · Dedicated server" } else { "" })
        } else {
            tr("Added manually").to_string()
        };
        let sid = g.settings_identifier.clone();
        let sid_menu = sid.clone();
        let ws = cx.entity();
        let s = self.sidebar_progress();
        let text_op = (1. - 2. * s).clamp(0., 1.);
        let tip: SharedString = g.display_name.clone().into();
        // the row: the game itself is the button, its gear and play buttons sit beside it (no
        // button inside a button); the right-click menu belongs to the whole row
        div()
            .id(SharedString::from(format!("game-row-{sid}")))
            .group("game-row")
            .flex()
            .items_center()
            .pr_2()
            .rounded(px(10.))
            .when(selected, |d| d.bg(p.surface_active))
            .when(!selected, |d| d.hover(|s| s.bg(p.surface_hover)))
            .child(
        pressable(SharedString::from(format!("game-{sid}")))
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap_3()
            .p_1p5()
            .rounded(px(10.))
            .cursor_pointer()
            .accessibility_label(g.display_name.clone())
            .when(s > 0.5, |d| d.tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)))
            .on_click(cx.listener(move |this, _, _, cx| this.select_game(idx, cx)))
            .child(
                div()
                    .size(px(40.))
                    .rounded(px(8.))
                    .overflow_hidden()
                    .bg(p.surface_active)
                    .flex_shrink_0()
                    .when_some(cover, |d, path| d.child(img(path).size_full().rounded(px(8.)).object_fit(ObjectFit::Cover)))
                    .when(running, |d| d.border_2().border_color(p.accent))
                    // also seen in the icon rail, where the text is hidden
                    .when_some(busy.as_ref().map(|b| b.0), |d, pct| d.relative().child(div().absolute().left_0().right_0().bottom_0().h(px(4.)).bg(hsla(0., 0., 0., 0.55)).child(div().h_full().w(relative((pct / 100.).clamp(0.02, 1.))).bg(p.accent)))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .whitespace_nowrap()
                    .opacity(text_op)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).truncate().child(g.display_name.clone()))
                            .when(fav, |d| d.child(icon(IconName::Star).size_3().text_color(p.warning))),
                    )
                    .child(div().text_xs().text_color(if running || busy.is_some() { p.accent } else { p.dim }).truncate().child(subtitle))
                    .when_some(busy.as_ref().map(|b| b.0), |d, pct| d.child(div().mt_1().h(px(3.)).w_full().rounded_full().bg(p.surface_active).child(div().h_full().rounded_full().w(relative((pct / 100.).clamp(0.02, 1.))).bg(p.accent)))),
            )
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .invisible()
                    .group_hover("game-row", |s| s.visible())
                    .when(s > 0.01, |d| d.hidden())
                    .child(
                        pressable(SharedString::from(format!("gear-{sid}")))
                            .size(px(26.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(p.surface_active)
                            .hover(|s| s.bg(p.surface_hover).text_color(p.text))
                            .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new(tr("Settings of this game")).build(window, cx))
                            .child(icon(IconName::Settings).size_3p5())
                            .on_click(cx.listener({
                                let sid = sid.clone();
                                move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.open_game_settings(&sid, cx);
                                }
                            })),
                    )
                    .child(
                        pressable(SharedString::from(format!("play-{sid}")))
                            .size(px(26.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(p.surface_active)
                            .hover(|s| s.bg(p.accent).text_color(p.accent_fg))
                            .child(icon(IconName::Play).size_3p5())
                            .on_click(cx.listener({
                                let sid = sid.clone();
                                move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.select_game_sid(&sid, cx);
                                    this.launch(Mode::Modded, cx);
                                }
                            })),
                    ),
            )
            .context_menu(move |menu, _, _| {
                let w1 = ws.clone();
                let w2 = ws.clone();
                let w3 = ws.clone();
                let w4 = ws.clone();
                let w5 = ws.clone();
                let s1 = sid_menu.clone();
                let s2 = sid_menu.clone();
                let s3 = sid_menu.clone();
                let s4 = sid_menu.clone();
                let s5 = sid_menu.clone();
                menu.item(PopupMenuItem::new(tr("Play modded")).on_click(move |_, _, cx| {
                    w1.update(cx, |this, cx| {
                        this.select_game_sid(&s1, cx);
                        this.launch(Mode::Modded, cx)
                    })
                }))
                .item(PopupMenuItem::new(tr("Play vanilla")).on_click(move |_, _, cx| {
                    w2.update(cx, |this, cx| {
                        this.select_game_sid(&s2, cx);
                        this.launch(Mode::Vanilla, cx)
                    })
                }))
                .separator()
                .item(PopupMenuItem::new(if fav { tr("Remove from favourites") } else { tr("Add to favourites") }).on_click(move |_, _, cx| {
                    w3.update(cx, |this, cx| {
                        if let Some(i) = this.settings.favourite_games.iter().position(|x| *x == s3) {
                            this.settings.favourite_games.remove(i);
                        } else {
                            this.settings.favourite_games.push(s3.clone());
                        }
                        this.save_settings();
                        this.rebuild_games();
                        cx.notify();
                    })
                }))
                .item(PopupMenuItem::new(tr("Game settings")).icon(IconName::Settings).on_click(move |_, _, cx| {
                    w4.update(cx, |this, cx| this.open_game_settings(&s4, cx))
                }))
                .item(PopupMenuItem::new(tr("Hide from sidebar")).on_click(move |_, _, cx| {
                    w5.update(cx, |this, cx| {
                        this.settings.hidden_games.push(s5.clone());
                        this.settings.manual_games.retain(|x| *x != s5);
                        this.save_settings();
                        this.rebuild_games();
                        if this.sid() == s5 {
                            this.game = None;
                            this.navigate(Page::Home, cx);
                        }
                        cx.notify();
                    })
                }))
            })
    }

    // ------------------------------------------------------------------ sidebar search

    /// Indices of the sidebar's games that match the games search (all without one).
    pub fn visible_games(&self, cx: &App) -> Vec<usize> {
        let q = if self.games_search_open { self.games_search.read(cx).value().to_string() } else { String::new() };
        let keys = thunderstore::search_keys(&q);
        (0..self.games.len())
            .filter(|i| {
                let g = &self.games[*i].game;
                let hay = format!("{} {}", g.display_name, g.settings_identifier).to_lowercase();
                keys.iter().all(|k| hay.contains(k.as_str()))
            })
            .collect()
    }

    /// Open-out progress of the games search: 0 = only its icon, 1 = the whole field.
    fn games_search_progress(&self) -> f32 {
        let target = if self.games_search_open { 1. } else { 0. };
        match self.games_search_anim {
            None => target,
            Some((from, start)) => {
                let x = (start.elapsed().as_secs_f32() / SEARCH_ANIM_SECS).min(1.);
                from + (target - from) * (1. - (1. - x).powi(3))
            }
        }
    }

    pub fn open_games_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // in the icon rail there is no room for the field: bring the sidebar out first
        if self.settings.sidebar_collapsed {
            self.toggle_sidebar(cx);
        }
        if !self.games_search_open {
            let from = self.games_search_progress();
            self.games_search_open = true;
            self.games_search_anim = Some((from, Instant::now()));
        }
        self.games_search.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    pub fn close_games_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.games_search_open {
            return;
        }
        let from = self.games_search_progress();
        self.games_search_open = false;
        self.games_search_anim = Some((from, Instant::now()));
        self.games_search.update(cx, |s, cx| s.set_value("", window, cx));
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The row above the games: their count, the search that opens out of its icon, and "+".
    fn render_games_header(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal;
        if let Some((_, start)) = self.games_search_anim {
            if start.elapsed().as_secs_f32() >= SEARCH_ANIM_SECS {
                self.games_search_anim = None;
            } else {
                window.request_animation_frame();
            }
        }
        let s = self.sidebar_progress();
        let rail = s > 0.5;
        let text_op = (1. - 2. * s).clamp(0., 1.);
        let t = self.games_search_progress();
        let small_btn = |id: &'static str, ic: IconName| {
            pressable(id)
                .size(px(22.))
                .flex_shrink_0()
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .text_color(p.muted)
                .hover(|s| s.bg(p.surface_hover).text_color(p.text))
                .child(icon(ic).size_3p5())
        };
        let add = small_btn("add-game", IconName::Plus).tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new(tr("Add a game")).build(window, cx)).on_click(cx.listener(|this, _, _, cx| {
            this.show_all_games = true;
            this.navigate(Page::Home, cx)
        }));
        let search_btn = small_btn("search-games", IconName::Search)
            .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new(tr("Search games")).build(window, cx))
            .on_click(cx.listener(|this, _, window, cx| this.open_games_search(window, cx)));
        if rail {
            return div().pb_2().flex().flex_col().items_center().gap_1().child(search_btn).child(add).into_any_element();
        }
        // the field grows out of the icon's place to the left, over the count
        let field_w = (SIDEBAR_W - (SIDEBAR_W - SIDEBAR_RAIL) * s - 32. - 22. - 8.).max(22.);
        let w = 22. + (field_w - 22.) * t;
        let field = div()
            .absolute()
            .right_0()
            .top(px(-5.))
            .w(px(w))
            .h(px(32.))
            .opacity(t.clamp(0., 1.))
            .rounded(px(8.))
            .overflow_hidden()
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.close_games_search(window, cx);
                }
            }))
            .child(
                gpui_kit::component::input::Input::new(&self.games_search)
                    .small()
                    .prefix(icon(IconName::Search).size_3p5().text_color(p.dim))
                    .suffix(
                        pressable("close-games-search")
                            .cursor_pointer()
                            .text_color(p.dim)
                            .hover(|s| s.text_color(p.text))
                            .child(icon(IconName::Close).size_3p5())
                            .on_click(cx.listener(|this, _, window, cx| this.close_games_search(window, cx))),
                    ),
            );
        div()
            .px_4()
            .pb_2()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h(px(22.))
                    .flex()
                    .items_center()
                    .child(section_label(&p, format!("{} {}", self.games.len(), tr("installed games"))).whitespace_nowrap().opacity(text_op * (1. - 2. * t).clamp(0., 1.)))
                    .when(t < 0.02, |d| d.child(div().absolute().right_0().top_0().child(search_btn)))
                    .when(t >= 0.02, |d| d.child(field)),
            )
            .child(add)
            .into_any_element()
    }

    fn render_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        if let Some((_, start)) = self.sidebar_anim {
            if start.elapsed().as_secs_f32() >= SIDEBAR_ANIM_SECS {
                self.sidebar_anim = None;
            } else {
                window.request_animation_frame();
            }
        }
        let s = self.sidebar_progress();
        let text_op = (1. - 2. * s).clamp(0., 1.);
        let active_jobs = self.jobs.iter().filter(|j| j.active()).count();
        let visible = self.visible_games(cx);
        let searching = self.games_search_open && !self.games_search.read(cx).value().trim().is_empty();
        let mut rows: Vec<AnyElement> = visible.iter().map(|i| self.game_row(*i, cx).into_any_element()).collect();
        if rows.is_empty() && searching {
            rows.push(
                div()
                    .px_3()
                    .py_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .text_xs()
                    .text_color(p.dim)
                    .opacity(text_op)
                    .child(tr("No games match your search."))
                    .child(
                        Button::new("search-all-games").xsmall().ghost().icon(IconName::Search).label(tr("Search all supported games")).on_click(cx.listener(|this, _, window, cx| {
                            let q = this.games_search.read(cx).value().to_string();
                            this.home_search.update(cx, |s, cx| s.set_value(q, window, cx));
                            this.close_games_search(window, cx);
                            this.navigate(Page::Home, cx);
                        })),
                    )
                    .into_any_element(),
            );
        }
        let header = self.render_games_header(window, cx);
        div()
            .w(px(SIDEBAR_W - (SIDEBAR_W - SIDEBAR_RAIL) * s))
            .flex_shrink_0()
            .overflow_hidden()
            .h_full()
            .flex()
            .flex_col()
            .bg(p.sidebar)
            .border_r_1()
            .border_color(p.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_4()
                    .pt_4()
                    .pb_3()
                    .child(
                        div()
                            .size(px(34.))
                            .flex_shrink_0()
                            .rounded(px(10.))
                            .bg(p.accent)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(p.accent_fg)
                            .font_weight(FontWeight::BLACK)
                            .child("K"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .whitespace_nowrap()
                            .opacity(text_op)
                            .child(div().text_base().font_weight(FontWeight::BOLD).text_color(p.text).child("Kastrel"))
                            .child(div().text_xs().text_color(p.dim).child(tr("Thunderstore mod manager"))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .px_3()
                    .child(self.nav_item("nav-home", IconName::LayoutDashboard, tr("All games"), Page::Home, None, cx))
                    .child(self.nav_item("nav-dl", IconName::Download, "Downloads", Page::Downloads, (active_jobs > 0).then(|| active_jobs.to_string()), cx)),
            )
            .child(div().mx_4().my_3().h(px(1.)).bg(p.border))
            .child(header)
            .child(div().id("games-scroll").flex_1().overflow_y_scroll().px_2().child(div().flex().flex_col().gap_0p5().children(rows)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .p_3()
                    .border_t_1()
                    .border_color(p.border)
                    .child(self.nav_item("nav-set", IconName::Settings, tr("Settings"), Page::Settings, None, cx))
                    .child(self.nav_item("nav-help", IconName::CircleQuestionMark, tr("Help"), Page::Help, None, cx)),
            )
    }

    fn render_statusbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let sid = self.sid();
        let sync = self.sync.get(&sid).cloned().unwrap_or_default();
        let list = self.packages();
        let status: String = if let Some(l) = &sync.label {
            l.clone()
        } else if sync.loading_local {
            tr("Loading cached mod list…").into()
        } else if let Some(e) = &sync.error {
            format!("Mod list refresh failed: {}", e.message)
        } else if let Some(l) = &list {
            format!("{} {} · {}", fmt_count(l.len() as u64), tr("mods online"), l.updated.map(ago).unwrap_or_else(|| tr("never").into()))
        } else if self.game.is_some() {
            tr("Mod list not loaded").into()
        } else {
            String::new()
        };
        let job = self.jobs.iter().rev().find(|j| j.active());
        div()
            .h(px(28.))
            .flex()
            .items_center()
            .justify_between()
            .px_4()
            .border_t_1()
            .border_color(p.border)
            .text_xs()
            .text_color(p.dim)
            // a long status (an error, say) is cut short; what is on the right always stays in view
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(sync.running || sync.loading_local, |d| d.child(gpui_kit::component::spinner::Spinner::new().xsmall()))
                    .when(sync.error.is_some(), |d| d.text_color(p.warning))
                    .child(div().min_w_0().truncate().child(status)),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .pl_4()
                    .flex()
                    .items_center()
                    .gap_3()
                    .when_some(job, |d, j| {
                        let t = match &j.state {
                            JobState::Downloading { name, pct, extracting, .. } => {
                                format!("{} {name} {pct:.0}%", if *extracting { tr("Extracting") } else { tr("Downloading") })
                            }
                            JobState::Installing { i, n, name } => format!("{} {name} ({}/{n})", tr("Installing"), i + 1),
                            _ => format!("{}: {}", tr("Waiting"), j.title),
                        };
                        d.child(div().flex().items_center().gap_1p5().child(icon(IconName::Download).size_3().text_color(p.accent)).child(t))
                    })
                    .when_some(self.undo.last(), |d, u| d.child(format!("{} {}", tr("Undo with Ctrl+Z:"), u.label())))
                    .children(self.render_update_hint(cx))
                    .child(format!("v{}", kastrel_core::APP_VERSION)),
            )
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = match &self.game {
            Some(g) => format!("{} ({}) · Kastrel", g.display_name, self.profile),
            None => "Kastrel".to_string(),
        };
        if title != self.last_title {
            window.set_window_title(&title);
            self.last_title = title;
        }
        if gpui_kit::component::ActiveTheme::theme(&**cx).button_primary != self.pal.accent {
            theme::apply(&self.pal, cx);
        }
        // another game or profile with its own theme or transparency
        if std::mem::take(&mut self.backdrop_dirty) {
            let (dark, _, transparent) = self.look.clone();
            // after the frame, like the first backdrop the window got at start
            window.on_next_frame(move |w, _| {
                crate::platform_win::apply_backdrop(w, if transparent { crate::platform_win::Backdrop::Acrylic } else { crate::platform_win::Backdrop::Mica }, dark)
            });
        }
        if self.needs_refresh || !self.offered_r2 || !self.pending_errors.is_empty() || !self.pending_toasts.is_empty() || !self.pending_profile_toasts.is_empty() || self.set.exported_code.is_some() || self.set.import_pending.is_some() || self.set.local_import_pending.is_some() {
            cx.defer_in(window, |this, window, cx| this.flush_ui(window, cx));
        }
        let p = self.pal;
        let mut page = self.current_page();
        if self.game.is_none() && !matches!(page, Page::Home | Page::Settings | Page::Help | Page::Downloads) {
            page = Page::Home;
        }
        let content: AnyElement = match &page {
            Page::Home => self.render_home(window, cx).into_any_element(),
            Page::Installed => self.render_installed(window, cx).into_any_element(),
            Page::Browse => self.render_browse(window, cx).into_any_element(),
            Page::Configs | Page::ConfigEdit(_) => self.render_configs(window, cx).into_any_element(),
            Page::Downloads => self.render_downloads(window, cx).into_any_element(),
            Page::Settings => self.render_settings(window, cx).into_any_element(),
            Page::Help => self.render_help(window, cx).into_any_element(),
        };
        let detail = self.render_mod_detail(cx);
        div()
            .id("workspace")
            .key_context("Workspace")
            .relative()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .bg(p.window)
            .text_color(p.text)
            .font_family(".SystemUIFont")
            .on_action(cx.listener(Self::do_undo))
            .on_action(cx.listener(Self::do_redo))
            .on_action(cx.listener(|this, _: &GoBack, _, cx| this.back(cx)))
            .on_action(cx.listener(|this, _: &GoForward, _, cx| this.forward(cx)))
            .on_action(cx.listener(|this, _: &OpenSettings, _, cx| this.open_settings(Level::App, cx)))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| this.toggle_sidebar(cx)))
            .on_action(cx.listener(|this, _: &Refresh, _, cx| {
                if let Some(g) = this.game.clone() {
                    this.start_sync(&g, false);
                    this.reload_mods();
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| this.focus_search(window, cx)))
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Back), cx.listener(|this, _, _, cx| this.back(cx)))
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Forward), cx.listener(|this, _, _, cx| this.forward(cx)))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| this.on_files_dropped(paths.paths().to_vec(), window, cx)))
            .child(self.render_sidebar(window, cx))
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .bg(p.content)
                    .child(self.render_titlebar(cx))
                    .when(page.is_game_page() && self.game.is_some(), |d| d.child(self.render_game_header(window, cx)))
                    .child(div().flex_1().min_h_0().child(content))
                    .child(self.render_statusbar(cx)),
            )
            .children(detail)
    }
}

impl Workspace {
    fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.current_page() {
            Page::Installed => self.inst.search.update(cx, |s, cx| s.focus(window, cx)),
            Page::Browse => self.browse.search.update(cx, |s, cx| s.focus(window, cx)),
            Page::Configs => self.cfg.search.update(cx, |s, cx| s.focus(window, cx)),
            Page::Settings => self.set.search.update(cx, |s, cx| s.focus(window, cx)),
            Page::Home => self.home_search.update(cx, |s, cx| s.focus(window, cx)),
            // pages without a search of their own search the games in the sidebar
            _ => self.open_games_search(window, cx),
        }
    }

    fn on_files_dropped(&mut self, files: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if self.game.is_none() {
            self.error(Error::new(tr("No game selected"), tr("Select a game before dropping files.")));
            cx.notify();
            return;
        }
        for f in files {
            let l = f.to_string_lossy().to_lowercase();
            if l.ends_with(".r2z") || l.ends_with(".r2x") {
                self.load_import_file(f);
            } else {
                crate::dialogs::local_import(cx.entity(), f, window, cx);
            }
        }
        cx.notify();
    }

    pub fn load_import_file(&mut self, f: PathBuf) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = kastrel_core::export::read_profile_file(&f).map(|fmt| (f.clone(), fmt));
            let _ = tx.send(Msg::ImportLoaded(r));
        });
    }
}

#[cfg(test)]
#[path = "tests/workspace.rs"]
mod tests;
