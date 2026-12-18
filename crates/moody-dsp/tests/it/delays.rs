//! The delays beyond the plain one, and the Delay's own later rows, offline: what each does
//! to a sound whose outcome can be told beforehand.

use moody_dsp::fx::{Fx, builtin, delay, granular_delay, multi_tap, pitch_delay, reverse_delay, stutter, tape};
use moody_dsp::midi::Transport;
use std::f32::consts::PI;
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

/// Runs `secs` of a mono signal (silence past its end) through on both sides, in blocks of
/// 512, and gives both sides.
fn play(fx: &mut dyn Fx, signal: &[f32], secs: f64) -> (Vec<f32>, Vec<f32>) {
    let n = (secs * RATE) as usize;
    let mut l: Vec<f32> = (0..n).map(|i| signal.get(i).copied().unwrap_or(0.0)).collect();
    let mut r = l.clone();
    for (a, b) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
        fx.process(a, b);
    }
    (l, r)
}

fn click() -> Vec<f32> {
    vec![1.0]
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

/// Where `x`'s peaks over `above` are, in frames.
fn peaks(x: &[f32], above: f32) -> Vec<usize> {
    (1..x.len() - 1).filter(|&i| x[i].abs() > above && x[i].abs() >= x[i - 1].abs() && x[i].abs() > x[i + 1].abs()).collect()
}

/// Plain repeats: no filters, all wet.
const PLAIN: [(&str, f64); 4] = [("note", 0.0), ("time", 100.0), ("mix", 100.0), ("high_cut", 20_000.0)];

fn plain(more: &[(&str, f64)]) -> Box<dyn Fx> {
    let params: Vec<(&str, f64)> = PLAIN.iter().copied().chain(more.iter().copied()).collect();
    make("delay", &params)
}

#[test]
fn the_delays_right_side_repeats_at_its_own_time() {
    // 1/8 at 120 bpm is 250 ms; the left keeps its 100 ms.
    let mut fx = plain(&[("feedback", 50.0), ("right", 6.0)]);
    assert_eq!(fx.readout().unwrap().get(delay::RIGHT_MS), 250.0);
    let (l, r) = play(fx.as_mut(), &click(), 0.6);
    assert_eq!(peaks(&l, 0.2), [4800, 9600, 14_400]);
    assert_eq!(peaks(&r, 0.1), [12_000, 24_000]);
    // In ping-pong it is the time of the bounce back: left at 100 ms, right 250 ms later.
    let mut fx = plain(&[("feedback", 80.0), ("right", 6.0), ("mode", 1.0)]);
    let (l, r) = play(fx.as_mut(), &click(), 0.9);
    assert_eq!(peaks(&l, 0.05)[..2], [4800, 21_600]);
    assert_eq!(peaks(&r, 0.05)[..2], [16_800, 33_600]);
}

#[test]
fn ducked_repeats_stay_down_while_something_plays_and_come_back_in_the_gap() {
    // A tone for a second, then silence: the same delay with and without its duck.
    let tone = sine(330.0, 0.25, 1.0);
    let run = |duck: f64| play(plain(&[("feedback", 80.0), ("duck", duck)]).as_mut(), &tone, 1.6).0;
    let (open, ducked) = (run(0.0), run(100.0));
    // The repeats only, while the tone plays: take the dry tone off (mix 100 has none).
    let down = rms_db(&open, 0.4, 0.9) - rms_db(&ducked, 0.4, 0.9);
    assert!((down - delay::DUCK_MOST_DB).abs() < 1.5, "ducked by {down:.1} dB while playing");
    // Half a second after the tone, the repeats are back within a decibel.
    let back = rms_db(&open, 1.5, 1.6) - rms_db(&ducked, 1.5, 1.6);
    assert!(back.abs() < 1.0, "still {back:.1} dB down in the gap");
}

#[test]
fn a_diffused_repeat_is_smeared_but_keeps_its_place_and_its_energy() {
    let window = |x: &[f32], at: usize| x[at - 2400..at + 3600].to_vec();
    let energy = |x: &[f32]| x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>();
    let centre = |x: &[f32]| x.iter().enumerate().map(|(i, v)| i as f64 * (*v as f64).powi(2)).sum::<f64>() / energy(x);
    let (clean, _) = play(plain(&[("feedback", 70.0)]).as_mut(), &click(), 0.5);
    let (smeared, _) = play(plain(&[("feedback", 70.0), ("diffuse", 100.0)]).as_mut(), &click(), 0.5);
    // The first repeat has not been round the loop yet.
    assert_eq!(window(&clean, 4800), window(&smeared, 4800));
    // The third has been round twice: no longer one sample, but as loud and where it was.
    let (a, b) = (window(&clean, 14_400), window(&smeared, 14_400));
    let peak = |x: &[f32]| x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak(&b) < 0.5 * peak(&a), "peak {} against {}", peak(&b), peak(&a));
    let ratio = 10.0 * (energy(&b) / energy(&a)).log10();
    assert!(ratio.abs() < 1.0, "energy {ratio:.2} dB off");
    let moved = (centre(&b) - centre(&a)) / RATE * 1000.0;
    // Its energy lies where it did within a millisecond a pass.
    assert!(moved.abs() < 1.5, "moved {moved:.2} ms");
}

