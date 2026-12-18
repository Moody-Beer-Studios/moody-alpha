//! A granular delay: repeats made of small grains. Each grain is taken from about the time
//! back, scattered around it, some moved in pitch and some played backwards, and what they
//! make goes round again, so an echo turns to a glitter of itself while it keeps its rhythm.
//! The Cloud's grains on the beat and without its room.
//!
//! A grain is centred on the time: its middle sounds as long after the sound as the time
//! (and its scatter), whatever its pitch or way, and grains start every quarter of a grain
//! under a Hann window, so with no scatter, pitch or reverse the windows add to two, halved,
//! and it is a plain delay.

use super::cloud::{PITCHES, steps};
use super::delay::{MOST_SECS, NOTES, mix_gains, time_ms};
use super::svf::{Coefs, FilterKind, Svf};
use super::{Fx, Glide, ParamDesc, Readout, Unit, flush};
use crate::midi::Transport;
use std::f64::consts::PI;
use std::sync::Arc;

pub const NOTE: u32 = 0;
pub const TIME: u32 = 1;
pub const GRAIN: u32 = 2;
pub const SCATTER: u32 = 3;
pub const PITCH: u32 = 4;
pub const REVERSE: u32 = 5;
pub const FEEDBACK: u32 = 6;
pub const MIX: u32 = 7;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(NOTE, "note", "Note", 0.0, 12.0, 7.0, Unit::Choice(NOTES)),
    ParamDesc::new(TIME, "time", "Time", 20.0, MOST_TIME_SECS * 1000.0, 375.0, Unit::Ms),
    ParamDesc::new(GRAIN, "grain", "Grain", 10.0, 250.0, 60.0, Unit::Ms),
    ParamDesc::new(SCATTER, "scatter", "Scatter", 0.0, MOST_SCATTER_SECS * 1000.0, 90.0, Unit::Ms),
    ParamDesc::new(PITCH, "pitch", "Pitch", 0.0, 4.0, 3.0, Unit::Choice(PITCHES)),
    ParamDesc::new(REVERSE, "reverse", "Reverse", 0.0, 100.0, 25.0, Unit::Percent),
    ParamDesc::new(FEEDBACK, "feedback", "Feedback", 0.0, 95.0, 50.0, Unit::Percent),
    ParamDesc::new(MIX, "mix", "Mix", 0.0, 100.0, 35.0, Unit::Percent),
];

/// The readout's values: the time now (milliseconds), how many grains sound, then for each
/// of up to `SHOWN` of them how long ago its middle was played (milliseconds), how far it
/// was moved (semitones), how loud its window is now, and 1 for one played backwards.
pub const TIME_MS: usize = 0;
pub const COUNT: usize = 1;
pub const GRAINS_AT: usize = 2;
pub const PER_GRAIN: usize = 4;
pub const SHOWN: usize = 16;

/// The longest time; the line holds it, the scatter and a grain read two octaves up.
pub const MOST_TIME_SECS: f64 = MOST_SECS / 2.0;
pub const MOST_SCATTER_SECS: f64 = 0.5;
const MOST_GRAIN_SECS: f64 = 0.25;
/// A grain starts every quarter of a grain, so four sound at once, and their windows add
/// to two.
const MOST_GRAINS: usize = 8;
const OVERLAP: f64 = 4.0;
const GRAINS_GAIN: f32 = 0.5;
/// What the loop takes off below: a shift leaves DC where it is.
const LOOP_LOW_CUT: f64 = 30.0;

/// The time it is set to, milliseconds (the note's at the tempo), held to what the line holds.
pub fn time_of(note: f64, ms: f64, bpm: f64) -> f64 {
    time_ms(note, ms, bpm).clamp(20.0, MOST_TIME_SECS * 1000.0)
}

#[derive(Clone, Copy, Default)]
struct Grain {
    on: bool,
    /// Where it reads, in frames written since the start, and how fast (below 0, backwards).
    at: f64,
    step: f64,
    age: usize,
    len: usize,
    /// How long ago its middle was played, frames.
    back: f64,
    semis: f32,
}

