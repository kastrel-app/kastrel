//! Profiles: export as a file or a code, import from a file, a code or a plan, duplicate and
//! delete. The sandbox keeps the code upload and download from leaving the machine.
use crate::state::JobState;
use crate::tests::harness::{fixture, mod_entry, open, settle, Fixture, FOLDER};
use crate::tests::probe::{click, dialog_open, error_shown, has, wait, wait_ui};
use crate::workspace::Workspace;
use gpui::{TestAppContext, VisualTestContext};
use gpui_kit::Entity;
use kastrel_core::export::{self, ExportFormat};
use std::path::{Path, PathBuf};

fn with<R>(vcx: &mut VisualTestContext, ws: &Entity<Workspace>, f: impl FnOnce(&mut Workspace, &mut gpui_kit::Context<Workspace>) -> R) -> R {
    let r = vcx.update(|_, cx| ws.update(cx, f));
    settle(vcx);
    r
}

fn select(vcx: &mut VisualTestContext, ws: &Entity<Workspace>, profile: &str) {
    let p = profile.to_string();
    with(vcx, ws, move |w, cx| w.select_profile(&p, cx));
}

fn empty_profile(vcx: &mut VisualTestContext, ws: &Entity<Workspace>, f: &Fixture) {
    std::fs::create_dir_all(f.profile_dir("Empty")).unwrap();
    with(vcx, ws, |w, _| w.refresh_profiles());
    select(vcx, ws, "Empty");
    assert!(vcx.update(|_, cx| ws.read(cx).mods.is_empty()));
}

#[gpui::test]
fn empty_profile_cannot_be_exported(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    empty_profile(&mut vcx, &ws, &f);
    with(&mut vcx, &ws, |w, cx| w.export_file(cx));
    assert!(error_shown(&mut vcx));
    click(&mut vcx, "err-ok");
    with(&mut vcx, &ws, |w, cx| w.export_code(cx));
    assert!(error_shown(&mut vcx));
    assert!(!vcx.update(|_, cx| ws.read(cx).set.exporting));
}

#[gpui::test]
fn export_file_writes_where_chosen(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    let out = f.dir.path().join("out.r2z");
    // cancelled: nothing happens
    with(&mut vcx, &ws, |w, cx| w.export_file(cx));
    vcx.simulate_new_path_selection(|_| None);
    settle(&mut vcx);
    // chosen: the file appears there
    with(&mut vcx, &ws, |w, cx| w.export_file(cx));
    let o = out.clone();
    vcx.simulate_new_path_selection(move |dir| {
        assert!(dir.ends_with("exports"), "{}", dir.display());
        Some(o)
    });
    assert!(wait_ui(&mut vcx, 10, |_| out.exists()), "the export was written");
    let fmt = export::read_profile_file(&out).unwrap();
    assert_eq!(fmt.profile_name, "Default");
    assert_eq!(fmt.mods.len(), 3);
    // a place that cannot be written: an error
    let blocker = f.dir.path().join("blocker");
    std::fs::write(&blocker, "x").unwrap();
    with(&mut vcx, &ws, |w, cx| w.export_file(cx));
    vcx.simulate_new_path_selection(move |_| Some(blocker.join("sub").join("x.r2z")));
    assert!(wait_ui(&mut vcx, 10, error_shown), "writing into a file fails");
}

#[gpui::test]
fn export_code_fails_without_network(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    with(&mut vcx, &ws, |w, cx| w.export_code(cx));
    assert!(vcx.update(|_, cx| ws.read(cx).set.exporting) || error_shown(&mut vcx));
    assert!(wait(&mut vcx, &ws, 10, |w| !w.set.exporting), "the upload finished");
    assert!(wait_ui(&mut vcx, 5, error_shown), "the sandbox refused the upload");
    assert!(f.data().join(FOLDER).join("exports").join("Default.r2z").exists(), "the file was built first");
}

/// A profile file with LethalLib only, and a config, named `name`.
fn solo_file(f: &Fixture, name: &str) -> PathBuf {
    let src = f.dir.path().join("solo-src").join(name);
    std::fs::create_dir_all(src.join("BepInEx").join("config")).unwrap();
    std::fs::write(src.join("mods.yml"), mod_entry("Owner", "LethalLib", (0, 16, 0), true)).unwrap();
    std::fs::write(src.join("BepInEx").join("config").join("LethalLib.cfg"), "[A]\nb = 1\n").unwrap();
    let dest = f.dir.path().join(format!("{name}.r2z"));
    export::build_r2z_with(&src, name, &dest, None).unwrap();
    dest
}

