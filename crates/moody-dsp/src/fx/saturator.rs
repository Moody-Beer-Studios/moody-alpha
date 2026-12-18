//! A saturator: a curve the driven sound goes through, then a tilt for its tone. Each curve
//! is applied by its antiderivative (first-order antiderivative anti-aliasing, after Parker,
//! Zavalishin and Le Bivic, "Reducing the aliasing of nonlinear waveshaping using continuous-
//! time convolution", DAFx 2016): the mean of the curve between two samples rather than its
//! value at one, which keeps most of what a curve puts above Nyquist from folding back,
//! with no oversampling and no latency (half a sample, which a mix with the dry ignores).
//!
//! Tape is tanh, soft and odd; Tube is tanh leaning to one side, so that it adds even
//! harmonics, with its offset taken off again by a high-pass at a few hertz; Hard clips.

use super::svf::{Coefs, FilterKind, Svf};
use super::{Fx, Glide, ParamDesc, Readout, Unit, flush, pole};
use crate::db_to_gain;
use std::sync::Arc;

pub const DRIVE: u32 = 0;
pub const SHAPE: u32 = 1;
pub const TONE: u32 = 2;
pub const AUTO_GAIN: u32 = 3;
pub const OUTPUT: u32 = 4;
pub const MIX: u32 = 5;

pub const SHAPES: &[&str] = &["Tape", "Tube", "Hard"];

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(DRIVE, "drive", "Drive", 0.0, 36.0, 6.0, Unit::Db),
    ParamDesc::new(SHAPE, "shape", "Shape", 0.0, 2.0, 0.0, Unit::Choice(SHAPES)),
    ParamDesc::new(TONE, "tone", "Tone", -12.0, 12.0, 0.0, Unit::Db),
    ParamDesc::new(AUTO_GAIN, "auto_gain", "Auto gain", 0.0, 1.0, 1.0, Unit::Toggle),
    ParamDesc::new(OUTPUT, "output", "Output", -24.0, 12.0, 0.0, Unit::Db),
    ParamDesc::new(MIX, "mix", "Mix", 0.0, 100.0, 100.0, Unit::Percent),
];

/// The readout's value: the input's peak over the last block, linear (before the drive).
pub const PEAK: usize = 0;

/// Where Tube's tanh is taken from: the lean that makes it uneven.
const BIAS: f64 = 0.35;
/// tanh(BIAS), written out: LLVM does not fold `BIAS.tanh()`, and calling it for every
/// sample made Tube a third slower.
const TANH_BIAS: f64 = 0.3363755443363322;
/// Auto gain keeps a sound at this level (−12 dBFS) as loud as it came in.
const AUTO_LEVEL: f64 = 0.25;
/// The tilt's turning point, Hz, and the high-pass that takes Tube's offset off.
const TILT_HZ: f64 = 1000.0;
const DC_HZ: f64 = 5.0;

/// The shape's curve at `x`.
pub fn shape(kind: usize, x: f64) -> f64 {
    match kind {
        0 => x.tanh(),
        1 => (x + BIAS).tanh() - TANH_BIAS,
        _ => x.clamp(-1.0, 1.0),
    }
}

/// ln(cosh x), without overflowing for a large x.
fn ln_cosh(x: f64) -> f64 {
    let a = x.abs();
    a + (-2.0 * a).exp().ln_1p() - std::f64::consts::LN_2
}

/// The antiderivative of `shape(kind, ·)`.
fn integral(kind: usize, x: f64) -> f64 {
    match kind {
        0 => ln_cosh(x),
        1 => ln_cosh(x + BIAS) - x * TANH_BIAS,
        _ => {
            if x.abs() <= 1.0 {
                0.5 * x * x
            } else {
                x.abs() - 0.5
            }
        }
    }
}

/// What auto gain multiplies by after a drive of `drive` (linear): a sound at `AUTO_LEVEL`
/// comes out as loud as it went in, both of its sides averaged for an uneven curve.
pub fn auto_gain(kind: usize, drive: f64) -> f64 {
    let a = AUTO_LEVEL;
    let out = 0.5 * (shape(kind, drive * a).abs() + shape(kind, -drive * a).abs());
    if out > 1e-9 { a / out } else { 1.0 }
}

/// The whole curve as the picture draws it: the output for an input `x` (linear, before the
/// drive), with the drive in dB and auto gain on or off. The output gain and mix are left out.
pub fn curve(kind: usize, drive_db: f64, auto: bool, x: f64) -> f64 {
    let drive = 10f64.powf(drive_db / 20.0);
    let gain = if auto { auto_gain(kind, drive) } else { 1.0 };
    gain * shape(kind, drive * x)
}

pub struct Saturator {
    rate: f64,
    drive_db: f64,
    kind: usize,
    tone: f64,
    auto: bool,
    drive: Glide,
    /// Auto gain and the output gain, as one.
    out: Glide,
    mix: Glide,
    /// Each side's last driven sample and the integral there.
    last: [(f64, f64); 2],
    tilt: [Coefs; 2],
    filters: [Svf; 4],
    dc_pole: f32,
    dc: [(f32, f32); 2],
    output_db: f64,
    readout: Arc<Readout>,
}

