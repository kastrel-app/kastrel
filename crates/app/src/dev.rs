//! Debug builds only: start Kastrel in a given state, for screenshots of a change.
//! `KASTREL_SHOT=<scene>` picks it (together with `KASTREL_APP_DIR` pointing at a copy of
//! the settings); `--companion-demo` opens the companion window on a made-up room.
use crate::state::*;
use crate::workspace::Workspace;
use gpui_kit::*;
use kastrel_core::archipelago::client::{HintView, ItemView, PlayerView, State, Status, WorldItem};
use kastrel_core::settings::Level;

pub fn scene() -> Option<String> {
    std::env::var("KASTREL_SHOT").ok().filter(|s| !s.is_empty())
}

impl Workspace {
    /// Put the window into the state a screenshot shows.
    pub fn apply_scene(&mut self, scene: &str, window: &mut Window, cx: &mut Context<Self>) {
        use crate::pages::settings::Category;
        match scene {
            "settings-app" => self.open_settings(Level::App, cx),
            "settings-game" => self.open_settings(Level::Game, cx),
            "settings-profile" => self.open_settings(Level::Profile, cx),
            "settings-archipelago" => {
                self.open_settings(Level::Profile, cx);
                self.set.category = Category::Archipelago;
            }
            "settings-picker" => {
                self.open_settings(Level::Profile, cx);
                self.open_scope_picker(window, cx);
            }
            "sidebar-search" => {
                self.navigate(Page::Installed, cx);
                self.open_games_search(window, cx);
                self.games_search.update(cx, |s, cx| s.set_value("le", window, cx));
            }
            "installed" => self.navigate(Page::Installed, cx),
            "browse" => self.navigate(Page::Browse, cx),
            "browse-detail" => {
                self.navigate(Page::Browse, cx);
                if let Some(name) = self.packages().and_then(|l| l.packages.first().map(|p| p.full_name.clone())) {
                    self.open_detail(&name, window, cx);
                }
            }
            "configs" => self.navigate(Page::Configs, cx),
            "home" => self.navigate(Page::Home, cx),
            "progress" => {
                self.navigate(Page::Installed, cx);
                self.fake_jobs(false);
            }
            "downloads" => {
                self.fake_jobs(true);
                self.navigate(Page::Downloads, cx);
                let (game, profile) = (self.sid(), self.profile.clone());
                self.pending_profile_toast(format!("{} \"Friends' modpack\"", crate::i18n::tr("Profile imported:")), game, profile);
            }
            "home-search" => {
                self.navigate(Page::Home, cx);
                self.home_search.update(cx, |s, cx| s.set_value("lethal", window, cx));
            }
            other => eprintln!("unknown scene {other}"),
        }
        cx.notify();
    }

    /// Downloads that never finish (or finished ones), for the progress screenshots.
    pub(crate) fn fake_jobs(&mut self, done: bool) {
        let (game, profile) = (self.sid(), self.profile.clone());
        let mut add = |title: &str, profile: &str, state: JobState| {
            let id = self.next_job;
            self.next_job += 1;
            self.jobs.push(Job { id, title: title.into(), game: game.clone(), profile: profile.into(), combos: vec![], state });
        };
        if done {
            add("Import profile Friends' modpack", "Friends' modpack", JobState::Done);
            add("LethalLib", &profile, JobState::Done);
        } else {
            add("MoreCompany", &profile, JobState::Downloading { name: "MoreCompany".into(), pct: 56., total: 4_200_000, extracting: false });
            add("Import profile Friends' modpack", "Friends' modpack", JobState::Installing { i: 7, n: 18, name: "LethalConfig".into() });
        }
    }
}

