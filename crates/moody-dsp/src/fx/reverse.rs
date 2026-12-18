//! A reverse reverb: each hit gets a tail played backwards, so it swells up after the
//! sound and stops dead a set time later (a note value at the tempo, or milliseconds).
//!
//! A reverb's tail backwards is noise whose level rises to the end, so this is that,
//! convolved: a few hundred taps along a line of what came in, spread evenly over the
//! length with a jitter, each with a random sign and the gain the rising curve has there
//! (the tail of a room of the decay, backwards, or a straight rise), then smeared by short
//! allpasses whose lengths the size sets. Left and right take taps of their own, so it is
//! wide. It can only follow the sound: a swell that leads into a note is the reverse of a
//! rendered tail, on a copy of the item.

use super::delay::{NOTES, time_ms};
use super::reverb::{Line, default_of};
use super::svf::{Coefs, FilterKind, Svf};
use super::{Fx, Glide, ParamDesc, Readout, Unit, flush};
use crate::midi::Transport;
use std::sync::Arc;

pub const NOTE: u32 = 0;
pub const LENGTH: u32 = 1;
pub const SIZE: u32 = 2;
pub const DECAY: u32 = 3;
pub const CURVE: u32 = 4;
pub const LOW_CUT: u32 = 5;
pub const HIGH_CUT: u32 = 6;
pub const MIX: u32 = 7;

pub const CURVES: &[&str] = &["Swell", "Even"];

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(NOTE, "note", "Note", 0.0, 12.0, 0.0, Unit::Choice(NOTES)),
    ParamDesc::new(LENGTH, "length", "Length", 50.0, MOST_MS, 500.0, Unit::Ms),
    ParamDesc::new(SIZE, "size", "Size", 0.0, 100.0, 60.0, Unit::Percent),
    ParamDesc::new(DECAY, "decay", "Decay", 0.2, 10.0, 1.5, Unit::Seconds),
    ParamDesc::new(CURVE, "curve", "Curve", 0.0, 1.0, 0.0, Unit::Choice(CURVES)),
    ParamDesc::new(LOW_CUT, "low_cut", "Low cut", 20.0, 1000.0, 150.0, Unit::Hz),
    ParamDesc::new(HIGH_CUT, "high_cut", "High cut", 1000.0, 20_000.0, 12_000.0, Unit::Hz),
    ParamDesc::new(MIX, "mix", "Mix", 0.0, 100.0, 40.0, Unit::Percent),
];

/// The readout's value: the length it swells over now, ms (the note's at the tempo).
pub const LENGTH_MS: usize = 0;

/// The longest swell, ms: a half note at 60 bpm.
const MOST_MS: f64 = 2000.0;
/// Taps a side. Spread over 2 s they are 5 ms apart, which the allpasses fill in.
const TAPS: usize = 384;
/// The allpasses after the taps, ms at size 100 %, and how much each smears.
const SMEAR_MS: [[f64; 3]; 2] = [[4.7, 7.9, 12.3], [5.3, 8.6, 11.1]];
const SMEAR_GAIN: f32 = 0.5;
/// Size 0 % shortens the allpasses to this much of theirs.
const SMALLEST: f64 = 0.2;

/// An allpass around a line of whole samples.
struct Allpass {
    line: Line,
    len: f64,
}

impl Allpass {
    fn tick(&mut self, x: f32) -> f32 {
        let delayed = self.line.read(self.len);
        let v = flush(x + SMEAR_GAIN * delayed);
        self.line.write(v);
        delayed - SMEAR_GAIN * v
    }
}

/// One side's taps: where each falls, as a share of the length, and its sign.
struct Side {
    at: [f64; TAPS],
    sign: [f32; TAPS],
    /// Where each falls now, samples back, and its gain.
    back: Vec<f64>,
    gain: Vec<f32>,
    smear: Vec<Allpass>,
    cut: [Svf; 2],
}

impl Side {
    fn new(seed: u32) -> Self {
        let mut x = seed;
        let mut random = || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as f64 / u32::MAX as f64
        };
        let mut at = [0.0; TAPS];
        let mut sign = [0.0; TAPS];
        for k in 0..TAPS {
            at[k] = (k as f64 + random()) / TAPS as f64;
            sign[k] = if random() < 0.5 { -1.0 } else { 1.0 };
        }
        Self { at, sign, back: vec![0.0; TAPS], gain: vec![0.0; TAPS], smear: Vec::new(), cut: Default::default() }
    }
}

pub struct Reverse {
    rate: f64,
    note: f64,
    ms: f64,
    bpm: f64,
    size: f64,
    decay: f64,
    even: bool,
    low_cut: f64,
    high_cut: f64,
    line: Line,
    sides: [Side; 2],
    cuts: [Coefs; 2],
    mix: Glide,
    readout: Arc<Readout>,
}