#[test]
fn a_delay_without_the_new_rows_sounds_as_it_did() {
    // Right Same, Duck and Diffuse 0 take nothing from the path: the plain repeats, exact.
    let (l, r) = play(plain(&[("feedback", 50.0), ("right", 0.0), ("duck", 0.0), ("diffuse", 0.0)]).as_mut(), &click(), 0.3);
    for (k, at) in [4800, 9600].into_iter().enumerate() {
        assert_eq!(l[at], 0.5f32.powi(k as i32), "repeat {k}");
    }
    assert_eq!(l, r);
}

// ---- Tape echo -----------------------------------------------------------------------

/// A tape that does not waver: what its heads give can be told beforehand.
fn steady_tape(more: &[(&str, f64)]) -> Box<dyn Fx> {
    let mut params = vec![("note", 0.0), ("time", 300.0), ("wow", 0.0), ("flutter", 0.0), ("age", 0.0), ("mix", 100.0)];
    params.extend_from_slice(more);
    make("tape", &params)
}

/// Where the energy of `x` lies, in frames, around each of `near` (within 5 ms).
fn energy_at(x: &[f32], near: usize) -> f64 {
    x[near - 240..near + 240].iter().map(|v| (*v as f64).powi(2)).sum()
}

#[test]
fn a_tape_echo_plays_the_heads_chosen_at_their_thirds() {
    // Heads 1 and 3 of 300 ms: echoes at 100 and 300 ms, nothing at 200.
    let (l, r) = play(steady_tape(&[("heads", 4.0), ("feedback", 0.0)]).as_mut(), &click(), 0.5);
    let (one, two, three) = (energy_at(&l, 4800), energy_at(&l, 9600), energy_at(&l, 14_400));
    assert!(one > 0.01 && three > 0.01, "heads 1 and 3: {one} {three}");
    assert!(two < 1e-6, "head 2 is off: {two}");
    assert_eq!(l, r);
    // What the picture draws agrees: each half as loud, one for each head chosen.
    assert_eq!(tape::echoes(tape::heads(4.0), 0.0, 6), [(1, 0.5), (3, 0.5)]);
}

