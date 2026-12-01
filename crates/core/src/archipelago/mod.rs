//! Archipelago (multiworld randomizer) support.
//!
//! A profile can carry Archipelago connection data. Per game a [`recipe::Recipe`] says how
//! that data reaches the game's own Archipelago mod: by writing the mod's config file, through
//! the bridge plugin (calls the mod's connect function), or not at all (the user connects by
//! hand and Kastrel only shows the data).
//!
//! The data lives in `<profile>/_state/kastrel-local/`, which never goes into exports.
pub mod art;
pub mod client;
pub mod connect;
pub mod proxy;
pub mod recipe;
pub mod tree;
mod ws;

use crate::ecosystem::Game;
use crate::{cfg, fsutil, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub use recipe::{Recipe, Recipes};

/// Folder inside a profile for data that must stay on this computer.
pub const LOCAL_DIR: &str = "_state/kastrel-local";
const PROFILE_FILE: &str = "archipelago.json";
const BRIDGE_FILE: &str = "archipelago-bridge.txt";
const BRIDGE_DIR: &str = "Kastrel-ArchipelagoBridge";
const BRIDGE_DLL: &str = "KastrelArchipelagoBridge.dll";
/// Version of the embedded bridge plugin (see `bridge/KastrelArchipelagoBridge.csproj`).
pub const BRIDGE_VERSION: &str = "1.0.0";
static BRIDGE_BYTES: &[u8] = include_bytes!("../../assets/KastrelArchipelagoBridge.dll");

/// Who connects the game to the multiworld. In most co-op games only the host does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    #[default]
    Host,
    Join,
}

/// How the companion shows up while an Archipelago game is played.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CompanionForm {
    /// An overlay over the game, called up with a key.
    #[default]
    Overlay,
    /// A window of its own that opens when the game starts.
    Window,
    /// Nothing by itself; the companion can still be opened by hand.
    Off,
}

impl CompanionForm {
    pub fn name(self) -> &'static str {
        match self {
            Self::Overlay => "overlay",
            Self::Window => "window",
            Self::Off => "off",
        }
    }
    pub fn from_name(name: &str) -> Self {
        match name {
            "window" => Self::Window,
            "off" => Self::Off,
            _ => Self::Overlay,
        }
    }
}

/// Archipelago settings of one profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ApProfile {
    pub enabled: bool,
    pub host: String,
    /// 0 = not set yet.
    pub port: u16,
    pub slot: String,
    pub password: String,
    pub role: Role,
    /// Connect the game automatically where a recipe allows it.
    pub auto_connect: bool,
    /// Players of the room as (slot name, game), remembered from the last successful look so
    /// the slot can be picked from a list.
    pub known_slots: Vec<(String, String)>,
    /// Local port of Kastrel's proxy for this profile (0 = none chosen yet). It stays the same,
    /// because saves and configs of the game remember the address they connected to.
    pub proxy_port: u16,
}

impl Default for ApProfile {
    fn default() -> Self {
        Self {
            enabled: false,
            host: String::new(),
            port: 0,
            slot: String::new(),
            password: String::new(),
            role: Role::Host,
            auto_connect: true,
            known_slots: vec![],
            proxy_port: 0,
        }
    }
}

impl ApProfile {
    /// Host and port are known.
    pub fn has_server(&self) -> bool {
        !self.host.trim().is_empty() && self.port != 0
    }
    /// Everything needed to log in is known (the password may be empty).
    pub fn is_complete(&self) -> bool {
        self.has_server() && !self.slot.trim().is_empty()
    }
    pub fn address(&self) -> String {
        if self.has_server() { format!("{}:{}", self.host.trim(), self.port) } else { self.host.trim().to_string() }
    }
}

pub fn local_dir(profile: &Path) -> PathBuf {
    profile.join("_state").join("kastrel-local")
}

