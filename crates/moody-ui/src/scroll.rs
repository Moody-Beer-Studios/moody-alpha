//! Scrolling in the lower zone and the windows over it (DESIGN §3). Every panel lays out
//! inside the rect it is given, and a list that does not fit scrolls under the wheel or a
//! trackpad by points, as far as the fingers move it: a line at an edge is cut by it, and
//! what is out of sight cannot be clicked. One way for every panel, so that they all feel
//! the same.

use crate::theme::Theme;
use eframe::egui::{self, Painter, Rect, Vec2, pos2};

/// Which way a view scrolls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Across,
    Down,
}

fn views_id() -> egui::Id {
    egui::Id::unique("moody-scrolled-views")
}

/// Forgets the views of the frame before, at the start of a frame.
pub(crate) fn new_frame(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp::<Vec<(Rect, Axis)>>(views_id(), Vec::new()));
}

/// `painter` clipped to `rect`, a view that scrolls along `axis`. The views of the frame
/// are kept, so that a test can tell a line cut by scrolling from one cut by a panel too
/// small for it.
pub(crate) fn view(painter: &Painter, rect: Rect, axis: Axis) -> Painter {
    let clipped = painter.with_clip_rect(rect);
    let clip = clipped.clip_rect();
    painter.ctx().data_mut(|d| d.get_temp_mut_or_default::<Vec<(Rect, Axis)>>(views_id()).push((clip, axis)));
    clipped
}

/// The views that scrolled lists were drawn in during the last frame, clipped as drawn.
pub fn scrolled_views(ctx: &egui::Context) -> Vec<(Rect, Axis)> {
    ctx.data(|d| d.get_temp::<Vec<(Rect, Axis)>>(views_id())).unwrap_or_default()
}

/// What the wheel and the trackpad moved in `events`, in points, as egui gives it: positive
/// is towards the top or the left of what scrolls.
pub(crate) fn wheel(events: &[egui::Event]) -> Vec2 {
    let mut sum = Vec2::ZERO;
    for event in events {
        if let egui::Event::MouseWheel { unit, delta, .. } = event {
            sum += match unit {
                egui::MouseWheelUnit::Point => *delta,
                egui::MouseWheelUnit::Line => *delta * 40.0,
                egui::MouseWheelUnit::Page => *delta * 400.0,
            };
        }
    }
    sum
}

/// Lines (or strips) along one axis, each a span from where it starts to where it ends,
/// counted from the start of what scrolls; `total` is where the last one's room ends.
pub(crate) struct Spans {
    pub spans: Vec<(f32, f32)>,
    pub total: f32,
}

impl Spans {
    /// Lines of `sizes` one after the other from `lead`, with `gap` between them and
    /// `lead` after the last as well.
    pub fn stacked(sizes: impl IntoIterator<Item = f32>, lead: f32, gap: f32) -> Self {
        let mut spans = Vec::new();
        let mut at = lead;
        for size in sizes {
            spans.push((at, at + size));
            at += size + gap;
        }
        let total = spans.last().map_or(0.0, |s| s.1) + lead;
        Spans { spans, total }
    }

    /// How far it can scroll in a view `room` long.
    pub fn most(&self, room: f32) -> f32 {
        (self.total - room).max(0.0)
    }

    /// Where it is drawn from when scrolled by `scroll` in a view `room` long: no further
    /// than the last line's end at the view's end.
    pub fn offset(&self, room: f32, scroll: f32) -> f32 {
        scroll.clamp(0.0, self.most(room))
    }

    /// Where each line is in a view `room` long scrolled by `scroll`, counted from the
    /// view's start; None for one wholly out of sight. One at an edge is cut by it.
    pub fn place(&self, room: f32, scroll: f32) -> Vec<Option<f32>> {
        let offset = self.offset(room, scroll);
        self.spans
            .iter()
            .map(|(start, end)| (*end > offset + 0.01 && *start < offset + room - 0.01).then_some(start - offset))
            .collect()
    }

    /// The scroll nearest to `scroll` at which the stretch from `start` to `end` is wholly
    /// in sight, or starts the view when it is longer than `room`.
    pub fn reveal(&self, room: f32, scroll: f32, start: f32, end: f32) -> f32 {
        let scroll = self.offset(room, scroll);
        let scroll = if end > scroll + room { end - room } else { scroll };
        self.offset(room, scroll.min(start))
    }
}

/// The thin bar that says how far a list is scrolled, as the mixer's strips have it: along
/// `track`, upright when it is taller than wide.
pub(crate) fn draw_bar(painter: &Painter, t: &Theme, track: Rect, room: f32, total: f32, scroll: f32) {
    if total <= room + 0.5 || total <= 0.0 {
        return;
    }
    let scroll = scroll.clamp(0.0, total - room);
    let (from, part) = (scroll / total, room / total);
    let thumb = if track.height() > track.width() {
        let y = track.top() + track.height() * from;
        Rect::from_min_max(pos2(track.left(), y), pos2(track.right(), y + track.height() * part))
    } else {
        let x = track.left() + track.width() * from;
        Rect::from_min_max(pos2(x, track.top()), pos2(x + track.width() * part, track.bottom()))
    };
    painter.rect_filled(track, 1.0, t.meter_back);
    painter.rect_filled(thumb, 1.0, t.faint);
}

/// A line of text in `font`, cut to `width` with "…" when it is longer: never clipped
/// mid-glyph by an edge.
pub(crate) fn fitted(
    painter: &Painter,
    text: impl Into<String>,
    font: egui::FontId,
    ink: egui::Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
    painter.layout_job(job)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scrolled_list_moves_by_points_and_cuts_the_lines_at_its_edges() {
        let lines = Spans::stacked([20.0; 10], 0.0, 0.0);
        assert_eq!(lines.most(50.0), 150.0);
        // Two whole lines and half of the third fit in 50.
        let shown: Vec<Option<f32>> = lines.place(50.0, 0.0);
        assert_eq!(shown[..4], [Some(0.0), Some(20.0), Some(40.0), None]);
        // Scrolled 25, the second line is cut at the top, the fourth at the foot.
        let shown = lines.place(50.0, 25.0);
        assert_eq!(shown[..5], [None, Some(-5.0), Some(15.0), Some(35.0), None]);
        // As far as it goes, the last line is whole at the foot.
        let end = lines.place(50.0, 1000.0);
        assert_eq!(end[9], Some(30.0));
        assert_eq!(end[7], Some(-10.0), "cut at the top");
        assert_eq!(end[6], None);
        // Revealing a line moves the least: down to show it at the foot, up at the top.
        assert_eq!(lines.reveal(50.0, 0.0, 80.0, 100.0), 50.0);
        assert_eq!(lines.reveal(50.0, 60.0, 20.0, 40.0), 20.0);
        assert_eq!(lines.reveal(50.0, 25.0, 40.0, 60.0), 25.0, "already in sight");
    }
}
