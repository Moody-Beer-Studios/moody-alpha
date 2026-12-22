//! Stretching what holds: a phase vocoder between the attacks, for a voice and for held
//! chords, where the stretcher's grains (`stretch`) repeat a little of the sound and are
//! heard to: a chord's notes have no period in common that a grain could be slid by.
//!
//! The sound is taken apart into its partials, frame by frame, and each is carried on at its
//! own pitch for as long as the map asks. Which partial leads is decided anew every frame:
//! from the loudest bin down, a bin takes its phase from itself a frame ago or from a louder
//! neighbour now, whichever is louder (Průša and Holighaus, "Phase Vocoder Done Right",
//! 2017), so that the bins of one partial stay together and it does not sound hollow.
//!
//! An attack is not made of partials, and would be smeared over a frame. So each is played
//! as it was: the phases begin anew at every attack as the source has them, for a while the
//! source runs on at its own speed, and into the next attack the sound is crossfaded to the
//! grains', which hold at it. What is too short between two attacks for a frame to see it
//! alone is the grains' altogether.
//!
//! Unlike grains this is sound of its own, made ahead of playing (`Made`) and then read as a
//! source is. What is made at a place depends on the attacks around it and on nothing else,
//! so any part made on its own is the whole's to the bit. The channels turn their partials
//! by the same angles, those of the guide, and so keep their phase to each other.

use crate::complex::Complex;
use crate::spectrum::Fft;
use crate::stretch::{Grains, Input, NEAR_ANCHOR, Stretcher, Wsola};
use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// Frames of the sound a step takes: an eighth, where the windows add up smoothly.
const STEPS: usize = 8;
/// Bins this far under a frame's loudest are only carried on (−100 dB).
const FAINT: f64 = 1e-5;
/// The crossfade to the grains before an attack, and how long before it that is done, seconds.
const FADE: f64 = 0.004;
const CLEAR: f64 = 0.002;
/// Frames made past the ends of the span, for a resampler to read into.
const PAST: i64 = 256;
/// How far back and on the nearest attack is looked for at first, seconds of source.
const LOOK: f64 = 5.0;

/// How the sound between attacks is stretched.
#[derive(Clone, Copy, Debug)]
pub struct Vocoder {
    /// How long a frame is, about (a power of two of samples), seconds: long enough to tell
    /// the partials apart, short enough for what they do meanwhile.
    pub window: f64,
    /// How long after an attack the source runs at its own speed, and how much of the sound
    /// before an attack is left out so that the frames do not hear it early: in halves of a
    /// frame.
    pub hold: f64,
    pub tail: f64,
    /// The least there is to stretch between two attacks, over a frame, seconds.
    pub shortest: f64,
    /// What plays the rest.
    pub grains: Wsola,
}

impl Vocoder {
    /// One voice: its partials are far apart and never still.
    pub const VOICE: Self = Self { window: 0.043, hold: 0.35, tail: 0.0, shortest: 0.02, grains: Wsola::VOICE };
    /// Chords that ring: a low one's partials are a few hertz apart, and hold.
    pub const CHORDS: Self = Self { window: 0.171, hold: 0.5, tail: 0.2, shortest: 0.05, grains: Wsola::GENERAL };

    fn len(&self, rate: f64) -> usize {
        1 << (self.window * rate).max(64.0).log2().round() as u32
    }
}

/// Stretched sound: what is heard from frame `from` on (an output position times the rate),
/// a vector a channel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Made {
    pub from: i64,
    pub channels: Vec<Vec<f32>>,
}

/// A place the sound begins anew, a frame of the output and the frame of the source heard
/// there: an attack, or an end of the source.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Strike {
    x: i64,
    s: i64,
    end: bool,
}

