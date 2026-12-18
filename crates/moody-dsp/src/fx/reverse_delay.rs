//! A reverse delay: each slice of what is played, a note long, comes back backwards a slice
//! later, and its repeats stay backwards. A head reads the line from now back to where the
//! slice before began, twice as fast as time goes: over slice j it plays slice j − 1 from its
//! end to its start. Each end of a slice is faded (smooth), so the turn does not click. The
//! repeats are the reversed sound fed round a plain line of the same time, through the cuts:
//! fed back into the reverser instead, every other repeat would play forwards again.
//!
//! With a note set and the transport playing, the slices start on that note's grid.

use super::delay::{MOST_SECS, NOTES, hermite, mix_gains, time_ms};
use super::svf::{Coefs, FilterKind, Svf};
use super::{Fx, Glide, ParamDesc, Readout, Unit, flush};
use crate::midi::Transport;
use std::f64::consts::PI;
use std::sync::Arc;

pub const NOTE: u32 = 0;
pub const TIME: u32 = 1;
pub const FEEDBACK: u32 = 2;
pub const SMOOTH: u32 = 3;
pub const MODE: u32 = 4;
pub const LOW_CUT: u32 = 5;
pub const HIGH_CUT: u32 = 6;
pub const MIX: u32 = 7;

pub const MODES: &[&str] = &["Stereo", "Ping-pong"];
pub const LOW_CUT_OFF_HZ: f64 = 20.0;
pub const HIGH_CUT_OFF_HZ: f64 = 20_000.0;
/// The longest slice, seconds: the reverser's line holds two.
pub const MOST_SLICE_SECS: f64 = MOST_SECS / 2.0;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(NOTE, "note", "Note", 0.0, 12.0, 9.0, Unit::Choice(NOTES)),
    ParamDesc::new(TIME, "time", "Time", 20.0, MOST_SLICE_SECS * 1000.0, 500.0, Unit::Ms),
    ParamDesc::new(FEEDBACK, "feedback", "Feedback", 0.0, 95.0, 40.0, Unit::Percent),
    ParamDesc::new(SMOOTH, "smooth", "Smooth", 5.0, 50.0, 25.0, Unit::Percent),
    ParamDesc::new(MODE, "mode", "Mode", 0.0, 1.0, 0.0, Unit::Choice(MODES)),
    ParamDesc::new(LOW_CUT, "low_cut", "Low cut", LOW_CUT_OFF_HZ, 2000.0, LOW_CUT_OFF_HZ, Unit::Hz),
    ParamDesc::new(HIGH_CUT, "high_cut", "High cut", 1000.0, HIGH_CUT_OFF_HZ, 9000.0, Unit::Hz),
    ParamDesc::new(MIX, "mix", "Mix", 0.0, 100.0, 40.0, Unit::Percent),
];

/// The readout's value: the slice's length now, milliseconds (the note's at the tempo).
pub const TIME_MS: usize = 0;

/// The slice's length, milliseconds, held to what the line holds.
pub fn slice_ms(note: f64, ms: f64, bpm: f64) -> f64 {
    time_ms(note, ms, bpm).clamp(20.0, MOST_SLICE_SECS * 1000.0)
}

/// The fade at a place `p` (0 to 1) through a slice whose ends are faded over `smooth` of it
/// each: a raised cosine up, flat, and down.
pub fn fade(p: f64, smooth: f64) -> f32 {
    let edge = (smooth / 2.0).clamp(0.01, 0.5);
    let ramp = |u: f64| 0.5 - 0.5 * (PI * u.clamp(0.0, 1.0)).cos();
    (ramp(p / edge) * ramp((1.0 - p) / edge)) as f32
}

pub struct ReverseDelay {
    rate: f64,
    note: f64,
    ms: f64,
    bpm: f64,
    smooth: f64,
    pingpong: bool,
    low_hz: f64,
    high_hz: f64,
    /// What came in, and the reversed sound going round.
    taken: [Vec<f32>; 2],
    echoes: [Vec<f32>; 2],
    at: usize,
    /// The slice's length in frames, and how far into it we are.
    slice: f64,
    into: f64,
    feedback: Glide,
    dry: Glide,
    wet: Glide,
    low: Coefs,
    high: Coefs,
    filters: [Svf; 4],
    readout: Arc<Readout>,
}

