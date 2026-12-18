//! A phaser: the sound mixed with a copy through a chain of all-pass stages, whose phase
//! turns with pitch, so that where the copy is half a turn out the sum has a notch. A slow
//! oscillator sweeps the stages' pitch, and with it the notches; each two stages make one
//! notch. Feedback sends the chain's end back to its start, which sharpens the notches into
//! peaks between them.

use super::delay::{NOTES, mix_gains};
use super::lfo::{Lfo, shape_at};
use super::{Fx, Glide, ParamDesc, Unit, flush};
use crate::midi::Transport;

pub const NOTE: u32 = 0;
pub const RATE: u32 = 1;
pub const DEPTH: u32 = 2;
pub const STAGES: u32 = 3;
pub const CENTRE: u32 = 4;
pub const FEEDBACK: u32 = 5;
pub const WIDTH: u32 = 6;
pub const MIX: u32 = 7;

pub const STAGE_COUNTS: &[&str] = &["2", "4", "6", "8", "10", "12"];
const MOST_STAGES: usize = 12;
/// How many octaves the sweep goes each way at 100 % depth.
pub const MOST_OCTAVES: f64 = 2.0;
/// The stages' coefficients are worked out this often, frames: the sweep is slow.
const EVERY: usize = 16;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(NOTE, "note", "Note", 0.0, 12.0, 0.0, Unit::Choice(NOTES)),
    ParamDesc::new(RATE, "rate", "Rate", 0.02, 10.0, 0.5, Unit::Hz),
    ParamDesc::new(DEPTH, "depth", "Depth", 0.0, 100.0, 80.0, Unit::Percent),
    ParamDesc::new(STAGES, "stages", "Stages", 0.0, 5.0, 1.0, Unit::Choice(STAGE_COUNTS)),
    ParamDesc::new(CENTRE, "centre", "Centre", 100.0, 4000.0, 800.0, Unit::Hz),
    ParamDesc::new(FEEDBACK, "feedback", "Feedback", 0.0, 95.0, 40.0, Unit::Percent),
    ParamDesc::new(WIDTH, "width", "Width", 0.0, 100.0, 100.0, Unit::Percent),
    ParamDesc::new(MIX, "mix", "Mix", 0.0, 100.0, 50.0, Unit::Percent),
];

/// The stages' pitch at an oscillator's value `v` (−1 to 1), hertz.
pub fn pitch_at(centre: f64, depth: f64, v: f64) -> f64 {
    centre * 2f64.powf(depth * MOST_OCTAVES * v)
}

/// A first-order all-pass's coefficient for a pitch.
fn coef(hz: f64, rate: f64) -> f32 {
    coef64(hz, rate) as f32
}

fn coef64(hz: f64, rate: f64) -> f64 {
    let t = (std::f64::consts::PI * hz.clamp(10.0, rate * 0.45) / rate).tan();
    (t - 1.0) / (t + 1.0)
}

/// What the phaser does to a tone of `hz` with its stages at `stage_hz`, dB: the sound and
/// the chain (its end fed back) summed at the mix's gains. For its picture.
pub fn response_db(hz: f64, stage_hz: f64, stages: i32, feedback: f64, dry: f64, wet: f64, rate: f64) -> f64 {
    let a = coef64(stage_hz, rate);
    let w = std::f64::consts::TAU * hz / rate;
    let z = (w.cos(), -w.sin());
    let mul = |p: (f64, f64), q: (f64, f64)| (p.0 * q.0 - p.1 * q.1, p.0 * q.1 + p.1 * q.0);
    let div = |p: (f64, f64), q: (f64, f64)| {
        let d = q.0 * q.0 + q.1 * q.1;
        ((p.0 * q.0 + p.1 * q.1) / d, (p.1 * q.0 - p.0 * q.1) / d)
    };
    // One stage: (a + z⁻¹) / (1 + a·z⁻¹); the chain, its power; the loop, H / (1 − fb·H).
    let one = div((a + z.0, z.1), (1.0 + a * z.0, a * z.1));
    let chain = (0..stages).fold((1.0, 0.0), |h, _| mul(h, one));
    let looped = div(chain, (1.0 - feedback * chain.0, -feedback * chain.1));
    let out = (dry + wet * looped.0, wet * looped.1);
    20.0 * (out.0 * out.0 + out.1 * out.1).sqrt().max(1e-6).log10()
}

