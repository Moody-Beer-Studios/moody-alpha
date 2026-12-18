//! A form's controls (the design page, section `rest`: the settings window, and Render's
//! button): larger than a panel's words, for a window that is read line by line. A box a
//! value is chosen or typed in, a row of choices in one box, and push buttons.

use super::state::State;
use crate::theme::Theme;
use eframe::egui::{Align2, Color32, FontId, Painter, Rect, Shape, Stroke, StrokeKind, pos2, vec2};

/// A box's corner, and a choice's inside it.
pub(crate) const BOX_R: f32 = 5.0;
pub(crate) const CHOICE_R: f32 = 4.0;
/// A push button's corner; a quiet one's, beside a value.
pub(crate) const PUSH_R: f32 = 5.0;
pub(crate) const QUIET_R: f32 = 4.0;
pub(crate) const FONT: f32 = 11.0;
/// The primary button of a panel, Render's: its corner and its font.
pub(crate) const PRIMARY_R: f32 = 4.0;
pub(crate) const PRIMARY_FONT: f32 = 11.0;

/// The box a value is chosen or typed in: edged in the accent while it is being typed in.
pub(crate) fn field_box(painter: &Painter, t: &Theme, rect: Rect, typing: bool) {
    super::value::edged_box(painter, t, rect, BOX_R, typing);
}

/// One of a row of choices in a `field_box`: the current one stands on the selection's
/// colour.
pub(crate) fn choice(painter: &Painter, t: &Theme, part: Rect, text: &str, current: bool) {
    if current {
        painter.rect_filled(part.shrink(2.0), CHOICE_R, t.selection());
    }
    let ink = if current { t.text } else { t.dim };
    painter.text(part.center(), Align2::CENTER_CENTER, text, FontId::proportional(FONT), ink);
}

/// The mark at the right of a box that opens a list.
pub(crate) fn list_mark(painter: &Painter, t: &Theme, rect: Rect) {
    let tip = pos2(rect.right() - 14.0, rect.center().y + 3.0);
    let mark = vec![tip + vec2(-4.0, -5.0), tip + vec2(4.0, -5.0), tip];
    painter.add(Shape::convex_polygon(mark, t.dim, Stroke::NONE));
}

/// A push button that does something now: Run, Reveal.
pub(crate) fn push(painter: &Painter, t: &Theme, rect: Rect, label: &str, state: State) {
    let fill = if matches!(state, State::Hover | State::Press) { t.button_press } else { Color32::TRANSPARENT };
    painter.rect_filled(rect, PUSH_R, t.line);
    painter.rect_filled(rect, PUSH_R, fill);
    painter.rect_stroke(rect, PUSH_R, Stroke::new(1.0, t.faint), StrokeKind::Inside);
    painter.text(rect.center(), Align2::CENTER_CENTER, label, FontId::proportional(FONT), t.text);
}

/// A quiet push button beside a value, about the value: Reset, Remove.
pub(crate) fn quiet_push(painter: &Painter, t: &Theme, rect: Rect, label: &str, state: State) {
    let lifted = matches!(state, State::Hover | State::Press);
    painter.rect_filled(rect, QUIET_R, if lifted { t.line } else { t.panel });
    painter.rect_stroke(rect, QUIET_R, Stroke::new(1.0, t.line), StrokeKind::Inside);
    painter.text(rect.center(), Align2::CENTER_CENTER, label, FontId::proportional(FONT), if lifted { t.text } else { t.dim });
}

/// The panel's one button that does its work, Render's: in the accent when it can, at
/// rest in the line's colour with faint text when there is nothing to do.
pub(crate) fn primary(painter: &Painter, t: &Theme, rect: Rect, label: &str, can: bool) {
    painter.rect_filled(rect, PRIMARY_R, if can { t.accent } else { t.line });
    let ink = if can { t.bg } else { t.faint };
    painter.text(rect.center(), Align2::CENTER_CENTER, label, FontId::proportional(PRIMARY_FONT), ink);
}

/// A check's box, and its corner.
pub(crate) const CHECK: f32 = 14.0;
pub(crate) const CHECK_R: f32 = 3.0;

/// A check that is on or off: the box filled with the accent and a tick while on, an empty box
/// edged in the line's colour while off, lifted under the pointer.
pub(crate) fn check(painter: &Painter, t: &Theme, rect: Rect, on: bool, state: State) {
    let lifted = matches!(state, State::Hover | State::Press);
    if on {
        painter.rect_filled(rect, CHECK_R, t.accent);
        let (l, c) = (rect.left(), rect.center());
        let tick = vec![pos2(l + 3.5, c.y), pos2(c.x - 1.0, rect.bottom() - 4.0), pos2(rect.right() - 3.5, rect.top() + 4.0)];
        painter.add(Shape::line(tick, Stroke::new(1.6, t.bg)));
    } else {
        painter.rect_filled(rect, CHECK_R, if lifted { t.button_press } else { t.line });
        painter.rect_stroke(rect, CHECK_R, Stroke::new(1.0, t.faint), StrokeKind::Inside);
    }
}

/// Room inside a box of several lines, around its text.
pub(crate) const TEXT_PAD: f32 = 8.0;

/// A box of several lines that is typed in (the feedback window's): `field`'s text wrapped to
/// it, or the `hint` in faint while it is empty, and the caret while it is `typing`. Lines the
/// box has no room for scroll the caret's line into sight.
pub(crate) fn text_box(
    painter: &Painter,
    t: &Theme,
    rect: Rect,
    field: &crate::field::TextField,
    typing: bool,
    hint: &str,
    font: FontId,
) {
    use eframe::egui::text::CCursor;
    field_box(painter, t, rect, typing);
    let inner = rect.shrink(TEXT_PAD);
    let clip = painter.with_clip_rect(rect.shrink(1.0));
    if field.is_empty() {
        let hint = clip.layout(hint.to_owned(), font.clone(), t.faint, inner.width());
        clip.galley(inner.min, hint, t.faint);
        if typing {
            let h = font.size + 4.0;
            clip.line_segment([inner.min, inner.min + vec2(0.0, h)], Stroke::new(1.0, t.accent));
        }
        return;
    }
    let galley = clip.layout(field.text().to_owned(), font, t.text, inner.width());
    let at = CCursor::new(field.text()[..field.caret()].chars().count());
    let caret = galley.pos_from_cursor(at);
    // Down far enough for the caret's line to be in sight, and no further.
    let down = (caret.bottom() - inner.height()).max(0.0);
    let origin = inner.min - vec2(0.0, down);
    if field.is_selected() {
        clip.rect_filled(Rect::from_min_size(origin, galley.size()), 2.0, t.selection());
    }
    clip.galley(origin, galley, t.text);
    if typing && !field.is_selected() {
        let top = origin + caret.min.to_vec2();
        clip.line_segment([top, top + vec2(0.0, caret.height())], Stroke::new(1.0, t.accent));
    }
}
