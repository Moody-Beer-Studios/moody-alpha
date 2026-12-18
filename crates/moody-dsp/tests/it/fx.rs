//! The built-in processors, offline and deterministic: what each does to a signal,
//! checked against the analytic responses and the standards they follow.

use moody_dsp::complex::Complex;
use moody_dsp::fx::{Fx, analyser, builtin, compressor, delay, eq, gate, limiter, loudness, saturator, tuner};
use moody_dsp::midi::Transport;
use moody_dsp::spectrum::Spectrum;
use std::f64::consts::{PI, TAU};

/// A built-in prepared at `rate` with these parameters set, and reset as the engine does.
fn make(name: &str, rate: f64, params: &[(&str, f64)]) -> Box<dyn Fx> {
    let b = builtin(name).unwrap();
    let mut fx = b.make();
    fx.prepare(rate, 512);
    for (param, value) in params {
        fx.set_param(b.param(param).unwrap_or_else(|| panic!("{name} has no {param}")).id, *value);
    }
    fx.reset();
    fx
}

fn set(fx: &mut dyn Fx, name: &str, param: &str, value: f64) {
    fx.set_param(builtin(name).unwrap().param(param).unwrap().id, value);
}

/// Runs a stereo signal through in blocks of 512, as the engine does.
fn run(fx: &mut dyn Fx, l: &mut [f32], r: &mut [f32]) {
    for (a, b) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
        fx.process(a, b);
    }
}

fn sine(freq: f64, amp: f64, secs: f64, rate: f64) -> Vec<f32> {
    (0..(secs * rate) as usize).map(|i| (amp * (TAU * freq * i as f64 / rate).sin()) as f32).collect()
}

fn noise(n: usize, amp: f32) -> Vec<f32> {
    let mut x = 0x2545_f491_u32;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            ((x as f32 / u32::MAX as f32) * 2.0 - 1.0) * amp
        })
        .collect()
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}

fn db(x: f64) -> f64 {
    20.0 * x.log10()
}

// ---- EQ ----------------------------------------------------------------------------

