//! A pitch delay: each repeat a step further in pitch, so an echo climbs or falls. The
//! Shimmer's shifter is in the loop, before the line, so the first repeat is a step away and
//! the fourth four; the cuts in the loop end the repeats once they leave the band. What goes
//! round is read earlier by as long as the shifter holds it on average, so the repeats keep
//! their time.

use super::delay::{MOST_SECS, NOTES, hermite, mix_gains, time_ms};
use super::shimmer::Shifter;
use super::svf::{Coefs, FilterKind, Svf};
use super::{Fx, Glide, ParamDesc, Readout, Unit, flush};
use crate::midi::Transport;
use std::sync::Arc;

pub const NOTE: u32 = 0;
pub const TIME: u32 = 1;
pub const PITCH: u32 = 2;
pub const FEEDBACK: u32 = 3;
pub const MODE: u32 = 4;
pub const LOW_CUT: u32 = 5;
pub const HIGH_CUT: u32 = 6;
pub const MIX: u32 = 7;

/// The steps a repeat moves by, semitones, as the pitch row offers them.
pub const STEPS: [f64; 6] = [-12.0, -7.0, -5.0, 5.0, 7.0, 12.0];
pub const STEP_NAMES: &[&str] = &["−12 st", "−7 st", "−5 st", "+5 st", "+7 st", "+12 st"];
pub const MODES: &[&str] = &["Stereo", "Ping-pong"];
pub const LOW_CUT_OFF_HZ: f64 = 20.0;
pub const HIGH_CUT_OFF_HZ: f64 = 20_000.0;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(NOTE, "note", "Note", 0.0, 12.0, 6.0, Unit::Choice(NOTES)),
    ParamDesc::new(TIME, "time", "Time", 1.0, MOST_SECS * 1000.0, 250.0, Unit::Ms),
    ParamDesc::new(PITCH, "pitch", "Pitch", 0.0, 5.0, 5.0, Unit::Choice(STEP_NAMES)),
    ParamDesc::new(FEEDBACK, "feedback", "Feedback", 0.0, 95.0, 55.0, Unit::Percent),
    ParamDesc::new(MODE, "mode", "Mode", 0.0, 1.0, 1.0, Unit::Choice(MODES)),
    ParamDesc::new(LOW_CUT, "low_cut", "Low cut", LOW_CUT_OFF_HZ, 2000.0, 150.0, Unit::Hz),
    ParamDesc::new(HIGH_CUT, "high_cut", "High cut", 1000.0, HIGH_CUT_OFF_HZ, 9000.0, Unit::Hz),
    ParamDesc::new(MIX, "mix", "Mix", 0.0, 100.0, 30.0, Unit::Percent),
];

/// The readout's value: the time it is set to now, milliseconds (the note's at the tempo).
pub const TIME_MS: usize = 0;

/// The step of the pitch row's `value`, semitones.
pub fn step(value: f64) -> f64 {
    STEPS[(value.round().max(0.0) as usize).min(STEPS.len() - 1)]
}

/// A change of time glides as the Delay's.
const GLIDE_SECS: f64 = 0.05;
const FASTEST: f64 = 0.5;

pub struct PitchDelay {
    rate: f64,
    note: f64,
    ms: f64,
    bpm: f64,
    ratio: f64,
    pingpong: bool,
    low_hz: f64,
    high_hz: f64,
    lines: [Vec<f32>; 2],
    at: usize,
    now: f64,
    target: f64,
    speed: f64,
    spring: f64,
    shifters: [Shifter; 2],
    /// How long the shifter holds what it is given, on average, frames.
    lag: f64,
    feedback: Glide,
    dry: Glide,
    wet: Glide,
    low: Coefs,
    high: Coefs,
    filters: [Svf; 4],
    readout: Arc<Readout>,
}

