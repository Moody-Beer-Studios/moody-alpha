//! The slow oscillator the modulation effects share (chorus, flanger, phaser, vibrato,
//! tremolo): a phase that turns at a rate in hertz, or once a note value at the tempo. With
//! a note set and the song playing, the phase is taken from where the song is, so that a
//! tremolo of 1/8 lands on the eighths however the song was started.

use super::delay::{NOTES, time_ms};
use crate::midi::Transport;
use std::f64::consts::TAU;

/// The shapes an oscillator can take.
pub const SHAPES: &[&str] = &["Sine", "Triangle", "Square"];

/// A square's edges are rounded by a tanh of this steepness, so that it does not click.
const SQUARE_STEEP: f64 = 6.0;

/// The phase, from 0 to 1, and how far it turns each frame.
#[derive(Clone, Copy, Debug)]
pub struct Lfo {
    pub phase: f64,
    step: f64,
    rate_hz: f64,
    note: f64,
    bpm: f64,
    frame_rate: f64,
}

impl Default for Lfo {
    fn default() -> Self {
        Self { phase: 0.0, step: 0.0, rate_hz: 1.0, note: 0.0, bpm: 120.0, frame_rate: 48_000.0 }
    }
}

/// How many seconds one turn takes: the note's length at `bpm`, or one over the rate.
pub fn period_secs(note: f64, rate_hz: f64, bpm: f64) -> f64 {
    if note.round() > 0.0 { time_ms(note, 1.0, bpm) / 1000.0 } else { 1.0 / rate_hz.max(1e-3) }
}

/// The shape's value at a phase, from −1 to 1.
pub fn shape_at(shape: usize, phase: f64) -> f64 {
    let p = phase.rem_euclid(1.0);
    match shape {
        1 => 1.0 - 4.0 * (p - 0.25).abs().min((p - 1.25).abs()),
        2 => (SQUARE_STEEP * (TAU * p).sin()).tanh() / SQUARE_STEEP.tanh(),
        _ => (TAU * p).sin(),
    }
}

impl Lfo {
    pub fn prepare(&mut self, rate: f64) {
        self.frame_rate = rate;
        self.update();
    }

    pub fn set_rate(&mut self, hz: f64) {
        self.rate_hz = hz;
        self.update();
    }

    pub fn set_note(&mut self, note: f64) {
        self.note = note.round().clamp(0.0, (NOTES.len() - 1) as f64);
        self.update();
    }

    pub fn period(&self) -> f64 {
        period_secs(self.note, self.rate_hz, self.bpm)
    }

    fn update(&mut self) {
        self.step = 1.0 / (self.period() * self.frame_rate);
    }

    /// The next phase, after a frame.
    #[inline]
    pub fn tick(&mut self) -> f64 {
        let p = self.phase;
        self.phase += self.step;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        p
    }

    /// Follows the tempo; with a note set and the song playing, takes the phase from it.
    pub fn transport(&mut self, transport: &Transport) {
        if transport.bpm > 0.0 && transport.bpm != self.bpm {
            self.bpm = transport.bpm;
            self.update();
        }
        if transport.playing && self.note > 0.0 {
            let quarters = self.period() * self.bpm / 60.0;
            self.phase = (transport.beat / quarters).rem_euclid(1.0);
        }
    }
}

/// Above this the sound counts as playing, for a rise: −40 dB.
const ONSET_LEVEL: f32 = 0.01;

/// How far an effect has risen since the last note began, from 0 to 1, over `rise` seconds:
/// a vibrato or tremolo that comes in after the attack, as a player's hand would. The level
/// is followed quickly up and slowly down, and a rise starts again when it comes up past
/// −40 dB from below.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rise {
    level: f32,
    up: f32,
    down: f32,
    open: bool,
    at: f64,
    step: f64,
    secs: f64,
    rate: f64,
}

impl Rise {
    pub fn prepare(&mut self, rate: f64) {
        self.rate = rate;
        self.up = super::pole(0.001, rate);
        self.down = super::pole(0.1, rate);
        self.set(self.secs);
    }

    pub fn set(&mut self, secs: f64) {
        self.secs = secs.max(0.0);
        self.step = if self.secs > 0.0 { 1.0 / (self.secs * self.rate.max(1.0)) } else { 1.0 };
        if self.secs == 0.0 {
            self.at = 1.0;
        }
    }

    pub fn reset(&mut self) {
        self.level = 0.0;
        self.open = false;
        self.at = if self.secs > 0.0 { 0.0 } else { 1.0 };
    }

    /// Takes a frame's loudest side, gives how far it has risen.
    #[inline]
    pub fn next(&mut self, x: f32) -> f64 {
        let x = x.abs();
        let k = if x > self.level { self.up } else { self.down };
        self.level = super::flush(x + k * (self.level - x));
        let open = self.level > ONSET_LEVEL;
        if open && !self.open && self.secs > 0.0 {
            self.at = 0.0;
        }
        self.open = open;
        self.at = (self.at + self.step).min(1.0);
        // An ease-in, so that it comes in the way a hand starts to shake.
        self.at * self.at * (3.0 - 2.0 * self.at)
    }
}
