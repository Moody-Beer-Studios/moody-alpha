//! Time-stretch (D-10): a source played through a time map with its pitch kept.
//!
//! The stretcher plans, off the audio thread, a chain of *grains*: short stretches of the
//! source, each read at its own pitch, laid at even steps along the output and overlapped
//! with a raised-cosine window, two at a time, whose weights add up to one (WSOLA: each
//! grain is slid a little from where the map puts it to line up with its neighbours, so
//! that they add up in phase). Playing is then stateless: what is heard at any output
//! position depends on the plan and that position only, as the resampler's reads do, so
//! seeking, block sizes, renders, freeze and render in place all hear the same samples, a
//! split item plays on into its other half, and the same input with the same map gives
//! the same output to the bit (what keeps an edit group's mics in phase).
//!
//! The chain is held to the map exactly at *anchors*: the map's own points (warp markers),
//! the source's attacks (so a hit is played once, where the map puts it, and is not smeared
//! over two grains), which the caller finds. After an attack the source plays on at its own
//! speed for a moment, so that a pick or a stick is heard as it was, and the sustain after
//! it takes up the stretch. Between two anchors the grains are spaced evenly so that one
//! falls on each, and the chain between them depends on nothing else: any part can be
//! planned on its own and gets the grains the whole would have there. (A point every
//! second was tried, to bound how far back a plan looks; it put a seam in held tones.)
//!
//! The library behind `Stretcher` is swappable (ARCHITECTURE: "Stretch library is
//! swappable"); this one is Moody's own, as the documented one (Signalsmith Stretch, C++)
//! does not build here offline and a stateful streaming stretcher could not give the
//! same samples wherever playback starts.

use std::f32::consts::FRAC_PI_2;

/// The nominal distance between grain centres of `Wsola::GENERAL`, seconds.
pub const HOP: f64 = 0.020;
/// How long the source plays at its own speed after an attack, seconds of output.
pub const HOLD: f64 = 0.020;
/// The most of the way to the next anchor that takes, of the output and of the source.
const HOLD_SHARE: f64 = 0.4;
/// An attack this close to a point of the map is that point, seconds.
pub(crate) const NEAR_ANCHOR: f64 = 0.02;
/// Frames the guide holds past what the grains read.
const MARGIN: i64 = 1024;
/// The coarse search for a grain's place runs on the source averaged over this many frames.
const COARSE: i64 = 4;

/// What a stretcher plans from.
pub struct Input<'a> {
    /// What is analysed: the sum of these channels, each a slice whose first sample stands
    /// at the given frame of the source (the frame `x * rate + shift` reads). The channels
    /// of an item's source, or of every item of an edit group, so that they share one plan.
    pub guide: &'a [(&'a [f32], i64)],
    /// The source's rate, frames per second.
    pub rate: f64,
    /// Output position (seconds, in the caller's frame) to source position (seconds):
    /// increasing, continuous.
    pub map: &'a (dyn Fn(f64) -> f64 + Sync),
    /// Its inverse.
    pub inverse: &'a dyn Fn(f64) -> f64,
    /// Output positions where the output must be exactly where the map says: its points.
    pub anchors: &'a [f64],
    /// The attacks of the guide between two times of the source, seconds, in order: the
    /// same ones whatever stretch is asked for, or a part would not play as the whole does.
    pub attacks: &'a dyn Fn(f64, f64) -> Vec<f64>,
    /// Where the source begins and ends, seconds: the guide may hold less of it.
    pub ends: (f64, f64),
    /// The output positions that will be played, seconds.
    pub span: (f64, f64),
}

/// The centre of a grain: the output position `x`, seconds, and how many source frames
/// ahead of `x * rate` it reads, a whole number, so that two grains read the same
/// fraction of a frame and add up exactly where they read alike.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grain {
    pub x: f64,
    pub shift: f64,
}

/// A plan: the grains in order of `x`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grains {
    grains: Vec<Grain>,
}

/// What is heard at one output position: the source frames ahead of `x * rate` of the two
/// grains that overlap there, and the weight of the second; the first has `1 - weight`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Read {
    pub a: f64,
    pub b: f64,
    pub weight: f32,
}

