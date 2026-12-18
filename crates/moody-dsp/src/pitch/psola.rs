//! The pitch shifter: TD-PSOLA. A voiced stretch is cut into grains of two periods, each
//! around a pitch mark and faded in and out over a period, and the grains are laid out
//! again at the new period. A grain holds one pulse of the voice with the ringing of the
//! mouth behind it, so the formants stay where they were while the pulses come faster or
//! slower; a grain is laid near where it was cut (one is left out or used twice now and
//! then), so the length stays too.
//!
//! As the stretcher does, this plans and then plays. The plan is a chain of grains over
//! the whole sound: where its centre is heard, how far from there its source is read, and
//! how long it fades each way. Playing is stateless: what is heard at a frame is the sum
//! of the grains over it, whatever was played before, so seeks, block sizes and renders
//! hear the same samples, and the same input gives the same output to the bit. The plan
//! needs no audio (the marks were found from it) and is made in no time, as a curve
//! dragged in an editor wants. A stretch's chain depends on that stretch only.
//!
//! What is not voiced is in the chain too, as grains that read where they are heard:
//! where every grain over a frame reads the same whole number of frames away and their
//! weights add up to one, the source's sample is given as it is. So a breath, and a
//! voiced stretch that is not shifted, come out to the bit, and the seams between are
//! the same fades as everywhere.
//!
//! The formants move on their own when a grain is read faster or slower than it is heard
//! (its `speed`, from a second curve): read faster, the ringing in it comes out higher and
//! the grain shorter, while where it is laid, and so the pitch and the length, stays. Read
//! fast enough that grains are shorter than the space between them, a voice buzzes.
//!
//! Left for later: the quality of large shifts (down, grains come apart and a breathy voice
//! buzzes; up, they pile up).

use super::detect::Track;
use super::marks::Voiced;
use crate::resample::Kernel;
use std::f64::consts::FRAC_PI_2;

/// Between grains of what is not voiced, seconds.
const PASS: f64 = 0.005;
/// The most a curve shifts, semitones each way.
pub const MOST: f64 = 36.0;
/// The most the formant curve moves the formants, semitones each way.
pub const FORMANT_MOST: f64 = 12.0;
/// Unshifted, a grain this close to a mark (in periods) is laid on it: from there on the
/// source is played as it is.
const SNAP: f64 = 0.02;
/// Weights this close to one are one.
const WHOLE: f32 = 1e-5;
/// Frames worked on at a time when playing.
const CHUNK: usize = 256;
/// The most grains heard at one frame that `Grains::taps` takes in: a shift of 36 semitones
/// up lays 8 a period, each two periods long, and four with the formants an octave down.
pub const OVERLAP: usize = 40;

/// What a shifter plans from.
pub struct Input<'a> {
    /// The pitch of the sound, and its marks (`marks`).
    pub track: &'a Track,
    pub voiced: &'a [Voiced],
    /// How long the sound is, frames.
    pub len: usize,
    /// The shift at a time, seconds to semitones. Read where voiced only.
    pub curve: &'a dyn Fn(f64) -> f64,
    /// How far the formants move at a time, seconds to semitones; none moves them nowhere.
    /// Read where voiced only.
    pub formant: Option<&'a dyn Fn(f64) -> f64>,
}

/// A grain: where its centre is heard (frames), how many source frames ahead of where it
/// is heard it reads at its centre, how many source frames it reads a frame heard (1 as it
/// was, more with its formants higher), how long it fades in before the centre and out after
/// it (frames), and its level.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grain {
    pub x: f64,
    pub shift: f64,
    pub speed: f64,
    pub before: f64,
    pub after: f64,
    pub gain: f32,
}

impl Grain {
    /// How many source frames ahead it reads `u` frames from its centre.
    #[inline]
    pub fn reads(&self, u: f64) -> f64 {
        if self.speed == 1.0 { self.shift } else { self.shift + (self.speed - 1.0) * u }
    }
}

/// A plan: the grains in order of `x`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grains {
    grains: Vec<Grain>,
    /// The longest fade of any grain.
    reach: f64,
}

/// A pitch shifter: plans how a sound is played with its pitch moved along a curve.
/// Planning may allocate; playing the plan allocates nothing.
pub trait Shifter: Send + Sync {
    fn plan(&self, input: &Input) -> Grains;
}

/// Moody's own shifter: TD-PSOLA on the marks of the voiced stretches.
#[derive(Clone, Copy, Debug, Default)]
pub struct Psola;

impl Shifter for Psola {
    fn plan(&self, input: &Input) -> Grains {
        plan(input)
    }
}

