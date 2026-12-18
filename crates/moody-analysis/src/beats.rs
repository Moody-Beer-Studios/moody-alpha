//! The beat of something played without a click: its tempo, then each of its beats,
//! found from its hits (the onsets of `onsets.rs`, with their strengths).
//!
//! The hits become an envelope in steps of 10 ms, each a small bump as high as the hit is
//! strong. The tempo is the distance at which the envelope is most like itself, between
//! 60 and 180 bpm, leaning towards 100 so that of a tempo and its half or double the
//! likelier one wins. The beats are then found as Ellis's dynamic programming finds them
//! (Ellis 2007, "Beat tracking by dynamic programming"): the chain of beats that lands on
//! the most hit, each beat paying for how far its distance from the one before strays
//! from the tempo, so that a player who slows is followed and a beat with nothing played
//! on it is carried across. Each beat found near a hit is then put on the hit itself.

/// The slowest and fastest tempo looked for, quarter notes per minute.
pub const TEMPO_RANGE: std::ops::RangeInclusive<f64> = 60.0..=180.0;
/// The fewest beats there must be for a beat to be found.
pub const FEWEST_BEATS: usize = 8;

/// Seconds a step of the envelope.
const STEP: f64 = 0.01;
/// The tempo leant towards, and how far from it (in octaves) a tempo still counts as near.
const LIKELY_BPM: f64 = 100.0;
const OCTAVES: f64 = 1.0;
/// How much a beat pays for a distance that strays from the tempo: high keeps the tempo,
/// low follows every hit.
const TIGHTNESS: f64 = 30.0;
/// How far a hit may lie from a beat and still be its beat, seconds.
const ON_BEAT: f64 = 0.05;

/// The beats of a stretch played without a click.
#[derive(Clone, Debug, PartialEq)]
pub struct Beats {
    /// Seconds a beat at the tempo found.
    pub period: f64,
    /// Where each beat falls, seconds, in order: the first on the first hit that is on a
    /// beat, the last on the last.
    pub times: Vec<f64>,
}

impl Beats {
    pub fn bpm(&self) -> f64 {
        60.0 / self.period
    }
}

/// The beats of `hits` (seconds, strength), in order; None when they hold fewer than
/// `FEWEST_BEATS` beats, or no steady beat: fewer than half of the beats fall on a hit.
pub fn beats(hits: &[(f64, f32)]) -> Option<Beats> {
    let (first, last) = (hits.first()?.0, hits.last()?.0);
    if hits.len() < FEWEST_BEATS / 2 || last - first < 2.0 {
        return None;
    }
    let env = envelope(hits, first);
    let lag = tempo(&env)?;
    let steps = track(&env, lag);
    let mut times: Vec<f64> = steps.iter().map(|k| first - 0.1 + *k as f64 * STEP).collect();
    // A beat near a hit is on it: the envelope is only good to a step and a bump's width.
    let mut on = 0;
    for t in &mut times {
        if let Some(hit) = nearest(hits, *t).filter(|h| (h - *t).abs() <= ON_BEAT) {
            *t = hit;
            on += 1;
        }
    }
    // It starts on the first beat played and ends on the last.
    let played = |t: &f64| hits.iter().any(|(h, _)| (h - t).abs() < 1e-9);
    let start = times.iter().position(played)?;
    let end = times.iter().rposition(played)?;
    let times = times[start..=end].to_vec();
    if times.len() < FEWEST_BEATS || on * 2 < times.len() {
        return None;
    }
    Some(Beats { period: lag as f64 * STEP + refine(&env, lag) * STEP, times })
}

/// The hit nearest to `t`.
fn nearest(hits: &[(f64, f32)], t: f64) -> Option<f64> {
    let i = hits.partition_point(|(h, _)| *h < t);
    let after = hits.get(i).map(|h| h.0);
    let before = i.checked_sub(1).map(|i| hits[i].0);
    [before, after].into_iter().flatten().min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()))
}