/// A room in the middle of a game, to show the companion without a server.
pub fn demo_state() -> State {
    let pl = |slot: i64, name: &str, game: &str, status: i64, me: bool| PlayerView { slot, name: name.into(), game: game.into(), status, me };
    let item = |name: &str, flags: i64, from: &str, location: &str| ItemView { name: name.into(), flags, from: from.into(), location: location.into() };
    let hint = |recv: &str, find: &str, item: &str, location: &str, flags: i64, status: i64, for_me: bool, in_my_world: bool| HintView {
        receiving: recv.into(),
        finding: find.into(),
        item: item.into(),
        location: location.into(),
        entrance: String::new(),
        found: false,
        flags,
        status,
        for_me,
        in_my_world,
    };
    let world = |id: i64, location: &str, item: &str, flags: i64, receiver: &str, game: &str, mine: bool, checked: bool| WorldItem {
        location_id: id,
        location: location.into(),
        item: item.into(),
        flags,
        receiver: receiver.into(),
        receiver_game: game.into(),
        mine,
        checked,
    };
    let mut st = State { status: Status::Connected, seed: "demo".into(), slot: 1, game: "Lethal Company".into(), through_game: true, hint_points: 14, hint_cost: 5, checked: 23, locations: 61, ..Default::default() };
    st.players = vec![
        pl(1, "Justin", "Lethal Company", 20, true),
        pl(2, "Mag", "Hollow Knight", 20, false),
        pl(3, "Ana", "Celeste", 5, false),
        pl(4, "Robin", "A Link to the Past", 30, false),
    ];
    st.item_names = [
        "Shovel", "Flashlight", "Pro-flashlight", "Walkie-talkie", "Jetpack", "Extension ladder", "Zap gun", "Stun grenade", "Boombox", "TZP-Inhalant", "Spray paint", "Radar-booster",
        "Experimentation", "Assurance", "Vow", "Offense", "March", "Rend", "Dine", "Titan", "Artifice", "Embrion", "Inventory Slot", "Stamina Bar", "Scanner",
    ]
    .map(String::from)
    .to_vec();
    st.items = vec![
        item("Flashlight", 2, "Archipelago", "Server"),
        item("Experimentation", 1, "Archipelago", "Server"),
        item("Shovel", 1, "Mag", "King's Pass"),
        item("Walkie-talkie", 2, "Mag", "Crossroads Map"),
        item("Inventory Slot", 1, "Robin", "Sahasrahla"),
        item("Inventory Slot", 1, "Robin", "Kakariko Well"),
        item("Assurance", 1, "Ana", "Forsaken City Cassette"),
        item("Stamina Bar", 2, "Justin", "Scrap 4"),
        item("Spray paint", 0, "Robin", "Link's House"),
    ];
    st.hints = vec![
        hint("Justin", "Ana", "Jetpack", "Summit Gem 2", 1, 30, true, false),
        hint("Justin", "Mag", "Rend", "Mantis Village", 1, 10, true, false),
        hint("Justin", "Robin", "Zap gun", "Tower of Hera", 2, 20, true, false),
        hint("Mag", "Justin", "Mantis Claw", "Bought: Pro-flashlight", 1, 30, false, true),
        hint("Ana", "Justin", "Dash Refill", "Experimentation: Scrap 9", 1, 10, false, true),
    ];
    st.world = vec![
        world(10, "Bought: Extension ladder", "Titan", 1, "Justin", "Lethal Company", true, false),
        world(11, "Bought: Pro-flashlight", "Mantis Claw", 1, "Mag", "Hollow Knight", false, false),
        world(12, "Experimentation: Scrap 9", "Dash Refill", 1, "Ana", "Celeste", false, false),
        world(13, "Assurance: Scrap 2", "Geo", 0, "Mag", "Hollow Knight", false, true),
        world(14, "Assurance: Scrap 3", "Monarch Wings", 1, "Mag", "Hollow Knight", false, false),
        world(15, "Vow: Scrap 1", "Strawberry", 0, "Ana", "Celeste", false, false),
        world(16, "Bought: Boombox", "Hookshot", 1, "Robin", "A Link to the Past", false, true),
        world(17, "Bought: Walkie-talkie", "Bombos", 2, "Robin", "A Link to the Past", false, false),
        world(18, "Offense: Scrap 5", "Shovel", 1, "Justin", "Lethal Company", true, true),
    ];
    st
}
