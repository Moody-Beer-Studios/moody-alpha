//! A delay: a line per side read between its samples (cubic Hermite), with a low cut and a
//! high cut inside the repeats, so that each comes back thinner or darker than the last. Its
//! time is a note value at the tempo where it plays, or milliseconds; a change of time
//! glides like tape rather than jumping, which would click. Ping-pong feeds the sum into
//! the left line and crosses the repeats, so that they take turns from left to right.
//!
//! Three rows that are off by default, so a saved project sounds as it did: Right gives the
//! right line its own time (in ping-pong, the bounce back); Duck lowers the repeats while
//! something is played and lets them up in the gaps; Diffuse mixes short allpasses into
//! the loop, so each pass comes back more blurred than the last.

use super::svf::{Coefs, FilterKind, Svf};
use super::{Fx, Glide, ParamDesc, Readout, Unit, flush, level_db, pole};
use crate::db_to_gain;
use crate::midi::Transport;
use std::sync::Arc;

pub const NOTE: u32 = 0;
pub const TIME: u32 = 1;
pub const FEEDBACK: u32 = 2;
pub const MIX: u32 = 3;
pub const MODE: u32 = 4;
pub const LOW_CUT: u32 = 5;
pub const HIGH_CUT: u32 = 6;
pub const RIGHT: u32 = 7;
pub const DUCK: u32 = 8;
pub const DIFFUSE: u32 = 9;

pub const NOTES: &[&str] =
    &["Off", "1/32", "1/16 T", "1/16", "1/16 D", "1/8 T", "1/8", "1/8 D", "1/4 T", "1/4", "1/4 D", "1/2", "1/1"];
/// Each note's length in quarter notes, by its place in `NOTES` (0 for Off).
pub(crate) const QUARTERS: [f64; 13] = [0.0, 0.125, 1.0 / 6.0, 0.25, 0.375, 1.0 / 3.0, 0.5, 0.75, 2.0 / 3.0, 1.0, 1.5, 2.0, 4.0];
pub const MODES: &[&str] = &["Stereo", "Ping-pong", "Mono"];
/// The right side's time: the left's, or a note of its own (the places of `NOTES`).
pub const RIGHTS: &[&str] =
    &["Same", "1/32", "1/16 T", "1/16", "1/16 D", "1/8 T", "1/8", "1/8 D", "1/4 T", "1/4", "1/4 D", "1/2", "1/1"];

/// Ducking: the repeats go down by up to `DUCK_MOST_DB` (at 100 %) as what is played rises
/// from `DUCK_FROM_DB` to `DUCK_FULL_DB`, within `DUCK_DOWN_SECS`, and come back up over
/// `DUCK_UP_SECS` (most of the way in 250 ms) once it is quiet. The level is the peak, held by a follower that falls
/// over `DUCK_HOLD_SECS`, so the gaps between the words of a phrase do not let them up.
pub const DUCK_MOST_DB: f64 = 24.0;
const DUCK_FROM_DB: f32 = -50.0;
const DUCK_FULL_DB: f32 = -20.0;
const DUCK_DOWN_SECS: f64 = 0.01;
const DUCK_UP_SECS: f64 = 0.08;
const DUCK_HOLD_SECS: f64 = 0.05;
/// Diffuse: three allpasses a side in the loop, their gain from 0 (at 0 %) to
/// `DIFFUSE_MOST_GAIN`, which smears without ringing. Each side has its own lengths,
/// milliseconds. Whatever its gain, an allpass keeps the energy and the centre of what it
/// gives lies its length late, so what goes round is read that much earlier: a diffused
/// repeat keeps its level and its place, and at 0 % the loop is what it was.
const DIFFUSE_MS: [[f64; 3]; 2] = [[1.31, 3.73, 6.11], [1.57, 4.19, 6.83]];
const DIFFUSE_MOST_GAIN: f32 = 0.6;

