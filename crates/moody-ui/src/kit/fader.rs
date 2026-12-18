//! The fader (the design page, sections `mixer` and `mouse`): dragged vertically, ⇧ finer,
//! a double click on its value back to 0 dB. Its law is the mixer's (`mixer::fader_pos`),
//! which the meters read on too, so a level and a gain stand at one height.
//!
//! Two kinds, both as built. A mixer strip's fader and meter are one column
//! (`Fader::draw_column`): the level fills the travel with a bar for each channel, and the
//! handle is a line two points high across it, with a grip either side. The monitor strip,
//! which has no meter, keeps a groove with a cap (`Fader::draw`). Each has its scale at
//! its left.

use super::meter;
use super::state::State;
use crate::meter::MeterReading;
use crate::mixer::{FLOOR_DB, fader_pos};
use crate::theme::Theme;
use eframe::egui::{Align2, Color32, FontId, Painter, Rect, Shape, Stroke, pos2, vec2};

/// The cap: its width and height, and the groove's width.
pub(crate) const CAP_W: f32 = 26.0;
pub(crate) const CAP_H: f32 = 12.0;
pub(crate) const GROOVE_W: f32 = 4.0;
/// The scale's marks: how far left of the groove they end, how long one is (0 dB's
/// longer), where the numbers end, and how close two numbers may come.
const MARK_GAP: f32 = 13.0;
const MARK: f32 = 4.0;
const MARK_ZERO: f32 = 8.0;
const NUMBER_AT: f32 = 22.0;
const NUMBER_ROOM: f32 = 11.0;
const NUMBER_FONT: f32 = 9.0;

/// A strip's scale, the numbers most worth reading first: one that would crowd those
/// already there gives way, so that a short fader still shows −∞, 0 and −24.
pub(crate) const STRIP_MARKS: &[(f64, &str)] = &[
    (FLOOR_DB, "∞"),
    (0.0, "0"),
    (-24.0, "24"),
    (-12.0, "12"),
    (6.0, "6"),
    (-6.0, "6"),
    (-18.0, "18"),
    (-40.0, "40"),
    (12.0, "12"),
    (-60.0, "60"),
];
/// The monitor strip's scale: fewer marks, for a shorter fader.
pub(crate) const MONITOR_MARKS: &[(f64, &str)] =
    &[(FLOOR_DB, "∞"), (0.0, "0"), (-24.0, "24"), (-12.0, "12"), (6.0, "6"), (-40.0, "40")];

/// The column: how far its bars stand in from its sides, the gap between two
/// bars, the handle's height and its grips' depth.
pub(crate) const COLUMN_W: f32 = 30.0;
const COLUMN_INSET: f32 = 6.0;
const COLUMN_GAP: f32 = 2.0;
const HANDLE_H: f32 = 2.0;
const GRIP: f32 = 5.0;
/// How much of the strip's colour the light theme's gap round the handle keeps.
const GAP_ALPHA: f32 = 0.7;

/// A fader's travel: the groove's middle, and the heights of its foot (−∞) and its top.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Fader {
    pub x: f32,
    pub foot: f32,
    pub top: f32,
}

impl Fader {
    /// Where a gain stands on the travel.
    pub(crate) fn y_of(&self, db: f64) -> f32 {
        self.foot - (self.foot - self.top) * fader_pos(db) as f32
    }

    /// The gain a drag has come to that began at `orig` on a travel `span` high and has
    /// gone `up` points (what ⇧ made of them, `crate::finer`). Back where it began is `orig`
    /// itself: a click is no edit, and the law's round trip does not creep.
    pub(crate) fn dragged(orig: f64, up: f32, span: f32) -> f64 {
        if up == 0.0 { orig } else { crate::mixer::fader_db(fader_pos(orig) + (up / span) as f64) }
    }

    /// The scale at the groove's left, from `marks`.
    pub(crate) fn draw_scale(&self, painter: &Painter, t: &Theme, marks: &[(f64, &str)]) {
        self.scale_ending_at(painter, t, marks, self.x - MARK_GAP);
    }

    /// The scale at the left of a column `COLUMN_W` wide around `x`.
    pub(crate) fn draw_column_scale(&self, painter: &Painter, t: &Theme, marks: &[(f64, &str)]) {
        self.scale_ending_at(painter, t, marks, self.x - COLUMN_W * 0.5 - 3.0);
    }

    /// The scale's marks ending at `end`, their numbers left of the longest.
    fn scale_ending_at(&self, painter: &Painter, t: &Theme, marks: &[(f64, &str)], end: f32) {
        let mut labelled: Vec<f32> = Vec::new();
        for (db, label) in marks {
            let y = self.y_of(*db);
            let long = if *db == 0.0 { MARK_ZERO } else { MARK };
            painter.line_segment([pos2(end - long, y), pos2(end, y)], Stroke::new(1.0, t.faint));
            if labelled.iter().all(|other| (y - other).abs() >= NUMBER_ROOM) {
                let at = pos2(end - (NUMBER_AT - MARK_GAP), y);
                painter.text(at, Align2::RIGHT_CENTER, *label, FontId::proportional(NUMBER_FONT), t.faint);
                labelled.push(y);
            }
        }
    }

