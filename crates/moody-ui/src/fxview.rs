//! Moody's own pictures of its built-ins (DESIGN §11): above the rows of a built-in's
//! panel in the mixer, an EQ's curve with its bands' handles over the spectrum of what it
//! puts out, a compressor's curve and gain reduction, a limiter's, a reverb's decay, an
//! analyser's spectrum and a loudness meter's readings; and an EQ's thumbnail on a strip.
//! The rows stay the whole truth, where every value can be dragged or typed; these show
//! what the values mean and what the sound is doing. Nothing here changes any state: the
//! mixer takes the pointer, and asks here where things are.

mod amp;
mod drives;
mod instruments;
mod modulation;
pub(crate) mod piano;
mod pitch;

pub(crate) use amp::{draw_amp, draw_cab};
pub(crate) use drives::draw_drive;
pub(crate) use instruments::{PadFace, draw_drums, draw_pad_picture, draw_sampler, pad_at, pad_cells, sampler_key_at};
pub(crate) use modulation::{draw_chorus, draw_flanger, draw_phaser, draw_tremolo, draw_vibrato};
pub(crate) use pitch::{draw_octaver, draw_synth, draw_wah};

use crate::mixer::db_text;
use crate::theme::Theme;
use eframe::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use moody_dsp::fx::{
    ParamDesc, Readout, Unit, analyser, cloud, compressor, convolution, delay, eq, gate, gated, granular_delay, limiter,
    loudness, multi_tap, pitch_delay, plate, reverb, reverse, reverse_delay, saturator, shimmer, spring, stutter, tape, tuner,
};
use moody_dsp::spectrum::Spectrum;

/// How tall an EQ's thumbnail is on a strip.
pub(crate) const THUMB_H: f32 = 24.0;
/// How wide a built-in's panel is: those with a picture of frequencies want room.
pub(crate) fn panel_width(name: &str) -> f32 {
    match name {
        "eq" | "analyser" => 360.0,
        "compressor" | "loudness" | "gate" | "tuner" => 236.0,
        "limiter" | "reverb" | "shimmer" | "plate" | "spring" | "gated" | "reverse" | "convolution" | "saturator" => 220.0,
        "delay" | "tape" | "pitch_delay" | "reverse_delay" | "multi_tap" | "granular_delay" | "stutter" => 220.0,
        "chorus" | "flanger" | "phaser" | "vibrato" | "tremolo" | "overdrive" | "distortion" | "fuzz" | "cab" | "amp" => 220.0,
        "wah" | "octaver" | "synth" => 220.0,
        // Four pads across, each wide enough for its name.
        "drums" | "sampler" | "piano" => 300.0,
        _ => 196.0,
    }
}

/// How tall a built-in's picture is in a panel of `height` below its head; 0 for none.
/// How tall the keys under the Sampler's sound are.
pub(crate) const SAMPLER_KEYS_H: f32 = 34.0;

pub(crate) fn view_height(name: &str, height: f32) -> f32 {
    // A short zone takes from the picture before the rows: some of them stay in sight.
    match name {
        "eq" => (height - 100.0).clamp(96.0, 156.0),
        "compressor" => (height - 100.0).clamp(80.0, 128.0),
        "limiter" => 64.0,
        "reverb" | "plate" => 72.0,
        "shimmer" | "cloud" => 96.0,
        "spring" | "gated" | "reverse" | "convolution" => 80.0,
        "gate" => (height - 100.0).clamp(80.0, 110.0),
        "delay" | "tape" | "pitch_delay" | "reverse_delay" | "stutter" => 80.0,
        "multi_tap" | "granular_delay" => 96.0,
        "chorus" | "flanger" | "phaser" | "vibrato" | "tremolo" => 80.0,
        "overdrive" | "distortion" | "fuzz" => 88.0,
        "cab" | "amp" => 88.0,
        "wah" | "octaver" | "synth" => 80.0,
        // The pads take what the rows leave, the pad's own rows and the kit's two.
        "drums" => (height - 150.0).clamp(104.0, 168.0),
        // The sound, and the keys under it that play it.
        "sampler" => 96.0 + SAMPLER_KEYS_H,
        "saturator" => (height - 100.0).clamp(80.0, 120.0),
        "tuner" => 112.0,
        // The analyser's spectrum takes what its three rows leave; the loudness meter has
        // no rows.
        "analyser" => (height - 3.0 * 34.0 - 16.0).max(120.0),
        "loudness" => height - 8.0,
        _ => 0.0,
    }
}

/// A parameter's value as a row shows it.
pub(crate) fn param_text(builtin: &str, desc: &ParamDesc, value: f64) -> String {
    // Filters that are out of the way at the end of their range say so.
    // A pedal board's node's value is named `n3.low_cut`: it reads as its own.
    let short = desc.name.split_once('.').map_or(desc.name, |(_, n)| n);
    let off = match (builtin, short) {
        ("compressor", "sidechain_hp")
        | ("reverb" | "shimmer" | "plate" | "spring" | "gated" | "reverse" | "convolution", "low_cut")
        | ("delay" | "pitch_delay" | "reverse_delay" | "multi_tap", "low_cut")
        | ("gate", "key_hp")
        | ("fuzz", "gate")
        | ("cab", "low_cut") => value <= desc.min + 0.5,
        ("reverb" | "shimmer" | "spring" | "gated" | "reverse" | "convolution", "high_cut")
        | ("delay" | "pitch_delay" | "reverse_delay" | "multi_tap", "high_cut")
        | ("gate", "key_lp")
        | ("cab", "high_cut") => value >= desc.max - 0.5,
        _ => false,
    };
    if off {
        return "Off".into();
    }
    match desc.unit {
        // A knee is a width, not a gain: it has no sign.
        Unit::Db if short == "knee" || short == "hysteresis" => format!("{value:.1} dB"),
        // A gate closed all the way is silent.
        Unit::Db if builtin == "gate" && short == "range" && value <= desc.min + 0.05 => "−∞ dB".into(),
        Unit::Db => format!("{} dB", db_text(value)),
        Unit::Percent => format!("{value:.0} %").replace('-', "−"),
        Unit::Toggle => if value >= 0.5 { "On" } else { "Off" }.into(),
        Unit::Hz => hz_text(value),
        Unit::Ms if value >= 1000.0 => format!("{:.2} s", value / 1000.0),
        Unit::Ms if value < 10.0 => format!("{value:.1} ms"),
        Unit::Ms => format!("{value:.0} ms"),
        Unit::Seconds => format!("{value:.1} s"),
        Unit::Ratio if value >= 10.0 => format!("{value:.0}:1"),
        Unit::Ratio => format!("{value:.1}:1"),
        Unit::Q => format!("{value:.2}"),
        Unit::DbPerOctave => format!("{value:.1} dB/oct"),
        // Whole semitones as such, a fine tuning with its cents.
        Unit::Semitones if (value - value.round()).abs() < 0.005 => format!("{:+.0} st", value.round()).replace('-', "−"),
        Unit::Semitones => format!("{value:+.2} st").replace('-', "−"),
        Unit::Choice(names) => names.get(value.round().max(0.0) as usize).unwrap_or(&"?").to_string(),
        Unit::Note => moody_model::pads::note_name(value.round().clamp(0.0, 127.0) as u8),
    }
}

/// The key a note's name ("c4", "f#2", "bb1") says, as MIDI numbers it (middle C is C4).
pub(crate) fn note_of(text: &str) -> Option<u8> {
    let text = text.trim().to_lowercase().replace('♯', "#").replace('♭', "b");
    let mut chars = text.chars().peekable();
    let base = match chars.next()? {
        'c' => 0,
        'd' => 2,
        'e' => 4,
        'f' => 5,
        'g' => 7,
        'a' => 9,
        'b' => 11,
        _ => return None,
    };
    let shift = match chars.peek() {
        Some('#') => {
            chars.next();
            1
        }
        Some('b') => {
            chars.next();
            -1
        }
        _ => 0,
    };
    let octave: i32 = chars.collect::<String>().parse().ok()?;
    u8::try_from((octave + 1) * 12 + base + shift).ok().filter(|n| *n <= 127)
}

fn hz_text(hz: f64) -> String {
    if hz >= 10_000.0 {
        format!("{:.1} kHz", hz / 1000.0)
    } else if hz >= 1000.0 {
        format!("{:.2} kHz", hz / 1000.0)
    } else if hz >= 100.0 {
        format!("{hz:.0} Hz")
    } else {
        format!("{hz:.1} Hz")
    }
}

/// A value typed for `desc`: a number in its unit, or with another unit said ("1.2k",
/// "1.5 kHz", "1 s" for milliseconds, "4:1"), "on"/"off", or the start of a choice's name.
pub(crate) fn parse_value(desc: &ParamDesc, text: &str) -> Option<f64> {
    let text = text.trim().to_lowercase().replace('−', "-");
    match desc.unit {
        Unit::Toggle => {
            return match text.as_str() {
                "on" | "1" | "yes" => Some(1.0),
                "off" | "0" | "no" => Some(0.0),
                _ => None,
            };
        }
        Unit::Choice(names) => {
            // A note value may be said in words ("1/8 dotted", "1/16 triplet") and without
            // its space; one said whole is taken before one it starts ("1/8" is not "1/8 T").
            let plain = |name: &str| name.to_lowercase().replace("dotted", "d").replace("triplet", "t").replace(' ', "");
            let typed = plain(&text);
            if let Some(n) = names.iter().position(|name| plain(name) == typed) {
                return Some(n as f64);
            }
            if let Some(n) = names.iter().position(|name| plain(name).starts_with(&typed) && !typed.is_empty()) {
                return Some(n as f64);
            }
            let n: f64 = text.parse().ok()?;
            return (n >= 0.0 && (n as usize) < names.len()).then_some(n.round());
        }
        // A key by its name ("C3", "f#2") or its number.
        Unit::Note => {
            if let Ok(n) = text.parse::<f64>() {
                return Some(n.round().clamp(desc.min, desc.max));
            }
            return note_of(&text).map(|n| (n as f64).clamp(desc.min, desc.max));
        }
        _ => {}
    }
    if (desc.unit == Unit::Db && (text == "-inf" || text == "-∞")) || text == "off" {
        return Some(desc.min);
    }
    let end = text.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+')).unwrap_or(text.len());
    let (number, unit) = text.split_at(end);
    let number: f64 = number.parse().ok()?;
    let unit = unit.trim().trim_end_matches(":1");
    let scale = match (desc.unit, unit) {
        (_, "") => 1.0,
        (Unit::Hz, "k" | "khz") => 1000.0,
        (Unit::Hz, "hz") => 1.0,
        (Unit::Ms, "s") => 1000.0,
        (Unit::Ms, "ms") => 1.0,
        (Unit::Seconds, "s") => 1.0,
        (Unit::Seconds, "ms") => 0.001,
        (Unit::Db, "db") | (Unit::Percent, "%") | (Unit::Ratio, ":1") | (Unit::DbPerOctave, "db/oct") => 1.0,
        (Unit::Semitones, "st") => 1.0,
        _ => return None,
    };
    Some((number * scale).clamp(desc.min, desc.max))
}

/// An EQ's picture: frequency left to right on octaves, gain up, ±`SPAN` dB.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Plot {
    pub rect: Rect,
}

const LOW_HZ: f64 = 20.0;
const HIGH_HZ: f64 = 20_000.0;
const SPAN_DB: f64 = 24.0;
/// The spectrum behind the curve runs from here to 0 dBFS, bottom to top.
const SPECTRUM_FLOOR: f32 = -96.0;

impl Plot {
    pub fn x(&self, freq: f64) -> f32 {
        let part = (freq.max(1.0) / LOW_HZ).ln() / (HIGH_HZ / LOW_HZ).ln();
        self.rect.left() + self.rect.width() * part as f32
    }

    pub fn freq(&self, x: f32) -> f64 {
        LOW_HZ * (HIGH_HZ / LOW_HZ).powf(((x - self.rect.left()) / self.rect.width()) as f64)
    }

    pub fn y(&self, db: f64) -> f32 {
        self.rect.center().y - (db / SPAN_DB) as f32 * self.rect.height() * 0.5
    }

    pub fn db(&self, y: f32) -> f64 {
        (self.rect.center().y - y) as f64 / (self.rect.height() * 0.5) as f64 * SPAN_DB
    }
}

/// The EQ's plot within its picture: room left for the scale's numbers below.
pub(crate) fn eq_plot(view: Rect) -> Plot {
    Plot { rect: Rect::from_min_max(view.min + vec2(2.0, 4.0), view.max - vec2(2.0, 14.0)) }
}