/// The strikes around the span: from the last at or before it to the first at or after it.
fn strikes(input: &Input, (lo, hi): (f64, f64)) -> Vec<Strike> {
    let (start, end) = input.ends;
    let strike = |x: f64, end: bool| {
        let frame = (x * input.rate).round() as i64;
        Strike { x: frame, s: frame + (((input.map)(x) - x) * input.rate).round() as i64, end }
    };
    // An attack on a point of the map is where the point is, as for the grains.
    let place = |u: f64| {
        let x = (input.inverse)(u);
        input.anchors.iter().copied().find(|p| (p - x).abs() <= NEAR_ANCHOR).unwrap_or(x)
    };
    let (mut from, mut to) = ((input.map)(lo - NEAR_ANCHOR), (input.map)(hi + NEAR_ANCHOR));
    let (first, last) = (from, to);
    let mut reach = LOOK;
    while from > start && !(input.attacks)(from, first).iter().any(|u| place(*u) <= lo) {
        from = (first - reach).max(start);
        reach *= 2.0;
    }
    reach = LOOK;
    while to < end && !(input.attacks)(last, to).iter().any(|u| place(*u) >= hi) {
        to = (last + reach).min(end);
        reach *= 2.0;
    }
    let mut all: Vec<Strike> = (input.attacks)(from, to).into_iter().map(|u| strike(place(u), false)).collect();
    // The ends of the source, where there is no attack on them.
    let near = (NEAR_ANCHOR * input.rate) as i64;
    let first = strike((input.inverse)(start), false);
    if from <= start && all.first().is_none_or(|a| a.x > first.x + near) {
        all.insert(0, first);
    }
    if to >= end {
        all.push(strike((input.inverse)(end), true));
    }
    all.dedup_by_key(|a| a.x);
    let (lo, hi) = ((lo * input.rate).floor() as i64, (hi * input.rate).ceil() as i64);
    let a = all.iter().rposition(|a| a.x <= lo).unwrap_or(0);
    let b = all.iter().position(|a| a.x >= hi).map_or(all.len(), |b| b + 1);
    all.drain(a..b.max(a)).collect()
}

/// The stretch of `span`'s output made: with room for a resampler at its ends.
fn made_span(input: &Input) -> (f64, f64) {
    (input.span.0 - PAST as f64 / input.rate, input.span.1 + PAST as f64 / input.rate)
}

impl Vocoder {
    /// The frames of the source that are read to make `input`'s span: what the guide and the
    /// channels must hold, as far as the source goes.
    pub fn reads(&self, input: &Input) -> (i64, i64) {
        let around = self.len(input.rate) as i64 * 2 + (input.rate * 0.2) as i64;
        let span = made_span(input);
        let strikes = strikes(input, span);
        let of = |x: f64| ((input.map)(x) * input.rate) as i64;
        let lo = strikes.first().map_or(i64::MAX, |a| a.s).min(of(span.0));
        let hi = strikes.last().map_or(i64::MIN, |a| a.s).max(of(span.1));
        (lo - around, hi + around)
    }

    /// Makes `input`'s span of `channels`, each a slice whose first sample stands at the
    /// given frame of the source, as the guide's do. As long as it takes: a few hundredths of
    /// the time it plays.
    pub fn make(&self, input: &Input, channels: &[(&[f32], i64)]) -> Made {
        let rate = input.rate;
        let span = made_span(input);
        let (from, to) = ((span.0 * rate).floor() as i64, (span.1 * rate).ceil() as i64);
        let grains = self.grains.plan(&Input { span, ..*input });
        let mut out: Vec<Vec<f32>> = channels.iter().map(|c| play(&grains, *c, rate, from, to)).collect();
        let n = self.len(rate);
        let half = (n / 2) as i64;
        let (fade, clear) = ((FADE * rate) as i64, (CLEAR * rate) as i64);
        // The sound between two strikes, and where it goes: each on its own.
        let between = |a: Strike, b: Strike| {
            let tail = if b.end { 0 } else { (self.tail * half as f64) as i64 };
            let least = n as i64 + (self.shortest * rate) as i64;
            if (b.s - a.s).min(b.x - a.x) < least {
                return None;
            }
            // The source's frame heard at an output frame: its own speed first, then the
            // map's, and as much faster as takes it from there to `tail` before the next.
            let held = a.x + (self.hold * half as f64) as i64;
            let map = |x: i64| (input.map)(x as f64 / rate) * rate;
            let ahead = (a.s + held - a.x) as f64 - map(held);
            let behind = (b.s - tail) as f64 - map(b.x);
            let source = |x: i64| {
                if x <= held {
                    return a.s + x - a.x;
                }
                let w = ((x - held) as f64 / (b.x - held) as f64).min(1.0);
                (map(x) + ahead * (1.0 - w) + behind * w).round() as i64
            };
            let (lo, hi) = (a.x.max(from), b.x.min(to));
            (lo < hi).then(|| (lo, b, self.sustain(input.guide, channels, n, (a.x, held), (lo, hi), &source)))
        };
        let strikes = strikes(input, span);
        for (lo, b, held) in side_by_side(strikes.len().saturating_sub(1), &|i| between(strikes[i], strikes[i + 1])) {
            for (out, held) in out.iter_mut().zip(held) {
                for (i, v) in held.into_iter().enumerate() {
                    let x = lo + i as i64;
                    let gain = if b.end { 1.0 } else { ((b.x - clear - x) as f32 / fade as f32).clamp(0.0, 1.0) };
                    let y = &mut out[(x - from) as usize];
                    *y += gain * (v - *y);
                }
            }
        }
        Made { from, channels: out }
    }

