//! A spring reverb: the amp's tank, after Välimäki, Parker and Abel ("Parametric spring
//! reverberation effect", J. AES 58/7, 2010). A wave sent down a spring disperses: its
//! highs travel slower than its lows, so each trip back is a chirp, the drip a tank is
//! known by. Each spring is a loop of a cascade of stretched first-order allpasses (the
//! dispersion, below the spring's top), a low-pass at that top, a line for the trip and a
//! loss for the decay. One to three springs, each its own length, each to its own side.

use super::reverb::{Line, default_of};
use super::svf::{Coefs, FilterKind, Svf};
use super::{Fx, Glide, ParamDesc, Unit, flush};

pub const DECAY: u32 = 0;
pub const SPRINGS: u32 = 1;
pub const TENSION: u32 = 2;
pub const DRIP: u32 = 3;
pub const LOW_CUT: u32 = 4;
pub const HIGH_CUT: u32 = 5;
pub const MIX: u32 = 6;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(DECAY, "decay", "Decay", 0.5, 6.0, 2.5, Unit::Seconds),
    ParamDesc::new(SPRINGS, "springs", "Springs", 0.0, 2.0, 2.0, Unit::Choice(&["1", "2", "3"])),
    ParamDesc::new(TENSION, "tension", "Tension", 0.0, 100.0, 50.0, Unit::Percent),
    ParamDesc::new(DRIP, "drip", "Drip", 0.0, 100.0, 50.0, Unit::Percent),
    ParamDesc::new(LOW_CUT, "low_cut", "Low cut", 20.0, 1000.0, 150.0, Unit::Hz),
    ParamDesc::new(HIGH_CUT, "high_cut", "High cut", 1000.0, 20_000.0, 8000.0, Unit::Hz),
    ParamDesc::new(MIX, "mix", "Mix", 0.0, 100.0, 30.0, Unit::Percent),
];

/// The top of what a spring carries, Hz: the dispersion is below it, the low-pass at it.
pub const TOP_HZ: f64 = 4500.0;
/// Allpasses in a spring's cascade.
const SECTIONS: usize = 80;
/// Drip 0 to 100 % is the allpasses' coefficient from this to that.
const LEAST_DRIP: f64 = 0.3;
const MOST_DRIP: f64 = 0.7;
/// A trip down the spring and back at tension 0 and 100 %, seconds (before dispersion).
const SLACK_SECS: f64 = 0.07;
const TAUT_SECS: f64 = 0.02;
/// Each spring's length against the first, its drip against the drip set, and where it
/// sounds (left, right).
const LENGTHS: [f64; 3] = [1.0, 1.19, 1.43];
const DRIPS: [f64; 3] = [0.0, 0.04, -0.04];
/// The rate the stretch is figured at, so the picture can be drawn without one.
const PAPER_RATE: f64 = 48_000.0;
/// What a spring's loop takes off below, Hz: a shift of DC would ring on for ever.
const LOOP_LOW_CUT: f64 = 40.0;
const WET: f32 = 0.7;

/// Where the springs sound, by how many there are: each spring's gain to the left and
/// to the right.
fn pans(springs: usize) -> [[f32; 2]; 3] {
    match springs {
        1 => [[0.7, 0.7], [0.0; 2], [0.0; 2]],
        2 => [[0.9, 0.3], [0.3, 0.9], [0.0; 2]],
        _ => [[0.8, 0.2], [0.2, 0.8], [0.5, 0.5]],
    }
}

/// How many samples apart each allpass section's taps are: its dispersion repeats every
/// `rate / stretch` Hz, so the first image falls at the top.
fn stretch(rate: f64) -> usize {
    (rate / (2.0 * TOP_HZ)).round().max(1.0) as usize
}

fn coefficient(drip: f64, spring: usize) -> f64 {
    (LEAST_DRIP + (MOST_DRIP - LEAST_DRIP) * (drip / 100.0).clamp(0.0, 1.0) + DRIPS[spring]).clamp(0.05, 0.9)
}