impl Grains {
    pub fn new(grains: Vec<Grain>) -> Self {
        Self { grains }
    }

    pub fn grains(&self) -> &[Grain] {
        &self.grains
    }

    /// The output positions the plan covers.
    pub fn span(&self) -> Option<(f64, f64)> {
        Some((self.grains.first()?.x, self.grains.last()?.x))
    }

    /// What is heard at `x`; none outside the plan. `hint` is where the last call found
    /// its grains, so that reading along the output costs a step, not a search. On the
    /// audio thread: no allocation.
    #[inline]
    pub fn at(&self, x: f64, hint: &mut usize) -> Option<Read> {
        let g = &self.grains;
        let n = g.len();
        if n < 2 || x.is_nan() || x < g[0].x || x > g[n - 1].x {
            return None;
        }
        let mut k = (*hint).min(n - 2);
        if !(g[k].x <= x && x < g[k + 1].x) {
            if k + 2 < n && g[k + 1].x <= x && x < g[k + 2].x {
                k += 1;
            } else if k > 0 && g[k - 1].x <= x && x < g[k].x {
                k -= 1;
            } else {
                k = g.partition_point(|grain| grain.x <= x).clamp(1, n - 1) - 1;
            }
        }
        *hint = k;
        let (a, b) = (g[k], g[k + 1]);
        let w = (((x - a.x) / (b.x - a.x)) as f32).clamp(0.0, 1.0);
        let s = (w * FRAC_PI_2).sin();
        Some(Read { a: a.shift, b: b.shift, weight: s * s })
    }
}

/// A stretcher: plans how a source is played through a map. Planning may allocate and
/// take its time; playing the plan (`Grains::at`) is cheap and allocates nothing.
pub trait Stretcher: Send + Sync {
    /// Frames the output lags the map by, for delay compensation.
    fn latency(&self) -> usize;
    fn plan(&self, input: &Input) -> Grains;
}

/// Moody's own stretcher: WSOLA, held to the map at its points and at attacks.
#[derive(Clone, Copy, Debug)]
pub struct Wsola {
    /// The nominal distance between grain centres, seconds; a grain lasts twice as long.
    pub hop: f64,
    /// How far a grain may slide from where the map puts it to line up with its neighbours,
    /// seconds: half the period of the lowest note kept fully in phase.
    pub tolerance: f64,
    /// What a slide of the whole tolerance costs against how well a grain lines up (1 is
    /// perfectly): without it a voice wanders off the map for a hair's better match.
    pub pull: f64,
}

impl Wsola {
    /// For anything: down to about 42 Hz, a bass's low E, and under the 55 Hz of a guitar
    /// tuned down to A. (A hop of 12 ms, as it was at first, warbled more.)
    pub const GENERAL: Self = Self { hop: HOP, tolerance: 0.012, pull: 0.1 };
    /// For speech and singing, down to about 83 Hz: a syllable changes within a long grain.
    pub const VOICE: Self = Self { hop: 0.012, tolerance: 0.006, pull: 0.3 };
}

impl Default for Wsola {
    fn default() -> Self {
        Self::GENERAL
    }
}

impl Stretcher for Wsola {
    /// None: the source is in memory, so a grain can read ahead of where it is heard.
    fn latency(&self) -> usize {
        0
    }

    fn plan(&self, input: &Input) -> Grains {
        plan(self, input)
    }
}

/// The analysed sum of the guide's channels over a stretch of source frames.
struct Guide {
    from: i64,
    full: Vec<f32>,
    /// `full` averaged over `COARSE` frames, the first at the multiple of `COARSE` at or
    /// before `from`.
    coarse: Vec<f32>,
    coarse_from: i64,
}