/// A gentle clip on what goes round, so that a loop that gains only flattens; what comes in
/// is kept as it is.
fn soft(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

pub struct GranularDelay {
    rate: f64,
    note: f64,
    ms: f64,
    bpm: f64,
    grain_ms: f64,
    scatter_ms: f64,
    pitch: usize,
    reverse: f64,
    lines: [Vec<f32>; 2],
    /// Frames written since the start: where the next goes.
    written: u64,
    grains: [Grain; MOST_GRAINS],
    until_next: f64,
    random: u32,
    floor: Coefs,
    floors: [Svf; 2],
    feedback: Glide,
    dry: Glide,
    wet: Glide,
    readout: Arc<Readout>,
}

impl Default for GranularDelay {
    fn default() -> Self {
        let value = |id: u32| PARAMS[id as usize].default;
        let (dry, wet) = mix_gains(value(MIX) / 100.0);
        let mut d = Self {
            rate: 48_000.0,
            note: value(NOTE),
            ms: value(TIME),
            bpm: 120.0,
            grain_ms: value(GRAIN),
            scatter_ms: value(SCATTER),
            pitch: value(PITCH) as usize,
            reverse: value(REVERSE) / 100.0,
            lines: [Vec::new(), Vec::new()],
            written: 0,
            grains: [Grain::default(); MOST_GRAINS],
            until_next: 0.0,
            random: 0x2545_f491,
            floor: Coefs::THROUGH,
            floors: [Svf::default(); 2],
            feedback: Glide::new((value(FEEDBACK) / 100.0) as f32),
            dry: Glide::new(dry),
            wet: Glide::new(wet),
            readout: Arc::new(Readout::new(GRAINS_AT + PER_GRAIN * SHOWN, 0)),
        };
        d.prepare(48_000.0, 0);
        d
    }
}

impl GranularDelay {
    fn random(&mut self) -> f64 {
        let x = &mut self.random;
        *x ^= *x << 13;
        *x ^= *x >> 17;
        *x ^= *x << 5;
        *x as f64 / u32::MAX as f64
    }

    fn time(&self) -> f64 {
        time_of(self.note, self.ms, self.bpm) / 1000.0 * self.rate
    }

    /// A grain's length in frames, a whole number of starts apart so the windows add up.
    fn grain_len(&self) -> f64 {
        let frames = self.grain_ms.clamp(10.0, MOST_GRAIN_SECS * 1000.0) / 1000.0 * self.rate;
        ((frames / OVERLAP).round() * OVERLAP).max(16.0)
    }

    fn spawn(&mut self) {
        let Some(slot) = self.grains.iter().position(|g| !g.on) else { return };
        let len = self.grain_len();
        let steps = steps(self.pitch);
        let semis =
            if steps.len() > 1 { steps[((self.random() * steps.len() as f64) as usize).min(steps.len() - 1)] } else { 0.0 };
        let mut step = 2f64.powf(semis / 12.0);
        if self.reverse > 0.0 && self.random() < self.reverse {
            step = -step;
        }
        let scatter = self.scatter_ms / 1000.0 * self.rate;
        let jitter = if scatter > 0.0 { (self.random() * 2.0 - 1.0) * scatter } else { 0.0 };
        // Its middle is played the time (and its scatter) after it was heard; never read
        // what is not written yet.
        let back = (self.time() + jitter).max(0.5 * len * (step.abs() + 1.0) + 2.0);
        let now = self.written as f64;
        let middle = now + 0.5 * len - back;
        self.grains[slot] =
            Grain { on: true, at: middle - 0.5 * len * step, step, age: 0, len: len as usize, back, semis: semis as f32 };
    }

    fn read(line: &[f32], at: f64) -> f32 {
        let n = line.len();
        let whole = at.floor();
        let frac = (at - whole) as f32;
        let i = (whole as i64).rem_euclid(n as i64) as usize;
        let (a, b) = (line[i], line[(i + 1) % n]);
        a + (b - a) * frac
    }

    fn show(&self) {
        let mut shown = 0;
        for grain in self.grains.iter().filter(|g| g.on).take(SHOWN) {
            let window = (PI * grain.age as f64 / grain.len as f64).sin().powi(2) as f32;
            let at = GRAINS_AT + PER_GRAIN * shown;
            self.readout.set(at, (grain.back / self.rate * 1000.0) as f32);
            self.readout.set(at + 1, grain.semis);
            self.readout.set(at + 2, window);
            self.readout.set(at + 3, if grain.step < 0.0 { 1.0 } else { 0.0 });
            shown += 1;
        }
        self.readout.set(COUNT, shown as f32);
    }
}

impl Fx for GranularDelay {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        let len = ((MOST_TIME_SECS + MOST_SCATTER_SECS + 3.0 * MOST_GRAIN_SECS) * rate) as usize + 8;
        for line in &mut self.lines {
            line.clear();
            line.resize(len, 0.0);
        }
        self.floor = Coefs::new(FilterKind::Highpass, LOOP_LOW_CUT, std::f64::consts::FRAC_1_SQRT_2, 0.0, rate);
        self.feedback.prepare(rate);
        self.dry.prepare(rate);
        self.wet.prepare(rate);
        self.reset();
        self.readout.set(TIME_MS, time_of(self.note, self.ms, self.bpm) as f32);
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = self.lines[0].len();
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            self.until_next -= 1.0;
            if self.until_next <= 0.0 {
                self.spawn();
                self.until_next += self.grain_len() / OVERLAP;
            }
            let mut out = [0.0f32; 2];
            for g in 0..MOST_GRAINS {
                let grain = self.grains[g];
                if !grain.on {
                    continue;
                }
                let window = (PI * grain.age as f64 / grain.len as f64).sin().powi(2) as f32;
                out[0] += Self::read(&self.lines[0], grain.at) * window;
                out[1] += Self::read(&self.lines[1], grain.at) * window;
                let grain = &mut self.grains[g];
                grain.at += grain.step;
                grain.age += 1;
                grain.on = grain.age < grain.len;
            }
            let out = [out[0] * GRAINS_GAIN, out[1] * GRAINS_GAIN];
            let (dry, wet, fb) = (self.dry.next(), self.wet.next(), self.feedback.next());
            let at = (self.written % n as u64) as usize;
            let back_l = self.floors[0].tick(&self.floor, out[0]);
            let back_r = self.floors[1].tick(&self.floor, out[1]);
            self.lines[0][at] = flush(*x + soft(fb * back_l));
            self.lines[1][at] = flush(*y + soft(fb * back_r));
            self.written += 1;
            *x = dry * *x + wet * out[0];
            *y = dry * *y + wet * out[1];
        }
        self.show();
    }

    fn tail(&self) -> f64 {
        let fb = (self.feedback.now as f64).clamp(0.0, 0.95);
        let secs = time_of(self.note, self.ms, self.bpm) / 1000.0 + self.scatter_ms / 1000.0;
        let repeats = if fb > 0.0 { (0.001f64.ln() / fb.ln()).ceil() + 1.0 } else { 1.0 };
        (secs * (repeats + 1.0)).min(60.0)
    }

    fn reset(&mut self) {
        for line in &mut self.lines {
            line.fill(0.0);
        }
        self.written = self.lines[0].len() as u64;
        self.grains = [Grain::default(); MOST_GRAINS];
        self.until_next = 0.0;
        self.random = 0x2545_f491;
        self.floors = [Svf::default(); 2];
        self.feedback.snap();
        self.dry.snap();
        self.wet.snap();
        self.readout.set(COUNT, 0.0);
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            NOTE => self.note = value,
            TIME => self.ms = value,
            GRAIN => self.grain_ms = value,
            SCATTER => self.scatter_ms = value.clamp(0.0, MOST_SCATTER_SECS * 1000.0),
            PITCH => self.pitch = value.round().max(0.0) as usize,
            REVERSE => self.reverse = (value / 100.0).clamp(0.0, 1.0),
            FEEDBACK => self.feedback.set((value / 100.0).clamp(0.0, 0.95) as f32),
            MIX => {
                let (dry, wet) = mix_gains(value / 100.0);
                self.dry.set(dry);
                self.wet.set(wet);
            }
            _ => return,
        }
        self.readout.set(TIME_MS, time_of(self.note, self.ms, self.bpm) as f32);
    }

    fn transport(&mut self, transport: &Transport) {
        if transport.bpm != self.bpm && transport.bpm > 0.0 {
            self.bpm = transport.bpm;
            self.readout.set(TIME_MS, time_of(self.note, self.ms, self.bpm) as f32);
        }
    }

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }
}
