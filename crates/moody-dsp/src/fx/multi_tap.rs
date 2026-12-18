//! A multi-tap delay: a rhythm of echoes, up to sixteen taps on a grid of steps, each with
//! its own level and side. The pattern is drawn and edited in the picture; each step's level
//! and side are parameters (automated as any other) but not rows. Feedback brings the whole
//! pattern round again: what goes into the line comes back a pattern later, through the cuts,
//! and the taps read it with the rest.

use super::delay::{hermite, mix_gains};
use super::svf::{Coefs, FilterKind, Svf};
use super::{Fx, Glide, ParamDesc, Unit, flush};
use crate::midi::Transport;
use std::f64::consts::TAU;

pub const GRID: u32 = 0;
pub const STEPS: u32 = 1;
pub const FEEDBACK: u32 = 2;
pub const SPREAD: u32 = 3;
pub const TONE: u32 = 4;
pub const SWING: u32 = 5;
pub const LOW_CUT: u32 = 6;
pub const HIGH_CUT: u32 = 7;
pub const MIX: u32 = 8;
/// Step `n`'s level (0 is no tap there) is `LEVEL_1 + n - 1`, its side `SIDE_1 + n - 1`.
pub const LEVEL_1: u32 = 9;
pub const SIDE_1: u32 = 25;
pub const MOST_TAPS: usize = 16;

pub const GRIDS: &[&str] = &["1/32", "1/16 T", "1/16", "1/8 T", "1/8"];
/// Each grid's step in quarter notes, by its place in `GRIDS`.
const GRID_QUARTERS: [f64; 5] = [0.125, 1.0 / 6.0, 0.25, 1.0 / 3.0, 0.5];
pub const STEP_COUNTS: &[&str] = &["8", "12", "16"];
pub const SIDES: &[&str] = &["Middle", "Left", "Right"];
pub const MIDDLE: f64 = 0.0;
pub const LEFT: f64 = 1.0;
pub const RIGHT: f64 = 2.0;
/// A new tap's level, percent.
pub const NEW_LEVEL: f64 = 70.0;
pub const LOW_CUT_OFF_HZ: f64 = 20.0;
pub const HIGH_CUT_OFF_HZ: f64 = 20_000.0;
/// The line holds a pattern and the swing of its last step, at the slowest tempo it keeps.
const LINE_SECS: f64 = 8.0;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(GRID, "grid", "Grid", 0.0, 4.0, 2.0, Unit::Choice(GRIDS)),
    ParamDesc::new(STEPS, "steps", "Steps", 0.0, 2.0, 2.0, Unit::Choice(STEP_COUNTS)),
    ParamDesc::new(FEEDBACK, "feedback", "Feedback", 0.0, 95.0, 30.0, Unit::Percent),
    ParamDesc::new(SPREAD, "spread", "Spread", 0.0, 100.0, 80.0, Unit::Percent),
    ParamDesc::new(TONE, "tone", "Tone", -100.0, 100.0, -30.0, Unit::Percent),
    ParamDesc::new(SWING, "swing", "Swing", 0.0, 100.0, 0.0, Unit::Percent),
    ParamDesc::new(LOW_CUT, "low_cut", "Low cut", LOW_CUT_OFF_HZ, 2000.0, 100.0, Unit::Hz),
    ParamDesc::new(HIGH_CUT, "high_cut", "High cut", 1000.0, HIGH_CUT_OFF_HZ, 7000.0, Unit::Hz),
    ParamDesc::new(MIX, "mix", "Mix", 0.0, 100.0, 35.0, Unit::Percent),
    ParamDesc::new(9, "step_1", "Step 1", 0.0, 100.0, 90.0, Unit::Percent).in_picture(),
    ParamDesc::new(10, "step_2", "Step 2", 0.0, 100.0, 0.0, Unit::Percent).in_picture(),
    ParamDesc::new(11, "step_3", "Step 3", 0.0, 100.0, 0.0, Unit::Percent).in_picture(),
    ParamDesc::new(12, "step_4", "Step 4", 0.0, 100.0, 60.0, Unit::Percent).in_picture(),
    ParamDesc::new(13, "step_5", "Step 5", 0.0, 100.0, 0.0, Unit::Percent).in_picture(),
    ParamDesc::new(14, "step_6", "Step 6", 0.0, 100.0, 0.0, Unit::Percent).in_picture(),
    ParamDesc::new(15, "step_7", "Step 7", 0.0, 100.0, 70.0, Unit::Percent).in_picture(),
    ParamDesc::new(16, "step_8", "Step 8", 0.0, 100.0, 0.0, Unit::Percent).in_picture(),
    ParamDesc::new(17, "step_9", "Step 9", 0.0, 100.0, 45.0, Unit::Percent).in_picture(),
    ParamDesc::new(18, "step_10", "Step 10", 0.0, 100.0, 0.0, Unit::Percent).in_picture(),
    ParamDesc::new(19, "step_11", "Step 11", 0.0, 100.0, 50.0, Unit::Percent).in_picture(),
    ParamDesc::new(20, "step_12", "Step 12", 0.0, 100.0, 30.0, Unit::Percent).in_picture(),
    ParamDesc::new(21, "step_13", "Step 13", 0.0, 100.0, 0.0, Unit::Percent).in_picture(),
    ParamDesc::new(22, "step_14", "Step 14", 0.0, 100.0, 0.0, Unit::Percent).in_picture(),
    ParamDesc::new(23, "step_15", "Step 15", 0.0, 100.0, 55.0, Unit::Percent).in_picture(),
    ParamDesc::new(24, "step_16", "Step 16", 0.0, 100.0, 0.0, Unit::Percent).in_picture(),
    ParamDesc::new(25, "side_1", "Side 1", 0.0, 2.0, 0.0, Unit::Choice(SIDES)).in_picture(),
    ParamDesc::new(26, "side_2", "Side 2", 0.0, 2.0, 0.0, Unit::Choice(SIDES)).in_picture(),
    ParamDesc::new(27, "side_3", "Side 3", 0.0, 2.0, 0.0, Unit::Choice(SIDES)).in_picture(),
    ParamDesc::new(28, "side_4", "Side 4", 0.0, 2.0, 1.0, Unit::Choice(SIDES)).in_picture(),
    ParamDesc::new(29, "side_5", "Side 5", 0.0, 2.0, 0.0, Unit::Choice(SIDES)).in_picture(),
    ParamDesc::new(30, "side_6", "Side 6", 0.0, 2.0, 0.0, Unit::Choice(SIDES)).in_picture(),
    ParamDesc::new(31, "side_7", "Side 7", 0.0, 2.0, 2.0, Unit::Choice(SIDES)).in_picture(),
    ParamDesc::new(32, "side_8", "Side 8", 0.0, 2.0, 0.0, Unit::Choice(SIDES)).in_picture(),
    ParamDesc::new(33, "side_9", "Side 9", 0.0, 2.0, 0.0, Unit::Choice(SIDES)).in_picture(),
    ParamDesc::new(34, "side_10", "Side 10", 0.0, 2.0, 0.0, Unit::Choice(SIDES)).in_picture(),
    ParamDesc::new(35, "side_11", "Side 11", 0.0, 2.0, 1.0, Unit::Choice(SIDES)).in_picture(),
    ParamDesc::new(36, "side_12", "Side 12", 0.0, 2.0, 2.0, Unit::Choice(SIDES)).in_picture(),
    ParamDesc::new(37, "side_13", "Side 13", 0.0, 2.0, 0.0, Unit::Choice(SIDES)).in_picture(),
    ParamDesc::new(38, "side_14", "Side 14", 0.0, 2.0, 0.0, Unit::Choice(SIDES)).in_picture(),
    ParamDesc::new(39, "side_15", "Side 15", 0.0, 2.0, 1.0, Unit::Choice(SIDES)).in_picture(),
    ParamDesc::new(40, "side_16", "Side 16", 0.0, 2.0, 0.0, Unit::Choice(SIDES)).in_picture(),
];

