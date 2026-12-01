//! The crop frame: moving it with the mouse, zooming with the wheel and the buttons, fit and fill.
use super::{view, CropState};
use crate::profile_images::{contain_rect, default_rect, Kind};
use crate::tests::harness::settle;
use crate::tests::probe::bounds;
use gpui::{ScrollDelta, ScrollEvent, TestAppContext};
use gpui_kit::{div, hsla, point, px, Context, IntoElement, Modifiers, MouseButton, ParentElement, Render, Styled, Window};
use image::DynamicImage;
use std::cell::RefCell;
use std::rc::Rc;

fn image(w: u32, h: u32) -> DynamicImage {
    DynamicImage::ImageRgb8(image::RgbImage::from_pixel(w, h, image::Rgb([10, 120, 200])))
}

/// A crop state over a `w`×`h` image whose preview lives in `dir`.
fn state(dir: &std::path::Path, w: u32, h: u32, kind: Kind, fit: bool) -> CropState {
    let img = image(w, h);
    let preview = dir.join(format!("preview-{w}x{h}.png"));
    img.save(&preview).unwrap();
    CropState::new(img, preview, kind, fit)
}

fn close(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> bool {
    (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01 && (a.2 - b.2).abs() < 0.01 && (a.3 - b.3).abs() < 0.01
}

#[test]
fn starts_filled_or_fitted() {
    let dir = tempfile::tempdir().unwrap();
    let s = state(dir.path(), 400, 200, Kind::Icon, false);
    assert!(close(s.rect, (100., 0., 200., 200.)), "{:?}", s.rect);
    // the stage is the fitted frame, 1.6 times as large, centred on the image
    assert!(close(s.stage, (-120., -220., 640., 640.)), "{:?}", s.stage);
    assert_eq!(s.size(), (400., 200.));
    let s = state(dir.path(), 400, 200, Kind::Icon, true);
    assert!(close(s.rect, (0., -100., 400., 400.)), "{:?}", s.rect);
    // a tall image as a banner
    let s = state(dir.path(), 100, 300, Kind::Banner, false);
    assert!(close(s.rect, default_rect(&s.img, Kind::Banner)));
    assert!((s.rect.2 / s.rect.3 - 4.).abs() < 0.01);
}

#[test]
fn zoom_stays_between_the_smallest_frame_and_the_stage() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = state(dir.path(), 400, 200, Kind::Icon, false);
    s.zoom(100.);
    assert!((s.rect.2 - s.stage.2).abs() < 0.01, "zoomed out to the stage: {:?}", s.rect);
    assert_eq!(s.rect.2, s.rect.3, "the icon stays square");
    s.zoom(0.000_1);
    assert!((s.rect.2 - 16.).abs() < 0.01, "zoomed in to the smallest frame: {:?}", s.rect);
    // zooming keeps the centre
    let mut s = state(dir.path(), 400, 200, Kind::Icon, false);
    s.zoom(0.5);
    assert!(close(s.rect, (150., 50., 100., 100.)), "{:?}", s.rect);
    s.fit();
    assert!(close(s.rect, contain_rect(&s.img, Kind::Icon)));
    s.fill();
    assert!(close(s.rect, default_rect(&s.img, Kind::Icon)));
}

#[test]
fn clamp_keeps_the_frame_on_the_stage() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = state(dir.path(), 400, 200, Kind::Icon, false);
    s.rect.0 = -10_000.;
    s.rect.1 = 10_000.;
    s.clamp();
    assert_eq!(s.rect.0, s.stage.0);
    assert_eq!(s.rect.1, s.stage.1 + s.stage.3 - s.rect.3);
    // a frame larger than the stage sticks to its top left corner
    s.rect = (50., 50., 2000., 2000.);
    s.clamp();
    assert_eq!((s.rect.0, s.rect.1), (s.stage.0, s.stage.1));
}

#[test]
fn cleanup_removes_the_preview() {
    let dir = tempfile::tempdir().unwrap();
    let s = state(dir.path(), 40, 20, Kind::Banner, true);
    assert!(s.preview.exists());
    s.cleanup();
    assert!(!s.preview.exists());
    // twice does no harm
    s.cleanup();
}

struct Frame(Rc<RefCell<CropState>>);

impl Render for Frame {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(view(self.0.clone(), 400., 300., hsla(0.5, 0.5, 0.5, 1.), window, cx))
    }
}