#[test]
fn a_tape_echo_past_full_feedback_runs_away_but_the_tape_holds_it() {
    let mut fx = steady_tape(&[("heads", 2.0), ("feedback", 120.0), ("drive", 0.0), ("age", 30.0)]);
    assert_eq!(fx.tail(), 60.0, "a runaway has no end");
    let burst = sine(220.0, 0.3, 0.2);
    let (l, _) = play(fx.as_mut(), &burst, 20.0);
    let peak = l.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak < 1.0, "held under full scale: {peak}");
    // Grown, not died: louder after 15 s than the burst it came from.
    let late = rms_db(&l, 18.0, 20.0);
    assert!(late > rms_db(&burst, 0.0, 0.2) - 3.0, "it grew to {late:.1} dB");
    // Feedback lowered, it dies away.
    let b = builtin("tape").unwrap();
    fx.set_param(b.param("feedback").unwrap().id, 50.0);
    let (l, _) = play(fx.as_mut(), &[], 10.0);
    assert!(rms_db(&l, 9.0, 10.0) < late - 60.0, "still {:.1} dB", rms_db(&l, 9.0, 10.0));
}

/// How far the periods of `x` (from one rising zero crossing to the next) wander, as a part of
/// their mean.
fn period_spread(x: &[f32]) -> f64 {
    let ups: Vec<f64> = (1..x.len())
        .filter(|&i| x[i - 1] < 0.0 && x[i] >= 0.0)
        .map(|i| i as f64 - 1.0 + x[i - 1] as f64 / (x[i - 1] - x[i]) as f64)
        .collect();
    let periods: Vec<f64> = ups.windows(2).map(|w| w[1] - w[0]).collect();
    let mean = periods.iter().sum::<f64>() / periods.len() as f64;
    let (least, most) = periods.iter().fold((f64::MAX, 0.0f64), |(a, b), p| (a.min(*p), b.max(*p)));
    (most - least) / mean
}

#[test]
fn wow_and_flutter_waver_the_pitch_of_the_echoes() {
    // A steady tone through one head and no feedback: what is heard is the tone, late.
    let tone = sine(440.0, 0.25, 6.0);
    let heard = |wow: f64, flutter: f64| {
        let mut fx = steady_tape(&[("heads", 2.0), ("feedback", 0.0), ("wow", wow), ("flutter", flutter)]);
        let (l, _) = play(fx.as_mut(), &tone, 6.0);
        period_spread(&l[(1.0 * RATE) as usize..(5.5 * RATE) as usize])
    };
    let (still, wow, flutter) = (heard(0.0, 0.0), heard(100.0, 0.0), heard(0.0, 100.0));
    assert!(still < 1e-3, "a steady tape keeps the pitch: {still}");
    assert!(wow > 3e-3, "wow wavers it: {wow}");
    assert!(flutter > 3e-3, "flutter wavers it: {flutter}");
}

#[test]
fn an_analog_echo_is_darker_the_longer_its_time() {
    // The first echo of a click: how much of it is in its changes from sample to sample.
    let brightness = |ms: f64| {
        let mut fx = steady_tape(&[("heads", 2.0), ("feedback", 0.0), ("character", 1.0), ("time", ms)]);
        let (l, _) = play(fx.as_mut(), &click(), ms / 1000.0 + 0.1);
        let at = (ms / 1000.0 * RATE) as usize;
        let echo = &l[at - 240..at + 2400];
        let diff: f64 = echo.windows(2).map(|w| ((w[1] - w[0]) as f64).powi(2)).sum();
        diff / echo.iter().map(|v| (*v as f64).powi(2)).sum::<f64>()
    };
    let (short, long) = (brightness(100.0), brightness(1000.0));
    assert!(long < 0.5 * short, "1 s at {long:.4} against 100 ms at {short:.4}");
}

// ---- Pitch delay ---------------------------------------------------------------------

/// The pitch of `x` from `from` to `to` seconds, Hz, by its rising zero crossings.
fn pitch_hz(x: &[f32], from: f64, to: f64) -> f64 {
    let part = &x[(from * RATE) as usize..(to * RATE) as usize];
    let ups: Vec<f64> = (1..part.len())
        .filter(|&i| part[i - 1] < 0.0 && part[i] >= 0.0)
        .map(|i| i as f64 - 1.0 + part[i - 1] as f64 / (part[i - 1] - part[i]) as f64)
        .collect();
    RATE * (ups.len() - 1) as f64 / (ups[ups.len() - 1] - ups[0])
}

