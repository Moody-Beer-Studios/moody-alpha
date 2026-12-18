//! The Drum machine, the Sampler and the Piano, offline: notes in, sound out.

use moody_dsp::fx::drums::{self, DrumMachine, PadSpec, Sound, Voice};
use moody_dsp::fx::piano;
use moody_dsp::fx::sampler::{self, Sampler};
use moody_dsp::fx::{Fx, builtin};
use moody_dsp::midi::MidiEvent;
use std::f64::consts::TAU;

const RATE: f64 = 48_000.0;
const BLOCK: usize = 512;

/// Plays `fx` for `secs`, each note (seconds, key, velocity; velocity 0 a note-off) given in
/// the block it falls in.
fn play(fx: &mut dyn Fx, notes: &[(f64, u8, u8)], secs: f64) -> (Vec<f32>, Vec<f32>) {
    let n = (secs * RATE) as usize;
    let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
    let mut at = 0;
    while at < n {
        let len = BLOCK.min(n - at);
        let events: Vec<MidiEvent> = notes
            .iter()
            .filter_map(|&(t, key, vel)| {
                let frame = (t * RATE) as usize;
                (frame >= at && frame < at + len).then(|| {
                    let f = (frame - at) as u32;
                    if vel > 0 { MidiEvent::note_on(f, 0, key, vel) } else { MidiEvent::note_off(f, 0, key, 0) }
                })
            })
            .collect();
        fx.notes(&events, 0);
        fx.process(&mut l[at..at + len], &mut r[at..at + len]);
        at += len;
    }
    (l, r)
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |a, b| a.max(b.abs()))
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn kit() -> DrumMachine {
    let mut fx = DrumMachine::default();
    fx.prepare(RATE, BLOCK);
    fx.reset();
    fx
}

#[test]
fn every_sound_of_the_moody_kit_sounds_below_full_scale_and_dies_away() {
    for &(key, name, _, _) in &drums::MOODY_KIT {
        let mut fx = kit();
        let (l, r) = play(&mut fx, &[(0.0, key, 127)], 17.0);
        let p = peak(&l).max(peak(&r));
        assert!(p > 0.05 && p < 0.95, "{name}: peak {p}");
        // A hit ends: its last sample is silence, not a tail that never gets there.
        let end = &l[(16.9 * RATE) as usize..];
        assert!(peak(end) == 0.0, "{name} still sounds after 16.9 s: {}", peak(end));
    }
}

#[test]
fn a_key_with_no_pad_and_an_empty_pad_are_silent() {
    let mut fx = kit();
    let (l, _) = play(&mut fx, &[(0.0, 100, 127), (0.1, drums::SPARE_KEYS[0], 127)], 0.5);
    assert_eq!(peak(&l), 0.0);
}

#[test]
fn the_closed_hat_stops_the_open_hat_of_its_choke_group() {
    let open = |choke: bool| {
        let mut fx = kit();
        let mut notes = vec![(0.0, 46, 127)];
        if choke {
            notes.push((0.1, 42, 1));
        }
        let (l, _) = play(&mut fx, &notes, 0.4);
        rms(&l[(0.2 * RATE) as usize..])
    };
    let (rings, stopped) = (open(false), open(true));
    assert!(stopped < rings * 0.05, "the open hat rings on: {stopped} against {rings}");
}

#[test]
fn a_soft_hit_is_quieter_by_the_velocity_amount() {
    let level = |vel: u8| {
        let mut fx = kit();
        peak(&play(&mut fx, &[(0.0, 38, vel)], 0.3).0)
    };
    let (loud, soft) = (level(127), level(32));
    assert!(soft < loud * 0.6 && soft > loud * 0.2, "soft {soft}, loud {loud}");
}

#[test]
fn a_pad_plays_its_sample_tuned_by_its_tune() {
    // A click every 100 frames: an octave up halves the distance.
    let sample: Vec<f32> = (0..4800).map(|i| if i % 100 == 0 { 0.8 } else { 0.0 }).collect();
    let pads = vec![PadSpec { key: 36, sound: Sound::Sample { channels: vec![sample], rate: RATE }, choke: 0, out: false }];
    let mut fx = DrumMachine::new(pads);
    fx.prepare(RATE, BLOCK);
    fx.set_param(drums::param(0, drums::TUNE), 12.0);
    fx.reset();
    let (l, _) = play(&mut fx, &[(0.0, 36, 127)], 0.2);
    let clicks: Vec<usize> = l.iter().enumerate().filter(|(_, v)| v.abs() > 0.3).map(|(i, _)| i).collect();
    assert!(clicks.len() > 10, "{clicks:?}");
    assert!(clicks.windows(2).all(|w| w[1] - w[0] == 50), "{:?}", &clicks[..10]);
    // The whole sample, played at twice the speed, is over by 2 400 frames.
    assert!(peak(&l[2450..]) == 0.0);
}

