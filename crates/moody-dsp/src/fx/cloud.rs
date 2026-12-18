//! A cloud: a granular space. What comes in is kept for the last few seconds; small grains
//! are taken from it at random, as far back as the spread, each its own length of window
//! and moved in pitch by a random step of the ones chosen, panned at random, and played
//! into a small room ([`Space`]) for a haze. Some of the grains go back into what is
//! kept, damped and gently clipped, so a note turns to a cloud of itself. Frozen, nothing
//! new is kept: the grains go on taking from what was there.

use super::reverb::{Space, default_of};
use super::svf::{Coefs, FilterKind, Svf};
use super::{Fx, Glide, ParamDesc, Readout, Unit, flush};
use std::f64::consts::PI;
use std::sync::Arc;

pub const GRAIN: u32 = 0;
pub const DENSITY: u32 = 1;
pub const SPREAD: u32 = 2;
pub const PITCH: u32 = 3;
pub const FEEDBACK: u32 = 4;
pub const DECAY: u32 = 5;
pub const DAMPING: u32 = 6;
pub const WIDTH: u32 = 7;
pub const MIX: u32 = 8;
pub const FREEZE: u32 = 9;

pub const PITCHES: &[&str] = &["0", "±5", "±7", "±12", "Octaves"];

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(GRAIN, "grain", "Grain", 20.0, 500.0, 120.0, Unit::Ms),
    ParamDesc::new(DENSITY, "density", "Density", 1.0, 100.0, 20.0, Unit::Hz),
    ParamDesc::new(SPREAD, "spread", "Spread", 50.0, MOST_SPREAD_SECS * 1000.0, 1500.0, Unit::Ms),
    ParamDesc::new(PITCH, "pitch", "Pitch", 0.0, 4.0, 0.0, Unit::Choice(PITCHES)),
    ParamDesc::new(FEEDBACK, "feedback", "Feedback", 0.0, 100.0, 30.0, Unit::Percent),
    ParamDesc::new(DECAY, "decay", "Decay", 0.5, 20.0, 4.0, Unit::Seconds),
    ParamDesc::new(DAMPING, "damping", "Damping", 0.0, 100.0, 40.0, Unit::Percent),
    ParamDesc::new(WIDTH, "width", "Width", 0.0, 100.0, 100.0, Unit::Percent),
    ParamDesc::new(MIX, "mix", "Mix", 0.0, 100.0, 35.0, Unit::Percent),
    ParamDesc::new(FREEZE, "freeze", "Freeze", 0.0, 1.0, 0.0, Unit::Toggle),
];

/// The readout's values: how many grains sound, then for each of up to `SHOWN` of them
/// how long ago it was taken (a share of the spread), how far it was moved (semitones)
/// and how loud its window is now.
pub const COUNT: usize = 0;
pub const GRAINS_AT: usize = 1;
pub const SHOWN: usize = 24;

/// The steps each pitch setting chooses among, semitones.
pub fn steps(pitch: usize) -> &'static [f64] {
    match pitch {
        1 => &[-5.0, 0.0, 5.0],
        2 => &[-7.0, 0.0, 7.0],
        3 => &[-12.0, 0.0, 12.0],
        4 => &[-12.0, 0.0, 12.0, 24.0],
        _ => &[0.0],
    }
}

const MOST_SPREAD_SECS: f64 = 4.0;
const MOST_GRAINS: usize = 64;
/// The most a grain reads ahead of where it began: its longest window at two octaves up.
const MOST_READ_SECS: f64 = 0.5 * 4.0;
/// The room behind the grains.
const SIZE: f64 = 80.0;
const ROOM_LOW_CUT: f64 = 80.0;
const ROOM_HIGH_CUT: f64 = 14_000.0;
/// Grains under a Hann window keep 0.61 of the sound; this gives it back.
const GRAINS_GAIN: f32 = 1.4;
const ROOM_GAIN: f32 = 0.2;
/// Feedback 100 % is this much, so that the loop never quite holds by itself.
const MOST_FEEDBACK: f64 = 0.9;
/// What the loop takes off below: a shift leaves DC where it is.
const LOOP_LOW_CUT: f64 = 30.0;
/// Damping 100 % is this pole in the loop's low-pass.
const MOST_DAMPING: f64 = 0.85;

