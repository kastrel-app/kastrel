//! Every dialog, opened over the made-up app folder, with each of its buttons pressed and its
//! fields filled. The sandbox keeps the downloads, uploads and launches inside.
use crate::state::{Page, UpdateState};
use crate::tests::harness::{fixture, open, settle, Fixture, FOLDER};
use crate::tests::probe::{bounds, click, click_label, dialog_open, enabled, error_shown, find, has, wait, wait_ui};
use crate::workspace::Workspace;
use gpui::{TestAppContext, VisualTestContext};
use gpui_kit::{App, Entity, Modifiers, Window};
use kastrel_core::export::{self, ExportFormat};
use kastrel_core::settings::Level;
use kastrel_core::Error;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

fn win(cx: &mut TestAppContext) -> (Fixture, Entity<Workspace>, VisualTestContext) {
    let f = fixture();
    let (ws, vcx) = open(&f, cx);
    (f, ws, vcx)
}

/// Lets the dialog's entrance animation finish, so what is clicked stays where it was drawn.
fn calm(vcx: &mut VisualTestContext) {
    vcx.executor().advance_clock(std::time::Duration::from_millis(600));
    settle(vcx);
}

/// Opens a dialog with `f` and lets it draw (deferred ones need the extra round).
fn show(vcx: &mut VisualTestContext, ws: &Entity<Workspace>, f: impl FnOnce(Entity<Workspace>, &mut Window, &mut App)) {
    let ws = ws.clone();
    vcx.update(move |window, cx| f(ws, window, cx));
    settle(vcx);
    settle(vcx);
    calm(vcx);
}

fn with<R>(vcx: &mut VisualTestContext, ws: &Entity<Workspace>, f: impl FnOnce(&mut Workspace, &mut gpui_kit::Context<Workspace>) -> R) -> R {
    let r = vcx.update(|_, cx| ws.update(cx, f));
    settle(vcx);
    r
}

fn read<R>(vcx: &mut VisualTestContext, ws: &Entity<Workspace>, f: impl FnOnce(&Workspace) -> R) -> R {
    vcx.update(|_, cx| f(ws.read(cx)))
}

fn clipboard(vcx: &mut VisualTestContext) -> String {
    vcx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default()
}

/// The text fields shown, top to bottom.
fn inputs(vcx: &mut VisualTestContext) -> Vec<gpui_kit::Point<gpui_kit::Pixels>> {
    let mut all = find(vcx, "input");
    // only the dialog's, not the page's behind it
    all.retain(|s| format!("{:?}", s.path()).contains("dialog-instance"));
    all.sort_by(|a, b| (a.bounds().origin.y, a.bounds().origin.x).partial_cmp(&(b.bounds().origin.y, b.bounds().origin.x)).unwrap());
    all.into_iter().map(|s| s.bounds().center()).collect()
}

/// Replaces the text of the `nth` field shown.
fn fill(vcx: &mut VisualTestContext, nth: usize, text: &str) {
    let all = inputs(vcx);
    let at = *all.get(nth).unwrap_or_else(|| panic!("only {} fields", all.len()));
    vcx.simulate_click(at, Modifiers::default());
    settle(vcx);
    vcx.simulate_keystrokes("secondary-a backspace");
    if !text.is_empty() {
        vcx.simulate_input(text);
    }
    settle(vcx);
}

/// Replaces the text of the field that has the focus.
fn retype(vcx: &mut VisualTestContext, text: &str) {
    vcx.simulate_keystrokes("secondary-a backspace");
    if !text.is_empty() {
        vcx.simulate_input(text);
    }
    settle(vcx);
}

// ---------------------------------------------------------------- simple ones

#[gpui::test]
fn error_copies_and_closes(cx: &mut TestAppContext) {
    let (_f, ws, mut vcx) = win(cx);
    show(&mut vcx, &ws, |_, window, cx| super::error(Error::new("Title", "Message").with_solution("Do this"), window, cx));
    click(&mut vcx, "err-copy");
    assert_eq!(clipboard(&mut vcx), "Title\nMessage\nDo this");
    click(&mut vcx, "err-ok");
    assert!(!dialog_open(&mut vcx));
    show(&mut vcx, &ws, |_, window, cx| super::error(Error::new("Plain", "No solution"), window, cx));
    click(&mut vcx, "err-copy");
    assert_eq!(clipboard(&mut vcx), "Plain\nNo solution\n");
}

#[gpui::test]
fn confirm_runs_only_on_ok(cx: &mut TestAppContext) {
    let (_f, ws, mut vcx) = win(cx);
    let ran = Rc::new(Cell::new(0));
    for danger in [false, true] {
        let r = ran.clone();
        show(&mut vcx, &ws, move |_, window, cx| super::confirm(window, cx, "Sure?".into(), "Body".into(), "Go", danger, move |_, _| r.set(r.get() + 1)));
        click(&mut vcx, "c-cancel");
        assert_eq!(ran.get(), if danger { 1 } else { 0 });
        let r = ran.clone();
        show(&mut vcx, &ws, move |_, window, cx| super::confirm(window, cx, "Sure?".into(), "Body".into(), "Go", danger, move |_, _| r.set(r.get() + 1)));
        click(&mut vcx, "c-ok");
        assert!(!dialog_open(&mut vcx));
    }
    assert_eq!(ran.get(), 2);
}

#[gpui::test]
fn exported_code_copies_again(cx: &mut TestAppContext) {
    let (_f, ws, mut vcx) = win(cx);
    show(&mut vcx, &ws, |_, window, cx| super::exported_code("abc-code".into(), window, cx));
    click(&mut vcx, "code-copy");
    assert_eq!(clipboard(&mut vcx), "abc-code");
    click(&mut vcx, "code-done");
    assert!(!dialog_open(&mut vcx));
}

