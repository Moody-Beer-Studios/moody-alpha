//! A chorus: one to three copies of the sound, each read from a short line whose length a
//! slow oscillator moves, so that each is a little out of tune and time with the rest. The
//! right side's oscillators run a quarter turn apart from the left's, as far as the width
//! says, so it spreads. Tone tilts the copies darker (under 0) or thinner (over 0).

use super::delay::{NOTES, hermite, mix_gains};
use super::lfo::{Lfo, shape_at};
use super::{Fx, Glide, ParamDesc, Unit, flush, pole};
use crate::midi::Transport;

pub const NOTE: u32 = 0;
pub const RATE: u32 = 1;
pub const DEPTH: u32 = 2;
pub const VOICES: u32 = 3;
pub const DELAY: u32 = 4;
pub const TONE: u32 = 5;
pub const WIDTH: u32 = 6;
pub const MIX: u32 = 7;

pub const VOICE_COUNTS: &[&str] = &["1", "2", "3"];
/// How far a copy's time swings at 100 % depth, either way, milliseconds.
pub const MOST_SWING_MS: f64 = 5.0;
const LINE_MS: f64 = 60.0;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(NOTE, "note", "Note", 0.0, 12.0, 0.0, Unit::Choice(NOTES)),
    ParamDesc::new(RATE, "rate", "Rate", 0.05, 10.0, 0.8, Unit::Hz),
    ParamDesc::new(DEPTH, "depth", "Depth", 0.0, 100.0, 40.0, Unit::Percent),
    ParamDesc::new(VOICES, "voices", "Voices", 0.0, 2.0, 1.0, Unit::Choice(VOICE_COUNTS)),
    ParamDesc::new(DELAY, "delay", "Delay", 6.0, 30.0, 12.0, Unit::Ms),
    ParamDesc::new(TONE, "tone", "Tone", -100.0, 100.0, 0.0, Unit::Percent),
    ParamDesc::new(WIDTH, "width", "Width", 0.0, 100.0, 100.0, Unit::Percent),
    ParamDesc::new(MIX, "mix", "Mix", 0.0, 100.0, 50.0, Unit::Percent),
];

/// The one-pole tilt of the copies: a low-pass from 20 kHz down to 2 kHz under 0, a
/// high-pass from 20 Hz up to 800 Hz over 0. Gives (low-pass coefficient, high-pass
/// coefficient), either 0 when out of the way.
pub(crate) fn tilt(tone: f64, rate: f64) -> (f32, f32) {
    let c = |hz: f64| (-std::f64::consts::TAU * hz / rate).exp() as f32;
    if tone < -0.5 {
        (c(20_000.0 * (0.1f64).powf(-tone / 100.0)), 0.0)
    } else if tone > 0.5 {
        (0.0, c(20.0 * 40f64.powf(tone / 100.0)))
    } else {
        (0.0, 0.0)
    }
}

/// A short line, read at a moving time, shared by the chorus, the flanger and the vibrato.
#[derive(Clone, Debug, Default)]
pub(crate) struct Line {
    buf: Vec<f32>,
    at: usize,
}

impl Line {
    pub fn prepare(&mut self, secs: f64, rate: f64) {
        self.buf.clear();
        self.buf.resize((secs * rate) as usize + 8, 0.0);
        self.at = 0;
    }
    pub fn clear(&mut self) {
        self.buf.fill(0.0);
    }
    #[inline]
    pub fn push(&mut self, x: f32) {
        self.at = (self.at + 1) % self.buf.len();
        self.buf[self.at] = x;
    }
    /// `frames` back from the newest (0 is the newest, 1 the smallest read), between samples.
    #[inline]
    pub fn read(&self, frames: f64) -> f32 {
        hermite(&self.buf, self.at, frames + 1.0)
    }
}

pub struct Chorus {
    rate: f64,
    lfo: Lfo,
    depth: f64,
    voices: usize,
    delay_ms: f64,
    width: f64,
    lines: [Line; 2],
    lp: (f32, f32),
    tone_state: [[f32; 2]; 2],
    dry: Glide,
    wet: Glide,
    tone: f64,
    smooth_delay: f64,
    delay_pole: f32,
}

impl Default for Chorus {
    fn default() -> Self {
        let value = |id: u32| PARAMS[id as usize].default;
        let (dry, wet) = mix_gains(value(MIX) / 100.0);
        let mut c = Self {
            rate: 48_000.0,
            lfo: Lfo::default(),
            depth: value(DEPTH) / 100.0,
            voices: value(VOICES) as usize + 1,
            delay_ms: value(DELAY),
            width: value(WIDTH) / 100.0,
            lines: Default::default(),
            lp: (0.0, 0.0),
            tone_state: [[0.0; 2]; 2],
            dry: Glide::new(dry),
            wet: Glide::new(wet),
            tone: value(TONE),
            smooth_delay: value(DELAY),
            delay_pole: 0.0,
        };
        c.lfo.set_rate(value(RATE));
        c.prepare(48_000.0, 0);
        c
    }
}

impl Fx for Chorus {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        self.lfo.prepare(rate);
        for line in &mut self.lines {
            line.prepare(LINE_MS / 1000.0, rate);
        }
        self.dry.prepare(rate);
        self.wet.prepare(rate);
        self.lp = tilt(self.tone, rate);
        self.delay_pole = pole(0.05, rate);
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let ms = self.rate / 1000.0;
        let swing = self.depth * MOST_SWING_MS * ms;
        let n = self.voices;
        let gain = 1.0 / (n as f32).sqrt();
        let spread = 0.25 * self.width;
        let (lo, hi) = self.lp;
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            self.smooth_delay = self.delay_ms + (self.smooth_delay - self.delay_ms) * self.delay_pole as f64;
            let base = self.smooth_delay * ms;
            let phase = self.lfo.tick();
            self.lines[0].push(*x);
            self.lines[1].push(*y);
            let (mut a, mut b) = (0.0f32, 0.0f32);
            for v in 0..n {
                let offset = v as f64 / n as f64;
                a += self.lines[0].read(base + swing * shape_at(0, phase + offset));
                b += self.lines[1].read(base + swing * shape_at(0, phase + offset + spread));
            }
            let mut w = [a * gain, b * gain];
            for (side, s) in w.iter_mut().enumerate() {
                let st = &mut self.tone_state[side];
                if lo > 0.0 {
                    st[0] = flush(*s + lo * (st[0] - *s));
                    *s = st[0];
                }
                if hi > 0.0 {
                    st[1] = flush(*s + hi * (st[1] - *s));
                    *s -= st[1];
                }
            }
            let (dry, wet) = (self.dry.next(), self.wet.next());
            *x = dry * *x + wet * w[0];
            *y = dry * *y + wet * w[1];
        }
    }

    fn tail(&self) -> f64 {
        (self.delay_ms + MOST_SWING_MS) / 1000.0
    }

    fn reset(&mut self) {
        for line in &mut self.lines {
            line.clear();
        }
        self.tone_state = [[0.0; 2]; 2];
        self.smooth_delay = self.delay_ms;
        self.dry.snap();
        self.wet.snap();
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            NOTE => self.lfo.set_note(value),
            RATE => self.lfo.set_rate(value),
            DEPTH => self.depth = (value / 100.0).clamp(0.0, 1.0),
            VOICES => self.voices = value.round().clamp(0.0, 2.0) as usize + 1,
            DELAY => self.delay_ms = value.clamp(6.0, 30.0),
            TONE => {
                self.tone = value;
                self.lp = tilt(value, self.rate);
            }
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
