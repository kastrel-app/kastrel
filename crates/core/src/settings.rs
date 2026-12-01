//! Persisted settings (same fields/defaults as r2modman, stored as JSON files).
use crate::paths::Paths;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct GlobalSettings {
    pub dark_theme: bool,
    /// Data folder override; empty => default.
    pub data_directory: String,
    pub expanded_cards: bool,
    pub funky_mode_enabled: bool,
    pub ignore_cache: bool,
    pub steam_directory: Option<String>,
    /// settingsIdentifier of the last game.
    pub last_selected_game: Option<String>,
    pub favourite_games: Vec<String>,
    pub default_game: Option<String>,
    pub default_store: Option<String>,
    pub preview_panel_width: f32,
    pub locale: String,
    // ---- Kastrel extras ----
    /// Hide to tray while a game is running and restore when it exits.
    pub tray_while_playing: bool,
    /// Closing the window keeps the app in the tray.
    pub close_to_tray: bool,
    /// Games the user added manually (settingsIdentifier) although not detected.
    pub manual_games: Vec<String>,
    /// Games hidden from the sidebar.
    pub hidden_games: Vec<String>,
    pub show_all_games: bool,
    pub accent: String,
    pub transparency: bool,
    pub r2modman_import_offered: bool,
    pub window_width: f32,
    pub window_height: f32,
    pub window_maximized: bool,
    /// Per-game mod storage folder (internal folder name -> path), e.g. on another drive.
    pub game_storage: std::collections::HashMap<String, String>,
    /// Sidebar shown as a narrow icon rail.
    pub sidebar_collapsed: bool,
    /// Look for a new release on start (at most once a day).
    pub check_updates: bool,
    /// Unix time of the last update check.
    pub last_update_check: i64,
    /// Release tag the user chose to skip.
    pub skipped_update: String,
    /// The Archipelago overlay over a running game.
    pub overlay: OverlaySettings,
    /// A note in the corner of the game when someone dies with DeathLink.
    pub deathlink_notes: bool,
    /// How the Archipelago companion shows up while playing ("overlay", "window", "off");
    /// a game can choose differently in its own settings.
    pub companion_form: String,
}

/// The Archipelago overlay: a see-through companion over the game, called up by a key.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct OverlaySettings {
    /// Key combination such as "Shift+F2".
    pub hotkey: String,
    /// How solid it is, from 0.3 (mostly see-through) to 1.
    pub opacity: f32,
    /// Stays in view over the game after the key is pressed again, letting clicks through.
    pub pinned: bool,
    /// "side" (columns at the right of the game's window) or "full" (over the whole game).
    /// "compact" (a small panel) is still understood, but not offered any more.
    pub layout: String,
    /// Place: distance from the right and the top edge of the game's window, in layout
    /// pixels. The side bar only uses the first.
    pub right: i32,
    pub top: i32,
    /// The chat column next to the companion is open.
    pub chat_open: bool,
}

impl Default for OverlaySettings {
    fn default() -> Self {
        // Shift+F2 is taken by none of Steam (Shift+Tab), Discord (Shift+`), NVIDIA (Alt+Z,
        // Alt+F1, Alt+F2) or the Xbox Game Bar (Win+G)
        Self { hotkey: "Shift+F2".into(), opacity: 0.92, pinned: false, layout: "side".into(), right: 0, top: 0, chat_open: true }
    }
}

