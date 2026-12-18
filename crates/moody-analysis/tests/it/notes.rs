//! The notes of a sung line (the Editor's Pitch view): cut at the gaps, at a new attack
//! and at a held step, never by a vibrato; and what sounds between them with no pitch.

use crate::voice::*;
use moody_analysis::{Analysis, Note, Pitch, midi_of, notes, sung_share, unpitched};

fn pitch(x: &[f32]) -> Pitch {
    Pitch::of(RATE, &[x.to_vec()], &mut |_| {})
}

/// The notes of `x`, cut at its onsets too.
fn sung_notes(x: &[f32]) -> Vec<Note> {
    notes(&pitch(x), Some(&Analysis::of(RATE, &[x.to_vec()])))
}

fn cents(a: f64, b: f64) -> f64 {
    (a - b) * 100.0
}

/// From `a` Hz to `b` Hz at `at` seconds, in a glide of 20 ms (as a voice moves; a jump
/// from one period to the next is a gap to the detector).
fn step(a: f64, b: f64, at: f64) -> impl Fn(f64) -> f64 {
    move |t: f64| a * (b / a).powf(((t - at) / 0.02 + 0.5).clamp(0.0, 1.0))
}

#[test]
fn a_sung_phrase_is_three_notes_on_the_rows_sung_each_with_its_vibrato() {
    let x = phrase();
    let found = sung_notes(&x);
    assert_eq!(found, notes(&pitch(&x), None), "an onset cuts a note");
    assert_eq!(found.len(), 3, "{found:#?}");
    for (note, (from, to, hz)) in found.iter().zip(PHRASE) {
        let off = cents(note.centre, midi_of(hz));
        assert!(off.abs() < 10.0, "{hz} Hz is found {off:.1} cents off: {note:?}");
        assert!((note.from - from).abs() < 0.03 && (note.to - to).abs() < 0.03, "sung {from} to {to}: {note:?}");
        let vibrato = note.vibrato.unwrap_or_else(|| panic!("no vibrato on {hz} Hz: {note:?}"));
        assert!((vibrato.cents - 35.0).abs() < 5.0 && (vibrato.hz - 5.5).abs() < 0.3, "{hz} Hz: {vibrato:?}");
        assert!((-35.0..-15.0).contains(&note.level_db), "{note:?}");
    }
    // The flat C4 is a C4, 44 cents flat.
    assert!((cents(found[2].centre, 60.0) + 44.0).abs() < 10.0, "{:?}", found[2]);
}

#[test]
fn a_step_held_to_the_end_is_a_second_note_on_its_own_row() {
    // A G3 that steps up to A3 for its last quarter second, with the vibrato going on.
    let x = sung(1.0, |t| vib(step(196.0, 220.0, 0.75)(t))(t));
    assert_eq!(pitch(&x).track.voiced().len(), 1, "the step is a gap");
    let found = sung_notes(&x);
    assert_eq!(found.len(), 2, "{found:#?}");
    assert!(cents(found[0].centre, 55.0).abs() < 10.0 && cents(found[1].centre, 57.0).abs() < 10.0, "{found:#?}");
    assert!((found[0].to - 0.75).abs() < 0.03 && found[0].to == found[1].from, "{found:#?}");

    // A semitone held for 80 ms, steady, cuts too.
    let found = sung_notes(&sung(0.6, step(196.0, 207.65, 0.52)));
    assert_eq!(found.len(), 2, "{found:#?}");
    assert!(cents(found[1].centre, 56.0).abs() < 10.0, "{found:#?}");
}

#[test]
fn a_vibrato_a_small_step_and_a_flick_do_not_cut_a_note() {
    let wide = |t: f64| 196.0 * 2f64.powf(0.5 / 12.0 * (std::f64::consts::TAU * 5.5 * t).sin());
    let small = step(196.0, 196.0 * 2f64.powf(0.6 / 12.0), 0.4);
    // A tone up and back, more than 70 cents up for 35 ms.
    let flick = |t: f64| step(196.0, 220.0, 0.4)(t) * step(1.0, 196.0 / 220.0, 0.43)(t);
    for (name, x) in
        [("a vibrato of ±50 cents", sung(1.0, wide)), ("60 cents up", sung(1.0, small)), ("a flick", sung(1.0, flick))]
    {
        assert_eq!(pitch(&x).track.voiced().len(), 1, "{name} is a gap");
        let found = sung_notes(&x);
        assert_eq!(found.len(), 1, "{name}: {found:#?}");
    }
}

