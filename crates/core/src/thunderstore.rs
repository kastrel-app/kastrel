//! Thunderstore API: package list (index + chunks), CDN selection, exclusions, README/CHANGELOG.
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::Duration;

pub const CDNS: &[&str] = &["ccdn.thunderstore.io", "gcdn.thunderstore.io", "hcdn-1.hcdn.thunderstore.io"];
const EXCLUSIONS_URL: &str = "https://raw.githubusercontent.com/ebkr/r2modmanPlus/master/modExclusions.md";
const BUNDLED_EXCLUSIONS: &[&str] = &[
    "ebkr-r2modman", "ebkr-r2modman_dsp", "ebkr-BT2TS", "Harb-AttributeFinder", "ethanbrews-RiskOfRainModManager",
    "scottbot95-RoR2ModManager", "HoodedDeath-RiskOfDeathModManager", "Elaviers-GCManager",
    "MythicManiac-MythicModManager", "Higgs1-Lighthouse", "ethanbrews-Forecast_Mod_Manager",
    "3c079bcb4f34402f-BepInExPack", "Dasvcx-Enforcer", "SgtPopNFresh-BepInExPack", "TheLamiaLover-MobileTurretFungus",
    "Squidy-RogueWisp", "TheLamiaLover-ItemStatsMod", "Foldex-r2mod_cli", "gnonme-CustomItemsSDK",
    "gnonme-ModThatIsNotMod_Unity_Tools", "L4rs-QuickFSR", "MPModTeam-Boneworks_MP", "MADH95Mods-JSONRenameUtility",
    "GamefaceGamers-Mod_Sync", "Pyoid-Hook_Line_and_Sinker", "GardenGals-Hatchery", "Stoat_Games-TS_Build",
];

pub fn agent() -> ureq::Agent {
    if crate::sandbox::active() {
        // only this machine resolves: every other request fails at once without leaving it
        return ureq::AgentBuilder::new().resolver(crate::sandbox::resolve).build();
    }
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT
        .get_or_init(|| {
            ureq::AgentBuilder::new()
                .user_agent(concat!("Kastrel/", env!("CARGO_PKG_VERSION")))
                .timeout_connect(Duration::from_secs(15))
                .timeout_read(Duration::from_secs(60))
                .build()
        })
        .clone()
}

// ---------------------------------------------------------------- CDN

static PREFERRED_CDN: RwLock<Option<usize>> = RwLock::new(None);

/// Probe CDNs in order and pick the first healthy one.
pub fn check_cdn() -> Result<String> {
    check_cdn_with(&|host| format!("https://{host}/healthz?disableCache={}", chrono::Utc::now().timestamp_millis()))
}

/// [`check_cdn`] with the health-check address of each CDN host given by `health_url`.
pub(crate) fn check_cdn_with(health_url: &dyn Fn(&str) -> String) -> Result<String> {
    for (i, host) in CDNS.iter().enumerate() {
        let url = health_url(host);
        let ok = agent()
            .get(&url)
            .timeout(Duration::from_secs(5))
            .set("Cache-Control", "no-cache")
            .set("Pragma", "no-cache")
            .call()
            .map(|r| r.status() == 200)
            .unwrap_or(false);
        if ok {
            *PREFERRED_CDN.write().unwrap() = Some(i);
            return Ok(host.to_string());
        }
    }
    Err(Error::new("Can't reach content delivery networks", "All Thunderstore CDNs seem to be inaccessible.")
        .with_solution("Check your internet connection. A VPN or mobile hotspot may help."))
}

pub fn preferred_cdn() -> Option<&'static str> {
    PREFERRED_CDN.read().unwrap().map(|i| CDNS[i])
}

pub fn toggle_cdn() -> &'static str {
    let mut g = PREFERRED_CDN.write().unwrap();
    let next = match *g {
        Some(i) => (i + 1) % CDNS.len(),
        None => 1 % CDNS.len(),
    };
    *g = Some(next);
    CDNS[next]
}

pub fn cdn_label() -> String {
    // read once: asking `preferred_cdn` again while the guard is held would take the lock twice
    let current = *PREFERRED_CDN.read().unwrap();
    match current {
        None | Some(0) => format!("Main CDN ({})", CDNS[current.unwrap_or(0)]),
        Some(i) => format!("Mirror #{i} ({})", CDNS[i]),
    }
}

pub fn add_cdn_param(url: &str) -> String {
    add_cdn_param_for(url, preferred_cdn())
}

