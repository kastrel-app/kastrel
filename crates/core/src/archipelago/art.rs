//! Pictures for the games of a multiworld.
//!
//! Archipelago knows games only by name. Games that Thunderstore knows come with cover art and
//! a Steam id; for the others the Steam store is asked once by name and the answer is kept.
use crate::Result;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

/// Game names differ in punctuation between sources ("R.E.P.O" / "R.E.P.O.",
/// "Monster Hunter World" / "Monster Hunter: World"): compare letters and digits only.
pub fn game_key(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// The store entry that is this game: the same name, or else the shortest one that merely
/// adds to it or drops an addition ("... - GOTY Edition", "... Remake"). Anything looser
/// would put another game's picture next to a player.
pub fn pick_app(key: &str, results: &[(u64, String)]) -> Option<u64> {
    if key.len() < 4 {
        return results.iter().find(|(_, n)| game_key(n) == key).map(|(id, _)| *id);
    }
    let mut best: Option<(usize, u64)> = None;
    for (id, name) in results {
        let k = game_key(name);
        if k == key {
            return Some(*id);
        }
        if k.len() >= 6 && (k.starts_with(key) || key.starts_with(&k)) {
            let extra = k.len().abs_diff(key.len());
            if best.is_none_or(|(e, _)| extra < e) {
                best = Some((extra, *id));
            }
        }
    }
    best.map(|(_, id)| id)
}

/// Ask the Steam store for a game by name. `Ok(None)`: the store has no game of that name.
pub fn steam_search(name: &str) -> Result<Option<u64>> {
    steam_search_at(STORE, name)
}

const STORE: &str = "https://store.steampowered.com";

/// [`steam_search`] at the store `base`.
pub(crate) fn steam_search_at(base: &str, name: &str) -> Result<Option<u64>> {
    let v: Value = crate::thunderstore::agent()
        .get(&format!("{base}/api/storesearch/"))
        .query("term", name)
        .query("l", "english")
        .query("cc", "US")
        .timeout(Duration::from_secs(12))
        .call()?
        .into_json()
        .map_err(|e| crate::Error::new("Steam search", e.to_string()))?;
    let results: Vec<(u64, String)> = v
        .get("items")
        .and_then(|i| i.as_array())
        .map(|a| a.iter().filter_map(|x| Some((x.get("id")?.as_u64()?, x.get("name")?.as_str()?.to_string()))).collect())
        .unwrap_or_default();
    Ok(pick_app(&game_key(name), &results))
}

/// Remembered answers of [`steam_search`] by [`game_key`]; 0 = the store has no such game.
pub fn load_ids(file: &Path) -> HashMap<String, u64> {
    std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save_ids(file: &Path, ids: &HashMap<String, u64>) {
    if let Some(p) = file.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    if let Ok(t) = serde_json::to_string(ids) {
        let _ = std::fs::write(file, t);
    }
}

/// Wide picture for the top of a window.
pub fn hero_url(app_id: u64) -> String {
    format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{app_id}/library_hero.jpg")
}

/// Small wide picture, good as a thumbnail.
pub fn capsule_url(app_id: u64) -> String {
    format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{app_id}/capsule_231x87.jpg")
}

/// Medium wide picture for cards.
pub fn header_url(app_id: u64) -> String {
    format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{app_id}/header.jpg")
}

/// Card picture and thumbnail of a game as the store names them. Newer games keep them at
/// addresses that cannot be built from the id, so this is asked where [`header_url`] or
/// [`capsule_url`] lead nowhere. `Ok(None)`: the store shows no such pictures.
pub fn steam_pictures(app_id: u64) -> Result<Option<(String, String)>> {
    steam_pictures_at(STORE, app_id)
}

/// [`steam_pictures`] at the store `base`.
pub(crate) fn steam_pictures_at(base: &str, app_id: u64) -> Result<Option<(String, String)>> {
    let v: Value = crate::thunderstore::agent()
        .get(&format!("{base}/api/appdetails"))
        .query("appids", &app_id.to_string())
        .query("filters", "basic")
        .timeout(Duration::from_secs(12))
        .call()?
        .into_json()
        .map_err(|e| crate::Error::new("Steam pictures", e.to_string()))?;
    Ok(pictures_of(&v, app_id))
}

fn pictures_of(v: &Value, app_id: u64) -> Option<(String, String)> {
    let data = v.get(app_id.to_string())?.get("data")?;
    // without the "?t=..." at the end, so the file type stays readable from the address
    let url = |k: &str| data.get(k).and_then(|u| u.as_str()).map(|u| u.split('?').next().unwrap_or(u).to_string()).filter(|u| u.starts_with("https://"));
    Some((url("header_image")?, url("capsule_image")?))
}

/// Remembered answers of [`steam_pictures`] by Steam id.
pub fn load_pictures(file: &Path) -> HashMap<u64, (String, String)> {
    std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save_pictures(file: &Path, pictures: &HashMap<u64, (String, String)>) {
    if let Ok(t) = serde_json::to_string(pictures) {
        let _ = std::fs::write(file, t);
    }
}

/// DiceBear styles for players' faces, picked for outlines that differ even when small: a
/// robot, a pixel person, a drawn person in colour and a line drawing. All of them may be used
/// without naming their makers (public domain, Bottts "free for personal and commercial use").
const FACE_STYLES: [&str; 4] = ["bottts", "pixel-art", "open-peeps", "notionists"];

/// Background colours of the faces. Eleven and four share no divisor, so neighbouring slots
/// differ in both, and the first 44 slots of a room all look different.
pub const FACE_COLORS: [u32; 11] = [0xf87171, 0xfb923c, 0xfacc15, 0xa3e635, 0x2dd4bf, 0x38bdf8, 0x818cf8, 0xc084fc, 0xf472b6, 0x4ade80, 0x94a3b8];

/// FNV-1a of the name, because the standard hasher may change between Rust versions.
fn name_hash(name: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in name.trim().to_lowercase().bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Style and colour of a player's face. By slot, so everyone in a room sees the same, and
/// by name where the slot is not known.
fn face_look(name: &str, slot: Option<i64>) -> (&'static str, u32) {
    let (style, color) = match slot {
        Some(s) if s > 0 => (s as usize % FACE_STYLES.len(), s as usize % FACE_COLORS.len()),
        _ => {
            let h = name_hash(name);
            ((h % FACE_STYLES.len() as u64) as usize, ((h / FACE_STYLES.len() as u64) % FACE_COLORS.len() as u64) as usize)
        }
    };
    (FACE_STYLES[style], FACE_COLORS[color])
}

/// The background colour of a player's face, for what stands in while it loads.
pub fn avatar_color(name: &str, slot: Option<i64>) -> u32 {
    face_look(name, slot).1
}

/// A drawn face for a player, from DiceBear. The name itself stays here: the service only
/// gets a number computed from it.
pub fn avatar_url(name: &str, slot: Option<i64>) -> String {
    let (style, color) = face_look(name, slot);
    format!("https://api.dicebear.com/9.x/{style}/png?seed={:016x}&size=128&backgroundColor={color:06x}&backgroundType=solid", name_hash(name))
}

#[cfg(test)]
#[path = "../tests/archipelago_art.rs"]
mod tests;