/// The RBJ Audio EQ Cookbook's biquads (Robert Bristow-Johnson), written out apart from
/// the EQ, as (b, a) normalised by a0.
fn rbj(kind: &str, freq: f64, q: f64, gain: f64, rate: f64) -> ([f64; 3], [f64; 3]) {
    let w0 = TAU * freq / rate;
    let (cos, alpha) = (w0.cos(), w0.sin() / (2.0 * q));
    let a = 10f64.powf(gain / 40.0);
    let (b, den) = match kind {
        "lowpass" => ([(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0], [1.0 + alpha, -2.0 * cos, 1.0 - alpha]),
        "highpass" => ([(1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0], [1.0 + alpha, -2.0 * cos, 1.0 - alpha]),
        "notch" => ([1.0, -2.0 * cos, 1.0], [1.0 + alpha, -2.0 * cos, 1.0 - alpha]),
        "bell" => ([1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a], [1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a]),
        "lowshelf" => {
            let s = 2.0 * a.sqrt() * alpha;
            (
                [
                    a * ((a + 1.0) - (a - 1.0) * cos + s),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                    a * ((a + 1.0) - (a - 1.0) * cos - s),
                ],
                [(a + 1.0) + (a - 1.0) * cos + s, -2.0 * ((a - 1.0) + (a + 1.0) * cos), (a + 1.0) + (a - 1.0) * cos - s],
            )
        }
        "highshelf" => {
            let s = 2.0 * a.sqrt() * alpha;
            (
                [
                    a * ((a + 1.0) + (a - 1.0) * cos + s),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                    a * ((a + 1.0) + (a - 1.0) * cos - s),
                ],
                [(a + 1.0) - (a - 1.0) * cos + s, 2.0 * ((a - 1.0) - (a + 1.0) * cos), (a + 1.0) - (a - 1.0) * cos - s],
            )
        }
        _ => unreachable!(),
    };
    (b.map(|x| x / den[0]), den.map(|x| x / den[0]))
}

fn rbj_db(sections: &[([f64; 3], [f64; 3])], freq: f64, rate: f64) -> f64 {
    let z = Complex::cis(-TAU * freq / rate);
    sections
        .iter()
        .map(|(b, a)| {
            let num = Complex::new(b[0], 0.0) + z * b[1] + z * z * b[2];
            let den = Complex::new(a[0], 0.0) + z * a[1] + z * z * a[2];
            20.0 * (num / den).norm().log10()
        })
        .sum()
}

/// Every band type as the cookbook has it, at `freq`, `q` and `gain`.
fn cookbook(kind: usize, freq: f64, q: f64, gain: f64, rate: f64) -> Vec<([f64; 3], [f64; 3])> {
    let butterworth = [0.541_196_100_146_197, 1.306_562_964_876_376_7 * q / std::f64::consts::FRAC_1_SQRT_2];
    match kind {
        eq::LOW_CUT_12 => vec![rbj("highpass", freq, q, 0.0, rate)],
        eq::LOW_CUT_24 => butterworth.iter().map(|q| rbj("highpass", freq, *q, 0.0, rate)).collect(),
        eq::LOW_SHELF => vec![rbj("lowshelf", freq, q, gain, rate)],
        eq::BELL => vec![rbj("bell", freq, q, gain, rate)],
        eq::HIGH_SHELF => vec![rbj("highshelf", freq, q, gain, rate)],
        eq::HIGH_CUT_12 => vec![rbj("lowpass", freq, q, 0.0, rate)],
        eq::HIGH_CUT_24 => butterworth.iter().map(|q| rbj("lowpass", freq, *q, 0.0, rate)).collect(),
        _ => vec![rbj("notch", freq, q, 0.0, rate)],
    }
}

/// An EQ with band 2 set so, and the rest as they come (flat).
fn one_band(kind: usize, freq: f64, gain: f64, q: f64, rate: f64) -> Box<dyn Fx> {
    make("eq", rate, &[("type_2", kind as f64), ("freq_2", freq), ("gain_2", gain), ("q_2", q)])
}

/// The level a sine of `freq` comes out at, dB, once the filter has settled.
fn measured_db(fx: &mut dyn Fx, freq: f64, rate: f64) -> f64 {
    fx.reset();
    let mut l = sine(freq, 0.25, 0.6, rate);
    let mut r = l.clone();
    let input = rms(&l[l.len() / 2..]);
    run(fx, &mut l, &mut r);
    db(rms(&l[l.len() / 2..]) / input)
}

#[test]
fn every_eq_band_type_has_the_cookbook_response() {
    for rate in [44_100.0, 48_000.0, 192_000.0] {
        for kind in 0..eq::TYPES.len() {
            let (freq, gain, q) = (1000.0, 7.5, if kind == eq::LOW_CUT_24 || kind == eq::HIGH_CUT_24 { 0.9 } else { 1.7 });
            let band = eq::BandSettings { on: true, kind, freq, gain, q };
            let want = cookbook(kind, freq, q, gain, rate);
            // The analytic response the window draws, across the band.
            let mut f = 20.0;
            while f < 20_000.0 {
                let (got, want) = (band.response_db(f, rate), rbj_db(&want, f, rate));
                // A notch's floor is minus infinity: compare it where it is finite.
                if want > -60.0 {
                    assert!((got - want).abs() < 0.01, "{} at {rate} Hz, {f:.0} Hz: {got} {want}", eq::TYPES[kind]);
                }
                f *= 1.25;
            }
            // And what the running EQ does, at the centre and far either side.
            let mut fx = one_band(kind, freq, gain, q, rate);
            for f in [1000.0, 125.0, 8000.0] {
                let (got, want) = (measured_db(fx.as_mut(), f, rate), rbj_db(&want, f, rate));
                if want > -60.0 {
                    assert!((got - want).abs() < 0.05, "{} at {rate} Hz, {f} Hz measured: {got} {want}", eq::TYPES[kind]);
                }
            }
        }
    }
}

#[test]
fn an_eq_left_flat_is_bit_transparent() {
    let mut fx = make("eq", 48_000.0, &[]);
    let (mut l, mut r) = (noise(48_000, 0.9), noise(48_000, 0.5));
    let (dry_l, dry_r) = (l.clone(), r.clone());
    run(fx.as_mut(), &mut l, &mut r);
    assert!(l == dry_l && r == dry_r);
    // Back to flat after a boost: once the glide has settled, transparent again.
    set(fx.as_mut(), "eq", "gain_3", 6.0);
    run(fx.as_mut(), &mut l.clone(), &mut r.clone());
    set(fx.as_mut(), "eq", "gain_3", 0.0);
    run(fx.as_mut(), &mut noise(48_000, 0.1), &mut noise(48_000, 0.1));
    let (mut l, mut r) = (dry_l.clone(), dry_r.clone());
    run(fx.as_mut(), &mut l, &mut r);
    assert!(l == dry_l && r == dry_r);
}

#[test]
fn an_eq_at_192_khz_is_stable_and_at_the_right_frequency() {
    let rate = 192_000.0;
    let mut fx = one_band(eq::BELL, 1000.0, 12.0, 1.0, rate);
    let got = measured_db(fx.as_mut(), 1000.0, rate);
    assert!((got - 12.0).abs() < 0.05, "{got}");
    assert!(measured_db(fx.as_mut(), 100.0, rate).abs() < 0.3);
    // Steep cuts at both ends with a high Q: an impulse rings, then dies away.
    let mut fx = make(
        "eq",
        rate,
        &[
            ("type_1", eq::LOW_CUT_24 as f64),
            ("freq_1", 20.0),
            ("q_1", 18.0),
            ("type_6", eq::HIGH_CUT_24 as f64),
            ("freq_6", 20_000.0),
            ("q_6", 18.0),
        ],
    );
    let mut l = vec![0.0f32; 192_000 * 4];
    l[0] = 1.0;
    let mut r = l.clone();
    run(fx.as_mut(), &mut l, &mut r);
    assert!(l.iter().all(|x| x.is_finite()));
    let end = rms(&l[l.len() - 19_200..]);
    assert!(end < 1e-6, "still ringing after 4 s: {end}");
    let cut = one_band(eq::HIGH_CUT_12, 20_000.0, 0.0, std::f64::consts::FRAC_1_SQRT_2, rate);
    let mut cut = cut;
    let at = measured_db(cut.as_mut(), 20_000.0, rate);
    assert!((at + 3.01).abs() < 0.05, "a 12 dB cut is −3 dB at its frequency: {at}");
}

#[test]
fn sweeping_an_eq_band_does_not_click() {
    // A 1 kHz sine through a bell whose frequency, gain, Q, type and switch are moved as a
    // hand would, a value every 5 ms: the output moves no faster than the loudest sine it
    // can be, so no step stands out.
    let rate = 48_000.0;
    let mut fx = make("eq", rate, &[("gain_2", 12.0), ("freq_2", 200.0)]);
    let (amp, secs) = (0.25, 3.0);
    let mut l = sine(1000.0, amp, secs, rate);
    let mut r = l.clone();
    let step = 240;
    for (n, (a, b)) in l.chunks_mut(step).zip(r.chunks_mut(step)).enumerate() {
        let t = n as f64 * step as f64 / rate;
        set(fx.as_mut(), "eq", "freq_2", 200.0 * 25f64.powf((t / 1.0).min(1.0)));
        set(fx.as_mut(), "eq", "gain_2", 12.0 * (TAU * t).cos());
        set(fx.as_mut(), "eq", "q_2", 0.5 + 3.0 * (PI * t).sin().abs());
        if n == 300 {
            set(fx.as_mut(), "eq", "type_2", eq::LOW_CUT_12 as f64);
        }
        if n == 400 {
            set(fx.as_mut(), "eq", "on_2", 0.0);
        }
        if n == 500 {
            set(fx.as_mut(), "eq", "on_2", 1.0);
        }
        fx.process(a, b);
    }
    let most = 10f64.powf(12.5 / 20.0) * amp * TAU * 1000.0 / rate;
    let jump = l.windows(2).map(|w| (w[1] - w[0]).abs() as f64).fold(0.0, f64::max);
    assert!(jump < most * 1.1, "a jump of {jump} where a sine moves {most} at most");
    assert!(l.iter().all(|x| x.is_finite()));

    // The gain thrown from one end to the other at once, under a low sine, glides.
    let mut fx = make("eq", rate, &[("gain_2", -24.0), ("freq_2", 100.0)]);
    let mut l = sine(100.0, amp, 1.0, rate);
    let mut r = l.clone();
    let half = l.len() / 2;
    run(fx.as_mut(), &mut l[..half], &mut r[..half]);
    set(fx.as_mut(), "eq", "gain_2", 24.0);
    run(fx.as_mut(), &mut l[half..], &mut r[half..]);
    let most = 10f64.powf(24.0 / 20.0) * amp * TAU * 100.0 / rate;
    let jump = l.windows(2).map(|w| (w[1] - w[0]).abs() as f64).fold(0.0, f64::max);
    assert!(jump < most * 1.1, "a jump of {jump} where a sine moves {most} at most");
}

#[test]
fn the_eq_leaves_what_it_puts_out_for_the_window() {
    let rate = 48_000.0;
    let mut fx = make("eq", rate, &[]);
    let readout = fx.readout().expect("the EQ has a readout");
    assert_eq!(readout.get(eq::RATE), 48_000.0);
    let mut l = sine(3000.0, 0.5, 0.2, rate);
    let mut r = l.clone();
    run(fx.as_mut(), &mut l, &mut r);
    let mut spectrum = Spectrum::default();
    assert!(spectrum.update(&readout, 0.0, 0.0));
    assert!(!spectrum.update(&readout, 0.0, 0.1), "nothing new, nothing changes");
    let peak = (0..spectrum.db.len()).max_by(|a, b| spectrum.db[*a].total_cmp(&spectrum.db[*b])).unwrap();
    assert_eq!(peak, Spectrum::bin(3000.0, rate).round() as usize);
}

// ---- Compressor ----------------------------------------------------------------------

/// A constant level (DC) of `dbfs` for `secs`, through `fx`; the level that comes out at
/// the end, dB.
fn dc_through(fx: &mut dyn Fx, dbfs: f64, secs: f64, rate: f64) -> f64 {
    let n = (secs * rate) as usize;
    let mut l = vec![10f64.powf(dbfs / 20.0) as f32; n];
    let mut r = l.clone();
    run(fx, &mut l, &mut r);
    db(l[n - 1] as f64)
}

#[test]
fn the_compressor_follows_its_static_curve() {
    let rate = 48_000.0;
    for detection in [0.0, 1.0] {
        for knee in [0.0, 10.0] {
            let params = [
                ("threshold", -20.0),
                ("ratio", 4.0),
                ("knee", knee),
                ("attack", 1.0),
                ("release", 10.0),
                ("detection", detection),
            ];
            for level in [-40.0, -26.0, -22.0, -20.0, -17.0, -10.0, 0.0] {
                let mut fx = make("compressor", rate, &params);
                let got = dc_through(fx.as_mut(), level, 0.3, rate);
                let want = compressor::curve(level, -20.0, 4.0, knee);
                assert!((got - want).abs() < 0.05, "{level} dB, knee {knee}, detection {detection}: {got} {want}");
            }
        }
    }
    // The soft knee meets the straight parts where it ends.
    assert!((compressor::curve(-15.0, -20.0, 4.0, 10.0) - (-18.75)).abs() < 1e-9);
    assert_eq!(compressor::curve(-25.0, -20.0, 4.0, 10.0), -25.0);
}

#[test]
fn make_up_gain_raises_everything_and_auto_make_up_follows_the_curve() {
    let rate = 48_000.0;
    let mut fx = make("compressor", rate, &[("threshold", -20.0), ("ratio", 4.0), ("knee", 0.0), ("makeup", 6.0)]);
    assert!((dc_through(fx.as_mut(), -30.0, 0.2, rate) + 24.0).abs() < 0.05);
    let mut fx = make("compressor", rate, &[("threshold", -20.0), ("ratio", 4.0), ("knee", 0.0), ("auto_makeup", 1.0)]);
    let auto = compressor::auto_makeup(-20.0, 4.0, 0.0);
    assert!((auto - 7.5).abs() < 1e-9, "{auto}");
    assert!((dc_through(fx.as_mut(), -30.0, 0.2, rate) - (-30.0 + auto)).abs() < 0.05);
    // Mix at 0 is the dry signal, exactly.
    let mut fx = make("compressor", rate, &[("threshold", -40.0), ("mix", 0.0)]);
    let (mut l, mut r) = (noise(9600, 0.8), noise(9600, 0.3));
    let dry = l.clone();
    run(fx.as_mut(), &mut l, &mut r);
    assert_eq!(l, dry);
}

#[test]
fn the_compressors_attack_and_release_are_the_time_constants_of_its_reduction() {
    let rate = 48_000.0;
    let (attack, release) = (20.0, 200.0);
    let params = [("threshold", -20.0), ("ratio", 20.0), ("knee", 0.0), ("attack", attack), ("release", release)];
    let mut fx = make("compressor", rate, &params);
    let n = rate as usize;
    // A step from −40 to 0 dBFS, then back: the reduction goes to 19 dB and back to 0.
    let mut l: Vec<f32> = (0..3 * n).map(|i| if (n..2 * n).contains(&i) { 1.0 } else { 0.01 }).collect();
    let mut r = l.clone();
    run(fx.as_mut(), &mut l, &mut r);
    let reduction = |i: usize| -db(l[i] as f64 / if (n..2 * n).contains(&i) { 1.0 } else { 0.01 });
    let full = reduction(2 * n - 1);
    assert!((full - 19.0).abs() < 0.01, "{full}");
    let reached = |from: usize, want: f64, rising: bool| {
        (from..from + n).find(|i| if rising { reduction(*i) >= want } else { reduction(*i) <= want }).unwrap() - from
    };
    let rise = reached(n, full * (1.0 - (-1f64).exp()), true) as f64 / rate * 1000.0;
    let fall = reached(2 * n, full * (-1f64).exp(), false) as f64 / rate * 1000.0;
    assert!((rise - attack).abs() < attack * 0.05, "attack {rise} ms");
    assert!((fall - release).abs() < release * 0.05, "release {fall} ms");
}

#[test]
fn the_compressor_reports_its_gain_reduction_and_rests_while_idle() {
    let rate = 48_000.0;
    let mut fx = make("compressor", rate, &[("threshold", -20.0), ("ratio", 4.0), ("knee", 0.0), ("attack", 1.0)]);
    let readout = fx.readout().unwrap();
    dc_through(fx.as_mut(), 0.0, 0.1, rate);
    assert!((readout.get(compressor::REDUCTION) + 15.0).abs() < 0.1, "{}", readout.get(compressor::REDUCTION));
    assert!(readout.get(compressor::INPUT).abs() < 0.01);
    fx.idle();
    assert_eq!(readout.get(compressor::REDUCTION), 0.0);
}

// ---- Limiter ------------------------------------------------------------------------

#[test]
fn the_limiter_never_lets_a_sample_past_its_ceiling() {
    for rate in [44_100.0, 48_000.0, 192_000.0] {
        let n = rate as usize;
        let mut nasty: Vec<Vec<f32>> = vec![
            noise(n, 8.0),
            (0..n).map(|i| if i % 2 == 0 { 1.0 } else { -1.0 }).collect(),
            (0..n).map(|i| if i % 1000 == 0 { 100.0 } else { 0.0 }).collect(),
            (0..n).map(|i| if i < n / 2 { 0.001 } else { 30.0 }).collect(),
            sine(57.0, 4.0, 1.0, rate),
            (0..n).map(|i| ((i as f64 / n as f64).powi(2) * 20_000.0 * TAU * i as f64 / rate).sin() as f32 * 3.0).collect(),
        ];
        // Every block length, so that nothing hangs on a block boundary.
        nasty.push(noise(n, 1.5));
        for (case, signal) in nasty.iter().enumerate() {
            for ceiling in [-0.1, -1.0, -12.0] {
                let mut fx = make("limiter", rate, &[("ceiling", ceiling), ("input", 12.0), ("release", 5.0)]);
                let (mut l, mut r) = (signal.clone(), signal.iter().map(|x| -x * 0.7).collect::<Vec<_>>());
                let mut at = 0;
                let mut block = 1;
                while at < l.len() {
                    let end = (at + block).min(l.len());
                    fx.process(&mut l[at..end], &mut r[at..end]);
                    at = end;
                    block = block % 700 + 37;
                }
                let most = l.iter().chain(&r).fold(0.0f32, |m, x| m.max(x.abs()));
                let limit = 10f64.powf(ceiling / 20.0) as f32;
                assert!(most <= limit, "case {case} at {rate} Hz, ceiling {ceiling}: {most} > {limit}");
            }
        }
    }
}

#[test]
fn the_limiter_says_its_latency_and_is_transparent_below_its_ceiling() {
    for rate in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
        let mut fx = make("limiter", rate, &[("ceiling", -1.0)]);
        let latency = fx.latency();
        assert_eq!(latency, (limiter::LOOKAHEAD_SECS * rate).round() as usize);
        let mut l = vec![0.0f32; 4096];
        l[100] = 0.5;
        let mut r = l.clone();
        run(fx.as_mut(), &mut l, &mut r);
        let at = l.iter().position(|x| *x != 0.0).unwrap();
        assert_eq!((at, l[at]), (100 + latency, 0.5), "at {rate} Hz");
        // Below the ceiling it is a delay and nothing else, bit for bit.
        let mut fx = make("limiter", rate, &[("ceiling", -1.0)]);
        let dry = noise(20_000, 0.8);
        let (mut l, mut r) = (dry.clone(), dry.clone());
        run(fx.as_mut(), &mut l, &mut r);
        assert_eq!(&l[latency..], &dry[..dry.len() - latency]);
    }
}

#[test]
fn the_limiter_reports_its_gain_reduction() {
    let mut fx = make("limiter", 48_000.0, &[("ceiling", -6.0)]);
    let readout = fx.readout().unwrap();
    let (mut l, mut r) = (vec![1.0f32; 4800], vec![1.0f32; 4800]);
    run(fx.as_mut(), &mut l, &mut r);
    assert!((readout.get(limiter::REDUCTION) + 6.0).abs() < 0.05, "{}", readout.get(limiter::REDUCTION));
    fx.idle();
    assert_eq!(readout.get(limiter::REDUCTION), 0.0);
}

// ---- Reverb -------------------------------------------------------------------------

/// The reverb's answer to an impulse, left channel, `secs` long.
fn impulse_response(params: &[(&str, f64)], secs: f64, rate: f64) -> Vec<f32> {
    let mut all = vec![("mix", 100.0), ("damping", 0.0), ("low_cut", 20.0), ("high_cut", 20_000.0), ("predelay", 0.0)];
    all.extend_from_slice(params);
    let mut fx = make("reverb", rate, &all);
    let mut l = vec![0.0f32; (secs * rate) as usize];
    l[0] = 1.0;
    let mut r = l.clone();
    run(fx.as_mut(), &mut l, &mut r);
    l
}

/// RT60 from the impulse response by Schroeder's backward integration, fitted from −5 to
/// −35 dB (T30), as ISO 3382 has it.
fn rt60(ir: &[f32], rate: f64) -> f64 {
    let mut energy: Vec<f64> = ir.iter().map(|x| (*x as f64).powi(2)).collect();
    for i in (0..energy.len() - 1).rev() {
        energy[i] += energy[i + 1];
    }
    let total = energy[0];
    let at = |level: f64| energy.iter().position(|e| 10.0 * (e / total).log10() <= level).unwrap() as f64 / rate;
    (at(-35.0) - at(-5.0)) * 2.0
}

#[test]
fn the_reverbs_tail_follows_its_decay() {
    let rate = 48_000.0;
    for decay in [1.0, 3.0] {
        let ir = impulse_response(&[("decay", decay)], decay * 2.0, rate);
        let got = rt60(&ir, rate);
        assert!((got - decay).abs() < decay * 0.15, "decay {decay} s measures {got} s");
    }
    let fx = make("reverb", rate, &[("decay", 3.0), ("predelay", 100.0)]);
    assert!((fx.tail() - (0.1 + 3.0 * 2.4)).abs() < 1e-9);
}

#[test]
fn the_reverbs_energy_falls_steadily() {
    let rate = 48_000.0;
    let ir = impulse_response(&[("decay", 1.5), ("damping", 50.0)], 3.0, rate);
    let window = (0.1 * rate) as usize;
    let energies: Vec<f64> = ir.chunks(window).map(|c| c.iter().map(|x| (*x as f64).powi(2)).sum()).collect();
    for (n, pair) in energies.windows(2).enumerate().skip(2) {
        assert!(pair[1] < pair[0], "window {n} rises: {} then {}", pair[0], pair[1]);
    }
}

#[test]
fn a_dry_reverb_is_its_input_and_silence_stays_silent() {
    let rate = 48_000.0;
    let mut fx = make("reverb", rate, &[("mix", 0.0)]);
    let (mut l, mut r) = (noise(9600, 0.9), noise(9600, 0.2));
    let (dl, dr) = (l.clone(), r.clone());
    run(fx.as_mut(), &mut l, &mut r);
    assert!(l == dl && r == dr);
    let mut fx = make("reverb", rate, &[("mix", 100.0)]);
    let (mut l, mut r) = (vec![0.0f32; 48_000], vec![0.0f32; 48_000]);
    run(fx.as_mut(), &mut l, &mut r);
    assert!(l.iter().chain(&r).all(|x| *x == 0.0));
}

#[test]
fn a_reverb_tail_dies_to_true_silence_and_never_into_subnormals() {
    let rate = 48_000.0;
    let mut fx = make("reverb", rate, &[("mix", 100.0), ("decay", 1.0)]);
    let (mut l, mut r) = (noise(4800, 1.0), noise(4800, 1.0));
    run(fx.as_mut(), &mut l, &mut r);
    // Silence after the burst: in blocks, until a whole block is exact zero.
    let mut silent_after = None;
    for block in 0..2000 {
        let (mut l, mut r) = (vec![0.0f32; 512], vec![0.0f32; 512]);
        fx.process(&mut l, &mut r);
        assert!(l.iter().chain(&r).all(|x| *x == 0.0 || x.is_normal()), "a subnormal in block {block}");
        let loudest = l.iter().chain(&r).fold(0.0f32, |m, x| m.max(x.abs()));
        let secs = block as f64 * 512.0 / rate;
        if secs > 3.0 {
            assert!(loudest < 1e-7, "still at {} dB after {secs} s", db(loudest as f64));
        }
        if loudest == 0.0 {
            silent_after = Some(secs);
            break;
        }
    }
    let silent_after = silent_after.expect("the tail never reached true silence");
    assert!(silent_after < 15.0, "{silent_after}");
}

// ---- Analyser and loudness ----------------------------------------------------------

#[test]
fn the_analyser_passes_its_input_bit_for_bit_and_shows_a_sine_in_its_bin() {
    let rate = 44_100.0;
    let mut fx = make("analyser", rate, &[]);
    let readout = fx.readout().unwrap();
    assert_eq!(readout.get(analyser::RATE), 44_100.0);
    let mut l = sine(2500.0, 0.5, 0.5, rate);
    let mut r = noise(l.len(), 0.0);
    r.copy_from_slice(&l);
    let dry = l.clone();
    run(fx.as_mut(), &mut l, &mut r);
    assert_eq!(l, dry);
    let mut spectrum = Spectrum::default();
    spectrum.update(&readout, analyser::average_secs(0.0), 0.0);
    let peak = (0..spectrum.db.len()).max_by(|a, b| spectrum.db[*a].total_cmp(&spectrum.db[*b])).unwrap();
    assert_eq!(peak, Spectrum::bin(2500.0, rate).round() as usize);
    assert!((spectrum.db[peak] - db(0.5) as f32).abs() < 1.6, "{}", spectrum.db[peak]);
}

#[test]
fn the_loudness_meter_passes_its_input_and_reads_minus_23_lufs() {
    let rate = 48_000.0;
    let mut fx = make("loudness", rate, &[]);
    let readout = fx.readout().unwrap();
    assert!(!loudness::measured(readout.get(loudness::INTEGRATED)));
    let mut l = sine(997.0, 10f64.powf(-23.0 / 20.0), 5.0, rate);
    let mut r = l.clone();
    let dry = l.clone();
    run(fx.as_mut(), &mut l, &mut r);
    assert_eq!(l, dry);
    for at in [loudness::MOMENTARY, loudness::SHORT_TERM, loudness::INTEGRATED] {
        assert!((readout.get(at) + 23.0).abs() < 0.1, "{at}: {}", readout.get(at));
    }
    assert!((readout.get(loudness::TRUE_PEAK) + 23.0).abs() < 0.2);
    // Reset from the window, taken in while idle or playing; a reset of the graph too.
    readout.request_reset();
    fx.idle();
    assert!(!loudness::measured(readout.get(loudness::INTEGRATED)));
    run(fx.as_mut(), &mut l, &mut r);
    assert!(loudness::measured(readout.get(loudness::INTEGRATED)));
    fx.reset();
    assert!(!loudness::measured(readout.get(loudness::INTEGRATED)));
}

#[test]
fn the_chooser_offers_the_built_ins_in_order() {
    let names: Vec<&str> = moody_dsp::fx::BUILTINS.iter().map(|b| b.name).collect();
    assert_eq!(
        names,
        [
            "eq",
            "compressor",
            "limiter",
            "gate",
            "saturator",
            "reverb",
            "shimmer",
            "plate",
            "spring",
            "gated",
            "reverse",
            "convolution",
            "cloud",
            "delay",
            "tape",
            "pitch_delay",
            "reverse_delay",
            "multi_tap",
            "granular_delay",
            "stutter",
            "overdrive",
            "distortion",
            "fuzz",
            "chorus",
            "flanger",
            "phaser",
            "vibrato",
            "tremolo",
            "amp",
            "cab",
            "wah",
            "octaver",
            "synth",
            "drums",
            "sampler",
            "piano",
            "board",
            "utility",
            "tuner",
            "analyser",
            "loudness"
        ]
    );
    for b in moody_dsp::fx::BUILTINS {
        for p in b.params {
            assert!(p.min <= p.default && p.default <= p.max, "{}.{}", b.name, p.name);
            assert!(b.params.iter().filter(|q| q.id == p.id || q.name == p.name).count() == 1, "{}.{}", b.name, p.name);
            assert!((p.value_at(p.position(p.default)) - p.default).abs() < 1e-9, "{}.{}", b.name, p.name);
        }
    }
}

// ---- Gate --------------------------------------------------------------------------

#[test]
fn the_gate_silences_what_is_under_its_threshold_and_passes_what_is_over() {
    let rate = 48_000.0;
    let mut fx = make("gate", rate, &[("threshold", -40.0), ("release", 20.0)]);
    // Quiet hiss, then a loud tone, then the hiss again.
    let hiss = noise(rate as usize, 0.003);
    let tone = sine(220.0, 0.3, 1.0, rate);
    let mut l: Vec<f32> = hiss.iter().chain(&tone).chain(&hiss).copied().collect();
    let mut r = l.clone();
    let input = l.clone();
    run(fx.as_mut(), &mut l, &mut r);
    let n = rate as usize;
    assert!(rms(&l[n / 2..n]) < 1e-6, "the hiss before is silenced: {}", rms(&l[n / 2..n]));
    let passed = rms(&l[n + n / 10..2 * n]) / rms(&input[n + n / 10..2 * n]);
    assert!((passed - 1.0).abs() < 1e-4, "the tone passes whole: {passed}");
    assert!(rms(&l[2 * n + n / 2..]) < 1e-6, "the hiss after is silenced again");
    assert_eq!(l, r);
}

#[test]
fn the_gate_closes_only_to_its_range_and_holds_before_it_closes() {
    let rate = 48_000.0;
    let mut fx = make("gate", rate, &[("threshold", -30.0), ("range", -20.0), ("hold", 100.0), ("release", 5.0)]);
    let readout = fx.readout().unwrap();
    let mut l = sine(220.0, 0.5, 0.5, rate);
    l.extend(sine(220.0, 0.01, 1.0, rate));
    let mut r = l.clone();
    let input = l.clone();
    run(fx.as_mut(), &mut l, &mut r);
    let n = (0.5 * rate) as usize;
    // Within the hold the quiet part still passes whole; well after it, 20 dB down.
    let held = rms(&l[n + 480..n + 2400]) / rms(&input[n + 480..n + 2400]);
    assert!((held - 1.0).abs() < 1e-3, "held open: {held}");
    let closed = db(rms(&l[l.len() - 4800..]) / rms(&input[input.len() - 4800..]));
    assert!((closed + 20.0).abs() < 0.1, "closed to its range: {closed:.2} dB");
    assert_eq!(readout.get(gate::OPEN), 0.0);
    assert!((readout.get(gate::GAIN) + 20.0).abs() < 0.1);
    // Its history: a pair of key level and gain every 25 ms, the latest closed.
    let mut history = [0.0; 2 * gate::HISTORY];
    readout.latest(&mut history);
    let last = &history[history.len() - 2..];
    assert!(last[0] < -30.0 && (last[1] + 20.0).abs() < 0.2, "{last:?}");
    assert!(history.chunks(2).any(|pair| pair[1] > -0.01), "it was open earlier");
}

#[test]
fn the_gates_key_filter_keeps_it_shut_on_what_it_cuts() {
    let rate = 48_000.0;
    // A loud low thump, under a key high-pass at 1 kHz, does not open it.
    let mut fx = make("gate", rate, &[("threshold", -30.0), ("key_hp", 1000.0)]);
    let mut l = sine(60.0, 0.5, 0.5, rate);
    let mut r = l.clone();
    run(fx.as_mut(), &mut l, &mut r);
    assert!(rms(&l[12_000..]) < 1e-5);
}

// ---- Delay -------------------------------------------------------------------------

/// Where `x`'s peaks over `above` are, in frames, and how high.
fn peaks(x: &[f32], above: f32) -> Vec<(usize, f32)> {
    (1..x.len() - 1)
        .filter(|&i| x[i].abs() > above && x[i].abs() >= x[i - 1].abs() && x[i].abs() > x[i + 1].abs())
        .map(|i| (i, x[i]))
        .collect()
}

#[test]
fn a_delay_repeats_at_its_time_and_falls_by_its_feedback() {
    let rate = 48_000.0;
    let mut fx =
        make("delay", rate, &[("note", 0.0), ("time", 100.0), ("feedback", 50.0), ("mix", 100.0), ("high_cut", 20_000.0)]);
    let mut l = vec![0.0f32; (0.5 * rate) as usize];
    l[0] = 1.0;
    let mut r = l.clone();
    run(fx.as_mut(), &mut l, &mut r);
    let found = peaks(&l, 0.05);
    let at: Vec<usize> = found.iter().map(|p| p.0).collect();
    assert_eq!(at, [4800, 9600, 14_400, 19_200], "{found:?}");
    for (k, (_, level)) in found.iter().enumerate() {
        assert!((level - 0.5f32.powi(k as i32)).abs() < 1e-3, "repeat {k}: {level}");
    }
    assert_eq!(l, r, "stereo repeats each side alike");
}

#[test]
fn a_synced_delay_follows_the_tempo() {
    assert_eq!(delay::time_ms(9.0, 0.0, 120.0), 500.0);
    assert_eq!(delay::time_ms(7.0, 0.0, 120.0), 375.0);
    assert!((delay::time_ms(5.0, 0.0, 120.0) - 1000.0 / 6.0).abs() < 1e-9);
    assert_eq!(delay::time_ms(0.0, 123.0, 120.0), 123.0);
    let rate = 48_000.0;
    let mut fx = make("delay", rate, &[("note", 9.0), ("feedback", 0.0), ("mix", 100.0), ("high_cut", 20_000.0)]);
    let readout = fx.readout().unwrap();
    assert_eq!(readout.get(delay::TIME_MS), 500.0);
    fx.transport(&Transport { bpm: 150.0, ..Transport::default() });
    assert_eq!(readout.get(delay::TIME_MS), 400.0);
    fx.reset();
    let mut l = vec![0.0f32; rate as usize];
    l[0] = 1.0;
    let mut r = l.clone();
    run(fx.as_mut(), &mut l, &mut r);
    assert_eq!(peaks(&l, 0.5).iter().map(|p| p.0).collect::<Vec<_>>(), [19_200]);
}

#[test]
fn ping_pong_takes_turns_from_left_to_right() {
    let rate = 48_000.0;
    let mut fx = make(
        "delay",
        rate,
        &[("note", 0.0), ("time", 50.0), ("feedback", 50.0), ("mix", 100.0), ("mode", 1.0), ("high_cut", 20_000.0)],
    );
    let mut l = vec![0.0f32; (0.3 * rate) as usize];
    l[0] = 1.0;
    let mut r = l.clone();
    run(fx.as_mut(), &mut l, &mut r);
    let left: Vec<usize> = peaks(&l, 0.1).iter().map(|p| p.0).collect();
    let right: Vec<usize> = peaks(&r, 0.1).iter().map(|p| p.0).collect();
    assert_eq!(left, [2400, 7200]);
    assert_eq!(right, [4800, 9600]);
}

#[test]
fn a_delay_keeps_the_dry_sound_whole_up_to_half_and_its_time_glides() {
    assert_eq!(delay::mix_gains(0.25), (1.0, 0.5));
    assert_eq!(delay::mix_gains(1.0), (0.0, 1.0));
    let rate = 48_000.0;
    let mut fx = make("delay", rate, &[("note", 0.0), ("time", 200.0), ("feedback", 60.0), ("mix", 50.0)]);
    let mut l = sine(220.0, 0.5, 1.0, rate);
    let mut r = l.clone();
    run(fx.as_mut(), &mut l, &mut r);
    // Moving the time while a tone repeats: no jump between two samples, as a cut would make.
    set(fx.as_mut(), "delay", "time", 330.0);
    let mut m = sine(220.0, 0.5, 1.0, rate);
    let mut n = m.clone();
    run(fx.as_mut(), &mut m, &mut n);
    let step = m.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    assert!(step < 0.12, "largest step {step}");
    assert!(fx.tail() > 1.0);
}

// ---- Saturator ---------------------------------------------------------------------

/// The level of `freq` in `x`, dB against a full-scale sine, through a Hann window.
fn tone_db(x: &[f32], freq: f64, rate: f64) -> f64 {
    let n = x.len();
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        let w = 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos();
        let phase = TAU * freq * i as f64 / rate;
        re += w * *v as f64 * phase.cos();
        im += w * *v as f64 * phase.sin();
    }
    db(4.0 * (re * re + im * im).sqrt() / n as f64)
}

