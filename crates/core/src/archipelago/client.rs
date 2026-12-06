//! Archipelago network client.
//!
//! Kastrel never plays a slot itself. It follows a slot's connection and turns what the server
//! sends into something to show: chat and item log, hints, received items, players. The data
//! comes either from the game's own connection, which runs through Kastrel's local proxy
//! (see [`super::proxy`]), or, where the game is not connected on this computer, from a viewer
//! login with the `Tracker` tag, which the server accepts for any slot without a game check.
//! See `docs/network protocol.md` in the Archipelago repository.
use super::ws;
use crate::{Error, Result};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const REPLY_TIMEOUT: Duration = Duration::from_secs(12);
const POLL: Duration = Duration::from_millis(150);
const RETRY_AFTER: Duration = Duration::from_secs(5);
const MAX_LOG: usize = 3000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub host: String,
    pub port: u16,
    pub slot: String,
    pub password: String,
}

impl Target {
    pub fn of(ap: &super::ApProfile) -> Self {
        Self { host: ap.host.trim().to_string(), port: ap.port, slot: ap.slot.trim().to_string(), password: ap.password.clone() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomPlayer {
    pub slot: i64,
    pub name: String,
    pub alias: String,
    pub game: String,
}

/// What a quick look at a room found out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Probe {
    /// Empty unless the login succeeded (the server only lists players to logged-in clients).
    pub players: Vec<RoomPlayer>,
    pub games: Vec<String>,
    pub password_required: bool,
    pub logged_in: bool,
    /// The server compresses the connection (it warns clients that cannot do that).
    pub compressed: bool,
}

// ------------------------------------------------------------------ packets

pub(crate) fn net_err(what: &str, e: impl std::fmt::Display) -> Error {
    Error::new("Could not reach the Archipelago server", format!("{what}: {e}")).with_solution("Check the address and port, and that the room is still running.")
}

/// A server message is a JSON list of packets.
pub(crate) fn parse_packets(text: &str) -> Result<Vec<Value>> {
    match serde_json::from_str(text).map_err(|e| net_err("Unreadable packet", e))? {
        Value::Array(a) => Ok(a),
        other => Ok(vec![other]),
    }
}

/// Next batch of packets, or `None` if nothing arrived within one poll interval.
fn read(ws: &mut ws::Client) -> Result<Option<Vec<Value>>> {
    match ws.read()? {
        Some(text) => parse_packets(&text).map(Some),
        None => Ok(None),
    }
}

fn send(ws: &mut ws::Client, packets: Value) -> Result<()> {
    ws.send(&packets.to_string())
}

/// Wait for a packet with one of the given `cmd`s. Also returns the packets that followed it in
/// the same message (the server sends the first items together with its login answer).
fn wait_for(ws: &mut ws::Client, cmds: &[&str], stop: Option<&AtomicBool>) -> Result<(Value, Vec<Value>)> {
    let until = Instant::now() + REPLY_TIMEOUT;
    while Instant::now() < until {
        if stop.is_some_and(|s| s.load(Ordering::Relaxed)) {
            return Err(net_err("Cancelled", "closed"));
        }
        if let Some(packets) = read(ws)? {
            if let Some(i) = packets.iter().position(|p| cmds.contains(&cmd(p))) {
                let mut rest = packets;
                let found = rest.remove(i);
                return Ok((found, rest.split_off(i)));
            }
        }
    }
    Err(net_err("Timed out", "the server did not answer in time"))
}

pub(crate) fn cmd(p: &Value) -> &str {
    p.get("cmd").and_then(|c| c.as_str()).unwrap_or("")
}

/// `slot_data`: ask for the slot's settings, to tell whether it plays with DeathLink.
fn connect_packet(t: &Target, items_handling: u8, slot_data: bool) -> Value {
    json!([{
        "cmd": "Connect",
        "password": t.password,
        "game": "",
        "name": t.slot,
        "uuid": uuid::Uuid::new_v4().to_string(),
        "version": {"major": 0, "minor": 6, "build": 0, "class": "Version"},
        "items_handling": items_handling,
        "tags": ["Tracker"],
        "slot_data": slot_data,
    }])
}

/// The slot plays with DeathLink, as its settings say. Worlds name the option `death_link`
/// (most), `deathlink` or `DeathLink`, and give it as a bool, a number or a word.
pub(crate) fn deathlink_on(connected: &Value) -> bool {
    let Some(data) = connected.get("slot_data").and_then(|d| d.as_object()) else { return false };
    data.iter().filter(|(k, _)| k.replace('_', "").eq_ignore_ascii_case("deathlink")).any(|(_, v)| match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.),
        Value::String(s) => !["", "0", "false", "off", "no", "disabled", "none"].contains(&s.trim().to_lowercase().as_str()),
        _ => false,
    })
}

