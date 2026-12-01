//! A short note in the bottom left corner of the game when someone in the Archipelago room
//! dies with DeathLink, whether the overlay is open or not.
//!
//! Like the overlay it is a window of its own above the game: see-through, it lets clicks
//! through and never takes the keyboard. It slides in from the left, stays a few seconds and
//! slides out again. A new death replaces the note that is still showing.
use crate::companion::{area_in, desk};
use crate::i18n::tr;
use crate::platform_win as win;
use crate::theme::Palette;
use crate::widgets::*;
use gpui_kit::assets::IconName;
use gpui_kit::*;
use kastrel_core::archipelago::client::Death;
use std::time::Duration;

const SHOWN: Duration = Duration::from_secs(6);
const SLIDE: Duration = Duration::from_millis(320);
/// Size of the note and its distance to the corner, in layout pixels.
const W: f32 = 400.;
const H: f32 = 76.;
const GAP: f32 = 24.;

pub struct DeathNote {
    death: Death,
    pal: Palette,
    leaving: bool,
}

impl Render for DeathNote {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let red = hsla(0., 0.75, 0.6, 1.);
        let title = if self.death.me { tr("You died, and took the others along").to_string() } else { format!("{} {}", self.death.source, tr("died")) };
        let sub = if self.death.cause.is_empty() { tr("DeathLink: everyone with DeathLink dies too").to_string() } else { self.death.cause.clone() };
        let leaving = self.leaving;
        div()
            .size_full()
            .px_4()
            .rounded(px(14.))
            .bg(p.popover.opacity(0.95))
            .border_1()
            .border_color(red.opacity(0.45))
            .text_color(p.text)
            .font_family(".SystemUIFont")
            .flex()
            .items_center()
            .gap_3()
            .child(div().size(px(40.)).flex_shrink_0().rounded_full().bg(red.opacity(0.18)).flex().items_center().justify_center().child(icon(IconName::Skull).size_5().text_color(red)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().h(px(22.)).flex().items_center().text_sm().font_weight(FontWeight::SEMIBOLD).child(div().truncate().child(title)))
                    .child(div().h(px(18.)).flex().items_center().text_xs().text_color(p.muted).child(div().truncate().child(sub))),
            )
            .child(div().flex_shrink_0().h(px(22.)).px_2().rounded(px(6.)).bg(red.opacity(0.16)).text_xs().font_weight(FontWeight::BOLD).text_color(red).flex().items_center().child("DeathLink"))
            .with_animation(if leaving { "death-out" } else { "death-in" }, Animation::new(SLIDE).with_easing(ease_out_quint()), move |el, t| {
                let shown = if leaving { 1. - t } else { t };
                el.opacity(shown).left(px(-(W + GAP) * (1. - shown)))
            })
    }
}

/// Show a note about `death` in the bottom left corner of `game`'s window (or of the screen
/// when there is no game window). Closes `previous` if it is still showing.
pub fn show(death: Death, pal: Palette, game: Option<win::HWND>, previous: Option<AnyWindowHandle>, cx: &mut App) -> Option<AnyWindowHandle> {
    if let Some(old) = previous {
        let _ = old.update(cx, |_, window, _| window.remove_window());
    }
    let mut opts = crate::companion::overlay_options(cx);
    opts.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(None, size(px(W), px(H)), cx)));
    let (handle, view) = gpui_kit::open_window(opts, cx, move |_, cx| cx.new(|_| DeathNote { death, pal, leaving: false })).ok()?;
    crate::companion::overlay_window_opened(handle, cx);
    let _ = handle.update(cx, |_, window, cx| {
        let d = desk();
        let Some(h) = (d.hwnd)(window) else { return };
        let scale = (d.scale_of)(h);
        let rect = area_in(game, h).map(|a| {
            let s = |v: f32| (v * scale).round() as i32;
            let left = a.left + s(GAP);
            let bottom = a.bottom - s(GAP);
            win::Rect { left, top: bottom - s(H), right: left + s(W), bottom }
        });
        // once this update is done: a window moved or shown while GPUI updates it misses its
        // size and its first frame
        cx.spawn(async move |_| {
            if let Some(r) = rect {
                (d.place)(h, r);
            }
            (d.set_click_through)(h, true);
            (d.show_inactive)(h);
        })
        .detach();
        // stay a few seconds, slide out, then close
        view.update(cx, |_, cx| {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(SHOWN).await;
                let _ = this.update(cx, |this, cx| {
                    this.leaving = true;
                    cx.notify();
                });
                cx.background_executor().timer(SLIDE).await;
                let _ = cx.update(|window, _| window.remove_window());
            })
            .detach();
        });
    });
    Some(handle)
}

#[cfg(test)]
#[path = "tests/death_note.rs"]
mod tests;
