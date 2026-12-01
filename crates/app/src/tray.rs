//! System tray icon (shown while the window is hidden, e.g. while a game is running).
use crate::i18n::tr;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

pub struct Tray {
    _icon: TrayIcon,
    show_id: tray_icon::menu::MenuId,
    quit_id: tray_icon::menu::MenuId,
}

pub enum TrayAction {
    Show,
    Quit,
}

/// App logo in the given accent colour (see `logo.rs`).
pub fn icon_rgba(size: u32, accent: (u8, u8, u8)) -> Vec<u8> {
    crate::logo::logo_rgba(size, accent)
}

impl Tray {
    pub fn new(tooltip: &str, accent: (u8, u8, u8)) -> Option<Self> {
        if kastrel_core::sandbox::active() {
            return None;
        }
        let menu = Menu::new();
        let show = MenuItem::new(tr("Open Kastrel"), true, None);
        let quit = MenuItem::new(tr("Quit"), true, None);
        let _ = menu.append(&show);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&quit);
        let icon = Icon::from_rgba(icon_rgba(32, accent), 32, 32).ok()?;
        let tray = TrayIconBuilder::new()
            .with_tooltip(tooltip)
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .ok()?;
        Some(Self { _icon: tray, show_id: show.id().clone(), quit_id: quit.id().clone() })
    }

    pub fn poll(&self) -> Option<TrayAction> {
        let mut out = None;
        while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click { button: tray_icon::MouseButton::Left, button_state: tray_icon::MouseButtonState::Up, .. }
            | TrayIconEvent::DoubleClick { .. } = ev
            {
                out = Some(TrayAction::Show);
            }
        }
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            if ev.id == self.show_id {
                out = Some(TrayAction::Show);
            } else if ev.id == self.quit_id {
                out = Some(TrayAction::Quit);
            }
        }
        out
    }
}
