//! The stretcher (D-10): pitch kept, lengths exact, attacks where the map puts them, the
//! channels together, no seam where the ratio changes, and the same plan for the same
//! input whatever part of it is asked for.

use moody_dsp::stretch::{Grains, HOP, Input, Stretcher, Wsola, attacks_in, play};
use std::f64::consts::TAU;

const RATE: f64 = 48_000.0;

fn sine(hz: f64, secs: f64) -> Vec<f32> {
    (0..(RATE * secs) as usize).map(|i| (0.5 * (TAU * hz * i as f64 / RATE).sin()) as f32).collect()
}

/// A piecewise-linear map through `points` (output, source), carried on past the ends
/// with the slopes of the outer pieces.
struct Map(Vec<(f64, f64)>);

impl Map {
    fn ratio(r: f64) -> Self {
        // Source seconds per output second `1 / r`: `r` times as long, held at the ends of
        // the material as a whole item's stretch is.
        Map(vec![(0.0, 0.0), (4.0 * r, 4.0)])
    }

    fn eval(points: &[(f64, f64)], x: f64) -> f64 {
        let n = points.len();
        let i = points.partition_point(|p| p.0 <= x).clamp(1, n - 1);
        let (a, b) = (points[i - 1], points[i]);
        a.1 + (x - a.0) * (b.1 - a.1) / (b.0 - a.0)
    }

    fn source(&self, x: f64) -> f64 {
        Self::eval(&self.0, x)
    }

    fn output(&self, s: f64) -> f64 {
        let flipped: Vec<(f64, f64)> = self.0.iter().map(|(x, s)| (*s, *x)).collect();
        Self::eval(&flipped, s)
    }

    fn plan(&self, guide: &[(&[f32], i64)], span: (f64, f64)) -> Grains {
        let anchors: Vec<f64> = self.0.iter().map(|p| p.0).collect();
        let (map, inverse) = (|x| self.source(x), |s| self.output(s));
        Wsola.plan(&Input { guide, rate: RATE, map: &map, inverse: &inverse, anchors: &anchors, span })
    }

    /// `secs` of output from 0 of the mono `data`.
    fn render(&self, data: &[f32], secs: f64) -> Vec<f32> {
        let grains = self.plan(&[(data, 0)], (0.0, secs));
        let mut out = vec![0.0; (secs * RATE) as usize];
        play(&grains, data, RATE, 0.0, &mut out);
        out
    }
}

/// The frequency of a steady tone, from its rising zero crossings (interpolated).
fn frequency(x: &[f32]) -> f64 {
    let mut crossings = Vec::new();
    for i in 1..x.len() {
        if x[i - 1] < 0.0 && x[i] >= 0.0 {
            let f = x[i - 1] as f64 / (x[i - 1] - x[i]) as f64;
            crossings.push(i as f64 - 1.0 + f);
        }
    }
    let (first, last) = (crossings[0], crossings[crossings.len() - 1]);
    (crossings.len() - 1) as f64 * RATE / (last - first)
}

/// RMS of each `ms`-long window, in dB.
fn levels(x: &[f32], ms: f64) -> Vec<f64> {
    let n = (RATE * ms / 1000.0) as usize;
    x.chunks_exact(n).map(|c| 10.0 * (c.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / n as f64).log10()).collect()
}

#[test]
fn at_unity_the_stretcher_gives_back_the_source_to_the_bit() {
    let data: Vec<f32> = sine(331.0, 2.0).iter().enumerate().map(|(i, v)| v + 0.1 * ((i * 7919) % 101) as f32 / 101.0).collect();
    let map = Map(vec![(0.0, 0.0), (1.0, 1.0), (2.0, 2.0)]);
    let out = map.render(&data, 1.9);
    let worst = out.iter().zip(&data).skip(10).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert_eq!(worst, 0.0);
}

#[test]
fn a_stretched_tone_keeps_its_pitch_at_every_ratio() {
    for hz in [110.0, 440.0, 2_000.0] {
        let data = sine(hz, 4.0);
        for r in [0.5f64, 0.75, 0.9, 1.1, 1.5, 2.0] {
            let secs: f64 = (3.5 * r).min(7.0);
            let out = Map::ratio(r).render(&data, secs);
            let mid = &out[(0.2 * RATE) as usize..((secs - 0.2) * RATE) as usize];
            let f = frequency(mid);
            assert!((f / hz - 1.0).abs() < 0.002, "{hz} Hz at ×{r}: {f:.2} Hz");
            // And its level stays: within a decibel over every 20 ms.
            let l = levels(mid, 20.0);
            let (lo, hi) = (l.iter().copied().fold(f64::MAX, f64::min), l.iter().copied().fold(f64::MIN, f64::max));
            assert!(hi - lo < 1.0, "{hz} Hz at ×{r}: level from {lo:.2} to {hi:.2} dB");
        }
    }
}

/// Clicks: a short decaying burst every `every` seconds.
fn clicks(secs: f64, every: f64) -> (Vec<f32>, Vec<f64>) {
    let mut data = vec![0.0f32; (secs * RATE) as usize];
    let mut at = Vec::new();
    let mut t = 0.1;
    while t < secs - 0.1 {
        let i0 = (t * RATE) as usize;
        for k in 0..480 {
            data[i0 + k] = (0.8 * (-(k as f64) / 60.0).exp() * (TAU * 1_500.0 * k as f64 / RATE).cos()) as f32;
        }
        at.push(i0 as f64 / RATE);
        t += every;
    }
    (data, at)
}