#[derive(Clone, Copy, Default)]
struct Grain {
    on: bool,
    /// Where it reads, in samples kept since the start, and how fast.
    at: f64,
    step: f64,
    age: usize,
    len: usize,
    pan: [f32; 2],
    back: f32,
    semis: f32,
}

pub struct Cloud {
    rate: f64,
    grain_ms: f64,
    density: f64,
    spread_ms: f64,
    pitch: usize,
    feedback: f64,
    damping: f64,
    frozen: bool,
    kept: Vec<f32>,
    /// Samples kept since the start: where the next goes.
    written: u64,
    grains: [Grain; MOST_GRAINS],
    until_next: f64,
    random: u32,
    damp: f32,
    floor: Coefs,
    floor_state: Svf,
    room: Space,
    width: Glide,
    mix: Glide,
    readout: Arc<Readout>,
}

impl Default for Cloud {
    fn default() -> Self {
        let value = |id: u32| default_of(PARAMS, id);
        let mut cloud = Self {
            rate: 48_000.0,
            grain_ms: value(GRAIN),
            density: value(DENSITY),
            spread_ms: value(SPREAD),
            pitch: value(PITCH) as usize,
            feedback: value(FEEDBACK) / 100.0,
            damping: value(DAMPING),
            frozen: false,
            kept: Vec::new(),
            written: 0,
            grains: [Grain::default(); MOST_GRAINS],
            until_next: 0.0,
            random: 0x2545_f491,
            damp: 0.0,
            floor: Coefs::THROUGH,
            floor_state: Svf::default(),
            room: Space::new(SIZE, value(DECAY), value(DAMPING), 0.0, ROOM_LOW_CUT, ROOM_HIGH_CUT),
            width: Glide::new(1.0),
            mix: Glide::new((value(MIX) / 100.0) as f32),
            readout: Arc::new(Readout::new(GRAINS_AT + 3 * SHOWN, 0)),
        };
        cloud.prepare(48_000.0, 0);
        cloud
    }
}

