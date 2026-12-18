//! The pitch of a monophonic sound over time.
//!
//! A frame every `Settings::hop` seconds. For each, the YIN difference function (how
//! little the sound differs from itself a lag later, for every lag of the range, through
//! one FFT) and its cumulative mean normalisation, whose dips are the candidate periods.
//! As pYIN does, a frame keeps several candidates, each with a probability: YIN takes the
//! first dip under a threshold, so a candidate's share is the weight of the thresholds
//! that would pick it, under a prior on the threshold. One path is then chosen through
//! all frames (Viterbi) over a grid of pitches and one unvoiced state: a pitch moves
//! little from frame to frame and voicing seldom changes, so an octave jump for a frame
//! or a pitch found in a breath costs more than it gains.
//!
//! Last, the edges of each voiced stretch are put where the sound stops repeating at the
//! stretch's own period: a frame's analysis spans tens of milliseconds, a period only one.
//!
//! All sizes are seconds, so every rate gives the same track. The same input gives the
//! same track to the bit.

use crate::complex::Complex;
use crate::spectrum::Fft;
use std::ops::Range;

/// What is looked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// The lowest and highest pitch found, Hz. A pitch above is found an octave down.
    pub lowest: f64,
    pub highest: f64,
    /// Seconds between frames (rounded to whole samples).
    pub hop: f64,
    /// Under this level, dB (a full-scale sine reads −3), a frame is silence.
    pub silence_db: f64,
}

impl Default for Settings {
    /// Voices and instruments: 50 Hz (under a bass guitar's G) to 1.5 kHz (above a soprano).
    fn default() -> Self {
        Self { lowest: 50.0, highest: 1500.0, hop: 0.004, silence_db: -60.0 }
    }
}

/// The pitch is found in what is under this many times the highest pitch looked for.
const HIGHS: f64 = 2.0;
/// The range is searched this much past its ends, so that a pitch on an end has a dip
/// with both its sides.
const MARGIN: f64 = 1.06;
/// The prior on YIN's threshold: Beta(2, `PRIOR`), mean 1/6. A clean tone dips to 0 and
/// takes it all; a breathy voice at 0.2 keeps a third; noise seldom dips under 0.6.
const PRIOR: f64 = 10.0;
/// A dip this much shallower than the frame's deepest keeps 1/e of its share.
const SHALLOW: f64 = 0.05;
/// The grid of pitches the path runs over, cents a step, and how many steps a pitch may
/// move between two frames (a triangle of weights: staying is likeliest).
const STEP_CENTS: f64 = 20.0;
const REACH: i64 = 6;
/// The log of the chance that voicing changes between two frames, and of a voiced frame
/// with no candidate near the path (so that one bad frame is bridged, and two are not).
const SWITCH: f64 = -4.6;
const NO_CANDIDATE: f64 = -6.9;
/// The pitch of a frame is measured over at least this long around it, seconds.
const CLOSE: f64 = 0.008;
/// and may be this share of a period from what was found first.
const WANDER: f64 = 0.03;
/// An edge is where a period differs from the next by more than this share of their energy.
const REPEATS: f64 = 0.3;
/// How many frames an edge may be moved out or in.
const EDGE: usize = 8;
/// A voiced stretch shorter than this many frames is none.
const SHORTEST: usize = 4;
/// How often `detect_reporting` reports, at most, over a whole run.
const REPORTS: usize = 100;
/// The share of the time that the frames' candidates take (the rest is the path and the
/// edges), so that the progress reported moves evenly.
const CANDIDATES_SHARE: f64 = 0.9;

/// The pitch over time: a frame every `hop` samples, the first at sample 0.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    rate: f64,
    hop: usize,
    /// 0 where unvoiced.
    hz: Vec<f32>,
    confidence: Vec<f32>,
}