const CODE: &str = "01234567-89ab-cdef-0123-456789abcdef";

#[gpui::test]
fn import_code_accepts_only_codes(cx: &mut TestAppContext) {
    let (_f, ws, mut vcx) = win(cx);
    show(&mut vcx, &ws, super::import_code);
    assert!(!enabled(&mut vcx, "ic-ok"), "nothing typed yet");
    // the field has the focus: typing goes there
    vcx.simulate_input("not a code");
    settle(&mut vcx);
    assert!(!enabled(&mut vcx, "ic-ok"));
    vcx.simulate_keystrokes("enter");
    settle(&mut vcx);
    assert!(dialog_open(&mut vcx), "Enter on a wrong code does nothing");
    retype(&mut vcx, CODE);
    assert!(enabled(&mut vcx, "ic-ok"));
    click(&mut vcx, "ic-ok");
    // (the download the sandbox refuses brings up an error dialog a few seconds later)
    calm(&mut vcx);
    assert!(!has(&mut vcx, "ic-ok"));
}

#[gpui::test]
fn import_code_enter_sends_and_cancel_closes(cx: &mut TestAppContext) {
    let (_f, ws, mut vcx) = win(cx);
    show(&mut vcx, &ws, super::import_code);
    click(&mut vcx, "ic-cancel");
    calm(&mut vcx);
    assert!(!dialog_open(&mut vcx));
    show(&mut vcx, &ws, super::import_code);
    fill(&mut vcx, 0, CODE);
    vcx.simulate_keystrokes("enter");
    settle(&mut vcx);
    calm(&mut vcx);
    assert!(!has(&mut vcx, "ic-ok"));
}

// ---------------------------------------------------------------- import review

/// The fixture's Default profile as a Kastrel file with emoji and banner.
fn default_file(f: &Fixture, extras: bool) -> PathBuf {
    let dir = f.profile_dir("Default");
    if extras {
        let meta = kastrel_core::profile::meta_dir(&dir);
        std::fs::create_dir_all(&meta).unwrap();
        image::RgbImage::from_pixel(40, 10, image::Rgb([1, 2, 3])).save(meta.join("banner-1.png")).unwrap();
        kastrel_core::profile::save_meta(&dir, &kastrel_core::profile::ProfileMeta { emoji: Some("🎮".into()), banner: Some("banner-1.png".into()), ..Default::default() }).unwrap();
    }
    let dest = f.dir.path().join(if extras { "kastrel.r2z" } else { "plain.r2z" });
    export::build_r2z_with(&dir, "Default", &dest, None).unwrap();
    dest
}

fn review(vcx: &mut VisualTestContext, ws: &Entity<Workspace>, zip: PathBuf, fmt: ExportFormat) {
    show(vcx, ws, move |ws, window, cx| super::import_review(ws, zip, fmt, window, cx));
}

#[gpui::test]
fn import_review_as_new_profile(cx: &mut TestAppContext) {
    let (f, ws, mut vcx) = win(cx);
    let zip = default_file(&f, true);
    let fmt = export::read_profile_file(&zip).unwrap();
    review(&mut vcx, &ws, zip, fmt);
    // Default exists, so the name offered is Default 2
    assert!(enabled(&mut vcx, "imp-go"));
    // a name in use cannot be imported to
    fill(&mut vcx, 0, "Friends");
    assert!(!enabled(&mut vcx, "imp-go"));
    fill(&mut vcx, 0, "");
    assert!(!enabled(&mut vcx, "imp-go"));
    fill(&mut vcx, 0, "Imported here");
    assert!(enabled(&mut vcx, "imp-go"));
    click(&mut vcx, "imp-go");
    assert!(!dialog_open(&mut vcx));
    assert_eq!(read(&mut vcx, &ws, |w| w.set.importing.clone()), Some("Imported here".to_string()));
    assert_eq!(read(&mut vcx, &ws, |w| w.current_page()), Page::Downloads);
}

#[gpui::test]
fn import_review_over_an_existing_profile(cx: &mut TestAppContext) {
    let (f, ws, mut vcx) = win(cx);
    let zip = default_file(&f, false);
    let fmt = export::read_profile_file(&zip).unwrap();
    review(&mut vcx, &ws, zip, fmt);
    click(&mut vcx, "imp-upd");
    assert!(!has(&mut vcx, "input") || inputs(&mut vcx).is_empty(), "no name to type when updating");
    click(&mut vcx, "imp-target");
    click_label(&mut vcx, "Friends");
    // the target menu closes with an animation: let it, so the next clicks land
    calm(&mut vcx);
    click(&mut vcx, "imp-new");
    click(&mut vcx, "imp-upd");
    calm(&mut vcx);
    click(&mut vcx, "imp-go");
    assert!(!dialog_open(&mut vcx));
    assert_eq!(read(&mut vcx, &ws, |w| w.set.importing.clone()), Some("Friends".to_string()));
    // cancelled: nothing
    let zip = default_file(&f, false);
    let fmt = export::read_profile_file(&zip).unwrap();
    review(&mut vcx, &ws, zip, fmt);
    click(&mut vcx, "imp-cancel");
    assert!(!dialog_open(&mut vcx));
}

