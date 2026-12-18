//! A gated reverb: a big room ([`Space`]) whose wet sound is cut off hard a set time after
//! each hit, as a gate keyed on the dry sound would cut it (the 80s snare). What opens it
//! is the dry sound rising over the threshold; it opens in a millisecond, holds for the
//! length (a note value at the tempo where it plays, or milliseconds) and shuts over the
//! release. A hit while it is open starts the length again. The room behind it rings on
//! unheard, as a hardware gate after a plate would leave it.

use super::delay::{NOTES, time_ms};
use super::reverb::{Space, default_of};
use super::{Fx, Glide, ParamDesc, Readout, Unit};
use crate::midi::Transport;
use std::sync::Arc;

pub const SIZE: u32 = 0;
pub const DECAY: u32 = 1;
pub const NOTE: u32 = 2;
pub const LENGTH: u32 = 3;
pub const RELEASE: u32 = 4;
pub const THRESHOLD: u32 = 5;
pub const LOW_CUT: u32 = 6;
pub const HIGH_CUT: u32 = 7;
pub const WIDTH: u32 = 8;
pub const MIX: u32 = 9;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(SIZE, "size", "Size", 0.0, 100.0, 90.0, Unit::Percent),
    ParamDesc::new(DECAY, "decay", "Decay", 0.5, 10.0, 3.0, Unit::Seconds),
    ParamDesc::new(NOTE, "note", "Note", 0.0, 12.0, 0.0, Unit::Choice(NOTES)),
    ParamDesc::new(LENGTH, "length", "Length", 20.0, 1000.0, 250.0, Unit::Ms),
    ParamDesc::new(RELEASE, "release", "Release", 1.0, 200.0, 20.0, Unit::Ms),
    ParamDesc::new(THRESHOLD, "threshold", "Threshold", -60.0, 0.0, -30.0, Unit::Db),
    ParamDesc::new(LOW_CUT, "low_cut", "Low cut", 20.0, 1000.0, 120.0, Unit::Hz),
    ParamDesc::new(HIGH_CUT, "high_cut", "High cut", 1000.0, 20_000.0, 10_000.0, Unit::Hz),
    ParamDesc::new(WIDTH, "width", "Width", 0.0, 100.0, 100.0, Unit::Percent),
    ParamDesc::new(MIX, "mix", "Mix", 0.0, 100.0, 40.0, Unit::Percent),
];

/// The readout's values: the length it holds for now, ms (the note's at the tempo), and
/// how open the gate is, 0 to 1.
pub const LENGTH_MS: usize = 0;
pub const OPEN: usize = 1;

/// How fast it opens, seconds.
const ATTACK_SECS: f64 = 0.001;
/// How fast the detector lets go of a hit, seconds, and how far under the threshold the
/// sound must fall before a new hit can open it again, dB.
const DETECT_RELEASE_SECS: f64 = 0.03;
const REARM_DB: f32 = 6.0;
/// The room's own damping and pre-delay: bright and immediate, as the sound is known.
const DAMPING: f64 = 40.0;
const PREDELAY_MS: f64 = 0.0;

pub struct Gated {
    space: Space,
    rate: f64,
    note: f64,
    ms: f64,
    bpm: f64,
    release_ms: f64,
    threshold: f32,
    /// The dry sound's peak, following it down.
    level: f32,
    fall: f32,
    armed: bool,
    /// Samples since the last hit, and how open the gate is.
    since: usize,
    hold: usize,
    gain: f32,
    up: f32,
    down: f32,
    width: Glide,
    mix: Glide,
    readout: Arc<Readout>,
}

impl Default for Gated {
    fn default() -> Self {
        let value = |id: u32| default_of(PARAMS, id);
        let mut gated = Self {
            space: Space::new(value(SIZE), value(DECAY), DAMPING, PREDELAY_MS, value(LOW_CUT), value(HIGH_CUT)),
            rate: 48_000.0,
            note: value(NOTE),
            ms: value(LENGTH),
            bpm: 120.0,
            release_ms: value(RELEASE),
            threshold: db_to_gain(value(THRESHOLD)),
            level: 0.0,
            fall: 0.0,
            armed: true,
            since: usize::MAX,
            hold: 0,
            gain: 0.0,
            up: 0.0,
            down: 0.0,
            width: Glide::new(1.0),
            mix: Glide::new((value(MIX) / 100.0) as f32),
            readout: Arc::new(Readout::new(2, 0)),
        };
        gated.prepare(48_000.0, 0);
        gated
    }
}