#[test]
fn every_voice_has_a_name_it_is_found_by() {
    for v in Voice::ALL {
        assert_eq!(Voice::of(v.name()), Some(v));
    }
    assert!(builtin("drums").is_some() && builtin("sampler").is_some());
}

/// A sampler holding `secs` of a sine at `hz`, its root `root`, with `values` set.
fn sampler_of(hz: f64, secs: f64, root: u8, values: &[(u32, f64)]) -> Sampler {
    let tone: Vec<f32> = (0..(secs * RATE) as usize).map(|i| (0.5 * (TAU * hz * i as f64 / RATE).sin()) as f32).collect();
    let mut fx = Sampler::default();
    fx.take_file(vec![tone], RATE);
    fx.prepare(RATE, BLOCK);
    fx.set_param(sampler::ROOT, root as f64);
    for (id, v) in values {
        fx.set_param(*id, *v);
    }
    fx.reset();
    fx
}

/// The pitch of `x` by its upward zero crossings, Hz.
fn pitch(x: &[f32]) -> f64 {
    let ups: Vec<usize> = x.windows(2).enumerate().filter(|(_, w)| w[0] <= 0.0 && w[1] > 0.0).map(|(i, _)| i).collect();
    (ups.len() - 1) as f64 / ((ups[ups.len() - 1] - ups[0]) as f64 / RATE)
}

#[test]
fn the_sampler_plays_its_root_as_recorded_and_an_octave_up_at_twice_the_pitch() {
    let mut fx = sampler_of(220.0, 2.0, 57, &[]);
    let (l, _) = play(&mut fx, &[(0.0, 57, 127)], 0.5);
    assert!((pitch(&l[2400..]) - 220.0).abs() < 1.0, "{}", pitch(&l[2400..]));
    let mut fx = sampler_of(220.0, 2.0, 57, &[]);
    let (l, _) = play(&mut fx, &[(0.0, 69, 127)], 0.5);
    assert!((pitch(&l[2400..]) - 440.0).abs() < 2.0, "{}", pitch(&l[2400..]));
}

#[test]
fn held_it_stops_after_its_release_and_as_one_shot_it_plays_on() {
    let release = (sampler::RELEASE, 50.0);
    let mut held = sampler_of(220.0, 2.0, 57, &[release, (sampler::PLAYS, sampler::HELD as f64)]);
    let (l, _) = play(&mut held, &[(0.0, 57, 127), (0.3, 57, 0)], 1.0);
    assert!(rms(&l[(0.6 * RATE) as usize..]) < 1e-4);
    let mut once = sampler_of(220.0, 2.0, 57, &[release, (sampler::PLAYS, sampler::ONE_SHOT as f64)]);
    let (l, _) = play(&mut once, &[(0.0, 57, 127), (0.3, 57, 0)], 1.0);
    assert!(rms(&l[(0.6 * RATE) as usize..]) > 0.1);
}

#[test]
fn looped_it_sounds_while_held_past_the_end_of_the_sample() {
    let mut fx = sampler_of(220.0, 0.5, 57, &[(sampler::PLAYS, sampler::LOOP as f64)]);
    let (l, _) = play(&mut fx, &[(0.0, 57, 127)], 2.0);
    assert!(rms(&l[(1.5 * RATE) as usize..]) > 0.1, "{}", rms(&l[(1.5 * RATE) as usize..]));
    let mut fx = sampler_of(220.0, 0.5, 57, &[(sampler::PLAYS, sampler::HELD as f64)]);
    let (l, _) = play(&mut fx, &[(0.0, 57, 127)], 2.0);
    assert!(rms(&l[(1.0 * RATE) as usize..]) < 1e-4, "a sample held past its end stops");
}

#[test]
fn with_one_voice_a_new_note_glides_from_the_last() {
    let mut fx = sampler_of(220.0, 2.0, 57, &[(sampler::VOICES, 0.0), (sampler::GLIDE, 200.0)]);
    let (l, _) = play(&mut fx, &[(0.0, 57, 127), (0.3, 69, 127)], 1.2);
    let just_after = pitch(&l[(0.31 * RATE) as usize..(0.36 * RATE) as usize]);
    let later = pitch(&l[(0.9 * RATE) as usize..]);
    assert!(just_after > 225.0 && just_after < 400.0, "{just_after}");
    assert!((later - 440.0).abs() < 3.0, "{later}");
}

