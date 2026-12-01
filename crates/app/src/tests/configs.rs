//! The config page: the file list (sorting, search, context menu, deleting) and the editor
//! (every kind of setting, filter, folding, raw text, saving).
use super::SaveConfig;
use crate::state::Page;
use crate::tests::harness::{fixture, open, settle, Fixture};
use crate::tests::probe::{click, click_label, dialog_open, enabled, error_shown, has, right_click, type_into};
use crate::workspace::Workspace;
use gpui::{TestAppContext, VisualTestContext};
use gpui_kit::Entity;
use kastrel_core::cfg::DisplayType;
use std::path::PathBuf;

const TEST_CFG: &str = "## Settings file was created by plugin Test v1.0.0\n## Plugin GUID: test\n\n[General]\n\n## Turn it on\n# Setting type: Boolean\n# Default value: true\nEnabled = false\n\n## Pick one\n# Setting type: Mode\n# Default value: Easy\n# Acceptable values: Easy, Hard\nMode = Easy\n\n## Pick many\n# Setting type: Flags\n# Default value: A\n# Acceptable values: A, B, C\n# Multiple values can be set at the same time by separating them with , (e.g. Debug, Warning)\nFlags = A\n\n## A name\n# Setting type: String\n# Default value: Bob\nName = Bob\n\n[Other Things]\n\n## How many\n# Setting type: Int32\n# Default value: 3\nCount = 5\n";

fn config_dir(f: &Fixture) -> PathBuf {
    f.profile_dir("Default").join("BepInEx").join("config")
}

/// The fixture with a config of every kind next to the fixture's MoreCompany.cfg.
fn setup(cx: &mut TestAppContext) -> (Fixture, Entity<Workspace>, VisualTestContext) {
    let f = fixture();
    let dir = config_dir(&f);
    std::fs::write(dir.join("Test.cfg"), TEST_CFG).unwrap();
    std::fs::write(dir.join("data.json"), "{\"a\": 1}\n").unwrap();
    std::fs::write(dir.join("list.yml"), "a: 1\n").unwrap();
    std::fs::write(dir.join("notes.txt"), "hello\n").unwrap();
    std::fs::write(dir.join("old.ini"), "[x]\ny=1\n").unwrap();
    // an older file, for sorting by date
    let old = std::fs::File::options().write(true).open(dir.join("old.ini")).unwrap();
    old.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(86_400)).unwrap();
    let (ws, vcx) = open(&f, cx);
    (f, ws, vcx)
}

fn go(vcx: &mut VisualTestContext, ws: &Entity<Workspace>, page: Page) {
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.navigate(page, cx)));
    settle(vcx);
}

fn page(vcx: &mut VisualTestContext, ws: &Entity<Workspace>) -> Page {
    vcx.update(|_, cx| ws.read(cx).current_page())
}

/// The names of the listed files, as the list shows them.
fn listed(vcx: &mut VisualTestContext, ws: &Entity<Workspace>) -> Vec<String> {
    let mut out = vec![];
    for i in 0..20 {
        if crate::tests::probe::bounds(vcx, &format!("cfg#{i}")).is_none() {
            break;
        }
        out.push(i.to_string());
    }
    let _ = ws;
    out
}

