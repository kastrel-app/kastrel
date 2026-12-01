//! Small reusable presentational helpers.
use crate::theme::Palette;
use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::*;

pub fn icon(name: IconName) -> Icon {
    Icon::new(name)
}

pub fn tag(text: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .px_2()
        .py(px(1.))
        .rounded(px(6.))
        .bg(color.opacity(0.16))
        .text_color(color)
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

pub fn section_label(p: &Palette, text: impl Into<SharedString>) -> Div {
    div()
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .text_color(p.dim)
        .child(text.into().to_uppercase())
}

pub fn card(p: &Palette) -> Div {
    div().rounded(px(12.)).bg(p.surface).border_1().border_color(p.border)
}

pub fn empty_state(p: &Palette, ic: IconName, title: impl Into<SharedString>, body: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_2()
        .py_16()
        .child(div().size(px(56.)).rounded_full().bg(p.surface).flex().items_center().justify_center().child(icon(ic).size_6().text_color(p.muted)))
        .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(title.into()))
        .child(div().text_sm().text_color(p.muted).max_w(px(460.)).text_center().child(body.into()))
}

pub fn banner(p: &Palette, color: Hsla, ic: IconName) -> Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .px_4()
        .py_2p5()
        .rounded(px(10.))
        .bg(color.opacity(0.12))
        .border_1()
        .border_color(color.opacity(0.25))
        .text_sm()
        .text_color(p.text)
        .child(icon(ic).size_4().flex_shrink_0().text_color(color))
}

pub fn fmt_count(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1e6)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1e3)
    } else {
        n.to_string()
    }
}

pub fn fmt_date(iso: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(iso)
        .map(|d| d.with_timezone(&chrono::Local).format("%d.%m.%Y %H:%M").to_string())
        .unwrap_or_else(|_| iso.chars().take(10).collect())
}

pub fn fmt_millis(ms: i64) -> String {
    if ms <= 0 {
        return "unknown".into();
    }
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|d| d.with_timezone(&chrono::Local).format("%d.%m.%Y %H:%M").to_string())
        .unwrap_or_default()
}

pub fn ago(t: chrono::DateTime<chrono::Utc>) -> String {
    let s = (chrono::Utc::now() - t).num_seconds().max(0);
    let de = crate::i18n::locale() == "de";
    if de {
        return if s < 60 { "gerade eben".into() } else if s < 3600 { format!("vor {} Min.", s / 60) } else if s < 86400 { format!("vor {} Std.", s / 3600) } else { format!("vor {} Tagen", s / 86400) };
    }
    if s < 60 {
        "just now".into()
    } else if s < 3600 {
        format!("{} min ago", s / 60)
    } else if s < 86400 {
        format!("{} h ago", s / 3600)
    } else {
        format!("{} days ago", s / 86400)
    }
}

/// Draggable vertical scrollbar overlaying the viewport of `handle` (add it as a sibling after the scroll container).
#[track_caller]
pub fn vbar<H: gpui_kit::component::scroll::ScrollbarHandle + Clone>(handle: &H) -> gpui_kit::component::scroll::Scrollbar {
    gpui_kit::component::scroll::Scrollbar::vertical(handle).mode(gpui_kit::component::scroll::ScrollbarMode::Always)
}

/// A clickable area that is a real button: announced as one, reachable with Tab, pressed with
/// Enter or Space. It starts out laid out like a plain `div` (gpui-kit's button centres its
/// content in a flex row with tight lines), so a card, row, tile or tab can become one without
/// anything moving.
pub fn pressable(id: impl Into<ElementId>) -> gpui_kit::base::Button {
    gpui_kit::base::Button::new(id).block().items_stretch().justify_start().line_height(phi())
}
