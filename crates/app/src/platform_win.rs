//! Thin Win32 helpers (backdrop, show/hide) operating on GPUI's HWND.
#![allow(unsafe_code)]
use gpui_kit::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
pub use windows_sys::Win32::Foundation::HWND;

pub fn hwnd(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
        _ => None,
    }
}

/// Backdrop kinds for DWMWA_SYSTEMBACKDROP_TYPE.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backdrop { None = 1, Mica = 2, Acrylic = 3, MicaAlt = 4 }

pub fn apply_backdrop(window: &Window, backdrop: Backdrop, dark: bool) {
    use windows_sys::Win32::Graphics::Dwm::{DwmExtendFrameIntoClientArea, DwmSetWindowAttribute};
    use windows_sys::Win32::UI::Controls::MARGINS;
    let Some(h) = hwnd(window) else { return };
    unsafe {
        let dark_v: i32 = dark as i32;
        DwmSetWindowAttribute(h, 20, &dark_v as *const _ as _, 4); // DWMWA_USE_IMMERSIVE_DARK_MODE
        let v: i32 = backdrop as i32;
        DwmSetWindowAttribute(h, 38, &v as *const _ as _, 4); // DWMWA_SYSTEMBACKDROP_TYPE
        let m = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        DwmExtendFrameIntoClientArea(h, &m);
        let round: i32 = 2; // DWMWCP_ROUND
        DwmSetWindowAttribute(h, 33, &round as *const _ as _, 4);
    }
}

pub fn hide(h: HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
    unsafe { ShowWindow(h, SW_HIDE) };
}

pub fn show(h: HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW, IsIconic};
    unsafe {
        ShowWindow(h, SW_SHOW);
        if IsIconic(h) != 0 { ShowWindow(h, SW_RESTORE); }
        SetForegroundWindow(h);
    }
}

// ---------------------------------------------------------------------------- overlay

/// A screen rectangle in physical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
}

fn ex_style(h: HWND, add: u32, remove: u32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE};
    unsafe {
        let old = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        let new = (old | add) & !remove;
        if new != old {
            SetWindowLongPtrW(h, GWL_EXSTYLE, new as isize);
        }
    }
}

/// Let clicks fall through to whatever lies below (the game), or take them again.
/// Windows only passes clicks on for a layered window, which then needs its opacity set.
pub fn set_click_through(h: HWND, on: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetLayeredWindowAttributes, LWA_ALPHA, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT};
    if on {
        ex_style(h, WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE, 0);
        unsafe { SetLayeredWindowAttributes(h, 0, 255, LWA_ALPHA) };
    } else {
        ex_style(h, 0, WS_EX_TRANSPARENT | WS_EX_NOACTIVATE);
    }
}

/// The main window of a program: the largest visible window of these processes that is big
/// enough to be a game's window (not a splash screen or a console).
pub fn main_window_of(pids: &[u32]) -> Option<HWND> {
    use windows_sys::Win32::Foundation::LPARAM;
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible};
    struct Find<'a> {
        pids: &'a [u32],
        best: Option<(i64, HWND)>,
    }
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> windows_sys::core::BOOL {
        let f = unsafe { &mut *(l as *mut Find) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(h, &mut pid) };
        if f.pids.contains(&pid) && unsafe { IsWindowVisible(h) } != 0 {
            if let Some(r) = client_rect(h).filter(|r| r.width() >= 640 && r.height() >= 360) {
                let area = r.width() as i64 * r.height() as i64;
                if f.best.is_none_or(|b| area > b.0) {
                    f.best = Some((area, h));
                }
            }
        }
        1
    }
    let mut f = Find { pids, best: None };
    unsafe { EnumWindows(Some(each), &mut f as *mut Find as LPARAM) };
    f.best.map(|b| b.1)
}

/// Show a window without giving it the keyboard.
pub fn show_inactive(h: HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWNOACTIVATE};
    unsafe { ShowWindow(h, SW_SHOWNOACTIVATE) };
}