impl Default for PitchDelay {
    fn default() -> Self {
        let value = |id: u32| PARAMS[id as usize].default;
        let (dry, wet) = mix_gains(value(MIX) / 100.0);
        let mut d = Self {
            rate: 48_000.0,
            note: value(NOTE),
            ms: value(TIME),
            bpm: 120.0,
            ratio: 2f64.powf(step(value(PITCH)) / 12.0),
            pingpong: value(MODE) > 0.5,
            low_hz: value(LOW_CUT),
            high_hz: value(HIGH_CUT),
            lines: [Vec::new(), Vec::new()],
            at: 0,
            now: 0.0,
            target: 0.0,
            speed: 0.0,
            spring: 0.0,
            shifters: [Shifter::new(48_000.0), Shifter::new(48_000.0)],
            lag: 0.0,
            feedback: Glide::new((value(FEEDBACK) / 100.0) as f32),
            dry: Glide::new(dry),
            wet: Glide::new(wet),
            low: Coefs::THROUGH,
            high: Coefs::THROUGH,
            filters: [Svf::default(); 4],
            readout: Arc::new(Readout::new(1, 0)),
        };
        d.prepare(48_000.0, 0);
        d
    }
}

impl PitchDelay {
    fn update(&mut self) {
        let ms = time_ms(self.note, self.ms, self.bpm);
        self.readout.set(TIME_MS, ms as f32);
        self.target = ms / 1000.0 * self.rate;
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
}

impl Fx for PitchDelay {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        let len = (MOST_SECS * rate) as usize + 8;
        for line in &mut self.lines {
            line.clear();
            line.resize(len, 0.0);
        }
        self.at = 0;
        self.shifters = [Shifter::new(rate), Shifter::new(rate)];
        self.lag = self.shifters[0].mean_delay();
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
            // Read earlier by what the shifter holds, so each repeat lands on its time (a time
            // shorter than that makes the loop that much longer).
            let back = (self.now - self.lag).max(2.0);
            let a = hermite(&self.lines[0], self.at, back);
            let b = hermite(&self.lines[1], self.at, back);
            let (dry, wet, fb) = (self.dry.next(), self.wet.next(), self.feedback.next());
            let (mut ka, mut kb) = (a, b);
            if self.low != Coefs::THROUGH {
                ka = self.filters[0].tick(&self.low, ka);
                kb = self.filters[1].tick(&self.low, kb);
            }
            if self.high != Coefs::THROUGH {
                ka = self.filters[2].tick(&self.high, ka);
                kb = self.filters[3].tick(&self.high, kb);
            }
            let (into_l, into_r) =
                if self.pingpong { (0.5 * (*x + *y) + fb * kb, fb * ka) } else { (*x + fb * ka, *y + fb * kb) };
            let ratio = self.ratio;
            self.at = (self.at + 1) % len;
            self.lines[0][self.at] = flush(self.shifters[0].tick(into_l, ratio));
            self.lines[1][self.at] = flush(self.shifters[1].tick(into_r, ratio));
            *x = dry * *x + wet * a;
            *y = dry * *y + wet * b;
        }
    }

    fn tail(&self) -> f64 {
        let fb = (self.feedback.now as f64).clamp(0.0, 0.95);
        let secs = time_ms(self.note, self.ms, self.bpm) / 1000.0;
        let repeats = if fb > 0.0 { (0.001f64.ln() / fb.ln()).ceil() + 1.0 } else { 1.0 };
        (secs * (repeats + 1.0)).min(60.0)
    }

    fn reset(&mut self) {
        for line in &mut self.lines {
            line.fill(0.0);
        }
        for s in &mut self.shifters {
            s.clear();
        }
        self.filters = [Svf::default(); 4];
        self.now = self.target;
        self.speed = 0.0;
        self.feedback.snap();
        self.dry.snap();
        self.wet.snap();
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            NOTE => self.note = value,
            TIME => self.ms = value,
            PITCH => self.ratio = 2f64.powf(step(value) / 12.0),
            FEEDBACK => self.feedback.set((value / 100.0).clamp(0.0, 0.95) as f32),
            MODE => self.pingpong = value > 0.5,
            LOW_CUT => self.low_hz = value,
            HIGH_CUT => self.high_hz = value,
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