pub struct Phaser {
    rate: f64,
    lfo: Lfo,
    depth: f64,
    stages: usize,
    centre: f64,
    width: f64,
    /// Each side's stages: (last input, last output).
    state: [[(f32, f32); MOST_STAGES]; 2],
    coefs: [f32; 2],
    count: usize,
    back: [f32; 2],
    feedback: Glide,
    dry: Glide,
    wet: Glide,
}

impl Default for Phaser {
    fn default() -> Self {
        let value = |id: u32| PARAMS[id as usize].default;
        let (dry, wet) = mix_gains(value(MIX) / 100.0);
        let mut p = Self {
            rate: 48_000.0,
            lfo: Lfo::default(),
            depth: value(DEPTH) / 100.0,
            stages: (value(STAGES) as usize + 1) * 2,
            centre: value(CENTRE),
            width: value(WIDTH) / 100.0,
            state: [[(0.0, 0.0); MOST_STAGES]; 2],
            coefs: [0.0; 2],
            count: 0,
            back: [0.0; 2],
            feedback: Glide::new((value(FEEDBACK) / 100.0) as f32),
            dry: Glide::new(dry),
            wet: Glide::new(wet),
        };
        p.lfo.set_rate(value(RATE));
        p.prepare(48_000.0, 0);
        p
    }
}

impl Fx for Phaser {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        self.lfo.prepare(rate);
        self.feedback.prepare(rate);
        self.dry.prepare(rate);
        self.wet.prepare(rate);
        self.count = 0;
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let spread = 0.25 * self.width;
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            let phase = self.lfo.tick();
            if self.count == 0 {
                self.coefs[0] = coef(pitch_at(self.centre, self.depth, shape_at(1, phase)), self.rate);
                self.coefs[1] = coef(pitch_at(self.centre, self.depth, shape_at(1, phase + spread)), self.rate);
            }
            self.count = (self.count + 1) % EVERY;
            let fb = self.feedback.next();
            let mut out = [0.0f32; 2];
            for (side, input) in [*x, *y].into_iter().enumerate() {
                let a = self.coefs[side];
                let mut s = flush(input + fb * self.back[side]);
                for st in self.state[side].iter_mut().take(self.stages) {
                    let o = flush(a * s + st.0 - a * st.1);
                    *st = (s, o);
                    s = o;
                }
                self.back[side] = s;
                out[side] = s;
            }
            let (dry, wet) = (self.dry.next(), self.wet.next());
            *x = dry * *x + wet * out[0];
            *y = dry * *y + wet * out[1];
        }
    }

    fn tail(&self) -> f64 {
        0.05 + 0.5 * self.feedback.now as f64
    }

    fn reset(&mut self) {
        self.state = [[(0.0, 0.0); MOST_STAGES]; 2];
        self.back = [0.0; 2];
        self.count = 0;
        self.feedback.snap();
        self.dry.snap();
        self.wet.snap();
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            NOTE => self.lfo.set_note(value),
            RATE => self.lfo.set_rate(value),
            DEPTH => self.depth = (value / 100.0).clamp(0.0, 1.0),
            STAGES => self.stages = (value.round().clamp(0.0, 5.0) as usize + 1) * 2,
            CENTRE => self.centre = value.clamp(100.0, 4000.0),
            FEEDBACK => self.feedback.set((value / 100.0).clamp(0.0, 0.95) as f32),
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
