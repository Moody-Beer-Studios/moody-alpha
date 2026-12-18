//! A parametric EQ of six bands (DESIGN §11): each a bell, a shelf, a cut of 12 or 24 dB
//! per octave or a notch, made of the state-variable sections of `svf` (the RBJ
//! cookbook's responses, minimum-phase, no latency).
//!
//! Nothing a hand does to it clicks: frequency, gain and Q glide (one pole, in octaves, dB
//! and log Q, with new coefficients every `CHUNK` samples), and a band switched on or off
//! or to another type fades in or out over `FADE_SECS` between its input and its output,
//! changing type while it is silent. A bell or shelf at 0 dB passes its input through
//! exactly, so an EQ left flat is bit-transparent.
//!
//! What comes out is also left in the readout's ring, for the window to draw its spectrum
//! behind the curve.

use super::svf::{Coefs, FilterKind, Svf};
use super::{Fx, ParamDesc, Readout, Unit};
use std::sync::Arc;

pub const BANDS: usize = 6;
/// The parameters of band `b` (from 0) have the ids `b * PER_BAND + field`.
pub const PER_BAND: u32 = 5;
pub const ON: u32 = 0;
pub const TYPE: u32 = 1;
pub const FREQ: u32 = 2;
pub const GAIN: u32 = 3;
pub const Q: u32 = 4;

pub const LOW_CUT_12: usize = 0;
pub const LOW_CUT_24: usize = 1;
pub const LOW_SHELF: usize = 2;
pub const BELL: usize = 3;
pub const HIGH_SHELF: usize = 4;
pub const HIGH_CUT_12: usize = 5;
pub const HIGH_CUT_24: usize = 6;
pub const NOTCH: usize = 7;
pub const TYPES: &[&str] =
    &["Low cut 12", "Low cut 24", "Low shelf", "Bell", "High shelf", "High cut 12", "High cut 24", "Notch"];

/// Whether a type uses the band's gain: the others are drawn on the 0 dB line.
pub fn has_gain(kind: usize) -> bool {
    matches!(kind, LOW_SHELF | BELL | HIGH_SHELF)
}

/// The readout's value: the rate the ring's samples are at.
pub const RATE: usize = 0;
const RING: usize = 16_384;
/// Samples between new coefficients while a band glides.
const CHUNK: usize = 16;
const GLIDE_SECS: f64 = 0.015;
const FADE_SECS: f64 = 0.01;
/// The Qs of a fourth-order Butterworth's two sections, for the 24 dB cuts.
const BUTTERWORTH_4: [f64; 2] = [0.541_196_100_146_197, 1.306_562_964_876_376_7];

const fn band(b: u32, group: &'static str, names: [&'static str; 5], kind: f64, freq: f64, q: f64) -> [ParamDesc; 5] {
    let id = b * PER_BAND;
    [
        ParamDesc::new(id + ON, names[0], "On", 0.0, 1.0, 1.0, Unit::Toggle).in_group(group),
        ParamDesc::new(id + TYPE, names[1], "Type", 0.0, 7.0, kind, Unit::Choice(TYPES)).in_group(group),
        ParamDesc::new(id + FREQ, names[2], "Frequency", 20.0, 20_000.0, freq, Unit::Hz).in_group(group),
        ParamDesc::new(id + GAIN, names[3], "Gain", -24.0, 24.0, 0.0, Unit::Db).in_group(group),
        ParamDesc::new(id + Q, names[4], "Q", 0.1, 18.0, q, Unit::Q).in_group(group),
    ]
}

const fn bands() -> [ParamDesc; BANDS * 5] {
    let all = [
        band(0, "Band 1", ["on_1", "type_1", "freq_1", "gain_1", "q_1"], LOW_SHELF as f64, 80.0, 0.71),
        band(1, "Band 2", ["on_2", "type_2", "freq_2", "gain_2", "q_2"], BELL as f64, 200.0, 1.0),
        band(2, "Band 3", ["on_3", "type_3", "freq_3", "gain_3", "q_3"], BELL as f64, 600.0, 1.0),
        band(3, "Band 4", ["on_4", "type_4", "freq_4", "gain_4", "q_4"], BELL as f64, 2000.0, 1.0),
        band(4, "Band 5", ["on_5", "type_5", "freq_5", "gain_5", "q_5"], BELL as f64, 5000.0, 1.0),
        band(5, "Band 6", ["on_6", "type_6", "freq_6", "gain_6", "q_6"], HIGH_SHELF as f64, 10_000.0, 0.71),
    ];
    let mut out = [all[0][0]; BANDS * 5];
    let mut i = 0;
    while i < BANDS * 5 {
        out[i] = all[i / 5][i % 5];
        i += 1;
    }
    out
}

