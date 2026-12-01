//! Every page, crawled: each control clicked from a fresh window, and what it opens too.
use super::crawl::crawl;
use crate::pages::settings::Category;
use crate::state::Page;
use gpui::TestAppContext;
use kastrel_core::settings::Level;

macro_rules! scene {
    ($name:ident, $depth:expr, |$w:ident, $window:ident, $cx:ident| $body:expr) => {
        #[gpui::test]
        fn $name(cx: &mut TestAppContext) {
            let n = crawl(cx, stringify!($name), |$w, $window, $cx| { let _ = &$window; $body; }, $depth);
            eprintln!("{}: {n} clicks", stringify!($name));
        }
    };
}

scene!(home, 3, |w, window, cx| w.navigate(Page::Home, cx));
scene!(installed, 3, |w, window, cx| w.navigate(Page::Installed, cx));
scene!(installed_updates_first, 2, |w, window, cx| {
    w.navigate(Page::Installed, cx);
    w.fake_jobs(false);
});
scene!(browse, 3, |w, window, cx| w.navigate(Page::Browse, cx));
scene!(browse_detail, 3, |w, window, cx| {
    w.navigate(Page::Browse, cx);
    w.open_detail("notnotnotswipez-MoreCompany", window, cx);
});
scene!(browse_modpack, 2, |w, window, cx| {
    w.navigate(Page::Browse, cx);
    w.open_detail("Friend-FriendsPack", window, cx);
});
scene!(configs, 3, |w, window, cx| w.navigate(Page::Configs, cx));
scene!(config_edit, 3, |w, window, cx| {
    let p = w.profile_dir().join("BepInEx").join("config").join("MoreCompany.cfg");
    w.navigate(Page::ConfigEdit(p), cx);
});
scene!(downloads_running, 3, |w, window, cx| w.apply_scene("progress", window, cx));
scene!(downloads_done, 3, |w, window, cx| w.apply_scene("downloads", window, cx));
scene!(help, 2, |w, window, cx| w.navigate(Page::Help, cx));
scene!(sidebar_search, 2, |w, window, cx| w.apply_scene("sidebar-search", window, cx));
scene!(home_search, 2, |w, window, cx| w.apply_scene("home-search", window, cx));
scene!(settings_picker, 2, |w, window, cx| w.apply_scene("settings-picker", window, cx));

macro_rules! settings {
    ($name:ident, $level:expr, $cat:expr) => {
        scene!($name, 2, |w, window, cx| {
            w.open_settings($level, cx);
            w.set.category = $cat;
        });
    };
}

settings!(settings_app_overview, Level::App, Category::Overview);
settings!(settings_app_game, Level::App, Category::Game);
settings!(settings_app_profile, Level::App, Category::Profile);
settings!(settings_app_appearance, Level::App, Category::Appearance);
settings!(settings_app_mods, Level::App, Category::Mods);
settings!(settings_app_behaviour, Level::App, Category::Behaviour);
settings!(settings_app_data, Level::App, Category::Data);
settings!(settings_app_debugging, Level::App, Category::Debugging);
settings!(settings_app_archipelago, Level::App, Category::Archipelago);
settings!(settings_game_overview, Level::Game, Category::Overview);
settings!(settings_game_game, Level::Game, Category::Game);
settings!(settings_game_profile, Level::Game, Category::Profile);
settings!(settings_game_appearance, Level::Game, Category::Appearance);
settings!(settings_game_mods, Level::Game, Category::Mods);
settings!(settings_game_behaviour, Level::Game, Category::Behaviour);
settings!(settings_game_data, Level::Game, Category::Data);
settings!(settings_game_debugging, Level::Game, Category::Debugging);
settings!(settings_game_archipelago, Level::Game, Category::Archipelago);
settings!(settings_profile_overview, Level::Profile, Category::Overview);
settings!(settings_profile_game, Level::Profile, Category::Game);
settings!(settings_profile_profile, Level::Profile, Category::Profile);
settings!(settings_profile_appearance, Level::Profile, Category::Appearance);
settings!(settings_profile_mods, Level::Profile, Category::Mods);
settings!(settings_profile_behaviour, Level::Profile, Category::Behaviour);
settings!(settings_profile_data, Level::Profile, Category::Data);
settings!(settings_profile_debugging, Level::Profile, Category::Debugging);
settings!(settings_profile_archipelago, Level::Profile, Category::Archipelago);

