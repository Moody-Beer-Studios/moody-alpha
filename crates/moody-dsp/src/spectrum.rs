//! A spectrum for the window to draw from the samples a processor leaves in its readout:
//! the FFT runs where the picture is made, so the audio thread only copies samples, and
//! pays nothing when no one looks. Averaging and peak hold are the picture's, in the
//! window's time.

use crate::complex::Complex;
use crate::fx::Readout;

/// Samples per transform: 85 ms at 48 kHz, bins 11.7 Hz apart.
pub const FFT_LEN: usize = 4096;
/// The level of an empty spectrum.
pub const FLOOR_DB: f32 = -120.0;
/// How long a peak is held before it falls, and how fast it falls then.
const HOLD_SECS: f64 = 2.0;
const PEAK_FALL_DB_PER_SEC: f32 = 12.0;

/// A radix-2 FFT of one size, in place: the iterative Cooley–Tukey with a bit-reversed
/// input order.
pub struct Fft {
    len: usize,
    twiddles: Vec<Complex>,
    reversed: Vec<usize>,
}

impl Fft {
    pub fn new(len: usize) -> Self {
        assert!(len.is_power_of_two() && len >= 2);
        let bits = len.trailing_zeros();
        let twiddles = (0..len / 2).map(|k| Complex::cis(-std::f64::consts::TAU * k as f64 / len as f64)).collect();
        let reversed = (0..len).map(|i| i.reverse_bits() >> (usize::BITS - bits)).collect();
        Self { len, twiddles, reversed }
    }

    pub fn run(&self, data: &mut [Complex]) {
        assert_eq!(data.len(), self.len);
        for (i, &j) in self.reversed.iter().enumerate() {
            if i < j {
                data.swap(i, j);
            }
        }
        let mut size = 2;
        while size <= self.len {
            let (half, stride) = (size / 2, self.len / size);
            for start in (0..self.len).step_by(size) {
                for k in 0..half {
                    let t = data[start + k + half] * self.twiddles[k * stride];
                    let u = data[start + k];
                    data[start + k] = u + t;
                    data[start + k + half] = u - t;
                }
            }
            size *= 2;
        }
    }
}

/// The spectrum of what a readout's ring holds, as a meter: averaged and with its peaks
/// held, in dB where a full-scale sine reads 0.
pub struct Spectrum {
    fft: Fft,
    window: Vec<f32>,
    gain: f64,
    samples: Vec<f32>,
    buf: Vec<Complex>,
    /// Per bin, from 0 Hz to Nyquist.
    pub db: Vec<f32>,
    pub peak: Vec<f32>,
    held: Vec<f64>,
    seen: u64,
    at: Option<f64>,
    takes: u64,
}

impl Default for Spectrum {
    fn default() -> Self {
        // Hann: side lobes low enough for a meter, main lobe narrow enough for a peak.
        let window: Vec<f32> =
            (0..FFT_LEN).map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / FFT_LEN as f64).cos()) as f32).collect();
        let gain = 2.0 / window.iter().map(|w| *w as f64).sum::<f64>();
        let bins = FFT_LEN / 2 + 1;
        Self {
            fft: Fft::new(FFT_LEN),
            window,
            gain,
            samples: vec![0.0; FFT_LEN],
            buf: vec![Complex::default(); FFT_LEN],
            db: vec![FLOOR_DB; bins],
            peak: vec![FLOOR_DB; bins],
            held: vec![0.0; bins],
            seen: 0,
            at: None,
            takes: 0,
        }
    }
}

impl Spectrum {
    /// Takes in what is new in `readout` at window time `now`, averaging over `average`
    /// seconds (0 is none). Returns whether anything changed: nothing does while nothing
    /// plays, so a stopped spectrum stands still.
    pub fn update(&mut self, readout: &Readout, average: f64, now: f64) -> bool {
        let written = readout.written();
        if written == self.seen {
            return false;
        }
        self.seen = written;
        readout.latest(&mut self.samples);
        self.take(average, now);
        true
    }

    /// Analyses `samples` (the latest `FFT_LEN`).
    pub fn take_samples(&mut self, samples: &[f32], average: f64, now: f64) {
        let n = samples.len().min(FFT_LEN);
        self.samples.fill(0.0);
        self.samples[FFT_LEN - n..].copy_from_slice(&samples[samples.len() - n..]);
        self.take(average, now);
    }

