    use super::*;
    use std::net::TcpListener;
    use tungstenite::Message;

    /// A tiny stand-in for an Archipelago server: one room, two players, password "pw".
    /// `extra` is sent along with the login answer. Returns the port and what clients sent
    /// in their `Connect` packets (name, password, game).
    pub(crate) fn fake_server(extra: Vec<Value>) -> (u16, Arc<Mutex<Vec<(String, String, String)>>>) {
        fake_server_with(extra, Value::Null)
    }

    /// [`fake_server`] whose slot has these settings, for clients that ask for them. Like the
    /// real server, it sends DeathLink deaths (here: one, Mag's) to a connection once it
    /// carries the DeathLink tag.
    pub(crate) fn fake_server_with(extra: Vec<Value>, slot_data: Value) -> (u16, Arc<Mutex<Vec<(String, String, String)>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let logins = Arc::new(Mutex::new(vec![]));
        let seen = logins.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let extra = extra.clone();
                let seen = seen.clone();
                let slot_data = slot_data.clone();
                std::thread::spawn(move || {
                    // the client tries TLS first; that attempt fails the handshake and is dropped
                    let Ok(mut ws) = tungstenite::accept(stream) else { return };
                    let room = json!([{"cmd": "RoomInfo", "password": true, "games": ["Lethal Company", "R.E.P.O"], "seed_name": "seed1", "hint_cost": 10,
                        "datapackage_checksums": {"Lethal Company": "abc123", "R.E.P.O": "def456"}}]);
                    ws.send(Message::text(room.to_string())).unwrap();
                    while let Ok(msg) = ws.read() {
                        let Message::Text(t) = msg else { continue };
                        let packets: Vec<Value> = serde_json::from_str(t.as_str()).unwrap();
                        for p in packets {
                            let reply = match cmd(&p) {
                                "GetDataPackage" => json!([{"cmd": "DataPackage", "data": {"games": {
                                    "Lethal Company": {"checksum": "abc123", "item_name_to_id": {"Shovel": 7}, "location_name_to_id": {"Log - Smells Here!": 70}},
                                    "R.E.P.O": {"checksum": "def456", "item_name_to_id": {"Strength Upgrade": 9}, "location_name_to_id": {"Shop Item 1": 90}}}}}]),
                                "Connect" => {
                                    let s = |k: &str| p[k].as_str().unwrap_or("").to_string();
                                    seen.lock().unwrap().push((s("name"), s("password"), s("game")));
                                    if p["password"] != "pw" {
                                        json!([{"cmd": "ConnectionRefused", "errors": ["InvalidPassword"]}])
                                    } else if p["name"] != "Justin" {
                                        json!([{"cmd": "ConnectionRefused", "errors": ["InvalidSlot"]}])
                                    } else {
                                        let mut out = vec![json!({"cmd": "Connected", "team": 0, "slot": 1, "hint_points": 3,
                                            "players": [{"team": 0, "slot": 1, "alias": "Justin", "name": "Justin", "class": "NetworkPlayer"}, {"team": 0, "slot": 2, "alias": "Mag", "name": "Mag", "class": "NetworkPlayer"}],
                                            "slot_info": {"1": {"name": "Justin", "game": "Lethal Company", "type": 1}, "2": {"name": "Mag", "game": "R.E.P.O", "type": 1}},
                                            "checked_locations": [70], "missing_locations": [71, 72, 73]})];
                                        if p["slot_data"] == true {
                                            out[0]["slot_data"] = slot_data.clone();
                                        }
                                        out.extend(extra.clone());
                                        Value::Array(out)
                                    }
                                }
                                "Get" => {
                                    // like the real server: extra arguments of the request come back
                                    let mut answer = json!({"cmd": "Retrieved", "keys": {
                                        "_read_hints_0_1": [{"receiving_player": 1, "finding_player": 2, "location": 90, "item": 7, "found": false, "entrance": "", "item_flags": 1, "status": 30}],
                                        "_read_client_status_0_2": 20}});
                                    for (k, v) in p.as_object().unwrap() {
                                        if k != "cmd" && k != "keys" {
                                            answer[k] = v.clone();
                                        }
                                    }
                                    json!([answer, {"cmd": "SetReply", "key": "_read_client_status_0_2", "value": 30}])
                                }
                                // what lies where in slot 1's world: 70 and 71 hold items for Mag, 72 and 73 own ones
                                "LocationScouts" => {
                                    let locations: Vec<Value> = p["locations"].as_array().unwrap().iter().map(|l| {
                                        let id = l.as_i64().unwrap();
                                        if id <= 71 { json!({"item": 9, "location": id, "player": 2, "flags": 1, "class": "NetworkItem"}) } else { json!({"item": 7, "location": id, "player": 1, "flags": 0, "class": "NetworkItem"}) }
                                    }).collect();
                                    json!([{"cmd": "LocationInfo", "locations": locations}])
                                }
                                "ConnectUpdate" if p["tags"].as_array().is_some_and(|t| t.iter().any(|x| x == "DeathLink")) => {
                                    json!([{"cmd": "Bounced", "tags": ["DeathLink"], "data": {"time": 1.5, "source": "Mag", "cause": "Mag was crushed"}}])
                                }
                                "Say" => json!([{"cmd": "PrintJSON", "type": "Chat", "slot": 1, "team": 0, "message": p["text"], "data": [{"text": format!("Justin: {}", p["text"].as_str().unwrap())}]}]),
                                _ => continue,
                            };
                            if ws.send(Message::text(reply.to_string())).is_err() {
                                return;
                            }
                        }
                    }
                });
            }
        });
        (port, logins)
    }

    fn target(port: u16, slot: &str, password: &str) -> Target {
        Target { host: "127.0.0.1".into(), port, slot: slot.into(), password: password.into() }
    }

    pub(crate) fn wait_until(f: &Feed, what: &str, check: impl Fn(&State) -> bool) -> State {
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until {
            if f.with_state(&check) {
                return f.state();
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        panic!("timed out waiting for {what}: {:?}", f.state());
    }

    pub(crate) fn item_send() -> Vec<Value> {
        vec![
            json!({"cmd": "ReceivedItems", "index": 0, "items": [{"item": 7, "location": 90, "player": 2, "flags": 1, "class": "NetworkItem"}]}),
            json!({"cmd": "PrintJSON", "type": "ItemSend", "receiving": 1, "item": {"item": 7, "location": 90, "player": 2, "flags": 1},
                "data": [{"text": "2", "type": "player_id"}, {"text": " sent "}, {"text": "7", "type": "item_id", "player": 1, "flags": 1}, {"text": " to "},
                         {"text": "1", "type": "player_id"}, {"text": " ("}, {"text": "90", "type": "location_id", "player": 2}, {"text": ")"}]}),
            json!({"cmd": "RoomUpdate", "checked_locations": [71]}),
        ]
    }

    #[test]
    fn probe_lists_players_only_after_login() {
        let (port, _) = fake_server(vec![]);
        let p = probe(&target(port, "", "")).unwrap();
        assert!(p.password_required && !p.logged_in && p.players.is_empty());
        assert_eq!(p.games, vec!["Lethal Company", "R.E.P.O"]);

        let p = probe(&target(port, "Justin", "pw")).unwrap();
        assert!(p.logged_in);
        assert_eq!(p.players.iter().map(|x| (x.name.as_str(), x.game.as_str())).collect::<Vec<_>>(), vec![("Justin", "Lethal Company"), ("Mag", "R.E.P.O")]);

        assert_eq!(probe(&target(port, "Justin", "nope")).unwrap_err().title, "Wrong password");
        assert_eq!(probe(&target(port, "Nobody", "pw")).unwrap_err().title, "Unknown slot name");
    }

    #[test]
    fn deathlink_is_read_from_the_slots_settings() {
        let on = |data: Value| deathlink_on(&json!({"cmd": "Connected", "slot_data": data}));
        for yes in [json!({"death_link": true}), json!({"death_link": 1}), json!({"DeathLink": "true"}), json!({"deathlink": "on"}), json!({"death_link": 2.0})] {
            assert!(on(yes.clone()), "{yes}");
        }
        for no in [json!({"death_link": false}), json!({"death_link": 0}), json!({"death_link": "off"}), json!({"death_link": "Disabled"}), json!({"death_link": null}), json!({"goal": 1}), json!({}), Value::Null, json!([1])] {
            assert!(!on(no.clone()), "{no}");
        }
        assert!(!deathlink_on(&json!({"cmd": "Connected"})));
    }

    #[test]
    fn a_viewer_takes_part_in_deathlink_when_the_slot_does() {
        let tmp = tempfile::tempdir().unwrap();
        // DeathLink on: the server sends the deaths along
        let (port, _) = fake_server_with(vec![], json!({"death_link": 1, "goal": 0}));
        let s = Session::start(target(port, "Justin", "pw"), tmp.path().to_path_buf());
        let f = s.feed();
        wait_until(&f, "a death", |st| st.deaths_total == 1);
        let (total, latest) = f.deaths();
        let d = latest.unwrap();
        assert!(total == 1 && d.source == "Mag" && !d.me && d.cause == "Mag was crushed", "{d:?}");
        // and hints can be asked for like by anyone else
        f.say("!hint Shovel");
        wait_until(&f, "the hint request", |st| st.log.iter().any(|l| l.text().contains("!hint Shovel")));

        // DeathLink off: the login stays a plain viewer
        let (port, _) = fake_server_with(vec![], json!({"death_link": false}));
        let s = Session::start(target(port, "Justin", "pw"), tmp.path().to_path_buf());
        let f = s.feed();
        wait_until(&f, "connected", |st| st.status == Status::Connected);
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(f.deaths().0, 0);
    }

    #[test]
    fn session_resolves_names_and_follows_updates() {
        let (port, _) = fake_server(item_send());
        let tmp = tempfile::tempdir().unwrap();
        let s = Session::start(target(port, "Justin", "pw"), tmp.path().to_path_buf());
        let f = s.feed();
        let st = wait_until(&f, "hints", |st| st.status == Status::Connected && !st.hints.is_empty() && !st.log.is_empty() && st.checked == 2);
        assert_eq!((st.slot, st.locations, st.hint_points, st.hint_cost), (1, 4, 3, 10));
        assert_eq!(st.items, vec![ItemView { name: "Shovel".into(), flags: 1, from: "Mag".into(), location: "Shop Item 1".into() }]);
        assert_eq!(st.log[0].text(), "Mag sent Shovel to Justin (Shop Item 1)");
        assert!(st.log[0].mine && st.log[0].kind == "ItemSend");
        assert_eq!(st.log[0].parts[4].kind, PartKind::Player { me: true });
        let h = &st.hints[0];
        assert_eq!((h.item.as_str(), h.location.as_str(), h.finding.as_str(), h.for_me, h.in_my_world, h.status), ("Shovel", "Shop Item 1", "Mag", true, false, 30));
        wait_until(&f, "status", |st| st.players.iter().any(|p| p.name == "Mag" && p.status == 30));
        assert!(st.players.iter().any(|p| p.me && p.game == "Lethal Company"));
        // what the own world holds, and for whom
        let st = wait_until(&f, "own world", |st| st.world.len() == 4);
        assert_eq!(st.game, "Lethal Company");
        assert_eq!(st.item_names, vec!["Shovel"]);
        let for_mag: Vec<&WorldItem> = st.world.iter().filter(|w| !w.mine).collect();
        assert_eq!(for_mag.iter().map(|w| (w.location_id, w.item.as_str(), w.receiver.as_str(), w.checked)).collect::<Vec<_>>(), vec![(71, "Strength Upgrade", "Mag", true), (70, "Strength Upgrade", "Mag", true)]);
        assert!(st.world.iter().filter(|w| w.mine).all(|w| w.item == "Shovel" && !w.checked && w.receiver_game == "Lethal Company"));
        // data packages were cached by checksum
        assert!(tmp.path().join("abc123.json").is_file() && tmp.path().join("def456.json").is_file());

        f.say("!hint Shovel");
        wait_until(&f, "chat echo", |st| st.log.iter().any(|l| l.kind == "Chat" && l.text() == "Justin: !hint Shovel" && l.mine));
    }

    #[test]
    fn refused_login_is_final() {
        let (port, _) = fake_server(vec![]);
        let tmp = tempfile::tempdir().unwrap();
        let s = Session::start(target(port, "Justin", "wrong"), tmp.path().to_path_buf());
        let st = wait_until(&s.feed(), "failure", |st| matches!(st.status, Status::Failed(_)));
        assert!(matches!(st.status, Status::Failed(e) if e.title == "Wrong password"));
    }

    #[test]
    fn unreachable_server_keeps_retrying() {
        let port = {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let tmp = tempfile::tempdir().unwrap();
        let s = Session::start(target(port, "Justin", "pw"), tmp.path().to_path_buf());
        wait_until(&s.feed(), "retry", |st| matches!(st.status, Status::Reconnecting(_)));
    }

    #[test]
    fn received_items_follow_their_index() {
        let shared = Shared::new(Status::Connecting);
        let tmp = tempfile::tempdir().unwrap();
        let mut t = Tracker::new(shared.clone(), tmp.path().to_path_buf());
        let item = |id: i64| json!({"item": id, "location": 1, "player": 0, "flags": 0});
        t.packet(&json!({"cmd": "ReceivedItems", "index": 0, "items": [item(1), item(2)]}));
        t.packet(&json!({"cmd": "ReceivedItems", "index": 2, "items": [item(3)]}));
        assert_eq!(shared.state.lock().unwrap().items.len(), 3);
        // a full resend replaces the list instead of doubling it
        t.packet(&json!({"cmd": "ReceivedItems", "index": 0, "items": [item(1), item(2), item(3)]}));
        assert_eq!(shared.state.lock().unwrap().items.len(), 3);
    }

    #[test]
    fn room_links() {
        assert_eq!(parse_room_link("https://archipelago.gg/room/AbC_12-x"), Some(("https://archipelago.gg".into(), "AbC_12-x".into())));
        assert_eq!(parse_room_link(" http://my.host:8080/room/xyz/ "), Some(("http://my.host:8080".into(), "xyz".into())));
        assert_eq!(parse_room_link("archipelago.gg:38281"), None);
        assert_eq!(parse_room_link("https://archipelago.gg/tracker/abc"), None);
        assert_eq!(parse_room_link("ftp://archipelago.gg/room/abc"), None);
        assert_eq!(parse_room_link("https://archipelago.gg/room/"), None);
    }

    #[test]
    fn room_pages_are_read() {
        use crate::tests::{http_server, Response};
        let srv = http_server(|r| match r.path.as_str() {
            "/api/room_status/good" => Response::ok(r#"{"last_port":38281,"players":[["Me","Game A"],["You","Game B"],[1,2]]}"#),
            "/api/room_status/bad" => Response::ok("<html>"),
            _ => Response::status(404, ""),
        });
        let r = fetch_room(&format!("{srv}/room/good")).unwrap();
        assert_eq!((r.host.as_str(), r.port), ("127.0.0.1", 38281));
        assert_eq!(r.players, vec![("Me".to_string(), "Game A".to_string()), ("You".to_string(), "Game B".to_string())]);
        assert_eq!(fetch_room(&format!("{srv}/room/bad")).unwrap_err().title, "Could not read the room page");
        assert_eq!(fetch_room(&format!("{srv}/room/gone")).unwrap_err().title, "Could not read the room page");
        assert_eq!(fetch_room("not a link").unwrap_err().title, "Not a room link");
    }

    #[test]
    fn small_helpers() {
        let ap = super::super::ApProfile { host: " h ".into(), port: 1, slot: " s ".into(), password: "p".into(), ..Default::default() };
        assert_eq!(Target::of(&ap), Target { host: "h".into(), port: 1, slot: "s".into(), password: "p".into() });
        assert_eq!(parse_packets(r#"{"cmd":"X"}"#).unwrap().len(), 1);
        assert!(parse_packets("nope").is_err());
        let r = |e: &[&str]| refused(&json!({"errors": e}), "Me");
        assert_eq!(r(&["InvalidSlot"]).title, "Unknown slot name");
        assert_eq!(r(&["InvalidPassword"]).title, "Wrong password");
        assert_eq!(r(&["IncompatibleVersion"]).title, "Incompatible server version");
        assert_eq!(r(&["A", "B"]).message, "A, B");
        let line = LogLine { time: chrono::Local::now(), kind: String::new(), parts: vec![Part { text: "a".into(), kind: PartKind::Text }, Part { text: "b".into(), kind: PartKind::Text }], mine: false };
        assert_eq!(line.text(), "ab");
        let feed = Feed::fixed(State { seed: "s".into(), ..Default::default() });
        let rev = feed.revision();
        assert_eq!(feed.state().seed, "s");
        assert_eq!(feed.deaths(), (0, None));
        feed.say("nobody listens");
        assert_eq!(feed.revision(), rev);
        assert_eq!(package_file(Path::new("c"), "ab/../cd"), Path::new("c").join("abcd.json"));
    }

    #[test]
    fn tracker_reads_every_packet() {
        let tmp = tempfile::tempdir().unwrap();
        let shared = Shared::new(Status::Connecting);
        let mut t = Tracker::new(shared.clone(), tmp.path().join("dp"));
        // no checksums: every game has to be fetched
        assert_eq!(t.room_info(&json!({"games": ["A"]})), vec!["A"]);
        let dp = json!({"cmd": "DataPackage", "data": {"games": {
            "Game A": {"checksum": "sumA", "item_name_to_id": {"Sword": 1, "Shield": 2}, "location_name_to_id": {"Cave": 10, "Hill": 11}},
            "Archipelago": {"item_name_to_id": {"Nothing": -1}, "location_name_to_id": {"Cheat Console": -1}},
        }}});
        t.packet(&dp);
        assert!(tmp.path().join("dp").join("sumA.json").is_file());
        // a second tracker loads the cached table, and asks for what is missing
        let mut t2 = Tracker::new(Shared::new(Status::Connecting), tmp.path().join("dp"));
        let missing = t2.room_info(&json!({"seed_name": "S", "hint_cost": 10, "datapackage_checksums": {"Game A": "sumA", "Game B": "sumB", "Game C": ""}}));
        assert_eq!(missing, vec!["Game B", "Game C"]);
        assert!(t2.room_info(&json!({"datapackage_checksums": {"Game A": "sumA"}})).is_empty(), "already loaded");
        t.room_info(&json!({"seed_name": "Seed", "hint_cost": 5, "datapackage_checksums": {"Game A": "sumA"}}));
        let keys = t.connected(&json!({
            "slot": 1, "team": 0, "hint_points": 3,
            "players": [{"slot": 1, "name": "Me", "alias": ""}, {"slot": 2, "name": "You", "alias": "Pal"}],
            "slot_info": {"1": {"game": "Game A"}, "2": {"game": "Game B"}},
            "checked_locations": [10], "missing_locations": [11],
        }));
        assert_eq!(keys, vec!["_read_client_status_0_1", "_read_client_status_0_2", "_read_hints_0_1"]);
        assert!(t.owns_key("_read_hints_0_1") && t.owns_key("_read_client_status_0_7") && !t.owns_key("other"));
        let s = shared.with(|s| s.clone());
        assert_eq!((s.status.clone(), s.seed.as_str(), s.slot, s.hint_cost, s.checked, s.locations), (Status::Connected, "Seed", 1, 5, 1, 2));
        assert_eq!(s.item_names, vec!["Shield", "Sword"]);
        assert_eq!(s.players[1].name, "Pal");
        assert!(t.scout_request().is_some());
        t.packet(&json!({"cmd": "LocationInfo", "locations": [{"location": 10, "item": 1, "player": 1, "flags": 1}, {"location": 11, "item": 5, "player": 2, "flags": 0}]}));
        let w = shared.with(|s| s.world.clone());
        assert_eq!((w[0].location.as_str(), w[0].item.as_str(), w[0].mine, w[0].checked), ("Cave", "Sword", true, true));
        assert_eq!((w[1].item.as_str(), w[1].receiver.as_str(), w[1].receiver_game.as_str()), ("Item 5", "Pal", "Game B"));

        // chat and item messages with every kind of part
        t.packet(&json!({"cmd": "PrintJSON", "type": "ItemSend", "receiving": 1, "item": {"player": 2}, "data": [
            {"type": "player_id", "text": "1"}, {"type": "player_id", "text": "0"}, {"type": "player_id", "text": "9"},
            {"type": "player_name", "text": "Bob"}, {"type": "item_id", "text": "2", "player": 1, "flags": 2}, {"type": "item_id", "text": "-1", "player": 2},
            {"type": "item_name", "text": "Thing"}, {"type": "location_id", "text": "10", "player": 1}, {"type": "location_id", "text": "-2", "player": 2},
            {"type": "location_id", "text": "-1", "player": 2}, {"type": "location_id", "text": "77", "player": 2}, {"type": "location_name", "text": "Spot"},
            {"type": "entrance_name", "text": "Door"}, {"type": "hint_status", "text": "x", "hint_status": 30}, {"type": "color", "text": "y", "color": "red"},
            {"text": 5}, {"type": "unknown", "text": "z"},
        ]}));
        t.packet(&json!({"cmd": "PrintJSON", "type": "Chat", "slot": 1, "data": "not a list"}));
        let log = shared.with(|s| s.log.clone());
        assert_eq!(log.len(), 2);
        assert!(log[0].mine && log[1].mine);
        let texts: Vec<&str> = log[0].parts.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(&texts[..6], &["Me", "Archipelago", "Player 9", "Bob", "Shield", "Nothing"]);
        assert_eq!(&texts[7..11], &["Cave", "Server", "Cheat Console", "Location 77"]);
        assert_eq!(texts[15], "5");
        assert_eq!(log[0].parts[0].kind, PartKind::Player { me: true });
        assert_eq!(log[0].parts[14].kind, PartKind::Color("red".into()));

        // DeathLink: empty source ignored, duplicates dropped, own deaths marked
        let death = |src: &str, cause: &str, time: f64| json!({"cmd": "Bounced", "tags": ["DeathLink"], "data": {"source": src, "cause": cause, "time": time}});
        t.packet(&death("", "x", 1.0));
        t.packet(&death("Pal", "fell", 1.0));
        t.packet(&death("Pal", "fell", 1.0));
        t.packet(&death("Me", "", 2.0));
        t.packet(&json!({"cmd": "Bounced", "tags": ["Other"], "data": {}}));
        let (n, last) = Feed { shared: shared.clone(), cmd: std::sync::mpsc::channel().0 }.deaths();
        assert_eq!(n, 2);
        assert!(last.unwrap().me);
        for i in 0..25 {
            t.packet(&death("Pal", "", 10.0 + i as f64));
        }
        assert_eq!(shared.with(|s| (s.deaths.len(), s.deaths_total)), (20, 27));

        // room updates: checks, hint points, new aliases
        t.packet(&json!({"cmd": "RoomUpdate", "checked_locations": [11, 10], "hint_points": 9, "players": [{"slot": 2, "alias": "Buddy"}, {"slot": 1, "alias": ""}, {"slot": 5, "alias": "X"}]}));
        let s = shared.with(|s| s.clone());
        assert_eq!((s.checked, s.hint_points, s.players[1].name.as_str()), (2, 9, "Buddy"));
        assert!(s.world.iter().all(|w| w.checked));
        t.packet(&json!({"cmd": "RoomUpdate"}));

        // data storage: hints and client status
        let hint = json!({"receiving_player": 1, "finding_player": 2, "item": 1, "location": 77, "found": false, "status": 30, "item_flags": 1, "entrance": "Gate"});
        let found = json!({"receiving_player": 2, "finding_player": 1, "item": 3, "location": 10, "found": true});
        t.packet(&json!({"cmd": "Retrieved", "keys": {"_read_hints_0_1": [hint, found, {"bad": 1}], "_read_client_status_0_2": 30, "_read_client_status_0_x": 1, "other": 1}}));
        let s = shared.with(|s| s.clone());
        assert_eq!(s.hints.len(), 2);
        assert_eq!((s.hints[0].item.as_str(), s.hints[0].status, s.hints[0].for_me, s.hints[0].entrance.as_str()), ("Sword", 30, true, "Gate"));
        assert_eq!((s.hints[1].status, s.hints[1].in_my_world), (40, true));
        assert_eq!(s.players[1].status, 30);
        t.packet(&json!({"cmd": "SetReply", "key": "_read_client_status_0_1", "value": 20}));
        assert_eq!(shared.with(|s| s.players[0].status), 20);
        t.packet(&json!({"cmd": "SetReply", "key": "x"}));
        t.packet(&json!({"cmd": "Retrieved"}));
        t.packet(&json!({"cmd": "DataPackage"}));
        t.packet(&json!({"cmd": "Whatever"}));
        // the log keeps its newest lines only
        for _ in 0..MAX_LOG + 5 {
            t.packet(&json!({"cmd": "PrintJSON", "type": "Join", "data": [{"text": "x"}]}));
        }
        assert_eq!(shared.with(|s| s.log.len()), MAX_LOG);
        for i in 0..3 {
            t.packet(&death("Pal", "", 100.0 + i as f64));
        }
        assert_eq!(shared.with(|s| s.log.len()), MAX_LOG);
        // an empty world needs no scouting
        let t3 = Tracker::new(Shared::new(Status::Connecting), tmp.path().join("dp"));
        assert!(t3.scout_request().is_none());
    }
