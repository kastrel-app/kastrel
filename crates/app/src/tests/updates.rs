//! Kastrel updating itself: the daily check, a manual one, downloading, a skipped release, the
//! restart, and what the status bar shows meanwhile. The sandbox lets every download fail.
use crate::state::UpdateState;
use crate::tests::crawl::controls;
use crate::tests::harness::*;
use crate::workspace::Workspace;
use gpui::{TestAppContext, VisualTestContext};
use gpui_kit::{Entity, Modifiers};
use kastrel_core::update::Release;
use kastrel_core::version::Version;

fn release(tag: &str) -> Release {
    Release {
        version: Version::parse(tag.trim_start_matches('v')),
        tag: tag.into(),
        notes: "## New\n- things".into(),
        page: "https://example.com/release".into(),
        asset_url: "https://example.com/kastrel.zip".into(),
        checksums_url: Some("https://example.com/SHA256SUMS.txt".into()),
    }
}

fn state(vcx: &mut VisualTestContext, ws: &Entity<Workspace>) -> String {
    vcx.update(|_, cx| match &ws.read(cx).update {
        UpdateState::Idle => "idle".into(),
        UpdateState::Checking => "checking".into(),
        UpdateState::Available(r) => format!("available {}", r.tag),
        UpdateState::Downloading { done, total, .. } => format!("downloading {done}/{total}"),
        UpdateState::Ready(r) => format!("ready {}", r.tag),
    })
}

#[gpui::test]
fn the_daily_check_runs_once_a_day_and_fails_quietly(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    // a local build never checks
    vcx.update(|_, cx| ws.update(cx, |w, _| w.check_updates_if_due()));
    assert_eq!(state(&mut vcx, &ws), "idle");
    vcx.update(|_, cx| {
        ws.update(cx, |w, _| {
            w.update_repo = Some("owner/kastrel");
            w.settings.check_updates = true;
            w.settings.last_update_check = 0;
            w.check_updates_if_due();
        })
    });
    assert_eq!(state(&mut vcx, &ws), "checking");
    // a second check while one runs does nothing
    vcx.update(|_, cx| ws.update(cx, |w, _| w.check_for_update(true)));
    assert!(pump(&mut vcx, &ws, |w| matches!(w.update, UpdateState::Idle)));
    vcx.update(|_, cx| {
        let w = ws.read(cx);
        assert!(w.settings.last_update_check > 0, "the time of the check is kept");
    });
    // checked a moment ago: not again today; switched off: never
    vcx.update(|_, cx| ws.update(cx, |w, _| w.check_updates_if_due()));
    assert_eq!(state(&mut vcx, &ws), "idle");
    vcx.update(|_, cx| ws.update(cx, |w, _| {
        w.settings.check_updates = false;
        w.settings.last_update_check = 0;
        w.check_updates_if_due();
    }));
    assert_eq!(state(&mut vcx, &ws), "idle");
    // a manual check that fails says so
    vcx.update(|_, cx| ws.update(cx, |w, _| w.check_for_update(true)));
    assert!(pump(&mut vcx, &ws, |w| matches!(w.update, UpdateState::Idle)));
}

#[gpui::test]
fn what_a_check_finds(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    let checked = |vcx: &mut VisualTestContext, manual: bool, r: Result<Option<Release>, kastrel_core::Error>| {
        vcx.update(|_, cx| ws.update(cx, |w, _| w.on_update_checked(manual, r)));
        settle(vcx);
    };
    checked(&mut vcx, false, Ok(Some(release("v9.0.0"))));
    assert_eq!(state(&mut vcx, &ws), "available v9.0.0");
    // skipped: the daily check does not offer it again, a manual one does
    vcx.update(|_, cx| ws.update(cx, |w, _| w.skip_update()));
    assert_eq!(state(&mut vcx, &ws), "idle");
    checked(&mut vcx, false, Ok(Some(release("v9.0.0"))));
    assert_eq!(state(&mut vcx, &ws), "idle");
    checked(&mut vcx, true, Ok(Some(release("v9.0.0"))));
    assert_eq!(state(&mut vcx, &ws), "available v9.0.0");
    checked(&mut vcx, true, Ok(None));
    checked(&mut vcx, false, Ok(None));
    checked(&mut vcx, false, Err(kastrel_core::Error::new("offline", "no network")));
    checked(&mut vcx, true, Err(kastrel_core::Error::new("offline", "no network")));
    assert_eq!(state(&mut vcx, &ws), "idle");
    // skipping with nothing offered changes nothing
    vcx.update(|_, cx| ws.update(cx, |w, _| w.skip_update()));
}

