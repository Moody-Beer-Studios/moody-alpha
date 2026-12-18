//! The tempo map (M-1): tempo points and time signatures, and the conversions between
//! seconds, beats and bars that go through them.
//!
//! A beat is always a quarter note, whatever the signature: a 6/8 bar is 3 beats long.
//! Tempo points sit at beats, signatures at bars, so changing a signature moves no point.

use crate::Error;
use serde::{Deserialize, Serialize};

/// The slowest and fastest tempo a point may have, quarter notes per minute.
pub const BPM_RANGE: std::ops::RangeInclusive<f64> = 20.0..=400.0;

/// A tempo from `beat` on.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TempoPoint {
    /// Quarter-note beats from the start.
    pub beat: f64,
    /// Quarter notes per minute.
    pub bpm: f64,
    /// Whether the tempo changes evenly, per beat, to that of the next point. Otherwise it
    /// holds until the next point. On the last point it has no effect.
    pub ramp: bool,
    /// The ramp is even per second rather than per beat: a straight line against time, as
    /// Reaper's is (measured: `tools/reaper_tempo.py`). No effect without `ramp`. Written
    /// only when set.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub per_second: bool,
}

impl TempoPoint {
    /// A point whose ramp, if it has one, is even per beat.
    pub fn new(beat: f64, bpm: f64, ramp: bool) -> Self {
        Self { beat, bpm, ramp, per_second: false }
    }
}

/// A signature from the start of `bar` on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signature {
    /// Counted from 0.
    pub bar: u32,
    pub beats_per_bar: u32,
    pub beat_unit: u32,
}

impl Signature {
    /// The length of one bar in quarter-note beats.
    pub fn bar_beats(&self) -> f64 {
        self.beats_per_bar as f64 * 4.0 / self.beat_unit as f64
    }
}

/// Always has a point at beat 0 and a signature at bar 0, and both lists are sorted
/// without duplicates. The fields are private so that no map can be made that breaks
/// that: every way in, deserialising included, is checked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Unchecked")]
pub struct TempoMap {
    points: Vec<TempoPoint>,
    signatures: Vec<Signature>,
}

#[derive(Deserialize)]
struct Unchecked {
    points: Vec<TempoPoint>,
    signatures: Vec<Signature>,
}

impl TryFrom<Unchecked> for TempoMap {
    type Error = Error;

    fn try_from(u: Unchecked) -> Result<Self, Error> {
        TempoMap::new(u.points, u.signatures)
    }
}

impl Default for TempoMap {
    /// 120 bpm in 4/4.
    fn default() -> Self {
        Self::constant(120.0, 4, 4).expect("the default tempo is valid")
    }
}

impl TempoMap {
    /// Checks and sorts the points and signatures.
    pub fn new(mut points: Vec<TempoPoint>, mut signatures: Vec<Signature>) -> Result<Self, Error> {
        points.sort_by(|a, b| a.beat.total_cmp(&b.beat));
        signatures.sort_by_key(|s| s.bar);
        for p in &points {
            check_point(p)?;
        }
        for s in &signatures {
            check_signature(s)?;
        }
        if points.first().is_none_or(|p| p.beat != 0.0) {
            return Err(Error::Invalid("a tempo map needs a tempo at beat 0".into()));
        }
        if signatures.first().is_none_or(|s| s.bar != 0) {
            return Err(Error::Invalid("a tempo map needs a signature at the first bar".into()));
        }
        if points.windows(2).any(|w| w[0].beat == w[1].beat) {
            return Err(Error::Invalid("two tempo points are at the same beat".into()));
        }
        if signatures.windows(2).any(|w| w[0].bar == w[1].bar) {
            return Err(Error::Invalid("two signatures start at the same bar".into()));
        }
        Ok(Self { points, signatures })
    }

    /// One tempo and one signature throughout.
    pub fn constant(bpm: f64, beats_per_bar: u32, beat_unit: u32) -> Result<Self, Error> {
        Self::new(vec![TempoPoint::new(0.0, bpm, false)], vec![Signature { bar: 0, beats_per_bar, beat_unit }])
    }

    pub fn points(&self) -> &[TempoPoint] {
        &self.points
    }

    pub fn signatures(&self) -> &[Signature] {
        &self.signatures
    }

