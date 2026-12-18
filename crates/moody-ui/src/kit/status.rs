//! The status line's pieces (the design page, section `status`, and the mock's `.pc`): a
//! small icon and a few words, figures or a bar, each piece divided from the one before by
//! a line, lifted under the pointer when a click on it leads somewhere. And the message,
//! which has the room that is left and is cut with an ellipsis.

use super::{Icon, State};
use crate::theme::Theme;
use eframe::egui::{self, Align2, Color32, FontId, Painter, Rect, Stroke, Vec2, pos2, vec2};

/// The line's height, a piece's, and the room at its ends.
pub(crate) const HEIGHT: f32 = 26.0;
pub(crate) const PIECE_H: f32 = 20.0;
pub(crate) const EDGE: f32 = 4.0;
/// The room inside a piece at its ends and between its parts.
const PAD: f32 = 8.0;
const GAP: f32 = 5.0;
const R: f32 = 4.0;
const ICON: f32 = 12.0;
pub(crate) const FONT: f32 = 11.0;
/// Figures are monospaced, so that one changing moves nothing.
const FIGURES: f32 = 10.5;
/// An input's level and the load, as bars.
pub(crate) const LEVEL: Vec2 = vec2(34.0, 4.0);
pub(crate) const LOAD: Vec2 = vec2(46.0, 6.0);
/// The room of a name whose text changes by itself (the last undo step), and the most a
/// device's name may take.
pub(crate) const NAME_W: f32 = 112.0;
pub(crate) const DEVICE_W: f32 = 160.0;
/// The most a message's tip is wide before it wraps.
pub(crate) const TIP_W: f32 = 560.0;

/// One part of a piece.
#[derive(Clone, Debug)]
pub(crate) enum Part {
    Icon(Icon),
    /// An icon in the accent with a dot at its top right: something waits for the person
    /// (a new version of Moody).
    Lit(Icon),
    /// Words as long as they are, cut with an ellipsis past `max`, in `ink` or the piece's.
    Words {
        text: String,
        max: f32,
        ink: Option<Color32>,
    },
    /// Figures in the room of `room`, the widest value they can have, set to the right.
    Figures {
        text: String,
        room: String,
    },
    /// A name in a room of its own, cut with an ellipsis.
    Name {
        text: String,
        room: f32,
    },
    /// A bar, full at 1: a level, the load.
    Bar {
        size: Vec2,
        full: f32,
    },
}

impl Part {
    pub(crate) fn words(text: impl Into<String>) -> Self {
        Part::Words { text: text.into(), max: f32::INFINITY, ink: None }
    }

    fn width(&self, painter: &Painter) -> f32 {
        match self {
            Part::Icon(_) | Part::Lit(_) => ICON,
            Part::Words { text, max, .. } => text_w(painter, text, words()).min(*max),
            Part::Figures { room, .. } => text_w(painter, room, figures()),
            Part::Name { room, .. } => *room,
            Part::Bar { size, .. } => size.x,
        }
    }
}

fn words() -> FontId {
    FontId::proportional(FONT)
}

fn figures() -> FontId {
    FontId::monospace(FIGURES)
}

fn text_w(painter: &Painter, text: &str, font: FontId) -> f32 {
    painter.layout_no_wrap(text.to_string(), font, Color32::WHITE).size().x
}

/// How wide a piece of `parts` is.
pub(crate) fn width(painter: &Painter, parts: &[Part]) -> f32 {
    let inner: f32 = parts.iter().map(|part| part.width(painter)).sum();
    2.0 * PAD + inner + GAP * parts.len().saturating_sub(1) as f32
}

