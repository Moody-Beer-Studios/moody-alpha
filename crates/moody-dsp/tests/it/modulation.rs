//! The modulation effects (chorus, flanger, phaser, vibrato, tremolo), offline: what each
//! does to a sound whose outcome can be told beforehand.

use moody_dsp::fx::{Fx, builtin, flanger, tremolo, vibrato};
use moody_dsp::midi::Transport;
use std::f64::consts::TAU;

const RATE: f64 = 48_000.0;

fn make(name: &str, params: &[(&str, f64)]) -> Box<dyn Fx> {
    let b = builtin(name).unwrap();
    let mut fx = b.make();
    fx.prepare(RATE, 512);
    for (param, value) in params {
        fx.set_param(b.param(param).unwrap_or_else(|| panic!("{name} has no {param}")).id, *value);
    }
    fx.reset();
    fx
}

fn play(fx: &mut dyn Fx, signal: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let mut l = signal.to_vec();
    let mut r = l.clone();
    for (a, b) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
        fx.process(a, b);
    }
    (l, r)
}

fn sine(freq: f64, amp: f64, secs: f64) -> Vec<f32> {
    (0..(secs * RATE) as usize).map(|i| (amp * (TAU * freq * i as f64 / RATE).sin()) as f32).collect()
}

fn noise(secs: f64) -> Vec<f32> {
    let mut seed = 0x1234_5678u32;
    (0..(secs * RATE) as usize)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed as f32 / u32::MAX as f32 - 0.5) * 0.5
        })
        .collect()
}

fn rms_db(x: &[f32]) -> f64 {
    let power = x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64;
    10.0 * power.max(1e-30).log10()
}

/// The level of `x` at `freq`, dB, by correlation over all of it (a single-bin DFT).
fn level_at(x: &[f32], freq: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        let a = TAU * freq * i as f64 / RATE;
        re += *v as f64 * a.cos();
        im += *v as f64 * a.sin();
    }
    20.0 * (2.0 * (re * re + im * im).sqrt() / x.len() as f64).max(1e-12).log10()
}

/// Where a sine's crossings upward are, between frames.
fn crossings(x: &[f32]) -> Vec<f64> {
    (1..x.len())
        .filter(|&i| x[i - 1] < 0.0 && x[i] >= 0.0)
        .map(|i| (i - 1) as f64 + (-x[i - 1] / (x[i] - x[i - 1])) as f64)
        .collect()
}

#[test]
fn a_chorus_spreads_a_tone_into_neighbouring_pitches() {
    // A steady 1 kHz sine is one line; the chorus's moving times smear it over ±a few hertz.
    let tone = sine(1000.0, 0.5, 2.0);
    // One voice at 20 % depth and 1 Hz swings ±6 Hz: sidebands every hertz, the tone itself
    // well down.
    let mut fx = make("chorus", &[("mix", 100.0), ("depth", 20.0), ("rate", 1.0), ("voices", 0.0)]);
    let (l, r) = play(fx.as_mut(), &tone);
    let late = &l[48_000..];
    let dry = level_at(&tone[48_000..], 1000.0);
    assert!(level_at(late, 1000.0) < dry - 6.0, "{:.1} against {dry:.1}", level_at(late, 1000.0));
    let side = (1001..=1008).map(|f| level_at(late, f as f64)).fold(f64::MIN, f64::max);
    assert!(side > dry - 12.0, "{side:.1} against {dry:.1}");
    // The sides differ, from the width.
    let diff: Vec<f32> = l.iter().zip(&r).map(|(a, b)| a - b).collect();
    assert!(rms_db(&diff[24_000..]) > rms_db(late) - 20.0);
    // With no width they are the same.
    let mut fx = make("chorus", &[("width", 0.0)]);
    let (l, r) = play(fx.as_mut(), &tone);
    assert_eq!(l, r);
}

#[test]
fn a_flanger_held_still_notches_at_odd_multiples_of_half_over_its_time() {
    // No depth, no feedback, half and half: a comb of 1 ms has notches at 500 Hz, 1.5 kHz…
    let mut fx = make("flanger", &[("depth", 0.0), ("manual", 1.0), ("feedback", 0.0), ("mix", 50.0)]);
    for (hz, notch) in [(500.0, true), (1000.0, false), (1500.0, true), (2000.0, false)] {
        fx.reset();
        let (l, _) = play(fx.as_mut(), &sine(hz, 0.5, 0.5));
        let db = level_at(&l[4800..], hz) - level_at(&sine(hz, 0.5, 0.5)[4800..], hz);
        if notch {
            assert!(db < -25.0, "{hz} Hz: {db:.1} dB");
        } else {
            assert!(db > -1.0, "{hz} Hz: {db:.1} dB");
        }
    }
    assert_eq!(flanger::time_at(2.0, 0.5, 1.0), 4.0);
}

#[test]
fn a_flangers_feedback_rings_at_its_teeth_and_dies_away() {
    let mut fx = make("flanger", &[("depth", 0.0), ("manual", 1.0), ("feedback", 90.0), ("mix", 100.0)]);
    let mut click = vec![0.0f32; 48_000];
    click[0] = 1.0;
    let (l, _) = play(fx.as_mut(), &click);
    // Repeats every millisecond, each 0.9 of the last.
    let a = l[48].abs();
    let b = l[96].abs();
    assert!(a > 0.1 && (b / a - 0.9).abs() < 0.05, "{a} {b}");
    assert!(fx.tail() > 0.05 && fx.tail() < 0.2, "{}", fx.tail());
    assert!(rms_db(&l[40_000..]) < -100.0);
}

