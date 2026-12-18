//! The gain line of an audio item (16a): its level over time, a line of points it plays its
//! source through before its gain and its fades.
//!
//! The points are kept in seconds of the item's *source*, not of the timeline nor of its
//! unwarped frame: a dip belongs to the words under it, so it stays on them when the item
//! is slipped, trimmed, stretched or reversed. A split leaves the whole line on both halves,
//! as it leaves the warp map: each plays what is inside it, and a trim back out finds the
//! line as it was.
//!
//! Between two points the level moves along the fader's law (`fader_pos`), as a gain lane
//! of automation does, bent by the first point's `bend`; before the first point and after
//! the last it holds. No points is 0 dB. `FADER_FLOOR_DB` is silence (−∞).

use crate::automation::{AutoPoint, FADER_FLOOR_DB, FADER_TOP_DB, bent, fader_db, fader_pos};
use serde::{Deserialize, Serialize};

/// The lowest and highest a point of a gain line sets, dB: the floor is silence.
pub const GAIN_LINE_RANGE: (f64, f64) = (FADER_FLOOR_DB, FADER_TOP_DB);

/// Two points closer than this, source seconds, are at one place.
pub const GAIN_POINT_GAP: f64 = 0.001;

/// An item's gain line: its points by source second, each a level in dB.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GainLine(pub Vec<AutoPoint>);

impl GainLine {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn points(&self) -> &[AutoPoint] {
        &self.0
    }

    /// The level at source second `s`, dB: 0 with no points. Never allocates: the audio
    /// thread calls it.
    pub fn db_at(&self, s: f64) -> f64 {
        let points = &self.0;
        let Some(first) = points.first() else { return 0.0 };
        let next = points.partition_point(|p| p.t <= s);
        if next == 0 {
            return first.v;
        }
        let a = points[next - 1];
        let Some(b) = points.get(next) else { return a.v };
        if b.t <= a.t || s <= a.t || a.v == b.v {
            return a.v;
        }
        let x = bent((s - a.t) / (b.t - a.t), a.bend);
        let (pa, pb) = (fader_pos(a.v), fader_pos(b.v));
        fader_db(pa + (pb - pa) * x)
    }

    /// The factor the line sets at source second `s`: 0 at the floor.
    pub fn gain_at(&self, s: f64) -> f32 {
        gain(self.db_at(s))
    }

    /// The index of the point nearest `s` within `reach` seconds.
    pub fn nearest(&self, s: f64, reach: f64) -> Option<usize> {
        let (i, d) = self.0.iter().enumerate().map(|(i, p)| (i, (p.t - s).abs())).min_by(|a, b| a.1.total_cmp(&b.1))?;
        (d <= reach).then_some(i)
    }

    /// With a point at `s` setting `db` (held to `GAIN_LINE_RANGE`), in its place among the
    /// others. None when there is one there already.
    pub fn with_point(&self, s: f64, db: f64) -> Option<GainLine> {
        if self.nearest(s, GAIN_POINT_GAP).is_some() {
            return None;
        }
        let mut out = self.clone();
        let i = self.0.partition_point(|p| p.t < s);
        out.0.insert(i, AutoPoint::new(s, clamp_db(db)));
        Some(out)
    }

    /// With point `i` moved to `s`, kept between its neighbours, setting `db`.
    pub fn moved(&self, i: usize, s: f64, db: f64) -> GainLine {
        let mut out = self.clone();
        let lo = i.checked_sub(1).map_or(f64::NEG_INFINITY, |j| self.0[j].t);
        let hi = self.0.get(i + 1).map_or(f64::INFINITY, |p| p.t);
        out.0[i].t = s.clamp(lo, hi);
        out.0[i].v = clamp_db(db);
        out
    }

    /// With point `i` taken out.
    pub fn without(&self, i: usize) -> GainLine {
        let mut out = self.clone();
        out.0.remove(i);
        out
    }

    /// With the line over source seconds `a` to `b` (`a` ≤ `b`) set by `f` from the level
    /// each point had, ramped in and out over `ramp` seconds outside them: the levels at
    /// `a − ramp` and `b + ramp` stay as they were, the points at `a` and `b` and every one
    /// between take `f` of theirs, and what was inside the ramps goes. So a stretch is
    /// raised, lowered or muted by four points, and doing it again moves the same four.
    pub fn over(&self, a: f64, b: f64, ramp: f64, f: impl Fn(f64) -> f64) -> GainLine {
        let (lo, hi) = (a - ramp, b + ramp);
        let near = |p: &AutoPoint, s: f64| (p.t - s).abs() < GAIN_POINT_GAP;
        let mut out: Vec<AutoPoint> = Vec::new();
        for p in &self.0 {
            if p.t >= a - GAIN_POINT_GAP && p.t <= b + GAIN_POINT_GAP {
                out.push(AutoPoint { v: clamp_db(f(p.v)), ..*p });
            } else if p.t <= lo + GAIN_POINT_GAP || p.t >= hi - GAIN_POINT_GAP {
                out.push(*p);
            }
        }
        for (s, db) in [(a, f(self.db_at(a))), (b, f(self.db_at(b))), (lo, self.db_at(lo)), (hi, self.db_at(hi))] {
            if !out.iter().any(|p| near(p, s)) {
                out.push(AutoPoint::new(s, clamp_db(db)));
            }
        }
        out.sort_by(|p, q| p.t.total_cmp(&q.t));
        GainLine(out)
    }

