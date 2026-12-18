//! Drawing fades and crossfades over what they belong to.

use super::XZone;
use super::zones::{FADES_MIN_H, FADES_MIN_W, HANDLE_R};
use crate::app::App;
use eframe::egui::{self, Pos2, Rect, Shape, Stroke, pos2};
use moody_model::Fade;

pub(crate) fn curve(fade: &Fade, x: f64) -> f32 {
    fade.gain(x) as f32
}

impl App {
    /// The fades of an item drawn in `r`, each only while the pointer (`hover`) is
    /// over the stretch it covers, to keep the lanes quiet: a thin curve of the shape over
    /// the fade's length. Where `lit` says the pointer is on the handle of the fade in or of
    /// the fade out, or holds it, that handle too: at the top where the fade ends, which is
    /// what a drag there sets.
    pub(super) fn draw_fades(
        &self,
        painter: &egui::Painter,
        r: Rect,
        fades: [Fade; 2],
        lit: [bool; 2],
        hover: Option<Pos2>,
        visible: (f32, f32),
    ) {
        let shown = self.fades_shown(r, fades, lit, hover);
        self.draw_fade_curves(painter, r, fades, shown, lit, visible, 0.7);
    }

    /// Which of the fades of what is drawn in `r` show: those whose stretch the pointer is
    /// over, a little past where it ends so that the handle there does not flicker, and
    /// those `lit`.
    pub(crate) fn fades_shown(&self, r: Rect, fades: [Fade; 2], lit: [bool; 2], hover: Option<Pos2>) -> [bool; 2] {
        [0, 1].map(|n| {
            let len = (fades[n].len * self.pps) as f32;
            let (from, to) = if n == 0 { (r.left(), r.left() + len) } else { (r.right() - len, r.right()) };
            len > 0.0
                && (lit[n]
                    || hover
                        .is_some_and(|p| p.y >= r.top() && p.y <= r.bottom() && p.x >= from - HANDLE_R && p.x <= to + HANDLE_R))
        })
    }

    /// The curves of the `shown` fades drawn in `r`, at `strength` of the text colour, and
    /// the handle of a `lit` one.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_fade_curves(
        &self,
        painter: &egui::Painter,
        r: Rect,
        fades: [Fade; 2],
        shown: [bool; 2],
        lit: [bool; 2],
        visible: (f32, f32),
        strength: f32,
    ) {
        let ink = self.theme.text.gamma_multiply(strength);
        for (n, fade) in fades.into_iter().enumerate() {
            let inward = n == 0;
            let len = (fade.len * self.pps) as f32;
            if len <= 0.0 || !shown[n] {
                continue;
            }
            let (from, to) = if inward { (r.left(), r.left() + len) } else { (r.right() - len, r.right()) };
            let (lo, hi) = (from.max(visible.0), to.min(visible.1));
            let at = |x: f32| {
                let u = ((x - from) / len) as f64;
                let gain = fade.gain(if inward { u } else { 1.0 - u }) as f32;
                pos2(x, r.bottom() - 1.0 - gain * (r.height() - 2.0))
            };
            if hi > lo {
                let mut points = vec![at(lo)];
                let mut x = lo + 4.0;
                while x < hi {
                    points.push(at(x));
                    x += 4.0;
                }
                points.push(at(hi));
                painter.add(Shape::line(points, Stroke::new(1.0, ink)));
            }
            let handle = pos2(if inward { to } else { from }, r.top() + 3.5);
            if handle.x >= visible.0 && handle.x <= visible.1 && r.height() >= FADES_MIN_H && r.width() >= FADES_MIN_W && lit[n] {
                painter.circle_filled(handle, 4.5, self.theme.accent);
            }
        }
    }

    /// A crossfade drawn on top of both items: a tinted region over the overlap, with
    /// the two fade curves crossing in it (`out` of the earlier item, `into` of the later),
    /// and handles at its edges. `hot` while the pointer is on it or holds it, `zone` being
    /// the edge it is on.
    pub(super) fn draw_crossfade(
        &self,
        clip: &egui::Painter,
        [out, into]: [Fade; 2],
        (x0, x1): (f32, f32),
        (y0, y1): (f32, f32),
        hot: bool,
        zone: Option<XZone>,
    ) {
        let x1 = x1.max(x0 + 2.0);
        // Faint until the pointer is on it, like the fades of items.
        let ink = self.theme.crossfade.gamma_multiply(if hot { 1.0 } else { 0.45 });
        let fill = self.theme.crossfade.gamma_multiply(if hot { 0.34 } else { 0.10 });
        clip.rect_filled(Rect::from_min_max(pos2(x0, y0), pos2(x1, y1)), 0.0, fill);
        if x1 - x0 >= 6.0 {
            let steps = (((x1 - x0) / 4.0) as usize).clamp(8, 48);
            let curve_points = |shape: &Fade, falling: bool| -> Vec<Pos2> {
                (0..=steps)
                    .map(|n| {
                        let u = n as f64 / steps as f64;
                        let level = curve(shape, if falling { 1.0 - u } else { u });
                        pos2(x0 + (x1 - x0) * u as f32, y1 - (y1 - y0 - 2.0) * level)
                    })
                    .collect()
            };
            for points in [curve_points(&out, true), curve_points(&into, false)] {
                clip.add(Shape::line(points, Stroke::new(if hot { 1.5 } else { 1.0 }, ink)));
            }
        }
        for (edge, lit) in [(x0, zone == Some(XZone::EdgeL)), (x1, zone == Some(XZone::EdgeR))] {
            let stroke = Stroke::new(if lit { 2.5 } else { 1.0 }, if lit { self.theme.accent } else { ink });
            clip.line_segment([pos2(edge, y0), pos2(edge, y1)], stroke);
        }
    }
}
