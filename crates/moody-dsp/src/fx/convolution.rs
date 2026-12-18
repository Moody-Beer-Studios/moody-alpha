//! Convolution: what comes in, played through an impulse response, the sound of a space
//! (or a plate, or a cabinet) to one click.
//!
//! The responses are Moody's own, made when it is prepared: three rooms of noise dying away
//! at three rates in three bands (lows longest), each with early reflections and a build-up;
//! the Plate's response to a click; and a guitar cabinet's, from a chain of filters. Left
//! and right are responses of their own, so the sound is wide.
//!
//! Without latency: the first `HEAD` samples of the response are a direct convolution, the
//! rest two uniformly partitioned ones in the frequency domain (overlap-save), each block
//! as long as its partitions start late, so that every block's sound lands in time. Left
//! and right go through as one complex response (left + i·right), what comes in being real.
//!
//! A new response or stretch is made on the audio thread a little at a time: the wet sound
//! fades out over 20 ms, the partitions are made over the next few blocks, and it fades in
//! anew, the old tail gone. Length only fades the partitions it no longer reaches.

use super::plate::{self, Plate};
use super::reverb::{Line, default_of};
use super::svf::{Coefs, FilterKind, Svf};
use super::{Fx, Glide, ParamDesc, Readout, Unit, flush};
use crate::complex::Complex;
use crate::spectrum::Fft;
use std::sync::Arc;

pub const RESPONSE: u32 = 0;
pub const LENGTH: u32 = 1;
pub const STRETCH: u32 = 2;
pub const PREDELAY: u32 = 3;
pub const LOW_CUT: u32 = 4;
pub const HIGH_CUT: u32 = 5;
pub const WIDTH: u32 = 6;
pub const MIX: u32 = 7;

pub const RESPONSES: &[&str] = &["Room", "Hall", "Church", "Plate", "Cabinet", "File"];
/// The response that is the slot's file.
pub const FILE: usize = 5;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(RESPONSE, "response", "Response", 0.0, 5.0, 1.0, Unit::Choice(RESPONSES)),
    ParamDesc::new(LENGTH, "length", "Length", 10.0, 100.0, 100.0, Unit::Percent),
    ParamDesc::new(STRETCH, "stretch", "Stretch", 50.0, 150.0, 100.0, Unit::Percent),
    ParamDesc::new(PREDELAY, "predelay", "Pre-delay", 0.0, 250.0, 0.0, Unit::Ms),
    ParamDesc::new(LOW_CUT, "low_cut", "Low cut", 20.0, 1000.0, 100.0, Unit::Hz),
    ParamDesc::new(HIGH_CUT, "high_cut", "High cut", 1000.0, 20_000.0, 20_000.0, Unit::Hz),
    ParamDesc::new(WIDTH, "width", "Width", 0.0, 100.0, 100.0, Unit::Percent),
    ParamDesc::new(MIX, "mix", "Mix", 0.0, 100.0, 30.0, Unit::Percent),
];

/// The readout's values: how long the response plays now and in all, seconds, then its
/// peaks over its whole length, in `PEAKS` steps, the loudest 1.
pub const SECS: usize = 0;
pub const FULL_SECS: usize = 1;
pub const PEAKS_AT: usize = 2;
pub const PEAKS: usize = 96;

/// The rooms: seconds, the decay of lows, mids and highs, how far the early reflections
/// reach and how long the sound takes to build, ms.
const ROOMS: [(f64, [f64; 3], f64, f64); 3] =
    [(1.0, [0.75, 0.55, 0.3], 25.0, 4.0), (3.2, [2.6, 2.0, 1.1], 60.0, 15.0), (5.5, [4.8, 3.6, 1.8], 90.0, 30.0)];
const PLATE_SECS: f64 = 3.0;
const CABINET_SECS: f64 = 0.08;
/// Where the rooms' bands part, Hz.
const BANDS_HZ: [f64; 2] = [400.0, 4000.0];
const EARLY: usize = 10;
/// Each response's energy, a side: white noise through it comes out about this far under.
const ENERGY: f64 = 0.3;
const MOST_STRETCH: f64 = 1.5;
/// A file's response is cut to this, faded over its last tenth.
const MOST_FILE_SECS: f64 = 10.0;
const MOST_PREDELAY_SECS: f64 = 0.25;
/// The direct part, then the two partitioned ones: (block, where it starts).
const HEAD: usize = 128;
const STAGES: [(usize, usize); 2] = [(128, 128), (2048, 2048)];
/// The share of the length over which it fades out at its end.
const FADE: f64 = 0.3;
/// Partitions of the long stage made in one block while a response is made.
const BUDGET: usize = 12;

