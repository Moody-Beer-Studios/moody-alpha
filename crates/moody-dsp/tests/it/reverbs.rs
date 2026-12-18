//! The reverbs beyond the plain one (freeze, modulation, the shimmer), offline: what each
//! does to a sound whose outcome can be told beforehand.

use moody_dsp::fx::{Fx, builtin};
use std::f64::consts::{PI, TAU};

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

fn set(fx: &mut dyn Fx, name: &str, param: &str, value: f64) {
    fx.set_param(builtin(name).unwrap().param(param).unwrap().id, value);
}

/// Runs `secs` of a mono signal (silence past its end) through, in blocks of 512, and
/// gives the left channel.
fn play(fx: &mut dyn Fx, signal: &[f32], secs: f64) -> Vec<f32> {
    let n = (secs * RATE) as usize;
    let mut l: Vec<f32> = (0..n).map(|i| signal.get(i).copied().unwrap_or(0.0)).collect();
    let mut r = l.clone();
    for (a, b) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
        fx.process(a, b);
    }
    l
}

fn noise(secs: f64, amp: f32) -> Vec<f32> {
    let mut x = 0x2545_f491_u32;
    (0..(secs * RATE) as usize)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            ((x as f32 / u32::MAX as f32) * 2.0 - 1.0) * amp
        })
        .collect()
}

fn sine(freq: f64, amp: f64, secs: f64) -> Vec<f32> {
    (0..(secs * RATE) as usize).map(|i| (amp * (TAU * freq * i as f64 / RATE).sin()) as f32).collect()
}

/// The level of `x` from `from` to `to` seconds, dB.
fn rms_db(x: &[f32], from: f64, to: f64) -> f64 {
    let part = &x[(from * RATE) as usize..(to * RATE) as usize];
    let power = part.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / part.len() as f64;
    10.0 * power.max(1e-30).log10()
}

/// The power of `x` within a third of a semitone of `freq`, by Goertzel's filter over a
/// band of bins, Hann-windowed.
fn band_power(x: &[f32], freq: f64) -> f64 {
    let n = x.len();
    let window = |i: usize| 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos();
    let mut total = 0.0;
    let (lo, hi) = (freq * 2f64.powf(-1.0 / 36.0), freq * 2f64.powf(1.0 / 36.0));
    let step = RATE / n as f64;
    let mut f = (lo / step).floor() * step;
    while f <= hi {
        let w = 2.0 * PI * f / RATE;
        let (mut s1, mut s2) = (0.0, 0.0);
        for (i, v) in x.iter().enumerate() {
            let s = *v as f64 * window(i) + 2.0 * w.cos() * s1 - s2;
            s2 = s1;
            s1 = s;
        }
        total += s1 * s1 + s2 * s2 - 2.0 * w.cos() * s1 * s2;
        f += step;
    }
    total
}

