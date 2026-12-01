//! One Kastrel at a time: the mutex, waiting for the previous one after an update, and the
//! inbox a second start leaves its arguments in. Uses mutex names of its own, never the real one.
use crate::instance::*;
use std::time::Duration;

fn name(tag: &str) -> String {
    format!("Local\\Kastrel-Test-{tag}-{}", std::process::id())
}

#[test]
fn the_first_holds_the_mutex_the_second_sees_it() {
    let n = name("mutex");
    assert!(!already_running_named(&n), "nobody holds it yet: this process takes it");
    assert!(already_running_named(&n), "a second look finds it held");
    // waiting for an instance that does not go away gives up after the timeout
    assert!(wait_for_previous_named(&n, Duration::from_millis(250)));
    // nobody holds a fresh one: no waiting
    assert!(!wait_for_previous_named(&name("free"), Duration::from_secs(1)));
}

#[test]
fn arguments_are_handed_over_through_the_inbox() {
    let dir = tempfile::tempdir().unwrap();
    assert!(drain(dir.path()).is_empty(), "no inbox yet");
    forward(dir.path(), &["ror2mm://v1/install/thunderstore.io/A/B/1.0.0/".to_string()]);
    forward(dir.path(), &[]);
    // something that is not a message is dropped
    std::fs::write(inbox_dir(dir.path()).join("broken.json"), "not json").unwrap();
    std::fs::write(inbox_dir(dir.path()).join("other.txt"), "ignored").unwrap();
    let mut got = drain(dir.path());
    got.sort();
    assert_eq!(got, vec![vec![], vec!["ror2mm://v1/install/thunderstore.io/A/B/1.0.0/".to_string()]]);
    assert!(drain(dir.path()).is_empty(), "each message is taken once");
    assert!(inbox_dir(dir.path()).join("other.txt").exists());
}

#[test]
fn the_logo_is_drawn_in_the_accent() {
    let px = crate::logo::logo_rgba(32, (200, 100, 50));
    assert_eq!(px.len(), 32 * 32 * 4);
    // the corner is outside the rounded square, the middle of the left edge inside it
    assert_eq!(px[3], 0);
    let mid = ((16 * 32 + 2) * 4) as usize;
    assert_eq!(&px[mid..mid + 4], &[200, 100, 50, 255]);
    // the tray icon (Windows only so far) is the same logo
    #[cfg(windows)]
    assert_eq!(crate::tray::icon_rgba(16, (1, 2, 3)), crate::logo::logo_rgba(16, (1, 2, 3)));
}