#[gpui::test]
fn file_list_sorts_searches_and_opens(cx: &mut TestAppContext) {
    let (f, ws, mut vcx) = setup(cx);
    go(&mut vcx, &ws, Page::Configs);
    let n = vcx.update(|_, cx| ws.read(cx).cfg.files.len());
    assert_eq!(n, 6);
    assert_eq!(listed(&mut vcx, &ws).len(), 6);
    // sort: last updated, reversed, back to the name
    click(&mut vcx, "cfg-sort");
    click_label(&mut vcx, "Last updated");
    assert!(vcx.update(|_, cx| ws.read(cx).cfg.by_date));
    click(&mut vcx, "cfg-sort");
    click_label(&mut vcx, "Reverse");
    assert!(vcx.update(|_, cx| ws.read(cx).cfg.reverse));
    click(&mut vcx, "cfg-sort");
    click_label(&mut vcx, "Name");
    assert!(!vcx.update(|_, cx| ws.read(cx).cfg.by_date));
    // the search narrows the list
    let search = vcx.update(|_, cx| ws.read(cx).cfg.search.clone());
    type_in(&mut vcx, &search, "TEST");
    assert_eq!(listed(&mut vcx, &ws).len(), 1);
    type_in(&mut vcx, &search, "");
    // a file appeared on disk: refresh finds it
    std::fs::write(config_dir(&f).join("new.cfg"), "[A]\nb = 1\n").unwrap();
    click(&mut vcx, "cfg-refresh");
    assert_eq!(vcx.update(|_, cx| ws.read(cx).cfg.files.len()), 7);
    // a click on the row opens the editor, so does its edit button
    click(&mut vcx, "cfg#0");
    assert!(matches!(page(&mut vcx, &ws), Page::ConfigEdit(_)));
    assert!(vcx.update(|_, cx| ws.read(cx).cfg.editor.is_some()));
    go(&mut vcx, &ws, Page::Configs);
    click(&mut vcx, "cfg-edit#1");
    assert!(matches!(page(&mut vcx, &ws), Page::ConfigEdit(_)));
}

#[gpui::test]
fn context_menu_edits_opens_and_deletes(cx: &mut TestAppContext) {
    let (f, ws, mut vcx) = setup(cx);
    go(&mut vcx, &ws, Page::Configs);
    right_click(&mut vcx, "cfg#0");
    click_label(&mut vcx, "Edit");
    assert!(matches!(page(&mut vcx, &ws), Page::ConfigEdit(_)));
    go(&mut vcx, &ws, Page::Configs);
    // the sandbox keeps these from starting anything
    right_click(&mut vcx, "cfg#0");
    click_label(&mut vcx, "Open with default app");
    right_click(&mut vcx, "cfg#0");
    click_label(&mut vcx, "Show in folder");
    // delete: asks first, then the file is gone and the list follows
    let first = vcx.update(|_, cx| {
        let w = ws.read(cx);
        let mut names: Vec<_> = w.cfg.files.iter().map(|f| (f.name.to_lowercase(), f.path.clone())).collect();
        names.sort();
        names[0].1.clone()
    });
    right_click(&mut vcx, "cfg#0");
    click_label(&mut vcx, "Delete");
    assert!(dialog_open(&mut vcx));
    click(&mut vcx, "c-ok");
    assert!(!first.exists(), "{} deleted", first.display());
    assert_eq!(vcx.update(|_, cx| ws.read(cx).cfg.files.len()), 5);
    // deleting what is already gone shows an error
    let second = vcx.update(|_, cx| {
        let w = ws.read(cx);
        let mut names: Vec<_> = w.cfg.files.iter().map(|f| (f.name.to_lowercase(), f.path.clone())).collect();
        names.sort();
        names[0].1.clone()
    });
    std::fs::remove_file(&second).unwrap();
    right_click(&mut vcx, "cfg#0");
    click_label(&mut vcx, "Delete");
    click(&mut vcx, "c-ok");
    assert!(error_shown(&mut vcx));
    let _ = f;
}

#[gpui::test]
fn empty_list_says_so(cx: &mut TestAppContext) {
    let f = fixture();
    std::fs::remove_dir_all(f.profile_dir("Default").join("BepInEx")).unwrap();
    let (ws, mut vcx) = open(&f, cx);
    go(&mut vcx, &ws, Page::Configs);
    assert!(vcx.update(|_, cx| ws.read(cx).cfg.files.is_empty()));
    assert!(crate::tests::probe::bounds(&mut vcx, "cfg#0").is_none());
}

/// The editor on Test.cfg.
fn editor(cx: &mut TestAppContext) -> (Fixture, Entity<Workspace>, VisualTestContext, PathBuf) {
    let (f, ws, mut vcx) = setup(cx);
    let path = config_dir(&f).join("Test.cfg");
    go(&mut vcx, &ws, Page::ConfigEdit(path.clone()));
    assert!(vcx.update(|_, cx| ws.read(cx).cfg.editor.is_some()), "the editor opened");
    (f, ws, vcx, path)
}

