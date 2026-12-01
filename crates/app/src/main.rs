#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod archipelago;
mod companion;
mod death_note;
#[cfg(debug_assertions)]
mod dev;
mod dialogs;
mod i18n;
mod images;
mod instance;
mod logo;
mod crop;
mod profile_images;
mod pages;
#[cfg(windows)]
mod platform_win;
#[cfg(not(windows))]
#[path = "platform_other.rs"]
mod platform_win;
mod state;
mod theme;
#[cfg(windows)]
mod tray;
#[cfg(not(windows))]
#[path = "tray_other.rs"]
mod tray;
mod widgets;
#[cfg(test)]
mod tests;
mod updates;
mod workspace;

use gpui_kit::component::TitleBar;
use gpui_kit::*;
use workspace::Workspace;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(debug_assertions)]
    if args.first().map(String::as_str) == Some("--companion-demo") {
        companion::demo(&args[1..]);
        return;
    }
    #[cfg(debug_assertions)]
    if args.first().map(String::as_str) == Some("--companion-preview") {
        companion::preview(&args[1..]);
        return;
    }
    let app_dir = kastrel_core::paths::Paths::default_app_dir();
    let other_instance = match args.iter().position(|a| a == kastrel_core::update::AFTER_UPDATE_ARG) {
        Some(i) => {
            args.remove(i);
            instance::wait_for_previous(std::time::Duration::from_secs(15))
        }
        None => instance::already_running(),
    };
    let Some(settings) = start(&app_dir, &args, other_instance) else { return };
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| open_main(settings, args, cx));
}

/// Everything before the window: hand the arguments to a Kastrel that runs already (then
/// `None`), tidy up after an update, move the old JustModMan folder, register `ror2mm://`,
/// and pick the language on the very first start.
fn start(app_dir: &std::path::Path, args: &[String], other_instance: bool) -> Option<kastrel_core::settings::GlobalSettings> {
    if other_instance {
        instance::forward(app_dir, args);
        return None;
    }
    kastrel_core::update::cleanup();
    if let Err(e) = kastrel_core::paths::Paths::migrate_legacy_app_dir() {
        log::warn!("could not move the old JustModMan folder: {e}");
    }
    let _ = std::fs::create_dir_all(app_dir);
    // Register ror2mm:// if nobody handles it yet, or if it still points to the old JustModMan exe.
    let stale = |cmd: &str| cmd.to_lowercase().contains("justmodman.exe");
    if kastrel_core::protocol::registered_command().is_none_or(|c| stale(&c)) {
        if let Ok(exe) = std::env::current_exe() {
            let _ = kastrel_core::protocol::register(&exe);
        }
    }
    let mut settings = kastrel_core::settings::GlobalSettings::load(app_dir);
    if !app_dir.join("settings.json").exists() {
        settings.locale = if i18n::system_locale().to_lowercase().starts_with("de") { "de".into() } else { "en".into() };
        let _ = settings.save(app_dir);
    }
    i18n::set_locale(&settings.locale);
    Some(settings)
}

/// The main window, sized as it was left; the app ends once it is closed.
fn open_main(settings: kastrel_core::settings::GlobalSettings, args: Vec<String>, cx: &mut App) {
    gpui_kit::init(cx);
    workspace::bind_keys(cx);
    pages::configs::bind(cx);
    pages::browse::bind(cx);
    let mut opts = TitleBar::window_options();
    opts.window_background = WindowBackgroundAppearance::MicaBackdrop;
    if let Some(t) = opts.titlebar.as_mut() {
        t.title = Some("Kastrel".into());
    }
    opts.window_min_size = Some(size(px(960.), px(600.)));
    let bounds = Bounds::centered(None, size(px(settings.window_width.max(960.)), px(settings.window_height.max(600.))), cx);
    opts.window_bounds = Some(if settings.window_maximized { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) });
    let transparent = settings.transparency;
    let dark = settings.dark_theme;
    let (main_window, _) = gpui_kit::open_window(opts, cx, move |window, cx| {
        window.on_next_frame(move |w, _| {
            platform_win::apply_backdrop(w, if transparent { platform_win::Backdrop::Acrylic } else { platform_win::Backdrop::Mica }, dark)
        });
        cx.new(|cx| Workspace::new(window, cx, args))
    })
    .expect("failed to open window");
    // the companion window may still be open: closing the main window ends the app anyway
    cx.on_window_closed(move |cx, _| {
        if !cx.windows().contains(&main_window) {
            cx.quit();
        }
    })
    .detach();
}
