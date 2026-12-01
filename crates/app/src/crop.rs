//! Interactive crop frame with a fixed aspect: drag to move, scroll (or the zoom buttons) to resize.
//!
//! The frame may be larger than the image ("fit"): the area outside the image stays transparent,
//! so logos/SVGs can be scaled down to fit completely instead of being cut off.
use crate::profile_images::Kind;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use image::{DynamicImage, GenericImageView};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

/// How much larger than the "whole image fits" frame the frame may get (adds transparent padding).
const STAGE_PAD: f32 = 1.6;

pub struct CropState {
    pub img: Arc<DynamicImage>,
    /// Downscaled copy shown in the dialog (temp file, removed by [`CropState::cleanup`]).
    pub preview: PathBuf,
    pub kind: Kind,
    /// Crop rectangle in source pixels: x, y, w, h (may extend beyond the image).
    pub rect: (f32, f32, f32, f32),
    /// Area the frame may move in (image coordinates; centred on the image).
    stage: (f32, f32, f32, f32),
    drag: Option<(Point<Pixels>, (f32, f32))>,
}

impl CropState {
    /// `fit`: start with the whole image visible (used for SVG logos) instead of filling the frame.
    pub fn new(img: DynamicImage, preview: PathBuf, kind: Kind, fit: bool) -> Self {
        let rect = if fit { crate::profile_images::contain_rect(&img, kind) } else { crate::profile_images::default_rect(&img, kind) };
        let (x, y, w, h) = crate::profile_images::contain_rect(&img, kind);
        let (sw, sh) = (w * STAGE_PAD, h * STAGE_PAD);
        let stage = (x - (sw - w) / 2., y - (sh - h) / 2., sw, sh);
        Self { img: Arc::new(img), preview, kind, rect, stage, drag: None }
    }

    fn size(&self) -> (f32, f32) {
        let (w, h) = self.img.dimensions();
        (w as f32, h as f32)
    }

    fn clamp(&mut self) {
        let (sx, sy, sw, sh) = self.stage;
        let (x, y, w, h) = self.rect;
        self.rect = (x.clamp(sx, sx + (sw - w).max(0.)), y.clamp(sy, sy + (sh - h).max(0.)), w, h);
    }

    /// Scale the frame around its centre (factor < 1 zooms in).
    pub fn zoom(&mut self, factor: f32) {
        let a = self.kind.aspect();
        let max_w = self.stage.2;
        let min_w = (crate::profile_images::default_rect(&self.img, self.kind).2 * 0.08).max(16.);
        let (x, y, w, h) = self.rect;
        let nw = (w * factor).clamp(min_w, max_w);
        let nh = nw / a;
        self.rect = (x + (w - nw) / 2., y + (h - nh) / 2., nw, nh);
        self.clamp();
    }

    /// Whole image visible, transparent bars where the aspect differs.
    pub fn fit(&mut self) {
        self.rect = crate::profile_images::contain_rect(&self.img, self.kind);
    }

    /// Frame filled completely by the image (edges cut off).
    pub fn fill(&mut self) {
        self.rect = crate::profile_images::default_rect(&self.img, self.kind);
    }

    /// Move the frame by a fraction of its own size (the arrow keys).
    pub fn nudge(&mut self, dx: f32, dy: f32) {
        self.rect.0 += dx * self.rect.2;
        self.rect.1 += dy * self.rect.3;
        self.clamp();
    }

    pub fn cleanup(&self) {
        let _ = std::fs::remove_file(&self.preview);
    }
}