/// A gentle clip, so that a loop that gains only flattens.
fn soft(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

impl Cloud {
    fn random(&mut self) -> f64 {
        let x = &mut self.random;
        *x ^= *x << 13;
        *x ^= *x >> 17;
        *x ^= *x << 5;
        *x as f64 / u32::MAX as f64
    }

    fn spawn(&mut self) {
        let Some(slot) = self.grains.iter().position(|g| !g.on) else { return };
        let len = (self.grain_ms / 1000.0 * self.rate).max(16.0);
        let steps = steps(self.pitch);
        let semis = steps[((self.random() * steps.len() as f64) as usize).min(steps.len() - 1)];
        let step = 2f64.powf(semis / 12.0);
        let spread = self.spread_ms / 1000.0 * self.rate;
        // Far enough back that it never reads past what is kept.
        let back = self.random() * spread + len * step.max(1.0) + 1.0;
        let side = (self.random() * 2.0 - 1.0) as f32;
        let angle = (side + 1.0) * std::f32::consts::FRAC_PI_4;
        self.grains[slot] = Grain {
            on: true,
            at: self.written as f64 - back,
            step,
            age: 0,
            len: len as usize,
            pan: [angle.cos(), angle.sin()],
            back: (back / spread.max(1.0)).min(1.0) as f32,
            semis: semis as f32,
        };
    }

    fn read(&self, at: f64) -> f32 {
        let n = self.kept.len();
        let whole = at.floor();
        let frac = (at - whole) as f32;
        let i = (whole as i64).rem_euclid(n as i64) as usize;
        let (a, b) = (self.kept[i], self.kept[(i + 1) % n]);
        a + (b - a) * frac
    }

    fn tick(&mut self, x: f32) -> (f32, f32) {
        self.until_next -= 1.0;
        if self.until_next <= 0.0 {
            self.spawn();
            // On average `density` a second, never in step.
            self.until_next += self.rate / self.density.max(0.1) * (0.5 + self.random());
        }
        let mut out = [0.0f32; 2];
        for g in 0..MOST_GRAINS {
            let grain = self.grains[g];
            if !grain.on {
                continue;
            }
            let window = (PI * grain.age as f64 / grain.len as f64).sin().powi(2) as f32;
            let v = self.read(grain.at) * window;
            out[0] += v * grain.pan[0];
            out[1] += v * grain.pan[1];
            let grain = &mut self.grains[g];
            grain.at += grain.step;
            grain.age += 1;
            grain.on = grain.age < grain.len;
        }
        // Grains overlapping by n add up by √n when they differ, as they do.
        let overlap = (self.density * self.grain_ms / 1000.0).max(1.0);
        let gain = GRAINS_GAIN / overlap.sqrt() as f32;
        let (gl, gr) = (out[0] * gain, out[1] * gain);
        if !self.frozen {
            let back = 0.5 * (gl + gr);
            let pole = (MOST_DAMPING * self.damping / 100.0) as f32;
            self.damp = flush((1.0 - pole) * back + pole * self.damp);
            let looped = self.floor_state.tick(&self.floor, self.damp) * (self.feedback * MOST_FEEDBACK) as f32;
            let n = self.kept.len();
            self.kept[(self.written % n as u64) as usize] = soft(x + looped);
            self.written += 1;
        }
        let (rl, rr) = self.room.tick(gl, gr);
        (gl + rl * ROOM_GAIN, gr + rr * ROOM_GAIN)
    }

    fn show(&self) {
        let mut shown = 0;
        for grain in self.grains.iter().filter(|g| g.on).take(SHOWN) {
            let window = (PI * grain.age as f64 / grain.len as f64).sin().powi(2) as f32;
            let at = GRAINS_AT + 3 * shown;
            self.readout.set(at, grain.back);
            self.readout.set(at + 1, grain.semis);
            self.readout.set(at + 2, window);
            shown += 1;
        }
        self.readout.set(COUNT, shown as f32);
    }
}

impl Fx for Cloud {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        self.kept = vec![0.0; ((MOST_SPREAD_SECS + MOST_READ_SECS) * rate) as usize + 4];
        self.floor = Coefs::new(FilterKind::Highpass, LOOP_LOW_CUT, std::f64::consts::FRAC_1_SQRT_2, 0.0, rate);
        self.room.prepare(rate);
        self.width.prepare(rate);
        self.mix.prepare(rate);
        self.reset();
    }

    fn tail(&self) -> f64 {
        // Each trip round the loop takes about half the spread and keeps the feedback of it.
        let feedback = (self.feedback * MOST_FEEDBACK).clamp(0.0, 0.99);
        let trips = if feedback > 0.001 { 3.0 / -feedback.log10() } else { 1.0 };
        (self.spread_ms / 1000.0 + self.grain_ms / 1000.0) * trips.min(60.0) + self.room.tail()
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        if self.mix.still() && self.mix.now == 0.0 {
            return;
        }
        let n = l.len().min(r.len());
        for i in 0..n {
            let (dry_l, dry_r) = (l[i], r[i]);
            let (wl, wr) = self.tick(0.5 * (dry_l + dry_r));
            let (width, mix) = (self.width.next(), self.mix.next());
            let (mid, side) = (0.5 * (wl + wr), 0.5 * (wl - wr) * width);
            l[i] = dry_l * (1.0 - mix) + (mid + side) * mix;
            r[i] = dry_r * (1.0 - mix) + (mid - side) * mix;
        }
        self.show();
    }

    fn reset(&mut self) {
        self.kept.fill(0.0);
        self.written = self.kept.len() as u64;
        self.grains = [Grain::default(); MOST_GRAINS];
        self.until_next = 0.0;
        self.random = 0x2545_f491;
        self.damp = 0.0;
        self.floor_state = Svf::default();
        self.room.reset();
        self.width.snap();
        self.mix.snap();
        self.readout.set(COUNT, 0.0);
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            GRAIN => self.grain_ms = value.clamp(5.0, 500.0),
            DENSITY => self.density = value.max(0.1),
            SPREAD => self.spread_ms = value.clamp(1.0, MOST_SPREAD_SECS * 1000.0),
            PITCH => self.pitch = value.round().max(0.0) as usize,
            FEEDBACK => self.feedback = (value / 100.0).clamp(0.0, 1.0),
            DECAY => {
                self.room.decay = value.max(0.05);
                self.room.update();
            }
            DAMPING => {
                self.damping = value;
                self.room.damping = value;
                self.room.update();
            }
            WIDTH => self.width.set((value / 100.0).clamp(0.0, 1.0) as f32),
            MIX => self.mix.set((value / 100.0).clamp(0.0, 1.0) as f32),
            FREEZE => self.frozen = value >= 0.5,
            _ => {}
        }
    }

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }
}
