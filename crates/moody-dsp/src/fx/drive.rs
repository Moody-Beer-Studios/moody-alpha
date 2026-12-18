//! The guitar's drives: Overdrive, Distortion and Fuzz. Each is a low cut before the clip
//! (tight: the lows stay clean and chords do not blur), a gain, a curve at twice the rate,
//! taken by its antiderivative as the saturator's is (so that what the curve puts above the
//! top of the sound mostly does not fold back), a low-pass for tone, and a level.
//!
//! - Overdrive: tanh, soft and even, with the mids lifted before it; clean mixes the sound
//!   as it came in under it.
//! - Distortion: Silicon (tanh), LED (the same with more headroom: more open) or
//!   Op-amp (a hard clip).
//! - Fuzz: tanh leaning to one side, so that it adds even harmonics. Bias starves it: under
//!   100 % a dead zone round silence makes the quiet end of a note splutter and gate.
//!   Octave folds the wave over first (its absolute value), which doubles its pitch. A gate
//!   on what comes in shuts the hiss between notes.

use super::oversample::Oversampler;
use super::svf::{Coefs, FilterKind, Svf};
use super::{Fx, Glide, ParamDesc, Readout, Unit, flush, pole};
use crate::db_to_gain;
use std::f64::consts::FRAC_1_SQRT_2;
use std::sync::Arc;

pub const CLIPS: &[&str] = &["Silicon", "LED", "Op-amp"];

pub mod overdrive {
    use super::*;
    pub const DRIVE: u32 = 0;
    pub const TONE: u32 = 1;
    pub const TIGHT: u32 = 2;
    pub const CLEAN: u32 = 3;
    pub const LEVEL: u32 = 4;
    pub const PARAMS: &[ParamDesc] = &[
        ParamDesc::new(DRIVE, "drive", "Drive", 0.0, 100.0, 55.0, Unit::Percent),
        ParamDesc::new(TONE, "tone", "Tone", 0.0, 100.0, 50.0, Unit::Percent),
        ParamDesc::new(TIGHT, "tight", "Tight", 20.0, 1000.0, 300.0, Unit::Hz),
        ParamDesc::new(CLEAN, "clean", "Clean", 0.0, 100.0, 0.0, Unit::Percent),
        ParamDesc::new(LEVEL, "level", "Level", -24.0, 12.0, 0.0, Unit::Db),
    ];
}

pub mod distortion {
    use super::*;
    pub const DRIVE: u32 = 0;
    pub const TONE: u32 = 1;
    pub const CLIP: u32 = 2;
    pub const TIGHT: u32 = 3;
    pub const LEVEL: u32 = 4;
    pub const PARAMS: &[ParamDesc] = &[
        ParamDesc::new(DRIVE, "drive", "Drive", 0.0, 100.0, 70.0, Unit::Percent),
        ParamDesc::new(TONE, "tone", "Tone", 0.0, 100.0, 45.0, Unit::Percent),
        ParamDesc::new(CLIP, "clip", "Clip", 0.0, 2.0, 0.0, Unit::Choice(CLIPS)),
        ParamDesc::new(TIGHT, "tight", "Tight", 20.0, 1000.0, 150.0, Unit::Hz),
        ParamDesc::new(LEVEL, "level", "Level", -24.0, 12.0, -3.0, Unit::Db),
    ];
}

pub mod fuzz {
    use super::*;
    pub const FUZZ: u32 = 0;
    pub const TONE: u32 = 1;
    pub const BIAS: u32 = 2;
    pub const OCTAVE: u32 = 3;
    pub const GATE: u32 = 4;
    pub const LEVEL: u32 = 5;
    pub const PARAMS: &[ParamDesc] = &[
        ParamDesc::new(FUZZ, "fuzz", "Fuzz", 0.0, 100.0, 80.0, Unit::Percent),
        ParamDesc::new(TONE, "tone", "Tone", 0.0, 100.0, 40.0, Unit::Percent),
        ParamDesc::new(BIAS, "bias", "Bias", 0.0, 100.0, 100.0, Unit::Percent),
        ParamDesc::new(OCTAVE, "octave", "Octave", 0.0, 1.0, 0.0, Unit::Toggle),
        ParamDesc::new(GATE, "gate", "Gate", -90.0, -20.0, -60.0, Unit::Db),
        ParamDesc::new(LEVEL, "level", "Level", -24.0, 12.0, -6.0, Unit::Db),
    ];
    /// At its lowest the gate is off.
    pub const GATE_OFF: f64 = -90.0;
}

