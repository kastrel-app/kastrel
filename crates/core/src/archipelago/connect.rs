//! Archipelago Connect (<https://github.com/kastrel-app/archipelago-connect>).
//!
//! An index says per game (by Thunderstore community) which Archipelago mod it uses and which
//! companion mods Kastrel installs with it; usually an adapter of ours that teaches the mod the
//! connect protocol. Before a start, Kastrel writes the connect file into the profile, which tells
//! those mods where to connect (Kastrel's proxy), without any password.
//!
//! The index is only used with a valid Ed25519 signature, and every package only with the
//! checksum the index names.
use super::{local_dir, ApProfile, Role};
use crate::ecosystem::Game;
use crate::{fsutil, Error, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

const RELEASE: &str = "https://github.com/kastrel-app/archipelago-connect/releases/download/packages";
const INDEX_FILE: &str = "index.json";
const SIG_FILE: &str = "index.json.sig";
/// Key the index is signed with (the private half is a secret of the repository's build).
const PUBLIC_KEY: [u8; 32] = [
    0xf9, 0xc0, 0x0c, 0xe4, 0x4a, 0x30, 0x0b, 0x12, 0x4f, 0xe8, 0x90, 0xa3, 0x4e, 0x40, 0x33, 0xa3, 0x55, 0xec, 0x89, 0x52, 0x71, 0xb5, 0xeb, 0x09,
    0x93, 0xa0, 0x45, 0xf7, 0xeb, 0xbd, 0xd2, 0x4b,
];
/// The file the game's mods read, inside the profile's local folder.
pub const CONNECT_FILE: &str = "archipelago-connect.json";
const MAX_INDEX: u64 = 4 << 20;
const MAX_PACKAGE: u64 = 64 << 20;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Index {
    pub format: u32,
    /// By Thunderstore community, the [`Game::identifier`].
    pub games: BTreeMap<String, Entry>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Entry {
    /// The game's name inside Archipelago.
    pub archipelago_game: String,
    /// Thunderstore package (`Namespace-Name`) of the game's Archipelago mod.
    #[serde(rename = "mod")]
    pub mod_name: String,
    /// Only the lobby host connects; joining players get the connection from the host.
    pub host_only: bool,
    /// Version of the mod the companions were last checked against.
    pub mod_version: String,
    pub companions: Vec<Companion>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "lowercase")]
pub enum Companion {
    /// One of ours, from the release of the connect repository.
    Kastrel(Package),
    /// Any package on Thunderstore.
    Thunderstore { package: String },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Package {
    /// `Kastrel-Name`, also the name it has once installed.
    pub name: String,
    pub version: String,
    pub url: String,
    pub sha256: String,
    pub mod_version: String,
}

impl Entry {
    /// Names of the mods that make up the setup besides the Archipelago mod itself.
    pub fn companion_names(&self) -> Vec<String> {
        self.companions
            .iter()
            .map(|c| match c {
                Companion::Kastrel(p) => p.name.clone(),
                Companion::Thunderstore { package } => package.clone(),
            })
            .collect()
    }
}

static CURRENT: RwLock<Option<Arc<Index>>> = RwLock::new(None);

impl Index {
    /// The index in use; empty until [`Index::set_current`] installed one.
    pub fn current() -> Arc<Self> {
        CURRENT.read().unwrap().clone().unwrap_or_default()
    }

    pub fn set_current(index: Self) {
        *CURRENT.write().unwrap() = Some(Arc::new(index));
    }

    pub fn entry_for(&self, game: &Game) -> Option<&Entry> {
        self.games.get(&game.identifier)
    }

    /// Names of all our packages (not on Thunderstore), in any game.
    pub fn kastrel_package_names(&self) -> std::collections::HashSet<String> {
        self.games
            .values()
            .flat_map(|e| &e.companions)
            .filter_map(|c| if let Companion::Kastrel(p) = c { Some(p.name.clone()) } else { None })
            .collect()
    }

    /// The index from `json`, if `sig` is a valid signature of exactly these bytes.
    pub fn parse_signed(json: &[u8], sig: &[u8]) -> Result<Self> {
        if !verify(&PUBLIC_KEY, json, sig) {
            return Err(Error::new("Archipelago Connect", "The index has no valid signature."));
        }
        let index: Self = serde_json::from_slice(json)?;
        if index.format != 1 {
            return Err(Error::new("Archipelago Connect", format!("Index format {} is not supported; update Kastrel.", index.format)));
        }
        Ok(index)
    }

    /// The last index that was downloaded into `dir`, if it is still intact.
    pub fn load(dir: &Path) -> Option<Self> {
        let json = fs::read(dir.join(INDEX_FILE)).ok()?;
        let sig = fs::read(dir.join(SIG_FILE)).ok()?;
        Self::parse_signed(&json, &sig).ok()
    }

    /// Download the current index into `dir`. Returns it if it differs from the one there.
    pub fn update(dir: &Path) -> Result<Option<Self>> {
        Self::update_from(dir, RELEASE)
    }

    pub fn update_from(dir: &Path, base: &str) -> Result<Option<Self>> {
        let json = get(&format!("{base}/{INDEX_FILE}"), MAX_INDEX)?;
        let sig = get(&format!("{base}/{SIG_FILE}"), 1024)?;
        let index = Self::parse_signed(&json, &sig)?;
        if fs::read(dir.join(INDEX_FILE)).ok().as_deref() == Some(&json[..]) && Self::load(dir).is_some() {
            return Ok(None);
        }
        fs::create_dir_all(dir)?;
        write_atomic(&dir.join(SIG_FILE), &sig)?;
        write_atomic(&dir.join(INDEX_FILE), &json)?;
        Ok(Some(index))
    }
}

fn verify(key: &[u8; 32], msg: &[u8], sig: &[u8]) -> bool {
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key).verify(msg, sig).is_ok()
}

fn get(url: &str, limit: u64) -> Result<Vec<u8>> {
    let resp = crate::thunderstore::agent().get(url).timeout(std::time::Duration::from_secs(60)).call()?;
    let mut out = Vec::new();
    resp.into_reader().take(limit + 1).read_to_end(&mut out)?;
    if out.len() as u64 > limit {
        return Err(Error::new("Archipelago Connect", format!("{url} is larger than expected")));
    }
    Ok(out)
}

fn write_atomic(file: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = file.with_extension("part");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, file)?;
    Ok(())
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn safe_part(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')) && !s.contains("..")
}

/// The package as a zip in `dir/packages`, downloaded if needed; only with the right checksum.
pub fn fetch(pkg: &Package, dir: &Path) -> Result<PathBuf> {
    if !safe_part(&pkg.name) || !safe_part(&pkg.version) || !pkg.url.starts_with("https://") {
        return Err(Error::new("Archipelago Connect", format!("The index names an invalid package: {}", pkg.name)));
    }
    let folder = dir.join("packages");
    let file = folder.join(format!("{}-{}.zip", pkg.name, pkg.version));
    if fs::read(&file).is_ok_and(|b| sha256_hex(&b).eq_ignore_ascii_case(&pkg.sha256)) {
        return Ok(file);
    }
    let bytes = get(&pkg.url, MAX_PACKAGE)?;
    if !sha256_hex(&bytes).eq_ignore_ascii_case(&pkg.sha256) {
        return Err(Error::new("Archipelago Connect", format!("{} {} does not match its checksum and was not installed.", pkg.name, pkg.version)));
    }
    fs::create_dir_all(&folder)?;
    write_atomic(&file, &bytes)?;
    Ok(file)
}

/// Protocol 1 of the connect file.
#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct ConnectFile {
    pub protocol: u32,
    pub host: String,
    pub port: u16,
    pub slot: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub password: String,
    pub game: String,
    pub role: Role,
    /// Where the multiworld itself is, for mods that hand the host's connection on to players
    /// without Kastrel (no password: that stays with the proxy).
    #[serde(default, rename = "serverHost", skip_serializing_if = "String::is_empty")]
    pub server_host: String,
    #[serde(default, rename = "serverPort", skip_serializing_if = "is_zero")]
    pub server_port: u16,
}