/// The filters inside the repeats are off at these ends.
pub const LOW_CUT_OFF_HZ: f64 = 20.0;
pub const HIGH_CUT_OFF_HZ: f64 = 20_000.0;
/// The longest time, seconds: a whole note at 60 bpm.
pub const MOST_SECS: f64 = 4.0;
/// How a change of time arrives: as a critically damped spring of this time constant, so
/// that the speed of the tape starts and ends smoothly, and never faster than `FASTEST`
/// frames a frame (a pitch of the repeats at most this much off, up or down).
const GLIDE_SECS: f64 = 0.05;
const FASTEST: f64 = 0.5;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(NOTE, "note", "Note", 0.0, 12.0, 7.0, Unit::Choice(NOTES)),
    ParamDesc::new(TIME, "time", "Time", 1.0, MOST_SECS * 1000.0, 375.0, Unit::Ms),
    ParamDesc::new(FEEDBACK, "feedback", "Feedback", 0.0, 95.0, 35.0, Unit::Percent),
    ParamDesc::new(MIX, "mix", "Mix", 0.0, 100.0, 25.0, Unit::Percent),
    ParamDesc::new(MODE, "mode", "Mode", 0.0, 2.0, 0.0, Unit::Choice(MODES)),
    ParamDesc::new(LOW_CUT, "low_cut", "Low cut", LOW_CUT_OFF_HZ, 2000.0, LOW_CUT_OFF_HZ, Unit::Hz),
    ParamDesc::new(HIGH_CUT, "high_cut", "High cut", 1000.0, HIGH_CUT_OFF_HZ, 6000.0, Unit::Hz),
    ParamDesc::new(RIGHT, "right", "Right", 0.0, 12.0, 0.0, Unit::Choice(RIGHTS)),
    ParamDesc::new(DUCK, "duck", "Duck", 0.0, 100.0, 0.0, Unit::Percent),
    ParamDesc::new(DIFFUSE, "diffuse", "Diffuse", 0.0, 100.0, 0.0, Unit::Percent),
];

/// The readout's values: the times it is set to now, milliseconds (the notes' at the
/// tempo), left and right, and how far the repeats are ducked now, dB (0 or less).
pub const TIME_MS: usize = 0;
pub const RIGHT_MS: usize = 1;
pub const DUCKED_DB: usize = 2;

/// The right side's time, milliseconds: the left's (`left_ms`) when `right` is Same.
pub fn right_ms(right: f64, left_ms: f64, bpm: f64) -> f64 {
    if right.round() > 0.0 { time_ms(right, left_ms, bpm) } else { left_ms }
}

/// Where a duck's gain goes for a level of what is played, dB, and a duck of 0 to 1.
pub fn duck_db(level_db: f32, duck: f64) -> f32 {
    let k = ((level_db - DUCK_FROM_DB) / (DUCK_FULL_DB - DUCK_FROM_DB)).clamp(0.0, 1.0);
    -(DUCK_MOST_DB * duck.clamp(0.0, 1.0)) as f32 * k
}

/// An allpass of a fixed length, for Diffuse.
#[derive(Default)]
struct Allpass {
    line: Vec<f32>,
    at: usize,
}

impl Allpass {
    fn prepare(&mut self, len: usize) {
        self.line.clear();
        self.line.resize(len.max(1), 0.0);
        self.at = 0;
    }

    fn tick(&mut self, x: f32, g: f32) -> f32 {
        let d = self.line[self.at];
        let u = flush(x + g * d);
        self.line[self.at] = u;
        self.at = (self.at + 1) % self.line.len();
        d - g * u
    }
}

/// The time of `note` (a place in `NOTES`) at `bpm`, or `ms` when the note is Off, in
/// milliseconds and held to what the line holds.
pub fn time_ms(note: f64, ms: f64, bpm: f64) -> f64 {
    let quarters = QUARTERS[(note.round().max(0.0) as usize).min(QUARTERS.len() - 1)];
    let ms = if quarters > 0.0 { quarters * 60_000.0 / bpm.max(1.0) } else { ms };
    ms.clamp(1.0, MOST_SECS * 1000.0)
}

/// How much of the dry sound and of the repeats a mix gives: the dry stays whole up to
/// 50 %, so that a little delay on a track adds repeats without taking from the sound; at
/// 100 % it is repeats only, for a send.
pub fn mix_gains(mix: f64) -> (f32, f32) {
    let mix = mix.clamp(0.0, 1.0);
    ((2.0 * (1.0 - mix)).min(1.0) as f32, (2.0 * mix).min(1.0) as f32)
}

pub struct Delay {
    rate: f64,
    note: f64,
    ms: f64,
    bpm: f64,
    mode: usize,
    low_hz: f64,
    high_hz: f64,
    right: f64,
    duck: f64,
    lines: [Vec<f32>; 2],
    at: usize,
    /// Each line's delay now, where it is going and how fast it moves, frames.
    now: [f64; 2],
    target: [f64; 2],
    speed: [f64; 2],
    /// The spring's angular frequency, a frame.
    spring: f64,
    feedback: Glide,
    dry: Glide,
    wet: Glide,
    low: Coefs,
    high: Coefs,
    filters: [Svf; 4],
    /// The peak of what is played, held, and the gain the repeats are ducked by now.
    peak: f32,
    ducked: f32,
    hold: f32,
    down: f32,
    up: f32,
    diffuse: Glide,
    /// How long each side's allpasses are in all, frames.
    lag: [f64; 2],
    diffusers: [[Allpass; 3]; 2],
    readout: Arc<Readout>,
}