#[test]
fn attacks_are_found_on_their_first_sample() {
    let (data, at) = clicks(2.0, 0.25);
    let found = attacks_in(&[(&data, 0)], RATE, 0.0, 2.0);
    assert_eq!(found.len(), at.len(), "{found:?}");
    for (f, a) in found.iter().zip(&at) {
        assert!((a - f).abs() < 1.5 / RATE, "{f} for {a}");
    }
}

/// Where the hits of `out` are: each first sample above half the peak after a quiet 50 ms.
fn hits(out: &[f32]) -> Vec<f64> {
    let peak = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let mut found = Vec::new();
    let mut quiet_since = 0usize;
    for (i, v) in out.iter().enumerate() {
        if v.abs() >= peak * 0.5 {
            if i >= quiet_since + (0.05 * RATE) as usize {
                found.push(i as f64 / RATE);
            }
            quiet_since = i;
        }
    }
    found
}

#[test]
fn hits_land_where_the_map_puts_them_once_each_and_lengths_are_exact() {
    let (data, at) = clicks(3.0, 0.3);
    for r in [0.5, 0.8, 1.25, 2.0] {
        let map = Map::ratio(r);
        let secs = 2.8 * r;
        let out = map.render(&data, secs);
        assert_eq!(out.len(), (secs * RATE) as usize);
        let found = hits(&out);
        let expected: Vec<f64> = at.iter().map(|s| map.output(*s)).filter(|x| *x < secs - 0.05).collect();
        assert_eq!(found.len(), expected.len(), "×{r}: one hit each, {found:?}");
        for (f, e) in found.iter().zip(&expected) {
            assert!((f - e).abs() <= 2.0 / RATE, "×{r}: a hit at {f} for {e}");
        }
    }
}

#[test]
fn the_channels_share_one_plan_and_stay_together() {
    let left = sine(300.0, 3.0);
    let right: Vec<f32> = left.iter().map(|v| -0.5 * v).collect();
    let map = Map(vec![(0.0, 0.0), (1.0, 0.8), (2.5, 2.0)]);
    let grains = map.plan(&[(&left, 0), (&right, 0)], (0.0, 2.5));
    let (mut l, mut r) = (vec![0.0; 2 * 48_000], vec![0.0; 2 * 48_000]);
    play(&grains, &left, RATE, 0.0, &mut l);
    play(&grains, &right, RATE, 0.0, &mut r);
    assert!(l.iter().zip(&r).all(|(a, b)| *b == -0.5 * a));
    // Two tones of their own, each kept.
    let other = sine(500.0, 3.0);
    let grains = map.plan(&[(&left, 0), (&other, 0)], (0.0, 2.5));
    play(&grains, &left, RATE, 0.0, &mut l);
    play(&grains, &other, RATE, 0.0, &mut r);
    for (x, hz) in [(&l, 300.0), (&r, 500.0)] {
        let f = frequency(&x[4_800..90_000]);
        assert!((f / hz - 1.0).abs() < 0.003, "{f} for {hz}");
    }
}

#[test]
fn a_tone_runs_on_through_a_change_of_ratio_without_a_seam() {
    // Unity, then slower, then faster, the points not on any grain's natural place.
    let data = sine(220.0, 4.0);
    let map = Map(vec![(0.0, 0.0), (1.013, 1.013), (2.0, 1.6), (2.7, 2.5)]);
    let out = map.render(&data, 2.6);
    let mid = &out[(0.2 * RATE) as usize..(2.5 * RATE) as usize];
    let l = levels(mid, 5.0);
    let (lo, hi) = (l.iter().copied().fold(f64::MAX, f64::min), l.iter().copied().fold(f64::MIN, f64::max));
    assert!(hi - lo < 1.0, "level from {lo:.2} to {hi:.2} dB");
    // No click: the steepest step stays that of the tone itself.
    let step = mid.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    let tone = (TAU * 220.0 / RATE * 0.5) as f32;
    assert!(step < tone * 1.1, "a step of {step} where the tone has {tone}");
    assert!((frequency(mid) / 220.0 - 1.0).abs() < 0.002);
}

#[test]
fn the_same_input_gives_the_same_plan_whatever_part_is_asked_for() {
    let (mut data, _) = clicks(6.0, 0.37);
    for (i, v) in sine(97.0, 6.0).iter().enumerate() {
        data[i] += v * 0.3;
    }
    let map = Map(vec![(0.0, 0.0), (2.0, 2.4), (5.0, 5.5)]);
    let whole = map.plan(&[(&data, 0)], (0.0, 5.0));
    assert_eq!(whole, map.plan(&[(&data, 0)], (0.0, 5.0)), "planned twice");
    // A part, as a split item asks for: the grains it shares with the whole are the same.
    for span in [(1.3, 2.2), (3.05, 4.9), (0.0, 0.5)] {
        let part = map.plan(&[(&data, 0)], span);
        let (a, b) = part.span().unwrap();
        assert!(a <= span.0 && b >= span.1);
        // The grains past the span's ends run on from its anchors; those inside are the whole's.
        let inside: Vec<_> = part.grains().iter().filter(|g| g.x >= span.0 && g.x <= span.1).collect();
        let theirs: Vec<_> = whole.grains().iter().filter(|g| g.x >= span.0 && g.x <= span.1).collect();
        assert!(inside.len() > 10);
        assert_eq!(inside, theirs, "{span:?}");
    }
}

#[test]
fn grains_are_spaced_no_wider_than_a_hop() {
    let data = sine(440.0, 3.0);
    let grains = Map::ratio(1.7).plan(&[(&data, 0)], (0.0, 4.0));
    let g = grains.grains();
    assert!(g.windows(2).all(|w| w[1].x > w[0].x && w[1].x - w[0].x <= HOP + 1e-9));
}