fn trip_secs(tension: f64, spring: usize) -> f64 {
    (SLACK_SECS + (TAUT_SECS - SLACK_SECS) * (tension / 100.0).clamp(0.0, 1.0)) * LENGTHS[spring]
}

/// The cascade's delay at `hz`, seconds: each stretched first-order section of coefficient
/// `a` delays by `K (1 − a²) / (1 + 2a cos(Kω) + a²)` samples.
fn dispersion_secs(a: f64, hz: f64, rate: f64) -> f64 {
    let k = stretch(rate) as f64;
    let w = std::f64::consts::TAU * hz / rate;
    SECTIONS as f64 * k * (1.0 - a * a) / (1.0 + 2.0 * a * (k * w).cos() + a * a) / rate
}

/// When the `n`th repeat of a click reaches the listener at `hz`, seconds, on the first
/// spring: for the picture.
pub fn arrival(tension: f64, drip: f64, hz: f64, n: usize) -> f64 {
    n as f64 * (trip_secs(tension, 0) + dispersion_secs(coefficient(drip, 0), hz.min(TOP_HZ), PAPER_RATE))
}

/// How loud the `n`th repeat is, dB.
pub fn repeat_db(decay: f64, tension: f64, drip: f64, n: usize) -> f64 {
    -60.0 * arrival(tension, drip, TOP_HZ / 4.0, n) / decay.max(0.05)
}

struct Spring {
    /// Each section's last `stretch` samples in and out.
    ins: Vec<f32>,
    outs: Vec<f32>,
    a: f32,
    top: Svf,
    floor: Svf,
    line: Line,
    trip: f64,
    loss: f32,
    last: f32,
}

pub struct SpringReverb {
    rate: f64,
    decay: f64,
    springs: usize,
    tension: f64,
    drip: f64,
    low_cut: f64,
    high_cut: f64,
    k: usize,
    at: usize,
    tank: Vec<Spring>,
    top: Coefs,
    floor: Coefs,
    cuts: [Coefs; 2],
    cut_state: [[Svf; 2]; 2],
    mix: Glide,
}

impl Default for SpringReverb {
    fn default() -> Self {
        let value = |id: u32| default_of(PARAMS, id);
        let mut fx = Self {
            rate: 48_000.0,
            decay: value(DECAY),
            springs: value(SPRINGS) as usize + 1,
            tension: value(TENSION),
            drip: value(DRIP),
            low_cut: value(LOW_CUT),
            high_cut: value(HIGH_CUT),
            k: 1,
            at: 0,
            tank: Vec::new(),
            top: Coefs::THROUGH,
            floor: Coefs::THROUGH,
            cuts: [Coefs::THROUGH; 2],
            cut_state: Default::default(),
            mix: Glide::new((value(MIX) / 100.0) as f32),
        };
        fx.prepare(48_000.0, 0);
        fx
    }
}

impl SpringReverb {
    /// Each spring's coefficient, trip and loss: 60 dB over the decay, a round trip
    /// taking the trip and the cascade's delay at a quarter of the top.
    fn update(&mut self) {
        for (s, spring) in self.tank.iter_mut().enumerate() {
            let a = coefficient(self.drip, s);
            spring.a = a as f32;
            spring.trip = (trip_secs(self.tension, s) * self.rate).max(1.0);
            let round = trip_secs(self.tension, s) + dispersion_secs(a, TOP_HZ / 4.0, self.rate);
            spring.loss = 10f64.powf(-3.0 * round / self.decay.max(0.05)) as f32;
        }
    }

    fn update_cuts(&mut self) {
        let q = std::f64::consts::FRAC_1_SQRT_2;
        let rate = self.rate;
        self.cuts = [
            if self.low_cut > 20.5 { Coefs::new(FilterKind::Highpass, self.low_cut, q, 0.0, rate) } else { Coefs::THROUGH },
            if self.high_cut < 19_999.5 {
                Coefs::new(FilterKind::Lowpass, self.high_cut.min(0.45 * rate), q, 0.0, rate)
            } else {
                Coefs::THROUGH
            },
        ];
    }

