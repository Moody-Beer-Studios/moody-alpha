//! Pitch (D-15): the detector finds what was put in, to a few cents, with no octave
//! errors and nothing in silence or noise; the marks stand a period apart on the peaks;
//! the shifter moves the pitch to where the curve says and leaves the formants, the
//! length, what is unvoiced and (unshifted) everything where they were; the formant curve
//! moves the formants and leaves the pitch.

use moody_dsp::complex::Complex;
use moody_dsp::pitch::{Input, Psola, Settings, Shifter, Track, detect, detect_reporting, marks, semitones, shift};
use moody_dsp::resample::{Kernel, Quality};
use moody_dsp::spectrum::Fft;
use std::f64::consts::TAU;

const RATE: f64 = 48_000.0;

/// A tone whose pitch at a time (seconds) is `hz`, of the harmonics `(number, level)`.
fn tone(rate: f64, secs: f64, hz: impl Fn(f64) -> f64, harmonics: &[(f64, f64)]) -> Vec<f32> {
    let mut phase = 0.0f64;
    (0..(rate * secs) as usize)
        .map(|i| {
            phase += hz(i as f64 / rate) / rate;
            harmonics.iter().map(|(k, level)| level * (TAU * k * phase).sin()).sum::<f64>() as f32
        })
        .collect()
}

fn sine(rate: f64, secs: f64, hz: f64) -> Vec<f32> {
    tone(rate, secs, |_| hz, &[(1.0, 0.5)])
}

/// The first ten harmonics, each half as loud again as the next: a bright string.
const BRIGHT: [(f64, f64); 10] = [
    (1.0, 0.3),
    (2.0, 0.15),
    (3.0, 0.1),
    (4.0, 0.075),
    (5.0, 0.06),
    (6.0, 0.05),
    (7.0, 0.043),
    (8.0, 0.037),
    (9.0, 0.033),
    (10.0, 0.03),
];

/// The formants of the vowel: where, how wide (Hz) and how loud.
const FORMANTS: [(f64, f64, f64); 3] = [(700.0, 90.0, 1.0), (1200.0, 110.0, 0.6), (2600.0, 160.0, 0.3)];
/// The vowel has nothing above this: what is found well above it was put there.
const VOWEL_TOP: f64 = 5000.0;

/// How loud the vowel's mouth makes a frequency, and how it turns its phase.
fn mouth(hz: f64) -> Complex {
    FORMANTS.iter().fold(Complex::default(), |sum, (at, width, level)| {
        sum + Complex::new(*level, 0.0) / Complex::new(1.0, (hz - at) / (width * 0.5))
    })
}

/// A voice on "ah" whose pitch at a time is `hz`: pulses through the formants, built of
/// its harmonics so that it has nothing above `VOWEL_TOP`.
fn vowel(rate: f64, secs: f64, hz: impl Fn(f64) -> f64) -> Vec<f32> {
    vowel_of(rate, secs, hz, 1.0)
}

/// `vowel` from a mouth whose formants are all `scale` times as high: a smaller one above 1.
fn vowel_of(rate: f64, secs: f64, hz: impl Fn(f64) -> f64, scale: f64) -> Vec<f32> {
    let mut phase = 0.0f64;
    (0..(rate * secs) as usize)
        .map(|i| {
            let f = hz(i as f64 / rate);
            phase += f / rate;
            let mut sum = 0.0;
            let mut k = 1.0;
            while k * f < VOWEL_TOP {
                let m = mouth(k * f / scale);
                sum += m.norm() * (TAU * k * phase + m.im.atan2(m.re)).cos();
                k += 1.0;
            }
            (0.5 * sum * f / 1000.0) as f32
        })
        .collect()
}

/// Noise, the same every time, at about −15 dB.
fn noise(len: usize, seed: u64) -> Vec<f32> {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            ((state >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * 0.6
        })
        .collect()
}

fn cents(from: f64, to: f64) -> f64 {
    100.0 * semitones(from, to)
}

/// The frames of `track` whose time is in `from..to`, seconds.
fn frames(track: &Track, from: f64, to: f64) -> impl Iterator<Item = usize> + '_ {
    (0..track.len()).filter(move |i| (from..to).contains(&track.time(*i)))
}

