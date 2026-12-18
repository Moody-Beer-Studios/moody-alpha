//! The drives' picture (design page `#guitar`): the curve, what goes in against what comes
//! out, as the saturator's, with the stretch the sound uses brighter and its peak as a dot;
//! beside it the tone's low-pass from 100 Hz to 10 kHz.

use super::small;
use crate::theme::Theme;
use eframe::egui::{Align2, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use moody_dsp::fx::Readout;
use moody_dsp::fx::drive::{self, CLIPS, Kind, distortion, fuzz, overdrive};

pub(crate) fn draw_drive(
    painter: &Painter,
    t: &Theme,
    view: Rect,
    kind: Kind,
    value: &dyn Fn(u32) -> f64,
    readout: Option<&Readout>,
) {
    let side = view.height() - 16.0;
    let square = Rect::from_min_size(pos2(view.left() + 8.0, view.top() + 3.0), vec2(side, side));
    painter.rect_filled(square, 3.0, t.bg);
    // Out to 85 % of the square, so that the flat of a hard clip is not drawn on its edge.
    let at = |x: f64, y: f64| pos2(square.center().x + 0.5 * side * x as f32, square.center().y - 0.425 * side * y as f32);
    let faint = Stroke::new(1.0, t.line.gamma_multiply(0.5));
    painter.line_segment([pos2(square.center().x, square.top()), pos2(square.center().x, square.bottom())], faint);
    painter.line_segment([at(-1.0, 0.0), at(1.0, 0.0)], faint);
    painter.extend(Shape::dashed_line(&[at(-1.0, -1.0), at(1.0, 1.0)], Stroke::new(1.0, t.line), 2.0, 3.0));
    let curve = drive::curve_of(kind, value);
    // Across, the input up to where the curve is well into its clip, not full scale: driven
    // 40 dB, full scale is a step.
    let span = (4.0 / curve.gain).clamp(0.01, 1.0);
    let line = |from: f64, to: f64| -> Vec<Pos2> {
        (0..=80).map(|i| from + (to - from) * i as f64 / 80.0).map(|x| at(x / span, curve.transfer(x))).collect()
    };
    let clip = painter.with_clip_rect(square.intersect(painter.clip_rect()));
    clip.add(Shape::line(line(-span, span), Stroke::new(1.4, t.dim)));
    let peak = readout.map_or(0.0, |r| r.get(drive::PEAK) as f64).min(span);
    if peak > 1e-4 {
        clip.add(Shape::line(line(-peak, peak), Stroke::new(2.0, t.text)));
        clip.circle_filled(at(peak / span, curve.transfer(peak)), 3.5, t.accent);
    }
    painter.rect_stroke(square, 3.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let edge = format!("{:.0} dB", 20.0 * span.log10()).replace('-', "−");
    small(painter, t, pos2(square.right(), square.bottom() + 1.0), Align2::RIGHT_TOP, edge);
    small(painter, t, pos2(square.left(), square.bottom() + 1.0), Align2::LEFT_TOP, "in");

    // The tone, beside: its low-pass on a log scale, 0 dB through the middle.
    let tone_rect =
        Rect::from_min_max(pos2(square.right() + 12.0, view.top() + 16.0), pos2(view.right() - 6.0, view.bottom() - 13.0));
    let tone = value(match kind {
        Kind::Overdrive => overdrive::TONE,
        Kind::Distortion => distortion::TONE,
        Kind::Fuzz => fuzz::TONE,
    });
    let coefs = drive::tone_coefs(tone, 48_000.0);
    let mid = tone_rect.center().y;
    painter.extend(Shape::dashed_line(
        &[pos2(tone_rect.left(), mid), pos2(tone_rect.right(), mid)],
        Stroke::new(1.0, t.line),
        2.0,
        3.0,
    ));
    let points: Vec<Pos2> = (0..=60)
        .map(|i| {
            let u = i as f64 / 60.0;
            let hz = 100.0 * 100f64.powf(u);
            let db = 20.0 * coefs.response(hz, 48_000.0).norm().max(1e-6).log10();
            let y = mid - (tone_rect.height() * 0.5) * (db / 24.0).clamp(-1.0, 1.0) as f32;
            pos2(tone_rect.left() + tone_rect.width() * u as f32, y)
        })
        .collect();
    painter.add(Shape::line(points, Stroke::new(1.5, t.accent)));
    small(painter, t, pos2(tone_rect.center().x, view.bottom() - 1.0), Align2::CENTER_BOTTOM, "tone");
    small(painter, t, pos2(tone_rect.left(), view.bottom() - 1.0), Align2::LEFT_BOTTOM, "100");
    small(painter, t, pos2(tone_rect.right(), view.bottom() - 1.0), Align2::RIGHT_BOTTOM, "10k");

    let said = match kind {
        Kind::Overdrive => "Mids up".to_string(),
        Kind::Distortion => CLIPS[value(distortion::CLIP).round().clamp(0.0, 2.0) as usize].to_string(),
        Kind::Fuzz if value(fuzz::OCTAVE) >= 0.5 => format!("Octave · bias {:.0} %", value(fuzz::BIAS)),
        Kind::Fuzz => format!("Bias {:.0} %", value(fuzz::BIAS)),
    };
    painter.text(pos2(view.right() - 6.0, view.top() + 3.0), Align2::RIGHT_TOP, said, FontId::monospace(9.0), t.dim);
}
