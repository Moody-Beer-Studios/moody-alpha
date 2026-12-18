//! A tape echo: a loop of tape past a record head and three playback heads, at a third, two
//! thirds and the whole of the time. The heads chosen are summed and fed back through what the
//! tape does to a sound: it saturates (tanh, of a drive), loses its highs and a little of its
//! lows with age, and its speed wavers (wow, slow; flutter, fast), which moves every head's
//! delay by the same part of its length. The saturation is in the loop at a gain of 1 for a
//! quiet sound, so feedback over 100 % grows only until the tape holds it: the dub roar, which
//! falls back as soon as the feedback is lowered.
//!
//! Analog is a bucket-brigade line in place of the tape: darker the longer its time (its clock
//! runs slower), a faint chorus where the tape has wow, and no flutter.

use super::delay::{NOTES, hermite, mix_gains, time_ms};
use super::svf::{Coefs, FilterKind, Svf};
use super::{Fx, Glide, ParamDesc, Readout, Unit, flush};
use crate::midi::Transport;
use std::f64::consts::TAU;
use std::sync::Arc;

pub const NOTE: u32 = 0;
pub const TIME: u32 = 1;
pub const HEADS: u32 = 2;
pub const FEEDBACK: u32 = 3;
pub const WOW: u32 = 4;
pub const FLUTTER: u32 = 5;
pub const DRIVE: u32 = 6;
pub const AGE: u32 = 7;
pub const CHARACTER: u32 = 8;
pub const MIX: u32 = 9;

/// Which heads play, by their place: head 1 is at a third of the time, 2 at two thirds, 3 at
/// the whole.
pub const HEAD_SETS: &[&str] = &["1", "2", "3", "1 + 2", "1 + 3", "2 + 3", "1 + 2 + 3"];
const HEAD_MASKS: [u8; 7] = [0b001, 0b010, 0b100, 0b011, 0b101, 0b110, 0b111];
pub const CHARACTERS: &[&str] = &["Tape", "Analog"];

/// The most feedback: past 1 the loop grows until the tape's saturation holds it.
pub const MOST_FEEDBACK: f64 = 1.2;
/// The longest time, seconds, as the Delay's.
pub const MOST_SECS: f64 = 4.0;
/// Wow and flutter at 100 %: how far the speed wavers, as a part of it, and how fast.
const WOW_DEPTH: f64 = 0.004;
const WOW_HZ: f64 = 0.55;
const FLUTTER_DEPTH: f64 = 0.0006;
const FLUTTER_HZ: f64 = 6.7;
/// Analog's chorus at 100 % wow: a slow sweep of this many milliseconds, opposite on the sides.
const CHORUS_MS: f64 = 1.6;
const CHORUS_HZ: f64 = 0.45;
/// The tape's drive: the gain into its tanh, from `LEAST_DRIVE` at 0 % to 8 times it at 100 %.
/// Divided out again, so that a quiet sound goes round at its level and a loud one is held
/// under `1 / drive`: a harder hit tape holds a runaway lower.
const LEAST_DRIVE: f32 = 1.5;
/// Age: the high cut in the loop, from new to old, and the low cut that goes with it.
const NEW_HZ: f64 = 12_000.0;
const OLD_HZ: f64 = 2_200.0;
const LOW_CUT_HZ: (f64, f64) = (30.0, 140.0);
/// Analog's high cut: its clock runs slower for a longer time, so it is darker.
fn analog_hz(ms: f64) -> f64 {
    (3_400.0 * (300.0 / ms.max(1.0)).sqrt()).clamp(1_400.0, 9_000.0)
}
/// A change of time glides as the Delay's: a critically damped spring.
const GLIDE_SECS: f64 = 0.05;
const FASTEST: f64 = 0.5;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(NOTE, "note", "Note", 0.0, 12.0, 9.0, Unit::Choice(NOTES)),
    ParamDesc::new(TIME, "time", "Time", 1.0, MOST_SECS * 1000.0, 500.0, Unit::Ms),
    ParamDesc::new(HEADS, "heads", "Heads", 0.0, 6.0, 4.0, Unit::Choice(HEAD_SETS)),
    ParamDesc::new(FEEDBACK, "feedback", "Feedback", 0.0, MOST_FEEDBACK * 100.0, 45.0, Unit::Percent),
    ParamDesc::new(WOW, "wow", "Wow", 0.0, 100.0, 25.0, Unit::Percent),
    ParamDesc::new(FLUTTER, "flutter", "Flutter", 0.0, 100.0, 20.0, Unit::Percent),
    ParamDesc::new(DRIVE, "drive", "Drive", 0.0, 100.0, 30.0, Unit::Percent),
    ParamDesc::new(AGE, "age", "Age", 0.0, 100.0, 40.0, Unit::Percent),
    ParamDesc::new(CHARACTER, "character", "Character", 0.0, 1.0, 0.0, Unit::Choice(CHARACTERS)),
    ParamDesc::new(MIX, "mix", "Mix", 0.0, 100.0, 35.0, Unit::Percent),
];