impl Default for GlobalSettings {
    fn default() -> Self {
        Self {
            dark_theme: true,
            data_directory: String::new(),
            expanded_cards: false,
            funky_mode_enabled: false,
            ignore_cache: false,
            steam_directory: None,
            last_selected_game: None,
            favourite_games: vec![],
            default_game: None,
            default_store: None,
            preview_panel_width: 450.0,
            locale: "en".into(),
            tray_while_playing: true,
            close_to_tray: false,
            manual_games: vec![],
            hidden_games: vec![],
            show_all_games: false,
            accent: "green".into(),
            transparency: true,
            r2modman_import_offered: false,
            window_width: 1280.0,
            window_height: 800.0,
            window_maximized: false,
            game_storage: Default::default(),
            sidebar_collapsed: false,
            check_updates: true,
            last_update_check: 0,
            skipped_update: String::new(),
            overlay: OverlaySettings::default(),
            deathlink_notes: true,
            companion_form: "overlay".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SortBy {
    #[default]
    Custom,
    ModName,
    Author,
    InstallDate,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SortDirection {
    #[default]
    Standard,
    Reverse,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DisabledPosition {
    None,
    #[default]
    Custom,
    First,
    Last,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct GameSettings {
    pub game_directory: Option<String>,
    pub installed_disable_position: DisabledPosition,
    pub installed_sort_by: SortBy,
    pub installed_sort_direction: SortDirection,
    pub last_selected_profile: String,
    pub launch_parameters: String,
    pub linked_files: Vec<String>,
    pub launch_type: String,
    pub last_selected_platform: Option<String>,
    // ---- Kastrel extras
    /// Settings this game has set differently from the app's.
    pub overrides: Overrides,
    /// Version of this file's layout; see [`GAME_SETTINGS_VERSION`]. Files without it are 1.
    #[serde(default = "legacy_version")]
    pub settings_version: u32,
    /// Version 1 kept the game's own Archipelago settings here. They are read from old files
    /// and moved into `overrides` on load; never written any more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub companion_form: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overlay_hotkey: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deathlink_notes: Option<bool>,
}

/// Layout of the game settings files. 1: Archipelago choices in fields of their own.
/// 2: every choice that differs from the app's in `overrides`.
pub const GAME_SETTINGS_VERSION: u32 = 2;

fn legacy_version() -> u32 {
    1
}

impl Default for GameSettings {
    fn default() -> Self {
        Self {
            game_directory: None,
            installed_disable_position: DisabledPosition::Custom,
            installed_sort_by: SortBy::Custom,
            installed_sort_direction: SortDirection::Standard,
            last_selected_profile: "Default".into(),
            launch_parameters: String::new(),
            linked_files: vec![],
            launch_type: "Auto".into(),
            last_selected_platform: None,
            overrides: Overrides::default(),
            settings_version: GAME_SETTINGS_VERSION,
            companion_form: None,
            overlay_hotkey: None,
            deathlink_notes: None,
        }
    }
}

// ---------------------------------------------------------------- settings in layers

/// A setting that a game, or a single profile of a game, can set differently from the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    DarkTheme,
    Accent,
    Transparency,
    ExpandedCards,
    FunkyMode,
    IgnoreCache,
    TrayWhilePlaying,
    CompanionForm,
    OverlayHotkey,
    DeathlinkNotes,
    /// Belongs to the game (there is no app value); a profile can use other arguments.
    LaunchParameters,
}

impl Key {
    pub const ALL: [Key; 11] = [
        Key::DarkTheme,
        Key::Accent,
        Key::Transparency,
        Key::ExpandedCards,
        Key::FunkyMode,
        Key::IgnoreCache,
        Key::TrayWhilePlaying,
        Key::CompanionForm,
        Key::OverlayHotkey,
        Key::DeathlinkNotes,
        Key::LaunchParameters,
    ];
}

/// Where a setting is chosen: for the whole app, for one game or for one profile of a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    App,
    Game,
    Profile,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Bool(bool),
    Text(String),
}

impl Value {
    pub fn as_bool(&self) -> bool {
        matches!(self, Value::Bool(true))
    }
    pub fn as_text(&self) -> &str {
        match self {
            Value::Text(t) => t,
            Value::Bool(_) => "",
        }
    }
}

/// The settings a game or a profile has chosen differently; `None` follows the level above.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Overrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dark_theme: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transparency: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expanded_cards: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub funky_mode_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ignore_cache: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tray_while_playing: Option<bool>,
    /// "overlay", "window" or "off".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub companion_form: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overlay_hotkey: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deathlink_notes: Option<bool>,
    /// Profiles only: launch arguments instead of the game's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub launch_parameters: Option<String>,
}

impl Overrides {
    pub fn get(&self, k: Key) -> Option<Value> {
        let b = |v: &Option<bool>| v.map(Value::Bool);
        let t = |v: &Option<String>| v.clone().map(Value::Text);
        match k {
            Key::DarkTheme => b(&self.dark_theme),
            Key::Accent => t(&self.accent),
            Key::Transparency => b(&self.transparency),
            Key::ExpandedCards => b(&self.expanded_cards),
            Key::FunkyMode => b(&self.funky_mode_enabled),
            Key::IgnoreCache => b(&self.ignore_cache),
            Key::TrayWhilePlaying => b(&self.tray_while_playing),
            Key::CompanionForm => t(&self.companion_form),
            Key::OverlayHotkey => t(&self.overlay_hotkey),
            Key::DeathlinkNotes => b(&self.deathlink_notes),
            Key::LaunchParameters => t(&self.launch_parameters),
        }
    }

    /// Set (`Some`) or clear (`None`) a setting; a value of the wrong kind is ignored.
    pub fn set(&mut self, k: Key, v: Option<Value>) {
        let b = |slot: &mut Option<bool>, v: Option<Value>| match v {
            None => *slot = None,
            Some(Value::Bool(x)) => *slot = Some(x),
            Some(Value::Text(_)) => {}
        };
        let t = |slot: &mut Option<String>, v: Option<Value>| match v {
            None => *slot = None,
            Some(Value::Text(x)) => *slot = Some(x),
            Some(Value::Bool(_)) => {}
        };
        match k {
            Key::DarkTheme => b(&mut self.dark_theme, v),
            Key::Accent => t(&mut self.accent, v),
            Key::Transparency => b(&mut self.transparency, v),
            Key::ExpandedCards => b(&mut self.expanded_cards, v),
            Key::FunkyMode => b(&mut self.funky_mode_enabled, v),
            Key::IgnoreCache => b(&mut self.ignore_cache, v),
            Key::TrayWhilePlaying => b(&mut self.tray_while_playing, v),
            Key::CompanionForm => t(&mut self.companion_form, v),
            Key::OverlayHotkey => t(&mut self.overlay_hotkey, v),
            Key::DeathlinkNotes => b(&mut self.deathlink_notes, v),
            Key::LaunchParameters => t(&mut self.launch_parameters, v),
        }
    }

    pub fn is_set(&self, k: Key) -> bool {
        self.get(k).is_some()
    }

    /// How many settings are chosen here.
    pub fn count(&self) -> usize {
        Key::ALL.iter().filter(|k| self.is_set(**k)).count()
    }

    pub fn is_empty(&self) -> bool {
        self.count() == 0
    }

    /// Profile settings live with the profile, in the part that stays on this computer
    /// (`<profile>/_state/kastrel-local/settings.json`): they follow renames and copies of
    /// the profile but are not part of shared codes and files.
    pub fn profile_file(profile: &std::path::Path) -> PathBuf {
        profile.join("_state").join("kastrel-local").join("settings.json")
    }

    pub fn load_profile(profile: &std::path::Path) -> Self {
        read_json(&Self::profile_file(profile))
    }

    /// Writes the profile's settings; with none chosen the file is removed.
    pub fn save_profile(&self, profile: &std::path::Path) -> crate::Result<()> {
        let f = Self::profile_file(profile);
        if self.is_empty() {
            if f.exists() {
                std::fs::remove_file(&f)?;
            }
            return Ok(());
        }
        write_json(&f, self)
    }
}

impl GlobalSettings {
    /// The app's value of a layered setting.
    pub fn get(&self, k: Key) -> Value {
        match k {
            Key::DarkTheme => Value::Bool(self.dark_theme),
            Key::Accent => Value::Text(self.accent.clone()),
            Key::Transparency => Value::Bool(self.transparency),
            Key::ExpandedCards => Value::Bool(self.expanded_cards),
            Key::FunkyMode => Value::Bool(self.funky_mode_enabled),
            Key::IgnoreCache => Value::Bool(self.ignore_cache),
            Key::TrayWhilePlaying => Value::Bool(self.tray_while_playing),
            Key::CompanionForm => Value::Text(self.companion_form.clone()),
            Key::OverlayHotkey => Value::Text(self.overlay.hotkey.clone()),
            Key::DeathlinkNotes => Value::Bool(self.deathlink_notes),
            Key::LaunchParameters => Value::Text(String::new()),
        }
    }

    pub fn set(&mut self, k: Key, v: Value) {
        match (k, v) {
            (Key::DarkTheme, Value::Bool(x)) => self.dark_theme = x,
            (Key::Accent, Value::Text(x)) => self.accent = x,
            (Key::Transparency, Value::Bool(x)) => self.transparency = x,
            (Key::ExpandedCards, Value::Bool(x)) => self.expanded_cards = x,
            (Key::FunkyMode, Value::Bool(x)) => self.funky_mode_enabled = x,
            (Key::IgnoreCache, Value::Bool(x)) => self.ignore_cache = x,
            (Key::TrayWhilePlaying, Value::Bool(x)) => self.tray_while_playing = x,
            (Key::CompanionForm, Value::Text(x)) => self.companion_form = x,
            (Key::OverlayHotkey, Value::Text(x)) => self.overlay.hotkey = x,
            (Key::DeathlinkNotes, Value::Bool(x)) => self.deathlink_notes = x,
            // launch arguments belong to games; other combinations are of the wrong kind
            _ => {}
        }
    }
}

impl GameSettings {
    /// The game's own value of a layered setting, if it chose one. The game always owns its
    /// launch arguments.
    pub fn get(&self, k: Key) -> Option<Value> {
        match k {
            Key::LaunchParameters => Some(Value::Text(self.launch_parameters.clone())),
            _ => self.overrides.get(k),
        }
    }

    pub fn set(&mut self, k: Key, v: Option<Value>) {
        match k {
            Key::LaunchParameters => self.launch_parameters = v.map(|v| v.as_text().to_string()).unwrap_or_default(),
            _ => self.overrides.set(k, v),
        }
    }
}

/// The value of `k` as seen at `level` (a profile sees its game's and the app's choices),
/// and the level it was chosen at.
pub fn resolve(k: Key, level: Level, app: &GlobalSettings, game: Option<&GameSettings>, profile: Option<&Overrides>) -> (Value, Level) {
    if level >= Level::Profile {
        if let Some(v) = profile.and_then(|p| p.get(k)) {
            return (v, Level::Profile);
        }
    }
    if level >= Level::Game {
        if let Some(v) = game.and_then(|g| g.get(k)) {
            return (v, Level::Game);
        }
    }
    (app.get(k), Level::App)
}

/// Every layered setting as it applies to a profile of a game (or to the app without one).
#[derive(Debug, Clone, PartialEq)]
pub struct Effective {
    pub dark_theme: bool,
    pub accent: String,
    pub transparency: bool,
    pub expanded_cards: bool,
    pub funky_mode_enabled: bool,
    pub ignore_cache: bool,
    pub tray_while_playing: bool,
    pub companion_form: String,
    pub overlay_hotkey: String,
    pub deathlink_notes: bool,
    pub launch_parameters: String,
}

impl Effective {
    pub fn of(app: &GlobalSettings, game: Option<&GameSettings>, profile: Option<&Overrides>) -> Self {
        let level = if profile.is_some() { Level::Profile } else if game.is_some() { Level::Game } else { Level::App };
        let v = |k| resolve(k, level, app, game, profile).0;
        Self {
            dark_theme: v(Key::DarkTheme).as_bool(),
            accent: v(Key::Accent).as_text().to_string(),
            transparency: v(Key::Transparency).as_bool(),
            expanded_cards: v(Key::ExpandedCards).as_bool(),
            funky_mode_enabled: v(Key::FunkyMode).as_bool(),
            ignore_cache: v(Key::IgnoreCache).as_bool(),
            tray_while_playing: v(Key::TrayWhilePlaying).as_bool(),
            companion_form: v(Key::CompanionForm).as_text().to_string(),
            overlay_hotkey: v(Key::OverlayHotkey).as_text().to_string(),
            deathlink_notes: v(Key::DeathlinkNotes).as_bool(),
            launch_parameters: v(Key::LaunchParameters).as_text().to_string(),
        }
    }
}

fn read_json<T: for<'de> Deserialize<'de> + Default>(p: &PathBuf) -> T {
    std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok()).unwrap_or_default()
}

fn write_json<T: Serialize>(p: &PathBuf, v: &T) -> crate::Result<()> {
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(v)?)?;
    std::fs::rename(&tmp, p)?;
    Ok(())
}

impl GlobalSettings {
    pub fn load(app_dir: &std::path::Path) -> Self {
        read_json(&app_dir.join("settings.json"))
    }
    pub fn save(&self, app_dir: &std::path::Path) -> crate::Result<()> {
        write_json(&app_dir.join("settings.json"), self)
    }
}

impl GameSettings {
    pub fn file(paths: &Paths, settings_identifier: &str) -> PathBuf {
        paths.game_settings_dir().join(format!("{settings_identifier}.json"))
    }