/// The power of `x` from `from` to `to` seconds within a semitone of `hz`, dB.
fn band_db(x: &[f32], from: f64, to: f64, hz: f64) -> f64 {
    let part = &x[(from * RATE) as usize..(to * RATE) as usize];
    let n = part.len() as f64;
    let power = |hz: f64| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in part.iter().enumerate() {
            let w = 0.5 - 0.5 * (TAU * i as f64 / n).cos();
            let phase = TAU * hz * i as f64 / RATE;
            re += w * *v as f64 * phase.cos();
            im += w * *v as f64 * phase.sin();
        }
        re * re + im * im
    };
    let total: f64 = (-8..=8).map(|k| power(hz * 2f64.powf(k as f64 / 96.0))).sum();
    10.0 * total.max(1e-30).log10()
}

fn pitch_delay(more: &[(&str, f64)]) -> Box<dyn Fx> {
    let mut params =
        vec![("note", 0.0), ("time", 400.0), ("mode", 0.0), ("low_cut", 20.0), ("high_cut", 20_000.0), ("mix", 100.0)];
    params.extend_from_slice(more);
    make("pitch_delay", &params)
}

#[test]
fn each_repeat_of_a_pitch_delay_is_a_step_further() {
    // A short A4 into a delay that moves a fifth up each time: E5, then B5, then F♯6.
    let note = sine(440.0, 0.25, 0.2);
    let (l, r) = play(pitch_delay(&[("pitch", 4.0), ("feedback", 80.0)]).as_mut(), &note, 1.5);
    for (k, at) in [0.4, 0.8, 1.2].into_iter().enumerate() {
        let want = 440.0 * 2f64.powf(7.0 * (k + 1) as f64 / 12.0);
        let heard = pitch_hz(&l, at + 0.05, at + 0.15);
        assert!((heard / want - 1.0).abs() < 0.01, "repeat {}: {heard:.1} Hz, not {want:.1}", k + 1);
    }
    assert_eq!(l, r);
    // Down an octave: A3, then A2. A shifter going down fades between its taps often enough
    // to blur the pitch by a few hertz, so the measure is where most of the sound is: within
    // a semitone of the step, against the note before it and an octave under.
    let (l, _) = play(pitch_delay(&[("pitch", 0.0), ("feedback", 80.0)]).as_mut(), &note, 1.0);
    for (at, want) in [(0.4, 220.0), (0.8, 110.0)] {
        let near = |hz: f64| band_db(&l, at + 0.02, at + 0.18, hz);
        assert!(near(want) > near(2.0 * want) + 10.0, "at {at} s: {:.1} dB against {:.1} dB above", near(want), near(2.0 * want));
        assert!(near(want) > near(0.5 * want) + 10.0, "at {at} s: {:.1} dB against {:.1} dB below", near(want), near(0.5 * want));
    }
}

#[test]
fn a_pitch_delays_repeats_keep_their_time() {
    // Where the energy of each repeat of a short tone lies: on its time, within a few ms,
    // though the shifter holds what it is given for 30 ms on average.
    let blip: Vec<f32> =
        sine(300.0, 0.5, 0.02).iter().enumerate().map(|(i, v)| v * (PI * i as f32 / 960.0).sin().powi(2)).collect();
    let (l, _) = play(pitch_delay(&[("pitch", 3.0), ("feedback", 90.0)]).as_mut(), &blip, 1.4);
    for at in [0.41, 0.81, 1.21] {
        let (a, b) = (((at - 0.1) * RATE) as usize, ((at + 0.1) * RATE) as usize);
        let energy: f64 = l[a..b].iter().map(|v| (*v as f64).powi(2)).sum();
        let centre = l[a..b].iter().enumerate().map(|(i, v)| (a + i) as f64 * (*v as f64).powi(2)).sum::<f64>() / energy;
        let off = (centre / RATE - at) * 1000.0;
        assert!(off.abs() < 6.0, "the repeat at {at} s is {off:.1} ms off");
    }
    assert_eq!(pitch_delay::step(5.0), 12.0);
}

