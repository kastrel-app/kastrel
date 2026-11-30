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
mod tests {
    use super::super::client::tests::{fake_server, item_send, wait_until};
    use super::*;

    /// Stands in for the game's Archipelago mod.
    fn game_client(port: u16) -> tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>> {
        let (ws, _) = tungstenite::connect(format!("ws://127.0.0.1:{port}")).unwrap();
        if let tungstenite::stream::MaybeTlsStream::Plain(s) = ws.get_ref() {
            s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        }
        ws
    }

    fn next(ws: &mut tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>>) -> Vec<Value> {
        loop {
            if let Message::Text(t) = ws.read().unwrap() {
                return serde_json::from_str(t.as_str()).unwrap();
            }
        }
    }

    #[test]
    fn game_plays_through_the_proxy_with_the_profiles_login() {
        let (server_port, logins) = fake_server(item_send());
        let tmp = tempfile::tempdir().unwrap();
        let target = Target { host: "127.0.0.1".into(), port: server_port, slot: "Justin".into(), password: "pw".into() };
        let proxy = Proxy::start(target, 0, tmp.path().to_path_buf()).unwrap();
        let feed = proxy.feed();
        assert_eq!(feed.state().status, Status::Waiting);
        assert!(!proxy.game_connected());

        let mut game = game_client(proxy.port);
        assert_eq!(next(&mut game)[0]["cmd"], "RoomInfo");
        // the game logs in with whatever it has; slot and password come from the profile
        game.send(Message::text(json!([{"cmd": "Connect", "name": "typed in the game", "password": "", "game": "Lethal Company", "uuid": "u", "version": {"major": 0, "minor": 6, "build": 0, "class": "Version"}, "items_handling": 7, "tags": [], "slot_data": true}]).to_string())).unwrap();
        let first = next(&mut game);
        assert_eq!(first[0]["cmd"], "Connected");
        assert_eq!(first.iter().map(|p| p["cmd"].as_str().unwrap()).collect::<Vec<_>>(), vec!["Connected", "ReceivedItems", "PrintJSON", "RoomUpdate"]);
        assert_eq!(logins.lock().unwrap().last().unwrap(), &("Justin".to_string(), "pw".to_string(), "Lethal Company".to_string()));
        assert!(proxy.game_connected());

        // Kastrel read along, including what it asked the server for itself
        let st = wait_until(&feed, "companion data", |st| st.status == Status::Connected && !st.hints.is_empty() && st.checked == 2 && st.players.iter().any(|p| p.status == 30));
        assert_eq!(st.items.len(), 1);
        assert_eq!(st.log[0].text(), "Mag sent Shovel to Justin (Shop Item 1)");
        assert_eq!(st.hints[0].item, "Shovel");

        // the answers to Kastrel's own request stay with Kastrel; the game's own traffic passes
        game.send(Message::text(json!([{"cmd": "Say", "text": "hello"}]).to_string())).unwrap();
        let echo = next(&mut game);
        assert_eq!((echo.len(), echo[0]["cmd"].as_str(), echo[0]["message"].as_str()), (1, Some("PrintJSON"), Some("hello")));
        game.send(Message::text(json!([{"cmd": "Get", "keys": ["_read_hints_0_1"]}]).to_string())).unwrap();
        let own = next(&mut game);
        assert_eq!(own[0]["cmd"], "Retrieved", "the game's own request is answered: {own:?}");
        assert!(own[0].get(MARK).is_none());

        // both ask what lies at locations: each gets its own answer
        let st = wait_until(&feed, "own world", |st| st.world.len() == 4);
        let shop = st.world.iter().find(|w| w.location == "Log - Smells Here!").unwrap();
        assert_eq!((shop.item.as_str(), shop.receiver.as_str(), shop.receiver_game.as_str(), shop.checked, shop.mine), ("Strength Upgrade", "Mag", "R.E.P.O", true, false));
        assert_eq!(st.world.iter().filter(|w| !w.checked).count(), 2, "one more was checked by the RoomUpdate: {:?}", st.world);
        game.send(Message::text(json!([{"cmd": "LocationScouts", "locations": [72], "create_as_hint": 0}]).to_string())).unwrap();
        let scouted = next(&mut game);
        assert_eq!((scouted[0]["cmd"].as_str(), scouted[0]["locations"].as_array().map(|a| a.len())), (Some("LocationInfo"), Some(1)), "{scouted:?}");

        // chat typed in the companion window goes out over the game's connection
        feed.say("from the companion");
        let relayed = next(&mut game);
        assert_eq!(relayed[0]["message"], "from the companion");

        // the game leaves: the proxy waits for the next one
        game.close(None).unwrap();
        drop(game);
        wait_until(&feed, "waiting again", |st| st.status == Status::Waiting);
        assert!(!proxy.game_connected());
        // and a second start works on the same proxy
        let mut again = game_client(proxy.port);
        assert_eq!(next(&mut again)[0]["cmd"], "RoomInfo");
    }

