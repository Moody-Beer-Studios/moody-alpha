//! The item's own handles in the Waveform view (16a): its fades, its gain and its warp
//! markers, as in the timeline but larger. A fade's corner at the top of an end, or the dot
//! where it ends, sets its length sideways and bends it once pulled 6 points up or down; a
//! double click there cycles its shape. The gain handle, a tab at the top in the middle of
//! the item in sight with its level written in it, changes the item's gain by 0.1 dB a
//! point, the tab saying the level as it goes; a double click puts it back to 0 dB. A drag on
//! a warp marker moves it and the sound under it, snapped (`⌘`: not). With `⌘⌥` a click adds
//! one (on a transient when one is near: here they are always shown), a drag where there is
//! none adds one and drags it, a drag on one moves it, and a click on one removes it. Each is
//! the timeline's action, one undo step; the item is the one selected from the press, as on
//! its ends.

use super::EditorLayout;
use super::press::EdPress;
use super::wave::{AudioView, WaveLayout};
use crate::app::App;
use crate::gestures::{CMD, Kind, editor as places};
use eframe::egui::{Align2, CursorIcon, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use moody_model::{Fade, Item};
use serde_json::{Value, json};

/// A fade's corner at the top of each end of the item, points: larger than the timeline's
/// 14 × 12, as the Editor is the close view.
const CORNER_W: f32 = 18.0;
const CORNER_H: f32 = 16.0;
/// The dot where a fade ends: how far below the top it is drawn, its radius, and how near
/// it a press takes it.
const DOT_Y: f32 = 6.0;
const DOT_R: f32 = 4.0;
const DOT_REACH: f32 = 6.0;
/// The gain handle: a tab this big at the top, in the middle of the item in sight.
const GAIN_W: f32 = 64.0;
const GAIN_H: f32 = 16.0;
/// How near a warp marker a press takes it, points, as in the timeline.
const MARKER_REACH: f32 = 4.0;
/// What a point of drag changes on the item's gain, dB, and the range it stays in: the
/// timeline's.
const DB_PER_PT: f64 = 0.1;
const GAIN_RANGE: (f64, f64) = (-60.0, 24.0);

/// One of the item's handles in the Waveform view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaveHandle {
    FadeIn,
    FadeOut,
    Gain,
}

impl WaveHandle {
    fn place(self) -> crate::gestures::Place {
        match self {
            WaveHandle::FadeIn | WaveHandle::FadeOut => places::WAVE_FADE,
            WaveHandle::Gain => places::WAVE_GAIN,
        }
    }
}

/// Where the handles of `item` are in the waveform `notes`, drawn by `x_of`: the fades'
/// corners and dots (where each fade ends, while it has a length), and the gain tab.
pub(super) fn handles_of(notes: Rect, item: &Item, pps: f64, x_of: impl Fn(f64) -> f32) -> Handles {
    let (x0, x1) = (x_of(item.start), x_of(item.end()));
    let top = notes.top();
    let seen = |x: f32| notes.x_range().contains(x);
    // A corner only where its end is in sight and the item leaves room for both.
    let room = x1 - x0 >= 2.0 * CORNER_W + 4.0;
    let corner_in = (room && seen(x0)).then(|| Rect::from_min_size(pos2(x0, top), vec2(CORNER_W, CORNER_H)));
    let corner_out = (room && seen(x1)).then(|| Rect::from_min_size(pos2(x1 - CORNER_W, top), vec2(CORNER_W, CORNER_H)));
    let dot = |len: f64, from: f32, side: f32| {
        let x = from + side * (len * pps) as f32;
        (len > 0.0 && seen(x)).then_some(pos2(x, top + DOT_Y))
    };
    let dots = [dot(item.fade_in.len, x0, 1.0), dot(item.fade_out.len, x1, -1.0)];
    // In the middle of the part in sight, clear of the corners.
    let (a, b) = (x0.max(notes.left()), x1.min(notes.right()));
    let gain = (b - a >= GAIN_W + 2.0 * CORNER_W + 8.0)
        .then(|| Rect::from_center_size(pos2((a + b) * 0.5, top + GAIN_H * 0.5), vec2(GAIN_W, GAIN_H)));
    Handles { corners: [corner_in, corner_out], dots, gain }
}

