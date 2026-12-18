//! An octaver: the sound with copies one and two octaves under it and one over. Analog
//! makes them as the pedals do, from where the wave crosses zero: a flip-flop that turns at
//! each upward crossing is a square at half the pitch, a second one at a quarter, each as
//! loud as the string is; the octave up is the wave folded over (its absolute value). It
//! follows one note at a time and adds no delay. Poly shifts the sound itself, so chords go
//! down whole too: grains read at half (or a quarter, or twice) the speed, each new one
//! started where it lines up best with the one fading out (synchronised overlap-add), so
//! that they do not beat against each other.

use super::svf::{Coefs, FilterKind, Svf};
use super::{Fx, Glide, ParamDesc, Unit, flush, pole};
use std::f64::consts::FRAC_1_SQRT_2;

pub const SUB_2: u32 = 0;
pub const SUB_1: u32 = 1;
pub const DRY: u32 = 2;
pub const UP_1: u32 = 3;
pub const TONE: u32 = 4;
pub const MODE: u32 = 5;

pub const MODES: &[&str] = &["Analog", "Poly"];

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(SUB_2, "sub_2", "Sub 2", 0.0, 100.0, 0.0, Unit::Percent),
    ParamDesc::new(SUB_1, "sub_1", "Sub 1", 0.0, 100.0, 70.0, Unit::Percent),
    ParamDesc::new(DRY, "dry", "Dry", 0.0, 100.0, 100.0, Unit::Percent),
    ParamDesc::new(UP_1, "up_1", "Up 1", 0.0, 100.0, 0.0, Unit::Percent),
    ParamDesc::new(TONE, "tone", "Tone", 200.0, 5000.0, 1500.0, Unit::Hz),
    ParamDesc::new(MODE, "mode", "Mode", 0.0, 1.0, 0.0, Unit::Choice(MODES)),
];

/// What the crossings are read from: the string's fundamental, under its overtones.
const TRACK_HZ: f64 = 900.0;
/// A crossing counts once the wave has been this far, of its level, the other side.
const HYSTERESIS: f32 = 0.15;

/// How long a grain lasts, how far back a new one may start to line up, and how much of what
/// comes is compared to line it up, seconds.
const GRAIN_SECS: f64 = 0.06;
const SEARCH_SECS: f64 = 0.025;
const MATCH_SECS: f64 = 0.01;

/// A pitch shifter of two grains read at `ratio` times the speed, half a grain apart.
struct Grains {
    ratio: f64,
    line: Vec<f32>,
    /// How many samples have been written.
    written: usize,
    grain: usize,
    search: usize,
    span: usize,
    /// The shortest delay a grain may start at: one read faster than it is written must not
    /// catch up with the newest sample.
    base: f64,
    /// Each grain's place in the sound (in samples written) and its age.
    taps: [(f64, usize); 2],
}

impl Grains {
    fn new(ratio: f64, rate: f64) -> Self {
        let grain = (GRAIN_SECS * rate) as usize;
        let search = (SEARCH_SECS * rate) as usize;
        let span = (MATCH_SECS * rate) as usize;
        let base = ((ratio - 1.0).max(0.0) * grain as f64).ceil() + 4.0;
        let longest = base as usize + search + grain + 8;
        Self {
            ratio,
            line: vec![0.0; longest.next_power_of_two()],
            written: 0,
            grain,
            search,
            span,
            base,
            taps: [(0.0, 0), (0.0, grain / 2)],
        }
    }

    fn clear(&mut self) {
        self.line.fill(0.0);
        self.written = 0;
        self.taps = [(0.0, 0), (0.0, self.grain / 2)];
    }

    #[inline]
    fn at(&self, pos: f64) -> f32 {
        let mask = self.line.len() - 1;
        let i = pos.floor();
        let f = (pos - i) as f32;
        let i = i as usize;
        let (a, b) = (self.line[i & mask], self.line[(i + 1) & mask]);
        a + f * (b - a)
    }

    /// Where a new grain starts: within the search, the place whose next stretch (read at the
    /// ratio) is most like what the other grain is about to read.
    fn start(&self, other: f64) -> f64 {
        let newest = self.written as f64 - 1.0;
        let latest = newest - self.base;
        let earliest = (latest - self.search as f64).max(0.0);
        // What the other grain reads next, as far as it has been written.
        let room = ((newest - other) / self.ratio).max(0.0) as usize;
        let span = self.span.min(room) / 2;
        if span < 8 || self.written < self.line.len() / 2 {
            return latest;
        }
        let (mut best, mut best_score) = (latest, f32::MIN);
        let mut q = latest;
        while q >= earliest {
            let (mut dot, mut energy) = (0.0f32, 1e-9f32);
            for k in 0..span {
                let step = 2.0 * k as f64 * self.ratio;
                let c = self.at(q + step);
                dot += c * self.at(other + step);
                energy += c * c;
            }
            let score = dot / energy.sqrt();
            if score > best_score {
                (best, best_score) = (q, score);
            }
            q -= 2.0;
        }
        best
    }

