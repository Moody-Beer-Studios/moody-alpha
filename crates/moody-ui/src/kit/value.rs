//! Values (the design page, sections `top` and `status`): a small label over its value, as
//! the tempo and the signature, and the box a value is typed in.
//!
//! Text that changes by itself never moves anything (section `status`): a value that
//! changes while playing is set in a monospaced font, in a room of its longest value.

use super::state::State;
use crate::field::TextField;
use crate::theme::Theme;
use eframe::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, pos2};

/// A labelled value: its corner, the label's size above the middle and the value's below.
pub(crate) const LABELLED_R: f32 = 5.0;
pub(crate) const LABEL_FONT: f32 = 9.0;
pub(crate) const VALUE_FONT: f32 = 13.0;
/// The room before the label and the value.
pub(crate) const LABELLED_PAD: f32 = 6.0;
/// The box a value is typed in: its corner. A box that stays (a filter, a field of a
/// form) has a corner by where it is: `TYPING_R` on a panel's line, `LIST_R` over a list,
/// `form::BOX_R` in a window.
pub(crate) const TYPING_R: f32 = 3.0;
pub(crate) const LIST_R: f32 = 4.0;

/// A label in capitals over its value, lifted under the pointer: BPM over 120.00.
pub(crate) fn labelled(painter: &Painter, t: &Theme, rect: Rect, label: &str, value: &str, state: State) {
    if matches!(state, State::Hover | State::Press) {
        painter.rect_filled(rect, LABELLED_R, t.button_hover);
    }
    let x = rect.left() + LABELLED_PAD;
    painter.text(pos2(x, rect.center().y - 2.0), Align2::LEFT_BOTTOM, label, FontId::proportional(LABEL_FONT), t.faint);
    painter.text(pos2(x, rect.center().y + 1.0), Align2::LEFT_TOP, value, FontId::monospace(VALUE_FONT), t.text);
}

/// The box a value is being typed in, drawn under its text: the canvas, edged in the
/// accent. A header's name, a strip's level, a parameter, a lane's value.
pub(crate) fn typing_box(painter: &Painter, t: &Theme, rect: Rect) {
    painter.rect_filled(rect, TYPING_R, t.bg);
    painter.rect_stroke(rect, TYPING_R, Stroke::new(1.0, t.accent), StrokeKind::Inside);
}

/// A box that stays, a filter or a form's field: edged in the accent while it has the
/// keys, in the line's colour while it has not.
pub(crate) fn edged_box(painter: &Painter, t: &Theme, rect: Rect, corner: f32, typing: bool) {
    painter.rect_filled(rect, corner, t.bg);
    painter.rect_stroke(rect, corner, Stroke::new(1.0, if typing { t.accent } else { t.line }), StrokeKind::Inside);
}

/// A filter: its box, then what is typed from `at` with a caret while it has the keys, or
/// `placeholder`, faint, while it is empty and has not.
pub(crate) fn filter(
    painter: &Painter,
    t: &Theme,
    rect: Rect,
    corner: f32,
    filter: (&TextField, bool),
    placeholder: &str,
    text: (Pos2, FontId),
) {
    filter_at(painter, t, rect, corner, filter, State::Rest, placeholder, text);
}

/// A filter that answers the pointer, `state`: under it its line is the dim one of a
/// button's, until it has the keys and the accent's.
#[allow(clippy::too_many_arguments)]
pub(crate) fn filter_at(
    painter: &Painter,
    t: &Theme,
    rect: Rect,
    corner: f32,
    (field, typing): (&TextField, bool),
    state: State,
    placeholder: &str,
    (at, font): (Pos2, FontId),
) {
    edged_box(painter, t, rect, corner, typing);
    if !typing && matches!(state, State::Hover | State::Press) {
        painter.rect_stroke(rect, corner, Stroke::new(1.0, t.dim), StrokeKind::Inside);
    }
    if field.is_empty() && !typing {
        painter.text(at, Align2::LEFT_CENTER, placeholder, font, t.faint);
    } else {
        let caret = if typing { t.accent } else { eframe::egui::Color32::TRANSPARENT };
        // Text longer than the box scrolls inside the same margin at both ends.
        let margin = (at.x - rect.left() - 2.0).max(1.0);
        let inside = rect.shrink2(eframe::egui::vec2(margin, 1.0));
        field.paint(&painter.with_clip_rect(inside), at, font, t.text, caret, t.selection());
    }
}