/// The readout's value: the peak of what reaches the curve over the last block, linear,
/// before the gain.
pub const PEAK: usize = 0;

/// What the drives put out at 0 dB level for a sound driven all the way: −12 dB, so that a
/// pedal switched on is not much louder than a guitar without it.
const TRIM: f64 = 0.25;
/// LED's headroom over Silicon.
const LED: f64 = 1.5;
/// The fuzz's lean, at full bias and starved.
const LEAN: (f64, f64) = (0.25, 0.6);
/// The fuzz's dead zone when starved, in driven units.
const MOST_DEAD: f64 = 0.6;
/// The overdrive's lift of the mids before the clip.
const MID_HZ: f64 = 720.0;
const MID_DB: f64 = 6.0;

/// Which curve, and how it is set: what the picture needs to draw it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve {
    /// 0 tanh, 1 LED, 2 hard, 3 the fuzz's.
    pub kind: usize,
    /// The gain before it, linear.
    pub gain: f64,
    /// The fuzz's dead zone and lean.
    pub dead: f64,
    pub lean: f64,
    /// Folded first (the fuzz's octave).
    pub fold: bool,
}

impl Curve {
    fn plain(&self, u: f64) -> f64 {
        match self.kind {
            0 => u.tanh(),
            1 => LED * (u / LED).tanh(),
            2 => u.clamp(-1.0, 1.0),
            _ => {
                let v = u - u.clamp(-self.dead, self.dead);
                (v + self.lean).tanh() - self.lean.tanh()
            }
        }
    }

    fn plain_integral(&self, u: f64) -> f64 {
        match self.kind {
            0 => ln_cosh(u),
            1 => LED * LED * ln_cosh(u / LED),
            2 => {
                if u.abs() <= 1.0 {
                    0.5 * u * u
                } else {
                    u.abs() - 0.5
                }
            }
            _ => {
                let v = u - u.clamp(-self.dead, self.dead);
                ln_cosh(v + self.lean) - v * self.lean.tanh()
            }
        }
    }

    /// The curve at `u` (driven).
    pub fn at(&self, u: f64) -> f64 {
        if self.fold { self.plain(u.abs()) } else { self.plain(u) }
    }

    /// Its antiderivative.
    fn integral(&self, u: f64) -> f64 {
        if self.fold { u.signum() * (self.plain_integral(u.abs()) - self.plain_integral(0.0)) } else { self.plain_integral(u) }
    }

    /// What the picture draws: the output for an input `x` (before the gain), on the scale
    /// of the curve's most.
    pub fn transfer(&self, x: f64) -> f64 {
        let most = self.at(self.gain).abs().max(self.at(-self.gain).abs()).max(1e-9);
        self.at(self.gain * x) / most
    }
}

/// ln(cosh x), without overflowing for a large x.
fn ln_cosh(x: f64) -> f64 {
    let a = x.abs();
    a + (-2.0 * a).exp().ln_1p() - std::f64::consts::LN_2
}

/// The tone's low-pass, from 600 Hz at 0 to 12 kHz at 100 %.
pub fn tone_hz(tone: f64) -> f64 {
    600.0 * 20f64.powf((tone / 100.0).clamp(0.0, 1.0))
}

pub fn tone_coefs(tone: f64, rate: f64) -> Coefs {
    Coefs::new(FilterKind::Lowpass, tone_hz(tone), FRAC_1_SQRT_2, 0.0, rate)
}

/// The pedal's kind, which sets what its values mean.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Overdrive,
    Distortion,
    Fuzz,
}

/// The gain in dB for a drive of 0 to 100 %.
pub fn gain_db(kind: Kind, drive: f64) -> f64 {
    let d = (drive / 100.0).clamp(0.0, 1.0);
    match kind {
        Kind::Overdrive => 40.0 * d,
        Kind::Distortion => 10.0 + 40.0 * d,
        Kind::Fuzz => 15.0 + 45.0 * d,
    }
}

