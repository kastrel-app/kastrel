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
mod tests {
    use super::*;

    fn game(folder: &str) -> Game {
        Game {
            identifier: folder.to_lowercase(),
            display_name: folder.into(),
            internal_folder_name: folder.into(),
            settings_identifier: folder.into(),
            steam_folder_name: folder.into(),
            exe_names: vec![],
            data_folder_name: String::new(),
            package_index: String::new(),
            distributions: vec![],
            icon_url: String::new(),
            hidden: false,
            is_server: false,
            package_loader: "bepinex".into(),
            search_strings: vec![],
            install_rules: vec![],
            relative_file_exclusions: vec![],
        }
    }

    fn ap() -> ApProfile {
        ApProfile { enabled: true, host: "archipelago.gg".into(), port: 38281, slot: "Player One".into(), password: "pw = 1".into(), ..Default::default() }
    }

    #[test]
    fn addresses() {
        assert_eq!(parse_address("archipelago.gg:38281"), Some(("archipelago.gg".into(), 38281)));
        assert_eq!(parse_address(" /connect archipelago.gg:38281 "), Some(("archipelago.gg".into(), 38281)));
        assert_eq!(parse_address("wss://example.org:1234/"), Some(("example.org".into(), 1234)));
        assert_eq!(parse_address("localhost"), Some(("localhost".into(), 0)));
        assert_eq!(parse_address("host:abc"), None);
        assert_eq!(parse_address(""), None);
    }