#[gpui::test]
fn import_review_with_unknown_mods(cx: &mut TestAppContext) {
    let (f, ws, mut vcx) = win(cx);
    let zip = default_file(&f, false);
    let mut fmt = export::read_profile_file(&zip).unwrap();
    let mut ghost = fmt.mods[0].clone();
    ghost.name = "Ghost-Nowhere".into();
    fmt.mods.push(ghost);
    fmt.profile_name = "///".into();
    review(&mut vcx, &ws, zip.clone(), fmt.clone());
    assert!(!enabled(&mut vcx, "imp-go"), "the unknown mod has to be acknowledged");
    click(&mut vcx, "ack");
    assert!(enabled(&mut vcx, "imp-go"));
    click(&mut vcx, "ack");
    assert!(!enabled(&mut vcx, "imp-go"));
    // refresh starts a sync (refused by the sandbox at once)
    click(&mut vcx, "imp-refresh");
    click(&mut vcx, "imp-cancel");
    // only unknown mods: nothing can be imported
    fmt.mods.retain(|m| m.name == "Ghost-Nowhere");
    review(&mut vcx, &ws, zip, fmt);
    click(&mut vcx, "ack");
    assert!(!enabled(&mut vcx, "imp-go"));
}

#[gpui::test]
fn import_review_needs_the_mod_list(cx: &mut TestAppContext) {
    let (f, ws, mut vcx) = win(cx);
    let zip = default_file(&f, false);
    let fmt = export::read_profile_file(&zip).unwrap();
    with(&mut vcx, &ws, |w, _| w.packages.clear());
    review(&mut vcx, &ws, zip, fmt);
    assert!(error_shown(&mut vcx));
}

// ---------------------------------------------------------------- local import

#[gpui::test]
fn local_import_checks_the_fields(cx: &mut TestAppContext) {
    let (f, ws, mut vcx) = win(cx);
    let dll = f.dir.path().join("Some Mod.dll");
    std::fs::write(&dll, b"MZ").unwrap();
    let p = dll.clone();
    show(&mut vcx, &ws, move |ws, window, cx| super::local_import(ws, p, window, cx));
    assert_eq!(inputs(&mut vcx).len(), 6, "name, author, description, major, minor, patch");
    // the name has the focus
    retype(&mut vcx, "");
    assert!(!enabled(&mut vcx, "li-ok"), "a mod needs a name");
    vcx.simulate_input("Some Mod");
    settle(&mut vcx);
    fill(&mut vcx, 1, "Me");
    fill(&mut vcx, 3, "x");
    assert!(!enabled(&mut vcx, "li-ok"), "versions are numbers");
    fill(&mut vcx, 3, "2");
    fill(&mut vcx, 4, "1");
    fill(&mut vcx, 5, "0");
    fill(&mut vcx, 2, "A description");
    assert!(enabled(&mut vcx, "li-ok"));
    click(&mut vcx, "li-ok");
    assert!(!dialog_open(&mut vcx));
    assert!(wait(&mut vcx, &ws, 10, |w| w.mods.iter().any(|m| m.name.contains("Some Mod") || m.name.contains("Some_Mod") || m.display_name == "Some Mod")), "imported");
    let p = dll.clone();
    show(&mut vcx, &ws, move |ws, window, cx| super::local_import(ws, p, window, cx));
    click(&mut vcx, "li-cancel");
    assert!(!dialog_open(&mut vcx));
}

// ---------------------------------------------------------------- mods

#[gpui::test]
fn version_select_picks_and_downloads(cx: &mut TestAppContext) {
    let (_f, ws, mut vcx) = win(cx);
    show(&mut vcx, &ws, |ws, window, cx| super::version_select(ws, "notnotnotswipez-MoreCompany".into(), window, cx));
    assert!(has(&mut vcx, "ver-pick"));
    click(&mut vcx, "ver-pick");
    click_label(&mut vcx, "v1.9.1");
    click(&mut vcx, "ver-pick");
    click_label(&mut vcx, "v1.10.0");
    click(&mut vcx, "ver-cancel");
    assert!(!dialog_open(&mut vcx));
    show(&mut vcx, &ws, |ws, window, cx| super::version_select(ws, "Owner-LethalLib".into(), window, cx));
    let jobs = read(&mut vcx, &ws, |w| w.jobs.len());
    click(&mut vcx, "ver-go");
    assert!(!dialog_open(&mut vcx));
    assert!(read(&mut vcx, &ws, |w| w.jobs.len()) > jobs, "a download started");
    // a mod that is not on Thunderstore
    show(&mut vcx, &ws, |ws, window, cx| super::version_select(ws, "Ghost-Nowhere".into(), window, cx));
    assert!(error_shown(&mut vcx));
}

fn with_deps(vcx: &mut VisualTestContext, ws: &Entity<Workspace>) {
    // MoreCompany needs BepInExPack
    with(vcx, ws, |w, _| {
        let i = w.mods.iter().position(|m| m.name == "notnotnotswipez-MoreCompany").unwrap();
        w.mods[i].dependencies = vec!["BepInEx-BepInExPack-5.4.2100".into()];
    });
}

#[gpui::test]
fn associated_lists_both_ways(cx: &mut TestAppContext) {
    let (_f, ws, mut vcx) = win(cx);
    with_deps(&mut vcx, &ws);
    for name in ["BepInEx-BepInExPack", "notnotnotswipez-MoreCompany", "Owner-LethalLib"] {
        show(&mut vcx, &ws, move |ws, window, cx| super::associated(ws, name.into(), window, cx));
        click(&mut vcx, "as-done");
        assert!(!dialog_open(&mut vcx));
    }
    show(&mut vcx, &ws, |ws, window, cx| super::associated(ws, "Ghost-Nowhere".into(), window, cx));
    assert!(dialog_open(&mut vcx));
    assert!(!has(&mut vcx, "as-done"));
}

