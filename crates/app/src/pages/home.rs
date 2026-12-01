//! Games overview: detected games as cover cards, plus search over all supported games.
use crate::i18n::tr;
use crate::state::*;
use crate::widgets::*;
use crate::workspace::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::Sizable;
use gpui_kit::*;
use gpui_kit::prelude::FluentBuilder as _;
use kastrel_core::launch::Mode;

impl Workspace {
    pub fn render_home(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let q = self.home_search.read(cx).value().to_string();
        // the search narrows your games too, not only the list of all supported games
        let cards: Vec<AnyElement> = (0..self.games.len())
            .filter(|i| q.trim().is_empty() || self.games[*i].game.matches(q.trim()))
            .map(|i| {
                let e = self.games[i].clone();
                let g = e.game.clone();
                let cover = g.icon_cdn_url().and_then(|u| self.images.get(&u));
                let sid = g.settings_identifier.clone();
                let sid2 = sid.clone();
                // the card is the button that opens the game; the buttons shown while the pointer
                // is over it lie on top of it as siblings (no button inside a button)
                let quick = div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(px(168.))
                    .h(px(224.))
                    .rounded(px(14.))
                    .flex()
                    .flex_col()
                    .justify_end()
                    .p_3()
                    .gap_2()
                    .bg(hsla(0., 0., 0., 0.55))
                    .invisible()
                    .group_hover("card", |s| s.visible())
                    .child(Button::new(SharedString::from(format!("hp-{sid}"))).primary().small().icon(IconName::Play).label(tr("Play modded")).on_click(cx.listener({
                        let sid = sid.clone();
                        move |this, _, _, cx| {
                            // the card lies under these buttons: it must not open the game as well
                            cx.stop_propagation();
                            this.select_game_sid(&sid, cx);
                            this.launch(Mode::Modded, cx)
                        }
                    })))
                    .child(Button::new(SharedString::from(format!("hm-{sid}"))).small().icon(IconName::Package).label(tr("Manage mods")).on_click(cx.listener({
                        let sid = sid.clone();
                        move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.select_game_sid(&sid, cx)
                        }
                    })))
                    .child(Button::new(SharedString::from(format!("hs-{sid}"))).small().icon(IconName::Settings).label(tr("Settings")).on_click(cx.listener({
                        let sid = sid.clone();
                        move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_game_settings(&sid, cx)
                        }
                    })));
                let card = pressable(SharedString::from(format!("card-{sid}")))
                    .w(px(168.))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .cursor_pointer()
                    .accessibility_label(g.display_name.clone())
                    .child(
                        div()
                            .w(px(168.))
                            .h(px(224.))
                            .rounded(px(14.))
                            .overflow_hidden()
                            .bg(p.surface_active)
                            .border_1()
                            .border_color(p.border)
                            .when_some(cover, |d, path| d.child(img(path).size_full().rounded(px(14.)).object_fit(ObjectFit::Cover))),
                    )
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).truncate().child(g.display_name.clone()))
                    .child(div().text_xs().text_color(p.dim).child(if e.detected {
                        format!("{} · detected", kastrel_core::ecosystem::platform_label(&e.platform))
                    } else {
                        tr("Added manually").into()
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| this.select_game_sid(&sid2, cx)));
                div().relative().group("card").w(px(168.)).child(card).child(quick).into_any_element()
            })
            .collect();

        // supported-game search
        let show_list = !q.trim().is_empty() || self.show_all_games;
        let mut matches: Vec<_> = self
            .eco
            .games
            .iter()
            .filter(|g| !g.is_server || q.to_lowercase().contains("server"))
            .filter(|g| q.trim().is_empty() || g.matches(q.trim()))
            .cloned()
            .collect();
        matches.sort_by(|a, b| a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase()));
        matches.truncate(200);
        let results: Vec<AnyElement> = if show_list {
            matches
                .iter()
                .map(|g| {
                    let added = self.games.iter().any(|e| e.game.settings_identifier == g.settings_identifier);
                    let detected = g.platforms().iter().any(|pl| self.installed.locate(g, pl).is_some());
                    let sid = g.settings_identifier.clone();
                    let cover = g.icon_cdn_url().and_then(|u| self.images.get(&u));
                    div()
                        .id(SharedString::from(format!("res-{sid}")))
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_3()
                        .py_2()
                        .rounded(px(10.))
                        .bg(p.surface)
                        .hover(|s| s.bg(p.surface_hover))
                        .child(div().size(px(36.)).rounded(px(6.)).overflow_hidden().bg(p.surface_active).when_some(cover, |d, path| d.child(img(path).size_full().rounded(px(6.)).object_fit(ObjectFit::Cover))))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(g.display_name.clone()))
                                .child(div().text_xs().text_color(p.dim).child(
                                    g.platforms().iter().map(|x| kastrel_core::ecosystem::platform_label(x)).collect::<Vec<_>>().join(", ") + &format!(" · {}", g.package_loader),
                                )),
                        )
                        .when(detected, |d| d.child(tag(tr("Installed"), p.accent)))
                        .when(!self.bundled_ids.contains(&g.settings_identifier), |d| d.child(tag(tr("New"), p.warning)))
                        .when(g.is_server, |d| d.child(tag("Server", p.info)))
                        .child(if added {
                            Button::new(SharedString::from(format!("open-{sid}"))).small().ghost().label(tr("Open")).on_click(cx.listener(move |this, _, _, cx| this.select_game_sid(&sid, cx)))
                        } else {
                            Button::new(SharedString::from(format!("add-{sid}"))).small().primary().icon(IconName::Plus).label(tr("Add")).on_click(cx.listener(move |this, _, _, cx| {
                                this.settings.hidden_games.retain(|x| *x != sid);
                                this.select_game_sid(&sid, cx)
                            }))
                        })
                        .into_any_element()
                })
                .collect()
        } else {
            vec![]
        };

        div()
            .id("home-scroll")
            .size_full()
            .overflow_y_scroll()
            .child(
                div()
                    .p_8()
                    .flex()
                    .flex_col()
                    .gap_6()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_2xl().font_weight(FontWeight::BOLD).child(tr("Your games")))
                            .child(div().text_sm().text_color(p.muted).child(if self.games.is_empty() {
                                tr("No supported games were detected automatically. Search below to add one.").to_string()
                            } else {
                                format!(
                                    "{} detected automatically from Steam{}{}. Click a game to manage its mods.",
                                    plural(self.games.iter().filter(|g| g.detected).count(), "game"),
                                    if self.installed.egs.is_empty() { "" } else { ", Epic Games" },
                                    if self.installed.xbox.is_empty() { "" } else { ", Xbox" },
                                )
                            })),
                    )
                    .child(div().flex().flex_wrap().gap_5().children(cards))
                    .child(div().h(px(1.)).bg(p.border))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(tr("Add another game")))
                            .child(div().text_sm().text_color(p.muted).child(format!(
                                "{} supported games. Games you add manually appear in the sidebar; set their folder in the game settings if it can't be detected.",
                                self.eco.games.len()
                            )))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(div().w(px(420.)).child(Input::new(&self.home_search).cleanable(true).prefix(icon(IconName::Search).size_4().text_color(p.dim))))
                                    .child(Button::new("show-all").ghost().label(if self.show_all_games { tr("Hide list") } else { tr("Show all games") }).on_click(cx.listener(|this, _, _, cx| {
                                        this.show_all_games = !this.show_all_games;
                                        cx.notify()
                                    })))
                                    .child(Button::new("rescan").ghost().icon(IconName::RefreshCw).label(tr("Rescan installed games")).on_click(cx.listener(|this, _, _, cx| {
                                        let steam = this.settings.steam_directory.clone();
                                        let tx = this.tx.clone();
                                        std::thread::spawn(move || {
                                            let inst = kastrel_core::detect::Installed::scan(steam.as_deref(), true);
                                            let _ = tx.send(Msg::Installed(std::sync::Arc::new(inst)));
                                        });
                                        this.toast(tr("Searching for installed games…"));
                                        cx.notify()
                                    })))
                                    .child(Button::new("req-game").ghost().icon(IconName::ExternalLink).label(tr("Request a new game")).on_click(|_, _, cx| cx.open_url("https://wiki.thunderstore.io/ecosystem/adding-a-new-game"))),
                            )
                            .child(div().flex().flex_col().gap_1().children(results)),
                    ),
            )
    }
}
