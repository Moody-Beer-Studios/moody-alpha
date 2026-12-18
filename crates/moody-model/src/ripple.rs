//! Rippling time (D-5, D-6): taking a stretch out of the song, or putting one in, with the
//! tempo map and the automation lanes following, so that what plays on either side of the
//! edit plays as it did. Items, comps and sections are times on a timeline and are moved
//! by the actions (`moody-core`); what lives here keeps its own rules: tempo points sit on
//! beats and signatures on bars, and a lane's curve between its points depends on them.
//!
//! One edit does both: at `at` it takes out `cut` and puts in what a `slice` holds (or a
//! held stretch of `len` seconds), so deleting time, inserting silence and pasting are all
//! one splice. Bars are joined where the edit meets them: a range that is not whole bars
//! leaves one bar of another length at the join, given a signature of its own (2/4 between
//! bars of 4/4), so that every bar after it starts on the beat it did.

use crate::{AutoLane, AutoPoint, Error, Signature, TempoMap, TempoPoint};
use std::collections::BTreeMap;

/// Beats closer than this are the same place.
const EPS: f64 = 1e-6;
/// Beats are held to this grid (ticks of a quarter note) when they are this close to it:
/// a time converted to beats and back is off by rounding, and bar lines must meet exactly.
const TICKS: f64 = 1920.0;

/// The part of a bar a stretch of beats covers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarPiece {
    pub beats: f64,
    pub beats_per_bar: u32,
    pub beat_unit: u32,
    /// The bar of its map it is part of, counted from 0.
    pub bar: u32,
    /// Whether it starts on that bar's line, and ends where the bar ends.
    pub starts: bool,
    pub ends: bool,
}

impl BarPiece {
    fn full(&self) -> f64 {
        self.beats_per_bar as f64 * 4.0 / self.beat_unit as f64
    }
}

/// The tempo map of a stretch of the song, to be put in elsewhere: its points from its
/// start (the first at 0, with the tempo there) and the bars it covers.
#[derive(Clone, Debug, PartialEq)]
pub struct TempoSlice {
    pub beats: f64,
    pub points: Vec<TempoPoint>,
    pub bars: Vec<BarPiece>,
}

/// A tempo map after a splice, and where its bars went.
#[derive(Clone, Debug, PartialEq)]
pub struct Spliced {
    pub tempo: TempoMap,
    /// Each bar of the map before whose bar line is still one, to the bar it is now.
    pub bars: BTreeMap<u32, u32>,
    /// The same for the bars of the slice put in, by their bar in the map it came from.
    pub slice_bars: BTreeMap<u32, u32>,
    /// Bars the join gave a length of their own: the bar (from 0) and its signature.
    pub odd: Vec<(u32, u32, u32)>,
    /// A join could not be written as a signature: the bars after it are off their lines.
    pub off_grid: bool,
}

/// `beat` held to the tick grid when it is that close to it.
pub fn tidy_beat(beat: f64) -> f64 {
    let q = (beat * TICKS).round() / TICKS;
    if (q - beat).abs() < EPS { q } else { beat }
}

/// The signature of a bar `beats` long, in the unit given when it can be, else the
/// coarsest that writes it; none when no signature (up to 64 of a 64th) does.
pub fn odd_signature(beats: f64, unit: u32) -> Option<(u32, u32)> {
    let units = std::iter::once(unit).chain([1, 2, 4, 8, 16, 32, 64].into_iter().filter(|u| *u != unit));
    for u in units {
        let n = beats * u as f64 / 4.0;
        let whole = n.round();
        if (n - whole).abs() < EPS * u as f64 && (1.0..=64.0).contains(&whole) {
            return Some((whole as u32, u));
        }
    }
    None
}

impl TempoMap {
    /// Whether the segment that holds at `beat` ramps, and whether per second.
    fn ramps_at(&self, beat: f64) -> (bool, bool) {
        let points = self.points();
        let i = points.partition_point(|p| p.beat <= beat + EPS).saturating_sub(1);
        let ramp = points[i].ramp && i + 1 < points.len();
        (ramp, ramp && points[i].per_second)
    }

    /// The parts of bars from `from` to `to`, beats.
    pub fn bar_pieces(&self, from: f64, to: f64) -> Vec<BarPiece> {
        let mut out = Vec::new();
        if to - from <= EPS {
            return out;
        }
        let (mut bar, _) = self.bar_at(from.max(0.0) + EPS);
        loop {
            let start = self.beat_of_bar(bar);
            if start >= to - EPS {
                return out;
            }
            let s = self.signature_at_bar(bar);
            let end = start + s.bar_beats();
            let (lo, hi) = (from.max(start), to.min(end));
            if hi - lo > EPS {
                out.push(BarPiece {
                    beats: hi - lo,
                    beats_per_bar: s.beats_per_bar,
                    beat_unit: s.beat_unit,
                    bar,
                    starts: (lo - start).abs() <= EPS,
                    ends: (end - hi).abs() <= EPS,
                });
            }
            bar += 1;
        }
    }