    fn take(&mut self, average: f64, now: f64) {
        self.takes += 1;
        for ((c, x), w) in self.buf.iter_mut().zip(&self.samples).zip(&self.window) {
            *c = Complex::new((x * w) as f64, 0.0);
        }
        self.fft.run(&mut self.buf);
        let dt = self.at.map_or(f64::INFINITY, |at| (now - at).max(0.0));
        self.at = Some(now);
        let follow = if average <= 0.0 { 1.0 } else { (1.0 - (-dt / average).exp()) as f32 };
        for (k, c) in self.buf[..self.db.len()].iter().enumerate() {
            let level = (10.0 * (c.norm_sqr() * self.gain * self.gain).max(1e-14).log10()) as f32;
            let level = level.max(FLOOR_DB);
            self.db[k] += (level - self.db[k]) * follow;
            if self.db[k] >= self.peak[k] {
                self.peak[k] = self.db[k];
                self.held[k] = now;
            } else if now - self.held[k] > HOLD_SECS {
                self.peak[k] = (self.peak[k] - PEAK_FALL_DB_PER_SEC * dt.min(1.0) as f32).max(self.db[k]);
            }
        }
    }

    /// How many times it has taken in new samples.
    pub fn takes(&self) -> u64 {
        self.takes
    }

    /// Forgets the peaks.
    pub fn clear_peaks(&mut self) {
        self.peak.copy_from_slice(&self.db);
    }

    /// The bin of `freq` at `rate`.
    pub fn bin(freq: f64, rate: f64) -> f64 {
        freq * FFT_LEN as f64 / rate
    }

    /// The level between two frequencies, tilted by `slope` dB per octave around 1 kHz:
    /// the highest bin between them where several are, else the two nearest interpolated.
    pub fn level_between(levels: &[f32], from: f64, to: f64, rate: f64, slope: f64) -> f32 {
        let (a, b) = (Self::bin(from, rate), Self::bin(to, rate));
        let last = (levels.len() - 1) as f64;
        let level = if b.floor() > a.ceil() {
            let (i, j) = (a.ceil() as usize, (b.floor() as usize).min(levels.len() - 1));
            levels[i..=j].iter().copied().fold(FLOOR_DB, f32::max)
        } else {
            let at = ((a + b) * 0.5).clamp(0.0, last);
            let (i, frac) = (at.floor() as usize, (at - at.floor()) as f32);
            let j = (i + 1).min(levels.len() - 1);
            levels[i] + (levels[j] - levels[i]) * frac
        };
        let mid = (from * to).sqrt().max(1.0);
        level + (slope * (mid / 1000.0).log2()) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fft_agrees_with_a_plain_dft() {
        let n = 64;
        let fft = Fft::new(n);
        let x: Vec<f64> = (0..n).map(|i| ((i * 7 % 13) as f64 - 6.0) / 7.0).collect();
        let mut data: Vec<Complex> = x.iter().map(|v| Complex::new(*v, 0.0)).collect();
        fft.run(&mut data);
        for (k, got) in data.iter().enumerate() {
            let want = x.iter().enumerate().fold(Complex::default(), |acc, (i, v)| {
                acc + Complex::cis(-std::f64::consts::TAU * (i * k) as f64 / n as f64) * *v
            });
            assert!((*got - want).norm() < 1e-9, "bin {k}: {got:?} {want:?}");
        }
    }

    #[test]
    fn a_full_scale_sine_reads_0_db_in_its_bin() {
        let rate = 48_000.0;
        let freq = 1000.0;
        let samples: Vec<f32> = (0..FFT_LEN).map(|i| (std::f64::consts::TAU * freq * i as f64 / rate).sin() as f32).collect();
        let mut spectrum = Spectrum::default();
        spectrum.take_samples(&samples, 0.0, 0.0);
        let peak = (0..spectrum.db.len()).max_by(|a, b| spectrum.db[*a].total_cmp(&spectrum.db[*b])).unwrap();
        assert_eq!(peak, Spectrum::bin(freq, rate).round() as usize);
        assert!(spectrum.db[peak] > -1.5 && spectrum.db[peak] < 0.1, "{}", spectrum.db[peak]);
        assert!(spectrum.db[peak * 3] < -60.0, "far from the tone is quiet: {}", spectrum.db[peak * 3]);
    }
}