#[test]
fn kept_in_length_an_octave_up_sounds_at_twice_the_pitch_for_as_long_as_the_root() {
    let keep = [(sampler::PITCH, sampler::KEEP_LENGTH as f64), (sampler::PLAYS, sampler::ONE_SHOT as f64)];
    let sounding = |x: &[f32]| x.chunks(480).filter(|c| rms(c) > 0.01).count();
    let mut fx = sampler_of(220.0, 1.0, 57, &keep);
    let (root, _) = play(&mut fx, &[(0.0, 57, 127)], 2.0);
    let mut fx = sampler_of(220.0, 1.0, 57, &keep);
    let (up, _) = play(&mut fx, &[(0.0, 69, 127)], 2.0);
    let (a, b) = (sounding(&root), sounding(&up));
    assert!(a.abs_diff(b) <= 2, "as long: {a} and {b} tenths of a hundredth");
    assert!((pitch(&up[2400..40_000]) - 440.0).abs() < 6.0, "{}", pitch(&up[2400..40_000]));
    assert!((pitch(&root[2400..40_000]) - 220.0).abs() < 1.0, "the root plays as recorded");
    // Repitched, the octave up is over in half the time.
    let mut fx = sampler_of(220.0, 1.0, 57, &[(sampler::PLAYS, sampler::ONE_SHOT as f64)]);
    let (tape, _) = play(&mut fx, &[(0.0, 69, 127)], 2.0);
    assert!(sounding(&tape) < a * 6 / 10, "{} against {a}", sounding(&tape));
    // The grains join without a click: nothing far above the note.
    let jumps = up[2400..40_000].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    assert!(jumps < 0.05, "a sine at 440 Hz moves at most 0.03 a frame: {jumps}");
}

#[test]
fn a_pads_outline_is_its_hit_falling_away_and_a_samples_lasts_as_long_as_the_sample() {
    let defaults =
        |pad: usize| (0..drums::PER_PAD).map(|k| drums::PARAMS[drums::param(pad, k) as usize].default).collect::<Vec<_>>();
    let kick = drums::outline(Sound::Voice(drums::Voice::Kick), &defaults(0), 48);
    assert_eq!(kick.peaks.len(), 48);
    assert!(kick.peaks[..4].iter().any(|p| *p > 0.9), "loudest at the start: {:?}", kick.peaks);
    assert!(kick.peaks[47] < 0.1, "fallen away at the end: {:?}", kick.peaks);
    let mut short = defaults(0);
    short[drums::DECAY as usize] = 20.0;
    assert!(drums::outline(Sound::Voice(drums::Voice::Kick), &short, 48).secs < kick.secs, "a shorter decay is shorter");
    let sample = vec![0.5f32; 12_000];
    let half = drums::outline(Sound::Sample { channels: vec![sample], rate: 24_000.0 }, &defaults(0), 48);
    assert!((half.secs - 0.5).abs() < 0.01, "{}", half.secs);
    assert!(drums::outline(Sound::None, &defaults(0), 48).peaks.is_empty());
}

#[test]
fn every_sound_of_every_kit_is_heard_and_dies_away() {
    let defaults: Vec<f64> = (0..drums::PER_PAD).map(|k| drums::PARAMS[drums::param(0, k) as usize].default).collect();
    for voice in Voice::ALL {
        let o = drums::outline(Sound::Voice(voice), &defaults, 32);
        assert!(!o.peaks.is_empty() && o.peaks.iter().all(|p| p.is_finite()), "{voice:?} sounds");
        assert!(*o.peaks.last().unwrap() < 0.2, "{voice:?} falls: {:?}", o.peaks);
    }
    for kit in drums::Kit::ALL {
        let pads = kit.pads();
        let keys: std::collections::BTreeSet<u8> = pads.iter().map(|p| p.0).chain(kit.spare_keys()).collect();
        assert_eq!(keys.len(), drums::PADS.min(pads.len() + kit.spare_keys().len()), "{kit:?}: a key a pad");
        assert!(pads.iter().all(|p| p.2.kit() == kit), "{kit:?}: its own voices");
    }
}

// ---- Piano ---------------------------------------------------------------------------

fn piano(values: &[(u32, f64)]) -> piano::Piano {
    let mut fx = piano::Piano::default();
    fx.prepare(RATE, BLOCK);
    for &(id, v) in values {
        fx.set_param(id, v);
    }
    fx
}

