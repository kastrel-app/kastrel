//! Online (Thunderstore) browser: virtualised list with inline install buttons and a
//! full-window detail popup (README / CHANGELOG / dependencies).
use crate::i18n::tr;
use crate::state::*;
use crate::widgets::*;
use crate::workspace::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu, PopupMenuItem};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::text::TextView;
use gpui_kit::component::Sizable;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kastrel_core::thunderstore::{apply_filter, OnlineFilter, Package, SortStyle};
use kastrel_core::version::Version;
use std::collections::HashMap;
use std::sync::Arc;

actions!(kastrel_detail, [CloseDetail]);

pub fn bind(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", CloseDetail, Some("ModDetail"))]);
}

pub struct BrowseState {
    pub search: Entity<InputState>,
    pub filter: OnlineFilter,
    results: Vec<Arc<Package>>,
    key: Option<(OnlineFilter, usize, usize)>,
    /// Package shown in the detail popup.
    pub detail: Option<String>,
    pub detail_focus: FocusHandle,
    pub tab: usize,
    pub readme: HashMap<String, Result<String, kastrel_core::Error>>,
    pub scroll: UniformListScrollHandle,
}

/// What the install button of a package shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum InstallState {
    NotInstalled,
    Installed,
    Outdated,
    Busy,
}

impl BrowseState {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search Thunderstore  (Ctrl+F)")));
        cx.subscribe(&search, |this: &mut Workspace, s, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                this.browse.filter.search = s.read(cx).value().to_string();
                this.browse.scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            }
        })
        .detach();
        Self {
            search,
            filter: OnlineFilter::default(),
            results: vec![],
            key: None,
            detail: None,
            detail_focus: cx.focus_handle(),
            tab: 0,
            readme: HashMap::new(),
            scroll: UniformListScrollHandle::new(),
        }
    }
    pub fn invalidate(&mut self) {
        self.key = None;
    }
    pub fn reset(&mut self) {
        self.key = None;
        self.detail = None;
        self.results.clear();
        self.filter.any_of.clear();
        self.filter.all_of.clear();
        self.filter.none_of.clear();
    }
}

impl Workspace {
    fn browse_results(&mut self) -> Vec<Arc<Package>> {
        let Some(list) = self.packages() else { return vec![] };
        let key = (self.browse.filter.clone(), Arc::as_ptr(&list) as usize, list.len());
        if self.browse.key.as_ref() != Some(&key) {
            self.browse.results = apply_filter(&list, &self.browse.filter);
            self.browse.key = Some(key);
        }
        self.browse.results.clone()
    }

    pub fn open_detail(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.browse.detail = Some(name.to_string());
        self.browse.tab = 0;
        self.fetch_doc(name, "readme");
        window.focus(&self.browse.detail_focus, cx);
        cx.notify();
    }

    pub fn close_detail(&mut self, cx: &mut Context<Self>) {
        self.browse.detail = None;
        cx.notify();
    }

    fn fetch_doc(&mut self, name: &str, kind: &str) {
        let Some(pkg) = self.packages().and_then(|l| l.get(name).cloned()) else { return };
        let key = format!("{name}/{kind}");
        if self.browse.readme.contains_key(&key) {
            return;
        }
        let tx = self.tx.clone();
        let (owner, n, v) = (pkg.owner.clone(), pkg.name.clone(), pkg.latest().version_number.clone());
        let kind = kind.to_string();
        std::thread::spawn(move || {
            let text = kastrel_core::thunderstore::fetch_markdown(&owner, &n, &v, &kind);
            let _ = tx.send(Msg::Readme { key, text });
        });
    }

    fn install_state(&self, pkg: &Package) -> (InstallState, Option<String>) {
        let busy = self.jobs.iter().any(|j| j.active() && j.combos.iter().any(|c| c.package.full_name == pkg.full_name));
        if busy {
            return (InstallState::Busy, None);
        }
        match self.mods.iter().find(|m| m.name == pkg.full_name) {
            None => (InstallState::NotInstalled, None),
            Some(m) => {
                let v = m.version.to_string();
                if m.version < Version::parse(&pkg.latest().version_number) {
                    (InstallState::Outdated, Some(v))
                } else {
                    (InstallState::Installed, Some(v))
                }
            }
        }
    }

