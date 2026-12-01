use super::*;
use crate::tests::{gz, http_server, Response};
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};

fn pkg_json(owner: &str, name: &str, versions: &[&str], cats: &[&str]) -> serde_json::Value {
    json!({
        "name": name,
        "full_name": format!("{owner}-{name}"),
        "owner": owner,
        "package_url": format!("https://thunderstore.io/c/x/p/{owner}/{name}/"),
        "date_updated": "2024-01-01T00:00:00Z",
        "categories": cats,
        "versions": versions.iter().enumerate().map(|(i, v)| json!({
            "name": name,
            "full_name": format!("{owner}-{name}-{v}"),
            "description": if i == 0 { "latest description" } else if i == 1 { "latest description" } else { "old description" },
            "icon": "icon.png",
            "version_number": v,
            "dependencies": [],
            "download_url": if i == 2 { "https://elsewhere/x.zip".to_string() } else { default_download_url(owner, name, v) },
            "downloads": 10,
            "website_url": "https://example.invalid",
            "is_active": true,
            "file_size": 100,
        })).collect::<Vec<_>>(),
    })
}

fn pkg(owner: &str, name: &str) -> Package {
    serde_json::from_value(pkg_json(owner, name, &["1.0.0"], &[])).unwrap()
}

#[test]
fn cdn_selection_labels_and_params() {
    // the only test touching the process-wide CDN choice
    let ok = http_server(|_| Response::ok("ok"));
    let dead = http_server(|_| Response::status(503, "down"));
    let calls = AtomicUsize::new(0);
    let picked = check_cdn_with(&|host| {
        calls.fetch_add(1, Ordering::SeqCst);
        if host == CDNS[0] { format!("{dead}/healthz") } else { format!("{ok}/healthz") }
    })
    .unwrap();
    assert_eq!(picked, CDNS[1]);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(preferred_cdn(), Some(CDNS[1]));
    assert_eq!(cdn_label(), format!("Mirror #1 ({})", CDNS[1]));
    assert!(add_cdn_param("https://a/b?x=1").ends_with(&format!("cdn={}", CDNS[1])));
    assert_eq!(replace_cdn_host("https://a/b"), format!("https://{}/b", CDNS[1]));
    assert_eq!(toggle_cdn(), CDNS[2]);
    assert_eq!(toggle_cdn(), CDNS[0]);
    assert_eq!(cdn_label(), format!("Main CDN ({})", CDNS[0]));
    *PREFERRED_CDN.write().unwrap() = None;
    assert_eq!(cdn_label(), format!("Main CDN ({})", CDNS[0]));
    assert_eq!(add_cdn_param("https://a/b"), "https://a/b");
    assert_eq!(replace_cdn_host("https://a/b"), "https://a/b");
    assert_eq!(toggle_cdn(), CDNS[1]);
    // every CDN down
    let e = check_cdn_with(&|_| format!("{dead}/healthz")).unwrap_err();
    assert_eq!(e.title, "Can't reach content delivery networks");
    *PREFERRED_CDN.write().unwrap() = None;
}

#[test]
fn cdn_params_for_a_given_cdn() {
    assert_eq!(add_cdn_param_for("https://a/b?x=1&cdn=old", Some("c.io")), "https://a/b?x=1&cdn=c.io");
    assert_eq!(add_cdn_param_for("not a url", Some("c.io")), "not a url");
    assert_eq!(add_cdn_param_for("https://a/b", None), "https://a/b");
    assert_eq!(replace_cdn_host_for("https://a/b?q=1", Some("c.io")), "https://c.io/b?q=1");
    assert_eq!(replace_cdn_host_for("not a url", Some("c.io")), "not a url");
    assert_eq!(replace_cdn_host_for("https://a/b", None), "https://a/b");
    let _ = agent();
}