pub fn load(profile: &Path) -> ApProfile {
    fs::read_to_string(local_dir(profile).join(PROFILE_FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save(profile: &Path, ap: &ApProfile) -> Result<()> {
    let d = local_dir(profile);
    fs::create_dir_all(&d)?;
    fs::write(d.join(PROFILE_FILE), serde_json::to_string_pretty(ap)?)?;
    Ok(())
}

/// Accepts `host:port`, `ws://host:port`, `wss://host:port/` and a pasted `/connect host:port`.
/// A missing port gives `(host, 0)`.
pub fn parse_address(input: &str) -> Option<(String, u16)> {
    let mut s = input.trim();
    if let Some(rest) = s.strip_prefix("/connect") {
        s = rest.trim();
    }
    for p in ["wss://", "ws://", "https://", "http://"] {
        if s.len() >= p.len() && s[..p.len()].eq_ignore_ascii_case(p) {
            s = &s[p.len()..];
        }
    }
    let s = s.split(['/', ' ', '?']).next().unwrap_or("").trim();
    if s.is_empty() {
        return None;
    }
    match s.rsplit_once(':') {
        Some((h, p)) if !h.is_empty() => match p.parse::<u16>() {
            Ok(port) => Some((h.to_string(), port)),
            Err(_) if p.is_empty() => Some((h.to_string(), 0)),
            Err(_) => None,
        },
        Some(_) => None,
        None => Some((s.to_string(), 0)),
    }
}

/// How the connection data reaches the game for this profile, for display in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// The game connects by itself on start.
    Automatic,
    /// The mod's own connection menu is filled in, the user confirms there.
    Prefilled,
    /// The user types the data in the game.
    Manual,
}

/// The game on this computer connects to the multiworld (it does not when the player only
/// joins a friend's lobby in a game where the host holds the connection).
pub fn connects_here(game: &Game, ap: &ApProfile, recipes: &Recipes) -> bool {
    let host_only = match connect::Index::current().entry_for(game) {
        Some(e) => e.host_only,
        None => recipes.for_game(game).is_none_or(|r| r.host_only),
    };
    ap.enabled && ap.is_complete() && !(ap.role == Role::Join && host_only)
}

/// The connection as the game gets it. With a proxy port that is Kastrel's local proxy, which
/// logs in with the real slot and password itself, so the game needs neither to be right.
pub fn game_side(ap: &ApProfile) -> ApProfile {
    if ap.proxy_port == 0 {
        return ap.clone();
    }
    ApProfile { host: "127.0.0.1".into(), port: ap.proxy_port, password: String::new(), ..ap.clone() }
}

pub fn delivery(game: &Game, ap: &ApProfile, recipes: &Recipes) -> Delivery {
    if let Some(e) = connect::Index::current().entry_for(game) {
        let joining = ap.role == Role::Join && e.host_only;
        return if ap.auto_connect && !joining { Delivery::Automatic } else { Delivery::Manual };
    }
    let Some(r) = recipes.for_game(game) else { return Delivery::Manual };
    if ap.role == Role::Join && r.host_only {
        return Delivery::Manual;
    }
    if ap.auto_connect && r.bridge.as_ref().is_some_and(|b| b.supports(game)) {
        Delivery::Automatic
    } else if r.config.is_some() {
        Delivery::Prefilled
    } else {
        Delivery::Manual
    }
}

/// What [`prepare_launch`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Prepared {
    pub config_written: bool,
    pub bridge_active: bool,
    /// The connect file for the game's mods is in place (Archipelago Connect).
    pub connect_file: bool,
}

/// Bring the profile's files in line with its Archipelago settings. Called before every modded
/// start and after the settings change; also removes everything again when Archipelago is off.
pub fn prepare_launch(profile: &Path, game: &Game, ap: &ApProfile, recipes: &Recipes) -> Result<Prepared> {
    prepare_launch_with(profile, game, ap, recipes, &connect::Index::current())
}

pub fn prepare_launch_with(profile: &Path, game: &Game, ap: &ApProfile, recipes: &Recipes, index: &connect::Index) -> Result<Prepared> {
    // a game in the Archipelago Connect index: its mods read the connect file; no recipe, no bridge
    if let Some(entry) = index.entry_for(game) {
        let mut out = Prepared::default();
        let here = ap.enabled && ap.is_complete() && !(ap.role == Role::Join && entry.host_only);
        if here && ap.auto_connect {
            connect::write_connect_file(profile, &game_side(ap), ap, &entry.archipelago_game)?;
            out.connect_file = true;
        } else {
            connect::remove_connect_file(profile)?;
        }
        fsutil::remove_file_if_exists(&local_dir(profile).join(BRIDGE_FILE))?;
        fsutil::remove_dir_if_exists(&profile.join("BepInEx").join("plugins").join(BRIDGE_DIR))?;
        return Ok(out);
    }
    connect::remove_connect_file(profile)?;
    let mut out = Prepared::default();
    let recipe = recipes.for_game(game);
    let bridge_file = local_dir(profile).join(BRIDGE_FILE);
    let plugin_dir = profile.join("BepInEx").join("plugins").join(BRIDGE_DIR);
    let wanted = ap.enabled && ap.is_complete();
    // what the game is told: the local proxy where one is set up, else the server itself
    let real = ap;
    let ap = &if connects_here(game, real, recipes) { game_side(real) } else { real.clone() };

    if let (true, Some(c)) = (wanted, recipe.and_then(|r| r.config.as_ref())) {
        if let Some(file) = fsutil::safe_join(profile, &c.file) {
            let text = fs::read_to_string(&file).unwrap_or_default();
            let mut t = text.clone();
            for (key, value) in [(&c.host, ap.host.trim().to_string()), (&c.port, ap.port.to_string()), (&c.password, ap.password.clone()), (&c.slot, ap.slot.trim().to_string())] {
                if !key.is_empty() {
                    t = cfg::set_value(&t, &c.section, key, &value);
                }
            }
            if t != text {
                if let Some(p) = file.parent() {
                    fs::create_dir_all(p)?;
                }
                fs::write(&file, t.trim_start_matches('\n'))?;
            }
            out.config_written = true;
        }
    }

    let bridge = recipe.and_then(|r| r.bridge.as_ref().map(|b| (r, b))).filter(|(r, b)| {
        wanted && ap.auto_connect && b.supports(game) && !(ap.role == Role::Join && r.host_only)
    });
    match bridge {
        Some((_, b)) => {
            fs::create_dir_all(local_dir(profile))?;
            fs::write(&bridge_file, b.instructions(ap))?;
            fs::create_dir_all(&plugin_dir)?;
            let dll = plugin_dir.join(BRIDGE_DLL);
            if fs::read(&dll).map(|cur| cur != BRIDGE_BYTES).unwrap_or(true) {
                fs::write(&dll, BRIDGE_BYTES)?;
            }
            out.bridge_active = true;
        }
        None => {
            fsutil::remove_file_if_exists(&bridge_file)?;
            fsutil::remove_dir_if_exists(&plugin_dir)?;
        }
    }
    Ok(out)
}

/// The connection the game's Archipelago mod currently has in its config file (for example
/// from connecting in the game before the profile was set up in Kastrel).
pub fn read_mod_config(profile: &Path, recipe: &Recipe) -> Option<ApProfile> {
    let c = recipe.config.as_ref()?;
    let text = fs::read_to_string(fsutil::safe_join(profile, &c.file)?).ok()?;
    let sections = cfg::parse(text.trim_start_matches('\u{feff}'));
    let get = |key: &str| -> String {
        sections.iter().filter(|s| s.name == c.section).flat_map(|s| &s.entries).find(|e| e.name == key).map(|e| e.value.trim().to_string()).unwrap_or_default()
    };
    let out = ApProfile { host: get(&c.host), port: get(&c.port).parse().unwrap_or(0), slot: get(&c.slot), password: get(&c.password), ..Default::default() };
    // a config that was never used only holds the mod's defaults, and one that points at
    // this computer was written for the proxy
    let local = ["127.0.0.1", "localhost", "::1"].contains(&out.host.to_lowercase().as_str());
    (out.has_server() && !out.slot.is_empty() && !local).then_some(out)
}

/// What a shared profile carries of the Archipelago settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Share {
    /// Include the room password.
    pub password: bool,
    /// What the receiver is: the lobby host or someone who joins.
    pub role: Role,
}