pub const PARAMS: &[ParamDesc] = &bands();

/// What a band is set to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BandSettings {
    pub on: bool,
    pub kind: usize,
    pub freq: f64,
    pub gain: f64,
    pub q: f64,
}

impl BandSettings {
    /// The sections it runs, and how many of the two.
    pub fn coefs(&self, rate: f64) -> ([Coefs; 2], usize) {
        coefs(self.kind, self.freq, self.gain, self.q, rate)
    }

    /// Its response at `freq` Hz, in dB; 0 when it is off.
    pub fn response_db(&self, freq: f64, rate: f64) -> f64 {
        if !self.on {
            return 0.0;
        }
        let (c, n) = self.coefs(rate);
        c[..n].iter().map(|c| 20.0 * c.response(freq, rate).norm().max(1e-12).log10()).sum()
    }
}

/// Every band as `value` (by parameter id) says it is set.
pub fn settings(value: impl Fn(u32) -> f64) -> [BandSettings; BANDS] {
    std::array::from_fn(|b| {
        let id = b as u32 * PER_BAND;
        BandSettings {
            on: value(id + ON) >= 0.5,
            kind: (value(id + TYPE).round().max(0.0) as usize).min(TYPES.len() - 1),
            freq: value(id + FREQ),
            gain: value(id + GAIN),
            q: value(id + Q),
        }
    })
}

/// The whole EQ's response at `freq` Hz, in dB.
pub fn response_db(bands: &[BandSettings], freq: f64, rate: f64) -> f64 {
    bands.iter().map(|b| b.response_db(freq, rate)).sum()
}

fn coefs(kind: usize, freq: f64, gain: f64, q: f64, rate: f64) -> ([Coefs; 2], usize) {
    let one = |kind, q, gain| ([Coefs::new(kind, freq, q, gain, rate), Coefs::THROUGH], 1);
    // A 24 dB cut is a fourth-order Butterworth; the band's Q above 0.71 raises the
    // resonance of its second section, as a 12 dB cut's own Q does.
    let two = |kind| {
        let peak = BUTTERWORTH_4[1] * q / std::f64::consts::FRAC_1_SQRT_2;
        ([Coefs::new(kind, freq, BUTTERWORTH_4[0], 0.0, rate), Coefs::new(kind, freq, peak, 0.0, rate)], 2)
    };
    match kind {
        LOW_CUT_12 => one(FilterKind::Highpass, q, 0.0),
        LOW_CUT_24 => two(FilterKind::Highpass),
        LOW_SHELF => one(FilterKind::LowShelf, q, gain),
        BELL => one(FilterKind::Bell, q, gain),
        HIGH_SHELF => one(FilterKind::HighShelf, q, gain),
        HIGH_CUT_12 => one(FilterKind::Lowpass, q, 0.0),
        HIGH_CUT_24 => two(FilterKind::Lowpass),
        _ => one(FilterKind::Notch, q, 0.0),
    }
}

/// A band as it runs: where it is set to, where its glide has got to, and its filters.
#[derive(Clone, Copy)]
struct Band {
    set: BandSettings,
    /// The glide: octaves above 1 Hz, dB and ln Q.
    octaves: f64,
    gain: f64,
    ln_q: f64,
    gliding: bool,
    /// The type running now, which becomes the one set while the band is faded out.
    kind: usize,
    /// How far in the band is, 0 (its input passes) to 1 (its output), and the step per
    /// sample it fades by.
    amount: f32,
    coefs: [Coefs; 2],
    sections: usize,
    state: [[Svf; 2]; 2],
}

impl Band {
    fn new(set: BandSettings) -> Self {
        let mut band = Self {
            set,
            octaves: 0.0,
            gain: 0.0,
            ln_q: 0.0,
            gliding: false,
            kind: set.kind,
            amount: 1.0,
            coefs: [Coefs::THROUGH; 2],
            sections: 1,
            state: Default::default(),
        };
        band.snap(48_000.0);
        band
    }

    fn wanted(&self) -> f32 {
        if self.set.on && self.kind == self.set.kind { 1.0 } else { 0.0 }
    }

