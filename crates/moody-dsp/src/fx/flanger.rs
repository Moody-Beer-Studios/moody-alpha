//! A flanger: the sound mixed with a copy a few milliseconds late, the time swept by a slow
//! oscillator, so that the notches of the comb between them sweep up and down. Feedback
//! sends the copy round again: over 0 it rings at the comb's teeth, under 0 it hollows at
//! the odd ones. The sweep is in octaves around the manual time, so it moves as evenly at
//! its short end as at its long one.

use super::chorus::Line;
use super::delay::{NOTES, mix_gains};
use super::lfo::{Lfo, shape_at};
use super::{Fx, Glide, ParamDesc, Unit, flush};
use crate::midi::Transport;

pub const NOTE: u32 = 0;
pub const RATE: u32 = 1;
pub const DEPTH: u32 = 2;
pub const MANUAL: u32 = 3;
pub const FEEDBACK: u32 = 4;
pub const WIDTH: u32 = 5;
pub const MIX: u32 = 6;

/// How many octaves the time swings each way at 100 % depth.
pub const MOST_OCTAVES: f64 = 2.0;
/// The shortest time it reaches, milliseconds: a hair over the line's two frames at 48 kHz.
pub const SHORTEST_MS: f64 = 0.05;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(NOTE, "note", "Note", 0.0, 12.0, 0.0, Unit::Choice(NOTES)),
    ParamDesc::new(RATE, "rate", "Rate", 0.02, 5.0, 0.25, Unit::Hz),
    ParamDesc::new(DEPTH, "depth", "Depth", 0.0, 100.0, 70.0, Unit::Percent),
    ParamDesc::new(MANUAL, "manual", "Manual", 0.3, 10.0, 2.0, Unit::Ms),
    ParamDesc::new(FEEDBACK, "feedback", "Feedback", -95.0, 95.0, 60.0, Unit::Percent),
    ParamDesc::new(WIDTH, "width", "Width", 0.0, 100.0, 100.0, Unit::Percent),
    ParamDesc::new(MIX, "mix", "Mix", 0.0, 100.0, 50.0, Unit::Percent),
];

/// The time at an oscillator's value `v` (−1 to 1), milliseconds.
pub fn time_at(manual_ms: f64, depth: f64, v: f64) -> f64 {
    (manual_ms * 2f64.powf(depth * MOST_OCTAVES * v)).max(SHORTEST_MS)
}

pub struct Flanger {
    rate: f64,
    lfo: Lfo,
    depth: f64,
    manual: f64,
    width: f64,
    lines: [Line; 2],
    feedback: Glide,
    dry: Glide,
    wet: Glide,
}

impl Default for Flanger {
    fn default() -> Self {
        let value = |id: u32| PARAMS[id as usize].default;
        let (dry, wet) = mix_gains(value(MIX) / 100.0);
        let mut f = Self {
            rate: 48_000.0,
            lfo: Lfo::default(),
            depth: value(DEPTH) / 100.0,
            manual: value(MANUAL),
            width: value(WIDTH) / 100.0,
            lines: Default::default(),
            feedback: Glide::new((value(FEEDBACK) / 100.0) as f32),
            dry: Glide::new(dry),
            wet: Glide::new(wet),
        };
        f.lfo.set_rate(value(RATE));
        f.prepare(48_000.0, 0);
        f
    }
}

impl Fx for Flanger {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        self.lfo.prepare(rate);
        let longest = time_at(10.0, 1.0, 1.0) / 1000.0 + 0.002;
        for line in &mut self.lines {
            line.prepare(longest, rate);
        }
        self.feedback.prepare(rate);
        self.dry.prepare(rate);
        self.wet.prepare(rate);
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let ms = self.rate / 1000.0;
        let spread = 0.25 * self.width;
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            let phase = self.lfo.tick();
            let fb = self.feedback.next();
            let ta = time_at(self.manual, self.depth, shape_at(1, phase)) * ms;
            let tb = time_at(self.manual, self.depth, shape_at(1, phase + spread)) * ms;
            // Read before this frame goes in, so that the loop is the time and not a frame more.
            let a = self.lines[0].read(ta - 1.0);
            let b = self.lines[1].read(tb - 1.0);
            self.lines[0].push(flush(*x + fb * a));
            self.lines[1].push(flush(*y + fb * b));
            let (dry, wet) = (self.dry.next(), self.wet.next());
            // The copy at full feedback is louder than the sound: keep the sum near its level.
            let norm = 1.0 / (1.0 + fb.abs());
            *x = dry * *x + wet * a * norm;
            *y = dry * *y + wet * b * norm;
        }
    }

    fn tail(&self) -> f64 {
        let fb = (self.feedback.now.abs() as f64).clamp(0.0, 0.95);
        let trips = if fb > 0.0 { 0.001f64.ln() / fb.ln() } else { 1.0 };
        (trips * time_at(self.manual, self.depth, 1.0) / 1000.0).min(5.0)
    }

    fn reset(&mut self) {
        for line in &mut self.lines {
            line.clear();
        }
        self.feedback.snap();
        self.dry.snap();
        self.wet.snap();
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            NOTE => self.lfo.set_note(value),
            RATE => self.lfo.set_rate(value),
            DEPTH => self.depth = (value / 100.0).clamp(0.0, 1.0),
            MANUAL => self.manual = value.clamp(0.3, 10.0),
            FEEDBACK => self.feedback.set((value / 100.0).clamp(-0.95, 0.95) as f32),
            WIDTH => self.width = (value / 100.0).clamp(0.0, 1.0),
            MIX => {
                let (dry, wet) = mix_gains(value / 100.0);
                self.dry.set(dry);
                self.wet.set(wet);
            }
            _ => {}
        }
    }

    fn transport(&mut self, transport: &Transport) {
        self.lfo.transport(transport);
    }
}
