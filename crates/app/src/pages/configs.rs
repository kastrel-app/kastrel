//! Config editor: file list + structured BepInEx editor + raw text editor.
use crate::i18n::tr;
use crate::state::*;
use crate::widgets::*;
use crate::workspace::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Editor as CodeEditor, EditorState, Input, InputEvent, InputState};
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu, PopupMenuItem};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::Sizable;
use gpui_kit::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::component::Disableable as _;
use kastrel_core::cfg::{self, DisplayType, Section};
use kastrel_core::configs::{self, ConfigFile};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

actions!(kastrel_cfg, [SaveConfig]);

pub fn bind(cx: &mut App) {
    cx.bind_keys([crate::workspace::key("secondary-s", SaveConfig, "ConfigEditor", cx)]);
}

pub struct Editor {
    pub path: PathBuf,
    pub original: String,
    /// The text the structured view edits: the file as opened (or saved), or the raw text it
    /// was switched back from. Only the settings changed against it are written into it.
    pub text: String,
    pub sections: Vec<Section>,
    pub raw: Entity<EditorState>,
    pub inputs: HashMap<(usize, usize), Entity<InputState>>,
    pub raw_mode: bool,
    pub collapsed: Vec<String>,
    pub dirty: bool,
    pub filter: Entity<InputState>,
}

pub struct ConfigState {
    pub search: Entity<InputState>,
    pub files: Vec<ConfigFile>,
    pub by_date: bool,
    pub reverse: bool,
    pub editor: Option<Editor>,
    pub open_pending: Option<PathBuf>,
}

impl ConfigState {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search config files  (Ctrl+F)")));
        cx.subscribe(&search, |_, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify()
            }
        })
        .detach();
        Self { search, files: vec![], by_date: false, reverse: false, editor: None, open_pending: None }
    }
    pub fn reset(&mut self) {
        self.files.clear();
        self.editor = None;
    }
    pub fn refresh(&mut self, profile: &Path) {
        self.files = configs::discover(profile);
        self.editor = None;
    }
}

