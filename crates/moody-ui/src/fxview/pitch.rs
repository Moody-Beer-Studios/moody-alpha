//! The pictures of the wah, the octaver and the synth (design page `#guitar`): the wah's peak
//! across its range and where the pedal has it now; the octaver's four voices as bars; the
//! synth's note heard and the note it plays, over its wave and filter.

use super::small;
use crate::theme::Theme;
use eframe::egui::{Align2, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use moody_dsp::fx::{Readout, octaver, synth, tuner, wah};

/// The wah: its response from 100 Hz to 6 kHz, −24 to +12 dB, at the peak where it is now,
/// the range it sweeps shaded.
pub(crate) fn draw_wah(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64, readout: Option<&Readout>) {
    let area = Rect::from_min_max(view.min + vec2(2.0, 2.0), view.max - vec2(2.0, 13.0));
    painter.rect_filled(area, 3.0, t.bg);
    let plot = Rect::from_min_max(pos2(area.left() + 6.0, area.top() + 16.0), pos2(area.right() - 6.0, area.bottom() - 3.0));
    let (lo_hz, hi_hz) = (100.0f64, 6000.0f64);
    let x_of = |hz: f64| plot.left() + plot.width() * ((hz / lo_hz).ln() / (hi_hz / lo_hz).ln()).clamp(0.0, 1.0) as f32;
    let range = value(wah::RANGE).round().clamp(0.0, (wah::RANGE_HZ.len() - 1) as f64) as usize;
    let (from, to) = wah::RANGE_HZ[range];
    let band = Rect::from_x_y_ranges(x_of(from)..=x_of(to), plot.y_range());
    painter.rect_filled(band, 0.0, t.accent.gamma_multiply(0.08));
    let mode = value(wah::MODE).round() as usize;
    let at = readout.map(|r| r.get(wah::PEAK_HZ) as f64).filter(|hz| *hz > 0.0);
    let peak = match (mode, at) {
        (0, _) | (_, None) => wah::peak_hz(range, value(wah::PEDAL) / 100.0),
        (_, Some(hz)) => hz,
    };
    let k = 1.0 / value(wah::PEAK).clamp(1.0, 15.0);
    let y_of = |db: f64| plot.top() + plot.height() * ((12.0 - db) / 36.0).clamp(0.0, 1.0) as f32;
    let points: Vec<Pos2> = (0..=96)
        .map(|i| {
            let hz = lo_hz * (hi_hz / lo_hz).powf(i as f64 / 96.0);
            let u = hz / peak;
            // The band (×2k) and a fifth of the low-pass, as the wah sums them.
            let (re_d, im_d) = (1.0 - u * u, k * u);
            let (re_n, im_n) = (0.2, 2.0 * k * u);
            let gain = ((re_n * re_n + im_n * im_n) / (re_d * re_d + im_d * im_d)).sqrt();
            pos2(x_of(hz), y_of(20.0 * gain.max(1e-6).log10()))
        })
        .collect();
    painter.add(Shape::line(points, Stroke::new(1.6, t.accent)));
    let x = x_of(peak);
    painter.line_segment([pos2(x, plot.top()), pos2(x, plot.bottom())], Stroke::new(1.0, t.accent.gamma_multiply(0.5)));
    painter.rect_stroke(area, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let said = format!("{} · {}", wah::MODES[mode.min(wah::MODES.len() - 1)], super::hz_text(peak));
    painter.text(pos2(area.left() + 4.0, area.top() + 3.0), Align2::LEFT_TOP, said, FontId::monospace(9.0), t.dim);
    small(painter, t, pos2(plot.left(), area.bottom() + 2.0), Align2::LEFT_TOP, "100 Hz");
    small(painter, t, pos2(area.right(), area.bottom() + 2.0), Align2::RIGHT_TOP, "6 kHz");
}

/// The octaver: a bar for each voice, two octaves down to one up, as loud as it is set.
pub(crate) fn draw_octaver(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64) {
    let area = Rect::from_min_max(view.min + vec2(2.0, 2.0), view.max - vec2(2.0, 13.0));
    painter.rect_filled(area, 3.0, t.bg);
    let voices = [(octaver::SUB_2, "−2 oct"), (octaver::SUB_1, "−1 oct"), (octaver::DRY, "dry"), (octaver::UP_1, "+1 oct")];
    let inner = Rect::from_min_max(pos2(area.left() + 8.0, area.top() + 16.0), pos2(area.right() - 8.0, area.bottom() - 14.0));
    let w = inner.width() / voices.len() as f32;
    for (n, (id, name)) in voices.into_iter().enumerate() {
        let level = (value(id) / 100.0).clamp(0.0, 1.0) as f32;
        let x = inner.left() + w * n as f32;
        let slot = Rect::from_min_max(pos2(x + w * 0.25, inner.top()), pos2(x + w * 0.75, inner.bottom()));
        painter.rect_filled(slot, 2.0, t.line.gamma_multiply(0.5));
        let ink = if id == octaver::DRY { t.dim } else { t.accent };
        let bar = Rect::from_min_max(pos2(slot.left(), slot.bottom() - slot.height() * level), slot.max);
        painter.rect_filled(bar, 2.0, ink);
        small(painter, t, pos2(slot.center().x, area.bottom() - 2.0), Align2::CENTER_BOTTOM, name);
    }
    painter.rect_stroke(area, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let mode = octaver::MODES[(value(octaver::MODE).round() as usize).min(octaver::MODES.len() - 1)];
    let about = if mode == "Poly" { "Poly · chords too" } else { "Analog · one note at a time" };
    painter.text(pos2(area.left() + 4.0, area.top() + 3.0), Align2::LEFT_TOP, about, FontId::monospace(9.0), t.dim);
    small(painter, t, pos2(area.left(), area.bottom() + 2.0), Align2::LEFT_TOP, "subs through tone");
    small(painter, t, pos2(area.right(), area.bottom() + 2.0), Align2::RIGHT_TOP, super::hz_text(value(octaver::TONE)));
}

/// The synth: the note heard and the note played, and two cycles of its wave.
pub(crate) fn draw_synth(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64, readout: Option<&Readout>) {
    let area = Rect::from_min_max(view.min + vec2(2.0, 2.0), view.max - vec2(2.0, 13.0));
    painter.rect_filled(area, 3.0, t.bg);
    let note = |hz: f32| -> Option<String> {
        (hz > 0.0).then(|| {
            let (n, _) = tuner::note_of(hz as f64, 440.0);
            let (name, octave) = tuner::name_of(n);
            format!("{name}{octave}")
        })
    };
    let heard = readout.and_then(|r| note(r.get(synth::HEARD_HZ)));
    let played = readout.and_then(|r| note(r.get(synth::PLAYED_HZ)));
    let wave = (value(synth::WAVE).round() as usize).min(synth::WAVES.len() - 1);
    let octave = synth::OCTAVES[(value(synth::OCTAVE).round() as usize).min(synth::OCTAVES.len() - 1)];
    let (said, ink) = match (heard, played) {
        (Some(h), Some(p)) => (format!("{h} → {p}"), t.accent),
        (Some(h), None) => (format!("{h} →"), t.dim),
        _ => ("plays what you play".to_string(), t.faint),
    };
    painter.text(pos2(area.left() + 6.0, area.top() + 4.0), Align2::LEFT_TOP, said, FontId::proportional(11.0), ink);
    let about = format!("{} · octave {octave}", synth::WAVES[wave]);
    painter.text(pos2(area.right() - 4.0, area.top() + 5.0), Align2::RIGHT_TOP, about, FontId::monospace(9.0), t.dim);
    let plot = Rect::from_min_max(pos2(area.left() + 10.0, area.top() + 26.0), pos2(area.right() - 10.0, area.bottom() - 6.0));
    let mid = plot.center().y;
    let shape = |u: f64| -> f64 {
        let t = u.fract();
        let square = |t: f64| if t < 0.5 { 1.0 } else { -1.0 };
        match wave {
            0 => 2.0 * t - 1.0,
            1 => square(t),
            _ => 0.45 * square(t) + 0.55 * square((u * 0.5).fract()),
        }
    };
    let points: Vec<Pos2> = (0..=200)
        .map(|i| {
            let u = 2.0 * i as f64 / 200.0;
            pos2(plot.left() + plot.width() * i as f32 / 200.0, mid - plot.height() * 0.45 * shape(u) as f32)
        })
        .collect();
    painter.add(Shape::line(points, Stroke::new(1.4, t.accent)));
    painter.rect_stroke(area, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    small(painter, t, pos2(area.left(), area.bottom() + 2.0), Align2::LEFT_TOP, "cutoff");
    small(painter, t, pos2(area.right(), area.bottom() + 2.0), Align2::RIGHT_TOP, super::hz_text(value(synth::CUTOFF)));
}