    /// Adds a point, or replaces the one at the same beat.
    pub fn set_point(&mut self, point: TempoPoint) -> Result<(), Error> {
        check_point(&point)?;
        match self.points.iter().position(|p| p.beat == point.beat) {
            Some(i) => self.points[i] = point,
            None => {
                let i = self.points.partition_point(|p| p.beat < point.beat);
                self.points.insert(i, point);
            }
        }
        Ok(())
    }

    /// Removes the point at `beat`. The first point cannot go.
    pub fn remove_point(&mut self, beat: f64) -> Result<TempoPoint, Error> {
        match self.points.iter().position(|p| p.beat == beat) {
            Some(0) => Err(Error::Invalid("the first tempo point cannot be removed".into())),
            Some(i) => Ok(self.points.remove(i)),
            None => Err(Error::Invalid(format!("there is no tempo point at beat {beat}"))),
        }
    }

    /// Adds a signature, or replaces the one at the same bar.
    pub fn set_signature(&mut self, signature: Signature) -> Result<(), Error> {
        check_signature(&signature)?;
        match self.signatures.iter().position(|s| s.bar == signature.bar) {
            Some(i) => self.signatures[i] = signature,
            None => {
                let i = self.signatures.partition_point(|s| s.bar < signature.bar);
                self.signatures.insert(i, signature);
            }
        }
        Ok(())
    }

    /// Removes the signature at `bar`. The first signature cannot go.
    pub fn remove_signature(&mut self, bar: u32) -> Result<Signature, Error> {
        match self.signatures.iter().position(|s| s.bar == bar) {
            Some(0) => Err(Error::Invalid("the first signature cannot be removed".into())),
            Some(i) => Ok(self.signatures.remove(i)),
            None => Err(Error::Invalid(format!("there is no signature at bar {}", bar + 1))),
        }
    }

    /// The `i`th stretch between points: its first point, and the beat it ends at with the
    /// tempo reached there, or `None` when it runs on forever.
    fn segment(&self, i: usize) -> (TempoPoint, Option<(f64, f64)>) {
        let p = self.points[i];
        (p, self.points.get(i + 1).map(|n| (n.beat, if p.ramp { n.bpm } else { p.bpm })))
    }

    /// How the tempo moves within a segment: by `k` bpm a beat, or, even per second, by
    /// `k` bpm² a beat (there T² is what is linear in beats: T = T₀ + a·s gives
    /// b = (T₀·s + a·s²/2) / 60, so T² = T₀² + 120·a·b).
    fn slope(p: TempoPoint, end: Option<(f64, f64)>) -> f64 {
        end.map_or(0.0, |(beat, bpm)| match p.per_second {
            true => (bpm * bpm - p.bpm * p.bpm) / (beat - p.beat),
            false => (bpm - p.bpm) / (beat - p.beat),
        })
    }

    /// The tempo `beats` beats into a segment.
    fn segment_bpm(p: TempoPoint, k: f64, beats: f64) -> f64 {
        match p.per_second {
            true => (p.bpm * p.bpm + k * beats).max(0.0).sqrt(),
            false => p.bpm + k * beats,
        }
    }

    /// Seconds from the segment's start to `beats` beats into it. Even per beat the tempo
    /// T = T₀ + k·b, so the time is ∫ 60/T db = 60/k · ln(1 + k·b/T₀). Even per second it is
    /// the root of the quadratic above, written so that it holds as the slope goes to 0.
    fn segment_secs(p: TempoPoint, k: f64, beats: f64) -> f64 {
        if k == 0.0 {
            60.0 * beats / p.bpm
        } else if p.per_second {
            120.0 * beats / (p.bpm + Self::segment_bpm(p, k, beats))
        } else {
            60.0 / k * (k * beats / p.bpm).ln_1p()
        }
    }

    /// The inverse of `segment_secs`: b = T₀/k · (e^(k·s/60) − 1), or the quadratic itself.
    fn segment_beats(p: TempoPoint, k: f64, secs: f64) -> f64 {
        if k == 0.0 {
            secs * p.bpm / 60.0
        } else if p.per_second {
            (p.bpm * secs + k / 240.0 * secs * secs) / 60.0
        } else {
            p.bpm / k * (k * secs / 60.0).exp_m1()
        }
    }

