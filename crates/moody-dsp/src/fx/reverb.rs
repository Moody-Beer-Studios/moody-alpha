//! An algorithmic reverb: a feedback delay network of eight lines after Jot and Chaigne,
//! "Digital delay networks for designing artificial reverberators" (AES 90th convention,
//! 1991): the lines mixed through a Hadamard matrix (lossless), each line's loss set from
//! its length so that every path decays at the same rate (RT60), and a one-pole lowpass in
//! each line (Jot's absorption filter, as derived in J. O. Smith, "Physical Audio Signal
//! Processing", §FDN reverberation) so that highs die sooner by the damping. Before the
//! network, Schroeder allpasses per channel thicken the first echoes; after it, a low and
//! a high cut, width and mix.
//!
//! Size scales the line lengths, gliding (read between samples while it moves, so no
//! click); values that small are taken as zero in every loop, so a tail ends in true
//! silence and never in slow subnormal numbers.
//!
//! Modulation moves each line's length slowly around where it is, each at its own rate,
//! so a long tail does not ring on its lines' few pitches. Freeze makes the network
//! lossless and shuts its input: what rings goes on, and nothing new comes in. The network
//! is [`Space`], which the shimmer shares.

use super::svf::{Coefs, FilterKind, Svf};
use super::{Fx, Glide, ParamDesc, Unit, flush};

pub const SIZE: u32 = 0;
pub const DECAY: u32 = 1;
pub const PREDELAY: u32 = 2;
pub const DAMPING: u32 = 3;
pub const LOW_CUT: u32 = 4;
pub const HIGH_CUT: u32 = 5;
pub const WIDTH: u32 = 6;
pub const MIX: u32 = 7;
pub const MODULATION: u32 = 8;
pub const FREEZE: u32 = 9;

/// In the order the panel shows them; modulation and freeze came later, so their ids are
/// last, and a saved project without them gets 0 and off: it sounds as it did.
pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(SIZE, "size", "Size", 0.0, 100.0, 50.0, Unit::Percent),
    ParamDesc::new(DECAY, "decay", "Decay", 0.2, 20.0, 2.0, Unit::Seconds),
    ParamDesc::new(PREDELAY, "predelay", "Pre-delay", 0.0, 250.0, 10.0, Unit::Ms),
    ParamDesc::new(DAMPING, "damping", "Damping", 0.0, 100.0, 50.0, Unit::Percent),
    ParamDesc::new(MODULATION, "modulation", "Modulation", 0.0, 100.0, 0.0, Unit::Percent),
    ParamDesc::new(LOW_CUT, "low_cut", "Low cut", 20.0, 1000.0, 100.0, Unit::Hz),
    ParamDesc::new(HIGH_CUT, "high_cut", "High cut", 1000.0, 20_000.0, 8000.0, Unit::Hz),
    ParamDesc::new(WIDTH, "width", "Width", 0.0, 100.0, 100.0, Unit::Percent),
    ParamDesc::new(MIX, "mix", "Mix", 0.0, 100.0, 30.0, Unit::Percent),
    ParamDesc::new(FREEZE, "freeze", "Freeze", 0.0, 1.0, 0.0, Unit::Toggle),
];

/// The default of a parameter of `params` by its id.
pub(crate) fn default_of(params: &[ParamDesc], id: u32) -> f64 {
    params.iter().find(|p| p.id == id).map_or(0.0, |p| p.default)
}

