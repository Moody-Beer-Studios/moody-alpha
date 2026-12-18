//! A plate: Dattorro's figure-of-eight tank, from "Effect Design Part 1: Reverberator and
//! Other Filters" (J. AES 45/9, 1997), after Griesinger's design. The input is band-limited
//! and smeared by four allpasses; the tank is two halves, each a modulated allpass, a delay,
//! a damping lowpass, a second allpass and a second delay, each half feeding the other, so
//! the echoes are dense from the first moment, as a plate's are. The output is the sum of
//! seven taps inside the tank for each side, as the paper gives them.
//!
//! The paper's lengths are samples at 29 761 Hz; here they are scaled to the rate and by
//! size. Freeze takes the loss and the damping out of the tank and shuts its input.

use super::reverb::{Line, default_of};
use super::svf::{Coefs, FilterKind, Svf};
use super::{Fx, Glide, ParamDesc, Unit, flush};

pub const DECAY: u32 = 0;
pub const PREDELAY: u32 = 1;
pub const SIZE: u32 = 2;
pub const DAMPING: u32 = 3;
pub const BANDWIDTH: u32 = 4;
pub const MODULATION: u32 = 5;
pub const LOW_CUT: u32 = 6;
pub const WIDTH: u32 = 7;
pub const MIX: u32 = 8;
pub const FREEZE: u32 = 9;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(DECAY, "decay", "Decay", 0.2, 20.0, 1.8, Unit::Seconds),
    ParamDesc::new(PREDELAY, "predelay", "Pre-delay", 0.0, 250.0, 10.0, Unit::Ms),
    ParamDesc::new(SIZE, "size", "Size", 0.0, 100.0, 70.0, Unit::Percent),
    ParamDesc::new(DAMPING, "damping", "Damping", 0.0, 100.0, 35.0, Unit::Percent),
    ParamDesc::new(BANDWIDTH, "bandwidth", "Bandwidth", 1000.0, 20_000.0, 12_000.0, Unit::Hz),
    ParamDesc::new(MODULATION, "modulation", "Modulation", 0.0, 100.0, 25.0, Unit::Percent),
    ParamDesc::new(LOW_CUT, "low_cut", "Low cut", 20.0, 1000.0, 150.0, Unit::Hz),
    ParamDesc::new(WIDTH, "width", "Width", 0.0, 100.0, 100.0, Unit::Percent),
    ParamDesc::new(MIX, "mix", "Mix", 0.0, 100.0, 30.0, Unit::Percent),
    ParamDesc::new(FREEZE, "freeze", "Freeze", 0.0, 1.0, 0.0, Unit::Toggle),
];

/// The paper's rate: its lengths are samples at this.
const PAPER_RATE: f64 = 29_761.0;
const INPUT_DIFFUSERS: [(f64, f32); 4] = [(142.0, 0.75), (107.0, 0.75), (379.0, 0.625), (277.0, 0.625)];
/// Each half: the modulated allpass, the first delay, the second allpass, the second delay.
const HALVES: [[f64; 4]; 2] = [[672.0, 4453.0, 1800.0, 3720.0], [908.0, 4217.0, 2656.0, 3163.0]];
const DECAY_DIFFUSION_1: f32 = 0.70;
/// The modulated allpasses swing this far each way at modulation 100 %, paper samples, and
/// this fast.
const EXCURSION: f64 = 16.0;
const SWING_HZ: [f64; 2] = [0.77, 1.03];
const MOST_PREDELAY_SECS: f64 = 0.25;
/// Size 0 to 100 % scales the tank from this to 1.
const SMALLEST: f64 = 0.4;
/// Damping 100 % is this pole in the tank's lowpass.
const MOST_DAMPING: f64 = 0.7;
/// The output taps, as (half, part, paper samples, sign): part 1 is the first delay, 2 the
/// second allpass, 3 the second delay (Dattorro, table 2).
const LEFT_TAPS: [(usize, usize, f64, f32); 7] = [
    (1, 1, 266.0, 1.0),
    (1, 1, 2974.0, 1.0),
    (1, 2, 1913.0, -1.0),
    (1, 3, 1996.0, 1.0),
    (0, 1, 1990.0, -1.0),
    (0, 2, 187.0, -1.0),
    (0, 3, 1066.0, -1.0),
];
const RIGHT_TAPS: [(usize, usize, f64, f32); 7] = [
    (0, 1, 353.0, 1.0),
    (0, 1, 3627.0, 1.0),
    (0, 2, 1228.0, -1.0),
    (0, 3, 2673.0, 1.0),
    (1, 1, 2111.0, -1.0),
    (1, 2, 335.0, -1.0),
    (1, 3, 121.0, -1.0),
];
/// The taps' sum, scaled as the paper's.
const WET: f32 = 0.6;
const GLIDE_SECS: f64 = 0.06;
const CHUNK: usize = 32;

