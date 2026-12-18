//! A colour swatch: a square of a track's colour to choose, as the colour picker lists them
//! (the design page's `info`). The one in force is ringed in the text's colour, the one
//! under the pointer in the dim one; the inspector's title draws the same square, smaller.

use super::State;
use crate::theme::Theme;
use eframe::egui::{Color32, Painter, Rect, Stroke, StrokeKind};

/// A swatch's side in the picker, and the room between two.
pub(crate) const SIDE: f32 = 18.0;
pub(crate) const GAP: f32 = 4.0;
const R: f32 = 3.0;

/// `colour` in `rect`: ringed when it is the one in force (`current`) or under the pointer.
pub(crate) fn swatch(painter: &Painter, t: &Theme, rect: Rect, colour: [u8; 3], current: bool, state: State) {
    painter.rect_filled(rect, R, Color32::from_rgb(colour[0], colour[1], colour[2]));
    let ring = match (current, state) {
        (true, _) => Some(t.text),
        (false, State::Hover | State::Press) => Some(t.dim),
        _ => None,
    };
    if let Some(ink) = ring {
        painter.rect_stroke(rect.expand(1.5), R + 1.5, Stroke::new(1.5, ink), StrokeKind::Middle);
    }
}
