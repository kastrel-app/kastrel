//! `ManifestV2` entries of `mods.yml` (r2modman-compatible field order and semantics).
use crate::version::Version;
use crate::{yaml, Error, Result};
use serde_json::{json, Map, Value};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub struct InstalledMod {
    pub manifest_version: u32,
    /// Package full name `Owner-Name`, the identity key.
    pub name: String,
    pub author_name: String,
    pub website_url: String,
    pub display_name: String,
    pub description: String,
    pub game_version: String,
    pub network_mode: String,
    pub package_type: String,
    pub install_mode: String,
    pub installed_at_time: i64,
    pub loaders: Vec<String>,
    pub dependencies: Vec<String>,
    pub incompatibilities: Vec<String>,
    pub optional_dependencies: Vec<String>,
    pub version: Version,
    pub enabled: bool,
    pub online_source: bool,
    pub trusted_package: bool,
    /// Unknown keys from the file, preserved on save.
    pub extra: Map<String, Value>,
}

impl Default for InstalledMod {
    fn default() -> Self {
        Self {
            manifest_version: 1,
            name: String::new(),
            author_name: String::new(),
            website_url: String::new(),
            display_name: String::new(),
            description: String::new(),
            game_version: "0".into(),
            network_mode: "both".into(),
            package_type: "other".into(),
            install_mode: "managed".into(),
            installed_at_time: 0,
            loaders: vec![],
            dependencies: vec![],
            incompatibilities: vec![],
            optional_dependencies: vec![],
            version: Version::default(),
            enabled: true,
            online_source: false,
            trusted_package: false,
            extra: Map::new(),
        }
    }
}

const KNOWN: &[&str] = &[
    "manifestVersion", "name", "authorName", "websiteUrl", "displayName", "description", "gameVersion",
    "networkMode", "packageType", "installMode", "installedAtTime", "loaders", "dependencies",
    "incompatibilities", "optionalDependencies", "versionNumber", "enabled", "icon", "onlineSource",
    "trustedPackage",
];

fn s(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}
fn list(v: &Value, k: &str) -> Vec<String> {
    v.get(k)
        .and_then(|a| a.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
        .unwrap_or_default()
}
fn truthy(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Null) | None => false,
        Some(_) => true,
    }
}
fn num(v: &Value) -> u64 {
    match v {
        Value::Number(n) => n.as_u64().or_else(|| n.as_f64().map(|f| f as u64)).unwrap_or(0),
        Value::String(s) => s.parse().unwrap_or(0),
        _ => 0,
    }
}

impl InstalledMod {
    pub fn dependency_string(&self) -> String {
        format!("{}-{}", self.name, self.version)
    }

    pub fn from_value(v: &Value) -> Result<Self> {
        let vn = v
            .get("versionNumber")
            .ok_or_else(|| Error::msg(format!("Mod {} has no versionNumber", s(v, "name"))))?;
        let version = Version::new(
            vn.get("major").map(num).unwrap_or(0),
            vn.get("minor").map(num).unwrap_or(0),
            vn.get("patch").map(num).unwrap_or(0),
        );
        let mut extra = Map::new();
        if let Some(o) = v.as_object() {
            for (k, val) in o {
                if !KNOWN.contains(&k.as_str()) {
                    extra.insert(k.clone(), val.clone());
                }
            }
        }
        Ok(Self {
            manifest_version: v.get("manifestVersion").map(num).unwrap_or(1) as u32,
            name: s(v, "name"),
            author_name: s(v, "authorName"),
            website_url: s(v, "websiteUrl"),
            display_name: s(v, "displayName"),
            description: s(v, "description"),
            game_version: s(v, "gameVersion"),
            network_mode: s(v, "networkMode"),
            package_type: s(v, "packageType"),
            install_mode: s(v, "installMode"),
            installed_at_time: v.get("installedAtTime").map(num).unwrap_or(0) as i64,
            loaders: list(v, "loaders"),
            dependencies: list(v, "dependencies"),
            incompatibilities: list(v, "incompatibilities"),
            optional_dependencies: list(v, "optionalDependencies"),
            version,
            // missing / falsy `enabled` => disabled (r2modman semantics)
            enabled: truthy(v.get("enabled")),
            online_source: truthy(v.get("onlineSource")),
            trusted_package: truthy(v.get("trustedPackage")),
            extra,
        })
    }

    pub fn to_value(&self) -> Value {
        let mut m = Map::new();
        m.insert("manifestVersion".into(), json!(self.manifest_version));
        m.insert("name".into(), json!(self.name));
        m.insert("authorName".into(), json!(self.author_name));
        m.insert("websiteUrl".into(), json!(self.website_url));
        m.insert("displayName".into(), json!(self.display_name));
        m.insert("description".into(), json!(self.description));
        m.insert("gameVersion".into(), json!(self.game_version));
        m.insert("networkMode".into(), json!(self.network_mode));
        m.insert("packageType".into(), json!(self.package_type));
        m.insert("installMode".into(), json!(self.install_mode));
        m.insert("installedAtTime".into(), json!(self.installed_at_time));
        m.insert("loaders".into(), json!(self.loaders));
        m.insert("dependencies".into(), json!(self.dependencies));
        m.insert("incompatibilities".into(), json!(self.incompatibilities));
        m.insert("optionalDependencies".into(), json!(self.optional_dependencies));
        m.insert(
            "versionNumber".into(),
            json!({"major": self.version.major, "minor": self.version.minor, "patch": self.version.patch}),
        );
        m.insert("enabled".into(), json!(self.enabled));
        m.insert("onlineSource".into(), json!(self.online_source));
        m.insert("trustedPackage".into(), json!(self.trusted_package));
        for (k, v) in &self.extra {
            m.insert(k.clone(), v.clone());
        }
        Value::Object(m)
    }
}

/// Read `profile/mods.yml` (created as `[]` if missing).
pub fn read_mod_list(profile_dir: &Path) -> Result<Vec<InstalledMod>> {
    fs::create_dir_all(profile_dir)?;
    let path = profile_dir.join("mods.yml");
    if !path.exists() {
        fs::write(&path, "[]")?;
        return Ok(vec![]);
    }
    let text = fs::read_to_string(&path)?;
    let v = yaml::parse(&text).map_err(|e| {
        Error::new(
            "Failed to read mod list",
            format!("Failed to parse yaml file of profile: {}: {}", path.display(), e.message),
        )
    })?;
    match v {
        Value::Array(items) => items.iter().map(InstalledMod::from_value).collect(),
        Value::Null => Ok(vec![]),
        _ => Err(Error::new("Failed to read mod list", "mods.yml is not a list")),
    }
}

pub fn write_mod_list(profile_dir: &Path, mods: &[InstalledMod]) -> Result<()> {
    fs::create_dir_all(profile_dir)?;
    let v = Value::Array(mods.iter().map(|m| m.to_value()).collect());
    let text = if mods.is_empty() { "[]\n".to_string() } else { yaml::to_string(&v) };
    let tmp = profile_dir.join("mods.yml.tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, profile_dir.join("mods.yml"))?;
    Ok(())
}

#[cfg(test)]
#[path = "tests/manifest.rs"]
mod tests;