fn value(vcx: &mut VisualTestContext, ws: &Entity<Workspace>, si: usize, ei: usize) -> String {
    vcx.update(|_, cx| ws.read(cx).cfg.editor.as_ref().unwrap().sections[si].entries[ei].value.clone())
}

#[gpui::test]
fn editor_changes_every_kind_of_setting(cx: &mut TestAppContext) {
    let (_f, ws, mut vcx, path) = editor(cx);
    let kinds: Vec<DisplayType> = vcx.update(|_, cx| ws.read(cx).cfg.editor.as_ref().unwrap().sections[0].entries.iter().map(|e| e.display.clone()).collect());
    assert_eq!(kinds, vec![DisplayType::Boolean, DisplayType::SingleSelect, DisplayType::MultiSelect, DisplayType::Input]);
    assert!(!enabled(&mut vcx, "cfg-save"), "nothing to save yet");
    // the switch
    click(&mut vcx, "cfg-b#0");
    assert_eq!(value(&mut vcx, &ws, 0, 0), "true");
    click(&mut vcx, "cfg-b#0");
    assert_eq!(value(&mut vcx, &ws, 0, 0), "false");
    click(&mut vcx, "cfg-b#0");
    // the drop-down
    click(&mut vcx, "cfg-s#1");
    click_label(&mut vcx, "Hard");
    assert_eq!(value(&mut vcx, &ws, 0, 1), "Hard");
    // the chips: B on, A off
    click(&mut vcx, "ms#2001");
    assert_eq!(value(&mut vcx, &ws, 0, 2), "A, B");
    click(&mut vcx, "ms#2000");
    assert_eq!(value(&mut vcx, &ws, 0, 2), "B");
    // the text field
    let input = vcx.update(|_, cx| ws.read(cx).cfg.editor.as_ref().unwrap().inputs[&(0, 3)].clone());
    type_in(&mut vcx, &input, "Alice");
    assert_eq!(value(&mut vcx, &ws, 0, 3), "Alice");
    assert!(vcx.update(|_, cx| ws.read(cx).cfg.editor.as_ref().unwrap().dirty));
    assert!(enabled(&mut vcx, "cfg-save"));
    click(&mut vcx, "cfg-save");
    let text = std::fs::read_to_string(&path).unwrap();
    for line in ["Enabled = true", "Mode = Hard", "Flags = B", "Name = Alice", "Count = 5", "## Pick many"] {
        assert!(text.contains(line), "{line} in\n{text}");
    }
    assert!(!vcx.update(|_, cx| ws.read(cx).cfg.editor.as_ref().unwrap().dirty));
    // Ctrl+S saves too
    click(&mut vcx, "cfg-b#0");
    let filter = vcx.update(|_, cx| ws.read(cx).cfg.editor.as_ref().unwrap().filter.clone());
    vcx.update(|window, cx| filter.update(cx, |s, cx| s.focus(window, cx)));
    vcx.simulate_keystrokes("secondary-s");
    settle(&mut vcx);
    assert!(std::fs::read_to_string(&path).unwrap().contains("Enabled = false"));
    // the action straight away, as the key binding sends it
    vcx.update(|window, cx| window.dispatch_action(Box::new(SaveConfig), cx));
    settle(&mut vcx);
    // close: back to the list
    click(&mut vcx, "cfg-cancel");
    assert_eq!(page(&mut vcx, &ws), Page::Configs);
    assert!(vcx.update(|_, cx| ws.read(cx).cfg.editor.is_none()));
}

