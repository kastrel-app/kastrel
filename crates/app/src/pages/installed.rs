//! Installed mods page: search/sort, multi-select, drag & drop order, context menus.
use crate::i18n::tr;
use crate::state::*;
use crate::widgets::*;
use crate::workspace::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu, PopupMenuItem};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::Sizable;
use gpui_kit::*;
use gpui_kit::prelude::FluentBuilder as _;
use kastrel_core::deps;
use kastrel_core::manifest::InstalledMod;
use kastrel_core::settings::{DisabledPosition, SortBy, SortDirection};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

pub struct InstalledState {
    pub search: Entity<InputState>,
    pub selected: Vec<String>,
    pub anchor: Option<String>,
    pub expanded: HashSet<String>,
    pub unlinked_filter: bool,
    pub hide_update_banner: bool,
    pub icons: HashMap<String, Option<PathBuf>>,
}

impl InstalledState {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search installed mods  (Ctrl+F)")));
        cx.subscribe(&search, |_, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        Self {
            search,
            selected: vec![],
            anchor: None,
            expanded: HashSet::new(),
            unlinked_filter: false,
            hide_update_banner: false,
            icons: HashMap::new(),
        }
    }
    pub fn reset(&mut self) {
        self.selected.clear();
        self.anchor = None;
        self.expanded.clear();
        self.unlinked_filter = false;
        self.icons.clear();
    }
}

#[derive(Clone)]
pub struct DraggedMods {
    pub names: Vec<String>,
    pub label: String,
}

pub struct DragPreview {
    label: String,
    pal: crate::theme::Palette,
}

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        div()
            .px_3()
            .py_1p5()
            .rounded(px(8.))
            .bg(p.popover)
            .border_1()
            .border_color(p.accent)
            .shadow_lg()
            .text_sm()
            .text_color(p.text)
            .flex()
            .items_center()
            .gap_2()
            .child(icon(IconName::GripVertical).size_3p5().text_color(p.accent))
            .child(self.label.clone())
    }
}