fn is_zero(p: &u16) -> bool {
    *p == 0
}

pub fn connect_file(profile: &Path) -> PathBuf {
    local_dir(profile).join(CONNECT_FILE)
}

/// Tell the game's mods where to connect. `game_side` is the connection as the game gets it (the
/// proxy), `real` the profile's own (only its server address goes into the file).
pub fn write_connect_file(profile: &Path, game_side: &ApProfile, real: &ApProfile, archipelago_game: &str) -> Result<()> {
    let ap = game_side;
    let proxied = real.host.trim() != ap.host.trim() || real.port != ap.port;
    let f = ConnectFile {
        protocol: 1,
        host: ap.host.trim().to_string(),
        port: ap.port,
        slot: ap.slot.trim().to_string(),
        password: ap.password.clone(),
        game: archipelago_game.to_string(),
        role: ap.role,
        server_host: if proxied { real.host.trim().to_string() } else { String::new() },
        server_port: if proxied { real.port } else { 0 },
    };
    let text = serde_json::to_string_pretty(&f)?;
    let file = connect_file(profile);
    if fs::read_to_string(&file).ok().as_deref() == Some(text.as_str()) {
        return Ok(());
    }
    fs::create_dir_all(local_dir(profile))?;
    fs::write(file, text)?;
    Ok(())
}