/// Where each band's handle is: at its frequency, and at its gain where it has one.
pub(crate) fn eq_handles(plot: &Plot, bands: &[eq::BandSettings]) -> Vec<Pos2> {
    bands
        .iter()
        .map(|b| {
            let db = if eq::has_gain(b.kind) { b.gain } else { 0.0 };
            pos2(plot.x(b.freq), plot.y(db.clamp(-SPAN_DB, SPAN_DB)))
        })
        .collect()
}

/// The band whose handle is under `p`: the nearest within reach, the later on top.
pub(crate) fn eq_band_at(plot: &Plot, bands: &[eq::BandSettings], p: Pos2) -> Option<usize> {
    let handles = eq_handles(plot, bands);
    let near = |b: &usize| (handles[*b] - p).length();
    (0..bands.len()).rev().filter(|b| near(b) <= 9.0).min_by(|a, b| near(a).total_cmp(&near(b)))
}

/// A band's handle: a dot in its colour with its number, a ring while the band is off. The
/// heading of the band's rows has one too, so that rows and handle are seen to belong.
pub(crate) fn band_dot(painter: &Painter, t: &Theme, at: Pos2, band: usize, on: bool, radius: f32) {
    let colour = band_colour(t, band);
    if on {
        painter.circle_filled(at, radius, colour);
    } else {
        painter.circle_filled(at, radius, t.bg);
        painter.circle_stroke(at, radius, Stroke::new(1.0, colour));
    }
    let number_ink = if on { t.bg } else { colour };
    painter.text(at, Align2::CENTER_CENTER, (band + 1).to_string(), FontId::proportional(9.0), number_ink);
}

/// A band's colour: the track palette's, in order.
pub(crate) fn band_colour(t: &Theme, band: usize) -> Color32 {
    let [r, g, b] = t.palette(band);
    Color32::from_rgb(r, g, b)
}

/// The curve of `bands` across `plot`, a point every two points.
fn curve(plot: &Plot, bands: &[eq::BandSettings], rate: f64) -> Vec<Pos2> {
    let (left, right) = (plot.rect.left(), plot.rect.right());
    let mut points = Vec::new();
    let mut x = left;
    while x <= right + 0.5 {
        let db = eq::response_db(bands, plot.freq(x), rate).clamp(-SPAN_DB * 1.4, SPAN_DB * 1.4);
        points.push(pos2(x.min(right), plot.y(db)));
        x += 2.0;
    }
    points
}

/// A spectrum as a filled shape from the foot of `rect`, with its peaks as a line.
#[allow(clippy::too_many_arguments)]
fn draw_spectrum(painter: &Painter, t: &Theme, rect: Rect, plot: &Plot, spectrum: &Spectrum, rate: f64, slope: f64, peaks: bool) {
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    let y = |db: f32| {
        let part = ((db - SPECTRUM_FLOOR) / -SPECTRUM_FLOOR).clamp(0.0, 1.0);
        rect.bottom() - rect.height() * part
    };
    let step = 2.0;
    let mut tops = Vec::new();
    let mut peak_line = Vec::new();
    let mut x = rect.left();
    while x <= rect.right() {
        let (from, to) = (plot.freq(x - step * 0.5), plot.freq(x + step * 0.5));
        tops.push(pos2(x, y(Spectrum::level_between(&spectrum.db, from, to, rate, slope))));
        peak_line.push(pos2(x, y(Spectrum::level_between(&spectrum.peak, from, to, rate, slope))));
        x += step;
    }
    let fill = t.faint.gamma_multiply(0.45);
    // Thin columns: a convex polygon each, as egui fills only those well.
    for pair in tops.windows(2) {
        let quad = vec![pair[0], pair[1], pos2(pair[1].x, rect.bottom()), pos2(pair[0].x, rect.bottom())];
        painter.add(Shape::convex_polygon(quad, fill, Stroke::NONE));
    }
    painter.add(Shape::line(tops, Stroke::new(1.0, t.faint)));
    if peaks {
        painter.add(Shape::line(peak_line, Stroke::new(1.0, t.faint.gamma_multiply(0.6))));
    }
}

/// The frequency grid: a line at every decade and its multiples, numbers at a few.
fn frequency_grid(painter: &Painter, t: &Theme, plot: &Plot, labels_at: f32) {
    for decade in [10.0, 100.0, 1000.0, 10_000.0] {
        for m in 1..10 {
            let f = decade * m as f64;
            if !(LOW_HZ..=HIGH_HZ).contains(&f) {
                continue;
            }
            let x = plot.x(f);
            let ink = if m == 1 { t.line } else { t.line.gamma_multiply(0.5) };
            painter.line_segment([pos2(x, plot.rect.top()), pos2(x, plot.rect.bottom())], Stroke::new(1.0, ink));
        }
    }
    for (f, label) in [(50.0, "50"), (100.0, "100"), (500.0, "500"), (1000.0, "1k"), (5000.0, "5k"), (10_000.0, "10k")] {
        painter.text(pos2(plot.x(f), labels_at), Align2::CENTER_TOP, label, FontId::proportional(9.0), t.faint);
    }
}

/// The EQ: its curve and band handles over the spectrum of its output.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_eq(
    painter: &Painter,
    t: &Theme,
    view: Rect,
    bands: &[eq::BandSettings],
    rate: f64,
    spectrum: Option<&Spectrum>,
    held: Option<usize>,
    bypassed: bool,
) {
    let plot = eq_plot(view);
    painter.rect_filled(plot.rect, 3.0, t.bg);
    if let Some(spectrum) = spectrum {
        draw_spectrum(painter, t, plot.rect, &plot, spectrum, rate, 4.5, false);
    }
    frequency_grid(painter, t, &plot, plot.rect.bottom() + 2.0);
    for db in [-18.0, -12.0, -6.0, 6.0, 12.0, 18.0] {
        let y = plot.y(db);
        painter
            .line_segment([pos2(plot.rect.left(), y), pos2(plot.rect.right(), y)], Stroke::new(1.0, t.line.gamma_multiply(0.5)));
        let label = if db > 0.0 { format!("+{db:.0}") } else { format!("{db:.0}").replace('-', "−") };
        painter.text(pos2(plot.rect.left() + 2.0, y), Align2::LEFT_CENTER, label, FontId::proportional(8.0), t.faint);
    }
    let zero = plot.y(0.0);
    painter.line_segment([pos2(plot.rect.left(), zero), pos2(plot.rect.right(), zero)], Stroke::new(1.0, t.line));
    let clip = painter.with_clip_rect(plot.rect.intersect(painter.clip_rect()));
    // Each band's own response, faint, then the whole curve.
    let shaped = |b: &eq::BandSettings| b.on && (!eq::has_gain(b.kind) || b.gain != 0.0);
    for (b, band) in bands.iter().enumerate().filter(|(_, b)| shaped(b)) {
        let one = curve(&plot, std::slice::from_ref(band), rate);
        clip.add(Shape::line(one, Stroke::new(1.0, band_colour(t, b).gamma_multiply(0.35))));
    }
    let ink = if bypassed { t.dim } else { t.text };
    clip.add(Shape::line(curve(&plot, bands, rate), Stroke::new(1.6, ink)));
    for (b, (at, band)) in eq_handles(&plot, bands).into_iter().zip(bands).enumerate() {
        let held = held == Some(b);
        let radius = if held { 7.0 } else { 6.0 };
        band_dot(painter, t, at, b, band.on, radius);
        if held {
            painter.circle_stroke(at, radius + 2.0, Stroke::new(1.5, t.accent));
        }
    }
    painter.rect_stroke(plot.rect, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
}

/// The thumbnail of a strip's first EQ, or a calm invitation to add one.
pub(crate) fn draw_eq_thumbnail(painter: &Painter, t: &Theme, rect: Rect, bands: Option<(&[eq::BandSettings], bool)>) {
    painter.rect_filled(rect, 3.0, t.meter_back);
    let plot = Plot { rect: rect.shrink2(vec2(2.0, 3.0)) };
    let zero = plot.y(0.0);
    match bands {
        Some((bands, bypassed)) => {
            painter.line_segment([pos2(plot.rect.left(), zero), pos2(plot.rect.right(), zero)], Stroke::new(1.0, t.line));
            let clip = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
            let ink = if bypassed { t.faint } else { t.dim };
            clip.add(Shape::line(curve(&plot, bands, 48_000.0), Stroke::new(1.2, ink)));
        }
        None => {
            painter.text(rect.center(), Align2::CENTER_CENTER, "+ EQ", FontId::proportional(9.0), t.faint);
        }
    }
}

/// A gain reduction as a bar falling from 0 down a scale of `most` dB, with its number.
fn reduction_bar(painter: &Painter, t: &Theme, rect: Rect, reduction: f32, most: f32, vertical: bool) {
    painter.rect_filled(rect, 2.0, t.meter_back);
    let part = (-reduction / most).clamp(0.0, 1.0);
    let lit = if vertical {
        Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + rect.height() * part))
    } else {
        Rect::from_min_max(pos2(rect.right() - rect.width() * part, rect.top()), rect.max)
    };
    if part > 0.0 {
        painter.rect_filled(lit, 2.0, t.accent);
    }
}

fn reduction_text(reduction: f32) -> String {
    if reduction > -0.05 { "0.0 dB".into() } else { format!("{} dB", db_text(reduction as f64)) }
}