/// The furthest any frame of `track` in `from..to` is from `hz` at its time, cents; every
/// frame there must be voiced.
fn worst(track: &Track, from: f64, to: f64, hz: impl Fn(f64) -> f64) -> f64 {
    frames(track, from, to)
        .map(|i| {
            let found = track.hz(i).unwrap_or_else(|| panic!("unvoiced at {:.3} s", track.time(i)));
            cents(hz(track.time(i)), found).abs()
        })
        .fold(0.0, f64::max)
}

/// The loudest anything above `above_hz` gets in any frame of `x`, dB where a sine at
/// full scale reads 0 (the engine tests' `splatter_db`).
fn splatter_db(x: &[f32], rate: f64, above_hz: f64) -> f64 {
    const FFT: usize = 1024;
    let fft = Fft::new(FFT);
    let first = (above_hz * FFT as f64 / rate).ceil() as usize;
    let mut most = f64::NEG_INFINITY;
    for at in (0..x.len().saturating_sub(FFT - 1)).step_by(FFT / 4) {
        let mut buf = [Complex::default(); FFT];
        for (i, c) in buf.iter_mut().enumerate() {
            c.re = (0.5 - 0.5 * (TAU * i as f64 / FFT as f64).cos()) * x[at + i] as f64;
        }
        fft.run(&mut buf);
        most = buf[first..FFT / 2].iter().fold(most, |m, c| m.max(20.0 * (c.norm() / (FFT as f64 / 4.0)).max(1e-9).log10()));
    }
    most
}

/// The formants of `x`: the peaks of its spectral envelope under 4 kHz, Hz, found by
/// linear prediction, as the tools of phonetics do: the all-pole filter of order `ORDER`
/// that best foretells each sample of the sound at 8 kHz from those before it.
fn formants(x: &[f32], rate: f64) -> Vec<f64> {
    const ORDER: usize = 10;
    const LOW: f64 = 8000.0;
    let kernel = Kernel::new(rate, LOW, Quality::Offline);
    let n = (x.len() as f64 * LOW / rate) as usize;
    let y: Vec<f64> = (0..n)
        .map(|i| (0.5 - 0.5 * (TAU * i as f64 / n as f64).cos()) * kernel.sample(x, i as f64 * rate / LOW) as f64)
        .collect();
    let r: Vec<f64> = (0..=ORDER).map(|lag| (lag..n).map(|i| y[i] * y[i - lag]).sum()).collect();
    // Levinson and Durbin's recursion.
    let mut a = vec![0.0f64; ORDER + 1];
    a[0] = 1.0;
    let mut error = r[0];
    for i in 1..=ORDER {
        let k = -(0..i).map(|j| a[j] * r[i - j]).sum::<f64>() / error;
        let before = a.clone();
        for j in 1..=i {
            a[j] = before[j] + k * before[i - j];
        }
        error *= 1.0 - k * k;
    }
    let level = |hz: f64| {
        let sum =
            a.iter().enumerate().fold(Complex::default(), |sum, (j, c)| sum + Complex::cis(-TAU * hz * j as f64 / LOW) * *c);
        -sum.norm_sqr().ln()
    };
    (100..1900).map(|i| i as f64 * 2.0).filter(|hz| level(*hz) > level(hz - 2.0) && level(*hz) >= level(hz + 2.0)).collect()
}

/// `x` faded in and out over `secs`.
fn faded(mut x: Vec<f32>, rate: f64, secs: f64) -> Vec<f32> {
    let (n, len) = ((secs * rate) as usize, x.len());
    for i in 0..n {
        let w = (0.5 - 0.5 * (TAU * 0.5 * i as f64 / n as f64).cos()) as f32;
        x[i] *= w;
        x[len - 1 - i] *= w;
    }
    x
}

// ---- The detector ----