#[gpui::test]
fn pick_import_file_opens_the_review(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    // cancelled
    with(&mut vcx, &ws, |w, cx| w.pick_import_file(cx));
    assert!(vcx.did_prompt_for_paths());
    vcx.simulate_path_prompt_response(|_| None);
    settle(&mut vcx);
    // nothing chosen at all
    with(&mut vcx, &ws, |w, cx| w.pick_import_file(cx));
    vcx.simulate_path_prompt_response(|_| Some(vec![]));
    settle(&mut vcx);
    assert!(!dialog_open(&mut vcx));
    // a profile file
    let file = solo_file(&f, "Solo");
    with(&mut vcx, &ws, |w, cx| w.pick_import_file(cx));
    vcx.simulate_path_prompt_response(move |_| Some(vec![file]));
    assert!(wait_ui(&mut vcx, 10, |v| has(v, "imp-go")), "the import review opened");
}

#[gpui::test]
fn import_code_fails_without_network(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    with(&mut vcx, &ws, |w, cx| w.import_code("01234567-89ab-cdef-0123-456789abcdef".into(), cx));
    // five tries a second apart, then the error
    assert!(wait_ui(&mut vcx, 15, error_shown), "the download failed");
}

fn seed_cache(ws: &Workspace) {
    let dir = ws.paths.package_cache(FOLDER, "Owner-LethalLib", "0.16.0");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("LethalLib.dll"), b"MZ").unwrap();
    std::fs::write(dir.join("manifest.json"), "{\"name\":\"LethalLib\",\"version_number\":\"0.16.0\",\"website_url\":\"\",\"description\":\"\",\"dependencies\":[]}").unwrap();
}

fn job_done(w: &Workspace) -> bool {
    w.set.importing.is_none() && w.jobs.last().is_some_and(|j| matches!(j.state, JobState::Done | JobState::Failed(_)))
}

fn import(vcx: &mut VisualTestContext, ws: &Entity<Workspace>, zip: &Path, target: &str, update: bool) {
    let fmt = export::read_profile_file(zip).unwrap();
    let (z, t) = (zip.to_path_buf(), target.to_string());
    with(vcx, ws, move |w, cx| w.run_import(z, fmt, t, update, cx));
    assert!(vcx.update(|_, cx| ws.read(cx).set.importing.is_some()) || vcx.update(|_, cx| job_done(ws.read(cx))));
    assert!(wait(vcx, ws, 20, job_done), "the import finished");
}

#[gpui::test]
fn run_import_installs_from_the_cache(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    let zip = solo_file(&f, "Solo");
    vcx.update(|_, cx| seed_cache(ws.read(cx)));
    // as a new profile
    import(&mut vcx, &ws, &zip, "Solo", false);
    assert!(matches!(vcx.update(|_, cx| ws.read(cx).jobs.last().unwrap().state.clone()), JobState::Done), "imported");
    assert_eq!(vcx.update(|_, cx| ws.read(cx).profile.clone()), "Solo");
    assert!(f.profile_dir("Solo").join("BepInEx").join("config").join("LethalLib.cfg").exists());
    // over an existing profile
    import(&mut vcx, &ws, &zip, "Friends", true);
    assert!(matches!(vcx.update(|_, cx| ws.read(cx).jobs.last().unwrap().state.clone()), JobState::Done));
    let mods = std::fs::read_to_string(f.profile_dir("Friends").join("mods.yml")).unwrap();
    assert!(mods.contains("LethalLib") && !mods.contains("MoreCompany"), "Friends was replaced:\n{mods}");
    assert!(!f.profile_dir("_profile_update").exists());
}

#[gpui::test]
fn run_import_fails_without_network(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    let zip = solo_file(&f, "Solo");
    // not in the download cache: it would have to come from the internet
    let cached = vcx.update(|_, cx| ws.read(cx).paths.package_cache(FOLDER, "Owner-LethalLib", "0.16.0"));
    let _ = std::fs::remove_dir_all(cached);
    import(&mut vcx, &ws, &zip, "Solo", false);
    assert!(matches!(vcx.update(|_, cx| ws.read(cx).jobs.last().unwrap().state.clone()), JobState::Failed(_)));
    assert!(!f.profile_dir("Solo").exists());
    assert!(wait_ui(&mut vcx, 5, error_shown));
}