/// The compressor: its static curve with the detector's level as a dot on it, and the
/// gain reduction as a bar.
pub(crate) fn draw_compressor(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64, readout: Option<&Readout>) {
    let side = (view.height() - 16.0).min(view.width() - 60.0);
    let square = Rect::from_min_size(view.min + vec2(2.0, 2.0), vec2(side, side));
    painter.rect_filled(square, 3.0, t.bg);
    let low = -60.0;
    let to = |db: f64| ((db - low) / -low).clamp(0.0, 1.0) as f32;
    let at = |input: f64, output: f64| {
        pos2(square.left() + square.width() * to(input), square.bottom() - square.height() * to(output))
    };
    for db in [-48.0, -36.0, -24.0, -12.0] {
        let p = at(db, db);
        let faint = Stroke::new(1.0, t.line.gamma_multiply(0.5));
        painter.line_segment([pos2(p.x, square.top()), pos2(p.x, square.bottom())], faint);
        painter.line_segment([pos2(square.left(), p.y), pos2(square.right(), p.y)], faint);
    }
    painter.line_segment([at(low, low), at(0.0, 0.0)], Stroke::new(1.0, t.line));
    let (threshold, ratio, knee) = (value(compressor::THRESHOLD), value(compressor::RATIO), value(compressor::KNEE));
    let points: Vec<Pos2> = (0..=60)
        .map(|i| {
            let x = low + i as f64;
            at(x, compressor::curve(x, threshold, ratio, knee))
        })
        .collect();
    painter.add(Shape::line(points, Stroke::new(1.6, t.text)));
    let tp = at(threshold, threshold);
    painter.line_segment([pos2(tp.x, square.bottom() - 4.0), pos2(tp.x, square.bottom())], Stroke::new(1.5, t.accent));
    painter.rect_stroke(square, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    painter.text(pos2(square.left(), square.bottom() + 2.0), Align2::LEFT_TOP, "−60", FontId::proportional(8.0), t.faint);
    painter.text(pos2(square.right(), square.bottom() + 2.0), Align2::RIGHT_TOP, "0 dB in", FontId::proportional(8.0), t.faint);

    let (reduction, input) = readout.map_or((0.0, -200.0), |r| (r.get(compressor::REDUCTION), r.get(compressor::INPUT)));
    if input > low as f32 {
        let x = input as f64;
        painter.circle_filled(at(x, compressor::curve(x, threshold, ratio, knee)), 3.5, t.accent);
    }
    let meter = Rect::from_min_max(pos2(square.right() + 14.0, square.top()), pos2(square.right() + 24.0, square.bottom()));
    reduction_bar(painter, t, meter, reduction, 24.0, true);
    for db in [0.0, -6.0, -12.0, -18.0, -24.0] {
        let y = meter.top() + meter.height() * (-db / 24.0) as f32;
        painter.text(
            pos2(meter.right() + 3.0, y),
            Align2::LEFT_CENTER,
            format!("{}", -db as i32),
            FontId::proportional(8.0),
            t.faint,
        );
    }
    painter.text(pos2(meter.center().x, square.bottom() + 2.0), Align2::CENTER_TOP, "GR", FontId::proportional(8.0), t.faint);
    painter.text(
        pos2(view.right() - 2.0, view.top() + 2.0),
        Align2::RIGHT_TOP,
        reduction_text(reduction),
        FontId::monospace(10.0),
        if reduction < -0.05 { t.accent } else { t.dim },
    );
}

/// The limiter: its gain reduction across, with its number.
pub(crate) fn draw_limiter(painter: &Painter, t: &Theme, view: Rect, readout: Option<&Readout>) {
    let reduction = readout.map_or(0.0, |r| r.get(limiter::REDUCTION));
    let bar = Rect::from_min_max(pos2(view.left() + 2.0, view.top() + 20.0), pos2(view.right() - 2.0, view.top() + 30.0));
    painter.text(
        pos2(view.left() + 2.0, view.top() + 9.0),
        Align2::LEFT_CENTER,
        "Gain reduction",
        FontId::proportional(10.0),
        t.dim,
    );
    painter.text(
        pos2(view.right() - 2.0, view.top() + 9.0),
        Align2::RIGHT_CENTER,
        reduction_text(reduction),
        FontId::monospace(10.0),
        if reduction < -0.05 { t.accent } else { t.dim },
    );
    reduction_bar(painter, t, bar, reduction, 24.0, false);
    for db in [0.0f32, -6.0, -12.0, -18.0, -24.0] {
        let x = bar.right() - bar.width() * (-db / 24.0);
        painter.line_segment([pos2(x, bar.bottom() + 1.0), pos2(x, bar.bottom() + 4.0)], Stroke::new(1.0, t.faint));
        let align = if db == 0.0 {
            Align2::RIGHT_TOP
        } else if db == -24.0 {
            Align2::LEFT_TOP
        } else {
            Align2::CENTER_TOP
        };
        painter.text(
            pos2(x, bar.bottom() + 5.0),
            align,
            format!("{}", db as i32).replace('-', "−"),
            FontId::proportional(8.0),
            t.faint,
        );
    }
}

/// The reverb's decay as a sketch: the level of lows and of highs falling over time, after
/// the pre-delay, on a dB scale where an exponential decay is a straight line. Frozen, both
/// fall a little way and then hold.
pub(crate) fn draw_reverb(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64) {
    let ids = [reverb::DECAY, reverb::PREDELAY, reverb::DAMPING, reverb::FREEZE];
    draw_tail(painter, t, view, ids.map(value));
}

/// The plate's decay, drawn as the reverb's.
pub(crate) fn draw_plate(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64) {
    draw_tail(painter, t, view, [plate::DECAY, plate::PREDELAY, plate::DAMPING, plate::FREEZE].map(value));
}

fn draw_tail(painter: &Painter, t: &Theme, view: Rect, [decay, predelay, damping, freeze]: [f64; 4]) {
    let area = Rect::from_min_max(view.min + vec2(2.0, 2.0), view.max - vec2(2.0, 14.0));
    painter.rect_filled(area, 3.0, t.bg);
    let predelay = predelay / 1000.0;
    let frozen = freeze >= 0.5;
    // Twice the longest decay there is room for: long ones run off the end, as they do.
    let span = (predelay + decay * 1.2).clamp(0.5, 24.0);
    let x = |secs: f64| area.left() + area.width() * (secs / span).min(1.0) as f32;
    let y = |db: f64| area.top() + area.height() * (-db / 60.0).clamp(0.0, 1.0) as f32;
    let highs = decay * (1.0 - 0.85 * damping / 100.0);
    // Frozen a third of the way along: what rang then holds.
    let held = predelay + (span - predelay) / 3.0;
    for (rt, ink) in [(decay, t.text), (highs, t.dim)] {
        let mut points = vec![pos2(area.left(), y(-60.0)), pos2(x(predelay), y(-60.0)), pos2(x(predelay), y(0.0))];
        if frozen {
            let level = -60.0 * (held - predelay) / rt.max(0.05);
            points.extend([pos2(x(held), y(level)), pos2(area.right(), y(level))]);
            // Named over its own line where it holds.
            let name = if rt == decay { "lows" } else { "highs" };
            painter.text(pos2(area.right() - 4.0, y(level) - 1.0), Align2::RIGHT_BOTTOM, name, FontId::proportional(8.0), ink);
        } else {
            points.push(pos2(x(predelay + rt), y(-60.0)));
        }
        painter.with_clip_rect(area).add(Shape::line(points, Stroke::new(1.4, ink)));
    }
    if frozen {
        dashed_line(painter, x(held), area.top() + 2.0, area.bottom() - 2.0, t.accent);
    }
    painter.rect_stroke(area, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let small = FontId::proportional(8.0);
    painter.text(pos2(area.left(), area.bottom() + 2.0), Align2::LEFT_TOP, "0", small.clone(), t.faint);
    painter.text(pos2(area.right(), area.bottom() + 2.0), Align2::RIGHT_TOP, format!("{span:.1} s"), small.clone(), t.faint);
    if frozen {
        painter.text(
            pos2(area.left() + 6.0, area.bottom() - 3.0),
            Align2::LEFT_BOTTOM,
            "Frozen",
            FontId::monospace(9.0),
            t.accent,
        );
    } else {
        painter.text(pos2(area.right() - 4.0, area.top() + 4.0), Align2::RIGHT_TOP, "lows", small.clone(), t.text);
        painter.text(pos2(area.right() - 4.0, area.top() + 14.0), Align2::RIGHT_TOP, "highs", small, t.dim);
    }
}

/// A vertical line in dashes, where a tail was frozen.
fn dashed_line(painter: &Painter, x: f32, top: f32, bottom: f32, ink: Color32) {
    let mut at = top;
    while at < bottom {
        painter.line_segment([pos2(x, at), pos2(x, (at + 2.0).min(bottom))], Stroke::new(1.0, ink));
        at += 5.0;
    }
}

/// The shimmer's tail over time and pitch: the sound itself on its own row, then each step
/// it climbs on the next, later and fainter by how much comes back. Frozen, every row holds.
pub(crate) fn draw_shimmer(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64) {
    let area = Rect::from_min_max(view.min + vec2(2.0, 2.0), view.max - vec2(2.0, 14.0));
    painter.rect_filled(area, 3.0, t.bg);
    let decay = value(shimmer::DECAY);
    let amount = (value(shimmer::SHIMMER) / 100.0).clamp(0.0, 1.0);
    let pitch = value(shimmer::PITCH).round().clamp(0.0, (shimmer::STEPS.len() - 1) as f64) as usize;
    let step = shimmer::STEPS[pitch];
    let frozen = value(shimmer::FREEZE) >= 0.5;
    let span = (decay * 1.5).clamp(1.0, 40.0);
    let plot = Rect::from_min_max(pos2(area.left() + 26.0, area.top() + 24.0), pos2(area.right() - 6.0, area.bottom() - 8.0));
    let x = |secs: f64| plot.left() + plot.width() * (secs / span).clamp(0.0, 1.0) as f32;
    // The sound's row at the foot when it climbs, at the top when it falls.
    let rows = 3;
    let row_y = |k: usize| {
        let k = if step > 0.0 { k } else { rows - 1 - k };
        plot.bottom() - plot.height() * k as f32 / (rows - 1) as f32
    };
    let held = span / 3.0;
    for k in 0..rows {
        let y = row_y(k);
        let semis = step * k as f64;
        let name = if k == 0 { "0".to_string() } else { format!("{}{}", if semis > 0.0 { "+" } else { "−" }, semis.abs()) };
        painter.line_segment([pos2(plot.left(), y), pos2(plot.right(), y)], Stroke::new(1.0, t.line.gamma_multiply(0.5)));
        small(painter, t, pos2(area.left() + 4.0, y), Align2::LEFT_CENTER, name);
        // Each step up starts later, is quieter, and lasts a little longer.
        let level = if k == 0 { 1.0 } else { (amount * 0.9).powi(k as i32) };
        if level < 0.02 {
            continue;
        }
        let start = decay * 0.12 * k as f64;
        let length = decay * (1.0 + 0.3 * k as f64);
        let thick = 7.0 * level.sqrt() as f32;
        let ink = t.accent.gamma_multiply((0.35 + 0.65 * level) as f32);
        let mut secs = start;
        while secs < span {
            let into = secs - start;
            let rise = (into / (decay * 0.08).max(0.02)).min(1.0);
            let shown = if frozen && secs > held { held - start } else { into };
            let fall = (1.0 - shown / length).max(0.0);
            let h = thick * (rise * fall) as f32;
            if h > 0.3 {
                let at = x(secs);
                painter.rect_filled(Rect::from_min_max(pos2(at, y - h), pos2(at + 2.0, y + h)), 0.0, ink);
            }
            secs += span / plot.width() as f64 * 2.0;
        }
    }
    if frozen {
        dashed_line(painter, x(held), plot.top() - 8.0, area.bottom() - 2.0, t.accent);
    }
    painter.rect_stroke(area, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    small(painter, t, pos2(plot.left(), area.bottom() + 2.0), Align2::LEFT_TOP, "0");
    small(painter, t, pos2(area.right(), area.bottom() + 2.0), Align2::RIGHT_TOP, format!("{span:.1} s"));
    let said = format!("{}{} st · {:.0} %", if step > 0.0 { "+" } else { "−" }, step.abs(), amount * 100.0);
    let (said, ink) = if frozen { (format!("Frozen · {said}"), t.accent) } else { (said, t.dim) };
    painter.text(pos2(area.right() - 4.0, area.top() + 3.0), Align2::RIGHT_TOP, said, FontId::monospace(9.0), ink);
}

/// The gated reverb: the room's level as it would die away, filled while the gate holds it
/// open after a hit and cut over the release, the rest of the room dashed; the length it
/// holds for at the top right, and *Open* while it is.
pub(crate) fn draw_gated(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64, readout: Option<&Readout>) {
    let area = Rect::from_min_max(view.min + vec2(2.0, 2.0), view.max - vec2(2.0, 14.0));
    painter.rect_filled(area, 3.0, t.bg);
    let ms = readout
        .map(|r| r.get(gated::LENGTH_MS) as f64)
        .filter(|ms| *ms > 0.0)
        .unwrap_or_else(|| delay::time_ms(value(gated::NOTE), value(gated::LENGTH), 120.0));
    let (release, decay) = (value(gated::RELEASE), value(gated::DECAY) * 1000.0);
    let span = (ms * 2.0 + release).max(600.0);
    let plot = area.shrink2(vec2(6.0, 6.0));
    let x = |at: f64| plot.left() + plot.width() * (at / span).clamp(0.0, 1.0) as f32;
    // The room's level on a dB scale: a straight fall of 60 dB over its decay.
    let room = |at: f64| -60.0 * at / decay.max(1.0);
    let y = |db: f64| plot.top() + plot.height() * (-db / 60.0).clamp(0.0, 1.0) as f32;
    let mut held = vec![pos2(x(0.0), plot.bottom())];
    let steps = 48;
    for k in 0..=steps {
        let at = ms * k as f64 / steps as f64;
        held.push(pos2(x(at), y(room(at))));
    }
    held.push(pos2(x(ms + release), plot.bottom()));
    painter.add(Shape::convex_polygon(held.clone(), t.accent.gamma_multiply(0.22), Stroke::NONE));
    painter.add(Shape::line(held, Stroke::new(1.4, t.accent)));
    // What the gate cut off.
    let mut at = ms;
    while at < span {
        let next = (at + span / 60.0).min(span);
        painter.line_segment([pos2(x(at), y(room(at))), pos2(x(next), y(room(next)))], Stroke::new(1.0, t.dim));
        at = next + span / 60.0;
    }
    dashed_line(painter, x(ms), plot.top(), plot.bottom(), t.line);
    painter.rect_stroke(area, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    small(painter, t, pos2(area.left(), area.bottom() + 2.0), Align2::LEFT_TOP, "0");
    let span_text = if span >= 1000.0 { format!("{:.1} s", span / 1000.0) } else { format!("{span:.0} ms") };
    small(painter, t, pos2(area.right(), area.bottom() + 2.0), Align2::RIGHT_TOP, span_text);
    let note = value(gated::NOTE).round() as usize;
    let time = format!("{ms:.0} ms");
    let said = match delay::NOTES.get(note).filter(|_| note > 0) {
        Some(name) => format!("{name} · {time}"),
        None => time,
    };
    painter.text(pos2(area.right() - 4.0, area.top() + 3.0), Align2::RIGHT_TOP, said, FontId::monospace(9.0), t.dim);
    if readout.is_some_and(|r| r.get(gated::OPEN) > 0.5) {
        painter.text(pos2(area.left() + 6.0, area.top() + 3.0), Align2::LEFT_TOP, "Open", FontId::monospace(9.0), t.meter);
    }
}

/// The reverse reverb: four hits, each the length apart, and behind each its swell rising
/// to the next and stopping dead there; the length at the top right.
pub(crate) fn draw_reverse(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64, readout: Option<&Readout>) {
    let area = Rect::from_min_max(view.min + vec2(2.0, 2.0), view.max - vec2(2.0, 14.0));
    painter.rect_filled(area, 3.0, t.bg);
    let ms = readout
        .map(|r| r.get(reverse::LENGTH_MS) as f64)
        .filter(|ms| *ms > 0.0)
        .unwrap_or_else(|| delay::time_ms(value(reverse::NOTE), value(reverse::LENGTH), 120.0));
    let (decay, even) = (value(reverse::DECAY) * 1000.0, value(reverse::CURVE) >= 0.5);
    let span = ms * 4.0;
    // Room above the swells for the length.
    let plot = Rect::from_min_max(area.min + vec2(6.0, 16.0), area.max - vec2(6.0, 6.0));
    let x = |at: f64| plot.left() + plot.width() * (at / span).clamp(0.0, 1.0) as f32;
    let y = |db: f64| plot.top() + plot.height() * (-db / 48.0).clamp(0.0, 1.0) as f32;
    // The swell's level a share `f` of the way to its end, dB.
    let level = |f: f64| if even { 20.0 * f.max(1e-3).log10() } else { -60.0 * (1.0 - f) * ms / decay.max(1.0) };
    for hit in 0..4 {
        let start = ms * hit as f64;
        let mut swell = vec![pos2(x(start), plot.bottom())];
        let steps = 32;
        for k in 1..=steps {
            let f = k as f64 / steps as f64;
            swell.push(pos2(x(start + ms * f), y(level(f))));
        }
        swell.push(pos2(x(start + ms), plot.bottom()));
        painter.add(Shape::convex_polygon(swell.clone(), t.accent.gamma_multiply(0.22), Stroke::NONE));
        painter.add(Shape::line(swell, Stroke::new(1.4, t.accent)));
        painter.line_segment([pos2(x(start), plot.top()), pos2(x(start), plot.bottom())], Stroke::new(1.4, t.text));
    }
    painter.rect_stroke(area, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    small(painter, t, pos2(area.left(), area.bottom() + 2.0), Align2::LEFT_TOP, "0");
    let span_text = if span >= 1000.0 { format!("{:.1} s", span / 1000.0) } else { format!("{span:.0} ms") };
    small(painter, t, pos2(area.right(), area.bottom() + 2.0), Align2::RIGHT_TOP, span_text);
    let note = value(reverse::NOTE).round() as usize;
    let time = if ms >= 1000.0 { format!("{:.2} s", ms / 1000.0) } else { format!("{ms:.0} ms") };
    let said = match delay::NOTES.get(note).filter(|_| note > 0) {
        Some(name) => format!("{name} · {time}"),
        None => time,
    };
    painter.text(pos2(area.right() - 4.0, area.top() + 3.0), Align2::RIGHT_TOP, said, FontId::monospace(9.0), t.dim);
}

/// The convolution's response as a waveform, mirrored, from the peaks it gives; what its
/// length no longer reaches dimmed; its name at the top left and how long it plays at the
/// top right. With Response: File, the file's name, or where to drop one while there is none.
pub(crate) fn draw_convolution(
    painter: &Painter,
    t: &Theme,
    view: Rect,
    value: &dyn Fn(u32) -> f64,
    readout: Option<&Readout>,
    file: Option<&str>,
) {
    let area = Rect::from_min_max(view.min + vec2(2.0, 2.0), view.max - vec2(2.0, 14.0));
    painter.rect_filled(area, 3.0, t.bg);
    let plot = Rect::from_min_max(area.min + vec2(6.0, 16.0), area.max - vec2(6.0, 4.0));
    let (secs, full) = readout.map_or((0.0, 0.0), |r| (r.get(convolution::SECS) as f64, r.get(convolution::FULL_SECS) as f64));
    if let Some(r) = readout.filter(|_| full > 0.0) {
        let middle = plot.center().y;
        let step = plot.width() / convolution::PEAKS as f32;
        for p in 0..convolution::PEAKS {
            // On a scale of dB, so that the tail shows: 48 dB from the middle to the edge.
            let peak = r.get(convolution::PEAKS_AT + p).max(1e-6);
            let reach = ((20.0 * peak.log10() + 48.0) / 48.0).clamp(0.0, 1.0) * plot.height() / 2.0;
            let x = plot.left() + step * (p as f32 + 0.5);
            let heard = (p as f64 + 0.5) / convolution::PEAKS as f64 <= secs / full;
            let ink = if heard { t.accent } else { t.faint };
            painter.line_segment([pos2(x, middle - reach), pos2(x, middle + reach)], Stroke::new(step.max(1.0) * 0.8, ink));
        }
    }
    painter.rect_stroke(area, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    small(painter, t, pos2(area.left(), area.bottom() + 2.0), Align2::LEFT_TOP, "0");
    if full > 0.0 {
        small(painter, t, pos2(area.right(), area.bottom() + 2.0), Align2::RIGHT_TOP, format!("{full:.1} s"));
    }
    let response = value(convolution::RESPONSE).round() as usize;
    let from_file = response == convolution::FILE;
    let file_name = file.map(|f| std::path::Path::new(f).file_name().map_or(f.to_string(), |n| n.to_string_lossy().into_owned()));
    let name = match (from_file, file_name) {
        (true, Some(name)) => name,
        _ => convolution::RESPONSES.get(response).copied().unwrap_or("").to_string(),
    };
    if from_file && full <= 0.0 {
        let hint = if file.is_some() { "The file could not be read" } else { "Drop a WAV file here" };
        painter.text(plot.center(), Align2::CENTER_CENTER, hint, FontId::proportional(11.0), t.dim);
    }
    let name_clip = Rect::from_min_max(area.min, pos2(area.right() - 56.0, area.max.y));
    painter.with_clip_rect(name_clip).text(
        pos2(area.left() + 6.0, area.top() + 3.0),
        Align2::LEFT_TOP,
        name,
        FontId::proportional(10.0),
        t.text,
    );
    let time = if secs >= 1.0 { format!("{secs:.2} s") } else { format!("{:.0} ms", secs * 1000.0) };
    if full > 0.0 {
        painter.text(pos2(area.right() - 4.0, area.top() + 3.0), Align2::RIGHT_TOP, time, FontId::monospace(9.0), t.dim);
    }
}

/// The spring's repeats over its first 0.6 s, each a chirp: across, when each pitch of it
/// arrives; up, the pitch, to the top of what a spring carries; fainter as they die. How
/// many springs and how long a trip takes at the top right.
pub(crate) fn draw_spring(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64) {
    let area = Rect::from_min_max(view.min + vec2(2.0, 2.0), view.max - vec2(2.0, 14.0));
    painter.rect_filled(area, 3.0, t.bg);
    let plot = Rect::from_min_max(area.min + vec2(6.0, 16.0), area.max - vec2(6.0, 4.0));
    let (decay, tension, drip) = (value(spring::DECAY), value(spring::TENSION), value(spring::DRIP));
    const SPAN: f64 = 0.6;
    let x = |secs: f64| plot.left() + plot.width() * (secs / SPAN) as f32;
    let y = |hz: f64| plot.bottom() - plot.height() * (hz / spring::TOP_HZ) as f32;
    for n in 1.. {
        if spring::arrival(tension, drip, 0.0, n) > SPAN {
            break;
        }
        let level = ((spring::repeat_db(decay, tension, drip, n) + 48.0) / 48.0).clamp(0.0, 1.0) as f32;
        let points: Vec<Pos2> = (0..=24)
            .map(|k| spring::TOP_HZ * k as f64 / 24.0)
            .map(|hz| pos2(x(spring::arrival(tension, drip, hz, n)), y(hz)))
            .collect();
        painter.with_clip_rect(plot).add(Shape::line(points, Stroke::new(1.4, t.accent.gamma_multiply(0.15 + 0.85 * level))));
    }
    painter.rect_stroke(area, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    small(painter, t, pos2(area.left(), area.bottom() + 2.0), Align2::LEFT_TOP, "0");
    small(painter, t, pos2(area.right(), area.bottom() + 2.0), Align2::RIGHT_TOP, "600 ms");
    let springs = value(spring::SPRINGS).round() as usize + 1;
    let trip = spring::arrival(tension, drip, 0.0, 1) * 1000.0;
    let said = format!("{springs} spring{} · {trip:.0} ms", if springs == 1 { "" } else { "s" });
    painter.text(pos2(area.right() - 4.0, area.top() + 3.0), Align2::RIGHT_TOP, said, FontId::monospace(9.0), t.dim);
}

/// The cloud's grains that sound now, as dots: across, how long ago each was taken (now
/// at the right, the spread at the left); up, how far it was moved, −12 to +24 st; each as
/// bright as its window is open. The grain and the density at the top right.
pub(crate) fn draw_cloud(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64, readout: Option<&Readout>) {
    let area = Rect::from_min_max(view.min + vec2(2.0, 2.0), view.max - vec2(2.0, 14.0));
    painter.rect_filled(area, 3.0, t.bg);
    let plot = Rect::from_min_max(area.min + vec2(8.0, 18.0), area.max - vec2(8.0, 6.0));
    let y = |semis: f32| plot.bottom() - plot.height() * ((semis + 12.0) / 36.0).clamp(0.0, 1.0);
    for semis in [-12.0, 0.0, 12.0, 24.0] {
        let ink = if semis == 0.0 { t.line } else { t.line.gamma_multiply(0.5) };
        painter.line_segment([pos2(plot.left(), y(semis)), pos2(plot.right(), y(semis))], Stroke::new(1.0, ink));
    }
    if let Some(r) = readout {
        let count = (r.get(cloud::COUNT) as usize).min(cloud::SHOWN);
        for g in 0..count {
            let at = cloud::GRAINS_AT + 3 * g;
            let (back, semis, open) = (r.get(at), r.get(at + 1), r.get(at + 2));
            let centre = pos2(plot.right() - plot.width() * back.clamp(0.0, 1.0), y(semis));
            painter.circle_filled(centre, 2.0 + 2.0 * open, t.accent.gamma_multiply(0.25 + 0.75 * open));
        }
    }
    painter.rect_stroke(area, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let spread = value(cloud::SPREAD);
    let spread_text = if spread >= 1000.0 { format!("{:.1} s ago", spread / 1000.0) } else { format!("{spread:.0} ms ago") };
    small(painter, t, pos2(area.left(), area.bottom() + 2.0), Align2::LEFT_TOP, spread_text);
    small(painter, t, pos2(area.right(), area.bottom() + 2.0), Align2::RIGHT_TOP, "now");
    let said = format!("{:.0} ms · {:.0}/s", value(cloud::GRAIN), value(cloud::DENSITY));
    let frozen = value(cloud::FREEZE) >= 0.5;
    let said = if frozen { format!("Frozen · {said}") } else { said };
    let ink = if frozen { t.accent } else { t.dim };
    painter.text(pos2(area.right() - 4.0, area.top() + 3.0), Align2::RIGHT_TOP, said, FontId::monospace(9.0), ink);
}

/// The analyser: its spectrum across the panel, on octaves, with its peaks held.
pub(crate) fn draw_analyser(
    painter: &Painter,
    t: &Theme,
    view: Rect,
    spectrum: Option<&Spectrum>,
    rate: f64,
    value: &dyn Fn(u32) -> f64,
) {
    let plot = Plot { rect: Rect::from_min_max(view.min + vec2(2.0, 4.0), view.max - vec2(2.0, 14.0)) };
    painter.rect_filled(plot.rect, 3.0, t.bg);
    frequency_grid(painter, t, &plot, plot.rect.bottom() + 2.0);
    for db in [-24.0f32, -48.0, -72.0] {
        let y = plot.rect.bottom() - plot.rect.height() * ((db - SPECTRUM_FLOOR) / -SPECTRUM_FLOOR);
        painter
            .line_segment([pos2(plot.rect.left(), y), pos2(plot.rect.right(), y)], Stroke::new(1.0, t.line.gamma_multiply(0.5)));
        painter.text(
            pos2(plot.rect.left() + 2.0, y),
            Align2::LEFT_BOTTOM,
            format!("{db:.0}").replace('-', "−"),
            FontId::proportional(8.0),
            t.faint,
        );
    }
    if let Some(spectrum) = spectrum {
        let (slope, hold) = (value(analyser::SLOPE), value(analyser::PEAK_HOLD) >= 0.5);
        draw_spectrum(painter, t, plot.rect, &plot, spectrum, rate, slope, hold);
    }
    painter.rect_stroke(plot.rect, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
}

/// A small label in the faint ink.
fn small(painter: &Painter, t: &Theme, at: Pos2, align: Align2, text: impl ToString) {
    painter.text(at, align, text.to_string(), FontId::proportional(8.0), t.faint);
}

/// The gate: the last 3 s of what its key heard, its threshold and where it closes, and its
/// gain over them, with a band along the foot while it was open.
pub(crate) fn draw_gate(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64, readout: Option<&Readout>) {
    let area = Rect::from_min_max(view.min + vec2(2.0, 2.0), view.max - vec2(2.0, 13.0));
    painter.rect_filled(area, 3.0, t.bg);
    let plot = Rect::from_min_max(area.min + vec2(0.0, 4.0), area.max - vec2(0.0, 9.0));
    let y = |db: f32| plot.bottom() - plot.height() * ((db + 80.0) / 80.0).clamp(0.0, 1.0);
    let (threshold, hysteresis, range) =
        (value(gate::THRESHOLD) as f32, value(gate::HYSTERESIS) as f32, value(gate::RANGE) as f32);
    // The pairs of the last 3 s that have been measured, oldest first.
    let shown = (3.0 / gate::HISTORY_SECS) as usize;
    let mut pairs = vec![0.0f32; 2 * gate::HISTORY];
    let measured = readout.map_or(0, |r| {
        r.latest(&mut pairs);
        (r.written() / 2) as usize
    });
    let pairs: Vec<(f32, f32)> = pairs.chunks(2).map(|p| (p[0], p[1])).collect();
    let pairs = &pairs[pairs.len() - shown.min(measured)..];
    let step = plot.width() / (shown - 1) as f32;
    let x = |k: usize| plot.right() - (pairs.len() - 1 - k) as f32 * step;
    let clip = painter.with_clip_rect(area.intersect(painter.clip_rect()));
    let fill = t.faint.gamma_multiply(0.45);
    for k in 1..pairs.len() {
        let (a, b) = (pos2(x(k - 1), y(pairs[k - 1].0)), pos2(x(k), y(pairs[k].0)));
        let quad = vec![a, b, pos2(b.x, plot.bottom()), pos2(a.x, plot.bottom())];
        clip.add(Shape::convex_polygon(quad, fill, Stroke::NONE));
    }
    let levels: Vec<Pos2> = (0..pairs.len()).map(|k| pos2(x(k), y(pairs[k].0))).collect();
    clip.add(Shape::line(levels, Stroke::new(1.0, t.faint)));
    let ty = y(threshold);
    clip.line_segment([pos2(plot.left(), ty), pos2(plot.right(), ty)], Stroke::new(1.0, t.accent));
    if hysteresis > 0.05 {
        let cy = y(threshold - hysteresis);
        let dashes = Shape::dashed_line(
            &[pos2(plot.left(), cy), pos2(plot.right(), cy)],
            Stroke::new(1.0, t.accent.gamma_multiply(0.7)),
            2.0,
            3.0,
        );
        clip.extend(dashes);
    }
    let gains: Vec<Pos2> = (0..pairs.len()).map(|k| pos2(x(k), y(pairs[k].1))).collect();
    clip.add(Shape::line(gains, Stroke::new(1.4, t.text)));
    // Along the foot, green where it was open, the fuller the more.
    let foot = Rect::from_min_max(pos2(plot.left(), plot.bottom() + 3.0), pos2(plot.right(), area.bottom() - 1.0));
    for (k, (_, gain)) in pairs.iter().enumerate() {
        if *gain > range + 0.5 {
            let open = if range < -0.5 { (1.0 - gain / range).clamp(0.0, 1.0) } else { 1.0 };
            let cell = Rect::from_min_max(pos2(x(k) - step, foot.top()), pos2(x(k), foot.bottom()));
            clip.rect_filled(cell, 0.0, t.meter.gamma_multiply(0.3 + 0.7 * open));
        }
    }
    painter.rect_stroke(area, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let open = readout.is_some_and(|r| r.get(gate::OPEN) >= 0.5);
    let (word, ink) = if open { ("Open", t.meter) } else { ("Closed", t.faint) };
    painter.text(pos2(area.right() - 4.0, area.top() + 3.0), Align2::RIGHT_TOP, word, FontId::proportional(9.0), ink);
    small(painter, t, pos2(area.left() + 3.0, ty - 1.0), Align2::LEFT_BOTTOM, db_text(threshold as f64).replace(".0", ""));
    small(painter, t, pos2(area.left(), area.bottom() + 2.0), Align2::LEFT_TOP, "−3 s");
    small(painter, t, pos2(area.right(), area.bottom() + 2.0), Align2::RIGHT_TOP, "now");
}

/// The delay: each repeat as a bar where it falls in time, as loud as it is on a scale of
/// 48 dB, the dry sound faint at 0; ping-pong's go up for left and down for right, and so
/// do a stereo delay's when the right side has its own time. Diffused repeats widen as they
/// go round; ducked ones are drawn at the level they are let through now, over a faint
/// outline of where they would be.
pub(crate) fn draw_delay(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64, readout: Option<&Readout>) {
    let area = Rect::from_min_max(view.min + vec2(2.0, 2.0), view.max - vec2(2.0, 13.0));
    painter.rect_filled(area, 3.0, t.bg);
    let ms =
        readout.map_or_else(|| delay::time_ms(value(delay::NOTE), value(delay::TIME), 120.0), |r| r.get(delay::TIME_MS) as f64);
    let right_ms = readout.map_or_else(|| delay::right_ms(value(delay::RIGHT), ms, 120.0), |r| r.get(delay::RIGHT_MS) as f64);
    let (feedback, mix, mode) = (value(delay::FEEDBACK) / 100.0, value(delay::MIX) / 100.0, value(delay::MODE).round() as usize);
    let diffuse = (value(delay::DIFFUSE) / 100.0) as f32;
    let ducked = readout.map_or(0.0, |r| r.get(delay::DUCKED_DB) as f64).min(0.0);
    let own_right = value(delay::RIGHT).round() > 0.0 && mode != 2;
    let longest = ms.max(right_ms);
    let span = if longest * 3.0 <= 2000.0 { 2000.0 } else { 4000.0f64.max(longest * 1.2) };
    let plot = area.shrink2(vec2(8.0, 6.0));
    let x = |ms: f64| plot.left() + plot.width() * (ms / span) as f32;
    let mid = plot.center().y;
    let reach = plot.height() * 0.5;
    let height = |gain: f64| reach * ((1.0 + 20.0 * gain.max(1e-6).log10() / 48.0) as f32).clamp(0.0, 1.0);
    let mut secs = 0.0;
    while secs * 1000.0 <= span + 1.0 {
        let gx = x(secs * 1000.0);
        let ink = if secs == 0.0 { t.line } else { t.line.gamma_multiply(0.5) };
        painter.line_segment([pos2(gx, area.top()), pos2(gx, area.bottom())], Stroke::new(1.0, ink));
        let label = if secs == 0.0 { "0".to_string() } else { format!("{secs} s") };
        small(painter, t, pos2(gx, area.bottom() + 2.0), Align2::CENTER_TOP, label);
        secs += if span > 2000.0 { 1.0 } else { 0.5 };
    }
    painter.line_segment([pos2(area.left(), mid), pos2(area.right(), mid)], Stroke::new(1.0, t.line));
    let (dry, wet) = delay::mix_gains(mix);
    let bar = |top: f32, bottom: f32, at: f32, half: f32, ink: Color32| {
        painter.rect_filled(Rect::from_min_max(pos2(at - half, top), pos2(at + half, bottom)), 1.0, ink);
    };
    if dry > 0.0 {
        let h = height(dry as f64);
        bar(mid - h, mid + h, x(0.0), 2.0, t.text.gamma_multiply(0.4));
    }
    // Each repeat: when it comes, how loud, which side (-1 up, 0 both, 1 down) and how many
    // times it has been round.
    let mut repeats: Vec<(f64, f64, i32, usize)> = Vec::new();
    match mode {
        1 => {
            let mut at = 0.0;
            for k in 0..64 {
                at += if k % 2 == 0 { ms } else { right_ms };
                repeats.push((at, feedback.powi(k), if k % 2 == 0 { -1 } else { 1 }, k as usize));
            }
        }
        _ if own_right => {
            for (side, time) in [(-1, ms), (1, right_ms)] {
                repeats.extend((0..64).map(|k| (time * (k + 1) as f64, feedback.powi(k), side, k as usize)));
            }
        }
        _ => repeats.extend((0..64).map(|k| (ms * (k + 1) as f64, feedback.powi(k), 0, k as usize))),
    }
    let duck = 10f64.powf(ducked / 20.0);
    for (at, gain, side, k) in repeats {
        let gain = wet as f64 * gain;
        if at > span || height(gain) < 0.5 {
            continue;
        }
        let ink = t.accent.gamma_multiply(1.0 - 0.08 * k.min(8) as f32);
        let half = 2.0 + diffuse * 0.6 * k.min(6) as f32;
        let span_of = |h: f32| match side {
            -1 => (mid - h, mid),
            1 => (mid, mid + h),
            _ => (mid - h, mid + h),
        };
        if ducked < -0.1 {
            let (top, bottom) = span_of(height(gain));
            let outline = Rect::from_min_max(pos2(x(at) - half, top), pos2(x(at) + half, bottom));
            painter.rect_stroke(outline, 1.0, Stroke::new(1.0, ink.gamma_multiply(0.4)), StrokeKind::Inside);
        }
        let (top, bottom) = span_of(height(gain * duck));
        bar(top, bottom, x(at), half, ink);
    }
    painter.rect_stroke(area, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let time_text = |ms: f64| if ms >= 1000.0 { format!("{:.2} s", ms / 1000.0) } else { format!("{ms:.0} ms") };
    let note = value(delay::NOTE).round() as usize;
    let right = value(delay::RIGHT).round() as usize;
    let note_name = delay::NOTES.get(note).filter(|_| note > 0);
    let said = if own_right || (mode == 1 && right > 0) {
        let left = note_name.map_or_else(|| time_text(ms), |n| n.to_string());
        format!("{left} · {}", delay::RIGHTS[right.min(delay::RIGHTS.len() - 1)])
    } else {
        match note_name {
            Some(name) => format!("{name} · {}", time_text(ms)),
            None => time_text(ms),
        }
    };
    painter.text(pos2(area.right() - 4.0, area.top() + 3.0), Align2::RIGHT_TOP, said, FontId::monospace(9.0), t.dim);
    if mode == 1 || own_right {
        small(painter, t, pos2(area.left() + 12.0, area.top() + 3.0), Align2::LEFT_TOP, "L ↑ R ↓");
    }
    if ducked < -0.1 {
        let word = format!("Ducked {} dB", db_text(ducked).replace(".0", ""));
        painter.text(pos2(area.right() - 4.0, area.bottom() - 3.0), Align2::RIGHT_BOTTOM, word, FontId::monospace(9.0), t.accent);
    }
}

/// The tape echo: the echoes of its heads over time, as loud as they are on 48 dB (held at
/// full scale where they run away), widening and dimming as the tape wears them; above, a
/// line that wavers as much as the speed does (the wow, or Analog's chorus).
pub(crate) fn draw_tape(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64, readout: Option<&Readout>) {
    let area = Rect::from_min_max(view.min + vec2(2.0, 2.0), view.max - vec2(2.0, 13.0));
    painter.rect_filled(area, 3.0, t.bg);
    let ms = readout.map_or_else(|| delay::time_ms(value(tape::NOTE), value(tape::TIME), 120.0), |r| r.get(tape::TIME_MS) as f64);
    let feedback = value(tape::FEEDBACK) / 100.0;
    let set = value(tape::HEADS).round() as usize;
    let (wow, age, analog) = (value(tape::WOW) / 100.0, value(tape::AGE) / 100.0, value(tape::CHARACTER) > 0.5);
    let span = if ms * 4.0 <= 3000.0 { 3000.0 } else { 6000.0f64.max(ms * 3.0) };
    let plot = Rect::from_min_max(pos2(area.left() + 8.0, area.top() + 26.0), pos2(area.right() - 8.0, area.bottom() - 4.0));
    let x = |ms: f64| plot.left() + plot.width() * (ms / span) as f32;
    let floor = plot.bottom();
    let height = |gain: f64| plot.height() * ((1.0 + 20.0 * gain.abs().max(1e-6).log10() / 48.0) as f32).clamp(0.0, 1.0);
    let mut secs = 0.0;
    while secs * 1000.0 <= span + 1.0 {
        let gx = x(secs * 1000.0);
        let ink = if secs == 0.0 { t.line } else { t.line.gamma_multiply(0.5) };
        painter.line_segment([pos2(gx, plot.top()), pos2(gx, area.bottom())], Stroke::new(1.0, ink));
        let label = if secs == 0.0 { "0".to_string() } else { format!("{secs} s") };
        small(painter, t, pos2(gx, area.bottom() + 2.0), Align2::CENTER_TOP, label);
        secs += if span > 3000.0 { 2.0 } else { 1.0 };
    }
    painter.line_segment([pos2(area.left(), floor), pos2(area.right(), floor)], Stroke::new(1.0, t.line));
    // The speed's waver, drawn over the time it wavers in: slow and uneven for tape, an even
    // sweep for Analog.
    let wy = area.top() + 18.0;
    let points: Vec<Pos2> = (0..=60)
        .map(|i| {
            let f = i as f64 / 60.0;
            use std::f64::consts::TAU;
            let wave = if analog { (TAU * 1.5 * f).sin() } else { 0.7 * (TAU * 2.2 * f).sin() + 0.3 * (TAU * 13.0 * f).sin() };
            pos2(plot.left() + plot.width() * f as f32, wy - (3.5 * wow * wave) as f32)
        })
        .collect();
    painter.add(Shape::line(points, Stroke::new(1.0, t.dim)));
    let (_, wet) = delay::mix_gains(value(tape::MIX) / 100.0);
    let h = plot.height().min(area.height());
    for (third, gain) in tape::echoes(tape::heads(set as f64), feedback, 60) {
        let at = ms * third as f64 / 3.0;
        let gain = wet as f64 * gain;
        if at > span || height(gain) < 0.5 {
            continue;
        }
        let pass = (third.saturating_sub(1) / 3).min(8) as f32;
        let half = 2.0 + pass * (0.3 + 0.5 * age as f32);
        let ink = t.accent.gamma_multiply(1.0 - 0.07 * pass);
        let top = floor - height(gain).min(h);
        painter.rect_filled(Rect::from_min_max(pos2(x(at) - half, top), pos2(x(at) + half, floor)), 1.0, ink);
    }
    painter.rect_stroke(area, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let heads = tape::HEAD_SETS[set.min(tape::HEAD_SETS.len() - 1)];
    let (said, ink) = if feedback > 1.0 {
        (format!("Runaway · {:.0} %", feedback * 100.0), t.accent)
    } else {
        (format!("heads {heads} · {:.0} %", feedback * 100.0), t.dim)
    };
    painter.text(pos2(area.right() - 4.0, area.top() + 3.0), Align2::RIGHT_TOP, said, FontId::monospace(9.0), ink);
    small(painter, t, pos2(area.left() + 4.0, area.top() + 3.0), Align2::LEFT_TOP, if analog { "chorus" } else { "wow" });
}

/// The pitch delay: each repeat as a block, across when it comes and up (or down) as far as
/// it has moved, fainter as it falls by the feedback; a row for each step.
pub(crate) fn draw_pitch_delay(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64, readout: Option<&Readout>) {
    let area = Rect::from_min_max(view.min + vec2(2.0, 2.0), view.max - vec2(2.0, 13.0));
    painter.rect_filled(area, 3.0, t.bg);
    let ms = readout.map_or_else(
        || delay::time_ms(value(pitch_delay::NOTE), value(pitch_delay::TIME), 120.0),
        |r| r.get(pitch_delay::TIME_MS) as f64,
    );
    let step = pitch_delay::step(value(pitch_delay::PITCH));
    let feedback = value(pitch_delay::FEEDBACK) / 100.0;
    let (_, wet) = delay::mix_gains(value(pitch_delay::MIX) / 100.0);
    let rows = 4;
    let span = ms * (rows as f64 + 0.6);
    let plot = Rect::from_min_max(pos2(area.left() + 30.0, area.top() + 24.0), pos2(area.right() - 8.0, area.bottom() - 8.0));
    let x = |ms: f64| plot.left() + plot.width() * (ms / span) as f32;
    // Up the picture for a step up, down for a step down: the sound itself on the line it starts on.
    let y = |k: usize| {
        let f = k as f32 / (rows - 1) as f32;
        if step > 0.0 { plot.bottom() - f * plot.height() } else { plot.top() + f * plot.height() }
    };
    for k in 0..rows {
        let row = y(k);
        painter
            .line_segment([pos2(plot.left() - 4.0, row), pos2(plot.right(), row)], Stroke::new(1.0, t.line.gamma_multiply(0.5)));
        let moved = step * k as f64;
        let label = if k == 0 { "0".to_string() } else { format!("{}{}", if moved > 0.0 { "+" } else { "−" }, moved.abs()) };
        small(painter, t, pos2(area.left() + 4.0, row), Align2::LEFT_CENTER, label);
    }
    let block = |at: f64, k: usize, gain: f64, ink: Color32| {
        let left = x(at);
        let w = (x(at + ms * 0.45) - left).max(4.0);
        let h = 4.0 + 4.0 * ((1.0 + 20.0 * gain.max(1e-6).log10() / 48.0) as f32).clamp(0.0, 1.0);
        painter.rect_filled(Rect::from_min_max(pos2(left, y(k) - h), pos2(left + w, y(k) + h)), 3.0, ink);
    };
    block(0.0, 0, 1.0, t.text.gamma_multiply(0.4));
    for k in 1..rows {
        let gain = wet as f64 * feedback.powi(k as i32 - 1);
        block(ms * k as f64, k, gain, t.accent.gamma_multiply(1.0 - 0.18 * (k - 1) as f32));
    }
    painter.rect_stroke(area, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let said = format!("{}{} st · {:.0} %", if step > 0.0 { "+" } else { "−" }, step.abs(), feedback * 100.0);
    painter.text(pos2(area.right() - 4.0, area.top() + 3.0), Align2::RIGHT_TOP, said, FontId::monospace(9.0), t.dim);
    let time = if ms >= 1000.0 { format!("{:.2} s", ms / 1000.0) } else { format!("{ms:.0} ms") };
    small(painter, t, pos2(x(ms), area.bottom() + 2.0), Align2::CENTER_TOP, time);
    small(painter, t, pos2(x(0.0), area.bottom() + 2.0), Align2::CENTER_TOP, "0");
}

/// The reverse delay: a hit, faint, and its slice coming back backwards one slice later,
/// swelling to its end, then its repeats, fainter by the feedback; each slice faded at its
/// ends by as much as Smooth says.
pub(crate) fn draw_reverse_delay(
    painter: &Painter,
    t: &Theme,
    view: Rect,
    value: &dyn Fn(u32) -> f64,
    readout: Option<&Readout>,
) {
    let area = Rect::from_min_max(view.min + vec2(2.0, 2.0), view.max - vec2(2.0, 13.0));
    painter.rect_filled(area, 3.0, t.bg);
    let ms = readout.map_or_else(
        || reverse_delay::slice_ms(value(reverse_delay::NOTE), value(reverse_delay::TIME), 120.0),
        |r| r.get(reverse_delay::TIME_MS) as f64,
    );
    let feedback = value(reverse_delay::FEEDBACK) / 100.0;
    let smooth = value(reverse_delay::SMOOTH) / 100.0;
    let (_, wet) = delay::mix_gains(value(reverse_delay::MIX) / 100.0);
    let slices = 4;
    let plot = Rect::from_min_max(pos2(area.left() + 6.0, area.top() + 16.0), pos2(area.right() - 6.0, area.bottom() - 2.0));
    let x = |slice: f64| plot.left() + plot.width() * (slice / slices as f64) as f32;
    let floor = plot.bottom();
    let height = |gain: f64| plot.height() * ((1.0 + 20.0 * gain.max(1e-6).log10() / 48.0) as f32).clamp(0.0, 1.0);
    for k in 1..slices {
        painter.line_segment(
            [pos2(x(k as f64), plot.top()), pos2(x(k as f64), floor)],
            Stroke::new(1.0, t.line.gamma_multiply(0.5)),
        );
    }
    // What is played: a hit that dies over the slice.
    let hit = |p: f64| (-4.0 * p).exp();
    let shape = |slice: usize, level: f64, backwards: bool, ink: Color32, fill: Color32| {
        let mut points = vec![pos2(x(slice as f64), floor)];
        for i in 0..=40 {
            let p = i as f64 / 40.0;
            let env = if backwards { hit(1.0 - p) * reverse_delay::fade(p, smooth) as f64 } else { hit(p) };
            points.push(pos2(x(slice as f64 + p), floor - height(level * env)));
        }
        points.push(pos2(x(slice as f64 + 1.0), floor));
        // Filled as bars, for a shape that is not convex.
        for w in points.windows(2) {
            let r = Rect::from_min_max(pos2(w[0].x, w[1].y.min(w[0].y)), pos2(w[1].x, floor));
            painter.rect_filled(r, 0.0, fill);
        }
        painter.add(Shape::line(points, Stroke::new(1.0, ink)));
    };
    shape(0, 1.0, false, t.text.gamma_multiply(0.4), t.text.gamma_multiply(0.12));
    for k in 1..slices {
        let level = wet as f64 * feedback.powi(k as i32 - 1);
        if height(level) < 0.5 {
            break;
        }
        let ink = t.accent.gamma_multiply(1.0 - 0.2 * (k - 1) as f32);
        shape(k, level, true, ink, ink.gamma_multiply(0.25));
    }
    painter.line_segment([pos2(area.left(), floor), pos2(area.right(), floor)], Stroke::new(1.0, t.line));
    painter.rect_stroke(area, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let note = value(reverse_delay::NOTE).round() as usize;
    let time = if ms >= 1000.0 { format!("{:.2} s", ms / 1000.0) } else { format!("{ms:.0} ms") };
    let said = match delay::NOTES.get(note).filter(|_| note > 0) {
        Some(name) => format!("{name} · {time}"),
        None => time,
    };
    painter.text(pos2(area.right() - 4.0, area.top() + 3.0), Align2::RIGHT_TOP, said, FontId::monospace(9.0), t.dim);
    small(painter, t, pos2(area.left() + 4.0, area.top() + 3.0), Align2::LEFT_TOP, "played");
    small(painter, t, pos2(x(0.0), area.bottom() + 2.0), Align2::LEFT_TOP, "0");
    small(painter, t, pos2(area.right(), area.bottom() + 2.0), Align2::RIGHT_TOP, format!("{slices} slices"));
}

/// The multi-tap's pattern in its picture: a cell for each step, and the line between the
/// sides, a tap to the left standing up from it and one to the right hanging down.
pub(crate) struct TapGrid {
    pub(crate) cells: Vec<Rect>,
    pub(crate) mid: f32,
    /// How far a tap at full level reaches from the line.
    pub(crate) reach: f32,
}

pub(crate) fn tap_grid(view: Rect, steps: usize) -> TapGrid {
    let area = tap_area(view);
    let plot = Rect::from_min_max(pos2(area.left() + 4.0, area.top() + 15.0), pos2(area.right() - 4.0, area.bottom() - 3.0));
    let w = plot.width() / steps.max(1) as f32;
    let cells = (0..steps)
        .map(|s| {
            Rect::from_min_max(
                pos2(plot.left() + s as f32 * w, plot.top()),
                pos2(plot.left() + (s + 1) as f32 * w, plot.bottom()),
            )
        })
        .collect();
    TapGrid { cells, mid: plot.center().y, reach: plot.height() / 2.0 - 1.0 }
}

fn tap_area(view: Rect) -> Rect {
    Rect::from_min_max(view.min + vec2(2.0, 2.0), view.max - vec2(2.0, 13.0))
}

/// A tap's bar in its cell: up from the line to the left, down to the right, across it in
/// the middle.
pub(crate) fn tap_bar(grid: &TapGrid, cell: Rect, level: f64, side: f64) -> Rect {
    let h = grid.reach * level.clamp(0.0, 1.0) as f32;
    let (top, bottom) = match side.round() as i64 {
        1 => (grid.mid - h, grid.mid),
        2 => (grid.mid, grid.mid + h),
        _ => (grid.mid - h / 2.0, grid.mid + h / 2.0),
    };
    Rect::from_min_max(pos2(cell.left() + 2.0, top), pos2(cell.right() - 2.0, bottom.max(top + 1.0)))
}

/// The step under `p` (from 0), and whether a tap is there.
pub(crate) fn tap_at(grid: &TapGrid, levels: &[f64], p: Pos2) -> Option<(usize, bool)> {
    let n = grid.cells.iter().position(|c| c.contains(p))?;
    Some((n, levels.get(n).is_some_and(|l| *l > 0.0)))
}

/// The multi-tap: its pattern of steps, each tap a bar as loud as it is tall, with how many
/// taps and the grid at the top right and the beats under it. `held` is the tap being dragged.
pub(crate) fn draw_multi_tap(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64, held: Option<usize>) {
    let area = tap_area(view);
    painter.rect_filled(area, 3.0, t.bg);
    let steps = multi_tap::step_count(value(multi_tap::STEPS));
    let grid_at = value(multi_tap::GRID).round().clamp(0.0, (multi_tap::GRIDS.len() - 1) as f64) as usize;
    let grid = tap_grid(view, steps);
    let quarters = multi_tap::grid_quarters(grid_at as f64);
    let on_beat = |s: usize| ((s as f64 * quarters) - (s as f64 * quarters).round()).abs() < 1e-6;
    let mut taps = 0;
    for (s, cell) in grid.cells.iter().enumerate() {
        let shade = if on_beat(s) { t.faint.gamma_multiply(0.14) } else { Color32::TRANSPARENT };
        let inner = cell.shrink2(vec2(1.0, 0.0));
        painter.rect_filled(inner, 2.0, shade);
        painter.rect_stroke(inner, 2.0, Stroke::new(1.0, t.line.gamma_multiply(0.6)), StrokeKind::Inside);
        if on_beat(s) {
            let beat = (s as f64 * quarters).round() as usize + 1;
            small(painter, t, pos2(cell.left() + 1.0, area.bottom() + 2.0), Align2::LEFT_TOP, beat);
        }
    }
    let (left, right) = (grid.cells[0].left(), grid.cells[steps - 1].right());
    painter.extend(Shape::dashed_line(&[pos2(left, grid.mid), pos2(right, grid.mid)], Stroke::new(1.0, t.line), 2.0, 3.0));
    for (s, cell) in grid.cells.iter().enumerate() {
        let level = value(multi_tap::LEVEL_1 + s as u32) / 100.0;
        if level <= 0.0 {
            continue;
        }
        taps += 1;
        let bar = tap_bar(&grid, *cell, level, value(multi_tap::SIDE_1 + s as u32));
        let ink = if held == Some(s) { t.text } else { t.accent };
        painter.rect_filled(bar, 1.5, ink);
    }
    painter.rect_stroke(area, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let said = format!("{taps} {} · {}", if taps == 1 { "tap" } else { "taps" }, multi_tap::GRIDS[grid_at]);
    painter.text(pos2(area.right() - 4.0, area.top() + 3.0), Align2::RIGHT_TOP, said, FontId::monospace(9.0), t.dim);
    small(painter, t, pos2(area.left() + 4.0, area.top() + 3.0), Align2::LEFT_TOP, "L ↑  R ↓");
}

/// The granular delay: the grains sounding now as dots, across how long ago what each plays
/// was heard, in a band around each repeat as wide as the scatter, and up how far it was
/// moved; hollow, one played backwards. The repeats after the first show the same grains
/// again, as faint as the feedback leaves them.
pub(crate) fn draw_granular_delay(
    painter: &Painter,
    t: &Theme,
    view: Rect,
    value: &dyn Fn(u32) -> f64,
    readout: Option<&Readout>,
) {
    let area = Rect::from_min_max(view.min + vec2(2.0, 2.0), view.max - vec2(2.0, 13.0));
    painter.rect_filled(area, 3.0, t.bg);
    let ms = readout.map_or_else(
        || granular_delay::time_of(value(granular_delay::NOTE), value(granular_delay::TIME), 120.0),
        |r| r.get(granular_delay::TIME_MS) as f64,
    );
    let (scatter, feedback) = (value(granular_delay::SCATTER), value(granular_delay::FEEDBACK) / 100.0);
    let repeats = 4;
    let span = ms * repeats as f64;
    let plot = Rect::from_min_max(pos2(area.left() + 20.0, area.top() + 16.0), pos2(area.right() - 6.0, area.bottom() - 4.0));
    let x = |ms: f64| plot.left() + plot.width() * (ms / span).clamp(0.0, 1.0) as f32;
    let y = |semis: f32| plot.center().y - (semis / 12.0).clamp(-1.2, 1.2) * plot.height() * 0.42;
    for k in 1..=repeats {
        let centre = ms * k as f64;
        let band = Rect::from_min_max(
            pos2(x(centre - scatter), plot.top()),
            pos2(x(centre + scatter).max(x(centre - scatter) + 1.0), plot.bottom()),
        );
        painter.rect_filled(band, 0.0, t.faint.gamma_multiply(0.22 * feedback.powi(k - 1).max(0.15) as f32));
    }
    painter.extend(Shape::dashed_line(
        &[pos2(plot.left(), y(0.0)), pos2(plot.right(), y(0.0))],
        Stroke::new(1.0, t.line),
        2.0,
        3.0,
    ));
    small(painter, t, pos2(area.left() + 3.0, y(12.0)), Align2::LEFT_CENTER, "+12");
    small(painter, t, pos2(area.left() + 3.0, y(-12.0)), Align2::LEFT_CENTER, "−12");
    if let Some(r) = readout {
        let count = (r.get(granular_delay::COUNT) as usize).min(granular_delay::SHOWN);
        for g in 0..count {
            let at = granular_delay::GRAINS_AT + granular_delay::PER_GRAIN * g;
            let (back, semis, open, backwards) = (r.get(at) as f64, r.get(at + 1), r.get(at + 2), r.get(at + 3) >= 0.5);
            for k in 0..repeats {
                let fade = feedback.powi(k) as f32;
                if fade < 0.05 {
                    break;
                }
                let centre = pos2(x(back + ms * k as f64), y(semis));
                let ink = t.accent.gamma_multiply(fade * (0.3 + 0.7 * open));
                let radius = 1.6 + 2.2 * open;
                if backwards {
                    painter.circle_stroke(centre, radius, Stroke::new(1.0, ink));
                } else {
                    painter.circle_filled(centre, radius, ink);
                }
            }
        }
    }
    painter.rect_stroke(area, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let note = value(granular_delay::NOTE).round() as usize;
    let time = match delay::NOTES.get(note).filter(|_| note > 0) {
        Some(name) => name.to_string(),
        None if ms >= 1000.0 => format!("{:.2} s", ms / 1000.0),
        None => format!("{ms:.0} ms"),
    };
    let said = format!("{time} · {:.0} ms grains", value(granular_delay::GRAIN));
    painter.text(pos2(area.right() - 4.0, area.top() + 3.0), Align2::RIGHT_TOP, said, FontId::monospace(9.0), t.dim);
    small(painter, t, pos2(plot.left(), area.bottom() + 2.0), Align2::LEFT_TOP, "now");
    let ago = if span >= 1000.0 { format!("{:.1} s ago", span / 1000.0) } else { format!("{span:.0} ms ago") };
    small(painter, t, pos2(area.right(), area.bottom() + 2.0), Align2::RIGHT_TOP, ago);
}

/// The stutter: half a bar of what is played in grey and, held, the slice repeated across it,
/// each as wide as the gate leaves it, lower and fainter as fall and fade have it, with
/// *Held · 1/16 · 80 %* in the accent; let go, *Hold off: passes the sound*.
pub(crate) fn draw_stutter(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64, readout: Option<&Readout>) {
    let area = Rect::from_min_max(view.min + vec2(2.0, 2.0), view.max - vec2(2.0, 13.0));
    painter.rect_filled(area, 3.0, t.bg);
    let held = value(stutter::HOLD) >= 0.5;
    let playing = readout.is_none_or(|r| r.get(stutter::HELD) >= 0.5 || !held);
    let note = value(stutter::NOTE).round().clamp(0.0, (stutter::NOTES.len() - 1) as f64) as usize;
    let gate = value(stutter::GATE) / 100.0;
    let fade = value(stutter::FADE) / 100.0;
    let plot = Rect::from_min_max(pos2(area.left() + 6.0, area.top() + 16.0), pos2(area.right() - 6.0, area.bottom() - 3.0));
    let floor = plot.bottom();
    // Half a bar is two quarters: as many repeats as the note fits, at most 32 drawn.
    let repeats = (2.0 / (stutter::note_secs(note as f64, 60.0))).round().clamp(1.0, 32.0) as usize;
    let step = plot.width() / repeats as f32;
    let shape = |i: usize| (i as f32 * 0.9).sin().abs() * if i.is_multiple_of(5) { 1.0 } else { 0.6 };
    let played: Vec<Pos2> = (0..=40)
        .map(|i| pos2(plot.left() + plot.width() * i as f32 / 40.0, floor - 4.0 - (plot.height() - 10.0) * 0.55 * shape(i)))
        .collect();
    let grey = t.text.gamma_multiply(if held { 0.12 } else { 0.3 });
    for w in played.windows(2) {
        painter.rect_filled(Rect::from_min_max(pos2(w[0].x, w[1].y.min(w[0].y)), pos2(w[1].x, floor)), 0.0, grey);
    }
    if held {
        for k in 0..repeats {
            let level = (1.0 - fade).powi(k as i32) as f32;
            let drop = (-stutter::fallen(value(stutter::FALL), k) / stutter::LOWEST) as f32;
            let top = floor - (plot.height() - 4.0) * level * (1.0 - 0.5 * drop);
            let left = plot.left() + k as f32 * step + 1.0;
            let bar = Rect::from_min_max(pos2(left, top), pos2(left + ((step - 2.0) * gate as f32).max(1.0), floor));
            let ink = t.accent.gamma_multiply(if playing { 1.0 } else { 0.6 });
            painter.rect_filled(bar, 2.0, ink.gamma_multiply(0.28));
            painter.rect_stroke(bar, 2.0, Stroke::new(1.0, ink), StrokeKind::Inside);
        }
    }
    painter.line_segment([pos2(area.left(), floor), pos2(area.right(), floor)], Stroke::new(1.0, t.line));
    painter.rect_stroke(area, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let (said, ink) = if held {
        (format!("Held · {} · {:.0} %", stutter::NOTES[note], gate * 100.0), t.accent)
    } else {
        ("Hold off: passes the sound".to_string(), t.dim)
    };
    painter.text(pos2(area.right() - 4.0, area.top() + 3.0), Align2::RIGHT_TOP, said, FontId::monospace(9.0), ink);
    small(painter, t, pos2(plot.left(), area.bottom() + 2.0), Align2::LEFT_TOP, "0");
    small(painter, t, pos2(area.right(), area.bottom() + 2.0), Align2::RIGHT_TOP, "½ bar");
}

/// The saturator: its curve, input against output over full scale, with the stretch the
/// sound uses drawn brighter and the peak it hears as a dot at its end.
pub(crate) fn draw_saturator(painter: &Painter, t: &Theme, view: Rect, value: &dyn Fn(u32) -> f64, readout: Option<&Readout>) {
    let side = (view.height() - 6.0).min(view.width() - 80.0);
    let square = Rect::from_center_size(pos2(view.center().x, view.top() + 3.0 + side * 0.5), vec2(side, side));
    painter.rect_filled(square, 3.0, t.bg);
    let at = |x: f64, y: f64| pos2(square.center().x + 0.5 * side * x as f32, square.center().y - 0.5 * side * y as f32);
    let faint = Stroke::new(1.0, t.line.gamma_multiply(0.5));
    painter.line_segment([at(0.0, -1.0), at(0.0, 1.0)], faint);
    painter.line_segment([at(-1.0, 0.0), at(1.0, 0.0)], faint);
    painter.extend(Shape::dashed_line(&[at(-1.0, -1.0), at(1.0, 1.0)], Stroke::new(1.0, t.line), 2.0, 3.0));
    let (kind, drive, auto) =
        (value(saturator::SHAPE).round() as usize, value(saturator::DRIVE), value(saturator::AUTO_GAIN) >= 0.5);
    let f = |x: f64| saturator::curve(kind, drive, auto, x);
    let line = |from: f64, to: f64| -> Vec<Pos2> {
        (0..=80).map(|i| from + (to - from) * i as f64 / 80.0).map(|x| at(x, f(x))).collect()
    };
    let clip = painter.with_clip_rect(square.intersect(painter.clip_rect()));
    clip.add(Shape::line(line(-1.0, 1.0), Stroke::new(1.4, t.dim)));
    let peak = readout.map_or(0.0, |r| r.get(saturator::PEAK) as f64).min(1.0);
    if peak > 0.001 {
        clip.add(Shape::line(line(-peak, peak), Stroke::new(2.0, t.text)));
        clip.circle_filled(at(peak, f(peak)), 3.5, t.accent);
    }
    painter.rect_stroke(square, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let left = view.left() + 4.0;
    painter.text(
        pos2(left, square.top() + 2.0),
        Align2::LEFT_TOP,
        saturator::SHAPES[kind.min(2)],
        FontId::proportional(10.0),
        t.dim,
    );
    painter.text(
        pos2(left, square.top() + 16.0),
        Align2::LEFT_TOP,
        format!("{} dB", db_text(drive)),
        FontId::monospace(9.0),
        t.faint,
    );
    small(painter, t, pos2(square.right() + 3.0, square.bottom()), Align2::LEFT_BOTTOM, "in");
    small(painter, t, pos2(square.left() - 3.0, square.top()), Align2::RIGHT_TOP, "out");
}

/// What a tuner shows: the pitch it heard last, and whether that is fresh or held.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Heard {
    pub hz: f64,
    pub fresh: bool,
}

/// How far off within which a note is in tune, cents.
const IN_TUNE: f64 = 3.0;

/// The tuner: the note large with its octave, a scale of ±50 cents with a needle, the cents
/// and the frequency heard, and what the note should be at the reference.
pub(crate) fn draw_tuner(painter: &Painter, t: &Theme, view: Rect, reference: f64, heard: Option<Heard>) {
    let area = Rect::from_min_max(view.min + vec2(2.0, 2.0), view.max - vec2(2.0, 2.0));
    painter.rect_filled(area, 3.0, t.bg);
    let scale = Rect::from_min_max(pos2(area.left() + 12.0, area.top() + 52.0), pos2(area.right() - 12.0, area.top() + 70.0));
    let x = |cents: f64| scale.left() + scale.width() * ((cents + 50.0) / 100.0).clamp(0.0, 1.0) as f32;
    let foot = scale.bottom();
    let band = Rect::from_min_max(pos2(x(-IN_TUNE), foot - 10.0), pos2(x(IN_TUNE), foot));
    painter.rect_filled(band, 1.0, t.meter.gamma_multiply(0.25));
    for cents in (-50..=50).step_by(10) {
        let tall = if cents % 50 == 0 { 8.0 } else { 4.0 };
        painter.line_segment([pos2(x(cents as f64), foot - tall), pos2(x(cents as f64), foot)], Stroke::new(1.0, t.faint));
    }
    painter.line_segment([pos2(scale.left(), foot), pos2(scale.right(), foot)], Stroke::new(1.0, t.line));
    for cents in [-50, -25, 0, 25, 50] {
        let label = match cents {
            0 => "0".to_string(),
            c if c > 0 => format!("+{c}"),
            c => format!("−{}", -c),
        };
        small(painter, t, pos2(x(cents as f64), foot + 2.0), Align2::CENTER_TOP, label);
    }
    let centre = area.center().x;
    match heard {
        Some(Heard { hz, fresh }) => {
            let (note, cents) = tuner::note_of(hz, reference);
            let (name, octave) = tuner::name_of(note);
            let ink = |c: Color32| if fresh { c } else { c.gamma_multiply(0.45) };
            let needle = ink(if cents.abs() <= IN_TUNE { t.meter } else { t.accent });
            let big = painter.text(
                pos2(centre - 4.0, area.top() + 24.0),
                Align2::CENTER_CENTER,
                name,
                FontId::proportional(28.0),
                ink(t.text),
            );
            painter.text(
                pos2(big.right() + 1.0, big.bottom() - 6.0),
                Align2::LEFT_BOTTOM,
                octave.to_string(),
                FontId::proportional(13.0),
                ink(t.text),
            );
            let nx = x(cents);
            painter.line_segment([pos2(nx, foot - 14.0), pos2(nx, foot)], Stroke::new(2.0, needle));
            let tip = vec![pos2(nx, foot - 13.0), pos2(nx - 4.0, foot - 21.0), pos2(nx + 4.0, foot - 21.0)];
            painter.add(Shape::convex_polygon(tip, needle, Stroke::NONE));
            let off = format!("{:+.0} ct", cents).replace('-', "−").replace("+0 ct", "0 ct").replace("−0 ct", "0 ct");
            painter.text(pos2(area.left() + 6.0, area.top() + 6.0), Align2::LEFT_TOP, off, FontId::monospace(9.0), ink(t.dim));
            painter.text(
                pos2(area.right() - 6.0, area.top() + 6.0),
                Align2::RIGHT_TOP,
                format!("{hz:.1} Hz"),
                FontId::monospace(9.0),
                ink(t.dim),
            );
            let should = format!("{name}{octave} is {:.2} Hz at A = {reference:.0}", tuner::hz_of(note, reference));
            small(painter, t, pos2(centre, area.bottom() - 4.0), Align2::CENTER_BOTTOM, should);
        }
        None => {
            painter.text(pos2(centre, area.top() + 24.0), Align2::CENTER_CENTER, "—", FontId::proportional(28.0), t.faint);
            small(painter, t, pos2(centre, area.bottom() - 4.0), Align2::CENTER_BOTTOM, format!("A = {reference:.0} Hz"));
        }
    }
    painter.rect_stroke(area, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
}

/// Where a loudness meter's Reset is.
pub fn loudness_reset(view: Rect) -> Rect {
    Rect::from_min_size(pos2(view.right() - 58.0, view.top() + 4.0), vec2(54.0, 18.0))
}

fn lufs_text(value: f32) -> String {
    // Rounded first, so that a hair under zero does not read as minus zero.
    let value = (value * 10.0).round() / 10.0 + 0.0;
    if loudness::measured(value) { format!("{value:.1}").replace('-', "−") } else { "—".into() }
}

/// The loudness meter: integrated loudness large, momentary and short-term as bars on a
/// scale with the −23 LUFS target marked, loudness range and true peak.
pub(crate) fn draw_loudness(painter: &Painter, t: &Theme, view: Rect, readout: Option<&Readout>) {
    let read = |at: usize| readout.map_or(f32::NEG_INFINITY, |r| r.get(at));
    let left = view.left() + 4.0;
    painter.text(pos2(left, view.top() + 12.0), Align2::LEFT_CENTER, "Integrated", FontId::proportional(10.0), t.dim);
    let reset = loudness_reset(view);
    crate::kit::button::text(painter, t, reset, "Reset", crate::kit::State::Rest, false);
    let big = painter.text(
        pos2(left, view.top() + 44.0),
        Align2::LEFT_CENTER,
        lufs_text(read(loudness::INTEGRATED)),
        FontId::monospace(30.0),
        t.text,
    );
    painter.text(pos2(big.right() + 6.0, big.bottom() - 6.0), Align2::LEFT_BOTTOM, "LUFS", FontId::proportional(11.0), t.dim);

    let (low, high) = (-60.0f32, 0.0f32);
    let bars = Rect::from_min_max(pos2(left, view.top() + 76.0), pos2(view.right() - 4.0, view.top() + 76.0));
    let x = |db: f32| bars.left() + bars.width() * ((db - low) / (high - low)).clamp(0.0, 1.0);
    let mut y = bars.top();
    for (label, at) in [("Momentary", loudness::MOMENTARY), ("Short-term", loudness::SHORT_TERM)] {
        let value = read(at);
        painter.text(pos2(left, y + 6.0), Align2::LEFT_CENTER, label, FontId::proportional(10.0), t.dim);
        painter.text(pos2(bars.right(), y + 6.0), Align2::RIGHT_CENTER, lufs_text(value), FontId::monospace(10.0), t.text);
        let bar = Rect::from_min_max(pos2(bars.left(), y + 15.0), pos2(bars.right(), y + 23.0));
        painter.rect_filled(bar, 2.0, t.meter_back);
        if loudness::measured(value) && value > low {
            let lit = Rect::from_min_max(bar.min, pos2(x(value), bar.bottom()));
            painter.rect_filled(lit, 2.0, if value > -14.0 { t.meter_hot } else { t.meter });
        }
        let target = x(-23.0);
        painter.line_segment([pos2(target, bar.top() - 2.0), pos2(target, bar.bottom() + 2.0)], Stroke::new(1.0, t.accent));
        y += 34.0;
    }
    for db in [-60.0f32, -40.0, -23.0, -10.0, 0.0] {
        let align = if db == low {
            Align2::LEFT_TOP
        } else if db == high {
            Align2::RIGHT_TOP
        } else {
            Align2::CENTER_TOP
        };
        painter.text(pos2(x(db), y - 9.0), align, format!("{db:.0}").replace('-', "−"), FontId::proportional(8.0), t.faint);
    }
    y += 12.0;
    let range = read(loudness::RANGE);
    let peak = read(loudness::TRUE_PEAK);
    let rows = [
        ("Loudness range", if loudness::measured(read(loudness::INTEGRATED)) { format!("{range:.1} LU") } else { "—".into() }),
        ("True peak", if loudness::measured(peak) { format!("{} dBTP", lufs_text(peak)) } else { "—".into() }),
    ];
    for (label, text) in rows {
        painter.text(pos2(left, y + 6.0), Align2::LEFT_CENTER, label, FontId::proportional(10.0), t.dim);
        let hot = label == "True peak" && peak > -1.0;
        painter.text(
            pos2(bars.right(), y + 6.0),
            Align2::RIGHT_CENTER,
            text,
            FontId::monospace(11.0),
            if hot { t.meter_hot } else { t.text },
        );
        y += 20.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_shown_in_their_units_and_read_back_as_typed() {
        let eq = moody_dsp::fx::builtin("eq").unwrap();
        let freq = eq.param("freq_1").unwrap();
        assert_eq!(param_text("eq", freq, 1234.0), "1.23 kHz");
        assert_eq!(param_text("eq", freq, 80.0), "80.0 Hz");
        assert_eq!(parse_value(freq, "1.5k"), Some(1500.0));
        assert_eq!(parse_value(freq, "2 kHz"), Some(2000.0));
        assert_eq!(parse_value(freq, "300"), Some(300.0));
        assert_eq!(parse_value(freq, "99999"), Some(20_000.0), "held to its range");
        assert_eq!(parse_value(freq, "loud"), None);
        let kind = eq.param("type_1").unwrap();
        assert_eq!(param_text("eq", kind, 3.0), "Bell");
        assert_eq!(parse_value(kind, "high s"), Some(4.0));
        let comp = moody_dsp::fx::builtin("compressor").unwrap();
        assert_eq!(parse_value(comp.param("release").unwrap(), "1.2 s"), Some(1200.0));
        assert_eq!(parse_value(comp.param("ratio").unwrap(), "4:1"), Some(4.0));
        assert_eq!(param_text("compressor", comp.param("ratio").unwrap(), 4.0), "4.0:1");
        assert_eq!(param_text("compressor", comp.param("sidechain_hp").unwrap(), 20.0), "Off");
        assert_eq!(parse_value(comp.param("threshold").unwrap(), "−12 dB"), Some(-12.0));
        assert_eq!(parse_value(comp.param("auto_makeup").unwrap(), "on"), Some(1.0));
        let delay = moody_dsp::fx::builtin("delay").unwrap();
        let note = delay.param("note").unwrap();
        assert_eq!(parse_value(note, "1/8"), Some(6.0), "whole before a start");
        assert_eq!(parse_value(note, "1/8 dotted"), Some(7.0));
        assert_eq!(parse_value(note, "1/16t"), Some(2.0));
        assert_eq!(param_text("delay", delay.param("low_cut").unwrap(), 20.0), "Off");
        let gate = moody_dsp::fx::builtin("gate").unwrap();
        assert_eq!(param_text("gate", gate.param("range").unwrap(), -80.0), "−∞ dB");
        assert_eq!(param_text("gate", gate.param("hysteresis").unwrap(), 4.0), "4.0 dB");
        assert_eq!(param_text("gate", gate.param("key_lp").unwrap(), 20_000.0), "Off");
    }

    #[test]
    fn the_eq_plot_maps_octaves_and_gain_both_ways() {
        let plot = Plot { rect: Rect::from_min_size(pos2(10.0, 20.0), vec2(300.0, 100.0)) };
        assert_eq!(plot.x(20.0), 10.0);
        assert!((plot.x(20_000.0) - 310.0).abs() < 1e-3);
        assert!((plot.freq(plot.x(1234.0)) - 1234.0).abs() < 0.01);
        assert!((plot.db(plot.y(-7.5)) + 7.5).abs() < 1e-4);
        assert_eq!(plot.y(0.0), 70.0);
    }
}
