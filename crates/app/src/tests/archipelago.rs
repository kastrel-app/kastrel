//! The Archipelago side of the main window: checking a room, the profile's dialog, saving
//! (with the mods that go along), the proxy, the companion window, the overlay key and the
//! note after the start, and recording a key combination.
use super::{error_text, run_check, run_check_with, ApCheck, CheckOutcome, ShareOptions};
use crate::tests::ap_fakes::room;
// the overlay's stand-ins (the overlay exists on Windows only)
#[cfg(windows)]
use crate::tests::ap_fakes::{calls, desktop, fake_desktop, Desktop, GAME, OTHER};
use crate::tests::crawl::controls;
use crate::tests::harness::{dialog_open, fixture, mod_entry, open, pump, pump_window, settle, Fixture};
use crate::workspace::{RunningGame, Workspace};
use gpui::{TestAppContext, VisualTestContext};
use gpui_kit::{px, size, Entity, Modifiers, Pixels, Point};
#[cfg(windows)]
use gpui_kit::Keystroke;
use kastrel_core::archipelago::client::RoomLink;
use kastrel_core::archipelago::connect::{Companion as ConnectCompanion, Entry, Index, Package};
use kastrel_core::archipelago::{self as ap, ApProfile, CompanionForm, Role};
use kastrel_core::settings::Level;
use kastrel_core::Error;
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------- helpers

fn complete(port: u16) -> ApProfile {
    ApProfile { enabled: true, host: "127.0.0.1".into(), port, slot: "Justin".into(), password: String::new(), ..Default::default() }
}

/// Run `f` on the workspace and draw.
fn with<R>(vcx: &mut VisualTestContext, ws: &Entity<Workspace>, f: impl FnOnce(&mut Workspace, &mut gpui_kit::Window, &mut gpui_kit::Context<Workspace>) -> R) -> R {
    let out = vcx.update(|window, cx| ws.update(cx, |w, cx| f(w, window, cx)));
    settle(vcx);
    out
}

/// Open the profile's Archipelago dialog.
fn dialog(vcx: &mut VisualTestContext, ws: &Entity<Workspace>) {
    let w = ws.clone();
    vcx.update(|window, cx| crate::archipelago::dialog(w, window, cx));
    assert!(pump_window(vcx, dialog_open), "the dialog did not open");
    settle(vcx);
}

/// Where the control whose key holds `id` is, if it is shown.
fn find(vcx: &mut VisualTestContext, id: &str) -> Option<Point<Pixels>> {
    controls(vcx).into_iter().find(|(k, _)| k.contains(id)).map(|(_, at)| at)
}

/// Whether the window's last frame painted `text` where it can be seen.
fn shows(vcx: &mut VisualTestContext, text: &str) -> bool {
    vcx.update(|window, _| gpui_kit::base::test_support::texts(window).iter().any(|t| t.visible() && t.text() == text))
}

/// Close every open dialog: the profile's, and the errors a save without Thunderstore brings up.
fn close(vcx: &mut VisualTestContext) {
    vcx.update(|window, cx| gpui_kit::component::WindowExt::close_all_dialogs(window, cx));
    settle(vcx);
    assert!(!vcx.update(dialog_open), "a dialog stayed open");
}

fn click(vcx: &mut VisualTestContext, at: Point<Pixels>) {
    vcx.simulate_click(at, Modifiers::default());
    settle(vcx);
    settle(vcx);
}

fn click_id(vcx: &mut VisualTestContext, id: &str) -> bool {
    match find(vcx, id) {
        Some(at) => {
            click(vcx, at);
            true
        }
        None => false,
    }
}

/// The text inputs of the dialog, top to bottom: server, slot (while it is typed), password.
fn inputs(vcx: &mut VisualTestContext) -> Vec<Point<Pixels>> {
    controls(vcx).into_iter().filter(|(k, _)| k.contains("ap-dialog-scroll") && k.contains("input-state")).map(|(_, at)| at).collect()
}

fn type_into(vcx: &mut VisualTestContext, at: Point<Pixels>, text: &str) {
    click(vcx, at);
    vcx.simulate_keystrokes("secondary-a backspace");
    vcx.simulate_input(text);
    settle(vcx);
}

fn big(vcx: &mut VisualTestContext) {
    vcx.simulate_resize(size(px(1200.), px(1600.)));
    settle(vcx);
}

/// The Archipelago Connect index the tests use: one entry, for Brotato, which no other test
/// plays (the index is the whole process's).
fn brotato_index() -> String {
    let eco = kastrel_core::ecosystem::Ecosystem::bundled();
    let id = eco.games.iter().find(|g| g.settings_identifier == "Brotato").expect("Brotato in the ecosystem").identifier.clone();
    let ours = Package { name: "Kastrel-BrotatoConnect".into(), version: "1.0.0".into(), url: "https://example.invalid/BrotatoConnect.zip".into(), sha256: OURS_SHA256.into(), mod_version: "1.0.0".into() };
    let entry = Entry {
        archipelago_game: "Brotato".into(),
        mod_name: "AP-Brotato".into(),
        host_only: true,
        // untested changes nothing but a note, so every test can share it
        untested: true,
        mod_version: "1.0.0".into(),
        companions: vec![ConnectCompanion::Thunderstore { package: "Owner-Helper".into() }, ConnectCompanion::Kastrel(ours)],
    };
    Index::set_current(Index { format: 1, games: [(id.clone(), entry)].into_iter().collect() });
    id
}