impl Default for Delay {
    fn default() -> Self {
        let value = |id: u32| PARAMS[id as usize].default;
        let (dry, wet) = mix_gains(value(MIX) / 100.0);
        let mut d = Self {
            rate: 48_000.0,
            note: value(NOTE),
            ms: value(TIME),
            bpm: 120.0,
            mode: 0,
            low_hz: value(LOW_CUT),
            high_hz: value(HIGH_CUT),
            right: value(RIGHT),
            duck: value(DUCK) / 100.0,
            lines: [Vec::new(), Vec::new()],
            at: 0,
            now: [0.0; 2],
            target: [0.0; 2],
            speed: [0.0; 2],
            spring: 0.0,
            feedback: Glide::new((value(FEEDBACK) / 100.0) as f32),
            dry: Glide::new(dry),
            wet: Glide::new(wet),
            low: Coefs::THROUGH,
            high: Coefs::THROUGH,
            filters: [Svf::default(); 4],
            peak: 0.0,
            ducked: 1.0,
            hold: 0.0,
            down: 0.0,
            up: 0.0,
            diffuse: Glide::new((value(DIFFUSE) / 100.0) as f32),
            lag: [0.0; 2],
            diffusers: Default::default(),
            readout: Arc::new(Readout::new(3, 0)),
        };
        d.prepare(48_000.0, 0);
        d
    }
}