/// No frame of Windows' own: Windows 11 draws a thin border, a shadow and round corners for every
/// window, which shows around a window that is see-through.
pub fn no_frame(h: HWND) {
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    unsafe {
        let none: u32 = 0xFFFF_FFFE; // DWMWA_COLOR_NONE
        DwmSetWindowAttribute(h, 34, &none as *const _ as _, 4); // DWMWA_BORDER_COLOR
        let square: i32 = 1; // DWMWCP_DONOTROUND
        DwmSetWindowAttribute(h, 33, &square as *const _ as _, 4); // DWMWA_WINDOW_CORNER_PREFERENCE
        // and no shadow around it
        let disabled: i32 = 1; // DWMNCRP_DISABLED
        DwmSetWindowAttribute(h, 2, &disabled as *const _ as _, 4); // DWMWA_NCRENDERING_POLICY
    }
}

/// The process a window belongs to (0 if the window is gone).
pub fn pid_of(h: HWND) -> u32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(h, &mut pid) };
    pid
}

/// The window that has the keyboard right now (the game, usually).
pub fn foreground() -> Option<HWND> {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let h = unsafe { GetForegroundWindow() };
    (!h.is_null()).then_some(h)
}

/// Show a window and give it the keyboard, also when another program has it right now.
pub fn activate(h: HWND) {
    use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows_sys::Win32::UI::WindowsAndMessaging::{BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow, ShowWindow, SW_SHOW};
    unsafe {
        ShowWindow(h, SW_SHOW);
        if SetForegroundWindow(h) != 0 {
            return;
        }
        // Windows lets only the program in front hand over the keyboard: borrow its input
        // queue for a moment, as overlays and launchers do
        let fg = GetForegroundWindow();
        let theirs = GetWindowThreadProcessId(fg, std::ptr::null_mut());
        let ours = GetCurrentThreadId();
        if theirs != 0 && theirs != ours {
            AttachThreadInput(ours, theirs, 1);
            BringWindowToTop(h);
            SetForegroundWindow(h);
            AttachThreadInput(ours, theirs, 0);
        }
    }
}

/// Give the keyboard back to a window that had it before.
pub fn give_back(h: HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, SetForegroundWindow};
    unsafe {
        if IsWindow(h) != 0 {
            SetForegroundWindow(h);
        }
    }
}

pub fn window_rect(h: HWND) -> Option<Rect> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    (unsafe { GetWindowRect(h, &mut r) } != 0).then_some(Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom })
}

/// The inside of a window (without frame and title bar) on the screen, in physical pixels.
/// `None` for a minimised or closed window.
pub fn client_rect(h: HWND) -> Option<Rect> {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, IsIconic, IsWindow};
    unsafe {
        if IsWindow(h) == 0 || IsIconic(h) != 0 {
            return None;
        }
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if GetClientRect(h, &mut r) == 0 {
            return None;
        }
        let mut origin = POINT { x: 0, y: 0 };
        if ClientToScreen(h, &mut origin) == 0 {
            return None;
        }
        Some(Rect { left: origin.x, top: origin.y, right: origin.x + r.right, bottom: origin.y + r.bottom })
    }
}

/// The whole screen a window is on, in physical pixels.
pub fn monitor_of(h: HWND) -> Option<Rect> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    unsafe {
        let m = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        let zero = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, rcMonitor: zero, rcWork: zero, dwFlags: 0 };
        if GetMonitorInfoW(m, &mut info) == 0 {
            return None;
        }
        let r = info.rcMonitor;
        Some(Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom })
    }
}

/// Screen pixels per layout pixel of a window.
pub fn scale_of(h: HWND) -> f32 {
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    let dpi = unsafe { GetDpiForWindow(h) };
    if dpi == 0 { 1. } else { dpi as f32 / 96. }
}

/// Move and size a window that stays above everything, without taking the keyboard.
pub fn place(h: HWND, r: Rect) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE};
    unsafe { SetWindowPos(h, HWND_TOPMOST, r.left, r.top, r.width(), r.height(), SWP_NOACTIVATE) };
}