    /// The groove and the cap at `db`: the cap is in the accent while it is held.
    pub(crate) fn draw(&self, painter: &Painter, t: &Theme, db: f64, state: State) {
        let groove = Rect::from_min_max(pos2(self.x - GROOVE_W * 0.5, self.top), pos2(self.x + GROOVE_W * 0.5, self.foot));
        painter.rect_filled(groove, 2.0, t.groove);
        let y = self.y_of(db);
        let cap = Rect::from_center_size(pos2(self.x, y), vec2(CAP_W, CAP_H));
        let fill = match state {
            State::Press => t.accent,
            State::NotNow => t.cap.gamma_multiply(super::state::NOT_NOW),
            State::Rest | State::Hover => t.cap,
        };
        painter.rect_filled(cap, 2.0, fill);
        painter.line_segment([pos2(cap.left() + 3.0, y), pos2(cap.right() - 3.0, y)], Stroke::new(1.0, t.groove));
    }

    /// The fader and the meter as one column in `rect`, the gain `db` its
    /// handle and `reading` the bars filling its travel. The handle is a line across with a
    /// grip either side, outside the bars: it covers two points of the level and no more.
    pub(crate) fn draw_column(&self, painter: &Painter, t: &Theme, rect: Rect, db: f64, reading: &MeterReading, state: State) {
        let bars = Rect::from_min_max(pos2(rect.left() + COLUMN_INSET, self.top), pos2(rect.right() - COLUMN_INSET, self.foot));
        let n = reading.channels.clamp(1, 2);
        let w = (bars.width() - COLUMN_GAP * (n - 1) as f32) / n as f32;
        for (c, &level) in reading.db.iter().take(n).enumerate() {
            let left = bars.left() + c as f32 * (w + COLUMN_GAP);
            let bar = Rect::from_min_max(pos2(left, bars.top()), pos2(left + w, bars.bottom()));
            painter.rect_filled(bar, 2.0, t.groove);
            if level > crate::meter::FLOOR {
                let top = self.foot - (self.foot - self.top) * meter::part(level);
                let hot = self.foot - (self.foot - self.top) * meter::part(crate::meter::HOT);
                // The bar's own shape cut at the level and at the hot line: its foot keeps the
                // bar's rounding, and the green and the hot part meet square, with no gap.
                let lit = |from: f32, to: f32, ink| {
                    let cut = Rect::from_min_max(pos2(bar.left(), from), pos2(bar.right(), to));
                    painter.with_clip_rect(cut.intersect(painter.clip_rect())).rect_filled(bar, 2.0, ink);
                };
                lit(top.max(hot), bar.bottom(), t.meter);
                if top < hot {
                    lit(top, hot, t.meter_hot);
                }
            }
            // The peak held, a line across its bar.
            let hold = reading.hold[c];
            if hold > crate::meter::FLOOR {
                let y = self.foot - (self.foot - self.top) * meter::part(hold);
                let ink = if hold > crate::meter::HOT { t.meter_hot } else { t.meter };
                painter.line_segment([pos2(bar.left(), y), pos2(bar.right(), y)], Stroke::new(1.0, ink));
            }
        }
        if reading.clip {
            painter.rect_filled(
                Rect::from_min_max(pos2(bars.left(), self.top - 4.0), pos2(bars.right(), self.top - 1.0)),
                0.0,
                t.clip,
            );
        }
        let ink = match state {
            State::Press => t.accent,
            State::Hover => t.text,
            State::NotNow => t.cap.gamma_multiply(super::state::NOT_NOW),
            State::Rest => t.cap,
        };
        let y = self.y_of(db);
        let line = Rect::from_min_max(pos2(rect.left(), y - HANDLE_H * 0.5), pos2(rect.right(), y + HANDLE_H * 0.5));
        // A gap around the line that sets it off the bars: dark round a light handle (the dark
        // theme), the strip's own colour round a dark one (the light theme), where a dark
        // edge made it one heavy bar.
        let [r, g, b, _] = t.cap.to_array();
        let light = r as u32 * 299 + g as u32 * 587 + b as u32 * 114 >= 128_000;
        // A little see-through, so the level shows faintly where the gap crosses it.
        let gap = if light { Color32::from_black_alpha(170) } else { t.strip.gamma_multiply(GAP_ALPHA) };
        painter.rect_filled(line.expand(1.0), 1.0, gap);
        painter.rect_filled(line, 0.0, ink);
        let grip = |tip: f32, back: f32| {
            Shape::convex_polygon(vec![pos2(back, y - GRIP), pos2(tip, y), pos2(back, y + GRIP)], ink, Stroke::NONE)
        };
        painter.add(grip(rect.left() + GRIP, rect.left()));
        painter.add(grip(rect.right() - GRIP, rect.right()));
    }
}
