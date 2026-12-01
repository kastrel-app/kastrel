use super::*;
use crate::tests::{http_server, package, zip_bytes, Response};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

fn combo(base: &str, full: &str, path: &str, size: u64) -> Combo {
    let mut p = package(full, &[("1.0.0", &[])], &[]);
    p.versions[0].download_url = format!("{base}{path}");
    p.versions[0].file_size = size;
    let p = Arc::new(p);
    Combo { version: p.versions[0].clone(), package: p }
}

#[test]
fn percent() {
    let p = |d, t| DownloadProgress { current: String::new(), downloaded: d, total: t, extracting: false }.percent();
    assert_eq!(p(0, 0), 100.0);
    assert_eq!(p(5, 10), 50.0);
    assert_eq!(p(20, 10), 100.0);
}

#[test]
fn downloads_extracts_and_marks_online() {
    let zip = zip_bytes(&[("manifest.json", b"{}"), ("plugins/a.dll", b"dll")]);
    let big = zip_bytes(&[("big.bin", &vec![7u8; 200_000])]);
    // the path without the `cdn` parameter another test may add for a moment
    let srv = http_server(move |r| match r.path.split('?').next().unwrap() {
        "/ok.zip" => Response::ok(zip.clone()),
        "/slow.zip" => Response { slow: true, ..Response::ok(big.clone()) },
        "/bad.zip" => Response::ok("not a zip"),
        _ => Response::status(404, ""),
    });
    let tmp = tempfile::tempdir().unwrap();
    let paths = Paths::new(tmp.path().join("root"), tmp.path().join("app"));
    let ok = combo(&srv, "A-Ok", "/ok.zip", 0);
    let slow = combo(&srv, "A-Slow", "/slow.zip", 10);
    assert!(!is_cached(&paths, "G", &ok));
    let seen = Mutex::new(vec![]);
    let cancel = AtomicBool::new(false);
    download_all(&paths, "G", &[ok.clone(), slow.clone()], false, &cancel, &|p| seen.lock().unwrap().push(p)).unwrap();
    assert!(is_cached(&paths, "G", &ok));
    assert!(paths.package_cache("G", "A-Ok", "1.0.0").join("plugins").join("a.dll").is_file());
    assert!(paths.online_marker("G", "A-Ok-1.0.0").exists());
    assert!(!paths.cache_dir("G").join("A-Ok").join("1.0.0.zip").exists());
    let seen = seen.into_inner().unwrap();
    assert!(seen.iter().any(|p| p.extracting));
    assert!(seen.iter().any(|p| !p.extracting && p.current == "Slow"), "a progress report while downloading");
    let last = seen.last().unwrap();
    assert_eq!(last.downloaded, last.total);
    // cached: nothing to do, unless the cache is ignored
    let calls = Mutex::new(0);
    download_all(&paths, "G", &[ok.clone()], false, &cancel, &|_| *calls.lock().unwrap() += 1).unwrap();
    assert_eq!(*calls.lock().unwrap(), 1);
    download_all(&paths, "G", &[ok], true, &cancel, &|_| {}).unwrap();

    let e = download_all(&paths, "G", &[combo(&srv, "A-Missing", "/missing.zip", 0)], false, &cancel, &|_| {}).unwrap_err();
    assert_eq!(e.title, "Failed to download A-Missing-1.0.0");
    let bad = combo(&srv, "A-Bad", "/bad.zip", 0);
    let e = download_all(&paths, "G", &[bad], false, &cancel, &|_| {}).unwrap_err();
    assert_eq!(e.title, "Failed to extract A-Bad-1.0.0");
    assert!(!paths.package_cache("G", "A-Bad", "1.0.0").exists());
}

#[test]
fn cancel_before_and_during() {
    let big = zip_bytes(&[("big.bin", &vec![1u8; 300_000])]);
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    let srv = http_server(move |_| {
        c2.store(true, Ordering::SeqCst);
        Response { slow: true, ..Response::ok(big.clone()) }
    });
    let tmp = tempfile::tempdir().unwrap();
    let paths = Paths::new(tmp.path().join("root"), tmp.path().join("app"));
    let c = combo(&srv, "A-Big", "/big.zip", 0);
    let e = download_all(&paths, "G", &[c.clone()], false, &cancel, &|_| {}).unwrap_err();
    assert_eq!(e.title, "Download cancelled");
    assert!(!paths.cache_dir("G").join("A-Big").join("1.0.0.zip").exists());
    // already cancelled: nothing is requested
    let e = download_all(&paths, "G", &[c], false, &cancel, &|_| {}).unwrap_err();
    assert_eq!(e.title, "Download cancelled");
}
