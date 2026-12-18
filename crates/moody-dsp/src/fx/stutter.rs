//! A stutter, a beat repeat: held, it catches the last note's worth of sound, on the grid of
//! that note while the song plays, and plays it again and again until it is let go; let go,
//! the sound goes through as it came. Each repeat sounds for the gate's part of the note, and
//! may fall in pitch (a tape stop) and fade. Hold is a switch, so automation plays it.

use super::{Fx, Glide, ParamDesc, Readout, Unit, flush};
use crate::midi::Transport;
use std::sync::Arc;

pub const HOLD: u32 = 0;
pub const NOTE: u32 = 1;
pub const GATE: u32 = 2;
pub const FALL: u32 = 3;
pub const FADE: u32 = 4;
pub const MIX: u32 = 5;

pub const NOTES: &[&str] = &["1/4", "1/4 T", "1/8", "1/8 T", "1/16", "1/16 T", "1/32", "1/32 T", "1/64"];
/// Each note's length in quarter notes, by its place in `NOTES`.
const QUARTERS: [f64; 9] = [1.0, 2.0 / 3.0, 0.5, 1.0 / 3.0, 0.25, 1.0 / 6.0, 0.125, 1.0 / 12.0, 0.0625];
pub const FALLS: &[&str] = &["Off", "−¼ st", "−½ st", "−1 st", "−2 st"];
/// How much lower each repeat is than the one before, semitones, by its place in `FALLS`.
const FALL_STEPS: [f64; 5] = [0.0, 0.25, 0.5, 1.0, 2.0];
/// No repeat falls further than this, semitones.
pub const LOWEST: f64 = 12.0;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(HOLD, "hold", "Hold", 0.0, 1.0, 0.0, Unit::Toggle),
    ParamDesc::new(NOTE, "note", "Note", 0.0, 8.0, 4.0, Unit::Choice(NOTES)),
    ParamDesc::new(GATE, "gate", "Gate", 10.0, 100.0, 80.0, Unit::Percent),
    ParamDesc::new(FALL, "fall", "Fall", 0.0, 4.0, 0.0, Unit::Choice(FALLS)),
    ParamDesc::new(FADE, "fade", "Fade", 0.0, 50.0, 0.0, Unit::Percent),
    ParamDesc::new(MIX, "mix", "Mix", 0.0, 100.0, 100.0, Unit::Percent),
];

/// The readout's values: 1 while it repeats, and how many repeats it has played.
pub const HELD: usize = 0;
pub const REPEATS: usize = 1;

/// The longest slice is a quarter note at 30 bpm.
const LINE_SECS: f64 = 2.5;
/// The fade at each end of what a repeat sounds, so that a cut does not click.
const EDGE_SECS: f64 = 0.002;

/// One note of `NOTES` at a tempo, in seconds.
pub fn note_secs(note: f64, bpm: f64) -> f64 {
    let quarters = QUARTERS[(note.round().max(0.0) as usize).min(QUARTERS.len() - 1)];
    (quarters * 60.0 / bpm.max(30.0)).min(LINE_SECS - 0.1)
}

/// How far repeat `k` (from 0) is moved, semitones, for the `FALL` value.
pub fn fallen(fall: f64, k: usize) -> f64 {
    -(FALL_STEPS[(fall.round().max(0.0) as usize).min(FALL_STEPS.len() - 1)] * k as f64).min(LOWEST)
}

pub struct Stutter {
    rate: f64,
    bpm: f64,
    playing: bool,
    /// The beat at the start of the block, and how far into the block we are.
    beat: f64,
    into_block: usize,
    note: f64,
    gate: f64,
    fall: f64,
    fade: f64,
    want: bool,
    lines: [Vec<f32>; 2],
    /// Frames written since the start.
    written: u64,
    /// Frames until the catch, once held and waiting for the grid.
    waiting: Option<u64>,
    /// Repeating: where the slice starts (frames written), how long it is, how far into
    /// this repeat, which repeat, and where the read is within the slice.
    holding: bool,
    start: u64,
    len: usize,
    age: usize,
    repeat: usize,
    read: f64,
    /// From the sound to the repeats and back.
    held: Glide,
    dry: Glide,
    wet: Glide,
    readout: Arc<Readout>,
}

impl Default for Stutter {
    fn default() -> Self {
        let value = |id: u32| PARAMS[id as usize].default;
        let mut s = Self {
            rate: 48_000.0,
            bpm: 120.0,
            playing: false,
            beat: 0.0,
            into_block: 0,
            note: value(NOTE),
            gate: value(GATE) / 100.0,
            fall: value(FALL),
            fade: value(FADE) / 100.0,
            want: false,
            lines: [Vec::new(), Vec::new()],
            written: 0,
            waiting: None,
            holding: false,
            start: 0,
            len: 0,
            age: 0,
            repeat: 0,
            read: 0.0,
            held: Glide::new(0.0),
            dry: Glide::new(0.0),
            wet: Glide::new(1.0),
            readout: Arc::new(Readout::new(2, 0)),
        };
        s.prepare(48_000.0, 0);
        s
    }
}