// ---- Reverse delay -------------------------------------------------------------------

fn reverse_delay(more: &[(&str, f64)]) -> Box<dyn Fx> {
    let mut params = vec![("note", 0.0), ("time", 100.0), ("smooth", 5.0), ("high_cut", 20_000.0), ("mix", 100.0)];
    params.extend_from_slice(more);
    make("reverse_delay", &params)
}

#[test]
fn a_reverse_delay_plays_each_slice_backwards_a_slice_later() {
    // A rise over the first slice of 100 ms comes back as a fall over the second.
    let rise: Vec<f32> = (0..4800).map(|i| 0.5 * i as f32 / 4800.0).collect();
    let (l, r) = play(reverse_delay(&[("feedback", 0.0)]).as_mut(), &rise, 0.3);
    assert!(l[..4800].iter().all(|v| *v == 0.0), "nothing before the slice is over");
    for i in [600, 2400, 4200] {
        let want = rise[4799 - i];
        assert!((l[4800 + i] - want).abs() < 1e-3, "{i} frames in: {} against {want}", l[4800 + i]);
    }
    assert!(l[9600 + 2400].abs() < 1e-6, "no feedback, no more");
    assert_eq!(l, r);
}

#[test]
fn a_reverse_delays_repeats_stay_backwards() {
    let rise: Vec<f32> = (0..4800).map(|i| 0.5 * i as f32 / 4800.0).collect();
    let (l, _) = play(reverse_delay(&[("feedback", 50.0)]).as_mut(), &rise, 0.4);
    for i in [600, 2400, 4200] {
        let (first, second) = (l[4800 + i], l[9600 + i]);
        assert!((second - 0.5 * first).abs() < 1e-3, "{i} frames in: {second} against half of {first}");
    }
}

#[test]
fn a_reverse_delays_slices_follow_the_beat_while_the_song_plays() {
    // 1/4 at 120 bpm: slices of 500 ms. Starting a sixteenth into a beat, the click at the
    // start is three quarters into its slice, which ends at 375 ms; played back from there,
    // it comes as far into the next slice: at 750 ms.
    let mut fx = reverse_delay(&[("note", 9.0), ("feedback", 0.0), ("smooth", 25.0)]);
    fx.transport(&Transport { playing: true, beat: 0.25, ..Transport::default() });
    assert_eq!(fx.readout().unwrap().get(reverse_delay::TIME_MS), 500.0);
    let mut l = vec![0.0f32; RATE as usize];
    l[0] = 1.0;
    let mut r = l.clone();
    fx.process(&mut l, &mut r);
    let loudest = (0..l.len()).max_by(|a, b| l[*a].abs().total_cmp(&l[*b].abs())).unwrap();
    assert!((loudest as i64 - 36_000).abs() <= 2, "at {loudest}");
}

// ---- Multi-tap -----------------------------------------------------------------------

/// The default pattern, plain: no cuts, no tone, all wet, each side tap all to its side.
/// At 120 bpm a step of 1/16 is 125 ms, 6000 frames.
fn multi_tap(more: &[(&str, f64)]) -> Box<dyn Fx> {
    let mut params =
        vec![("low_cut", 20.0), ("high_cut", 20_000.0), ("tone", 0.0), ("mix", 100.0), ("feedback", 0.0), ("spread", 100.0)];
    params.extend_from_slice(more);
    make("multi_tap", &params)
}

/// Only step `n`, at full level in the middle.
fn one_tap(n: usize) -> Vec<(String, f64)> {
    (1..=multi_tap::MOST_TAPS).map(|k| (format!("step_{k}"), if k == n { 100.0 } else { 0.0 })).collect()
}

