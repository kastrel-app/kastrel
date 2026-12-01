//! Game context (second navigation level): header with profile switcher, storage, play button
//! and the tabs of all game-specific pages; plus storage management.
use crate::i18n::tr;
use crate::state::*;
use crate::widgets::*;
use crate::workspace::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::Sizable;
use gpui_kit::prelude::FluentBuilder as _;
const HERO_MAX: f32 = 290.; const HERO_ANIM_SECS: f32 = 0.26;
use gpui_kit::component::Disableable as _;
use gpui_kit::*;
use kastrel_core::fsutil::human_size;
use kastrel_core::misc::{self, DriveInfo};
use kastrel_core::settings::Level;
use std::path::PathBuf;

impl Workspace {
    /// Recompute disk usage of the current game's mod folder and the drive list (background).
    pub fn refresh_storage(&mut self) {
        let Some(g) = self.game.clone() else { return };
        let folder = g.internal_folder_name.clone();
        let root = self.paths.mod_root(&folder);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let drives = misc::drives();
            let usage = misc::storage_usage(&root);
            let _ = tx.send(Msg::Storage { folder, usage, drives });
        });
    }

    /// Move the current game's mods/profiles/cache to `target` (a mod-root folder).
    pub fn move_storage(&mut self, target: PathBuf, cx: &mut Context<Self>) {
        let Some(g) = self.game.clone() else { return };
        let folder = g.internal_folder_name.clone();
        let from = self.paths.mod_root(&folder);
        if from == target {
            return;
        }
        self.moving = Some((0, 0));
        let tx = self.tx.clone();
        self.worker.run(move || {
            let tx2 = tx.clone();
            let r = misc::move_mod_root(&from, &target, &move |done, total| {
                let _ = tx2.send(Msg::MoveProgress { done, total });
            });
            let _ = tx.send(Msg::MoveDone { folder, target, result: r });
        });
        self.toast(tr("Moving mod files in the background…"));
        cx.notify();
    }

    pub fn finish_move(&mut self, folder: String, target: PathBuf) {
        let default = self.paths.root.join(&folder);
        if target == default {
            self.settings.game_storage.remove(&folder);
            self.paths.game_roots.remove(&folder);
        } else {
            self.settings.game_storage.insert(folder.clone(), target.display().to_string());
            self.paths.game_roots.insert(folder, target);
        }
        self.save_settings();
        self.refresh_profiles();
        self.reload_mods();
        self.inst.icons.clear();
        self.refresh_storage();
    }

    fn tab(&self, id: &'static str, ic: IconName, label: &str, page: Page, badge: Option<String>, (show_icon, show_badge): (bool, bool), cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let cur = self.current_page();
        let active = cur == page || (page == Page::Configs && matches!(cur, Page::ConfigEdit(_)));
        pressable(id)
            .flex()
            .items_center()
            .gap_2()
            .px_1()
            .h(px(46.))
            .cursor_pointer()
            .text_sm()
            .border_b_2()
            .border_color(if active { p.accent } else { hsla(0., 0., 0., 0.) })
            .text_color(if active { p.text } else { p.muted })
            .when(active, |d| d.font_weight(FontWeight::SEMIBOLD))
            .when(!active, |d| d.hover(|s| s.text_color(p.text)))
            .flex_shrink_0()
            .whitespace_nowrap()
            .when(show_icon, |d| d.child(icon(ic).size_4().text_color(if active { p.accent } else { p.muted })))
            .child(label.to_string())
            .when_some(badge.filter(|_| show_badge), |d, b| d.child(div().px_1p5().rounded(px(6.)).bg(p.surface_active).text_xs().text_color(p.muted).child(b)))
            .on_click(cx.listener(move |this, _, _, cx| this.navigate(page.clone(), cx)))
    }

    fn storage_chip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let folder = self.folder();
        let root = self.paths.mod_root(&folder);
        let usage = self.usage.get(&folder).cloned();
        let drive = misc::drive_of(&root, &self.drives);
        let label = match (&usage, &drive) {
            (Some(u), Some(d)) => format!("{} · {} {} ({})", human_size(u.total), human_size(d.free), tr("free"), d.mount.display().to_string().trim_end_matches('\\')),
            (Some(u), None) => human_size(u.total),
            _ => tr("Calculating…").to_string(),
        };
        let pct = drive.as_ref().map(|d| if d.total == 0 { 0. } else { (d.total - d.free) as f32 / d.total as f32 * 100. }).unwrap_or(0.);
        let low = drive.as_ref().map(|d| d.free < 5 * 1024 * 1024 * 1024).unwrap_or(false);
        pressable("storage-chip")
            .flex()
            .items_center()
            .gap_2p5()
            .h(px(40.))
            .px_3()
            .rounded(px(8.))
            .cursor_pointer()
            .bg(p.surface)
            .hover(|s| s.bg(p.surface_hover))
            .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new(tr("Space used by this game's mods and free space on the drive. Click to choose another drive.")).build(window, cx))
            .child(icon(IconName::HardDrive).size_4().text_color(if low { p.warning } else { p.muted }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(div().text_xs().text_color(p.muted).child(label))
                    .child(div().w_full().min_w(px(150.)).h(px(3.)).rounded_full().bg(p.surface_active).child(div().h_full().rounded_full().w(relative(pct / 100.)).bg(if low { p.warning } else { p.accent }))),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.open_settings(Level::Game, cx);
                this.set.category = crate::pages::settings::Category::Game;
            }))
    }

    /// The gear that opens the settings of the profile shown in the hero.
    fn settings_gear(&self, id: &'static str, glass: bool, cx: &mut Context<Self>) -> Button {
        let changed = self.game_settings.overrides.count() + self.profile_overrides.count();
        Button::new(id)
            .icon(IconName::Settings)
            .when(glass, |b| {
                b.h(px(34.)).w(px(34.)).custom(
                    gpui_kit::component::button::ButtonCustomVariant::new(cx)
                        .color(hsla(0., 0., 1., 0.18))
                        .foreground(hsla(0., 0., 1., 0.95))
                        .hover(hsla(0., 0., 1., 0.30))
                        .active(hsla(0., 0., 1., 0.38)),
                )
            })
            .when(!glass, |b| b.ghost())
            .tooltip(if changed > 0 {
                format!("{} ({} {})", tr("Settings of this profile"), changed, tr("chosen for this game or profile"))
            } else {
                tr("Settings of this profile").to_string()
            })
            .on_click(cx.listener(|this, _, _, cx| this.open_settings(Level::Profile, cx)))
    }

    fn profile_switcher(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let ws = cx.entity();
        let profiles = self.profiles.clone();
        let counts = self.profile_counts.clone();
        let playtimes = self.playtimes.clone();
        let cur = self.profile.clone();
        let n = self.mods.len();
        let metas = self.metas.clone();
        let profiles_dir = self.paths.profiles_dir(&self.folder());
        let thumbs = self.paths.image_cache().join("thumbs");
        let dim = self.pal.dim;
        let (accent, track) = (self.pal.accent, self.pal.surface_active);
        let sid = self.sid();
        // profiles being imported do not exist yet: shown below the others until they do
        let mut importing: Vec<String> = self.jobs.iter().filter(|j| j.active() && j.game == sid && !profiles.contains(&j.profile)).map(|j| j.profile.clone()).collect();
        importing.dedup();
        let em =|m: Option<&kastrel_core::profile::ProfileMeta>| m.and_then(|m| m.emoji.clone()).map(|e| format!("{e}  ")).unwrap_or_default();
        let cur_label = format!("{}{}  ·  {}", em(Some(&self.meta)), cur, plural(n, "mod"));
        Button::new("profile-switch")
            .h(px(34.))
            .custom(
                gpui_kit::component::button::ButtonCustomVariant::new(cx)
                    .color(hsla(0., 0., 1., 0.55))
                    .foreground(self.pal.text)
                    .hover(hsla(0., 0., 1., 0.28))
                    .active(hsla(0., 0., 1., 0.36)),
            )
            .dropdown_caret(true)
            .when(self.meta.emoji.is_none(), |b| b.icon(IconName::Layers))
            .label(cur_label)
            .tooltip(tr("Active profile. New mods are installed here."))
            .dropdown_menu(move |menu, _, _| {
                let mut menu = menu.min_w(px(260.)).max_h(px(720.)).scrollable(true).check_side(gpui_kit::component::Side::Right).label(tr("Switch profile"));
                for pr in &profiles {
                    let ws = ws.clone();
                    let name = pr.clone();
                    let c = counts.get(pr).copied().unwrap_or(0);
                    // logo priority: custom icon image → emoji → nothing
                    let meta = metas.get(pr).cloned().unwrap_or_default();
                    let logo = kastrel_core::profile::icon_path(&profiles_dir.join(pr), &meta).and_then(|p| crate::profile_images::thumbnail(&p, 40, &thumbs));
                    let emoji = meta.emoji.clone();
                    let played = playtimes.get(pr).copied().unwrap_or(0);
                    let count = if played > 0 { format!("{} · {}", plural(c, "mod"), played_text(played)) } else { plural(c, "mod") };
                    let label = pr.clone();
                    let (ws_r, sid_r) = (ws.clone(), sid.clone());
                    menu = menu.item(
                        PopupMenuItem::element(move |_, cx| {
                            // read on every frame, so the bar moves while the menu is open
                            let prog = ws_r.read(cx).progress_of(&sid_r, Some(&label));
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(div().size(px(20.)).flex_shrink_0().flex().items_center().justify_center().map(|d| match (&logo, &emoji) {
                                            (Some(i), _) => d.child(img(i.clone()).size(px(19.)).object_fit(ObjectFit::Contain)),
                                            (None, Some(e)) => d.text_size(px(13.)).child(e.clone()),
                                            _ => d,
                                        }))
                                        .child(div().child(label.clone()))
                                        .child(div().text_xs().text_color(if prog.is_some() { accent } else { dim }).child(prog.as_ref().map(|p| p.1.clone()).unwrap_or_else(|| count.clone()))),
                                )
                                .when_some(prog.map(|p| p.0), |d, pct| d.child(mini_bar(pct, accent, track)))
                        })
                        .checked(*pr == cur)
                        .on_click(move |_, _, cx| ws.update(cx, |this, cx| this.select_profile(&name, cx))),
                    );
                }
                for name in &importing {
                    let (ws_r, sid_r, label) = (ws.clone(), sid.clone(), name.clone());
                    menu = menu.item(
                        PopupMenuItem::element(move |_, cx| {
                            let prog = ws_r.read(cx).progress_of(&sid_r, Some(&label));
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(div().size(px(20.)).flex_shrink_0().flex().items_center().justify_center().child(icon(IconName::Download).size_3p5().text_color(accent)))
                                        .child(div().child(label.clone()))
                                        .child(div().text_xs().text_color(accent).child(prog.as_ref().map(|p| p.1.clone()).unwrap_or_else(|| tr("Importing…").to_string()))),
                                )
                                .child(mini_bar(prog.map(|p| p.0).unwrap_or(0.), accent, track))
                        })
                        .disabled(true),
                    );
                }
                let is_default = cur == kastrel_core::profile::DEFAULT;
                let (a, b, c, d, e, f, g, h, i) = (ws.clone(), ws.clone(), ws.clone(), ws.clone(), ws.clone(), ws.clone(), ws.clone(), ws.clone(), ws.clone());
                let (c1, c2, c3) = (cur.clone(), cur.clone(), cur.clone());
                let cz = ws.clone();
                let az = ws.clone();
                menu.separator()
                    .label(format!("{} \"{}\"", tr("Current profile"), cur))
                    .item(PopupMenuItem::new(tr("Customise (emoji, icon, banner)…")).icon(IconName::Palette).on_click(move |_, window, cx| crate::dialogs::profile_customize(cz.clone(), window, cx)))
                    .when(!is_default, |m| {
                        m.item(PopupMenuItem::new(tr("Rename…")).icon(IconName::Pencil).on_click(move |_, window, cx| crate::dialogs::profile_name(a.clone(), Some(c1.clone()), window, cx)))
                    })
                    .item(PopupMenuItem::new(tr("Archipelago…")).icon(IconName::Globe).on_click(move |_, window, cx| crate::archipelago::dialog(az.clone(), window, cx)))
                    .item(PopupMenuItem::new(tr("Duplicate")).icon(IconName::Copy).on_click(move |_, _, cx| b.update(cx, |this, cx| this.duplicate_profile(&c2, cx))))
                    .item(PopupMenuItem::new(tr("Export as code (share with friends)")).icon(IconName::Share2).on_click(move |_, _, cx| c.update(cx, |this, cx| this.export_code(cx))))
                    .item(PopupMenuItem::new(tr("Export as file (.r2z)…")).icon(IconName::Upload).on_click(move |_, _, cx| d.update(cx, |this, cx| this.export_file(cx))))
                    .item(PopupMenuItem::new(tr("Open folder")).icon(IconName::FolderOpen).on_click(move |_, _, cx| kastrel_core::fsutil::open_path(&e.read(cx).profile_dir())))
                    .item(PopupMenuItem::new(if is_default { tr("Clear (remove all mods)…") } else { tr("Delete…") }).icon(IconName::Trash).on_click(move |_, window, cx| f.update(cx, |this, cx| this.confirm_delete_profile(c3.clone(), window, cx))))
                    .separator()
                    .item(PopupMenuItem::new(tr("New profile…")).icon(IconName::Plus).on_click(move |_, window, cx| crate::dialogs::profile_name(g.clone(), None, window, cx)))
                    .item(PopupMenuItem::new(tr("Import profile from file…")).icon(IconName::File).on_click(move |_, _, cx| h.update(cx, |this, cx| this.pick_import_file(cx))))
                    .item(PopupMenuItem::new(tr("Import profile from code…")).icon(IconName::Clipboard).on_click(move |_, window, cx| crate::dialogs::import_code(i.clone(), window, cx)))
            })
    }

    /// Scroll offset (positive, px) and max offset of the active game page's list.
    fn hero_scroll_state(&self) -> (f32, f32) {
        let (off, max) = match self.current_page() {
            Page::Browse => {
                let h = self.browse.scroll.0.borrow().base_handle.clone();
                (h.offset(), h.max_offset())
            }
            _ => (self.hero_scroll.offset(), self.hero_scroll.max_offset()),
        };
        ((-f32::from(off.y)).max(0.), f32::from(max.y).max(0.))
    }

    /// Hero progress: 0 = expanded, 1 = collapsed (eased while animating).
    fn hero_progress(&self) -> f32 {
        let target = if self.hero_collapsed { 1. } else { 0. };
        match self.hero_anim {
            None => target,
            Some((from, start)) => {
                let x = (start.elapsed().as_secs_f32() / HERO_ANIM_SECS).min(1.);
                let e = 1. - (1. - x).powi(3); // ease-out cubic
                from + (target - from) * e
            }
        }
    }

    fn set_hero_collapsed(&mut self, collapsed: bool) {
        if collapsed == self.hero_collapsed {
            return;
        }
        let from = self.hero_progress();
        self.hero_collapsed = collapsed;
        self.hero_anim = Some((from, std::time::Instant::now()));
    }

    /// Snap rule: collapse once the user scrolled down (and the list stays scrollable when
    /// collapsed, so it can never flip back on its own); expand again at the very top.
    fn update_hero(&mut self, window: &mut Window) -> f32 {
        let (off, max) = self.hero_scroll_state();
        if self.hero_collapsed {
            if off <= 0.5 {
                self.set_hero_collapsed(false);
            }
        } else if off > 16. && max > HERO_MAX + 16. {
            self.set_hero_collapsed(true);
        }
        if let Some((_, start)) = self.hero_anim {
            if start.elapsed().as_secs_f32() >= HERO_ANIM_SECS {
                self.hero_anim = None;
            } else {
                window.request_animation_frame();
            }
        }
        self.hero_progress()
    }

    /// Picture for the hero: profile banner, else the Steam library hero art, else the cover.
    fn hero_image(&mut self) -> Option<std::path::PathBuf> {
        if let Some(b) = kastrel_core::profile::banner_path(&self.profile_dir(), &self.meta) {
            return Some(b);
        }
        let g = self.game.clone()?;
        if let Some(d) = g.distribution("steam").or_else(|| g.distribution("steam-direct")) {
            let id = d.id();
            if !id.is_empty() {
                let url = format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{id}/library_hero.jpg");
                if let Some(p) = self.images.get(&url) {
                    return Some(p);
                }
            }
        }
        g.icon_cdn_url().and_then(|u| self.images.get(&u))
    }

    /// Collapsing hero header (like a Flutter SliverAppBar) + tab strip above every game page.
    pub fn render_game_header(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        const MAX: f32 = HERO_MAX;
        const MIN: f32 = 0.;
        let p = self.pal;
        let g = self.game.clone().unwrap();
        let t = self.update_hero(window);
        let h = MAX - (MAX - MIN) * t;
        let image = self.hero_image();
        let icon_path = kastrel_core::profile::icon_path(&self.profile_dir(), &self.meta);
        let cover = g.icon_cdn_url().and_then(|u| self.images.get(&u));
        let emoji = self.meta.emoji.clone();
        let n_online = self.packages().map(|l| l.len()).unwrap_or(0);
        let outdated = self.packages().map(|l| self.mods.iter().filter(|m| kastrel_core::deps::is_outdated(m, &l).is_some()).count()).unwrap_or(0);
        let platform = kastrel_core::ecosystem::platform_label(&self.platform).to_string();
        let played = self.playtimes.get(&self.profile).copied().unwrap_or(0);
        let moving = self.moving;
        let (ap_on, ap_ready) = (self.ap.enabled, self.ap.enabled && self.ap.is_complete());
        // avatar = exactly title line + gap + profile row, so top and bottom line up
        let title_h = 38. - 14. * t;
        let row_gap = 12. - 7. * t;
        let row_h = 34.;
        let icon_size = title_h + row_gap + row_h;
        let details_opacity = (1. - t * 2.4).clamp(0., 1.);
        // the hero content fades out; once gone, Share/Play move into the tab bar
        let content_opacity = (1. - t * 1.6).clamp(0., 1.);
        let collapsed = content_opacity <= 0.01;
        // responsive: drop the least important pieces first as the content area gets narrower
        let cw = self.content_width(window);
        let show_chip = cw >= 1220.;
        // the pills next to the profile: only those that fit whole in the row's free space,
        // time played first, then the store, then the mod loader; shown in their usual order
        let pills: Vec<String> = {
            let free = self.hero_row_w.get() - self.hero_switch_w.get() - 8.;
            let mut font = window.text_style().font();
            font.weight = FontWeight::MEDIUM;
            let width = |s: &str| {
                let run = TextRun { len: s.len(), font: font.clone(), color: p.text, background_color: None, underline: None, strikethrough: None };
                // the pill's padding on both sides and the gap before it
                f32::from(window.text_system().shape_line(SharedString::from(s.to_string()), px(14.), &[run], None).width) + 24. + 8.
            };
            let mut wanted = vec![(2, platform.clone()), (3, g.package_loader.clone())];
            if played > 0 {
                wanted.insert(0, (4, played_text(played)));
            }
            let mut used = 0.;
            let mut fit: Vec<(i32, String)> = vec![];
            for (order, text) in wanted {
                let w = width(&text);
                if used + w <= free {
                    used += w;
                    fit.push((order, text));
                }
            }
            fit.sort_by_key(|f| f.0);
            fit.into_iter().map(|f| f.1).collect()
        };
        let share_label = cw >= 820.;
        let compact_play = cw < 720.;
        // tab bar (shares the row with Share/Play once the hero is collapsed)
        let tab_badges = !collapsed || cw >= 900.;
        let tab_icons = !collapsed || cw >= 840.;
        let bar_share = cw >= 740.;
        let bar_compact_play = cw < 980.;
        let avatar = div()
            .size(px(icon_size))
            .flex_shrink_0()
            .rounded(px(14. - 4. * t))
            .overflow_hidden()
            .bg(p.surface_active)
            .border_2()
            .border_color(hsla(0., 0., 1., 0.15))
            .shadow_lg()
            .flex()
            .items_center()
            .justify_center()
            .map(|d| match (&icon_path, &emoji, &cover) {
                (Some(i), _, _) => d.child(img(i.clone()).size_full().rounded(px(12. - 4. * t)).object_fit(ObjectFit::Cover)),
                (None, Some(e), _) => d.bg(p.popover).child(div().text_size(px(icon_size * 0.55)).child(e.clone())),
                (None, None, Some(c)) => d.child(img(c.clone()).size_full().rounded(px(12. - 4. * t)).object_fit(ObjectFit::Cover)),
                _ => d,
            });
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .child(
                div()
                    .relative()
                    .h(px(h))
                    .w_full()
                    .overflow_hidden()
                    .when_some(image, |d, img_path| {
                        d.child(div().absolute().inset_0().opacity(1. - 0.55 * t).child(img(img_path).size_full().object_fit(ObjectFit::Cover)))
                    })
                    // readability fade: transparent at the top, 80 % black at the bottom so the buttons stay legible
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .bg(linear_gradient(180., linear_color_stop(hsla(0., 0., 0., 0.), 0.), linear_color_stop(hsla(0., 0., 0., 0.8), 1.))),
                    )
                    // the profile's settings, top right
                    .when(!collapsed, |d| d.child(div().absolute().top(px(14.)).right(px(24.)).opacity(content_opacity).child(self.settings_gear("hero-gear", true, cx))))
                    .when(!collapsed, |d| d.child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .opacity(content_opacity)
                            .px_6()
                            .pb(px(28. - 16. * t))
                            .flex()
                            .items_end()
                            .gap_4()
                            .child(avatar)
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .gap(px(row_gap))
                                    .child(div().h(px(title_h)).line_height(px(title_h)).text_size(px(30. - 12. * t)).font_weight(FontWeight::BOLD).truncate().child(g.display_name.clone()))
                                    .child(
                                        div()
                                            .relative()
                                            .h(px(row_h))
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(measured(&self.hero_row_w))
                                            .child(div().relative().flex_shrink_0().child(measured(&self.hero_switch_w)).child(self.profile_switcher(cx)))
                                            .when(!pills.is_empty() && details_opacity > 0.05, |d| {
                                                d.child(div().opacity(details_opacity).flex_shrink_0().flex().items_center().gap_2().children(pills.iter().map(|t| hero_pill(t.clone(), p.text))))
                                            }),
                                    ),
                            )
                            .when(show_chip && details_opacity > 0.05, |d| d.child(div().flex_shrink_0().opacity(details_opacity).child(self.storage_chip(cx))))
                            .when(ap_on, |d| d.child(Button::new("ap-hero").flex_shrink_0().h(px(40.)).map(|b| if share_label { b.px_4().label("Archipelago") } else { b.w(px(40.)) }).icon(IconName::Globe).tooltip(if ap_ready { tr("Open the Archipelago companion window") } else { tr("Enter the Archipelago connection for this profile") }).on_click(cx.listener(move |this, _, window, cx| if ap_ready { this.open_companion(cx) } else { crate::archipelago::dialog(cx.entity(), window, cx) }))))
                            .child(Button::new("share").flex_shrink_0().h(px(40.)).map(|b| if share_label { b.px_4().label(tr("Share")) } else { b.w(px(40.)) }).icon(IconName::Share2).tooltip(tr("Share this profile as a code or file")).on_click(cx.listener(|_, _, window, cx| crate::dialogs::share(cx.entity(), window, cx))))
                            .child(div().flex_shrink_0().child(self.render_play_button(compact_play, cx))),
                    )),
            )
            // mods being downloaded or installed into this profile
            .when_some(self.progress_of(&g.settings_identifier, Some(&self.profile)), |d, (pct, line)| {
                d.child(
                    div()
                        .px_6()
                        .py_2()
                        .flex()
                        .items_center()
                        .gap_3()
                        .text_xs()
                        .text_color(p.muted)
                        .child(icon(IconName::Download).size_3p5().text_color(p.accent))
                        .child(div().flex_shrink_0().child(line))
                        .child(div().flex_1().child(Progress::new("profile-prog").value(pct)))
                        .child(Button::new("profile-prog-open").xsmall().ghost().label("Downloads").on_click(cx.listener(|this, _, _, cx| this.navigate(Page::Downloads, cx)))),
                )
            })
            .when_some(moving, |d, (done, total)| {
                let pct = if total == 0 { 0. } else { done as f32 / total as f32 * 100. };
                d.child(
                    div()
                        .px_6()
                        .py_2()
                        .flex()
                        .items_center()
                        .gap_3()
                        .text_xs()
                        .text_color(p.muted)
                        .child(format!("{} {} / {}", tr("Moving mod files…"), human_size(done), human_size(total)))
                        .child(div().flex_1().child(Progress::new("move-prog").value(pct))),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .px_5()
                    .gap_5()
                    .pt_1()
                    .border_b_1()
                    .border_color(p.border)
                    .child(self.tab("tab-inst", IconName::Package, tr("Installed"), Page::Installed, Some(if outdated > 0 { format!("{} · {}↑", self.mods.len(), outdated) } else { self.mods.len().to_string() }), (tab_icons, tab_badges), cx))
                    .child(self.tab("tab-browse", IconName::Compass, tr("Browse"), Page::Browse, (n_online > 0).then(|| fmt_count(n_online as u64)), (tab_icons, tab_badges), cx))
                    .child(self.tab("tab-cfg", IconName::FileCog, tr("Config editor"), Page::Configs, None, (tab_icons, tab_badges), cx))
                    .when(collapsed, |d| {
                        let fade = ((t - 0.62) / 0.38).clamp(0., 1.);
                        d.child(div().flex_1())
                            .child(div().opacity(fade).flex_shrink_0().flex().items_center().gap_2().child(self.settings_gear("bar-gear", false, cx)).when(ap_on, |d| d.child(Button::new("ap-bar").ghost().icon(IconName::Globe).tooltip(if ap_ready { tr("Open the Archipelago companion window") } else { tr("Enter the Archipelago connection for this profile") }).on_click(cx.listener(move |this, _, window, cx| if ap_ready { this.open_companion(cx) } else { crate::archipelago::dialog(cx.entity(), window, cx) })))).when(bar_share, |d| d.child(Button::new("share").ghost().icon(IconName::Share2).tooltip(tr("Share this profile as a code or file")).on_click(cx.listener(|_, _, window, cx| crate::dialogs::share(cx.entity(), window, cx))))).child(self.render_play_button(bar_compact_play, cx)))
                    }),
            )
    }

    /// Storage section of the game settings: usage breakdown + drive picker.
    pub fn render_storage_section(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal;
        let Some(g) = self.game.clone() else { return div().into_any_element() };
        let folder = g.internal_folder_name.clone();
        let root = self.paths.mod_root(&folder);
        let usage = self.usage.get(&folder).cloned().unwrap_or_default();
        let current = misc::drive_of(&root, &self.drives);
        let busy = self.moving.is_some();
        let default_root = self.paths.root.join(&folder);
        let drives: Vec<DriveInfo> = self.drives.clone();
        let cards: Vec<AnyElement> = drives
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let is_cur = current.as_ref().map(|c| c.mount == d.mount).unwrap_or(false);
                let used = d.total.saturating_sub(d.free);
                let pct = if d.total == 0 { 0. } else { used as f32 / d.total as f32 };
                let enough = d.free > usage.total + 512 * 1024 * 1024;
                let target = if default_root.starts_with(&d.mount) { default_root.clone() } else { kastrel_core::paths::Paths::suggested_root_on(&d.mount, &folder) };
                let label = if d.name.is_empty() { tr("Local disk").to_string() } else { d.name.clone() };
                let mount = d.mount.display().to_string();
                div()
                    .id(("drive", i))
                    .w(px(240.))
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .rounded(px(12.))
                    .border_1()
                    .bg(if is_cur { p.accent_soft } else { p.surface })
                    .border_color(if is_cur { p.accent.opacity(0.5) } else { p.border })
                    .when(!is_cur && enough && !busy, |d| d.cursor_pointer().hover(|s| s.bg(p.surface_hover)))
                    .when(!enough && !is_cur, |d| d.opacity(0.5))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(icon(IconName::HardDrive).size_5().text_color(if is_cur { p.accent } else { p.muted }))
                            .child(div().flex().flex_col().min_w_0().child(div().text_sm().font_weight(FontWeight::SEMIBOLD).truncate().child(format!("{} ({})", label, mount.trim_end_matches('\\')))).child(div().text_xs().text_color(p.dim).child(if d.removable { tr("Removable drive") } else { tr("Fixed drive") })))
                            .child(div().flex_1())
                            .when(is_cur, |d| d.child(tag(tr("Current"), p.accent))),
                    )
                    .child(div().h(px(6.)).rounded_full().bg(p.surface_active).child(div().h_full().rounded_full().w(relative(pct)).bg(if d.free < 5 * 1024 * 1024 * 1024 { p.warning } else { p.accent })))
                    .child(div().text_xs().text_color(p.muted).child(format!("{} {} · {} {}", human_size(d.free), tr("free"), human_size(used), tr("used"))))
                    .when(!is_cur && enough && !busy, |dd| {
                        dd.on_click(cx.listener(move |_, _, window, cx| {
                            let ws = cx.entity();
                            let t = target.clone();
                            crate::dialogs::confirm(
                                window,
                                cx,
                                tr("Move mods to another drive?").to_string(),
                                format!("{} {} → {}", tr("All profiles, mods and the download cache of this game will be moved. Profiles keep working; the game loads mods from the new location."), human_size(usage.total), t.display()),
                                tr("Move"),
                                false,
                                move |_, cx| {
                                    let t = t.clone();
                                    ws.update(cx, |this, cx| this.move_storage(t, cx))
                                },
                            );
                        }))
                    })
                    .into_any_element()
            })
            .collect();
        card(&p)
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_6()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(tr("Mod storage")))
                            .child(div().text_xs().text_color(p.muted).child(tr("Choose the drive for this game's profiles, mods and download cache. Only the small loader files (such as winhttp.dll) stay in the game folder.")))
                            .child(div().text_xs().text_color(p.dim).child(root.display().to_string())),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_end()
                            .gap_1()
                            .text_xs()
                            .text_color(p.muted)
                            .child(div().text_lg().font_weight(FontWeight::BOLD).text_color(p.text).child(human_size(usage.total)))
                            .child(format!("{} {} · {} {}", tr("Profiles"), human_size(usage.profiles), tr("Cache"), human_size(usage.cache)))
                            .child(
                                div()
                                    .flex()
                                    .gap_1()
                                    .child(Button::new("st-open").xsmall().ghost().icon(IconName::FolderOpen).tooltip(tr("Open folder")).on_click(move |_, _, _| kastrel_core::fsutil::open_path(&root)))
                                    .child(Button::new("st-refresh").xsmall().ghost().icon(IconName::RefreshCw).tooltip(tr("Refresh")).on_click(cx.listener(|this, _, _, cx| {
                                        this.refresh_storage();
                                        cx.notify()
                                    })))
                                    .child(Button::new("st-custom").xsmall().ghost().label(tr("Custom folder…")).disabled(busy).on_click(cx.listener(|this, _, _, cx| this.pick_storage_folder(cx)))),
                            ),
                    ),
            )
            .child(div().flex().flex_wrap().gap_3().children(cards))
            .into_any_element()
    }

    fn pick_storage_folder(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(tr("Select folder for mods").into()) });
        let folder = self.folder();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(dir) = paths.into_iter().next() {
                    let target = if dir.file_name().map(|f| f.to_string_lossy() == folder).unwrap_or(false) { dir } else { dir.join(&folder) };
                    let _ = this.update(cx, |this, cx| this.move_storage(target, cx));
                }
            }
        })
        .detach();
    }
}

/// A thin progress bar for lists (0 to 100).
fn mini_bar(pct: f32, color: Hsla, track: Hsla) -> Div {
    div().h(px(3.)).w_full().rounded_full().bg(track).child(div().h_full().rounded_full().w(relative((pct / 100.).clamp(0.02, 1.))).bg(color))
}

/// Writes the width its parent was laid out with into `cell` (and draws again once when it
/// changed), for layouts that depend on how much room there is.
fn measured(cell: &std::rc::Rc<std::cell::Cell<f32>>) -> impl IntoElement {
    let cell = cell.clone();
    canvas(
        move |bounds, window, _| {
            let w = f32::from(bounds.size.width);
            if (cell.get() - w).abs() > 0.5 {
                cell.set(w);
                window.refresh();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// Info pill in the hero row; same height, radius and glass fill as the profile dropdown next to it.
fn hero_pill(text: impl Into<SharedString>, fg: Hsla) -> Div {
    div()
        .h(px(34.))
        .px_3()
        .flex()
        .items_center()
        .rounded(px(8.))
        .bg(hsla(0., 0., 1., 0.11))
        .text_color(fg)
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .child(text.into())
}

#[cfg(test)]
#[path = "../tests/game.rs"]
mod tests;