impl Workspace {
    pub fn visible_mods(&self, cx: &App) -> Vec<InstalledMod> {
        let q = self.inst.search.read(cx).value().to_string();
        let keys = kastrel_core::thunderstore::search_keys(&q);
        let gs = &self.game_settings;
        let list = self.packages();
        let mut v: Vec<InstalledMod> = self
            .mods
            .iter()
            .filter(|m| {
                keys.iter().all(|k| {
                    m.display_name.replace([' ', '_'], "").to_lowercase().contains(k.as_str())
                        || m.name.to_lowercase().contains(k.as_str())
                        || m.description.to_lowercase().contains(k.as_str())
                })
            })
            .filter(|m| !self.inst.unlinked_filter || list.as_ref().map(|l| deps::is_unlinked(m, l) && !m.trusted_package).unwrap_or(false))
            .cloned()
            .collect();
        match gs.installed_sort_by {
            SortBy::Custom => {}
            SortBy::ModName => v.sort_by(|a, b| a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase())),
            SortBy::Author => v.sort_by(|a, b| a.author_name.to_lowercase().cmp(&b.author_name.to_lowercase())),
            SortBy::InstallDate => v.sort_by(|a, b| b.installed_at_time.cmp(&a.installed_at_time)),
        }
        if gs.installed_sort_direction == SortDirection::Reverse {
            v.reverse();
        }
        match gs.installed_disable_position {
            DisabledPosition::None => v.retain(|m| m.enabled),
            DisabledPosition::First => v.sort_by_key(|m| m.enabled),
            DisabledPosition::Last => v.sort_by_key(|m| !m.enabled),
            DisabledPosition::Custom => {}
        }
        v
    }

    pub fn can_reorder(&self, cx: &App) -> bool {
        let gs = &self.game_settings;
        gs.installed_sort_by == SortBy::Custom
            && gs.installed_sort_direction == SortDirection::Standard
            && gs.installed_disable_position == DisabledPosition::Custom
            && self.inst.search.read(cx).value().trim().is_empty()
            && !self.inst.unlinked_filter
    }

    fn mod_icon(&mut self, m: &InstalledMod) -> Option<PathBuf> {
        if let Some(p) = self.inst.icons.get(&m.name) {
            return match p {
                Some(p) => Some(p.clone()),
                None => self.online_icon(&m.name),
            };
        }
        // cache first: profile copies get renamed to .old when a mod is disabled
        let b = self.paths.package_cache(&self.folder(), &m.name, &m.version.to_string()).join("icon.png");
        let p = if b.is_file() {
            Some(b)
        } else {
            let a = self.profile_dir().join("BepInEx").join("plugins").join(&m.name).join("icon.png");
            a.is_file().then_some(a)
        };
        self.inst.icons.insert(m.name.clone(), p.clone());
        p.or_else(|| self.online_icon(&m.name))
    }

    /// Thunderstore icon for a mod without a local one, e.g. the mod loader of a profile imported from
    /// r2modman: it is neither in our download cache nor does it keep an icon in the profile.
    /// Not memoised, the image is downloaded in the background and shows up once it has arrived.
    fn online_icon(&mut self, name: &str) -> Option<PathBuf> {
        let url = self.packages().and_then(|l| l.get(name).map(|pkg| kastrel_core::thunderstore::replace_cdn_host(&pkg.latest().icon)))?;
        self.images.get(&url)
    }

    /// A click on a mod: alone it selects that one, with Ctrl (⌘ on macOS) it adds or takes it
    /// away, with Shift it selects from the last one clicked.
    fn click_mod(&mut self, name: &str, modifiers: Modifiers, visible: &[String], cx: &App) {
        let add = modifiers.secondary(cx);
        let st = &mut self.inst;
        if modifiers.shift {
            if let Some(a) = &st.anchor {
                let ia = visible.iter().position(|x| x == a);
                let ib = visible.iter().position(|x| x == name);
                if let (Some(ia), Some(ib)) = (ia, ib) {
                    let (lo, hi) = (ia.min(ib), ia.max(ib));
                    if !add {
                        st.selected.clear();
                    }
                    for n in &visible[lo..=hi] {
                        if !st.selected.contains(n) {
                            st.selected.push(n.clone());
                        }
                    }
                    return;
                }
            }
        }
        if add {
            if let Some(i) = st.selected.iter().position(|x| x == name) {
                st.selected.remove(i);
            } else {
                st.selected.push(name.to_string());
            }
        } else {
            st.selected = vec![name.to_string()];
        }
        st.anchor = Some(name.to_string());
    }

    /// Enable (with dependencies) or disable (asking about dependants).
    pub fn request_toggle(&mut self, name: &str, enable: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.mods.iter().find(|m| m.name == name).cloned() else { return };
        if enable {
            let mut names: Vec<String> = deps::dependencies(&m, &self.mods).iter().filter(|d| !d.enabled).map(|d| d.name.clone()).collect();
            names.push(m.name.clone());
            self.set_enabled(names, true, true);
        } else {
            let dependants: Vec<InstalledMod> = deps::dependants(&m, &self.mods).into_iter().filter(|d| d.enabled).cloned().collect();
            if dependants.is_empty() {
                self.set_enabled(vec![m.name.clone()], false, true);
            } else {
                crate::dialogs::with_dependants(cx.entity(), m, dependants, false, window, cx);
            }
        }
        cx.notify();
    }

    pub fn request_uninstall(&mut self, names: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        if names.len() == 1 {
            let Some(m) = self.mods.iter().find(|m| m.name == names[0]).cloned() else { return };
            let dependants: Vec<InstalledMod> = deps::dependants(&m, &self.mods).into_iter().cloned().collect();
            if dependants.is_empty() {
                self.uninstall(names);
                self.toast(format!("\"{}\" {}", m.display_name, tr("uninstalled. Press Ctrl+Z to undo.")));
            } else {
                crate::dialogs::with_dependants(cx.entity(), m, dependants, true, window, cx);
            }
        } else if !names.is_empty() {
            let ws = cx.entity();
            let n = names.len();
            crate::dialogs::confirm(
                window,
                cx,
                format!("Uninstall {}?", plural(n, "mod")),
                "The selected mods will be removed from this profile. You can undo this with Ctrl+Z.".to_string(),
                tr("Uninstall"),
                true,
                move |_, cx| {
                    ws.update(cx, |this, cx| {
                        this.uninstall(names.clone());
                        this.inst.selected.clear();
                        cx.notify();
                    })
                },
            );
        }
        cx.notify();
    }

    fn move_mods(&mut self, names: &[String], target: &str, cx: &mut Context<Self>) {
        if names.iter().any(|n| n == target) {
            return;
        }
        let mut order: Vec<String> = self.mods.iter().map(|m| m.name.clone()).filter(|n| !names.contains(n)).collect();
        let to = order.iter().position(|n| n == target).unwrap_or(order.len());
        let from_first = self.mods.iter().position(|m| names.contains(&m.name)).unwrap_or(0);
        let target_orig = self.mods.iter().position(|m| m.name == target).unwrap_or(0);
        // moving down -> insert after target; moving up -> before target
        let at = if from_first < target_orig { to + 1 } else { to };
        let moving: Vec<String> = self.mods.iter().map(|m| m.name.clone()).filter(|n| names.contains(n)).collect();
        for (i, n) in moving.into_iter().enumerate() {
            order.insert((at + i).min(order.len()), n);
        }
        self.reorder(order, true);
        cx.notify();
    }

    fn mod_context_menu(ws: Entity<Workspace>, m: InstalledMod, is_loader: bool, outdated: bool, menu: gpui_kit::component::menu::PopupMenu) -> gpui_kit::component::menu::PopupMenu {
        let name = m.name.clone();
        let sel_names = {
            let n = name.clone();
            let ws = ws.clone();
            move |cx: &App| -> Vec<String> {
                let s = &ws.read(cx).inst.selected;
                if s.contains(&n) { s.clone() } else { vec![n.clone()] }
            }
        };
        let (w1, w2, w3, w4, w5, w6, w7) = (ws.clone(), ws.clone(), ws.clone(), ws.clone(), ws.clone(), ws.clone(), ws);
        let (s1, s2, s3) = (sel_names.clone(), sel_names.clone(), sel_names.clone());
        let n1 = name.clone();
        let n2 = name.clone();
        let n3 = name.clone();
        let dep_str = m.dependency_string();
        let site = m.website_url.clone();
        let mut menu = menu;
        if !is_loader {
            menu = menu
                .item(PopupMenuItem::new(tr("Enable")).icon(IconName::ToggleRight).on_click(move |_, _, cx| {
                    let names = s1(cx);
                    w1.update(cx, |this, cx| {
                        this.set_enabled(names, true, true);
                        cx.notify()
                    })
                }))
                .item(PopupMenuItem::new(tr("Disable")).icon(IconName::ToggleLeft).on_click(move |_, _, cx| {
                    let names = s2(cx);
                    w2.update(cx, |this, cx| {
                        this.set_enabled(names, false, true);
                        cx.notify()
                    })
                }));
        }
        if outdated {
            menu = menu.item(PopupMenuItem::new(tr("Update…")).icon(IconName::CloudDownload).on_click(move |_, window, cx| {
                let ws = w3.clone();
                let n = n1.clone();
                crate::dialogs::version_select(ws, n, window, cx);
            }));
        }
        menu.item(PopupMenuItem::new(tr("Associated mods")).icon(IconName::Network).on_click(move |_, window, cx| {
            crate::dialogs::associated(w4.clone(), n2.clone(), window, cx);
        }))
        .item(PopupMenuItem::new(tr("Copy dependency string")).icon(IconName::Copy).on_click(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(dep_str.clone()));
        }))
        .when(!site.is_empty(), |menu| {
            menu.item(PopupMenuItem::new(tr("Open website")).icon(IconName::ExternalLink).on_click(move |_, _, cx| cx.open_url(&site)))
        })
        .item(PopupMenuItem::new(tr("Open folder")).icon(IconName::FolderOpen).on_click(move |_, _, cx| {
            let ws = w5.read(cx);
            let p = ws.profile_dir();
            let cands = [p.join("BepInEx").join("plugins").join(&n3), p.join("mods").join(&n3), p.join("Mods").join(&n3)];
            let target = cands.into_iter().find(|c| c.is_dir()).unwrap_or(p);
            kastrel_core::fsutil::open_path(&target);
        }))
        .item(PopupMenuItem::new(tr("Select all")).on_click(move |_, _, cx| {
            w6.update(cx, |this, cx| {
                this.inst.selected = this.mods.iter().map(|m| m.name.clone()).collect();
                cx.notify()
            })
        }))
        .separator()
        .item(PopupMenuItem::new(tr("Uninstall")).icon(IconName::Trash).on_click(move |_, window, cx| {
            let names = s3(cx);
            w7.update(cx, |this, cx| this.request_uninstall(names, window, cx))
        }))
    }

    pub fn render_installed(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let ws = cx.entity();
        let visible = self.visible_mods(cx);
        let names: Vec<String> = visible.iter().map(|m| m.name.clone()).collect();
        let can_reorder = self.can_reorder(cx);
        let list = self.packages();
        let game = self.game.clone().unwrap();
        let outdated: Vec<String> =
            list.as_ref().map(|l| self.mods.iter().filter(|m| deps::is_outdated(m, l).is_some()).map(|m| m.name.clone()).collect()).unwrap_or_default();
        let unlinked: Vec<String> = list
            .as_ref()
            .map(|l| self.mods.iter().filter(|m| deps::is_unlinked(m, l) && !m.trusted_package).map(|m| m.name.clone()).collect())
            .unwrap_or_default();
        let gs = self.game_settings.clone();
        let sort_label = match gs.installed_sort_by {
            SortBy::Custom => tr("Custom order"),
            SortBy::ModName => tr("Mod name"),
            SortBy::Author => tr("Author"),
            SortBy::InstallDate => tr("Install date"),
        };
        let dis_label = match gs.installed_disable_position {
            DisabledPosition::None => tr("Hide disabled"),
            DisabledPosition::Custom => tr("Disabled: keep position"),
            DisabledPosition::First => tr("Disabled first"),
            DisabledPosition::Last => tr("Disabled last"),
        };
        let n_sel = self.inst.selected.len();
        // responsive: icon-only buttons when the content area is narrow; the row wraps as a last resort
        let narrow = self.content_width(window) < 980.;
        let toolbar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(div().w(px(300.)).min_w(px(180.)).flex_shrink(1.).child(Input::new(&self.inst.search).cleanable(true).prefix(icon(IconName::Search).size_4().text_color(p.dim))))
            .child(
                Button::new("sort")
                    .ghost()
                    .small()
                    .icon(IconName::ArrowUpDown)
                    .label(sort_label)
                    .dropdown_menu({
                        let ws = ws.clone();
                        move |menu, _, _| {
                            let mut menu = menu;
                            for (s, l) in [(SortBy::Custom, tr("Custom order")), (SortBy::ModName, tr("Mod name")), (SortBy::Author, tr("Author name")), (SortBy::InstallDate, tr("Install date"))] {
                                let ws = ws.clone();
                                menu = menu.item(PopupMenuItem::new(l).checked(gs.installed_sort_by == s).on_click(move |_, _, cx| {
                                    ws.update(cx, |this, cx| {
                                        this.game_settings.installed_sort_by = s;
                                        this.save_game_settings();
                                        cx.notify()
                                    })
                                }));
                            }
                            menu = menu.separator();
                            for (d, l) in [(SortDirection::Standard, "Standard"), (SortDirection::Reverse, tr("Reverse"))] {
                                let ws = ws.clone();
                                menu = menu.item(PopupMenuItem::new(l).checked(gs.installed_sort_direction == d).on_click(move |_, _, cx| {
                                    ws.update(cx, |this, cx| {
                                        this.game_settings.installed_sort_direction = d;
                                        this.save_game_settings();
                                        cx.notify()
                                    })
                                }));
                            }
                            menu
                        }
                    }),
            )
            .child(
                Button::new("dispos")
                    .ghost()
                    .small()
                    .icon(IconName::EyeOff)
                    .map(|b| if narrow { b.tooltip(dis_label) } else { b.label(dis_label) })
                    .dropdown_menu({
                        let ws = ws.clone();
                        move |menu, _, _| {
                            let mut menu = menu;
                            for (d, l) in [
                                (DisabledPosition::Custom, tr("Keep position")),
                                (DisabledPosition::First, tr("First")),
                                (DisabledPosition::Last, tr("Last")),
                                (DisabledPosition::None, tr("Hide disabled mods")),
                            ] {
                                let ws = ws.clone();
                                menu = menu.item(PopupMenuItem::new(l).checked(gs.installed_disable_position == d).on_click(move |_, _, cx| {
                                    ws.update(cx, |this, cx| {
                                        this.game_settings.installed_disable_position = d;
                                        this.save_game_settings();
                                        cx.notify()
                                    })
                                }));
                            }
                            menu
                        }
                    }),
            )
            .child(div().flex_1())
            .when(n_sel > 1, |d| d.child(div().text_xs().text_color(p.muted).child(format!("{n_sel} {}", tr("selected")))))
            .when(!outdated.is_empty(), |d| {
                d.child(Button::new("upd-all").small().primary().icon(IconName::CloudDownload).label(format!("{} ({})", tr("Update all"), outdated.len())).on_click(cx.listener(|_, _, window, cx| {
                    crate::dialogs::update_all(cx.entity(), window, cx)
                })))
            })
            .child(Button::new("import-local").small().ghost().icon(IconName::Import).map(|b| if narrow { b.tooltip(tr("Import local mod")) } else { b.label(tr("Import local mod")) }).on_click(cx.listener(|this, _, _, cx| this.pick_local_mod(cx))))
            .child(
                Button::new("more")
                    .small()
                    .ghost()
                    .icon(IconName::EllipsisVertical)
                    .dropdown_menu({
                        let ws = ws.clone();
                        move |menu, _, _| {
                            let (a, b, c, d, e, f) = (ws.clone(), ws.clone(), ws.clone(), ws.clone(), ws.clone(), ws.clone());
                            menu.item(PopupMenuItem::new(tr("Enable all mods")).icon(IconName::ToggleRight).on_click(move |_, _, cx| {
                                a.update(cx, |this, cx| {
                                    let n = this.mods.iter().map(|m| m.name.clone()).collect();
                                    this.set_enabled(n, true, true);
                                    cx.notify()
                                })
                            }))
                            .item(PopupMenuItem::new(tr("Disable all mods")).icon(IconName::ToggleLeft).on_click(move |_, _, cx| {
                                b.update(cx, |this, cx| {
                                    let n = this.mods.iter().map(|m| m.name.clone()).collect();
                                    this.set_enabled(n, false, true);
                                    cx.notify()
                                })
                            }))
                            .separator()
                            .item(PopupMenuItem::new(tr("Export profile as code")).icon(IconName::Share2).on_click(move |_, _, cx| c.update(cx, |this, cx| this.export_code(cx))))
                            .item(PopupMenuItem::new(tr("Export profile as file")).icon(IconName::Upload).on_click(move |_, _, cx| d.update(cx, |this, cx| this.export_file(cx))))
                            .item(PopupMenuItem::new(tr("Show dependency strings")).icon(IconName::ScrollText).on_click(move |_, window, cx| {
                                crate::dialogs::dependency_strings(e.clone(), window, cx)
                            }))
                            .item(PopupMenuItem::new(tr("Open profile folder")).icon(IconName::FolderOpen).on_click(move |_, _, cx| {
                                kastrel_core::fsutil::open_path(&f.read(cx).profile_dir())
                            }))
                        }
                    }),
            );

        let mut banners = div().flex().flex_col().gap_2();
        if !outdated.is_empty() && !self.inst.hide_update_banner {
            banners = banners.child(
                banner(&p, p.info, IconName::CloudDownload)
                    .child(div().flex_1().child(if outdated.len() == 1 {
                        tr("You have 1 mod with an update available.").to_string()
                    } else {
                        format!("{} {}", tr("Mods with updates available:"), outdated.len())
                    }))
                    .child(Button::new("b-upd").link().small().label(tr("Update all")).on_click(cx.listener(|_, _, window, cx| crate::dialogs::update_all(cx.entity(), window, cx))))
                    .child(Button::new("b-upd-x").ghost().xsmall().icon(IconName::X).on_click(cx.listener(|this, _, _, cx| {
                        this.inst.hide_update_banner = true;
                        cx.notify()
                    }))),
            );
        }
        if !unlinked.is_empty() {
            banners = banners.child(
                banner(&p, p.warning, IconName::Unlink)
                    .child(div().flex_1().child(tr("You have mods that can no longer be found on Thunderstore.")))
                    .child(Button::new("b-unl").link().small().label(if self.inst.unlinked_filter { tr("Show all") } else { tr("Review packages") }).on_click(cx.listener(|this, _, _, cx| {
                        this.inst.unlinked_filter = !this.inst.unlinked_filter;
                        cx.notify()
                    }))),
            );
        }
        if !can_reorder && self.game_settings.installed_sort_by == SortBy::Custom && !self.mods.is_empty() && self.inst.search.read(cx).value().trim().is_empty() {
            // nothing: drag disabled due to direction/disabled position
        }

        // the mod loader (BepInEx, MelonLoader, …) is always pinned on top, separated from the mods
        let (loaders, rest): (Vec<&InstalledMod>, Vec<&InstalledMod>) = visible.iter().partition(|m| self.eco.is_modloader(&game, &m.name));
        // an Archipelago profile shows its own mods (the game's Archipelago mod, what that needs,
        // and the bridge Kastrel adds) as a group of their own, apart from what was added on top
        let ap_locked = self.ap_locked_mods();
        let (ap_mods, others): (Vec<&InstalledMod>, Vec<&InstalledMod>) = rest.into_iter().partition(|m| ap_locked.contains(&m.name));
        let bridge = self.ap_bridge_active() && self.inst.search.read(cx).value().trim().is_empty();
        let mut rows: Vec<AnyElement> = Vec::with_capacity(visible.len() + 4);
        for m in &loaders {
            rows.push(self.render_mod_row(m, &names, can_reorder, outdated.contains(&m.name), unlinked.contains(&m.name), &game, window, cx).into_any_element());
        }
        if !ap_mods.is_empty() || bridge {
            rows.push(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .child(icon(IconName::Lock).size_3p5().text_color(p.dim))
                    .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.dim).child(format!("Archipelago · {}", ap_mods.len() + bridge as usize)))
                    .child(div().text_xs().text_color(p.dim).child(tr("Part of the Archipelago profile, managed by Kastrel")))
                    .child(div().flex_1().h(px(1.)).bg(p.border))
                    .into_any_element(),
            );
            if bridge {
                rows.push(
                    card(&p)
                        .px_4()
                        .py_3()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(div().size(px(48.)).rounded(px(8.)).bg(p.accent_soft).flex_shrink_0().flex().items_center().justify_center().child(icon(IconName::Globe).size_6().text_color(p.accent)))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .child(div().flex().items_center().gap_2().child(div().text_sm().font_weight(FontWeight::SEMIBOLD).truncate().child("Kastrel Archipelago Bridge")).child(tag("Archipelago", p.accent)))
                                .child(div().text_xs().text_color(p.dim).truncate().child(format!("v{} {} Kastrel", kastrel_core::archipelago::BRIDGE_VERSION, tr("by")))),
                        )
                        .child(icon(IconName::Lock).size_4().text_color(p.dim))
                        .into_any_element(),
                );
            }
            for m in &ap_mods {
                rows.push(self.render_mod_row(m, &names, false, outdated.contains(&m.name), unlinked.contains(&m.name), &game, window, cx).into_any_element());
            }
        }
        if (!loaders.is_empty() || !ap_mods.is_empty() || bridge) && !others.is_empty() {
            rows.push(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .py_1()
                    .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.dim).child(format!("{} · {}", tr("Mods"), others.len())))
                    .child(div().flex_1().h(px(1.)).bg(p.border))
                    .into_any_element(),
            );
        }
        for m in &others {
            rows.push(self.render_mod_row(m, &names, can_reorder, outdated.contains(&m.name), unlinked.contains(&m.name), &game, window, cx).into_any_element());
        }

        let body: AnyElement = if self.mods.is_empty() {
            empty_state(&p, IconName::PackageOpen, tr("No mods installed yet"), "Open Browse in the sidebar to find mods on Thunderstore, or drop a .zip / .r2z file onto this window.")
                .child(Button::new("go-browse").primary().icon(IconName::Compass).label(tr("Browse mods")).on_click(cx.listener(|this, _, _, cx| this.navigate(Page::Browse, cx))))
                .into_any_element()
        } else if visible.is_empty() {
            empty_state(&p, IconName::SearchX, tr("No matching mods"), tr("Try a different search or sort setting.")).into_any_element()
        } else {
            div().flex().flex_col().gap_2p5().children(rows).into_any_element()
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().px_6().pt_6().pb_4().flex().flex_col().gap_3().child(toolbar).child(banners))
            .child(
                div()
                    .id("mod-list")
                    .track_scroll(&self.hero_scroll)
                    .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
                    .key_context("ModList")
                    .track_focus(&self.list_focus)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_6()
                    .pb_6()
                    .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                        this.inst.selected = this.visible_mods(cx).iter().map(|m| m.name.clone()).collect();
                        cx.notify()
                    }))
                    .on_action(cx.listener(|this, _: &Escape, _, cx| {
                        this.inst.selected.clear();
                        cx.notify()
                    }))
                    .on_action(cx.listener(|this, _: &DeleteSelected, window, cx| {
                        let s = this.inst.selected.clone();
                        this.request_uninstall(s, window, cx)
                    }))
                    .on_action(cx.listener(|this, _: &ToggleSelected, _, cx| {
                        let s = this.inst.selected.clone();
                        let any_enabled = this.mods.iter().any(|m| s.contains(&m.name) && m.enabled);
                        this.set_enabled(s, !any_enabled, true);
                        cx.notify()
                    }))
                    .child(body),
            )
            .child(vbar(&self.hero_scroll))
    }

    #[allow(clippy::too_many_arguments)]
    fn render_mod_row(
        &mut self,
        m: &InstalledMod,
        visible: &[String],
        can_reorder: bool,
        outdated: bool,
        unlinked: bool,
        game: &kastrel_core::ecosystem::Game,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.pal;
        let ws = cx.entity();
        let selected = self.inst.selected.contains(&m.name);
        let expanded = self.inst.expanded.contains(&m.name) || self.eff().expanded_cards && !self.inst.expanded.contains(&format!("!{}", m.name));
        let is_loader = self.eco.is_modloader(game, &m.name);
        // the mod loader always loads first, so where it stands in the list means nothing
        let can_reorder = can_reorder && !is_loader;
        // belongs to the Archipelago setup: shown, but not to be switched off or removed
        let ap_locked = self.ap_locked_mods().contains(&m.name);
        let issues = deps::issues(m, &self.mods);
        let pkg = self.packages().and_then(|l| l.get(&m.name).cloned());
        let deprecated = pkg.as_ref().map(|p| p.is_deprecated).unwrap_or(false);
        let icon_path = self.mod_icon(m);
        let name = m.name.clone();
        let visible_names: Vec<String> = visible.to_vec();
        let drag_names = if selected { self.inst.selected.clone() } else { vec![m.name.clone()] };
        let drag_label = if drag_names.len() > 1 { format!("{} mods", drag_names.len()) } else { m.display_name.clone() };
        let pal = self.pal;
        let funky = self.eff().funky_mode_enabled;

        // the mod itself (picture and names) is the button that selects it; its switch, its
        // expander and the buttons in its details sit beside it, not inside it
        let select = cx.listener({
            let n = name.clone();
            move |this, ev: &ClickEvent, window, cx| {
                window.focus(&this.list_focus, cx);
                this.click_mod(&n, ev.modifiers(), &visible_names, cx);
                if ev.click_count() == 2 {
                    let en = this.mods.iter().find(|m| m.name == n).map(|m| m.enabled).unwrap_or(true);
                    this.request_toggle(&n, !en, window, cx);
                }
                cx.notify()
            }
        });
        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                pressable(SharedString::from(format!("mod-{}", m.name)))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_3()
                    .accessibility_label(m.display_name.clone())
                    .on_click(select)
                    .when(can_reorder, |d| d.child(icon(IconName::GripVertical).size_4().text_color(p.dim).cursor_grab()))
            .child(
                div()
                    .size(px(48.))
                    .rounded(px(8.))
                    .overflow_hidden()
                    .bg(p.surface_active)
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(icon_path, |d, path| d.child(img(path).size_full().rounded(px(8.))))
                    .when(funky, |d| d.border_2().border_color(hsla(0.85, 0.9, 0.6, 1.0))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .text_color(if m.enabled { p.text } else { p.dim })
                                    .when(!m.enabled, |d| d.line_through())
                                    .child(m.display_name.clone()),
                            )
                            .when(is_loader, |d| d.child(tag(tr("Mod loader"), p.info)))
                            .when(ap_locked, |d| d.child(tag("Archipelago", p.accent)))
                            .when(!m.enabled, |d| d.child(tag(tr("Disabled"), p.warning)))
                            .when(deprecated, |d| d.child(tag(tr("Deprecated"), p.danger)))
                            .when(outdated, |d| d.child(tag(format!("Update: v{}", pkg.as_ref().map(|p| p.latest().version_number.clone()).unwrap_or_default()), p.accent)))
                            .when(!issues.missing.is_empty() || !issues.disabled.is_empty(), |d| d.child(tag(tr("Dependency issue"), p.danger)))
                            .when(unlinked, |d| d.child(tag(tr("Not on Thunderstore"), p.warning))),
                    )
                    .child(div().text_xs().text_color(p.dim).truncate().child(format!("v{} {} {}", m.version, tr("by"), m.author_name))),
            )
            )
            .when(ap_locked, |d| d.child(icon(IconName::Lock).size_4().text_color(p.dim)))
            .when(!is_loader && !ap_locked, |d| {
                let ws = ws.clone();
                let n = name.clone();
                d.child(
                    Switch::new(SharedString::from(format!("sw-{}", m.name)))
                        .checked(m.enabled)
                        .small()
                        .tooltip(if m.enabled { tr("Disable") } else { tr("Enable") })
                        .on_click(move |checked, window, cx| {
                            let v = *checked;
                            ws.update(cx, |this, cx| this.request_toggle(&n, v, window, cx));
                        }),
                )
            })
            .child({
                let n = name.clone();
                pressable(SharedString::from(format!("exp-{}", m.name)))
                    .size(px(26.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_color(p.muted)
                    .hover(|s| s.bg(p.surface_hover))
                    .child(icon(if expanded { IconName::ChevronUp } else { IconName::ChevronDown }).size_4())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        let expanded_default = this.eff().expanded_cards;
                        let neg = format!("!{n}");
                        if expanded_default {
                            if this.inst.expanded.contains(&neg) { this.inst.expanded.remove(&neg); } else { this.inst.expanded.insert(neg); }
                        } else if this.inst.expanded.contains(&n) {
                            this.inst.expanded.remove(&n);
                        } else {
                            this.inst.expanded.insert(n.clone());
                        }
                        cx.notify()
                    }))
            });

        let details = expanded.then(|| {
            let n = name.clone();
            let mut btns = div().flex().flex_wrap().gap_2().pt_2();
            if !ap_locked {
                btns = btns.child(Button::new(SharedString::from(format!("un-{n}"))).small().danger().icon(IconName::Trash).label(tr("Uninstall")).on_click(cx.listener({
                let n = n.clone();
                move |this, _, window, cx| this.request_uninstall(vec![n.clone()], window, cx)
            })));
            }
            if !is_loader && !ap_locked {
                let en = m.enabled;
                btns = btns.child(Button::new(SharedString::from(format!("tg-{n}"))).small().ghost().label(if en { tr("Disable") } else { tr("Enable") }).on_click(cx.listener({
                    let n = n.clone();
                    move |this, _, window, cx| this.request_toggle(&n, !en, window, cx)
                })));
            }
            btns = btns.child(Button::new(SharedString::from(format!("as-{n}"))).small().ghost().icon(IconName::Network).label(tr("Associated")).on_click(cx.listener({
                let n = n.clone();
                move |_, _, window, cx| crate::dialogs::associated(cx.entity(), n.clone(), window, cx)
            })));
            if !m.website_url.is_empty() {
                let u = m.website_url.clone();
                btns = btns.child(Button::new(SharedString::from(format!("web-{n}"))).small().ghost().icon(IconName::ExternalLink).label("Website").on_click(move |_, _, cx| cx.open_url(&u)));
            }
            if outdated {
                btns = btns.child(Button::new(SharedString::from(format!("upd-{n}"))).small().primary().icon(IconName::CloudDownload).label(tr("Update")).on_click(cx.listener({
                    let n = n.clone();
                    move |_, _, window, cx| crate::dialogs::version_select(cx.entity(), n.clone(), window, cx)
                })));
            }
            if let Some(dep) = issues.missing.first().cloned() {
                btns = btns.child(Button::new(SharedString::from(format!("dd-{n}"))).small().warning().icon(IconName::Download).label(tr("Download dependency")).on_click(cx.listener(move |this, _, window, cx| {
                    let name = kastrel_core::version::dependency_name(&dep).to_string();
                    if this.packages().and_then(|l| l.get(&name).cloned()).is_some() {
                        crate::dialogs::version_select(cx.entity(), name, window, cx);
                    } else {
                        this.error(kastrel_core::Error::new(format!("{dep} could not be found"), tr("You may be offline, or the mod was removed from Thunderstore.")));
                        cx.notify();
                    }
                })));
            }
            if let Some(dis) = issues.disabled.first().cloned() {
                btns = btns.child(Button::new(SharedString::from(format!("ed-{n}"))).small().warning().label(format!("Enable {}", dis.split('-').nth(1).unwrap_or(&dis))).on_click(cx.listener(move |this, _, window, cx| this.request_toggle(&dis, true, window, cx))));
            }
            if let Some(link) = pkg.as_ref().and_then(|p| p.donation_link.clone()) {
                btns = btns.child(Button::new(SharedString::from(format!("don-{n}"))).small().ghost().icon(IconName::Heart).label(tr("Donate")).on_click(move |_, _, cx| cx.open_url(&link)));
            }
            if unlinked {
                btns = btns.child(Button::new(SharedString::from(format!("rev-{n}"))).small().warning().icon(IconName::ShieldAlert).label(tr("Review")).on_click(cx.listener({
                    let n = n.clone();
                    move |_, _, window, cx| crate::dialogs::review_unlinked(cx.entity(), n.clone(), window, cx)
                })));
            }
            let released = pkg.as_ref().and_then(|p| p.version(&m.version.to_string()).map(|v| v.date_created.clone()));
            div()
                .pl(px(if can_reorder { 88. } else { 60. }))
                .pt_2()
                .flex()
                .flex_col()
                .gap_1()
                .text_sm()
                .child(div().text_color(p.muted).child(if m.description.is_empty() { tr("No description").to_string() } else { m.description.clone() }))
                .child(
                    div()
                        .flex()
                        .gap_4()
                        .text_xs()
                        .text_color(p.dim)
                        .child(format!("Installed: {}", fmt_millis(m.installed_at_time)))
                        .when_some(released, |d, r| d.child(format!("Released: {}", fmt_date(&r))))
                        .child(m.name.clone()),
                )
                .when(!issues.missing.is_empty(), |d| d.child(div().text_xs().text_color(p.danger).child(format!("Missing: {}", issues.missing.join(", ")))))
                .when(!issues.disabled.is_empty(), |d| d.child(div().text_xs().text_color(p.warning).child(format!("Disabled dependencies: {}", issues.disabled.join(", ")))))
                .when(unlinked, |d| {
                    d.child(div().text_xs().text_color(p.warning).child(tr("This mod was downloaded from Thunderstore, but can no longer be found there. It is recommended that you remove it.")))
                })
                .child(btns)
        });

        let row = div()
            .id(SharedString::from(format!("mod-row-{}", m.name)))
            .flex()
            .flex_col()
            .px_4()
            .py_3p5()
            .rounded(px(12.))
            .border_1()
            .bg(if selected { p.accent_soft } else { p.surface })
            .border_color(if selected { p.accent.opacity(0.5) } else { p.border })
            .when(!selected, |d| d.hover(|s| s.bg(p.surface_hover)))
            .cursor_pointer()
            .child(header)
            .children(details)
            .on_mouse_down(MouseButton::Right, cx.listener({
                let n = name.clone();
                move |this, _, _, cx| {
                    if !this.inst.selected.contains(&n) {
                        this.inst.selected = vec![n.clone()];
                        this.inst.anchor = Some(n.clone());
                        cx.notify()
                    }
                }
            }));
        let target = name.clone();
        let drop_listener = cx.listener(move |this: &mut Workspace, d: &DraggedMods, _: &mut Window, cx: &mut Context<Workspace>| this.move_mods(&d.names, &target, cx));
        let row = if can_reorder {
            row.on_drag(DraggedMods { names: drag_names, label: drag_label }, move |d, _, _, cx| cx.new(|_| DragPreview { label: d.label.clone(), pal }))
                .drag_over::<DraggedMods>(move |s, _, _, _| s.border_color(pal.accent).bg(pal.accent_soft))
                .on_drop(drop_listener)
        } else {
            row
        };
        row.context_menu({
            let m = m.clone();
            let ws = ws.clone();
            move |menu, _, _| Self::mod_context_menu(ws.clone(), m.clone(), is_loader || ap_locked, outdated, menu)
        })
        .into_any_element()
    }

    pub fn pick_local_mod(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(tr("Import local mod").into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(p) = paths.into_iter().next() {
                    let _ = this.update(cx, |this, cx| {
                        this.set.local_import_pending = Some(p);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }
}

#[cfg(test)]
#[path = "../tests/installed.rs"]
mod tests;
