//! The pan knob (the design page, sections `headers` and `mouse`; a header's as Track
//! Headers Compared `#try` draws it): a ring open at the foot, lit from the top to where
//! the track stands, so hard left and hard right read at a glance. On a mixer strip its
//! position stands beside it in the strip's words (C, L30, R100); a header's is the ring
//! alone, in the text's colour, on line 1 between R and the level.
//!
//! As built, in a track's header (`timeline/header.rs` `draw_pan`) and on a mixer strip
//! (`mixer/draw.rs`): each layout gives it `Knob::width`, and a drag turns it with
//! `dragged`: up or right turns it right, ⇧ finer, a double click centres it.

use super::state::State;
use crate::theme::Theme;
use eframe::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2, vec2};

/// Where the knob is drawn: its ring's box, its height with the ground, and the gap before
/// its text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Knob {
    /// On a track's header, on line 1.
    Header,
    /// On a mixer strip.
    Strip,
}

/// How far the ring turns each way from the top, in degrees.
const TURN: f32 = 135.0;
/// The ring's stroke in its box.
const STROKE: f32 = 2.0;
const HEADER_STROKE: f32 = 1.6;
/// A header's pointer is heavier than its ring, so that where it stands is read first.
const HEADER_POINTER: f32 = 2.0;
/// The text's size and its room, wide enough for "R100" in mono.
pub(crate) const TEXT_FONT: f32 = 9.5;
pub(crate) const TEXT_W: f32 = 22.0;
pub(crate) const KNOB_R: f32 = 4.0;
/// How far a drag goes from hard left to hard right, in points, as the header's pan.
pub(crate) const TRAVEL: f32 = 52.0;

impl Knob {
    /// The ring's box, its side in points.
    pub(crate) const fn ring(self) -> f32 {
        18.0
    }

    pub(crate) const fn height(self) -> f32 {
        match self {
            Knob::Header => 18.0,
            Knob::Strip => 22.0,
        }
    }

    /// The box the ring is drawn in on its page, the ring's radius in it, the pointer's
    /// ends from the centre, and the stroke: a header's is the mock's, a little lighter.
    const fn drawing(self) -> (f32, f32, (f32, f32), f32) {
        match self {
            Knob::Header => (16.0, 6.0, (2.0, 5.5), HEADER_STROKE),
            Knob::Strip => (17.0, 7.0, (2.5, 6.5), STROKE),
        }
    }

    const fn gap(self) -> f32 {
        match self {
            Knob::Header => 2.0,
            Knob::Strip => 3.0,
        }
    }

    /// The knob's width: a strip's with its text, a header's the ring alone.
    pub(crate) const fn width(self) -> f32 {
        match self {
            Knob::Header => self.ring(),
            Knob::Strip => 1.0 + self.ring() + self.gap() + TEXT_W + 1.0,
        }
    }
}

/// The point on a circle of `r` around `c` at `deg` from the top, clockwise.
fn at(c: Pos2, r: f32, deg: f32) -> Pos2 {
    let a = deg.to_radians();
    c + vec2(r * a.sin(), -r * a.cos())
}

/// The arc of `r` around `c` from `from` to `to` degrees.
fn arc(c: Pos2, r: f32, from: f32, to: f32) -> Vec<Pos2> {
    let steps = ((to - from).abs() / 9.0).ceil().max(1.0) as usize;
    (0..=steps).map(|n| at(c, r, from + (to - from) * n as f32 / steps as f32)).collect()
}

/// The position in the strip's words: C, L30, R100.
pub(crate) fn pan_text(pan: f32) -> String {
    crate::mixer::pan_text(pan as f64)
}