    /// Install / update / installed-check button for a package.
    fn install_button(&self, pkg: &Arc<Package>, id: impl Into<ElementId>, large: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal;
        let (state, installed) = self.install_state(pkg);
        let name = pkg.full_name.clone();
        let sized = |b: Button| if large { b } else { b.small() };
        match state {
            InstallState::Installed => div()
                .flex()
                .items_center()
                .gap_1p5()
                .px_2p5()
                .h(px(if large { 32. } else { 28. }))
                .rounded(px(8.))
                .bg(p.accent_soft)
                .text_color(p.accent)
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .child(icon(IconName::Check).size_4())
                .child(if large { format!("{} v{}", tr("Installed"), installed.unwrap_or_default()) } else { tr("Installed").to_string() })
                .into_any_element(),
            InstallState::Busy => sized(Button::new(id).primary().loading(true).label(tr("Installing…"))).into_any_element(),
            InstallState::Outdated => sized(Button::new(id).primary().icon(IconName::CloudDownload).label(tr("Update")))
                .tooltip(format!("v{} → v{}", installed.unwrap_or_default(), pkg.latest().version_number))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.install_package(&name, None, cx)
                }))
                .into_any_element(),
            InstallState::NotInstalled => sized(Button::new(id).primary().icon(IconName::Download).label(tr("Install")))
                .tooltip(format!("{} (v{})", tr("Install latest"), pkg.latest().version_number))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.install_package(&name, None, cx)
                }))
                .into_any_element(),
        }
    }

    fn render_package_row(&mut self, pkg: &Arc<Package>, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal;
        let ic = self.images.get(&kastrel_core::thunderstore::replace_cdn_host(&pkg.latest().icon));
        let name = pkg.full_name.clone();
        let name2 = name.clone();
        let ws = cx.entity();
        let pk = pkg.clone();
        let install = self.install_button(pkg, ("inst", ix), false, cx);
        let open_name = name.clone();
        // the mod (picture, names, numbers) is the button that shows its details; installing
        // and the details button sit beside it, not inside it
        div()
            .id(("pkg-row", ix))
            .h(px(84.))
            .py(px(5.))
            .child(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .rounded(px(12.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .hover(|d| d.bg(p.surface_hover))
                    .child(
                        pressable(("pkg", ix))
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .items_center()
                            .gap_3()
                            .cursor_pointer()
                            .accessibility_label(pkg.name.clone())
                            .on_click(cx.listener(move |this, _, window, cx| this.open_detail(&open_name, window, cx)))
                    .child(div().size(px(52.)).rounded(px(10.)).overflow_hidden().bg(p.surface_active).flex_shrink_0().when_some(ic, |d, path| d.child(img(path).size_full().rounded(px(10.)))))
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
                                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).truncate().when(pkg.is_deprecated, |d| d.line_through().text_color(p.dim)).child(pkg.name.replace('_', " ")))
                                    .when(pkg.is_pinned, |d| d.child(icon(IconName::Pin).size_3().text_color(p.info)))
                                    .when(pkg.is_deprecated, |d| d.child(tag(tr("Deprecated"), p.danger)))
                                    .when(pkg.has_nsfw_content, |d| d.child(tag("NSFW", p.danger))),
                            )
                            .child(div().text_xs().text_color(p.dim).truncate().child(format!("{} {} · {}", tr("by"), pkg.owner, pkg.latest().description))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_end()
                            .gap_0p5()
                            .w(px(70.))
                            .text_xs()
                            .text_color(p.muted)
                            .flex_shrink_0()
                            .child(div().flex().items_center().gap_1().child(icon(IconName::Download).size_3()).child(fmt_count(pkg.total_downloads)))
                            .child(div().flex().items_center().gap_1().child(icon(IconName::ThumbsUp).size_3()).child(pkg.rating_score.to_string())),
                    )
                    )
                    .child(div().w(px(130.)).flex().justify_end().flex_shrink_0().child(install))
                    .child(Button::new(("det", ix)).small().ghost().icon(IconName::Info).tooltip(tr("Show details")).on_click(cx.listener(move |this, _, window, cx| this.open_detail(&name2, window, cx)))),
            )
            .context_menu(move |menu, _, _| {
                let (a, b, c) = (ws.clone(), ws.clone(), ws.clone());
                let (n1, n2, n3) = (pk.full_name.clone(), pk.full_name.clone(), pk.full_name.clone());
                let url = pk.package_url.clone();
                let url2 = pk.package_url.clone();
                menu.item(PopupMenuItem::new(tr("Show details")).icon(IconName::Info).on_click(move |_, window, cx| c.update(cx, |this, cx| this.open_detail(&n3, window, cx))))
                    .item(PopupMenuItem::new(tr("Install latest")).icon(IconName::Download).on_click(move |_, _, cx| a.update(cx, |this, cx| this.install_package(&n1, None, cx))))
                    .item(PopupMenuItem::new(tr("Choose version…")).icon(IconName::ListOrdered).on_click(move |_, window, cx| crate::dialogs::version_select(b.clone(), n2.clone(), window, cx)))
                    .separator()
                    .item(PopupMenuItem::new(tr("View on Thunderstore")).icon(IconName::ExternalLink).on_click(move |_, _, cx| cx.open_url(&url)))
                    .item(PopupMenuItem::new(tr("Copy link")).icon(IconName::Copy).on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(url2.clone()))))
            })
            .into_any_element()
    }

    /// Full-window popup with the details of a package (rendered on top of everything).
    pub fn render_mod_detail(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let name = self.browse.detail.clone()?;
        let pkg = self.packages().and_then(|l| l.get(&name).cloned())?;
        let p = self.pal;
        let ic = self.images.get(&kastrel_core::thunderstore::replace_cdn_host(&pkg.latest().icon));
        let tab = self.browse.tab;
        let kind = ["readme", "changelog"].get(tab).copied();
        let doc: AnyElement = match kind {
            Some(k) => {
                let key = format!("{}/{k}", pkg.full_name);
                match self.browse.readme.get(&key) {
                    None => div().flex().items_center().gap_2().text_sm().text_color(p.muted).child(gpui_kit::component::spinner::Spinner::new().small()).child(tr("Fetching data…")).into_any_element(),
                    Some(Err(e)) => div().text_sm().text_color(p.danger).child(format!("{}: {}", k.to_uppercase(), e.message)).into_any_element(),
                    Some(Ok(t)) => {
                        let id = SharedString::from(format!("doc-{key}"));
                        if t.trim_start().starts_with('<') {
                            TextView::html(id, t.clone()).selectable(true).into_any_element()
                        } else {
                            TextView::markdown(id, t.clone()).selectable(true).into_any_element()
                        }
                    }
                }
            }
            None => {
                let mut deps: Vec<String> = vec![];
                if let Some(l) = self.packages() {
                    let all = kastrel_core::deps::full_dependency_list(&l, &[kastrel_core::deps::Combo::latest(&pkg)], &[], kastrel_core::deps::InstallMode::UpdateAll);
                    deps = all.iter().filter(|c| c.package.full_name != pkg.full_name).map(|c| c.dependency_string()).collect();
                    deps.sort();
                }
                if deps.is_empty() {
                    div().text_sm().text_color(p.muted).child(tr("This mod has no dependencies")).into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .children(deps.into_iter().map(|d| {
                            let installed = self.mods.iter().any(|m| d.starts_with(&format!("{}-", m.name)));
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .px_3()
                                .py_1p5()
                                .rounded(px(8.))
                                .bg(p.surface)
                                .text_sm()
                                .child(icon(if installed { IconName::CircleCheck } else { IconName::Package }).size_4().text_color(if installed { p.accent } else { p.muted }))
                                .child(d)
                                .when(installed, |d| d.child(div().flex_1()).child(tag(tr("Installed"), p.accent)))
                        }))
                        .into_any_element()
                }
            }
        };
        let latest = pkg.latest().clone();
        let install = self.install_button(&pkg, "detail-install", true, cx);
        let n_ver = pkg.full_name.clone();
        let is_installed = self.mods.iter().any(|m| m.name == pkg.full_name);
        let panel = div()
            .id("detail-panel")
            .occlude()
            .w_full()
            .max_w(px(1100.))
            .h_full()
            .flex()
            .flex_col()
            .rounded(px(16.))
            .bg(p.popover)
            .border_1()
            .border_color(p.border)
            .shadow_2xl()
            .overflow_hidden()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .p_6()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .border_b_1()
                    .border_color(p.border)
                    .child(
                        div()
                            .flex()
                            .gap_5()
                            .child(div().size(px(96.)).rounded(px(16.)).overflow_hidden().bg(p.surface_active).flex_shrink_0().when_some(ic, |d, path| d.child(img(path).size_full().rounded(px(16.)))))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_1()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(div().text_2xl().font_weight(FontWeight::BOLD).child(pkg.name.replace('_', " ")))
                                            .when(pkg.is_pinned, |d| d.child(tag(tr("Pinned"), p.info)))
                                            .when(pkg.is_deprecated, |d| d.child(tag(tr("Deprecated"), p.danger)))
                                            .when(pkg.has_nsfw_content, |d| d.child(tag("NSFW", p.danger))),
                                    )
                                    .child(div().text_sm().text_color(p.muted).child(format!("{} {} · v{}", tr("by"), pkg.owner, latest.version_number)))
                                    .child(
                                        div()
                                            .flex()
                                            .gap_4()
                                            .text_xs()
                                            .text_color(p.dim)
                                            .child(div().flex().items_center().gap_1().child(icon(IconName::Download).size_3()).child(format!("{} {}", fmt_count(pkg.total_downloads), tr("downloads"))))
                                            .child(div().flex().items_center().gap_1().child(icon(IconName::ThumbsUp).size_3()).child(format!("{} {}", pkg.rating_score, tr("likes"))))
                                            .child(format!("{} {}", tr("Updated"), fmt_date(&pkg.date_updated))),
                                    )
                                    .child(div().flex().flex_wrap().gap_1().pt_1().children(pkg.categories.iter().map(|c| tag(c.clone(), p.muted)))),
                            )
                            .child(
                                pressable("detail-close")
                                    .size(px(36.))
                                    .rounded_full()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .text_color(p.muted)
                                    .hover(|s| s.bg(p.surface_hover).text_color(p.text))
                                    .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new(tr("Close (Esc)")).build(window, cx))
                                    .child(icon(IconName::X).size_5())
                                    .on_click(cx.listener(|this, _, _, cx| this.close_detail(cx))),
                            ),
                    )
                    .child(div().text_sm().child(latest.description.clone()))
                    .when(pkg.has_nsfw_content, |d| d.child(banner(&p, p.danger, IconName::TriangleAlert).child(tr("This mod may contain potentially explicit material"))))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(install)
                            .when(is_installed, |d| {
                                let n = n_ver.clone();
                                d.child(Button::new("detail-uninstall").ghost().icon(IconName::Trash).label(tr("Uninstall")).on_click(cx.listener(move |this, _, window, cx| {
                                    this.request_uninstall(vec![n.clone()], window, cx);
                                    cx.notify()
                                })))
                            })
                            .child(Button::new("detail-ver").ghost().icon(IconName::ListOrdered).label(tr("Version…")).on_click(cx.listener(move |_, _, window, cx| {
                                crate::dialogs::version_select(cx.entity(), n_ver.clone(), window, cx)
                            })))
                            .child({
                                let u = pkg.package_url.clone();
                                Button::new("detail-web").ghost().icon(IconName::ExternalLink).label("Thunderstore").on_click(move |_, _, cx| cx.open_url(&u))
                            })
                            .when_some(pkg.donation_link.clone(), |d, link| d.child(Button::new("detail-donate").ghost().icon(IconName::Heart).label(tr("Donate")).on_click(move |_, _, cx| cx.open_url(&link))))
                            .child(div().flex_1()),
                    ),
            )
            .child(
                div().px_6().pt_2().child(
                    TabBar::new("detail-tabs")
                        .underline()
                        .selected_index(tab)
                        .child(Tab::new().label("README"))
                        .child(Tab::new().label("CHANGELOG"))
                        .child(Tab::new().label(format!("{} ({})", tr("Dependencies"), latest.dependencies.len())))
                        .on_click(cx.listener(move |this, ix: &usize, _, cx| {
                            this.browse.tab = *ix;
                            if let Some(sel) = this.browse.detail.clone() {
                                if *ix == 0 {
                                    this.fetch_doc(&sel, "readme");
                                } else if *ix == 1 {
                                    this.fetch_doc(&sel, "changelog");
                                }
                            }
                            cx.notify()
                        })),
                ),
            )
            .child(div().id("detail-doc").flex_1().min_h_0().overflow_y_scroll().px_6().py_5().text_sm().child(doc));
        Some(
            div()
                .id("detail-overlay")
                .key_context("ModDetail")
                .track_focus(&self.browse.detail_focus)
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .justify_center()
                .p(px(40.))
                .bg(hsla(0., 0., 0., 0.55))
                .on_action(cx.listener(|this, _: &CloseDetail, _, cx| this.close_detail(cx)))
                .on_click(cx.listener(|this, _, _, cx| this.close_detail(cx)))
                .child(panel)
                .into_any_element(),
        )
    }

    pub fn render_browse(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let ws = cx.entity();
        let sid = self.sid();
        let sync = self.sync.get(&sid).cloned().unwrap_or_default();
        let results = self.browse_results();
        let count = results.len();
        let f = self.browse.filter.clone();
        let active_filters = f.any_of.len() + f.all_of.len() + f.none_of.len() + f.allow_nsfw as usize + f.show_deprecated as usize;
        let toolbar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(div().flex_1().min_w(px(180.)).max_w(px(520.)).child(Input::new(&self.browse.search).cleanable(true).prefix(icon(IconName::Search).size_4().text_color(p.dim))))
            .child(
                Button::new("bsort")
                    .ghost()
                    .small()
                    .icon(IconName::ArrowUpDown)
                    .label(format!("{}{}", tr(f.sort.label()), if f.reverse { " ↓" } else { "" }))
                    .dropdown_menu({
                        let ws = ws.clone();
                        move |menu, _, _| {
                            let mut menu = menu;
                            for s in SortStyle::ALL {
                                let ws = ws.clone();
                                menu = menu.item(PopupMenuItem::new(tr(s.label())).checked(f.sort == s).on_click(move |_, _, cx| {
                                    ws.update(cx, |this, cx| {
                                        this.browse.filter.sort = s;
                                        cx.notify()
                                    })
                                }));
                            }
                            let ws2 = ws.clone();
                            menu.separator().item(PopupMenuItem::new(tr("Reverse order")).checked(f.reverse).on_click(move |_, _, cx| {
                                ws2.update(cx, |this, cx| {
                                    this.browse.filter.reverse = !this.browse.filter.reverse;
                                    cx.notify()
                                })
                            }))
                        }
                    }),
            )
            .child(
                Button::new("bfilter")
                    .ghost()
                    .small()
                    .icon(IconName::ListFilter)
                    .label(if active_filters > 0 { format!("{} ({active_filters})", tr("Filter")) } else { tr("Filter").into() })
                    .on_click(cx.listener(|_, _, window, cx| crate::dialogs::filters(cx.entity(), window, cx))),
            )
            .child(div().flex_1())
            .child(div().text_xs().text_color(p.dim).child(format!("{} {}", fmt_count(count as u64), tr("mods"))))
            .child(Button::new("bsync").ghost().small().icon(IconName::RefreshCw).tooltip(tr("Refresh")).loading(sync.running).on_click(cx.listener(|this, _, _, cx| {
                if let Some(g) = this.game.clone() {
                    this.start_sync(&g, false);
                    cx.notify()
                }
            })));

        let body: AnyElement = if self.packages().is_none() {
            let msg = if let Some(e) = &sync.error {
                format!("{}: {}", tr("Mod list not loaded"), e.message)
            } else {
                sync.label.clone().unwrap_or_else(|| tr("Loading the mod list…").into())
            };
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .child(gpui_kit::component::spinner::Spinner::new().large())
                .child(div().text_sm().text_color(p.muted).child(msg))
                .when(sync.error.is_some(), |d| {
                    d.child(Button::new("retry").primary().label(tr("Try again")).on_click(cx.listener(|this, _, _, cx| {
                        if let Some(g) = this.game.clone() {
                            this.start_sync(&g, true);
                            cx.notify()
                        }
                    })))
                })
                .into_any_element()
        } else if count == 0 {
            empty_state(&p, IconName::PackageSearch, tr("No mods matching search found"), tr("Try another search term or loosen the filters.")).into_any_element()
        } else {
            uniform_list(
                "pkg-list",
                count,
                cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                    let items: Vec<Arc<Package>> = this.browse.results[range.clone()].to_vec();
                    items.iter().zip(range).map(|(pkg, ix)| this.render_package_row(pkg, ix, cx)).collect::<Vec<_>>()
                }),
            )
            .track_scroll(&self.browse.scroll)
            .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
            .flex_1()
            .px_6()
            .into_any_element()
        };

        div().size_full().flex().flex_col().child(div().px_6().pt_6().pb_4().child(toolbar)).child(body).when(count > 0, |d| d.child(vbar(&self.browse.scroll)))
    }
}

#[cfg(test)]
#[path = "../tests/browse.rs"]
mod tests;