/// The readout's value: the time it is set to now, milliseconds (the note's at the tempo).
pub const TIME_MS: usize = 0;

/// The heads a place in `HEAD_SETS` plays: for each of the three, whether it plays.
pub fn heads(set: f64) -> [bool; 3] {
    let mask = HEAD_MASKS[(set.round().max(0.0) as usize).min(HEAD_MASKS.len() - 1)];
    [mask & 1 != 0, mask & 2 != 0, mask & 4 != 0]
}

/// The echoes of one click through `heads` at a `feedback`, without the tape's losses: when
/// each comes, in thirds of the time, and how loud, to `steps` thirds. What the picture draws.
pub fn echoes(heads: [bool; 3], feedback: f64, steps: usize) -> Vec<(usize, f64)> {
    let n = heads.iter().filter(|h| **h).count().max(1) as f64;
    let mut written = vec![0.0; steps + 1];
    written[0] = 1.0;
    let mut out = Vec::new();
    for k in 1..=steps {
        let heard: f64 = (0..3).filter(|&h| heads[h] && k > h).map(|h| written[k - h - 1]).sum::<f64>() / n;
        // The tape holds what grows past full scale.
        let heard = heard.clamp(-1.0, 1.0);
        written[k] = feedback * heard;
        if heard.abs() > 1e-4 {
            out.push((k, heard));
        }
    }
    out
}

pub struct TapeEcho {
    rate: f64,
    note: f64,
    ms: f64,
    bpm: f64,
    heads: [bool; 3],
    wow: f64,
    flutter: f64,
    drive: f32,
    age: f64,
    analog: bool,
    lines: [Vec<f32>; 2],
    at: usize,
    /// The time now, where it is going and how fast it moves, frames.
    now: f64,
    target: f64,
    speed: f64,
    spring: f64,
    /// Where the wow, the flutter and the chorus are in their turns, 0 to 1, and a slow drift
    /// that keeps the wow from being a plain sine.
    phases: [f64; 3],
    drift: f64,
    drift_to: f64,
    noise: u32,
    feedback: Glide,
    dry: Glide,
    wet: Glide,
    high: Coefs,
    low: Coefs,
    filters: [Svf; 4],
    readout: Arc<Readout>,
}

impl Default for TapeEcho {
    fn default() -> Self {
        let value = |id: u32| PARAMS[id as usize].default;
        let (dry, wet) = mix_gains(value(MIX) / 100.0);
        let mut e = Self {
            rate: 48_000.0,
            note: value(NOTE),
            ms: value(TIME),
            bpm: 120.0,
            heads: heads(value(HEADS)),
            wow: value(WOW) / 100.0,
            flutter: value(FLUTTER) / 100.0,
            drive: drive_gain(value(DRIVE)),
            age: value(AGE) / 100.0,
            analog: value(CHARACTER) > 0.5,
            lines: [Vec::new(), Vec::new()],
            at: 0,
            now: 0.0,
            target: 0.0,
            speed: 0.0,
            spring: 0.0,
            phases: [0.0, 0.25, 0.0],
            drift: 0.0,
            drift_to: 0.0,
            noise: 0x2545_f491,
            feedback: Glide::new((value(FEEDBACK) / 100.0) as f32),
            dry: Glide::new(dry),
            wet: Glide::new(wet),
            high: Coefs::THROUGH,
            low: Coefs::THROUGH,
            filters: [Svf::default(); 4],
            readout: Arc::new(Readout::new(1, 0)),
        };
        e.prepare(48_000.0, 0);
        e
    }
}

fn drive_gain(drive: f64) -> f32 {
    LEAST_DRIVE * 8f32.powf((drive / 100.0).clamp(0.0, 1.0) as f32)
}

impl TapeEcho {
    fn update(&mut self) {
        let ms = time_ms(self.note, self.ms, self.bpm);
        self.readout.set(TIME_MS, ms as f32);
        self.target = ms / 1000.0 * self.rate;
        let q = std::f64::consts::FRAC_1_SQRT_2;
        let aged = NEW_HZ * (OLD_HZ / NEW_HZ).powf(self.age);
        let high = if self.analog { aged.min(analog_hz(ms)) } else { aged };
        self.high = Coefs::new(FilterKind::Lowpass, high, q, 0.0, self.rate);
        let low = LOW_CUT_HZ.0 + (LOW_CUT_HZ.1 - LOW_CUT_HZ.0) * self.age;
        self.low = Coefs::new(FilterKind::Highpass, low, q, 0.0, self.rate);
    }