/// An allpass around a line read at a length that may fall between samples.
struct Allpass {
    line: Line,
    gain: f32,
}

impl Allpass {
    fn new(most: usize, gain: f32) -> Self {
        Self { line: Line::new(most + 4), gain }
    }

    fn tick(&mut self, x: f32, len: f64) -> f32 {
        let delayed = self.line.read(len);
        let v = flush(x + self.gain * delayed);
        self.line.write(v);
        delayed - self.gain * v
    }
}

struct Half {
    swing: Allpass,
    first: Line,
    damp: f32,
    second: Allpass,
    last: Line,
}

pub struct Plate {
    rate: f64,
    decay: f64,
    predelay_ms: f64,
    size: f64,
    damping: f64,
    bandwidth: f64,
    modulation: f64,
    low_cut: f64,
    frozen: bool,
    hold: Glide,
    /// The paper's samples in this rate's, at the size now (gliding).
    scale: f64,
    /// The size is at rest, so the lengths are whole.
    settled: bool,
    predelay: f64,
    swing: f64,
    phase: [f64; 2],
    pre: Line,
    band: f32,
    band_state: f32,
    diffusers: Vec<Allpass>,
    halves: Vec<Half>,
    /// The loss after each delay, the tank's damping pole and the second allpass's gain.
    loss: f32,
    pole: f32,
    since: usize,
    cut: Coefs,
    cut_state: [Svf; 2],
    width: Glide,
    mix: Glide,
}

impl Default for Plate {
    fn default() -> Self {
        let value = |id: u32| default_of(PARAMS, id);
        let mut plate = Self {
            rate: 48_000.0,
            decay: value(DECAY),
            predelay_ms: value(PREDELAY),
            size: value(SIZE),
            damping: value(DAMPING),
            bandwidth: value(BANDWIDTH),
            modulation: value(MODULATION) / 100.0,
            low_cut: value(LOW_CUT),
            frozen: false,
            hold: Glide::new(0.0),
            scale: 1.0,
            settled: true,
            predelay: 0.0,
            swing: 0.0,
            phase: [0.0, 0.5],
            pre: Line::new(2),
            band: 0.0,
            band_state: 0.0,
            diffusers: Vec::new(),
            halves: Vec::new(),
            loss: 0.0,
            pole: 0.0,
            since: 0,
            cut: Coefs::THROUGH,
            cut_state: Default::default(),
            width: Glide::new(1.0),
            mix: Glide::new((value(MIX) / 100.0) as f32),
        };
        plate.prepare(48_000.0, 0);
        plate
    }
}

impl Plate {
    fn target_scale(&self) -> f64 {
        self.rate / PAPER_RATE * (SMALLEST + (1.0 - SMALLEST) * (self.size / 100.0).clamp(0.0, 1.0))
    }

    fn target_swing(&self) -> f64 {
        if self.frozen { 0.0 } else { self.modulation.clamp(0.0, 1.0) * EXCURSION * self.rate / PAPER_RATE }
    }

