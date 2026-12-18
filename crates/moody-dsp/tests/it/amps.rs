//! The amp and the cab, offline.

use moody_dsp::fx::{Fx, amp, builtin, cab};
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

fn play(fx: &mut dyn Fx, l: &[f32], r: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let (mut l, mut r) = (l.to_vec(), r.to_vec());
    for (a, b) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
        fx.process(a, b);
    }
    (l, r)
}

fn noise(n: usize, seed: u32) -> Vec<f32> {
    let mut x = seed;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as f32 / u32::MAX as f32 - 0.5
        })
        .collect()
}

fn sine(freq: f64, secs: f64) -> Vec<f32> {
    (0..(secs * RATE) as usize).map(|i| (0.25 * (TAU * freq * i as f64 / RATE).sin()) as f32).collect()
}

fn rms_db(x: &[f32]) -> f64 {
    10.0 * (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).max(1e-30).log10()
}

/// The cab's response played plainly: what comes out of `x` through `h`.
fn convolve(x: &[f32], h: &[f32]) -> Vec<f32> {
    (0..x.len()).map(|n| (0..h.len().min(n + 1)).map(|k| h[k] * x[n - k]).sum()).collect()
}

#[test]
fn a_cab_plays_its_response_from_the_first_sample_on_each_side() {
    // Response A alone, no cuts: the same as the response convolved plainly, at once (no
    // latency), and each side through it on its own.
    let mut fx = make("cab", &[("blend", 0.0), ("low_cut", 20.0), ("high_cut", 20_000.0)]);
    let (l, r) = (noise(9000, 7), noise(9000, 11));
    let (out_l, out_r) = play(fx.as_mut(), &l, &r);
    let mut h = cab::own(1, RATE);
    cab::normalise(&mut h, RATE);
    for (side, (x, out)) in [(&l, &out_l), (&r, &out_r)].into_iter().enumerate() {
        let want = convolve(x, &h);
        let worst = want.iter().zip(out.iter()).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(worst < 1e-4, "side {side}: {worst}");
    }
}

#[test]
fn a_cab_keeps_the_mids_and_takes_the_fizz_away() {
    for which in 0..4 {
        let mut fx = make("cab", &[("response_a", which as f64), ("blend", 0.0), ("high_cut", 20_000.0)]);
        let mids = play(fx.as_mut(), &sine(1500.0, 0.5), &sine(1500.0, 0.5)).0;
        fx.reset();
        let fizz = play(fx.as_mut(), &sine(12_000.0, 0.5), &sine(12_000.0, 0.5)).0;
        let (m, f) = (rms_db(&mids[4800..]), rms_db(&fizz[4800..]));
        assert!(m - f > 24.0, "{}: {m:.1} against {f:.1} dB", cab::CABS[which]);
        assert!((m - rms_db(&sine(1500.0, 0.1))).abs() < 6.0, "{}: {m:.1} dB", cab::CABS[which]);
    }
}

#[test]
fn blend_goes_from_a_to_b() {
    let x = noise(4800, 3);
    let run = |params: &[(&str, f64)]| play(make("cab", params).as_mut(), &x, &x).0;
    let (a, b) = (run(&[("blend", 0.0)]), run(&[("blend", 100.0)]));
    assert_eq!(run(&[("blend", 0.0), ("response_b", 0.0)]), a, "B is not heard at 0 %");
    assert_eq!(run(&[("blend", 100.0), ("response_a", 3.0)]), b, "A is not heard at 100 %");
    let half = run(&[("blend", 50.0)]);
    let mid: Vec<f32> = a.iter().zip(&b).map(|(p, q)| 0.5 * (p + q)).collect();
    assert!(half.iter().zip(&mid).all(|(p, q)| (p - q).abs() < 1e-5));
}

