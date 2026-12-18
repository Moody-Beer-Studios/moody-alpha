//! The beat of hits played without a click: their tempo and where each beat falls.

use moody_analysis::{Analysis, DEFAULT_SENSITIVITY, beats, threshold};
use std::f32::consts::TAU;

/// Beats from `start` whose distance goes from `from` to `to` seconds evenly, `n` of them.
fn played(start: f64, n: usize, from: f64, to: f64) -> Vec<f64> {
    let mut t = start;
    (0..n)
        .map(|i| {
            let now = t;
            t += from + (to - from) * i as f64 / (n - 1).max(1) as f64;
            now
        })
        .collect()
}

/// Strong hits on the beats and weaker ones between, a little off, as a hand plays.
fn strummed(beats: &[f64]) -> Vec<(f64, f32)> {
    let mut hits = Vec::new();
    for (i, w) in beats.windows(2).enumerate() {
        let wobble = [0.004, -0.006, 0.002, -0.003][i % 4];
        hits.push((w[0] + wobble, if i % 4 == 0 { 30.0 } else { 18.0 }));
        if i % 2 == 1 {
            hits.push(((w[0] + w[1]) / 2.0 + wobble, 6.0));
        }
    }
    hits.push((*beats.last().unwrap(), 18.0));
    hits
}

#[test]
fn a_steady_player_has_their_tempo_and_their_first_hit_is_the_first_beat() {
    let played = played(1.3, 24, 0.625, 0.625);
    let found = beats(&strummed(&played)).expect("a beat");
    assert!((found.bpm() - 96.0).abs() < 1.0, "{} bpm", found.bpm());
    assert!((found.times[0] - (1.3 + 0.004)).abs() < 1e-6, "{:?}", &found.times[..3]);
    assert_eq!(found.times.len(), 24);
    for (f, p) in found.times.iter().zip(&played) {
        assert!((f - p).abs() < 0.01, "{f} against {p}");
    }
}

#[test]
fn a_player_who_slows_is_followed_beat_by_beat() {
    // From 100 to 88 bpm.
    let played = played(0.8, 32, 0.6, 60.0 / 88.0);
    let found = beats(&strummed(&played)).expect("a beat");
    assert_eq!(found.times.len(), 32);
    for (f, p) in found.times.iter().zip(&played) {
        assert!((f - p).abs() < 0.01, "{f} against {p}");
    }
}

#[test]
fn a_beat_with_nothing_played_on_it_is_carried_across() {
    let played = played(0.5, 20, 0.5, 0.5);
    let hits: Vec<(f64, f32)> = played.iter().enumerate().filter(|(i, _)| *i != 9 && *i != 10).map(|(_, t)| (*t, 20.0)).collect();
    let found = beats(&hits).expect("a beat");
    assert_eq!(found.times.len(), 20);
    assert!((found.times[9] - played[9]).abs() < 0.015, "{} against {}", found.times[9], played[9]);
}

#[test]
fn a_few_hits_have_no_beat() {
    assert_eq!(beats(&[(0.5, 20.0), (1.1, 20.0), (1.9, 20.0)]), None);
    assert_eq!(beats(&[]), None);
}

#[test]
fn the_beat_of_a_recorded_riff_is_found_from_its_onsets() {
    // Plucks at 104 bpm from 0.7 s, a louder one at each bar.
    const RATE: u32 = 48_000;
    let beat = 60.0 / 104.0;
    let mut audio = vec![0.0f32; (RATE as f64 * 12.0) as usize];
    let mut at = Vec::new();
    for i in 0..20 {
        let t = 0.7 + i as f64 * beat;
        at.push(t);
        let level = if i % 4 == 0 { 0.6 } else { 0.35 };
        let start = (t * RATE as f64) as usize;
        for (k, o) in audio[start..].iter_mut().take(RATE as usize / 2).enumerate() {
            let s = k as f32 / RATE as f32;
            *o += level * (TAU * 196.0 * s).sin() * (-s / 0.12).exp();
        }
    }
    let analysis = Analysis::of(RATE, &[audio]);
    let hits: Vec<(f64, f32)> = analysis
        .onsets_in(0, u64::MAX, threshold(DEFAULT_SENSITIVITY))
        .map(|o| (o.frame as f64 / RATE as f64, o.strength))
        .collect();
    let found = beats(&hits).expect("a beat");
    assert!((found.bpm() - 104.0).abs() < 1.5, "{} bpm", found.bpm());
    assert_eq!(found.times.len(), 20);
    for (f, p) in found.times.iter().zip(&at) {
        assert!((f - p).abs() < 0.005, "{f} against {p}");
    }
}