fn wet(params: &[(&'static str, f64)]) -> Vec<(&'static str, f64)> {
    let mut all = vec![("mix", 100.0), ("low_cut", 20.0), ("high_cut", 20_000.0)];
    all.extend_from_slice(params);
    all
}

// ---- Freeze -------------------------------------------------------------------------

#[test]
fn a_frozen_reverb_holds_its_tail_and_lets_it_go_when_thawed() {
    for name in ["reverb", "shimmer"] {
        let mut fx = make(name, &wet(&[("decay", 1.0), ("shimmer", 0.0)][..if name == "shimmer" { 2 } else { 1 }]));
        // Half a second of noise, frozen as it stops, then six seconds of silence.
        let mut out = play(fx.as_mut(), &noise(0.5, 0.5), 0.5);
        set(fx.as_mut(), name, "freeze", 1.0);
        out.extend(play(fx.as_mut(), &[], 6.0));
        let (early, late) = (rms_db(&out, 1.0, 2.0), rms_db(&out, 5.5, 6.5));
        assert!(early > -40.0, "{name}: frozen at {early:.1} dB");
        assert!((early - late).abs() < 1.5, "{name}: held from {early:.1} dB to {late:.1} dB");
        // Let go, it dies away at its decay: a second later it is 60 dB down, near enough.
        set(fx.as_mut(), name, "freeze", 0.0);
        let after = play(fx.as_mut(), &[], 2.0);
        let gone = rms_db(&after, 1.5, 2.0);
        assert!(gone < late - 50.0, "{name}: thawed, still at {gone:.1} dB from {late:.1} dB");
    }
}

#[test]
fn what_is_played_into_a_frozen_reverb_is_not_heard_in_it() {
    let tail = |burst: bool| {
        let mut fx = make("reverb", &wet(&[("decay", 2.0)]));
        let mut out = play(fx.as_mut(), &noise(0.3, 0.5), 0.3);
        set(fx.as_mut(), "reverb", "freeze", 1.0);
        out.extend(play(fx.as_mut(), &[], 0.2));
        // A loud burst 0.2 s after freezing, or none.
        out.extend(play(fx.as_mut(), &if burst { noise(0.5, 1.0) } else { vec![] }, 2.0));
        out
    };
    assert_eq!(tail(true), tail(false));
}

#[test]
fn freezing_and_thawing_do_not_click() {
    // A low sine rings in the tail; freezing and thawing must not add highs to it.
    let mut fx = make("reverb", &wet(&[("decay", 3.0), ("damping", 80.0), ("high_cut", 2000.0)]));
    let mut out = play(fx.as_mut(), &sine(110.0, 0.5, 1.0), 1.0);
    let at = out.len();
    set(fx.as_mut(), "reverb", "freeze", 1.0);
    out.extend(play(fx.as_mut(), &sine(110.0, 0.5, 1.0), 1.0));
    set(fx.as_mut(), "reverb", "freeze", 0.0);
    out.extend(play(fx.as_mut(), &sine(110.0, 0.5, 1.0), 1.0));
    let thaw = at + RATE as usize;
    // A click is a corner: the second difference of a low tone is tiny, of a corner as
    // large as the step. Thawed, the tone comes in again on top of the tail, so a little
    // louder.
    let corner =
        |range: std::ops::Range<usize>| out[range].windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0.0f32, f32::max);
    let calm = corner(at - 4800..at - 100);
    for edge in [at, thaw] {
        let there = corner(edge - 100..edge + 2000);
        assert!(there < calm * 3.0, "a corner of {there} round {edge}, {calm} elsewhere");
    }
}

// ---- Modulation ---------------------------------------------------------------------

#[test]
fn a_modulated_reverb_keeps_its_decay_and_sounds_different() {
    let ir = |modulation: f64| {
        let mut fx = make("reverb", &wet(&[("decay", 2.0), ("damping", 0.0), ("predelay", 0.0), ("modulation", modulation)]));
        let mut impulse = vec![0.0f32; 1];
        impulse[0] = 1.0;
        play(fx.as_mut(), &impulse, 4.0)
    };
    let (still, swung) = (ir(0.0), ir(100.0));
    assert_ne!(still, swung);
    // Schroeder's backward integration, T30.
    let rt60 = |ir: &[f32]| {
        let mut energy: Vec<f64> = ir.iter().map(|x| (*x as f64).powi(2)).collect();
        for i in (0..energy.len() - 1).rev() {
            energy[i] += energy[i + 1];
        }
        let total = energy[0];
        let at = |level: f64| energy.iter().position(|e| 10.0 * (e / total).log10() <= level).unwrap() as f64 / RATE;
        (at(-35.0) - at(-5.0)) * 2.0
    };
    let got = rt60(&swung);
    assert!((got - 2.0).abs() < 0.3, "a 2 s decay, modulated, measures {got:.2} s");
}

#[test]
fn a_saved_reverb_without_the_new_rows_sounds_as_it_did() {
    // Modulation 0 and freeze off are what a project from before them gets.
    let a = play(make("reverb", &[]).as_mut(), &noise(0.5, 0.5), 2.0);
    let b = play(make("reverb", &[("modulation", 0.0), ("freeze", 0.0)]).as_mut(), &noise(0.5, 0.5), 2.0);
    assert_eq!(a, b);
}

// ---- Shimmer ------------------------------------------------------------------------

#[test]
fn a_shimmers_tail_climbs_an_octave() {
    // A 220 Hz tone, then its tail from 1 to 3 s: how much of it is at 440 Hz, against 220.
    let octave = |shimmer: f64, pitch: f64| {
        let mut fx = make("shimmer", &wet(&[("decay", 4.0), ("shimmer", shimmer), ("pitch", pitch), ("modulation", 0.0)]));
        let out = play(fx.as_mut(), &sine(220.0, 0.5, 0.5), 3.0);
        let tail = &out[RATE as usize..];
        10.0 * (band_power(tail, 440.0) / band_power(tail, 220.0)).log10()
    };
    let (plain, shimmering) = (octave(0.0, 3.0), octave(80.0, 3.0));
    assert!(shimmering > plain + 20.0, "an octave up: {shimmering:.1} dB with shimmer, {plain:.1} dB without");
    // A fifth up lands on 330 Hz, not 440.
    let mut fx = make("shimmer", &wet(&[("decay", 4.0), ("shimmer", 80.0), ("pitch", 2.0), ("modulation", 0.0)]));
    let out = play(fx.as_mut(), &sine(220.0, 0.5, 0.5), 3.0);
    let tail = &out[RATE as usize..];
    assert!(band_power(tail, 330.0) > 10.0 * band_power(tail, 440.0), "a fifth is at 330 Hz");
}

#[test]
fn a_full_shimmer_on_a_long_decay_never_runs_away() {
    let mut fx = make("shimmer", &wet(&[("decay", 30.0), ("size", 100.0), ("damping", 0.0), ("shimmer", 100.0), ("pitch", 1.0)]));
    let out = play(fx.as_mut(), &noise(1.0, 0.9), 20.0);
    // Noise this loud through a 30 s room peaks near 3 without any shimmer.
    let loudest = out.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(loudest < 6.0, "it reached {loudest}");
    let (middle, end) = (rms_db(&out, 4.0, 6.0), rms_db(&out, 18.0, 20.0));
    assert!(end < middle, "it grows: {middle:.1} dB at 5 s, {end:.1} dB at 19 s");
}

#[test]
fn a_shimmers_tail_dies_within_what_it_says() {
    let mut fx = make("shimmer", &wet(&[("decay", 2.0), ("shimmer", 100.0)]));
    let tail = fx.tail();
    let out = play(fx.as_mut(), &noise(0.5, 0.9), 0.5 + tail + 0.5);
    let end = rms_db(&out, 0.5 + tail, 0.5 + tail + 0.5);
    assert!(end < -100.0, "{end:.1} dB after its tail of {tail:.1} s");
}

// ---- Gated reverb -------------------------------------------------------------------

/// A hit: 20 ms of noise, then silence, every `every` seconds for `secs`.
fn hits(every: f64, secs: f64) -> Vec<f32> {
    let burst = noise(0.02, 0.8);
    (0..(secs * RATE) as usize).map(|i| burst.get(i % (every * RATE) as usize).copied().unwrap_or(0.0)).collect()
}

#[test]
fn a_gated_reverb_rings_for_its_length_after_each_hit_and_is_silent_after() {
    let mut fx = make("gated", &wet(&[("length", 250.0), ("release", 10.0), ("threshold", -30.0)]));
    let out = play(fx.as_mut(), &hits(0.5, 2.0), 2.0);
    for hit in [0.0, 0.5, 1.0, 1.5] {
        let ringing = rms_db(&out, hit + 0.05, hit + 0.24);
        let shut = rms_db(&out, hit + 0.27, hit + 0.49);
        assert!(ringing > -40.0, "after the hit at {hit} s it rings: {ringing:.1} dB");
        assert!(shut < -200.0, "after its length it is silent: {shut:.1} dB");
    }
    // Under the threshold nothing opens it.
    let mut fx = make("gated", &wet(&[("threshold", -6.0)]));
    let quiet: Vec<f32> = hits(0.5, 1.0).iter().map(|x| x * 0.1).collect();
    let out = play(fx.as_mut(), &quiet, 1.0);
    assert!(out.iter().all(|x| *x == 0.0), "a quiet hit leaves it shut");
}

#[test]
fn a_gated_reverbs_note_follows_the_tempo() {
    use moody_dsp::midi::Transport;
    // An eighth at 120 bpm is 250 ms; at 60 bpm, 500 ms.
    for (bpm, open) in [(120.0, 0.25), (60.0, 0.5)] {
        let mut fx = make("gated", &wet(&[("note", 6.0), ("release", 5.0)]));
        fx.transport(&Transport { bpm, ..Default::default() });
        let out = play(fx.as_mut(), &hits(2.0, 1.0), 1.0);
        assert!(rms_db(&out, open - 0.05, open - 0.01) > -50.0, "{bpm} bpm: open until {open} s");
        assert!(rms_db(&out, open + 0.01, open + 0.1) < -200.0, "{bpm} bpm: shut after {open} s");
    }
}

// ---- Plate --------------------------------------------------------------------------

fn plate(params: &[(&'static str, f64)]) -> Box<dyn Fx> {
    let mut all = vec![("mix", 100.0), ("low_cut", 20.0), ("predelay", 0.0)];
    all.extend_from_slice(params);
    make("plate", &all)
}

fn impulse() -> Vec<f32> {
    vec![0.8]
}

#[test]
fn a_plates_tail_dies_at_its_decay() {
    for decay in [1.0, 4.0] {
        let mut fx = plate(&[("decay", decay), ("damping", 0.0), ("modulation", 0.0)]);
        let out = play(fx.as_mut(), &impulse(), 0.2 + decay * 0.5 + 0.1);
        // Over half the decay it falls 30 dB.
        let (a, b) = (rms_db(&out, 0.2, 0.3), rms_db(&out, 0.2 + decay * 0.5, 0.3 + decay * 0.5));
        let fall = a - b;
        assert!((fall - 30.0).abs() < 6.0, "decay {decay} s: fell {fall:.1} dB over {} s", decay * 0.5);
    }
}

#[test]
fn a_plate_is_dense_from_the_first_moment() {
    let mut fx = plate(&[]);
    let out = play(fx.as_mut(), &impulse(), 0.2);
    // Within 30 ms the echoes are many: in every millisecond from 30 ms on, something sounds.
    for ms in 30..150 {
        let level = rms_db(&out, ms as f64 / 1000.0, (ms + 1) as f64 / 1000.0);
        assert!(level > -70.0, "a gap at {ms} ms: {level:.1} dB");
    }
}

#[test]
fn a_plate_is_wide() {
    let mut fx = plate(&[]);
    let n = RATE as usize;
    let mut l: Vec<f32> = noise(1.0, 0.5);
    let mut r = l.clone();
    for (a, b) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
        fx.process(a, b);
    }
    let (from, to) = (n / 4, n);
    let dot = |a: &[f32], b: &[f32]| a[from..to].iter().zip(&b[from..to]).map(|(x, y)| (*x as f64) * (*y as f64)).sum::<f64>();
    let correlation = dot(&l, &r) / (dot(&l, &l) * dot(&r, &r)).sqrt();
    assert!(correlation.abs() < 0.5, "left and right correlate {correlation:.2}");
}

#[test]
fn a_frozen_plate_holds_and_lets_go() {
    let mut fx = plate(&[("decay", 1.0)]);
    let mut out = play(fx.as_mut(), &noise(0.5, 0.5), 0.5);
    set(fx.as_mut(), "plate", "freeze", 1.0);
    out.extend(play(fx.as_mut(), &noise(4.0, 0.5), 4.0));
    let (early, late) = (rms_db(&out, 1.0, 1.5), rms_db(&out, 4.0, 4.5));
    assert!(early > -40.0, "frozen at {early:.1} dB");
    assert!((early - late).abs() < 1.5, "held from {early:.1} dB to {late:.1} dB, with noise played into it");
    set(fx.as_mut(), "plate", "freeze", 0.0);
    let after = play(fx.as_mut(), &[], 2.0);
    let gone = rms_db(&after, 1.5, 2.0);
    assert!(gone < late - 50.0, "thawed, still at {gone:.1} dB from {late:.1} dB");
}

#[test]
fn a_long_plate_never_runs_away_and_dies_within_its_tail() {
    let mut fx = plate(&[("decay", 20.0), ("size", 100.0), ("damping", 0.0), ("modulation", 100.0)]);
    let out = play(fx.as_mut(), &noise(1.0, 0.9), 10.0);
    let loudest = out.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(loudest < 4.0, "it reached {loudest}");
    let mut fx = plate(&[("decay", 2.0)]);
    let tail = fx.tail();
    let out = play(fx.as_mut(), &noise(0.5, 0.9), 0.5 + tail + 0.5);
    let end = rms_db(&out, 0.5 + tail, 0.5 + tail + 0.5);
    assert!(end < -100.0, "{end:.1} dB after its tail of {tail:.1} s");
}

// ---- Reverse reverb -----------------------------------------------------------------

fn reverse(params: &[(&'static str, f64)]) -> Box<dyn Fx> {
    let mut all = vec![("mix", 100.0), ("low_cut", 20.0), ("high_cut", 20_000.0)];
    all.extend_from_slice(params);
    make("reverse", &all)
}

#[test]
fn a_reverse_swell_rises_to_its_length_and_stops_dead() {
    for curve in [0.0, 1.0] {
        let mut fx = reverse(&[("length", 500.0), ("curve", curve)]);
        let out = play(fx.as_mut(), &[0.8], 1.0);
        let (early, late) = (rms_db(&out, 0.05, 0.15), rms_db(&out, 0.4, 0.5));
        assert!(late > early + 6.0, "curve {curve}: it swells, {early:.1} dB early, {late:.1} dB late");
        let after = rms_db(&out, 0.6, 1.0);
        assert!(after < late - 40.0, "curve {curve}: after its length it has stopped, {after:.1} dB from {late:.1} dB");
    }
}

#[test]
fn a_reverse_swell_is_as_loud_whatever_its_length() {
    let energy = |ms: f64| {
        let mut fx = reverse(&[("length", ms)]);
        let out = play(fx.as_mut(), &noise(0.05, 0.5), 2.5);
        rms_db(&out, 0.0, 2.5)
    };
    let (short, long) = (energy(200.0), energy(1500.0));
    assert!((short - long).abs() < 3.0, "200 ms: {short:.1} dB, 1.5 s: {long:.1} dB over the same time");
}

#[test]
fn a_reverse_swells_note_follows_the_tempo() {
    use moody_dsp::midi::Transport;
    // A quarter at 120 bpm is 500 ms; at 60 bpm, 1 s.
    for (bpm, ends) in [(120.0, 0.5), (60.0, 1.0)] {
        let mut fx = reverse(&[("note", 9.0)]);
        fx.transport(&Transport { bpm, ..Default::default() });
        let out = play(fx.as_mut(), &[0.8], 1.5);
        let (before, after) = (rms_db(&out, ends - 0.05, ends), rms_db(&out, ends + 0.1, ends + 0.2));
        assert!(before > after + 30.0, "{bpm} bpm: swells until {ends} s ({before:.1} dB), then stops ({after:.1} dB)");
    }
}

// ---- Convolution --------------------------------------------------------------------

fn convolution(params: &[(&'static str, f64)]) -> Box<dyn Fx> {
    let mut all = vec![("mix", 100.0), ("low_cut", 20.0), ("high_cut", 20_000.0), ("width", 100.0)];
    all.extend_from_slice(params);
    make("convolution", &all)
}

/// The response the convolution plays, by a click through it: left and right.
fn response(fx: &mut dyn Fx, secs: f64) -> (Vec<f32>, Vec<f32>) {
    let n = (secs * RATE) as usize;
    let mut l = vec![0.0; n];
    l[0] = 1.0;
    let mut r = l.clone();
    for (a, b) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
        fx.process(a, b);
    }
    (l, r)
}

#[test]
fn a_convolution_is_the_sum_of_its_response_delayed_by_what_came_in() {
    // Linear and in time, across all three parts (the head, the short and the long blocks):
    // two clicks give the response twice, the second where the second click was.
    let mut fx = convolution(&[("response", 1.0)]);
    let (one, _) = response(fx.as_mut(), 1.0);
    fx.reset();
    let n = RATE as usize;
    let at = 3000;
    let mut l = vec![0.0f32; n];
    (l[0], l[at]) = (1.0, 0.5);
    let mut r = l.clone();
    for (a, b) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
        fx.process(a, b);
    }
    let worst = (0..n).map(|i| (l[i] - one[i] - if i >= at { 0.5 * one[i - at] } else { 0.0 }).abs()).fold(0.0f32, f32::max);
    let loudest = one.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(worst < loudest * 1e-3, "{worst} off, the response peaking at {loudest}");
    // The parts meet without a gap or a doubling: the hall's response has no stretch of a
    // block's length that is silent, nor a jump in level where a part takes over.
    let level = |from: usize| one[from..from + 128].iter().map(|v| v * v).sum::<f32>().sqrt();
    for from in (128..RATE as usize / 2).step_by(128) {
        assert!(level(from) > 0.0, "silent at sample {from}");
    }
    for edge in [128, 2048, 4096] {
        let (before, after) = (level(edge - 128), level(edge));
        assert!((after / before).abs().log10().abs() < 0.5, "at sample {edge}: {before} then {after}");
    }
}

#[test]
fn each_response_dies_within_its_length_and_its_tail() {
    for (n, name) in ["Room", "Hall", "Church", "Plate", "Cabinet"].into_iter().enumerate() {
        let mut fx = convolution(&[("response", n as f64)]);
        let tail = fx.tail();
        let (l, r) = response(fx.as_mut(), tail + 0.5);
        let sound = rms_db(&l, 0.0, tail.min(0.05));
        let after = rms_db(&l, tail, tail + 0.5).max(rms_db(&r, tail, tail + 0.5));
        assert!(sound > -60.0, "{name}: it sounds, {sound:.1} dB");
        assert!(after < -200.0, "{name}: silent after its tail of {tail:.2} s, {after:.1} dB");
    }
}

#[test]
fn a_convolutions_length_and_stretch_set_how_long_it_rings() {
    let ringing = |params: &[(&'static str, f64)]| {
        let mut fx = convolution(params);
        let (l, _) = response(fx.as_mut(), 6.0);
        // Where it last rises over −80 dB of its start.
        let start = rms_db(&l, 0.0, 0.05);
        (0..120).rev().map(|k| k as f64 * 0.05).find(|t| rms_db(&l, *t, t + 0.05) > start - 80.0).unwrap_or(0.0)
    };
    let whole = ringing(&[("response", 1.0)]);
    let half = ringing(&[("response", 1.0), ("length", 50.0)]);
    let stretched = ringing(&[("response", 1.0), ("stretch", 150.0)]);
    assert!((half - whole / 2.0).abs() < 0.3, "half the length rings {half:.2} s of {whole:.2} s");
    assert!(stretched > whole * 1.3, "stretched it rings {stretched:.2} s of {whole:.2} s");
}

#[test]
fn a_new_response_takes_over_without_a_click_or_a_gap_of_more_than_a_moment() {
    // A low tone through a dark room: its steps sample to sample are small, and a click
    // would be a step far larger.
    let mut fx = convolution(&[("response", 0.0), ("high_cut", 1000.0)]);
    let tone = sine(110.0, 0.5, 3.0);
    let mut out = play(fx.as_mut(), &tone[..RATE as usize], 1.0);
    set(fx.as_mut(), "convolution", "response", 2.0);
    out.extend(play(fx.as_mut(), &tone[RATE as usize..], 2.0));
    let step = |from: f64, to: f64| {
        out[(from * RATE) as usize..(to * RATE) as usize].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max)
    };
    let (steady, change) = (step(0.5, 1.0), step(1.0, 1.5));
    assert!(change < 2.0 * steady, "a step of {change} where the tone steps {steady}");
    // It fades out and back within 0.3 s of the change, then plays the church.
    let back = rms_db(&out, 1.3, 1.5);
    assert!(back > rms_db(&out, 0.5, 1.0) - 10.0, "it plays again: {back:.1} dB");
}

// ---- Spring -------------------------------------------------------------------------

fn spring(params: &[(&'static str, f64)]) -> Box<dyn Fx> {
    let mut all = vec![("mix", 100.0), ("low_cut", 20.0), ("high_cut", 20_000.0)];
    all.extend_from_slice(params);
    make("spring", &all)
}

/// When the energy of `x` falls between `from` and `to` seconds, on average: its centroid.
fn centroid(x: &[f32], from: f64, to: f64) -> f64 {
    let part = &x[(from * RATE) as usize..(to * RATE) as usize];
    let (mut sum, mut weighted) = (0.0, 0.0);
    for (i, v) in part.iter().enumerate() {
        sum += (*v as f64).powi(2);
        weighted += (*v as f64).powi(2) * i as f64;
    }
    from + weighted / sum.max(1e-30) / RATE
}

fn filtered(x: &[f32], kind: moody_dsp::fx::svf::FilterKind, hz: f64) -> Vec<f32> {
    use moody_dsp::fx::svf::{Coefs, Svf};
    let c = Coefs::new(kind, hz, 0.7, 0.0, RATE);
    let (mut a, mut b) = (Svf::default(), Svf::default());
    x.iter().map(|v| b.tick(&c, a.tick(&c, *v))).collect()
}

#[test]
fn each_repeat_of_a_spring_is_a_chirp_its_highs_after_its_lows() {
    use moody_dsp::fx::svf::FilterKind;
    let mut fx = spring(&[("springs", 0.0), ("tension", 50.0), ("drip", 80.0)]);
    let out = play(fx.as_mut(), &[0.8], 0.3);
    // A trip at tension 50 % is 45 ms; the first repeat's dispersion follows it.
    let (lows, highs) = (filtered(&out, FilterKind::Lowpass, 400.0), filtered(&out, FilterKind::Highpass, 2500.0));
    let (low, high) = (centroid(&lows, 0.03, 0.085), centroid(&highs, 0.03, 0.085));
    assert!(high > low + 0.008, "the lows arrive at {:.1} ms, the highs at {:.1} ms", low * 1000.0, high * 1000.0);
    // With no drip the chirp is far shorter.
    let mut fx = spring(&[("springs", 0.0), ("tension", 50.0), ("drip", 0.0)]);
    let out = play(fx.as_mut(), &[0.8], 0.3);
    let (lows, highs) = (filtered(&out, FilterKind::Lowpass, 400.0), filtered(&out, FilterKind::Highpass, 2500.0));
    let spread = centroid(&highs, 0.03, 0.085) - centroid(&lows, 0.03, 0.085);
    assert!(spread < high - low, "no drip spreads {:.1} ms, full drip {:.1} ms", spread * 1000.0, (high - low) * 1000.0);
}

#[test]
fn a_tauter_spring_repeats_sooner() {
    let first = |tension: f64| {
        let mut fx = spring(&[("springs", 0.0), ("tension", tension)]);
        let out = play(fx.as_mut(), &[0.8], 0.3);
        let loudest = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        out.iter().position(|v| v.abs() > loudest * 0.05).unwrap() as f64 / RATE
    };
    let (slack, taut) = (first(0.0), first(100.0));
    assert!((slack - 0.07).abs() < 0.01 && (taut - 0.02).abs() < 0.01, "slack at {slack:.3} s, taut at {taut:.3} s");
}

#[test]
fn a_spring_dies_at_its_decay_and_never_runs_away() {
    let mut fx = spring(&[("decay", 2.0)]);
    let tail = fx.tail();
    let out = play(fx.as_mut(), &noise(0.3, 0.5), 0.3 + tail + 0.5);
    let (early, middle) = (rms_db(&out, 0.3, 0.5), rms_db(&out, 1.3, 1.5));
    assert!((early - middle - 30.0).abs() < 10.0, "over a second it falls {:.1} dB", early - middle);
    assert!(rms_db(&out, 0.3 + tail, 0.3 + tail + 0.5) < early - 70.0, "it has died after its tail");
    let mut fx = spring(&[("decay", 6.0), ("drip", 100.0), ("springs", 2.0), ("tension", 100.0)]);
    let out = play(fx.as_mut(), &noise(1.0, 0.9), 8.0);
    let loudest = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(loudest < 4.0, "it reached {loudest}");
    assert!(rms_db(&out, 6.0, 8.0) < rms_db(&out, 1.0, 2.0), "it grows");
}

// ---- Cloud --------------------------------------------------------------------------

fn cloud(params: &[(&'static str, f64)]) -> Box<dyn Fx> {
    let mut all = vec![("mix", 100.0)];
    all.extend_from_slice(params);
    make("cloud", &all)
}

#[test]
fn a_note_in_a_cloud_turns_to_a_haze_of_itself_and_its_steps() {
    // Half a second of A, then silence: a second on, the cloud still sounds it.
    let mut fx = cloud(&[("pitch", 0.0), ("feedback", 50.0)]);
    let out = play(fx.as_mut(), &sine(440.0, 0.5, 0.5), 2.5);
    let later = &out[(1.5 * RATE) as usize..(2.5 * RATE) as usize];
    let (a, fifth) = (band_power(later, 440.0), band_power(later, 659.3));
    assert!(rms_db(&out, 1.5, 2.5) > -40.0, "it sounds on: {:.1} dB", rms_db(&out, 1.5, 2.5));
    assert!(a > 100.0 * fifth, "the haze is of the note itself");
    // Moved by octaves, the octave above is there too.
    let mut fx = cloud(&[("pitch", 4.0), ("feedback", 50.0)]);
    let out = play(fx.as_mut(), &sine(440.0, 0.5, 0.5), 2.5);
    let later = &out[(1.5 * RATE) as usize..(2.5 * RATE) as usize];
    let up = band_power(later, 880.0) / band_power(later, 440.0);
    assert!(up > 0.05, "the octave above has {up:.3} of the note's power");
}

#[test]
fn a_frozen_cloud_keeps_its_sound_and_lets_nothing_in() {
    let tail = |burst: bool| {
        let mut fx = cloud(&[("decay", 1.0)]);
        let mut out = play(fx.as_mut(), &noise(1.0, 0.5), 1.0);
        set(fx.as_mut(), "cloud", "freeze", 1.0);
        out.extend(play(fx.as_mut(), &if burst { noise(1.0, 1.0) } else { vec![] }, 4.0));
        out
    };
    let held = tail(false);
    let (early, late) = (rms_db(&held, 2.0, 3.0), rms_db(&held, 4.0, 5.0));
    assert!(early > -40.0 && (early - late).abs() < 3.0, "frozen it holds: {early:.1} dB, then {late:.1} dB");
    // What is played while frozen goes past it: only the room's tail of what the grains
    // already were differs, and nothing of it.
    assert_eq!(tail(true), held);
}

#[test]
fn a_cloud_on_full_feedback_never_runs_away_and_dies_within_its_tail() {
    let mut fx = cloud(&[("feedback", 100.0), ("density", 100.0), ("grain", 500.0), ("spread", 50.0), ("decay", 20.0)]);
    let out = play(fx.as_mut(), &noise(1.0, 0.9), 10.0);
    let loudest = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(loudest < 4.0, "it reached {loudest}");
    let mut fx = cloud(&[("feedback", 30.0), ("spread", 500.0), ("decay", 1.0)]);
    let tail = fx.tail();
    let out = play(fx.as_mut(), &noise(0.5, 0.5), 0.5 + tail + 0.5);
    let end = rms_db(&out, 0.5 + tail, 0.5 + tail + 0.5);
    assert!(end < -80.0, "{end:.1} dB after its tail of {tail:.1} s");
}

#[test]
fn a_convolution_plays_the_response_of_a_file_given_it_at_its_own_rate() {
    // A file at half the rate, a click on the left at 0.1 s and on the right at 0.2 s: the
    // convolution plays each where it was, on its own side.
    let b = builtin("convolution").unwrap();
    let mut fx = b.make();
    let from = RATE / 2.0;
    let mut left = vec![0.0f32; (0.5 * from) as usize];
    let mut right = left.clone();
    left[(0.1 * from) as usize] = 1.0;
    right[(0.2 * from) as usize] = 1.0;
    fx.take_file(vec![left, right], from);
    fx.prepare(RATE, 512);
    for (param, value) in [("mix", 100.0), ("low_cut", 20.0), ("high_cut", 20_000.0), ("width", 100.0), ("response", 5.0)] {
        fx.set_param(b.param(param).unwrap().id, value);
    }
    fx.reset();
    let (l, r) = response(fx.as_mut(), 0.5);
    let loudest = |x: &[f32]| (0..x.len()).max_by(|a, b| x[*a].abs().total_cmp(&x[*b].abs())).unwrap() as f64 / RATE;
    assert!((loudest(&l) - 0.1).abs() < 0.002, "the left at {:.3} s", loudest(&l));
    assert!((loudest(&r) - 0.2).abs() < 0.002, "the right at {:.3} s", loudest(&r));
    assert!(rms_db(&l, 0.15, 0.5) < -100.0, "the left is silent after its click");
}

#[test]
fn a_convolution_with_no_file_given_plays_nothing_from_the_file() {
    let mut fx = convolution(&[("response", 5.0)]);
    let (l, r) = response(fx.as_mut(), 0.5);
    assert!(rms_db(&l, 0.0, 0.5).max(rms_db(&r, 0.0, 0.5)) < -200.0);
}
