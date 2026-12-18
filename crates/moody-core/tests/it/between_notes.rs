//! Splits that land between notes (D-17): a cut near where a note begins goes just before
//! its attack, the later piece keeping the point asked for as its anchor; an exact split
//! cuts where it is told to.

use crate::quantize::hits;
use moody_analysis::Analysis;
use moody_core::Session;
use moody_core::attacks::BEFORE_ATTACK;
use moody_model::*;
use serde_json::json;
use std::sync::Arc;

const RATE: u32 = 48_000;

/// A guitar track at 120 bpm with an item from 0 to 10 s, its file holding hits at `at`,
/// analysed. The session and the item.
fn guitar(at: &[f64]) -> (Session, ItemId) {
    let mut s = Session::new(Project::new());
    let audio = hits(10.0, at);
    let source = Source { id: SourceId::new(), path: "g.wav".into(), hash: "g".into(), rate: RATE, channels: 1, frames: 480_000 };
    let track = Track::new("Guitar");
    let item = Item::new(source.id, 0.0, 10.0, 0.0);
    let (lane, id, src) = (track.lanes[0].id, item.id, source.id);
    s.edit("Set up", |t| {
        t.apply(Op::AddSource(source))?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 0 }, track })?;
        t.apply(Op::InsertItem { lane, item })
    })
    .unwrap();
    s.set_analysis(src, Arc::new(Analysis::of(RATE, &[audio])));
    (s, id)
}

fn pieces(s: &Session) -> Vec<Item> {
    let mut items: Vec<Item> = s.project().tracks_flat()[0].0.items().cloned().collect();
    items.sort_by(|a, b| a.start.total_cmp(&b.start));
    items
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.001
}

#[test]
fn a_split_on_the_beat_before_an_early_note_cuts_just_before_its_attack() {
    let (mut s, _) = guitar(&[1.0, 2.97, 3.5]);
    s.run("cursor.set", json!({ "seconds": 3.0 })).unwrap();
    s.run("item.split_at_cursor", json!({})).unwrap();
    let got = pieces(&s);
    assert_eq!(got.len(), 2);
    assert!(near(got[0].end(), 2.97 - BEFORE_ATTACK) && near(got[1].start, got[0].end()), "{got:?}");
    // The later piece meets the grid where the cut was asked for: a snapped move keeps it in time.
    assert!(near(got[1].grid_point(), 3.0), "{:?}", got[1].anchor);
    assert_eq!(got[0].anchor, None);
    assert_eq!(s.undo_title(), Some("Split items at cursor"));
}

#[test]
fn a_split_before_a_late_note_moves_later_so_the_gap_stays_with_what_came_before() {
    let (mut s, id) = guitar(&[3.04]);
    s.view_mut().selection.items = [id].into();
    s.run("item.split_at", json!({ "seconds": 3.0 })).unwrap();
    let got = pieces(&s);
    assert!(near(got[1].start, 3.04 - BEFORE_ATTACK), "{got:?}");
    assert!(near(got[1].grid_point(), 3.0), "an anchor before its start: {:?}", got[1].anchor);
}

#[test]
fn an_exact_split_or_one_with_no_note_near_cuts_where_it_is_told() {
    let (mut s, _) = guitar(&[2.97]);
    s.run("cursor.set", json!({ "seconds": 3.0 })).unwrap();
    s.run("item.split_at_cursor", json!({ "exact": true })).unwrap();
    let got = pieces(&s);
    assert_eq!((got[0].end(), got[1].start, got[1].anchor), (3.0, 3.0, None));

    // The nearest note is a sixteenth away: it belongs to another beat.
    let (mut s, _) = guitar(&[2.875, 3.125]);
    s.run("cursor.set", json!({ "seconds": 3.0 })).unwrap();
    s.run("item.split_at_cursor", json!({})).unwrap();
    let got = pieces(&s);
    assert_eq!((got[1].start, got[1].anchor), (3.0, None));
}

#[test]
fn a_split_at_the_range_lands_each_end_between_notes() {
    let (mut s, _) = guitar(&[1.98, 2.5, 4.03]);
    s.run("range.set", json!({ "start": 2.0, "end": 4.0 })).unwrap();
    s.run("item.split_at_range", json!({})).unwrap();
    let got = pieces(&s);
    assert_eq!(got.len(), 3);
    assert!(near(got[1].start, 1.98 - BEFORE_ATTACK) && near(got[1].end(), 4.03 - BEFORE_ATTACK), "{got:?}");
    assert!(near(got[1].grid_point(), 2.0) && near(got[2].grid_point(), 4.0));
}
