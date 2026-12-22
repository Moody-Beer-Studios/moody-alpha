//! Loudness as ITU-R BS.1770-4 measures it and EBU R 128 reads it: K-weighting, the mean
//! square over 400 ms blocks that start every 100 ms, momentary (400 ms), short-term (3 s)
//! and gated integrated loudness, loudness range (EBU Tech 3342) and true peak (4×
//! oversampled, BS.1770-4 Annex 2). It knows nothing of processors, so a render can
//! measure with it too. No allocation after it is made.
//!
//! Integrated loudness and loudness range keep their blocks in histograms of 0.01 LU (as
//! libebur128 does), so they cost the same after an hour as after a second; a gate falls
//! within a bin at worst, a few thousandths of an LU.

/// What silence and "not measured yet" read as.
pub const NONE: f64 = f64::NEG_INFINITY;
const ABSOLUTE_GATE: f64 = -70.0;
const RELATIVE_GATE: f64 = -10.0;
const RANGE_GATE: f64 = -20.0;
const BIN: f64 = 0.01;
const LOWEST: f64 = ABSOLUTE_GATE;
const HIGHEST: f64 = 10.0;
const BINS: usize = ((HIGHEST - LOWEST) / BIN) as usize + 1;
/// 100 ms sub-blocks: a momentary block is 4, a short-term one 30.
const MOMENTARY: usize = 4;
const SHORT: usize = 30;

/// Loudness of a mean square, summed over channels with weight 1 (left and right).
pub fn lufs(energy: f64) -> f64 {
    if energy <= 0.0 { NONE } else { -0.691 + 10.0 * energy.log10() }
}

#[cfg(test)]
fn energy(lufs: f64) -> f64 {
    10f64.powf((lufs + 0.691) / 10.0)
}

/// A biquad in transposed direct form II, in f64: the K-weighting's two stages.
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    s: [f64; 2],
}

