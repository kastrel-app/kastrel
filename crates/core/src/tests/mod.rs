//! Helpers shared by the unit tests of this crate (the tests themselves live next to this file,
//! pulled into their modules with `#[path]`).
#![allow(dead_code)]
use std::io::{Read, Write};

/// The Archipelago Connect index every test installs (always the same one, since the index is
/// shared by the whole test process): communities no real game uses.
pub fn install_test_index() {
    use crate::archipelago::connect::{Companion, Entry, Index, Package};
    let mut index = Index { format: 1, ..Default::default() };
    let pkg = Package { name: "Kastrel-Test_Autoconnect".into(), version: "1.0.0".into(), ..Default::default() };
    index.games.insert("export-test-only".into(), Entry { companions: vec![Companion::Kastrel(pkg)], ..Default::default() });
    index.games.insert(
        "connect-test-only".into(),
        Entry { archipelago_game: "Connect Test".into(), mod_name: "Ap-Mod".into(), host_only: true, ..Default::default() },
    );
    Index::set_current(index);
}

/// The recipe list every test installs: the bundled one plus a config recipe for the made-up
/// game `KastrelConfigTest`.
pub fn install_test_recipes() -> crate::archipelago::Recipes {
    use crate::archipelago::recipe::{ConfigRecipe, Recipe, Recipes};
    let mut r = Recipes::bundled();
    r.recipes.push(Recipe {
        game: "KastrelConfigTest".into(),
        ap_game: "Config Test".into(),
        package: "Ap-ConfigMod".into(),
        config: Some(ConfigRecipe {
            file: "BepInEx/config/KastrelTest.cfg".into(),
            section: "Connection".into(),
            host: "Host".into(),
            port: "Port".into(),
            password: "Password".into(),
            slot: "Slot".into(),
        }),
        ..Default::default()
    });
    Recipes::set_current(r.clone());
    r
}
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;

/// One HTTP request as the stub server saw it.
#[derive(Debug, Clone, Default)]
pub struct Request {
    pub method: String,
    /// Path with query, e.g. `/a/b?x=1`.
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

/// What the stub answers.
#[derive(Debug, Clone)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Send the body in two halves with a pause between them.
    pub slow: bool,
}

impl Response {
    pub fn ok(body: impl Into<Vec<u8>>) -> Self {
        Self { status: 200, headers: vec![], body: body.into(), slow: false }
    }
    pub fn status(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self { status, headers: vec![], body: body.into(), slow: false }
    }
    pub fn header(mut self, k: &str, v: &str) -> Self {
        self.headers.push((k.into(), v.into()));
        self
    }
}

fn read_request(s: &mut TcpStream) -> Option<Request> {
    let mut buf = vec![];
    let mut chunk = [0u8; 8192];
    let end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        let n = s.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..end]).to_string();
    let mut lines = head.lines();
    let mut first = lines.next()?.split_whitespace();
    let method = first.next()?.to_string();
    let path = first.next()?.to_string();
    let headers: Vec<(String, String)> =
        lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect();
    let len: usize = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
    let mut body = buf[end..].to_vec();
    while body.len() < len {
        let n = s.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    Some(Request { method, path, headers, body })
}

/// A tiny HTTP/1.1 server on `127.0.0.1:0`. Returns `http://127.0.0.1:<port>`. Every connection
/// gets one answer and is closed. The thread lives until the test process ends.
pub fn http_server(handler: impl Fn(&Request) -> Response + Send + Sync + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handler = Arc::new(handler);
    std::thread::spawn(move || {
        for s in listener.incoming() {
            let Ok(mut s) = s else { continue };
            let handler = handler.clone();
            std::thread::spawn(move || {
                let Some(req) = read_request(&mut s) else { return };
                let r = handler(&req);
                let mut out = format!("HTTP/1.1 {} X\r\nContent-Length: {}\r\nConnection: close\r\n", r.status, r.body.len());
                for (k, v) in &r.headers {
                    out.push_str(&format!("{k}: {v}\r\n"));
                }
                out.push_str("\r\n");
                let _ = s.write_all(out.as_bytes());
                if r.slow {
                    let half = r.body.len() / 2;
                    let _ = s.write_all(&r.body[..half]);
                    let _ = s.flush();
                    std::thread::sleep(std::time::Duration::from_millis(120));
                    let _ = s.write_all(&r.body[half..]);
                } else {
                    let _ = s.write_all(&r.body);
                }
                let _ = s.flush();
            });
        }
    });
    format!("http://127.0.0.1:{port}")
}

/// A port on 127.0.0.1 that nothing listens on (connections are refused).
pub fn closed_port() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

/// gzip of `data`.
pub fn gz(data: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    e.write_all(data).unwrap();
    e.finish().unwrap()
}

/// A zip with the given (name, content) entries.
pub fn zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(&mut out));
        let o = zip::write::SimpleFileOptions::default();
        for (n, c) in entries {
            if n.ends_with('/') {
                z.add_directory(n.trim_end_matches('/'), o).unwrap();
            } else {
                z.start_file(*n, o).unwrap();
                z.write_all(c).unwrap();
            }
        }
        z.finish().unwrap();
    }
    out
}

/// A game of the given loader with plain defaults (no install rules, one Steam distribution).
pub fn game(loader: &str) -> crate::ecosystem::Game {
    crate::ecosystem::Game {
        identifier: "test-game".into(),
        display_name: "Test Game".into(),
        internal_folder_name: "TestGame".into(),
        settings_identifier: "TestGame".into(),
        steam_folder_name: "Test Game".into(),
        exe_names: vec!["Game.exe".into()],
        data_folder_name: "Game_Data".into(),
        package_index: "https://thunderstore.io/c/test-game/api/v1/package-listing-index/".into(),
        distributions: vec![crate::ecosystem::Distribution { platform: "steam".into(), identifier: Some(serde_json::json!(4242)) }],
        icon_url: String::new(),
        hidden: false,
        is_server: false,
        package_loader: loader.into(),
        search_strings: vec![],
        install_rules: vec![],
        relative_file_exclusions: vec![],
    }
}

/// An online package `Owner-Name` with `(version, dependencies)` (newest first).
pub fn package(full_name: &str, versions: &[(&str, &[&str])], categories: &[&str]) -> crate::thunderstore::Package {
    let (owner, name) = full_name.split_once('-').unwrap();
    serde_json::from_value(serde_json::json!({
        "name": name,
        "full_name": full_name,
        "owner": owner,
        "package_url": format!("https://thunderstore.io/c/x/p/{owner}/{name}/"),
        "categories": categories,
        "versions": versions.iter().map(|(v, deps)| serde_json::json!({
            "version_number": v,
            "dependencies": deps,
            "description": format!("{name} {v}"),
            "file_size": 3,
        })).collect::<Vec<_>>(),
    }))
    .unwrap()
}

/// An installed mod `name` at `version` with dependency strings.
pub fn installed(name: &str, version: &str, deps: &[&str]) -> crate::manifest::InstalledMod {
    crate::manifest::InstalledMod {
        name: name.into(),
        display_name: name.into(),
        version: crate::version::Version::parse(version),
        dependencies: deps.iter().map(|d| d.to_string()).collect(),
        ..Default::default()
    }
}