/// The curve a pedal of `kind` uses with its values.
pub fn curve_of(kind: Kind, value: &dyn Fn(u32) -> f64) -> Curve {
    match kind {
        Kind::Overdrive => {
            Curve { kind: 0, gain: db_to_gain(gain_db(kind, value(overdrive::DRIVE))) as f64, dead: 0.0, lean: 0.0, fold: false }
        }
        Kind::Distortion => Curve {
            kind: value(distortion::CLIP).round().clamp(0.0, 2.0) as usize,
            gain: db_to_gain(gain_db(kind, value(distortion::DRIVE))) as f64,
            dead: 0.0,
            lean: 0.0,
            fold: false,
        },
        Kind::Fuzz => {
            let starve = 1.0 - (value(fuzz::BIAS) / 100.0).clamp(0.0, 1.0);
            Curve {
                kind: 3,
                gain: db_to_gain(gain_db(kind, value(fuzz::FUZZ))) as f64,
                dead: MOST_DEAD * starve,
                lean: LEAN.0 + (LEAN.1 - LEAN.0) * starve,
                fold: value(fuzz::OCTAVE) >= 0.5,
            }
        }
    }
}

pub struct Drive {
    kind: Kind,
    rate: f64,
    values: Vec<f64>,
    curve: Curve,
    gain: Glide,
    level: Glide,
    clean: Glide,
    tight: Coefs,
    mid: Coefs,
    tone: Coefs,
    filters: [[Svf; 3]; 2],
    over: [Oversampler; 2],
    /// Each side's last driven sample, at twice the rate, and the integral there.
    last: [(f64, f64); 2],
    dc_pole: f32,
    dc: [(f32, f32); 2],
    gate_level: f32,
    gate_gain: f32,
    gate_poles: (f32, f32, f32),
    readout: Arc<Readout>,
}

impl Drive {
    pub fn new(kind: Kind) -> Self {
        let params = match kind {
            Kind::Overdrive => overdrive::PARAMS,
            Kind::Distortion => distortion::PARAMS,
            Kind::Fuzz => fuzz::PARAMS,
        };
        let values: Vec<f64> = params.iter().map(|p| p.default).collect();
        let mut d = Self {
            kind,
            rate: 48_000.0,
            curve: curve_of(kind, &|id| values[id as usize]),
            values,
            gain: Glide::new(1.0),
            level: Glide::new(1.0),
            clean: Glide::new(0.0),
            tight: Coefs::THROUGH,
            mid: Coefs::THROUGH,
            tone: Coefs::THROUGH,
            filters: [[Svf::default(); 3]; 2],
            over: [Oversampler::default(); 2],
            last: [(0.0, 0.0); 2],
            dc_pole: 0.0,
            dc: [(0.0, 0.0); 2],
            gate_level: 0.0,
            gate_gain: 1.0,
            gate_poles: (0.0, 0.0, 0.0),
            readout: Arc::new(Readout::new(1, 0)),
        };
        d.prepare(48_000.0, 0);
        d
    }

    fn value(&self, id: u32) -> f64 {
        self.values[id as usize]
    }

    fn update(&mut self) {
        let values = &self.values;
        let curve = curve_of(self.kind, &|id| values[id as usize]);
        if curve.kind != self.curve.kind || curve.fold != self.curve.fold || curve.dead != self.curve.dead {
            // The integral the next sample is taken from is of the new curve.
            for c in 0..2 {
                self.last[c].1 = curve.integral(self.last[c].0);
            }
        }
        self.curve = curve;
        self.gain.set(curve.gain as f32);
        let (tight, tone, level, clean) = match self.kind {
            Kind::Overdrive => (
                self.value(overdrive::TIGHT),
                self.value(overdrive::TONE),
                self.value(overdrive::LEVEL),
                self.value(overdrive::CLEAN) / 100.0,
            ),
            Kind::Distortion => (self.value(distortion::TIGHT), self.value(distortion::TONE), self.value(distortion::LEVEL), 0.0),
            Kind::Fuzz => (40.0, self.value(fuzz::TONE), self.value(fuzz::LEVEL), 0.0),
        };
        self.tight = Coefs::new(FilterKind::Highpass, tight, FRAC_1_SQRT_2, 0.0, self.rate);
        self.mid = if self.kind == Kind::Overdrive {
            Coefs::new(FilterKind::Bell, MID_HZ, 0.7, MID_DB, self.rate)
        } else {
            Coefs::THROUGH
        };
        self.tone = tone_coefs(tone, self.rate);
        // The most the curve gives, so that level means the same whatever the drive.
        let most = curve.at(curve.gain).abs().max(curve.at(-curve.gain).abs()).max(0.05);
        self.level.set((TRIM * db_to_gain(level) as f64 / most) as f32);
        self.clean.set(clean as f32);
    }