#[test]
fn sines_and_bright_tones_are_found_within_three_cents_at_every_rate() {
    let mut most = 0.0f64;
    for rate in [44_100.0, 48_000.0, 96_000.0] {
        for hz in [55.0, 82.41, 110.0, 196.0, 220.0, 440.0, 880.0, 1400.0] {
            for (name, x) in [("sine", sine(rate, 0.6, hz)), ("bright", tone(rate, 0.6, |_| hz, &BRIGHT))] {
                let track = detect(&x, rate, &Settings::default());
                let off = worst(&track, 0.1, 0.5, |_| hz);
                assert!(off < 3.0, "a {name} of {hz} Hz at {rate}: {off:.2} cents off");
                let unsure = frames(&track, 0.1, 0.5).map(|i| track.confidence(i)).fold(1.0, f32::min);
                assert!(unsure > 0.8, "a {name} of {hz} Hz at {rate}: confidence {unsure}");
                most = most.max(off);
            }
        }
    }
    println!("pitch: the worst steady tone is {most:.2} cents off");
}

#[test]
fn finding_the_pitch_reports_how_far_it_has_got_in_order_and_finds_the_same() {
    let vibrato = |t: f64| 220.0 * 2f64.powf(0.35 / 12.0 * (TAU * 5.5 * t).sin());
    let x = tone(RATE, 2.0, vibrato, &BRIGHT);
    let mut reports = Vec::new();
    let track = detect_reporting(&x, RATE, &Settings::default(), &mut |p| reports.push(p));
    assert_eq!(track, detect(&x, RATE, &Settings::default()), "reporting changes the track");
    assert!(reports.first().is_some_and(|p| *p < 0.02) && reports.last() == Some(&1.0), "{reports:?}");
    assert!(reports.windows(2).all(|w| w[0] <= w[1]), "not in order: {reports:?}");
    // Now and then: never a long wait, and not every frame.
    assert!(reports.windows(2).all(|w| w[1] - w[0] < 0.15) && (20..=110).contains(&reports.len()), "{reports:?}");
}

#[test]
fn a_tone_with_a_weak_or_missing_fundamental_is_not_found_an_octave_off() {
    let missing: Vec<(f64, f64)> = (2..=7).map(|k| (k as f64, 0.1)).collect();
    let weak: Vec<(f64, f64)> = [(1.0, 0.005), (2.0, 0.3), (3.0, 0.1), (4.0, 0.2)].to_vec();
    // The second harmonic 12 dB over the fundamental, as a bass string has it: an octave
    // up is the easy mistake. (Another 8 dB and the octave is what is found.)
    let octave: Vec<(f64, f64)> = [(1.0, 0.12), (2.0, 0.5), (3.0, 0.05)].to_vec();
    for hz in [82.41, 110.0, 220.0, 330.0] {
        for (name, harmonics) in [("missing", &missing), ("weak", &weak), ("octave", &octave)] {
            let track = detect(&tone(RATE, 0.6, |_| hz, harmonics), RATE, &Settings::default());
            let off = worst(&track, 0.1, 0.5, |_| hz);
            assert!(off < 3.0, "{name} at {hz} Hz: {off:.2} cents off");
        }
    }
}

#[test]
fn a_vibrato_and_a_glide_are_followed() {
    // A singer's vibrato: 60 cents each way, five and a half times a second.
    let vibrato = |t: f64| 220.0 * 2f64.powf(0.6 / 12.0 * (TAU * 5.5 * t).sin());
    let track = detect(&tone(RATE, 1.5, vibrato, &BRIGHT), RATE, &Settings::default());
    let off = worst(&track, 0.1, 1.4, vibrato);
    assert!(off < 5.0, "the vibrato is {off:.2} cents off");
    let (low, high) =
        frames(&track, 0.1, 1.4).map(|i| track.hz(i).unwrap()).fold((f64::MAX, 0.0f64), |(l, h), f| (l.min(f), h.max(f)));
    assert!((cents(220.0, high) - 60.0).abs() < 4.0 && (cents(220.0, low) + 60.0).abs() < 4.0, "{low} to {high} Hz");

    // Two octaves in a second and a half.
    let glide = |t: f64| 110.0 * 4f64.powf((t / 1.5).min(1.0));
    let track = detect(&tone(RATE, 1.5, glide, &BRIGHT), RATE, &Settings::default());
    let slid = worst(&track, 0.1, 1.4, glide);
    // Down there the pitch moves 14 cents within a period.
    assert!(slid < 7.0, "the glide is {slid:.2} cents off");
    println!("pitch: the vibrato is within {off:.2} cents, the glide within {slid:.2}");
}