impl Track {
    /// A track from its frames: `hz` is 0 where unvoiced.
    pub fn new(rate: f64, hop: usize, hz: Vec<f32>, confidence: Vec<f32>) -> Self {
        assert!(hop > 0 && hz.len() == confidence.len());
        Self { rate, hop, hz, confidence }
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    /// Samples between frames.
    pub fn hop(&self) -> usize {
        self.hop
    }

    pub fn len(&self) -> usize {
        self.hz.len()
    }

    pub fn is_empty(&self) -> bool {
        self.hz.is_empty()
    }

    /// Where frame `i` is, seconds.
    pub fn time(&self, i: usize) -> f64 {
        (i * self.hop) as f64 / self.rate
    }

    /// The pitch of frame `i`, Hz; none where unvoiced.
    pub fn hz(&self, i: usize) -> Option<f64> {
        self.hz.get(i).filter(|hz| **hz > 0.0).map(|hz| *hz as f64)
    }

    /// How sure frame `i` is of its pitch, 0 to 1: the share of YIN's thresholds that pick
    /// it (at an edge that was moved out, how well the sound repeats). 0 where unvoiced.
    pub fn confidence(&self, i: usize) -> f32 {
        self.confidence.get(i).copied().unwrap_or(0.0)
    }

    /// The pitch at `secs`, between frames as a glide; none where the nearest frame is unvoiced.
    pub fn hz_at(&self, secs: f64) -> Option<f64> {
        let at = (secs * self.rate / self.hop as f64).max(0.0);
        let (i, frac) = (at.floor() as usize, at - at.floor());
        match (self.hz(i), self.hz(i + 1)) {
            (Some(a), Some(b)) => Some(a * (b / a).powf(frac)),
            (Some(a), None) if frac < 0.5 => Some(a),
            (None, Some(b)) if frac >= 0.5 => Some(b),
            _ => None,
        }
    }

    /// The period, samples, at sample `pos` of the voiced stretch `run`: its frames'
    /// pitches as a glide, the first and last held past the ends.
    pub fn period_in(&self, run: &Range<usize>, pos: f64) -> f64 {
        let at = (pos / self.hop as f64).clamp(run.start as f64, (run.end - 1) as f64);
        let i = at.floor() as usize;
        let j = (i + 1).min(run.end - 1);
        let (a, b) = (self.hz[i] as f64, self.hz[j] as f64);
        self.rate / (a * (b / a).powf(at - i as f64))
    }

    /// The voiced stretches: runs of frames with a pitch.
    pub fn voiced(&self) -> Vec<Range<usize>> {
        let mut runs = Vec::new();
        let mut from = None;
        for i in 0..=self.len() {
            match (from, self.hz(i).is_some()) {
                (None, true) => from = Some(i),
                (Some(a), false) => {
                    runs.push(a..i);
                    from = None;
                }
                _ => {}
            }
        }
        runs
    }
}

/// A period a frame may have, samples, and the share of the thresholds that pick it.
#[derive(Clone, Copy)]
struct Candidate {
    period: f64,
    p: f64,
}

/// `x` with what is above `hz` turned down (12 dB an octave), once forwards and once
/// backwards so that nothing moves in time. A pitch is told by the low harmonics; up
/// there is the breath of a voice and the hiss of a string, which only make a sound
/// repeat less well.
fn without_highs(x: &[f32], rate: f64, hz: f64) -> Vec<f32> {
    let k = (1.0 - (-std::f64::consts::TAU * hz / rate).exp()) as f32;
    let mut y = x.to_vec();
    let mut state = 0.0f32;
    for s in y.iter_mut() {
        state += k * (*s - state);
        *s = state;
    }
    state = 0.0;
    for s in y.iter_mut().rev() {
        state += k * (*s - state);
        *s = state;
    }
    y
}

/// The weight of the thresholds under `x`: the Beta(2, `PRIOR`) distribution's.
fn prior_under(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    1.0 - (1.0 - x).powf(PRIOR) * (1.0 + PRIOR * x)
}

/// The mean square of `x` over the `half` samples each side of `centre`.
fn power(x: &[f32], centre: usize, half: usize) -> f64 {
    let (a, b) = (centre.saturating_sub(half), (centre + half).min(x.len()));
    if a >= b {
        return 0.0;
    }
    x[a..b].iter().map(|s| (*s as f64).powi(2)).sum::<f64>() / (b - a) as f64
}

/// How much the period of `x` before `centre` differs from the one after it, as a share of
/// their energy: 0 where the sound repeats at `period`, 1 where it has nothing to do with
/// itself. The later sample is read between two, in a line.
fn differs(x: &[f32], centre: usize, period: f64) -> f64 {
    let n = period.ceil() as usize;
    let (mut diff, mut energy) = (0.0f64, 0.0f64);
    let get = |i: i64| if i >= 0 && (i as usize) < x.len() { x[i as usize] as f64 } else { 0.0 };
    for k in 0..n {
        let i = centre as i64 - n as i64 + k as i64;
        let at = i as f64 + period;
        let (j, frac) = (at.floor() as i64, at - at.floor());
        let (a, b) = (get(i), get(j) + frac * (get(j + 1) - get(j)));
        diff += (a - b) * (a - b);
        energy += a * a + b * b;
    }
    if energy <= 0.0 { 1.0 } else { diff / energy }
}

/// The period near `period` (within `WANDER` of it) at which `x` repeats best around `centre`.
/// A frame's candidates come from one stretch of sound for every lag, tens of
/// milliseconds that do not have the frame in their middle; this compares two periods
/// (at least `least` samples, at most `most`) that do, so a vibrato is followed where it
/// is and not a few milliseconds off.
fn centred(x: &[f32], centre: usize, period: f64, least: usize, most: usize) -> f64 {
    let window = ((2.0 * period) as usize).clamp(least.min(most), most);
    let get = |i: i64| if i >= 0 && (i as usize) < x.len() { x[i as usize] as f64 } else { 0.0 };
    let differs = |lag: i64| {
        let from = centre as i64 - (window as i64 + lag) / 2;
        let (mut diff, mut energy) = (0.0f64, 0.0f64);
        for i in from..from + window as i64 {
            let (a, b) = (get(i), get(i + lag));
            diff += (a - b) * (a - b);
            energy += a * a + b * b;
        }
        if energy > 0.0 { diff / energy } else { 1.0 }
    };
    // Downhill from the nearest whole lag, a few samples at most: the first measure is of
    // a moment a little off, where a moving pitch was elsewhere.
    let mut lag = period.round() as i64;
    let (mut a, mut b, mut c) = (differs(lag - 1), differs(lag), differs(lag + 1));
    for _ in 0..(period * WANDER).ceil() as usize {
        if a < b && lag > 2 {
            lag -= 1;
            (a, b, c) = (differs(lag - 1), a, b);
        } else if c < b {
            lag += 1;
            (a, b, c) = (b, c, differs(lag + 1));
        } else {
            break;
        }
    }
    let curve = a - 2.0 * b + c;
    if b <= a && b <= c && curve > 0.0 { lag as f64 + 0.5 * (a - c) / curve } else { period }
}

/// What a frame's candidates are found with.
struct Yin {
    /// The shortest and longest lag searched, and how many samples are compared.
    shortest: usize,
    longest: usize,
    window: usize,
    fft: Fft,
    buf: Vec<Complex>,
    product: Vec<Complex>,
    /// The normalised difference per lag.
    dip: Vec<f64>,
}

impl Yin {
    fn new(rate: f64, settings: &Settings) -> Self {
        let longest = (rate / settings.lowest * MARGIN).ceil() as usize + 1;
        let shortest = ((rate / settings.highest / MARGIN).floor() as usize).clamp(2, longest - 2);
        // As many samples compared as the longest lag: the least that still holds a whole
        // period of the lowest pitch, so that a change of pitch is smeared as little as can be.
        let window = longest;
        let size = (window + longest + 1).next_power_of_two();
        Self {
            shortest,
            longest,
            window,
            fft: Fft::new(size),
            buf: vec![Complex::default(); size],
            product: vec![Complex::default(); size],
            dip: vec![1.0; longest + 1],
        }
    }

