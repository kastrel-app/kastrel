//! Stand-ins for what the Archipelago parts of the app talk to: a desktop with made-up
//! windows for the overlay and the DeathLink note, and a small Archipelago room on this
//! machine. Nothing here touches a real window or leaves the computer.
use crate::companion::{use_desk, Desk};
use crate::platform_win as win;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

// ---------------------------------------------------------------------------- desktop

/// The made-up windows: Kastrel's own (every window of the app gets this one), the game's,
/// and another program's.
pub const OWN: usize = 0xA0;
pub const GAME: usize = 0xB0;
pub const OTHER: usize = 0xC0;

pub fn h(n: usize) -> win::HWND {
    n as win::HWND
}

/// What the made-up desktop holds and what was done to it.
pub struct Desktop {
    /// Windows of the app have a handle.
    pub handles: bool,
    pub front: Option<usize>,
    pub pids: HashMap<usize, u32>,
    pub client: HashMap<usize, win::Rect>,
    pub window: HashMap<usize, win::Rect>,
    pub monitor: Option<win::Rect>,
    pub scale: f32,
    pub main_window: Option<usize>,
    pub demo_game: Option<usize>,
    /// Every call that changes something, as text: `place a0 0,0,100,100`.
    pub calls: Vec<String>,
    /// Where the follower would put the overlay for the game's window as it is.
    pub followed: Vec<win::Rect>,
}

impl Default for Desktop {
    /// Kastrel's window and a game (another process) in front, on a 2560 by 1440 screen.
    fn default() -> Self {
        let game = win::Rect { left: 100, top: 50, right: 1700, bottom: 950 };
        Self {
            handles: true,
            front: Some(GAME),
            pids: HashMap::from([(OWN, std::process::id()), (GAME, 4242), (OTHER, 5353)]),
            client: HashMap::from([(GAME, game)]),
            window: HashMap::from([(OWN, game)]),
            monitor: Some(win::Rect { left: 0, top: 0, right: 2560, bottom: 1440 }),
            scale: 1.,
            main_window: Some(GAME),
            demo_game: None,
            calls: vec![],
            followed: vec![],
        }
    }
}

thread_local! {
    static DESKTOP: RefCell<Desktop> = RefCell::new(Desktop::default());
}

/// Look at or change the made-up desktop of this thread.
pub fn desktop<R>(f: impl FnOnce(&mut Desktop) -> R) -> R {
    DESKTOP.with(|d| f(&mut d.borrow_mut()))
}

/// From now on this thread's overlay works on the made-up desktop `d`.
pub fn fake_desktop(d: Desktop) {
    desktop(|cur| *cur = d);
    use_desk(&FAKE);
}

/// The calls made so far (and forget them).
pub fn calls() -> Vec<String> {
    desktop(|d| std::mem::take(&mut d.calls))
}

fn key(w: win::HWND) -> usize {
    w as usize
}

fn note(text: String) {
    desktop(|d| d.calls.push(text));
}

fn rect_text(r: win::Rect) -> String {
    format!("{},{},{},{}", r.left, r.top, r.right, r.bottom)
}

fn hwnd_of(_: &gpui_kit::Window) -> Option<win::HWND> {
    desktop(|d| d.handles.then(|| h(OWN)))
}
fn foreground() -> Option<win::HWND> {
    desktop(|d| d.front.map(h))
}
fn pid_of(w: win::HWND) -> u32 {
    desktop(|d| d.pids.get(&key(w)).copied().unwrap_or(0))
}
fn scale_of(_: win::HWND) -> f32 {
    desktop(|d| d.scale)
}
fn client_rect(w: win::HWND) -> Option<win::Rect> {
    desktop(|d| d.client.get(&key(w)).copied())
}
fn window_rect(w: win::HWND) -> Option<win::Rect> {
    desktop(|d| d.window.get(&key(w)).copied())
}
fn monitor_of(_: win::HWND) -> Option<win::Rect> {
    desktop(|d| d.monitor)
}
fn main_window_of(pids: &[u32]) -> Option<win::HWND> {
    desktop(|d| d.main_window.filter(|w| d.pids.get(w).is_some_and(|p| pids.contains(p))).map(h))
}
fn place(w: win::HWND, r: win::Rect) {
    desktop(|d| {
        d.window.insert(key(w), r);
        d.calls.push(format!("place {:x} {}", key(w), rect_text(r)));
    });
}
fn set_click_through(w: win::HWND, on: bool) {
    note(format!("click_through {:x} {on}", key(w)));
}
fn activate(w: win::HWND) {
    desktop(|d| {
        d.front = Some(key(w));
        d.calls.push(format!("activate {:x}", key(w)));
    });
}
fn hide(w: win::HWND) {
    note(format!("hide {:x}", key(w)));
}
fn show_inactive(w: win::HWND) {
    note(format!("show_inactive {:x}", key(w)));
}
fn give_back(w: win::HWND) {
    desktop(|d| {
        d.front = Some(key(w));
        d.calls.push(format!("give_back {:x}", key(w)));
    });
}
fn no_frame(w: win::HWND) {
    note(format!("no_frame {:x}", key(w)));
}
fn follow(game: win::HWND, overlay: win::HWND, place: Box<dyn Fn(win::Rect) -> win::Rect + Send>) -> Option<win::Follower> {
    let inside = client_rect(game).unwrap_or_default();
    let r = place(inside);
    desktop(|d| {
        d.followed.push(r);
        d.calls.push(format!("follow {:x} {:x}", key(game), key(overlay)));
    });
    None
}
fn demo_game() -> Option<win::HWND> {
    desktop(|d| d.demo_game.map(h))
}