    /// The stretch from beat `a` to `b` as a slice: what `spliced` puts in.
    pub fn slice(&self, a: f64, b: f64) -> TempoSlice {
        let (a, b) = (tidy_beat(a), tidy_beat(b.max(a)));
        let (ramp, per_second) = self.ramps_at(a);
        let mut points = vec![TempoPoint { beat: 0.0, bpm: self.bpm_at(a), ramp, per_second }];
        points.extend(
            self.points()
                .iter()
                .filter(|p| p.beat > a + EPS && p.beat < b - EPS)
                .map(|p| TempoPoint { beat: tidy_beat(p.beat - a), ..*p }),
        );
        TempoSlice { beats: b - a, points, bars: self.bar_pieces(a, b) }
    }

    /// The map with the beats from `at` to `at + cut` taken out and `slice` put in their
    /// place. After the edit the tempo goes on as it did at `at + cut`. Bars are joined
    /// where the edit meets them (see the module).
    pub fn spliced(&self, at: f64, cut: f64, slice: Option<&TempoSlice>) -> Result<Spliced, Error> {
        let at = tidy_beat(at.max(0.0));
        let end = tidy_beat(at + cut.max(0.0));
        let put = slice.map_or(0.0, |s| s.beats);
        // Points: those before, the slice's, then the tempo of `end` from where the slice ends.
        let mut points: Vec<(TempoPoint, bool)> =
            self.points().iter().filter(|p| p.beat < at - EPS).map(|p| (*p, false)).collect();
        if let Some(slice) = slice {
            for p in slice.points.iter().filter(|p| p.beat < put - EPS) {
                points.push((TempoPoint { beat: tidy_beat(at + p.beat), ..*p }, true));
            }
        }
        let after: Vec<TempoPoint> = self.points().iter().filter(|p| p.beat >= end - EPS).copied().collect();
        if after.first().is_none_or(|p| p.beat > end + EPS) {
            let (ramp, per_second) = self.ramps_at(end);
            let resume = TempoPoint { beat: tidy_beat(at + put), bpm: self.bpm_at(end), ramp, per_second };
            points.push((resume, true));
        }
        points.extend(after.into_iter().map(|p| (TempoPoint { beat: tidy_beat(p.beat - end + at + put), ..p }, false)));
        // One point a beat: the later in the list governs from there.
        let mut kept: Vec<(TempoPoint, bool)> = Vec::with_capacity(points.len());
        for (p, added) in points {
            match kept.last_mut() {
                Some(last) if (last.0.beat - p.beat).abs() <= EPS => *last = (p, added && last.1),
                _ => kept.push((p, added)),
            }
        }
        // A point put in that changes nothing (the same steady tempo goes on) is left out.
        let mut points: Vec<TempoPoint> = Vec::with_capacity(kept.len());
        for (p, added) in kept {
            let same = points.last().is_some_and(|last| !last.ramp && !p.ramp && last.bpm == p.bpm);
            if !(added && same) {
                points.push(p);
            }
        }

        // Bars: the pieces before, the slice's, then those after, joined.
        let horizon = {
            let last = self.signatures().last().map_or(0, |s| s.bar);
            let far = self.bar_at(end.max(at)).0.max(last) + 2;
            self.beat_of_bar(far)
        };
        #[derive(Clone, Copy, PartialEq)]
        enum From {
            Old,
            Slice,
        }
        let mut pieces: Vec<(From, BarPiece)> = self.bar_pieces(0.0, at).into_iter().map(|p| (From::Old, p)).collect();
        if let Some(slice) = slice {
            pieces.extend(slice.bars.iter().map(|p| (From::Slice, *p)));
        }
        pieces.extend(self.bar_pieces(end, horizon).into_iter().map(|p| (From::Old, p)));
        let mut bars: Vec<Vec<(From, BarPiece)>> = Vec::new();
        for piece in pieces {
            let open = bars.last().and_then(|b| b.last()).is_some_and(|(_, last)| !last.ends);
            match bars.last_mut() {
                Some(bar) if open && !piece.1.starts => bar.push(piece),
                _ => bars.push(vec![piece]),
            }
        }
        let mut out =
            Spliced { tempo: self.clone(), bars: BTreeMap::new(), slice_bars: BTreeMap::new(), odd: Vec::new(), off_grid: false };
        let mut signatures: Vec<Signature> = Vec::new();
        for (n, bar) in bars.iter().enumerate() {
            let n = n as u32;
            let (from, first) = bar[0];
            if first.starts {
                match from {
                    From::Old => out.bars.insert(first.bar, n),
                    From::Slice => out.slice_bars.insert(first.bar, n),
                };
            }
            let len = tidy_beat(bar.iter().map(|(_, p)| p.beats).sum());
            let fits = bar.iter().rev().find(|(_, p)| (p.full() - len).abs() <= EPS);
            let (beats_per_bar, beat_unit) = match fits {
                Some((_, p)) => (p.beats_per_bar, p.beat_unit),
                None => match odd_signature(len, first.beat_unit) {
                    Some(sig) => {
                        out.odd.push((n, sig.0, sig.1));
                        sig
                    }
                    None => {
                        out.off_grid = true;
                        (first.beats_per_bar, first.beat_unit)
                    }
                },
            };
            if signatures.last().is_none_or(|s| (s.beats_per_bar, s.beat_unit) != (beats_per_bar, beat_unit)) {
                signatures.push(Signature { bar: n, beats_per_bar, beat_unit });
            }
        }
        if signatures.is_empty() {
            signatures.push(self.signatures()[0]);
        }
        out.tempo = TempoMap::new(points, signatures)?;
        Ok(out)
    }
}