#[test]
fn a_quiet_sound_comes_through_the_saturator_nearly_as_it_was() {
    let rate = 48_000.0;
    let mut fx = make("saturator", rate, &[("drive", 0.0), ("auto_gain", 0.0)]);
    let mut l = sine(440.0, 0.01, 0.5, rate);
    let mut r = l.clone();
    let input = l.clone();
    run(fx.as_mut(), &mut l, &mut r);
    // Half a sample late, as the mean over a step is: compared with the input so shifted.
    let late: Vec<f32> = input.windows(2).map(|w| 0.5 * (w[0] + w[1])).collect();
    let diff: Vec<f32> = l[1..].iter().zip(&late).map(|(a, b)| a - b).collect();
    assert!(db(rms(&diff) / rms(&input)) < -60.0, "{:.1} dB", db(rms(&diff) / rms(&input)));
}

#[test]
fn each_shape_adds_its_own_harmonics_and_auto_gain_keeps_the_level() {
    let rate = 48_000.0;
    let f = 500.0;
    for (shape, even) in [(0.0, false), (1.0, true), (2.0, false)] {
        let mut fx = make("saturator", rate, &[("drive", 24.0), ("shape", shape)]);
        let mut l = sine(f, 0.25, 1.0, rate);
        let mut r = l.clone();
        run(fx.as_mut(), &mut l, &mut r);
        let tail = &l[l.len() / 2..];
        let (first, second, third) = (tone_db(tail, f, rate), tone_db(tail, 2.0 * f, rate), tone_db(tail, 3.0 * f, rate));
        assert!(first > -14.5 && first < -9.5, "shape {shape}: auto gain keeps −12 dBFS near: {first:.1}");
        assert!(third - first > -30.0, "shape {shape}: a third harmonic: {:.1}", third - first);
        if even {
            assert!(second - first > -30.0, "Tube adds a second: {:.1}", second - first);
        } else {
            assert!(second - first < -80.0, "shape {shape} adds no second: {:.1}", second - first);
        }
        let mean = tail.iter().map(|v| *v as f64).sum::<f64>() / tail.len() as f64;
        assert!(mean.abs() < 1e-4, "shape {shape} has no offset: {mean}");
    }
}