    #[inline]
    fn shaped(&mut self, c: usize, u: f64) -> f64 {
        let (u0, f0) = self.last[c];
        let f1 = self.curve.integral(u);
        self.last[c] = (u, f1);
        let du = u - u0;
        if du.abs() > 1e-6 { (f1 - f0) / du } else { self.curve.at(0.5 * (u + u0)) }
    }
}

impl Fx for Drive {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        self.gain.prepare(rate);
        self.level.prepare(rate);
        self.clean.prepare(rate);
        self.dc_pole = pole(1.0 / (std::f64::consts::TAU * 10.0), rate);
        self.gate_poles = (pole(0.001, rate), pole(0.05, rate), pole(0.005, rate));
        self.update();
        self.gain.snap();
        self.level.snap();
        self.clean.snap();
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let lean = self.curve.kind == 3;
        let gate = if self.kind == Kind::Fuzz && self.value(fuzz::GATE) > fuzz::GATE_OFF + 0.5 {
            Some(db_to_gain(self.value(fuzz::GATE)))
        } else {
            None
        };
        let mut peak = 0.0f32;
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            let (gain, level, clean) = (self.gain.next() as f64, self.level.next(), self.clean.next());
            if let Some(threshold) = gate {
                let a = x.abs().max(y.abs());
                let (up, down, glide) = self.gate_poles;
                let k = if a > self.gate_level { up } else { down };
                self.gate_level = flush(a + k * (self.gate_level - a));
                let target = if self.gate_level > threshold { 1.0 } else { 0.0 };
                self.gate_gain = flush(target + glide * (self.gate_gain - target));
            }
            for (c, s) in [&mut *x, &mut *y].into_iter().enumerate() {
                let dry = *s;
                let [tight, mid, _] = &mut self.filters[c];
                let pre = mid.tick(&self.mid, tight.tick(&self.tight, dry));
                peak = peak.max(pre.abs());
                let twice = self.over[c].up(pre);
                let a = self.shaped(c, gain * twice[0] as f64) as f32;
                let b = self.shaped(c, gain * twice[1] as f64) as f32;
                let mut out = self.over[c].down([a, b]);
                if lean || self.curve.fold {
                    // A one-pole high-pass: what the fuzz leans by, or folds to, is no sound.
                    let (xin, yout) = &mut self.dc[c];
                    let hp = out - *xin + self.dc_pole * *yout;
                    *xin = out;
                    *yout = flush(hp);
                    out = hp;
                }
                let out = self.filters[c][2].tick(&self.tone, out) * level * self.gate_gain;
                *s = out + clean * dry;
            }
        }
        self.readout.set(PEAK, peak);
    }

    fn reset(&mut self) {
        self.filters = [[Svf::default(); 3]; 2];
        for o in &mut self.over {
            o.reset();
        }
        self.last = [(0.0, self.curve.integral(0.0)); 2];
        self.dc = [(0.0, 0.0); 2];
        self.gate_level = 0.0;
        self.gate_gain = if self.kind == Kind::Fuzz && self.value(fuzz::GATE) > fuzz::GATE_OFF + 0.5 { 0.0 } else { 1.0 };
        self.gain.snap();
        self.level.snap();
        self.clean.snap();
    }

    fn idle(&mut self) {
        self.readout.set(PEAK, 0.0);
    }

    fn set_param(&mut self, id: u32, value: f64) {
        if let Some(v) = self.values.get_mut(id as usize) {
            *v = value;
            if self.kind == Kind::Fuzz && id == fuzz::GATE && value <= fuzz::GATE_OFF + 0.5 {
                self.gate_gain = 1.0;
            }
            self.update();
        }
    }

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }
}