fn with_deps(owner: &str, name: &str, deps: &[&str]) -> String {
    let list: String = deps.iter().map(|d| format!("  - {d}\n")).collect();
    mod_entry(owner, name, (1, 0, 0), true).replace("  dependencies: []\n", &format!("  dependencies:\n{list}"))
}

/// Our connect companion as the release has it (already downloaded: no internet in tests; it
/// is no real zip, so its import fails), and its checksum.
const OURS: &[u8] = b"not a zip";
const OURS_SHA256: &str = "a3989126344744ef800dbc88bf7e744853f3f2eac75c9ab3301f4e845ef22078";

/// The app folder of [`fixture`], playing Brotato: its Archipelago mod (which needs `Owner-Lib`)
/// is installed with our connect companion in an old version; `Owner-Helper`, the other
/// companion, is missing.
fn brotato() -> Fixture {
    brotato_index();
    let old_ours = mod_entry("Kastrel", "BrotatoConnect", (0, 9, 0), true);
    let f = other_game("Brotato", [with_deps("AP", "Brotato", &["Owner-Lib-1.0.0"]), mod_entry("Owner", "Lib", (1, 0, 0), true), old_ours].concat(), &[("AP", "Brotato"), ("Owner", "Lib"), ("Owner", "Helper")]);
    let packages = kastrel_core::paths::Paths::new(f.data(), f.app_dir()).archipelago_connect().join("packages");
    std::fs::create_dir_all(&packages).unwrap();
    std::fs::write(packages.join("Kastrel-BrotatoConnect-1.0.0.zip"), OURS).unwrap();
    f
}

/// The app folder of [`fixture`], playing the game `sid` (its settings name) with `mods` in its
/// `Default` profile and `packages` on its Thunderstore list.
fn other_game(sid: &str, mods: String, packages: &[(&str, &str)]) -> Fixture {
    let f = fixture();
    let app = f.app_dir();
    let mut s = kastrel_core::settings::GlobalSettings::load(&app);
    s.manual_games.push(sid.into());
    s.last_selected_game = Some(sid.into());
    s.save(&app).unwrap();
    let paths = kastrel_core::paths::Paths::new(f.data(), app);
    let game_dir = f.dir.path().join("games").join(sid);
    std::fs::create_dir_all(&game_dir).unwrap();
    let mut gs = kastrel_core::settings::GameSettings::default();
    gs.game_directory = Some(game_dir.to_string_lossy().into_owned());
    gs.last_selected_platform = Some("steam".into());
    gs.save(&paths, sid).unwrap();
    std::fs::write(other_profile(&f, sid).join("mods.yml"), mods).unwrap();
    let version = |owner: &str, name: &str| serde_json::json!({"name": name, "full_name": format!("{owner}-{name}-1.0.0"), "description": "", "icon": "", "version_number": "1.0.0", "dependencies": [], "downloads": 1, "date_created": "2024-05-01T10:00:00Z", "website_url": "", "is_active": true, "file_size": 1});
    let package = |owner: &str, name: &str| serde_json::json!({"name": name, "full_name": format!("{owner}-{name}"), "owner": owner, "package_url": "", "date_created": "2024-01-01T10:00:00Z", "date_updated": "2024-06-01T10:00:00Z", "rating_score": 1, "categories": [], "versions": [version(owner, name)]});
    let list: Vec<serde_json::Value> = packages.iter().map(|(o, n)| package(o, n)).collect();
    let db = paths.package_db_dir();
    std::fs::create_dir_all(&db).unwrap();
    std::fs::write(db.join(format!("{sid}.json")), serde_json::Value::Array(list).to_string()).unwrap();
    std::fs::write(db.join(format!("{sid}.meta.json")), serde_json::json!({"hash": "test", "date_updated": "2024-06-01T10:00:00Z"}).to_string()).unwrap();
    f
}