const LINES: usize = 8;
/// The lines' lengths at size 100 %, ms: no two with a common factor in samples worth
/// hearing, spread so the echoes do not bunch.
const LINE_MS: [f64; LINES] = [31.7, 37.1, 41.3, 43.9, 47.9, 53.3, 59.3, 67.1];
/// Size 0 to 100 % scales them from this to 1.
const SMALLEST: f64 = 0.3;
/// The input allpasses of each channel, ms, and their gain.
const DIFFUSE_MS: [[f64; 4]; 2] = [[4.77, 3.59, 12.73, 9.31], [5.13, 3.31, 11.87, 9.89]];
const DIFFUSE_GAIN: f32 = 0.6;
const MOST_PREDELAY_SECS: f64 = 0.25;
/// How fast size and pre-delay glide, and how often the coefficients follow.
const GLIDE_SECS: f64 = 0.06;
const CHUNK: usize = 32;
/// Damping 100 % makes the highs die this much sooner than the lows.
const MOST_DAMPING: f64 = 0.85;
/// The wet signal's level: the sum of four lines.
const WET: f32 = 0.6;
/// Modulation 100 % moves a line this far each way, seconds: about ten cents at its rate.
const MOST_SWING_SECS: f64 = 0.0012;
/// Each line's modulation rate, Hz: slow, and none a multiple of another.
const SWING_HZ: [f64; LINES] = [0.31, 0.43, 0.53, 0.67, 0.71, 0.83, 0.97, 1.09];

/// A delay line of a fixed capacity, read at a length that may fall between samples.
pub(crate) struct Line {
    buf: Vec<f32>,
    at: usize,
}

impl Line {
    pub(crate) fn new(most: usize) -> Self {
        Self { buf: vec![0.0; most.next_power_of_two().max(2)], at: 0 }
    }

    pub(crate) fn read(&self, len: f64) -> f32 {
        let mask = self.buf.len() - 1;
        let whole = len.floor();
        let frac = (len - whole) as f32;
        let i = (self.at + self.buf.len() - whole as usize) & mask;
        if frac == 0.0 {
            return self.buf[i];
        }
        let j = (i + self.buf.len() - 1) & mask;
        self.buf[i] + (self.buf[j] - self.buf[i]) * frac
    }

    pub(crate) fn write(&mut self, x: f32) {
        self.at = (self.at + 1) & (self.buf.len() - 1);
        self.buf[self.at] = x;
    }

    pub(crate) fn clear(&mut self) {
        self.buf.fill(0.0);
    }
}

/// Schroeder's allpass: y = −g·x + d, d' = x + g·y, around a line of fixed length.
struct Allpass {
    line: Line,
    len: f64,
}

impl Allpass {
    fn tick(&mut self, x: f32) -> f32 {
        let delayed = self.line.read(self.len - 1.0);
        let v = flush(x + DIFFUSE_GAIN * delayed);
        self.line.write(v);
        delayed - DIFFUSE_GAIN * v
    }
}

/// The network with what comes before and after it: pre-delay, diffusion, the eight
/// lines, the low and high cut. It gives the wet signal only.
pub(crate) struct Space {
    rate: f64,
    pub size: f64,
    pub decay: f64,
    pub damping: f64,
    pub predelay_ms: f64,
    low_cut: f64,
    high_cut: f64,
    /// 0 to 1.
    pub modulation: f64,
    frozen: bool,
    /// How far frozen it is, 0 to 1, gliding so that neither way clicks.
    hold: Glide,
    /// What the coefficients were worked out for.
    held: f32,
    /// Size as a factor of the longest lengths, and pre-delay in samples, gliding.
    factor: f64,
    predelay: f64,
    /// How far the lines swing now, samples, gliding to where modulation sets it.
    swing: f64,
    phase: [f64; LINES],
    offset: [f64; LINES],
    lines: Vec<Line>,
    len: [f64; LINES],
    /// Each line's loss and damping pole as the decay sets them, before freezing.
    loss: [f64; LINES],
    damping_pole: [f64; LINES],
    gain: [f32; LINES],
    pole: [f32; LINES],
    damp: [f32; LINES],
    pre: [Line; 2],
    diffuse: Vec<Allpass>,
    cuts: [Coefs; 2],
    cut_state: [[Svf; 2]; 2],
    since: usize,
}

