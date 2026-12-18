//! A vibrato: the sound alone, read from a line whose length a slow oscillator moves, so
//! that its pitch goes up and down. The swing is worked out from the rate so that depth
//! means the same pitch at any rate: 100 % is a semitone either way. Rise brings it in after
//! each note's attack.

use super::chorus::Line;
use super::delay::NOTES;
use super::lfo::{Lfo, Rise, shape_at};
use super::{Fx, ParamDesc, Unit, pole};
use crate::midi::Transport;
use std::f64::consts::TAU;

pub const NOTE: u32 = 0;
pub const RATE: u32 = 1;
pub const DEPTH: u32 = 2;
pub const SHAPE: u32 = 3;
pub const RISE: u32 = 4;
pub const WIDTH: u32 = 5;

pub const SHAPES: &[&str] = &["Sine", "Triangle"];
/// The pitch either way at 100 % depth, semitones.
pub const MOST_SEMITONES: f64 = 1.0;
const LINE_SECS: f64 = 0.2;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(NOTE, "note", "Note", 0.0, 12.0, 0.0, Unit::Choice(NOTES)),
    ParamDesc::new(RATE, "rate", "Rate", 0.1, 12.0, 5.5, Unit::Hz),
    ParamDesc::new(DEPTH, "depth", "Depth", 0.0, 100.0, 30.0, Unit::Percent),
    ParamDesc::new(SHAPE, "shape", "Shape", 0.0, 1.0, 0.0, Unit::Choice(SHAPES)),
    ParamDesc::new(RISE, "rise", "Rise", 0.0, 2000.0, 0.0, Unit::Ms),
    ParamDesc::new(WIDTH, "width", "Width", 0.0, 100.0, 0.0, Unit::Percent),
];

/// How far the time swings each way, seconds, for a pitch swing of `semitones` at `hz`: a
/// line whose length moves as A·sin(2πft) plays at 1 − 2πfA·cos(2πft) times the pitch.
pub fn swing_secs(semitones: f64, hz: f64) -> f64 {
    (2f64.powf(semitones / 12.0) - 1.0) / (TAU * hz.max(1e-3))
}

pub struct Vibrato {
    rate: f64,
    lfo: Lfo,
    depth: f64,
    shape: usize,
    width: f64,
    rise: Rise,
    lines: [Line; 2],
    swing: f64,
    swing_pole: f64,
}

impl Default for Vibrato {
    fn default() -> Self {
        let value = |id: u32| PARAMS[id as usize].default;
        let mut v = Self {
            rate: 48_000.0,
            lfo: Lfo::default(),
            depth: value(DEPTH) / 100.0,
            shape: 0,
            width: 0.0,
            rise: Rise::default(),
            lines: Default::default(),
            swing: 0.0,
            swing_pole: 0.0,
        };
        v.lfo.set_rate(value(RATE));
        v.prepare(48_000.0, 0);
        v.swing = v.target();
        v
    }
}

impl Vibrato {
    fn target(&self) -> f64 {
        swing_secs(self.depth * MOST_SEMITONES, 1.0 / self.lfo.period()).min(LINE_SECS / 2.0 - 0.001)
    }
}

impl Fx for Vibrato {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        self.lfo.prepare(rate);
        self.rise.prepare(rate);
        for line in &mut self.lines {
            line.prepare(LINE_SECS, rate);
        }
        self.swing_pole = pole(0.05, rate) as f64;
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let target = self.target();
        let spread = 0.5 * self.width;
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            self.swing = target + (self.swing - target) * self.swing_pole;
            let risen = self.rise.next(x.abs().max(y.abs()));
            let phase = self.lfo.tick();
            let a = self.swing * self.rate * risen;
            // Centred on the largest swing, so that the line is never read ahead of itself.
            let base = self.swing * self.rate + 2.0;
            self.lines[0].push(*x);
            self.lines[1].push(*y);
            *x = self.lines[0].read(base + a * shape_at(self.shape, phase));
            *y = self.lines[1].read(base + a * shape_at(self.shape, phase + spread));
        }
    }

    fn tail(&self) -> f64 {
        2.0 * self.swing
    }

    fn reset(&mut self) {
        for line in &mut self.lines {
            line.clear();
        }
        self.rise.reset();
        self.swing = self.target();
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            NOTE => self.lfo.set_note(value),
            RATE => self.lfo.set_rate(value),
            DEPTH => self.depth = (value / 100.0).clamp(0.0, 1.0),
            SHAPE => self.shape = value.round().clamp(0.0, 1.0) as usize,
            RISE => self.rise.set(value.max(0.0) / 1000.0),
            WIDTH => self.width = (value / 100.0).clamp(0.0, 1.0),
            _ => {}
        }
    }

    fn transport(&mut self, transport: &Transport) {
        self.lfo.transport(transport);
    }
}