/// [`add_cdn_param`] for the CDN `cdn` (none: the address stays as it is).
pub(crate) fn add_cdn_param_for(url: &str, cdn: Option<&str>) -> String {
    let Some(host) = cdn else { return url.to_string() };
    match url::Url::parse(url) {
        Ok(mut u) => {
            let pairs: Vec<(String, String)> =
                u.query_pairs().filter(|(k, _)| k != "cdn").map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
            {
                let mut q = u.query_pairs_mut();
                q.clear();
                for (k, v) in pairs {
                    q.append_pair(&k, &v);
                }
                q.append_pair("cdn", host);
            }
            u.to_string()
        }
        Err(_) => url.to_string(),
    }
}

pub fn replace_cdn_host(url: &str) -> String {
    replace_cdn_host_for(url, preferred_cdn())
}

/// [`replace_cdn_host`] for the CDN `cdn` (none: the address stays as it is).
pub(crate) fn replace_cdn_host_for(url: &str, cdn: Option<&str>) -> String {
    let Some(host) = cdn else { return url.to_string() };
    match url::Url::parse(url) {
        Ok(mut u) => {
            let _ = u.set_host(Some(host));
            u.to_string()
        }
        Err(_) => url.to_string(),
    }
}

// ---------------------------------------------------------------- Models

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackageVersion {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub full_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    pub version_number: String,
    #[serde(default)]
    pub dependencies: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub download_url: String,
    #[serde(default)]
    pub downloads: u64,
    #[serde(default)]
    pub date_created: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub website_url: String,
    #[serde(default)]
    pub is_active: bool,
    #[serde(default)]
    pub file_size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Package {
    pub name: String,
    pub full_name: String,
    pub owner: String,
    #[serde(default)]
    pub package_url: String,
    #[serde(default)]
    pub donation_link: Option<String>,
    #[serde(default)]
    pub date_created: String,
    #[serde(default)]
    pub date_updated: String,
    #[serde(default)]
    pub rating_score: i64,
    #[serde(default)]
    pub is_pinned: bool,
    #[serde(default)]
    pub is_deprecated: bool,
    #[serde(default)]
    pub has_nsfw_content: bool,
    #[serde(default)]
    pub categories: Vec<String>,
    pub versions: Vec<PackageVersion>,
    /// derived
    #[serde(skip)]
    pub total_downloads: u64,
}

impl Package {
    pub fn latest(&self) -> &PackageVersion {
        &self.versions[0]
    }
    pub fn version(&self, v: &str) -> Option<&PackageVersion> {
        self.versions.iter().find(|x| x.version_number == v)
    }
    pub fn is_modpack(&self) -> bool {
        self.categories.iter().any(|c| c == "Modpacks")
    }
    fn finish(&mut self) {
        self.total_downloads = self.versions.iter().map(|v| v.downloads).sum();
    }
    /// Drop data of older versions that can be derived (keeps memory and disk use low).
    fn slim(&mut self) {
        let Some(latest_desc) = self.versions.first().map(|v| v.description.clone()) else { return };
        let (owner, name) = (self.owner.clone(), self.name.clone());
        for v in self.versions.iter_mut().skip(1) {
            if v.description == latest_desc {
                v.description.clear();
            }
            v.icon.clear();
            v.website_url.clear();
            v.name.clear();
            v.full_name.clear();
            if v.download_url == default_download_url(&owner, &name, &v.version_number) {
                v.download_url.clear();
            }
        }
    }
    /// Description of a version (older versions inherit the latest one when identical).
    pub fn description_of<'a>(&'a self, v: &'a PackageVersion) -> &'a str {
        if v.description.is_empty() { &self.latest().description } else { &v.description }
    }
    pub fn download_url(&self, v: &PackageVersion) -> String {
        if v.download_url.is_empty() { default_download_url(&self.owner, &self.name, &v.version_number) } else { v.download_url.clone() }
    }
}

pub fn default_download_url(owner: &str, name: &str, version: &str) -> String {
    format!("https://thunderstore.io/package/download/{owner}/{name}/{version}/")
}

/// In-memory package list for one community.
#[derive(Debug, Default)]
pub struct PackageList {
    pub packages: Vec<Arc<Package>>,
    pub by_name: HashMap<String, usize>,
    pub categories: Vec<String>,
    pub hash: Option<String>,
    pub updated: Option<chrono::DateTime<chrono::Utc>>,
}

impl PackageList {
    pub fn new(mut packages: Vec<Package>, hash: Option<String>, updated: Option<chrono::DateTime<chrono::Utc>>) -> Self {
        packages.retain(|p| !p.versions.is_empty());
        for p in &mut packages {
            p.finish();
            p.slim();
        }
        // default order: pinned, non-deprecated, date_updated desc
        packages.sort_by(|a, b| {
            b.is_pinned
                .cmp(&a.is_pinned)
                .then(a.is_deprecated.cmp(&b.is_deprecated))
                .then(b.date_updated.cmp(&a.date_updated))
        });
        let mut cats: HashSet<String> = HashSet::new();
        for p in &packages {
            cats.extend(p.categories.iter().cloned());
        }
        let mut categories: Vec<String> = cats.into_iter().collect();
        categories.sort();
        let packages: Vec<Arc<Package>> = packages.into_iter().map(Arc::new).collect();
        let by_name = packages.iter().enumerate().map(|(i, p)| (p.full_name.clone(), i)).collect();
        Self { packages, by_name, categories, hash, updated }
    }
    pub fn get(&self, full_name: &str) -> Option<&Arc<Package>> {
        self.by_name.get(full_name).map(|&i| &self.packages[i])
    }
    pub fn len(&self) -> usize {
        self.packages.len()
    }
    pub fn is_empty(&self) -> bool {
        self.packages.is_empty()
    }
}

// ---------------------------------------------------------------- Local DB

#[derive(Serialize, Deserialize, Default)]
struct DbMeta {
    hash: Option<String>,
    date_updated: Option<chrono::DateTime<chrono::Utc>>,
}

fn db_file(dir: &Path, community_key: &str) -> PathBuf {
    dir.join(format!("{community_key}.json"))
}
fn meta_file(dir: &Path, community_key: &str) -> PathBuf {
    dir.join(format!("{community_key}.meta.json"))
}

pub fn has_local_cache(dir: &Path, community_key: &str) -> bool {
    meta_file(dir, community_key).exists() && db_file(dir, community_key).exists()
}

pub fn load_local(dir: &Path, community_key: &str) -> Option<PackageList> {
    let meta: DbMeta = std::fs::read_to_string(meta_file(dir, community_key))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let f = std::fs::File::open(db_file(dir, community_key)).ok()?;
    let pkgs: Vec<Package> = serde_json::from_reader(std::io::BufReader::new(f)).ok()?;
    Some(PackageList::new(pkgs, meta.hash, meta.date_updated))
}

pub fn reset_local(dir: &Path, community_key: &str) {
    let _ = std::fs::remove_file(db_file(dir, community_key));
    let _ = std::fs::remove_file(meta_file(dir, community_key));
}

fn touch_meta(dir: &Path, community_key: &str, hash: &str) -> Result<chrono::DateTime<chrono::Utc>> {
    let now = chrono::Utc::now();
    std::fs::create_dir_all(dir)?;
    std::fs::write(
        meta_file(dir, community_key),
        serde_json::to_string(&DbMeta { hash: Some(hash.to_string()), date_updated: Some(now) })?,
    )?;
    Ok(now)
}

// ---------------------------------------------------------------- Exclusions

static EXCLUSIONS: RwLock<Option<HashSet<String>>> = RwLock::new(None);

pub fn exclusions() -> HashSet<String> {
    if let Some(e) = EXCLUSIONS.read().unwrap().as_ref() {
        return e.clone();
    }
    BUNDLED_EXCLUSIONS.iter().map(|s| s.to_string()).collect()
}

pub fn refresh_exclusions() {
    refresh_exclusions_from(EXCLUSIONS_URL)
}

/// [`refresh_exclusions`] from the list at `url`.
pub(crate) fn refresh_exclusions_from(url: &str) {
    if let Ok(resp) = agent().get(url).timeout(Duration::from_secs(20)).call() {
        if let Ok(text) = resp.into_string() {
            let set: HashSet<String> =
                text.split('\n').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
            if !set.is_empty() {
                *EXCLUSIONS.write().unwrap() = Some(set);
            }
        }
    }
}

// ---------------------------------------------------------------- Fetch

fn fetch_gz(url: &str) -> Result<Vec<u8>> {
    let resp = agent().get(url).timeout(Duration::from_secs(300)).call()?;
    let mut raw = Vec::new();
    resp.into_reader().read_to_end(&mut raw).map_err(|e| Error::new("Download failed", e.to_string()))?;
    Ok(raw)
}

fn gunzip(raw: &[u8]) -> Result<Vec<u8>> {
    if raw.len() >= 2 && raw[0] == 0x1f && raw[1] == 0x8b {
        let mut d = flate2::read::GzDecoder::new(raw);
        let mut out = Vec::new();
        d.read_to_end(&mut out).map_err(|e| Error::new("Failed to decompress", e.to_string()))?;
        Ok(out)
    } else {
        Ok(raw.to_vec())
    }
}

fn sha256_hex(data: &[u8]) -> String {
    use sha2::Digest;
    let h = sha2::Sha256::digest(data);
    h.iter().map(|b| format!("{b:02x}")).collect()
}

fn retry<T>(attempts: u32, wait: Duration, mut f: impl FnMut() -> Result<T>) -> Result<T> {
    let mut last = None;
    for i in 0..attempts {
        match f() {
            Ok(v) => return Ok(v),
            Err(e) => {
                last = Some(e);
                if i + 1 < attempts {
                    std::thread::sleep(wait);
                }
            }
        }
    }
    Err(last.unwrap())
}

#[derive(Debug, Clone)]
pub enum SyncProgress {
    CheckingIndex,
    Loading { done: usize, total: usize },
    Pruning,
    Processing,
}

impl SyncProgress {
    pub fn label(&self) -> String {
        match self {
            SyncProgress::CheckingIndex => "Checking for mod list updates from Thunderstore".into(),
            SyncProgress::Loading { done, total } => {
                format!("Loading latest mod list from Thunderstore: {}%", if *total == 0 { 0 } else { done * 100 / total })
            }
            SyncProgress::Pruning => "Pruning removed mods from local cache".into(),
            SyncProgress::Processing => "Processing the mod list".into(),
        }
    }
}

/// Sync the package list for one game. Returns `None` if the local cache was already current.
pub fn sync(
    db_dir: &Path,
    community_key: &str,
    package_index_url: &str,
    force: bool,
    progress: &dyn Fn(SyncProgress),
) -> Result<Option<PackageList>> {
    sync_with(db_dir, community_key, package_index_url, force, progress, preferred_cdn(), crate::sandbox::retry_wait(Duration::from_secs(1)))
}

/// [`sync`] through the CDN `cdn`; `wait` is the pause unit between retries (index: 2x, chunks: 5x).
pub(crate) fn sync_with(
    db_dir: &Path,
    community_key: &str,
    package_index_url: &str,
    force: bool,
    progress: &dyn Fn(SyncProgress),
    cdn: Option<&str>,
    wait: Duration,
) -> Result<Option<PackageList>> {
    progress(SyncProgress::CheckingIndex);
    let index_url = add_cdn_param_for(package_index_url, cdn);
    let raw = retry(5, wait * 2, || fetch_gz(&index_url))?;
    let hash = sha256_hex(&raw);
    let chunks: Vec<String> = serde_json::from_slice(&gunzip(&raw)?)
        .map_err(|e| Error::new("Failed to read mod list index", e.to_string()))?;
    if chunks.is_empty() {
        return Err(Error::new("Failed to read mod list index", "The index is empty"));
    }
    let current: DbMeta = std::fs::read_to_string(meta_file(db_dir, community_key))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    if !force && current.hash.as_deref() == Some(hash.as_str()) && db_file(db_dir, community_key).exists() {
        touch_meta(db_dir, community_key, &hash)?;
        return Ok(None);
    }
    let excl = exclusions();
    let mut all: Vec<Package> = Vec::new();
    let total = chunks.len();
    for (i, chunk) in chunks.iter().enumerate() {
        progress(SyncProgress::Loading { done: i, total });
        let url = replace_cdn_host_for(chunk, cdn);
        let bytes = retry(3, wait * 5, || fetch_gz(&url).and_then(|r| gunzip(&r))).map_err(|e| {
            Error::new(
                "Failed to fully refresh the online mod list. Some mod versions might be unavailable.",
                format!("Only {i} out of {total} parts of the list were updated successfully. {}", e.message),
            )
        })?;
        let pkgs: Vec<Package> = serde_json::from_slice(&bytes)
            .map_err(|e| Error::new("Failed to parse mod list", e.to_string()))?;
        all.extend(pkgs.into_iter().filter(|p| !excl.contains(&p.full_name) && !p.versions.is_empty()).map(|mut p| {
            p.slim();
            p
        }));
    }
    progress(SyncProgress::Pruning);
    std::fs::create_dir_all(db_dir)?;
    let tmp = db_dir.join(format!("{community_key}.json.tmp"));
    {
        let f = std::fs::File::create(&tmp)?;
        serde_json::to_writer(std::io::BufWriter::new(f), &all)?;
    }
    std::fs::rename(&tmp, db_file(db_dir, community_key))?;
    let now = touch_meta(db_dir, community_key, &hash)?;
    progress(SyncProgress::Processing);
    Ok(Some(PackageList::new(all, Some(hash), Some(now))))
}

// ---------------------------------------------------------------- README / CHANGELOG

pub fn fetch_markdown(owner: &str, name: &str, version: &str, kind: &str) -> Result<String> {
    fetch_markdown_from("https://thunderstore.io", owner, name, version, kind)
}

/// [`fetch_markdown`] from the Thunderstore site at `base`.
pub(crate) fn fetch_markdown_from(base: &str, owner: &str, name: &str, version: &str, kind: &str) -> Result<String> {
    let url = format!("{base}/api/cyberstorm/package/{owner}/{name}/v/{version}/{kind}/");
    let v: serde_json::Value = agent()
        .get(&url)
        .timeout(Duration::from_secs(20))
        .call()?
        .into_json()
        .map_err(|e| Error::new(&format!("Unable to fetch {}", kind.to_uppercase()), e.to_string()))?;
    let markdown = v.get("markdown").and_then(|m| m.as_str()).map(String::from);
    let html = v.get("html").and_then(|m| m.as_str()).map(String::from);
    markdown
        .or(html)
        .ok_or_else(|| Error::new(&format!("Unable to fetch {}", kind.to_uppercase()), "Empty response"))
}

// ---------------------------------------------------------------- Filtering / sorting

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortStyle {
    #[default]
    Relevance,
    LastUpdated,
    Alphabetical,
    DownloadCount,
    Rating,
}

impl SortStyle {
    pub const ALL: [SortStyle; 5] =
        [SortStyle::Relevance, SortStyle::LastUpdated, SortStyle::Alphabetical, SortStyle::DownloadCount, SortStyle::Rating];
    pub fn label(&self) -> &'static str {
        match self {
            SortStyle::Relevance => "Relevance",
            SortStyle::LastUpdated => "Last updated",
            SortStyle::Alphabetical => "Alphabetical",
            SortStyle::DownloadCount => "Download count",
            SortStyle::Rating => "Rating",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct OnlineFilter {
    pub search: String,
    pub sort: SortStyle,
    pub reverse: bool,
    pub allow_nsfw: bool,
    pub show_deprecated: bool,
    pub any_of: Vec<String>,
    pub all_of: Vec<String>,
    pub none_of: Vec<String>,
}

pub fn search_keys(q: &str) -> Vec<String> {
    q.trim().to_lowercase().split([' ', '_']).filter(|s| !s.is_empty()).map(String::from).collect()
}

pub fn apply_filter(list: &PackageList, f: &OnlineFilter) -> Vec<Arc<Package>> {
    let mut v: Vec<Arc<Package>> = list.packages.clone();
    match f.sort {
        SortStyle::Relevance => {}
        SortStyle::LastUpdated => v.sort_by(|a, b| b.date_updated.cmp(&a.date_updated)),
        SortStyle::Alphabetical => v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
        SortStyle::DownloadCount => v.sort_by(|a, b| b.total_downloads.cmp(&a.total_downloads)),
        SortStyle::Rating => v.sort_by(|a, b| b.rating_score.cmp(&a.rating_score)),
    }
    if f.reverse {
        v.reverse();
    }
    let keys = search_keys(&f.search);
    if !keys.is_empty() {
        v.retain(|p| {
            let n = p.full_name.replace([' ', '_'], "").to_lowercase();
            let d = p.latest().description.to_lowercase();
            keys.iter().all(|k| n.contains(k.as_str()) || d.contains(k.as_str()))
        });
    }
    if !f.allow_nsfw {
        v.retain(|p| !p.has_nsfw_content);
    }
    if !f.show_deprecated {
        v.retain(|p| !p.is_deprecated);
    }
    if !f.none_of.is_empty() {
        v.retain(|p| !p.categories.iter().any(|c| f.none_of.contains(c)));
    }
    if !f.any_of.is_empty() {
        v.retain(|p| p.categories.iter().any(|c| f.any_of.contains(c)));
    }
    if !f.all_of.is_empty() {
        v.retain(|p| f.all_of.iter().all(|c| p.categories.contains(c)));
    }
    if f.sort == SortStyle::Relevance && !f.search.trim().is_empty() {
        let q = f.search.trim().to_lowercase();
        let soft = |s: &str| s.replace([' ', '_'], "").to_lowercase();
        let qs = soft(&q);
        let bucket = |p: &Package| -> u8 {
            if p.name.to_lowercase() == q || p.full_name.to_lowercase() == q {
                0
            } else if p.owner.to_lowercase() == q {
                1
            } else if soft(&p.name) == qs || soft(&p.full_name) == qs {
                2
            } else if soft(&p.owner) == qs {
                3
            } else {
                4
            }
        };
        v.sort_by_key(|p| bucket(p)); // stable
    }
    v
}

#[cfg(test)]
#[path = "tests/thunderstore.rs"]
mod tests;
