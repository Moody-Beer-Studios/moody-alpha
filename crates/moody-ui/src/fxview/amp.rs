//! The pictures of the amp and the cab (design page `#guitar`): what the amp plays (its
//! voice, or the capture's name, kind and rate) over its tone stack's curve; the cab's two
//! responses across pitch, A full and B dashed, as loud as the blend has them.

use super::small;
use crate::theme::Theme;
use eframe::egui::{Align2, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use moody_dsp::fx::{Readout, amp, cab};

/// The cab: each response's level from 40 Hz to 20 kHz, +12 to −36 dB, the one blended less
/// fainter; the file's name, or where to drop one.
pub(crate) fn draw_cab(
    painter: &Painter,
    t: &Theme,
    view: Rect,
    value: &dyn Fn(u32) -> f64,
    readout: Option<&Readout>,
    file: Option<&str>,
) {
    let area = Rect::from_min_max(view.min + vec2(2.0, 2.0), view.max - vec2(2.0, 13.0));
    painter.rect_filled(area, 3.0, t.bg);
    let plot = Rect::from_min_max(pos2(area.left() + 6.0, area.top() + 16.0), pos2(area.right() - 6.0, area.bottom() - 3.0));
    let pick = |id: u32| value(id).round().clamp(0.0, (cab::CABS.len() - 1) as f64) as usize;
    let (a, b) = (pick(cab::RESPONSE_A), pick(cab::RESPONSE_B));
    let blend = (value(cab::BLEND) / 100.0).clamp(0.0, 1.0) as f32;
    let has_file = readout.is_some_and(|r| r.get(cab::HAS_FILE) >= 0.5);
    let curve = |at: usize| -> Option<Vec<Pos2>> {
        let r = readout?;
        let points: Vec<Pos2> = (0..cab::POINTS)
            .map(|k| {
                let db = r.get(at + k) as f64;
                let x = plot.left() + plot.width() * k as f32 / (cab::POINTS - 1) as f32;
                pos2(x, plot.top() + plot.height() * ((12.0 - db) / 48.0).clamp(0.0, 1.0) as f32)
            })
            .collect();
        (r.get(at) > -150.0).then_some(points)
    };
    if let Some(points) = curve(cab::CURVE_B) {
        let ink = t.dim.gamma_multiply(0.4 + 0.6 * blend);
        painter.extend(Shape::dashed_line(&points, Stroke::new(1.2, ink), 3.0, 2.0));
    }
    if let Some(points) = curve(cab::CURVE_A) {
        painter.add(Shape::line(points, Stroke::new(1.6, t.accent.gamma_multiply(0.4 + 0.6 * (1.0 - blend)))));
    }
    painter.rect_stroke(area, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let name = |which: usize| -> String {
        if which == cab::FILE {
            file.and_then(|f| std::path::Path::new(f).file_stem()).map_or("File".into(), |s| s.to_string_lossy().into_owned())
        } else {
            cab::CABS[which].to_string()
        }
    };
    let said = format!("A {} · B {}, {:.0} %", name(a), name(b), blend * 100.0);
    painter.text(pos2(area.left() + 4.0, area.top() + 3.0), Align2::LEFT_TOP, said, FontId::monospace(9.0), t.dim);
    if (a == cab::FILE || b == cab::FILE) && !has_file {
        let ink = t.accent;
        painter.text(area.center(), Align2::CENTER_CENTER, "Drop a cab IR (WAV) here", FontId::proportional(11.0), ink);
    }
    small(painter, t, pos2(plot.left(), area.bottom() + 2.0), Align2::LEFT_TOP, "40 Hz");
    small(painter, t, pos2(area.right(), area.bottom() + 2.0), Align2::RIGHT_TOP, "20 kHz");
}

/// The amp: its voice or capture as a card, and the tone stack's curve (with presence) from
/// 40 Hz to 16 kHz, ±15 dB; while sag pulls it down, by how much.
pub(crate) fn draw_amp(
    painter: &Painter,
    t: &Theme,
    view: Rect,
    value: &dyn Fn(u32) -> f64,
    readout: Option<&Readout>,
    file: Option<&str>,
) {
    let area = Rect::from_min_max(view.min + vec2(2.0, 2.0), view.max - vec2(2.0, 13.0));
    painter.rect_filled(area, 3.0, t.bg);
    let model = value(amp::MODEL).round().clamp(0.0, (amp::MODELS.len() - 1) as f64) as usize;
    let has = readout.is_some_and(|r| r.get(amp::HAS_CAPTURE) >= 0.5);
    let (name, about) = if model == amp::CAPTURE {
        let name = file.and_then(|f| std::path::Path::new(f).file_name()).map(|n| n.to_string_lossy().into_owned());
        match (name, readout.filter(|_| has)) {
            (Some(name), Some(r)) => {
                let kind = amp::KINDS[(r.get(amp::CAPTURE_KIND) as usize).min(amp::KINDS.len() - 1)];
                (
                    name,
                    format!("neural capture · {kind} · {:.1} kHz", r.get(amp::CAPTURE_RATE) / 1000.0).replace(".0 kHz", " kHz"),
                )
            }
            (Some(name), None) => (name, "could not be read".to_string()),
            (None, _) => ("Capture".to_string(), "click to choose a .nam file, or drop one".to_string()),
        }
    } else {
        (amp::MODELS[model].to_string(), "Moody's own · click for a .nam capture".to_string())
    };
    painter.text(pos2(area.left() + 6.0, area.top() + 4.0), Align2::LEFT_TOP, name, FontId::proportional(11.0), t.text);
    let ink = if model == amp::CAPTURE && !has { t.accent } else { t.faint };
    painter.text(pos2(area.left() + 6.0, area.top() + 18.0), Align2::LEFT_TOP, about, FontId::proportional(8.5), ink);
    let plot = Rect::from_min_max(pos2(area.left() + 6.0, area.top() + 32.0), pos2(area.right() - 6.0, area.bottom() - 3.0));
    let mid = plot.center().y;
    painter.extend(Shape::dashed_line(&[pos2(plot.left(), mid), pos2(plot.right(), mid)], Stroke::new(1.0, t.line), 2.0, 3.0));
    let coefs = amp::tone_coefs(value(amp::BASS), value(amp::MID), value(amp::TREBLE), value(amp::PRESENCE), 48_000.0);
    let points: Vec<Pos2> = (0..=80)
        .map(|i| {
            let u = i as f64 / 80.0;
            let hz = 40.0 * 400f64.powf(u);
            let db: f64 = coefs.iter().map(|c| 20.0 * c.response(hz, 48_000.0).norm().max(1e-6).log10()).sum();
            pos2(plot.left() + plot.width() * u as f32, mid - plot.height() * 0.5 * (db / 15.0).clamp(-1.0, 1.0) as f32)
        })
        .collect();
    painter.add(Shape::line(points, Stroke::new(1.5, t.accent)));
    painter.rect_stroke(area, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let sag = readout.map_or(0.0, |r| r.get(amp::SAG_DB));
    if model != amp::CAPTURE && sag < -0.5 {
        let said = format!("sag {:.0} dB", sag).replace('-', "−");
        painter.text(pos2(area.right() - 4.0, area.top() + 4.0), Align2::RIGHT_TOP, said, FontId::monospace(9.0), t.accent);
    }
    small(painter, t, pos2(plot.left(), area.bottom() + 2.0), Align2::LEFT_TOP, "bass");
    small(painter, t, pos2(area.right(), area.bottom() + 2.0), Align2::RIGHT_TOP, "presence");
}