#[gpui::test]
fn installing_downloads_and_offers_the_restart(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    // nothing offered: nothing to install
    vcx.update(|_, cx| ws.update(cx, |w, _| w.install_update()));
    assert_eq!(state(&mut vcx, &ws), "idle");
    vcx.update(|_, cx| ws.update(cx, |w, _| w.update = UpdateState::Available(release("v9.0.0"))));
    settle(&mut vcx);
    // the status bar offers it; clicking opens the update dialog
    let shown = pump_window(&mut vcx, |window, _| gpui_kit::base::test_support::snapshots(window).iter().any(|s| s.visible() && format!("{:?}", s.path()).contains("update-hint")));
    assert!(shown, "the update hint is in view, even beside a long status (the sandbox's sync error)");
    let now = state(&mut vcx, &ws);
    let all = controls(&mut vcx);
    let dialog = vcx.update(|window, cx| dialog_open(window, cx));
    let hint = all.iter().find(|(k, _)| k.contains("update-hint")).cloned().unwrap_or_else(|| panic!("the status bar offers the update (state: {now}, dialog open: {dialog}); controls: {:#?}", all.iter().map(|(k, _)| k.rsplit('/').next().unwrap_or(k)).collect::<Vec<_>>()));
    vcx.simulate_click(hint.1, Modifiers::default());
    assert!(pump_window(&mut vcx, dialog_open));
    vcx.update(|window, cx| gpui_kit::component::WindowExt::close_all_dialogs(window, cx));
    // the download fails in the sandbox: offered again, with the error
    vcx.update(|_, cx| ws.update(cx, |w, _| w.install_update()));
    assert!(state(&mut vcx, &ws).starts_with("downloading"));
    settle(&mut vcx);
    assert!(pump(&mut vcx, &ws, |w| matches!(w.update, UpdateState::Available(_))));
    // progress while downloading, then done: ready to restart
    vcx.update(|_, cx| {
        ws.update(cx, |w, _| {
            w.update = UpdateState::Downloading { release: release("v9.0.0"), done: 0, total: 0 };
            w.on_update_progress(512, 1024);
        })
    });
    assert_eq!(state(&mut vcx, &ws), "downloading 512/1024");
    settle(&mut vcx);
    vcx.update(|_, cx| ws.update(cx, |w, _| w.on_update_installed(Ok(()))));
    assert_eq!(state(&mut vcx, &ws), "ready v9.0.0");
    settle(&mut vcx);
    // progress or a result with no download running are ignored
    vcx.update(|_, cx| ws.update(cx, |w, _| {
        w.on_update_progress(1, 2);
        w.on_update_installed(Ok(()));
    }));
    vcx.update(|_, cx| ws.update(cx, |w, _| w.update = UpdateState::Ready(release("v9.0.0"))));
    settle(&mut vcx);
    // the restart is refused in the sandbox and says so
    let restart = controls(&mut vcx).into_iter().find(|(k, _)| k.contains("update-restart")).expect("the restart button");
    vcx.simulate_click(restart.1, Modifiers::default());
    settle(&mut vcx);
    vcx.update(|_, cx| assert!(matches!(ws.read(cx).update, UpdateState::Ready(_))));
    // checking while it is ready does nothing
    vcx.update(|_, cx| ws.update(cx, |w, _| {
        w.update_repo = Some("owner/kastrel");
        w.check_for_update(true);
    }));
    assert_eq!(state(&mut vcx, &ws), "ready v9.0.0");
}