/// Plays MIDI messages (seconds, bytes) on `fx` for `secs`.
fn play_midi(fx: &mut dyn Fx, events: &[(f64, [u8; 3])], secs: f64) -> (Vec<f32>, Vec<f32>) {
    let n = (secs * RATE) as usize;
    let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
    let mut at = 0;
    while at < n {
        let len = BLOCK.min(n - at);
        let block: Vec<MidiEvent> = events
            .iter()
            .filter(|(t, _)| ((t * RATE) as usize).wrapping_sub(at) < len)
            .map(|&(t, bytes)| MidiEvent { frame: ((t * RATE) as usize - at) as u32, bytes })
            .collect();
        fx.notes(&block, 0);
        fx.process(&mut l[at..at + len], &mut r[at..at + len]);
        at += len;
    }
    (l, r)
}

fn mono(l: &[f32], r: &[f32]) -> Vec<f32> {
    l.iter().zip(r).map(|(a, b)| 0.5 * (a + b)).collect()
}

/// The strongest frequency near `hz` (within 3 %), by a fine DFT over the slice.
fn peak_near(x: &[f32], hz: f64) -> f64 {
    let power = |f: f64| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in x.iter().enumerate() {
            let w = 0.5 - 0.5 * (TAU * i as f64 / x.len() as f64).cos();
            let p = TAU * f * i as f64 / RATE;
            re += w * *v as f64 * p.cos();
            im += w * *v as f64 * p.sin();
        }
        re * re + im * im
    };
    (0..=240).map(|k| hz * (0.97 + 0.06 * k as f64 / 240.0)).max_by(|a, b| power(*a).total_cmp(&power(*b))).unwrap()
}

#[test]
fn the_piano_plays_a_key_at_its_pitch_under_full_scale_and_is_silent_before() {
    let mut fx = piano(&[(piano::ROOM, 0.0)]);
    let (l, r) = play_midi(&mut fx, &[(0.1, [0x90, 69, 100])], 1.5);
    assert_eq!(peak(&l[..4000]), 0.0);
    let x = mono(&l, &r);
    let p = peak(&x);
    assert!(p > 0.02 && p < 0.9, "peak {p}");
    let hz = peak_near(&x[(0.6 * RATE) as usize..(1.4 * RATE) as usize], 440.0);
    assert!((hz - 440.0).abs() < 1.5, "{hz} Hz");
}

#[test]
fn a_harder_strike_on_the_piano_is_louder_and_brighter() {
    let level_and_brightness = |vel: u8| {
        let mut fx = piano(&[(piano::ROOM, 0.0), (piano::VARIATION, 0.0)]);
        let (l, r) = play_midi(&mut fx, &[(0.0, [0x90, 60, vel])], 0.4);
        let x = mono(&l, &r);
        let d: Vec<f32> = x.windows(2).map(|w| w[1] - w[0]).collect();
        (rms(&x), rms(&d) / rms(&x))
    };
    let (soft, soft_bright) = level_and_brightness(40);
    let (loud, loud_bright) = level_and_brightness(120);
    assert!(loud > 3.0 * soft, "{soft} {loud}");
    assert!(loud_bright > 1.3 * soft_bright, "{soft_bright} {loud_bright}");
}

#[test]
fn the_sustain_pedal_keeps_a_released_key_sounding() {
    let tail = |pedal: u8| {
        let mut fx = piano(&[(piano::ROOM, 0.0)]);
        let events = [(0.0, [0xb0, 64, pedal]), (0.01, [0x90, 55, 90]), (0.3, [0x80, 55, 64])];
        let (l, r) = play_midi(&mut fx, &events, 1.5);
        rms(&mono(&l, &r)[(1.0 * RATE) as usize..])
    };
    let (damped, held) = (tail(0), tail(127));
    assert!(held > 20.0 * damped, "{damped} {held}");
}

#[test]
fn the_pianos_repeated_strikes_differ_unless_variation_is_off() {
    let strikes = |variation: f64| {
        let mut fx = piano(&[(piano::ROOM, 0.0), (piano::NOISE, 0.0), (piano::VARIATION, variation)]);
        let mut events = vec![];
        for k in 0..3 {
            let t = 0.5 * k as f64;
            events.extend([(t, [0x90, 64, 70]), (t + 0.4, [0x80, 64, 64])]);
        }
        let (l, _) = play_midi(&mut fx, &events, 1.5);
        let take = |k: usize| l[(0.5 * k as f64 * RATE) as usize..][..2400].to_vec();
        (take(1), take(2))
    };
    let (a, b) = strikes(100.0);
    assert_ne!(a, b);
    let (a, b) = strikes(0.0);
    // Without variation only what still rings of the last strike tells them apart.
    let d: f32 = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.iter().map(|x| x.abs()).sum::<f32>();
    assert!(d < 0.2, "{d}");
}