#[test]
fn package_list_orders_slims_and_finds() {
    let mut a: Package = serde_json::from_value(pkg_json("A", "Alpha", &["2.0.0", "1.0.0", "0.1.0"], &["Tools", "Modpacks"])).unwrap();
    a.is_pinned = false;
    let mut b = pkg("B", "Beta");
    b.is_pinned = true;
    let mut c = pkg("C", "Gamma");
    c.is_deprecated = true;
    let mut d = pkg("D", "Delta");
    d.date_updated = "2025-01-01".into();
    let empty = Package { versions: vec![], ..pkg("E", "Empty") };
    let list = PackageList::new(vec![a, b, c, d, empty], Some("h".into()), None);
    assert_eq!(list.len(), 4);
    assert!(!list.is_empty());
    assert!(PackageList::default().is_empty());
    let names: Vec<&str> = list.packages.iter().map(|p| p.full_name.as_str()).collect();
    assert_eq!(names, vec!["B-Beta", "D-Delta", "A-Alpha", "C-Gamma"]);
    assert_eq!(list.categories, vec!["Modpacks".to_string(), "Tools".to_string()]);
    let alpha = list.get("A-Alpha").unwrap();
    assert!(alpha.is_modpack());
    assert!(!list.get("B-Beta").unwrap().is_modpack());
    assert_eq!(alpha.total_downloads, 30);
    assert_eq!(alpha.latest().version_number, "2.0.0");
    let v1 = alpha.version("1.0.0").unwrap();
    // slimmed: same description as latest dropped, default url dropped, derived names dropped
    assert!(v1.description.is_empty() && v1.download_url.is_empty() && v1.icon.is_empty() && v1.name.is_empty());
    assert_eq!(alpha.description_of(v1), "latest description");
    assert_eq!(alpha.download_url(v1), default_download_url("A", "Alpha", "1.0.0"));
    let v0 = alpha.version("0.1.0").unwrap();
    assert_eq!(alpha.description_of(v0), "old description");
    assert_eq!(alpha.download_url(v0), "https://elsewhere/x.zip");
    assert!(alpha.version("9.9.9").is_none());
    assert!(list.get("nope").is_none());
    // a package without versions slims to nothing
    let mut none = Package { versions: vec![], ..pkg("X", "Y") };
    none.slim();
}

#[test]
fn local_db_roundtrip() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("db");
    assert!(!has_local_cache(&dir, "k"));
    assert!(load_local(&dir, "k").is_none());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(db_file(&dir, "k"), serde_json::to_string(&vec![pkg("A", "B")]).unwrap()).unwrap();
    // no meta yet: still loads, without hash
    let l = load_local(&dir, "k").unwrap();
    assert_eq!(l.len(), 1);
    assert!(l.hash.is_none());
    touch_meta(&dir, "k", "abc").unwrap();
    assert!(has_local_cache(&dir, "k"));
    let l = load_local(&dir, "k").unwrap();
    assert_eq!(l.hash.as_deref(), Some("abc"));
    assert!(l.updated.is_some());
    std::fs::write(db_file(&dir, "k"), "garbage").unwrap();
    assert!(load_local(&dir, "k").is_none());
    reset_local(&dir, "k");
    assert!(!has_local_cache(&dir, "k"));
}

#[test]
fn exclusions_default_and_refresh() {
    assert!(exclusions().contains("ebkr-r2modman"));
    // an empty list and an unreachable server leave the list as it is
    let empty = http_server(|_| Response::ok("\n \n"));
    refresh_exclusions_from(&format!("{empty}/x"));
    refresh_exclusions_from(&format!("{}/x", http_server(|_| Response::status(404, ""))));
    assert!(exclusions().contains("ebkr-r2modman"));
    // keep the bundled names in, other tests filter by them
    let mut text = BUNDLED_EXCLUSIONS.join("\n");
    text.push_str("\r\nTest-Excluded\n");
    let srv = http_server(move |_| Response::ok(text.clone()));
    refresh_exclusions_from(&format!("{srv}/x"));
    let e = exclusions();
    assert!(e.contains("Test-Excluded") && e.contains("ebkr-r2modman"));
}

#[test]
fn gunzip_retry_and_progress_labels() {
    assert_eq!(gunzip(b"plain").unwrap(), b"plain");
    assert_eq!(gunzip(&gz(b"zipped")).unwrap(), b"zipped");
    assert!(gunzip(&[0x1f, 0x8b, 1, 2, 3]).is_err());
    assert_eq!(sha256_hex(b"").len(), 64);
    let mut n = 0;
    let r: Result<u32> = retry(3, Duration::from_millis(1), || {
        n += 1;
        if n < 2 { Err(Error::msg("again")) } else { Ok(n) }
    });
    assert_eq!(r.unwrap(), 2);
    let r: Result<u32> = retry(2, Duration::from_millis(1), || Err(Error::msg("never")));
    assert_eq!(r.unwrap_err().message, "never");
    assert!(SyncProgress::CheckingIndex.label().contains("Checking"));
    assert_eq!(SyncProgress::Loading { done: 1, total: 4 }.label(), "Loading latest mod list from Thunderstore: 25%");
    assert!(SyncProgress::Loading { done: 0, total: 0 }.label().ends_with("0%"));
    assert!(SyncProgress::Pruning.label().contains("Pruning"));
    assert!(SyncProgress::Processing.label().contains("Processing"));
}

