//! What a modifier will do, beside the pointer (the design page's section `tools`): a small
//! round badge below and to the right of the pointer holding the icon of what a press there
//! does with the keys held: draw, erase, cut, stretch, a range, or (`⌃`) a slip. The system's pointer stays as
//! it is, so the hot spot does not move; the badge only says what the press will be.

use super::Icon;
use crate::theme::Theme;
use eframe::egui::{Painter, Pos2, Stroke, vec2};

/// The badge's radius, and how far its centre is from the pointer's tip.
pub(crate) const R: f32 = 9.0;
pub(crate) const OFFSET: eframe::egui::Vec2 = vec2(16.0, 18.0);
/// The icon inside it.
const ICON: f32 = 12.0;

/// What a press would do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    Draw,
    Erase,
    Cut,
    Stretch,
    Range,
    /// `⌃` on an item's body: its contents slide inside its edges.
    Slip,
}

impl Does {
    fn icon(self) -> Icon {
        match self {
            Does::Draw => Icon::Draw,
            Does::Erase => Icon::Erase,
            Does::Cut => Icon::Split,
            Does::Stretch => Icon::Stretch,
            Does::Range => Icon::Range,
            Does::Slip => Icon::Wave,
        }
    }
}

/// The badge for `does`, with the pointer's tip at `tip`.
pub(crate) fn badge(painter: &Painter, t: &Theme, tip: Pos2, does: Does) {
    let centre = tip + OFFSET;
    painter.circle(centre, R, t.panel, Stroke::new(1.0, t.line));
    does.icon().draw(painter, centre, ICON, t.text);
}