/// The hits as bumps in steps of `STEP` from a tenth of a second before the first, each
/// as high as the log of its strength, so that one loud hit does not outweigh a bar.
fn envelope(hits: &[(f64, f32)], first: f64) -> Vec<f64> {
    let len = ((hits.last().map_or(first, |h| h.0) - first + 0.2) / STEP).ceil() as usize + 1;
    let mut env = vec![0.0; len];
    // A bump about 15 ms wide either side.
    const BUMP: [f64; 7] = [0.14, 0.41, 0.80, 1.0, 0.80, 0.41, 0.14];
    for (t, strength) in hits {
        let at = ((t - first + 0.1) / STEP).round() as isize;
        let height = (1.0 + *strength as f64).ln();
        for (k, b) in BUMP.iter().enumerate() {
            if let Some(e) = usize::try_from(at + k as isize - 3).ok().and_then(|i| env.get_mut(i)) {
                *e += height * b;
            }
        }
    }
    env
}

/// The distance, in steps, at which the envelope is most like itself, weighted towards
/// `LIKELY_BPM`, adding what it is like itself at twice the distance so that a tempo whose
/// bars line up too is preferred to a stray rhythm.
fn tempo(env: &[f64]) -> Option<usize> {
    let lag_of = |bpm: f64| (60.0 / bpm / STEP).round() as usize;
    let (shortest, longest) = (lag_of(*TEMPO_RANGE.end()), lag_of(*TEMPO_RANGE.start()));
    let likely = 60.0 / LIKELY_BPM / STEP;
    let score = |lag: usize| {
        let weight = (-0.5 * ((lag as f64 / likely).log2() / OCTAVES).powi(2)).exp();
        weight * (alike(env, lag) + 0.5 * alike(env, 2 * lag))
    };
    (shortest..=longest).filter(|lag| *lag < env.len() / 2).max_by(|a, b| score(*a).total_cmp(&score(*b)))
}

/// How alike the envelope is with itself `lag` steps later, per step it covers.
fn alike(env: &[f64], lag: usize) -> f64 {
    if lag >= env.len() {
        return 0.0;
    }
    let n = env.len() - lag;
    env[..n].iter().zip(&env[lag..]).map(|(a, b)| a * b).sum::<f64>() / n as f64
}

/// Where between steps the best distance lies, from the steps beside it, -0.5 to 0.5.
fn refine(env: &[f64], lag: usize) -> f64 {
    let (a, b, c) = (alike(env, lag - 1), alike(env, lag), alike(env, lag + 1));
    let d = a - 2.0 * b + c;
    if d.abs() < 1e-12 { 0.0 } else { (0.5 * (a - c) / d).clamp(-0.5, 0.5) }
}

/// The steps of the beats: each step's best chain of beats ending there is its height plus
/// the best of the chains ending half a beat to two beats before it, less what that
/// distance strays from `lag`. A chain begins anywhere a step is better alone.
fn track(env: &[f64], lag: usize) -> Vec<usize> {
    let mut best = vec![0.0; env.len()];
    let mut from: Vec<Option<usize>> = vec![None; env.len()];
    let p = lag as f64;
    for k in 0..env.len() {
        let (lo, hi) = (k.saturating_sub(2 * lag), k.saturating_sub(lag.div_ceil(2)));
        let mut chosen = (0.0, None);
        for (j, b) in best.iter().enumerate().take(hi.min(k)).skip(lo) {
            let stray = ((k - j) as f64 / p).ln();
            let score = b - TIGHTNESS * stray * stray;
            if score > chosen.0 {
                chosen = (score, Some(j));
            }
        }
        best[k] = env[k] + chosen.0;
        from[k] = chosen.1;
    }
    // The chain ends at the best step of the last beat's worth.
    let tail = env.len().saturating_sub(lag);
    let mut k = (tail..env.len()).max_by(|a, b| best[*a].total_cmp(&best[*b]).then(b.cmp(a))).unwrap_or(0);
    let mut steps = vec![k];
    while let Some(j) = from[k] {
        steps.push(j);
        k = j;
    }
    steps.reverse();
    steps
}