/// The crop view, fitted into `max_w` × `max_h`. The frame moves with the mouse, and with the
/// arrow keys (+ and − zoom) once the picture has the keyboard.
pub fn view(state: Rc<RefCell<CropState>>, max_w: f32, max_h: f32, accent: Hsla, window: &mut Window, cx: &mut App) -> Div {
    let focus = window.use_keyed_state("crop-stage-focus", cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let keys = state.clone();
    let focus2 = focus.clone();
    let s = state.borrow();
    let (iw, ih) = s.size();
    let (sx, sy, sw, sh) = s.stage;
    let scale = (max_w / sw).min(max_h / sh);
    let (dw, dh) = (sw * scale, sh * scale);
    let (x, y, w, h) = s.rect;
    // everything below in view pixels, relative to the stage
    let (fx, fy, fw, fh) = ((x - sx) * scale, (y - sy) * scale, w * scale, h * scale);
    let (ix, iy, idw, idh) = (-sx * scale, -sy * scale, iw * scale, ih * scale);
    let preview = s.preview.clone();
    let round_icon = s.kind == Kind::Icon;
    drop(s);
    let shade = hsla(0., 0., 0., 0.62);
    let (s2, s3, s4) = (state.clone(), state.clone(), state);
    div()
        .flex()
        .justify_center()
        .child(
            div()
                .id("crop-stage")
                .track_focus(&focus)
                .role(Role::Image)
                .aria_label(crate::i18n::tr("Picture section: drag it or move it with the arrow keys, + and - zoom"))
                .relative()
                .w(px(dw))
                .h(px(dh))
                .overflow_hidden()
                .rounded(px(8.))
                .cursor_move()
                .focus(|s| s.border_2().border_color(accent))
                .on_key_down(move |ev, window, cx| {
                    let step = if ev.keystroke.modifiers.shift { 0.25 } else { 0.05 };
                    let mut st = keys.borrow_mut();
                    match ev.keystroke.key.as_str() {
                        "left" => st.nudge(-step, 0.),
                        "right" => st.nudge(step, 0.),
                        "up" => st.nudge(0., -step),
                        "down" => st.nudge(0., step),
                        "+" | "=" => st.zoom(1. / 1.15),
                        "-" => st.zoom(1.15),
                        _ => return,
                    }
                    cx.stop_propagation();
                    window.refresh();
                })
                // checkerboard-ish backdrop so transparent padding is recognisable
                .bg(hsla(0., 0., 0.22, 1.))
                .child(div().absolute().left(px(ix)).top(px(iy)).w(px(idw)).h(px(idh)).child(img(preview).size_full()))
                // darken everything outside the frame
                .child(div().absolute().left_0().top_0().w_full().h(px(fy)).bg(shade))
                .child(div().absolute().left_0().top(px(fy + fh)).w_full().bottom_0().bg(shade))
                .child(div().absolute().left_0().top(px(fy)).w(px(fx)).h(px(fh)).bg(shade))
                .child(div().absolute().left(px(fx + fw)).top(px(fy)).right_0().h(px(fh)).bg(shade))
                .child(
                    div()
                        .absolute()
                        .left(px(fx))
                        .top(px(fy))
                        .w(px(fw))
                        .h(px(fh))
                        .border_2()
                        .border_color(accent)
                        .when(round_icon, |d| d.rounded(px(fw * 0.12))),
                )
                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                    window.focus(&focus2, cx);
                    let mut st = s2.borrow_mut();
                    st.drag = Some((ev.position, (st.rect.0, st.rect.1)));
                    window.refresh();
                })
                .on_mouse_move(move |ev, window, _| {
                    let mut st = s3.borrow_mut();
                    let Some((start, (ox, oy))) = st.drag else { return };
                    if ev.pressed_button != Some(MouseButton::Left) {
                        st.drag = None;
                        return;
                    }
                    st.rect.0 = ox + f32::from(ev.position.x - start.x) / scale;
                    st.rect.1 = oy + f32::from(ev.position.y - start.y) / scale;
                    st.clamp();
                    window.refresh();
                })
                .on_mouse_up(MouseButton::Left, {
                    let st = s4.clone();
                    move |_, _, _| st.borrow_mut().drag = None
                })
                .on_scroll(move |ev, window, _| {
                    let dy = f32::from(ev.delta.pixel_delta(px(20.)).y);
                    if dy != 0. {
                        s4.borrow_mut().zoom((1. - dy * 0.002).clamp(0.5, 1.5));
                        window.refresh();
                    }
                })
                // found by its role and label in UI tests, like the controls
                .test_support(),
        )
}

#[cfg(test)]
#[path = "tests/crop.rs"]
mod tests;