    fn tick(&mut self, x: f32) -> [f32; 2] {
        let (k, at) = (self.k, self.at);
        let pans = pans(self.springs);
        let mut out = [0.0f32; 2];
        for (spring, pan) in self.tank.iter_mut().zip(pans).take(self.springs) {
            let mut v = x + spring.loss * spring.last;
            // y[n] = a·x[n] + x[n−K] − a·y[n−K], section by section.
            let a = spring.a;
            for s in 0..SECTIONS {
                // Each section's ring of `k`: what sits at `at` went in `k` samples ago.
                let base = s * k;
                let (old_in, old_out) = (spring.ins[base + at], spring.outs[base + at]);
                let y = flush(a * v + old_in - a * old_out);
                spring.ins[base + at] = v;
                spring.outs[base + at] = y;
                v = y;
            }
            v = spring.top.tick(&self.top, v);
            v = spring.floor.tick(&self.floor, v);
            spring.line.write(v);
            let back = spring.line.read(spring.trip);
            spring.last = back;
            out[0] += back * pan[0];
            out[1] += back * pan[1];
        }
        self.at = (at + 1) % k;
        for (c, coefs) in self.cuts.iter().enumerate() {
            if *coefs != Coefs::THROUGH {
                for (side, v) in out.iter_mut().enumerate() {
                    *v = self.cut_state[c][side].tick(coefs, *v);
                }
            }
        }
        [out[0] * WET, out[1] * WET]
    }
}

impl Fx for SpringReverb {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        self.k = stretch(rate);
        let ring = SECTIONS * self.k;
        self.tank = (0..3)
            .map(|s| Spring {
                ins: vec![0.0; ring],
                outs: vec![0.0; ring],
                a: 0.0,
                top: Svf::default(),
                floor: Svf::default(),
                line: Line::new((SLACK_SECS * LENGTHS[s] * rate) as usize + 4),
                trip: 1.0,
                loss: 0.0,
                last: 0.0,
            })
            .collect();
        self.top = Coefs::new(FilterKind::Lowpass, TOP_HZ, std::f64::consts::FRAC_1_SQRT_2, 0.0, rate);
        self.floor = Coefs::new(FilterKind::Highpass, LOOP_LOW_CUT, std::f64::consts::FRAC_1_SQRT_2, 0.0, rate);
        self.mix.prepare(rate);
        self.update();
        self.update_cuts();
        self.reset();
    }

    fn tail(&self) -> f64 {
        self.decay + 0.2
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        if self.mix.still() && self.mix.now == 0.0 {
            return;
        }
        let n = l.len().min(r.len());
        for i in 0..n {
            let (dry_l, dry_r) = (l[i], r[i]);
            // A tank has one input.
            let [wl, wr] = self.tick(0.5 * (dry_l + dry_r));
            let mix = self.mix.next();
            l[i] = dry_l * (1.0 - mix) + wl * mix;
            r[i] = dry_r * (1.0 - mix) + wr * mix;
        }
    }

    fn reset(&mut self) {
        for spring in &mut self.tank {
            spring.ins.fill(0.0);
            spring.outs.fill(0.0);
            spring.top = Svf::default();
            spring.floor = Svf::default();
            spring.line.clear();
            spring.last = 0.0;
        }
        self.at = 0;
        self.cut_state = Default::default();
        self.mix.snap();
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            DECAY => self.decay = value,
            SPRINGS => self.springs = (value.round().clamp(0.0, 2.0) as usize) + 1,
            TENSION => self.tension = value,
            DRIP => self.drip = value,
            LOW_CUT => self.low_cut = value,
            HIGH_CUT => self.high_cut = value,
            MIX => self.mix.set((value / 100.0).clamp(0.0, 1.0) as f32),
            _ => return,
        }
        match id {
            DECAY | TENSION | DRIP => self.update(),
            LOW_CUT | HIGH_CUT => self.update_cuts(),
            _ => {}
        }
    }
}