#[gpui::test]
fn update_all_lists_outdated_mods(cx: &mut TestAppContext) {
    let (_f, ws, mut vcx) = win(cx);
    show(&mut vcx, &ws, super::update_all);
    click(&mut vcx, "ua-cancel");
    show(&mut vcx, &ws, super::update_all);
    let jobs = read(&mut vcx, &ws, |w| w.jobs.len());
    click(&mut vcx, "ua-go");
    assert!(!dialog_open(&mut vcx));
    assert!(read(&mut vcx, &ws, |w| w.jobs.len()) > jobs, "the update started");
    // nothing outdated
    with(&mut vcx, &ws, |w, _| w.mods.retain(|m| !m.name.contains("MoreCompany")));
    show(&mut vcx, &ws, super::update_all);
    assert!(!has(&mut vcx, "ua-go"));
    click(&mut vcx, "ua-close");
    assert!(!dialog_open(&mut vcx));
    // no mod list
    with(&mut vcx, &ws, |w, _| w.packages.clear());
    show(&mut vcx, &ws, super::update_all);
    assert!(has(&mut vcx, "ua-close"));
}

fn dependants_dialog(vcx: &mut VisualTestContext, ws: &Entity<Workspace>, uninstall: bool) {
    // the mods as the fixture has them (an earlier click may have uninstalled them)
    let all = crate::tests::harness::mod_entry("BepInEx", "BepInExPack", (5, 4, 2100), true) + &crate::tests::harness::mod_entry("notnotnotswipez", "MoreCompany", (1, 9, 1), true);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("mods.yml"), all).unwrap();
    let mods = kastrel_core::manifest::read_mod_list(dir.path()).unwrap();
    let (m, d) = (mods[0].clone(), vec![mods[1].clone()]);
    show(vcx, ws, move |ws, window, cx| super::with_dependants(ws, m, d, uninstall, window, cx));
}

#[gpui::test]
fn with_dependants_one_or_all(cx: &mut TestAppContext) {
    let (_f, ws, mut vcx) = win(cx);
    with_deps(&mut vcx, &ws);
    for uninstall in [false, true] {
        dependants_dialog(&mut vcx, &ws, uninstall);
        click(&mut vcx, "wd-cancel");
        dependants_dialog(&mut vcx, &ws, uninstall);
        click(&mut vcx, "wd-only");
        assert!(!dialog_open(&mut vcx));
        dependants_dialog(&mut vcx, &ws, uninstall);
        click(&mut vcx, "wd-all");
        assert!(!dialog_open(&mut vcx));
    }
}

#[gpui::test]
fn review_unlinked_trusts_or_removes(cx: &mut TestAppContext) {
    let (_f, ws, mut vcx) = win(cx);
    show(&mut vcx, &ws, |ws, window, cx| super::review_unlinked(ws, "Owner-LethalLib".into(), window, cx));
    click(&mut vcx, "ru-safe");
    assert!(!dialog_open(&mut vcx));
    show(&mut vcx, &ws, |ws, window, cx| super::review_unlinked(ws, "Owner-LethalLib".into(), window, cx));
    click(&mut vcx, "ru-rm");
    assert!(read(&mut vcx, &ws, |w| !w.mods.iter().any(|m| m.name == "Owner-LethalLib")), "removed");
    // a mod that is not installed shows its plain name
    show(&mut vcx, &ws, |ws, window, cx| super::review_unlinked(ws, "Ghost-Nowhere".into(), window, cx));
    assert!(has(&mut vcx, "ru-rm"));
}

// ---------------------------------------------------------------- profiles

#[gpui::test]
fn profile_name_creates_with_emoji_and_archipelago(cx: &mut TestAppContext) {
    let (f, ws, mut vcx) = win(cx);
    show(&mut vcx, &ws, |ws, window, cx| super::profile_name(ws, None, window, cx));
    assert!(!enabled(&mut vcx, "pn-ok"), "a name is needed");
    vcx.simulate_input("Default");
    settle(&mut vcx);
    assert!(!enabled(&mut vcx, "pn-ok"), "Default is taken");
    vcx.simulate_keystrokes("enter");
    settle(&mut vcx);
    assert!(dialog_open(&mut vcx), "Enter on a taken name does nothing");
    retype(&mut vcx, "Fresh");
    assert!(enabled(&mut vcx, "pn-ok"));
    // pick an emoji, unpick it, pick another
    click(&mut vcx, "emoji#0");
    click(&mut vcx, "emoji#0");
    click(&mut vcx, "emoji#3");
    click(&mut vcx, "pn-ap");
    click(&mut vcx, "pn-ap");
    click(&mut vcx, "pn-ok");
    assert_eq!(read(&mut vcx, &ws, |w| w.profile.clone()), "Fresh");
    let meta = kastrel_core::profile::load_meta(&f.profile_dir("Fresh"));
    assert_eq!(meta.emoji.as_deref(), Some(crate::profile_images::EMOJIS[3]));
    // an Archipelago profile: the connection dialog follows
    show(&mut vcx, &ws, |ws, window, cx| super::profile_name(ws, None, window, cx));
    vcx.simulate_input("Multiworld");
    settle(&mut vcx);
    click(&mut vcx, "pn-ap");
    vcx.simulate_keystrokes("enter");
    settle(&mut vcx);
    assert_eq!(read(&mut vcx, &ws, |w| w.profile.clone()), "Multiworld");
    assert!(read(&mut vcx, &ws, |w| w.ap.enabled));
    assert!(dialog_open(&mut vcx), "the Archipelago dialog opened");
    // cancel
    vcx.update(|window, cx| gpui_kit::component::WindowExt::close_dialog(window, cx));
    show(&mut vcx, &ws, |ws, window, cx| super::profile_name(ws, None, window, cx));
    click(&mut vcx, "pn-cancel");
    assert!(!dialog_open(&mut vcx));
}