impl Guide {
    fn new(channels: &[(&[f32], i64)], from: i64, to: i64) -> Self {
        // Nothing is beyond what the channels hold.
        let lo = channels.iter().map(|(_, at)| *at).min().unwrap_or(0);
        let hi = channels.iter().map(|(d, at)| at + d.len() as i64).max().unwrap_or(0);
        let (from, to) = (from.max(lo - MARGIN), to.min(hi + MARGIN).max(from.max(lo - MARGIN)));
        let mut full = vec![0.0f32; (to - from) as usize];
        for &(data, at) in channels {
            let a = (at.max(from) - from) as usize;
            let b = ((at + data.len() as i64).min(to) - from).max(0) as usize;
            for (i, v) in full.iter_mut().enumerate().take(b).skip(a) {
                *v += data[(i as i64 + from - at) as usize];
            }
        }
        let coarse_from = from.div_euclid(COARSE) * COARSE;
        let count = ((to - coarse_from) + COARSE - 1) / COARSE;
        let mut guide = Self { from, full, coarse: Vec::new(), coarse_from };
        guide.coarse = (0..count)
            .map(|j| {
                let u = coarse_from + j * COARSE;
                (0..COARSE).map(|k| guide.get(u + k)).sum::<f32>() / COARSE as f32
            })
            .collect();
        guide
    }

    #[inline]
    fn get(&self, u: i64) -> f32 {
        let i = u - self.from;
        if i >= 0 && (i as usize) < self.full.len() { self.full[i as usize] } else { 0.0 }
    }

    #[inline]
    fn get_coarse(&self, j: i64) -> f32 {
        let i = j - self.coarse_from / COARSE;
        if i >= 0 && (i as usize) < self.coarse.len() { self.coarse[i as usize] } else { 0.0 }
    }
}

/// The stretch of output whose anchors decide `span`: back to the map's last point before
/// it, on to its first point after it, or to the ends of the source where there is none.
fn region(input: &Input) -> (f64, f64) {
    let ((lo, hi), (start, end)) = (input.span, input.ends);
    let before = input.anchors.iter().copied().filter(|a| *a <= lo).fold(f64::NAN, f64::max);
    let after = input.anchors.iter().copied().filter(|a| *a >= hi).fold(f64::NAN, f64::min);
    let from = if before.is_nan() { (input.inverse)(start) } else { before };
    let to = if after.is_nan() { (input.inverse)(end) } else { after };
    (from.min(lo), to.max(hi))
}

/// A place the chain is held to the map at: where, and for how long after it the source
/// plays at its own speed at most, seconds of output (0 where nothing is struck).
#[derive(Clone, Copy, Debug)]
struct Anchor {
    x: f64,
    hold: f64,
}

/// The anchors in `region`, in order: the map's points and the attacks not on one of them.
/// A point with an attack on it (most are put on one) is held as the attack would be.
fn anchors(input: &Input, (from, to): (f64, f64)) -> Vec<Anchor> {
    let mut held: Vec<Anchor> =
        (input.anchors.iter()).filter(|x| **x >= from && **x <= to).map(|x| Anchor { x: *x, hold: 0.0 }).collect();
    let points = held.len();
    for u in (input.attacks)((input.map)(from - NEAR_ANCHOR), (input.map)(to + NEAR_ANCHOR)) {
        let x = (input.inverse)(u);
        let mut on_point = false;
        for p in held[..points].iter_mut().filter(|p| (p.x - x).abs() <= NEAR_ANCHOR) {
            p.hold = p.hold.max(HOLD + (x - p.x).max(0.0));
            on_point = true;
        }
        if !on_point && x >= from && x <= to {
            held.push(Anchor { x, hold: HOLD });
        }
    }
    held.sort_by(|a, b| a.x.total_cmp(&b.x));
    held.dedup_by(|b, a| {
        let same = b.x - a.x < 1e-9;
        if same {
            a.hold = a.hold.max(b.hold);
        }
        same
    });
    held
}

