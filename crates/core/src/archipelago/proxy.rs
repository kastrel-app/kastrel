//! The local proxy between the game and the Archipelago server.
//!
//! The game's Archipelago mod is pointed at `127.0.0.1:<port>` instead of the real server.
//! For every connection from the game, the proxy opens one to the real server and passes
//! everything through, with two changes: the slot name and password of the game's login are
//! replaced by the profile's (so what is typed in the game does not matter), and Kastrel reads
//! along to feed the companion window. That way a slot has a single connection: the game's.
//!
//! The proxy only listens on this computer and only while Kastrel runs.
use super::client::{cmd, fetch_packages, net_err, parse_packets, refused, run as view, Cmd, Feed, Shared, Status, Target, Tracker};
use super::ws;
use crate::Result;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tungstenite::protocol::WebSocketConfig;
use tungstenite::Message;

const POLL: Duration = Duration::from_millis(25);
const MAX_MESSAGE: usize = 256 << 20;
/// Marks the data storage request Kastrel adds, so its answer is not passed on to the game.
const MARK: &str = "kastrel";

pub struct Proxy {
    feed: Feed,
    /// Where the game has to connect: `127.0.0.1:<port>`.
    pub port: u16,
    pub target: Target,
    games: Arc<AtomicUsize>,
    watchers: Arc<AtomicUsize>,
}

struct Ctx {
    target: Target,
    cache_dir: PathBuf,
    shared: Arc<Shared>,
    say: Mutex<Receiver<Cmd>>,
    games: Arc<AtomicUsize>,
    /// Companion windows that are open. While there is one and the game is not connected,
    /// Kastrel keeps a viewer login of its own, so the window is not empty before the game runs.
    watchers: Arc<AtomicUsize>,
    viewer_stop: AtomicBool,
    viewer_active: AtomicBool,
}

/// Held by a companion window for as long as it is open.
pub struct Watch(Arc<AtomicUsize>);

impl Drop for Watch {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Source of [`Watch`]es of one proxy.
#[derive(Clone)]
pub struct Watcher(Arc<AtomicUsize>);

impl Watcher {
    pub fn watch(&self) -> Watch {
        self.0.fetch_add(1, Ordering::Relaxed);
        Watch(self.0.clone())
    }
}

/// Start or stop the viewer login as needed. Called from the proxy's loop.
fn manage_viewer(ctx: &Arc<Ctx>) {
    let wanted = ctx.watchers.load(Ordering::Relaxed) > 0 && ctx.games.load(Ordering::Relaxed) == 0 && !ctx.shared.stop.load(Ordering::Relaxed);
    let active = ctx.viewer_active.load(Ordering::Relaxed);
    if active && !wanted {
        ctx.viewer_stop.store(true, Ordering::Relaxed);
    } else if wanted && !active && !ctx.shared.with(|s| matches!(s.status, Status::Failed(_))) {
        ctx.viewer_stop.store(false, Ordering::Relaxed);
        ctx.viewer_active.store(true, Ordering::Relaxed);
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new().name("kastrel-ap-viewer".into()).spawn(move || {
            ctx.shared.update(|s| s.status = Status::Connecting);
            if let Ok(say) = ctx.say.lock() {
                view(&ctx.target, &ctx.cache_dir, &ctx.shared, &say, &ctx.viewer_stop);
            }
            ctx.viewer_active.store(false, Ordering::Relaxed);
        });
        if spawned.is_err() {
            // could not start: try again on a later round
        }
    }
}

/// A port on this computer that is free right now.
pub fn free_port() -> Result<u16> {
    let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| net_err("No free local port", e))?;
    Ok(l.local_addr().map_err(|e| net_err("No free local port", e))?.port())
}