#[test]
fn silence_and_noise_are_unvoiced() {
    let settings = Settings::default();
    let silence = detect(&vec![0.0; RATE as usize], RATE, &settings);
    assert_eq!(silence.len(), RATE as usize / silence.hop() + 1);
    assert!(silence.voiced().is_empty());
    for seed in 1..6 {
        let track = detect(&noise(2 * RATE as usize, seed), RATE, &settings);
        assert!(track.voiced().is_empty(), "noise {seed} has a pitch at {:?}", track.voiced());
    }
    // A hiss as an s has it: noise with its lows taken out.
    let white = noise(2 * RATE as usize, 9);
    let hiss: Vec<f32> = (0..white.len()).map(|i| white[i] - if i > 0 { white[i - 1] } else { 0.0 }).collect();
    assert!(detect(&hiss, RATE, &settings).voiced().is_empty());
}

#[test]
fn a_breathy_voice_keeps_its_pitch() {
    // A vowel under noise at every pitch, 6 dB and 5 dB under the vowel as a whole.
    for (hz, within) in [(110.0, 4.0), (300.0, 8.0)] {
        let mut x = vowel(RATE, 1.0, |_| hz);
        let breath = noise(x.len(), 7);
        x.iter_mut().zip(&breath).for_each(|(s, n)| *s += n * if hz < 200.0 { 0.15 } else { 0.3 });
        let track = detect(&x, RATE, &Settings::default());
        let off = worst(&track, 0.1, 0.9, |_| hz);
        assert!(off < within, "{hz} Hz under breath: {off:.2} cents off");
        // Unshifted, the breath comes back with the voice.
        assert!(shift(&x, RATE, &Settings::default(), &|_| 0.0) == x);
    }
}

#[test]
fn a_note_starts_and_ends_within_two_frames_of_where_it_does() {
    let settings = Settings::default();
    for hz in [110.0, 220.0, 440.0, 880.0] {
        // Silence, the note from 0.3 s to 0.8 s, then noise at its level.
        let mut x = vec![0.0f32; (0.3 * RATE) as usize];
        x.extend(tone(RATE, 0.5, |_| hz, &BRIGHT));
        x.extend(noise((0.4 * RATE) as usize, 3));
        let track = detect(&x, RATE, &settings);
        let runs = track.voiced();
        assert_eq!(runs.len(), 1, "{hz} Hz: {runs:?}");
        let two = 2.0 * settings.hop + 1e-9;
        let (from, to) = (track.time(runs[0].start), track.time(runs[0].end - 1));
        assert!((from - 0.3).abs() <= two, "{hz} Hz starts at {from:.4}");
        assert!((to - 0.8).abs() <= two, "{hz} Hz ends at {to:.4}");
        assert!(worst(&track, 0.32, 0.78, |_| hz) < 3.0);

        // And into silence.
        let mut x = tone(RATE, 0.5, |_| hz, &BRIGHT);
        x.extend(vec![0.0f32; (0.3 * RATE) as usize]);
        let track = detect(&x, RATE, &settings);
        let to = track.time(track.voiced()[0].end - 1);
        assert!((to - 0.5).abs() <= two, "{hz} Hz ends at {to:.4} in silence");
    }
}

#[test]
fn a_range_can_be_set() {
    // A bass's low B, under the default range, and a whistle above it.
    let low = Settings { lowest: 25.0, highest: 400.0, ..Settings::default() };
    assert!(worst(&detect(&tone(RATE, 1.0, |_| 30.87, &BRIGHT), RATE, &low), 0.2, 0.8, |_| 30.87) < 3.0);
    let high = Settings { lowest: 400.0, highest: 4000.0, ..Settings::default() };
    assert!(worst(&detect(&sine(RATE, 0.5, 2793.8), RATE, &high), 0.1, 0.4, |_| 2793.8) < 3.0);
}