/// How many steps the `STEPS` value gives.
pub fn step_count(value: f64) -> usize {
    [8, 12, 16][(value.round().max(0.0) as usize).min(2)]
}

/// One step of the `GRID` value, in quarter notes.
pub fn grid_quarters(grid: f64) -> f64 {
    GRID_QUARTERS[(grid.round().max(0.0) as usize).min(GRID_QUARTERS.len() - 1)]
}

/// One step of the grid at a tempo, milliseconds.
pub fn step_ms(grid: f64, bpm: f64) -> f64 {
    grid_quarters(grid) * 60_000.0 / bpm.max(1.0)
}

/// Where step `n` (from 1) sounds, in steps: an off-beat step later by up to half a step.
pub fn tap_steps(n: usize, swing: f64) -> f64 {
    n as f64 + if n % 2 == 1 { 0.5 * swing.clamp(0.0, 1.0) } else { 0.0 }
}

/// What tone does to step `n` of `steps`: from 0 at the first to `tone` (−1 to 1) at the last.
pub fn tone_at(tone: f64, n: usize, steps: usize) -> f64 {
    tone * (n.saturating_sub(1)) as f64 / (steps.max(2) - 1) as f64
}

/// A one-pole filter's coefficient for a corner at `hz`.
fn pole(hz: f64, rate: f64) -> f32 {
    (1.0 - (-TAU * hz / rate).exp()) as f32
}