#[test]
fn the_pianos_phantoms_grow_with_the_square_of_the_strike() {
    // Longitudinal motion is driven by the square of the wires' slope: four times the
    // amplitude gives sixteen times the force.
    let share = |vel: u8| {
        let render = |phantoms: f64| {
            let mut fx = piano(&[(piano::ROOM, 0.0), (piano::NOISE, 0.0), (piano::VARIATION, 0.0), (piano::PHANTOMS, phantoms)]);
            let (l, r) = play_midi(&mut fx, &[(0.0, [0x90, 33, vel])], 0.5);
            mono(&l, &r)
        };
        let (on, off) = (render(100.0), render(0.0));
        let d: Vec<f32> = on.iter().zip(&off).map(|(a, b)| a - b).collect();
        20.0 * (rms(&d) / rms(&off)).log10()
    };
    let (soft, loud) = (share(40), share(115));
    assert!(loud > -20.0 && loud < -6.0, "{loud} dB");
    assert!(loud - soft > 6.0, "{soft} {loud}");
}

#[test]
fn a_loud_piano_note_starts_sharp_when_its_wires_stretch() {
    let start = |stretch: f64| {
        let mut fx = piano(&[(piano::ROOM, 0.0), (piano::VARIATION, 0.0), (piano::STRETCH, stretch)]);
        let (l, r) = play_midi(&mut fx, &[(0.0, [0x90, 48, 127])], 0.25);
        peak_near(&mono(&l, &r)[600..], piano::key_hz(48).unwrap())
    };
    let cents = 1200.0 * (start(100.0) / start(0.0)).log2();
    assert!(cents > 0.2 && cents < 10.0, "{cents} cents");
}

#[test]
fn a_silent_piano_goes_to_sleep_and_wakes_for_the_next_key() {
    let mut fx = piano(&[(piano::ROOM, 0.0)]);
    let (l, _) = play_midi(&mut fx, &[(0.0, [0x90, 40, 80]), (0.2, [0x80, 40, 64])], 12.0);
    assert!(peak(&l[..4800]) > 0.01);
    assert_eq!(peak(&l[(11.0 * RATE) as usize..]), 0.0);
    let (l, _) = play_midi(&mut fx, &[(0.1, [0x90, 72, 80])], 0.5);
    assert!(peak(&l) > 0.01);
}

#[test]
fn the_pianos_readout_lights_a_struck_key_and_shows_its_damper_and_the_pedals() {
    let mut fx = piano(&[(piano::ROOM, 0.0)]);
    let readout = fx.readout().expect("the piano has a readout");
    let level = |k: u8| readout.get(piano::LEVELS + k as usize - 21);
    let state = |k: u8| readout.get(piano::STATES + k as usize - 21);
    play_midi(&mut fx, &[(0.0, [0x90, 60, 100]), (0.0, [0x90, 36, 30])], 0.1);
    assert!(level(60) > 0.6, "a loud key lights brightly: {}", level(60));
    assert!(level(36) > 0.2 && level(36) < 0.6, "a soft one less: {} against {}", level(36), level(60));
    assert!(level(69) < 0.1, "a key not struck stays dark, sympathetic ringing aside: {}", level(69));
    assert_eq!(state(60), piano::KEY_DOWN + piano::DAMPER_UP);
    assert_eq!(state(69), 0.0, "its damper is on the strings");
    assert_eq!(state(100), piano::DAMPER_UP, "the top keys have no damper");
    // Let go, the damper falls and the key soon goes dark; under the pedal it stays lit.
    play_midi(&mut fx, &[(0.0, [0x80, 60, 64])], 0.6);
    assert_eq!(state(60), 0.0);
    assert!(level(60) < 0.4, "a damped key fades: {}", level(60));
    play_midi(&mut fx, &[(0.0, [0xb0, 64, 127]), (0.01, [0x90, 60, 100]), (0.05, [0x80, 60, 64])], 0.6);
    assert_eq!(readout.get(piano::SUSTAIN), 1.0);
    assert!(level(60) > 0.5, "under the pedal it rings on: {}", level(60));
    play_midi(&mut fx, &[(0.0, [0xb0, 67, 127]), (0.0, [0xb0, 66, 127])], 0.05);
    assert_eq!((readout.get(piano::SOSTENUTO), readout.get(piano::SOFT)), (1.0, 1.0));
}