    #[test]
    fn roundtrip_and_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(load(tmp.path()), ApProfile::default());
        save(tmp.path(), &ap()).unwrap();
        assert_eq!(load(tmp.path()), ap());
        assert!(tmp.path().join("_state/kastrel-local/archipelago.json").is_file());
    }

    #[test]
    fn repo_config_is_written_and_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg_file = tmp.path().join("BepInEx/config/Automagic.ArchipelagoREPO.cfg");
        fs::create_dir_all(cfg_file.parent().unwrap()).unwrap();
        fs::write(&cfg_file, "## header\n\n[Connection]\n\n## The address\n# Setting type: String\nAddress = archipelago.gg\n\nPort = \n\nPassword = \n\nSlot Name = \n\n[General]\n\nEnable death link = false\n").unwrap();
        let r = Recipes::bundled();
        let p = prepare_launch(tmp.path(), &game("REPO"), &ap(), &r).unwrap();
        assert!(p.config_written && p.bridge_active);
        let t = fs::read_to_string(&cfg_file).unwrap();
        assert!(t.contains("Port = 38281\n") && t.contains("Password = pw = 1\n") && t.contains("Slot Name = Player One\n"), "{t}");
        assert!(t.starts_with("## header") && t.contains("Enable death link = false"));
        assert!(tmp.path().join("BepInEx/plugins/Kastrel-ArchipelagoBridge/KastrelArchipelagoBridge.dll").is_file());
        let bridge = fs::read_to_string(tmp.path().join("_state/kastrel-local/archipelago-bridge.txt")).unwrap();
        assert!(bridge.contains("\nhost=archipelago.gg\n") && bridge.contains("\npassword=pw = 1\n") && bridge.contains("\nplugin=Automagic.ArchipelagoREPO\n"), "{bridge}");

        // what the mod has in its config can be read back (used to prefill the dialog)
        let repo = r.recipes.iter().find(|x| x.game == "REPO").unwrap();
        let back = read_mod_config(tmp.path(), repo).unwrap();
        assert_eq!((back.host.as_str(), back.port, back.slot.as_str(), back.password.as_str()), ("archipelago.gg", 38281, "Player One", "pw = 1"));

        // joining someone else's lobby: the game must not connect on its own
        let join = ApProfile { role: Role::Join, ..ap() };
        let p = prepare_launch(tmp.path(), &game("REPO"), &join, &r).unwrap();
        assert!(!p.bridge_active);
        assert!(!tmp.path().join("BepInEx/plugins/Kastrel-ArchipelagoBridge").exists());
        assert!(!tmp.path().join("_state/kastrel-local/archipelago-bridge.txt").exists());
        assert_eq!(delivery(&game("REPO"), &join, &r), Delivery::Manual);
        assert_eq!(delivery(&game("REPO"), &ap(), &r), Delivery::Automatic);
        assert_eq!(delivery(&game("REPO"), &ApProfile { auto_connect: false, ..ap() }, &r), Delivery::Prefilled);
        assert_eq!(delivery(&game("SomethingElse"), &ap(), &r), Delivery::Manual);
    }

    #[test]
    fn with_a_proxy_port_the_game_is_pointed_at_this_computer() {
        let tmp = tempfile::tempdir().unwrap();
        let r = Recipes::bundled();
        let proxied = ApProfile { proxy_port: 50123, ..ap() };
        prepare_launch(tmp.path(), &game("REPO"), &proxied, &r).unwrap();
        let t = fs::read_to_string(tmp.path().join("BepInEx/config/Automagic.ArchipelagoREPO.cfg")).unwrap();
        assert!(t.contains("Address = 127.0.0.1\n") && t.contains("Port = 50123\n") && t.contains("Slot Name = Player One\n"), "{t}");
        assert!(!t.contains("pw = 1") && !t.contains("archipelago.gg"), "the real server and password stay with Kastrel: {t}");
        let bridge = fs::read_to_string(tmp.path().join("_state/kastrel-local/archipelago-bridge.txt")).unwrap();
        assert!(bridge.contains("\nhost=127.0.0.1\n") && bridge.contains("\nport=50123\n") && bridge.contains("\npassword=\n"), "{bridge}");
        // nothing to take over from a config that points at the proxy
        let repo = r.recipes.iter().find(|x| x.game == "REPO").unwrap();
        assert_eq!(read_mod_config(tmp.path(), repo), None);
        // someone who only joins has no local connection, so no proxy address either
        let join = ApProfile { role: Role::Join, ..proxied.clone() };
        assert!(!connects_here(&game("REPO"), &join, &r) && connects_here(&game("REPO"), &proxied, &r));
        prepare_launch(tmp.path(), &game("REPO"), &join, &r).unwrap();
        assert!(fs::read_to_string(tmp.path().join("BepInEx/config/Automagic.ArchipelagoREPO.cfg")).unwrap().contains("Address = archipelago.gg\n"));
    }

    #[test]
    fn missing_config_file_is_created() {
        let tmp = tempfile::tempdir().unwrap();
        prepare_launch(tmp.path(), &game("REPO"), &ap(), &Recipes::bundled()).unwrap();
        let t = fs::read_to_string(tmp.path().join("BepInEx/config/Automagic.ArchipelagoREPO.cfg")).unwrap();
        assert!(t.starts_with("[Connection]\n") && t.contains("Address = archipelago.gg\n"), "{t}");
    }

    #[test]
    fn switching_off_removes_the_bridge() {
        let tmp = tempfile::tempdir().unwrap();
        let r = Recipes::bundled();
        assert!(prepare_launch(tmp.path(), &game("LethalCompany"), &ap(), &r).unwrap().bridge_active);
        let off = ApProfile { enabled: false, ..ap() };
        assert_eq!(prepare_launch(tmp.path(), &game("LethalCompany"), &off, &r).unwrap(), Prepared::default());
        assert!(!tmp.path().join("BepInEx/plugins/Kastrel-ArchipelagoBridge").exists());
        // a game without a recipe gets nothing
        assert_eq!(prepare_launch(tmp.path(), &game("SomethingElse"), &ap(), &r).unwrap(), Prepared::default());
    }

    #[test]
    fn exports_lose_the_connection_data() {
        let r = Recipes::bundled();
        let text = "[Connection]\n\nAddress = my.server\n\nPort = 1\n\nPassword = secret\n\nSlot Name = Me\n\n[General]\n\nEnable death link = true\n";
        let out = redact_for_export("BepInEx/config/Automagic.ArchipelagoREPO.cfg", text, &r, None).unwrap();
        assert!(!out.contains("secret") && !out.contains("my.server") && !out.contains("Me\n"), "{out}");
        assert!(out.contains("Enable death link = true"));
        assert_eq!(redact_for_export("BepInEx/config/Other.cfg", text, &r, None), None);
        // shared without the password: only that is blanked
        let mine = ApProfile { host: "my.server".into(), port: 1, slot: "Me".into(), password: "secret".into(), ..Default::default() };
        let no_pw = redact_for_export("BepInEx/config/Automagic.ArchipelagoREPO.cfg", text, &r, Some((&mine, Share { password: false, role: Role::Join }))).unwrap();
        assert!(!no_pw.contains("secret") && no_pw.contains("my.server") && no_pw.contains("Slot Name = Me"), "{no_pw}");
        // shared in full: nothing to change
        assert_eq!(redact_for_export("BepInEx/config/Automagic.ArchipelagoREPO.cfg", text, &r, Some((&mine, Share { password: true, role: Role::Host }))), None);
        // the file holds the proxy address: the receiver gets the real server instead
        let proxied = "[Connection]\n\nAddress = 127.0.0.1\n\nPort = 50123\n\nPassword = \n\nSlot Name = Me\n";
        let out = redact_for_export("BepInEx/config/Automagic.ArchipelagoREPO.cfg", proxied, &r, Some((&mine, Share { password: true, role: Role::Join }))).unwrap();
        assert!(out.contains("Address = my.server") && out.contains("Port = 1\n") && out.contains("Password = secret") && !out.contains("50123"), "{out}");
    }

    #[test]
    fn exported_profile_file_holds_no_connection_data() {
        use std::io::Read;
        let tmp = tempfile::tempdir().unwrap();
        let profile = tmp.path().join("profile");
        fs::create_dir_all(&profile).unwrap();
        let m = crate::manifest::InstalledMod { name: "Automagic-Archipelago_Randomizer_for_REPO".into(), ..Default::default() };
        crate::manifest::write_mod_list(&profile, &[m]).unwrap();
        let secret = ApProfile { host: "secret.host".into(), slot: "SecretSlot".into(), password: "SecretPassword".into(), ..ap() };
        save(&profile, &secret).unwrap();
        prepare_launch(&profile, &game("REPO"), &secret, &Recipes::bundled()).unwrap();
        fs::write(profile.join("BepInEx/config/Other.cfg"), "[General]\n\nKeep = yes\n").unwrap();

        let zip = tmp.path().join("out.r2z");
        crate::export::build_r2z(&profile, "P", &zip).unwrap();
        let mut archive = zip::ZipArchive::new(fs::File::open(&zip).unwrap()).unwrap();
        let mut names = vec![];
        for i in 0..archive.len() {
            let mut f = archive.by_index(i).unwrap();
            names.push(f.name().to_string());
            let mut bytes = vec![];
            f.read_to_end(&mut bytes).unwrap();
            let text = String::from_utf8_lossy(&bytes);
            for s in ["secret.host", "SecretSlot", "SecretPassword"] {
                assert!(!text.contains(s), "{} leaks {s}", f.name());
            }
        }
        assert!(names.contains(&"config/Automagic.ArchipelagoREPO.cfg".to_string()) && names.contains(&"config/Other.cfg".to_string()), "{names:?}");
        assert!(!names.iter().any(|n| n.contains("kastrel-local") || n.to_lowercase().ends_with(".dll")), "{names:?}");
        assert!(!names.contains(&SHARE_FILE.to_string()));

        // shared with the connection, for a friend who joins: everything but the role travels
        let zip2 = tmp.path().join("shared.r2z");
        crate::export::build_r2z_with(&profile, "P", &zip2, Some(Share { password: true, role: Role::Join })).unwrap();
        let friend = tmp.path().join("friend");
        fs::create_dir_all(&friend).unwrap();
        // a file planted in the private folder of an export must not be taken over
        crate::export::extract_configs(&zip2, &friend).unwrap();
        let got = adopt_shared(&friend).unwrap();
        assert_eq!((got.host.as_str(), got.slot.as_str(), got.password.as_str(), got.role, got.enabled), ("secret.host", "SecretSlot", "SecretPassword", Role::Join, true));
        assert_eq!(load(&friend), got);
        assert!(!friend.join(SHARE_FILE).exists());
        assert!(fs::read_to_string(friend.join("BepInEx/config/Automagic.ArchipelagoREPO.cfg")).unwrap().contains("SecretPassword"));
        // joining: the friend's game must not connect by itself
        assert!(!prepare_launch(&friend, &game("REPO"), &got, &Recipes::bundled()).unwrap().bridge_active);

        // shared without the password
        let zip3 = tmp.path().join("nopw.r2z");
        crate::export::build_r2z_with(&profile, "P", &zip3, Some(Share { password: false, role: Role::Host })).unwrap();
        let other = tmp.path().join("other");
        fs::create_dir_all(&other).unwrap();
        crate::export::extract_configs(&zip3, &other).unwrap();
        let got = adopt_shared(&other).unwrap();
        assert_eq!((got.host.as_str(), got.password.as_str(), got.role), ("secret.host", "", Role::Host));
        assert!(!fs::read_to_string(other.join("BepInEx/config/Automagic.ArchipelagoREPO.cfg")).unwrap().contains("SecretPassword"));
    }

    #[test]
    fn connect_index_replaces_recipe_and_bridge() {
        let tmp = tempfile::tempdir().unwrap();
        let profile = tmp.path();
        let mut lc = game("LethalCompany");
        lc.identifier = "lethal-company".into();
        let mut index = connect::Index { format: 1, ..Default::default() };
        index.games.insert(
            "lethal-company".into(),
            connect::Entry { archipelago_game: "Lethal Company".into(), mod_name: "APLC-APLC".into(), host_only: true, ..Default::default() },
        );
        // left over from the bridge
        let plugin = profile.join("BepInEx/plugins").join(BRIDGE_DIR);
        fs::create_dir_all(&plugin).unwrap();
        fs::write(plugin.join(BRIDGE_DLL), b"old").unwrap();

        let host = ApProfile { proxy_port: 40000, ..ap() };
        let out = prepare_launch_with(profile, &lc, &host, &Recipes::bundled(), &index).unwrap();
        assert!(out.connect_file && !out.bridge_active);
        assert!(!plugin.exists());
        let f: connect::ConnectFile = serde_json::from_str(&fs::read_to_string(connect::connect_file(profile)).unwrap()).unwrap();
        assert_eq!((f.host.as_str(), f.port, f.slot.as_str(), f.password.as_str()), ("127.0.0.1", 40000, "Player One", ""));
        // the real server, for mods that hand the connection on to players without Kastrel
        assert_eq!((f.server_host.as_str(), f.server_port), ("archipelago.gg", 38281));
        assert!(!fs::read_to_string(connect::connect_file(profile)).unwrap().contains("pw = 1"));

        // a game where every player connects (APLC): joining players get their own file too
        let mut every = index.clone();
        every.games.get_mut("lethal-company").unwrap().host_only = false;
        let joining = ApProfile { role: Role::Join, ..host.clone() };
        assert!(prepare_launch_with(profile, &lc, &joining, &Recipes::bundled(), &every).unwrap().connect_file);
        let f: connect::ConnectFile = serde_json::from_str(&fs::read_to_string(connect::connect_file(profile)).unwrap()).unwrap();
        assert_eq!((f.port, f.role), (40000, Role::Join));

        // joining a host-only game, or Archipelago off: no file
        let join = ApProfile { role: Role::Join, ..host.clone() };
        assert!(!prepare_launch_with(profile, &lc, &join, &Recipes::bundled(), &index).unwrap().connect_file);
        assert!(!connect::connect_file(profile).exists());
        prepare_launch_with(profile, &lc, &host, &Recipes::bundled(), &index).unwrap();
        let off = ApProfile { enabled: false, ..host.clone() };
        prepare_launch_with(profile, &lc, &off, &Recipes::bundled(), &index).unwrap();
        assert!(!connect::connect_file(profile).exists());

        // without an index entry the recipe is used and no connect file is left behind
        prepare_launch_with(profile, &lc, &host, &Recipes::bundled(), &index).unwrap();
        let out = prepare_launch_with(profile, &lc, &host, &Recipes::bundled(), &connect::Index::default()).unwrap();
        assert!(out.bridge_active && !out.connect_file);
        assert!(!connect::connect_file(profile).exists());
    }
}
