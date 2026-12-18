//! Windowed-sinc interpolation that reads a source at any fractional position.
//!
//! The engine never keeps a "resampler state": for every output frame it asks for the
//! source value at an exact position derived from seconds. Seeking, looping and a device
//! rate change are therefore free, and nothing can drift.

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Quality {
    /// Live playback: 16 zero crossings each side.
    Realtime,
    /// Offline render and freeze: 64 zero crossings each side.
    Offline,
}

const PHASES: usize = 256;

pub struct Kernel {
    half: usize,
    taps: usize,
    table: Vec<f32>,
}

fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let mut k = 1.0;
    while term > 1e-12 * sum {
        term *= (x / (2.0 * k)).powi(2);
        sum += term;
        k += 1.0;
    }
    sum
}

impl Kernel {
    /// A kernel for reading a `src_rate` source on a `dst_rate` engine. When the engine is
    /// slower than the source the cutoff drops to the engine's Nyquist and the kernel
    /// widens to match, so downsampling does not alias.
    pub fn new(src_rate: f64, dst_rate: f64, quality: Quality) -> Self {
        let (zero_crossings, beta, rolloff) = match quality {
            Quality::Realtime => (16.0, 9.0, 0.94),
            Quality::Offline => (64.0, 14.0, 0.985),
        };
        let fc = (dst_rate / src_rate).min(1.0) * rolloff;
        let half = (zero_crossings / fc).ceil() as usize;
        let taps = 2 * half;
        let i0_beta = bessel_i0(beta);
        let mut table = vec![0.0f32; (PHASES + 1) * taps];
        for phase in 0..=PHASES {
            let frac = phase as f64 / PHASES as f64;
            let mut row = vec![0.0f64; taps];
            for (k, v) in row.iter_mut().enumerate() {
                // Distance from the read position to tap k, in source samples.
                let d = frac + half as f64 - 1.0 - k as f64;
                let x = std::f64::consts::PI * fc * d;
                let sinc = if x.abs() < 1e-9 { 1.0 } else { x.sin() / x };
                let w = d / half as f64;
                let window = if w.abs() >= 1.0 { 0.0 } else { bessel_i0(beta * (1.0 - w * w).sqrt()) / i0_beta };
                *v = fc * sinc * window;
            }
            let sum: f64 = row.iter().sum();
            for (k, v) in row.iter().enumerate() {
                table[phase * taps + k] = (v / sum) as f32;
            }
        }
        Self { half, taps, table }
    }

    /// Source samples needed on each side of a read position.
    pub fn half_width(&self) -> usize {
        self.half
    }

    /// The value of `data` at fractional sample position `pos`. Outside the data is silence.
    #[inline]
    pub fn sample(&self, data: &[f32], pos: f64) -> f32 {
        let floor = pos.floor();
        let phase = (pos - floor) * PHASES as f64;
        let j = (phase as usize).min(PHASES - 1);
        let a = (phase - j as f64) as f32;
        let r0 = &self.table[j * self.taps..(j + 1) * self.taps];
        let r1 = &self.table[(j + 1) * self.taps..(j + 2) * self.taps];
        let base = floor as isize - self.half as isize + 1;
        let len = data.len() as isize;
        if base >= len || base + self.taps as isize <= 0 {
            return 0.0;
        }
        let mut acc = 0.0f32;
        if base >= 0 && base + self.taps as isize <= len {
            let x = &data[base as usize..base as usize + self.taps];
            for k in 0..self.taps {
                acc += x[k] * (r0[k] + a * (r1[k] - r0[k]));
            }
        } else {
            for k in 0..self.taps {
                let i = base + k as isize;
                if i >= 0 && i < len {
                    acc += data[i as usize] * (r0[k] + a * (r1[k] - r0[k]));
                }
            }
        }
        acc
    }
}