impl Proxy {
    /// Listen on `port` (the profile's fixed port, so saves and configs that remember the
    /// address keep working).
    pub fn start(target: Target, port: u16, cache_dir: PathBuf) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|e| net_err(&format!("The local port {port} cannot be used"), e))?;
        let port = listener.local_addr().map_err(|e| net_err("Local port", e))?.port();
        listener.set_nonblocking(true).map_err(|e| net_err("Local port", e))?;
        let shared = Shared::new(Status::Waiting);
        let (say, rx) = channel();
        let games = Arc::new(AtomicUsize::new(0));
        let watchers = Arc::new(AtomicUsize::new(0));
        let ctx = Arc::new(Ctx {
            target: target.clone(),
            cache_dir,
            shared: shared.clone(),
            say: Mutex::new(rx),
            games: games.clone(),
            watchers: watchers.clone(),
            viewer_stop: AtomicBool::new(false),
            viewer_active: AtomicBool::new(false),
        });
        std::thread::Builder::new()
            .name("kastrel-ap-proxy".into())
            .spawn(move || {
                while !ctx.shared.stop.load(Ordering::Relaxed) {
                    manage_viewer(&ctx);
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let ctx = ctx.clone();
                            let _ = std::thread::Builder::new().name("kastrel-ap-relay".into()).spawn(move || relay(stream, &ctx));
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(80)),
                    }
                }
                // the viewer leaves with the proxy
                ctx.viewer_stop.store(true, Ordering::Relaxed);
            })
            .map_err(|e| net_err("Local proxy", e))?;
        Ok(Self { feed: Feed { shared, cmd: say }, port, target, games, watchers })
    }

    pub fn feed(&self) -> Feed {
        self.feed.clone()
    }

    /// Tell the proxy that a companion window is open. Until the returned guard is dropped,
    /// Kastrel logs in as a viewer whenever the game is not connected.
    pub fn watch(&self) -> Watch {
        self.watchers.fetch_add(1, Ordering::Relaxed);
        Watch(self.watchers.clone())
    }

    /// Hands out [`Watch`]es later, for a window that is not always in view (the overlay).
    pub fn watcher(&self) -> Watcher {
        Watcher(self.watchers.clone())
    }

    /// The game is connected through the proxy right now.
    pub fn game_connected(&self) -> bool {
        self.games.load(Ordering::Relaxed) > 0
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.feed.shared.stop.store(true, Ordering::Relaxed);
    }
}

fn is_timeout(e: &tungstenite::Error) -> bool {
    matches!(e, tungstenite::Error::Io(io) if matches!(io.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut))
}

/// Counts a game connection for as long as it lives.
struct GameCount<'a>(&'a Ctx);

impl<'a> GameCount<'a> {
    fn new(ctx: &'a Ctx) -> Self {
        ctx.games.fetch_add(1, Ordering::Relaxed);
        Self(ctx)
    }
}

impl Drop for GameCount<'_> {
    fn drop(&mut self) {
        // a later connection may already have taken over the display
        if self.0.games.fetch_sub(1, Ordering::Relaxed) == 1 {
            self.0.shared.update(|s| {
                s.through_game = false;
                if !matches!(s.status, Status::Failed(_)) {
                    s.status = Status::Waiting;
                }
            });
        }
    }
}