impl AutoLane {
    /// The value the lane arrives at `t` with, from before it: at a jump, the value before
    /// the jump. None when it has no points.
    pub fn value_before(&self, t: f64) -> Option<f64> {
        let points = &self.points;
        let first = points.first()?;
        let next = points.partition_point(|p| p.t < t);
        if next == 0 {
            return Some(first.v);
        }
        let a = points[next - 1];
        let Some(b) = points.get(next) else { return Some(a.v) };
        if t == b.t {
            return Some(b.v);
        }
        Some(self.between(a, *b, t))
    }

    /// The curve from `a` to `b` seconds, from 0: its points there, with one at each end at
    /// the value the lane has there, so that it plays the same wherever it is put. Empty
    /// for a lane with no points. A bent segment cut by `b` is the same bend again; one
    /// cut by `a` goes on as near as one bend says it (`bend_from`).
    pub fn slice(&self, a: f64, b: f64) -> Vec<AutoPoint> {
        let (Some(start), Some(end)) = (self.point_at(a), self.value_before(b)) else { return Vec::new() };
        let mut out = vec![AutoPoint { t: 0.0, ..start }];
        out.extend(self.points.iter().filter(|p| p.t > a && p.t < b).map(|p| AutoPoint { t: p.t - a, ..*p }));
        out.push(AutoPoint::new(b - a, end));
        out
    }

    /// The points after taking out the `cut` seconds from `at`, and putting in `len`
    /// seconds there that play `slice` (from 0), or, with none, hold the value the lane
    /// has at the end of the cut. What lies on either side plays as it did: the values at
    /// the edges are kept by points there.
    pub fn spliced(&self, at: f64, cut: f64, len: f64, slice: Option<&[AutoPoint]>) -> Vec<AutoPoint> {
        let slice = slice.filter(|s| !s.is_empty());
        if self.points.is_empty() {
            // Nothing to keep on either side: what is put in plays alone.
            return slice.map_or_else(Vec::new, |s| s.iter().map(|p| AutoPoint { t: p.t + at, ..*p }).collect());
        }
        let end = at + cut;
        let mut out: Vec<(AutoPoint, bool)> = self.points.iter().filter(|p| p.t < at).map(|p| (*p, false)).collect();
        let (left, right) = (self.value_before(at).expect("it has points"), self.value_at(end).expect("it has points"));
        out.push((AutoPoint::new(at, left), true));
        match slice {
            Some(slice) => out.extend(slice.iter().map(|p| (AutoPoint { t: p.t.clamp(0.0, len) + at, ..*p }, true))),
            None => out.push((AutoPoint::new(at, right), true)),
        }
        // What is left of a bent segment the cut ends in goes on bent.
        out.push((AutoPoint::new(at + len, right).bent(self.bend_from(end)), true));
        out.extend(self.points.iter().filter(|p| p.t > end).map(|p| (AutoPoint { t: p.t - cut + len, ..*p }, false)));
        self.pruned(out)
    }