    /// How far the tape's speed is off now, as a part of it (tape), or the chorus's sweep in
    /// frames on the left (analog; the right has it the other way).
    fn waver(&mut self) -> f64 {
        let step = |phase: &mut f64, hz: f64, rate: f64| {
            *phase = (*phase + hz / rate).fract();
            (TAU * *phase).sin()
        };
        if self.analog {
            return self.wow * CHORUS_MS / 1000.0 * self.rate * step(&mut self.phases[2], CHORUS_HZ, self.rate);
        }
        // The drift wanders to a new place about every second.
        if self.phases[0] < WOW_HZ / self.rate {
            self.noise ^= self.noise << 13;
            self.noise ^= self.noise >> 17;
            self.noise ^= self.noise << 5;
            self.drift_to = self.noise as f64 / u32::MAX as f64 - 0.5;
        }
        self.drift += (self.drift_to - self.drift) * (1.0 / self.rate);
        let wow = step(&mut self.phases[0], WOW_HZ, self.rate) + self.drift;
        let flutter = step(&mut self.phases[1], FLUTTER_HZ, self.rate);
        self.wow * WOW_DEPTH * wow + self.flutter * FLUTTER_DEPTH * flutter
    }
}

impl Fx for TapeEcho {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        // The longest a head reads, with the wow on top.
        let len = (MOST_SECS * (1.0 + 2.0 * WOW_DEPTH) * rate) as usize + 16;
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
        let playing = self.heads.iter().filter(|h| **h).count().max(1) as f32;
        let drive = self.drive;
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
            let waver = self.waver();
            let (mut a, mut b) = (0.0f32, 0.0f32);
            for (h, on) in self.heads.into_iter().enumerate() {
                if !on {
                    continue;
                }
                let base = self.now * (h + 1) as f64 / 3.0;
                let (dl, dr) =
                    if self.analog { (base + waver, base - waver) } else { (base * (1.0 + waver), base * (1.0 + waver)) };
                a += hermite(&self.lines[0], self.at, dl);
                b += hermite(&self.lines[1], self.at, dr);
            }
            a /= playing;
            b /= playing;
            let (dry, wet, fb) = (self.dry.next(), self.wet.next(), self.feedback.next());
            let (ka, kb) = (self.filters[0].tick(&self.high, a), self.filters[1].tick(&self.high, b));
            let (ka, kb) = (self.filters[2].tick(&self.low, ka), self.filters[3].tick(&self.low, kb));
            // What is recorded: the sound and the heads fed back, through the tape.
            let tape = |v: f32| (drive * v).tanh() / drive;
            self.at = (self.at + 1) % len;
            self.lines[0][self.at] = flush(tape(*x + fb * ka));
            self.lines[1][self.at] = flush(tape(*y + fb * kb));
            // What is heard is what goes round: the tape's losses are on every pass, the first too.
            *x = dry * *x + wet * ka;
            *y = dry * *y + wet * kb;
        }
    }

    fn tail(&self) -> f64 {
        let fb = self.feedback.now as f64;
        let secs = time_ms(self.note, self.ms, self.bpm) / 1000.0;
        if fb >= 0.98 {
            return 60.0;
        }
        // Repeats of the whole time until they are 60 dB down, and one more.
        let repeats = if fb > 0.0 { (0.001f64.ln() / fb.ln()).ceil() + 1.0 } else { 1.0 };
        (secs * (repeats + 1.0)).min(60.0)
    }

    fn reset(&mut self) {
        for line in &mut self.lines {
            line.fill(0.0);
        }
        self.filters = [Svf::default(); 4];
        self.now = self.target;
        self.speed = 0.0;
        self.phases = [0.0, 0.25, 0.0];
        (self.drift, self.drift_to) = (0.0, 0.0);
        self.feedback.snap();
        self.dry.snap();
        self.wet.snap();
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            NOTE => self.note = value,
            TIME => self.ms = value,
            HEADS => self.heads = heads(value),
            FEEDBACK => self.feedback.set((value / 100.0).clamp(0.0, MOST_FEEDBACK) as f32),
            WOW => self.wow = (value / 100.0).clamp(0.0, 1.0),
            FLUTTER => self.flutter = (value / 100.0).clamp(0.0, 1.0),
            DRIVE => self.drive = drive_gain(value),
            AGE => self.age = (value / 100.0).clamp(0.0, 1.0),
            CHARACTER => self.analog = value > 0.5,
            MIX => {
                let (dry, wet) = mix_gains(value / 100.0);
                self.dry.set(dry);
                self.wet.set(wet);
            }
            _ => return,
        }
        self.update();
    }

    fn transport(&mut self, transport: &Transport) {
        if transport.bpm != self.bpm && transport.bpm > 0.0 {
            self.bpm = transport.bpm;
            if self.note.round() > 0.0 {
                self.update();
            }
        }
    }

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }
}