/// The pan knob in `rect`, at `pan` from -1 (hard left) to 1. A strip's has its position
/// beside it when `rect` is `knob.width()` wide and lifts under the pointer; `quiet` is a
/// row that says nothing unusual, where a strip's knob at the centre is faint. A header's
/// is the ring alone, always in the text's colour: it is small, and must be found.
pub(crate) fn pan(painter: &Painter, t: &Theme, rect: Rect, knob: Knob, pan: f32, state: State, quiet: bool) {
    let header = knob == Knob::Header;
    let lifted = matches!(state, State::Hover | State::Press);
    if lifted && !header {
        painter.rect_filled(rect, KNOB_R, t.button_hover);
    }
    let fade = |c: Color32| if state == State::NotNow { c.gamma_multiply(super::state::NOT_NOW) } else { c };
    let centred = (pan * 100.0).round() == 0.0;
    let ink = fade(match (centred, quiet, lifted) {
        _ if header => t.text,
        (_, _, true) | (false, _, _) => t.text,
        (true, true, false) => t.faint,
        (true, false, false) => t.dim,
    });
    let side = knob.ring();
    let (on, ring, pointer, width) = knob.drawing();
    let scale = side / on;
    let c = if header { rect.center() } else { pos2(rect.left() + 1.0 + side * 0.5, rect.center().y) };
    // A header's ring is the faint colour whole, as the refined header draws it.
    let track = fade(if header { t.faint } else { t.faint.gamma_multiply(0.55) });
    painter.add(Shape::line(arc(c, ring * scale, -TURN, TURN), Stroke::new(width * scale, track)));
    let a = pan.clamp(-1.0, 1.0) * TURN;
    if !centred {
        painter.add(Shape::line(arc(c, ring * scale, 0.0, a), Stroke::new(width * scale, ink)));
    }
    let stroke = Stroke::new(if header { HEADER_POINTER } else { 1.6 } * scale, ink);
    painter.line_segment([at(c, pointer.0 * scale, a), at(c, pointer.1 * scale, a)], stroke);
    // Round ends, as the design page draws them.
    for p in [at(c, ring * scale, -TURN), at(c, ring * scale, TURN)] {
        painter.circle_filled(p, width * scale * 0.5, track);
    }
    // Its position beside it, where `rect` has room for it.
    if header || rect.width() + 0.5 < knob.width() {
        return;
    }
    let x = c.x + side * 0.5 + knob.gap();
    painter.text(pos2(x, rect.center().y), Align2::LEFT_CENTER, pan_text(pan), FontId::monospace(TEXT_FONT), ink);
}

/// Where a drag that began at `orig` has turned the knob, `moved` from its press (what ⇧
/// made of it, `crate::finer`): up or right turns it right.
pub(crate) fn dragged(orig: f64, moved: Vec2) -> f64 {
    let along = moved.x - moved.y;
    (orig + (along / TRAVEL * 2.0) as f64).clamp(-1.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_up_or_right_turns_the_knob_right() {
        assert_eq!(dragged(0.0, vec2(TRAVEL * 0.5, 0.0)), 1.0);
        assert_eq!(dragged(0.0, vec2(0.0, -TRAVEL * 0.5)), 1.0);
        assert_eq!(dragged(0.0, vec2(-TRAVEL * 0.25, 0.0)), -0.5);
        assert_eq!(dragged(0.9, vec2(TRAVEL, 0.0)), 1.0);
    }

    #[test]
    fn the_ring_is_open_at_the_foot_and_the_pointer_stands_at_the_top_when_centred() {
        let c = pos2(10.0, 10.0);
        for knob in [Knob::Header, Knob::Strip] {
            let (_, r, pointer, _) = knob.drawing();
            let ring = arc(c, r, -TURN, TURN);
            // Every point of the ring is above the foot's gap.
            let gap = at(c, r, 180.0);
            assert!(ring.iter().all(|p| (*p - gap).length() > 4.0), "{ring:?}");
            assert!((at(c, pointer.1, 0.0) - pos2(10.0, 10.0 - pointer.1)).length() < 1e-4);
        }
        assert_eq!(pan_text(-0.3), "L30");
        assert_eq!(pan_text(0.0), "C");
    }
}