    /// `points` without those of them marked as put in that change nothing heard: one
    /// that repeats its neighbour, stands before the first or after the last with its
    /// value, or lies on the curve between its neighbours.
    fn pruned(&self, mut points: Vec<(AutoPoint, bool)>) -> Vec<AutoPoint> {
        let tolerance = (self.max - self.min).abs() * 1e-12;
        let same = |a: f64, b: f64| (a - b).abs() <= tolerance;
        loop {
            let redundant = (0..points.len()).find(|&i| {
                let (p, added) = points[i];
                if !added {
                    return false;
                }
                let prev = i.checked_sub(1).map(|j| points[j].0);
                let next = points.get(i + 1).map(|n| n.0);
                match (prev, next) {
                    (None, None) => false,
                    (Some(q), None) | (None, Some(q)) => same(q.v, p.v),
                    (Some(q), Some(r)) => {
                        if (q.t == p.t && same(q.v, p.v)) || (r.t == p.t && same(r.v, p.v)) {
                            return true;
                        }
                        if q.t == p.t || r.t == p.t || r.t <= q.t {
                            return false;
                        }
                        if self.stepped() {
                            return same(q.v, p.v);
                        }
                        // On the curve, and bending on as it does: else taking it out moves it.
                        let on = crate::automation::bend_after(q.bend, (p.t - q.t) / (r.t - q.t));
                        same(self.between(q, r, p.t), p.v) && (on - p.bend).abs() <= 1e-9
                    }
                }
            });
            match redundant {
                Some(i) => {
                    points.remove(i);
                }
                None => return points.into_iter().map(|(p, _)| p).collect(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AutoTarget, Law};

    fn four_four() -> TempoMap {
        TempoMap::constant(120.0, 4, 4).unwrap()
    }

    #[test]
    fn deleting_whole_bars_moves_later_signatures_by_as_many_bars() {
        let mut map = four_four();
        map.set_signature(Signature { bar: 6, beats_per_bar: 3, beat_unit: 4 }).unwrap();
        map.set_point(TempoPoint::new(28.0, 90.0, false)).unwrap();
        let out = map.spliced(8.0, 8.0, None).unwrap();
        assert_eq!(out.tempo.signatures()[1].bar, 4);
        assert_eq!(out.tempo.points()[1].beat, 20.0);
        assert_eq!(out.bars.get(&4), Some(&2), "bar 5's line is now bar 3's");
        assert!(out.odd.is_empty() && !out.off_grid);
    }

    #[test]
    fn a_range_that_is_not_whole_bars_leaves_a_bar_with_a_signature_of_its_own() {
        // One beat out of bar 2: it has three left, and bar 3 is 4/4 again.
        let out = four_four().spliced(5.0, 1.0, None).unwrap();
        let sigs: Vec<_> = out.tempo.signatures().iter().map(|s| (s.bar, s.beats_per_bar, s.beat_unit)).collect();
        assert_eq!(sigs, [(0, 4, 4), (1, 3, 4), (2, 4, 4)]);
        assert_eq!(out.odd, [(1, 3, 4)]);
        assert_eq!(out.tempo.beat_of_bar(2), 7.0, "bar 3 starts where it did, one beat earlier");
    }

    #[test]
    fn putting_back_what_was_taken_gives_the_map_it_was() {
        let mut map = four_four();
        map.set_signature(Signature { bar: 3, beats_per_bar: 6, beat_unit: 8 }).unwrap();
        map.set_point(TempoPoint::new(6.0, 100.0, true)).unwrap();
        map.set_point(TempoPoint::new(20.0, 140.0, false)).unwrap();
        for (a, b) in [(4.0, 12.0), (5.0, 6.5), (13.0, 17.0)] {
            let slice = map.slice(a, b);
            let cut = map.spliced(a, b - a, None).unwrap().tempo;
            let back = cut.spliced(a, 0.0, Some(&slice)).unwrap().tempo;
            for beat in [0.0, 3.0, 7.5, 12.0, 19.0, 25.0, 40.0] {
                assert!((back.secs_at(beat) - map.secs_at(beat)).abs() < 1e-9, "{a}..{b} at beat {beat}");
            }
            assert_eq!(back.signatures(), map.signatures(), "{a}..{b}");
        }
    }

    #[test]
    fn a_stretch_with_no_signature_for_it_says_the_bars_are_off() {
        let out = four_four().spliced(1.0, 0.123_456, None).unwrap();
        assert!(out.off_grid);
    }

    #[test]
    fn a_lane_keeps_its_values_on_both_sides_of_a_cut() {
        let mut lane = AutoLane::new(AutoTarget::Pan, "Pan", Law::Linear, -1.0, 1.0);
        lane.points = vec![AutoPoint::new(0.0, -1.0), AutoPoint::new(10.0, 1.0)];
        let near = |got: Vec<AutoPoint>, want: &[(f64, f64)]| {
            assert_eq!(got.len(), want.len(), "{got:?}");
            for (p, (t, v)) in got.iter().zip(want) {
                assert!((p.t - t).abs() < 1e-12 && (p.v - v).abs() < 1e-12, "{got:?}");
            }
        };
        near(lane.spliced(2.0, 2.0, 0.0, None), &[(0.0, -1.0), (2.0, -0.6), (2.0, -0.2), (8.0, 1.0)]);
        // A hold put in: the value at the place, then the rest later.
        near(lane.spliced(5.0, 0.0, 2.0, None), &[(0.0, -1.0), (5.0, 0.0), (7.0, 0.0), (12.0, 1.0)]);
    }
}