#[test]
fn a_cabs_file_is_its_first_channel_at_the_rate() {
    // A response of one click 10 ms in, at 96 kHz: the sound 10 ms later, as loud.
    let mut ir = vec![0.0f32; 4800];
    ir[960] = 1.0;
    let b = builtin("cab").unwrap();
    let mut fx = b.make();
    fx.take_file(vec![ir, vec![0.5; 4800]], 96_000.0);
    fx.prepare(RATE, 512);
    for (p, v) in [("response_a", cab::FILE as f64), ("blend", 0.0), ("low_cut", 20.0), ("high_cut", 20_000.0)] {
        fx.set_param(b.param(p).unwrap().id, v);
    }
    fx.reset();
    assert_eq!(fx.readout().unwrap().get(cab::HAS_FILE), 1.0);
    let mut click = vec![0.0f32; 2400];
    click[0] = 1.0;
    let (l, _) = play(fx.as_mut(), &click, &click);
    let peak = (0..l.len()).max_by(|a, b| l[*a].abs().total_cmp(&l[*b].abs())).unwrap();
    assert_eq!(peak, 480);
    assert!((l[480] - 1.0).abs() < 0.05, "{}", l[480]);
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

/// The amp's tone stack left flat: no knob lifts or cuts.
const FLAT: [(&str, f64); 4] = [("bass", 50.0), ("mid", 50.0), ("treble", 50.0), ("presence", 0.0)];

fn amp(params: &[(&str, f64)]) -> Box<dyn Fx> {
    let all: Vec<(&str, f64)> = FLAT.iter().copied().chain(params.iter().copied()).collect();
    make("amp", &all)
}

#[test]
fn the_amps_voices_go_from_clean_to_lead() {
    // A sine at −12 dB: Clean turned down keeps it nearly clean; Crunch adds; Lead turned up
    // is all but a square.
    let s = sine(220.0, 1.0);
    let third = |params: &[(&str, f64)]| {
        let out = play(amp(params).as_mut(), &s, &s).0;
        level_at(&out[4800..], 660.0) - level_at(&out[4800..], 220.0)
    };
    let clean = third(&[("model", 0.0), ("gain", 0.0)]);
    let crunch = third(&[("model", 1.0)]);
    let lead = third(&[("model", 2.0), ("gain", 100.0)]);
    assert!(clean < -30.0, "clean {clean:.1} dB");
    assert!(crunch > clean + 10.0 && lead > -14.0, "crunch {crunch:.1}, lead {lead:.1} dB");
}

#[test]
fn the_amps_sides_are_one_and_its_level_stays_near_what_came_in() {
    let s = sine(220.0, 1.0);
    let quiet: Vec<f32> = s.iter().map(|v| v * 0.2).collect();
    for model in 0..4 {
        let (l, r) = play(amp(&[("model", model as f64)]).as_mut(), &s, &quiet);
        assert_eq!(l, r);
        let db = rms_db(&l[4800..]);
        assert!(db > -30.0 && db < -6.0, "model {model}: {db:.1} dB");
    }
}

#[test]
fn the_bass_voice_keeps_a_low_bs_fundamental_that_the_leads_low_cut_thins() {
    // Each voice's low B against its 400 Hz, both played quietly enough to stay clean.
    let low = |model: f64| {
        let at = |hz: f64| {
            let s: Vec<f32> = sine(hz, 1.0).iter().map(|v| v * 0.05).collect();
            let out = play(amp(&[("model", model), ("gain", 0.0)]).as_mut(), &s, &s).0;
            level_at(&out[9600..], hz)
        };
        at(30.87) - at(400.0)
    };
    let (bass, lead) = (low(3.0), low(2.0));
    assert!(bass > -6.0 && bass > lead + 6.0, "bass {bass:.1}, lead {lead:.1} dB");
}

#[test]
fn sag_pulls_the_power_stage_down_while_it_is_played_hard() {
    let s = sine(110.0, 1.0);
    let loud: Vec<f32> = s.iter().map(|v| v * 3.0).collect();
    let mut fx = amp(&[("model", 2.0), ("gain", 80.0), ("sag", 100.0)]);
    play(fx.as_mut(), &loud, &loud);
    let sagged = fx.readout().unwrap().get(amp::SAG_DB);
    let mut fx = amp(&[("model", 2.0), ("gain", 80.0), ("sag", 0.0)]);
    play(fx.as_mut(), &loud, &loud);
    assert!(sagged < -3.0, "{sagged:.1} dB");
    assert_eq!(fx.readout().unwrap().get(amp::SAG_DB), 0.0);
}

/// A capture of the simplest kind: a Linear model (an impulse response) of these taps.
fn linear_nam(taps: &[f32], rate: f64) -> Vec<u8> {
    let weights: Vec<String> = taps.iter().map(|t| t.to_string()).collect();
    format!(
        r#"{{"version":"0.5.4","architecture":"Linear","config":{{"receptive_field":{},"bias":false}},"weights":[{}],"sample_rate":{rate}}}"#,
        taps.len(),
        weights.join(",")
    )
    .into_bytes()
}

fn capture(bytes: Vec<u8>, params: &[(&str, f64)]) -> Box<dyn Fx> {
    let b = builtin("amp").unwrap();
    let mut fx = b.make();
    fx.take_bytes(bytes);
    fx.prepare(RATE, 512);
    let all = FLAT.iter().copied().chain([("model", amp::CAPTURE as f64), ("gain", 50.0)]).chain(params.iter().copied());
    for (p, v) in all {
        fx.set_param(b.param(p).unwrap().id, v);
    }
    fx.reset();
    fx
}

#[test]
fn a_capture_at_the_engines_rate_is_played_as_it_is() {
    // Two frames late and half as loud.
    let mut fx = capture(linear_nam(&[0.0, 0.0, 0.5], 48_000.0), &[]);
    assert_eq!(fx.latency(), 0);
    let readout = fx.readout().unwrap();
    assert_eq!(
        (readout.get(amp::HAS_CAPTURE), readout.get(amp::CAPTURE_RATE), readout.get(amp::CAPTURE_KIND)),
        (1.0, 48_000.0, 2.0)
    );
    let x = noise(2000, 5);
    let (l, r) = play(fx.as_mut(), &x, &x);
    assert_eq!(l, r);
    for i in 2..2000 {
        assert!((l[i] - 0.5 * x[i - 2]).abs() < 1e-6, "{i}: {} against {}", l[i], 0.5 * x[i - 2]);
    }
}

#[test]
fn a_capture_at_another_rate_is_resampled_both_ways_within_a_millisecond() {
    // At 44.1 kHz, a capture that passes the sound as it is: a tone comes back as loud, at
    // its pitch, as late as the latency says.
    let mut fx = capture(linear_nam(&[1.0], 44_100.0), &[]);
    let latency = fx.latency();
    assert!(latency > 0 && (latency as f64) < 0.001 * RATE, "{latency} frames");
    let s = sine(1000.0, 1.0);
    let (l, _) = play(fx.as_mut(), &s, &s);
    let back = &l[4800 + latency..];
    let want = &s[4800..s.len() - latency];
    let worst = back.iter().zip(want).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(worst < 0.01, "{worst}");
}

#[test]
fn an_amp_set_to_capture_without_one_is_silent_and_says_so() {
    let mut fx = amp(&[("model", amp::CAPTURE as f64)]);
    assert_eq!(fx.readout().unwrap().get(amp::HAS_CAPTURE), 0.0);
    let s = sine(220.0, 0.2);
    let (l, _) = play(fx.as_mut(), &s, &s);
    assert!(l.iter().all(|v| *v == 0.0));
}