    /// The output frames `lo..hi` of `channels`, frames of `n` samples laid from `start` on:
    /// as the source has them until `held`, and from there each partial carried on.
    fn sustain(
        &self,
        guide: &[(&[f32], i64)],
        channels: &[(&[f32], i64)],
        n: usize,
        (start, held): (i64, i64),
        (lo, hi): (i64, i64),
        source: &dyn Fn(i64) -> i64,
    ) -> Vec<Vec<f32>> {
        let (hop, half, bins) = (n / STEPS, (n / 2) as i64, n / 2 + 1);
        let fft = Fft::new(n);
        let window: Vec<f64> = (0..n).map(|i| 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos()).collect();
        // The windows go over the sound twice, and back through the transform.
        let scale = hop as f64 / window.iter().map(|w| w * w).sum::<f64>() / n as f64;
        let mut out = vec![vec![0.0f64; (hi - lo) as usize]; channels.len()];
        let mut buf = vec![Complex::default(); n];
        let mut phases = Phases::new(bins);
        let mut x = start - half;
        while x < hi + half {
            let s = source(x);
            // The angle each bin is turned by: none while the source runs at its own speed.
            let turned = x > held;
            // This frame of the guide and the one a step before it, in one transform.
            let at = [s - half, s - half - hop as i64];
            for (i, c) in buf.iter_mut().enumerate() {
                *c = Complex::new(heard(guide, at[0] + i as i64) * window[i], heard(guide, at[1] + i as i64) * window[i]);
            }
            fft.run(&mut buf);
            phases.step(&buf, turned);
            if x + half > lo {
                for (pair, out) in channels.chunks(2).zip(out.chunks_mut(2)) {
                    for (i, c) in buf.iter_mut().enumerate() {
                        let v = |k: usize| pair.get(k).map_or(0.0, |c| heard(&[*c], at[0] + i as i64) * window[i]);
                        *c = Complex::new(v(0), v(1));
                    }
                    if turned {
                        fft.run(&mut buf);
                        phases.turn(&mut buf);
                        // Back: the transform of the conjugate, conjugated.
                        buf.iter_mut().for_each(|c| c.im = -c.im);
                        fft.run(&mut buf);
                        buf.iter_mut().for_each(|c| c.im = -c.im);
                    } else {
                        buf.iter_mut().for_each(|c| *c = *c * n as f64);
                    }
                    for (i, c) in buf.iter().enumerate() {
                        let to = x - half + i as i64 - lo;
                        if to >= 0 && to < hi - lo {
                            let w = window[i] * scale;
                            out.iter_mut().zip([c.re, c.im]).for_each(|(out, v)| out[to as usize] += v * w);
                        }
                    }
                }
            }
            x += hop as i64;
        }
        out.into_iter().map(|c| c.into_iter().map(|v| v as f32).collect()).collect()
    }
}

/// What `of` makes of each of `0..n`, in their order, on up to half the machine's cores.
fn side_by_side<T: Send>(n: usize, of: &(dyn Fn(usize) -> Option<T> + Sync)) -> Vec<T> {
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get().div_ceil(2)).min(n);
    if workers < 2 {
        return (0..n).filter_map(of).collect();
    }
    let next = AtomicUsize::new(0);
    let work =
        || std::iter::from_fn(|| Some(next.fetch_add(1, Relaxed)).filter(|i| *i < n)).map(|i| (i, of(i))).collect::<Vec<_>>();
    let mut made: Vec<(usize, Option<T>)> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..workers).map(|_| scope.spawn(work)).collect();
        threads.into_iter().flat_map(|t| t.join().expect("a part of a stretch")).collect()
    });
    made.sort_by_key(|(i, _)| *i);
    made.into_iter().filter_map(|(_, v)| v).collect()
}

/// The sum of `channels` at frame `u` of the source.
#[inline]
fn heard(channels: &[(&[f32], i64)], u: i64) -> f64 {
    channels
        .iter()
        .map(|(data, at)| if u >= *at { data.get((u - at) as usize).copied().unwrap_or(0.0) as f64 } else { 0.0 })
        .sum()
}