/// The chain being made: the grains, and which voiced stretch each is of.
#[derive(Default)]
struct Chain {
    grains: Vec<Grain>,
    of: Vec<Option<usize>>,
}

impl Chain {
    fn push(&mut self, x: f64, shift: f64, speed: f64, (before, after): (f64, f64), gain: f32, of: Option<usize>) {
        if self.grains.last().is_none_or(|last| x > last.x) {
            self.grains.push(Grain { x, shift, speed, before, after, gain });
            self.of.push(of);
        }
    }

    /// Grains that play the source as it is, from where the chain ends up to `to`. After
    /// a voiced grain the first stands where that grain has faded out; `always` puts it
    /// there even past `to`.
    fn pass(&mut self, to: f64, every: f64, always: bool) {
        let from = match (self.grains.last(), self.of.last()) {
            (Some(last), Some(Some(_))) => {
                let seam = last.x + last.after;
                if seam >= to && !always {
                    return;
                }
                self.push(seam, 0.0, 1.0, (1.0, 1.0), 1.0, None);
                seam
            }
            (Some(last), _) => last.x,
            _ => {
                let start = to.min(0.0);
                self.push(start, 0.0, 1.0, (1.0, 1.0), 1.0, None);
                start
            }
        };
        if to - from >= 1.0 {
            let count = ((to - from) / every).round().max(1.0);
            for i in 1..=count as usize {
                self.push(from + (to - from) * i as f64 / count, 0.0, 1.0, (1.0, 1.0), 1.0, None);
            }
        }
    }
}

fn plan(input: &Input) -> Grains {
    let track = input.track;
    let rate = track.rate();
    let every = PASS * rate;
    let mut chain = Chain::default();
    for (n, run) in input.voiced.iter().enumerate().filter(|(_, run)| run.marks.len() >= 3) {
        let m = &run.marks;
        let last = m.len() - 1;
        // What comes before plays as it is, up to where the first grain starts to fade in.
        chain.pass(m[0] - (m[1] - m[0]), every, false);
        let (mut x, mut j) = (m[0], 0);
        while x <= m[last] {
            // The grain is cut at the mark nearest to where it is laid.
            while j < last && (m[j + 1] - x).abs() < (m[j] - x).abs() {
                j += 1;
            }
            // It fades over the periods beside its mark: unshifted, each grain's fade out
            // is the next one's fade in, and they add up to the source.
            let fades = (m[j.max(1)] - m[j.max(1) - 1], m[j.min(last - 1) + 1] - m[j.min(last - 1)]);
            let semitones = (input.curve)(x / rate).clamp(-MOST, MOST);
            let ratio = 2f64.powf(semitones / 12.0);
            let formant = input.formant.map_or(0.0, |f| f(x / rate).clamp(-FORMANT_MOST, FORMANT_MOST));
            // Read faster, a grain is heard for less of its source.
            let speed = 2f64.powf(formant / 12.0);
            // Grains closer together add up to more, and a grain heard for less of its source
            // to less: the power is kept, not the peaks.
            chain.push(x, m[j] - x, speed, (fades.0 / speed, fades.1 / speed), (speed / ratio).sqrt() as f32, Some(n));
            let period = track.period_in(&run.frames, x);
            x = if semitones == 0.0 && x == m[j] && j < last {
                m[j + 1]
            } else {
                let next = x + (period / ratio).max(1.0);
                let i = m.partition_point(|mark| *mark < next).clamp(1, last);
                let near = if next - m[i - 1] < m[i] - next { m[i - 1] } else { m[i] };
                if semitones == 0.0 && (near - next).abs() < SNAP * period { near } else { next }
            };
        }
    }
    chain.pass(input.len as f64, every, true);

    // A grain beside one of another kind fades over the gap between them, so that the two
    // add up to one across it.
    let Chain { mut grains, of } = chain;
    for k in 1..grains.len() {
        if of[k].is_none() || of[k] != of[k - 1] {
            let gap = grains[k].x - grains[k - 1].x;
            (grains[k - 1].after, grains[k].before) = (gap, gap);
        }
    }
    let reach = grains.iter().fold(1.0f64, |r, g| r.max(g.before).max(g.after));
    Grains { grains, reach }
}

/// The grains heard at one place of the shifted sound, for reading it there from any
/// channel (`Taps::read`): where each reads, frames ahead, and its weight.
#[derive(Clone, Copy, Debug)]
pub struct Taps {
    n: usize,
    shift: [f64; OVERLAP],
    weight: [f32; OVERLAP],
    /// Every grain reads this whole number of frames ahead and they add up to all of it.
    same: Option<f64>,
}