fn noise(seed: u32) -> impl FnMut() -> f32 {
    let mut x = seed;
    move || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// A room: noise in three bands, each dying at its rate, building up from the start, with
/// early reflections over it and the last tenth faded out.
fn room(rate: f64, (secs, t60, early_ms, build_ms): (f64, [f64; 3], f64, f64), seed: u32) -> Vec<f32> {
    let n = (secs * rate) as usize;
    let mut random = noise(seed);
    let q = std::f64::consts::FRAC_1_SQRT_2;
    let (low, high) =
        (Coefs::new(FilterKind::Lowpass, BANDS_HZ[0], q, 0.0, rate), Coefs::new(FilterKind::Highpass, BANDS_HZ[1], q, 0.0, rate));
    let (mut lows, mut highs) = (Svf::default(), Svf::default());
    let fall = t60.map(|t| 10f64.powf(-3.0 / (t * rate)) as f32);
    let mut level = [1.0f32; 3];
    let build = (-1000.0 / (build_ms * rate)).exp() as f32;
    let mut unbuilt = 1.0f32;
    let mut h: Vec<f32> = (0..n)
        .map(|i| {
            let w = random();
            let (lo, hi) = (lows.tick(&low, w), highs.tick(&high, w));
            let v = lo * level[0] + (w - lo - hi) * level[1] + hi * level[2];
            for (l, f) in level.iter_mut().zip(fall) {
                *l *= f;
            }
            unbuilt *= build;
            let end = ((n - i) as f32 / (0.1 * n as f32)).min(1.0);
            v * (1.0 - unbuilt) * end
        })
        .collect();
    for k in 0..EARLY {
        let at = ((early_ms / 1000.0 * rate) * (k as f64 + 0.5 + 0.5 * random() as f64) / EARLY as f64) as usize;
        let sign = if random() < 0.0 { -1.0 } else { 1.0 };
        h[at.min(n - 1)] += sign * 1.5 * (1.0 - k as f32 / (EARLY as f32 + 2.0));
    }
    h
}

/// The plate's response to a click.
fn plate_response(rate: f64) -> [Vec<f32>; 2] {
    let mut fx = Plate::default();
    fx.prepare(rate, 0);
    for (id, value) in [(plate::MIX, 100.0), (plate::LOW_CUT, 20.0), (plate::PREDELAY, 0.0), (plate::DECAY, 2.0)] {
        fx.set_param(id, value);
    }
    fx.reset();
    let n = (PLATE_SECS * rate) as usize;
    let mut l = vec![0.0; n];
    l[0] = 1.0;
    let mut r = l.clone();
    for (a, b) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
        fx.process(a, b);
    }
    for (i, (a, b)) in l.iter_mut().zip(r.iter_mut()).enumerate() {
        let end = ((n - i) as f32 / (0.1 * n as f32)).min(1.0);
        *a *= end;
        *b *= end;
    }
    [l, r]
}

/// A guitar cabinet: a click through its lows, its body, its presence and its steep top.
fn cabinet(rate: f64, presence_hz: f64) -> Vec<f32> {
    let n = (CABINET_SECS * rate) as usize;
    let chain = [
        Coefs::new(FilterKind::Highpass, 90.0, 0.9, 0.0, rate),
        Coefs::new(FilterKind::Bell, 120.0, 1.0, 5.0, rate),
        Coefs::new(FilterKind::Bell, presence_hz, 1.5, 4.0, rate),
        Coefs::new(FilterKind::Lowpass, 4500.0, 0.7, 0.0, rate),
        Coefs::new(FilterKind::Lowpass, 4500.0, 0.7, 0.0, rate),
    ];
    let mut states = [Svf::default(); 5];
    (0..n)
        .map(|i| {
            let mut v = if i == 0 { 1.0 } else { 0.0 };
            for (s, c) in states.iter_mut().zip(&chain) {
                v = s.tick(c, v);
            }
            v
        })
        .collect()
}