    /// Straight to where it is set, as after a reset.
    fn snap(&mut self, rate: f64) {
        self.octaves = self.set.freq.max(1.0).log2();
        self.gain = self.set.gain;
        self.ln_q = self.set.q.max(0.01).ln();
        self.gliding = false;
        self.kind = self.set.kind;
        self.amount = self.wanted();
        self.update(rate);
    }

    fn update(&mut self, rate: f64) {
        (self.coefs, self.sections) = coefs(self.kind, self.octaves.exp2(), self.gain, self.ln_q.exp(), rate);
    }

    /// Moves the glide on by `n` samples.
    fn glide(&mut self, n: usize, rate: f64) {
        if !self.gliding {
            return;
        }
        let follow = 1.0 - (-(n as f64) / (GLIDE_SECS * rate)).exp();
        let targets = [self.set.freq.max(1.0).log2(), self.set.gain, self.set.q.max(0.01).ln()];
        let mut still = true;
        for (now, target) in [&mut self.octaves, &mut self.gain, &mut self.ln_q].into_iter().zip(targets) {
            *now += (target - *now) * follow;
            if (target - *now).abs() < 1e-4 {
                *now = target;
            } else {
                still = false;
            }
        }
        self.gliding = !still;
        self.update(rate);
    }

    /// Whether running it would change nothing: faded out, or a gain type at 0 dB.
    fn idle(&self) -> bool {
        (self.amount == 0.0 && self.wanted() == 0.0 && self.kind == self.set.kind)
            || (has_gain(self.kind) && self.gain == 0.0 && !self.gliding && self.amount == self.wanted())
    }

    fn run(&mut self, l: &mut [f32], r: &mut [f32], fade_step: f32, rate: f64) {
        let target = self.wanted();
        let fading = self.amount != target;
        for (c, buf) in [&mut *l, &mut *r].into_iter().enumerate() {
            let mut amount = self.amount;
            for x in buf.iter_mut() {
                let dry = *x;
                let mut y = self.state[0][c].tick(&self.coefs[0], dry);
                if self.sections == 2 {
                    y = self.state[1][c].tick(&self.coefs[1], y);
                }
                if fading {
                    amount = if target > amount { (amount + fade_step).min(1.0) } else { (amount - fade_step).max(0.0) };
                }
                *x = if amount == 1.0 { y } else { dry + amount * (y - dry) };
            }
            if c == 1 {
                self.amount = amount;
            }
        }
        // Faded out to change type: the new one starts from rest, where it is set.
        if self.amount == 0.0 && self.kind != self.set.kind {
            self.state = Default::default();
            self.snap(rate);
            self.amount = 0.0;
        }
    }
}

pub struct Eq {
    rate: f64,
    bands: [Band; BANDS],
    fade_step: f32,
    readout: Arc<Readout>,
}

impl Default for Eq {
    fn default() -> Self {
        let defaults = settings(|id| PARAMS.iter().find(|p| p.id == id).map_or(0.0, |p| p.default));
        let readout = Arc::new(Readout::new(1, RING));
        readout.set(RATE, 48_000.0);
        Self { rate: 48_000.0, bands: defaults.map(Band::new), fade_step: 1.0, readout }
    }
}

impl Fx for Eq {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        self.fade_step = (1.0 / (FADE_SECS * rate)) as f32;
        self.readout.set(RATE, rate as f32);
        for band in &mut self.bands {
            band.snap(rate);
        }
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(r.len());
        let mut at = 0;
        while at < n {
            let end = (at + CHUNK).min(n);
            for band in &mut self.bands {
                band.glide(end - at, self.rate);
                if !band.idle() {
                    band.run(&mut l[at..end], &mut r[at..end], self.fade_step, self.rate);
                }
            }
            at = end;
        }
        self.readout.push(l[..n].iter().zip(&r[..n]).map(|(a, b)| 0.5 * (a + b)));
    }

    fn reset(&mut self) {
        for band in &mut self.bands {
            band.state = Default::default();
            band.snap(self.rate);
        }
    }

    fn set_param(&mut self, id: u32, value: f64) {
        let b = (id / PER_BAND) as usize;
        let Some(band) = self.bands.get_mut(b) else { return };
        let set = &mut band.set;
        match id % PER_BAND {
            ON => set.on = value >= 0.5,
            TYPE => set.kind = (value.round().max(0.0) as usize).min(TYPES.len() - 1),
            FREQ => set.freq = value.clamp(10.0, 24_000.0),
            GAIN => set.gain = value.clamp(-48.0, 48.0),
            _ => set.q = value.clamp(0.025, 40.0),
        }
        band.gliding = true;
    }

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }
}
