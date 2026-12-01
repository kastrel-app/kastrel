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

    /// A server that answers in less common ways: an unknown data package, refused scouts,
    /// text that is no JSON, and storage updates the game did or did not ask for.
    fn odd_server() -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                std::thread::spawn(move || {
                    let Ok(mut ws) = tungstenite::accept(stream) else { return };
                    let room = json!([{"cmd": "RoomInfo", "games": ["Odd Game"], "seed_name": "odd", "datapackage_checksums": {"Odd Game": "odd1"}}]);
                    ws.send(Message::text(room.to_string())).unwrap();
                    while let Ok(msg) = ws.read() {
                        let Message::Text(t) = msg else { continue };
                        let Ok(packets) = serde_json::from_str::<Vec<Value>>(t.as_str()) else { continue };
                        let mut out: Vec<Message> = vec![];
                        for p in packets {
                            match cmd(&p) {
                                "GetDataPackage" => out.push(Message::text(json!([{"cmd": "DataPackage", "data": {"games": {"Odd Game": {"checksum": "odd1", "item_name_to_id": {"Odd Item": 1}, "location_name_to_id": {"Odd Place": 5}}}}}]).to_string())),
                                "Connect" => {
                                    out.push(Message::text(json!([{"cmd": "Connected", "team": 0, "slot": 1, "players": [{"slot": 1, "name": "Me", "alias": ""}], "slot_info": {"1": {"game": "Odd Game"}}, "checked_locations": [], "missing_locations": [5]}]).to_string()));
                                    out.push(Message::text("this is not JSON"));
                                }
                                "LocationScouts" => out.push(Message::text(json!([{"cmd": "InvalidPacket", "type": "arguments", "original_cmd": "LocationScouts"}]).to_string())),
                                "Get" => {
                                    let mut answer = json!({"cmd": "Retrieved", "keys": {"_read_hints_0_1": []}});
                                    for (k, v) in p.as_object().unwrap() {
                                        if k != "cmd" && k != "keys" {
                                            answer[k] = v.clone();
                                        }
                                    }
                                    out.push(Message::text(json!([answer]).to_string()));
                                }
                                // a storage change: once for a key only Kastrel asked for, once together with other news
                                "SetNotify" if p["keys"].as_array().unwrap().iter().any(|k| k == "_read_client_status_0_1") => {
                                    out.push(Message::text(json!([{"cmd": "SetReply", "key": "_read_client_status_0_1", "value": 20}]).to_string()));
                                    out.push(Message::text(json!([{"cmd": "SetReply", "key": "_read_client_status_0_1", "value": 30}, {"cmd": "Bounced", "data": {}}]).to_string()));
                                }
                                "Ping" => out.push(Message::text(json!([{"cmd": "Pong"}]).to_string())),
                                _ => {}
                            }
                        }
                        for m in out {
                            if ws.send(m).is_err() {
                                return;
                            }
                        }
                    }
                });
            }
        });
        port
    }

    #[test]
    fn odd_answers_are_sorted_out() {
        let server_port = odd_server();
        let tmp = tempfile::tempdir().unwrap();
        let target = Target { host: "127.0.0.1".into(), port: server_port, slot: "Me".into(), password: String::new() };
        let proxy = Proxy::start(target, 0, tmp.path().to_path_buf()).unwrap();
        let feed = proxy.feed();
        let watcher = proxy.watcher();
        let w = watcher.watch();
        drop(w);
        let mut game = game_client(proxy.port);
        assert_eq!(next(&mut game)[0]["cmd"], "RoomInfo");
        // things the game sends that are no packets go on as they are
        game.send(Message::text("not json either")).unwrap();
        game.send(Message::Binary(vec![1, 2, 3].into())).unwrap();
        game.send(Message::text(json!([{"cmd": "Connect", "name": "x", "password": "", "game": "Odd Game"}]).to_string())).unwrap();
        assert_eq!(next(&mut game)[0]["cmd"], "Connected");
        // text that is no JSON reaches the game untouched
        let raw = loop {
            if let Message::Text(t) = game.read().unwrap() {
                break t.to_string();
            }
        };
        assert_eq!(raw, "this is not JSON");
        // the refused scout of Kastrel's and its own storage answers stay with Kastrel; the
        // second storage message reaches the game without the part only Kastrel wanted
        let rest = next(&mut game);
        assert_eq!(rest.iter().map(|p| p["cmd"].as_str().unwrap()).collect::<Vec<_>>(), vec!["Bounced"], "{rest:?}");
        let st = wait_until(&feed, "odd names", |st| st.status == Status::Connected && st.game == "Odd Game" && st.players.first().is_some_and(|p| p.status == 30));
        assert_eq!(st.item_names, vec!["Odd Item"]);
        // the game subscribes the key itself: now its changes are the game's too
        game.send(Message::text(json!([{"cmd": "SetNotify", "keys": ["_read_client_status_0_1"]}]).to_string())).unwrap();
        let mine = next(&mut game);
        assert_eq!(mine[0]["cmd"], "SetReply");
        // a scout of the game's own that is refused reaches the game
        game.send(Message::text(json!([{"cmd": "LocationScouts", "locations": [999]}]).to_string())).unwrap();
        let refused = loop {
            let v = next(&mut game);
            if v[0]["cmd"] == "InvalidPacket" {
                break v;
            }
        };
        assert_eq!(refused[0]["original_cmd"], "LocationScouts");
        game.close(None).unwrap();
        drop(game);
        wait_until(&feed, "waiting again", |st| st.status == Status::Waiting);
    }

    #[test]
    fn unreachable_server_lets_the_game_go() {
        let tmp = tempfile::tempdir().unwrap();
        let target = Target { host: "127.0.0.1".into(), port: crate::tests::closed_port(), slot: "Me".into(), password: String::new() };
        let proxy = Proxy::start(target, 0, tmp.path().to_path_buf()).unwrap();
        let mut game = game_client(proxy.port);
        // the proxy cannot reach the room and hangs up
        let end = loop {
            match game.read() {
                Ok(Message::Close(_)) | Err(_) => break true,
                Ok(_) => {}
            }
        };
        assert!(end);
        wait_until(&proxy.feed(), "waiting", |st| matches!(st.status, Status::Reconnecting(_) | Status::Waiting));
    }
