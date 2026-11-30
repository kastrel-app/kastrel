//! Per-game recipes: how Archipelago connection data reaches a game's Archipelago mod.
//!
//! Recipes are data (`recipes.json`), so supporting another game needs no new code. The bundled
//! list can be replaced by a newer one downloaded from the project repository.
use super::ApProfile;
use crate::ecosystem::Game;
use crate::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;

const BUNDLED: &str = include_str!("recipes.json");
pub const UPDATE_URL: &str = "https://raw.githubusercontent.com/kastrel-app/kastrel/main/crates/core/src/archipelago/recipes.json";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recipes {
    /// Higher wins when choosing between the bundled and the downloaded list.
    pub revision: u32,
    pub recipes: Vec<Recipe>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recipe {
    /// The game's `internal_folder_name` in the ecosystem.
    pub game: String,
    /// The game's name inside Archipelago (as in the player yaml).
    pub ap_game: String,
    /// Thunderstore package (`Owner-Name`) of the game's Archipelago mod.
    pub package: String,
    /// Only the lobby host connects; joining players get the connection from the host.
    pub host_only: bool,
    /// Someone has confirmed in the game that this recipe works.
    pub tested: bool,
    /// What the user types to connect by hand. Placeholders: `{host}`, `{port}`, `{slot}`,
    /// `{password}`, `{password_or_n}`.
    pub manual: Vec<String>,
    /// Where the manual connection happens: `chat`, `main_menu`, `settings`, `overlay`, ...
    pub manual_where: String,
    pub config: Option<ConfigRecipe>,
    pub bridge: Option<BridgeRecipe>,
}

/// The mod reads its connection data from a BepInEx config file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConfigRecipe {
    /// Path inside the profile, forward slashes.
    pub file: String,
    pub section: String,
    pub host: String,
    pub port: String,
    pub password: String,
    pub slot: String,
}

/// Instructions for the bridge plugin, which runs inside the game and calls the mod.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BridgeRecipe {
    /// Mod loader the bridge has to exist for (`package_loader` of the game).
    pub loader: String,
    /// BepInEx GUID of the Archipelago mod; without it the bridge stays idle.
    pub plugin: String,
    /// `method:Type.Method` (after that game method ran), `scene:Name` or `start`.
    pub trigger: String,
    /// Seconds to wait after the trigger.
    pub delay: f32,
    /// Seconds to keep polling the `wait` conditions.
    pub timeout: f32,
    /// Conditions that must become true (polled).
    pub wait: Vec<String>,
    /// Conditions checked once after waiting; if one is false nothing happens. This is where a
    /// recipe makes sure the game is in a state that may be connected, for example that the
    /// selected save is new or already belongs to this slot.
    pub guard: Vec<String>,
    pub steps: Vec<String>,
    /// Conditions and steps that run right before the trigger method itself (only for
    /// `method:` triggers), so before the mod reacts to it. Used to point a save that
    /// remembers its server at the address Kastrel hands out now.
    pub before_guard: Vec<String>,
    pub before: Vec<String>,
}

impl BridgeRecipe {
    /// Bridge plugins exist for these loaders.
    pub fn supports(&self, game: &Game) -> bool {
        self.loader == "bepinex" && game.package_loader == "bepinex"
    }

    /// The file the bridge plugin reads: `key=value` lines, values run to the end of the line.
    pub fn instructions(&self, ap: &ApProfile) -> String {
        let one_line = |s: &str| s.replace(['\r', '\n'], " ");
        let mut out = String::from("# Written by Kastrel before the game starts. Do not edit.\nversion=1\n");
        let mut push = |k: &str, v: &str| {
            out.push_str(k);
            out.push('=');
            out.push_str(&one_line(v));
            out.push('\n');
        };
        push("host", ap.host.trim());
        push("port", &ap.port.to_string());
        push("slot", ap.slot.trim());
        push("password", &ap.password);
        push("plugin", &self.plugin);
        push("trigger", &self.trigger);
        push("delay", &self.delay.to_string());
        push("timeout", &self.timeout.to_string());
        for w in &self.wait {
            push("wait", w);
        }
        for g in &self.guard {
            push("guard", g);
        }
        for s in &self.steps {
            push("step", s);
        }
        for g in &self.before_guard {
            push("before_guard", g);
        }
        for s in &self.before {
            push("before_step", s);
        }
        out
    }
}

impl Recipe {
    /// The manual connection lines with the profile's values filled in.
    pub fn manual_lines(&self, ap: &ApProfile) -> Vec<String> {
        self.manual
            .iter()
            .map(|l| {
                l.replace("{host}", ap.host.trim())
                    .replace("{port}", &ap.port.to_string())
                    .replace("{slot}", ap.slot.trim())
                    .replace("{password_or_n}", if ap.password.is_empty() { "n" } else { &ap.password })
                    .replace("{password}", &ap.password)
            })
            .collect()
    }
}