    /// Without the points that change nothing: one level with both its neighbours, or at
    /// an end with the one it has (which then holds), or alone at 0 dB.
    pub fn tidy(mut self) -> GainLine {
        let mut i = 0;
        while i < self.0.len() {
            let v = self.0[i].v;
            let prev = i.checked_sub(1).map(|j| self.0[j].v);
            let next = self.0.get(i + 1).map(|p| p.v);
            let idle = match (prev, next) {
                (None, None) => v == 0.0,
                (Some(p), Some(n)) => p == v && n == v,
                (Some(o), None) | (None, Some(o)) => o == v,
            };
            if idle {
                self.0.remove(i);
                i = i.saturating_sub(1);
            } else {
                i += 1;
            }
        }
        self
    }

    /// Whether its points are in order, at finite times, and in `GAIN_LINE_RANGE`.
    pub fn is_valid(&self) -> bool {
        let (lo, hi) = GAIN_LINE_RANGE;
        self.0.iter().all(|p| p.t.is_finite() && p.bend.is_finite() && (lo..=hi).contains(&p.v))
            && self.0.windows(2).all(|w| w[0].t <= w[1].t)
    }
}

/// `db` held to `GAIN_LINE_RANGE`; not a number is 0 dB.
fn clamp_db(db: f64) -> f64 {
    if db.is_nan() { 0.0 } else { db.clamp(GAIN_LINE_RANGE.0, GAIN_LINE_RANGE.1) }
}

/// The factor of a level on the line, dB: 0 at the floor.
pub fn gain(db: f64) -> f32 {
    if db <= FADER_FLOOR_DB { 0.0 } else { 10f64.powf(db / 20.0) as f32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(points: &[(f64, f64)]) -> GainLine {
        GainLine(points.iter().map(|&(t, v)| AutoPoint::new(t, v)).collect())
    }

    #[test]
    fn no_points_is_0_db_and_the_ends_hold() {
        assert_eq!(GainLine::default().db_at(3.0), 0.0);
        let l = line(&[(1.0, -6.0), (2.0, -12.0)]);
        assert_eq!(l.db_at(0.0), -6.0);
        assert_eq!(l.db_at(1.0), -6.0);
        assert_eq!(l.db_at(5.0), -12.0);
    }

    #[test]
    fn between_points_it_moves_along_the_faders_law() {
        let l = line(&[(0.0, 0.0), (1.0, FADER_FLOOR_DB)]);
        let half = l.db_at(0.5);
        assert!((half - fader_db(fader_pos(0.0) * 0.5)).abs() < 1e-9, "{half}");
        assert_eq!(l.gain_at(1.0), 0.0, "the floor is silence");
        // Falling all the way, never back up.
        let mut last = f64::INFINITY;
        for n in 0..=100 {
            let db = l.db_at(n as f64 / 100.0);
            assert!(db <= last);
            last = db;
        }
    }

    #[test]
    fn a_point_is_added_in_order_but_not_on_another_and_moves_only_between_its_neighbours() {
        let l = line(&[(1.0, 0.0), (3.0, 0.0)]);
        let l = l.with_point(2.0, -6.0).unwrap();
        assert_eq!(l.points().iter().map(|p| p.t).collect::<Vec<_>>(), [1.0, 2.0, 3.0]);
        assert!(l.with_point(2.0005, 0.0).is_none());
        let m = l.moved(1, 5.0, 40.0);
        assert_eq!((m.0[1].t, m.0[1].v), (3.0, FADER_TOP_DB));
        assert!(m.is_valid());
        assert_eq!(l.without(1), line(&[(1.0, 0.0), (3.0, 0.0)]));
    }

    #[test]
    fn a_stretch_is_changed_by_four_points_and_again_by_the_same_four() {
        let flat = GainLine::default();
        let raised = flat.over(1.0, 2.0, 0.01, |db| db + 1.0);
        let at = |l: &GainLine| l.points().iter().map(|p| (p.t, p.v)).collect::<Vec<_>>();
        assert_eq!(at(&raised), [(0.99, 0.0), (1.0, 1.0), (2.0, 1.0), (2.01, 0.0)]);
        let twice = raised.over(1.0, 2.0, 0.01, |db| db + 1.0);
        assert_eq!(at(&twice), [(0.99, 0.0), (1.0, 2.0), (2.0, 2.0), (2.01, 0.0)]);
        assert_eq!(raised.db_at(1.5), 1.0);
        // Back to 0 dB over it, and nothing is left that does anything.
        assert!(twice.over(1.0, 2.0, 0.01, |_| 0.0).tidy().is_empty());
        // A level that holds is kept: the last point at −6 dB is the line.
        let held = line(&[(1.0, -6.0), (2.0, -6.0), (3.0, -6.0)]).tidy();
        assert_eq!((held.points().len(), held.db_at(0.0)), (1, -6.0));
    }
}