#[test]
fn sync_downloads_chunks_and_skips_unchanged() {
    let chunk1 = serde_json::to_vec(&vec![pkg_json("A", "One", &["1.0.0"], &[]), pkg_json("ebkr", "r2modman", &["1.0.0"], &[])]).unwrap();
    let chunk2 = serde_json::to_vec(&vec![pkg_json("B", "Two", &["1.0.0"], &[]), json!({"name": "N", "full_name": "N-N", "owner": "N", "versions": []})]).unwrap();
    let base = std::sync::Arc::new(std::sync::OnceLock::<String>::new());
    let b2 = base.clone();
    let srv = http_server(move |r| {
        let base = b2.get().unwrap();
        match r.path.as_str() {
            "/index" => Response::ok(gz(&serde_json::to_vec(&vec![format!("{base}/c1"), format!("{base}/c2")]).unwrap())),
            "/c1" => Response::ok(gz(&chunk1)),
            "/c2" => Response::ok(chunk2.clone()),
            "/empty" => Response::ok(gz(b"[]")),
            "/badindex" => Response::ok(gz(b"{")),
            "/missingchunk" => Response::ok(gz(&serde_json::to_vec(&vec![format!("{base}/nope")]).unwrap())),
            "/badchunkindex" => Response::ok(gz(&serde_json::to_vec(&vec![format!("{base}/badchunk")]).unwrap())),
            "/badchunk" => Response::ok(gz(b"not json")),
            _ => Response::status(404, "no"),
        }
    });
    base.set(srv.clone()).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("db");
    let seen = std::sync::Mutex::new(vec![]);
    let progress = |p: SyncProgress| seen.lock().unwrap().push(p.label());
    let w = Duration::from_millis(1);
    let list = sync_with(&db, "k", &format!("{srv}/index"), false, &progress, None, w).unwrap().unwrap();
    let names: Vec<&str> = list.packages.iter().map(|p| p.full_name.as_str()).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(list.get("A-One").is_some() && list.get("B-Two").is_some());
    assert!(list.hash.is_some() && list.updated.is_some());
    assert!(seen.lock().unwrap().len() >= 5);
    assert!(has_local_cache(&db, "k"));
    assert_eq!(load_local(&db, "k").unwrap().len(), 2);
    // same index again: nothing to do, unless forced
    assert!(sync_with(&db, "k", &format!("{srv}/index"), false, &progress, None, w).unwrap().is_none());
    assert!(sync_with(&db, "k", &format!("{srv}/index"), true, &progress, None, w).unwrap().is_some());
    // broken inputs
    let e = sync_with(&db, "k", &format!("{srv}/empty"), false, &progress, None, w).unwrap_err();
    assert_eq!(e.message, "The index is empty");
    let e = sync_with(&db, "k", &format!("{srv}/badindex"), false, &progress, None, w).unwrap_err();
    assert_eq!(e.title, "Failed to read mod list index");
    let e = sync_with(&db, "k", &format!("{srv}/missingchunk"), false, &progress, None, w).unwrap_err();
    assert!(e.message.starts_with("Only 0 out of 1 parts"), "{}", e.message);
    let e = sync_with(&db, "k", &format!("{srv}/badchunkindex"), false, &progress, None, w).unwrap_err();
    assert_eq!(e.title, "Failed to parse mod list");
    let e = sync_with(&db, "k", &format!("{srv}/gone"), false, &progress, None, w).unwrap_err();
    assert_eq!(e.title, "Not found");
}