impl Stutter {
    /// Frames from now to the next start of the note's grid: none while the song is stopped.
    fn to_grid(&self) -> u64 {
        if !self.playing {
            return 0;
        }
        let quarters = QUARTERS[(self.note.round().max(0.0) as usize).min(QUARTERS.len() - 1)];
        let beat = self.beat + self.into_block as f64 / self.rate * self.bpm / 60.0;
        let into = (beat / quarters).rem_euclid(1.0);
        if !(1e-6..=1.0 - 1e-6).contains(&into) {
            return 0;
        }
        ((1.0 - into) * quarters * 60.0 / self.bpm * self.rate).round() as u64
    }

    fn catch(&mut self) {
        self.len = ((note_secs(self.note, self.bpm) * self.rate).round() as usize).max(16);
        self.start = self.written - self.len as u64;
        (self.holding, self.age, self.repeat, self.read) = (true, 0, 0, 0.0);
    }

    fn line_at(&self, at: f64, side: usize) -> f32 {
        let line = &self.lines[side];
        let n = line.len();
        let whole = at.floor();
        let frac = (at - whole) as f32;
        let i = (whole as u64 % n as u64) as usize;
        let (a, b) = (line[i], line[(i + 1) % n]);
        a + (b - a) * frac
    }

    /// The next frame of the repeats, both sides.
    fn repeat_frame(&mut self) -> (f32, f32) {
        if self.age >= self.len {
            (self.age, self.repeat, self.read) = (0, self.repeat + 1, 0.0);
        }
        let sounds = (self.gate * self.len as f64).round().max(1.0);
        let age = self.age as f64;
        self.age += 1;
        if age >= sounds {
            return (0.0, 0.0);
        }
        let edge = (EDGE_SECS * self.rate).min(sounds / 2.0).max(1.0);
        let window = ((age + 0.5) / edge).min((sounds - age - 0.5) / edge).clamp(0.0, 1.0) as f32;
        let gain = window * (1.0 - self.fade).powi(self.repeat as i32) as f32;
        let speed = 2f64.powf(fallen(self.fall, self.repeat) / 12.0);
        let at = self.start as f64 + self.read;
        self.read = (self.read + speed).min(self.len as f64 - 1.0);
        (gain * self.line_at(at, 0), gain * self.line_at(at, 1))
    }
}

impl Fx for Stutter {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        let len = (LINE_SECS * rate) as usize + 8;
        for line in &mut self.lines {
            line.clear();
            line.resize(len, 0.0);
        }
        self.held.prepare(rate);
        self.dry.prepare(rate);
        self.wet.prepare(rate);
        self.reset();
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = self.lines[0].len() as u64;
        self.into_block = 0;
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            if self.want && !self.holding {
                let left = match self.waiting {
                    Some(left) => left,
                    None => self.to_grid(),
                };
                if left == 0 {
                    self.waiting = None;
                    self.catch();
                    self.held.set(1.0);
                } else {
                    self.waiting = Some(left - 1);
                }
            }
            let at = (self.written % n) as usize;
            self.lines[0][at] = flush(*x);
            self.lines[1][at] = flush(*y);
            self.written += 1;
            self.into_block += 1;
            let held = self.held.next();
            let (dry, wet) = (self.dry.next(), self.wet.next());
            if self.holding || held > 0.0 {
                let (a, b) = if self.holding { self.repeat_frame() } else { (0.0, 0.0) };
                // Held, the repeats in place of the sound, as much as the mix says.
                let (ra, rb) = (dry * *x + wet * a, dry * *y + wet * b);
                *x = *x + held * (ra - *x);
                *y = *y + held * (rb - *y);
                if !self.want && held == 0.0 {
                    self.holding = false;
                }
            }
        }
        self.readout.set(HELD, if self.holding && self.want { 1.0 } else { 0.0 });
        self.readout.set(REPEATS, if self.holding { self.repeat as f32 + 1.0 } else { 0.0 });
    }

    fn tail(&self) -> f64 {
        0.0
    }

    fn reset(&mut self) {
        for line in &mut self.lines {
            line.fill(0.0);
        }
        self.written = self.lines[0].len() as u64;
        self.waiting = None;
        self.holding = false;
        self.held.set(if self.want { 1.0 } else { 0.0 });
        self.held.snap();
        self.dry.snap();
        self.wet.snap();
        self.readout.set(HELD, 0.0);
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            HOLD => {
                let want = value >= 0.5;
                if want != self.want {
                    self.want = want;
                    self.waiting = None;
                    if !want {
                        self.held.set(0.0);
                    }
                }
            }
            NOTE => self.note = value,
            GATE => self.gate = (value / 100.0).clamp(0.05, 1.0),
            FALL => self.fall = value,
            FADE => self.fade = (value / 100.0).clamp(0.0, 0.9),
            MIX => {
                // The dry sound under the repeats: none at 100 %.
                let mix = (value / 100.0).clamp(0.0, 1.0) as f32;
                self.dry.set(1.0 - mix);
                self.wet.set(mix);
            }
            _ => {}
        }
    }

    fn transport(&mut self, transport: &Transport) {
        self.playing = transport.playing;
        self.beat = transport.beat;
        if transport.bpm > 0.0 {
            self.bpm = transport.bpm;
        }
    }

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }
}