/// A file's response at `rate`: its first two channels (one for both sides), resampled,
/// cut to `MOST_FILE_SECS` and faded there.
fn file_response(channels: &[Vec<f32>], from: f64, rate: f64) -> [Vec<f32>; 2] {
    let Some(first) = channels.first() else { return [Vec::new(), Vec::new()] };
    let second = channels.get(1).unwrap_or(first);
    let ratio = from / rate;
    let whole = (first.len() as f64 / ratio) as usize;
    let n = whole.min((MOST_FILE_SECS * rate) as usize);
    let side = |c: &[f32]| -> Vec<f32> {
        (0..n)
            .map(|i| {
                let end = if n < whole { ((n - i) as f32 / (0.1 * n as f32)).min(1.0) } else { 1.0 };
                at(c, i as f64 * ratio) * end
            })
            .collect()
    };
    [side(first), side(second)]
}

/// Moody's responses at `rate`, then the file's (empty without one), each scaled to the
/// same energy.
fn responses(rate: f64, file: Option<&(Vec<Vec<f32>>, f64)>) -> Vec<[Vec<f32>; 2]> {
    let mut all: Vec<[Vec<f32>; 2]> =
        ROOMS.iter().map(|shape| [room(rate, *shape, 0x2545_f491), room(rate, *shape, 0x9e37_79b9)]).collect();
    all.push(plate_response(rate));
    all.push([cabinet(rate, 2000.0), cabinet(rate, 2400.0)]);
    all.push(file.map_or_else(|| [Vec::new(), Vec::new()], |(channels, from)| file_response(channels, *from, rate)));
    for [l, r] in &mut all {
        let energy: f64 = l.iter().chain(r.iter()).map(|v| (*v as f64).powi(2)).sum::<f64>() / 2.0;
        let scale = if energy > 1e-12 { (ENERGY / energy).sqrt() as f32 } else { 0.0 };
        l.iter_mut().chain(r.iter_mut()).for_each(|v| *v *= scale);
    }
    all
}

fn at(base: &[f32], pos: f64) -> f32 {
    let i = pos.floor() as usize;
    let frac = (pos - i as f64) as f32;
    match (base.get(i), base.get(i + 1)) {
        (Some(a), Some(b)) => a + (b - a) * frac,
        (Some(a), None) => *a * (1.0 - frac),
        _ => 0.0,
    }
}

/// One uniformly partitioned convolution of the response from `offset` on, in blocks of
/// `b`. Its spectra are kept in single precision. The cab shares it.
pub(crate) struct Stage {
    b: usize,
    offset: usize,
    fft: Fft,
    pub most: usize,
    parts: Vec<[f32; 2]>,
    pub gains: Vec<f32>,
    pub count: usize,
    /// The spectra of the blocks that came in, newest at `at`.
    fdl: Vec<[f32; 2]>,
    at: usize,
    input: Vec<[f32; 2]>,
    filled: usize,
    scratch: Vec<Complex>,
    acc: Vec<[f32; 2]>,
}

impl Stage {
    pub fn new(b: usize, offset: usize, most: usize) -> Self {
        let n = 2 * b;
        Self {
            b,
            offset,
            fft: Fft::new(n),
            most,
            parts: vec![[0.0; 2]; most * n],
            gains: vec![0.0; most],
            count: 0,
            fdl: vec![[0.0; 2]; most * n],
            at: 0,
            input: vec![[0.0; 2]; n],
            filled: 0,
            scratch: vec![Complex::default(); n],
            acc: vec![[0.0; 2]; n],
        }
    }

    pub fn clear(&mut self) {
        self.fdl.fill([0.0; 2]);
        self.input.fill([0.0; 2]);
        self.filled = 0;
    }

    /// Makes partition `j` from the response `h(n)` (left, right).
    pub fn make(&mut self, j: usize, h: &dyn Fn(usize) -> (f32, f32)) {
        let (b, n) = (self.b, 2 * self.b);
        for k in 0..n {
            let (l, r) = if k < b { h(self.offset + j * b + k) } else { (0.0, 0.0) };
            self.scratch[k] = Complex::new(l as f64, r as f64);
        }
        self.fft.run(&mut self.scratch);
        for (p, c) in self.parts[j * n..(j + 1) * n].iter_mut().zip(&self.scratch) {
            *p = [c.re as f32, c.im as f32];
        }
    }

    /// Takes one sample in; when a block is full, adds what it gives (left, right) to `out`
    /// from `start + offset` on, `start` being when the block began.
    fn push(&mut self, x: f32, now: usize, out: &mut [[f32; 2]]) {
        self.push_pair([x, 0.0], now, out);
    }