#[test]
fn a_phaser_cuts_somewhere_in_noise_and_moves_the_cut() {
    // White noise in, half wet: the sum has notches, so it is quieter than the noise in
    // some bands; over a turn of the sweep they move, so a band's level changes.
    let n = noise(2.0);
    let mut fx = make("phaser", &[("rate", 1.0), ("feedback", 0.0)]);
    let (l, _) = play(fx.as_mut(), &n);
    let band = |x: &[f32], at: usize| level_at(&x[at..at + 4800], 800.0);
    let levels: Vec<f64> = (0..8).map(|k| band(&l, 48_000 + k * 6000) - band(&n, 48_000 + k * 6000)).collect();
    let (lo, hi) = levels.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    assert!(hi - lo > 10.0, "{levels:?}");
}

#[test]
fn a_vibrato_swings_the_pitch_by_its_depth_and_keeps_the_level() {
    // 100 % depth at 2 Hz: a 440 Hz sine goes between 440·2^(±1/12).
    let mut fx = make("vibrato", &[("rate", 2.0), ("depth", 100.0)]);
    let (l, _) = play(fx.as_mut(), &sine(440.0, 0.5, 2.0));
    let c = crossings(&l[4800..]);
    let periods: Vec<f64> = c.windows(2).map(|w| RATE / (w[1] - w[0])).collect();
    let (lo, hi) = periods.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    let want = (440.0 * 2f64.powf(-1.0 / 12.0), 440.0 * 2f64.powf(1.0 / 12.0));
    assert!((lo - want.0).abs() < 3.0 && (hi - want.1).abs() < 3.0, "{lo:.1}–{hi:.1} Hz, want {want:?}");
    assert!((rms_db(&l[4800..]) - rms_db(&sine(440.0, 0.5, 1.0))).abs() < 0.5);
    assert!((vibrato::swing_secs(1.0, 2.0) - 0.004_732).abs() < 1e-5);
}

#[test]
fn a_vibratos_rise_starts_still_and_comes_in_over_its_time() {
    let mut fx = make("vibrato", &[("rate", 4.0), ("depth", 100.0), ("rise", 1000.0)]);
    let mut signal = vec![0.0f32; 4800];
    signal.extend(sine(440.0, 0.5, 2.0));
    let (l, _) = play(fx.as_mut(), &signal);
    let spread = |from: usize, to: usize| {
        let p: Vec<f64> = crossings(&l[from..to]).windows(2).map(|w| RATE / (w[1] - w[0])).collect();
        p.iter().cloned().fold(f64::MIN, f64::max) - p.iter().cloned().fold(f64::MAX, f64::min)
    };
    let early = spread(4800 + 480, 4800 + 6000);
    let late = spread(4800 + 72_000, 4800 + 90_000);
    assert!(early < 5.0 && late > 40.0, "early {early:.1}, late {late:.1}");
}

#[test]
fn a_tremolo_on_eighths_swells_on_the_beat_by_its_depth() {
    // 70 % depth: from 1 down to 0.3, 10.5 dB; at 120 bpm an eighth is 250 ms.
    let mut fx = make("tremolo", &[("depth", 70.0)]);
    fx.transport(&Transport { playing: true, bpm: 120.0, beat: 0.0, ..Default::default() });
    let dc = vec![0.5f32; 48_000];
    let (l, r) = play(fx.as_mut(), &dc);
    assert_eq!(l, r);
    assert!((l[0] - 0.5).abs() < 1e-3, "the beat's start is the top: {}", l[0]);
    assert!((l[6000] - 0.15).abs() < 2e-3, "half an eighth on is the bottom: {}", l[6000]);
    assert!((l[12_000] - 0.5).abs() < 1e-3);
    let swing = 20.0 * (0.5f64 / 0.15).log10();
    assert!((swing - 10.46).abs() < 0.01);
    assert_eq!(tremolo::gain_at(0.7, -1.0), 1.0 - 0.7);
}

#[test]
fn a_tremolo_in_pan_moves_the_sides_opposite_ways_and_harmonic_the_lows_and_highs() {
    let mut fx = make("tremolo", &[("note", 0.0), ("rate", 2.0), ("depth", 100.0), ("mode", 2.0)]);
    let (l, r) = play(fx.as_mut(), &vec![0.5f32; 24_000]);
    for i in (0..24_000).step_by(1000) {
        assert!((l[i] + r[i] - 0.5).abs() < 1e-3, "{i}: {} + {}", l[i], r[i]);
    }
    // Harmonic: a low and a high tone, each swinging, out of step with each other.
    let mut fx = make("tremolo", &[("note", 0.0), ("rate", 2.0), ("depth", 100.0), ("mode", 1.0)]);
    let both: Vec<f32> = sine(100.0, 0.3, 1.0).iter().zip(sine(5000.0, 0.3, 1.0)).map(|(a, b)| a + b).collect();
    let (l, _) = play(fx.as_mut(), &both);
    // At the top of the turn (phase 0.25 back, so frame 0) the lows are up; half a turn on
    // (125 ms at 2 Hz… a quarter second) the highs are.
    let at = |from: usize, hz: f64| level_at(&l[from..from + 2400], hz);
    assert!(at(0, 100.0) - at(0, 5000.0) > 6.0);
    assert!(at(12_000 - 1200, 5000.0) - at(12_000 - 1200, 100.0) > 6.0);
}