#[gpui::test]
fn run_import_failing_install_cleans_up(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    let zip = solo_file(&f, "Solo");
    vcx.update(|_, cx| seed_cache(ws.read(cx)));
    // the configs cannot be read from a file that is not a zip
    let fmt = export::read_profile_file(&zip).unwrap();
    let broken = f.dir.path().join("broken.r2z");
    std::fs::write(&broken, "not a zip").unwrap();
    with(&mut vcx, &ws, move |w, cx| w.run_import(broken, fmt, "Solo".into(), false, cx));
    assert!(wait(&mut vcx, &ws, 20, job_done));
    assert!(matches!(vcx.update(|_, cx| ws.read(cx).jobs.last().unwrap().state.clone()), JobState::Failed(_)));
    assert!(!f.profile_dir("Solo").exists(), "the half-made profile was removed");
}

#[gpui::test]
fn run_import_needs_the_mod_list(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    let fmt = ExportFormat { profile_name: "X".into(), mods: vec![] };
    let jobs = vcx.update(|_, cx| ws.read(cx).jobs.len());
    with(&mut vcx, &ws, move |w, cx| {
        w.packages.clear();
        w.run_import(PathBuf::from("x.r2z"), fmt, "X".into(), false, cx)
    });
    assert_eq!(vcx.update(|_, cx| ws.read(cx).jobs.len()), jobs);
    let fmt = ExportFormat { profile_name: "X".into(), mods: vec![] };
    with(&mut vcx, &ws, move |w, cx| {
        w.game = None;
        w.run_import(PathBuf::from("x.r2z"), fmt, "X".into(), false, cx)
    });
    assert_eq!(vcx.update(|_, cx| ws.read(cx).jobs.len()), jobs);
}

#[gpui::test]
fn duplicate_names_the_copy(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    with(&mut vcx, &ws, |w, cx| w.duplicate_profile("Default", cx));
    assert_eq!(vcx.update(|_, cx| ws.read(cx).profile.clone()), "Default copy");
    assert!(f.profile_dir("Default copy").join("mods.yml").exists());
    with(&mut vcx, &ws, |w, cx| w.duplicate_profile("Default", cx));
    assert_eq!(vcx.update(|_, cx| ws.read(cx).profile.clone()), "Default copy 2");
    assert!(vcx.update(|_, cx| ws.read(cx).undo.len()) >= 2, "both can be undone");
    // a profile that is not there
    with(&mut vcx, &ws, |w, cx| w.duplicate_profile("Nobody", cx));
    assert!(error_shown(&mut vcx));
}

fn delete(vcx: &mut VisualTestContext, ws: &Entity<Workspace>, name: &str) {
    let n = name.to_string();
    vcx.update(|window, cx| ws.update(cx, |w, cx| w.confirm_delete_profile(n, window, cx)));
    settle(vcx);
    assert!(dialog_open(vcx));
    click(vcx, "c-ok");
}

#[gpui::test]
fn delete_moves_to_the_trash(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    // another profile: gone, the current one stays
    delete(&mut vcx, &ws, "Friends");
    assert!(!f.profile_dir("Friends").exists());
    assert_eq!(vcx.update(|_, cx| ws.read(cx).profile.clone()), "Default");
    assert!(!vcx.update(|_, cx| ws.read(cx).profiles.contains(&"Friends".to_string())));
    // the current one: Default is selected
    with(&mut vcx, &ws, |w, cx| w.duplicate_profile("Default", cx));
    delete(&mut vcx, &ws, "Default copy");
    assert_eq!(vcx.update(|_, cx| ws.read(cx).profile.clone()), "Default");
    // Default is cleared and made again
    delete(&mut vcx, &ws, "Default");
    assert!(vcx.update(|_, cx| ws.read(cx).mods.is_empty()));
    assert!(f.profile_dir("Default").exists());
    // cancelled: nothing happens
    vcx.update(|window, cx| ws.update(cx, |w, cx| w.confirm_delete_profile("Default".into(), window, cx)));
    settle(&mut vcx);
    click(&mut vcx, "c-cancel");
    assert!(!dialog_open(&mut vcx));
    // not there: an error
    delete(&mut vcx, &ws, "Nobody");
    assert!(error_shown(&mut vcx));
}