    /// Takes a pair in as one complex sample: through a response that is real (its right
    /// side 0), the left comes out on the left and the right on the right.
    pub fn push_pair(&mut self, x: [f32; 2], now: usize, out: &mut [[f32; 2]]) {
        let (b, n) = (self.b, 2 * self.b);
        self.input[b + self.filled] = x;
        self.filled += 1;
        if self.filled < b {
            return;
        }
        self.filled = 0;
        for (s, x) in self.scratch.iter_mut().zip(&self.input) {
            *s = Complex::new(x[0] as f64, x[1] as f64);
        }
        self.input.copy_within(b.., 0);
        if self.count == 0 {
            return;
        }
        self.fft.run(&mut self.scratch);
        self.at = (self.at + 1) % self.most;
        for (f, c) in self.fdl[self.at * n..(self.at + 1) * n].iter_mut().zip(&self.scratch) {
            *f = [c.re as f32, c.im as f32];
        }
        self.acc.fill([0.0; 2]);
        for j in 0..self.count {
            let g = self.gains[j];
            if g == 0.0 {
                continue;
            }
            let slot = (self.at + self.most - j) % self.most;
            let (x, h) = (&self.fdl[slot * n..(slot + 1) * n], &self.parts[j * n..(j + 1) * n]);
            for ((a, x), h) in self.acc.iter_mut().zip(x).zip(h) {
                a[0] += g * (x[0] * h[0] - x[1] * h[1]);
                a[1] += g * (x[0] * h[1] + x[1] * h[0]);
            }
        }
        // The inverse transform as the forward one of the conjugate.
        for (s, a) in self.scratch.iter_mut().zip(&self.acc) {
            *s = Complex::new(a[0] as f64, -a[1] as f64);
        }
        self.fft.run(&mut self.scratch);
        let (start, mask, scale) = (now + 1 - b + self.offset, out.len() - 1, 1.0 / n as f64);
        for (i, s) in self.scratch[b..].iter().enumerate() {
            let o = &mut out[(start + i) & mask];
            o[0] += (s.re * scale) as f32;
            o[1] -= (s.im * scale) as f32;
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Making {
    Done,
    /// Fading the wet sound out before the partitions change.
    Fading,
    /// Making the long stage's partitions, at this one.
    At(usize),
}

pub struct Convolution {
    rate: f64,
    /// The slot's file, as it came: its channels and their rate.
    file: Option<(Vec<Vec<f32>>, f64)>,
    bases: Vec<[Vec<f32>; 2]>,
    response: usize,
    stretch: f64,
    length: f64,
    predelay_ms: f64,
    low_cut: f64,
    high_cut: f64,
    making: Making,
    /// The response as it is being made and played: which, and stretched how far.
    playing: (usize, f64),
    head: [[f32; HEAD]; 2],
    history: [f32; HEAD],
    now: usize,
    stages: Vec<Stage>,
    out: Vec<[f32; 2]>,
    pre: Line,
    cuts: [Coefs; 2],
    cut_state: [[Svf; 2]; 2],
    open: Glide,
    width: Glide,
    mix: Glide,
    readout: Arc<Readout>,
}

impl Default for Convolution {
    fn default() -> Self {
        let value = |id: u32| default_of(PARAMS, id);
        let mut fx = Self {
            rate: 48_000.0,
            file: None,
            bases: Vec::new(),
            response: value(RESPONSE) as usize,
            stretch: value(STRETCH) / 100.0,
            length: value(LENGTH) / 100.0,
            predelay_ms: value(PREDELAY),
            low_cut: value(LOW_CUT),
            high_cut: value(HIGH_CUT),
            making: Making::Done,
            playing: (usize::MAX, 0.0),
            head: [[0.0; HEAD]; 2],
            history: [0.0; HEAD],
            now: 0,
            stages: Vec::new(),
            out: Vec::new(),
            pre: Line::new(2),
            cuts: [Coefs::THROUGH; 2],
            cut_state: Default::default(),
            open: Glide::new(1.0),
            width: Glide::new(1.0),
            mix: Glide::new((value(MIX) / 100.0) as f32),
            readout: Arc::new(Readout::new(PEAKS_AT + PEAKS, 0)),
        };
        fx.prepare(48_000.0, 0);
        fx
    }
}

impl Convolution {
    fn base(&self) -> &[Vec<f32>; 2] {
        &self.bases[self.playing.0.min(self.bases.len() - 1)]
    }

    /// Samples in the response as it plays, stretched, before its length cuts it.
    fn full(&self) -> usize {
        (self.base()[0].len() as f64 * self.playing.1) as usize
    }

    fn cut(&self) -> usize {
        (self.full() as f64 * self.length.clamp(0.0, 1.0)) as usize
    }

    /// Each partition's gain: whole up to where the fade at the end of the length starts,
    /// none after it.
    fn update_length(&mut self) {
        let (cut, full) = (self.cut() as f64, self.full());
        for stage in &mut self.stages {
            let parts = full.saturating_sub(stage.offset).div_ceil(stage.b).min(stage.most);
            stage.count = 0;
            for j in 0..stage.most {
                let middle = (stage.offset + j * stage.b + stage.b / 2) as f64;
                let gain = if j < parts { ((cut - middle) / (FADE * cut)).clamp(0.0, 1.0) as f32 } else { 0.0 };
                stage.gains[j] = gain;
                if gain > 0.0 {
                    stage.count = j + 1;
                }
            }
        }
        self.readout.set(SECS, (cut / self.rate) as f32);
    }

    fn update_cuts(&mut self) {
        let q = std::f64::consts::FRAC_1_SQRT_2;
        let rate = self.rate;
        self.cuts = [
            if self.low_cut > 20.5 { Coefs::new(FilterKind::Highpass, self.low_cut, q, 0.0, rate) } else { Coefs::THROUGH },
            if self.high_cut < 19_999.5 {
                Coefs::new(FilterKind::Lowpass, self.high_cut.min(0.45 * rate), q, 0.0, rate)
            } else {
                Coefs::THROUGH
            },
        ];
    }

    /// Starts making the response chosen: the head, the short stage and the readout now,
    /// the long stage's partitions from then on.
    fn begin(&mut self) {
        self.playing = (self.response.min(RESPONSES.len() - 1), self.stretch.clamp(0.5, MOST_STRETCH));
        let stretch = self.playing.1;
        let [l, r] = &self.bases[self.playing.0];
        let h = |n: usize| (at(l, n as f64 / stretch), at(r, n as f64 / stretch));
        let head = [std::array::from_fn(|k| h(k).0), std::array::from_fn(|k| h(k).1)];
        // The peaks for the picture, over the response before it is stretched.
        let len = l.len();
        let mut peaks = [0.0f32; PEAKS];
        for (p, peak) in peaks.iter_mut().enumerate() {
            let range = p * len / PEAKS..((p + 1) * len / PEAKS).max(p * len / PEAKS + 1).min(len);
            *peak = l[range.clone()].iter().chain(&r[range]).fold(0.0, |m, v| m.max(v.abs()));
        }
        let short = &mut self.stages[0];
        for j in 0..short.most {
            short.make(j, &h);
        }
        self.head = head;
        let loudest = peaks.iter().fold(1e-9f32, |m, p| m.max(*p));
        for (p, peak) in peaks.iter().enumerate() {
            self.readout.set(PEAKS_AT + p, peak / loudest);
        }
        self.readout.set(FULL_SECS, (self.full() as f64 / self.rate) as f32);
        self.update_length();
        self.making = Making::At(0);
    }

    /// Makes up to `budget` partitions of the long stage; when all are made, it plays.
    fn go_on(&mut self, budget: usize) {
        let Making::At(from) = self.making else { return };
        let full = self.full();
        let stretch = self.playing.1;
        let [l, r] = &self.bases[self.playing.0];
        let h = |n: usize| (at(l, n as f64 / stretch), at(r, n as f64 / stretch));
        let long = &mut self.stages[1];
        // All of it, so that a longer length later finds its partitions made.
        let parts = full.saturating_sub(long.offset).div_ceil(long.b).min(long.most);
        let to = (from + budget).min(parts);
        for j in from..to {
            long.make(j, &h);
        }
        if to < parts {
            self.making = Making::At(to);
            return;
        }
        self.clear();
        self.making = Making::Done;
        self.update_length();
        self.open.set(1.0);
    }

    fn clear(&mut self) {
        self.history = [0.0; HEAD];
        self.stages.iter_mut().for_each(Stage::clear);
        self.out.fill([0.0; 2]);
        self.pre.clear();
    }

    fn tick(&mut self, x: f32) -> [f32; 2] {
        let delay = (self.predelay_ms / 1000.0).clamp(0.0, MOST_PREDELAY_SECS) * self.rate;
        self.pre.write(x);
        let x = self.pre.read(delay.round());
        let i = self.now % HEAD;
        self.history[i] = x;
        let mut y = [0.0f32; 2];
        for k in 0..HEAD {
            let v = self.history[(i + HEAD - k) % HEAD];
            y[0] += self.head[0][k] * v;
            y[1] += self.head[1][k] * v;
        }
        let now = self.now;
        for stage in &mut self.stages {
            stage.push(x, now, &mut self.out);
        }
        let mask = self.out.len() - 1;
        let later = std::mem::take(&mut self.out[now & mask]);
        self.now = self.now.wrapping_add(1);
        let mut y = [flush(y[0] + later[0]), flush(y[1] + later[1])];
        for (c, coefs) in self.cuts.iter().enumerate() {
            if *coefs != Coefs::THROUGH {
                for (side, v) in y.iter_mut().enumerate() {
                    *v = self.cut_state[c][side].tick(coefs, *v);
                }
            }
        }
        y
    }
}

impl Fx for Convolution {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        self.bases = responses(rate, self.file.as_ref());
        let longest = self.bases.iter().map(|[l, _]| l.len()).max().unwrap_or(0);
        let most = (longest as f64 * MOST_STRETCH) as usize + 1;
        self.stages = STAGES
            .iter()
            .enumerate()
            .map(|(s, (b, offset))| {
                // The short stage reaches as far as the long one starts.
                let parts = if s == 0 { (STAGES[1].1 - offset) / b } else { most.saturating_sub(*offset).div_ceil(*b) };
                Stage::new(*b, *offset, parts.max(1))
            })
            .collect();
        self.out = vec![[0.0; 2]; (STAGES[1].0 + STAGES[1].1).next_power_of_two() * 2];
        self.pre = Line::new((MOST_PREDELAY_SECS * rate) as usize + 4);
        self.open.prepare(rate);
        self.width.prepare(rate);
        self.mix.prepare(rate);
        self.update_cuts();
        self.begin();
        self.go_on(usize::MAX);
        self.reset();
    }

    fn tail(&self) -> f64 {
        self.predelay_ms / 1000.0 + self.cut() as f64 / self.rate
    }

    fn take_file(&mut self, channels: Vec<Vec<f32>>, rate: f64) {
        self.file = Some((channels, rate));
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        if self.mix.still() && self.mix.now == 0.0 {
            return;
        }
        match self.making {
            Making::Fading if self.open.still() => self.begin(),
            Making::At(_) => self.go_on(BUDGET),
            _ => {}
        }
        let making = matches!(self.making, Making::At(_));
        let n = l.len().min(r.len());
        for i in 0..n {
            let (dry_l, dry_r) = (l[i], r[i]);
            let [wl, wr] = if making { [0.0; 2] } else { self.tick(0.5 * (dry_l + dry_r)) };
            let (open, width, mix) = (self.open.next(), self.width.next(), self.mix.next());
            let (mid, side) = (0.5 * (wl + wr) * open, 0.5 * (wl - wr) * width * open);
            l[i] = dry_l * (1.0 - mix) + (mid + side) * mix;
            r[i] = dry_r * (1.0 - mix) + (mid - side) * mix;
        }
    }

    fn reset(&mut self) {
        if self.making != Making::Done {
            if self.making == Making::Fading {
                self.begin();
            }
            self.go_on(usize::MAX);
        }
        self.clear();
        self.cut_state = Default::default();
        self.open.snap();
        self.width.snap();
        self.mix.snap();
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            RESPONSE => self.response = value.round().max(0.0) as usize,
            STRETCH => self.stretch = value / 100.0,
            LENGTH => {
                self.length = value / 100.0;
                if self.making == Making::Done {
                    self.update_length();
                }
            }
            PREDELAY => self.predelay_ms = value.max(0.0),
            LOW_CUT => self.low_cut = value,
            HIGH_CUT => self.high_cut = value,
            WIDTH => self.width.set((value / 100.0).clamp(0.0, 1.0) as f32),
            MIX => self.mix.set((value / 100.0).clamp(0.0, 1.0) as f32),
            _ => {}
        }
        match id {
            RESPONSE | STRETCH if (self.response, self.stretch) != self.playing => {
                if self.making != Making::Fading {
                    self.making = Making::Fading;
                    self.open.set(0.0);
                }
            }
            LOW_CUT | HIGH_CUT => self.update_cuts(),
            _ => {}
        }
    }

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }
}