/// The `Default` profile of the game `sid` in `f`.
fn other_profile(f: &Fixture, sid: &str) -> std::path::PathBuf {
    let eco = kastrel_core::ecosystem::Ecosystem::bundled();
    let folder = eco.games.iter().find(|g| g.settings_identifier == sid).expect("in the ecosystem").internal_folder_name.clone();
    let dir = f.data().join(folder).join("profiles").join("Default");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn fake_room(_: &str) -> Result<RoomLink, Error> {
    Ok(RoomLink { host: "127.0.0.1".into(), port: ROOM_PORT.with(|p| p.get()), players: vec![("Justin".into(), "Lethal Company".into()), ("Mag".into(), "Hollow Knight".into())] })
}

thread_local! {
    static ROOM_PORT: std::cell::Cell<u16> = const { std::cell::Cell::new(0) };
}

// ---------------------------------------------------------------------------- checks

#[test]
fn a_check_tells_what_it_found() {
    kastrel_core::sandbox::enable();
    let r = room(vec![], vec![]);
    // an address: reachable, and with a slot name the login and the players
    let o = run_check(&format!("127.0.0.1:{}", r.port), "", "").unwrap();
    assert!(o.password_required && !o.logged_in && o.players.is_empty() && !o.from_link);
    let o = run_check(&format!("127.0.0.1:{}", r.port), " Justin ", "").unwrap();
    assert!(o.logged_in);
    assert_eq!(o.players, vec![("Justin".to_string(), "Lethal Company".to_string()), ("Mag".to_string(), "Hollow Knight".to_string())]);
    assert_eq!(run_check(&format!("127.0.0.1:{}", r.port), "Nobody", "").unwrap_err().title, "Unknown slot name");
    assert_eq!(run_check("127.0.0.1", "Justin", "").unwrap_err().title, "Invalid address");
    assert_eq!(run_check("", "Justin", "").unwrap_err().title, "Invalid address");
    // a room link: the page says where the room runs and who plays
    let link = "https://archipelago.gg/room/abc";
    assert_eq!(run_check(link, "", "").unwrap_err().title, "Could not read the room page", "no internet in the sandbox");
    ROOM_PORT.with(|p| p.set(0));
    assert_eq!(run_check_with(link, "", "", fake_room).unwrap_err().title, "The room is not running");
    ROOM_PORT.with(|p| p.set(r.port));
    let o = run_check_with(link, "", "", fake_room).unwrap();
    assert!(o.from_link && o.password_required && o.players.len() == 2 && o.port == r.port);

    // what the player reads
    let e = |title: &str| Error::new(title, "details");
    // (the app's language is the whole process's: compare with the translation itself)
    use crate::i18n::tr;
    for (title, want) in [
        ("Unknown slot name", tr("No player with this name exists in this multiworld. The name must match the player yaml exactly.")),
        ("Wrong password", tr("The server did not accept the password.")),
        ("Invalid address", tr("Enter the server as host:port, for example archipelago.gg:38281, or paste the room link.")),
        ("The room is not running", tr("The room is not running. Open the room page in the browser once to start it.")),
        ("Could not reach the Archipelago server", "(details)"),
        ("Something else", "Something else: details"),
    ] {
        assert!(error_text(&e(title)).contains(want), "{title}: {}", error_text(&e(title)));
    }
    let s = ShareOptions::default();
    assert!(s.include && s.password && s.role == Role::Join);
}

#[gpui::test]
fn a_check_waits_until_typing_pauses_and_keeps_the_players(cx: &mut TestAppContext) {
    let r = room(vec![], vec![]);
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    let address = format!("127.0.0.1:{}", r.port);
    // not yet: typing goes on
    with(&mut vcx, &ws, |w, _, _| {
        w.ap_autocheck = Some((Instant::now(), address.clone(), "Justin".into(), String::new()));
        w.poll_ap_autocheck();
        assert!(!w.ap_check.running && w.ap_autocheck.is_some());
        w.ap_autocheck = Some((Instant::now() - Duration::from_secs(2), address.clone(), "Justin".into(), String::new()));
    });
    assert!(pump(&mut vcx, &ws, |w| w.ap_check.outcome.is_some() && !w.ap_check.running));
    let players = with(&mut vcx, &ws, |w, _, _| w.ap_check.outcome.clone().unwrap().unwrap().players);
    assert_eq!(players.len(), 2);
    // a look without a slot name keeps the players the last one found
    with(&mut vcx, &ws, |w, _, _| w.check_archipelago(address.clone(), String::new(), String::new()));
    assert!(pump(&mut vcx, &ws, |w| !w.ap_check.running));
    let o: CheckOutcome = with(&mut vcx, &ws, |w, _, _| w.ap_check.outcome.clone().unwrap().unwrap());
    assert!(!o.logged_in && o.players.len() == 2);
    // a failed one replaces them
    with(&mut vcx, &ws, |w, _, _| w.on_ap_checked(Err(Error::new("Wrong password", "no"))));
    with(&mut vcx, &ws, |w, _, _| assert!(matches!(&w.ap_check.outcome, Some(Err(e)) if e.title == "Wrong password")));
    let _ = ApCheck::default();
}

// ---------------------------------------------------------------------------- the dialog

#[gpui::test]
fn the_dialog_sets_up_a_lethal_company_profile(cx: &mut TestAppContext) {
    let r = room(vec![], vec![]);
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    big(&mut vcx);
    dialog(&mut vcx, &ws);
    // switched on
    assert!(click_id(&mut vcx, "\"ap-on\""), "the switch");
    let fields = inputs(&mut vcx);
    assert!(fields.len() >= 3, "{fields:?}");
    type_into(&mut vcx, fields[0], &format!("127.0.0.1:{}", r.port));
    type_into(&mut vcx, fields[1], "Justin");
    // the look at the room starts once typing pauses
    assert!(with(&mut vcx, &ws, |w, _, _| w.ap_autocheck.is_some()));
    assert!(click_id(&mut vcx, "\"ap-check\""), "check");
    assert!(pump(&mut vcx, &ws, |w| !w.ap_check.running && w.ap_check.outcome.is_some()));
    settle(&mut vcx);
    with(&mut vcx, &ws, |w, _, _| assert!(matches!(&w.ap_check.outcome, Some(Ok(o)) if o.logged_in), "{:?}", w.ap_check.outcome));
    // the slot is now picked from the list
    assert!(click_id(&mut vcx, "\"ap-slot\""), "the slot list");
    assert!(click_id(&mut vcx, "MenuItemElement\")/Integer(1)|"), "Mag in the list");
    // and saved
    assert!(click_id(&mut vcx, "\"ap-save\""), "save");
    let ap = with(&mut vcx, &ws, |w, _, _| w.ap.clone());
    assert!(ap.enabled && ap.slot == "Mag" && ap.port == r.port && ap.known_slots.len() == 2, "{ap:?}");
    assert_eq!(ap::load(&f.profile_dir("Default")), ap);
    // the game connects through Kastrel's proxy
    assert!(with(&mut vcx, &ws, |w, _, _| w.proxy.as_ref().map(|p| p.port)) == Some(ap.proxy_port) && ap.proxy_port != 0);
    assert!(with(&mut vcx, &ws, |w, _, _| w.ap_bridge_active()));
    assert!(with(&mut vcx, &ws, |w, _, _| w.ap_share_for_export()).is_some());
}

#[gpui::test]
fn the_dialog_shows_what_it_knows(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    big(&mut vcx);
    // joining a friend, with the room's players remembered
    let known = ApProfile { role: Role::Join, auto_connect: false, known_slots: vec![("Justin".into(), "Lethal Company".into()), ("Mag".into(), "Hollow Knight".into())], ..complete(38281) };
    with(&mut vcx, &ws, |w, _, cx| w.save_ap(known.clone(), cx));
    dialog(&mut vcx, &ws);
    // typing a name of one's own instead
    assert!(click_id(&mut vcx, "\"ap-slot\""));
    assert!(click_id(&mut vcx, "MenuItemElement\")/Integer(3)|"), "type another name");
    // hosting: the game connects, by hand with these values
    let before = with(&mut vcx, &ws, |w, _, _| w.ap.role);
    assert_eq!(before, Role::Join);
    assert!(click_id(&mut vcx, "\"ap-join\""));
    assert!(find(&mut vcx, "ap-copy").is_none(), "joining, there is nothing to type in the game");
    assert!(click_id(&mut vcx, "\"ap-host\""));
    assert!(find(&mut vcx, "ap-copy").is_some(), "hosting by hand shows the values to type");
    assert!(click_id(&mut vcx, "ap-copy"));
    // connect automatically after all
    assert!(click_id(&mut vcx, "\"ap-auto\""));
    assert!(click_id(&mut vcx, "\"ap-open\""), "save and open the companion");
    let (ap, companion) = with(&mut vcx, &ws, |w, _, _| (w.ap.clone(), w.companion.is_some()));
    assert!(ap.role == Role::Host && ap.auto_connect && companion, "{ap:?}");
    // the open companion is replaced by a new one
    with(&mut vcx, &ws, |w, _, cx| w.open_companion(cx));
    assert!(with(&mut vcx, &ws, |w, _, _| w.companion.is_some()));

    // switched off, the dialog has nothing more to show; cancel keeps it all
    dialog(&mut vcx, &ws);
    assert!(click_id(&mut vcx, "\"ap-on\""));
    assert!(click_id(&mut vcx, "\"ap-cancel\""));
    assert!(with(&mut vcx, &ws, |w, _, _| w.ap.enabled));
}

#[gpui::test]
fn the_dialog_reads_the_check_results(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    big(&mut vcx);
    dialog(&mut vcx, &ws);
    assert!(click_id(&mut vcx, "\"ap-on\""));
    let outcome = |players: usize, password: bool, logged_in: bool, from_link: bool| CheckOutcome {
        host: "127.0.0.1".into(),
        port: 38281,
        players: [("Justin", "Lethal Company"), ("Mag", "Hollow Knight")].iter().take(players).map(|(a, b)| (a.to_string(), b.to_string())).collect(),
        password_required: password,
        logged_in,
        from_link,
    };
    let fields = inputs(&mut vcx);
    type_into(&mut vcx, fields[0], "https://archipelago.gg/room/abc");
    for r in [
        Ok(outcome(0, true, false, false)),
        Ok(outcome(0, false, false, false)),
        Ok(outcome(2, false, false, false)),
        Err(Error::new("Invalid address", "x")),
        // a checked room link turns into its address
        Ok(outcome(2, false, false, true)),
    ] {
        with(&mut vcx, &ws, |w, _, _| w.on_ap_checked(r));
        settle(&mut vcx);
    }
    with(&mut vcx, &ws, |w, _, _| w.ap_check.running = true);
    settle(&mut vcx);
    with(&mut vcx, &ws, |w, _, _| w.ap_check.running = false);
    // a slot that is not in the list: typed
    let fields = inputs(&mut vcx);
    type_into(&mut vcx, fields[0], "host:notaport");
    assert!(find(&mut vcx, "\"ap-save\"").is_none(), "an unusable address cannot be saved");
    // an empty address is
    let fields = inputs(&mut vcx);
    type_into(&mut vcx, fields[0], "");
    assert!(click_id(&mut vcx, "\"ap-save\""));
    assert!(with(&mut vcx, &ws, |w, _, _| w.ap.enabled && !w.ap.has_server()));
}

// ---------------------------------------------------------------------------- saving

#[gpui::test]
fn an_archipelago_profile_brings_its_mods_along(cx: &mut TestAppContext) {
    let f = brotato();
    let (ws, mut vcx) = open(&f, cx);
    assert!(with(&mut vcx, &ws, |w, _, _| w.game.as_ref().map(|g| g.settings_identifier.clone())) == Some("Brotato".into()));
    with(&mut vcx, &ws, |w, _, _| {
        assert_eq!(w.ap_mod_name().as_deref(), Some("AP-Brotato"));
        assert!(w.ap_mod_missing().is_none());
        assert!(w.ap_locked_mods().is_empty(), "not an Archipelago profile yet");
        assert!(!w.ap_bridge_active());
    });
    // switched on: the missing companion from Thunderstore, ours from the Connect release
    with(&mut vcx, &ws, |w, _, cx| w.save_ap(complete(38281), cx));
    with(&mut vcx, &ws, |w, _, cx| {
        let locked = w.ap_locked_mods();
        assert!(locked.contains("AP-Brotato") && locked.contains("Owner-Lib") && locked.contains("Kastrel-BrotatoConnect"), "{locked:?}");
        assert!(w.ap_installing.contains("Kastrel-BrotatoConnect"));
        assert!(w.jobs.iter().any(|j| j.title.contains("Helper")), "{:?}", w.jobs.iter().map(|j| j.title.clone()).collect::<Vec<_>>());
        // not twice while it is on its way
        let jobs = w.jobs.len();
        w.ensure_ap_companions(cx);
        assert_eq!(w.jobs.len(), jobs);
    });
    // ours comes from the release (here: already downloaded, and broken, so it is not installed)
    std::thread::sleep(Duration::from_millis(300));
    settle(&mut vcx);
    dialog(&mut vcx, &ws);
    assert!(click_id(&mut vcx, "\"ap-cancel\""));
    // switched off: ours goes with it
    with(&mut vcx, &ws, |w, _, cx| w.save_ap(ApProfile { enabled: false, ..complete(38281) }, cx));
    with(&mut vcx, &ws, |w, _, cx| {
        assert!(!w.mods.iter().any(|m| m.name == "Kastrel-BrotatoConnect"));
        assert!(w.ap_locked_mods().is_empty());
        w.ensure_ap_companions(cx);
    });
}

#[gpui::test]
fn the_archipelago_mod_is_installed_with_the_profile(cx: &mut TestAppContext) {
    let f = brotato();
    std::fs::write(other_profile(&f, "Brotato").join("mods.yml"), mod_entry("Owner", "Lib", (1, 0, 0), true)).unwrap();
    let (ws, mut vcx) = open(&f, cx);
    assert_eq!(with(&mut vcx, &ws, |w, _, _| w.ap_mod_missing()).as_deref(), Some("AP-Brotato"));
    big(&mut vcx);
    dialog(&mut vcx, &ws);
    assert!(click_id(&mut vcx, "\"ap-on\""));
    assert!(click_id(&mut vcx, "\"ap-save\""));
    with(&mut vcx, &ws, |w, _, cx| {
        assert!(w.jobs.iter().any(|j| j.title.contains("Brotato")));
        let jobs = w.jobs.len();
        // saving again while it installs queues nothing new
        w.save_ap(complete(38281), cx);
        assert!(w.jobs.iter().filter(|j| j.title.contains("Brotato")).count() == 1, "{jobs}");
    });
}

#[gpui::test]
fn an_untested_game_gets_a_note(cx: &mut TestAppContext) {
    use crate::archipelago::untested_note;
    // the decision: only an entry marked untested has the note
    let tested = Entry { archipelago_game: "Brotato".into(), mod_name: "AP-Brotato".into(), ..Default::default() };
    let untested = Entry { untested: true, ..tested.clone() };
    assert!(untested_note(Some(&untested)).is_some_and(|n| n.contains("not been tried") && !n.contains('—') && !n.contains(" - ")));
    assert!(untested_note(Some(&tested)).is_none());
    assert!(untested_note(None).is_none());
    // Brotato's entry is untested: the dialog shows the note under automatic connecting
    let f = brotato();
    let (ws, mut vcx) = open(&f, cx);
    assert!(with(&mut vcx, &ws, |w, _, _| w.ap_untested_note()).is_some());
    let desc = with(&mut vcx, &ws, |w, _, _| w.ap_room_desc());
    assert!(desc.starts_with("This profile does not play") && desc.ends_with("connect in the game as usual."), "{desc}");
    let note = untested_note(Some(&untested)).unwrap();
    big(&mut vcx);
    // without automatic connecting there is nothing to warn about
    with(&mut vcx, &ws, |w, _, cx| w.save_ap(ApProfile { auto_connect: false, ..complete(38281) }, cx));
    dialog(&mut vcx, &ws);
    assert!(find(&mut vcx, "\"ap-auto\"").is_some(), "automatic connecting is offered as for any game");
    assert!(!shows(&mut vcx, note), "no note while it is switched off");
    close(&mut vcx);
    // with it, the note stands under the checkbox (the dialog closed above slides out
    // meanwhile; it never showed the note)
    with(&mut vcx, &ws, |w, _, cx| w.save_ap(complete(38281), cx));
    dialog(&mut vcx, &ws);
    assert!(find(&mut vcx, "\"ap-auto\"").is_some() && shows(&mut vcx, note), "the dialog shows the note");
    close(&mut vcx);
    // the settings row says it too
    let desc = with(&mut vcx, &ws, |w, _, _| w.ap_room_desc());
    assert!(desc.contains("\"Justin\". ") && desc.ends_with(untested_note(Some(&untested)).unwrap()), "{desc}");
    // no game, so no entry: no note
    with(&mut vcx, &ws, |w, _, _| {
        w.game = None;
        assert!(w.ap_entry().is_none() && w.ap_untested_note().is_none());
    });
}

// ---------------------------------------------------------------------------- proxy and companion

#[gpui::test]
fn the_proxy_follows_the_profile(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    // nothing to connect: no companion either
    with(&mut vcx, &ws, |w, _, cx| {
        w.open_companion(cx);
        assert!(w.companion.is_none() && w.proxy.is_none());
    });
    // a profile's fixed port that something else took: a new one
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    with(&mut vcx, &ws, |w, _, cx| w.save_ap(ApProfile { proxy_port: port, ..complete(38281) }, cx));
    let first = with(&mut vcx, &ws, |w, _, _| w.proxy.as_ref().unwrap().port);
    assert_ne!(first, port);
    assert_eq!(with(&mut vcx, &ws, |w, _, _| w.ap.proxy_port), first);
    // the same settings: the same proxy
    with(&mut vcx, &ws, |w, _, _| w.ensure_proxy());
    assert_eq!(with(&mut vcx, &ws, |w, _, _| w.proxy.as_ref().unwrap().port), first);
    // while the game runs, it keeps its proxy
    with(&mut vcx, &ws, |w, _, cx| {
        w.running = Some(running(w));
        w.save_ap(ApProfile { slot: "Mag".into(), ..w.ap.clone() }, cx);
        assert_eq!(w.proxy.as_ref().unwrap().target.slot, "Justin");
        w.running = None;
        w.ensure_proxy();
        assert_eq!(w.proxy.as_ref().unwrap().target.slot, "Mag");
        // joining a friend: the same proxy, only the game is not pointed at it any more
        let (own, feed) = (w.ap.proxy_port, w.proxy.as_ref().unwrap().feed());
        assert!(w.ap_bridge_active(), "hosting: the game is told where to connect");
        w.save_ap(ApProfile { role: Role::Join, ..w.ap.clone() }, cx);
        let p = w.proxy.as_ref().unwrap();
        assert!(p.feed().same_as(&feed) && p.port == own && w.ap.proxy_port == own);
        assert!(!w.ap_bridge_active(), "joining: the game stays out of it");
        // the game starts: Kastrel stays logged in until it closes
        assert!(w.ap_watch_while_playing().is_some());
        // hosting again: still the same proxy, and the game is pointed at it
        w.save_ap(ApProfile { role: Role::Host, ..w.ap.clone() }, cx);
        assert!(w.proxy.as_ref().unwrap().feed().same_as(&feed));
        assert!(w.ap_bridge_active());
    });
    // no game: nothing to do
    with(&mut vcx, &ws, |w, _, _| {
        w.game = None;
        w.load_ap();
        assert!(!w.ap.enabled && w.ap_recipe().is_none() && w.ap_entry().is_none() && w.ap_mod_name().is_none() && !w.ap_bridge_active());
        assert!(w.ap_locked_mods().is_empty());
    });
    drop(taken);
}

fn running(w: &Workspace) -> RunningGame {
    RunningGame {
        game: w.game.clone().unwrap(),
        started: Instant::now(),
        seen: true,
        hidden: false,
        last_check: Instant::now(),
        hinted: false,
        profile: w.profile.clone(),
        profile_dir: w.profile_dir(),
        played: Duration::ZERO,
        last_alive: None,
        _ap_watch: None,
    }
}

// ---------------------------------------------------------------------------- overlay

// the overlay and its key exist on Windows only (archipelago::OVERLAY_AVAILABLE)
#[cfg(windows)]
#[gpui::test]
fn the_overlay_key_calls_up_the_overlay_of_the_room(cx: &mut TestAppContext) {
    fake_desktop(Desktop::default());
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    // nothing happens without an Archipelago profile
    with(&mut vcx, &ws, |w, _, cx| {
        w.overlay_key_pressed(cx);
        assert!(w.overlay.is_none());
        assert!(w.overlay_start_hint(&[4242], cx));
    });
    with(&mut vcx, &ws, |w, _, cx| w.save_ap(complete(38281), cx));
    assert!(with(&mut vcx, &ws, |w, _, _| w.overlay_key.is_some()), "the key is taken for an overlay profile");
    calls();
    with(&mut vcx, &ws, |w, _, cx| w.overlay_key_pressed(cx));
    assert!(with(&mut vcx, &ws, |w, _, _| w.overlay.is_some()));
    assert!(calls().contains(&"activate a0".to_string()));
    let first = with(&mut vcx, &ws, |w, _, _| w.overlay.as_ref().unwrap().1.clone());
    // the same room: the same overlay
    with(&mut vcx, &ws, |w, _, cx| w.overlay_key_pressed(cx));
    assert!(with(&mut vcx, &ws, |w, _, _| w.overlay.as_ref().unwrap().1 == first));
    // its settings are kept
    // (the second press put it away again; a third brings it back)
    with(&mut vcx, &ws, |w, _, cx| w.overlay_key_pressed(cx));
    with(&mut vcx, &ws, |w, _, _| w.settings.overlay.opacity = 0.5);
    vcx.update(|_, cx| first.update(cx, |c, cx| c.overlay_dismiss(cx)));
    settle(&mut vcx);
    let kept = with(&mut vcx, &ws, |w, _, _| w.settings.overlay.opacity);
    assert_eq!(kept, kastrel_core::settings::OverlaySettings::default().opacity, "the overlay's own settings");
    assert_eq!(kastrel_core::settings::GlobalSettings::load(&f.app_dir()).overlay.opacity, kept);
    // another room: a new overlay
    with(&mut vcx, &ws, |w, _, cx| w.save_ap(ApProfile { slot: "Mag".into(), ..w.ap.clone() }, cx));
    with(&mut vcx, &ws, |w, _, cx| w.overlay_key_pressed(cx));
    assert!(with(&mut vcx, &ws, |w, _, _| w.overlay.as_ref().unwrap().1 != first));
    // while the game runs, the key goes with its window only
    with(&mut vcx, &ws, |w, _, cx| {
        w.running = Some(running(w));
        w.overlay_key_pressed(cx);
    });

    // after the start: the note once the game's window is in front
    with(&mut vcx, &ws, |w, _, cx| {
        desktop(|d| d.main_window = None);
        assert!(!w.overlay_start_hint(&[4242], cx), "no window yet");
        desktop(|d| {
            d.main_window = Some(GAME);
            d.front = Some(OTHER);
        });
        assert!(!w.overlay_start_hint(&[4242], cx), "the player looks elsewhere");
        desktop(|d| d.front = Some(GAME));
        assert!(w.overlay_start_hint(&[4242], cx));
    });
    // the key changed in the settings: taken, and shown on the overlay
    with(&mut vcx, &ws, |w, _, cx| {
        w.set_overlay_key(Level::App, "Ctrl+F9".into(), cx);
        assert_eq!(w.overlay_hotkey(), "Ctrl+F9");
        w.set_overlay_key(Level::App, "nonsense+".into(), cx);
        assert!(w.overlay_key_error.is_some());
        assert!(w.deathlink_notes());
    });
    // joining a friend: the game does not connect here, the overlay is there all the same
    with(&mut vcx, &ws, |w, _, cx| {
        w.running = None;
        w.save_ap(ApProfile { role: Role::Join, ..w.ap.clone() }, cx);
        assert!(w.proxy.is_some());
    });
    let before = with(&mut vcx, &ws, |w, _, _| w.overlay.as_ref().unwrap().1.clone());
    with(&mut vcx, &ws, |w, _, cx| w.overlay_key_pressed(cx));
    assert!(with(&mut vcx, &ws, |w, _, _| w.overlay.as_ref().is_some_and(|o| o.1 == before)), "the same room, the same overlay");
    with(&mut vcx, &ws, |w, _, cx| {
        w.running = Some(running(w));
        // the overlay took the front when it came up; the player is back in the game
        desktop(|d| d.front = Some(GAME));
        assert!(w.overlay_start_hint(&[4242], cx), "the note about the key");
    });

    // not an overlay profile any more: the key is released, unless the game still runs
    with(&mut vcx, &ws, |w, _, cx| {
        w.set_value(Level::App, kastrel_core::settings::Key::CompanionForm, kastrel_core::settings::Value::Text("window".into()), cx);
        assert_eq!(w.companion_form(), CompanionForm::Window);
        w.register_overlay_key();
        assert!(w.overlay_key.is_some(), "the running game keeps it");
        w.running = None;
        w.register_overlay_key();
        assert!(w.overlay_key.is_none());
    });
}

/// Elsewhere than on Windows there is no overlay: an overlay chosen (say in settings brought
/// from a Windows PC) opens the companion as a window, no key is taken, no error is shown,
/// and the settings offer neither the overlay nor its key.
#[cfg(not(windows))]
#[gpui::test]
fn without_windows_the_companion_is_a_window(cx: &mut TestAppContext) {
    use kastrel_core::settings::{Key, Value};
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    with(&mut vcx, &ws, |w, _, cx| {
        w.set_value(Level::App, Key::CompanionForm, Value::Text("overlay".into()), cx);
        w.save_ap(complete(38281), cx);
        assert_eq!(w.companion_form(), CompanionForm::Window);
        w.register_overlay_key();
        assert!(w.overlay_key.is_none() && w.overlay_key_error.is_none());
    });
    with(&mut vcx, &ws, |w, _, cx| {
        w.open_settings(Level::App, cx);
        w.set.category = crate::pages::settings::Category::Archipelago;
    });
    settle(&mut vcx);
    assert!(!crate::tests::probe::has(&mut vcx, "ovl-key"), "no key to set");
}

// the overlay and its key exist on Windows only (archipelago::OVERLAY_AVAILABLE)
#[cfg(windows)]
#[gpui::test]
fn a_key_combination_is_recorded(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    with(&mut vcx, &ws, |w, _, cx| w.save_ap(complete(38281), cx));
    let key = |k: &'static str, ctrl: bool, shift: bool| {
        let mut s = Keystroke::parse(k).unwrap();
        s.modifiers.control = ctrl;
        s.modifiers.shift = shift;
        s
    };
    with(&mut vcx, &ws, |w, _, cx| {
        // not recording: nothing
        w.overlay_key_typed(&key("a", true, false), cx);
        assert_eq!(w.overlay_hotkey(), "Shift+F2");
        w.overlay_key_recording = Some(Level::App);
        // a plain letter would swallow that key everywhere
        w.overlay_key_typed(&key("a", false, false), cx);
        assert!(w.overlay_key_error.as_deref().is_some_and(|e| e.contains("Ctrl")));
        w.overlay_key_typed(&key("capslock", false, true), cx);
        assert!(w.overlay_key_recording.is_some());
        w.overlay_key_typed(&key("o", true, true), cx);
        assert_eq!(w.overlay_hotkey(), "Ctrl+Shift+O");
        assert!(w.overlay_key_recording.is_none());
        w.overlay_key_recording = Some(Level::App);
        w.overlay_key_typed(&key("f7", false, false), cx);
        assert_eq!(w.overlay_hotkey(), "F7");
        w.overlay_key_recording = Some(Level::App);
        w.overlay_key_typed(&key("escape", false, false), cx);
        assert!(w.overlay_key_recording.is_none());
    });
    // a key another program holds (or one Windows does not know) is said so
    with(&mut vcx, &ws, |w, _, cx| {
        w.set_value(Level::App, kastrel_core::settings::Key::OverlayHotkey, kastrel_core::settings::Value::Text("Shift+Nothing".into()), cx);
        assert!(w.overlay_key.is_none() && w.overlay_key_error.is_some());
    });
}