/// The handles of the Waveform view's item: see `handles_of`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Handles {
    /// The corners of the fade in and of the fade out.
    pub corners: [Option<Rect>; 2],
    /// Where the fade in and the fade out end, while they have a length.
    pub dots: [Option<Pos2>; 2],
    pub gain: Option<Rect>,
}

impl Handles {
    /// The handle at `p`: a dot first, then a corner, then the gain tab, as in the timeline.
    pub fn at(&self, p: Pos2) -> Option<WaveHandle> {
        let fades = [WaveHandle::FadeIn, WaveHandle::FadeOut];
        let dot = (self.dots.iter().zip(fades))
            .filter_map(|(d, h)| d.map(|d| (h, d.distance(p))))
            .filter(|(_, d)| *d <= DOT_REACH)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((h, _)) = dot {
            return Some(h);
        }
        if let Some((_, h)) = self.corners.iter().zip(fades).find(|(c, _)| c.is_some_and(|c| c.contains(p))) {
            return Some(h);
        }
        self.gain.filter(|r| r.contains(p)).map(|_| WaveHandle::Gain)
    }
}

/// The arguments of a fade action: its length and, once it is bent, the bend.
fn fade_args(seconds: f64, bend: Option<f64>) -> Value {
    let mut args = json!({ "seconds": seconds });
    if let Some(bend) = bend {
        args["bend"] = json!(bend);
    }
    args
}

impl App {
    /// The Waveform view's handles, when it is shown.
    fn wave_handles(layout: &EditorLayout) -> Option<&WaveLayout> {
        layout.audio.as_ref().filter(|w| w.view == AudioView::Waveform)
    }

    /// The handle a press at `p` takes.
    pub(super) fn wave_handle_at(&self, layout: &EditorLayout, p: Pos2) -> Option<WaveHandle> {
        let w = Self::wave_handles(layout)?;
        if !layout.notes.contains(p) {
            return None;
        }
        w.handles.at(p)
    }

    /// A press on one of the item's handles; whether it took one. A second press soon after
    /// the first is a double click: the fade's next shape, or the gain back to 0 dB.
    pub(super) fn wave_handle_press(&mut self, p: Pos2, layout: &EditorLayout, item: &Item, now: f64) -> bool {
        let Some(handle) = self.wave_handle_at(layout, p) else { return false };
        self.press_on(handle.place());
        let id = item.id;
        if self.session.view().selection.items.iter().ne([&id]) {
            self.session.view_mut().selection.items = [id].into();
        }
        if self.editor.handle_click.second((id, handle), now) {
            self.does(Kind::Double);
            match handle {
                WaveHandle::Gain => self.act("item.set_gain", json!({ "db": 0.0 })),
                WaveHandle::FadeIn | WaveHandle::FadeOut => {
                    let (fade, which) = match handle {
                        WaveHandle::FadeIn => (item.fade_in, "item.set_fade_in"),
                        _ => (item.fade_out, "item.set_fade_out"),
                    };
                    match fade.len > 0.0 {
                        true => self.act(which, json!({ "seconds": fade.len, "shape": fade.shape.next().name() })),
                        false => self.message = "the fade has no length: drag its corner to make one".into(),
                    }
                }
            }
            return true;
        }
        let orig = (item.fade_in, item.fade_out, item.gain_db);
        self.editor.press = EdPress::WaveHandle { at: p, handle, orig, bent: false, moved: false };
        true
    }

    /// A handle dragged to `p`: a fade's length sideways and its bend, or the item's gain.
    pub(super) fn wave_handle_drag(&mut self, p: Pos2, layout: &EditorLayout) {
        let EdPress::WaveHandle { at, handle, orig, bent, moved, .. } = &mut self.editor.press else { return };
        let started = !*moved && (p - *at).length() >= 3.0;
        *moved |= started;
        if !*moved {
            return;
        }
        let (handle, (fade_in, fade_out, gain)) = (*handle, *orig);
        let (dt, dy) = ((p.x - at.x) as f64 / layout.pps, p.y - at.y);
        let fade = if handle == WaveHandle::FadeIn { fade_in } else { fade_out };
        let bend = crate::timeline::fade_bend(bent, dy, fade.bend);
        if started {
            self.does(Kind::Drag);
            self.editor.handle_click.forget();
        }
        match handle {
            WaveHandle::FadeIn | WaveHandle::FadeOut => {
                let (len, which, name) = match handle {
                    WaveHandle::FadeIn => ((fade_in.len + dt).max(0.0), "item.set_fade_in", "Fade in"),
                    _ => ((fade_out.len - dt).max(0.0), "item.set_fade_out", "Fade out"),
                };
                self.editor.label = Some(format!("{name} · {len:.3} s"));
                self.editor_preview(which, fade_args(len, bend));
            }
            WaveHandle::Gain => {
                let db = (gain - dy as f64 * DB_PER_PT).clamp(GAIN_RANGE.0, GAIN_RANGE.1);
                // The tab under the pointer says the level: a label beside it would cover it.
                self.editor_preview("item.adjust_gain", json!({ "db": db - gain }));
            }
        }
    }