#[gpui::test]
fn profile_name_renames(cx: &mut TestAppContext) {
    let (f, ws, mut vcx) = win(cx);
    // another profile: renamed, the current one stays
    show(&mut vcx, &ws, |ws, window, cx| super::profile_name(ws, Some("Friends".into()), window, cx));
    assert!(enabled(&mut vcx, "pn-ok"), "its own name is fine");
    retype(&mut vcx, "Pals");
    click(&mut vcx, "pn-ok");
    assert!(f.profile_dir("Pals").exists() && !f.profile_dir("Friends").exists());
    assert_eq!(read(&mut vcx, &ws, |w| w.profile.clone()), "Default");
    // the current profile: selected under its new name
    with(&mut vcx, &ws, |w, cx| w.select_profile("Pals", cx));
    show(&mut vcx, &ws, |ws, window, cx| super::profile_name(ws, Some("Pals".into()), window, cx));
    retype(&mut vcx, "Buddies");
    vcx.simulate_keystrokes("enter");
    settle(&mut vcx);
    assert_eq!(read(&mut vcx, &ws, |w| w.profile.clone()), "Buddies");
    // the folder went away meanwhile: an error
    show(&mut vcx, &ws, |ws, window, cx| super::profile_name(ws, Some("Buddies".into()), window, cx));
    std::fs::remove_dir_all(f.profile_dir("Buddies")).unwrap();
    retype(&mut vcx, "Gone");
    click(&mut vcx, "pn-ok");
    assert!(error_shown(&mut vcx));
}

#[gpui::test]
fn profile_name_create_fails_where_no_folder_can_be(cx: &mut TestAppContext) {
    let (f, ws, mut vcx) = win(cx);
    // the profiles folder is a file now
    let profiles = f.data().join(FOLDER).join("profiles");
    show(&mut vcx, &ws, |ws, window, cx| super::profile_name(ws, None, window, cx));
    vcx.simulate_input("Blocked");
    settle(&mut vcx);
    std::fs::write(profiles.join("Blocked"), "a file in the way").unwrap();
    click(&mut vcx, "pn-ok");
    assert!(wait_ui(&mut vcx, 2, error_shown) || !f.profile_dir("Blocked").is_dir());
}

#[gpui::test]
fn launch_args_for_game_and_profile(cx: &mut TestAppContext) {
    let (_f, ws, mut vcx) = win(cx);
    for level in [Level::Game, Level::Profile] {
        show(&mut vcx, &ws, move |ws, window, cx| super::launch_args(ws, level, window, cx));
        retype(&mut vcx, "-nosplash");
        click(&mut vcx, "la-ok");
        assert!(!dialog_open(&mut vcx));
        let v = read(&mut vcx, &ws, move |w| w.value_at(level, kastrel_core::settings::Key::LaunchParameters).0.as_text().to_string());
        assert_eq!(v, "-nosplash");
        show(&mut vcx, &ws, move |ws, window, cx| super::launch_args(ws, level, window, cx));
        click(&mut vcx, "la-cancel");
    }
    // without a game there are no default arguments
    with(&mut vcx, &ws, |w, _| w.game = None);
    show(&mut vcx, &ws, |ws, window, cx| super::launch_args(ws, Level::App, window, cx));
    assert!(has(&mut vcx, "la-ok"));
}

#[gpui::test]
fn filters_cycle_through_every_state(cx: &mut TestAppContext) {
    let (_f, ws, mut vcx) = win(cx);
    show(&mut vcx, &ws, super::filters);
    let cat = read(&mut vcx, &ws, |w| w.packages().unwrap().categories[0].clone());
    click(&mut vcx, "f-0-1");
    assert_eq!(read(&mut vcx, &ws, |w| w.browse.filter.any_of.clone()), vec![cat.clone()]);
    click(&mut vcx, "f-0-2");
    assert_eq!(read(&mut vcx, &ws, |w| (w.browse.filter.any_of.len(), w.browse.filter.all_of.clone())), (0, vec![cat.clone()]));
    click(&mut vcx, "f-0-3");
    assert_eq!(read(&mut vcx, &ws, |w| (w.browse.filter.all_of.len(), w.browse.filter.none_of.clone())), (0, vec![cat.clone()]));
    click(&mut vcx, "f-1-1");
    click(&mut vcx, "f-0-0");
    assert!(read(&mut vcx, &ws, |w| w.browse.filter.none_of.is_empty()));
    click(&mut vcx, "nsfw");
    click(&mut vcx, "depr");
    assert!(read(&mut vcx, &ws, |w| w.browse.filter.allow_nsfw && w.browse.filter.show_deprecated));
    click(&mut vcx, "f-reset");
    assert!(read(&mut vcx, &ws, |w| !w.browse.filter.allow_nsfw && !w.browse.filter.show_deprecated && w.browse.filter.any_of.is_empty()));
    click(&mut vcx, "f-apply");
    assert!(!dialog_open(&mut vcx));
}

#[gpui::test]
fn dependency_strings_copy(cx: &mut TestAppContext) {
    let (_f, ws, mut vcx) = win(cx);
    show(&mut vcx, &ws, super::dependency_strings);
    click(&mut vcx, "ds-copy");
    assert!(clipboard(&mut vcx).contains("notnotnotswipez-MoreCompany-1.9.1"));
    click(&mut vcx, "ds-close");
    assert!(!dialog_open(&mut vcx));
}