#[gpui::test]
fn filter_and_folding(cx: &mut TestAppContext) {
    let (_f, ws, mut vcx, _) = editor(cx);
    let filter = vcx.update(|_, cx| ws.read(cx).cfg.editor.as_ref().unwrap().filter.clone());
    // by name: only the other section is left
    type_into(&mut vcx, &filter, "count");
    assert!(crate::tests::probe::bounds(&mut vcx, "sec#1").is_some());
    assert!(!has(&mut vcx, "cfg-b#0"));
    // by description
    type_into(&mut vcx, &filter, "pick MANY");
    assert!(crate::tests::probe::bounds(&mut vcx, "ms#2000").is_some());
    assert!(!has(&mut vcx, "cfg-s#1"));
    // nothing matches: nothing shown
    type_into(&mut vcx, &filter, "zzz");
    assert!(crate::tests::probe::bounds(&mut vcx, "sec#0").is_none());
    type_into(&mut vcx, &filter, "");
    // fold the first section and open it again
    click(&mut vcx, "sec#0");
    assert_eq!(vcx.update(|_, cx| ws.read(cx).cfg.editor.as_ref().unwrap().collapsed.clone()), vec!["General".to_string()]);
    assert!(!has(&mut vcx, "cfg-b#0"));
    click(&mut vcx, "sec#0");
    assert!(vcx.update(|_, cx| ws.read(cx).cfg.editor.as_ref().unwrap().collapsed.is_empty()));
    assert!(has(&mut vcx, "cfg-b#0"));
}

fn raw_text(vcx: &mut VisualTestContext, ws: &Entity<Workspace>) -> String {
    vcx.update(|_, cx| ws.read(cx).cfg.editor.as_ref().unwrap().raw.read(cx).value().to_string())
}

fn set_raw(vcx: &mut VisualTestContext, ws: &Entity<Workspace>, text: &str) {
    let raw = vcx.update(|_, cx| ws.read(cx).cfg.editor.as_ref().unwrap().raw.clone());
    vcx.update(|window, cx| raw.update(cx, |s, cx| s.focus(window, cx)));
    settle(vcx);
    vcx.simulate_keystrokes("secondary-a backspace");
    vcx.simulate_input(text);
    settle(vcx);
}

/// Types `text` into the field `input` as a user would (its change events fire).
fn type_in(vcx: &mut VisualTestContext, input: &Entity<gpui_kit::component::input::InputState>, text: &str) {
    vcx.update(|window, cx| input.update(cx, |s, cx| s.focus(window, cx)));
    settle(vcx);
    vcx.simulate_keystrokes("secondary-a backspace");
    if !text.is_empty() {
        vcx.simulate_input(text);
    }
    settle(vcx);
}

#[gpui::test]
fn raw_text_and_editor_agree(cx: &mut TestAppContext) {
    let (_f, ws, mut vcx, path) = editor(cx);
    // a change in the editor shows in the raw text
    click(&mut vcx, "cfg-b#0");
    click_label(&mut vcx, "Raw text");
    assert!(vcx.update(|_, cx| ws.read(cx).cfg.editor.as_ref().unwrap().raw_mode));
    assert!(raw_text(&mut vcx, &ws).contains("Enabled = true"));
    assert!(enabled(&mut vcx, "cfg-save"), "raw text can always be saved");
    // edited by hand: a value and a new line
    let edited = raw_text(&mut vcx, &ws).replace("Name = Bob", "Name = Carol").replace("Count = 5", "Count = 7\n\n## Added by hand\nExtra = 1");
    set_raw(&mut vcx, &ws, &edited);
    click_label(&mut vcx, "Editor");
    assert!(!vcx.update(|_, cx| ws.read(cx).cfg.editor.as_ref().unwrap().raw_mode));
    assert_eq!(value(&mut vcx, &ws, 0, 3), "Carol");
    assert_eq!(value(&mut vcx, &ws, 1, 0), "7");
    // the text field shows the value the raw text gave it
    let input_value = vcx.update(|_, cx| ws.read(cx).cfg.editor.as_ref().unwrap().inputs[&(0, 3)].read(cx).value().to_string());
    assert_eq!(input_value, "Carol", "the field follows the raw text");
    // a setting changed back to what the file has is still written
    let input = vcx.update(|_, cx| ws.read(cx).cfg.editor.as_ref().unwrap().inputs[&(0, 3)].clone());
    type_in(&mut vcx, &input, "Bob");
    // back to the raw text: the hand-made line is still there
    click_label(&mut vcx, "Raw text");
    let raw = raw_text(&mut vcx, &ws);
    assert!(raw.contains("Extra = 1"), "the line added by hand survives switching:\n{raw}");
    assert!(raw.contains("Name = Bob"), "{raw}");
    click_label(&mut vcx, "Editor");
    // saved from the editor, the hand-made line is kept too
    click(&mut vcx, "cfg-save");
    let text = std::fs::read_to_string(&path).unwrap();
    for line in ["Enabled = true", "Name = Bob", "Count = 7", "## Added by hand", "Extra = 1"] {
        assert!(text.contains(line), "{line} in\n{text}");
    }
    // switching to the tab that shows already changes nothing
    click_label(&mut vcx, "Editor");
    click_label(&mut vcx, "Raw text");
    click_label(&mut vcx, "Raw text");
    // saved in raw mode: exactly the text
    set_raw(&mut vcx, &ws, "[General]\nEnabled = false\n");
    click(&mut vcx, "cfg-save");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "[General]\nEnabled = false\n");
}