    /// The loss after each of the four delays of the figure eight: a round trip is two
    /// halves, each losing it twice, so 60 dB over the decay takes
    /// `loss = 10^(−3 · half / (2 · T60))`. Frozen, nothing is lost or damped.
    fn update(&mut self) {
        let half: f64 = HALVES[0].iter().sum::<f64>() * self.scale / self.rate;
        let loss = 10f64.powf(-3.0 * half / (2.0 * self.decay.max(0.05))).min(0.9999);
        let pole = MOST_DAMPING * (self.damping / 100.0).clamp(0.0, 1.0);
        let held = self.hold.now as f64;
        self.loss = (loss + (1.0 - loss) * held) as f32;
        self.pole = (pole * (1.0 - held)) as f32;
        let second = (loss + 0.15).clamp(0.25, 0.5) as f32;
        for half in &mut self.halves {
            half.second.gain = second;
        }
        self.band = (-std::f64::consts::TAU * self.bandwidth.min(0.45 * self.rate) / self.rate).exp() as f32;
    }

    fn update_cut(&mut self) {
        let q = std::f64::consts::FRAC_1_SQRT_2;
        self.cut =
            if self.low_cut > 20.5 { Coefs::new(FilterKind::Highpass, self.low_cut, q, 0.0, self.rate) } else { Coefs::THROUGH };
    }

    /// Moves size, pre-delay and the swing on by `n` samples; true while size moves.
    fn glide(&mut self, n: usize) -> bool {
        let follow = 1.0 - (-(n as f64) / (GLIDE_SECS * self.rate)).exp();
        let scale = self.target_scale();
        let moving = self.scale != scale;
        self.settled = !moving;
        if moving {
            self.scale += (scale - self.scale) * follow;
            if (self.scale - scale).abs() < 1e-6 {
                self.scale = scale;
            }
        }
        let predelay = (self.predelay_ms / 1000.0).clamp(0.0, MOST_PREDELAY_SECS) * self.rate;
        self.predelay += (predelay - self.predelay) * follow;
        if (self.predelay - predelay).abs() < 0.01 {
            self.predelay = predelay.round();
        }
        let swing = self.target_swing();
        self.swing += (swing - self.swing) * follow;
        if (self.swing - swing).abs() < 1e-3 {
            self.swing = swing;
        }
        for (phase, hz) in self.phase.iter_mut().zip(SWING_HZ) {
            *phase = (*phase + hz * n as f64 / self.rate).fract();
        }
        moving
    }

    /// A length of the paper's in this rate's samples. Once the size rests it is whole: a
    /// read between samples is a gentle lowpass, which a frozen tank would hear as loss.
    fn len(&self, paper: f64) -> f64 {
        let len = paper * self.scale;
        if self.settled { len.round() } else { len }
    }

    fn tap(&self, (half, part, at, sign): (usize, usize, f64, f32)) -> f32 {
        let h = &self.halves[half];
        let len = self.len(at).max(1.0);
        sign * match part {
            1 => h.first.read(len),
            2 => h.second.line.read(len),
            _ => h.last.read(len),
        }
    }

    fn tick(&mut self, x: f32) -> (f32, f32) {
        if self.since == 0 && (self.glide(CHUNK) || self.hold.now != 0.0 || !self.hold.still()) {
            self.update();
        }
        self.since = (self.since + 1) % CHUNK;
        let open = 1.0 - self.hold.next();
        let pre = self.pre.read(self.predelay.max(0.0));
        self.pre.write(x);
        self.band_state = flush((1.0 - self.band) * pre * open + self.band * self.band_state);
        let mut v = self.band_state;
        for (d, (len, _)) in self.diffusers.iter_mut().zip(INPUT_DIFFUSERS) {
            v = d.tick(v, (len * self.scale).round().max(1.0));
        }
        // Each half takes the other's end.
        let ends = [self.halves[1].last.read(self.len(HALVES[1][3])), self.halves[0].last.read(self.len(HALVES[0][3]))];
        for (i, end) in ends.into_iter().enumerate() {
            let lens = HALVES[i].map(|paper| self.len(paper));
            let swing = self.swing * (std::f64::consts::TAU * self.phase[i]).sin();
            let (loss, pole) = (self.loss, self.pole);
            let h = &mut self.halves[i];
            let a = h.swing.tick(v + loss * end, (lens[0] + swing).max(1.0));
            h.first.write(a);
            let b = h.first.read(lens[1]);
            h.damp = flush((1.0 - pole) * b + pole * h.damp);
            let c = h.second.tick(h.damp * loss, lens[2]);
            h.last.write(c);
        }
        let left: f32 = LEFT_TAPS.iter().map(|t| self.tap(*t)).sum();
        let right: f32 = RIGHT_TAPS.iter().map(|t| self.tap(*t)).sum();
        let mut out = [left * WET, right * WET];
        if self.cut != Coefs::THROUGH {
            for (c, x) in out.iter_mut().enumerate() {
                *x = self.cut_state[c].tick(&self.cut, *x);
            }
        }
        (out[0], out[1])
    }
}