#[gpui::test]
fn reset_installation_clears_the_game_folder(cx: &mut TestAppContext) {
    let (f, ws, mut vcx) = win(cx);
    std::fs::write(f.game_dir().join("winhttp.dll"), b"x").unwrap();
    show(&mut vcx, &ws, super::reset_installation);
    click(&mut vcx, "c-ok");
    assert!(!f.game_dir().join("winhttp.dll").exists(), "the folder was cleared");
    assert!(!error_shown(&mut vcx));
    // now the exe is gone too: not the game folder any more
    show(&mut vcx, &ws, super::reset_installation);
    click(&mut vcx, "c-ok");
    assert!(error_shown(&mut vcx));
    click(&mut vcx, "err-ok");
    // no folder known
    with(&mut vcx, &ws, |w, _| w.game_settings.game_directory = None);
    show(&mut vcx, &ws, super::reset_installation);
    if read(&mut vcx, &ws, |w| w.game_dir().is_none()) {
        assert!(error_shown(&mut vcx));
        click(&mut vcx, "err-ok");
    }
    // no game
    with(&mut vcx, &ws, |w, _| w.game = None);
    show(&mut vcx, &ws, super::reset_installation);
}

#[gpui::test]
fn r2modman_offer_declined_or_copied(cx: &mut TestAppContext) {
    let (f, ws, mut vcx) = win(cx);
    show(&mut vcx, &ws, |ws, window, cx| super::r2modman_offer(ws, 3, window, cx));
    click(&mut vcx, "r2-no");
    assert!(read(&mut vcx, &ws, |w| w.settings.r2modman_import_offered));
    assert!(!dialog_open(&mut vcx));
    with(&mut vcx, &ws, |w, _| w.settings.r2modman_import_offered = false);
    show(&mut vcx, &ws, |ws, window, cx| super::r2modman_offer(ws, 1, window, cx));
    // "Share r2modman's folder" is left alone: it would make a Default profile in the
    // sandbox's r2modman folder, which every other test window would then offer to import
    assert!(has(&mut vcx, "r2-share"));
    click(&mut vcx, "r2-copy");
    assert!(read(&mut vcx, &ws, |w| w.settings.r2modman_import_offered));
    let _ = f;
}

// ---------------------------------------------------------------- share

#[gpui::test]
fn share_offers_code_file_and_list(cx: &mut TestAppContext) {
    let (_f, ws, mut vcx) = win(cx);
    show(&mut vcx, &ws, super::share);
    assert!(bounds(&mut vcx, "share-ap-join").is_none(), "no Archipelago part for a plain profile");
    click(&mut vcx, "share-list");
    assert!(clipboard(&mut vcx).contains("BepInEx-BepInExPack-5.4.2100"));
    assert!(!dialog_open(&mut vcx));
    show(&mut vcx, &ws, super::share);
    click(&mut vcx, "share-code");
    assert!(!dialog_open(&mut vcx));
    assert!(wait(&mut vcx, &ws, 10, |w| !w.set.exporting));
    vcx.update(|window, cx| gpui_kit::component::WindowExt::close_dialog(window, cx));
    show(&mut vcx, &ws, super::share);
    click(&mut vcx, "share-file");
    assert!(!dialog_open(&mut vcx));
    vcx.simulate_new_path_selection(|_| None);
    settle(&mut vcx);
    show(&mut vcx, &ws, super::share);
    click(&mut vcx, "share-close");
    assert!(!dialog_open(&mut vcx));
}

#[gpui::test]
fn share_archipelago_connection_options(cx: &mut TestAppContext) {
    let (_f, ws, mut vcx) = win(cx);
    with(&mut vcx, &ws, |w, _| {
        w.ap.enabled = true;
        w.ap.host = "localhost".into();
        w.ap.port = 38281;
        w.ap.slot = "Me".into();
        w.meta.emoji = Some("🎮".into());
        w.mods.clear();
    });
    show(&mut vcx, &ws, super::share);
    click(&mut vcx, "share-ap-pw");
    assert!(!read(&mut vcx, &ws, |w| w.ap_share.password));
    click(&mut vcx, "share-ap-host");
    assert_eq!(read(&mut vcx, &ws, |w| w.ap_share.role), kastrel_core::archipelago::Role::Host);
    click(&mut vcx, "share-ap-join");
    assert_eq!(read(&mut vcx, &ws, |w| w.ap_share.role), kastrel_core::archipelago::Role::Join);
    click(&mut vcx, "share-ap");
    assert!(!read(&mut vcx, &ws, |w| w.ap_share.include));
    assert!(bounds(&mut vcx, "share-ap-join").is_none(), "the options fold away");
    click(&mut vcx, "share-ap");
    assert!(read(&mut vcx, &ws, |w| w.ap_share.include));
}

// ---------------------------------------------------------------- customise

fn png(f: &Fixture, name: &str, w: u32, h: u32) -> PathBuf {
    let p = f.dir.path().join(name);
    image::RgbImage::from_pixel(w, h, image::Rgb([30, 60, 90])).save(&p).unwrap();
    p
}

/// Scrolls the customise form down, where the banner part is.
fn scroll_form(vcx: &mut VisualTestContext) {
    if let Some(b) = bounds(vcx, "emoji#0") {
        vcx.simulate_event(gpui::ScrollEvent { position: b.center(), delta: gpui::ScrollDelta::Pixels(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(-600.))), ..Default::default() });
        settle(vcx);
    }
}

/// Answers the file prompt with `path` and waits for the crop frame (or for loading to end).
fn pick(vcx: &mut VisualTestContext, button: &str, path: PathBuf) -> bool {
    calm(vcx);
    scroll_form(vcx);
    click(vcx, button);
    assert!(vcx.did_prompt_for_paths());
    vcx.simulate_path_prompt_response(move |_| Some(vec![path]));
    wait_ui(vcx, 10, |v| has(v, "crop-ok"))
}