fn with<'a>(params: &'a [(String, f64)], more: &[(&'a str, f64)]) -> Vec<(&'a str, f64)> {
    params.iter().map(|(k, v)| (k.as_str(), *v)).chain(more.iter().copied()).collect()
}

#[test]
fn each_tap_of_a_multi_tap_sounds_on_its_step_at_its_level_and_side() {
    let (l, r) = play(multi_tap(&[]).as_mut(), &click(), 2.0);
    // Step 1 in the middle at 90 %, step 4 to the left at 60 %, step 7 to the right at 70 %.
    assert!((l[6000] - 0.9).abs() < 1e-4 && (r[6000] - 0.9).abs() < 1e-4, "{} {}", l[6000], r[6000]);
    assert!((l[24_000] - 0.6).abs() < 1e-4 && r[24_000].abs() < 1e-6, "{} {}", l[24_000], r[24_000]);
    assert!(l[42_000].abs() < 1e-6 && (r[42_000] - 0.7).abs() < 1e-4, "{} {}", l[42_000], r[42_000]);
    let want: Vec<usize> = [1, 4, 9, 11, 15].iter().map(|n| n * 6000).collect();
    assert_eq!(peaks(&l, 0.1), want);
    // Half spread: a side tap gives the other side half.
    let (_, r) = play(multi_tap(&[("spread", 50.0)]).as_mut(), &click(), 0.6);
    assert!((r[24_000] - 0.3).abs() < 1e-4, "{}", r[24_000]);
}

#[test]
fn a_multi_taps_feedback_brings_the_whole_pattern_round_again() {
    // Eight steps: the pattern is 48 000 frames, so step 1 comes again 48 000 later, halved.
    let taps = one_tap(1);
    let mut fx = make(
        "multi_tap",
        &with(&taps, &[("steps", 0.0), ("feedback", 50.0), ("mix", 100.0), ("low_cut", 20.0), ("high_cut", 20_000.0)]),
    );
    let (l, _) = play(fx.as_mut(), &click(), 2.5);
    assert_eq!(peaks(&l, 0.05), [6000, 54_000, 102_000]);
    assert!((l[54_000] - 0.5).abs() < 1e-4 && (l[102_000] - 0.25).abs() < 1e-4, "{} {}", l[54_000], l[102_000]);
}

#[test]
fn a_multi_taps_swing_moves_only_the_off_beat_steps_later() {
    // Swing 50 %: an off-beat step a quarter of a step later; step 4 is on the beat.
    let (l, _) = play(multi_tap(&[("swing", 50.0)]).as_mut(), &click(), 1.0);
    assert_eq!(peaks(&l, 0.1)[..2], [7500, 24_000]);
}

#[test]
fn a_multi_taps_tone_makes_the_later_taps_darker() {
    // The last tap (step 15) through a low pass: its click spread out, about as much in all.
    let taps = one_tap(15);
    let mut fx = make(
        "multi_tap",
        &with(
            &taps,
            &[("tone", -100.0), ("steps", 2.0), ("mix", 100.0), ("feedback", 0.0), ("low_cut", 20.0), ("high_cut", 20_000.0)],
        ),
    );
    let (l, _) = play(fx.as_mut(), &click(), 2.0);
    let tap = &l[90_000..96_000];
    let top = tap.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(top < 0.2, "a click through a low pass is lower: {top}");
    assert!(tap.iter().sum::<f32>() > 0.5, "and as much: {}", tap.iter().sum::<f32>());
    assert_eq!(multi_tap::tone_at(-1.0, 1, 16), 0.0);
}

// ---- Granular delay ------------------------------------------------------------------

/// Grains of 60 ms, 100 ms back, no scatter, pitch, reverse or feedback, all wet.
fn granular(more: &[(&str, f64)]) -> Box<dyn Fx> {
    let mut params = vec![
        ("note", 0.0),
        ("time", 100.0),
        ("scatter", 0.0),
        ("pitch", 0.0),
        ("reverse", 0.0),
        ("feedback", 0.0),
        ("mix", 100.0),
    ];
    params.extend_from_slice(more);
    make("granular_delay", &params)
}

#[test]
fn a_granular_delay_with_nothing_scattered_is_a_plain_delay() {
    // Grains every quarter of a grain under a Hann window add to two, halved: the sound,
    // 100 ms later.
    let tone = sine(440.0, 0.5, 1.0);
    let (l, r) = play(granular(&[]).as_mut(), &tone, 1.0);
    let most = (9600..48_000).map(|i| (l[i] - tone[i - 4800]).abs()).fold(0.0f32, f32::max);
    assert!(most < 1e-3, "{most}");
    assert_eq!(l, r);
}

#[test]
fn a_granular_delays_grains_are_moved_by_the_steps_chosen() {
    // ±12: some grains an octave down, some up, some as they were.
    let tone = sine(440.0, 0.5, 1.0);
    let (moved, _) = play(granular(&[("pitch", 3.0)]).as_mut(), &tone, 1.0);
    let (plain, _) = play(granular(&[]).as_mut(), &tone, 1.0);
    for hz in [220.0, 880.0] {
        let (a, b) = (band_db(&moved, 0.3, 0.9, hz), band_db(&plain, 0.3, 0.9, hz));
        assert!(a > b + 20.0, "{hz} Hz: {a:.1} against {b:.1} dB");
    }
    assert!(band_db(&moved, 0.3, 0.9, 440.0) > band_db(&moved, 0.3, 0.9, 880.0) - 10.0, "and some stay");
}

#[test]
fn a_granular_delays_backwards_grains_mirror_the_sound_within_a_grain() {
    // A click comes back on the time from grains played forwards; backwards, each grain
    // gives it back mirrored about its middle, so not on the time but within a grain of it.
    let (forwards, _) = play(granular(&[]).as_mut(), &click(), 0.4);
    assert_eq!(peaks(&forwards, 0.05), [4800]);
    let (backwards, _) = play(granular(&[("reverse", 100.0)]).as_mut(), &click(), 0.4);
    let heard = peaks(&backwards, 0.05);
    assert!(!heard.is_empty() && !heard.contains(&4800), "{heard:?}");
    assert!(heard.iter().all(|i| i.abs_diff(4800) <= 2880), "{heard:?}");
}

#[test]
fn a_granular_delays_repeats_keep_their_rhythm() {
    let (l, _) = play(granular(&[("feedback", 50.0)]).as_mut(), &click(), 0.5);
    let (one, two) = (energy_at(&l, 4800), energy_at(&l, 9600));
    assert!(one > 0.9 && (two / one - 0.25).abs() < 0.05, "{one} then {two}");
    assert!(energy_at(&l, 7200) < 1e-6, "nothing between");
}

#[test]
fn a_granular_delay_shows_the_grains_sounding_around_the_time() {
    let mut fx = granular(&[("scatter", 30.0), ("pitch", 3.0), ("reverse", 50.0)]);
    play(fx.as_mut(), &sine(440.0, 0.5, 0.5), 0.5);
    let readout = fx.readout().unwrap();
    let count = readout.get(granular_delay::COUNT) as usize;
    assert!((1..=granular_delay::SHOWN).contains(&count), "{count}");
    for g in 0..count {
        let back = readout.get(granular_delay::GRAINS_AT + granular_delay::PER_GRAIN * g);
        assert!((back - 100.0).abs() <= 30.5 || back > 100.0, "grain {g} at {back} ms");
    }
    assert_eq!(readout.get(granular_delay::TIME_MS), 100.0);
}

// ---- Stutter -------------------------------------------------------------------------

/// A noise that never repeats, to tell one stretch of it from another.
fn noise(n: usize) -> Vec<f32> {
    let mut x = 0x1234_5678u32;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x as f32 / u32::MAX as f32) - 0.5
        })
        .collect()
}

