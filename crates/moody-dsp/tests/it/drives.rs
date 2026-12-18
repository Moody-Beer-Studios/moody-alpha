//! The drives (overdrive, distortion, fuzz), offline: what each does to a sine.

use moody_dsp::fx::{Fx, builtin};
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

/// Where the harmonics of `hz` land once folded back from twice the rate: each harmonic
/// up to `count`, taken round 96 kHz and into the sound's half, that is not a harmonic itself.
fn folds(hz: u32, count: u32) -> Vec<f64> {
    let mut out: Vec<f64> = (1..=count)
        .map(|k| {
            let f = (k * hz) % 96_000;
            let f = if f > 48_000 { 96_000 - f } else { f };
            if f > 24_000 { 48_000 - f } else { f }
        })
        .filter(|f| f % hz != 0 && *f > 20)
        .map(f64::from)
        .collect();
    out.sort_by(f64::total_cmp);
    out.dedup();
    out
}

#[test]
fn a_fuzz_on_a_sine_keeps_what_folds_back_60_db_under_it() {
    // 1100 Hz: its harmonics fold back between them. A second, the bins whole hertz.
    let out = play(make("fuzz", &[("gate", -90.0)]).as_mut(), &sine(1100.0, 0.5, 1.5));
    let x = &out[24_000..72_000];
    let tone = level_at(x, 1100.0);
    let (worst, at) =
        folds(1100, 300).into_iter().map(|f| (level_at(x, f), f)).fold((f64::MIN, 0.0), |a, b| if b.0 > a.0 { b } else { a });
    assert!(worst < tone - 60.0, "{worst:.1} dB at {at} Hz against {tone:.1} dB");
}

#[test]
fn each_drive_at_its_defaults_is_about_as_loud_as_what_came_in() {
    let sound = sine(220.0, 0.25, 1.0);
    let level = rms_db(&sound);
    for name in ["overdrive", "distortion", "fuzz"] {
        let out = play(make(name, &[]).as_mut(), &sound);
        let db = rms_db(&out[4800..]);
        assert!((db - level).abs() < 6.0, "{name}: {db:.1} against {level:.1} dB");
    }
}

#[test]
fn tight_keeps_the_low_strings_cleaner() {
    // A low E: with the low cut at 300 Hz before the clip, less of it is clipped, so less of
    // its third harmonic.
    let e = sine(82.41, 0.25, 1.0);
    let third = |tight: f64| {
        let out = play(make("overdrive", &[("tight", tight), ("tone", 100.0)]).as_mut(), &e);
        level_at(&out[4800..], 3.0 * 82.41) - level_at(&out[4800..], 82.41)
    };
    let (loose, tight) = (third(20.0), third(300.0));
    assert!(tight < loose - 6.0, "tight {tight:.1}, loose {loose:.1} dB");
}

#[test]
fn clean_mixes_the_sound_under_the_overdrive() {
    let s = sine(220.0, 0.25, 0.5);
    let none = play(make("overdrive", &[("drive", 0.0), ("tone", 100.0), ("tight", 20.0), ("level", -24.0)]).as_mut(), &s);
    let half = play(
        make("overdrive", &[("drive", 0.0), ("tone", 100.0), ("tight", 20.0), ("level", -24.0), ("clean", 50.0)]).as_mut(),
        &s,
    );
    assert!(rms_db(&half[4800..]) > rms_db(&none[4800..]) + 6.0);
}

#[test]
fn the_distortions_op_amp_clips_harder_than_silicon_and_led_is_more_open() {
    let s = sine(220.0, 0.25, 1.0);
    let run =
        |clip: f64| play(make("distortion", &[("clip", clip), ("drive", 20.0), ("tone", 100.0), ("tight", 20.0)]).as_mut(), &s);
    let (silicon, led, opamp) = (run(0.0), run(1.0), run(2.0));
    // The hard clip's corners reach far up: much more of its ninth harmonic; LED, with more
    // headroom, less.
    let ninth = |x: &[f32]| level_at(&x[4800..], 1980.0) - level_at(&x[4800..], 220.0);
    assert!(ninth(&opamp) > ninth(&silicon) + 10.0, "{:.1} against {:.1}", ninth(&opamp), ninth(&silicon));
    assert!(ninth(&led) < ninth(&silicon) - 6.0, "{:.1} against {:.1}", ninth(&led), ninth(&silicon));
}

#[test]
fn the_fuzzs_octave_doubles_the_pitch_and_its_gate_shuts_what_is_quiet() {
    let s = sine(220.0, 0.25, 1.0);
    let out = play(make("fuzz", &[("octave", 1.0), ("tone", 100.0)]).as_mut(), &s);
    assert!(level_at(&out[4800..], 440.0) > level_at(&out[4800..], 220.0) + 10.0);
    // −70 dB is under the gate's −60: nothing; −40 dB is over: the fuzz.
    let quiet = play(make("fuzz", &[]).as_mut(), &sine(220.0, 10f64.powf(-70.0 / 20.0), 0.5));
    assert!(rms_db(&quiet[4800..]) < -100.0, "{:.1} dB", rms_db(&quiet[4800..]));
    let loud = play(make("fuzz", &[]).as_mut(), &sine(220.0, 10f64.powf(-40.0 / 20.0), 0.5));
    assert!(rms_db(&loud[4800..]) > -30.0, "{:.1} dB", rms_db(&loud[4800..]));
}

#[test]
fn a_starved_fuzz_lets_the_quiet_end_of_a_note_drop_out() {
    let s = sine(220.0, 0.002, 0.5);
    let full = play(make("fuzz", &[("gate", -90.0)]).as_mut(), &s);
    let starved = play(make("fuzz", &[("gate", -90.0), ("bias", 0.0)]).as_mut(), &s);
    assert!(
        rms_db(&starved[4800..]) < rms_db(&full[4800..]) - 6.0,
        "{:.1} against {:.1}",
        rms_db(&starved[4800..]),
        rms_db(&full[4800..])
    );
}
