//! Cutting sung notes (16a, "Cuts"), their ends and their stretch, as actions: a cut at a
//! step puts each piece on its own row; a join gives the joined note the first one's values;
//! a split lands on the quietest point within 20 ms and each piece keeps the note's values;
//! a moved cut moves both notes' ends; the ends' handles add to every note alike; a note's
//! edge stretched leaves its neighbour's far end and the rest of the item to the sample; and
//! Correct says what it did in the status line.

use crate::warp::{Two, item, two};
use moody_analysis::{Note, item_notes};
use moody_core::Analysis;
use moody_dsp::pitch::Track as Pitched;
use moody_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const RATE: u32 = 48_000;
const HOP: usize = 192;

/// The item plays its source from 0.5 s at 1 s: where source second `s` is heard.
fn heard_at(s: f64) -> f64 {
    s + 0.5
}

/// What is sung in each source, by frame (4 ms) of it: a G3 from 1 s that steps up to A3
/// at 1.752 s until 2 s (two notes found, touching); an A3 from 3 to 4 s, level but for a
/// dip 12 ms after 3.5 s and a deeper one 40 ms after; a C4 from 4.5 to 5.5 s.
fn phrase(k: &mut Two) {
    for track in [k.a, k.b] {
        let source = item(&k.s, track).source().unwrap();
        let frames = 20 * RATE as usize / HOP;
        let midi = |ms: usize| match ms {
            1000..1752 => Some(55.0),
            1752..2000 => Some(57.0),
            3000..4000 => Some(57.0),
            4500..5500 => Some(60.0),
            _ => None,
        };
        let hz: Vec<f32> =
            (0..frames).map(|i| midi(i * 4).map_or(0.0, |m: f64| (440.0 * 2f64.powf((m - 69.0) / 12.0)) as f32)).collect();
        let confidence = hz.iter().map(|h| if *h > 0.0 { 1.0 } else { 0.0 }).collect();
        let level_db = (0..frames)
            .map(|i| match i * 4 {
                3512 => -30.0,
                3540 => -40.0,
                _ => -12.0,
            })
            .collect();
        let pitch = moody_analysis::Pitch { track: Pitched::new(RATE as f64, HOP, hz, confidence), level_db };
        k.s.set_analysis(source, Arc::new(Analysis::of(RATE, &[vec![0.0; RATE as usize]])));
        k.s.set_pitch(source, Arc::new(pitch));
    }
}

/// The item's notes on track A.
fn notes(k: &Two) -> Vec<Note> {
    let it = item(&k.s, k.a);
    item_notes(k.s.sung(it.source().unwrap()).unwrap(), &it.pitch)
}

