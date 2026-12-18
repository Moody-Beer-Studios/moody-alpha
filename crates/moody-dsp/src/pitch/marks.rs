//! Pitch marks: one a period through every voiced stretch, on the period's main peak, so
//! that a grain cut around a mark holds one pulse of the voice with its ringing, and two
//! grains are cut alike.
//!
//! From the highest peak of a stretch the marks step out both ways, a period of the track
//! at a time, each onto the highest sample near where the step lands. "Near" leans to the
//! landing place: of two peaks as high, the one that keeps the spacing wins, so the marks
//! do not hop between the two.

use super::detect::Track;
use std::ops::Range;

/// How far from where a step lands a peak is looked for, in periods.
const SEARCH: f64 = 0.3;
/// How much less a peak at the end of the search counts than one where the step lands.
const LEAN: f64 = 0.5;

/// A voiced stretch: the frames of the track, and its marks (samples, between samples
/// where the peak is), rising.
#[derive(Clone, Debug, PartialEq)]
pub struct Voiced {
    pub frames: Range<usize>,
    pub marks: Vec<f64>,
}

/// The marks of every voiced stretch of `track`, which was made from `x`. A stretch with
/// room for fewer than three is left out: it is played as it is.
pub fn marks(x: &[f32], track: &Track) -> Vec<Voiced> {
    let hop = track.hop() as f64;
    track
        .voiced()
        .into_iter()
        .filter_map(|frames| {
            // The stretch reaches half a frame past its outer frames.
            let from = ((frames.start as f64 - 0.5) * hop).max(0.0).ceil() as usize;
            let to = (((frames.end as f64 - 0.5) * hop).floor() as usize).min(x.len());
            if from >= to {
                return None;
            }
            let span = &x[from..to];
            // Peaks are the side that reaches furthest: a voice's pulses point one way.
            let (low, high) = span.iter().fold((0.0f32, 0.0f32), |(lo, hi), s| (lo.min(*s), hi.max(*s)));
            let sign = if -low > high { -1.0f32 } else { 1.0 };
            let value = |i: i64| if i >= 0 && (i as usize) < x.len() { (sign * x[i as usize]) as f64 } else { 0.0 };
            let start = from + (0..span.len()).max_by(|a, b| (sign * span[*a]).total_cmp(&(sign * span[*b]))).unwrap();

            // The peak near `landing`, a step of `period` from the last mark.
            let peak = |landing: f64, period: f64| -> f64 {
                let reach = SEARCH * period;
                let (a, b) = ((landing - reach).ceil() as i64, (landing + reach).floor() as i64);
                let score = |i: i64| value(i).max(0.0) * (1.0 - LEAN * ((i as f64 - landing) / reach).powi(2));
                let Some(i) = (a..=b).max_by(|i, j| score(*i).total_cmp(&score(*j))).filter(|i| score(*i) > 0.0) else {
                    return landing;
                };
                between(value(i - 1), value(i), value(i + 1)) + i as f64
            };

            let first = start as f64 + between(value(start as i64 - 1), value(start as i64), value(start as i64 + 1));
            let mut back = vec![first];
            loop {
                let last = *back.last().unwrap();
                let period = track.period_in(&frames, last);
                let next = peak(last - period, period).min(last - 0.5 * period);
                if next < from as f64 {
                    break;
                }
                back.push(next);
            }
            let mut marks: Vec<f64> = back.into_iter().rev().collect();
            loop {
                let last = *marks.last().unwrap();
                let period = track.period_in(&frames, last);
                let next = peak(last + period, period).max(last + 0.5 * period);
                if next >= to as f64 {
                    break;
                }
                marks.push(next);
            }
            (marks.len() >= 3).then_some(Voiced { frames, marks })
        })
        .collect()
}

/// Where between samples the top of a peak is, from the sample before, the peak's and the
/// one after: the top of the parabola through them, at most half a sample away.
fn between(before: f64, at: f64, after: f64) -> f64 {
    let curve = before - 2.0 * at + after;
    if curve < 0.0 { (0.5 * (before - after) / curve).clamp(-0.5, 0.5) } else { 0.0 }
}