/// Keeps the overlay on the game's window: Windows reports every move and size change of the
/// game, every change of the window in front, and the game's window closing, the moment it
/// happens. The overlay moves along at once, hides while another program is in front and
/// comes back with the game.
///
/// These are the window events screen readers and window tools listen to. They are delivered
/// to a thread of Kastrel's own; nothing is loaded into the game, so anti-cheat has nothing
/// to object to.
pub struct Follower {
    thread: u32,
    /// Cleared first when it stops, so no event still on its way shows the overlay again.
    on: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

struct FollowState {
    on: std::sync::Arc<std::sync::atomic::AtomicBool>,
    game: HWND,
    overlay: HWND,
    /// Where the overlay goes for a given inside of the game's window.
    place: Box<dyn Fn(Rect) -> Rect>,
}

thread_local! {
    static FOLLOW: std::cell::RefCell<Option<FollowState>> = const { std::cell::RefCell::new(None) };
}

unsafe extern "system" fn on_window_event(_hook: windows_sys::Win32::UI::Accessibility::HWINEVENTHOOK, event: u32, h: HWND, object: i32, child: i32, _thread: u32, _time: u32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, ShowWindowAsync, EVENT_OBJECT_DESTROY, EVENT_OBJECT_LOCATIONCHANGE, EVENT_SYSTEM_FOREGROUND, HWND_TOPMOST, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE,
    };
    // only the window itself, not the caret or a scroll bar inside it
    if object != 0 || child != 0 {
        return;
    }
    FOLLOW.with(|f| {
        let f = f.borrow();
        let Some(s) = f.as_ref() else { return };
        if !s.on.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        match event {
            EVENT_OBJECT_LOCATIONCHANGE if h == s.game => {
                if let Some(inside) = client_rect(s.game).filter(|r| r.width() >= 320 && r.height() >= 240) {
                    let r = (s.place)(inside);
                    // asynchronous: the overlay's own thread applies it between its frames
                    unsafe { SetWindowPos(s.overlay, HWND_TOPMOST, r.left, r.top, r.width(), r.height(), SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
                }
            }
            EVENT_SYSTEM_FOREGROUND => {
                let ours = h == s.game || h == s.overlay;
                unsafe { ShowWindowAsync(s.overlay, if ours { SW_SHOWNOACTIVATE } else { SW_HIDE }) };
                if ours {
                    // back in front of the game, which just came to the front itself
                    unsafe { SetWindowPos(s.overlay, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS | 0x0001 | 0x0002) };
                }
            }
            EVENT_OBJECT_DESTROY if h == s.game => unsafe {
                ShowWindowAsync(s.overlay, SW_HIDE);
            },
            _ => {}
        }
    });
}

impl Follower {
    /// Start following `game` with `overlay`. `place` turns the inside of the game's window
    /// into the overlay's bounds; it runs on the follower's thread.
    pub fn start(game: HWND, overlay: HWND, place: Box<dyn Fn(Rect) -> Rect + Send>) -> Option<Follower> {
        use windows_sys::Win32::System::Threading::GetCurrentThreadId;
        use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, GetMessageW, GetWindowThreadProcessId, EVENT_OBJECT_DESTROY, EVENT_OBJECT_LOCATIONCHANGE, EVENT_SYSTEM_FOREGROUND, MSG, WINEVENT_OUTOFCONTEXT,
        };
        let (game_i, overlay_i) = (game as isize, overlay as isize);
        let mut pid = 0u32;
        let tid = unsafe { GetWindowThreadProcessId(game, &mut pid) };
        if tid == 0 {
            return None;
        }
        let (ready_tx, ready) = std::sync::mpsc::channel::<u32>();
        let on = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let on_thread = on.clone();
        std::thread::Builder::new()
            .name("kastrel-overlay-follow".into())
            .spawn(move || unsafe {
                FOLLOW.with(|f| *f.borrow_mut() = Some(FollowState { on: on_thread, game: game_i as HWND, overlay: overlay_i as HWND, place }));
                // moves and the end of the game's window: that window's thread only
                let moves = SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, std::ptr::null_mut(), Some(on_window_event), pid, tid, WINEVENT_OUTOFCONTEXT);
                let ends = SetWinEventHook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_DESTROY, std::ptr::null_mut(), Some(on_window_event), pid, tid, WINEVENT_OUTOFCONTEXT);
                // which window is in front: all of them
                let front = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, std::ptr::null_mut(), Some(on_window_event), 0, 0, WINEVENT_OUTOFCONTEXT);
                let _ = ready_tx.send(GetCurrentThreadId());
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    DispatchMessageW(&msg);
                }
                for hook in [moves, ends, front] {
                    if !hook.is_null() {
                        UnhookWinEvent(hook);
                    }
                }
                FOLLOW.with(|f| *f.borrow_mut() = None);
            })
            .ok()?;
        ready.recv().ok().map(|thread| Follower { thread, on })
    }
}