    /// The warp marker of `item` within reach of `x`, as a time on the timeline.
    pub(super) fn wave_marker_at(&self, layout: &EditorLayout, item: &Item, x: f32) -> Option<f64> {
        let near = Self::warp_markers(item).into_iter().map(|t| (t, (layout.x_of(t) - x).abs()));
        near.filter(|(_, d)| *d <= MARKER_REACH).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(t, _)| t)
    }

    /// A `⌘⌥`-press in the waveform: on a marker it is taken hold of, and removed when let
    /// go unmoved; elsewhere in the item one is added there, on release or as the drag
    /// starts.
    pub(super) fn wave_warp_press(&mut self, p: Pos2, layout: &EditorLayout, item: &Item) {
        let marker = self.wave_marker_at(layout, item, p.x);
        self.press_on(if marker.is_some() { places::WAVE_MARKER } else { places::WAVEFORM });
        let t = layout.time_at(p.x);
        if marker.is_none() && (t <= item.start || t >= item.end()) {
            self.message = "warp markers go inside the item".into();
            return;
        }
        let id = item.id;
        self.session.view_mut().selection.items = [id].into();
        // On a transient within reach: that is where a marker is wanted.
        let from = marker.unwrap_or_else(|| {
            let reach = self.settings.num("snap_distance");
            let near =
                self.session.transients(item).unwrap_or_default().into_iter().filter(|q| (q - t).abs() * layout.pps <= reach);
            near.min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs())).unwrap_or(t)
        });
        self.editor.press = EdPress::Warp { at: p, item: id, from, marker: marker.is_some(), stretch: true, moved: false };
    }

    /// A press without `⌘⌥` on the warp marker at `t`: taken hold of, to be dragged.
    pub(super) fn wave_marker_grab(&mut self, p: Pos2, item: &Item, t: f64) {
        self.press_on(places::WAVE_MARKER);
        self.session.view_mut().selection.items = [item.id].into();
        self.editor.press = EdPress::Warp { at: p, item: item.id, from: t, marker: true, stretch: false, moved: false };
    }

    /// A warp marker dragged to `p`, snapped as an end of the item is (`⌘`, read every
    /// frame: not); one pressed for in the body is made as it starts. A plain click on one
    /// changes nothing.
    pub(super) fn wave_warp_drag(&mut self, p: Pos2, layout: &EditorLayout, snap: bool) {
        let EdPress::Warp { at, item, from, moved, stretch, .. } = &mut self.editor.press else { return };
        if !*moved && (p - *at).length() < 3.0 {
            return;
        }
        *moved = true;
        let (item, from, dt, stretch) = (*item, *from, (p.x - at.x) as f64 / layout.pps, *stretch);
        match stretch {
            // A `⌘⌥`-drag stays one when `⌘` is let go to snap it.
            true => self.does(Kind::Drag),
            false => self.does_live(Kind::Drag, CMD),
        }
        let to = self.editor_place_end(layout, from + dt, snap);
        self.editor.label = Some(format!("Marker · {}", self.editor_position(to)));
        self.editor_preview("item.move_warp_marker", json!({ "item": item.to_string(), "from": from, "to": to }));
    }

    /// Letting go of a handle or a marker that never moved.
    pub(super) fn wave_handle_release(&mut self, press: &EdPress) {
        match *press {
            EdPress::WaveHandle { moved: false, .. } => self.does(Kind::Click),
            EdPress::Warp { moved: false, marker: false, item, from, .. } => {
                self.does(Kind::Click);
                self.act("item.add_warp_marker", json!({ "item": item.to_string(), "at": from }));
            }
            EdPress::Warp { moved: false, marker: true, stretch: true, item, from, .. } => {
                self.does(Kind::Click);
                self.act("item.remove_warp_marker", json!({ "item": item.to_string(), "at": from }));
            }
            _ => {}
        }
    }

    /// What the pointer shows over the handles.
    pub(super) fn wave_handle_icon(&self, layout: &EditorLayout, p: Pos2) -> Option<CursorIcon> {
        match self.wave_handle_at(layout, p)? {
            WaveHandle::Gain => Some(CursorIcon::ResizeVertical),
            WaveHandle::FadeIn | WaveHandle::FadeOut => Some(CursorIcon::Crosshair),
        }
    }

    /// The fades over the waveform, the curve of each across its height with the dot where
    /// it ends, the corner lit under the pointer, and the gain tab with the item's level.
    pub(super) fn draw_wave_handles(
        &self,
        painter: &Painter,
        layout: &EditorLayout,
        w: &WaveLayout,
        item: &Item,
        hover: Option<Pos2>,
    ) {
        let t = &self.theme;
        let notes = layout.notes;
        let lit = match self.editor.press {
            EdPress::WaveHandle { handle, .. } => Some(handle),
            EdPress::None => hover.and_then(|p| self.wave_handle_at(layout, p)),
            _ => None,
        };
        let (x0, x1) = (layout.x_of(item.start), layout.x_of(item.end()));
        for (n, (fade, handle)) in
            [(item.fade_in, WaveHandle::FadeIn), (item.fade_out, WaveHandle::FadeOut)].into_iter().enumerate()
        {
            let on = lit == Some(handle);
            // The corner only while the pointer is in it: on the dot, the dot is what is lit.
            let in_corner = |c: &Rect| hover.is_some_and(|p| c.contains(p) && w.handles.at(p) == Some(handle));
            if let Some(corner) = w.handles.corners[n].filter(|c| on && in_corner(c)) {
                painter.rect_filled(corner, 2.0, t.lit);
            }
            if fade.len <= 0.0 {
                continue;
            }
            self.draw_fade_curve(painter, notes, fade, n == 0, (x0, x1), layout.pps, on);
            if let Some(dot) = w.handles.dots[n] {
                let ink = if on { t.accent } else { t.text.gamma_multiply(0.7) };
                painter.circle(dot, DOT_R, ink, Stroke::new(1.0, t.lane));
            }
        }
        if let Some(r) = w.handles.gain {
            let on = lit == Some(WaveHandle::Gain);
            painter.rect_filled(r, 3.0, if on { t.lit } else { t.panel });
            painter.rect_stroke(r, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
            let ink = if on || item.gain_db != 0.0 { t.text } else { t.dim };
            painter.text(r.center(), Align2::CENTER_CENTER, gain_text(item.gain_db), FontId::monospace(9.0), ink);
        }
    }

    /// A fade's curve across the waveform's height, from silence at the foot to the item's
    /// level at the top; `inward` for the fade in. Brighter while its handle is lit.
    #[allow(clippy::too_many_arguments)]
    fn draw_fade_curve(
        &self,
        painter: &Painter,
        notes: Rect,
        fade: Fade,
        inward: bool,
        (x0, x1): (f32, f32),
        pps: f64,
        on: bool,
    ) {
        let len = (fade.len * pps) as f32;
        let (from, to) = if inward { (x0, x0 + len) } else { (x1 - len, x1) };
        let (lo, hi) = (from.max(notes.left()), to.min(notes.right()));
        if hi <= lo {
            return;
        }
        let at = |x: f32| {
            let u = ((x - from) / len) as f64;
            let gain = fade.gain(if inward { u } else { 1.0 - u }) as f32;
            pos2(x, notes.bottom() - 1.0 - gain * (notes.height() - 2.0))
        };
        let mut points = vec![at(lo)];
        let mut x = lo + 3.0;
        while x < hi {
            points.push(at(x));
            x += 3.0;
        }
        points.push(at(hi));
        let ink = self.theme.text.gamma_multiply(if on { 0.9 } else { 0.55 });
        painter.add(Shape::line(points, Stroke::new(if on { 1.5 } else { 1.0 }, ink)));
    }
}

/// An item's gain as its tab says it: "0.0 dB", "+1.5 dB", "−3.0 dB".
fn gain_text(db: f64) -> String {
    let text = format!("{:.1}", db.abs());
    match text.as_str() {
        "0.0" => "0.0 dB".into(),
        _ if db < 0.0 => format!("−{text} dB"),
        _ => format!("+{text} dB"),
    }
}