/// How well `len` frames of the guide from `a` and from `b` agree, at full rate or coarse:
/// the products, and the energies of each.
#[inline]
fn agree(guide: &Guide, coarse: bool, a: i64, b: i64, len: i64) -> (f64, f64, f64) {
    let (mut ab, mut aa, mut bb) = (0.0f64, 0.0f64, 0.0f64);
    for k in 0..len {
        let (x, y) = match coarse {
            false => (guide.get(a + k), guide.get(b + k)),
            true => (guide.get_coarse(a + k), guide.get_coarse(b + k)),
        };
        ab += (x * y) as f64;
        aa += (x * x) as f64;
        bb += (y * y) as f64;
    }
    (ab, aa, bb)
}

/// A stretch of output where a grain overlaps a neighbour that is already placed: the
/// source frames the neighbour reads from `u` on (`u + shift`) for `len` frames.
#[derive(Clone, Copy)]
struct Overlap {
    u: i64,
    len: i64,
    shift: i64,
}

/// Where between `nominal - tolerance` and `nominal + tolerance` a grain reads most like
/// its placed neighbours over `overlaps`: a coarse search on the averaged guide, then a
/// fine one around the best. Ties, silence included, go to the nominal place.
fn best_shift(guide: &Guide, nominal: i64, (tolerance, pull): (i64, f64), overlaps: &[Overlap], most: i64) -> i64 {
    // Past `most` the grain would read what the next anchor plays (an attack, twice).
    if nominal - tolerance > most {
        return most;
    }
    let allowed = |shift: i64| (shift - nominal).abs() <= tolerance && shift <= most;
    let score = |coarse: bool, shift: i64| -> f64 {
        let mut total = 0.0;
        for o in overlaps {
            let (a, b, len) = match coarse {
                false => (o.u + o.shift, o.u + shift, o.len),
                true => ((o.u + o.shift).div_euclid(COARSE), (o.u + shift).div_euclid(COARSE), o.len / COARSE),
            };
            let (ab, aa, bb) = agree(guide, coarse, a, b, len.max(1));
            total += ab / (aa * bb + 1e-20).sqrt();
        }
        // The nearer the nominal place the better, which also settles equal scores (a
        // steady tone, silence).
        total - (shift - nominal).abs() as f64 * pull * overlaps.len() as f64 / tolerance.max(1) as f64
    };
    let reach = tolerance / COARSE;
    let start = if allowed(nominal) { nominal } else { most };
    let mut best = (score(true, start), start);
    for d in (-reach..=reach).filter(|d| *d != 0) {
        let shift = nominal + d * COARSE;
        if !allowed(shift) {
            continue;
        }
        let s = score(true, shift);
        if s > best.0 {
            best = (s, shift);
        }
    }
    let centre = best.1;
    let mut best = (score(false, centre), centre);
    for d in (-COARSE..=COARSE).filter(|d| *d != 0) {
        let shift = centre + d;
        if !allowed(shift) {
            continue;
        }
        let s = score(false, shift);
        if s > best.0 {
            best = (s, shift);
        }
    }
    best.1
}

