//! Thunderstore ecosystem schema (list of supported games, loaders and install rules).
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

pub const BUNDLED: &str = include_str!("../../../assets/ecosystem.json");
pub const SCHEMA_URL: &str = "https://thunderstore.io/api/experimental/schema/dev/latest/";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InstallRule {
    pub route: String,
    #[serde(default)]
    pub tracking_method: String,
    #[serde(default)]
    pub sub_routes: Vec<InstallRule>,
    #[serde(default)]
    pub default_file_extensions: Vec<String>,
    #[serde(default)]
    pub is_default_location: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Distribution {
    pub platform: String,
    #[serde(default)]
    pub identifier: Option<Value>,
}

impl Distribution {
    pub fn id(&self) -> String {
        match &self.identifier {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub display_name: String,
    #[serde(default)]
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct R2Entry {
    pub meta: Meta,
    pub internal_folder_name: String,
    #[serde(default)]
    pub data_folder_name: String,
    #[serde(default)]
    pub distributions: Vec<Distribution>,
    pub settings_identifier: String,
    pub package_index: String,
    #[serde(default)]
    pub steam_folder_name: String,
    #[serde(default)]
    pub exe_names: Vec<String>,
    #[serde(default = "game_str")]
    pub game_instance_type: String,
    #[serde(default = "visible_str")]
    pub game_selection_display_mode: String,
    #[serde(default)]
    pub additional_search_strings: Vec<String>,
    pub package_loader: String,
    #[serde(default)]
    pub install_rules: Vec<InstallRule>,
    #[serde(default)]
    pub relative_file_exclusions: Option<Vec<String>>,
}
fn game_str() -> String {
    "game".into()
}
fn visible_str() -> String {
    "visible".into()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModloaderPackage {
    pub package_id: String,
    #[serde(default)]
    pub root_folder: String,
    pub loader: String,
}

pub const LOADERS: &[&str] = &[
    "bepinex", "bepisloader", "gdpatch", "gdweave", "godotml", "lovely", "melonloader", "mio", "none",
    "northstar", "recursive-melonloader", "return-of-modding", "rivet", "shimloader", "umm",
];
pub const PLATFORMS: &[&str] =
    &["epic-games-store", "oculus-store", "origin", "other", "steam", "steam-direct", "xbox-game-pass"];

pub fn platform_label(p: &str) -> &'static str {
    match p {
        "steam" | "steam-direct" => "Steam",
        "epic-games-store" => "Epic Games Store",
        "oculus-store" => "Oculus / Meta Store",
        "origin" => "Origin / EA App",
        "xbox-game-pass" => "Xbox Game Pass",
        _ => "Other",
    }
}

/// A selectable game (one r2modman entry of an ecosystem game).
#[derive(Debug, Clone, PartialEq)]
pub struct Game {
    /// Ecosystem key, e.g. `riskofrain2` (= Thunderstore community slug).
    pub identifier: String,
    pub display_name: String,
    pub internal_folder_name: String,
    pub settings_identifier: String,
    pub steam_folder_name: String,
    pub exe_names: Vec<String>,
    pub data_folder_name: String,
    pub package_index: String,
    pub distributions: Vec<Distribution>,
    pub icon_url: String,
    pub hidden: bool,
    pub is_server: bool,
    pub package_loader: String,
    pub search_strings: Vec<String>,
    pub install_rules: Vec<InstallRule>,
    pub relative_file_exclusions: Vec<String>,
}

impl Game {
    pub fn distribution(&self, platform: &str) -> Option<&Distribution> {
        self.distributions.iter().find(|d| d.platform == platform)
    }
    pub fn platforms(&self) -> Vec<String> {
        let mut v: Vec<String> = vec![];
        for d in &self.distributions {
            if !v.contains(&d.platform) {
                v.push(d.platform.clone());
            }
        }
        v
    }
    pub fn community(&self) -> String {
        // https://thunderstore.io/c/<slug>/api/v1/package-listing-index/
        self.package_index
            .split("/c/")
            .nth(1)
            .and_then(|s| s.split('/').next())
            .unwrap_or(&self.identifier)
            .to_string()
    }
    pub fn icon_cdn_url(&self) -> Option<String> {
        if self.icon_url.is_empty() {
            None
        } else {
            Some(format!("https://gcdn.thunderstore.io/assets/{}", self.icon_url))
        }
    }
    pub fn matches(&self, query: &str) -> bool {
        let q = query.to_lowercase();
        self.display_name.to_lowercase().contains(&q)
            || self.search_strings.iter().any(|s| s.to_lowercase().contains(&q))
    }
}

#[derive(Debug, Clone, Default)]
pub struct Ecosystem {
    pub schema_version: String,
    pub games: Vec<Arc<Game>>,
    pub modloader_packages: Vec<ModloaderPackage>,
}

impl Ecosystem {
    pub fn bundled() -> Self {
        Self::from_value(&serde_json::from_str(BUNDLED).expect("bundled ecosystem")).expect("bundled ecosystem")
    }

    pub fn from_value(v: &Value) -> Result<Self> {
        let games_obj = v
            .get("games")
            .and_then(|g| g.as_object())
            .ok_or_else(|| Error::new("Schema validation error", "missing games"))?;
        let mut games = vec![];
        for (ident, g) in games_obj {
            let Some(entries) = g.get("r2modman").and_then(|r| r.as_array()) else { continue };
            for e in entries {
                let Ok(mut entry) = serde_json::from_value::<R2Entry>(e.clone()) else { continue };
                if !LOADERS.contains(&entry.package_loader.as_str()) {
                    continue;
                }
                entry.distributions.retain(|d| PLATFORMS.contains(&d.platform.as_str()));
                if entry.distributions.is_empty() {
                    continue;
                }
                games.push(Arc::new(Game {
                    identifier: ident.clone(),
                    display_name: entry.meta.display_name,
                    internal_folder_name: entry.internal_folder_name,
                    settings_identifier: entry.settings_identifier,
                    steam_folder_name: entry.steam_folder_name,
                    exe_names: entry.exe_names,
                    data_folder_name: entry.data_folder_name,
                    package_index: entry.package_index,
                    distributions: entry.distributions,
                    icon_url: entry.meta.icon_url.unwrap_or_default(),
                    hidden: entry.game_selection_display_mode == "hidden",
                    is_server: entry.game_instance_type == "server",
                    package_loader: entry.package_loader,
                    search_strings: entry.additional_search_strings,
                    install_rules: entry.install_rules,
                    relative_file_exclusions: entry.relative_file_exclusions.unwrap_or_default(),
                }));
            }
        }
        let modloader_packages = v
            .get("modloaderPackages")
            .and_then(|m| serde_json::from_value::<Vec<Value>>(m.clone()).ok())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|m| serde_json::from_value::<ModloaderPackage>(m).ok())
            .filter(|m| LOADERS.contains(&m.loader.as_str()))
            .collect();
        Ok(Self {
            schema_version: v.get("schemaVersion").and_then(|s| s.as_str()).unwrap_or("").into(),
            games,
            modloader_packages,
        })
    }

    pub fn game(&self, settings_identifier: &str) -> Option<Arc<Game>> {
        self.games.iter().find(|g| g.settings_identifier == settings_identifier).cloned()
    }

    /// Loader detection is global across games (r2modman semantics), BONEWORKS excepted.
    pub fn modloader_for(&self, game: &Game, package_name: &str) -> Option<ModloaderPackage> {
        if game.internal_folder_name == "BONEWORKS" {
            return (package_name.eq_ignore_ascii_case("LavaGang-MelonLoader")).then(|| ModloaderPackage {
                package_id: "LavaGang-MelonLoader".into(),
                root_folder: String::new(),
                loader: "melonloader".into(),
            });
        }
        self.modloader_packages.iter().find(|m| m.package_id.eq_ignore_ascii_case(package_name)).cloned()
    }

    pub fn is_modloader(&self, game: &Game, package_name: &str) -> bool {
        self.modloader_for(game, package_name).is_some()
    }

    /// Recommended loader version (only BONEWORKS/MelonLoader 0.5.4 in r2modman).
    pub fn recommended_version(&self, game: &Game, package_name: &str) -> Option<String> {
        (game.internal_folder_name == "BONEWORKS" && package_name.eq_ignore_ascii_case("LavaGang-MelonLoader"))
            .then(|| "0.5.4".to_string())
    }
}

/// Merge `latest` over `bundled` like r2modman (games/communities shallow, loaders union by id).
pub fn merge(bundled: &Value, latest: &Value) -> Value {
    let mut out = bundled.clone();
    for key in ["communities", "games", "packageInstallers"] {
        let Some(l) = latest.get(key).and_then(|v| v.as_object()) else { continue };
        match out.get_mut(key).and_then(|v| v.as_object_mut()) {
            Some(b) => {
                for (k, v) in l {
                    b.insert(k.clone(), v.clone());
                }
            }
            // nothing bundled under this key: take the latest one as it is
            None => out[key] = Value::Object(l.clone()),
        }
    }
    let mut loaders: Vec<Value> = bundled.get("modloaderPackages").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut index: HashMap<String, usize> = HashMap::new();
    for (i, l) in loaders.iter().enumerate() {
        if let Some(id) = l.get("packageId").and_then(|s| s.as_str()) {
            index.insert(id.to_string(), i);
        }
    }
    if let Some(latest_loaders) = latest.get("modloaderPackages").and_then(|v| v.as_array()) {
        for l in latest_loaders {
            let id = l.get("packageId").and_then(|s| s.as_str()).unwrap_or("").to_string();
            if let Some(&i) = index.get(&id) {
                loaders[i] = l.clone();
            } else {
                index.insert(id, loaders.len());
                loaders.push(l.clone());
            }
        }
    }
    out["modloaderPackages"] = Value::Array(loaders);
    if let Some(sv) = latest.get("schemaVersion") {
        out["schemaVersion"] = sv.clone();
    }
    out
}

#[derive(Serialize, Deserialize)]
struct Cached {
    #[serde(rename = "lastModified")]
    last_modified: Option<String>,
    version: String,
    schema: Value,
}

/// Load the cached merged schema (if made by this app version), else bundled.
pub fn load_cached(cache_file: &Path) -> Ecosystem {
    if let Ok(text) = std::fs::read_to_string(cache_file) {
        if let Ok(c) = serde_json::from_str::<Cached>(&text) {
            if c.version == crate::APP_VERSION {
                if let Ok(e) = Ecosystem::from_value(&c.schema) {
                    return e;
                }
            }
        }
    }
    Ecosystem::bundled()
}

pub enum UpdateResult {
    NotModified,
    Updated(Ecosystem),
}

/// Fetch the latest schema from Thunderstore and cache the merged result.
pub fn update(cache_file: &Path) -> Result<UpdateResult> {
    update_from(cache_file, SCHEMA_URL)
}

/// [`update`] from the schema at `url`.
pub(crate) fn update_from(cache_file: &Path, url: &str) -> Result<UpdateResult> {
    let last_modified = std::fs::read_to_string(cache_file)
        .ok()
        .and_then(|t| serde_json::from_str::<Cached>(&t).ok())
        .filter(|c| c.version == crate::APP_VERSION)
        .and_then(|c| c.last_modified);
    let agent = crate::thunderstore::agent();
    let mut req = agent.get(url).timeout(std::time::Duration::from_secs(10));
    if let Some(lm) = &last_modified {
        req = req.set("If-Modified-Since", lm);
    }
    let resp = req.call()?;
    if resp.status() == 304 {
        return Ok(UpdateResult::NotModified);
    }
    let lm = resp.header("Last-Modified").map(String::from);
    let latest: Value = resp.into_json().map_err(|e| Error::new("Failed to update game list", e.to_string()))?;
    if latest.get("games").is_none() {
        return Err(Error::new("Schema validation error", "missing games"));
    }
    let bundled: Value = serde_json::from_str(BUNDLED)?;
    let merged = merge(&bundled, &latest);
    let eco = Ecosystem::from_value(&merged)?;
    let cached = Cached { last_modified: lm, version: crate::APP_VERSION.into(), schema: merged };
    if let Some(p) = cache_file.parent() {
        std::fs::create_dir_all(p)?;
    }
    std::fs::write(cache_file, serde_json::to_string(&cached)?)?;
    Ok(UpdateResult::Updated(eco))
}

#[cfg(test)]
#[path = "tests/ecosystem.rs"]
mod tests;