impl Space {
    pub fn new(size: f64, decay: f64, damping: f64, predelay_ms: f64, low_cut: f64, high_cut: f64) -> Self {
        let mut space = Self {
            rate: 0.0,
            size,
            decay,
            damping,
            predelay_ms,
            low_cut,
            high_cut,
            modulation: 0.0,
            frozen: false,
            hold: Glide::new(0.0),
            held: 0.0,
            factor: 1.0,
            predelay: 0.0,
            swing: 0.0,
            phase: [0.0; LINES],
            offset: [0.0; LINES],
            lines: Vec::new(),
            len: [1.0; LINES],
            loss: [1.0; LINES],
            damping_pole: [0.0; LINES],
            gain: [0.0; LINES],
            pole: [0.0; LINES],
            damp: [0.0; LINES],
            pre: [Line::new(2), Line::new(2)],
            diffuse: Vec::new(),
            cuts: [Coefs::THROUGH; 2],
            cut_state: Default::default(),
            since: 0,
        };
        space.prepare(48_000.0);
        space
    }

    pub fn prepare(&mut self, rate: f64) {
        self.rate = rate;
        let longest = LINE_MS.iter().copied().fold(0.0, f64::max) / 1000.0 * rate + MOST_SWING_SECS * rate;
        self.lines = (0..LINES).map(|_| Line::new(longest as usize + 4)).collect();
        let pre = (MOST_PREDELAY_SECS * rate) as usize + 4;
        self.pre = [Line::new(pre), Line::new(pre)];
        self.diffuse = DIFFUSE_MS
            .iter()
            .flatten()
            .map(|ms| {
                let len = (ms / 1000.0 * rate).round().max(2.0);
                Allpass { line: Line::new(len as usize + 2), len }
            })
            .collect();
        self.hold.prepare(rate);
        self.update_cuts();
        self.reset();
    }

    pub fn reset(&mut self) {
        self.lines.iter_mut().for_each(Line::clear);
        self.pre.iter_mut().for_each(Line::clear);
        self.diffuse.iter_mut().for_each(|a| a.line.clear());
        self.damp = [0.0; LINES];
        self.cut_state = Default::default();
        self.factor = self.target_factor();
        self.predelay = self.target_predelay();
        self.hold.snap();
        self.held = self.hold.now;
        self.swing = self.target_swing();
        self.phase = std::array::from_fn(|i| i as f64 / LINES as f64);
        self.swing_lines(0);
        self.update();
        self.settle();
        self.since = 0;
    }

    /// The tail after the input stops, seconds: from −0 to about −144 dB.
    pub fn tail(&self) -> f64 {
        self.predelay_ms / 1000.0 + self.decay * 2.4
    }

    pub fn set_cuts(&mut self, low: f64, high: f64) {
        (self.low_cut, self.high_cut) = (low, high);
        self.update_cuts();
    }

    pub fn low_cut(&self) -> f64 {
        self.low_cut
    }

    pub fn high_cut(&self) -> f64 {
        self.high_cut
    }

    pub fn freeze(&mut self, on: bool) {
        if on != self.frozen {
            self.frozen = on;
            self.hold.set(if on { 1.0 } else { 0.0 });
        }
    }

    fn target_factor(&self) -> f64 {
        SMALLEST + (1.0 - SMALLEST) * (self.size / 100.0).clamp(0.0, 1.0)
    }

    fn target_predelay(&self) -> f64 {
        (self.predelay_ms / 1000.0).clamp(0.0, MOST_PREDELAY_SECS) * self.rate
    }

    /// Frozen, the lines stand still: a swinging line is read between samples, and that
    /// would darken a tail that is meant to hold.
    fn target_swing(&self) -> f64 {
        if self.frozen { 0.0 } else { self.modulation.clamp(0.0, 1.0) * MOST_SWING_SECS * self.rate }
    }

    /// Lengths, losses and damping for where the glide is now (Jot's absorption filter:
    /// a line of `m` samples loses `g = 10^(−3m / (T60·rate))`, and its lowpass pole is
    /// `b = ln10/4 · log10 g · (1 − 1/α²)` for highs that last `α` as long). Frozen, a line
    /// loses nothing and damps nothing.
    #[allow(clippy::needless_range_loop)] // the lines' arrays side by side
    pub fn update(&mut self) {
        let alpha = 1.0 - MOST_DAMPING * (self.damping / 100.0).clamp(0.0, 1.0);
        for i in 0..LINES {
            let len = (LINE_MS[i] / 1000.0 * self.rate * self.factor).max(2.0);
            self.len[i] = len;
            let g = 10f64.powf(-3.0 * len / (self.decay.max(0.05) * self.rate));
            let b = (std::f64::consts::LN_10 / 4.0) * g.log10() * (1.0 - 1.0 / (alpha * alpha));
            self.loss[i] = g;
            self.damping_pole[i] = b.clamp(0.0, 0.99);
        }
        self.blend();
    }

