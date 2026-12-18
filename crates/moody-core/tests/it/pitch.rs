//! The sung notes of an audio item as actions (16a): a note is named where it is heard and
//! its edit kept on the source second in its middle; values are set, shifted and put back as
//! sung, one undo step each, and saved; Correct sends a clear note to its semitone and lets
//! the key decide one between two; a split keeps the edits on both halves, and glued, each
//! half keeps its own; in an edit group the edits are the item's alone; and nothing is done
//! before the notes are found.

use crate::warp::{Two, item, two};
use moody_analysis::tune::{Shape, curve};
use moody_core::Analysis;
use moody_dsp::pitch::Track as Pitched;
use moody_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const RATE: u32 = 48_000;
const HOP: usize = 192;

/// What is sung in each 20 s source, seconds of it and MIDI with cents, held: a C4 20 cents
/// sharp, an A3 45 cents sharp, an A3 55 cents sharp, an E4 45 cents sharp, each 1 s long.
const SUNG: [(f64, f64); 4] = [(1.0, 60.2), (2.5, 57.45), (4.0, 57.55), (5.5, 64.45)];

/// The sources' pitch and analysis handed to the session, as the window hands them.
fn sung(k: &mut Two) {
    for track in [k.a, k.b] {
        let source = item(&k.s, track).source().unwrap();
        let frames = (20.0 * RATE as f64 / HOP as f64) as usize;
        let hz: Vec<f32> = (0..frames)
            .map(|i| {
                let t = (i * HOP) as f64 / RATE as f64;
                SUNG.iter()
                    .find(|(at, _)| (*at..at + 1.0).contains(&t))
                    .map_or(0.0, |(_, m)| (440.0 * 2f64.powf((m - 69.0) / 12.0)) as f32)
            })
            .collect();
        let confidence = hz.iter().map(|h| if *h > 0.0 { 1.0 } else { 0.0 }).collect();
        let pitch =
            moody_analysis::Pitch { track: Pitched::new(RATE as f64, HOP, hz, confidence), level_db: vec![-12.0; frames] };
        k.s.set_analysis(source, Arc::new(Analysis::of(RATE, &[vec![0.0; RATE as usize]])));
        k.s.set_pitch(source, Arc::new(pitch));
    }
}

/// Where note `n` is heard: the item plays its source from 0.5 s at 1 s.
fn at(n: usize) -> String {
    format!("{}", SUNG[n].0 + 0.5 + 0.5)
}

/// The pitch heard in the middle of note `n` of `track`'s item, MIDI with cents.
fn heard(k: &Two, track: moody_model::TrackId, n: usize) -> f64 {
    let it = item(&k.s, track);
    let sung = k.s.sung(it.source().unwrap()).unwrap();
    let shift = curve(sung, &it.pitch);
    let note = &sung.notes[n];
    let shape = Shape::new(&sung.pitch, note);
    let mid = 0.5 * (note.from + note.to);
    shape.midi[shape.midi.len() / 2] + shift.at(mid)
}

#[test]
fn nothing_is_done_before_the_notes_are_found() {
    let mut k = two(false);
    let id = item(&k.s, k.a).id.to_string();
    let refused = k.s.run("pitch.shift_notes", json!({"item": id, "notes": at(0), "by": 2.0}));
    assert!(refused.unwrap_err().to_string().contains("not found yet"));
    sung(&mut k);
    assert_eq!(k.s.sung(item(&k.s, k.a).source().unwrap()).unwrap().notes.len(), 4);
    assert!(k.s.run("pitch.shift_notes", json!({"item": id, "notes": "1.2", "by": 2.0})).is_err(), "no note is sung there");
}

#[test]
fn values_are_set_shifted_and_put_back_one_undo_step_each_and_saved() {
    let mut k = two(false);
    sung(&mut k);
    let id = item(&k.s, k.a).id.to_string();
    k.s.run("pitch.set_notes", json!({"item": id, "notes": at(0), "vibrato": 50.0, "in_length": 120.0})).unwrap();
    k.s.run("pitch.shift_notes", json!({"item": id, "notes": format!("{},{}", at(0), at(1)), "by": 2.0})).unwrap();
    k.s.run("pitch.shift_notes", json!({"item": id, "notes": at(0), "by": -0.05})).unwrap();
    let pitch = item(&k.s, k.a).pitch;
    assert_eq!(pitch.notes.len(), 2, "one edit a note");
    // Kept on the source second in the middle of each note.
    assert!((pitch.notes[0].at - 1.5).abs() < 0.01 && (pitch.notes[1].at - 3.0).abs() < 0.01, "{pitch:?}");
    let v = pitch.notes[0].values;
    assert!((v.shift - 1.95).abs() < 1e-9 && v.vibrato == 0.5 && v.into.len == Some(0.12), "{v:?}");
    assert_eq!(v.into.amount, 1.0, "what is not set is kept");
    assert!((heard(&k, k.a, 1) - 59.45).abs() < 1e-6, "the second note two semitones up");

    let text = k.s.project().to_json();
    assert_eq!(Project::from_json(&text).unwrap().track(k.a).unwrap().lanes[0].items[0].pitch, pitch);
    assert_eq!(text.matches("\"pitch\"").count(), 1, "an item without edits writes nothing of them");

    k.s.run("pitch.as_sung", json!({"item": id})).unwrap();
    assert!(item(&k.s, k.a).pitch.is_empty(), "every note, when none is named");
    assert!(k.s.run("pitch.as_sung", json!({"item": id})).is_err(), "as sung already");
    for edits in [2, 2, 1, 0] {
        k.s.run("edit.undo", Value::Null).unwrap();
        assert_eq!(item(&k.s, k.a).pitch.notes.len(), edits);
    }
}