impl Drop for Follower {
    fn drop(&mut self) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
        self.on.store(false, std::sync::atomic::Ordering::SeqCst);
        unsafe { PostThreadMessageW(self.thread, WM_QUIT, 0, 0) };
    }
}

/// A key combination that works while another program (the game) has the keyboard.
///
/// It lives on a thread of its own with a message loop, because the combination is reported
/// as a thread message. Dropping it releases the combination.
pub struct Hotkey {
    thread: u32,
    pub presses: std::sync::mpsc::Receiver<()>,
}

impl Hotkey {
    /// `Err` if the text is no key combination or another program holds it already.
    pub fn register(combo: &str) -> Result<Hotkey, String> {
        use windows_sys::Win32::System::Threading::GetCurrentThreadId;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT};
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};
        let (mods, vk) = parse_hotkey(combo).ok_or_else(|| format!("unknown key combination: {combo}"))?;
        let (tx, presses) = std::sync::mpsc::channel();
        if kastrel_core::sandbox::active() {
            // tests: the key is taken without asking Windows, so nothing on the machine changes
            let _ = (mods, vk, tx);
            return Ok(Hotkey { thread: 0, presses });
        }
        let (ready_tx, ready) = std::sync::mpsc::channel::<Result<u32, ()>>();
        std::thread::Builder::new()
            .name("kastrel-hotkey".into())
            .spawn(move || unsafe {
                if RegisterHotKey(std::ptr::null_mut(), 1, mods | MOD_NOREPEAT, vk) == 0 {
                    let _ = ready_tx.send(Err(()));
                    return;
                }
                let _ = ready_tx.send(Ok(GetCurrentThreadId()));
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    if msg.message == WM_HOTKEY && tx.send(()).is_err() {
                        break;
                    }
                }
                UnregisterHotKey(std::ptr::null_mut(), 1);
            })
            .map_err(|e| e.to_string())?;
        match ready.recv() {
            Ok(Ok(thread)) => Ok(Hotkey { thread, presses }),
            _ => Err(format!("{combo} is already used by another program")),
        }
    }
}

impl Drop for Hotkey {
    fn drop(&mut self) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
        unsafe { PostThreadMessageW(self.thread, WM_QUIT, 0, 0) };
    }
}

/// "Ctrl+Shift+F2", "Alt+O": modifiers and the key, as Windows wants them.
pub fn parse_hotkey(text: &str) -> Option<(u32, u32)> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};
    let mut mods = 0;
    let mut key = None;
    for part in text.split('+').map(|p| p.trim().to_lowercase()) {
        match part.as_str() {
            "ctrl" | "strg" | "control" => mods |= MOD_CONTROL,
            "shift" | "umschalt" => mods |= MOD_SHIFT,
            "alt" => mods |= MOD_ALT,
            "win" => mods |= MOD_WIN,
            k => key = Some(key_code(k)?),
        }
    }
    Some((mods, key?))
}

fn key_code(k: &str) -> Option<u32> {
    let up = k.to_uppercase();
    if let Some(n) = up.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=24).contains(n)) {
        return Some(0x70 + n - 1);
    }
    let mut chars = up.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphanumeric() => Some(c as u32),
        _ => match up.as_str() {
            "SPACE" | "LEERTASTE" => Some(0x20),
            "TAB" => Some(0x09),
            "HOME" | "POS1" => Some(0x24),
            "END" | "ENDE" => Some(0x23),
            "INSERT" | "EINFG" => Some(0x2D),
            "PAGEUP" | "BILDAUF" => Some(0x21),
            "PAGEDOWN" | "BILDAB" => Some(0x22),
            "PAUSE" => Some(0x13),
            "SCROLLLOCK" | "ROLLEN" => Some(0x91),
            _ => None,
        },
    }
}

#[cfg(test)]
#[path = "tests/platform_win.rs"]
mod tests;