impl Workspace {
    fn open_editor(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                self.error(kastrel_core::Error::new(tr("Failed to open config file"), e.to_string()));
                return;
            }
        };
        let is_cfg = path.extension().map(|e| e == "cfg").unwrap_or(false);
        let sections = if is_cfg { cfg::parse(&text) } else { vec![] };
        let lang = match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
            "json" => "json",
            "yml" | "yaml" => "yaml",
            "ini" | "cfg" => "ini",
            _ => "text",
        };
        let raw = cx.new(|cx| EditorState::new(window, cx).language(lang).line_number(true).default_value(text.clone()));
        cx.subscribe(&raw, |this, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                if let Some(e) = &mut this.cfg.editor {
                    e.dirty = true;
                }
                cx.notify()
            }
        })
        .detach();
        let inputs = Self::entry_inputs(&sections, window, cx);
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Filter settings…")));
        cx.subscribe(&filter, |_, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify()
            }
        })
        .detach();
        self.cfg.editor = Some(Editor { path, original: text.clone(), text, sections, raw, inputs, raw_mode: !is_cfg, collapsed: vec![], dirty: false, filter });
    }

    /// A text field for every setting typed in as text, writing back into the editor's sections.
    fn entry_inputs(sections: &[Section], window: &mut Window, cx: &mut Context<Self>) -> HashMap<(usize, usize), Entity<InputState>> {
        let mut inputs = HashMap::new();
        for (si, s) in sections.iter().enumerate() {
            for (ei, e) in s.entries.iter().enumerate() {
                if e.display == DisplayType::Input {
                    let st = cx.new(|cx| InputState::new(window, cx).default_value(e.value.clone()));
                    cx.subscribe(&st, move |this, st, ev: &InputEvent, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let v = st.read(cx).value().to_string();
                            if let Some(ed) = &mut this.cfg.editor {
                                if let Some(entry) = ed.sections.get_mut(si).and_then(|s| s.entries.get_mut(ei)) {
                                    entry.value = v;
                                    ed.dirty = true;
                                }
                            }
                            cx.notify()
                        }
                    })
                    .detach();
                    inputs.insert((si, ei), st);
                }
            }
        }
        inputs
    }

    /// The structured view's settings written into the text it edits: every setting whose value
    /// differs from that text is rewritten, everything else is kept as it is.
    fn editor_text(ed: &Editor) -> String {
        let base = cfg::parse(&ed.text);
        let mut secs = ed.sections.clone();
        for s in &mut secs {
            let b = base.iter().find(|b| b.name == s.name);
            for e in &mut s.entries {
                e.original = b.and_then(|b| b.entries.iter().find(|x| x.name == e.name)).map(|x| x.value.clone()).unwrap_or_default();
            }
        }
        cfg::patch_text(&ed.text, &secs)
    }

    /// Switches between the structured editor and the raw text, carrying the edits over.
    fn set_raw_mode(&mut self, to_raw: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = &mut self.cfg.editor else { return };
        if to_raw && !ed.raw_mode {
            let t = Self::editor_text(ed);
            ed.raw.update(cx, |s, cx| s.set_value(t, window, cx));
        } else if !to_raw && ed.raw_mode {
            // the structured view edits the raw text from now on; "unsaved" still means "not
            // in the file"
            let t = ed.raw.read(cx).value().to_string();
            let saved = cfg::parse(&ed.original);
            let mut secs = cfg::parse(&t);
            for s in &mut secs {
                if let Some(b) = saved.iter().find(|b| b.name == s.name) {
                    for e in &mut s.entries {
                        if let Some(be) = b.entries.iter().find(|x| x.name == e.name) {
                            e.original = be.value.clone();
                        }
                    }
                }
            }
            let inputs = Self::entry_inputs(&secs, window, cx);
            if let Some(ed) = &mut self.cfg.editor {
                ed.text = t;
                ed.sections = secs;
                ed.inputs = inputs;
            }
        }
        if let Some(ed) = &mut self.cfg.editor {
            ed.raw_mode = to_raw;
        }
        cx.notify()
    }

    fn save_config(&mut self, cx: &mut Context<Self>) {
        let Some(ed) = &mut self.cfg.editor else { return };
        let text = if ed.raw_mode { ed.raw.read(cx).value().to_string() } else { Self::editor_text(ed) };
        match std::fs::write(&ed.path, &text) {
            Ok(()) => {
                ed.original = text.clone();
                ed.text = text.clone();
                for s in &mut ed.sections {
                    for e in &mut s.entries {
                        e.original = e.value.clone();
                    }
                }
                ed.dirty = false;
                let name = ed.path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
                self.toast(format!("Saved {name}"));
            }
            Err(e) => self.error(kastrel_core::Error::new(tr("Failed to save config file"), e.to_string()).with_solution(tr("Is the game still running? Close it and try again."))),
        }
        cx.notify();
    }

    fn set_entry(&mut self, si: usize, ei: usize, v: String, cx: &mut Context<Self>) {
        if let Some(ed) = &mut self.cfg.editor {
            if let Some(e) = ed.sections.get_mut(si).and_then(|s| s.entries.get_mut(ei)) {
                e.value = v;
                ed.dirty = true;
            }
        }
        cx.notify();
    }

    pub fn render_configs(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(p) = self.cfg.open_pending.take() {
            self.open_editor(p, window, cx);
        }
        if let (Page::ConfigEdit(_), Some(_)) = (self.current_page(), &self.cfg.editor) {
            return self.render_editor(cx).into_any_element();
        }
        if matches!(self.current_page(), Page::ConfigEdit(_)) && self.cfg.editor.is_none() {
            // editor failed to open
            return div().into_any_element();
        }
        let p = self.pal;
        let q = self.cfg.search.read(cx).value().to_lowercase();
        let mut files: Vec<ConfigFile> = self.cfg.files.iter().filter(|f| f.name.to_lowercase().contains(&q)).cloned().collect();
        if self.cfg.by_date {
            files.sort_by(|a, b| b.modified.cmp(&a.modified));
        } else {
            files.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        }
        if self.cfg.reverse {
            files.reverse();
        }
        let ws = cx.entity();
        let rows: Vec<AnyElement> = files
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let path = f.path.clone();
                let p2 = f.path.clone();
                let ws2 = ws.clone();
                let modified = f.modified.map(|m| chrono::DateTime::<chrono::Local>::from(m).format("%d.%m.%Y %H:%M").to_string()).unwrap_or_default();
                pressable(("cfg", i))
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .rounded(px(10.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .cursor_pointer()
                    .hover(|s| s.bg(p.surface_hover))
                    .child(icon(if f.name.ends_with(".cfg") { IconName::FileCog } else { IconName::FileText }).size_4().text_color(p.muted))
                    .child(div().flex_1().min_w_0().text_sm().truncate().child(f.name.clone()))
                    .child(div().text_xs().text_color(p.dim).child(format!("{} · {}", kastrel_core::fsutil::human_size(f.size), modified)))
                    .child(Button::new(("cfg-edit", i)).small().ghost().icon(IconName::Pencil).label(tr("Edit")).on_click(cx.listener({
                        let path = path.clone();
                        move |this, _, _, cx| this.navigate(Page::ConfigEdit(path.clone()), cx)
                    })))
                    .on_click(cx.listener(move |this, _, _, cx| this.navigate(Page::ConfigEdit(path.clone()), cx)))
                    .context_menu(move |menu, _, _| {
                        let (a, b, c) = (p2.clone(), p2.clone(), p2.clone());
                        let w = ws2.clone();
                        let w2 = ws2.clone();
                        menu.item(PopupMenuItem::new(tr("Edit")).icon(IconName::Pencil).on_click(move |_, _, cx| w.update(cx, |this, cx| this.navigate(Page::ConfigEdit(a.clone()), cx))))
                            .item(PopupMenuItem::new(tr("Open with default app")).icon(IconName::ExternalLink).on_click(move |_, _, _| kastrel_core::fsutil::open_path(&b)))
                            .item(PopupMenuItem::new(tr("Show in folder")).icon(IconName::FolderOpen).on_click({
                                let b = c.clone();
                                move |_, _, _| kastrel_core::fsutil::reveal_path(&b)
                            }))
                            .separator()
                            .item(PopupMenuItem::new(tr("Delete")).icon(IconName::Trash).on_click(move |_, window, cx| {
                                let path = c.clone();
                                let w = w2.clone();
                                crate::dialogs::confirm(window, cx, tr("Delete config file?").into(), format!("{} will be deleted. The mod regenerates it on the next game start.", path.display()), tr("Delete"), true, move |_, cx| {
                                    let path = path.clone();
                                    w.update(cx, |this, cx| {
                                        if let Err(e) = std::fs::remove_file(&path) {
                                            this.error(kastrel_core::Error::new(tr("Failed to delete config file"), e.to_string()));
                                        }
                                        let dir = this.profile_dir();
                                        this.cfg.refresh(&dir);
                                        cx.notify()
                                    })
                                });
                            }))
                    })
                    .into_any_element()
            })
            .collect();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .px_6()
                    .pt_4()
                    .pb_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(px(340.)).child(Input::new(&self.cfg.search).cleanable(true).prefix(icon(IconName::Search).size_4().text_color(p.dim))))
                    .child(Button::new("cfg-sort").small().ghost().icon(IconName::ArrowUpDown).label(if self.cfg.by_date { tr("Last updated") } else { "Name" }).dropdown_menu({
                        let ws = ws.clone();
                        let (bd, rv) = (self.cfg.by_date, self.cfg.reverse);
                        move |menu, _, _| {
                            let (a, b, c) = (ws.clone(), ws.clone(), ws.clone());
                            menu.item(PopupMenuItem::new("Name").checked(!bd).on_click(move |_, _, cx| a.update(cx, |t, cx| { t.cfg.by_date = false; cx.notify() })))
                                .item(PopupMenuItem::new(tr("Last updated")).checked(bd).on_click(move |_, _, cx| b.update(cx, |t, cx| { t.cfg.by_date = true; cx.notify() })))
                                .separator()
                                .item(PopupMenuItem::new(tr("Reverse")).checked(rv).on_click(move |_, _, cx| c.update(cx, |t, cx| { t.cfg.reverse = !t.cfg.reverse; cx.notify() })))
                        }
                    }))
                    .child(div().flex_1())
                    .child(div().text_xs().text_color(p.dim).child(plural(files.len(), "file")))
                    .child(Button::new("cfg-refresh").small().ghost().icon(IconName::RefreshCw).on_click(cx.listener(|this, _, _, cx| {
                        let d = this.profile_dir();
                        this.cfg.refresh(&d);
                        cx.notify()
                    }))),
            )
            .child(div().px_6().pb_2().child(banner(&p, p.info, IconName::Info).child(tr("Configuration files are generated after launching the game, with the mod installed, at least once."))))
            .child(
                div().id("cfg-list").track_scroll(&self.hero_scroll).on_scroll(cx.listener(|_, _, _, cx| cx.notify())).flex_1().min_h_0().overflow_y_scroll().px_6().pb_6().child(if rows.is_empty() {
                    empty_state(&p, IconName::FileCog, tr("No config files yet"), tr("Start the game modded once so mods can create their configuration files.")).into_any_element()
                } else {
                    div().flex().flex_col().gap_1p5().children(rows).into_any_element()
                }),
            )
            .child(vbar(&self.hero_scroll))
            .into_any_element()
    }

    fn render_editor(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let ed = self.cfg.editor.as_ref().unwrap();
        let raw_mode = ed.raw_mode;
        let dirty = ed.dirty;
        let is_cfg = ed.path.extension().map(|e| e == "cfg").unwrap_or(false);
        let filter = ed.filter.read(cx).value().to_lowercase();
        let body: AnyElement = if raw_mode {
            div().size_full().p_4().child(CodeEditor::new(&ed.raw)).into_any_element()
        } else {
            let ws = cx.entity();
            let sections: Vec<AnyElement> = ed
                .sections
                .iter()
                .enumerate()
                .map(|(si, s)| {
                    let collapsed = ed.collapsed.contains(&s.name);
                    let visible: Vec<(usize, &cfg::Entry)> = s
                        .entries
                        .iter()
                        .enumerate()
                        .filter(|(_, e)| filter.is_empty() || e.name.to_lowercase().contains(&filter) || e.comments.iter().any(|c| c.display.to_lowercase().contains(&filter)))
                        .collect();
                    if visible.is_empty() && !filter.is_empty() {
                        return div().into_any_element();
                    }
                    let sname = s.name.clone();
                    let entries: Vec<AnyElement> = if collapsed {
                        vec![]
                    } else {
                        visible
                            .into_iter()
                            .map(|(ei, e)| {
                                let desc: Vec<String> = e.comments.iter().filter(|c| c.is_description).map(|c| c.display.clone()).collect();
                                let meta: Vec<String> = e.comments.iter().filter(|c| !c.is_description).map(|c| c.display.clone()).collect();
                                let control: AnyElement = match e.display {
                                    DisplayType::Boolean => {
                                        let ws = ws.clone();
                                        Switch::new(("cfg-b", si * 10000 + ei)).checked(e.value.eq_ignore_ascii_case("true")).on_click(move |c, _, cx| {
                                            let v = if *c { "true" } else { "false" }.to_string();
                                            ws.update(cx, |this, cx| this.set_entry(si, ei, v, cx))
                                        })
                                        .into_any_element()
                                    }
                                    DisplayType::SingleSelect => {
                                        let opts = e.options();
                                        let cur = e.value.clone();
                                        let ws = ws.clone();
                                        Button::new(("cfg-s", si * 10000 + ei)).small().outline().label(cur.clone()).icon(IconName::ChevronDown).dropdown_menu(move |menu, _, _| {
                                            let mut menu = menu.max_h(px(360.)).scrollable(true);
                                            for o in &opts {
                                                let ws = ws.clone();
                                                let o2 = o.clone();
                                                menu = menu.item(PopupMenuItem::new(o.clone()).checked(*o == cur).on_click(move |_, _, cx| ws.update(cx, |this, cx| this.set_entry(si, ei, o2.clone(), cx))));
                                            }
                                            menu
                                        })
                                        .into_any_element()
                                    }
                                    DisplayType::MultiSelect => {
                                        let opts = e.options();
                                        let cur = e.multi_values();
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .gap_1()
                                            .max_w(px(420.))
                                            .children(opts.into_iter().enumerate().map(|(oi, o)| {
                                                let on = cur.contains(&o);
                                                let cur2 = cur.clone();
                                                let ws = ws.clone();
                                                pressable(("ms", si * 1_000_000 + ei * 1000 + oi))
                                                    .px_2()
                                                    .py_0p5()
                                                    .rounded(px(6.))
                                                    .text_xs()
                                                    .cursor_pointer()
                                                    .bg(if on { p.accent_soft } else { p.surface })
                                                    .text_color(if on { p.accent } else { p.muted })
                                                    .border_1()
                                                    .border_color(if on { p.accent.opacity(0.4) } else { p.border })
                                                    .child(o.clone())
                                                    .on_click(move |_, _, cx| {
                                                        let mut v = cur2.clone();
                                                        if let Some(i) = v.iter().position(|x| *x == o) { v.remove(i); } else { v.push(o.clone()); }
                                                        let s = v.join(", ");
                                                        ws.update(cx, |this, cx| this.set_entry(si, ei, s, cx))
                                                    })
                                            }))
                                            .into_any_element()
                                    }
                                    DisplayType::Input => match ed.inputs.get(&(si, ei)) {
                                        Some(st) => div().w(px(320.)).child(Input::new(st).small()).into_any_element(),
                                        None => div().child(e.value.clone()).into_any_element(),
                                    },
                                };
                                let default = e.default_value();
                                let changed = default.as_ref().map(|d| *d != e.value).unwrap_or(false);
                                div()
                                    .flex()
                                    .items_start()
                                    .gap_6()
                                    .px_4()
                                    .py_3()
                                    .border_t_1()
                                    .border_color(p.border)
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(e.name.clone()))
                                                    .when(e.is_dirty(), |d| d.child(tag(tr("Unsaved"), p.warning)))
                                                    .when(changed && !e.is_dirty(), |d| d.child(tag(tr("Modified"), p.info))),
                                            )
                                            .children(desc.into_iter().map(|d| div().text_sm().text_color(p.muted).child(d)))
                                            .children(meta.into_iter().take(4).map(|d| div().text_xs().text_color(p.dim).child(d))),
                                    )
                                    .child(div().flex_shrink_0().child(control))
                                    .into_any_element()
                            })
                            .collect()
                    };
                    let n = s.entries.len();
                    card(&p)
                        .overflow_hidden()
                        .child(
                            pressable(("sec", si))
                                .flex()
                                .items_center()
                                .gap_2()
                                .px_4()
                                .py_2p5()
                                .cursor_pointer()
                                .hover(|s| s.bg(p.surface_hover))
                                .child(icon(if collapsed { IconName::ChevronRight } else { IconName::ChevronDown }).size_4().text_color(p.muted))
                                .child(div().text_sm().font_weight(FontWeight::BOLD).child(s.name.clone()))
                                .child(div().text_xs().text_color(p.dim).child(if collapsed { format!("({n} hidden)") } else { plural(n, "setting") }))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(ed) = &mut this.cfg.editor {
                                        if let Some(i) = ed.collapsed.iter().position(|x| *x == sname) { ed.collapsed.remove(i); } else { ed.collapsed.push(sname.clone()); }
                                    }
                                    cx.notify()
                                })),
                        )
                        .children(entries)
                        .into_any_element()
                })
                .collect();
            div().id("cfg-struct").size_full().overflow_y_scroll().p_6().child(div().flex().flex_col().gap_3().children(sections)).into_any_element()
        };
        let index: Vec<AnyElement> = if raw_mode {
            vec![]
        } else {
            ed.sections.iter().map(|s| div().text_xs().text_color(p.muted).py_0p5().child(s.name.clone()).into_any_element()).collect()
        };
        let path = ed.path.clone();
        div()
            .key_context("ConfigEditor")
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(|this, _: &SaveConfig, _, cx| this.save_config(cx)))
            .child(
                div()
                    .px_6()
                    .pt_4()
                    .pb_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().flex().flex_col().child(div().text_lg().font_weight(FontWeight::BOLD).truncate().child(path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default())).child(div().text_xs().text_color(p.dim).truncate().child(path.display().to_string())))
                    .when(is_cfg, |d| {
                        d.child(
                            TabBar::new("cfg-mode")
                                .segmented()
                                .selected_index(if raw_mode { 1 } else { 0 })
                                .child(Tab::new().label("Editor"))
                                .child(Tab::new().label(tr("Raw text")))
                                .on_click(cx.listener(|this, ix: &usize, window, cx| this.set_raw_mode(*ix == 1, window, cx))),
                        )
                    })
                    .when(!raw_mode, |d| {
                        d.child(div().w(px(200.)).flex_shrink_0().child(Input::new(&self.cfg.editor.as_ref().unwrap().filter).small().cleanable(true)))
                    })
                    .child(Button::new("cfg-cancel").ghost().label(tr("Close")).on_click(cx.listener(|this, _, _, cx| {
                        this.cfg.editor = None;
                        this.navigate(Page::Configs, cx)
                    })))
                    .child(Button::new("cfg-save").primary().icon(IconName::Check).label(tr("Save")).tooltip("Ctrl+S").disabled(!dirty && !raw_mode).on_click(cx.listener(|this, _, _, cx| this.save_config(cx)))),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .when(!index.is_empty(), |d| d.child(div().id("cfg-index").w(px(180.)).h_full().overflow_y_scroll().px_6().py_6().flex().flex_col().child(section_label(&p, tr("Sections"))).children(index)))
                    .child(div().flex_1().min_w_0().h_full().child(body)),
            )
    }
}

#[cfg(test)]
#[path = "../tests/configs.rs"]
mod tests;