pub(crate) fn refused(p: &Value, slot: &str) -> Error {
    let errors: Vec<&str> = p.get("errors").and_then(|e| e.as_array()).map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
    if errors.contains(&"InvalidSlot") {
        Error::new("Unknown slot name", format!("No player named \"{slot}\" exists in this multiworld.")).with_solution("The name must match the player yaml exactly, including upper and lower case.")
    } else if errors.contains(&"InvalidPassword") {
        Error::new("Wrong password", "The server did not accept the password.")
    } else if errors.contains(&"IncompatibleVersion") {
        Error::new("Incompatible server version", "This Archipelago server does not accept this client version.")
    } else {
        Error::new("The server refused the connection", errors.join(", "))
    }
}

fn players_of(connected: &Value) -> Vec<RoomPlayer> {
    let info = connected.get("slot_info");
    connected
        .get("players")
        .and_then(|p| p.as_array())
        .map(|a| {
            a.iter()
                .map(|p| {
                    let slot = p.get("slot").and_then(|s| s.as_i64()).unwrap_or(0);
                    let slot_info = info.and_then(|i| i.get(slot.to_string()));
                    RoomPlayer {
                        slot,
                        name: p.get("name").and_then(|s| s.as_str()).unwrap_or("").to_string(),
                        alias: p.get("alias").and_then(|s| s.as_str()).unwrap_or("").to_string(),
                        game: slot_info.and_then(|i| i.get("game")).and_then(|s| s.as_str()).unwrap_or("").to_string(),
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

fn str_list(v: Option<&Value>) -> Vec<String> {
    v.and_then(|g| g.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

/// Look at a room. Without a slot name only the games and the password requirement are known;
/// with one, Kastrel logs in briefly and gets all players.
pub fn probe(t: &Target) -> Result<Probe> {
    let mut ws = ws::Client::connect(&t.host, t.port)?;
    ws.set_poll(POLL);
    let (info, _) = wait_for(&mut ws, &["RoomInfo"], None)?;
    let mut out = Probe {
        games: str_list(info.get("games")),
        password_required: info.get("password").and_then(|p| p.as_bool()).unwrap_or(false),
        compressed: ws.compressed(),
        ..Default::default()
    };
    if !t.slot.is_empty() {
        send(&mut ws, connect_packet(t, 0, false))?;
        let (reply, _) = wait_for(&mut ws, &["Connected", "ConnectionRefused"], None)?;
        if cmd(&reply) == "ConnectionRefused" {
            ws.close();
            return Err(refused(&reply, &t.slot));
        }
        out.players = players_of(&reply);
        out.logged_in = true;
    }
    ws.close();
    Ok(out)
}

/// Fetch the id to name tables of `games` over a short connection of its own. This needs no
/// login, so nobody in the multiworld sees it.
pub(crate) fn fetch_packages(host: &str, port: u16, games: &[String]) -> Result<Value> {
    let mut ws = ws::Client::connect(host, port)?;
    ws.set_poll(POLL);
    wait_for(&mut ws, &["RoomInfo"], None)?;
    send(&mut ws, json!([{"cmd": "GetDataPackage", "games": games}]))?;
    let (dp, _) = wait_for(&mut ws, &["DataPackage"], None)?;
    ws.close();
    Ok(dp)
}

/// A room page of an Archipelago website (`https://archipelago.gg/room/<id>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomLink {
    pub host: String,
    pub port: u16,
    /// (slot name, game)
    pub players: Vec<(String, String)>,
}

/// `Some((site, room id))` if `input` is a link to a room page.
pub fn parse_room_link(input: &str) -> Option<(String, String)> {
    let u = url::Url::parse(input.trim()).ok()?;
    if !matches!(u.scheme(), "http" | "https") {
        return None;
    }
    let mut seg = u.path_segments()?;
    if seg.next()? != "room" {
        return None;
    }
    let id = seg.next().filter(|s| !s.is_empty())?;
    let site = format!("{}://{}{}", u.scheme(), u.host_str()?, u.port().map(|p| format!(":{p}")).unwrap_or_default());
    Some((site, id.to_string()))
}

/// Ask the website for a room's port and players (works without logging in).
pub fn fetch_room(link: &str) -> Result<RoomLink> {
    let (site, id) = parse_room_link(link).ok_or_else(|| Error::new("Not a room link", "A room link looks like https://archipelago.gg/room/..."))?;
    let v: Value = crate::thunderstore::agent()
        .get(&format!("{site}/api/room_status/{id}"))
        .timeout(Duration::from_secs(15))
        .call()
        .map_err(|e| {
            let e: Error = e.into();
            Error::new("Could not read the room page", e.message)
        })?
        .into_json()
        .map_err(|e| Error::new("Could not read the room page", e.to_string()))?;
    let port = v.get("last_port").and_then(|p| p.as_u64()).unwrap_or(0) as u16;
    let players = v
        .get("players")
        .and_then(|p| p.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|p| Some((p.get(0)?.as_str()?.to_string(), p.get(1)?.as_str()?.to_string())))
                .collect()
        })
        .unwrap_or_default();
    let host = url::Url::parse(&site).ok().and_then(|u| u.host_str().map(String::from)).unwrap_or_default();
    Ok(RoomLink { host, port, players })
}

// ------------------------------------------------------------------ state

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// The proxy is up, but the game has not connected through it (yet).
    Waiting,
    Connecting,
    Connected,
    /// The connection dropped; a new attempt follows.
    Reconnecting(String),
    /// The server refused the login; no further attempts with these settings.
    Failed(Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartKind {
    Text,
    Player { me: bool },
    Item { flags: i64 },
    Location,
    Entrance,
    /// A console colour name such as `red` or `green`.
    Color(String),
    HintStatus(i64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub text: String,
    pub kind: PartKind,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LogLine {
    pub time: chrono::DateTime<chrono::Local>,
    /// PrintJSON type: `ItemSend`, `Chat`, `Hint`, `Join`, ... (empty if the server sent none).
    pub kind: String,
    pub parts: Vec<Part>,
    /// The message is about the own slot (item for me, item found in my world, my chat).
    pub mine: bool,
}

impl LogLine {
    pub fn text(&self) -> String {
        self.parts.iter().map(|p| p.text.as_str()).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerView {
    pub slot: i64,
    pub name: String,
    pub game: String,
    /// ClientStatus: 0 unknown, 5 connected, 10 ready, 20 playing, 30 goal reached.
    pub status: i64,
    pub me: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemView {
    pub name: String,
    pub flags: i64,
    /// Player whose world the item was found in.
    pub from: String,
    pub location: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HintView {
    pub receiving: String,
    pub finding: String,
    pub item: String,
    pub location: String,
    pub entrance: String,
    pub found: bool,
    pub flags: i64,
    /// HintStatus: 0 unspecified, 10 no priority, 20 avoid, 30 priority, 40 found.
    pub status: i64,
    /// The item is for the own slot.
    pub for_me: bool,
    /// The item lies in the own world.
    pub in_my_world: bool,
}

/// One location of the own world and what lies there. The server tells a slot this about its
/// own locations (and only those), so this is the complete picture of what the own world
/// still holds for everybody.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldItem {
    pub location_id: i64,
    pub location: String,
    pub item: String,
    /// Bit flags: 1 unlocks progress, 2 useful, 4 trap.
    pub flags: i64,
    pub receiver: String,
    pub receiver_game: String,
    /// The item is for the own slot.
    pub mine: bool,
    /// The location has been checked, the item is on its way or delivered.
    pub checked: bool,
}

/// Someone in the room died with DeathLink on, which takes everyone with DeathLink along.
#[derive(Debug, Clone, PartialEq)]
pub struct Death {
    /// The slot name of who died, as their client sent it.
    pub source: String,
    /// What killed them, if their game says so.
    pub cause: String,
    /// It was the own slot.
    pub me: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct State {
    pub status: Status,
    pub seed: String,
    pub slot: i64,
    pub team: i64,
    pub players: Vec<PlayerView>,
    pub log: VecDeque<LogLine>,
    pub items: Vec<ItemView>,
    pub hints: Vec<HintView>,
    pub checked: usize,
    pub locations: usize,
    pub hint_points: i64,
    /// Percent of the own locations one hint costs.
    pub hint_cost: i64,
    /// The data comes from the game's own connection (through the proxy), not from a viewer login.
    pub through_game: bool,
    /// The own slot's game.
    pub game: String,
    /// Every location of the own world with its item (empty until the server answered).
    pub world: Vec<WorldItem>,
    /// All item names the own game knows. Not all of them have to be part of this multiworld.
    pub item_names: Vec<String>,
    /// The latest DeathLink deaths, newest last, and how many there were in all.
    pub deaths: Vec<Death>,
    pub deaths_total: usize,
}

impl Default for State {
    fn default() -> Self {
        Self { status: Status::Connecting, seed: String::new(), slot: 0, team: 0, players: vec![], log: VecDeque::new(), items: vec![], hints: vec![], checked: 0, locations: 0, hint_points: 0, hint_cost: 0, through_game: false, game: String::new(), world: vec![], item_names: vec![], deaths: vec![], deaths_total: 0 }
    }
}

#[derive(Default)]
struct GameData {
    items: HashMap<i64, String>,
    locations: HashMap<i64, String>,
}

impl GameData {
    fn from_package(v: &Value) -> Self {
        let rev = |k: &str| -> HashMap<i64, String> {
            v.get(k).and_then(|m| m.as_object()).map(|m| m.iter().filter_map(|(name, id)| Some((id.as_i64()?, name.clone()))).collect()).unwrap_or_default()
        };
        Self { items: rev("item_name_to_id"), locations: rev("location_name_to_id") }
    }
}

/// Everything needed to turn ids into names.
#[derive(Default)]
struct Names {
    games: HashMap<String, GameData>,
    /// slot -> (name, game)
    slots: HashMap<i64, (String, String)>,
    me: i64,
}

impl Names {
    fn player(&self, slot: i64) -> String {
        match self.slots.get(&slot) {
            Some((n, _)) => n.clone(),
            None if slot == 0 => "Archipelago".into(),
            None => format!("Player {slot}"),
        }
    }
    fn game_of(&self, slot: i64) -> Option<&GameData> {
        self.slots.get(&slot).and_then(|(_, g)| self.games.get(g))
    }
    fn generic(&self) -> Option<&GameData> {
        self.games.get("Archipelago")
    }
    fn item(&self, id: i64, slot: i64) -> String {
        self.game_of(slot)
            .and_then(|g| g.items.get(&id))
            .or_else(|| self.generic().and_then(|g| g.items.get(&id)))
            .cloned()
            .unwrap_or_else(|| format!("Item {id}"))
    }
    fn location(&self, id: i64, slot: i64) -> String {
        self.game_of(slot)
            .and_then(|g| g.locations.get(&id))
            .or_else(|| self.generic().and_then(|g| g.locations.get(&id)))
            .cloned()
            .unwrap_or_else(|| match id {
                -1 => "Cheat Console".into(),
                -2 => "Server".into(),
                _ => format!("Location {id}"),
            })
    }

    fn parts(&self, data: &Value) -> Vec<Part> {
        let Some(list) = data.as_array() else { return vec![] };
        list.iter()
            .map(|p| {
                let text = p.get("text").map(|t| t.as_str().map(String::from).unwrap_or_else(|| t.to_string())).unwrap_or_default();
                let player = p.get("player").and_then(|x| x.as_i64()).unwrap_or(0);
                let flags = p.get("flags").and_then(|x| x.as_i64()).unwrap_or(0);
                let id = || text.parse::<i64>().unwrap_or(0);
                match p.get("type").and_then(|t| t.as_str()).unwrap_or("text") {
                    "player_id" => Part { text: self.player(id()), kind: PartKind::Player { me: id() == self.me } },
                    "player_name" => Part { text, kind: PartKind::Player { me: false } },
                    "item_id" => Part { text: self.item(id(), player), kind: PartKind::Item { flags } },
                    "item_name" => Part { text, kind: PartKind::Item { flags } },
                    "location_id" => Part { text: self.location(id(), player), kind: PartKind::Location },
                    "location_name" => Part { text, kind: PartKind::Location },
                    "entrance_name" => Part { text, kind: PartKind::Entrance },
                    "hint_status" => Part { text, kind: PartKind::HintStatus(p.get("hint_status").and_then(|x| x.as_i64()).unwrap_or(0)) },
                    "color" => Part { text, kind: PartKind::Color(p.get("color").and_then(|c| c.as_str()).unwrap_or("").to_string()) },
                    _ => Part { text, kind: PartKind::Text },
                }
            })
            .collect()
    }

    fn hint(&self, h: &Value) -> Option<HintView> {
        let n = |k: &str| h.get(k).and_then(|x| x.as_i64());
        let (recv, find) = (n("receiving_player")?, n("finding_player")?);
        let found = h.get("found").and_then(|b| b.as_bool()).unwrap_or(false);
        Some(HintView {
            receiving: self.player(recv),
            finding: self.player(find),
            item: self.item(n("item")?, recv),
            location: self.location(n("location")?, find),
            entrance: h.get("entrance").and_then(|e| e.as_str()).unwrap_or("").to_string(),
            found,
            flags: n("item_flags").unwrap_or(0),
            status: if found { 40 } else { n("status").unwrap_or(0) },
            for_me: recv == self.me,
            in_my_world: find == self.me,
        })
    }
}

pub(crate) enum Cmd {
    Say(String),
}

pub(crate) struct Shared {
    state: Mutex<State>,
    revision: AtomicU64,
    pub(crate) stop: AtomicBool,
}

impl Shared {
    pub(crate) fn new(status: Status) -> Arc<Self> {
        Arc::new(Self { state: Mutex::new(State { status, ..Default::default() }), revision: AtomicU64::new(1), stop: AtomicBool::new(false) })
    }
    pub(crate) fn with<R>(&self, f: impl FnOnce(&State) -> R) -> R {
        f(&self.state.lock().unwrap())
    }
    pub(crate) fn update(&self, f: impl FnOnce(&mut State)) {
        f(&mut self.state.lock().unwrap());
        self.revision.fetch_add(1, Ordering::Relaxed);
    }
}

/// What the companion window reads from and talks to, whichever way the data arrives.
#[derive(Clone)]
pub struct Feed {
    pub(crate) shared: Arc<Shared>,
    pub(crate) cmd: Sender<Cmd>,
}

impl Feed {
    /// A feed that only holds `state`, with no connection behind it (previews and
    /// screenshots); what is said into it goes nowhere.
    pub fn fixed(state: State) -> Self {
        let shared = Shared::new(state.status.clone());
        shared.update(|s| *s = state);
        let (cmd, _) = std::sync::mpsc::channel();
        Self { shared, cmd }
    }

    /// Changes whenever the state changed; lets the UI skip redraws.
    /// Both feeds come from the same connection.
    pub fn same_as(&self, other: &Feed) -> bool {
        Arc::ptr_eq(&self.shared, &other.shared)
    }

    pub fn revision(&self) -> u64 {
        self.shared.revision.load(Ordering::Relaxed)
    }

    pub fn state(&self) -> State {
        self.shared.state.lock().unwrap().clone()
    }

    pub fn with_state<R>(&self, f: impl FnOnce(&State) -> R) -> R {
        f(&self.shared.state.lock().unwrap())
    }

    /// How many DeathLink deaths there were, and the latest; cheap to ask often.
    pub fn deaths(&self) -> (usize, Option<Death>) {
        self.with_state(|s| (s.deaths_total, s.deaths.last().cloned()))
    }

    /// Send a chat line or a `!command` (for example `!hint Item Name`).
    pub fn say(&self, text: impl Into<String>) {
        let _ = self.cmd.send(Cmd::Say(text.into()));
    }
}

fn package_file(cache_dir: &Path, checksum: &str) -> PathBuf {
    let clean: String = checksum.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    cache_dir.join(format!("{clean}.json"))
}

/// Follows one slot's connection: keeps the names needed to read packets and writes what they
/// mean into the shared state.
pub(crate) struct Tracker {
    shared: Arc<Shared>,
    cache_dir: PathBuf,
    names: Names,
    me: i64,
    team: i64,
    hints_key: String,
    status_prefix: String,
    seed: String,
    hint_cost: i64,
    /// The last DeathLink death seen (time, source), to drop it when it comes again.
    last_death: Option<(f64, String)>,
    /// Ids of all locations of the own world.
    locations: Vec<i64>,
    /// Those of them that have been checked.
    checked_ids: std::collections::HashSet<i64>,
}

impl Tracker {
    pub(crate) fn new(shared: Arc<Shared>, cache_dir: PathBuf) -> Self {
        Self { shared, cache_dir, names: Names::default(), me: 0, team: 0, hints_key: String::new(), status_prefix: String::new(), seed: String::new(), hint_cost: 0, last_death: None, locations: vec![], checked_ids: Default::default() }
    }

    /// The server's greeting. Loads the id to name tables that are cached under their checksum
    /// and returns the games whose tables still have to be fetched.
    pub(crate) fn room_info(&mut self, info: &Value) -> Vec<String> {
        self.seed = info.get("seed_name").and_then(|x| x.as_str()).unwrap_or("").to_string();
        self.hint_cost = info.get("hint_cost").and_then(|x| x.as_i64()).unwrap_or(0);
        let Some(sums) = info.get("datapackage_checksums").and_then(|c| c.as_object()) else { return str_list(info.get("games")) };
        let mut missing = vec![];
        for (game, sum) in sums {
            if self.names.games.contains_key(game) {
                continue;
            }
            let sum = sum.as_str().unwrap_or("");
            let cached = std::fs::read_to_string(package_file(&self.cache_dir, sum)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
            match cached {
                Some(v) if !sum.is_empty() => {
                    self.names.games.insert(game.clone(), GameData::from_package(&v));
                }
                _ => missing.push(game.clone()),
            }
        }
        missing
    }

    /// A `DataPackage` packet: take over its tables and cache them.
    pub(crate) fn data_package(&mut self, dp: &Value) {
        let Some(games) = dp.pointer("/data/games").and_then(|g| g.as_object()) else { return };
        let _ = std::fs::create_dir_all(&self.cache_dir);
        for (game, v) in games {
            if let Some(sum) = v.get("checksum").and_then(|c| c.as_str()).filter(|s| !s.is_empty()) {
                let _ = std::fs::write(package_file(&self.cache_dir, sum), v.to_string());
            }
            self.names.games.insert(game.clone(), GameData::from_package(v));
        }
    }

    /// The login answer. Returns the data storage keys worth asking for and subscribing to
    /// (hints of the slot, status of every player).
    pub(crate) fn connected(&mut self, connected: &Value) -> Vec<String> {
        let me = connected.get("slot").and_then(|s| s.as_i64()).unwrap_or(0);
        let team = connected.get("team").and_then(|s| s.as_i64()).unwrap_or(0);
        let room = players_of(connected);
        self.me = me;
        self.team = team;
        self.names.me = me;
        self.names.slots = room.iter().map(|p| (p.slot, (if p.alias.is_empty() { p.name.clone() } else { p.alias.clone() }, p.game.clone()))).collect();
        let ids = |k: &str| -> Vec<i64> { connected.get(k).and_then(|l| l.as_array()).map(|a| a.iter().filter_map(|x| x.as_i64()).collect()).unwrap_or_default() };
        let (checked_ids, missing_ids) = (ids("checked_locations"), ids("missing_locations"));
        let (checked, missing) = (checked_ids.len(), missing_ids.len());
        self.checked_ids = checked_ids.iter().copied().collect();
        self.locations = missing_ids.into_iter().chain(checked_ids).collect();
        let my_game = self.names.slots.get(&me).map(|(_, g)| g.clone()).unwrap_or_default();
        let mut item_names: Vec<String> = self.names.games.get(&my_game).map(|g| g.items.values().cloned().collect()).unwrap_or_default();
        item_names.sort_by_key(|n| n.to_lowercase());
        let (names, seed, hint_cost) = (&self.names, self.seed.clone(), self.hint_cost);
        self.shared.update(|s| {
            s.status = Status::Connected;
            s.seed = seed;
            s.slot = me;
            s.team = team;
            s.hint_cost = hint_cost;
            s.hint_points = connected.get("hint_points").and_then(|x| x.as_i64()).unwrap_or(0);
            s.checked = checked;
            s.locations = checked + missing;
            s.items.clear();
            s.hints.clear();
            s.world.clear();
            s.game = my_game;
            s.item_names = item_names;
            s.players = room.iter().map(|p| PlayerView { slot: p.slot, name: names.player(p.slot), game: p.game.clone(), status: 0, me: p.slot == me }).collect();
        });
        self.hints_key = format!("_read_hints_{team}_{me}");
        self.status_prefix = format!("_read_client_status_{team}_");
        let mut keys: Vec<String> = room.iter().map(|p| format!("{}{}", self.status_prefix, p.slot)).collect();
        keys.push(self.hints_key.clone());
        keys
    }

    /// The request for what lies at every location of the own world, to send after the login.
    /// The server answers each such request with exactly one `LocationInfo`.
    pub(crate) fn scout_request(&self) -> Option<Value> {
        (!self.locations.is_empty()).then(|| json!({"cmd": "LocationScouts", "locations": self.locations, "create_as_hint": 0}))
    }

    /// The answer to [`Tracker::scout_request`].
    pub(crate) fn location_info(&mut self, p: &Value) {
        let me = self.me;
        let world: Vec<WorldItem> = p
            .get("locations")
            .and_then(|l| l.as_array())
            .map(|a| {
                a.iter()
                    .map(|it| {
                        let n = |k: &str| it.get(k).and_then(|x| x.as_i64()).unwrap_or(0);
                        let (id, receiver) = (n("location"), n("player"));
                        WorldItem {
                            location_id: id,
                            location: self.names.location(id, me),
                            item: self.names.item(n("item"), receiver),
                            flags: n("flags"),
                            receiver: self.names.player(receiver),
                            receiver_game: self.names.slots.get(&receiver).map(|(_, g)| g.clone()).unwrap_or_default(),
                            mine: receiver == me,
                            checked: self.checked_ids.contains(&id),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.shared.update(|s| s.world = world);
    }

    /// A data storage key that [`Tracker::connected`] asked for.
    pub(crate) fn owns_key(&self, key: &str) -> bool {
        !self.hints_key.is_empty() && (key == self.hints_key || key.starts_with(&self.status_prefix))
    }

    fn apply_key(&self, key: &str, value: &Value) {
        if key == self.hints_key {
            let hints: Vec<HintView> = value.as_array().map(|a| a.iter().filter_map(|h| self.names.hint(h)).collect()).unwrap_or_default();
            self.shared.update(|s| s.hints = hints);
        } else if let Some(slot) = key.strip_prefix(&self.status_prefix).and_then(|s| s.parse::<i64>().ok()) {
            let status = value.as_i64().unwrap_or(0);
            self.shared.update(|s| {
                if let Some(p) = s.players.iter_mut().find(|p| p.slot == slot) {
                    p.status = status;
                }
            });
        }
    }

    /// Any packet after the login.
    pub(crate) fn packet(&mut self, p: &Value) {
        let me = self.me;
        match cmd(p) {
            "PrintJSON" => {
                let kind = p.get("type").and_then(|t| t.as_str()).unwrap_or("").to_string();
                let n = |ptr: &str| p.pointer(ptr).and_then(|x| x.as_i64());
                let mine = n("/receiving") == Some(me) || n("/item/player") == Some(me) || (n("/slot") == Some(me) && kind == "Chat");
                let line = LogLine { time: chrono::Local::now(), kind, parts: self.names.parts(p.get("data").unwrap_or(&Value::Null)), mine };
                self.shared.update(|s| {
                    s.log.push_back(line);
                    while s.log.len() > MAX_LOG {
                        s.log.pop_front();
                    }
                });
            }
            // DeathLink: someone died. The server only sends this to connections that take part,
            // that is the game's own connection when DeathLink is on in its mod, or Kastrel's
            // viewer login when the slot's settings have DeathLink on (see [`deathlink_on`]).
            "Bounced" if p.get("tags").and_then(|t| t.as_array()).is_some_and(|t| t.iter().any(|x| x.as_str() == Some("DeathLink"))) => {
                let data = p.get("data").cloned().unwrap_or(Value::Null);
                let text = |k: &str| data.get(k).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
                let (source, cause) = (text("source"), text("cause"));
                if source.is_empty() {
                    return;
                }
                let time = data.get("time").and_then(|t| t.as_f64()).unwrap_or(0.);
                // the same death can arrive twice (a client that sent it gets it back)
                if self.last_death.as_ref().is_some_and(|(t, s)| *t == time && *s == source) {
                    return;
                }
                self.last_death = Some((time, source.clone()));
                let me_name = self.names.player(me);
                let death = Death { me: source == me_name, source: source.clone(), cause: cause.clone() };
                let parts = vec![
                    Part { text: source, kind: PartKind::Player { me: death.me } },
                    Part { text: if cause.is_empty() { " died (DeathLink)".into() } else { format!(": {cause} (DeathLink)") }, kind: PartKind::Text },
                ];
                let line = LogLine { time: chrono::Local::now(), kind: "DeathLink".into(), parts, mine: death.me };
                self.shared.update(|s| {
                    s.deaths.push(death);
                    if s.deaths.len() > 20 {
                        s.deaths.remove(0);
                    }
                    s.deaths_total += 1;
                    s.log.push_back(line);
                    while s.log.len() > MAX_LOG {
                        s.log.pop_front();
                    }
                });
            }
            "ReceivedItems" => {
                let index = p.get("index").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
                let new: Vec<ItemView> = p
                    .get("items")
                    .and_then(|i| i.as_array())
                    .map(|a| {
                        a.iter()
                            .map(|it| {
                                let n = |k: &str| it.get(k).and_then(|x| x.as_i64()).unwrap_or(0);
                                ItemView { name: self.names.item(n("item"), me), flags: n("flags"), from: self.names.player(n("player")), location: self.names.location(n("location"), n("player")) }
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                // `index` is where these items belong in the list of everything received
                self.shared.update(|s| {
                    s.items.truncate(index);
                    s.items.extend(new);
                });
            }
            "RoomUpdate" => {
                let newly: Vec<i64> = p.get("checked_locations").and_then(|l| l.as_array()).map(|a| a.iter().filter_map(|x| x.as_i64()).filter(|id| !self.checked_ids.contains(id)).collect()).unwrap_or_default();
                self.checked_ids.extend(newly.iter().copied());
                let add = p.get("checked_locations").and_then(|l| l.as_array()).map(|_| newly.len());
                let points = p.get("hint_points").and_then(|x| x.as_i64());
                if let Some(players) = p.get("players").and_then(|x| x.as_array()) {
                    for pl in players {
                        let slot = pl.get("slot").and_then(|s| s.as_i64()).unwrap_or(0);
                        let alias = pl.get("alias").and_then(|s| s.as_str()).unwrap_or("");
                        if let (Some(e), false) = (self.names.slots.get_mut(&slot), alias.is_empty()) {
                            e.0 = alias.to_string();
                        }
                    }
                }
                let names = &self.names;
                self.shared.update(|s| {
                    if let Some(n) = add {
                        s.checked = (s.checked + n).min(s.locations.max(s.checked + n));
                    }
                    if let Some(h) = points {
                        s.hint_points = h;
                    }
                    for pl in &mut s.players {
                        pl.name = names.player(pl.slot);
                    }
                    for w in &mut s.world {
                        if newly.contains(&w.location_id) {
                            w.checked = true;
                        }
                    }
                });
            }
            "Retrieved" => {
                if let Some(map) = p.get("keys").and_then(|k| k.as_object()) {
                    for (k, v) in map {
                        self.apply_key(k, v);
                    }
                }
            }
            "SetReply" => {
                if let (Some(k), Some(v)) = (p.get("key").and_then(|k| k.as_str()), p.get("value")) {
                    self.apply_key(k, v);
                }
            }
            "DataPackage" => self.data_package(p),
            "LocationInfo" => self.location_info(p),
            _ => {}
        }
    }
}

// ------------------------------------------------------------------ viewer session

/// A viewer connection of Kastrel's own. Dropping it disconnects.
pub struct Session {
    feed: Feed,
    pub target: Target,
}

impl Session {
    /// `cache_dir` keeps downloaded data packages (id to name tables) between sessions.
    pub fn start(target: Target, cache_dir: PathBuf) -> Self {
        let shared = Shared::new(Status::Connecting);
        let (cmd, rx) = channel();
        let (s2, t2) = (shared.clone(), target.clone());
        std::thread::Builder::new().name("kastrel-archipelago".into()).spawn(move || run(&t2, &cache_dir, &s2, &rx, &s2.stop)).expect("spawn archipelago thread");
        Self { feed: Feed { shared, cmd }, target }
    }

    pub fn feed(&self) -> Feed {
        self.feed.clone()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.feed.shared.stop.store(true, Ordering::Relaxed);
    }
}

enum End {
    Stopped,
    Fatal(Error),
    Retry(Error),
}

/// A viewer login that is kept up until `stop` is set or the server refuses it.
pub(crate) fn run(target: &Target, cache_dir: &Path, shared: &Arc<Shared>, rx: &Receiver<Cmd>, stop: &AtomicBool) {
    loop {
        match session(target, cache_dir, shared, rx, stop) {
            End::Stopped => return,
            End::Fatal(e) => {
                shared.update(|s| s.status = Status::Failed(e));
                return;
            }
            End::Retry(e) => {
                shared.update(|s| s.status = Status::Reconnecting(e.message.clone()));
                let until = Instant::now() + RETRY_AFTER;
                while Instant::now() < until {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }
}

fn session(target: &Target, cache_dir: &Path, shared: &Arc<Shared>, rx: &Receiver<Cmd>, stop: &AtomicBool) -> End {
    macro_rules! retry {
        ($e:expr) => {
            match $e {
                Ok(v) => v,
                Err(_) if stop.load(Ordering::Relaxed) => return End::Stopped,
                Err(e) => return End::Retry(e),
            }
        };
    }
    let mut ws = retry!(ws::Client::connect(&target.host, target.port));
    ws.set_poll(POLL);
    let (info, _) = retry!(wait_for(&mut ws, &["RoomInfo"], Some(stop)));
    let mut tracker = Tracker::new(shared.clone(), cache_dir.to_path_buf());
    let missing = tracker.room_info(&info);
    if !missing.is_empty() {
        retry!(send(&mut ws, json!([{"cmd": "GetDataPackage", "games": missing}])));
        let (dp, _) = retry!(wait_for(&mut ws, &["DataPackage"], Some(stop)));
        tracker.data_package(&dp);
    }
    retry!(send(&mut ws, connect_packet(target, 0b111, true)));
    let (connected, mut queued) = retry!(wait_for(&mut ws, &["Connected", "ConnectionRefused"], Some(stop)));
    if cmd(&connected) == "ConnectionRefused" {
        ws.close();
        return End::Fatal(refused(&connected, &target.slot));
    }
    // With DeathLink on, the server sends deaths only to connections that carry its tag. A
    // player who joins the host's lobby has no game connection of their own, so Kastrel takes
    // the deaths in: their game dies along through the host's.
    if deathlink_on(&connected) {
        retry!(send(&mut ws, json!([{"cmd": "ConnectUpdate", "tags": ["Tracker", "DeathLink"]}])));
    }
    let keys = tracker.connected(&connected);
    retry!(send(&mut ws, json!([{"cmd": "Get", "keys": keys}, {"cmd": "SetNotify", "keys": keys}])));
    if let Some(scout) = tracker.scout_request() {
        retry!(send(&mut ws, json!([scout])));
    }
    loop {
        if stop.load(Ordering::Relaxed) {
            ws.close();
            return End::Stopped;
        }
        while let Ok(c) = rx.try_recv() {
            match c {
                Cmd::Say(text) => retry!(send(&mut ws, json!([{"cmd": "Say", "text": text}]))),
            }
        }
        let packets = if queued.is_empty() {
            let Some(p) = retry!(read(&mut ws)) else { continue };
            p
        } else {
            std::mem::take(&mut queued)
        };
        for p in &packets {
            tracker.packet(p);
        }
    }
}

#[cfg(test)]
#[path = "../tests/archipelago_client.rs"]
pub(crate) mod tests;