#[test]
fn markdown_fetch() {
    let srv = http_server(|r| {
        if r.path.contains("/README/") {
            Response::ok(r##"{"markdown":"# Hi"}"##)
        } else if r.path.contains("/CHANGELOG/") {
            Response::ok(r#"{"html":"<p>x</p>"}"#)
        } else if r.path.contains("/EMPTY/") {
            Response::ok("{}")
        } else if r.path.contains("/BAD/") {
            Response::ok("not json")
        } else {
            Response::status(404, "")
        }
    });
    assert_eq!(fetch_markdown_from(&srv, "o", "n", "1.0.0", "README").unwrap(), "# Hi");
    assert_eq!(fetch_markdown_from(&srv, "o", "n", "1.0.0", "CHANGELOG").unwrap(), "<p>x</p>");
    assert_eq!(fetch_markdown_from(&srv, "o", "n", "1.0.0", "EMPTY").unwrap_err().message, "Empty response");
    assert_eq!(fetch_markdown_from(&srv, "o", "n", "1.0.0", "BAD").unwrap_err().title, "Unable to fetch BAD");
    assert_eq!(fetch_markdown_from(&srv, "o", "n", "1.0.0", "OTHER").unwrap_err().title, "Not found");
}

#[test]
fn filter_and_sort() {
    let mk = |owner: &str, name: &str, cats: &[&str]| -> Package {
        serde_json::from_value(pkg_json(owner, name, &["1.0.0"], cats)).unwrap()
    };
    let mut a = mk("Zed", "Apple_Tool", &["Tools"]);
    a.rating_score = 5;
    a.date_updated = "2023".into();
    let mut b = mk("Bob", "banana", &["Tools", "Audio"]);
    b.rating_score = 9;
    b.date_updated = "2025".into();
    b.versions[0].downloads = 1000;
    let mut c = mk("Apple", "Cherry", &["Audio"]);
    c.has_nsfw_content = true;
    let mut d = mk("Dee", "Date", &["Misc"]);
    d.is_deprecated = true;
    let mut e = mk("Eve", "AppleTool", &[]);
    e.versions[0].description = "mentions apple tool".into();
    let list = PackageList::new(vec![a, b, c, d, e], None, None);
    let names = |f: &OnlineFilter| apply_filter(&list, f).iter().map(|p| p.full_name.clone()).collect::<Vec<_>>();
    let all = OnlineFilter { allow_nsfw: true, show_deprecated: true, ..Default::default() };
    assert_eq!(names(&all).len(), 5);
    assert_eq!(names(&OnlineFilter::default()).len(), 3);
    assert_eq!(names(&OnlineFilter { sort: SortStyle::LastUpdated, ..all.clone() })[0], "Bob-banana");
    assert_eq!(names(&OnlineFilter { sort: SortStyle::Alphabetical, ..all.clone() })[0], "Zed-Apple_Tool");
    assert_eq!(names(&OnlineFilter { sort: SortStyle::DownloadCount, ..all.clone() })[0], "Bob-banana");
    assert_eq!(names(&OnlineFilter { sort: SortStyle::Rating, ..all.clone() })[0], "Bob-banana");
    assert_eq!(names(&OnlineFilter { sort: SortStyle::Rating, reverse: true, ..all.clone() })[4], "Bob-banana");
    assert_eq!(names(&OnlineFilter { any_of: vec!["Audio".into()], ..all.clone() }).len(), 2);
    assert_eq!(names(&OnlineFilter { all_of: vec!["Audio".into(), "Tools".into()], ..all.clone() }), vec!["Bob-banana"]);
    assert_eq!(names(&OnlineFilter { none_of: vec!["Tools".into()], ..all.clone() }).len(), 3);
    // relevance: exact name first, then owner, then soft name match, then the rest
    let r = names(&OnlineFilter { search: "apple".into(), ..all.clone() });
    assert_eq!(r[0], "Apple-Cherry", "{r:?}");
    let r = names(&OnlineFilter { search: "Apple_Tool".into(), ..all.clone() });
    assert_eq!(r, vec!["Zed-Apple_Tool", "Eve-AppleTool"]);
    let r = names(&OnlineFilter { search: "appletool".into(), ..all.clone() });
    assert_eq!(r[0], "Eve-AppleTool");
    let r = names(&OnlineFilter { search: "zed".into(), ..all.clone() });
    assert_eq!(r, vec!["Zed-Apple_Tool"]);
    let r = names(&OnlineFilter { search: "ze d".into(), ..all.clone() });
    assert_eq!(r, vec!["Zed-Apple_Tool"]);
    let r = names(&OnlineFilter { search: "eve".into(), ..all.clone() });
    assert_eq!(r, vec!["Eve-AppleTool"]);
    let r = names(&OnlineFilter { search: "Eve-AppleTool".into(), ..all.clone() });
    assert_eq!(r, vec!["Eve-AppleTool"]);
    let r = names(&OnlineFilter { search: "Ev e".into(), ..all.clone() });
    assert_eq!(r, vec!["Eve-AppleTool"]);
    let r = names(&OnlineFilter { search: "Apple Tool".into(), ..all.clone() });
    assert_eq!(r.len(), 2);
    let r = names(&OnlineFilter { search: "mentions".into(), ..all.clone() });
    assert_eq!(r, vec!["Eve-AppleTool"]);
    assert_eq!(search_keys("  A_b c "), vec!["a", "b", "c"]);
    for s in SortStyle::ALL {
        assert!(!s.label().is_empty());
    }
}