impl Biquad {
    fn tick(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.s[0];
        self.s[0] = self.b[1] * x - self.a[0] * y + self.s[1];
        self.s[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// The K-weighting's two stages for `rate`: the shelf and the high-pass, from the analog
/// prototypes whose bilinear transform at 48 kHz gives the coefficients of BS.1770-4
/// Table 1 and 2 (the derivation libebur128 uses).
fn k_weighting(rate: f64) -> [Biquad; 2] {
    let (f0, gain_db, q) = (1_681.974_450_955_533, 3.999_843_853_973_347, 0.707_175_236_955_419_6);
    let k = (std::f64::consts::PI * f0 / rate).tan();
    let vh = 10f64.powf(gain_db / 20.0);
    let vb = vh.powf(0.499_666_774_154_541_6);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Biquad {
        b: [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0],
        a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        s: [0.0; 2],
    };
    let (f0, q) = (38.135_470_876_024_44, 0.500_327_037_323_877_3);
    let k = (std::f64::consts::PI * f0 / rate).tan();
    let a0 = 1.0 + k / q + k * k;
    let high_pass = Biquad { b: [1.0, -2.0, 1.0], a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0], s: [0.0; 2] };
    [shelf, high_pass]
}

/// The loudness of blocks, binned, with the energy each bin's blocks add up to.
struct Histogram {
    count: Vec<u32>,
    energy: Vec<f64>,
}

impl Histogram {
    fn new() -> Self {
        Self { count: vec![0; BINS], energy: vec![0.0; BINS] }
    }

    fn add(&mut self, loudness: f64, energy: f64) {
        let bin = (((loudness - LOWEST) / BIN) as usize).min(BINS - 1);
        self.count[bin] += 1;
        self.energy[bin] += energy;
    }

    fn clear(&mut self) {
        self.count.fill(0);
        self.energy.fill(0.0);
    }

    /// The loudness at the centre of `bin`.
    fn centre(bin: usize) -> f64 {
        LOWEST + (bin as f64 + 0.5) * BIN
    }

    /// The mean energy of the blocks louder than `gate`, and how many.
    fn above(&self, gate: f64) -> (f64, u64) {
        let (mut sum, mut n) = (0.0, 0u64);
        for bin in 0..BINS {
            // The top bin holds everything louder too: its blocks are as loud as their mean.
            let at = if bin == BINS - 1 { lufs(self.energy[bin] / self.count[bin].max(1) as f64) } else { Self::centre(bin) };
            if self.count[bin] > 0 && at > gate {
                sum += self.energy[bin];
                n += self.count[bin] as u64;
            }
        }
        if n == 0 { (0.0, 0) } else { (sum / n as f64, n) }
    }

    /// The loudness below which `part` of the blocks louder than `gate` are.
    fn percentile(&self, gate: f64, n: u64, part: f64) -> f64 {
        let want = (part * (n - 1) as f64).round() as u64;
        let mut seen = 0u64;
        for (bin, &count) in self.count.iter().enumerate() {
            if count == 0 || Self::centre(bin) <= gate {
                continue;
            }
            seen += count as u64;
            if seen > want {
                return Self::centre(bin);
            }
        }
        NONE
    }
}

/// BS.1770-4 Annex 2's true-peak meter: four times oversampled by a polyphase FIR of 48
/// taps, as the Annex's example. Its coefficients are a Kaiser-windowed sinc (β 6) of the
/// same length rather than the Annex's own table, each phase scaled to unity at DC.
struct TruePeak {
    taps: [[f64; 12]; 4],
    history: [[f64; 12]; 2],
    at: usize,
    most: f64,
}

impl TruePeak {
    fn new() -> Self {
        let bessel = |x: f64| {
            // I0 by its series: converges fast for the arguments a window needs.
            let (mut sum, mut term) = (1.0, 1.0);
            for k in 1..30 {
                term *= (x / 2.0) / k as f64;
                sum += term * term;
            }
            sum
        };
        let (n, beta) = (48, 6.0);
        let centre = (n - 1) as f64 / 2.0;
        let mut taps = [[0.0; 12]; 4];
        for i in 0..n {
            let t = (i as f64 - centre) / 4.0;
            let sinc = if t == 0.0 { 1.0 } else { (std::f64::consts::PI * t).sin() / (std::f64::consts::PI * t) };
            let r = (i as f64 - centre) / centre;
            let window = bessel(beta * (1.0 - r * r).max(0.0).sqrt()) / bessel(beta);
            taps[i % 4][i / 4] = sinc * window;
        }
        for phase in &mut taps {
            let sum: f64 = phase.iter().sum();
            phase.iter_mut().for_each(|t| *t /= sum);
        }
        Self { taps, history: [[0.0; 12]; 2], at: 0, most: 0.0 }
    }

    fn tick(&mut self, frame: [f64; 2]) {
        self.at = (self.at + 11) % 12;
        for (c, x) in frame.iter().enumerate() {
            self.history[c][self.at] = *x;
            for phase in &self.taps {
                let mut y = 0.0;
                for (k, t) in phase.iter().enumerate() {
                    y += t * self.history[c][(self.at + k) % 12];
                }
                self.most = self.most.max(y.abs());
            }
        }
    }

    fn clear(&mut self) {
        self.history = [[0.0; 12]; 2];
        self.most = 0.0;
    }
}

/// The K-weighting of one channel on its own, for what measures loudness outside a
/// `Loudness`: the level of an item, from its file (D-11).
#[derive(Clone, Copy, Debug)]
pub struct KWeight([Biquad; 2]);

impl KWeight {
    pub fn new(rate: f64) -> Self {
        Self(k_weighting(rate))
    }

    pub fn tick(&mut self, x: f64) -> f64 {
        let [shelf, high_pass] = &mut self.0;
        high_pass.tick(shelf.tick(x))
    }
}

/// The gated loudness (BS.1770-4 §2.8) of 400 ms blocks given by their mean squares: those
/// above −70 LUFS, then those above 10 LU under their mean. `NONE` when nothing passes.
pub fn gated(blocks: &[f64]) -> f64 {
    let above = |gate: f64| {
        let passing: Vec<f64> = blocks.iter().copied().filter(|e| lufs(*e) > gate).collect();
        (passing.iter().sum::<f64>() / passing.len().max(1) as f64, passing.len())
    };
    let (mean, n) = above(ABSOLUTE_GATE);
    if n == 0 {
        return NONE;
    }
    let (mean, n) = above(lufs(mean) + RELATIVE_GATE);
    if n == 0 { NONE } else { lufs(mean) }
}

/// A loudness measurement of a stereo signal, from when it was made or last cleared.
pub struct Loudness {
    rate: f64,
    filters: [[Biquad; 2]; 2],
    sub_len: usize,
    in_sub: usize,
    sum: f64,
    /// The last `SHORT` sub-blocks' mean squares, and how many there have been.
    subs: [f64; SHORT],
    filled: u64,
    blocks: Histogram,
    shorts: Histogram,
    true_peak: TruePeak,
}

impl Loudness {
    pub fn new(rate: f64) -> Self {
        let k = k_weighting(rate);
        Self {
            rate,
            filters: [k, k],
            sub_len: ((rate * 0.1).round() as usize).max(1),
            in_sub: 0,
            sum: 0.0,
            subs: [0.0; SHORT],
            filled: 0,
            blocks: Histogram::new(),
            shorts: Histogram::new(),
            true_peak: TruePeak::new(),
        }
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    /// Starts again, keeping the rate.
    pub fn clear(&mut self) {
        let k = k_weighting(self.rate);
        self.filters = [k, k];
        self.in_sub = 0;
        self.sum = 0.0;
        self.subs = [0.0; SHORT];
        self.filled = 0;
        self.blocks.clear();
        self.shorts.clear();
        self.true_peak.clear();
    }

    /// Takes in a stereo signal; returns whether a 100 ms sub-block ended in it, when the
    /// readings change.
    pub fn add(&mut self, l: &[f32], r: &[f32]) -> bool {
        let mut ended = false;
        for (x, y) in l.iter().zip(r) {
            let frame = [*x as f64, *y as f64];
            self.true_peak.tick(frame);
            for (c, v) in frame.iter().enumerate() {
                let [shelf, high_pass] = &mut self.filters[c];
                let w = high_pass.tick(shelf.tick(*v));
                self.sum += w * w;
            }
            self.in_sub += 1;
            if self.in_sub == self.sub_len {
                self.end_sub();
                ended = true;
            }
        }
        ended
    }

    fn end_sub(&mut self) {
        self.subs[(self.filled % SHORT as u64) as usize] = self.sum / self.sub_len as f64;
        self.filled += 1;
        self.sum = 0.0;
        self.in_sub = 0;
        if self.filled >= MOMENTARY as u64 {
            let e = self.mean_of_last(MOMENTARY);
            let l = lufs(e);
            if l > ABSOLUTE_GATE {
                self.blocks.add(l, e);
            }
        }
        if self.filled >= SHORT as u64 {
            let e = self.mean_of_last(SHORT);
            let l = lufs(e);
            if l > ABSOLUTE_GATE {
                self.shorts.add(l, e);
            }
        }
    }

    fn mean_of_last(&self, n: usize) -> f64 {
        let n = n.min(self.filled as usize);
        if n == 0 {
            return 0.0;
        }
        let end = self.filled as usize;
        (end - n..end).map(|i| self.subs[i % SHORT]).sum::<f64>() / n as f64
    }

    /// Over the last 400 ms (or what there has been of it).
    pub fn momentary(&self) -> f64 {
        lufs(self.mean_of_last(MOMENTARY))
    }

    /// Over the last 3 s (or what there has been of it).
    pub fn short_term(&self) -> f64 {
        lufs(self.mean_of_last(SHORT))
    }

    /// Gated (BS.1770-4 §2.8): blocks above −70 LUFS, then those above 10 LU under their
    /// mean.
    pub fn integrated(&self) -> f64 {
        let (mean, n) = self.blocks.above(ABSOLUTE_GATE);
        if n == 0 {
            return NONE;
        }
        let gate = lufs(mean) + RELATIVE_GATE;
        let (mean, n) = self.blocks.above(gate);
        if n == 0 { NONE } else { lufs(mean) }
    }

    /// EBU Tech 3342: of the short-term values above −70 LUFS, those above 20 LU under
    /// their mean energy; from their 10th to their 95th percentile, LU.
    pub fn range(&self) -> f64 {
        let (mean, n) = self.shorts.above(ABSOLUTE_GATE);
        if n == 0 {
            return 0.0;
        }
        let gate = lufs(mean) + RANGE_GATE;
        let (_, n) = self.shorts.above(gate);
        if n == 0 {
            return 0.0;
        }
        self.shorts.percentile(gate, n, 0.95) - self.shorts.percentile(gate, n, 0.10)
    }

    /// The highest true peak so far, dBTP.
    pub fn true_peak(&self) -> f64 {
        if self.true_peak.most <= 0.0 { NONE } else { 20.0 * self.true_peak.most.log10() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;

    /// A stereo 1 kHz sine (997 Hz, as EBU Tech 3341 suggests, so it does not sit on the
    /// sample grid) at `dbfs` for `secs`, in both channels.
    fn sine(dbfs: f64, secs: f64, rate: f64) -> Vec<f32> {
        let a = 10f64.powf(dbfs / 20.0);
        (0..(secs * rate) as usize).map(|i| (a * (std::f64::consts::TAU * 997.0 * i as f64 / rate).sin()) as f32).collect()
    }

    fn measure(parts: &[(f64, f64)], rate: f64) -> Loudness {
        let mut meter = Loudness::new(rate);
        for (dbfs, secs) in parts {
            let x = sine(*dbfs, *secs, rate);
            meter.add(&x, &x);
        }
        meter
    }

    #[test]
    fn the_k_weighting_at_48_khz_is_the_standards_own() {
        let [shelf, high_pass] = k_weighting(48_000.0);
        let want_shelf =
            ([1.535_124_859_586_97, -2.691_696_189_406_38, 1.198_392_810_852_85], [-1.690_659_293_182_41, 0.732_480_774_215_85]);
        let want_high = ([1.0, -2.0, 1.0], [-1.990_047_454_833_98, 0.990_072_250_366_21]);
        for (got, want) in [(shelf, want_shelf), (high_pass, want_high)] {
            for (g, w) in got.b.iter().zip(want.0).chain(got.a.iter().zip(want.1)) {
                assert!((g - w).abs() < 1e-8, "{g} {w}");
            }
        }
        assert!((energy(lufs(0.5)) - 0.5).abs() < 1e-12);
    }

    #[test]
    fn a_sine_at_minus_23_dbfs_reads_minus_23_lufs_momentary_short_term_and_integrated() {
        // EBU Tech 3341 cases 1 and 2, at the rates Moody runs at.
        for rate in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
            for level in [-23.0, -33.0] {
                let secs = if rate == 48_000.0 { 20.0 } else { 5.0 };
                let meter = measure(&[(level, secs)], rate);
                for (what, got) in [("M", meter.momentary()), ("S", meter.short_term()), ("I", meter.integrated())] {
                    assert!((got - level).abs() <= 0.1, "{what} at {rate} Hz: {got} for {level}");
                }
            }
        }
    }

    #[test]
    fn the_gates_leave_out_quiet_passages() {
        // EBU Tech 3341 cases 3, 4 and 5.
        let cases: [&[(f64, f64)]; 3] = [
            &[(-36.0, 10.0), (-23.0, 60.0), (-36.0, 10.0)],
            &[(-72.0, 10.0), (-36.0, 10.0), (-23.0, 60.0), (-36.0, 10.0), (-72.0, 10.0)],
            &[(-26.0, 20.0), (-20.0, 20.1), (-26.0, 20.0)],
        ];
        for parts in cases {
            let got = measure(parts, RATE).integrated();
            assert!((got + 23.0).abs() <= 0.1, "{parts:?}: {got}");
        }
    }

    #[test]
    fn loudness_range_is_the_spread_of_the_short_term_loudness() {
        // EBU Tech 3342 cases 1 to 4.
        let cases: [(&[(f64, f64)], f64); 4] = [
            (&[(-20.0, 20.0), (-30.0, 20.0)], 10.0),
            (&[(-20.0, 20.0), (-15.0, 20.0)], 5.0),
            (&[(-40.0, 20.0), (-20.0, 20.0)], 20.0),
            (&[(-50.0, 20.0), (-35.0, 20.0), (-20.0, 20.0), (-35.0, 20.0), (-50.0, 20.0)], 15.0),
        ];
        for (parts, want) in cases {
            let got = measure(parts, RATE).range();
            assert!((got - want).abs() <= 1.0, "{parts:?}: {got}");
        }
    }

    #[test]
    fn true_peak_finds_the_peak_between_samples() {
        // A sine at a quarter of the rate, a quarter turn off the grid: every sample is at
        // 0.707 of its peak, which lies between them.
        let a = 0.5;
        let x: Vec<f32> = (0..48_000)
            .map(|i| (a * (std::f64::consts::FRAC_PI_2 * i as f64 + std::f64::consts::FRAC_PI_4).sin()) as f32)
            .collect();
        let mut meter = Loudness::new(RATE);
        meter.add(&x, &x);
        let sample_peak = 20.0 * x.iter().fold(0.0f32, |m, v| m.max(v.abs())).log10() as f64;
        assert!((sample_peak + 9.03).abs() < 0.05, "{sample_peak}");
        let tp = meter.true_peak();
        assert!((tp + 6.02).abs() < 0.3, "{tp}");
        // And a full-scale 1 kHz sine reads about 0 dBTP.
        let x = sine(0.0, 1.0, RATE);
        let mut meter = Loudness::new(RATE);
        meter.add(&x, &x);
        assert!(meter.true_peak().abs() < 0.2, "{}", meter.true_peak());
    }

    #[test]
    fn silence_measures_nothing_and_clear_starts_again() {
        let mut meter = Loudness::new(RATE);
        let zeros = vec![0.0f32; 48_000];
        meter.add(&zeros, &zeros);
        assert_eq!(meter.integrated(), NONE);
        assert_eq!(meter.momentary(), NONE);
        let x = sine(-20.0, 5.0, RATE);
        meter.add(&x, &x);
        // The blocks across the step from silence count a little, as the standard has them.
        assert!((meter.integrated() + 20.0).abs() < 0.3, "{}", meter.integrated());
        meter.clear();
        assert_eq!((meter.integrated(), meter.true_peak()), (NONE, NONE));
    }
}
