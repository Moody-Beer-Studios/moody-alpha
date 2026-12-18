//! A comment's pin (the design page's section `comments`; the mock's `cmBubble`): a bubble
//! in the accent, 15 by 11 points with a tail at its lower left. It holds how many
//! messages the conversation has, or two short lines when it has one. A red dot says
//! somebody else wrote since it was last opened; a ring that it is the one open. A
//! resolved one, drawn while it is open, is pale.

use super::State;
use crate::theme::Theme;
use eframe::egui::{Align2, FontId, Painter, Rect, Shape, Stroke, StrokeKind, pos2, vec2};

/// The bubble, and the room a pin takes and is pressed in: the bubble 2 points in from
/// its corner, with its tail and its ring inside.
pub(crate) const BUBBLE_W: f32 = 15.0;
pub(crate) const BUBBLE_H: f32 = 11.0;
pub(crate) const ROOM: eframe::egui::Vec2 = vec2(20.0, 18.0);
/// How far apart pins side by side stand.
pub(crate) const STEP: f32 = 19.0;
const R: f32 = 3.0;

/// What a pin shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pin {
    pub messages: usize,
    pub resolved: bool,
    /// Its conversation is the one open.
    pub lit: bool,
    /// Somebody else wrote since it was last opened.
    pub new: bool,
}

/// A pin in `room` (`ROOM` large), lifted under the pointer.
pub(crate) fn pin(painter: &Painter, t: &Theme, room: Rect, pin: Pin, state: State) {
    let at = room.min + vec2(2.0, 2.0);
    let bubble = Rect::from_min_size(at, vec2(BUBBLE_W, BUBBLE_H));
    let (fill, ink, edge) = match pin.resolved {
        true => (t.panel, t.dim, t.dim),
        false => (t.accent, t.bg, t.bg),
    };
    let fill = match state {
        State::Hover | State::Press => fill.lerp_to_gamma(t.text, 0.2),
        _ => fill,
    };
    painter.rect_filled(bubble, R, fill);
    painter.rect_stroke(bubble, R, Stroke::new(1.0, edge), StrokeKind::Outside);
    let tail = vec![at + vec2(3.0, BUBBLE_H - 0.5), at + vec2(3.0, BUBBLE_H + 3.5), at + vec2(7.5, BUBBLE_H - 0.5)];
    painter.add(Shape::convex_polygon(tail, fill, Stroke::NONE));
    if pin.messages > 1 {
        painter.text(bubble.center(), Align2::CENTER_CENTER, pin.messages.min(99).to_string(), FontId::proportional(9.0), ink);
    } else {
        painter.rect_filled(Rect::from_min_size(at + vec2(4.0, 3.5), vec2(7.0, 1.2)), 0.0, ink);
        painter.rect_filled(Rect::from_min_size(at + vec2(4.0, 6.5), vec2(4.5, 1.2)), 0.0, ink);
    }
    if pin.new {
        let c = pos2(bubble.right(), bubble.top() + 1.0);
        painter.circle(c, 2.5, t.armed, Stroke::new(1.0, t.bg));
    }
    if pin.lit {
        painter.rect_stroke(bubble.expand(1.5), R + 1.5, Stroke::new(1.5, t.text), StrokeKind::Middle);
    }
}