fn id(k: &Two) -> String {
    item(&k.s, k.a).id.to_string()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn a_cut_at_a_step_lands_each_piece_on_its_own_row_and_a_join_takes_the_first_notes_values() {
    let mut k = two(false);
    phrase(&mut k);
    let found = notes(&k);
    assert_eq!(found.len(), 4, "{found:#?}");
    assert!(near(found[0].to, 1.752) && near(found[1].from, 1.752));
    let id = id(&k);
    k.s.run("pitch.shift_notes", json!({"item": id, "notes": format!("{}", heard_at(1.5)), "by": 1.0})).unwrap();
    k.s.run("pitch.shift_notes", json!({"item": id, "notes": format!("{}", heard_at(1.9)), "by": -1.0})).unwrap();

    // Joined: one note over both, with the first one's values; the finding's cut is kept out.
    k.s.run("pitch.join_notes", json!({"item": id, "at": heard_at(1.2)})).unwrap();
    let joined = notes(&k);
    assert_eq!(joined.len(), 3);
    assert!(near(joined[0].from, 1.0) && near(joined[0].to, 2.0));
    let it = item(&k.s, k.a);
    assert_eq!((it.pitch.joins.len(), it.pitch.cuts.len()), (1, 0));
    assert_eq!(it.pitch.values_in(joined[0].from, joined[0].to).shift, 1.0);
    assert_eq!(it.pitch.notes.len(), 1, "the second note's edit is gone with it");

    // Cut 12 ms after the step, the level even: it lands at the click, and each piece's centre
    // is found again, G3 and A3, each keeping the joined note's values.
    k.s.run("pitch.split_note", json!({"item": id, "at": heard_at(1.764)})).unwrap();
    let cut = notes(&k);
    assert_eq!(cut.len(), 4);
    assert!(near(cut[0].to, 1.764), "{}", cut[0].to);
    assert!((cut[0].centre - 55.0).abs() < 0.1 && (cut[1].centre - 57.0).abs() < 0.1, "{cut:#?}");
    let it = item(&k.s, k.a);
    assert_eq!((it.pitch.joins.len(), it.pitch.cuts.len()), (1, 1), "the user's cut beside the finding's taken out");
    for n in &cut[..2] {
        assert_eq!(it.pitch.values_in(n.from, n.to).shift, 1.0);
    }

    // Joined again, the user's cut goes; split at the step itself, the finding's cut is back.
    k.s.run("pitch.shift_notes", json!({"item": id, "notes": format!("{}", heard_at(1.9)), "by": 3.0})).unwrap();
    k.s.run("pitch.join_notes", json!({"item": id, "at": heard_at(1.2)})).unwrap();
    let it = item(&k.s, k.a);
    assert_eq!((it.pitch.joins.len(), it.pitch.cuts.len()), (1, 0));
    assert_eq!(it.pitch.values_in(1.0, 2.0).shift, 1.0, "a removed cut gives back the first note's values");
    k.s.run("pitch.split_note", json!({"item": id, "at": heard_at(1.752)})).unwrap();
    let it = item(&k.s, k.a);
    assert!(!it.pitch.is_recut() && notes(&k) == found, "as found");

    // One undo step each.
    for n in [3, 4, 4, 3, 4] {
        k.s.run("edit.undo", Value::Null).unwrap();
        assert_eq!(notes(&k).len(), n);
    }
    // Refused: no next note, or one that does not touch.
    assert!(k.s.run("pitch.join_notes", json!({"item": id, "at": heard_at(5.0)})).unwrap_err().to_string().contains("last"));
    assert!(k.s.run("pitch.join_notes", json!({"item": id, "at": heard_at(3.5)})).unwrap_err().to_string().contains("touch"));
}

#[test]
fn the_split_lands_on_the_quietest_point_within_20_ms_and_each_piece_keeps_the_values() {
    let mut k = two(false);
    phrase(&mut k);
    let id = id(&k);
    k.s.run("pitch.set_notes", json!({"item": id, "notes": format!("{}", heard_at(3.2)), "vibrato": 50.0, "shift": 0.5}))
        .unwrap();
    k.s.run("pitch.split_note", json!({"item": id, "at": heard_at(3.5)})).unwrap();
    let it = item(&k.s, k.a);
    assert_eq!(it.pitch.cuts.len(), 1);
    assert!(near(it.pitch.cuts[0], 3.512), "the dip 12 ms on, not the deeper one 40 ms on: {}", it.pitch.cuts[0]);
    let cut = notes(&k);
    assert_eq!(cut.len(), 5);
    for n in &cut[2..4] {
        let v = it.pitch.values_in(n.from, n.to);
        assert_eq!((v.vibrato, v.shift), (0.5, 0.5));
    }
    // No piece under 40 ms.
    let short = k.s.run("pitch.split_note", json!({"item": id, "at": heard_at(3.01)}));
    assert!(short.unwrap_err().to_string().contains("40 ms"));
    assert!(k.s.run("pitch.split_note", json!({"item": id, "at": heard_at(2.5)})).is_err(), "no note there");
}

#[test]
fn moving_a_cut_moves_both_notes_ends() {
    let mut k = two(false);
    phrase(&mut k);
    let id = id(&k);
    k.s.run("pitch.shift_notes", json!({"item": id, "notes": format!("{}", heard_at(1.9)), "by": 2.0})).unwrap();
    // The finding's cut, named within 5 ms of it.
    k.s.run("pitch.move_cut", json!({"item": id, "at": heard_at(1.755), "to": heard_at(1.7)})).unwrap();
    let moved = notes(&k);
    assert!(near(moved[0].to, 1.7) && near(moved[1].from, 1.7) && near(moved[1].to, 2.0), "{moved:#?}");
    let it = item(&k.s, k.a);
    assert_eq!((it.pitch.joins.len(), it.pitch.cuts.len()), (1, 1), "the finding's cut out, the user's in");
    assert_eq!(it.pitch.values_in(moved[1].from, moved[1].to).shift, 2.0, "each note keeps its values");
    assert!(it.pitch.values_in(moved[0].from, moved[0].to).is_as_sung());
    // The user's cut moved on, then back where it was found: as found.
    k.s.run("pitch.move_cut", json!({"item": id, "at": heard_at(1.7), "to": heard_at(1.8)})).unwrap();
    assert!(near(notes(&k)[0].to, 1.8));
    k.s.run("pitch.move_cut", json!({"item": id, "at": heard_at(1.8), "to": heard_at(1.752)})).unwrap();
    assert!(!item(&k.s, k.a).pitch.is_recut());
    // Each side keeps 40 ms; a cut is between touching notes.
    let close = k.s.run("pitch.move_cut", json!({"item": id, "at": heard_at(1.752), "to": heard_at(1.98)}));
    assert!(close.unwrap_err().to_string().contains("40 ms"));
    assert!(k.s.run("pitch.move_cut", json!({"item": id, "at": heard_at(1.762), "to": heard_at(1.8)})).is_err(), "10 ms off");
    assert!(k.s.run("pitch.move_cut", json!({"item": id, "at": heard_at(4.0), "to": heard_at(4.1)})).is_err(), "a gap");
}

#[test]
fn adjust_ends_adds_to_several_notes_alike() {
    let mut k = two(false);
    phrase(&mut k);
    let id = id(&k);
    let both = format!("{},{}", heard_at(3.5), heard_at(5.0));
    k.s.run("pitch.set_notes", json!({"item": id, "notes": format!("{}", heard_at(3.5)), "in_amount": 120.0})).unwrap();
    k.s.run("pitch.adjust_ends", json!({"item": id, "notes": both, "end": "in", "amount_by": 20.0, "length_by": 30.0})).unwrap();
    let it = item(&k.s, k.a);
    let ns = notes(&k);
    let (a, b) = (it.pitch.values_in(ns[2].from, ns[2].to), it.pitch.values_in(ns[3].from, ns[3].to));
    // The notes start on pitch: the length found is 0, so 30 ms.
    assert!((a.into.amount - 1.4).abs() < 1e-9 && (b.into.amount - 1.2).abs() < 1e-9, "{a:?} {b:?}");
    assert!(near(a.into.len.unwrap(), 0.03) && near(b.into.len.unwrap(), 0.03));
    assert_eq!((a.out, b.out), (End::AS_SUNG, End::AS_SUNG), "the other end is left");
    // Both ends, held to their ranges; a length left alone stays as it was.
    k.s.run("pitch.adjust_ends", json!({"item": id, "notes": both, "amount_by": 500.0})).unwrap();
    let it = item(&k.s, k.a);
    let a = it.pitch.values_in(ns[2].from, ns[2].to);
    assert_eq!((a.into.amount, a.out.amount, a.out.len), (2.0, 2.0, None));
    assert!(near(a.into.len.unwrap(), 0.03));
    assert!(k.s.run("pitch.adjust_ends", json!({"item": id, "notes": both, "end": "middle"})).is_err());
}

#[test]
fn a_notes_edge_stretched_leaves_its_neighbours_far_end_and_the_rest_to_the_sample() {
    let mut k = two(false);
    phrase(&mut k);
    let id = id(&k);
    let plain = item(&k.s, k.a);
    // The A3's end, at 4.5 s, to 4.7 s: stretched to its start, squeezing the breath before
    // the C4, which starts where it did.
    k.s.run("pitch.stretch_note", json!({"item": id, "at": heard_at(3.5), "edge": "end", "to": 4.7})).unwrap();
    let it = item(&k.s, k.a);
    let marks: Vec<f64> = moody_core::warp::markers(&it).iter().map(|(t, _)| *t).collect();
    assert_eq!(marks.len(), 3);
    for (got, want) in marks.iter().zip([heard_at(3.0), 4.7, heard_at(4.5)]) {
        assert!((got - want).abs() < 1e-9, "{marks:?}");
    }
    assert!((it.source_at(4.7).unwrap() - 4.0).abs() < 1e-9, "the note's end is heard at 4.7 s");
    // Before the note and from the C4 on, every sample where it was.
    let sample = 1.0 / RATE as f64;
    for t in (0..).map(|n| 1.0 + n as f64 * sample * 97.0).take_while(|t| *t <= 9.0) {
        if !(heard_at(3.0)..heard_at(4.5)).contains(&t) {
            assert!((it.source_at(t).unwrap() - plain.source_at(t).unwrap()).abs() < 1e-9, "{t}");
        }
    }
    assert_eq!((it.start, it.len), (plain.start, plain.len));
    k.s.run("edit.undo", Value::Null).unwrap();
    assert!(item(&k.s, k.a).warp.is_empty(), "one undo step");

    // Past the neighbour's near end, or past the note's other edge: refused.
    let past = k.s.run("pitch.stretch_note", json!({"item": id, "at": heard_at(3.5), "edge": "end", "to": heard_at(4.6)}));
    assert!(past.unwrap_err().to_string().contains("beside"));
    assert!(k.s.run("pitch.stretch_note", json!({"item": id, "at": heard_at(3.5), "edge": "end", "to": 3.4})).is_err());

    // The C4's start earlier: the breath before it gives way, the A3 stays.
    k.s.run("pitch.stretch_note", json!({"item": id, "at": heard_at(5.0), "edge": "start", "to": heard_at(4.4)})).unwrap();
    let it = item(&k.s, k.a);
    assert!((it.source_at(heard_at(4.4)).unwrap() - 4.5).abs() < 1e-9);
    assert!(
        (it.source_at(heard_at(4.0)).unwrap() - 4.0).abs() < 1e-9 && (it.source_at(heard_at(5.5)).unwrap() - 5.5).abs() < 1e-9
    );
    k.s.run("edit.undo", Value::Null).unwrap();

    // A neighbour that touches gives way to its far end: the G3's end into the A3 after it.
    k.s.run("pitch.stretch_note", json!({"item": id, "at": heard_at(1.5), "edge": "end", "to": heard_at(1.8)})).unwrap();
    let it = item(&k.s, k.a);
    assert!((it.source_at(heard_at(1.8)).unwrap() - 1.752).abs() < 1e-9);
    assert!(
        (it.source_at(heard_at(2.0)).unwrap() - 2.0).abs() < 1e-9 && (it.source_at(heard_at(1.0)).unwrap() - 1.0).abs() < 1e-9
    );
}

#[test]
fn notes_moved_in_time_take_the_breaths_beside_them_and_leave_the_rest_to_the_sample() {
    let mut k = two(false);
    phrase(&mut k);
    let id = id(&k);
    let plain = item(&k.s, k.a);
    let source = |it: &Item, t: f64| it.source_at(t).unwrap();
    // The A3 from 3 s, 0.2 s later and two semitones up at once: its ends are heard 0.2 s
    // later, the breaths before and after it give way, and the G3's A3 and the C4 stay.
    let a3 = format!("{}", heard_at(3.5));
    k.s.run("pitch.move_notes", json!({"item": id, "notes": a3, "by": 2.0, "later": 0.2})).unwrap();
    let it = item(&k.s, k.a);
    assert!((source(&it, heard_at(3.0) + 0.2) - 3.0).abs() < 1e-9 && (source(&it, heard_at(4.0) + 0.2) - 4.0).abs() < 1e-9);
    assert_eq!(it.pitch.values_in(3.0, 4.0).shift, 2.0);
    let sample = 1.0 / RATE as f64;
    for t in (0..).map(|n| 1.0 + n as f64 * sample * 97.0).take_while(|t| *t <= 9.0) {
        if !(heard_at(2.0)..heard_at(4.5)).contains(&t) {
            assert!((source(&it, t) - source(&plain, t)).abs() < 1e-9, "{t}");
        }
    }
    k.s.run("edit.undo", Value::Null).unwrap();
    let it = item(&k.s, k.a);
    assert!(it.warp.is_empty() && it.pitch.values_in(3.0, 4.0).shift == 0.0, "one undo step");

    // Past the C4: refused.
    let past = k.s.run("pitch.move_notes", json!({"item": id, "notes": a3, "later": 0.6}));
    assert!(past.unwrap_err().to_string().contains("beside"));

    // The G3 earlier: the A3 it touches gives way to its far end, which stays.
    let g3 = format!("{}", heard_at(1.5));
    k.s.run("pitch.move_notes", json!({"item": id, "notes": g3, "later": -0.1})).unwrap();
    let it = item(&k.s, k.a);
    assert!((source(&it, heard_at(1.0) - 0.1) - 1.0).abs() < 1e-9 && (source(&it, heard_at(1.752) - 0.1) - 1.752).abs() < 1e-9);
    assert!((source(&it, heard_at(2.0)) - 2.0).abs() < 1e-9, "the A3's far end stays");
    k.s.run("edit.undo", Value::Null).unwrap();

    // The two touching notes together: moved as one, the breath after them gives way.
    let both = format!("{},{}", heard_at(1.5), heard_at(1.9));
    k.s.run("pitch.move_notes", json!({"item": id, "notes": both, "later": 0.1})).unwrap();
    let it = item(&k.s, k.a);
    for s in [1.0, 1.752, 2.0] {
        assert!((source(&it, heard_at(s) + 0.1) - s).abs() < 1e-9, "{s}");
    }
    assert!((source(&it, heard_at(3.0)) - 3.0).abs() < 1e-9);
}

#[test]
fn correct_says_what_it_did_and_how_many_the_key_decided() {
    let mut k = two(false);
    phrase(&mut k);
    let id = id(&k);
    // In C major: G3 and C4 clear, the two A3s clear too.
    k.s.run("key.set", json!({"root": "C", "scale": "Major", "at_bar": 1})).unwrap();
    k.s.run("pitch.correct", json!({"item": id})).unwrap();
    assert_eq!(k.s.view_mut().note.take().as_deref(), Some("Corrected 4 notes at 100%: G3 A3 A3 C4"));
    k.s.run("pitch.as_sung", json!({"item": id})).unwrap();
    // The first note shifted 45 cents up, between G3 and G#3: the key sends it to G3.
    k.s.run("pitch.shift_notes", json!({"item": id, "notes": format!("{}", heard_at(1.5)), "by": 0.45})).unwrap();
    k.s.run("pitch.correct", json!({"item": id, "notes": format!("{}", heard_at(1.5)), "strength": 50.0})).unwrap();
    assert_eq!(k.s.view_mut().note.take().as_deref(), Some("Corrected 1 note at 50%: G3 · 1 by the key"));
}

#[test]
fn a_split_of_the_item_keeps_the_cuts_on_both_halves_and_glued_each_half_keeps_its_own() {
    let mut k = two(false);
    phrase(&mut k);
    let id = id(&k);
    k.s.run("pitch.split_note", json!({"item": id, "at": heard_at(3.5)})).unwrap();
    k.s.run("pitch.join_notes", json!({"item": id, "at": heard_at(1.5)})).unwrap();
    let whole = item(&k.s, k.a);
    k.s.view_mut().selection.items = [whole.id].into();
    // Between the A3 and the C4.
    k.s.run("item.split_at", json!({"seconds": heard_at(4.2)})).unwrap();
    let items = k.s.project().track(k.a).unwrap().lanes[0].items.clone();
    assert!(items.iter().all(|i| i.pitch == whole.pitch));
    // The first half's cut taken away; glued, each half's own are kept.
    let left = items[0].id.to_string();
    k.s.run("pitch.join_notes", json!({"item": left, "at": heard_at(3.2)})).unwrap();
    let right = items[1].id.to_string();
    k.s.run("pitch.split_note", json!({"item": right, "at": heard_at(5.0)})).unwrap();
    k.s.view_mut().selection.items = items.iter().map(|i| i.id).collect();
    k.s.run("item.glue", Value::Null).unwrap();
    let glued = k.s.project().track(k.a).unwrap().lanes[0].items.clone();
    assert_eq!(glued.len(), 1);
    assert_eq!(glued[0].pitch.joins, whole.pitch.joins);
    assert_eq!(glued[0].pitch.cuts, [5.0], "the left half's cut at 3.512 s went, the right half's is kept");
    let saved = Project::from_json(&k.s.project().to_json()).unwrap();
    assert_eq!(saved.track(k.a).unwrap().lanes[0].items[0].pitch, glued[0].pitch);
}
