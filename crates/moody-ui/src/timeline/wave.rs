//! Waveforms, as they are and as they are being recorded, and the ticks of a click item.

use super::fades::curve;
use crate::app::{App, LiveWave};
use eframe::egui::{Color32, Mesh, Rect, pos2, vec2};
use moody_dsp::db_to_gain;
use moody_model::{Content, Item, fader_pos};

/// Below this height a band of a multi-channel waveform is not readable.
const MIN_BAND_H: f32 = 12.0;

/// Transients closer than this on average, points, are not drawn: zoomed out that far
/// they would only darken the item.
const MIN_GAP: f32 = 6.0;

/// How many bands a waveform of `channels` channels is drawn in within a row `height` high,
/// and how high each is: one per channel, or one merged waveform over the full height for
/// a mono source or a row too low for readable bands.
fn bands(height: f32, channels: usize) -> (usize, f32) {
    if channels >= 2 && height / channels as f32 >= MIN_BAND_H { (channels, height / channels as f32) } else { (1, height) }
}

/// The clicks to draw when there is room for `room` of them: all if they fit, else the
/// beats, else the accents and bar starts, else the starts of every 2nd, 4th, 8th... bar,
/// so that something readable always shows. Whether what is left is all bar starts, which
/// are then drawn tall.
pub(super) fn thin_clicks(mut ticks: Vec<moody_model::Click>, room: usize) -> (Vec<moody_model::Click>, bool) {
    if ticks.len() <= room {
        return (ticks, false);
    }
    ticks.retain(|t| t.beat);
    if ticks.len() <= room {
        return (ticks, false);
    }
    ticks.retain(|t| t.accent || t.downbeat);
    if ticks.len() <= room {
        return (ticks, false);
    }
    ticks.retain(|t| t.downbeat);
    let mut every = 2;
    while ticks.iter().filter(|t| t.bar % every == 0).count() > room.max(1) && every < 1 << 24 {
        every *= 2;
    }
    ticks.retain(|t| t.bar % every == 0);
    (ticks, true)
}

impl App {
    /// The waveform of an audio item drawn in `r`, between the screen columns `span`: one
    /// min/max column per point, emitted as a triangle strip into the frame's one mesh.
    /// A source with several channels gets a band of its own for each, one above the other.
    pub(crate) fn draw_wave(&self, mesh: &mut Mesh, item: &Item, r: Rect, span: (f32, f32), wave: Color32) {
        if item.is_midi() {
            return self.draw_notes(mesh, item, r, span, wave);
        }
        let Content::Audio { source, offset } = &item.content else { return };
        let (Some(audio), Some(peaks)) = (self.media.get(*source), self.peaks.get(source)) else { return };
        let (pps, x0, offset) = (self.pps, r.left(), *offset);
        let (bands, band_h) = bands(r.height(), peaks.channel_count());
        let gain = self.wave_zoom * db_to_gain(item.gain_db);
        let amp = (band_h * 0.5 - 1.0) * gain;
        let limit = band_h * 0.5;
        let col = 1.0 / pps;
        for band in 0..bands {
            let cy = r.top() + band_h * (band as f32 + 0.5);
            let base = mesh.vertices.len() as u32;
            let mut n = 0u32;
            let mut x = span.0;
            while x <= span.1 {
                let local = ((x - x0) as f64 / pps).max(0.0);
                // A reversed item shows its stretch of the source from the end (D-13); a
                // warped one what its map plays there (D-10): what is seen is what is heard.
                let (t0, t1) = match item.reversed {
                    false => (offset + local, offset + local + col),
                    true => (offset + item.len - local - col, offset + item.len - local),
                };
                let (t0, t1) = (item.warp.source(t0), item.warp.source(t1));
                let (lo, hi) = if bands > 1 {
                    peaks.range_channel(band, audio.rate, &audio.channels, t0, t1)
                } else {
                    peaks.range(audio.rate, &audio.channels, t0, t1)
                };
                // Drawn through its gain line (16a): a dip shows as a smaller waveform.
                let mut fade = if item.gain_line.is_empty() { 1.0 } else { item.gain_line.gain_at(t0) };
                if local < item.fade_in.len {
                    fade *= curve(&item.fade_in, local / item.fade_in.len);
                }
                if item.len - local < item.fade_out.len {
                    fade *= curve(&item.fade_out, (item.len - local) / item.fade_out.len);
                }
                let top = (hi * amp * fade).clamp(0.5, limit);
                let bottom = (-lo * amp * fade).clamp(0.5, limit);
                // Columns are on whole points, so that they do not shimmer when the view
                // scrolls; the first is drawn at the item's own edge, not left of it.
                let at = x.max(r.left());
                mesh.colored_vertex(pos2(at, cy - top), wave);
                mesh.colored_vertex(pos2(at, cy + bottom), wave);
                if n > 0 {
                    let i = base + n * 2;
                    mesh.add_triangle(i - 2, i - 1, i);
                    mesh.add_triangle(i - 1, i + 1, i);
                }
                n += 1;
                x += 1.0;
            }
        }
    }

