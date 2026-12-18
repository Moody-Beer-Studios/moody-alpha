//! Twice the rate and back, for what a curve puts above the top of the sound: each way a
//! halfband of two chains of all-passes (a polyphase IIR, after Valenzuela and
//! Constantinides, as in Laurent de Soras's HIIR). Nothing is delayed by a whole sample, so
//! no latency is reported, and the phase it turns is the same on both sides.

/// The halfband's coefficients: 100 dB down in the stopband, flat to 0.46 of the low rate
/// (22 kHz at 48 kHz), from HIIR's design for 9 coefficients; the tests check the rejection.
const COEFS: [f32; 9] =
    [0.032_701_39, 0.122_921_93, 0.250_924_53, 0.393_848_25, 0.533_438_2, 0.659_440_6, 0.769_175_2, 0.865_498_07, 0.954_972_7];

/// Two chains of first-order all-passes at the low rate, the even coefficients on one and the
/// odd on the other.
#[derive(Clone, Copy, Debug, Default)]
struct Chains {
    x: [f32; 9],
    y: [f32; 9],
}

impl Chains {
    #[inline]
    fn run(&mut self, mut a: f32, mut b: f32) -> (f32, f32) {
        for k in (0..COEFS.len()).step_by(2) {
            let ya = (a - self.y[k]) * COEFS[k] + self.x[k];
            self.x[k] = a;
            self.y[k] = super::flush(ya);
            a = ya;
            if k + 1 < COEFS.len() {
                let yb = (b - self.y[k + 1]) * COEFS[k + 1] + self.x[k + 1];
                self.x[k + 1] = b;
                self.y[k + 1] = super::flush(yb);
                b = yb;
            }
        }
        (a, b)
    }
}

/// One side's way up and down.
#[derive(Clone, Copy, Debug, Default)]
pub struct Oversampler {
    up: Chains,
    down: Chains,
}

impl Oversampler {
    /// Two samples at twice the rate for one.
    #[inline]
    pub fn up(&mut self, x: f32) -> [f32; 2] {
        let (a, b) = self.up.run(x, x);
        [a, b]
    }

    /// One sample for two at twice the rate.
    #[inline]
    pub fn down(&mut self, [first, second]: [f32; 2]) -> f32 {
        let (a, b) = self.down.run(second, first);
        0.5 * (a + b)
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::Oversampler;
    use std::f64::consts::TAU;

    fn level_at(x: &[f32], hz: f64, rate: f64) -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in x.iter().enumerate() {
            let a = TAU * hz * i as f64 / rate;
            re += *v as f64 * a.cos();
            im += *v as f64 * a.sin();
        }
        20.0 * (2.0 * (re * re + im * im).sqrt() / x.len() as f64).max(1e-12).log10()
    }

    #[test]
    fn up_keeps_a_tone_and_leaves_its_image_100_db_down() {
        let mut o = Oversampler::default();
        let hz = 3000.0;
        let up: Vec<f32> =
            (0..48_000).flat_map(|i| o.up((0.5 * (TAU * hz * i as f64 / 48_000.0).sin()) as f32)).skip(2000).collect();
        let tone = level_at(&up[..94_000], hz, 96_000.0);
        let image = level_at(&up[..94_000], 48_000.0 - hz, 96_000.0);
        assert!((tone - 20.0 * 0.5f64.log10()).abs() < 0.01, "{tone}");
        assert!(image < tone - 95.0, "{image}");
    }

    #[test]
    fn down_takes_away_what_would_fold_back() {
        // A tone at 40 kHz at 96 kHz would fold to 8 kHz.
        let mut o = Oversampler::default();
        let at = |i: usize, hz: f64| (0.5 * (TAU * hz * i as f64 / 96_000.0).sin()) as f32;
        let out: Vec<f32> = (0..48_000).map(|i| o.down([at(2 * i, 40_000.0), at(2 * i + 1, 40_000.0)])).skip(1000).collect();
        assert!(level_at(&out, 8000.0, 48_000.0) < -100.0, "{}", level_at(&out, 8000.0, 48_000.0));
        let mut o = Oversampler::default();
        let out: Vec<f32> = (0..48_000).map(|i| o.down([at(2 * i, 5000.0), at(2 * i + 1, 5000.0)])).skip(1000).collect();
        assert!((level_at(&out, 5000.0, 48_000.0) - 20.0 * 0.5f64.log10()).abs() < 0.01);
    }
}