#[test]
fn the_saturator_folds_back_far_less_than_a_plain_curve() {
    let rate = 48_000.0;
    let (f, drive) = (4_700.0, 10f64.powf(24.0 / 20.0));
    let mut fx = make("saturator", rate, &[("drive", 24.0), ("shape", 2.0), ("auto_gain", 0.0)]);
    let input = sine(f, 0.5, 1.0, rate);
    let (mut l, mut r) = (input.clone(), input.clone());
    run(fx.as_mut(), &mut l, &mut r);
    let plain: Vec<f32> = input.iter().map(|x| saturator::shape(2, drive * *x as f64) as f32).collect();
    // The 11th harmonic (51.7 kHz) folds back to 3.7 kHz, under the tone.
    let alias = 11.0 * f - rate;
    let (ours, theirs) = (tone_db(&l[24_000..], alias, rate), tone_db(&plain[24_000..], alias, rate));
    assert!(ours < theirs - 10.0, "folded back: {ours:.1} dB against a plain curve's {theirs:.1}");
    assert!((saturator::curve(0, 0.0, false, 0.5) - 0.5f64.tanh()).abs() < 1e-12);
}

// ---- Tuner -------------------------------------------------------------------------

/// What the tuner hears in `x` at `rate`, once it has heard all of it.
fn tuned(x: &[f32], rate: f64) -> (f32, f32) {
    let mut fx = make("tuner", rate, &[]);
    let readout = fx.readout().unwrap();
    let (mut l, mut r) = (x.to_vec(), x.to_vec());
    run(fx.as_mut(), &mut l, &mut r);
    assert_eq!(l, x, "it passes the sound as it is");
    (readout.get(tuner::HZ), readout.get(tuner::CLARITY))
}