/// One connection of the game, until either side ends it.
fn relay(tcp: TcpStream, ctx: &Ctx) {
    // sockets accepted from a non-blocking listener can inherit that mode
    let _ = tcp.set_nonblocking(false);
    let _ = tcp.set_nodelay(true);
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(10)));
    let cfg = WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE)).max_frame_size(Some(MAX_MESSAGE));
    // a client that tries TLS first fails here and comes back in plain text; a bare probe of
    // whether Kastrel is running (the connect library does one) ends here as well, unnoticed
    let Ok(mut game) = tungstenite::accept_with_config(tcp, Some(cfg)) else { return };
    let _counted = GameCount::new(ctx);
    // on the socket itself: on Windows a timeout belongs to the handle it was set on
    let _ = game.get_ref().set_read_timeout(Some(POLL));

    // the game takes over: the viewer login leaves first, so the slot never has two connections
    ctx.viewer_stop.store(true, Ordering::Relaxed);
    let until = std::time::Instant::now() + Duration::from_secs(4);
    while ctx.viewer_active.load(Ordering::Relaxed) && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    ctx.shared.update(|s| s.status = Status::Connecting);
    let mut server = match ws::Client::connect(&ctx.target.host, ctx.target.port) {
        Ok(s) => s,
        Err(e) => {
            ctx.shared.update(|s| s.status = Status::Reconnecting(e.message.clone()));
            let _ = game.close(None);
            return;
        }
    };
    server.set_poll(POLL);
    let mut tracker = Tracker::new(ctx.shared.clone(), ctx.cache_dir.clone());
    // data storage keys the game itself subscribed to
    let mut game_keys: HashSet<String> = HashSet::new();
    // Who asked what lies at locations, in the order the requests went out: true = Kastrel.
    // The server answers each request with one packet, in order, so this tells whose answer
    // the next `LocationInfo` is.
    let mut scouts: std::collections::VecDeque<bool> = Default::default();

    let problem: Option<String> = 'run: loop {
        if ctx.shared.stop.load(Ordering::Relaxed) {
            break None;
        }
        // game -> server
        match game.read() {
            Ok(Message::Text(text)) => {
                let out = match parse_packets(text.as_str()) {
                    Ok(mut packets) => {
                        for p in &mut packets {
                            match cmd(p) {
                                // whatever the game was told: the profile decides who logs in
                                "Connect" => {
                                    p["name"] = json!(ctx.target.slot);
                                    p["password"] = json!(ctx.target.password);
                                }
                                "SetNotify" => {
                                    if let Some(keys) = p.get("keys").and_then(|k| k.as_array()) {
                                        game_keys.extend(keys.iter().filter_map(|k| k.as_str().map(String::from)));
                                    }
                                }
                                "LocationScouts" => scouts.push_back(false),
                                _ => {}
                            }
                        }
                        Value::Array(packets).to_string()
                    }
                    Err(_) => text.as_str().to_string(),
                };
                if let Err(e) = server.send(&out) {
                    break Some(e.message);
                }
            }
            Ok(Message::Close(_)) => break None,
            Ok(_) => {}
            Err(e) if is_timeout(&e) => {}
            Err(_) => break None,
        }
        // server -> game
        match server.read() {
            Ok(Some(text)) => {
                let Ok(packets) = parse_packets(&text) else {
                    if game.send(Message::text(text)).is_err() {
                        break None;
                    }
                    continue;
                };
                let mut keep = Vec::with_capacity(packets.len());
                let mut dropped = false;
                for p in packets {
                    let mut pass = true;
                    match cmd(&p) {
                        "RoomInfo" => {
                            let missing = tracker.room_info(&p);
                            if !missing.is_empty() {
                                // over a connection of its own: the game asks for its tables itself
                                if let Ok(dp) = fetch_packages(&ctx.target.host, ctx.target.port, &missing) {
                                    tracker.data_package(&dp);
                                }
                            }
                        }
                        "Connected" => {
                            let keys = tracker.connected(&p);
                            ctx.shared.update(|s| s.through_game = true);
                            let mut ask = vec![json!({"cmd": "Get", "keys": keys, MARK: 1}), json!({"cmd": "SetNotify", "keys": keys})];
                            if let Some(scout) = tracker.scout_request() {
                                ask.push(scout);
                                scouts.push_back(true);
                            }
                            if let Err(e) = server.send(&Value::Array(ask).to_string()) {
                                break 'run Some(e.message);
                            }
                        }
                        "ConnectionRefused" => {
                            let e = refused(&p, &ctx.target.slot);
                            ctx.shared.update(|s| s.status = Status::Failed(e));
                        }
                        // the answer to a request of Kastrel's own stays here
                        "LocationInfo" => {
                            if scouts.pop_front() == Some(true) {
                                tracker.packet(&p);
                                pass = false;
                            }
                        }
                        // a refused request gets no `LocationInfo`
                        "InvalidPacket" if p.get("original_cmd").and_then(|c| c.as_str()) == Some("LocationScouts") => {
                            pass = scouts.pop_front() != Some(true);
                        }
                        "Retrieved" if p.get(MARK).is_some() => {
                            tracker.packet(&p);
                            pass = false;
                        }
                        "SetReply" => {
                            tracker.packet(&p);
                            let key = p.get("key").and_then(|k| k.as_str()).unwrap_or("");
                            pass = !tracker.owns_key(key) || game_keys.contains(key);
                        }
                        _ => tracker.packet(&p),
                    }
                    if pass {
                        keep.push(p);
                    } else {
                        dropped = true;
                    }
                }
                // untouched messages go on exactly as they came
                let out = if !dropped {
                    Some(text)
                } else if keep.is_empty() {
                    None
                } else {
                    Some(Value::Array(keep).to_string())
                };
                if let Some(out) = out {
                    if game.send(Message::text(out)).is_err() {
                        break None;
                    }
                }
            }
            Ok(None) => {}
            Err(e) => break Some(e.message),
        }
        // the companion's chat line
        if let Ok(rx) = ctx.say.try_lock() {
            while let Ok(Cmd::Say(text)) = rx.try_recv() {
                if let Err(e) = server.send(&json!([{"cmd": "Say", "text": text}]).to_string()) {
                    break 'run Some(e.message);
                }
            }
        }
    };
    server.close();
    let _ = game.close(None);
    let _ = game.flush();
    if let Some(p) = problem {
        log::warn!("Archipelago proxy: connection to the server ended: {p}");
    }
}

#[cfg(test)]
#[path = "../tests/archipelago_proxy.rs"]
mod tests;