impl Default for Reverse {
    fn default() -> Self {
        let value = |id: u32| default_of(PARAMS, id);
        let mut reverse = Self {
            rate: 48_000.0,
            note: value(NOTE),
            ms: value(LENGTH),
            bpm: 120.0,
            size: value(SIZE),
            decay: value(DECAY),
            even: value(CURVE) >= 0.5,
            low_cut: value(LOW_CUT),
            high_cut: value(HIGH_CUT),
            line: Line::new(2),
            sides: [Side::new(0x2545_f491), Side::new(0x9e37_79b9)],
            cuts: [Coefs::THROUGH; 2],
            mix: Glide::new((value(MIX) / 100.0) as f32),
            readout: Arc::new(Readout::new(1, 0)),
        };
        reverse.prepare(48_000.0, 0);
        reverse
    }
}

impl Reverse {
    fn length_ms(&self) -> f64 {
        time_ms(self.note, self.ms, self.bpm).min(MOST_MS)
    }

    /// Places the taps over the length and gives each its gain on the curve, so that the
    /// swell carries the energy of what came in whatever its length.
    fn update(&mut self) {
        let ms = self.length_ms();
        self.readout.set(LENGTH_MS, ms as f32);
        let samples = ms / 1000.0 * self.rate;
        let secs = ms / 1000.0;
        let (even, decay) = (self.even, self.decay.max(0.05));
        for side in &mut self.sides {
            let mut power = 0.0;
            for k in 0..TAPS {
                let at = side.at[k];
                side.back[k] = (at * samples).round().max(0.0);
                // A tap further back is heard later after the sound, and louder: the tail's
                // level at the time left until the length ends, backwards.
                let gain = if even { at } else { 10f64.powf(-3.0 * (1.0 - at) * secs / decay) };
                side.gain[k] = gain as f32;
                power += gain * gain;
            }
            let scale = (1.0 / power.max(1e-12)).sqrt() as f32;
            side.gain.iter_mut().for_each(|g| *g *= scale);
        }
    }

    fn update_smear(&mut self) {
        let scale = SMALLEST + (1.0 - SMALLEST) * (self.size / 100.0).clamp(0.0, 1.0);
        for (side, lens) in self.sides.iter_mut().zip(SMEAR_MS) {
            for (ap, ms) in side.smear.iter_mut().zip(lens) {
                ap.len = (ms * scale / 1000.0 * self.rate).round().max(1.0);
            }
        }
    }

    fn update_cuts(&mut self) {
        let q = std::f64::consts::FRAC_1_SQRT_2;
        let rate = self.rate;
        self.cuts = [
            if self.low_cut > 20.5 { Coefs::new(FilterKind::Highpass, self.low_cut, q, 0.0, rate) } else { Coefs::THROUGH },
            if self.high_cut < 19_999.5 {
                Coefs::new(FilterKind::Lowpass, self.high_cut.min(0.45 * rate), q, 0.0, rate)
            } else {
                Coefs::THROUGH
            },
        ];
    }

    fn tick(&mut self, x: f32) -> [f32; 2] {
        self.line.write(x);
        let mut out = [0.0; 2];
        for (side, out) in self.sides.iter_mut().zip(&mut out) {
            let mut v: f32 = side.back.iter().zip(&side.gain).zip(&side.sign).map(|((b, g), s)| self.line.read(*b) * g * s).sum();
            for ap in &mut side.smear {
                v = ap.tick(v);
            }
            for (state, c) in side.cut.iter_mut().zip(&self.cuts) {
                if *c != Coefs::THROUGH {
                    v = state.tick(c, v);
                }
            }
            *out = v;
        }
        out
    }
}

impl Fx for Reverse {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        self.line = Line::new((MOST_MS / 1000.0 * rate) as usize + 4);
        for (side, lens) in self.sides.iter_mut().zip(SMEAR_MS) {
            side.smear = lens.iter().map(|ms| Allpass { line: Line::new((ms / 1000.0 * rate) as usize + 4), len: 1.0 }).collect();
        }
        self.mix.prepare(rate);
        self.update();
        self.update_smear();
        self.update_cuts();
        self.reset();
    }

    fn tail(&self) -> f64 {
        // The last tap, then what the allpasses ring on for.
        self.length_ms() / 1000.0 + 0.25
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        if self.mix.still() && self.mix.now == 0.0 {
            return;
        }
        let n = l.len().min(r.len());
        for i in 0..n {
            let (dry_l, dry_r) = (l[i], r[i]);
            let [wl, wr] = self.tick(0.5 * (dry_l + dry_r));
            let mix = self.mix.next();
            l[i] = dry_l * (1.0 - mix) + wl * mix;
            r[i] = dry_r * (1.0 - mix) + wr * mix;
        }
    }

    fn reset(&mut self) {
        self.line.clear();
        for side in &mut self.sides {
            side.smear.iter_mut().for_each(|ap| ap.line.clear());
            side.cut = Default::default();
        }
        self.mix.snap();
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            NOTE => self.note = value,
            LENGTH => self.ms = value,
            SIZE => self.size = value,
            DECAY => self.decay = value,
            CURVE => self.even = value >= 0.5,
            LOW_CUT => self.low_cut = value,
            HIGH_CUT => self.high_cut = value,
            MIX => self.mix.set((value / 100.0).clamp(0.0, 1.0) as f32),
            _ => return,
        }
        match id {
            NOTE | LENGTH | DECAY | CURVE => self.update(),
            SIZE => self.update_smear(),
            LOW_CUT | HIGH_CUT => self.update_cuts(),
            _ => {}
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