impl Delay {
    fn update(&mut self) {
        let ms = time_ms(self.note, self.ms, self.bpm);
        let right = right_ms(self.right, ms, self.bpm);
        self.readout.set(TIME_MS, ms as f32);
        self.readout.set(RIGHT_MS, right as f32);
        self.target = [ms / 1000.0 * self.rate, right / 1000.0 * self.rate];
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

    /// Line `c` as it was `delay` frames before the sample about to be written, between
    /// samples.
    fn read(&self, c: usize, delay: f64) -> f32 {
        hermite(&self.lines[c], self.at, delay)
    }
}

/// A line whose newest sample is at `at`, as it was `delay` frames before the sample about to
/// be written, between samples (cubic Hermite); held to what the line holds.
pub(crate) fn hermite(line: &[f32], at: usize, delay: f64) -> f32 {
    let len = line.len();
    let back = delay.clamp(2.0, (len - 4) as f64);
    let whole = back.floor() as usize;
    let t = (back - whole as f64) as f32;
    // Four samples around the point, newest first: `whole - 1` back to `whole + 2`.
    let y = |k: usize| line[(at + 1 + len - k) % len];
    let (y0, y1, y2, y3) = (y(whole - 1), y(whole), y(whole + 1), y(whole + 2));
    // Hermite between y1 and y2, going back in time with t.
    let c1 = 0.5 * (y2 - y0);
    let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
    ((c3 * t + c2) * t + c1) * t + y1
}

impl Fx for Delay {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        let len = (MOST_SECS * rate) as usize + 8;
        for line in &mut self.lines {
            line.clear();
            line.resize(len, 0.0);
        }
        self.at = 0;
        self.spring = 1.0 / (GLIDE_SECS * rate);
        self.feedback.prepare(rate);
        self.dry.prepare(rate);
        self.wet.prepare(rate);
        self.diffuse.prepare(rate);
        (self.hold, self.down, self.up) = (pole(DUCK_HOLD_SECS, rate), pole(DUCK_DOWN_SECS, rate), pole(DUCK_UP_SECS, rate));
        for ((side, lens), lag) in self.diffusers.iter_mut().zip(DIFFUSE_MS).zip(&mut self.lag) {
            *lag = 0.0;
            for (ap, ms) in side.iter_mut().zip(lens) {
                ap.prepare((ms / 1000.0 * rate).round() as usize);
                *lag += ap.line.len() as f64;
            }
        }
        self.update();
        self.now = self.target;
        self.speed = [0.0; 2];
        (self.peak, self.ducked) = (0.0, 1.0);
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let len = self.lines[0].len();
        let filtered = (self.low != Coefs::THROUGH, self.high != Coefs::THROUGH);
        let ducking = self.duck > 0.0 || self.ducked < 1.0;
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            for c in 0..2 {
                if self.speed[c] != 0.0 || self.now[c] != self.target[c] {
                    let w = self.spring;
                    self.speed[c] += w * w * (self.target[c] - self.now[c]) - 2.0 * w * self.speed[c];
                    self.speed[c] = self.speed[c].clamp(-FASTEST, FASTEST);
                    self.now[c] += self.speed[c];
                    if (self.target[c] - self.now[c]).abs() < 1e-6 && self.speed[c].abs() < 1e-9 {
                        (self.now[c], self.speed[c]) = (self.target[c], 0.0);
                    }
                }
            }
            let a = self.read(0, self.now[0]);
            let b = if self.mode == 2 { a } else { self.read(1, self.now[1]) };
            let (dry, mut wet, fb) = (self.dry.next(), self.wet.next(), self.feedback.next());
            if ducking {
                let peak = x.abs().max(y.abs());
                self.peak = if peak > self.peak { peak } else { self.peak * self.hold };
                let to = db_to_gain(duck_db(level_db(self.peak), self.duck) as f64);
                let k = if to < self.ducked { self.down } else { self.up };
                self.ducked = to + k * (self.ducked - to);
                wet *= self.ducked;
            }
            // What goes round is read earlier by as long as the allpasses hold it (less
            // when the time itself is shorter: then the loop is that much longer).
            let mut ka = self.read(0, (self.now[0] - self.lag[0]).max(2.0));
            let mut kb = if self.mode == 2 { ka } else { self.read(1, (self.now[1] - self.lag[1]).max(2.0)) };
            if filtered.0 {
                ka = self.filters[0].tick(&self.low, ka);
                kb = self.filters[1].tick(&self.low, kb);
            }
            if filtered.1 {
                ka = self.filters[2].tick(&self.high, ka);
                kb = self.filters[3].tick(&self.high, kb);
            }
            let g = DIFFUSE_MOST_GAIN * self.diffuse.next();
            let [left, right] = &mut self.diffusers;
            ka = left.iter_mut().fold(ka, |v, ap| ap.tick(v, g));
            kb = right.iter_mut().fold(kb, |v, ap| ap.tick(v, g));
            let (into_l, into_r) = match self.mode {
                0 => (*x + fb * ka, *y + fb * kb),
                // Ping-pong: the sum goes in on the left, and each side's repeat comes
                // back on the other.
                1 => (0.5 * (*x + *y) + fb * kb, fb * ka),
                _ => (0.5 * (*x + *y) + fb * ka, 0.0),
            };
            self.at = (self.at + 1) % len;
            self.lines[0][self.at] = flush(into_l);
            self.lines[1][self.at] = flush(into_r);
            *x = dry * *x + wet * a;
            *y = dry * *y + wet * b;
        }
        if ducking {
            self.readout.set(DUCKED_DB, level_db(self.ducked).min(0.0));
        }
    }

    fn tail(&self) -> f64 {
        let fb = (self.feedback.now as f64).clamp(0.0, 0.95);
        let ms = time_ms(self.note, self.ms, self.bpm);
        let secs = ms.max(right_ms(self.right, ms, self.bpm)) / 1000.0;
        // Repeats until they are 60 dB down, and one more for a ping-pong's other side.
        let repeats = if fb > 0.0 { (0.001f64.ln() / fb.ln()).ceil() + 1.0 } else { 1.0 };
        (secs * (repeats + 1.0)).min(60.0)
    }

    fn reset(&mut self) {
        for line in &mut self.lines {
            line.fill(0.0);
        }
        self.filters = [Svf::default(); 4];
        for ap in self.diffusers.iter_mut().flatten() {
            ap.line.fill(0.0);
        }
        self.now = self.target;
        self.speed = [0.0; 2];
        (self.peak, self.ducked) = (0.0, 1.0);
        self.readout.set(DUCKED_DB, 0.0);
        self.feedback.snap();
        self.dry.snap();
        self.wet.snap();
        self.diffuse.snap();
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            NOTE => self.note = value,
            TIME => self.ms = value,
            FEEDBACK => self.feedback.set((value / 100.0).clamp(0.0, 0.95) as f32),
            MIX => {
                let (dry, wet) = mix_gains(value / 100.0);
                self.dry.set(dry);
                self.wet.set(wet);
            }
            MODE => self.mode = (value.round().max(0.0) as usize).min(2),
            LOW_CUT => self.low_hz = value,
            HIGH_CUT => self.high_hz = value,
            RIGHT => self.right = value,
            DUCK => self.duck = (value / 100.0).clamp(0.0, 1.0),
            DIFFUSE => {
                self.diffuse.set((value / 100.0).clamp(0.0, 1.0) as f32);
                return;
            }
            _ => return,
        }
        self.update();
    }

    fn transport(&mut self, transport: &Transport) {
        if transport.bpm != self.bpm && transport.bpm > 0.0 {
            self.bpm = transport.bpm;
            if self.note.round() > 0.0 || self.right.round() > 0.0 {
                self.update();
            }
        }
    }

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }
}
