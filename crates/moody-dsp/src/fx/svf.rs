//! A second-order filter section: the state-variable filter solved by trapezoidal
//! integration, after Andrew Simper (Cytomic), "Solving the continuous SVF equations using
//! trapezoidal integration and equivalent currents" (2013). Its responses are those of the
//! RBJ Audio EQ Cookbook's biquads (the same analog prototypes through the bilinear
//! transform, prewarped at the centre), so it is minimum-phase with no latency, but unlike
//! a direct-form biquad it stays well-behaved while its coefficients move, which is what a
//! swept EQ needs.

use crate::complex::Complex;

/// Which response a section has. Gain only matters to the bell and the shelves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterKind {
    Lowpass,
    Highpass,
    Bandpass,
    Bell,
    LowShelf,
    HighShelf,
    Notch,
}

/// A section's coefficients: `g` and `k` set the integrators, `m` mixes the input, band
/// and low outputs into the response.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coefs {
    g: f64,
    k: f64,
    m: [f64; 3],
    a: [f32; 3],
    mf: [f32; 3],
}

impl Coefs {
    /// Passes the input as it is.
    pub const THROUGH: Coefs = Coefs { g: 0.0, k: 1.0, m: [1.0, 0.0, 0.0], a: [1.0, 0.0, 0.0], mf: [1.0, 0.0, 0.0] };

    /// At `freq` Hz (held below Nyquist), quality `q`, gain `db`, for `rate`.
    pub fn new(kind: FilterKind, freq: f64, q: f64, db: f64, rate: f64) -> Self {
        let freq = freq.clamp(1.0, 0.49 * rate);
        let q = q.max(0.025);
        let w = (std::f64::consts::PI * freq / rate).tan();
        let a = 10f64.powf(db / 40.0);
        let (g, k, m) = match kind {
            FilterKind::Lowpass => (w, 1.0 / q, [0.0, 0.0, 1.0]),
            FilterKind::Bandpass => (w, 1.0 / q, [0.0, 1.0 / q, 0.0]),
            FilterKind::Highpass => (w, 1.0 / q, [1.0, -1.0 / q, -1.0]),
            FilterKind::Notch => (w, 1.0 / q, [1.0, -1.0 / q, 0.0]),
            FilterKind::Bell => {
                let k = 1.0 / (q * a);
                (w, k, [1.0, k * (a * a - 1.0), 0.0])
            }
            FilterKind::LowShelf => (w / a.sqrt(), 1.0 / q, [1.0, (a - 1.0) / q, a * a - 1.0]),
            FilterKind::HighShelf => (w * a.sqrt(), 1.0 / q, [a * a, (1.0 - a) * a / q, 1.0 - a * a]),
        };
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        Self { g, k, m, a: [a1 as f32, a2 as f32, a3 as f32], mf: m.map(|x| x as f32) }
    }

    /// The response at `freq` Hz for a filter run at `rate`: exact for the digital filter,
    /// as the trapezoidal rule is the bilinear transform.
    pub fn response(&self, freq: f64, rate: f64) -> Complex {
        if self.g == 0.0 {
            return Complex::new(self.m[0], 0.0);
        }
        let w = (std::f64::consts::PI * freq.min(0.4999 * rate) / rate).tan() / self.g;
        let s = Complex::new(0.0, w);
        let den = s * s + s * self.k + 1.0;
        Complex::new(self.m[0], 0.0) + (s * self.m[1] + self.m[2]) / den
    }
}

/// One channel's state.
#[derive(Clone, Copy, Debug, Default)]
pub struct Svf {
    ic1: f32,
    ic2: f32,
}

impl Svf {
    #[inline]
    pub fn tick(&mut self, c: &Coefs, v0: f32) -> f32 {
        let v3 = v0 - self.ic2;
        let v1 = c.a[0] * self.ic1 + c.a[1] * v3;
        let v2 = self.ic2 + c.a[1] * self.ic1 + c.a[2] * v3;
        self.ic1 = super::flush(2.0 * v1 - self.ic1);
        self.ic2 = super::flush(2.0 * v2 - self.ic2);
        c.mf[0] * v0 + c.mf[1] * v1 + c.mf[2] * v2
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}