#[derive(Clone, Copy, Default)]
struct Tap {
    /// Its level, and what it gives each side.
    gain: [f32; 2],
    side: u8,
    /// A one-pole's coefficient: darker below 0, brighter (what is left over a low pass) above.
    k: f32,
    bright: bool,
    state: [f32; 2],
}

pub struct MultiTap {
    rate: f64,
    bpm: f64,
    grid: f64,
    steps: usize,
    spread: f64,
    tone: f64,
    swing: f64,
    levels: [f64; MOST_TAPS],
    sides: [f64; MOST_TAPS],
    low_hz: f64,
    high_hz: f64,
    lines: [Vec<f32>; 2],
    at: usize,
    /// A step's length now in frames, gliding to `target` as the Delay's time does.
    now: f64,
    target: f64,
    speed: f64,
    spring: f64,
    taps: [Tap; MOST_TAPS],
    feedback: Glide,
    dry: Glide,
    wet: Glide,
    low: Coefs,
    high: Coefs,
    /// The cuts on what goes round, then on what is heard.
    filters: [Svf; 8],
}

impl Default for MultiTap {
    fn default() -> Self {
        let value = |id: u32| PARAMS[id as usize].default;
        let (dry, wet) = mix_gains(value(MIX) / 100.0);
        let mut d = Self {
            rate: 48_000.0,
            bpm: 120.0,
            grid: value(GRID),
            steps: step_count(value(STEPS)),
            spread: value(SPREAD) / 100.0,
            tone: value(TONE) / 100.0,
            swing: value(SWING) / 100.0,
            levels: std::array::from_fn(|n| value(LEVEL_1 + n as u32) / 100.0),
            sides: std::array::from_fn(|n| value(SIDE_1 + n as u32)),
            low_hz: value(LOW_CUT),
            high_hz: value(HIGH_CUT),
            lines: [Vec::new(), Vec::new()],
            at: 0,
            now: 0.0,
            target: 0.0,
            speed: 0.0,
            spring: 0.0,
            taps: [Tap::default(); MOST_TAPS],
            feedback: Glide::new((value(FEEDBACK) / 100.0) as f32),
            dry: Glide::new(dry),
            wet: Glide::new(wet),
            low: Coefs::THROUGH,
            high: Coefs::THROUGH,
            filters: [Svf::default(); 8],
        };
        d.prepare(48_000.0, 0);
        d
    }
}

const GLIDE_SECS: f64 = 0.05;
const FASTEST: f64 = 0.05;

impl MultiTap {
    fn update(&mut self) {
        let len = self.lines[0].len() as f64;
        let most = (len - 8.0) / (MOST_TAPS as f64 + 1.0);
        self.target = (step_ms(self.grid, self.bpm) / 1000.0 * self.rate).min(most);
        for (n, tap) in self.taps.iter_mut().enumerate() {
            let level = if n < self.steps { self.levels[n] as f32 } else { 0.0 };
            let side = self.sides[n].round().clamp(0.0, 2.0) as u8;
            let other = (1.0 - self.spread) as f32;
            tap.gain = match side {
                1 => [level, level * other],
                2 => [level * other, level],
                _ => [level, level],
            };
            tap.side = side;
            let tone = tone_at(self.tone, n + 1, self.steps);
            tap.bright = tone > 0.0;
            tap.k = if tone < 0.0 {
                // Darker: a low pass from 20 kHz down to 800 Hz at the last step of −100 %.
                pole(20_000.0 * 0.04f64.powf(-tone), self.rate).min(1.0)
            } else {
                // Brighter: a low pass from 20 Hz to 2 kHz, taken away.
                pole(20.0 * 100f64.powf(tone), self.rate)
            };
            if tone == 0.0 {
                (tap.k, tap.bright) = (1.0, false);
            }
        }
        let q = std::f64::consts::FRAC_1_SQRT_2;
        self.low = if self.low_hz > LOW_CUT_OFF_HZ + 0.5 {
            Coefs::new(FilterKind::Highpass, self.low_hz, q, 0.0, self.rate)
        } else {
            Coefs::THROUGH
        };
        self.high = if self.high_hz < HIGH_CUT_OFF_HZ - 0.5 {
            Coefs::new(FilterKind::Lowpass, self.high_hz, q, 0.0, self.rate)
        } else {
            Coefs::THROUGH
        };
    }

    fn cut(&mut self, first: usize, a: f32, b: f32) -> (f32, f32) {
        let (mut a, mut b) = (a, b);
        if self.low != Coefs::THROUGH {
            a = self.filters[first].tick(&self.low, a);
            b = self.filters[first + 1].tick(&self.low, b);
        }
        if self.high != Coefs::THROUGH {
            a = self.filters[first + 2].tick(&self.high, a);
            b = self.filters[first + 3].tick(&self.high, b);
        }
        (a, b)
    }
}