#[gpui::test]
fn customise_icon_and_banner(cx: &mut TestAppContext) {
    let (f, ws, mut vcx) = win(cx);
    with(&mut vcx, &ws, |w, cx| w.select_profile("Friends", cx));
    show(&mut vcx, &ws, super::profile_customize);
    assert_eq!(inputs(&mut vcx).len(), 1, "the name can be changed");
    click(&mut vcx, "emoji#1");
    // an icon: crop frame, zoom both ways, fit, fill, back
    assert!(pick(&mut vcx, "icon-pick", png(&f, "icon.png", 300, 200)));
    click(&mut vcx, "crop-out");
    click(&mut vcx, "crop-in");
    click(&mut vcx, "crop-fit");
    click(&mut vcx, "crop-fill");
    click(&mut vcx, "crop-cancel");
    assert!(has(&mut vcx, "icon-pick"));
    // again, applied this time
    assert!(pick(&mut vcx, "icon-pick", png(&f, "icon.png", 300, 200)));
    click(&mut vcx, "crop-ok");
    assert!(wait_ui(&mut vcx, 10, |v| has(v, "icon-rm")), "the icon was saved");
    // a banner from an SVG
    let svg = f.dir.path().join("banner.svg");
    std::fs::write(&svg, r##"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="100"><rect width="400" height="100" fill="#3a6"/></svg>"##).unwrap();
    assert!(pick(&mut vcx, "banner-pick", svg));
    click(&mut vcx, "crop-ok");
    assert!(wait_ui(&mut vcx, 10, |v| has(v, "banner-rm")), "the banner was saved");
    click(&mut vcx, "cu-ok");
    assert!(!dialog_open(&mut vcx));
    let meta = kastrel_core::profile::load_meta(&f.profile_dir("Friends"));
    assert!(meta.icon.is_some() && meta.banner.is_some() && meta.emoji.is_some(), "{meta:?}");
    // remove both again
    show(&mut vcx, &ws, super::profile_customize);
    click(&mut vcx, "icon-rm");
    scroll_form(&mut vcx);
    click(&mut vcx, "banner-rm");
    assert!(!has(&mut vcx, "icon-rm") && !has(&mut vcx, "banner-rm"));
    click(&mut vcx, "cu-ok");
    let meta = kastrel_core::profile::load_meta(&f.profile_dir("Friends"));
    assert!(meta.icon.is_none() && meta.banner.is_none());
}

#[gpui::test]
fn customise_renames_and_reports_failures(cx: &mut TestAppContext) {
    let (f, ws, mut vcx) = win(cx);
    with(&mut vcx, &ws, |w, cx| w.select_profile("Friends", cx));
    show(&mut vcx, &ws, super::profile_customize);
    // a name in use cannot be saved
    fill(&mut vcx, 0, "Default");
    assert!(!enabled(&mut vcx, "cu-ok"));
    fill(&mut vcx, 0, "Crew");
    // nothing chosen, then a file that is no image: the form stays
    click(&mut vcx, "icon-pick");
    vcx.simulate_path_prompt_response(|_| None);
    settle(&mut vcx);
    click(&mut vcx, "icon-pick");
    vcx.simulate_path_prompt_response(|_| Some(vec![]));
    settle(&mut vcx);
    let txt = f.dir.path().join("notes.txt");
    std::fs::write(&txt, "no image").unwrap();
    assert!(!pick(&mut vcx, "icon-pick", txt));
    assert!(has(&mut vcx, "icon-pick"));
    click(&mut vcx, "cu-ok");
    assert_eq!(read(&mut vcx, &ws, |w| w.profile.clone()), "Crew");
    assert!(f.profile_dir("Crew").exists());
    // the meta folder cannot be written: the crop is dropped, saving the profile fails
    let meta = kastrel_core::profile::meta_dir(&f.profile_dir("Crew"));
    let _ = std::fs::remove_dir_all(&meta);
    std::fs::create_dir_all(meta.parent().unwrap()).unwrap();
    std::fs::write(&meta, "a file in the way").unwrap();
    show(&mut vcx, &ws, super::profile_customize);
    assert!(pick(&mut vcx, "banner-pick", png(&f, "b.png", 400, 100)));
    click(&mut vcx, "crop-ok");
    assert!(wait_ui(&mut vcx, 10, |v| has(v, "banner-pick") && enabled(v, "cu-ok")));
    assert!(!has(&mut vcx, "banner-rm"));
    click(&mut vcx, "cu-ok");
    assert!(error_shown(&mut vcx));
    click(&mut vcx, "err-ok");
    // a file inside is held open (as a running game would): renaming fails
    std::fs::remove_file(&meta).unwrap();
    show(&mut vcx, &ws, super::profile_customize);
    fill(&mut vcx, 0, "Lost");
    #[cfg(windows)]
    let held = {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).share_mode(0).open(f.profile_dir("Crew").join("mods.yml")).unwrap()
    };
    click(&mut vcx, "cu-ok");
    #[cfg(windows)]
    {
        assert!(error_shown(&mut vcx));
        assert!(f.profile_dir("Crew").is_dir(), "still under its old name");
        drop(held);
    }
}

#[gpui::test]
fn customise_default_keeps_its_name(cx: &mut TestAppContext) {
    let (f, ws, mut vcx) = win(cx);
    with(&mut vcx, &ws, |w, _| w.meta.emoji = Some("🎮".into()));
    show(&mut vcx, &ws, super::profile_customize);
    assert!(inputs(&mut vcx).is_empty(), "Default cannot be renamed");
    click(&mut vcx, "cu-cancel");
    assert!(!dialog_open(&mut vcx));
    // a profile with an icon file shows it
    let dir = f.profile_dir("Default");
    let meta_dir = kastrel_core::profile::meta_dir(&dir);
    std::fs::create_dir_all(&meta_dir).unwrap();
    image::RgbImage::from_pixel(8, 8, image::Rgb([1, 1, 1])).save(meta_dir.join("icon-1.png")).unwrap();
    with(&mut vcx, &ws, |w, _| w.meta.icon = Some("icon-1.png".into()));
    show(&mut vcx, &ws, super::profile_customize);
    assert!(has(&mut vcx, "icon-rm"));
    click(&mut vcx, "cu-ok");
    assert!(!dialog_open(&mut vcx));
}