fn db_to_gain(db: f64) -> f32 {
    10f64.powf(db / 20.0) as f32
}

impl Gated {
    fn update(&mut self) {
        let ms = time_ms(self.note, self.ms, self.bpm);
        self.readout.set(LENGTH_MS, ms as f32);
        self.hold = (ms / 1000.0 * self.rate) as usize;
        self.up = (1.0 / (ATTACK_SECS * self.rate)).min(1.0) as f32;
        self.down = (1.0 / (self.release_ms / 1000.0 * self.rate).max(1.0)) as f32;
        self.fall = (-1.0 / (DETECT_RELEASE_SECS * self.rate)).exp() as f32;
    }

    /// The gate's gain for one sample of the dry sound at peak `x`.
    fn gate(&mut self, x: f32) -> f32 {
        self.level = x.max(self.level * self.fall);
        if self.armed && self.level > self.threshold {
            self.armed = false;
            self.since = 0;
        } else if !self.armed && self.level < self.threshold * db_to_gain(-REARM_DB as f64) {
            self.armed = true;
        }
        if self.since < self.hold {
            self.gain = (self.gain + self.up).min(1.0);
        } else {
            self.gain = (self.gain - self.down).max(0.0);
        }
        self.since = self.since.saturating_add(1);
        self.gain
    }
}

impl Fx for Gated {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        self.width.prepare(rate);
        self.mix.prepare(rate);
        self.space.prepare(rate);
        self.update();
        self.reset();
    }

    fn tail(&self) -> f64 {
        // It is silent once the gate has shut after the last hit.
        (time_ms(self.note, self.ms, self.bpm) + self.release_ms) / 1000.0 + 0.01
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        if self.mix.still() && self.mix.now == 0.0 {
            return;
        }
        let n = l.len().min(r.len());
        for i in 0..n {
            let (dry_l, dry_r) = (l[i], r[i]);
            let gain = self.gate(dry_l.abs().max(dry_r.abs()));
            let (wl, wr) = self.space.tick(dry_l, dry_r);
            let (wl, wr) = (wl * gain, wr * gain);
            let (width, mix) = (self.width.next(), self.mix.next());
            let (mid, side) = (0.5 * (wl + wr), 0.5 * (wl - wr) * width);
            l[i] = dry_l * (1.0 - mix) + (mid + side) * mix;
            r[i] = dry_r * (1.0 - mix) + (mid - side) * mix;
        }
        self.readout.set(OPEN, self.gain);
    }

    fn reset(&mut self) {
        self.space.reset();
        self.level = 0.0;
        self.armed = true;
        self.since = usize::MAX;
        self.gain = 0.0;
        self.readout.set(OPEN, 0.0);
        self.width.snap();
        self.mix.snap();
    }

    fn set_param(&mut self, id: u32, value: f64) {
        let space = &mut self.space;
        match id {
            SIZE => space.size = value,
            DECAY => space.decay = value.max(0.05),
            NOTE => self.note = value,
            LENGTH => self.ms = value,
            RELEASE => self.release_ms = value.max(1.0),
            THRESHOLD => self.threshold = db_to_gain(value),
            LOW_CUT => space.set_cuts(value, space.high_cut()),
            HIGH_CUT => space.set_cuts(space.low_cut(), value),
            WIDTH => self.width.set((value / 100.0).clamp(0.0, 1.0) as f32),
            MIX => self.mix.set((value / 100.0).clamp(0.0, 1.0) as f32),
            _ => return,
        }
        if matches!(id, SIZE | DECAY) {
            self.space.update();
        }
        if matches!(id, NOTE | LENGTH | RELEASE) {
            self.update();
        }
    }

    fn transport(&mut self, transport: &Transport) {
        if transport.bpm != self.bpm && transport.bpm > 0.0 {
            self.bpm = transport.bpm;
            if self.note.round() > 0.0 {
                self.update();
            }
        }
    }

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }
}