    /// An item's gain line (16a) drawn thin over its waveform in `r`, in the fader cap's
    /// colour: its level by the fader's law, the item's foot silence and its top +12 dB, as
    /// an automation lane draws a gain. Only in `span`, the part of the item on screen.
    pub(crate) fn draw_gain_line(&self, mesh: &mut Mesh, item: &Item, r: Rect, span: (f32, f32)) {
        if item.gain_line.is_empty() {
            return;
        }
        let y = |x: f32| {
            let t = item.start + ((x - r.left()) as f64 / self.pps).clamp(0.0, item.len);
            let db = item.source_at(t).map_or(0.0, |s| item.gain_line.db_at(s));
            r.bottom() - 1.5 - fader_pos(db) as f32 * (r.height() - 3.0)
        };
        let ink = self.theme.cap;
        let (mut x, mut last) = (span.0, pos2(span.0, y(span.0)));
        while x < span.1 {
            x = (x + 2.0).min(span.1);
            let next = pos2(x, y(x));
            // A segment as a quad 1.2 points thick, across the way it goes.
            let along = (next - last).normalized();
            let across = vec2(-along.y, along.x) * 0.6;
            let base = mesh.vertices.len() as u32;
            for p in [last - across, last + across, next + across, next - across] {
                mesh.colored_vertex(p, ink);
            }
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base, base + 2, base + 3);
            last = next;
        }
    }

    /// The transients of an item drawn in `r` (D-8), when they are shown: a thin line
    /// through the item at each, with a notch at its top, into the frame's mesh over the
    /// waveform. Not when they would be too close to tell apart, on average closer than
    /// `MIN_GAP`; nor in what of the item is off screen, outside `span`.
    pub(crate) fn draw_transients(&self, mesh: &mut Mesh, item: &Item, r: Rect, span: (f32, f32)) {
        if !self.session.view().transients_shown {
            return;
        }
        let Some(times) = self.session.transients(item) else { return };
        let xs: Vec<f32> = times
            .iter()
            .map(|t| r.left() + ((t - item.start) * self.pps) as f32)
            .filter(|x| *x >= span.0 && *x <= span.1 && *x > r.left() + 0.5)
            .collect();
        if xs.is_empty() || (span.1 - span.0) < xs.len() as f32 * MIN_GAP {
            return;
        }
        let ink = self.theme.text.gamma_multiply(0.55);
        for x in xs {
            let x = (x * 2.0).round() * 0.5;
            let base = mesh.vertices.len() as u32;
            for p in
                [pos2(x - 0.5, r.top() + 1.0), pos2(x + 0.5, r.top() + 1.0), pos2(x + 0.5, r.bottom()), pos2(x - 0.5, r.bottom())]
            {
                mesh.colored_vertex(p, ink);
            }
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base, base + 2, base + 3);
            let base = mesh.vertices.len() as u32;
            for p in [pos2(x - 3.0, r.top() + 1.0), pos2(x + 3.0, r.top() + 1.0), pos2(x, r.top() + 5.0)] {
                mesh.colored_vertex(p, ink);
            }
            mesh.add_triangle(base, base + 1, base + 2);
        }
    }

    /// The waveform of a recording so far in `r`, which begins at `from` seconds, one
    /// column a point and one band a channel as `draw_wave` does; stops where the bins do.
    pub(crate) fn draw_live_wave(&self, mesh: &mut Mesh, wave: &LiveWave, r: Rect, span: (f32, f32), ink: Color32, from: f64) {
        let x0 = r.left();
        let (bands, band_h) = bands(r.height(), wave.channels.len());
        let amp = (band_h * 0.5 - 1.0) * self.wave_zoom;
        let limit = band_h * 0.5;
        let col = 1.0 / self.pps;
        for band in 0..bands {
            let cy = r.top() + band_h * (band as f32 + 0.5);
            let base = mesh.vertices.len() as u32;
            let mut n = 0u32;
            let mut x = span.0;
            while x <= span.1 {
                let local = ((x - x0) as f64 / self.pps).max(0.0);
                let (t0, t1) = (from + local, from + local + col);
                let Some((lo, hi)) = wave.range((bands > 1).then_some(band), t0, t1) else { break };
                mesh.colored_vertex(pos2(x, cy - (hi * amp).clamp(0.5, limit)), ink);
                mesh.colored_vertex(pos2(x, cy + (-lo * amp).clamp(0.5, limit)), ink);
                if n > 0 {
                    let i = base + n * 2;
                    mesh.add_triangle(i - 2, i - 1, i);
                    mesh.add_triangle(i - 1, i + 1, i);
                }
                n += 1;
                x += 1.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use moody_model::{ClickPattern, TempoMap};

    fn ticks(subdivision: u32, seconds: f64) -> Vec<moody_model::Click> {
        ClickPattern { subdivision, ..Default::default() }.clicks(&TempoMap::default(), 0.0, seconds)
    }

    #[test]
    fn dense_clicks_are_thinned_to_beats_then_bar_starts_then_every_nth_bar() {
        // 120 bpm in 4/4: a beat is half a second, a bar two.
        let all = ticks(4, 64.0);
        assert_eq!(all.len(), 512);
        assert_eq!(thin_clicks(all.clone(), 512).0.len(), 512, "all of them when they fit");
        let (beats, tall) = thin_clicks(all.clone(), 130);
        assert_eq!((beats.len(), tall, beats.iter().all(|t| t.beat)), (128, false, true), "the subdivisions go first");
        let (bars, tall) = thin_clicks(all.clone(), 40);
        assert_eq!((bars.len(), tall, bars.iter().all(|t| t.downbeat)), (32, false, true), "then only the bar starts");
        let (some, tall) = thin_clicks(all.clone(), 8);
        let numbers: Vec<u32> = some.iter().map(|t| t.bar).collect();
        assert_eq!((numbers, tall), ([0, 4, 8, 12, 16, 20, 24, 28].to_vec(), true), "then every 4th bar");
        // However little room there is, something shows.
        assert_eq!(thin_clicks(all, 1).0.iter().map(|t| t.bar).collect::<Vec<_>>(), [0]);
    }
}
