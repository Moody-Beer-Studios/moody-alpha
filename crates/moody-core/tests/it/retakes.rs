//! A take matched to the level of what it replaced (R-11): once its file and theirs are
//! analysed, its gain moves so that it is heard as loud as what played over its stretch
//! before, or else as what plays right beside it, as an undo step of its own.

use crate::quantize::hits;
use crate::takes::{fixture, track};
use moody_analysis::Analysis;
use moody_core::{Recorded, Session, add_recordings};
use moody_model::*;
use std::sync::Arc;

const RATE: u32 = 48_000;

/// A sung line, more or less: a tone at `amp` that swells and falls back every half
/// second, so that it has no attack near a punch point, `secs` long.
fn line(secs: f64, amp: f32) -> Vec<f32> {
    let rate = RATE as f64;
    (0..(secs * rate) as usize)
        .map(|i| {
            let t = i as f64 / rate;
            let swell = 0.75 + 0.25 * (std::f64::consts::TAU * 2.0 * t).cos();
            amp * (swell * (std::f64::consts::TAU * 220.0 * t).sin()) as f32
        })
        .collect()
}

fn analysed(s: &mut Session, source: SourceId, audio: Vec<f32>) {
    s.set_analysis(source, Arc::new(Analysis::of(RATE, &[audio])));
}

/// The source of the fixture's first item, which plays from 0 to 10 s.
fn first(s: &Session, id: TrackId) -> SourceId {
    track(s, id).lanes[0].items[0].source().unwrap()
}

/// A recording on `track` from `from` to `until` of `audio`, its file starting a second
/// early; analysed only when `analyse`.
fn record(s: &mut Session, track: TrackId, from: f64, until: f64, audio: Vec<f32>, analyse: bool) -> (ItemId, SourceId) {
    let id = SourceId::new();
    let source = Source { id, path: "take.wav".into(), hash: "take".into(), rate: RATE, channels: 1, frames: audio.len() as u64 };
    let item = add_recordings(s, vec![Recorded { track, source, file_start: from - 1.0, from, until }]).unwrap()[0];
    if analyse {
        analysed(s, id, audio);
    }
    (item, id)
}

fn gain(s: &Session, id: ItemId) -> f64 {
    s.project().item(id).unwrap().item.gain_db
}

#[test]
fn a_quieter_retake_is_raised_to_the_level_of_what_it_replaced_as_a_step_of_its_own() {
    let (mut s, id) = fixture();
    let old = first(&s, id);
    analysed(&mut s, old, line(10.0, 0.5));
    // Sung 6 dB further from the microphone.
    let (take, _) = record(&mut s, id, 3.0, 5.0, line(4.0, 0.25), true);
    assert!((gain(&s, take) - 6.02).abs() < 0.1, "{}", gain(&s, take));
    let heard = |s: &Session, id: ItemId| {
        let item = &s.project().item(id).unwrap().item;
        s.loudness(item).unwrap() + item.gain_db
    };
    let before = track(&s, id).items().find(|i| !i.mute && i.end() <= 3.0 + 1e-9).unwrap().id;
    assert!((heard(&s, take) - heard(&s, before)).abs() < 0.3, "as loud as the piece before it");
    assert_eq!(s.undo_title(), Some("Match take's level"));
    s.undo();
    assert_eq!(gain(&s, take), 0.0);
    assert_eq!(s.undo_title(), Some("Record"), "no attack near the punch points, so nothing was fitted");
}

#[test]
fn a_louder_retake_is_lowered_and_one_near_enough_or_too_far_off_is_left() {
    for (amp, moved) in [(1.0, true), (0.52, false), (0.05, false)] {
        // 0.05 is 20 dB under, past the widest gap matched (`retakes::MOST`).
        let (mut s, id) = fixture();
        let old = first(&s, id);
        analysed(&mut s, old, line(10.0, 0.5));
        let (take, _) = record(&mut s, id, 3.0, 5.0, line(4.0, amp), true);
        let want = -20.0 * (amp as f64 / 0.5).log10();
        match moved {
            true => assert!((gain(&s, take) - want).abs() < 0.1, "{amp}: {}", gain(&s, take)),
            false => {
                assert_eq!(gain(&s, take), 0.0, "{amp}");
                assert_eq!(s.undo_title(), Some("Record"));
            }
        }
    }
}

#[test]
fn a_take_waits_for_what_it_replaced_to_be_analysed() {
    let (mut s, id) = fixture();
    let (take, _) = record(&mut s, id, 3.0, 5.0, line(4.0, 0.25), true);
    assert_eq!(gain(&s, take), 0.0, "the old take is not yet measured");
    let old = first(&s, id);
    analysed(&mut s, old, line(10.0, 0.5));
    assert!((gain(&s, take) - 6.02).abs() < 0.1, "{}", gain(&s, take));
}

#[test]
fn a_take_onto_nothing_is_matched_to_what_plays_right_beside_it() {
    let (mut s, id) = fixture();
    let old = first(&s, id);
    analysed(&mut s, old, line(10.0, 0.5));
    // Past the end of the item that is there, a little after it.
    let (take, _) = record(&mut s, id, 10.5, 12.0, line(3.0, 0.25), true);
    assert!((gain(&s, take) - 6.02).abs() < 0.1, "{}", gain(&s, take));
    // Too far from it: nothing to match.
    let (far, _) = record(&mut s, id, 14.0, 15.0, line(3.0, 0.25), true);
    assert_eq!(gain(&s, far), 0.0);
}

#[test]
fn a_take_whose_gain_was_set_before_it_was_measured_is_left_as_set() {
    let (mut s, id) = fixture();
    let (take, source) = record(&mut s, id, 3.0, 5.0, line(4.0, 0.25), false);
    let set = Item { gain_db: -3.0, ..s.project().item(take).unwrap().item.clone() };
    s.edit("Set gain", |t| t.apply(Op::SetItem(set))).unwrap();
    let old = first(&s, id);
    analysed(&mut s, old, line(10.0, 0.5));
    analysed(&mut s, source, line(4.0, 0.25));
    assert_eq!(gain(&s, take), -3.0);
    assert_eq!(s.undo_title(), Some("Set gain"));
}

#[test]
fn a_take_is_fitted_to_its_attacks_first_and_matched_after_each_undone_alone() {
    let (mut s, id) = fixture();
    let old = first(&s, id);
    let beats: Vec<f64> = (0..20).map(|n| n as f64 * 0.5).collect();
    analysed(&mut s, old, hits(10.0, &beats));
    // Played 30 ms early, and softer: the file starts at 2 s.
    let early: Vec<f64> = [3.0, 3.5, 4.0, 4.5].iter().map(|t| t - 0.03 - 2.0).collect();
    let soft: Vec<f32> = hits(4.0, &early).iter().map(|x| x * 0.5).collect();
    let (take, _) = record(&mut s, id, 3.0, 5.0, soft, true);
    let got = s.project().item(take).unwrap().item.clone();
    assert!(got.start < 3.0 && got.gain_db > 4.0, "{} {}", got.start, got.gain_db);
    assert_eq!(s.undo_titles()[..3], ["Match take's level", "Fit take to its attacks", "Record"]);
    s.undo();
    let back = s.project().item(take).unwrap().item.clone();
    assert_eq!((back.start, back.gain_db), (got.start, 0.0), "still fitted");
}
