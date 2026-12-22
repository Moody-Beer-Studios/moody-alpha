//! Menus (the design page, section `rest`, and the mock's `.menu`): a frame floating over
//! the window, a line per action with its key at the right, separators and headings.
//!
//! The line under the pointer is lit in the line colour, its text staying as it was (the
//! context menu, the palette, the fx list, the input menu): quieter than the accent, easier
//! on the eyes in a menu that is run down line by line. The context menu, the fx list and the menu of inputs use the frame. The palette and the
//! settings window are windows of their own, larger and over a scrim, and keep theirs.

use crate::theme::Theme;
use eframe::egui::{self, Align2, Color32, FontId, Painter, Rect, Stroke, StrokeKind, pos2, vec2};

/// A line's height, a separator's, the room around the lines, and the frame's least width.
pub(crate) const LINE_H: f32 = 24.0;
pub(crate) const SEPARATOR_H: f32 = 9.0;
pub(crate) const PAD: f32 = 4.0;
pub(crate) const MIN_WIDTH: f32 = 200.0;
pub(crate) const FRAME_R: f32 = 6.0;
pub(crate) const LIT_R: f32 = 4.0;
/// Under everything that floats: the menus, and egui's tooltips (`Theme::visuals`).
pub(crate) const SHADOW: egui::Shadow =
    egui::Shadow { offset: [0, 3], blur: 10, spread: 0, color: Color32::from_black_alpha(70) };
/// The text's room from the line's ends, and the tick's column.
pub(crate) const TEXT_PAD: f32 = 14.0;
pub(crate) const TICK_W: f32 = 16.0;
pub(crate) const TITLE_FONT: f32 = 13.0;
pub(crate) const KEY_FONT: f32 = 11.0;
pub(crate) const HEADING_FONT: f32 = 10.0;

/// The frame: a shadow, the panel's colour, and an edge in the line's.
pub(crate) fn frame(painter: &Painter, t: &Theme, rect: Rect) {
    framed(painter, t, rect, t.panel);
}

/// The frame of a list that opens from a track's header (its fx, its inputs and outputs),
/// on the darker `raise` as the track controls' popovers have it.
pub(crate) fn raised(painter: &Painter, t: &Theme, rect: Rect) {
    framed(painter, t, rect, t.raise);
}

fn framed(painter: &Painter, t: &Theme, rect: Rect, fill: Color32) {
    painter.add(SHADOW.as_shape(rect, FRAME_R));
    painter.rect_filled(rect, FRAME_R, fill);
    painter.rect_stroke(rect, FRAME_R, Stroke::new(1.0, t.line), StrokeKind::Outside);
}

/// How wide a frame is for its widest title and key, `key_w` 0 when no line has a key.
pub(crate) fn width(title_w: f32, key_w: f32) -> f32 {
    (title_w + if key_w > 0.0 { 28.0 + key_w } else { 0.0 } + 28.0 + 2.0 * PAD).max(MIN_WIDTH)
}

/// What a line says: its title, its key, whether it can be chosen now, and whether it
/// keeps a column for a tick (`Some(ticked)`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Line<'a> {
    pub title: &'a str,
    pub key: Option<&'a str>,
    pub enabled: bool,
    pub tick: Option<bool>,
}

/// The ground of a line under the pointer or chosen with the keys, for a menu whose lines
/// draw their own content (the fx list, the inputs).
pub(crate) fn lit(painter: &Painter, t: &Theme, row: Rect) {
    painter.rect_filled(row.shrink2(vec2(PAD, 1.0)), LIT_R, t.line);
}

/// The ground at rest of a line that is a thing of its own, not a choice: an fx of the fx
/// list, a send of the io list (the track controls' lines of a header's lists, on `raised`).
pub(crate) fn rest(painter: &Painter, t: &Theme, row: Rect) {
    painter.rect_filled(row.shrink2(vec2(PAD, 1.0)), LIT_R, t.button);
}

/// The ground of a line under the pointer in a `raised` list: a button's under the pointer,
/// since the dark `lit` would sink into the darker ground.
pub(crate) fn raised_lit(painter: &Painter, t: &Theme, row: Rect) {
    painter.rect_filled(row.shrink2(vec2(PAD, 1.0)), LIT_R, t.button_hover);
}