    /// The connect library checks that Kastrel runs by opening and closing a TCP connection.
    #[test]
    fn a_bare_probe_goes_unnoticed() {
        let (server_port, logins) = fake_server(item_send());
        let tmp = tempfile::tempdir().unwrap();
        let target = Target { host: "127.0.0.1".into(), port: server_port, slot: "Justin".into(), password: "pw".into() };
        let proxy = Proxy::start(target, 0, tmp.path().to_path_buf()).unwrap();
        let feed = proxy.feed();
        // a companion window keeps a viewer login; the probe must not disturb it
        let _watch = proxy.watch();
        wait_until(&feed, "viewer data", |st| st.status == Status::Connected);
        let viewer_logins = logins.lock().unwrap().len();
        for _ in 0..3 {
            drop(TcpStream::connect(("127.0.0.1", proxy.port)).unwrap());
        }
        std::thread::sleep(Duration::from_millis(600));
        assert!(!proxy.game_connected());
        assert_eq!(feed.state().status, Status::Connected);
        assert_eq!(logins.lock().unwrap().len(), viewer_logins, "no login of its own");
        // and the real game after it connects as usual
        let mut game = game_client(proxy.port);
        assert_eq!(next(&mut game)[0]["cmd"], "RoomInfo");
    }

    #[test]
    fn open_companion_window_gets_data_before_the_game_runs() {
        let (server_port, logins) = fake_server(item_send());
        let tmp = tempfile::tempdir().unwrap();
        let target = Target { host: "127.0.0.1".into(), port: server_port, slot: "Justin".into(), password: "pw".into() };
        let proxy = Proxy::start(target, 0, tmp.path().to_path_buf()).unwrap();
        let feed = proxy.feed();
        // nobody is looking: no login at all
        std::thread::sleep(Duration::from_millis(400));
        assert!(logins.lock().unwrap().is_empty());
        assert_eq!(feed.state().status, Status::Waiting);

        // a companion window opens: Kastrel logs in as a viewer (no game name)
        let watch = proxy.watch();
        let st = wait_until(&feed, "viewer data", |st| st.status == Status::Connected && st.world.len() == 4);
        assert!(!st.through_game);
        assert_eq!(logins.lock().unwrap().as_slice(), &[("Justin".to_string(), "pw".to_string(), String::new())]);

        // the game starts: it takes over, the data now comes from its connection
        let mut game = game_client(proxy.port);
        assert_eq!(next(&mut game)[0]["cmd"], "RoomInfo");
        game.send(Message::text(json!([{"cmd": "Connect", "name": "x", "password": "", "game": "Lethal Company", "tags": [], "items_handling": 7}]).to_string())).unwrap();
        assert_eq!(next(&mut game)[0]["cmd"], "Connected");
        let st = wait_until(&feed, "game data", |st| st.through_game && st.status == Status::Connected && st.world.len() == 4);
        assert!(st.through_game);
        assert_eq!(logins.lock().unwrap().last().unwrap().2, "Lethal Company");
        assert_eq!(logins.lock().unwrap().len(), 2);

        // the game leaves: the viewer comes back while the window stays open
        game.close(None).unwrap();
        drop(game);
        wait_until(&feed, "viewer again", |st| !st.through_game && st.status == Status::Connected);
        assert_eq!(logins.lock().unwrap().len(), 3);

        // the window closes: the viewer leaves and stays away
        drop(watch);
        std::thread::sleep(Duration::from_millis(900));
        let n = logins.lock().unwrap().len();
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(logins.lock().unwrap().len(), n);
        assert_eq!(n, 3);
    }

    #[test]
    fn refused_login_reaches_game_and_companion() {
        let (server_port, _) = fake_server(vec![]);
        let tmp = tempfile::tempdir().unwrap();
        let target = Target { host: "127.0.0.1".into(), port: server_port, slot: "Justin".into(), password: "wrong".into() };
        let proxy = Proxy::start(target, 0, tmp.path().to_path_buf()).unwrap();
        let mut game = game_client(proxy.port);
        next(&mut game);
        game.send(Message::text(json!([{"cmd": "Connect", "name": "x", "password": "pw", "game": "Lethal Company", "tags": []}]).to_string())).unwrap();
        assert_eq!(next(&mut game)[0]["cmd"], "ConnectionRefused");
        let st = wait_until(&proxy.feed(), "failure", |st| matches!(st.status, Status::Failed(_)));
        assert!(matches!(st.status, Status::Failed(e) if e.title == "Wrong password"));
    }

    #[test]
    fn fixed_port_is_kept_and_a_taken_one_is_reported() {
        let port = free_port().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let target = Target { host: "127.0.0.1".into(), port: 1, slot: "a".into(), password: String::new() };
        let p = Proxy::start(target.clone(), port, tmp.path().to_path_buf()).unwrap();
        assert_eq!(p.port, port);
        assert!(Proxy::start(target, port, tmp.path().to_path_buf()).is_err());
    }
}