    /// Reads the game's settings, bringing files of older versions up to date (the old file
    /// is kept next to it as `.json.v1.bak`).
    pub fn load(paths: &Paths, settings_identifier: &str) -> Self {
        let file = Self::file(paths, settings_identifier);
        let mut s: Self = read_json(&file);
        if s.migrate() && file.exists() {
            let backup = file.with_extension(format!("json.v{}.bak", legacy_version()));
            if !backup.exists() {
                let _ = std::fs::copy(&file, &backup);
            }
            if let Err(e) = write_json(&file, &s) {
                log::warn!("could not save the updated settings of {settings_identifier}: {e}");
            }
        }
        s
    }

    pub fn save(&self, paths: &Paths, settings_identifier: &str) -> crate::Result<()> {
        write_json(&Self::file(paths, settings_identifier), self)
    }

    /// Moves settings kept in the places of older versions to where they are kept now.
    /// Returns whether anything changed; running it again changes nothing.
    pub fn migrate(&mut self) -> bool {
        let legacy = self.companion_form.is_some() || self.overlay_hotkey.is_some() || self.deathlink_notes.is_some();
        if self.settings_version >= GAME_SETTINGS_VERSION && !legacy {
            return false;
        }
        // a choice made in the new place wins over a leftover in the old one
        if let Some(v) = self.companion_form.take() {
            self.overrides.companion_form.get_or_insert(v);
        }
        if let Some(v) = self.overlay_hotkey.take() {
            self.overrides.overlay_hotkey.get_or_insert(v);
        }
        if let Some(v) = self.deathlink_notes.take() {
            self.overrides.deathlink_notes.get_or_insert(v);
        }
        self.settings_version = GAME_SETTINGS_VERSION;
        true
    }
}

#[cfg(test)]
#[path = "tests/settings.rs"]
mod tests;