pub fn remove_connect_file(profile: &Path) -> Result<()> {
    fsutil::remove_file_if_exists(&connect_file(profile))
}

#[cfg(test)]
mod tests {
    use super::*;

    const INDEX: &str = r#"{
  "format": 1,
  "games": {
    "lethal-company": {
      "archipelagoGame": "Lethal Company",
      "mod": "APLC-APLC",
      "hostOnly": true,
      "modVersion": "0.8.0",
      "companions": [
        { "source": "kastrel", "name": "Kastrel-APLC_Autoconnect", "version": "1.0.0", "url": "https://example.org/a.zip", "sha256": "00", "modVersion": "0.8.0" },
        { "source": "thunderstore", "package": "Someone-Other" }
      ]
    }
  }
}"#;

    fn key() -> ring::signature::Ed25519KeyPair {
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap()
    }

    #[test]
    fn only_signed_bytes_count() {
        use ring::signature::KeyPair;
        let k = key();
        let pk: [u8; 32] = k.public_key().as_ref().try_into().unwrap();
        let sig = k.sign(INDEX.as_bytes());
        assert!(verify(&pk, INDEX.as_bytes(), sig.as_ref()));
        let changed = INDEX.replace("APLC-APLC", "Evil-Mod");
        assert!(!verify(&pk, changed.as_bytes(), sig.as_ref()));
        assert!(!verify(&pk, INDEX.as_bytes(), &sig.as_ref()[..63]));
        // signed by another key than the one Kastrel trusts
        assert!(Index::parse_signed(INDEX.as_bytes(), sig.as_ref()).is_err());
    }

    #[test]
    fn index_format() {
        let i: Index = serde_json::from_str(INDEX).unwrap();
        let e = &i.games["lethal-company"];
        assert_eq!(e.mod_name, "APLC-APLC");
        assert!(e.host_only);
        assert_eq!(e.companion_names(), vec!["Kastrel-APLC_Autoconnect".to_string(), "Someone-Other".to_string()]);
        assert!(matches!(&e.companions[0], Companion::Kastrel(p) if p.version == "1.0.0"));
    }

    #[test]
    fn connect_file_has_no_password_through_the_proxy() {
        let tmp = tempfile::tempdir().unwrap();
        let ap = ApProfile { host: "127.0.0.1".into(), port: 38281, slot: "Player One".into(), password: String::new(), role: Role::Host, ..Default::default() };
        write_connect_file(tmp.path(), &ap, &ap, "Lethal Company").unwrap();
        assert!(!fs::read_to_string(connect_file(tmp.path())).unwrap().contains("serverHost"), "no proxy, no second address");
        let text = fs::read_to_string(connect_file(tmp.path())).unwrap();
        assert!(!text.contains("password"));
        let f: ConnectFile = serde_json::from_str(&text).unwrap();
        assert_eq!((f.protocol, f.port, f.slot.as_str(), f.game.as_str(), f.role), (1, 38281, "Player One", "Lethal Company", Role::Host));
        assert!(text.contains("\"role\": \"host\""));
        remove_connect_file(tmp.path()).unwrap();
        assert!(!connect_file(tmp.path()).exists());
    }

    #[test]
    fn package_names_stay_inside_the_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let bad = Package { name: "../evil".into(), version: "1.0.0".into(), url: "https://x/y.zip".into(), ..Default::default() };
        assert!(fetch(&bad, tmp.path()).is_err());
        let plain = Package { name: "Kastrel-A".into(), version: "1.0.0".into(), url: "http://x/y.zip".into(), ..Default::default() };
        assert!(fetch(&plain, tmp.path()).is_err());
    }

    /// Against the real release: `cargo test -p kastrel-core published_index -- --ignored`
    #[test]
    #[ignore]
    fn published_index_and_packages() {
        let tmp = tempfile::tempdir().unwrap();
        let index = Index::update(tmp.path()).unwrap().expect("a fresh folder takes the index");
        assert!(Index::load(tmp.path()).is_some());
        assert!(Index::update(tmp.path()).unwrap().is_none(), "unchanged index is not reported again");
        for entry in index.games.values() {
            for c in &entry.companions {
                if let Companion::Kastrel(p) = c {
                    assert!(fetch(p, tmp.path()).unwrap().is_file());
                }
            }
        }
    }

    /// The real adapter package installs like a mod: `cargo test -p kastrel-core companion_installs -- --ignored`
    #[test]
    #[ignore]
    fn companion_installs_into_a_profile() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = crate::paths::Paths::new(tmp.path().join("root"), tmp.path().join("app"));
        let eco = crate::ecosystem::Ecosystem::bundled();
        let game = eco.game("LethalCompany").expect("bundled game");
        let ctx = crate::install::Ctx::new(&paths, &eco, &game, "Default");
        fs::create_dir_all(&ctx.profile).unwrap();
        let index = Index::update(&tmp.path().join("connect")).unwrap().unwrap();
        let Companion::Kastrel(pkg) = &index.entry_for(&game).expect("lethal-company entry").companions[0] else { panic!() };
        let zip = fetch(pkg, &tmp.path().join("connect")).unwrap();
        let mods = crate::local_import::import(&ctx, &zip, &crate::local_import::inspect(&zip)).unwrap();
        let m = mods.iter().find(|m| m.name == pkg.name).expect("installed under the package name");
        assert_eq!(m.version.to_string(), pkg.version);
        let dll = walkdir::WalkDir::new(ctx.profile.join("BepInEx")).into_iter().filter_map(|e| e.ok()).find(|e| e.file_name() == "Kastrel.APLC_Autoconnect.dll");
        let dll = dll.expect("adapter DLL in the profile");
        println!("installed at {}", dll.path().strip_prefix(&ctx.profile).unwrap().display());
        assert!(dll.path().starts_with(ctx.profile.join("BepInEx").join("plugins")));
    }

    #[test]
    fn a_cached_package_with_the_right_sum_is_used() {
        let tmp = tempfile::tempdir().unwrap();
        let body = b"zip bytes";
        let pkg = Package { name: "Kastrel-A".into(), version: "1.0.0".into(), url: "https://unreachable.invalid/a.zip".into(), sha256: sha256_hex(body), ..Default::default() };
        fs::create_dir_all(tmp.path().join("packages")).unwrap();
        fs::write(tmp.path().join("packages/Kastrel-A-1.0.0.zip"), body).unwrap();
        assert!(fetch(&pkg, tmp.path()).is_ok());
    }
}