/// Not asserted (a machine may be busy): run with `--release -- --nocapture` to read it.
#[test]
fn how_long_a_second_of_sound_takes_is_printed() {
    for rate in [44_100.0, 48_000.0, 96_000.0] {
        let x = vowel(rate, 4.0, |t| 140.0 + 20.0 * t);
        let start = std::time::Instant::now();
        let track = detect(&x, rate, &Settings::default());
        let detected = start.elapsed().as_secs_f64() / 4.0;
        let start = std::time::Instant::now();
        let voiced = marks(&x, &track);
        let marked = start.elapsed().as_secs_f64() / 4.0;
        let start = std::time::Instant::now();
        let grains = Psola.plan(&Input { track: &track, voiced: &voiced, len: x.len(), curve: &|_| 3.0, formant: None });
        let planned = start.elapsed().as_secs_f64() / 4.0;
        let mut out = vec![0.0; x.len()];
        let kernel = Kernel::new(rate, rate, Quality::Realtime);
        let start = std::time::Instant::now();
        grains.play(&x, &kernel, 0, &mut out);
        let played = start.elapsed().as_secs_f64() / 4.0;
        println!(
            "pitch: a second at {rate}: detect {:.1} ms, marks {:.2} ms, plan {:.3} ms, play {:.1} ms",
            detected * 1e3,
            marked * 1e3,
            planned * 1e3,
            played * 1e3
        );
    }
}

// ---- The marks ----

#[test]
fn the_marks_stand_a_period_apart_on_the_peaks() {
    let glide = |t: f64| 140.0 * 2f64.powf(t / 2.0);
    let x = vowel(RATE, 1.0, glide);
    let track = detect(&x, RATE, &Settings::default());
    let voiced = marks(&x, &track);
    assert_eq!(voiced.len(), 1);
    let m = &voiced[0].marks;
    // 140 Hz gliding up half an octave in two seconds: about 167 periods in the first.
    assert!((160..=168).contains(&m.len()), "{} marks", m.len());
    for pair in m.windows(2) {
        let period = RATE / glide((pair[0] + pair[1]) * 0.5 / RATE);
        assert!(((pair[1] - pair[0]) / period - 1.0).abs() < 0.01, "{} apart for a period of {period}", pair[1] - pair[0]);
    }
    for mark in m {
        let i = mark.round() as usize;
        let around = x[i.saturating_sub(40)..(i + 40).min(x.len())].iter().fold(0.0f32, |a, s| a.max(s.abs()));
        assert!(x[i].abs() > 0.9 * around, "the mark at {mark} is not on the peak");
    }
}

// ---- The shifter ----

