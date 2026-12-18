//! A tremolo: the level goes up and down with a slow oscillator, as the amp's bias or a
//! photocell pedal would. Harmonic splits the sound at 800 Hz and moves the lows and highs
//! opposite ways, the brown amps' throb; Pan moves the two sides opposite ways. On a note
//! value the swell lands on the beat however the song was started. Rise brings it in after
//! each note's attack.

use super::delay::NOTES;
use super::lfo::{Lfo, Rise, SHAPES, shape_at};
use super::{Fx, Glide, ParamDesc, Unit, flush};
use crate::midi::Transport;

pub const NOTE: u32 = 0;
pub const RATE: u32 = 1;
pub const DEPTH: u32 = 2;
pub const SHAPE: u32 = 3;
pub const MODE: u32 = 4;
pub const RISE: u32 = 5;

pub const MODES: &[&str] = &["Volume", "Harmonic", "Pan"];
/// Where Harmonic splits the sound, hertz.
pub const SPLIT_HZ: f64 = 800.0;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(NOTE, "note", "Note", 0.0, 12.0, 6.0, Unit::Choice(NOTES)),
    ParamDesc::new(RATE, "rate", "Rate", 0.1, 20.0, 4.0, Unit::Hz),
    ParamDesc::new(DEPTH, "depth", "Depth", 0.0, 100.0, 70.0, Unit::Percent),
    ParamDesc::new(SHAPE, "shape", "Shape", 0.0, 2.0, 0.0, Unit::Choice(SHAPES)),
    ParamDesc::new(MODE, "mode", "Mode", 0.0, 2.0, 0.0, Unit::Choice(MODES)),
    ParamDesc::new(RISE, "rise", "Rise", 0.0, 2000.0, 0.0, Unit::Ms),
];

/// The gain at an oscillator's value `v` (−1 to 1): 1 at its top, 1 − depth at its bottom.
#[inline]
pub fn gain_at(depth: f64, v: f64) -> f32 {
    (1.0 - depth * (0.5 - 0.5 * v)) as f32
}

pub struct Tremolo {
    rate: f64,
    lfo: Lfo,
    depth: Glide,
    shape: usize,
    mode: usize,
    rise: Rise,
    split: f32,
    low: [f32; 2],
}

impl Default for Tremolo {
    fn default() -> Self {
        let value = |id: u32| PARAMS[id as usize].default;
        let mut t = Self {
            rate: 48_000.0,
            lfo: Lfo::default(),
            depth: Glide::new((value(DEPTH) / 100.0) as f32),
            shape: 0,
            mode: 0,
            rise: Rise::default(),
            split: 0.0,
            low: [0.0; 2],
        };
        t.lfo.set_rate(value(RATE));
        t.lfo.set_note(value(NOTE));
        t.prepare(48_000.0, 0);
        t
    }
}

impl Fx for Tremolo {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        self.lfo.prepare(rate);
        self.rise.prepare(rate);
        self.depth.prepare(rate);
        self.split = (-std::f64::consts::TAU * SPLIT_HZ / rate).exp() as f32;
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            let risen = self.rise.next(x.abs().max(y.abs()));
            let depth = self.depth.next() as f64 * risen;
            // A quarter turn back, so that a beat's start is the top of the swell.
            let v = shape_at(self.shape, self.lfo.tick() + 0.25);
            let (up, down) = (gain_at(depth, v), gain_at(depth, -v));
            match self.mode {
                1 => {
                    for (side, s) in [&mut *x, &mut *y].into_iter().enumerate() {
                        let lo = flush(*s + self.split * (self.low[side] - *s));
                        self.low[side] = lo;
                        *s = lo * up + (*s - lo) * down;
                    }
                }
                2 => {
                    *x *= up;
                    *y *= down;
                }
                _ => {
                    *x *= up;
                    *y *= up;
                }
            }
        }
    }

    fn reset(&mut self) {
        self.rise.reset();
        self.low = [0.0; 2];
        self.depth.snap();
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            NOTE => self.lfo.set_note(value),
            RATE => self.lfo.set_rate(value),
            DEPTH => self.depth.set((value / 100.0).clamp(0.0, 1.0) as f32),
            SHAPE => self.shape = value.round().clamp(0.0, 2.0) as usize,
            MODE => self.mode = value.round().clamp(0.0, 2.0) as usize,
            RISE => self.rise.set(value.max(0.0) / 1000.0),
            _ => {}
        }
    }

    fn transport(&mut self, transport: &Transport) {
        self.lfo.transport(transport);
    }
}