/// Where a shared connection travels inside an export (next to the other Kastrel extras,
/// which r2modman ignores).
pub const SHARE_FILE: &str = "_state/kastrel/archipelago.json";

/// The settings as the receiver of a shared profile should get them.
pub fn shared_json(ap: &ApProfile, share: Share) -> String {
    let out = ApProfile { enabled: true, role: share.role, password: if share.password { ap.password.clone() } else { String::new() }, ..ap.clone() };
    serde_json::to_string_pretty(&out).unwrap_or_default()
}

/// After an import: take over a connection that came with the profile. Returns it if there was one.
pub fn adopt_shared(profile: &Path) -> Option<ApProfile> {
    let file = fsutil::safe_join(profile, SHARE_FILE)?;
    let text = fs::read_to_string(&file).ok()?;
    let _ = fs::remove_file(&file);
    let ap: ApProfile = serde_json::from_str(&text).ok()?;
    save(profile, &ap).ok()?;
    Some(ap)
}

/// Connection values that recipes write into mod config files only leave this computer when
/// the profile is shared with its connection (`share`), and the password only if that says so.
/// Returns the text to export instead of `text`, or `None` if nothing has to be removed.
/// `rel` is the path inside the profile with forward slashes.
pub fn redact_for_export(rel: &str, text: &str, recipes: &Recipes, share: Option<(&ApProfile, Share)>) -> Option<String> {
    let mut out: Option<String> = None;
    for c in recipes.recipes.iter().filter_map(|r| r.config.as_ref()) {
        if !c.file.eq_ignore_ascii_case(rel) {
            continue;
        }
        let mut t = out.take().unwrap_or_else(|| text.to_string());
        // what the receiver should find: nothing, or the real server (the file itself may
        // hold the address of the local proxy, which is of no use to anyone else)
        let values: [(&String, String); 4] = match share {
            None => [(&c.host, String::new()), (&c.port, String::new()), (&c.password, String::new()), (&c.slot, String::new())],
            Some((ap, s)) => [
                (&c.host, ap.host.trim().to_string()),
                (&c.port, ap.port.to_string()),
                (&c.password, if s.password { ap.password.clone() } else { String::new() }),
                (&c.slot, ap.slot.trim().to_string()),
            ],
        };
        for (key, value) in values {
            let present = cfg::parse(&t).iter().any(|s| s.name == c.section && s.entries.iter().any(|e| &e.name == key));
            if !key.is_empty() && present {
                t = cfg::set_value(&t, &c.section, key, &value);
            }
        }
        out = Some(t);
    }
    out.filter(|t| t != text)
}

#[cfg(test)]
#[path = "../tests/archipelago.rs"]
mod tests;
