//! What is left around the pages: the image cache against a server on this machine, the
//! downloads page with jobs that failed, and the buttons on a game's card on the home page.
use crate::images::Images;
use crate::state::{Job, JobState, Page};
use crate::tests::crawl::controls;
use crate::tests::harness::*;
use gpui::TestAppContext;
use gpui_kit::{point, px, Modifiers};
use std::io::{Read, Write};
use std::time::{Duration, Instant};

/// A web server on this machine answering `/ok.png` with a few bytes, `/empty.png` with
/// nothing and anything else with 404. Returns its address.
fn server() -> String {
    kastrel_core::sandbox::enable();
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let mut s = s;
            let mut buf = [0u8; 2048];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let (status, body): (&str, &[u8]) = if req.starts_with("GET /ok.png") {
                ("200 OK", b"\x89PNG fake")
            } else if req.starts_with("GET /empty.png") {
                ("200 OK", b"")
            } else {
                ("404 Not Found", b"")
            };
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = s.write_all(body);
        }
    });
    format!("http://{addr}")
}

#[test]
fn images_are_fetched_once_and_kept() {
    let base = server();
    let dir = tempfile::tempdir().unwrap();
    let mut img = Images::new(dir.path().to_path_buf());
    let (ok, empty, missing) = (format!("{base}/ok.png"), format!("{base}/empty.png"), format!("{base}/missing.png"));
    assert!(img.get("").is_none(), "no address, no picture");
    for u in [&ok, &empty, &missing] {
        assert!(img.get(u).is_none(), "fetched in the background first");
        assert!(img.get(u).is_none(), "asked again while loading: still nothing, no second fetch");
    }
    let start = Instant::now();
    let mut changed = false;
    while start.elapsed() < Duration::from_secs(20) && !(img.get(&ok).is_some() && img.failed(&empty) && img.failed(&missing)) {
        changed |= img.poll();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(changed);
    let path = img.get(&ok).expect("the picture is there");
    assert!(path.exists());
    assert!(img.failed(&empty) && img.failed(&missing));
    assert!(!img.poll(), "nothing new");
    // a fresh cache over the same folder finds it on disk
    let mut again = Images::new(dir.path().to_path_buf());
    assert_eq!(again.get(&ok), Some(path));
}

#[gpui::test]
fn the_downloads_page_with_failed_and_finished_jobs(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    vcx.update(|_, cx| {
        ws.update(cx, |w, cx| {
            let list = w.packages().unwrap();
            let combo = kastrel_core::deps::Combo::latest(list.get("Owner-LethalLib").unwrap());
            for (id, state) in [
                (1, JobState::Failed(kastrel_core::Error::new("Download failed", "no network"))),
                (2, JobState::Downloading { name: "LethalLib".into(), pct: 100., total: 1024, extracting: true }),
                (3, JobState::Queued),
                (4, JobState::Done),
            ] {
                w.jobs.push(Job { id, title: format!("Job {id}"), game: GAME.into(), profile: "Default".into(), combos: vec![combo.clone()], state });
            }
            w.next_job = 5;
            w.navigate(Page::Downloads, cx);
        })
    });
    settle(&mut vcx);
    // Retry queues the failed job again: from the cache it installs at once
    let retry = controls(&mut vcx).into_iter().find(|(k, _)| k.contains("retry#")).expect("a Retry button");
    vcx.simulate_click(retry.1, Modifiers::default());
    assert!(pump(&mut vcx, &ws, |w| w.jobs.iter().any(|j| j.id == 5 && matches!(j.state, JobState::Done))));
    // Open profile on a finished one goes back to it
    let open_profile = controls(&mut vcx).into_iter().find(|(k, _)| k.contains("open#")).expect("an Open profile button");
    vcx.simulate_click(open_profile.1, Modifiers::default());
    settle(&mut vcx);
    vcx.update(|_, cx| assert_eq!(ws.read(cx).current_page(), Page::Installed));
}

#[gpui::test]
fn a_game_cards_buttons_on_the_home_page(cx: &mut TestAppContext) {
    for (button, page) in [("hm-", Page::Installed), ("hs-", Page::Settings), ("hp-", Page::Installed)] {
        let f = fixture();
        let (ws, mut vcx) = open(&f, cx);
        vcx.update(|_, cx| ws.update(cx, |w, cx| w.navigate(Page::Home, cx)));
        settle(&mut vcx);
        // the buttons show while the pointer is over the card
        let card = crate::tests::probe::bounds(&mut vcx, &format!("card-{GAME}")).expect("the game's card").center();
        vcx.simulate_mouse_move(card, None, Modifiers::default());
        settle(&mut vcx);
        let b = controls(&mut vcx).into_iter().find(|(k, _)| k.contains(&format!("\"{button}{GAME}\""))).unwrap();
        vcx.simulate_click(b.1, Modifiers::default());
        settle(&mut vcx);
        vcx.update(|_, cx| assert_eq!(ws.read(cx).current_page(), page, "{button}"));
        if button == "hp-" {
            assert!(pump(&mut vcx, &ws, |w| w.running.is_some()), "Play starts the game");
        }
    }
}