/// Runs `input` through on both sides from where `fx` is, in blocks of 512.
fn through(fx: &mut dyn Fx, input: &[f32]) -> Vec<f32> {
    let mut l = input.to_vec();
    let mut r = l.clone();
    for (a, b) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
        fx.process(a, b);
    }
    l
}

fn set(fx: &mut dyn Fx, name: &str, value: f64) {
    fx.set_param(builtin("stutter").unwrap().param(name).unwrap().id, value);
}

/// 1/16 at 120 bpm: a slice of 6000 frames. The hold fades in and out over 20 ms (960).
const SLICE: usize = 6000;
const FADE_IN: usize = 960;

#[test]
fn a_held_stutter_repeats_the_last_notes_worth_to_the_sample() {
    let mut fx = make("stutter", &[("gate", 100.0)]);
    let sound = noise(72_000);
    let before = through(fx.as_mut(), &sound[..48_000]);
    assert_eq!(before, sound[..48_000], "let go, it passes the sound");
    set(fx.as_mut(), "hold", 1.0);
    let held = through(fx.as_mut(), &sound[48_000..]);
    let slice = &sound[48_000 - SLICE..48_000];
    for i in FADE_IN..held.len() {
        // Away from the 2 ms fades at each end of a repeat.
        if (i % SLICE) < 100 || (i % SLICE) > SLICE - 100 {
            continue;
        }
        assert!((held[i] - slice[i % SLICE]).abs() < 1e-6, "{i}: {} against {}", held[i], slice[i % SLICE]);
    }
    assert_eq!(fx.readout().unwrap().get(stutter::HELD), 1.0);
    // Let go, the sound again.
    set(fx.as_mut(), "hold", 0.0);
    let after = through(fx.as_mut(), &sound[..24_000]);
    assert_eq!(after[FADE_IN..], sound[FADE_IN..24_000]);
}