#[gpui::test]
fn the_dialog_starts_from_what_the_mod_already_has(cx: &mut TestAppContext) {
    // R.E.P.O's Archipelago mod keeps its connection in a config file of its own
    let f = other_game("REPO", mod_entry("BepInEx", "BepInExPack", (5, 4, 2100), true), &[("BepInEx", "BepInExPack")]);
    let config = other_profile(&f, "REPO").join("BepInEx").join("config");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(config.join("Automagic.ArchipelagoREPO.cfg"), "[Connection]\nAddress = archipelago.gg\nPort = 38281\nSlot Name = Justin\nPassword = \n").unwrap();
    let (ws, mut vcx) = open(&f, cx);
    big(&mut vcx);
    dialog(&mut vcx, &ws);
    assert!(click_id(&mut vcx, "\"ap-on\""));
    // connecting by itself is switched off: the game's menu is filled in instead
    assert!(click_id(&mut vcx, "\"ap-auto\""));
    assert!(click_id(&mut vcx, "\"ap-save\""));
    let ap = with(&mut vcx, &ws, |w, _, _| w.ap.clone());
    assert_eq!((ap.host.as_str(), ap.port, ap.slot.as_str(), ap.auto_connect), ("archipelago.gg", 38281, "Justin", false));
}

#[gpui::test]
fn a_profile_that_cannot_be_written_is_said_so(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    // where the settings go is a file
    let local = ap::local_dir(&f.profile_dir("Default"));
    std::fs::create_dir_all(local.parent().unwrap()).unwrap();
    std::fs::write(&local, "in the way").unwrap();
    with(&mut vcx, &ws, |w, _, cx| w.save_ap(complete(38281), cx));
    assert!(with(&mut vcx, &ws, |w, _, _| w.ap.enabled), "taken over for this session anyway");
}
