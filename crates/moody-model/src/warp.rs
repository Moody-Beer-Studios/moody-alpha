//! Warp markers (D-10): where an audio item plays which second of its source.
//!
//! The map is kept in the item's *unwarped frame*: a marker's `at` is the source second
//! the item would play at that place if it were not warped (its offset plus the time from
//! its start), and `src` the second it plays there instead. Moving an item, trimming or
//! splitting it changes its start and offset together and leaves that frame as it was, so
//! every edit that knew nothing of warping keeps the audio where it was heard; a slip
//! slides the warped audio with its markers, as it slides unwarped audio.
//!
//! Between markers the map is a straight line (a constant stretch); before the first and
//! after the last it carries on with the slope of the outer piece, so the item's edges
//! act as markers where markers are pinned there. No markers is no warp.

use serde::{Deserialize, Serialize};

/// The slowest and fastest a piece of an item may play its source: a quarter of the
/// speed, four times the speed.
pub const STRETCH_RANGE: (f64, f64) = (0.25, 4.0);

/// Two markers closer than this, seconds, are one.
pub const MARKER_GAP: f64 = 0.002;

/// A point of the map: heard at `at` (the unwarped frame), playing the source at `src`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WarpMarker {
    pub at: f64,
    pub src: f64,
}

/// An item's warp map: its markers in order, both coordinates rising.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Warp(pub Vec<WarpMarker>);

impl Warp {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn markers(&self) -> &[WarpMarker] {
        &self.0
    }

    /// The source second played at `x` of the unwarped frame.
    pub fn source(&self, x: f64) -> f64 {
        let m = &self.0;
        match m.len() {
            0 => x,
            1 => x + m[0].src - m[0].at,
            n => {
                let i = m.partition_point(|p| p.at <= x).clamp(1, n - 1);
                let (a, b) = (m[i - 1], m[i]);
                a.src + (x - a.at) * (b.src - a.src) / (b.at - a.at)
            }
        }
    }

    /// Where in the unwarped frame the source second `s` is played: the inverse of `source`.
    pub fn position(&self, s: f64) -> f64 {
        let m = &self.0;
        match m.len() {
            0 => s,
            1 => s - m[0].src + m[0].at,
            n => {
                let i = m.partition_point(|p| p.src <= s).clamp(1, n - 1);
                let (a, b) = (m[i - 1], m[i]);
                a.at + (s - a.src) * (b.at - a.at) / (b.src - a.src)
            }
        }
    }

    /// How fast the source plays at `x`: source seconds per second heard.
    pub fn speed_at(&self, x: f64) -> f64 {
        let m = &self.0;
        if m.len() < 2 {
            return 1.0;
        }
        let i = m.partition_point(|p| p.at <= x).clamp(1, m.len() - 1);
        (m[i].src - m[i - 1].src) / (m[i].at - m[i - 1].at)
    }

    /// The source played this much ahead of the unwarped frame everywhere, when the map is
    /// no more than that: a slip, played without stretching.
    pub fn plain(&self) -> Option<f64> {
        let first = self.0.first().map_or(0.0, |m| m.src - m.at);
        self.0.iter().all(|m| ((m.src - m.at) - first).abs() < 1e-12).then_some(first)
    }

    /// Whether every piece rises in both coordinates, at a speed within `STRETCH_RANGE`.
    pub fn is_valid(&self) -> bool {
        self.0.iter().all(|m| m.at.is_finite() && m.src.is_finite())
            && self.0.windows(2).all(|w| {
                let (da, ds) = (w[1].at - w[0].at, w[1].src - w[0].src);
                da > 0.0 && ds > 0.0 && (STRETCH_RANGE.0 - 1e-9..=STRETCH_RANGE.1 + 1e-9).contains(&(ds / da))
            })
    }

    /// The map with markers at `lo` and `hi` (the item's edges in its frame) where it has
    /// none, playing what it plays there now, and none outside them: what an edit of the
    /// markers starts from, so that the edges stay put while those inside move.
    pub fn pinned(&self, lo: f64, hi: f64) -> Warp {
        let near = |x: f64| self.0.iter().any(|m| (m.at - x).abs() < 1e-9);
        let mut out: Vec<WarpMarker> = Vec::with_capacity(self.0.len() + 2);
        if !near(lo) {
            out.push(WarpMarker { at: lo, src: self.source(lo) });
        }
        out.extend(self.0.iter().copied().filter(|m| m.at >= lo - 1e-9 && m.at <= hi + 1e-9));
        if !near(hi) {
            out.push(WarpMarker { at: hi, src: self.source(hi) });
        }
        out.sort_by(|a, b| a.at.total_cmp(&b.at));
        Warp(out)
    }

    /// The map of the same stretch of source heard `factor` times as long from `lo` on.
    pub fn scaled(&self, lo: f64, factor: f64) -> Warp {
        Warp(self.0.iter().map(|m| WarpMarker { at: lo + (m.at - lo) * factor, src: m.src }).collect())
    }

    /// The same map for an item whose frame is `by` later (a counterpart whose offset is
    /// `by` more): both coordinates moved.
    pub fn shifted(&self, by: f64) -> Warp {
        Warp(self.0.iter().map(|m| WarpMarker { at: m.at + by, src: m.src + by }).collect())
    }

    /// With the marker nearest `at` (within `MARKER_GAP`) taken out.
    pub fn without(&self, at: f64) -> Option<Warp> {
        let i = self.nearest(at, MARKER_GAP)?;
        let mut out = self.clone();
        out.0.remove(i);
        Some(out)
    }

    /// The index of the marker nearest `at` within `reach`.
    pub fn nearest(&self, at: f64, reach: f64) -> Option<usize> {
        let (i, d) = self.0.iter().enumerate().map(|(i, m)| (i, (m.at - at).abs())).min_by(|a, b| a.1.total_cmp(&b.1))?;
        (d <= reach).then_some(i)
    }

    /// With a marker at `at` playing what is played there now (no change to the sound).
    pub fn with_marker(&self, at: f64) -> Warp {
        let mut out = self.clone();
        if self.nearest(at, MARKER_GAP).is_none() {
            let i = self.0.partition_point(|m| m.at < at);
            out.0.insert(i, WarpMarker { at, src: self.source(at) });
        }
        out
    }
}