impl Fx for MultiTap {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        let len = (LINE_SECS * rate) as usize + 8;
        for line in &mut self.lines {
            line.clear();
            line.resize(len, 0.0);
        }
        self.at = 0;
        self.spring = 1.0 / (GLIDE_SECS * rate);
        self.feedback.prepare(rate);
        self.dry.prepare(rate);
        self.wet.prepare(rate);
        self.update();
        self.now = self.target;
        self.speed = 0.0;
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let len = self.lines[0].len();
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            if self.speed != 0.0 || self.now != self.target {
                let w = self.spring;
                self.speed += w * w * (self.target - self.now) - 2.0 * w * self.speed;
                self.speed = self.speed.clamp(-FASTEST, FASTEST);
                self.now += self.speed;
                if (self.target - self.now).abs() < 1e-6 && self.speed.abs() < 1e-9 {
                    (self.now, self.speed) = (self.target, 0.0);
                }
            }
            let (dry, wet, fb) = (self.dry.next(), self.wet.next(), self.feedback.next());
            let (mut ol, mut or) = (0.0f32, 0.0f32);
            for n in 0..self.steps {
                let tap = &mut self.taps[n];
                if tap.gain == [0.0, 0.0] {
                    continue;
                }
                let back = (tap_steps(n + 1, self.swing) * self.now).max(2.0);
                let mut a = hermite(&self.lines[0], self.at, back);
                let mut b = hermite(&self.lines[1], self.at, back);
                if tap.side != 0 {
                    // A tap to a side is the sound in the middle, put there.
                    (a, b) = (0.5 * (a + b), 0.5 * (a + b));
                }
                if tap.k < 1.0 {
                    tap.state[0] += tap.k * (a - tap.state[0]);
                    tap.state[1] += tap.k * (b - tap.state[1]);
                    (a, b) = if tap.bright { (a - tap.state[0], b - tap.state[1]) } else { (tap.state[0], tap.state[1]) };
                }
                ol += tap.gain[0] * a;
                or += tap.gain[1] * b;
            }
            let (ol, or) = self.cut(4, ol, or);
            // The whole pattern round again: what went in, a pattern ago.
            let pattern = (self.steps as f64 * self.now).max(2.0);
            let ka = hermite(&self.lines[0], self.at, pattern);
            let kb = hermite(&self.lines[1], self.at, pattern);
            let (ka, kb) = self.cut(0, ka, kb);
            self.at = (self.at + 1) % len;
            self.lines[0][self.at] = flush(*x + fb * ka);
            self.lines[1][self.at] = flush(*y + fb * kb);
            *x = dry * *x + wet * ol;
            *y = dry * *y + wet * or;
        }
    }

    fn tail(&self) -> f64 {
        let fb = (self.feedback.now as f64).clamp(0.0, 0.95);
        let pattern = self.steps as f64 * step_ms(self.grid, self.bpm) / 1000.0;
        let rounds = if fb > 0.0 { (0.001f64.ln() / fb.ln()).ceil() } else { 0.0 };
        (pattern * (rounds + 1.5)).min(60.0)
    }

    fn reset(&mut self) {
        for line in &mut self.lines {
            line.fill(0.0);
        }
        for tap in &mut self.taps {
            tap.state = [0.0; 2];
        }
        self.filters = [Svf::default(); 8];
        self.now = self.target;
        self.speed = 0.0;
        self.feedback.snap();
        self.dry.snap();
        self.wet.snap();
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            GRID => self.grid = value,
            STEPS => self.steps = step_count(value),
            FEEDBACK => self.feedback.set((value / 100.0).clamp(0.0, 0.95) as f32),
            SPREAD => self.spread = (value / 100.0).clamp(0.0, 1.0),
            TONE => self.tone = (value / 100.0).clamp(-1.0, 1.0),
            SWING => self.swing = (value / 100.0).clamp(0.0, 1.0),
            LOW_CUT => self.low_hz = value,
            HIGH_CUT => self.high_hz = value,
            MIX => {
                let (dry, wet) = mix_gains(value / 100.0);
                self.dry.set(dry);
                self.wet.set(wet);
            }
            id if (LEVEL_1..LEVEL_1 + MOST_TAPS as u32).contains(&id) => {
                self.levels[(id - LEVEL_1) as usize] = (value / 100.0).clamp(0.0, 1.0)
            }
            id if (SIDE_1..SIDE_1 + MOST_TAPS as u32).contains(&id) => self.sides[(id - SIDE_1) as usize] = value,
            _ => return,
        }
        self.update();
    }

    fn transport(&mut self, transport: &Transport) {
        if transport.bpm != self.bpm && transport.bpm > 0.0 {
            self.bpm = transport.bpm;
            self.update();
        }
    }
}