#[test]
fn a_shifted_vowel_has_the_new_pitch_its_old_formants_its_length_and_no_clicks() {
    let settings = Settings::default();
    let x = faded(vowel(RATE, 1.0, |_| 140.0), RATE, 0.02);
    let middle = (0.2 * RATE) as usize..(0.8 * RATE) as usize;
    let was = formants(&x[middle.clone()], RATE);
    assert_eq!(was.len(), 3, "{was:?}");
    for by in [-12.0, -7.0, -3.0, -1.0, 1.0, 3.0, 7.0, 12.0] {
        let y = shift(&x, RATE, &settings, &|_| by);
        assert_eq!(y.len(), x.len());
        let want = 140.0 * 2f64.powf(by / 12.0);
        let off = worst(&detect(&y, RATE, &settings), 0.1, 0.9, |_| want);
        assert!(off < 2.0, "shifted by {by}: {off:.2} cents off");

        // The formants are where that vowel has them sung at the new pitch (the measure
        // sees an envelope only at the harmonics, so it reads each pitch a little apart),
        // and near where they were: a tape sped up by a fifth would move them by half.
        let now = formants(&y[middle.clone()], RATE);
        let sung = formants(&vowel(RATE, 1.0, |_| want)[middle.clone()], RATE);
        assert_eq!(now.len(), 3, "shifted by {by}: {now:?}");
        for i in 0..3 {
            assert!((now[i] / sung[i] - 1.0).abs() < 0.1, "shifted by {by}: formants {now:?}, sung {sung:?}");
            assert!((now[i] / was[i] - 1.0).abs() < 0.16, "shifted by {by}: formants {now:?}, were {was:?}");
        }

        // The vowel has nothing above 5 kHz: a click would.
        let splatter = splatter_db(&y, RATE, 9000.0);
        assert!(splatter < -100.0, "shifted by {by}: {splatter:.1} dB above 9 kHz");
        let level = |x: &[f32]| (x.iter().map(|s| (*s as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt();
        let change = 20.0 * (level(&y[middle.clone()]) / level(&x[middle.clone()])).log10();
        assert!(change.abs() < 4.0, "shifted by {by}: the level changes by {change:.1} dB");
    }
}

/// `x` with its pitch moved by `by` and its formants by `formant` at a time, semitones.
fn shifted(x: &[f32], by: &dyn Fn(f64) -> f64, formant: &dyn Fn(f64) -> f64) -> Vec<f32> {
    let track = detect(x, RATE, &Settings::default());
    let voiced = marks(x, &track);
    let grains = Psola.plan(&Input { track: &track, voiced: &voiced, len: x.len(), curve: by, formant: Some(formant) });
    let mut out = vec![0.0; x.len()];
    grains.play(x, &Kernel::new(RATE, RATE, Quality::Offline), 0, &mut out);
    out
}

#[test]
fn a_vowel_with_its_formants_moved_keeps_its_pitch_its_length_and_its_level() {
    let settings = Settings::default();
    let x = faded(vowel(RATE, 1.0, |_| 140.0), RATE, 0.02);
    let middle = (0.2 * RATE) as usize..(0.8 * RATE) as usize;
    let level = |x: &[f32]| (x.iter().map(|s| (*s as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt();
    for (by, formant) in [(0.0, -7.0), (0.0, -3.0), (0.0, 3.0), (0.0, 7.0), (5.0, -3.0), (-5.0, 3.0)] {
        let y = shifted(&x, &|_| by, &|_| formant);
        assert_eq!(y.len(), x.len());
        let want = 140.0 * 2f64.powf(by / 12.0);
        let off = worst(&detect(&y, RATE, &settings), 0.1, 0.9, |_| want);
        assert!(off < 3.0, "{by}, formants {formant}: {off:.2} cents off");

        // The formants are where a mouth that much smaller or bigger has them, sung at the
        // pitch heard: the lowest peaks, as many as were put in under 3.5 kHz (the measure
        // sees to 4 kHz, and a lower mouth shows more peaks there).
        let scale = 2f64.powf(formant / 12.0);
        let now = formants(&y[middle.clone()], RATE);
        let sung = formants(&vowel_of(RATE, 1.0, |_| want, scale)[middle.clone()], RATE);
        let seen = FORMANTS.iter().filter(|(at, ..)| at * scale < 3500.0).count();
        assert!(now.len() >= seen && sung.len() >= seen, "{by}, formants {formant}: {now:?}, sung {sung:?}");
        for i in 0..seen {
            assert!((now[i] / sung[i] - 1.0).abs() < 0.1, "{by}, formants {formant}: {now:?}, sung {sung:?}");
        }

        let splatter = splatter_db(&y, RATE, 9000.0);
        assert!(splatter < -100.0, "{by}, formants {formant}: {splatter:.1} dB above 9 kHz");
        let change = 20.0 * (level(&y[middle.clone()]) / level(&x[middle.clone()])).log10();
        // The worst, −7, reads 1.6 dB down.
        assert!(change.abs() < 2.0, "{by}, formants {formant}: the level changes by {change:.1} dB");
    }
}

#[test]
fn formants_moved_on_one_note_leave_the_next_to_the_bit() {
    let mut x = faded(vowel(RATE, 0.6, |_| 180.0), RATE, 0.03);
    x.extend(noise((0.2 * RATE) as usize, 5).iter().map(|s| s * 0.2));
    x.extend(faded(vowel(RATE, 0.5, |_| 240.0), RATE, 0.01));
    let y = shifted(&x, &|_| 0.0, &|t| if t < 0.7 { 4.0 } else { 0.0 });
    let first = (0.1 * RATE) as usize..(0.5 * RATE) as usize;
    assert!(x[first.clone()] != y[first], "the first note is as it was");
    let after = (0.75 * RATE) as usize;
    let differ = x[after..].iter().zip(&y[after..]).filter(|(a, b)| a.to_bits() != b.to_bits()).count();
    assert_eq!(differ, 0, "{differ} samples of what follows differ");
}

#[test]
fn unshifted_a_sound_comes_back_to_the_bit() {
    // A note with vibrato, a breath, a second note, silence.
    let mut x = faded(vowel(RATE, 0.6, |t| 180.0 * 2f64.powf(0.04 * (TAU * 5.0 * t).sin())), RATE, 0.03);
    x.extend(noise((0.2 * RATE) as usize, 5).iter().map(|s| s * 0.2));
    x.extend(faded(vowel(RATE, 0.5, |_| 240.0), RATE, 0.01));
    x.extend(vec![0.0; 4000]);
    let y = shift(&x, RATE, &Settings::default(), &|_| 0.0);
    let differ = x.iter().zip(&y).filter(|(a, b)| a.to_bits() != b.to_bits()).count();
    assert_eq!(differ, 0, "{differ} of {} samples differ", x.len());
}

#[test]
fn what_is_unvoiced_is_left_as_it_is() {
    // A breath, a note, a breath: only the note is shifted.
    let breath = |seed| noise((0.3 * RATE) as usize, seed).into_iter().map(|s| s * 0.3);
    let mut x: Vec<f32> = breath(1).collect();
    x.extend(faded(vowel(RATE, 0.5, |_| 160.0), RATE, 0.02));
    x.extend(breath(2));
    let settings = Settings::default();
    let y = shift(&x, RATE, &settings, &|_| 4.0);
    // Away from the note by more than a period's fade and the frames an edge may be off.
    let (a, b) = ((0.27 * RATE) as usize, (0.83 * RATE) as usize);
    assert!(x[..a] == y[..a], "the breath before is changed");
    assert!(x[b..] == y[b..], "the breath after is changed");
    let off = worst(&detect(&y, RATE, &settings), 0.35, 0.75, |_| 160.0 * 2f64.powf(4.0 / 12.0));
    assert!(off < 3.0, "the note is {off:.2} cents off");
}

#[test]
fn a_shift_that_comes_and_goes_within_a_note_leaves_no_seam() {
    let settings = Settings::default();
    let x = faded(vowel(RATE, 1.5, |_| 150.0), RATE, 0.02);
    // Up two semitones in the middle third, with a glide of 50 ms each way.
    let curve = |t: f64| 2.0 * ((t - 0.5) / 0.05).clamp(0.0, 1.0) * ((1.05 - t) / 0.05).clamp(0.0, 1.0);
    let y = shift(&x, RATE, &settings, &curve);
    let track = detect(&y, RATE, &settings);
    assert_eq!(track.voiced().len(), 1, "the note is still one: {:?}", track.voiced());
    assert!(worst(&track, 0.1, 0.48, |_| 150.0) < 2.0);
    assert!(worst(&track, 0.58, 0.98, |_| 150.0 * 2f64.powf(2.0 / 12.0)) < 2.0);
    assert!(worst(&track, 1.08, 1.4, |_| 150.0) < 2.0);
    let splatter = splatter_db(&y, RATE, 9000.0);
    assert!(splatter < -100.0, "{splatter:.1} dB above 9 kHz");
    // Before the shift the source is played as it is.
    let before = (0.45 * RATE) as usize;
    assert!(x[..before] == y[..before]);
}

#[test]
fn a_vibrato_pulled_to_its_note_is_flat() {
    let settings = Settings::default();
    let sung = |t: f64| 220.0 * 2f64.powf(0.5 / 12.0 * (TAU * 5.5 * t).sin() + 0.2 / 12.0);
    let x = faded(vowel(RATE, 1.5, sung), RATE, 0.02);
    let track = detect(&x, RATE, &settings);
    assert!(worst(&track, 0.1, 1.4, |_| 220.0) > 60.0, "the note wavers before");
    // The nearest semitone to where it is sung is A3; every moment is moved onto it.
    let curve = |t: f64| track.hz_at(t).map_or(0.0, |hz| semitones(hz, 220.0));
    let voiced = marks(&x, &track);
    let grains = Psola.plan(&Input { track: &track, voiced: &voiced, len: x.len(), curve: &curve, formant: None });
    let mut y = vec![0.0; x.len()];
    grains.play(&x, &Kernel::new(RATE, RATE, Quality::Offline), 0, &mut y);
    let off = worst(&detect(&y, RATE, &settings), 0.1, 1.4, |_| 220.0);
    println!("pitch: the vibrato pulled flat is within {off:.2} cents");
    assert!(off < 3.0, "pulled flat, it is still {off:.2} cents off");
    // The wavering vowel itself reads −96 dB up there (its top harmonic comes and goes).
    assert!(splatter_db(&y, RATE, 9000.0) < splatter_db(&x, RATE, 9000.0) + 3.0);
    // And the measure would tell: one sample out of place is a click.
    y[30_000] += 0.5;
    assert!(splatter_db(&y, RATE, 9000.0) > -60.0);
}

#[test]
fn the_same_frames_are_heard_however_they_are_asked_for() {
    let x = faded(vowel(RATE, 0.5, |t| 130.0 + 40.0 * t), RATE, 0.02);
    let track = detect(&x, RATE, &Settings::default());
    let voiced = marks(&x, &track);
    let curve = |t: f64| 5.0 * (TAU * 2.0 * t).sin();
    let plan = || Psola.plan(&Input { track: &track, voiced: &voiced, len: x.len(), curve: &curve, formant: None });
    let grains = plan();
    assert_eq!(grains, plan(), "the same input gives the same plan");
    let kernel = Kernel::new(RATE, RATE, Quality::Realtime);
    let mut whole = vec![0.0; x.len()];
    grains.play(&x, &kernel, 0, &mut whole);
    // In blocks of odd sizes, and from the middle, past the end and before the start.
    let mut blocks = vec![0.0; x.len()];
    let mut at = 0;
    for size in [1, 7, 64, 333, 1024, 4099].iter().cycle() {
        let end = (at + size).min(x.len());
        grains.play(&x, &kernel, at as i64, &mut blocks[at..end]);
        at = end;
        if at == x.len() {
            break;
        }
    }
    assert!(whole == blocks);
    let mut part = vec![1.0; 3000];
    grains.play(&x, &kernel, x.len() as i64 - 1000, &mut part);
    assert!(part[..1000] == whole[x.len() - 1000..] && part[1000..].iter().all(|s| *s == 0.0));
    grains.play(&x, &kernel, -1000, &mut part);
    assert!(part[..1000].iter().all(|s| *s == 0.0) && part[1000..] == whole[..2000]);
}

#[test]
fn a_sound_with_no_note_in_it_is_played_as_it_is() {
    let x: Vec<f32> = noise(30_000, 4);
    assert!(shift(&x, RATE, &Settings::default(), &|_| 7.0) == x);
    assert!(shift(&[], RATE, &Settings::default(), &|_| 7.0).is_empty());
}

#[test]
fn a_frame_read_on_its_own_is_the_frame_played() {
    let x = faded(vowel(RATE, 0.5, |t| 130.0 + 40.0 * t), RATE, 0.02);
    let track = detect(&x, RATE, &Settings::default());
    let voiced = marks(&x, &track);
    // Shifted in the middle only, so that the source as it is is read too.
    let curve = |t: f64| if (0.2..0.35).contains(&t) { 3.0 } else { 0.0 };
    let grains = Psola.plan(&Input { track: &track, voiced: &voiced, len: x.len(), curve: &curve, formant: None });
    let kernel = Kernel::new(RATE, RATE, Quality::Offline);
    let mut played = vec![0.0; x.len()];
    grains.play(&x, &kernel, 0, &mut played);
    let read = |q: f64| {
        if q.fract() == 0.0 { if q >= 0.0 && (q as usize) < x.len() { x[q as usize] } else { 0.0 } } else { kernel.sample(&x, q) }
    };
    let mut hint = 0;
    let forwards: Vec<f32> = (0..x.len()).map(|n| grains.taps(n as f64, &mut hint).read(n as f64, read)).collect();
    assert!(forwards.iter().zip(&played).all(|(a, b)| a.to_bits() == b.to_bits()), "read alone, a frame is the frame played");
    // Backwards, as a reversed item reads, and between frames, as a resampler does.
    let backwards: Vec<f32> = (0..x.len()).rev().map(|n| grains.taps(n as f64, &mut hint).read(n as f64, read)).collect();
    assert!(backwards.iter().rev().eq(forwards.iter()));
    let between = grains.taps(10_000.5, &mut hint).read(10_000.5, read);
    assert!((between - 0.5 * (played[10_000] + played[10_001])).abs() < 0.02, "{between}");
}