#[test]
fn a_note_sung_again_through_a_dip_is_two_notes() {
    // "la-la" on one G3: the sound falls 20 dB and comes back with an attack, voiced throughout.
    let mut x = sung(0.8, vib(196.0));
    for (i, s) in x.iter_mut().enumerate() {
        let t = i as f64 / RATE as f64;
        let gain = match t {
            t if !(0.35..0.41).contains(&t) => 1.0,
            t if t < 0.38 => 1.0 - 0.9 * (t - 0.35) / 0.03,
            t if t < 0.40 => 0.1,
            t => 0.1 + 0.9 * (t - 0.40) / 0.01,
        };
        *s *= gain as f32;
    }
    assert_eq!(pitch(&x).track.voiced().len(), 1, "the dip is a gap");
    assert_eq!(notes(&pitch(&x), None).len(), 1, "without the onsets");
    let found = sung_notes(&x);
    assert_eq!(found.len(), 2, "{found:#?}");
    assert!((found[0].to - 0.4).abs() < 0.02, "{found:#?}");
}

#[test]
fn a_steady_tone_has_no_vibrato() {
    let found = sung_notes(&sung(1.0, |_| 220.0));
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0].vibrato, None);
    assert!(cents(found[0].centre, 57.0).abs() < 2.0, "{found:?}");
}

#[test]
fn silence_has_no_notes_and_nothing_unpitched() {
    let x = vec![0.0f32; RATE as usize];
    let silent = pitch(&x);
    assert!(notes(&silent, Some(&Analysis::of(RATE, &[x]))).is_empty() && unpitched(&silent).is_empty());
    let none = Pitch::of(RATE, &[] as &[Vec<f32>], &mut |_| {});
    assert!(notes(&none, None).is_empty() && unpitched(&none).is_empty());
}

#[test]
fn the_breaths_between_the_notes_are_unpitched() {
    let found = unpitched(&pitch(&phrase()));
    assert_eq!(found.len(), 2, "{found:?}");
    for ((from, to), want) in found.iter().zip([(0.7, 0.85), (1.55, 1.7)]) {
        assert!((from - want.0).abs() < 0.03 && (to - want.1).abs() < 0.03, "a breath {want:?} found at {from}..{to}");
    }
}

#[test]
fn the_sung_share_is_what_the_notes_cover() {
    let note = |from: f64, to: f64| Note { from, to, centre: 60.0, level_db: -20.0, vibrato: None };
    let line = [note(0.0, 1.0), note(1.5, 2.0)];
    assert_eq!(sung_share(&line, 0.0, 2.0), 0.75);
    assert_eq!(sung_share(&line, 0.5, 1.5), 0.5);
    assert_eq!(sung_share(&line, 1.1, 1.4), 0.0);
    assert_eq!(sung_share(&line, -1.0, 3.0), 0.375);
    assert_eq!(sung_share(&line, 2.0, 2.0), 0.0);
    assert_eq!(sung_share(&[], 0.0, 1.0), 0.0);
    // The phrase is sung for 2.3 of its 2.6 seconds.
    let share = sung_share(&sung_notes(&phrase()), 0.0, 2.6);
    assert!((share - 2.3 / 2.6).abs() < 0.03, "{share}");
}

#[test]
fn a_scoop_up_into_a_note_and_a_fall_off_it_are_its_ends_not_notes() {
    // Two semitones under A3, rising over 100 ms; held; falling three semitones in the last 100 ms.
    let shape = |t: f64| {
        let scoop = -2.0 * (1.0 - (t / 0.1).min(1.0));
        let fall = -3.0 * ((t - 0.7) / 0.1).clamp(0.0, 1.0);
        220.0 * 2f64.powf((scoop + fall) / 12.0)
    };
    let found = sung_notes(&sung(0.8, shape));
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(cents(found[0].centre, 57.0).abs() < 10.0, "{found:#?}");
    // A grace note held 100 ms before the note stays a note.
    let found = sung_notes(&sung(0.6, step(196.0, 220.0, 0.1)));
    assert_eq!(found.len(), 2, "{found:#?}");
}