// ---------------------------------------------------------------- update

fn release(notes: &str) -> kastrel_core::update::Release {
    kastrel_core::update::Release {
        version: kastrel_core::version::Version::parse("99.0.0"),
        tag: "v99.0.0".into(),
        notes: notes.into(),
        page: "https://example.com/release".into(),
        asset_url: "https://example.com/asset".into(),
        checksums_url: None,
    }
}

#[gpui::test]
fn update_skip_later_install(cx: &mut TestAppContext) {
    let (_f, ws, mut vcx) = win(cx);
    // nothing available: no dialog
    show(&mut vcx, &ws, super::update);
    assert!(!dialog_open(&mut vcx));
    with(&mut vcx, &ws, |w, _| w.update = UpdateState::Available(release("")));
    show(&mut vcx, &ws, super::update);
    click(&mut vcx, "update-page");
    click(&mut vcx, "update-later");
    assert!(!dialog_open(&mut vcx));
    with(&mut vcx, &ws, |w, _| w.update = UpdateState::Available(release("# Notes\n- a fix")));
    show(&mut vcx, &ws, super::update);
    click(&mut vcx, "update-skip");
    assert!(matches!(read(&mut vcx, &ws, |w| w.update.clone()), UpdateState::Idle));
    assert_eq!(read(&mut vcx, &ws, |w| w.settings.skipped_update.clone()), "v99.0.0");
    with(&mut vcx, &ws, |w, _| w.update = UpdateState::Available(release("notes")));
    show(&mut vcx, &ws, super::update);
    click(&mut vcx, "update-install");
    assert!(!dialog_open(&mut vcx));
    assert!(!matches!(read(&mut vcx, &ws, |w| w.update.clone()), UpdateState::Available(_)));
}

// ---------------------------------------------------------------- Enter in the dialogs with fields

#[gpui::test]
fn enter_saves_the_launch_arguments(cx: &mut TestAppContext) {
    let (_f, ws, mut vcx) = win(cx);
    show(&mut vcx, &ws, |ws, window, cx| super::launch_args(ws, Level::Profile, window, cx));
    retype(&mut vcx, "-windowed");
    vcx.simulate_keystrokes("enter");
    settle(&mut vcx);
    calm(&mut vcx);
    assert!(!dialog_open(&mut vcx), "Enter saves and closes");
    let v = read(&mut vcx, &ws, |w| w.value_at(Level::Profile, kastrel_core::settings::Key::LaunchParameters).0.as_text().to_string());
    assert_eq!(v, "-windowed", "what was typed is kept, not thrown away");
}

#[gpui::test]
fn enter_imports_a_local_mod_only_when_the_fields_are_right(cx: &mut TestAppContext) {
    let (f, ws, mut vcx) = win(cx);
    let dll = f.dir.path().join("Enter Mod.dll");
    std::fs::write(&dll, b"MZ").unwrap();
    let p = dll.clone();
    show(&mut vcx, &ws, move |ws, window, cx| super::local_import(ws, p, window, cx));
    fill(&mut vcx, 3, "x");
    vcx.simulate_keystrokes("enter");
    settle(&mut vcx);
    calm(&mut vcx);
    assert!(dialog_open(&mut vcx), "a wrong version keeps the dialog and what was typed");
    fill(&mut vcx, 3, "1");
    vcx.simulate_keystrokes("enter");
    settle(&mut vcx);
    calm(&mut vcx);
    assert!(!dialog_open(&mut vcx));
    assert!(wait(&mut vcx, &ws, 10, |w| w.mods.iter().any(|m| m.display_name == "Enter Mod" || m.name.contains("Enter"))), "imported");
}

#[gpui::test]
fn enter_saves_a_customised_profile(cx: &mut TestAppContext) {
    let (f, ws, mut vcx) = win(cx);
    with(&mut vcx, &ws, |w, cx| w.select_profile("Friends", cx));
    show(&mut vcx, &ws, super::profile_customize);
    fill(&mut vcx, 0, "Default");
    vcx.simulate_keystrokes("enter");
    settle(&mut vcx);
    calm(&mut vcx);
    assert!(dialog_open(&mut vcx), "a name that is taken keeps the dialog open");
    fill(&mut vcx, 0, "Best friends");
    vcx.simulate_keystrokes("enter");
    settle(&mut vcx);
    calm(&mut vcx);
    assert!(!dialog_open(&mut vcx));
    assert!(f.profile_dir("Best friends").exists(), "renamed with Enter");
}

#[gpui::test]
fn enter_imports_a_profile_only_under_a_free_name(cx: &mut TestAppContext) {
    let (f, ws, mut vcx) = win(cx);
    let zip = default_file(&f, false);
    let fmt = export::read_profile_file(&zip).unwrap();
    review(&mut vcx, &ws, zip, fmt);
    fill(&mut vcx, 0, "Friends");
    vcx.simulate_keystrokes("enter");
    settle(&mut vcx);
    calm(&mut vcx);
    assert!(dialog_open(&mut vcx), "a name in use keeps the dialog open");
    fill(&mut vcx, 0, "Imported by Enter");
    vcx.simulate_keystrokes("enter");
    settle(&mut vcx);
    calm(&mut vcx);
    assert!(wait(&mut vcx, &ws, 20, |w| w.profiles.contains(&"Imported by Enter".to_string())), "imported with Enter");
}