#[gpui::test]
fn other_files_open_as_raw_text(cx: &mut TestAppContext) {
    let (f, ws, mut vcx) = setup(cx);
    for name in ["data.json", "list.yml", "notes.txt", "old.ini"] {
        let path = config_dir(&f).join(name);
        go(&mut vcx, &ws, Page::ConfigEdit(path.clone()));
        let (raw_mode, sections) = vcx.update(|_, cx| {
            let ed = ws.read(cx).cfg.editor.as_ref().unwrap();
            (ed.raw_mode, ed.sections.len())
        });
        assert!(raw_mode && sections == 0, "{name}");
        assert!(!has(&mut vcx, "cfg-mode"), "no editor tab for {name}");
        set_raw(&mut vcx, &ws, "changed\n");
        assert!(vcx.update(|_, cx| ws.read(cx).cfg.editor.as_ref().unwrap().dirty));
        click(&mut vcx, "cfg-save");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "changed\n");
    }
    // a file without an extension
    let bare = config_dir(&f).join("README");
    std::fs::write(&bare, "x").unwrap();
    go(&mut vcx, &ws, Page::ConfigEdit(bare));
    assert!(vcx.update(|_, cx| ws.read(cx).cfg.editor.as_ref().unwrap().raw_mode));
}

#[gpui::test]
fn open_and_save_failures_show_errors(cx: &mut TestAppContext) {
    let (f, ws, mut vcx) = setup(cx);
    // a file that is not there: an error, and the page stays empty
    go(&mut vcx, &ws, Page::ConfigEdit(config_dir(&f).join("gone.cfg")));
    assert!(vcx.update(|_, cx| ws.read(cx).cfg.editor.is_none()));
    assert!(error_shown(&mut vcx));
    click(&mut vcx, "err-ok");
    // the folder went away while the editor was open: saving fails with an error
    let path = config_dir(&f).join("Test.cfg");
    go(&mut vcx, &ws, Page::ConfigEdit(path));
    click(&mut vcx, "cfg-b#0");
    std::fs::remove_dir_all(config_dir(&f)).unwrap();
    click(&mut vcx, "cfg-save");
    assert!(error_shown(&mut vcx));
    assert!(vcx.update(|_, cx| ws.read(cx).cfg.editor.as_ref().unwrap().dirty), "still unsaved");
}

#[gpui::test]
fn state_resets(cx: &mut TestAppContext) {
    let (f, ws, mut vcx, _) = editor(cx);
    vcx.update(|_, cx| {
        ws.update(cx, |w, _| {
            w.cfg.reset();
            assert!(w.cfg.files.is_empty() && w.cfg.editor.is_none());
            w.cfg.refresh(&f.profile_dir("Default"));
            assert_eq!(w.cfg.files.len(), 6);
        })
    });
    // no editor: switching modes does nothing
    vcx.update(|window, cx| ws.update(cx, |w, cx| w.set_raw_mode(true, window, cx)));
    // set_entry on a setting that is not there changes nothing
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.set_entry(9, 9, "x".into(), cx)));
}