/// A piece in `rect`, `PIECE_H` high: lifted under the pointer when `state` says so (a
/// piece a click on leads nowhere passes `Rest`), with a line at its left when another
/// piece stands before it.
pub(crate) fn piece(painter: &Painter, t: &Theme, rect: Rect, parts: &[Part], state: State, divided: bool) {
    let ink = match state {
        State::Hover => {
            painter.rect_filled(rect, R, t.button_hover);
            t.text
        }
        State::Press => {
            painter.rect_filled(rect, R, t.button_press);
            t.text
        }
        State::Rest | State::NotNow => t.dim,
    };
    if divided {
        let x = rect.left() + 0.5;
        painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(1.0, t.line));
    }
    let (mut x, y) = (rect.left() + PAD, rect.center().y);
    for part in parts {
        let w = part.width(painter);
        match part {
            Part::Icon(icon) => icon.draw(painter, pos2(x + ICON / 2.0, y), ICON, ink),
            Part::Lit(icon) => {
                icon.draw(painter, pos2(x + ICON / 2.0, y), ICON, t.accent);
                painter.circle_filled(pos2(x + ICON, y - ICON / 2.0), 2.5, t.accent);
            }
            Part::Words { text, ink: own, .. } => cut(painter, pos2(x, y), w, text, words(), own.unwrap_or(ink)),
            Part::Figures { text, .. } => {
                painter.text(pos2(x + w, y), Align2::RIGHT_CENTER, text, figures(), ink);
            }
            Part::Name { text, .. } => cut(painter, pos2(x, y), w, text, words(), ink),
            Part::Bar { size, full } => {
                let bar = Rect::from_min_size(pos2(x, y - size.y / 2.0), *size);
                painter.rect_filled(bar, size.y / 2.0, t.meter_back);
                let mut lit = bar;
                lit.set_right(bar.left() + bar.width() * full.clamp(0.0, 1.0));
                if lit.width() > 0.0 {
                    painter.with_clip_rect(lit).rect_filled(bar, size.y / 2.0, t.meter);
                }
            }
        }
        x += w + GAP;
    }
}

/// `text` from `at`, cut with an ellipsis at `w`.
fn cut(painter: &Painter, at: egui::Pos2, w: f32, text: &str, font: FontId, ink: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(w);
    let galley = painter.layout_job(job);
    painter.galley(pos2(at.x, at.y - galley.size().y / 2.0), galley, ink);
}

/// The room around the dot between two of the message's texts.
const BETWEEN: f32 = 14.0;

/// The message, a run of texts each in its colour, from the left of `rect`, a dot between
/// them: the one that does not fit is cut with an ellipsis, and those after it are left
/// out. Says whether any was, for the tip.
pub(crate) fn message(painter: &Painter, t: &Theme, rect: Rect, said: &[(String, Color32)]) -> bool {
    let (mut x, right, y) = (rect.left() + PAD, rect.right() - PAD, rect.center().y);
    for (n, (text, ink)) in said.iter().enumerate() {
        if n > 0 {
            if x + BETWEEN + ELLIPSIS_LEAST > right {
                return true;
            }
            painter.text(pos2(x + BETWEEN / 2.0, y), Align2::CENTER_CENTER, "·", words(), t.faint);
            x += BETWEEN;
        }
        let whole = text_w(painter, text, words());
        if x + whole <= right {
            painter.text(pos2(x, y), Align2::LEFT_CENTER, text, words(), *ink);
            x += whole;
        } else {
            if right - x >= ELLIPSIS_LEAST {
                cut(painter, pos2(x, y), right - x, text, words(), *ink);
            }
            return true;
        }
    }
    false
}

/// The least room a cut text is drawn in: less is not worth an ellipsis.
const ELLIPSIS_LEAST: f32 = 24.0;

/// How wide the message would be whole.
pub(crate) fn message_width(painter: &Painter, said: &[(String, Color32)]) -> f32 {
    let texts: f32 = said.iter().map(|(text, _)| text_w(painter, text, words())).sum();
    if said.is_empty() { 0.0 } else { texts + BETWEEN * (said.len() - 1) as f32 + 2.0 * PAD }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_keep_the_room_of_their_widest_value_whatever_they_say() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |_| {});
        out.textures_delta.clear();
        let painter = Painter::new(ctx, egui::LayerId::background(), Rect::EVERYTHING);
        let load = |text: &str| width(&painter, &[Part::Figures { text: text.into(), room: "100%".into() }]);
        assert_eq!(load("3%"), load("100%"));
        assert_eq!(load("9%"), load("10%"));
        let name = |text: &str| width(&painter, &[Part::Icon(Icon::Undo), Part::Name { text: text.into(), room: NAME_W }]);
        assert_eq!(name("Pan"), name("Pan Guitar Left to the far right of the room"));
    }
}
