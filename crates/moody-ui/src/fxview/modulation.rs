//! The pictures of the modulation built-ins (design page `#guitar`): the chorus's, flanger's
//! and vibrato's moving times over two seconds, the phaser's response now and at the ends
//! of its sweep, and the tremolo's gain over a bar.

use super::{hz_text, small};
use crate::theme::Theme;
use eframe::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use moody_dsp::fx::delay::NOTES;
use moody_dsp::fx::lfo::{period_secs, shape_at};
use moody_dsp::fx::{chorus, flanger, phaser, tremolo, vibrato};

/// The tempo the pictures take for a note value, as the delays' do.
const BPM: f64 = 120.0;

fn frame(painter: &Painter, t: &Theme, view: Rect) -> Rect {
    let area = Rect::from_min_max(view.min + vec2(2.0, 2.0), view.max - vec2(2.0, 13.0));
    painter.rect_filled(area, 3.0, t.bg);
    area
}

fn say(painter: &Painter, t: &Theme, area: Rect, said: String) {
    painter.rect_stroke(area, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    painter.text(pos2(area.right() - 4.0, area.top() + 3.0), Align2::RIGHT_TOP, said, FontId::monospace(9.0), t.dim);
}

/// "1/8" with a note set, else the rate.
fn speed(note: f64, hz: f64) -> String {
    let n = note.round() as usize;
    if n > 0 && n < NOTES.len() { NOTES[n].to_string() } else { hz_text(hz) }
}

/// Times against two seconds, one line per voice, `lo`–`hi` milliseconds up the side.
fn sweep(painter: &Painter, t: &Theme, area: Rect, lo: f64, hi: f64, lines: &[(Vec<f64>, Color32)]) {
    let plot = Rect::from_min_max(pos2(area.left() + 30.0, area.top() + 16.0), pos2(area.right() - 6.0, area.bottom() - 4.0));
    let y = |ms: f64| plot.bottom() - plot.height() * ((ms - lo) / (hi - lo)).clamp(0.0, 1.0) as f32;
    for (ms, label) in [(hi, hi), (lo, lo)] {
        painter.line_segment([pos2(plot.left(), y(ms)), pos2(plot.right(), y(ms))], Stroke::new(1.0, t.line.gamma_multiply(0.5)));
        let text = if label < 10.0 && label.fract() != 0.0 { format!("{label:.1} ms") } else { format!("{label:.0} ms") };
        small(painter, t, pos2(area.left() + 3.0, y(ms)), Align2::LEFT_CENTER, text);
    }
    for (values, ink) in lines {
        let n = values.len().max(2) - 1;
        let points: Vec<Pos2> =
            values.iter().enumerate().map(|(i, ms)| pos2(plot.left() + plot.width() * i as f32 / n as f32, y(*ms))).collect();
        painter.add(Shape::line(points, Stroke::new(1.5, *ink)));
    }
    small(painter, t, pos2(plot.left(), area.bottom() + 2.0), Align2::LEFT_TOP, "0");
    small(painter, t, pos2(area.right(), area.bottom() + 2.0), Align2::RIGHT_TOP, "2 s");
}

const STEPS: usize = 160;

/// The chorus: each voice's time over two seconds, the left side's.
pub(crate) fn draw_chorus(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64) {
    let area = frame(painter, t, view);
    let (note, hz) = (value(chorus::NOTE), value(chorus::RATE));
    let period = period_secs(note, hz, BPM);
    let n = value(chorus::VOICES).round().clamp(0.0, 2.0) as usize + 1;
    let (base, swing) = (value(chorus::DELAY), value(chorus::DEPTH) / 100.0 * chorus::MOST_SWING_MS);
    let lines: Vec<(Vec<f64>, Color32)> = (0..n)
        .map(|v| {
            let times =
                (0..=STEPS).map(|i| base + swing * shape_at(0, 2.0 * i as f64 / STEPS as f64 / period + v as f64 / n as f64));
            (times.collect(), t.accent.gamma_multiply(1.0 - 0.25 * v as f32))
        })
        .collect();
    let reach = chorus::MOST_SWING_MS + 1.0;
    sweep(painter, t, area, (base - reach).floor(), (base + reach).ceil(), &lines);
    let voices = if n == 1 { "1 voice".to_string() } else { format!("{n} voices") };
    say(painter, t, area, format!("{voices} · {}", speed(note, hz)));
}

/// The flanger: its time over two seconds, on the octaves it sweeps.
pub(crate) fn draw_flanger(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64) {
    let area = frame(painter, t, view);
    let (note, hz) = (value(flanger::NOTE), value(flanger::RATE));
    let period = period_secs(note, hz, BPM);
    let (manual, depth) = (value(flanger::MANUAL), value(flanger::DEPTH) / 100.0);
    let times = (0..=STEPS).map(|i| flanger::time_at(manual, depth, shape_at(1, 2.0 * i as f64 / STEPS as f64 / period)));
    let hi = flanger::time_at(manual, depth, 1.0).max(1.0).ceil();
    sweep(painter, t, area, 0.0, hi, &[(times.collect(), t.accent)]);
    let fb = value(flanger::FEEDBACK);
    let sign = if fb > 0.5 {
        "+"
    } else if fb < -0.5 {
        "−"
    } else {
        ""
    };
    say(painter, t, area, format!("{sign}{:.0} % · {}", fb.abs(), speed(note, hz)));
}

/// The vibrato: its time over two seconds, all wet, and the pitch it reaches.
pub(crate) fn draw_vibrato(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64) {
    let area = frame(painter, t, view);
    let (note, hz) = (value(vibrato::NOTE), value(vibrato::RATE));
    let period = period_secs(note, hz, BPM);
    let semis = value(vibrato::DEPTH) / 100.0 * vibrato::MOST_SEMITONES;
    let swing = 1000.0 * vibrato::swing_secs(semis, 1.0 / period);
    let shape = value(vibrato::SHAPE).round() as usize;
    let rise = value(vibrato::RISE) / 1000.0;
    let times = (0..=STEPS).map(|i| {
        let secs = 2.0 * i as f64 / STEPS as f64;
        let risen = if rise > 0.0 { (secs / rise).min(1.0) } else { 1.0 };
        swing + swing * risen * shape_at(shape, secs / period)
    });
    let hi = (2.0 * swing).max(1.0);
    sweep(painter, t, area, 0.0, hi, &[(times.collect(), t.accent)]);
    say(painter, t, area, format!("±{:.0} cents · {}", semis * 100.0, speed(note, hz)));
}

/// The top of the phaser's picture: feedback lifts the peaks over the sound.
const TOP_DB: f64 = 6.0;

/// The phaser: what it does across pitch (40 Hz to 20 kHz), now in the accent and at the two
/// ends of its sweep faint: each notch where its stages are half a turn out with the sound.
pub(crate) fn draw_phaser(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64) {
    let area = frame(painter, t, view);
    let plot = Rect::from_min_max(pos2(area.left() + 6.0, area.top() + 16.0), pos2(area.right() - 6.0, area.bottom() - 3.0));
    let stages = (value(phaser::STAGES).round().clamp(0.0, 5.0) as i32 + 1) * 2;
    let (centre, depth) = (value(phaser::CENTRE), value(phaser::DEPTH) / 100.0);
    let fb = value(phaser::FEEDBACK) / 100.0;
    let (dry, wet) = moody_dsp::fx::delay::mix_gains(value(phaser::MIX) / 100.0);
    let curve = |at: f64| -> Vec<Pos2> {
        (0..=STEPS)
            .map(|i| {
                let u = i as f64 / STEPS as f64;
                let hz = 40.0 * 500f64.powf(u);
                let db = phaser::response_db(hz, at, stages, fb, dry as f64, wet as f64, 48_000.0);
                pos2(
                    plot.left() + plot.width() * u as f32,
                    plot.top() + plot.height() * ((TOP_DB - db) / 36.0).clamp(0.0, 1.0) as f32,
                )
            })
            .collect()
    };
    for v in [-1.0, 1.0] {
        painter.add(Shape::line(curve(phaser::pitch_at(centre, depth, v)), Stroke::new(1.0, t.faint)));
    }
    painter.add(Shape::line(curve(centre), Stroke::new(1.5, t.accent)));
    small(painter, t, pos2(plot.left(), area.bottom() + 2.0), Align2::LEFT_TOP, "40 Hz");
    small(painter, t, pos2(area.right(), area.bottom() + 2.0), Align2::RIGHT_TOP, "20 kHz");
    let speed = speed(value(phaser::NOTE), value(phaser::RATE));
    say(painter, t, area, format!("{stages} stages · {speed}"));
}

/// The tremolo: its gain over a bar (a second without a note), as deep as the depth; in
/// Harmonic the highs' gain dashed, taking turns with the lows'; in Pan the right side's.
pub(crate) fn draw_tremolo(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64) {
    let area = frame(painter, t, view);
    let plot = Rect::from_min_max(pos2(area.left() + 6.0, area.top() + 16.0), pos2(area.right() - 6.0, area.bottom() - 3.0));
    let (note, hz) = (value(tremolo::NOTE), value(tremolo::RATE));
    let synced = note.round() > 0.0;
    let span = if synced { 4.0 * 60.0 / BPM } else { 1.0 };
    let period = period_secs(note, hz, BPM);
    let depth = value(tremolo::DEPTH) / 100.0;
    let shape = value(tremolo::SHAPE).round() as usize;
    let mode = value(tremolo::MODE).round().clamp(0.0, 2.0) as usize;
    let y = |g: f32| plot.bottom() - plot.height() * g;
    if synced {
        for beat in 0..=4 {
            let x = plot.left() + plot.width() * beat as f32 / 4.0;
            painter.line_segment([pos2(x, plot.top()), pos2(x, plot.bottom())], Stroke::new(1.0, t.line.gamma_multiply(0.5)));
        }
    }
    let gains = |sign: f64| -> Vec<Pos2> {
        (0..=STEPS)
            .map(|i| {
                let u = i as f64 / STEPS as f64;
                let v = shape_at(shape, u * span / period + 0.25);
                pos2(plot.left() + plot.width() * u as f32, y(tremolo::gain_at(depth, sign * v)))
            })
            .collect()
    };
    let line = gains(1.0);
    for w in line.windows(2) {
        let r = Rect::from_min_max(pos2(w[0].x, w[0].y.min(w[1].y)), pos2(w[1].x, plot.bottom()));
        painter.rect_filled(r, 0.0, t.accent.gamma_multiply(0.22));
    }
    painter.add(Shape::line(line, Stroke::new(1.5, t.accent)));
    if mode > 0 {
        painter.add(Shape::dashed_line(&gains(-1.0), Stroke::new(1.0, t.dim), 3.0, 2.0));
    }
    small(painter, t, pos2(plot.left(), area.bottom() + 2.0), Align2::LEFT_TOP, "0");
    small(painter, t, pos2(area.right(), area.bottom() + 2.0), Align2::RIGHT_TOP, if synced { "1 bar" } else { "1 s" });
    let said = format!("{} · {:.0} % · {}", speed(note, hz), depth * 100.0, tremolo::MODES[mode]);
    say(painter, t, area, said);
}