impl Default for ReverseDelay {
    fn default() -> Self {
        let value = |id: u32| PARAMS[id as usize].default;
        let (dry, wet) = mix_gains(value(MIX) / 100.0);
        let mut d = Self {
            rate: 48_000.0,
            note: value(NOTE),
            ms: value(TIME),
            bpm: 120.0,
            smooth: value(SMOOTH) / 100.0,
            pingpong: value(MODE) > 0.5,
            low_hz: value(LOW_CUT),
            high_hz: value(HIGH_CUT),
            taken: [Vec::new(), Vec::new()],
            echoes: [Vec::new(), Vec::new()],
            at: 0,
            slice: 0.0,
            into: 0.0,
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

impl ReverseDelay {
    /// The slice's length in frames as set now; a new length starts with the next slice.
    fn length(&self) -> f64 {
        (slice_ms(self.note, self.ms, self.bpm) / 1000.0 * self.rate).round()
    }

    fn update(&mut self) {
        self.readout.set(TIME_MS, slice_ms(self.note, self.ms, self.bpm) as f32);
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

impl Fx for ReverseDelay {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        let len = (MOST_SECS * rate) as usize + 8;
        for line in self.taken.iter_mut().chain(self.echoes.iter_mut()) {
            line.clear();
            line.resize(len, 0.0);
        }
        self.at = 0;
        self.feedback.prepare(rate);
        self.dry.prepare(rate);
        self.wet.prepare(rate);
        self.update();
        self.slice = self.length();
        self.into = 0.0;
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let len = self.taken[0].len();
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            if self.into >= self.slice {
                self.into -= self.slice;
                self.slice = self.length();
            }
            let p = self.into / self.slice;
            let w = fade(p, self.smooth);
            // Back by twice as far as we are into the slice: the slice before, from its end.
            let back = 2.0 * self.into + 1.0;
            let ra = w * hermite(&self.taken[0], self.at, back);
            let rb = w * hermite(&self.taken[1], self.at, back);
            let (dry, wet, fb) = (self.dry.next(), self.wet.next(), self.feedback.next());
            // The repeats: what was reversed a slice ago, and its repeats, through the cuts.
            let mut ka = hermite(&self.echoes[0], self.at, self.slice);
            let mut kb = hermite(&self.echoes[1], self.at, self.slice);
            if self.low != Coefs::THROUGH {
                ka = self.filters[0].tick(&self.low, ka);
                kb = self.filters[1].tick(&self.low, kb);
            }
            if self.high != Coefs::THROUGH {
                ka = self.filters[2].tick(&self.high, ka);
                kb = self.filters[3].tick(&self.high, kb);
            }
            let (ea, eb) = if self.pingpong { (ra + fb * kb, rb + fb * ka) } else { (ra + fb * ka, rb + fb * kb) };
            self.at = (self.at + 1) % len;
            self.taken[0][self.at] = *x;
            self.taken[1][self.at] = *y;
            self.echoes[0][self.at] = flush(ea);
            self.echoes[1][self.at] = flush(eb);
            self.into += 1.0;
            *x = dry * *x + wet * ea;
            *y = dry * *y + wet * eb;
        }
    }

    fn tail(&self) -> f64 {
        let fb = (self.feedback.now as f64).clamp(0.0, 0.95);
        let secs = slice_ms(self.note, self.ms, self.bpm) / 1000.0;
        let repeats = if fb > 0.0 { (0.001f64.ln() / fb.ln()).ceil() + 1.0 } else { 1.0 };
        // The slice still being played backwards, then its repeats.
        (secs * (repeats + 2.0)).min(60.0)
    }

    fn reset(&mut self) {
        for line in self.taken.iter_mut().chain(self.echoes.iter_mut()) {
            line.fill(0.0);
        }
        self.filters = [Svf::default(); 4];
        self.slice = self.length();
        self.into = 0.0;
        self.feedback.snap();
        self.dry.snap();
        self.wet.snap();
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            NOTE => self.note = value,
            TIME => self.ms = value,
            FEEDBACK => self.feedback.set((value / 100.0).clamp(0.0, 0.95) as f32),
            SMOOTH => self.smooth = (value / 100.0).clamp(0.05, 0.5),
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
        // On the note's grid while the song plays: the slice starts where a note would.
        if transport.playing && self.note.round() > 0.0 {
            let quarters = slice_ms(self.note, self.ms, self.bpm) / 60_000.0 * self.bpm;
            self.slice = self.length();
            self.into = (transport.beat / quarters).rem_euclid(1.0) * self.slice;
        }
    }

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }
}