    /// The coefficients for how far frozen it is now: run every sample while that moves,
    /// as a step of a 30th of the loss would be heard.
    fn blend(&mut self) {
        let held = self.hold.now as f64;
        for i in 0..LINES {
            let b = self.damping_pole[i] * (1.0 - held);
            let g = self.loss[i] + (1.0 - self.loss[i]) * held;
            self.gain[i] = (g * (1.0 - b)) as f32;
            self.pole[i] = b as f32;
        }
        self.held = self.hold.now;
    }

    fn update_cuts(&mut self) {
        let q = std::f64::consts::FRAC_1_SQRT_2;
        let nyquist = 0.45 * self.rate;
        self.cuts[0] =
            if self.low_cut > 20.5 { Coefs::new(FilterKind::Highpass, self.low_cut, q, 0.0, self.rate) } else { Coefs::THROUGH };
        self.cuts[1] = if self.high_cut < 19_999.0 && self.high_cut < nyquist {
            Coefs::new(FilterKind::Lowpass, self.high_cut, q, 0.0, self.rate)
        } else {
            Coefs::THROUGH
        };
    }

    /// Moves size and pre-delay on by `n` samples; true while they still move.
    fn glide(&mut self, n: usize) -> bool {
        let follow = 1.0 - (-(n as f64) / (GLIDE_SECS * self.rate)).exp();
        let (factor, predelay) = (self.target_factor(), self.target_predelay());
        let mut moving = false;
        if self.factor != factor {
            self.factor += (factor - self.factor) * follow;
            if (self.factor - factor).abs() < 1e-5 {
                self.factor = factor;
            }
            moving = true;
        }
        if self.predelay != predelay {
            self.predelay += (predelay - self.predelay) * follow;
            if (self.predelay - predelay).abs() < 0.01 {
                self.predelay = predelay;
            }
        }
        let swing = self.target_swing();
        if self.swing != swing {
            self.swing += (swing - self.swing) * follow;
            if (self.swing - swing).abs() < 1e-3 {
                self.swing = swing;
            }
        }
        moving
    }

    /// Moves the lines' swing on by `n` samples.
    fn swing_lines(&mut self, n: usize) {
        if self.swing == 0.0 {
            self.offset = [0.0; LINES];
            return;
        }
        for (i, (phase, offset)) in self.phase.iter_mut().zip(&mut self.offset).enumerate() {
            *phase = (*phase + SWING_HZ[i] * n as f64 / self.rate).fract();
            *offset = self.swing * (std::f64::consts::TAU * *phase).sin();
        }
    }

    /// Whole samples once a glide has settled, so that no read falls between samples.
    fn settle(&mut self) {
        for len in &mut self.len {
            *len = len.round();
        }
        self.predelay = self.predelay.round();
    }

