//! Stepped controller lanes and program lanes in the timeline (I-6): drawn as blocks, one
//! from each change of value to the next, named as the track's device map names the value
//! ("Clean", "Crunch", "Lead"; "12 · Big Lead"), rather than as a line. Continuous ones are
//! curves, as every automation lane is (`auto.rs`), and all are edited with its gestures.

use super::auto::AutoRowLayout;
use super::draw::Paint;
use crate::app::App;
use eframe::egui::{Color32, FontId, Rect, Stroke, pos2};
use moody_model::AutoLane;

/// Whether `lane` is drawn as blocks: a controller that holds its values.
pub(super) fn blocks(lane: &AutoLane) -> bool {
    lane.target.control().is_some() && lane.stepped()
}

/// The stretches a stepped lane holds one value over: where each begins, and the value.
pub(crate) fn stretches(lane: &AutoLane) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::new();
    let Some(first) = lane.points.first() else { return out };
    out.push((0.0, first.v));
    for (n, p) in lane.points.iter().enumerate() {
        // Of points at one time, the last holds.
        if lane.points.get(n + 1).is_some_and(|q| q.t <= p.t) {
            continue;
        }
        let v = lane.value_at(p.t).unwrap_or(p.v);
        match out.last_mut() {
            Some(last) if last.1 == v => {}
            Some(last) if last.0 >= p.t => *last = (p.t, v),
            _ => out.push((p.t, v)),
        }
    }
    out
}

impl App {
    /// The blocks of a stepped controller lane in `row`, each with its value's name.
    pub(super) fn draw_controller_blocks(&self, d: &Paint, row: &AutoRowLayout, lane: &AutoLane, colour: Color32) {
        let clip = &d.lane_clip;
        let (left, right) = (row.rect.left().max(clip.clip_rect().left()), row.rect.right().min(clip.clip_rect().right()));
        let stretches = stretches(lane);
        let font = FontId::proportional(11.0);
        let (top, bottom) = (row.rect.top() + 2.0, row.rect.bottom() - 1.0);
        for (n, (start, v)) in stretches.iter().enumerate() {
            let x0 = self.x_of(row.rect, *start);
            let x1 = stretches.get(n + 1).map_or(right, |(next, _)| self.x_of(row.rect, *next));
            if x1 < left || x0 > right {
                continue;
            }
            let block = Rect::from_min_max(pos2(x0.max(left), top), pos2(x1.min(right), bottom));
            // Quieter for the lower values, so that neighbours differ.
            let fill = colour.gamma_multiply(0.18 + 0.22 * lane.position(*v) as f32);
            clip.rect_filled(block, 2.0, fill);
            clip.line_segment([pos2(x0, top), pos2(x0, bottom)], Stroke::new(1.5, colour));
            let text = self.auto_text(lane, *v);
            let galley = clip.layout_no_wrap(text, font.clone(), self.theme.text);
            // The name stays in sight while its block runs on past the left edge, clear of
            // the point that begins it.
            let at = pos2(x0.max(left) + 9.0, block.center().y - galley.size().y / 2.0);
            let room = Rect::from_min_max(pos2(block.left() + 3.0, top), pos2(block.right() - 3.0, bottom));
            if room.width() > 8.0 {
                clip.with_clip_rect(room.intersect(clip.clip_rect())).galley(at, galley, self.theme.text);
            }
        }
    }
}