/// Plans the grains for `input` (see the module's notes).
fn plan(&Wsola { hop, tolerance, pull }: &Wsola, input: &Input) -> Grains {
    let (lo, hi) = input.span;
    let rate = input.rate;
    if !(lo.is_finite() && hi.is_finite() && hi >= lo) {
        return Grains::default();
    }
    let mut all = anchors(input, region(input));
    if all.is_empty() {
        all.push(Anchor { x: lo, hold: 0.0 });
    }
    // The anchors around the span: the last at or before its start, the first at or after
    // its end; where there is none, the chain runs on from the nearest at a hop a grain.
    let first = all.iter().rposition(|a| a.x <= lo).unwrap_or(0);
    let last = all.iter().position(|a| a.x >= hi).unwrap_or(all.len() - 1);
    // The guide over all the grains between them read.
    let pad = ((hop * 2.0 + HOLD + tolerance) * rate) as i64 + MARGIN;
    let (s0, s1) = ((input.map)(all[first].x.min(lo - hop)), (input.map)(all[last].x.max(hi + hop)));
    let guide = Guide::new(input.guide, (s0 * rate).floor() as i64 - pad, (s1 * rate).ceil() as i64 + pad);
    let place = |x: f64, s: f64| ((s - x) * rate).round() as i64;
    let nominal = |x: f64| place(x, (input.map)(x));
    let tolerance = ((tolerance * rate) as i64, pull);
    let frame = |x: f64| (x * rate).round() as i64;
    let mut grains: Vec<(f64, i64)> = Vec::new();
    // Grains before the first anchor, each lined up with the one after it, back past the
    // span's start.
    let a0 = all[first].x;
    let s_a0 = nominal(a0);
    let mut before = vec![(a0, s_a0)];
    while before.last().unwrap().0 > lo - hop {
        let (nx, ns) = *before.last().unwrap();
        let x = nx - hop;
        let next = Overlap { u: frame(x), len: frame(nx) - frame(x), shift: ns };
        before.push((x, best_shift(&guide, nominal(x), tolerance, &[next], s_a0 + frame(a0) - frame(nx))));
    }
    before.reverse();
    grains.extend(before);
    for j in first..last {
        let (a, b) = (all[j].x, all[j + 1].x);
        // Past an attack the source plays on at its own speed (a grain with the same
        // shift), and how far that is off the map is made up for by the next anchor.
        let room = (b - a).min((input.map)(b) - (input.map)(a)) * HOLD_SHARE;
        let from = a + all[j].hold.min(room).max(0.0);
        let ahead = (input.map)(a) + (from - a) - (input.map)(from);
        if from > a {
            grains.push((from, nominal(a)));
        }
        let nominal = |x: f64| place(x, (input.map)(x) + ahead * (b - x) / (b - from));
        let n = ((b - from) / hop - 1e-9).ceil().max(1.0) as usize;
        let s_b = nominal(b);
        for i in 1..n {
            let x = from + (b - from) * i as f64 / n as f64;
            let (px, ps) = *grains.last().unwrap();
            let mut overlaps = vec![Overlap { u: frame(px), len: frame(x) - frame(px), shift: ps }];
            if i == n - 1 {
                // The last grain before an anchor lines up with it as well.
                overlaps.push(Overlap { u: frame(x), len: frame(b) - frame(x), shift: s_b });
            }
            // Nor may it read, before the anchor, what the anchor plays from it on.
            let next = from + (b - from) * (i + 1) as f64 / n as f64;
            let most = s_b + frame(b) - frame(next);
            grains.push((x, best_shift(&guide, nominal(x), tolerance, &overlaps, most)));
        }
        grains.push((b, s_b));
    }
    // And on past its end: at the source's own speed first where that is an attack, and
    // from there as far off the map as that left it.
    let end = all[last];
    let ahead = end.hold + (input.map)(end.x) - (input.map)(end.x + end.hold);
    if end.hold > 0.0 {
        grains.push((end.x + end.hold, nominal(end.x)));
    }
    while grains.last().unwrap().0 < hi + hop {
        let (px, ps) = *grains.last().unwrap();
        let x = px + hop;
        let prev = Overlap { u: frame(px), len: frame(x) - frame(px), shift: ps };
        grains.push((x, best_shift(&guide, place(x, (input.map)(x) + ahead), tolerance, &[prev], i64::MAX)));
    }
    Grains::new(grains.into_iter().map(|(x, shift)| Grain { x, shift: shift as f64 }).collect())
}

/// Plays `grains` of `data`, a source at `rate`, at the same rate: frame `i` of `out` is
/// what is heard at `x0 + i / rate`. The engine reads the same way, through its resampler
/// when the rates differ.
pub fn play(grains: &Grains, data: &[f32], rate: f64, x0: f64, out: &mut [f32]) {
    let mut hint = 0;
    let read = |p: f64| {
        let p = p as i64;
        if p >= 0 && (p as usize) < data.len() { data[p as usize] } else { 0.0 }
    };
    for (i, y) in out.iter_mut().enumerate() {
        let x = x0 + i as f64 / rate;
        *y = match grains.at(x, &mut hint) {
            Some(r) => {
                let base = (x * rate).round();
                let a = read(base + r.a);
                if r.weight == 0.0 { a } else { a + r.weight * (read(base + r.b) - a) }
            }
            None => 0.0,
        };
    }
}