/// A line in `row`, the frame's full width, lit while it is the one chosen.
pub(crate) fn line(painter: &Painter, t: &Theme, row: Rect, line: Line, lit: bool) {
    if lit && line.enabled {
        self::lit(painter, t, row);
    }
    let (text, dim) = if line.enabled { (t.text, t.dim) } else { (t.faint, t.faint) };
    let (mut x, y) = (row.left() + TEXT_PAD, row.center().y);
    let title = FontId::proportional(TITLE_FONT);
    if let Some(ticked) = line.tick {
        if ticked {
            painter.text(pos2(x, y), Align2::LEFT_CENTER, "✓", title.clone(), text);
        }
        x += TICK_W;
    }
    painter.text(pos2(x, y), Align2::LEFT_CENTER, line.title, title, text);
    if let Some(key) = line.key {
        painter.text(pos2(row.right() - TEXT_PAD, y), Align2::RIGHT_CENTER, key, FontId::proportional(KEY_FONT), dim);
    }
}

/// What a line that opens a submenu ends with, where a key would be.
pub(crate) const MORE: &str = "›";

/// The sign at the end of a line that opens a submenu.
pub(crate) fn more(painter: &Painter, t: &Theme, row: Rect) {
    let at = pos2(row.right() - TEXT_PAD, row.center().y);
    painter.text(at, Align2::RIGHT_CENTER, MORE, FontId::proportional(TITLE_FONT), t.dim);
}

/// A separator across `row`.
pub(crate) fn separator(painter: &Painter, t: &Theme, row: Rect) {
    let y = row.center().y;
    painter.line_segment([pos2(row.left() + 8.0, y), pos2(row.right() - 8.0, y)], Stroke::new(1.0, t.line));
}

/// A heading over a group of lines, small, in capitals.
pub(crate) fn heading(painter: &Painter, t: &Theme, row: Rect, text: &str) {
    let at = pos2(row.left() + TEXT_PAD, row.center().y);
    painter.text(at, Align2::LEFT_CENTER, text.to_uppercase(), FontId::proportional(HEADING_FONT), t.faint);
}

/// The room a menu's filter takes at its top: a line, and a gap under it.
pub(crate) const QUERY_H: f32 = LINE_H + PAD;
/// What stands between a submenu's name and a line found in it.
pub(crate) const WITHIN: &str = " › ";

/// The filter at a menu's top (the design page, `menufilter`): what was typed, with its
/// caret, in the box of a filter.
pub(crate) fn query(painter: &Painter, t: &Theme, row: Rect, field: &crate::field::TextField) {
    let rect = row.shrink2(vec2(PAD, 1.0));
    let text = (pos2(rect.left() + TEXT_PAD - PAD, rect.center().y), FontId::proportional(TITLE_FONT));
    super::value::filter(painter, t, rect, super::value::LIST_R, (field, true), "", text);
}

/// A line a menu's filter found: as `line`, its submenu's name before it, faint, and the
/// letters that matched (`hits`, counted in chars of the title) underlined.
pub(crate) fn found(painter: &Painter, t: &Theme, row: Rect, line: Line, within: Option<&str>, hits: &[usize], lit: bool) {
    if lit && line.enabled {
        self::lit(painter, t, row);
    }
    let (text, dim) = if line.enabled { (t.text, t.dim) } else { (t.faint, t.faint) };
    let title = FontId::proportional(TITLE_FONT);
    let mut job = egui::text::LayoutJob::default();
    if let Some(within) = within {
        job.append(&format!("{within}{WITHIN}"), 0.0, egui::TextFormat::simple(title.clone(), t.faint));
    }
    if line.tick == Some(true) {
        job.append("✓ ", 0.0, egui::TextFormat::simple(title.clone(), text));
    }
    for (n, c) in line.title.chars().enumerate() {
        let mut format = egui::TextFormat::simple(title.clone(), text);
        if hits.contains(&n) {
            format.underline = Stroke::new(1.0, text);
        }
        job.append(c.encode_utf8(&mut [0; 4]), 0.0, format);
    }
    let galley = painter.layout_job(job);
    let at = pos2(row.left() + TEXT_PAD, row.center().y - galley.size().y / 2.0);
    painter.galley(at, galley, text);
    if let Some(key) = line.key {
        painter.text(
            pos2(row.right() - TEXT_PAD, row.center().y),
            Align2::RIGHT_CENTER,
            key,
            FontId::proportional(KEY_FONT),
            dim,
        );
    }
}