/// Frames `from..to` of the output as `grains` play them of a channel.
fn play(grains: &Grains, channel: (&[f32], i64), rate: f64, from: i64, to: i64) -> Vec<f32> {
    let mut hint = 0;
    let read = |x: i64, shift: f64| heard(&[channel], x + shift as i64) as f32;
    (from..to)
        .map(|x| match grains.at(x as f64 / rate, &mut hint) {
            Some(r) => {
                let a = read(x, r.a);
                if r.weight == 0.0 { a } else { a + r.weight * (read(x, r.b) - a) }
            }
            None => 0.0,
        })
        .collect()
}

/// A bin whose phase is known, of this frame or the last, by how loud it is there.
struct Known {
    level: f64,
    now: bool,
    bin: usize,
}

impl PartialEq for Known {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Known {}
impl PartialOrd for Known {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Known {
    fn cmp(&self, other: &Self) -> Ordering {
        self.level.total_cmp(&other.level).then(other.bin.cmp(&self.bin))
    }
}

/// The phases of the sound made, a bin each, carried from frame to frame.
struct Phases {
    /// Of the last frame made, and how loud the source was there.
    made: Vec<f64>,
    level: Vec<f64>,
    /// How far this frame's bins are turned from the source's.
    turn: Vec<Complex>,
    done: Vec<bool>,
    known: BinaryHeap<Known>,
}

impl Phases {
    fn new(bins: usize) -> Self {
        let zero = vec![0.0; bins];
        let (turn, done) = (vec![Complex::new(1.0, 0.0); bins], vec![false; bins]);
        Self { made: zero.clone(), level: zero, turn, done, known: BinaryHeap::new() }
    }

    /// The next frame, from the transform of the source's there (real part) and a step
    /// before it (imaginary): the source's own phases unless `turned`.
    fn step(&mut self, both: &[Complex], turned: bool) {
        let (n, bins) = (both.len(), self.made.len());
        let conj = |c: Complex| Complex::new(c.re, -c.im);
        let now: Vec<Complex> = (0..bins).map(|k| (both[k] + conj(both[(n - k) % n])) * 0.5).collect();
        let angle = |c: Complex| c.im.atan2(c.re);
        let phase: Vec<f64> = now.iter().map(|c| angle(*c)).collect();
        let level: Vec<f64> = now.iter().map(|c| c.norm()).collect();
        if !turned {
            self.made.copy_from_slice(&phase);
            self.level = level;
            return;
        }
        // How far each partial goes round in a step, at its own pitch: no need to unwrap it,
        // as the step is as long in the source as in the output.
        let goes = |k: usize| {
            let d = both[k] - conj(both[(n - k) % n]);
            phase[k] - angle(Complex::new(d.im, -d.re))
        };
        let last = std::mem::take(&mut self.made);
        let mut made: Vec<f64> = (0..bins).map(|k| last[k] + goes(k)).collect();
        let faint = level.iter().fold(0.0f64, |m, v| m.max(*v)) * FAINT;
        self.known.clear();
        for (k, done) in self.done.iter_mut().enumerate() {
            *done = level[k] <= faint;
            if !*done {
                self.known.push(Known { level: self.level[k], now: false, bin: k });
            }
        }
        while let Some(Known { now, bin, .. }) = self.known.pop() {
            if !now {
                if !std::mem::replace(&mut self.done[bin], true) {
                    self.known.push(Known { level: level[bin], now: true, bin });
                }
                continue;
            }
            for k in [bin.wrapping_sub(1), bin + 1] {
                if k < bins && !std::mem::replace(&mut self.done[k], true) {
                    made[k] = made[bin] + phase[k] - phase[bin];
                    self.known.push(Known { level: level[k], now: true, bin: k });
                }
            }
        }
        for k in 0..bins {
            self.turn[k] = Complex::cis(made[k] - phase[k]);
        }
        (self.made, self.level) = (made, level);
    }

    /// Turns the transform of a real sound, or of two as real and imaginary part.
    fn turn(&self, spectrum: &mut [Complex]) {
        let (n, half) = (spectrum.len(), spectrum.len() / 2);
        // The ends of the spectrum have no angle, only a sign.
        spectrum[0] = spectrum[0] * self.turn[0].re;
        spectrum[half] = spectrum[half] * self.turn[half].re;
        for k in 1..half {
            let t = self.turn[k];
            spectrum[k] = spectrum[k] * t;
            spectrum[n - k] = spectrum[n - k] * Complex::new(t.re, -t.im);
        }
    }
}