#[test]
fn correct_sends_a_clear_note_to_its_semitone_and_lets_the_key_decide_between_two() {
    let mut k = two(false);
    sung(&mut k);
    let id = item(&k.s, k.a).id.to_string();
    // No key lane: each to the nearer semitone.
    k.s.run("pitch.correct", json!({"item": id})).unwrap();
    let nearest: Vec<f64> = (0..4).map(|n| heard(&k, k.a, n)).collect();
    for (got, want) in nearest.iter().zip([60.0, 57.0, 58.0, 64.0]) {
        assert!((got - want).abs() < 1e-6, "{nearest:?}");
    }
    k.s.run("edit.undo", Value::Null).unwrap();
    // In C major: 20 cents from C4 goes to it; 45 and 55 cents sharp of A3, with A#3 out of
    // the key, both go to A3; between E4 and F4, both in the key, the nearer.
    k.s.run("key.set", json!({"root": "C", "scale": "Major", "at_bar": 1})).unwrap();
    k.s.run("pitch.correct", json!({"item": id})).unwrap();
    let keyed: Vec<f64> = (0..4).map(|n| heard(&k, k.a, n)).collect();
    for (got, want) in keyed.iter().zip([60.0, 57.0, 57.0, 64.0]) {
        assert!((got - want).abs() < 1e-6, "{keyed:?}");
    }
    let v = item(&k.s, k.a).pitch.notes[2].values;
    assert_eq!((v.shift, v.centre), (-1.0, 1.0), "a semitone down and its centre pulled onto A3");
    // At half strength, half way onto it from where it is shifted to.
    k.s.run("pitch.as_sung", json!({"item": id})).unwrap();
    k.s.run("pitch.correct", json!({"item": id, "notes": at(0), "strength": 50.0})).unwrap();
    assert!((heard(&k, k.a, 0) - 60.1).abs() < 1e-6);
    assert!(k.s.run("pitch.correct", json!({"item": id, "strength": 0.0})).is_err());
}

#[test]
fn a_split_keeps_the_edits_on_both_halves_and_glued_each_half_keeps_its_own() {
    let mut k = two(false);
    sung(&mut k);
    let id = item(&k.s, k.a).id.to_string();
    k.s.run("pitch.shift_notes", json!({"item": id, "notes": format!("{},{}", at(0), at(3)), "by": 2.0})).unwrap();
    let whole = item(&k.s, k.a);
    k.s.view_mut().selection.items = [whole.id].into();
    // Between the second and the third note.
    k.s.run("item.split_at", json!({"seconds": 4.4})).unwrap();
    let items = k.s.project().track(k.a).unwrap().lanes[0].items.clone();
    assert!(items.iter().all(|i| i.pitch == whole.pitch));
    // The second half's first note is put back; glued, each half's own are kept.
    let right = items[1].id.to_string();
    k.s.run("pitch.as_sung", json!({"item": right, "notes": at(3)})).unwrap();
    k.s.view_mut().selection.items = items.iter().map(|i| i.id).collect();
    k.s.run("item.glue", Value::Null).unwrap();
    let glued = k.s.project().track(k.a).unwrap().lanes[0].items.clone();
    assert_eq!(glued.len(), 1);
    assert_eq!(glued[0].pitch.notes.len(), 1);
    assert!((glued[0].pitch.notes[0].at - 1.5).abs() < 0.01);
}

#[test]
fn in_an_edit_group_the_edits_are_the_items_alone() {
    let mut k = two(true);
    sung(&mut k);
    let id = item(&k.s, k.a).id.to_string();
    k.s.run("pitch.shift_notes", json!({"item": id, "notes": at(0), "by": 3.0})).unwrap();
    k.s.run("pitch.correct", json!({"item": id})).unwrap();
    assert_eq!(item(&k.s, k.a).pitch.notes.len(), 4);
    assert!(item(&k.s, k.b).pitch.is_empty());
}