impl Default for Saturator {
    fn default() -> Self {
        let value = |id: u32| PARAMS[id as usize].default;
        let mut s = Self {
            rate: 48_000.0,
            drive_db: value(DRIVE),
            kind: 0,
            tone: 0.0,
            auto: true,
            drive: Glide::new(1.0),
            out: Glide::new(1.0),
            mix: Glide::new(1.0),
            last: [(0.0, integral(0, 0.0)); 2],
            tilt: [Coefs::THROUGH; 2],
            filters: [Svf::default(); 4],
            dc_pole: 0.0,
            dc: [(0.0, 0.0); 2],
            output_db: 0.0,
            readout: Arc::new(Readout::new(1, 0)),
        };
        s.prepare(48_000.0, 0);
        s
    }
}

impl Saturator {
    fn update(&mut self) {
        let drive = 10f64.powf(self.drive_db / 20.0);
        self.drive.set(drive as f32);
        let auto = if self.auto { auto_gain(self.kind, drive) } else { 1.0 };
        self.out.set((auto * db_to_gain(self.output_db) as f64) as f32);
        self.tilt = if self.tone.abs() < 0.05 {
            [Coefs::THROUGH; 2]
        } else {
            let q = std::f64::consts::FRAC_1_SQRT_2;
            [
                Coefs::new(FilterKind::LowShelf, TILT_HZ, q, -0.5 * self.tone, self.rate),
                Coefs::new(FilterKind::HighShelf, TILT_HZ, q, 0.5 * self.tone, self.rate),
            ]
        };
        self.dc_pole = pole(1.0 / (std::f64::consts::TAU * DC_HZ), self.rate);
    }

    /// The curve between the last driven sample and `x`, on side `c`.
    fn shaped(&mut self, c: usize, x: f64) -> f64 {
        let (x0, f0) = self.last[c];
        let f1 = integral(self.kind, x);
        self.last[c] = (x, f1);
        let dx = x - x0;
        if dx.abs() > 1e-5 { (f1 - f0) / dx } else { shape(self.kind, 0.5 * (x + x0)) }
    }
}

impl Fx for Saturator {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        self.drive.prepare(rate);
        self.out.prepare(rate);
        self.mix.prepare(rate);
        self.update();
        self.drive.snap();
        self.out.snap();
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let tilted = self.tilt[0] != Coefs::THROUGH;
        let tube = self.kind == 1;
        let mut peak = 0.0f32;
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            peak = peak.max(x.abs()).max(y.abs());
            let (drive, out, mix) = (self.drive.next() as f64, self.out.next(), self.mix.next());
            let mut a = self.shaped(0, drive * *x as f64) as f32;
            let mut b = self.shaped(1, drive * *y as f64) as f32;
            if tube {
                // A one-pole high-pass: what Tube leans by is no sound.
                for (s, (xin, yout)) in [&mut a, &mut b].into_iter().zip(self.dc.iter_mut()) {
                    let hp = *s - *xin + self.dc_pole * *yout;
                    *xin = *s;
                    *yout = flush(hp);
                    *s = hp;
                }
            }
            if tilted {
                let (low, high) = (self.filters[0].tick(&self.tilt[0], a), self.filters[2].tick(&self.tilt[0], b));
                a = self.filters[1].tick(&self.tilt[1], low);
                b = self.filters[3].tick(&self.tilt[1], high);
            }
            *x = (1.0 - mix) * *x + mix * out * a;
            *y = (1.0 - mix) * *y + mix * out * b;
        }
        self.readout.set(PEAK, peak);
    }

    fn reset(&mut self) {
        self.last = [(0.0, integral(self.kind, 0.0)); 2];
        self.filters = [Svf::default(); 4];
        self.dc = [(0.0, 0.0); 2];
        self.drive.snap();
        self.out.snap();
        self.mix.snap();
    }

    fn idle(&mut self) {
        self.readout.set(PEAK, 0.0);
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            DRIVE => self.drive_db = value.max(0.0),
            SHAPE => {
                self.kind = (value.round().max(0.0) as usize).min(SHAPES.len() - 1);
                // The integral the next sample is taken from is of the new curve.
                for c in 0..2 {
                    self.last[c].1 = integral(self.kind, self.last[c].0);
                }
            }
            TONE => self.tone = value,
            AUTO_GAIN => self.auto = value >= 0.5,
            OUTPUT => self.output_db = value,
            MIX => self.mix.set((value / 100.0).clamp(0.0, 1.0) as f32),
            _ => return,
        }
        self.update();
    }

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_written_out_tanh_is_the_one_tanh_gives() {
        assert_eq!(super::TANH_BIAS, super::BIAS.tanh());
    }
}
