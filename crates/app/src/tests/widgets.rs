use crate::theme::Palette;
use crate::widgets::*;
use gpui::TestAppContext;
use gpui_kit::assets::IconName;
use gpui_kit::{div, px, Context, IntoElement, ParentElement, Render, Styled, Window, InteractiveElement};

struct Harness(Palette);

impl Render for Harness {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = self.0;
        div()
            .child(tag("tag", p.accent))
            .child(section_label(&p, "label"))
            .child(card(&p).debug_selector(|| "card".into()).h(px(40.)))
            .child(empty_state(&p, IconName::Info, "title", "body"))
            .child(banner(&p, p.accent, IconName::Info).child("banner"))
    }
}

#[gpui::test]
fn widgets_render(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (_, cx) = cx.add_window_view(|_, _| Harness(Palette::new(true, "", false)));
    cx.run_until_parked();
    let card = cx.debug_bounds("card").expect("card painted");
    assert_eq!(card.size.height, px(40.));
}

#[test]
fn counts_and_dates() {
    assert_eq!(fmt_count(999), "999");
    assert_eq!(fmt_count(1_500), "1.5k");
    assert_eq!(fmt_count(2_500_000), "2.5M");
    assert_eq!(fmt_millis(0), "unknown");
    assert_eq!(fmt_date("not a date at all"), "not a date");
}
