//! Automation as the audio thread plays it (X-7). A plan holds each lane that plays as a
//! `Curve`: the lane itself (a copy made at compile, so the audio thread reads it without
//! a lock), how late its signal is (`late`, the latency of what comes before it, so that
//! a point moves the sound it is drawn over) and a `Touch`, through which the window holds
//! a value while a control is moved in touch or latch.
//!
//! Values are taken at a grid of nodes every `STEP` frames counted from where the
//! transport was placed, and gains are ramped from node to node frame by frame: the same
//! frames whatever the block size, so a render and playback agree, and no step is ever
//! larger than 1.3 ms at 48 kHz, which is below a zipper. An fx's parameters are set at
//! the nodes too, the chain being run a stretch between nodes at a time; a built-in glides
//! there on its own, a plug-in gets the value as a parameter event at the start of the
//! stretch.

use moody_dsp::db_to_gain;
use moody_model::{AutoId, AutoLane};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Frames between the nodes automation is taken at.
pub(crate) const STEP: u64 = 64;

/// A value the window holds a lane at while a control of it is moved (touch, latch), or
/// none: then the lane plays its points. f64 bits, NaN for none, so that neither side waits.
pub(crate) struct Touch(AtomicU64);

impl Default for Touch {
    fn default() -> Self {
        Self(AtomicU64::new(f64::NAN.to_bits()))
    }
}

impl Touch {
    pub fn get(&self) -> Option<f64> {
        let v = f64::from_bits(self.0.load(Relaxed));
        (!v.is_nan()).then_some(v)
    }

    pub fn set(&self, value: Option<f64>) {
        self.0.store(value.unwrap_or(f64::NAN).to_bits(), Relaxed);
    }
}

/// The touches of every lane, kept by the engine across compiles as the meters are, so
/// that a value held goes on being held when an edit swaps the plan.
#[derive(Default)]
pub(crate) struct Touches(HashMap<AutoId, Arc<Touch>>);

impl Touches {
    pub fn get(&mut self, id: AutoId) -> Arc<Touch> {
        self.0.entry(id).or_default().clone()
    }

    /// Holds lane `id` at `value`, or lets it play its points again.
    pub fn set(&mut self, id: AutoId, value: Option<f64>) {
        self.get(id).set(value);
    }

    /// Lets go of every lane.
    pub fn release_all(&self) {
        self.0.values().for_each(|t| t.set(None));
    }
}

/// A lane as a plan plays it.
pub(crate) struct Curve {
    pub lane: Arc<AutoLane>,
    pub touch: Arc<Touch>,
    /// Seconds: the signal it acts on left the transport this much earlier.
    pub late: f64,
}

impl Curve {
    /// The value at transport time `t`: what is held, else the lane's, else none.
    pub fn at(&self, t: f64) -> Option<f64> {
        self.touch.get().or_else(|| self.lane.value_at(t - self.late))
    }
}

/// The fader, pan and mute of a track as automated, with the values of those not
/// automated.
pub(crate) struct TrackAuto {
    pub gain: Option<Curve>,
    pub pan: Option<Curve>,
    pub mute: Option<Curve>,
    pub gain_db: f64,
    pub pan_at: f64,
    /// Whether the track passes anything at all (solo, a folder's mute).
    pub open: bool,
}

impl TrackAuto {
    /// 1 where the track plays, 0 where its mute lane mutes it.
    pub fn unmuted(&self, t: f64) -> f32 {
        match (self.open, self.mute.as_ref().and_then(|m| m.at(t))) {
            (false, _) => 0.0,
            (true, Some(v)) if v >= 0.5 => 0.0,
            _ => 1.0,
        }
    }

    /// Left and right gain of the fader and pan at `t`, muted or not.
    pub fn gains(&self, t: f64) -> [f32; 2] {
        let db = self.gain.as_ref().and_then(|c| c.at(t)).unwrap_or(self.gain_db);
        let pan = self.pan.as_ref().and_then(|c| c.at(t)).unwrap_or(self.pan_at).clamp(-1.0, 1.0);
        let fader = db_to_gain(db) * self.unmuted(t);
        let [l, r] = crate::plan::balance(pan);
        [fader * l, fader * r]
    }
}

/// A parameter of an fx as automated.
pub(crate) struct ParamAuto {
    pub id: u32,
    pub curve: Curve,
    /// What was last set, f64 bits (NaN at first), so a value is only sent when it moves.
    pub sent: AtomicU64,
}

impl ParamAuto {
    pub fn new(id: u32, curve: Curve) -> Self {
        Self { id, curve, sent: AtomicU64::new(f64::NAN.to_bits()) }
    }

    /// The value to give the fx at `t`, when it differs from what it has.
    pub fn due(&self, t: f64) -> Option<f64> {
        let v = self.curve.at(t)?;
        let was = f64::from_bits(self.sent.swap(v.to_bits(), Relaxed));
        (was != v).then_some(v)
    }
}

/// Fills `out[..n]` with what `value` gives at the grid nodes around each frame, ramped
/// between them: frame `i` of the block is `frames + i` frames from where the transport was
/// placed at `anchor`.
pub(crate) fn ramp<const C: usize>(
    out: &mut [[f32; MAX]; C],
    n: usize,
    anchor: f64,
    frames: u64,
    rate: f64,
    value: impl Fn(f64) -> [f32; C],
) {
    let node = |k: u64| value(anchor + (k * STEP) as f64 / rate);
    let mut k = frames / STEP;
    let (mut a, mut b) = (node(k), node(k + 1));
    for i in 0..n {
        let f = frames + i as u64;
        if f / STEP != k {
            k = f / STEP;
            a = b;
            b = node(k + 1);
        }
        let x = (f - k * STEP) as f32 / STEP as f32;
        for (c, out) in out.iter_mut().enumerate() {
            out[i] = a[c] + (b[c] - a[c]) * x;
        }
    }
}

const MAX: usize = crate::processor::MAX_BLOCK;

/// Where a block of `n` frames, `frames` from the anchor, is cut so that each stretch
/// starts on a grid node or at the block's start: the start of each stretch, then `n`.
pub(crate) fn cuts(n: usize, frames: u64) -> impl Iterator<Item = (usize, usize)> {
    let first = ((STEP - frames % STEP) % STEP) as usize;
    let mut at = 0;
    std::iter::from_fn(move || {
        if at >= n {
            return None;
        }
        let next = if at == 0 && first > 0 { first.min(n) } else { (at + STEP as usize).min(n) };
        let stretch = (at, next);
        at = next;
        Some(stretch)
    })
}