impl Fx for Plate {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        let most = |paper: f64| (paper * rate / PAPER_RATE) as usize + (EXCURSION * rate / PAPER_RATE) as usize + 4;
        self.pre = Line::new((MOST_PREDELAY_SECS * rate) as usize + 4);
        self.diffusers = INPUT_DIFFUSERS.iter().map(|(len, gain)| Allpass::new(most(*len), *gain)).collect();
        self.halves = HALVES
            .iter()
            .map(|lens| Half {
                swing: Allpass::new(most(lens[0]), -DECAY_DIFFUSION_1),
                first: Line::new(most(lens[1])),
                damp: 0.0,
                second: Allpass::new(most(lens[2]), 0.5),
                last: Line::new(most(lens[3])),
            })
            .collect();
        self.hold.prepare(rate);
        self.width.prepare(rate);
        self.mix.prepare(rate);
        self.update_cut();
        self.reset();
    }

    fn tail(&self) -> f64 {
        self.predelay_ms / 1000.0 + self.decay * 2.4
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        if self.mix.still() && self.mix.now == 0.0 {
            return;
        }
        let n = l.len().min(r.len());
        for i in 0..n {
            let (dry_l, dry_r) = (l[i], r[i]);
            // The plate is driven in mono, as the paper's is; the taps make it wide.
            let (wl, wr) = self.tick(0.5 * (dry_l + dry_r));
            let (width, mix) = (self.width.next(), self.mix.next());
            let (mid, side) = (0.5 * (wl + wr), 0.5 * (wl - wr) * width);
            l[i] = dry_l * (1.0 - mix) + (mid + side) * mix;
            r[i] = dry_r * (1.0 - mix) + (mid - side) * mix;
        }
    }

    fn reset(&mut self) {
        self.pre.clear();
        self.diffusers.iter_mut().for_each(|d| d.line.clear());
        for h in &mut self.halves {
            h.swing.line.clear();
            h.first.clear();
            h.second.line.clear();
            h.last.clear();
            h.damp = 0.0;
        }
        self.band_state = 0.0;
        self.cut_state = Default::default();
        self.scale = self.target_scale();
        self.settled = true;
        self.predelay = ((self.predelay_ms / 1000.0).clamp(0.0, MOST_PREDELAY_SECS) * self.rate).round();
        self.swing = self.target_swing();
        self.hold.snap();
        self.since = 0;
        self.width.snap();
        self.mix.snap();
        self.update();
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            DECAY => self.decay = value.max(0.05),
            PREDELAY => self.predelay_ms = value.max(0.0),
            SIZE => self.size = value,
            DAMPING => self.damping = value,
            BANDWIDTH => self.bandwidth = value,
            MODULATION => self.modulation = value / 100.0,
            LOW_CUT => {
                self.low_cut = value;
                self.update_cut();
            }
            WIDTH => self.width.set((value / 100.0).clamp(0.0, 1.0) as f32),
            MIX => self.mix.set((value / 100.0).clamp(0.0, 1.0) as f32),
            FREEZE => {
                let on = value >= 0.5;
                if on != self.frozen {
                    self.frozen = on;
                    self.hold.set(if on { 1.0 } else { 0.0 });
                }
            }
            _ => return,
        }
        self.update();
    }
}