    /// The candidates of the frame around sample `centre`, by rising period.
    fn candidates(&mut self, x: &[f32], centre: usize, out: &mut Vec<Candidate>) {
        out.clear();
        let (window, longest, size) = (self.window, self.longest, self.buf.len());
        // A middling lag's samples have the frame's centre in their middle.
        let start = centre as i64 - ((window + longest / 2) / 2) as i64;
        let get = |j: usize| {
            let i = start + j as i64;
            if i >= 0 && (i as usize) < x.len() { x[i as usize] as f64 } else { 0.0 }
        };
        // The first `window` samples against all of them, lag by lag: one transform of
        // both (one as the real part, one as the imaginary), one back of their product.
        for (j, c) in self.buf.iter_mut().enumerate() {
            *c = Complex::new(if j < window { get(j) } else { 0.0 }, if j < window + longest { get(j) } else { 0.0 });
        }
        self.fft.run(&mut self.buf);
        for k in 0..size {
            let (z, m) = (self.buf[k], self.buf[(size - k) % size]);
            let a = Complex::new((z.re + m.re) * 0.5, (z.im - m.im) * 0.5);
            let b = Complex::new((z.im + m.im) * 0.5, (m.re - z.re) * 0.5);
            // conj(conj(a) * b): its transform's real part is the correlation, times the size.
            self.product[k] = Complex::new(a.re * b.re + a.im * b.im, a.im * b.re - a.re * b.im);
        }
        self.fft.run(&mut self.product);
        // d(lag) = the energy of the first samples + that of those a lag on − twice their product.
        let first: f64 = (0..window).map(|j| get(j) * get(j)).sum();
        let (mut energy, mut sum) = (first, 0.0f64);
        self.dip[0] = 1.0;
        for lag in 1..=longest {
            energy += get(lag + window - 1).powi(2) - get(lag - 1).powi(2);
            let d = (first + energy - 2.0 * self.product[lag].re / size as f64).max(0.0);
            sum += d;
            self.dip[lag] = if sum > 1e-12 { d * lag as f64 / sum } else { 1.0 };
        }
        // YIN takes the first dip under its threshold: a dip is taken by the thresholds
        // between it and the lowest dip before it. But a dip far shallower than the deepest
        // is a part of the period that only resembles the rest (the octave above a tone
        // whose second harmonic is loud): it passes most of its share on.
        // A dip's place and depth between samples: the bottom of the parabola through
        // three (a high pitch's dip is narrow, and shallow where a sample happens to fall).
        let dips = (self.shortest..longest).filter_map(|lag| {
            let (a, b, c) = (self.dip[lag - 1], self.dip[lag], self.dip[lag + 1]);
            let curve = a - 2.0 * b + c;
            let offset = if curve > 0.0 { (0.5 * (a - c) / curve).clamp(-0.5, 0.5) } else { 0.0 };
            (b < a && b <= c).then(|| (lag as f64 + offset, (b - 0.25 * (a - c) * offset).max(0.0)))
        });
        let deepest = dips.clone().fold(1.0f64, |deepest, (_, depth)| deepest.min(depth));
        let (mut lowest, mut passed) = (1.0f64, 0.0f64);
        for (period, depth) in dips.filter(|(_, depth)| *depth < 1.0) {
            if depth < lowest {
                let share = prior_under(lowest) - prior_under(depth) + passed;
                let keeps = (-(depth - deepest) / SHALLOW).exp();
                passed = share * (1.0 - keeps);
                lowest = depth;
                out.push(Candidate { period, p: share * keeps });
            }
        }
    }
}

/// The pitch of mono `x` at `rate` over time.
pub fn detect(x: &[f32], rate: f64, settings: &Settings) -> Track {
    detect_reporting(x, rate, settings, &mut |_| {})
}

/// As `detect`, telling `report` how far it has got, 0 to 1, now and then (at most ~100 times).
pub fn detect_reporting(x: &[f32], rate: f64, settings: &Settings, report: &mut dyn FnMut(f64)) -> Track {
    report(0.0);
    let x = &without_highs(x, rate, HIGHS * settings.highest);
    let hop = ((settings.hop * rate).round() as usize).max(1);
    let frames = x.len() / hop + 1;
    let silence = 10f64.powf(settings.silence_db / 10.0);
    let mut yin = Yin::new(rate, settings);

    // The grid: its lowest pitch a margin under the range, as the lags searched are.
    let low = rate / yin.longest as f64;
    let bins = (1200.0 * (rate / yin.shortest as f64 / low).log2() / STEP_CENTS).ceil() as usize + 1;
    let bin = |period: f64| ((1200.0 * (rate / period / low).log2() / STEP_CENTS).round().max(0.0) as usize).min(bins - 1);

    // Every frame's candidates, flat.
    let mut all: Vec<Candidate> = Vec::new();
    let mut of: Vec<Range<usize>> = Vec::with_capacity(frames);
    let mut found = Vec::new();
    let every = frames.div_ceil(REPORTS).max(1);
    for f in 0..frames {
        if f > 0 && f % every == 0 {
            report(CANDIDATES_SHARE * f as f64 / frames as f64);
        }
        let from = all.len();
        if power(x, f * hop, hop) >= silence {
            yin.candidates(x, f * hop, &mut found);
            all.extend_from_slice(&found);
        }
        of.push(from..all.len());
    }

    // The best path: `voiced[b]` is the best score of a path that ends voiced at pitch `b`.
    const FROM_UNVOICED: i8 = i8::MAX;
    let step: Vec<f64> = (-REACH..=REACH).map(|k| ((REACH + 1 - k.abs()) as f64 / (REACH + 1) as f64).ln()).collect();
    let mut back = vec![0i8; frames * bins];
    // What the unvoiced state of each frame came from: a pitch, or −1 for unvoiced.
    let mut back_unvoiced = vec![-1i32; frames];
    let (mut voiced, mut next) = (vec![0.0f64; bins], vec![0.0f64; bins]);
    let mut unvoiced = 0.0f64;
    let mut seen = vec![NO_CANDIDATE; bins];
    for f in 0..frames {
        seen.fill(NO_CANDIDATE);
        let mut total = 0.0;
        for c in &all[of[f].clone()] {
            let b = bin(c.period);
            seen[b] = seen[b].max(c.p.max(1e-3).ln());
            total += c.p;
        }
        let seen_unvoiced = (1.0 - total).max(1e-3).ln();
        if f == 0 {
            voiced.copy_from_slice(&seen);
            unvoiced = seen_unvoiced;
            back[..bins].fill(FROM_UNVOICED);
            continue;
        }
        let (mut best, mut best_at) = (f64::NEG_INFINITY, 0usize);
        for (b, v) in voiced.iter().enumerate() {
            if *v > best {
                (best, best_at) = (*v, b);
            }
        }
        for b in 0..bins {
            let (mut score, mut from) = (unvoiced + SWITCH, FROM_UNVOICED);
            for k in -REACH..=REACH {
                let a = b as i64 + k;
                if a >= 0 && (a as usize) < bins {
                    let s = voiced[a as usize] + step[(k + REACH) as usize];
                    if s > score {
                        (score, from) = (s, k as i8);
                    }
                }
            }
            next[b] = score + seen[b];
            back[f * bins + b] = from;
        }
        if best + SWITCH > unvoiced {
            unvoiced = best + SWITCH;
            back_unvoiced[f] = best_at as i32;
        }
        unvoiced += seen_unvoiced;
        std::mem::swap(&mut voiced, &mut next);
    }

    // Back along it, each voiced frame taking the candidate the path went through.
    let mut hz = vec![0.0f32; frames];
    let mut confidence = vec![0.0f32; frames];
    let mut state: Option<usize> = None;
    let mut best = unvoiced;
    for (b, v) in voiced.iter().enumerate() {
        if *v > best {
            (best, state) = (*v, Some(b));
        }
    }
    for f in (0..frames).rev() {
        match state {
            Some(b) => {
                let near = all[of[f].clone()].iter().filter(|c| bin(c.period).abs_diff(b) <= 1);
                match near.max_by(|a, c| a.p.total_cmp(&c.p)) {
                    Some(c) => (hz[f], confidence[f]) = ((rate / c.period) as f32, c.p as f32),
                    // Bridged: the grid's pitch, and no confidence in it.
                    None => hz[f] = (low * 2f64.powf(b as f64 * STEP_CENTS / 1200.0)) as f32,
                }
                state = match back[f * bins + b] {
                    FROM_UNVOICED => None,
                    k => Some((b as i64 + k as i64) as usize),
                };
            }
            None => state = (back_unvoiced[f] >= 0).then_some(back_unvoiced[f] as usize),
        }
    }

    // Each found pitch once more, around its frame alone.
    for f in (0..frames).filter(|f| confidence[*f] > 0.0) {
        let period = centred(x, f * hop, rate / hz[f] as f64, (CLOSE * rate) as usize, yin.window);
        hz[f] = (rate / period) as f32;
    }
    let mut track = Track { rate, hop, hz, confidence };
    edges(x, &mut track, silence, (CLOSE * rate) as usize, yin.window);
    report(1.0);
    track
}

/// Moves the ends of each voiced stretch to where the sound stops repeating at the
/// stretch's period there, and drops the stretches too short to be a note. A frame's
/// period is compared over `least` to `most` samples (see `centred`).
fn edges(x: &[f32], track: &mut Track, silence: f64, least: usize, most: usize) {
    let hop = track.hop;
    let frames = track.len();
    let rate = track.rate;
    // Whether the sound at frame `f` repeats at the pitch `hz`, and how well.
    let repeats = |f: usize, hz: f32| -> Option<f32> {
        let d = differs(x, f * hop, rate / hz as f64);
        (power(x, f * hop, hop) >= silence && d < REPEATS).then_some((1.0 - d) as f32)
    };
    // The pitch of frame `f` if it carries on from `hz` beside it (the path gives up
    // where a pitch moves fast: its frames each see too much of both sides), and it
    // repeats there. Beside another stretch a frame stays free, unless the two meet
    // within a semitone: then they are one.
    let carries_on = |f: usize, hz: f32, beyond: f32| -> Option<(f32, f32)> {
        let found = (rate / centred(x, f * hop, rate / hz as f64, least, most)) as f32;
        let meets = beyond == 0.0 || (found / beyond).log2().abs() < 1.0 / 12.0;
        repeats(f, found).filter(|_| meets).map(|c| (found, c))
    };
    for run in track.voiced() {
        let (mut a, mut b) = (run.start, run.end);
        // In from each end while the frame there does not repeat, else out while the next does.
        let mut moved = 0;
        while a < b && moved < EDGE && repeats(a, track.hz[a]).is_none() {
            (track.hz[a], track.confidence[a]) = (0.0, 0.0);
            (a, moved) = (a + 1, moved + 1);
        }
        while moved == 0 && a > 0 && run.start - a < EDGE && track.hz[a - 1] == 0.0 {
            let beyond = if a >= 2 { track.hz[a - 2] } else { 0.0 };
            let Some(found) = carries_on(a - 1, track.hz[a], beyond) else { break };
            (track.hz[a - 1], track.confidence[a - 1]) = found;
            a -= 1;
        }
        moved = 0;
        while a < b && moved < EDGE && repeats(b - 1, track.hz[b - 1]).is_none() {
            (track.hz[b - 1], track.confidence[b - 1]) = (0.0, 0.0);
            (b, moved) = (b - 1, moved + 1);
        }
        while moved == 0 && a < b && b < frames && b - run.end < EDGE && track.hz[b] == 0.0 {
            let beyond = if b + 1 < frames { track.hz[b + 1] } else { 0.0 };
            let Some(found) = carries_on(b, track.hz[b - 1], beyond) else { break };
            (track.hz[b], track.confidence[b]) = found;
            b += 1;
        }
    }
    for run in track.voiced().into_iter().filter(|run| run.len() < SHORTEST) {
        track.hz[run.clone()].fill(0.0);
        track.confidence[run].fill(0.0);
    }
}
