//! The Win32 helpers, on message-only windows: they are never shown, never take the keyboard
//! and never come to the front, so nothing on the desktop changes while these run. `activate`
//! is left out on purpose: it borrows the input of the program in front.
use super::*;

/// A window that only receives messages: invisible by its nature, sized as a game's window.
struct Hidden(HWND);

impl Hidden {
    fn new() -> Self {
        use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, HWND_MESSAGE, WS_POPUP};
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let h = unsafe { CreateWindowExW(0, class.as_ptr(), std::ptr::null(), WS_POPUP, 10, 20, 1280, 720, HWND_MESSAGE, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null()) };
        assert!(!h.is_null(), "a message-only window");
        Hidden(h)
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(self.0) };
    }
}

#[test]
fn key_combinations_are_read() {
    assert_eq!(parse_hotkey("Shift+F2"), Some((4, 0x71)));
    assert_eq!(parse_hotkey("ctrl + shift + o"), Some((2 | 4, 'O' as u32)));
    assert_eq!(parse_hotkey("Alt+Pos1"), Some((1, 0x24)));
    assert_eq!(parse_hotkey("Strg+Umschalt+Win+Leertaste"), Some((2 | 4 | 8, 0x20)));
    for (k, code) in [("Tab", 0x09), ("Ende", 0x23), ("Einfg", 0x2D), ("BildAuf", 0x21), ("PageDown", 0x22), ("Pause", 0x13), ("Rollen", 0x91), ("F24", 0x87), ("7", '7' as u32)] {
        assert_eq!(parse_hotkey(&format!("Alt+{k}")), Some((1, code)), "{k}");
    }
    assert_eq!(parse_hotkey("Shift+"), None);
    assert_eq!(parse_hotkey("Shift+F25"), None);
    assert_eq!(parse_hotkey("Shift+Nonsense"), None);
}

#[test]
fn a_key_in_the_sandbox_is_taken_without_asking_windows() {
    kastrel_core::sandbox::enable();
    let k = Hotkey::register("Ctrl+Shift+F2").unwrap();
    assert!(k.presses.try_recv().is_err());
    drop(k);
    assert!(Hotkey::register("Ctrl+Nonsense").is_err());
}

#[test]
fn rectangles_styles_and_screens_of_a_window() {
    let w = Hidden::new();
    let r = window_rect(w.0).expect("its rectangle");
    assert_eq!((r.width(), r.height()), (1280, 720));
    let inside = client_rect(w.0).expect("its inside");
    assert!(inside.width() > 0 && inside.height() > 0);
    assert!(monitor_of(w.0).is_some_and(|m| m.width() > 0));
    assert!(scale_of(w.0) >= 1.);
    assert_eq!(pid_of(w.0), std::process::id());
    place(w.0, Rect { left: 0, top: 0, right: 800, bottom: 600 });
    set_click_through(w.0, true);
    set_click_through(w.0, true);
    set_click_through(w.0, false);
    no_frame(w.0);
    hide(w.0);
    show_inactive(w.0);
    show(w.0);
    give_back(w.0);
    // this process has no window big enough to be a game's
    assert!(main_window_of(&[std::process::id()]).is_none());
    let _ = foreground();
    // a window that is gone
    let gone = Hidden::new();
    let h = gone.0;
    drop(gone);
    assert!(client_rect(h).is_none());
    assert_eq!(pid_of(h), 0);
    give_back(h);
}

#[test]
fn the_overlay_follows_the_games_window() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{EVENT_OBJECT_DESTROY, EVENT_OBJECT_LOCATIONCHANGE, EVENT_SYSTEM_FOREGROUND};
    let (game, overlay, other) = (Hidden::new(), Hidden::new(), Hidden::new());
    // the follower's thread starts and stops again
    let follower = Follower::start(game.0, overlay.0, Box::new(|r| r)).expect("following");
    drop(follower);
    assert!(Follower::start(std::ptr::null_mut(), overlay.0, Box::new(|r| r)).is_none(), "no game window, nothing to follow");
    // what it does with each event, on this thread
    let on = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    FOLLOW.with(|f| *f.borrow_mut() = Some(FollowState { on: on.clone(), game: game.0, overlay: overlay.0, place: Box::new(|r| Rect { left: r.left, top: r.top, right: r.left + 400, bottom: r.top + 300 }) }));
    let send = |event: u32, h: HWND, object: i32| unsafe { on_window_event(std::ptr::null_mut(), event, h, object, 0, 0, 0) };
    send(EVENT_OBJECT_LOCATIONCHANGE, game.0, 0);
    send(EVENT_OBJECT_LOCATIONCHANGE, game.0, 1); // the caret, not the window
    send(EVENT_SYSTEM_FOREGROUND, game.0, 0);
    send(EVENT_SYSTEM_FOREGROUND, other.0, 0);
    send(EVENT_OBJECT_DESTROY, game.0, 0);
    send(0, game.0, 0);
    on.store(false, std::sync::atomic::Ordering::SeqCst);
    send(EVENT_SYSTEM_FOREGROUND, game.0, 0);
    FOLLOW.with(|f| *f.borrow_mut() = None);
    send(EVENT_SYSTEM_FOREGROUND, game.0, 0);
}