impl Taps {
    /// The shifted sound at the place the taps were found for, `x`, where `sample` reads
    /// the source at a (fractional) frame. Where the source is played as it is, it is
    /// `sample(x + whole frames)` itself, as `Grains::play` gives the source's own sample.
    #[inline]
    pub fn read(&self, x: f64, sample: impl Fn(f64) -> f32) -> f32 {
        if let Some(shift) = self.same {
            return sample(x + shift);
        }
        (0..self.n).fold(0.0, |sum, k| sum + self.weight[k] * sample(x + self.shift[k]))
    }
}

impl Grains {
    pub fn grains(&self) -> &[Grain] {
        &self.grains
    }

    /// The grains heard at frame `x` (fractional, as a resampler reads), with their weights
    /// as `play` weighs them. `hint` is where the last call started looking, so that reading
    /// along the sound, either way, costs a step and not a search. On the audio thread: no
    /// allocation.
    #[inline]
    pub fn taps(&self, x: f64, hint: &mut usize) -> Taps {
        let g = &self.grains;
        let mut taps = Taps { n: 0, shift: [0.0; OVERLAP], weight: [0.0; OVERLAP], same: None };
        if g.is_empty() || x.is_nan() {
            return taps;
        }
        // The first grain that may reach `x`.
        let from = x - self.reach;
        let mut h = (*hint).min(g.len());
        while h < g.len() && g[h].x <= from {
            h += 1;
        }
        while h > 0 && g[h - 1].x > from {
            h -= 1;
        }
        *hint = h;
        let (mut weight, mut least, mut most) = (0.0f32, f64::INFINITY, f64::NEG_INFINITY);
        for grain in &g[h..] {
            if grain.x >= x + self.reach {
                break;
            }
            let u = x - grain.x;
            if u <= -grain.before || u >= grain.after || taps.n == OVERLAP {
                continue;
            }
            let fade = if u < 0.0 { -u / grain.before } else { u / grain.after };
            let w = ((fade * FRAC_PI_2).cos().powi(2)) as f32 * grain.gain;
            let shift = grain.reads(u);
            taps.shift[taps.n] = shift;
            taps.weight[taps.n] = w;
            taps.n += 1;
            weight += w;
            (least, most) = (least.min(shift), most.max(shift));
        }
        if least == most && least.fract() == 0.0 && (weight - 1.0).abs() < WHOLE {
            taps.same = Some(least);
        }
        taps
    }

    /// The frames `from..from + out.len()` of the shifted sound, from `source` (a channel
    /// of the sound the plan was made for, its first sample at frame 0). `kernel` reads
    /// between samples and is for a source and an output at the same rate. On the audio
    /// thread: no allocation, and the same samples however the frames are asked for.
    pub fn play(&self, source: &[f32], kernel: &Kernel, from: i64, out: &mut [f32]) {
        let read = |at: i64| if at >= 0 && (at as usize) < source.len() { source[at as usize] } else { 0.0 };
        for (c, out) in out.chunks_mut(CHUNK).enumerate() {
            let a = from + (c * CHUNK) as i64;
            let b = a + out.len() as i64;
            // Per frame: the sum, the weights, and the least and most any grain reads ahead.
            let (mut sum, mut weight) = ([0.0f32; CHUNK], [0.0f32; CHUNK]);
            let (mut least, mut most) = ([f64::INFINITY; CHUNK], [f64::NEG_INFINITY; CHUNK]);
            let first = self.grains.partition_point(|g| g.x < a as f64 - self.reach);
            for g in &self.grains[first..] {
                if g.x >= b as f64 + self.reach {
                    break;
                }
                let n0 = (((g.x - g.before).floor() as i64) + 1).max(a);
                let n1 = (((g.x + g.after).ceil() as i64) - 1).min(b - 1);
                for n in n0..=n1 {
                    let u = n as f64 - g.x;
                    let fade = if u < 0.0 { -u / g.before } else { u / g.after };
                    let w = ((fade * FRAC_PI_2).cos().powi(2)) as f32 * g.gain;
                    let shift = g.reads(u);
                    let value =
                        if shift.fract() == 0.0 { read(n + shift as i64) } else { kernel.sample(source, n as f64 + shift) };
                    let i = (n - a) as usize;
                    sum[i] += w * value;
                    weight[i] += w;
                    least[i] = least[i].min(shift);
                    most[i] = most[i].max(shift);
                }
            }
            for (i, o) in out.iter_mut().enumerate() {
                // Every grain here reads the same frame and they add up to all of it: the
                // source's own sample, not a sum that is a rounding away from it.
                let same = least[i] == most[i] && least[i].fract() == 0.0 && (weight[i] - 1.0).abs() < WHOLE;
                *o = if same { read(a + i as i64 + least[i] as i64) } else { sum[i] };
            }
        }
    }
}