    /// The wet signal for one sample of input.
    #[allow(clippy::needless_range_loop)] // the lines' arrays side by side
    pub fn tick(&mut self, a: f32, b: f32) -> (f32, f32) {
        if self.since == 0 {
            let moving = self.glide(CHUNK);
            self.swing_lines(CHUNK);
            if moving {
                self.update();
            } else if self.swing == 0.0 && (self.len.iter().any(|len| len.fract() != 0.0) || self.predelay.fract() != 0.0) {
                self.update();
                self.settle();
            }
        }
        self.since = (self.since + 1) % CHUNK;
        let open = 1.0 - self.hold.next();
        if self.hold.now != self.held {
            self.blend();
        }
        let pre = [self.pre[0].read(self.predelay), self.pre[1].read(self.predelay)];
        self.pre[0].write(a);
        self.pre[1].write(b);
        let (mut a, mut b) = (pre[0] * open, pre[1] * open);
        for k in 0..4 {
            a = self.diffuse[k].tick(a);
            b = self.diffuse[4 + k].tick(b);
        }
        // Read every line, through its loss and damping.
        let mut v = [0.0f32; LINES];
        for i in 0..LINES {
            let x = self.lines[i].read(self.len[i] + self.offset[i]);
            self.damp[i] = flush(self.gain[i] * x + self.pole[i] * self.damp[i]);
            v[i] = self.damp[i];
        }
        let left = v[0] - v[2] + v[4] - v[6];
        let right = v[1] - v[3] + v[5] - v[7];
        // The Hadamard matrix of order 8, normalised: lossless, every line feeds every one.
        let mut h = 1;
        while h < LINES {
            for i in (0..LINES).step_by(2 * h) {
                for j in i..i + h {
                    let (x, y) = (v[j], v[j + h]);
                    v[j] = x + y;
                    v[j + h] = x - y;
                }
            }
            h *= 2;
        }
        let norm = (1.0 / (LINES as f64).sqrt()) as f32;
        for (i, line) in self.lines.iter_mut().enumerate() {
            let input = if i % 2 == 0 { a } else { b };
            line.write(flush(v[i] * norm + input));
        }
        let mut out = [left * WET * 0.5, right * WET * 0.5];
        for (c, x) in out.iter_mut().enumerate() {
            for (s, coefs) in self.cuts.iter().enumerate() {
                if *coefs != Coefs::THROUGH {
                    *x = self.cut_state[s][c].tick(coefs, *x);
                }
            }
        }
        (out[0], out[1])
    }
}

pub struct Reverb {
    space: Space,
    width: Glide,
    mix: Glide,
}

impl Default for Reverb {
    fn default() -> Self {
        let value = |id: u32| default_of(PARAMS, id);
        Self {
            space: Space::new(value(SIZE), value(DECAY), value(DAMPING), value(PREDELAY), value(LOW_CUT), value(HIGH_CUT)),
            width: Glide::new(1.0),
            mix: Glide::new((value(MIX) / 100.0) as f32),
        }
    }
}

impl Fx for Reverb {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.width.prepare(rate);
        self.mix.prepare(rate);
        self.space.prepare(rate);
        self.reset();
    }

    fn tail(&self) -> f64 {
        self.space.tail()
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        if self.mix.still() && self.mix.now == 0.0 {
            return;
        }
        let n = l.len().min(r.len());
        for i in 0..n {
            let (dry_l, dry_r) = (l[i], r[i]);
            let (wl, wr) = self.space.tick(dry_l, dry_r);
            let (width, mix) = (self.width.next(), self.mix.next());
            let (mid, side) = (0.5 * (wl + wr), 0.5 * (wl - wr) * width);
            l[i] = dry_l * (1.0 - mix) + (mid + side) * mix;
            r[i] = dry_r * (1.0 - mix) + (mid - side) * mix;
        }
    }

    fn reset(&mut self) {
        self.space.reset();
        self.width.snap();
        self.mix.snap();
    }

    fn set_param(&mut self, id: u32, value: f64) {
        let space = &mut self.space;
        match id {
            SIZE => space.size = value,
            DECAY => space.decay = value.max(0.05),
            PREDELAY => space.predelay_ms = value.max(0.0),
            DAMPING => space.damping = value,
            MODULATION => space.modulation = value / 100.0,
            LOW_CUT => space.set_cuts(value, space.high_cut()),
            HIGH_CUT => space.set_cuts(space.low_cut(), value),
            WIDTH => self.width.set((value / 100.0).clamp(0.0, 1.0) as f32),
            MIX => self.mix.set((value / 100.0).clamp(0.0, 1.0) as f32),
            FREEZE => space.freeze(value >= 0.5),
            _ => return,
        }
        if matches!(id, SIZE | DECAY | PREDELAY | DAMPING) {
            self.space.update();
        }
    }
}
