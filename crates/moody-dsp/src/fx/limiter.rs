//! A brick-wall limiter that looks ahead. Each sample asks for the gain that would put it
//! at the ceiling; the least of those over the look-ahead window, then averaged over the
//! same window, is a gain that falls smoothly before a peak arrives and is never above
//! what any sample in reach asked for, so the delayed signal times it stays under the
//! ceiling (the sliding minimum plus moving average of e.g. Sanfilippo's and
//! Giannoulis's look-ahead limiters; the window and the delay must be one sample apart,
//! `L` and `L - 1`). Release lets the gain back up with a one pole, never above that
//! average. A last clamp at the ceiling only catches rounding.
//!
//! It limits sample peaks, not true peaks between samples.

use super::{Fx, Glide, ParamDesc, Readout, Unit, pole};
use crate::db_to_gain;
use std::sync::Arc;

pub const INPUT: u32 = 0;
pub const CEILING: u32 = 1;
pub const RELEASE: u32 = 2;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(INPUT, "input", "Input gain", 0.0, 24.0, 0.0, Unit::Db),
    ParamDesc::new(CEILING, "ceiling", "Ceiling", -24.0, 0.0, -1.0, Unit::Db),
    ParamDesc::new(RELEASE, "release", "Release", 1.0, 1000.0, 60.0, Unit::Ms),
];

/// The readout's value: the most gain reduction in the last block, dB (0 or below).
pub const REDUCTION: usize = 0;

/// How far it looks ahead, which is also its latency.
pub const LOOKAHEAD_SECS: f64 = 0.0015;

pub struct Limiter {
    rate: f64,
    input: Glide,
    ceiling: f32,
    release_ms: f64,
    release: f32,
    /// The window, in samples; the delay is one less.
    len: usize,
    /// The input, delayed: frames written at `at`, read `len - 1` behind.
    delay: Vec<[f32; 2]>,
    at: usize,
    /// The sliding minimum: a queue of (sample number, gain) rising from front to back.
    queue: Vec<(u64, f32)>,
    front: usize,
    count: usize,
    /// The moving average of the minimum: the last `len` of them and their sum.
    held: Vec<f32>,
    sum: f64,
    since_sum: usize,
    n: u64,
    gain: f32,
    readout: Arc<Readout>,
}

impl Default for Limiter {
    fn default() -> Self {
        let mut l = Self {
            rate: 48_000.0,
            input: Glide::new(1.0),
            ceiling: db_to_gain(PARAMS[CEILING as usize].default),
            release_ms: PARAMS[RELEASE as usize].default,
            release: 0.0,
            len: 1,
            delay: Vec::new(),
            at: 0,
            queue: Vec::new(),
            front: 0,
            count: 0,
            held: Vec::new(),
            sum: 0.0,
            since_sum: 0,
            n: 0,
            gain: 1.0,
            readout: Arc::new(Readout::new(1, 0)),
        };
        l.prepare(48_000.0, 0);
        l
    }
}

impl Limiter {
    fn window(rate: f64) -> usize {
        (LOOKAHEAD_SECS * rate).round() as usize + 1
    }
}

impl Fx for Limiter {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        self.len = Self::window(rate);
        self.delay = vec![[0.0; 2]; (self.len - 1).max(1)];
        self.queue = vec![(0, 1.0); self.len + 1];
        self.held = vec![1.0; self.len];
        self.input.prepare(rate);
        self.release = pole(self.release_ms / 1000.0, rate);
        self.reset();
    }

    fn latency(&self) -> usize {
        self.len - 1
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let len = self.len;
        let cap = self.queue.len();
        let mut least = 1.0f32;
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            let gain_in = self.input.next();
            let (a, b) = (*x * gain_in, *y * gain_in);
            let peak = a.abs().max(b.abs());
            let wanted = if peak > self.ceiling { self.ceiling / peak } else { 1.0 };

            // The least gain asked for over the last `len` samples.
            while self.count > 0 && self.queue[(self.front + self.count - 1) % cap].1 >= wanted {
                self.count -= 1;
            }
            self.queue[(self.front + self.count) % cap] = (self.n, wanted);
            self.count += 1;
            while self.queue[self.front].0 + len as u64 <= self.n {
                self.front = (self.front + 1) % cap;
                self.count -= 1;
            }
            let min = self.queue[self.front].1;

            // Its average over the same window, the sum kept exact by adding it up afresh
            // every window.
            let slot = (self.n % len as u64) as usize;
            self.sum += min as f64 - self.held[slot] as f64;
            self.held[slot] = min;
            self.since_sum += 1;
            if self.since_sum >= len {
                self.sum = self.held.iter().map(|g| *g as f64).sum();
                self.since_sum = 0;
            }
            let smooth = ((self.sum / len as f64) as f32).min(1.0);

            self.gain = if smooth < self.gain { smooth } else { smooth + (self.gain - smooth) * self.release };

            // The frame that came in `len - 1` samples ago.
            let [da, db] = std::mem::replace(&mut self.delay[self.at], [a, b]);
            let out = if len == 1 { [a, b] } else { [da, db] };
            self.at = (self.at + 1) % self.delay.len();
            let c = self.ceiling;
            *x = (out[0] * self.gain).clamp(-c, c);
            *y = (out[1] * self.gain).clamp(-c, c);
            least = least.min(self.gain);
            self.n += 1;
        }
        self.readout.set(REDUCTION, 20.0 * least.max(1e-6).log10());
    }

    fn reset(&mut self) {
        self.delay.fill([0.0; 2]);
        self.at = 0;
        self.front = 0;
        self.count = 0;
        self.held.fill(1.0);
        self.sum = self.len as f64;
        self.since_sum = 0;
        self.n = 0;
        self.gain = 1.0;
        self.input.snap();
    }

    fn idle(&mut self) {
        self.readout.set(REDUCTION, 0.0);
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            INPUT => self.input.set(db_to_gain(value)),
            CEILING => self.ceiling = db_to_gain(value.min(0.0)),
            RELEASE => {
                self.release_ms = value.max(0.0);
                self.release = pole(self.release_ms / 1000.0, self.rate);
            }
            _ => {}
        }
    }

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }
}
