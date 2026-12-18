//! The Modular's own nodes (design page `#modular`): oscillators, a noise, a filter, a VCA,
//! envelopes, LFOs, a random source, a slew and a follower, which a pedal board runs beside
//! fx. Each takes sound in and gives sound out as an fx does, and gives controls: one value
//! a frame (an envelope from 0 to 1, an LFO from −1 to 1, a pitch in octaves from middle C).
//! A control cable (`board::Wire`) carries a control onto a value of another node, by an
//! amount: a node of these reads the value moved frame by frame, an fx at the start of each
//! stretch the board runs.
//!
//! Two more nodes are the board's own, as they take MIDI: MIDI in, and MIDI to CV, which
//! makes notes into pitch, gate and velocity, one voice or many (`board`).

use super::lfo::{self, Lfo};
use super::svf::{Coefs, FilterKind, Svf};
use super::{Builtin, ParamDesc, Unit, flush, pole};
use crate::db_to_gain;
use crate::midi::Transport;

/// What moves a node's values this stretch: for each value a control cable lands on, the
/// sum of what the cables bring (amount × control), a frame each.
pub type Mods = [(u32, Vec<f32>)];

/// What a node of these is given and gives for one stretch.
pub struct Io<'a> {
    pub n: usize,
    /// The sum of the sound cables into its input.
    pub input: [&'a [f32]; 2],
    pub out: [&'a mut [f32]; 2],
    /// Its controls out, `n` frames each.
    pub ctl: &'a mut [Vec<f32>],
    pub mods: &'a Mods,
}

/// A node of the Modular's own.
pub trait Module: Send {
    fn prepare(&mut self, rate: f64);
    fn reset(&mut self);
    /// A value as set (not moved): its base.
    fn set(&mut self, id: u32, value: f64);
    fn run(&mut self, io: Io);
    fn transport(&mut self, _transport: &Transport) {}
    /// Another as this one is now: a voice of its own.
    fn voice(&self) -> Box<dyn Module>;
}

/// Where a value moved by `m` lands: a pitch by `m` octaves, anything else by `m` of its
/// range along its control (an octave of cutoff is as far wherever it is).
#[inline]
pub fn moved(desc: &ParamDesc, base: f64, m: f32) -> f64 {
    if m == 0.0 {
        return base;
    }
    match desc.unit {
        Unit::Semitones => (base + 12.0 * m as f64).clamp(desc.min, desc.max),
        _ => desc.value_at(desc.position(base) + m as f64),
    }
}

/// A node's values as set, by id from 0.
#[derive(Clone)]
struct Values {
    descs: &'static [ParamDesc],
    base: Vec<f64>,
}

impl Values {
    fn new(descs: &'static [ParamDesc]) -> Self {
        Values { descs, base: descs.iter().map(|d| d.default).collect() }
    }

    fn set(&mut self, id: u32, value: f64) {
        if let Some(v) = self.base.get_mut(id as usize) {
            *v = value;
        }
    }

    fn get(&self, id: u32) -> f64 {
        self.base[id as usize]
    }

    /// Value `id` at frame `k`, moved by what lands on it.
    #[inline]
    fn at(&self, mods: &Mods, id: u32, k: usize) -> f64 {
        let base = self.base[id as usize];
        match mods.iter().find(|(v, _)| *v == id) {
            Some((_, m)) => moved(&self.descs[id as usize], base, m[k]),
            None => base,
        }
    }

    fn moved(&self, mods: &Mods, id: u32) -> bool {
        mods.iter().any(|(v, _)| *v == id)
    }
}

/// Middle C, the pitch 0 of a control.
pub const C4_HZ: f64 = 261.625_565_300_598_6;

/// A pitch in semitones from middle C as a frequency.
#[inline]
pub fn hz(semitones: f64) -> f64 {
    C4_HZ * (semitones / 12.0).exp2()
}

/// The correction PolyBLEP subtracts at a step, `t` the phase (0 to 1) and `dt` its step.
#[inline]
fn blep(t: f64, dt: f64) -> f64 {
    if t < dt {
        let t = t / dt;
        t + t - t * t - 1.0
    } else if t > 1.0 - dt {
        let t = (t - 1.0) / dt;
        t * t + t + t + 1.0
    } else {
        0.0
    }
}

/// A small fast random source, the same sequence each time it starts.
#[derive(Clone, Copy)]
struct Noise32(u32);

impl Noise32 {
    #[inline]
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

pub mod osc {
    use super::{ParamDesc, Unit};
    pub const WAVE: u32 = 0;
    pub const PITCH: u32 = 1;
    pub const WIDTH: u32 = 2;
    pub const FM: u32 = 3;
    pub const LEVEL: u32 = 4;
    pub const WAVES: &[&str] = &["Saw", "Square", "Triangle", "Sine"];
    pub const PARAMS: &[ParamDesc] = &[
        ParamDesc::new(WAVE, "wave", "Wave", 0.0, 3.0, 0.0, Unit::Choice(WAVES)),
        ParamDesc::new(PITCH, "pitch", "Pitch", -48.0, 48.0, 0.0, Unit::Semitones),
        ParamDesc::new(WIDTH, "width", "Width", 5.0, 95.0, 50.0, Unit::Percent),
        ParamDesc::new(FM, "fm", "FM", 0.0, 100.0, 0.0, Unit::Percent),
        ParamDesc::new(LEVEL, "level", "Level", -60.0, 6.0, 0.0, Unit::Db),
    ];
}

/// An oscillator: saw and square band-limited (PolyBLEP), a triangle and a sine. Its pitch
/// is middle C moved in semitones; what comes into its input moves its frequency (FM).
#[derive(Clone)]
pub struct Osc {
    v: Values,
    rate: f64,
    phase: f64,
    tri: f64,
}

impl Default for Osc {
    fn default() -> Self {
        Osc { v: Values::new(osc::PARAMS), rate: 48_000.0, phase: 0.0, tri: 0.0 }
    }
}

impl Module for Osc {
    fn prepare(&mut self, rate: f64) {
        self.rate = rate;
    }
    fn reset(&mut self) {
        self.phase = 0.0;
        self.tri = 0.0;
    }
    fn set(&mut self, id: u32, value: f64) {
        self.v.set(id, value);
    }
    fn run(&mut self, io: Io) {
        let wave = self.v.get(osc::WAVE).round() as usize;
        let level = db_to_gain(self.v.get(osc::LEVEL)) as f64;
        let fm = self.v.get(osc::FM) / 100.0;
        let nyquist = 0.45 * self.rate;
        let [ol, or] = io.out;
        for k in 0..io.n {
            let f = hz(self.v.at(io.mods, osc::PITCH, k));
            let f = (f * (1.0 + 4.0 * fm * io.input[0][k] as f64)).clamp(-nyquist, nyquist);
            let dt = (f / self.rate).abs().min(0.5);
            let t = self.phase;
            let s = match wave {
                0 => 2.0 * t - 1.0 - blep(t, dt),
                1 | 2 => {
                    let w = self.v.at(io.mods, osc::WIDTH, k) / 100.0;
                    let mut sq = if t < w { 1.0 } else { -1.0 };
                    sq += blep(t, dt);
                    sq -= blep((t - w).rem_euclid(1.0), dt);
                    if wave == 1 {
                        sq
                    } else {
                        // A leaky integral of the square is its triangle, band-limited as it is.
                        self.tri = dt * 4.0 * sq + (1.0 - dt * 0.05) * self.tri;
                        self.tri
                    }
                }
                _ => (std::f64::consts::TAU * t).sin(),
            };
            let x = (level * s) as f32;
            ol[k] = x;
            or[k] = x;
            self.phase = (self.phase + f / self.rate).rem_euclid(1.0);
        }
    }
    fn voice(&self) -> Box<dyn Module> {
        Box::new(self.clone())
    }
}

pub mod noise {
    use super::{ParamDesc, Unit};
    pub const COLOUR: u32 = 0;
    pub const LEVEL: u32 = 1;
    pub const COLOURS: &[&str] = &["White", "Pink"];
    pub const PARAMS: &[ParamDesc] = &[
        ParamDesc::new(COLOUR, "colour", "Colour", 0.0, 1.0, 0.0, Unit::Choice(COLOURS)),
        ParamDesc::new(LEVEL, "level", "Level", -60.0, 6.0, -6.0, Unit::Db),
    ];
}

/// White or pink noise (Paul Kellet's filter on white).
#[derive(Clone)]
pub struct NoiseSource {
    v: Values,
    rng: Noise32,
    b: [f32; 3],
}

impl Default for NoiseSource {
    fn default() -> Self {
        NoiseSource { v: Values::new(noise::PARAMS), rng: Noise32(0x2545_f491), b: [0.0; 3] }
    }
}

impl Module for NoiseSource {
    fn prepare(&mut self, _: f64) {}
    fn reset(&mut self) {
        self.b = [0.0; 3];
    }
    fn set(&mut self, id: u32, value: f64) {
        self.v.set(id, value);
    }
    fn run(&mut self, io: Io) {
        let pink = self.v.get(noise::COLOUR) >= 0.5;
        let [ol, or] = io.out;
        for k in 0..io.n {
            let w = self.rng.next();
            let s = if pink {
                self.b[0] = 0.99765 * self.b[0] + w * 0.099_046;
                self.b[1] = 0.963 * self.b[1] + w * 0.296_516_4;
                self.b[2] = 0.57 * self.b[2] + w * 1.052_691_3;
                0.25 * (self.b[0] + self.b[1] + self.b[2] + w * 0.1848)
            } else {
                w
            };
            let x = db_to_gain(self.v.at(io.mods, noise::LEVEL, k)) * s;
            ol[k] = x;
            or[k] = x;
        }
    }
    fn voice(&self) -> Box<dyn Module> {
        let mut v = self.clone();
        // Each voice its own noise, or voices sum to one louder noise.
        v.rng = Noise32(self.rng.0.wrapping_mul(747_796_405).wrapping_add(2_891_336_453) | 1);
        Box::new(v)
    }
}

pub mod filter {
    use super::{ParamDesc, Unit};
    pub const MODE: u32 = 0;
    pub const SLOPE: u32 = 1;
    pub const CUTOFF: u32 = 2;
    pub const RESONANCE: u32 = 3;
    pub const DRIVE: u32 = 4;
    pub const MODES: &[&str] = &["Low pass", "Band pass", "High pass"];
    pub const SLOPES: &[&str] = &["12 dB/oct", "24 dB/oct"];
    pub const PARAMS: &[ParamDesc] = &[
        ParamDesc::new(MODE, "mode", "Mode", 0.0, 2.0, 0.0, Unit::Choice(MODES)),
        ParamDesc::new(SLOPE, "slope", "Slope", 0.0, 1.0, 1.0, Unit::Choice(SLOPES)),
        ParamDesc::new(CUTOFF, "cutoff", "Cutoff", 20.0, 20_000.0, 1_000.0, Unit::Hz),
        ParamDesc::new(RESONANCE, "resonance", "Resonance", 0.0, 100.0, 20.0, Unit::Percent),
        ParamDesc::new(DRIVE, "drive", "Drive", 0.0, 100.0, 0.0, Unit::Percent),
    ];
}

/// A resonant filter: one or two state-variable sections, swept without zipper as its
/// coefficients are taken again every few frames.
#[derive(Clone)]
pub struct Filter {
    v: Values,
    rate: f64,
    s: [[Svf; 2]; 2],
    coefs: Coefs,
    left: usize,
}

/// Frames between new coefficients while the cutoff or resonance moves.
const COEF_EVERY: usize = 8;

impl Default for Filter {
    fn default() -> Self {
        Filter { v: Values::new(filter::PARAMS), rate: 48_000.0, s: [[Svf::default(); 2]; 2], coefs: Coefs::THROUGH, left: 0 }
    }
}

impl Filter {
    fn coefs_at(&self, mods: &Mods, k: usize) -> Coefs {
        let kind = match self.v.get(filter::MODE).round() as usize {
            1 => FilterKind::Bandpass,
            2 => FilterKind::Highpass,
            _ => FilterKind::Lowpass,
        };
        let res = self.v.at(mods, filter::RESONANCE, k).clamp(0.0, 100.0) / 100.0;
        // Two sections each as resonant would peak twice as far: the 24 dB slope shares it.
        let q = 0.5 * 40f64.powf(res);
        let q = if self.v.get(filter::SLOPE) >= 0.5 { q.sqrt().max(0.5) } else { q };
        Coefs::new(kind, self.v.at(mods, filter::CUTOFF, k), q, 0.0, self.rate)
    }
}

impl Module for Filter {
    fn prepare(&mut self, rate: f64) {
        self.rate = rate;
        self.left = 0;
    }
    fn reset(&mut self) {
        self.s = [[Svf::default(); 2]; 2];
        self.left = 0;
    }
    fn set(&mut self, id: u32, value: f64) {
        self.v.set(id, value);
        self.left = 0;
    }
    fn run(&mut self, io: Io) {
        let steep = self.v.get(filter::SLOPE) >= 0.5;
        let drive = 1.0 + 9.0 * (self.v.get(filter::DRIVE) / 100.0) as f32;
        let moving = self.v.moved(io.mods, filter::CUTOFF) || self.v.moved(io.mods, filter::RESONANCE);
        let [ol, or] = io.out;
        for k in 0..io.n {
            if self.left == 0 {
                self.coefs = self.coefs_at(io.mods, k);
                self.left = if moving { COEF_EVERY } else { usize::MAX };
            }
            self.left -= 1;
            for (c, (x, y)) in [(0, (io.input[0][k], &mut ol[k])), (1, (io.input[1][k], &mut or[k]))] {
                let x = if drive > 1.0 { (drive * x).tanh() / drive.tanh() } else { x };
                let a = self.s[c][0].tick(&self.coefs, x);
                *y = flush(if steep { self.s[c][1].tick(&self.coefs, a) } else { a });
            }
        }
    }
    fn voice(&self) -> Box<dyn Module> {
        Box::new(self.clone())
    }
}

pub mod vca {
    use super::{ParamDesc, Unit};
    pub const LEVEL: u32 = 0;
    pub const PAN: u32 = 1;
    pub const OUTPUT: u32 = 2;
    pub const PARAMS: &[ParamDesc] = &[
        ParamDesc::new(LEVEL, "level", "Level", 0.0, 100.0, 0.0, Unit::Percent),
        ParamDesc::new(PAN, "pan", "Pan", -100.0, 100.0, 0.0, Unit::Percent),
        ParamDesc::new(OUTPUT, "output", "Output", -24.0, 12.0, 0.0, Unit::Db),
    ];
}

/// A VCA: what comes in, as loud as its level (an envelope wired to it, most often), panned.
#[derive(Clone)]
pub struct Vca {
    v: Values,
    smooth: f32,
    now: f32,
}

impl Default for Vca {
    fn default() -> Self {
        Vca { v: Values::new(vca::PARAMS), smooth: 0.0, now: 0.0 }
    }
}

impl Module for Vca {
    fn prepare(&mut self, rate: f64) {
        // Short enough for a pluck, long enough that a gate's step does not click.
        self.smooth = pole(0.0007, rate);
    }
    fn reset(&mut self) {
        self.now = 0.0;
    }
    fn set(&mut self, id: u32, value: f64) {
        self.v.set(id, value);
    }
    fn run(&mut self, io: Io) {
        let out = db_to_gain(self.v.get(vca::OUTPUT));
        let [ol, or] = io.out;
        for k in 0..io.n {
            let target = (self.v.at(io.mods, vca::LEVEL, k) / 100.0).clamp(0.0, 1.0) as f32;
            self.now = target + self.smooth * (self.now - target);
            let pan = (self.v.at(io.mods, vca::PAN, k) / 100.0) as f32;
            let g = out * self.now;
            ol[k] = g * (1.0 - pan).min(1.0) * io.input[0][k];
            or[k] = g * (1.0 + pan).min(1.0) * io.input[1][k];
        }
    }
    fn voice(&self) -> Box<dyn Module> {
        Box::new(self.clone())
    }
}

/// A gate value is on past the middle of its range: a gate control (0 or 1) wired to it
/// at 100 % opens it.
pub const GATE_ON: f64 = 50.0;

pub mod env {
    use super::{ParamDesc, Unit};
    pub const ATTACK: u32 = 0;
    pub const DECAY: u32 = 1;
    pub const SUSTAIN: u32 = 2;
    pub const RELEASE: u32 = 3;
    pub const GATE: u32 = 4;
    pub const PARAMS: &[ParamDesc] = &[
        ParamDesc::new(ATTACK, "attack", "Attack", 0.5, 10_000.0, 5.0, Unit::Ms),
        ParamDesc::new(DECAY, "decay", "Decay", 1.0, 10_000.0, 200.0, Unit::Ms),
        ParamDesc::new(SUSTAIN, "sustain", "Sustain", 0.0, 100.0, 70.0, Unit::Percent),
        ParamDesc::new(RELEASE, "release", "Release", 1.0, 10_000.0, 300.0, Unit::Ms),
        ParamDesc::new(GATE, "gate", "Gate", 0.0, 100.0, 0.0, Unit::Percent),
    ];
}

/// An ADSR envelope, 0 to 1: a straight attack, then a decay and a release that fall as a
/// capacitor does. It starts again from where it is when the gate opens again.
#[derive(Clone)]
pub struct Env {
    v: Values,
    rate: f64,
    level: f64,
    stage: Stage,
    open: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Idle,
    Attack,
    Decay,
    Release,
}

impl Default for Env {
    fn default() -> Self {
        Env { v: Values::new(env::PARAMS), rate: 48_000.0, level: 0.0, stage: Stage::Idle, open: false }
    }
}

impl Module for Env {
    fn prepare(&mut self, rate: f64) {
        self.rate = rate;
    }
    fn reset(&mut self) {
        (self.level, self.stage, self.open) = (0.0, Stage::Idle, false);
    }
    fn set(&mut self, id: u32, value: f64) {
        self.v.set(id, value);
    }
    fn run(&mut self, io: Io) {
        let per = |ms: f64| 1.0 / (ms * 0.001 * self.rate).max(1.0);
        let attack = per(self.v.get(env::ATTACK));
        // A capacitor's fall: within 0.1 % in the time set.
        let fall = |ms: f64| 1.0 - (-6.9 * per(ms)).exp();
        let (decay, release) = (fall(self.v.get(env::DECAY)), fall(self.v.get(env::RELEASE)));
        let sustain = self.v.get(env::SUSTAIN) / 100.0;
        let out = &mut io.ctl[0];
        for (k, o) in out.iter_mut().enumerate().take(io.n) {
            let open = self.v.at(io.mods, env::GATE, k) > GATE_ON;
            if open && !self.open {
                self.stage = Stage::Attack;
            } else if !open && self.open {
                self.stage = Stage::Release;
            }
            self.open = open;
            match self.stage {
                Stage::Attack => {
                    self.level += attack;
                    if self.level >= 1.0 {
                        self.level = 1.0;
                        self.stage = Stage::Decay;
                    }
                }
                Stage::Decay => self.level += decay * (sustain - self.level),
                Stage::Release => {
                    self.level -= release * self.level;
                    if self.level < 1e-5 {
                        self.level = 0.0;
                        self.stage = Stage::Idle;
                    }
                }
                Stage::Idle => {}
            }
            *o = self.level as f32;
        }
    }
    fn voice(&self) -> Box<dyn Module> {
        Box::new(self.clone())
    }
}

pub mod lfo_node {
    use super::{ParamDesc, Unit};
    pub const SHAPE: u32 = 0;
    pub const RATE: u32 = 1;
    pub const NOTE: u32 = 2;
    pub const PHASE: u32 = 3;
    pub const BIPOLAR: u32 = 4;
    pub const SHAPES: &[&str] = &["Sine", "Triangle", "Saw", "Square", "Random"];
    pub const PARAMS: &[ParamDesc] = &[
        ParamDesc::new(SHAPE, "shape", "Shape", 0.0, 4.0, 0.0, Unit::Choice(SHAPES)),
        ParamDesc::new(RATE, "rate", "Rate", 0.01, 50.0, 2.0, Unit::Hz),
        ParamDesc::new(NOTE, "note", "Note", 0.0, 12.0, 0.0, Unit::Choice(crate::fx::delay::NOTES)),
        ParamDesc::new(PHASE, "phase", "Phase", 0.0, 100.0, 0.0, Unit::Percent),
        ParamDesc::new(BIPOLAR, "bipolar", "Bipolar", 0.0, 1.0, 1.0, Unit::Toggle),
    ];
}

/// A slow oscillator, −1 to 1 (or 0 to 1), at a rate or a note of the tempo, locked to
/// the song while it plays (`lfo::Lfo`).
#[derive(Clone)]
pub struct LfoNode {
    v: Values,
    lfo: Lfo,
    rng: Noise32,
    held: f32,
    last: f64,
}

impl Default for LfoNode {
    fn default() -> Self {
        let mut l =
            LfoNode { v: Values::new(lfo_node::PARAMS), lfo: Lfo::default(), rng: Noise32(0x9e37_79b9), held: 0.0, last: 0.0 };
        l.lfo.set_rate(2.0);
        l
    }
}

impl Module for LfoNode {
    fn prepare(&mut self, rate: f64) {
        self.lfo.prepare(rate);
    }
    fn reset(&mut self) {
        self.lfo.phase = 0.0;
    }
    fn set(&mut self, id: u32, value: f64) {
        self.v.set(id, value);
        match id {
            lfo_node::RATE => self.lfo.set_rate(value),
            lfo_node::NOTE => self.lfo.set_note(value),
            _ => {}
        }
    }
    fn transport(&mut self, transport: &Transport) {
        self.lfo.transport(transport);
    }
    fn run(&mut self, io: Io) {
        let shape = self.v.get(lfo_node::SHAPE).round() as usize;
        let phase = self.v.get(lfo_node::PHASE) / 100.0;
        let bipolar = self.v.get(lfo_node::BIPOLAR) >= 0.5;
        let moving = self.v.moved(io.mods, lfo_node::RATE);
        let out = &mut io.ctl[0];
        for (k, o) in out.iter_mut().enumerate().take(io.n) {
            if moving && k % 16 == 0 {
                self.lfo.set_rate(self.v.at(io.mods, lfo_node::RATE, k));
            }
            let p = (self.lfo.tick() + phase).rem_euclid(1.0);
            let s = match shape {
                0 => lfo::shape_at(0, p),
                1 => lfo::shape_at(1, p),
                2 => 2.0 * p - 1.0,
                3 => lfo::shape_at(2, p),
                _ => {
                    if p < self.last {
                        self.held = self.rng.next();
                    }
                    self.held as f64
                }
            };
            self.last = p;
            *o = if bipolar { s as f32 } else { (0.5 + 0.5 * s) as f32 };
        }
        if moving {
            self.lfo.set_rate(self.v.get(lfo_node::RATE));
        }
    }
    fn voice(&self) -> Box<dyn Module> {
        Box::new(self.clone())
    }
}

pub mod random {
    use super::{ParamDesc, Unit};
    pub const RATE: u32 = 0;
    pub const NOTE: u32 = 1;
    pub const SMOOTH: u32 = 2;
    pub const PARAMS: &[ParamDesc] = &[
        ParamDesc::new(RATE, "rate", "Rate", 0.1, 50.0, 4.0, Unit::Hz),
        ParamDesc::new(NOTE, "note", "Note", 0.0, 12.0, 0.0, Unit::Choice(crate::fx::delay::NOTES)),
        ParamDesc::new(SMOOTH, "smooth", "Smooth", 0.0, 100.0, 0.0, Unit::Percent),
    ];
}

/// Sample and hold: a new random value −1 to 1 at each tick, held, smoothed if asked.
#[derive(Clone)]
pub struct Random {
    v: Values,
    lfo: Lfo,
    rng: Noise32,
    held: f32,
    now: f32,
    rate: f64,
    last: f64,
}

impl Default for Random {
    fn default() -> Self {
        let mut r = Random {
            v: Values::new(random::PARAMS),
            lfo: Lfo::default(),
            rng: Noise32(0x85eb_ca6b),
            held: 0.0,
            now: 0.0,
            rate: 48_000.0,
            last: 0.0,
        };
        r.lfo.set_rate(4.0);
        r
    }
}

impl Module for Random {
    fn prepare(&mut self, rate: f64) {
        self.rate = rate;
        self.lfo.prepare(rate);
    }
    fn reset(&mut self) {
        self.lfo.phase = 0.0;
    }
    fn set(&mut self, id: u32, value: f64) {
        self.v.set(id, value);
        match id {
            random::RATE => self.lfo.set_rate(value),
            random::NOTE => self.lfo.set_note(value),
            _ => {}
        }
    }
    fn transport(&mut self, transport: &Transport) {
        self.lfo.transport(transport);
    }
    fn run(&mut self, io: Io) {
        let smooth = self.v.get(random::SMOOTH) / 100.0;
        let p = pole(smooth * self.lfo.period(), self.rate);
        let out = &mut io.ctl[0];
        for o in out.iter_mut().take(io.n) {
            let ph = self.lfo.tick();
            if ph < self.last {
                self.held = self.rng.next();
            }
            self.last = ph;
            self.now = self.held + p * (self.now - self.held);
            *o = self.now;
        }
    }
    fn voice(&self) -> Box<dyn Module> {
        Box::new(self.clone())
    }
}

pub mod slew {
    use super::{ParamDesc, Unit};
    pub const INPUT: u32 = 0;
    pub const RISE: u32 = 1;
    pub const FALL: u32 = 2;
    pub const PARAMS: &[ParamDesc] = &[
        ParamDesc::new(INPUT, "input", "In", -100.0, 100.0, 0.0, Unit::Percent),
        ParamDesc::new(RISE, "rise", "Rise", 0.1, 5_000.0, 50.0, Unit::Ms),
        ParamDesc::new(FALL, "fall", "Fall", 0.1, 5_000.0, 50.0, Unit::Ms),
    ];
}

/// What lands on its In, followed slowly: up as fast as Rise, down as Fall. A glide, or a
/// stepped control made smooth.
#[derive(Clone)]
pub struct Slew {
    v: Values,
    rate: f64,
    now: f32,
}

impl Default for Slew {
    fn default() -> Self {
        Slew { v: Values::new(slew::PARAMS), rate: 48_000.0, now: 0.0 }
    }
}

impl Module for Slew {
    fn prepare(&mut self, rate: f64) {
        self.rate = rate;
    }
    fn reset(&mut self) {
        self.now = 0.0;
    }
    fn set(&mut self, id: u32, value: f64) {
        self.v.set(id, value);
    }
    fn run(&mut self, io: Io) {
        let (up, down) = (pole(self.v.get(slew::RISE) * 0.001, self.rate), pole(self.v.get(slew::FALL) * 0.001, self.rate));
        let out = &mut io.ctl[0];
        for (k, o) in out.iter_mut().enumerate().take(io.n) {
            let target = (self.v.at(io.mods, slew::INPUT, k) / 100.0) as f32;
            let p = if target > self.now { up } else { down };
            self.now = target + p * (self.now - target);
            *o = self.now;
        }
    }
    fn voice(&self) -> Box<dyn Module> {
        Box::new(self.clone())
    }
}

pub mod follower {
    use super::{ParamDesc, Unit};
    pub const ATTACK: u32 = 0;
    pub const RELEASE: u32 = 1;
    pub const FLOOR: u32 = 2;
    pub const PARAMS: &[ParamDesc] = &[
        ParamDesc::new(ATTACK, "attack", "Attack", 0.1, 500.0, 5.0, Unit::Ms),
        ParamDesc::new(RELEASE, "release", "Release", 1.0, 5_000.0, 120.0, Unit::Ms),
        ParamDesc::new(FLOOR, "floor", "Floor", -90.0, -12.0, -60.0, Unit::Db),
    ];
}

/// The level of what comes in as a control, 0 at its floor to 1 at 0 dB, as a meter
/// follows it: a duck, a wah that opens as hard as the strings are hit.
#[derive(Clone)]
pub struct Follower {
    v: Values,
    rate: f64,
    level: f32,
}

impl Default for Follower {
    fn default() -> Self {
        Follower { v: Values::new(follower::PARAMS), rate: 48_000.0, level: 0.0 }
    }
}

impl Module for Follower {
    fn prepare(&mut self, rate: f64) {
        self.rate = rate;
    }
    fn reset(&mut self) {
        self.level = 0.0;
    }
    fn set(&mut self, id: u32, value: f64) {
        self.v.set(id, value);
    }
    fn run(&mut self, io: Io) {
        let up = pole(self.v.get(follower::ATTACK) * 0.001, self.rate);
        let down = pole(self.v.get(follower::RELEASE) * 0.001, self.rate);
        let floor = self.v.get(follower::FLOOR) as f32;
        let [ol, or] = io.out;
        let out = &mut io.ctl[0];
        for k in 0..io.n {
            let x = io.input[0][k].abs().max(io.input[1][k].abs());
            let p = if x > self.level { up } else { down };
            self.level = flush(x + p * (self.level - x));
            let db = 20.0 * self.level.max(1e-9).log10();
            out[k] = ((db - floor) / -floor).clamp(0.0, 1.0);
            // It passes what it hears, so that it can sit in a way.
            ol[k] = io.input[0][k];
            or[k] = io.input[1][k];
        }
    }
    fn voice(&self) -> Box<dyn Module> {
        Box::new(self.clone())
    }
}

pub mod voices {
    use super::{ParamDesc, Unit};
    pub const SPREAD: u32 = 0;
    pub const PARAMS: &[ParamDesc] = &[ParamDesc::new(SPREAD, "spread", "Spread", 0.0, 100.0, 0.0, Unit::Percent)];
}

pub mod midi_in {
    use super::{ParamDesc, Unit};
    pub const CHANNEL: u32 = 0;
    pub const CHANNELS: &[&str] = &["All", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16"];
    pub const PARAMS: &[ParamDesc] = &[ParamDesc::new(CHANNEL, "channel", "Channel", 0.0, 16.0, 0.0, Unit::Choice(CHANNELS))];
}

pub mod midi_cv {
    use super::{ParamDesc, Unit};
    pub const VOICES: u32 = 0;
    pub const GLIDE: u32 = 1;
    pub const BEND: u32 = 2;
    pub const MOST_VOICES: usize = 16;
    pub const VOICE_NAMES: &[&str] = &["Mono", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16"];
    pub const PARAMS: &[ParamDesc] = &[
        ParamDesc::new(VOICES, "voices", "Voices", 0.0, 15.0, 0.0, Unit::Choice(VOICE_NAMES)),
        ParamDesc::new(GLIDE, "glide", "Glide", 0.0, 2_000.0, 0.0, Unit::Ms),
        ParamDesc::new(BEND, "bend", "Bend range", 0.0, 24.0, 2.0, Unit::Semitones),
    ];
    /// Its controls out, in order.
    pub const PITCH: usize = 0;
    pub const GATE: usize = 1;
    pub const VELOCITY: usize = 2;
    pub const WHEEL: usize = 3;
    pub const PRESSURE: usize = 4;
}

pub mod sequencer {
    use super::{ParamDesc, Unit};
    pub const STEPS: u32 = 0;
    pub const NOTE: u32 = 1;
    pub const GATE: u32 = 2;
    pub const SWING: u32 = 3;
    /// The steps' pitches from here, then whether each plays.
    pub const PITCH_1: u32 = 4;
    pub const ON_1: u32 = PITCH_1 + MOST_STEPS as u32;
    pub const MOST_STEPS: usize = 16;
    pub const STEP_COUNTS: &[&str] = &["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16"];
    macro_rules! steps {
        ($($n:literal),*) => {
            &[
                ParamDesc::new(STEPS, "steps", "Steps", 0.0, 15.0, 7.0, Unit::Choice(STEP_COUNTS)),
                ParamDesc::new(NOTE, "note", "Each", 1.0, 12.0, 3.0, Unit::Choice(crate::fx::delay::NOTES)),
                ParamDesc::new(GATE, "gate", "Gate", 5.0, 100.0, 50.0, Unit::Percent),
                ParamDesc::new(SWING, "swing", "Swing", 0.0, 75.0, 0.0, Unit::Percent),
                $(ParamDesc { group: "Pitch", ..ParamDesc::new(PITCH_1 + $n - 1, concat!("pitch_", $n), concat!("Step ", $n), -24.0, 24.0, 0.0, Unit::Semitones) },)*
                $(ParamDesc { group: "Plays", ..ParamDesc::new(ON_1 + $n - 1, concat!("on_", $n), concat!("Step ", $n), 0.0, 1.0, 1.0, Unit::Toggle) },)*
            ]
        };
    }
    pub const PARAMS: &[ParamDesc] = steps!(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16);
}

/// A step sequencer on the song's grid: a pitch (octaves from middle C) and a gate out, a
/// step each note value. While the song plays it follows its beat, so it starts with the
/// bar; while it stands it runs on at the tempo.
#[derive(Clone)]
pub struct Sequencer {
    v: Values,
    rate: f64,
    transport: Transport,
    /// Quarter notes since the stretch began, while it stands.
    free: f64,
    at: f64,
}

impl Default for Sequencer {
    fn default() -> Self {
        Sequencer { v: Values::new(sequencer::PARAMS), rate: 48_000.0, transport: Transport::default(), free: 0.0, at: 0.0 }
    }
}

impl Module for Sequencer {
    fn prepare(&mut self, rate: f64) {
        self.rate = rate;
    }
    fn reset(&mut self) {
        self.free = 0.0;
    }
    fn set(&mut self, id: u32, value: f64) {
        self.v.set(id, value);
    }
    fn transport(&mut self, transport: &Transport) {
        self.transport = *transport;
    }
    fn run(&mut self, io: Io) {
        use sequencer::*;
        let steps = (self.v.get(STEPS).round() as usize + 1).clamp(1, MOST_STEPS);
        let note = crate::fx::delay::QUARTERS[(self.v.get(NOTE).round().max(1.0) as usize).min(12)];
        let swing = self.v.get(SWING) / 100.0;
        let per_frame = self.transport.bpm / 60.0 / self.rate;
        let start = if self.transport.playing { self.transport.beat } else { self.free };
        for k in 0..io.n {
            let beat = start + k as f64 * per_frame;
            // Swing holds back every second step by part of a step.
            let pair = (beat / (2.0 * note)).floor();
            let into = beat - pair * 2.0 * note;
            let late = note * (1.0 + swing * 0.5);
            let (second, from) = if into >= late { (1.0, late) } else { (0.0, 0.0) };
            let len = if second > 0.0 { 2.0 * note - late } else { late };
            let n = (pair * 2.0 + second) as i64;
            let step = n.rem_euclid(steps as i64) as u32;
            let frac = (into - from) / len.max(1e-9);
            let gate = self.v.at(io.mods, GATE, k) / 100.0;
            let on = self.v.get(ON_1 + step) >= 0.5 && frac < gate;
            io.ctl[0][k] = (self.v.at(io.mods, PITCH_1 + step, k) / 12.0) as f32;
            io.ctl[1][k] = if on { 1.0 } else { 0.0 };
            self.at = beat;
        }
        self.free = if self.transport.playing { self.at } else { start + io.n as f64 * per_frame };
        // The next stretch, while playing, is told where the song is.
        if self.transport.playing {
            self.transport.beat = start + io.n as f64 * per_frame;
        }
    }
    fn voice(&self) -> Box<dyn Module> {
        Box::new(self.clone())
    }
}

pub mod quantize {
    use super::{ParamDesc, Unit};
    pub const INPUT: u32 = 0;
    pub const ROOT: u32 = 1;
    pub const SCALE: u32 = 2;
    pub const ROOTS: &[&str] = &["The song's", "C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B"];
    pub const SCALES: &[&str] = &[
        "The song's",
        "Major",
        "Minor",
        "Dorian",
        "Phrygian",
        "Lydian",
        "Mixolydian",
        "Harmonic minor",
        "Major pentatonic",
        "Minor pentatonic",
        "Blues",
        "Chromatic",
    ];
    /// The pitch classes above the root of each of `SCALES` but the song's, a bit each.
    pub const MASKS: [u16; 11] = [
        0b1010_1011_0101,
        0b0101_1010_1101,
        0b0110_1010_1101,
        0b0101_1010_1011,
        0b1010_1101_0101,
        0b0110_1011_0101,
        0b1001_1010_1101,
        0b0010_1001_0101,
        0b0100_1010_1001,
        0b0100_1110_1001,
        0b1111_1111_1111,
    ];
    pub const PARAMS: &[ParamDesc] = &[
        ParamDesc::new(INPUT, "input", "Input", -48.0, 48.0, 0.0, Unit::Semitones),
        ParamDesc::new(ROOT, "root", "Root", 0.0, 12.0, 0.0, Unit::Choice(ROOTS)),
        ParamDesc::new(SCALE, "scale", "Scale", 0.0, 11.0, 0.0, Unit::Choice(SCALES)),
    ];
}

/// A pitch in (its Input, moved by a pitch cable) put on the nearest note of a key: the
/// song's where it has one (C major where it has none), or one chosen. Out in octaves.
#[derive(Clone)]
pub struct Quantize {
    v: Values,
    key: Option<(u8, u16)>,
}

impl Default for Quantize {
    fn default() -> Self {
        Quantize { v: Values::new(quantize::PARAMS), key: None }
    }
}

/// `semitones` (from middle C) on the nearest pitch whose class is in `mask` above `root`;
/// the lower of two as near.
pub fn quantized(semitones: f64, root: u8, mask: u16) -> f64 {
    let mask = if mask & 0xfff == 0 { 0xfff } else { mask };
    let near = semitones.round() as i64;
    for d in 0..12i64 {
        for p in [near - d, near + d] {
            let class = (p - root as i64).rem_euclid(12);
            if mask & (1 << class) != 0 {
                return p as f64;
            }
        }
    }
    near as f64
}

impl Module for Quantize {
    fn prepare(&mut self, _: f64) {}
    fn reset(&mut self) {}
    fn set(&mut self, id: u32, value: f64) {
        self.v.set(id, value);
    }
    fn transport(&mut self, transport: &Transport) {
        self.key = transport.key;
    }
    fn run(&mut self, io: Io) {
        use quantize::*;
        let (song_root, song_mask) = self.key.unwrap_or((0, MASKS[0]));
        let root = match self.v.get(ROOT).round() as u8 {
            0 => song_root,
            r => r - 1,
        };
        let mask = match self.v.get(SCALE).round() as usize {
            0 => song_mask,
            s => MASKS[(s - 1).min(MASKS.len() - 1)],
        };
        for k in 0..io.n {
            io.ctl[0][k] = (quantized(self.v.at(io.mods, INPUT, k), root, mask) / 12.0) as f32;
        }
    }
    fn voice(&self) -> Box<dyn Module> {
        Box::new(self.clone())
    }
}

pub mod cv_midi {
    use super::{ParamDesc, Unit};
    pub const PITCH: u32 = 0;
    pub const GATE: u32 = 1;
    pub const VELOCITY: u32 = 2;
    pub const CHANNEL: u32 = 3;
    pub const CHANNELS: &[&str] = &["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16"];
    pub const PARAMS: &[ParamDesc] = &[
        ParamDesc::new(PITCH, "pitch", "Pitch", -48.0, 48.0, 0.0, Unit::Semitones),
        ParamDesc::new(GATE, "gate", "Gate", 0.0, 100.0, 0.0, Unit::Percent),
        ParamDesc::new(VELOCITY, "velocity", "Velocity", 1.0, 127.0, 100.0, Unit::Q),
        ParamDesc::new(CHANNEL, "channel", "Channel", 0.0, 15.0, 0.0, Unit::Choice(CHANNELS)),
    ];
}

pub mod midi_out {
    use super::ParamDesc;
    pub const PARAMS: &[ParamDesc] = &[];
}

/// The Modular's nodes, offered on a board and by the palette; the board runs MIDI in, MIDI
/// to CV and Voices itself.
pub const NODES: &[Builtin] = &[
    Builtin { name: "osc", title: "Osc", params: osc::PARAMS, make: || Box::new(super::board::Inert) },
    Builtin { name: "noise", title: "Noise", params: noise::PARAMS, make: || Box::new(super::board::Inert) },
    Builtin { name: "filter", title: "Filter", params: filter::PARAMS, make: || Box::new(super::board::Inert) },
    Builtin { name: "vca", title: "VCA", params: vca::PARAMS, make: || Box::new(super::board::Inert) },
    Builtin { name: "env", title: "Env", params: env::PARAMS, make: || Box::new(super::board::Inert) },
    Builtin { name: "lfo", title: "LFO", params: lfo_node::PARAMS, make: || Box::new(super::board::Inert) },
    Builtin { name: "random", title: "Random", params: random::PARAMS, make: || Box::new(super::board::Inert) },
    Builtin { name: "slew", title: "Slew", params: slew::PARAMS, make: || Box::new(super::board::Inert) },
    Builtin { name: "follower", title: "Follower", params: follower::PARAMS, make: || Box::new(super::board::Inert) },
    Builtin { name: "voices", title: "Voices", params: voices::PARAMS, make: || Box::new(super::board::Inert) },
    Builtin { name: "midi_in", title: "MIDI in", params: midi_in::PARAMS, make: || Box::new(super::board::Inert) },
    Builtin { name: "midi_cv", title: "MIDI to CV", params: midi_cv::PARAMS, make: || Box::new(super::board::Inert) },
    Builtin { name: "sequencer", title: "Sequencer", params: sequencer::PARAMS, make: || Box::new(super::board::Inert) },
    Builtin { name: "quantize", title: "Quantize", params: quantize::PARAMS, make: || Box::new(super::board::Inert) },
    Builtin { name: "cv_midi", title: "CV to MIDI", params: cv_midi::PARAMS, make: || Box::new(super::board::Inert) },
    Builtin { name: "midi_out", title: "MIDI out", params: midi_out::PARAMS, make: || Box::new(super::board::Inert) },
];

/// A node of these by its name, to run.
pub fn module(name: &str) -> Option<Box<dyn Module>> {
    Some(match name {
        "osc" => Box::new(Osc::default()),
        "noise" => Box::new(NoiseSource::default()),
        "filter" => Box::new(Filter::default()),
        "vca" => Box::new(Vca::default()),
        "env" => Box::new(Env::default()),
        "lfo" => Box::new(LfoNode::default()),
        "random" => Box::new(Random::default()),
        "slew" => Box::new(Slew::default()),
        "follower" => Box::new(Follower::default()),
        "sequencer" => Box::new(Sequencer::default()),
        "quantize" => Box::new(Quantize::default()),
        _ => return None,
    })
}
