//! The pad (the design page, section `follow`): a square that a drum part's sections are
//! placed on, few hits to many across and light to hard up, a dot for each section in its
//! colour, the chosen one larger and ringed, and a dashed line joining them in the song's
//! order. It maps a value to a place and back, so the zone's drag and the drawing agree.

use super::state::State;
use crate::theme::Theme;
use eframe::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, epaint::TextShape, pos2};

/// The pad's corner; how far its words sit from its edges.
const R: f32 = 6.0;
const WORDS_FONT: f32 = 9.5;
const WORDS_GAP: f32 = 5.0;
/// A dot's radius, the chosen one's and its ring's; the gap before its name.
pub(crate) const DOT_R: f32 = 5.0;
pub(crate) const CHOSEN_R: f32 = 7.5;
const RING_R: f32 = 10.0;
const NAME_GAP: f32 = 13.0;
const NAME_FONT: f32 = 10.0;
/// How near a press must be to a dot to take it.
pub(crate) const REACH: f32 = 12.0;
/// The room a pad of side `n` takes beside it for its words: at its left and under it.
pub(crate) const WORDS_ROOM: f32 = 16.0;

/// Where `(x, y)` (each 0 to 1) is on the pad `rect`.
pub(crate) fn place(rect: Rect, x: f64, y: f64) -> Pos2 {
    pos2(rect.left() + rect.width() * x as f32, rect.bottom() - rect.height() * y as f32)
}

/// The value at `p` on the pad `rect`, each kept to 0 to 1.
pub(crate) fn value_at(rect: Rect, p: Pos2) -> (f64, f64) {
    let x = ((p.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
    let y = ((rect.bottom() - p.y) / rect.height().max(1.0)).clamp(0.0, 1.0);
    (x as f64, y as f64)
}

/// The pad in `rect`: its ground, a 4 × 4 grid, and its words at its edges (under it and at
/// its left, `WORDS_ROOM` outside it).
pub(crate) fn pad(painter: &Painter, t: &Theme, rect: Rect, state: State) {
    painter.rect_filled(rect, R, t.lane);
    if matches!(state, State::Hover | State::Press) {
        painter.rect_stroke(rect, R, Stroke::new(1.0, t.line), StrokeKind::Inside);
    }
    let stroke = Stroke::new(1.0, t.line);
    for n in 1..4 {
        let f = n as f32 / 4.0;
        let x = (rect.left() + rect.width() * f).round() + 0.5;
        let y = (rect.top() + rect.height() * f).round() + 0.5;
        painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], stroke);
        painter.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], stroke);
    }
    let font = FontId::proportional(WORDS_FONT);
    let under = rect.bottom() + WORDS_GAP;
    painter.text(pos2(rect.left(), under), Align2::LEFT_TOP, "Few hits", font.clone(), t.faint);
    painter.text(pos2(rect.right(), under), Align2::RIGHT_TOP, "Many", font.clone(), t.faint);
    // Up the left edge, read from below.
    let x = rect.left() - WORDS_GAP;
    let light = painter.layout_no_wrap("Light".into(), font.clone(), t.faint);
    let hard = painter.layout_no_wrap("Hard".into(), font, t.faint);
    let up = -std::f32::consts::FRAC_PI_2;
    painter.add(Shape::Text(TextShape::new(pos2(x - light.size().y, rect.bottom()), light, t.faint).with_angle(up)));
    let at = pos2(x - hard.size().y, rect.top() + hard.size().x);
    painter.add(Shape::Text(TextShape::new(at, hard, t.faint).with_angle(up)));
}

/// The dashed line joining the dots at `points`, in the song's order.
pub(crate) fn path(painter: &Painter, t: &Theme, points: &[Pos2]) {
    let stroke = Stroke::new(1.0, t.dim.gamma_multiply(0.6));
    for pair in points.windows(2) {
        painter.extend(Shape::dashed_line(pair, stroke, 2.0, 3.0));
    }
}

/// A section's dot at `c` in `colour`, named `name` beside it (at its left when it would
/// leave `within`): larger and ringed when `chosen`, ringed in the line's colour under the
/// pointer.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dot(painter: &Painter, t: &Theme, c: Pos2, colour: Color32, name: &str, chosen: bool, state: State, within: Rect) {
    let r = if chosen { CHOSEN_R } else { DOT_R };
    painter.circle_filled(c, r, if chosen { colour } else { colour.gamma_multiply(0.75) });
    if chosen {
        painter.circle_stroke(c, RING_R, Stroke::new(1.5, t.text));
    } else if matches!(state, State::Hover | State::Press) {
        painter.circle_stroke(c, RING_R, Stroke::new(1.0, t.dim));
    }
    let font = FontId::proportional(NAME_FONT);
    let ink = if chosen { t.text } else { t.dim };
    let wide = painter.layout_no_wrap(name.into(), font.clone(), ink).size().x;
    if c.x + NAME_GAP + wide > within.right() {
        painter.text(pos2(c.x - NAME_GAP, c.y), Align2::RIGHT_CENTER, name, font, ink);
    } else {
        painter.text(pos2(c.x + NAME_GAP, c.y), Align2::LEFT_CENTER, name, font, ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_maps_to_a_place_and_back() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), eframe::egui::vec2(200.0, 200.0));
        let p = place(rect, 0.25, 0.75);
        assert_eq!(p, pos2(60.0, 70.0));
        assert_eq!(value_at(rect, p), (0.25, 0.75));
        assert_eq!(value_at(rect, pos2(-50.0, 500.0)), (0.0, 0.0));
    }
}