/// A value being typed: its box, and the text with its caret and selection from `at`, the
/// left end of its line, clipped to the box.
pub(crate) fn typing(painter: &Painter, t: &Theme, rect: Rect, field: &TextField, at: Pos2, font: FontId) {
    typing_box(painter, t, rect);
    field.paint(&painter.with_clip_rect(rect), at, font, t.text, t.accent, t.selection());
}

/// The value of an automation row at the playhead, as a bar in the level's column
/// (`.tav`): how high it is, and the bar, filled to `pos` (0 to 1) in `colour`. `Quiet`
/// is a row that is not read (bypassed, or its track's automation off), `Frozen` one
/// baked into a frozen track's render.
pub(crate) const BAR_H: f32 = 6.0;
/// The size of the value written under the bar, and the row height from which it is.
pub(crate) const BAR_FONT: f32 = 10.0;
pub(crate) const BAR_TEXT_FROM: f32 = 40.0;
/// The least width a drag of the bar is measured over.
pub(crate) const BAR_LEAST_SPAN: f32 = 40.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Bar {
    Read,
    Quiet,
    Frozen,
}

pub(crate) fn bar(painter: &Painter, t: &Theme, rect: Rect, pos: f64, colour: Color32, bar: Bar, state: State) {
    let lit = matches!(state, State::Hover | State::Press) && bar != Bar::Frozen;
    painter.rect_filled(rect, BAR_H * 0.5, if lit { t.button_hover } else { t.button });
    let fill = match bar {
        Bar::Read => colour.gamma_multiply(if state == State::Press { 1.0 } else { 0.8 }),
        Bar::Quiet => colour.gamma_multiply(0.3),
        Bar::Frozen => t.faint.gamma_multiply(0.5),
    };
    let w = (rect.width() * pos.clamp(0.0, 1.0) as f32).round();
    if w > 0.0 {
        let part = Rect::from_min_size(rect.min, eframe::egui::vec2(w, rect.height()));
        painter.with_clip_rect(part.intersect(painter.clip_rect())).rect_filled(rect, BAR_H * 0.5, fill);
    }
}

/// The value under the bar, its right end at `right_top`: dim, the accent while a pass
/// writes it, and at half strength on a row that is not read.
pub(crate) fn bar_text(painter: &Painter, t: &Theme, right_top: Pos2, text: &str, bar: Bar, writing: bool) {
    let ink = match (bar, writing) {
        (Bar::Read, true) => t.accent,
        (Bar::Read, false) => t.dim,
        _ => t.dim.gamma_multiply(0.45),
    };
    painter.text(right_top, eframe::egui::Align2::RIGHT_TOP, text, FontId::monospace(BAR_FONT), ink);
}

/// A name on as many lines as its row has room for (`.tpn`): the size of its text and
/// how far apart its lines are.
pub(crate) const WRAP_FONT: f32 = 12.0;
pub(crate) const WRAP_LINE: f32 = 19.0;

/// `text` broken into at most `lines` lines no wider than `width`, at the character, as
/// a parameter's name has no good place to break; what is left over ends the last line
/// in "…".
pub(crate) fn wrapped(painter: &Painter, text: &str, width: f32, lines: usize) -> Vec<String> {
    let font = FontId::proportional(WRAP_FONT);
    let wide = |s: &str| painter.layout_no_wrap(s.to_string(), font.clone(), eframe::egui::Color32::WHITE).size().x;
    let mut out: Vec<String> = Vec::new();
    let mut rest: Vec<char> = text.trim().chars().collect();
    while !rest.is_empty() && out.len() < lines.max(1) {
        let last = out.len() + 1 == lines.max(1);
        let whole: String = rest.iter().collect();
        if wide(&whole) <= width {
            out.push(whole);
            rest.clear();
            break;
        }
        // The most characters that fit, with the "…" after them on the last line.
        let mut n = rest.len();
        let line = |n: usize| {
            let cut: String = rest[..n].iter().collect();
            if last { format!("{}…", cut.trim_end()) } else { cut }
        };
        while n > 1 && wide(&line(n)) > width {
            n -= 1;
        }
        out.push(line(n));
        rest.drain(..n);
        // A line does not begin with the space it was broken at.
        while rest.first() == Some(&' ') {
            rest.remove(0);
        }
    }
    out
}
