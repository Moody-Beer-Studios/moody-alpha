//! A take fitted to its attacks (R-10): once its file is analysed, each seam moves to just
//! before the attack nearest the punch point, on either side of it, as an undo step of its
//! own; the punch-in stays the take's anchor, which trims and splits keep in place.

use crate::quantize::hits;
use crate::takes::{fixture, shape, track};
use moody_analysis::Analysis;
use moody_core::attacks::{BEFORE_ATTACK, reach};
use moody_core::{Recorded, Session, add_recordings};
use moody_model::*;
use std::sync::Arc;

const RATE: u32 = 48_000;

/// A recording on `track` from `from` to `until`, its file starting a second early and
/// holding hits at `at` (seconds on the timeline); analysed only when `analysed`.
fn record(s: &mut Session, track: TrackId, from: f64, until: f64, at: &[f64], analysed: bool) -> (ItemId, SourceId) {
    let file_start = from - 1.0;
    let audio = hits(until - from + 2.0, &at.iter().map(|t| t - file_start).collect::<Vec<_>>());
    let id = SourceId::new();
    let source = Source { id, path: "take.wav".into(), hash: "take".into(), rate: RATE, channels: 1, frames: audio.len() as u64 };
    let take = Recorded { track, source, file_start, from, until };
    let item = add_recordings(s, vec![take]).unwrap()[0];
    if analysed {
        s.set_analysis(id, Arc::new(Analysis::of(RATE, &[audio])));
    }
    (item, id)
}

fn item(s: &Session, id: ItemId) -> Item {
    s.project().item(id).unwrap().item.clone()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.001
}

#[test]
fn an_early_attack_at_the_punch_in_is_kept_whole_and_the_punch_in_stays_the_grid_point() {
    let (mut s, id) = fixture();
    // At 120 bpm: the note at the punch-in 30 ms early, the one at the punch-out on time.
    let (take, _) = record(&mut s, id, 3.0, 5.0, &[2.97, 3.5, 4.0, 4.5, 5.0], true);
    let got = item(&s, take);
    assert!(near(got.start, 2.97 - BEFORE_ATTACK), "{}", got.start);
    assert!(near(got.end(), 5.0 - BEFORE_ATTACK), "{}", got.end());
    assert!(near(got.grid_point(), 3.0), "the punch-in is its anchor: {:?}", got.anchor);
    // The take still meets what played before and after: the seams moved, nothing overlaps.
    let lane = &shape(&s, id)[0];
    assert!(near(lane[0].1, got.start) && near(lane[2].0, got.end()), "{lane:?}");
    assert_eq!(s.undo_title(), Some("Fit take to its attacks"));
    // Undone, the punch points are back, with no anchor.
    s.undo();
    let back = item(&s, take);
    assert_eq!((back.start, back.end(), back.anchor), (3.0, 5.0, None));
    assert_eq!(s.undo_title(), Some("Record"));
}

#[test]
fn a_late_attack_moves_the_seam_later_so_what_played_before_fills_the_dip() {
    let (mut s, id) = fixture();
    let (take, _) = record(&mut s, id, 3.0, 5.0, &[3.04, 3.5], true);
    let got = item(&s, take);
    assert!(near(got.start, 3.04 - BEFORE_ATTACK), "{}", got.start);
    assert_eq!(got.end(), 5.0, "no attack near the punch-out");
    assert!(near(track(&s, id).lanes[0].items[0].end(), got.start), "the item before plays up to the attack");
}

#[test]
fn an_attack_beyond_reach_or_none_leaves_the_take_and_the_history_alone() {
    let (mut s, id) = fixture();
    assert!((reach(&s.project().props.tempo, 3.0) - 0.0625).abs() < 1e-9, "half a sixteenth at 120 bpm");
    // 125 ms early is the sixteenth before, not the note at the punch-in.
    let (take, _) = record(&mut s, id, 3.0, 5.0, &[2.875, 3.125], true);
    let got = item(&s, take);
    assert_eq!((got.start, got.end(), got.anchor), (3.0, 5.0, None));
    assert_eq!(s.undo_title(), Some("Record"));
}

#[test]
fn the_seam_goes_before_the_earlier_attack_of_either_side() {
    let (mut s, id) = fixture();
    // What plays before the punch has a note 20 ms early; the take's is 10 ms late.
    let source = track(&s, id).lanes[0].items[0].source().unwrap();
    s.set_analysis(source, Arc::new(Analysis::of(RATE, &[hits(10.0, &[2.98])])));
    let (take, _) = record(&mut s, id, 3.0, 5.0, &[3.01], true);
    assert!(near(item(&s, take).start, 2.98 - BEFORE_ATTACK), "{}", item(&s, take).start);
}

#[test]
fn a_take_is_fitted_when_its_analysis_comes_in_unless_it_was_changed_since() {
    let (mut s, id) = fixture();
    let (take, source) = record(&mut s, id, 3.0, 5.0, &[2.97], false);
    assert_eq!(item(&s, take).start, 3.0, "not yet analysed");
    let audio = hits(4.0, &[0.97]);
    s.set_analysis(source, Arc::new(Analysis::of(RATE, std::slice::from_ref(&audio))));
    assert!(near(item(&s, take).start, 2.97 - BEFORE_ATTACK));

    // Moved before its analysis came: left as the player put it.
    let (mut s, id) = fixture();
    let (take, source) = record(&mut s, id, 3.0, 5.0, &[2.97], false);
    let moved = Item { start: 3.5, ..item(&s, take) };
    s.edit("Move", |t| t.apply(Op::SetItem(moved))).unwrap();
    s.set_analysis(source, Arc::new(Analysis::of(RATE, &[audio])));
    assert_eq!(item(&s, take).start, 3.5);
    assert_eq!(s.undo_title(), Some("Move"));
    let _ = id;
}

#[test]
fn a_recording_from_the_playhead_onto_nothing_reaches_back_into_its_pre_roll() {
    let mut s = Session::new(Project::new());
    let t = Track::new("Guitar");
    let id = t.id;
    s.edit("Set up", |tx| tx.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 0 }, track: t })).unwrap();
    let (take, _) = record(&mut s, id, 2.0, 4.0, &[1.98, 3.0, 3.5], true);
    let got = item(&s, take);
    assert!(near(got.start, 1.98 - BEFORE_ATTACK), "{}", got.start);
    assert!(near(got.grid_point(), 2.0));
}

#[test]
fn an_anchor_stays_where_it_is_on_the_timeline_when_the_item_is_trimmed_or_split() {
    let item = Item { anchor: Some(0.02), ..Item::new(SourceId::new(), 2.98, 2.0, 0.98) };
    let trimmed = item.trimmed(10.0, 2.9, item.end());
    assert!((trimmed.grid_point() - 3.0).abs() < 1e-9, "{:?}", trimmed.anchor);
    let (left, right) = item.split_at(4.0);
    assert!((left.grid_point() - 3.0).abs() < 1e-9 && (right.grid_point() - 3.0).abs() < 1e-9);
    // Without one, the start is where it meets the grid.
    assert_eq!(Item::new(SourceId::new(), 1.5, 1.0, 0.0).grid_point(), 1.5);
}