#[test]
fn a_stutter_waits_for_the_notes_grid_while_the_song_plays() {
    // A tenth of a beat in, the next sixteenth starts 0.15 beats later: 3600 frames.
    let mut fx = make("stutter", &[("gate", 100.0)]);
    let sound = noise(60_000);
    through(fx.as_mut(), &sound[..48_000]);
    fx.transport(&Transport { playing: true, bpm: 120.0, beat: 0.1, ..Transport::default() });
    set(fx.as_mut(), "hold", 1.0);
    let held = through(fx.as_mut(), &sound[48_000..]);
    assert_eq!(held[..3600], sound[48_000..51_600], "the sound until the grid");
    for k in [FADE_IN + 100, 3000, SLICE - 200] {
        let want = sound[48_000 + 3600 - SLICE + k];
        assert!((held[3600 + k] - want).abs() < 1e-6, "{k}: {} against {want}", held[3600 + k]);
    }
}

#[test]
fn a_stutters_gate_cuts_each_repeat_and_its_fall_lowers_each_next() {
    let mut fx = make("stutter", &[("gate", 50.0)]);
    through(fx.as_mut(), &noise(48_000));
    set(fx.as_mut(), "hold", 1.0);
    let held = through(fx.as_mut(), &vec![0.0; 24_000]);
    assert!(held[SLICE + SLICE / 2 + 10..2 * SLICE - 10].iter().all(|v| *v == 0.0), "silent after the gate");
    assert!(held[SLICE + 200..SLICE + SLICE / 2 - 200].iter().any(|v| v.abs() > 0.1), "sounding before it");
    // A fall of a semitone a repeat: the fourth repeat (of 1/8, 12 000 frames) three lower.
    let mut fx = make("stutter", &[("gate", 100.0), ("note", 2.0), ("fall", 3.0)]);
    through(fx.as_mut(), &sine(440.0, 0.5, 1.0));
    set(fx.as_mut(), "hold", 1.0);
    let held = through(fx.as_mut(), &vec![0.0; 60_000]);
    let (first, fourth) = (pitch_hz(&held, 0.03, 0.24), pitch_hz(&held, 0.78, 0.99));
    let want = first * 2f64.powf(-3.0 / 12.0);
    assert!((fourth - want).abs() < 2.0, "{first:.1} Hz, then {fourth:.1} against {want:.1}");
    assert_eq!(stutter::fallen(4.0, 20), -stutter::LOWEST);
}
