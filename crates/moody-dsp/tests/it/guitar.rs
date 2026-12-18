//! The wah, the octaver and the synth, offline: where their pitches land.

use moody_dsp::fx::{Fx, builtin, synth, wah};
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

fn play(fx: &mut dyn Fx, signal: &[f32]) -> Vec<f32> {
    let mut l = signal.to_vec();
    let mut r = l.clone();
    for (a, b) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
        fx.process(a, b);
    }
    assert_eq!(l, r);
    l
}

fn sine(freq: f64, amp: f64, secs: f64) -> Vec<f32> {
    (0..(secs * RATE) as usize).map(|i| (amp * (TAU * freq * i as f64 / RATE).sin()) as f32).collect()
}

/// A plucked-string-like tone: the first six harmonics, falling 6 dB each.
fn string(freq: f64, amp: f64, secs: f64) -> Vec<f32> {
    (0..(secs * RATE) as usize)
        .map(|i| {
            let t = i as f64 / RATE;
            let s: f64 = (1..=6).map(|h| (TAU * freq * h as f64 * t).sin() / h as f64).sum();
            (0.6 * amp * s) as f32
        })
        .collect()
}

fn rms_db(x: &[f32]) -> f64 {
    let power = x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64;
    10.0 * power.max(1e-30).log10()
}

/// The level of `x` at `freq`, dB, by correlation over all of it.
fn level_at(x: &[f32], freq: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        let a = TAU * freq * i as f64 / RATE;
        re += *v as f64 * a.cos();
        im += *v as f64 * a.sin();
    }
    20.0 * (2.0 * (re * re + im * im).sqrt() / x.len() as f64).max(1e-12).log10()
}

const E2: f64 = 82.41;
const A2: f64 = 110.0;

#[test]
fn an_analog_octavers_sub_1_on_a_low_e_sounds_an_octave_under_it() {
    let out = play(make("octaver", &[("sub_1", 100.0), ("dry", 0.0)]).as_mut(), &string(E2, 0.5, 2.0));
    let tail = &out[24_000..];
    let (sub, string) = (level_at(tail, E2 / 2.0), level_at(tail, E2));
    assert!(sub > -24.0 && sub > string + 12.0, "sub {sub:.1}, string {string:.1} dB");
}

#[test]
fn sub_2_is_two_octaves_down_and_up_1_one_octave_up() {
    let s = string(E2, 0.5, 2.0);
    let out = play(make("octaver", &[("sub_1", 0.0), ("sub_2", 100.0), ("dry", 0.0)]).as_mut(), &s);
    let (two, one) = (level_at(&out[24_000..], E2 / 4.0), level_at(&out[24_000..], E2 / 2.0));
    assert!(two > -30.0 && two > one + 12.0, "−2 {two:.1}, −1 {one:.1} dB");
    let s = sine(A2, 0.5, 1.0);
    let out = play(make("octaver", &[("sub_1", 0.0), ("up_1", 100.0), ("dry", 0.0)]).as_mut(), &s);
    let (up, root) = (level_at(&out[12_000..], 2.0 * A2), level_at(&out[12_000..], A2));
    assert!(up > -30.0 && up > root + 20.0, "+1 {up:.1}, root {root:.1} dB");
}

#[test]
fn a_poly_octaver_takes_a_chord_down_whole() {
    // A2 and E3 together: both are heard an octave down.
    let chord: Vec<f32> = sine(A2, 0.3, 2.0).iter().zip(sine(1.5 * A2, 0.3, 2.0)).map(|(a, b)| a + b).collect();
    let out = play(make("octaver", &[("mode", 1.0), ("sub_1", 100.0), ("dry", 0.0)]).as_mut(), &chord);
    let tail = &out[24_000..];
    let (a, e, between) = (level_at(tail, A2 / 2.0), level_at(tail, 0.75 * A2), level_at(tail, 0.62 * A2));
    assert!(a > -30.0 && e > -30.0 && a.min(e) > between + 10.0, "A {a:.1}, E {e:.1}, between {between:.1} dB");
}

#[test]
fn the_wahs_pedal_moves_its_peak_from_the_bottom_of_its_range_to_the_top() {
    let level = |pedal: f64, hz: f64| {
        let mut fx = make("wah", &[("pedal", pedal)]);
        let out = play(fx.as_mut(), &sine(hz, 0.25, 0.5));
        (level_at(&out[12_000..], hz), fx.readout().unwrap().get(wah::PEAK_HZ))
    };
    let (low_down, at_heel) = level(0.0, 350.0);
    let (low_up, at_toe) = level(100.0, 350.0);
    let (high_down, _) = level(0.0, 2200.0);
    let (high_up, _) = level(100.0, 2200.0);
    assert!((at_heel - 350.0).abs() < 1.0 && (at_toe - 2200.0).abs() < 2.0, "{at_heel}, {at_toe}");
    assert!(low_down > low_up + 12.0, "350 Hz: heel {low_down:.1}, toe {low_up:.1} dB");
    assert!(high_up > high_down + 12.0, "2.2 kHz: heel {high_down:.1}, toe {high_up:.1} dB");
}

#[test]
fn an_auto_wah_opens_further_the_harder_the_string_is_hit() {
    let peak = |amp: f64| {
        let mut fx = make("wah", &[("mode", 1.0)]);
        play(fx.as_mut(), &string(A2, amp, 0.5));
        fx.readout().unwrap().get(wah::PEAK_HZ)
    };
    let (soft, hard) = (peak(0.02), peak(0.5));
    assert!(hard > 2.0 * soft, "soft {soft:.0} Hz, hard {hard:.0} Hz");
}

#[test]
fn the_synth_hears_an_a2_and_plays_it_an_octave_down() {
    let mut fx = make("synth", &[("glide", 0.0)]);
    let out = play(fx.as_mut(), &string(A2, 0.4, 1.5));
    let r = fx.readout().unwrap();
    let (heard, played) = (r.get(synth::HEARD_HZ) as f64, r.get(synth::PLAYED_HZ) as f64);
    assert!((heard / A2 - 1.0).abs() < 0.01 && (played / (A2 / 2.0) - 1.0).abs() < 0.01, "{heard:.2}, {played:.2}");
    let tail = &out[24_000..];
    let (note, string) = (level_at(tail, A2 / 2.0), level_at(tail, A2));
    assert!(note > -30.0, "{note:.1} dB at 55 Hz, {string:.1} dB at 110 Hz");
}

#[test]
fn the_synth_falls_silent_by_its_release_once_the_string_stops() {
    let mut s = string(A2, 0.4, 1.0);
    s.extend(std::iter::repeat_n(0.0, 48_000));
    let out = play(make("synth", &[("release", 100.0)]).as_mut(), &s);
    let (playing, after) = (rms_db(&out[24_000..48_000]), rms_db(&out[48_000 + 19_200..]));
    assert!(playing > -30.0 && after < -90.0, "playing {playing:.1}, after {after:.1} dB");
}

#[test]
fn the_synth_says_nothing_over_silence() {
    let out = play(make("synth", &[]).as_mut(), &vec![0.0; 48_000]);
    assert!(out.iter().all(|v| *v == 0.0));
}