static FAKE: Desk = Desk {
    hwnd: hwnd_of,
    foreground,
    pid_of,
    scale_of,
    client_rect,
    window_rect,
    monitor_of,
    main_window_of,
    place,
    set_click_through,
    activate,
    hide,
    show_inactive,
    give_back,
    no_frame,
    follow,
    demo_game,
};

// ---------------------------------------------------------------------------- room

/// A room on this machine that speaks just enough Archipelago for Kastrel: players `Justin`
/// (slot 1, Lethal Company) and `Mag` (slot 2, Hollow Knight). The password `wrong` is
/// refused, as is any other slot name. `with_login` goes along with the login answer,
/// `later` follows a moment after it.
pub struct Room {
    pub port: u16,
    /// What clients said (chat lines and commands).
    pub said: Arc<Mutex<Vec<String>>>,
}

pub fn room(with_login: Vec<Value>, later: Vec<Value>) -> Room {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let said = Arc::new(Mutex::new(vec![]));
    let said2 = said.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let (with_login, later, said) = (with_login.clone(), later.clone(), said2.clone());
            std::thread::spawn(move || serve(stream, with_login, later, said));
        }
    });
    Room { port, said }
}

fn serve(mut s: TcpStream, with_login: Vec<Value>, later: Vec<Value>, said: Arc<Mutex<Vec<String>>>) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(30)));
    // the HTTP upgrade; the client tries TLS first, which is no "GET" and is dropped
    let mut head = vec![];
    let mut buf = [0u8; 1024];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let Ok(n) = s.read(&mut buf) else { return };
        if n == 0 {
            return;
        }
        head.extend_from_slice(&buf[..n]);
        if head.len() >= 4 && !head.starts_with(b"GET ") {
            return;
        }
    }
    if s.write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n").is_err() {
        return;
    }
    let room_info = json!([{"cmd": "RoomInfo", "password": true, "games": [], "seed_name": "test", "hint_cost": 10}]);
    if send(&mut s, &room_info).is_err() {
        return;
    }
    while let Some((op, data)) = read_frame(&mut s) {
        if op == 8 {
            return;
        }
        let Ok(packets) = serde_json::from_slice::<Vec<Value>>(&data) else { continue };
        for p in packets {
            let reply = match p["cmd"].as_str().unwrap_or("") {
                "Connect" => {
                    let slot = match p["name"].as_str().unwrap_or("") {
                        "Justin" => 1,
                        "Mag" => 2,
                        _ => {
                            let _ = send(&mut s, &json!([{"cmd": "ConnectionRefused", "errors": ["InvalidSlot"]}]));
                            continue;
                        }
                    };
                    if p["password"] == "wrong" {
                        json!([{"cmd": "ConnectionRefused", "errors": ["InvalidPassword"]}])
                    } else {
                        let mut out = vec![json!({"cmd": "Connected", "team": 0, "slot": slot, "hint_points": 3,
                            "players": [{"team": 0, "slot": 1, "alias": "Justin", "name": "Justin"}, {"team": 0, "slot": 2, "alias": "Mag", "name": "Mag"}],
                            "slot_info": {"1": {"name": "Justin", "game": "Lethal Company", "type": 1}, "2": {"name": "Mag", "game": "Hollow Knight", "type": 1}},
                            "checked_locations": [], "missing_locations": []})];
                        out.extend(with_login.clone());
                        if !later.is_empty() {
                            let mut s2 = s.try_clone().unwrap();
                            let later = later.clone();
                            std::thread::spawn(move || {
                                std::thread::sleep(Duration::from_millis(400));
                                let _ = send(&mut s2, &Value::Array(later));
                            });
                        }
                        Value::Array(out)
                    }
                }
                "Say" => {
                    let text = p["text"].as_str().unwrap_or("").to_string();
                    said.lock().unwrap().push(text.clone());
                    json!([{"cmd": "PrintJSON", "type": "Chat", "slot": 1, "team": 0, "message": text, "data": [{"text": format!("Justin: {text}")}]}])
                }
                _ => continue,
            };
            if send(&mut s, &reply).is_err() {
                return;
            }
        }
    }
}

fn send(s: &mut TcpStream, v: &Value) -> std::io::Result<()> {
    let text = v.to_string();
    let b = text.as_bytes();
    let mut frame = vec![0x81u8];
    match b.len() {
        n if n < 126 => frame.push(n as u8),
        n if n <= 0xffff => {
            frame.push(126);
            frame.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            frame.push(127);
            frame.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    frame.extend_from_slice(b);
    s.write_all(&frame)
}

fn read_frame(s: &mut TcpStream) -> Option<(u8, Vec<u8>)> {
    let mut head = [0u8; 2];
    s.read_exact(&mut head).ok()?;
    let op = head[0] & 0x0f;
    let mut len = (head[1] & 0x7f) as u64;
    if len == 126 {
        let mut b = [0u8; 2];
        s.read_exact(&mut b).ok()?;
        len = u16::from_be_bytes(b) as u64;
    } else if len == 127 {
        let mut b = [0u8; 8];
        s.read_exact(&mut b).ok()?;
        len = u64::from_be_bytes(b);
    }
    let mut mask = [0u8; 4];
    if head[1] & 0x80 != 0 {
        s.read_exact(&mut mask).ok()?;
    }
    let mut data = vec![0u8; len as usize];
    s.read_exact(&mut data).ok()?;
    for (i, b) in data.iter_mut().enumerate() {
        *b ^= mask[i % 4];
    }
    Some((op, data))
}

/// A DeathLink death as the server passes it on.
pub fn death(source: &str, cause: &str) -> Value {
    json!({"cmd": "Bounced", "tags": ["DeathLink"], "data": {"time": 1.5, "source": source, "cause": cause}})
}