    /// The time at a beat, seconds. Before 0 the first tempo is carried backwards.
    pub fn secs_at(&self, beat: f64) -> f64 {
        let mut secs = 0.0;
        for i in 0..self.points.len() {
            let (p, end) = self.segment(i);
            let k = Self::slope(p, end);
            match end {
                Some((next, _)) if beat > next => secs += Self::segment_secs(p, k, next - p.beat),
                _ => return secs + Self::segment_secs(p, k, beat - p.beat),
            }
        }
        unreachable!("the last segment runs on forever")
    }

    /// The beat at a time, the inverse of `secs_at`.
    pub fn beat_at(&self, secs: f64) -> f64 {
        let mut start = 0.0;
        for i in 0..self.points.len() {
            let (p, end) = self.segment(i);
            let k = Self::slope(p, end);
            match end {
                Some((next, _)) => {
                    let len = Self::segment_secs(p, k, next - p.beat);
                    if secs <= start + len {
                        return (p.beat + Self::segment_beats(p, k, secs - start)).min(next);
                    }
                    start += len;
                }
                None => return p.beat + Self::segment_beats(p, k, secs - start),
            }
        }
        unreachable!("the last segment runs on forever")
    }

    /// The tempo at a beat, quarter notes per minute.
    pub fn bpm_at(&self, beat: f64) -> f64 {
        let i = self.points.partition_point(|p| p.beat <= beat).saturating_sub(1);
        let (p, end) = self.segment(i);
        Self::segment_bpm(p, Self::slope(p, end), (beat - p.beat).max(0.0))
    }

    /// The signature in force in `bar`.
    pub fn signature_at_bar(&self, bar: u32) -> Signature {
        let i = self.signatures.partition_point(|s| s.bar <= bar).saturating_sub(1);
        self.signatures[i]
    }

    /// The beat a bar starts at.
    pub fn beat_of_bar(&self, bar: u32) -> f64 {
        let mut beat = 0.0;
        for (i, s) in self.signatures.iter().enumerate() {
            let until = self.signatures.get(i + 1).map_or(bar, |n| n.bar.min(bar));
            beat += (until - s.bar) as f64 * s.bar_beats();
            if until == bar {
                break;
            }
        }
        beat
    }

    /// The bar a beat is in, and how many beats into it. Before 0 that is bar 0 and a
    /// negative beat.
    pub fn bar_at(&self, beat: f64) -> (u32, f64) {
        let mut start = 0.0;
        for (i, s) in self.signatures.iter().enumerate() {
            let len = s.bar_beats();
            let end = self.signatures.get(i + 1).map(|n| start + (n.bar - s.bar) as f64 * len);
            if end.is_none_or(|end| beat < end) {
                let bars = ((beat - start) / len).floor().max(0.0);
                return (s.bar + bars as u32, beat - start - bars * len);
            }
            start = end.expect("checked above");
        }
        unreachable!("the last signature runs on forever")
    }

    /// The time a bar starts at, seconds.
    pub fn bar_start_secs(&self, bar: u32) -> f64 {
        self.secs_at(self.beat_of_bar(bar))
    }

    /// The position at a time in bars: the bar it is in plus the fraction of it gone by.
    pub fn bar_at_secs(&self, secs: f64) -> f64 {
        let (bar, within) = self.bar_at(self.beat_at(secs));
        bar as f64 + within / self.signature_at_bar(bar).bar_beats()
    }
}

fn check_point(p: &TempoPoint) -> Result<(), Error> {
    if !(p.beat.is_finite() && p.beat >= 0.0) {
        return Err(Error::Invalid(format!("a tempo point cannot be at beat {}", p.beat)));
    }
    if !BPM_RANGE.contains(&p.bpm) {
        let (low, high) = (BPM_RANGE.start(), BPM_RANGE.end());
        return Err(Error::Invalid(format!("a tempo is between {low} and {high} bpm, not {}", p.bpm)));
    }
    Ok(())
}

fn check_signature(s: &Signature) -> Result<(), Error> {
    if !(1..=64).contains(&s.beats_per_bar) || !(1..=64).contains(&s.beat_unit) || !s.beat_unit.is_power_of_two() {
        return Err(Error::Invalid(format!(
            "{}/{} is not a signature: 1 to 64 beats of a whole, half, quarter… note",
            s.beats_per_bar, s.beat_unit
        )));
    }
    Ok(())
}
