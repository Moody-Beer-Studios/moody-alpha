//! A parameter's row (the design page, sections `plugins` and `mixer`, and the mock's
//! `.param`): its name at the left, its value at the right in figures, and a bar across
//! the row under them that fills to where it stands, with a mark where its default is. A
//! built-in's and a plug-in's rows are this one row, in the mixer's detail column and in a
//! built-in's window. A switch or a choice of a built-in is a row with a button at its
//! right instead (`choice`).
//!
//! As built (`mixer/detail.rs`): the row is dragged sideways across its width, ⇧ finer, a
//! double click puts it back to its default; a click on a built-in's value types it
//! (`value_rect`). The bar is filled in the text's colour and in the accent while it is
//! held; the mock fills it in the accent always.

use super::state::State;
use crate::theme::Theme;
use eframe::egui::{Align2, FontId, Painter, Rect, Stroke, pos2, vec2};

/// A row's height; where the middle of its name and value is, from its top; the bar's top
/// and height.
pub(crate) const HEIGHT: f32 = 28.0;
const LINE: f32 = 10.0;
const BAR_TOP: f32 = 19.0;
const BAR_H: f32 = 4.0;
const NAME_FONT: f32 = 11.0;
const VALUE_FONT: f32 = 10.5;
/// The room between the name and the value.
const GAP: f32 = 6.0;
/// How far the ground under the pointer reaches past the row's sides, and its rounding.
const LIFT: f32 = 5.0;
const R: f32 = 4.0;
/// The most steps a stepped one ticks under its bar: more are too close to tell apart.
pub(crate) const MOST_STEPS: u32 = 12;
/// The value's room at the right of the row, where a click types it, and a choice's button.
const VALUE_W: f32 = 72.0;
const BUTTON_H: f32 = 16.0;

/// What a row shows.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Param<'a> {
    pub name: &'a str,
    /// Its value in words, or `None` while it is typed: the zone draws the field in
    /// `value_rect`.
    pub value: Option<&'a str>,
    /// Where it stands along the bar and where its default does, from 0 to 1.
    pub at: f32,
    pub home: f32,
    /// How many steps a stepped one has.
    pub steps: Option<u32>,
}

/// Where a row's value is written: a click there lets it be typed.
pub(crate) fn value_rect(row: Rect) -> Rect {
    Rect::from_min_max(pos2(row.right() - VALUE_W, row.top()), pos2(row.right(), row.top() + 2.0 * LINE))
}

/// The ground of a row under the pointer or held.
fn lift(painter: &Painter, t: &Theme, rect: Rect, state: State) {
    if matches!(state, State::Hover | State::Press) {
        painter.rect_filled(rect.expand2(vec2(LIFT, 0.0)), R, t.button_hover);
    }
}

/// The name from the row's left, cut with an ellipsis before `end`.
fn name(painter: &Painter, rect: Rect, text: &str, end: f32, ink: eframe::egui::Color32) {
    let font = FontId::proportional(NAME_FONT);
    let galley = crate::scroll::fitted(painter, text, font, ink, end - GAP - rect.left());
    painter.galley(pos2(rect.left(), rect.top() + LINE - galley.size().y * 0.5), galley, ink);
}

/// A parameter's row in `rect`, `HEIGHT` high: lifted under the pointer, in the accent
/// while held, faint where it does not apply now (a parameter a plug-in only reports).
pub(crate) fn row(painter: &Painter, t: &Theme, rect: Rect, param: &Param, state: State) {
    lift(painter, t, rect, state);
    let (name_ink, ink) = match state {
        State::NotNow => (t.faint, t.faint),
        State::Press => (t.text, t.accent),
        State::Hover => (t.text, t.text),
        State::Rest => (t.dim, t.text),
    };
    let mid = rect.top() + LINE;
    let end = match param.value {
        Some(value) => {
            let font = FontId::monospace(VALUE_FONT);
            painter.text(pos2(rect.right(), mid), Align2::RIGHT_CENTER, value, font, ink).left()
        }
        None => value_rect(rect).left(),
    };
    name(painter, rect, param.name, end, name_ink);
    let bar = Rect::from_min_max(pos2(rect.left(), rect.top() + BAR_TOP), pos2(rect.right(), rect.top() + BAR_TOP + BAR_H));
    painter.rect_filled(bar, BAR_H * 0.5, t.groove);
    let x = |part: f32| bar.left() + bar.width() * part.clamp(0.0, 1.0);
    // The bar's own shape cut where it stands, so that its end is square, not a second
    // rounded bar.
    let lit = Rect::from_min_max(bar.min, pos2(x(param.at), bar.bottom()));
    if lit.width() > 0.0 {
        painter.with_clip_rect(lit.intersect(painter.clip_rect())).rect_filled(bar, BAR_H * 0.5, ink);
    }
    if state == State::NotNow {
        return;
    }
    // A stepped one shows its steps when there are few enough to tell apart.
    if let Some(steps) = param.steps.filter(|n| (1..=MOST_STEPS).contains(n)) {
        for step in 0..=steps {
            let x = x(step as f32 / steps as f32);
            painter.line_segment([pos2(x, bar.bottom() + 1.0), pos2(x, bar.bottom() + 3.0)], Stroke::new(1.0, t.faint));
        }
    }
    // Where the default is, so that it can be found again.
    let home = x(param.home);
    painter.line_segment([pos2(home, bar.top() - 2.0), pos2(home, bar.bottom() + 2.0)], Stroke::new(1.0, t.faint));
}

/// A switch's or a choice's row: its name, what is chosen, whether a switch is on, and how
/// wide its button is.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Choice<'a> {
    pub name: &'a str,
    pub text: &'a str,
    pub on: bool,
    pub w: f32,
}

/// A switch or a choice in `rect`: its name at the left and a button at the right saying
/// what is chosen. A press anywhere on the row answers: under the pointer its button lifts
/// and its name comes up.
pub(crate) fn choice(painter: &Painter, t: &Theme, rect: Rect, choice: &Choice, state: State) {
    let mid = rect.top() + LINE;
    let button =
        Rect::from_min_max(pos2(rect.right() - choice.w, mid - BUTTON_H * 0.5), pos2(rect.right(), mid + BUTTON_H * 0.5));
    let name_ink = match state {
        State::NotNow => t.faint,
        State::Hover | State::Press => t.text,
        State::Rest => t.dim,
    };
    name(painter, rect, choice.name, button.left(), name_ink);
    super::button::text(painter, t, button, choice.text, state, choice.on);
}