    #[inline]
    fn tick(&mut self, x: f32, on: bool) -> f32 {
        let mask = self.line.len() - 1;
        self.line[self.written & mask] = x;
        self.written += 1;
        let mut out = 0.0;
        for n in 0..2 {
            let (pos, age) = self.taps[n];
            if age >= self.grain {
                let other = self.taps[1 - n].0;
                let pos = if on { self.start(other) } else { self.written as f64 - 1.0 - self.base };
                self.taps[n] = (pos, 0);
            } else if pos > self.written as f64 - 1.0 {
                // Not yet written (only just after a clear): wait for it.
                self.taps[n].1 = age + 1;
                continue;
            }
            let (pos, age) = self.taps[n];
            let fade = (std::f64::consts::PI * age as f64 / self.grain as f64).sin().powi(2) as f32;
            out += fade * self.at(pos);
            self.taps[n] = (pos + self.ratio, age + 1);
        }
        out
    }
}

pub struct Octaver {
    rate: f64,
    values: [f64; 6],
    gains: [Glide; 4],
    track: Coefs,
    track_state: [Svf; 2],
    tone: Coefs,
    tone_state: [[Svf; 2]; 2],
    level: f32,
    level_poles: (f32, f32),
    armed: bool,
    flips: [f32; 2],
    up_dc: (f32, f32),
    dc_pole: f32,
    grains: [Grains; 3],
}

impl Default for Octaver {
    fn default() -> Self {
        let values: [f64; 6] = std::array::from_fn(|i| PARAMS[i].default);
        let mut o = Self {
            rate: 48_000.0,
            gains: std::array::from_fn(|i| Glide::new((values[i] / 100.0) as f32)),
            values,
            track: Coefs::THROUGH,
            track_state: [Svf::default(); 2],
            tone: Coefs::THROUGH,
            tone_state: [[Svf::default(); 2]; 2],
            level: 0.0,
            level_poles: (0.0, 0.0),
            armed: false,
            flips: [1.0; 2],
            up_dc: (0.0, 0.0),
            dc_pole: 0.0,
            grains: [Grains::new(0.5, 48_000.0), Grains::new(0.25, 48_000.0), Grains::new(2.0, 48_000.0)],
        };
        o.prepare(48_000.0, 0);
        o
    }
}

impl Octaver {
    fn update(&mut self) {
        self.tone = Coefs::new(FilterKind::Lowpass, self.values[TONE as usize], FRAC_1_SQRT_2, 0.0, self.rate);
    }
}

impl Fx for Octaver {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        for g in &mut self.gains {
            g.prepare(rate);
        }
        self.track = Coefs::new(FilterKind::Lowpass, TRACK_HZ, FRAC_1_SQRT_2, 0.0, rate);
        self.level_poles = (pole(0.001, rate), pole(0.03, rate));
        self.dc_pole = pole(1.0 / (std::f64::consts::TAU * 20.0), rate);
        self.grains = [Grains::new(0.5, rate), Grains::new(0.25, rate), Grains::new(2.0, rate)];
        self.update();
        self.reset();
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let poly = self.values[MODE as usize] >= 0.5;
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            let gains: [f32; 4] = std::array::from_fn(|k| self.gains[k].next());
            let [sub2, sub1, dry, up1] = gains;
            let mono = 0.5 * (*x + *y);
            let (s1, s2, u1) = if poly {
                // A voice set to nothing is not searched for.
                let [a, b, c] = &mut self.grains;
                (a.tick(mono, sub1 > 0.0), b.tick(mono, sub2 > 0.0), c.tick(mono, up1 > 0.0))
            } else {
                let a = mono.abs();
                let k = if a > self.level { self.level_poles.0 } else { self.level_poles.1 };
                self.level = flush(a + k * (self.level - a));
                let t = self.track_state[0].tick(&self.track, mono);
                let t = self.track_state[1].tick(&self.track, t);
                // A Schmitt trigger: armed under −h, it turns the flip-flops once over +h.
                let h = HYSTERESIS * self.level;
                if t < -h {
                    self.armed = true;
                } else if t > h && self.armed {
                    self.armed = false;
                    self.flips[0] = -self.flips[0];
                    if self.flips[0] > 0.0 {
                        self.flips[1] = -self.flips[1];
                    }
                }
                // The fold, its offset taken off.
                let folded = mono.abs();
                let hp = folded - self.up_dc.0 + self.dc_pole * self.up_dc.1;
                self.up_dc = (folded, flush(hp));
                (self.flips[0] * self.level, self.flips[1] * self.level, 2.0 * hp)
            };
            let s1 = self.tone_state[0][0].tick(&self.tone, s1);
            let s1 = self.tone_state[0][1].tick(&self.tone, s1);
            let s2 = self.tone_state[1][0].tick(&self.tone, s2);
            let s2 = self.tone_state[1][1].tick(&self.tone, s2);
            let wet = sub1 * s1 + sub2 * s2 + up1 * u1;
            *x = dry * *x + wet;
            *y = dry * *y + wet;
        }
    }

    fn reset(&mut self) {
        self.track_state = [Svf::default(); 2];
        self.tone_state = [[Svf::default(); 2]; 2];
        self.level = 0.0;
        self.armed = false;
        self.flips = [1.0; 2];
        self.up_dc = (0.0, 0.0);
        self.grains.iter_mut().for_each(Grains::clear);
        for g in &mut self.gains {
            g.snap();
        }
    }

    fn set_param(&mut self, id: u32, value: f64) {
        if let Some(v) = self.values.get_mut(id as usize) {
            *v = value;
        }
        match id {
            SUB_2..=UP_1 => self.gains[id as usize].set((value / 100.0).clamp(0.0, 1.0) as f32),
            TONE => self.update(),
            _ => {}
        }
    }
}