/// The frame drawn in a window: drag moves it, a drag without the button held ends, the wheel
/// zooms.
fn drag_and_scroll(cx: &mut TestAppContext, kind: Kind) {
    cx.update(gpui_kit::init);
    let dir = tempfile::tempdir().unwrap();
    let st = Rc::new(RefCell::new(state(dir.path(), 400, 200, kind, false)));
    let st2 = st.clone();
    let (_, vcx) = cx.add_window_view(move |_, _| Frame(st2));
    settle(vcx);
    let b = bounds(vcx, "crop-stage").expect("the stage is painted");
    let scale = { let s = st.borrow().stage; (400. / s.2).min(300. / s.3) };
    let start = st.borrow().rect;
    let c = b.center();
    vcx.simulate_mouse_down(c, MouseButton::Left, Modifiers::default());
    assert!(st.borrow().drag.is_some(), "mouse down starts a drag");
    vcx.simulate_mouse_move(point(c.x + px(20.), c.y + px(10.)), MouseButton::Left, Modifiers::default());
    let moved = st.borrow().rect;
    assert!((moved.0 - (start.0 + 20. / scale)).abs() < 0.5, "{start:?} -> {moved:?}");
    assert!((moved.1 - (start.1 + 10. / scale)).abs() < 0.5 || moved.1 == st.borrow().stage.1 + st.borrow().stage.3 - moved.3, "{start:?} -> {moved:?}");
    vcx.simulate_mouse_up(point(c.x + px(20.), c.y + px(10.)), MouseButton::Left, Modifiers::default());
    assert!(st.borrow().drag.is_none(), "mouse up ends the drag");
    // a move without a drag does nothing
    vcx.simulate_mouse_move(c, None, Modifiers::default());
    assert_eq!(st.borrow().rect, moved);
    // the button was let go outside the window: the next move ends the drag
    vcx.simulate_mouse_down(c, MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_move(point(c.x + px(5.), c.y), None, Modifiers::default());
    assert!(st.borrow().drag.is_none());
    assert_eq!(st.borrow().rect, moved);
    // the wheel: up zooms out, nothing scrolled does nothing
    let w = st.borrow().rect.2;
    vcx.simulate_event(ScrollEvent { position: c, delta: ScrollDelta::Pixels(point(px(0.), px(-50.))), ..Default::default() });
    assert!(st.borrow().rect.2 > w, "scrolling up widens the frame");
    let w = st.borrow().rect.2;
    vcx.simulate_event(ScrollEvent { position: c, delta: ScrollDelta::Pixels(point(px(30.), px(0.))), ..Default::default() });
    assert_eq!(st.borrow().rect.2, w, "sideways scrolling does not zoom");
    vcx.simulate_event(ScrollEvent { position: c, delta: ScrollDelta::Pixels(point(px(0.), px(50.))), ..Default::default() });
    assert!(st.borrow().rect.2 < w, "scrolling down narrows the frame");
    settle(vcx);
}

#[gpui::test]
fn icon_frame_follows_the_mouse(cx: &mut TestAppContext) {
    drag_and_scroll(cx, Kind::Icon);
}

#[gpui::test]
fn banner_frame_follows_the_mouse(cx: &mut TestAppContext) {
    drag_and_scroll(cx, Kind::Banner);
}

/// The keyboard moves the frame too: clicked, the picture takes the keys; arrows move (with
/// Shift further), + and - zoom, other keys pass through.
#[gpui::test]
fn the_arrow_keys_move_the_frame(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let dir = tempfile::tempdir().unwrap();
    let st = Rc::new(RefCell::new(state(dir.path(), 800, 400, Kind::Icon, false)));
    let st2 = st.clone();
    let (_, vcx) = cx.add_window_view(move |_, _| Frame(st2));
    settle(vcx);
    let b = bounds(vcx, "crop-stage").expect("the picture is a control of its own");
    vcx.simulate_click(b.center(), Modifiers::default());
    settle(vcx);
    let start = st.borrow().rect;
    for (keys, moved) in [("right", true), ("left", true), ("shift-down", true), ("up", true), ("a", false)] {
        let before = st.borrow().rect;
        vcx.simulate_keystrokes(keys);
        settle(vcx);
        assert_eq!(st.borrow().rect != before, moved, "{keys}");
    }
    let w = st.borrow().rect.2;
    vcx.simulate_keystrokes("+");
    assert!(st.borrow().rect.2 < w, "+ zooms in");
    vcx.simulate_keystrokes("-");
    let _ = start;
}
