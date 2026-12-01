//! Download monitor.
use crate::i18n::tr;
use crate::state::*;
use crate::widgets::*;
use crate::workspace::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::Sizable;
use gpui_kit::*;
use gpui_kit::prelude::FluentBuilder as _;

impl Workspace {
    pub fn render_downloads(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let rows: Vec<AnyElement> = self
            .jobs
            .iter()
            .rev()
            .map(|j| {
                let pct = j.state.progress();
                let (line, color) = match &j.state {
                    JobState::Queued => (tr("Waiting…").to_string(), p.muted),
                    JobState::Downloading { name, pct, total, extracting } => {
                        (format!("{name} · {} {:.0}% · {}", if *extracting { tr("Extracting") } else { tr("Downloading") }, pct, kastrel_core::fsutil::human_size(*total)), p.accent)
                    }
                    JobState::Installing { i, n, name } => (format!("{} {name} ({}/{n})", tr("Installing"), (i + 1).min(*n)), p.accent),
                    JobState::Done => (tr("Download complete").to_string(), p.accent),
                    JobState::Failed(e) => (format!("{}: {}. {}", tr("Failed"), e.title, e.message), p.danger),
                };
                let id = j.id;
                let failed = matches!(j.state, JobState::Failed(_));
                let done = matches!(j.state, JobState::Done);
                let (game, profile) = (j.game.clone(), j.profile.clone());
                card(&p)
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(icon(match &j.state {
                                JobState::Done => IconName::CircleCheck,
                                JobState::Failed(_) => IconName::CircleX,
                                _ => IconName::Download,
                            }).size_5().text_color(color))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).truncate().child(j.title.clone()))
                                    .child(div().text_xs().text_color(p.dim).child(format!("{} · profile {} · {}", plural(j.combos.len(), "package"), j.profile, j.game))),
                            )
                            // back to where the mods went
                            .when(done, |d| {
                                d.child(Button::new(("open", id)).small().primary().icon(IconName::Layers).label(tr("Open profile")).on_click(cx.listener(move |this, _, _, cx| this.open_profile(&game, &profile, cx))))
                            })
                            .when(failed, |d| {
                                d.child(Button::new(("retry", id)).small().ghost().icon(IconName::RotateCw).label(tr("Retry")).on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(j) = this.jobs.iter().find(|j| j.id == id) {
                                        let (t, c) = (j.title.clone(), j.combos.clone());
                                        this.install_job(t, c, cx);
                                    }
                                })))
                            })
                            .when(!j.active(), |d| {
                                d.child(Button::new(("rm", id)).small().ghost().icon(IconName::X).tooltip(tr("Remove")).on_click(cx.listener(move |this, _, _, cx| {
                                    this.jobs.retain(|j| j.id != id);
                                    cx.notify()
                                })))
                            }),
                    )
                    .child(Progress::new(("prog", id)).value(pct).color(color))
                    .child(div().text_xs().text_color(if failed { p.danger } else { p.muted }).child(line))
                    .into_any_element()
            })
            .collect();
        div()
            .id("dl-scroll")
            .size_full()
            .overflow_y_scroll()
            .child(
                div()
                    .p_8()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().flex().flex_col().gap_1().child(div().text_2xl().font_weight(FontWeight::BOLD).child("Downloads")).child(div().text_sm().text_color(p.muted).child(tr("Monitor progress of downloads and installs"))))
                            .child(Button::new("clear-fin").ghost().icon(IconName::X).label(tr("Clear finished")).on_click(cx.listener(|this, _, _, cx| {
                                this.jobs.retain(|j| j.active());
                                cx.notify()
                            }))),
                    )
                    .child(if rows.is_empty() {
                        empty_state(&p, IconName::Download, tr("You don't have anything downloading"), tr("Mods you install from Browse show up here."))
                            .child(Button::new("go-dl").primary().label(tr("Browse mods")).on_click(cx.listener(|this, _, _, cx| this.navigate(Page::Browse, cx))))
                            .into_any_element()
                    } else {
                        div().flex().flex_col().gap_2().children(rows).into_any_element()
                    }),
            )
    }
}