#[test]
fn the_tuner_names_a_low_e_and_a_basss_low_b_within_a_cent() {
    for rate in [44_100.0, 48_000.0, 96_000.0] {
        for (hz, name, octave) in [(82.41, "E", 2), (30.87, "B", 0), (440.0, "A", 4), (329.63, "E", 4), (1046.5, "C", 6)] {
            let (heard, clarity) = tuned(&sine(hz, 0.3, 0.5, rate), rate);
            let (note, cents) = tuner::note_of(heard as f64, 440.0);
            assert_eq!(tuner::name_of(note), (name, octave), "{hz} Hz at {rate}: heard {heard}");
            let off = 1200.0 * (heard as f64 / hz).log2();
            assert!(off.abs() < 1.0, "{hz} Hz at {rate}: {off:.2} cents off ({cents:.2} from {name})");
            assert!(clarity > 0.9, "{clarity}");
        }
    }
}

#[test]
fn the_tuner_hears_a_plucked_string_at_its_fundamental() {
    // A string's sound: every harmonic, falling, with the second louder than the first.
    let rate = 48_000.0;
    let hz = 110.0;
    let x: Vec<f32> = (0..(0.5 * rate) as usize)
        .map(|i| {
            let t = i as f64 / rate;
            let harmonics: f64 =
                (1..12).map(|k| [0.6, 1.0, 0.7, 0.5][(k - 1).min(3)] / k as f64 * (TAU * hz * k as f64 * t).sin()).sum();
            (0.2 * harmonics * (-t * 2.0).exp()) as f32
        })
        .collect();
    let (heard, _) = tuned(&x, rate);
    assert!((1200.0 * (heard as f64 / hz).log2()).abs() < 2.0, "{heard}");
}

#[test]
fn the_tuner_hears_nothing_in_silence_and_mutes_when_asked() {
    let rate = 48_000.0;
    assert_eq!(tuned(&vec![0.0; 24_000], rate).0, 0.0);
    assert_eq!(tuned(&noise(24_000, 0.0001), rate).0, 0.0);
    let mut fx = make("tuner", rate, &[("mute", 1.0)]);
    let (mut l, mut r) = (sine(440.0, 0.5, 0.2, rate), sine(440.0, 0.5, 0.2, rate));
    run(fx.as_mut(), &mut l, &mut r);
    assert!(l.iter().chain(&r).all(|x| *x == 0.0));
    assert!((fx.readout().unwrap().get(tuner::HZ) - 440.0).abs() < 0.3, "it still listens while muted");
    assert!((tuner::hz_of(40, 440.0) - 82.4069).abs() < 1e-3);
    assert_eq!(tuner::name_of(61), ("C♯", 4));
}