static CURRENT: std::sync::RwLock<Option<std::sync::Arc<Recipes>>> = std::sync::RwLock::new(None);

impl Recipes {
    /// The list in use: what [`Recipes::set_current`] installed, else the bundled one.
    pub fn current() -> std::sync::Arc<Self> {
        if let Some(r) = CURRENT.read().unwrap().as_ref() {
            return r.clone();
        }
        let r = std::sync::Arc::new(Self::bundled());
        *CURRENT.write().unwrap() = Some(r.clone());
        r
    }

    pub fn set_current(recipes: Self) {
        *CURRENT.write().unwrap() = Some(std::sync::Arc::new(recipes));
    }

    pub fn bundled() -> Self {
        serde_json::from_str(BUNDLED).expect("bundled Archipelago recipes are valid")
    }

    /// The bundled list, or the downloaded one in `cache_file` if that is newer.
    pub fn load(cache_file: &Path) -> Self {
        let bundled = Self::bundled();
        let cached: Option<Self> = std::fs::read_to_string(cache_file).ok().and_then(|t| serde_json::from_str(&t).ok());
        match cached {
            Some(c) if c.revision > bundled.revision => c,
            _ => bundled,
        }
    }

    /// Download the current list. Returns it if it is newer than what `cache_file` and the
    /// bundled list provide.
    pub fn update(cache_file: &Path) -> Result<Option<Self>> {
        let current = Self::load(cache_file);
        let text = crate::thunderstore::agent().get(UPDATE_URL).timeout(std::time::Duration::from_secs(20)).call()?.into_string()?;
        let latest: Self = serde_json::from_str(&text)?;
        if latest.revision <= current.revision {
            return Ok(None);
        }
        if let Some(p) = cache_file.parent() {
            std::fs::create_dir_all(p)?;
        }
        std::fs::write(cache_file, text)?;
        Ok(Some(latest))
    }

    pub fn for_game(&self, game: &Game) -> Option<&Recipe> {
        self.recipes.iter().find(|r| r.game.eq_ignore_ascii_case(&game.internal_folder_name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_recipes_are_consistent() {
        let r = Recipes::bundled();
        assert!(r.revision >= 1);
        for x in &r.recipes {
            assert!(!x.game.is_empty() && !x.ap_game.is_empty() && x.package.contains('-'), "{x:?}");
            if let Some(b) = &x.bridge {
                assert!(!b.plugin.is_empty() && !b.steps.is_empty());
                assert!(b.trigger == "start" || b.trigger.starts_with("method:") || b.trigger.starts_with("scene:"), "{}", b.trigger);
                assert!(b.before.is_empty() || b.trigger.starts_with("method:"), "before steps need a method trigger");
                for c in b.wait.iter().chain(&b.guard).chain(&b.before_guard) {
                    for alternative in c.split(" || ") {
                        let op = alternative.trim().split(' ').next().unwrap();
                        assert!(["isnull", "notnull", "istrue", "isfalse", "equal", "notequal"].contains(&op), "{c}");
                        assert!(!op.ends_with("equal") || alternative.contains(" == "), "{c}");
                    }
                }
                for s in b.steps.iter().chain(&b.before) {
                    let op = s.split(' ').next().unwrap();
                    assert!(["set", "call", "new"].contains(&op), "{s}");
                }
            }
            if let Some(c) = &x.config {
                assert!(c.file.starts_with("BepInEx/config/") && !c.section.is_empty());
            }
        }
    }

    #[test]
    fn manual_lines_fill_placeholders() {
        let r = Recipes::bundled();
        let lc = r.recipes.iter().find(|x| x.game == "LethalCompany").unwrap();
        let mut ap = ApProfile { host: "archipelago.gg".into(), port: 38281, slot: "Me".into(), ..Default::default() };
        assert_eq!(lc.manual_lines(&ap), vec!["/connect archipelago.gg:38281", "Me", "n"]);
        ap.password = "pw".into();
        assert_eq!(lc.manual_lines(&ap)[2], "pw");
    }

    #[test]
    fn newer_cache_wins() {
        let tmp = tempfile::tempdir().unwrap();
        let f = tmp.path().join("recipes.json");
        assert_eq!(Recipes::load(&f), Recipes::bundled());
        std::fs::write(&f, r#"{"revision": 0, "recipes": []}"#).unwrap();
        assert_eq!(Recipes::load(&f), Recipes::bundled());
        std::fs::write(&f, r#"{"revision": 99999, "recipes": [{"game": "X", "ap_game": "X", "package": "A-B"}]}"#).unwrap();
        assert_eq!(Recipes::load(&f).recipes.len(), 1);
    }
}
