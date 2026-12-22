//! Warp markers and stretch as actions (D-10): a marker added changes nothing heard until
//! it moves; moved, the audio under it goes along and its neighbours (or the item's edges)
//! stay; removed, or cleared, the item plays as it did; stretched whole by an edge or to a
//! ratio, the same stretch of source is heard over the new length. One undo step each,
//! and in an edit group every counterpart gets the same map.

use moody_core::Session;
use moody_model::*;
use serde_json::{Value, json};

pub(crate) struct Two {
    pub s: Session,
    pub a: TrackId,
    pub b: TrackId,
}

/// Tracks A and B, each with an item from 1 to 9 s of its own 20 s file from 0.5 s;
/// grouped when `group`.
pub(crate) fn two(group: bool) -> Two {
    let mut s = Session::new(Project::new());
    let root = Parent::Root;
    let (a, b) = (Track::new("A"), Track::new("B"));
    let ids = (a.id, b.id);
    let lanes = [a.lanes[0].id, b.lanes[0].id];
    s.edit("Set up", |t| {
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track: a })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 1 }, track: b })?;
        for (n, lane) in lanes.into_iter().enumerate() {
            let id = SourceId::new();
            let path = format!("audio/{n}.wav");
            t.apply(Op::AddSource(Source { id, path, hash: n.to_string(), rate: 48_000, channels: 1, frames: 960_000 }))?;
            t.apply(Op::InsertItem { lane, item: Item::new(id, 1.0, 8.0, 0.5) })?;
        }
        Ok(())
    })
    .unwrap();
    if group {
        s.view_mut().selection.tracks = [ids.0, ids.1].into();
        s.run("group.toggle", Value::Null).unwrap();
    }
    Two { s, a: ids.0, b: ids.1 }
}

pub(crate) fn item(s: &Session, track: TrackId) -> Item {
    s.project().track(track).unwrap().lanes[0].items[0].clone()
}

fn heard(i: &Item, t: f64) -> f64 {
    i.source_at(t).unwrap()
}

#[test]
fn a_marker_added_changes_nothing_until_it_moves_and_then_takes_its_audio_along() {
    let mut k = two(false);
    let id = item(&k.s, k.a).id.to_string();
    k.s.run("item.add_warp_marker", json!({"item": id, "at": 4.0})).unwrap();
    let it = item(&k.s, k.a);
    // Pinned at the edges, and the marker where the audio is.
    assert_eq!(it.warp.markers().len(), 3);
    for t in [1.0, 2.5, 4.0, 7.0, 9.0] {
        assert!((heard(&it, t) - (t - 0.5)).abs() < 1e-12);
    }
    assert_eq!(moody_core::warp::markers(&it).len(), 1);
    // Moved later: what was heard at 4 s is heard at 4.5 s; the edges stay.
    k.s.run("item.move_warp_marker", json!({"item": id, "from": 4.0, "to": 4.5})).unwrap();
    let it = item(&k.s, k.a);
    assert!((heard(&it, 4.5) - 3.5).abs() < 1e-12);
    assert!((heard(&it, 1.0) - 0.5).abs() < 1e-12 && (heard(&it, 9.0) - 8.5).abs() < 1e-12);
    assert_eq!(it.time_of_source(3.5), Some(4.5));
    // One undo step back to the marker where it was.
    k.s.run("edit.undo", Value::Null).unwrap();
    assert!((heard(&item(&k.s, k.a), 4.0) - 3.5).abs() < 1e-12);
    k.s.run("edit.redo", Value::Null).unwrap();
    // Removed, the item plays as it did: the map goes with it.
    k.s.run("item.remove_warp_marker", json!({"item": id, "at": 4.5})).unwrap();
    assert!(item(&k.s, k.a).warp.is_empty());
}

#[test]
fn a_marker_cannot_be_moved_past_what_the_stretch_allows_nor_put_on_an_edge() {
    let mut k = two(false);
    let id = item(&k.s, k.a).id.to_string();
    assert!(k.s.run("item.add_warp_marker", json!({"item": id, "at": 1.0})).is_err());
    k.s.run("item.add_warp_marker", json!({"item": id, "at": 2.0})).unwrap();
    // Dragged far left: the piece before it would play faster than four times; held there.
    k.s.run("item.move_warp_marker", json!({"item": id, "from": 2.0, "to": 0.0})).unwrap();
    let it = item(&k.s, k.a);
    assert!(it.warp.is_valid());
    let m = moody_core::warp::markers(&it)[0];
    assert!((m.0 - 1.25).abs() < 1e-9, "{}", m.0);
}

#[test]
fn stretched_by_an_edge_or_to_a_ratio_the_same_audio_is_heard_over_the_new_length() {
    let mut k = two(false);
    let id = item(&k.s, k.a).id.to_string();
    k.s.run("item.stretch_to", json!({"item": id, "start": 1.0, "end": 13.0})).unwrap();
    let it = item(&k.s, k.a);
    assert_eq!((it.start, it.len), (1.0, 12.0));
    assert!((heard(&it, 13.0) - 8.5).abs() < 1e-9 && (heard(&it, 7.0) - 4.5).abs() < 1e-9);
    assert!((moody_core::warp::stretch_of(&it) - 1.5).abs() < 1e-12);
    // By the left edge: the end stays.
    k.s.run("item.stretch_to", json!({"item": id, "start": 5.0, "end": 13.0})).unwrap();
    let it = item(&k.s, k.a);
    assert!((heard(&it, 5.0) - 0.5).abs() < 1e-9 && (heard(&it, 13.0) - 8.5).abs() < 1e-9);
    // To a ratio, from the start; at 1 the map goes.
    k.s.view_mut().selection.items = [it.id].into();
    k.s.run("item.set_stretch", json!({"ratio": 0.5})).unwrap();
    assert!((item(&k.s, k.a).len - 4.0).abs() < 1e-9);
    k.s.run("item.set_stretch", json!({"ratio": 1.0})).unwrap();
    let it = item(&k.s, k.a);
    assert!(it.warp.is_empty() && (it.len - 8.0).abs() < 1e-9);
    assert!(k.s.run("item.set_stretch", json!({"ratio": 9.0})).is_err());
}

#[test]
fn clearing_the_warp_keeps_the_start_where_it_was() {
    let mut k = two(false);
    let id = item(&k.s, k.a).id.to_string();
    k.s.run("item.stretch_to", json!({"item": id, "start": 1.0, "end": 5.0})).unwrap();
    k.s.view_mut().selection.items = [item(&k.s, k.a).id].into();
    k.s.run("item.clear_warp", Value::Null).unwrap();
    let it = item(&k.s, k.a);
    assert!(it.warp.is_empty());
    assert_eq!((it.start, it.len, it.offset()), (1.0, 4.0, Some(0.5)));
}

#[test]
fn every_counterpart_in_an_edit_group_gets_the_same_map() {
    let mut k = two(true);
    let id = item(&k.s, k.a).id.to_string();
    k.s.run("item.add_warp_marker", json!({"item": id, "at": 3.0})).unwrap();
    k.s.run("item.move_warp_marker", json!({"item": id, "from": 3.0, "to": 3.25})).unwrap();
    k.s.run("item.stretch_to", json!({"item": id, "start": 1.0, "end": 10.0})).unwrap();
    let (a, b) = (item(&k.s, k.a), item(&k.s, k.b));
    assert!(!a.warp.is_empty());
    assert_eq!(a.warp, b.warp);
    assert_eq!((a.start, a.len), (b.start, b.len));
    // Suspended, one track alone; then a group edit that would keep them apart is refused.
    k.s.run("group.toggle_suspended", Value::Null).unwrap();
    let bid = b.id.to_string();
    k.s.run("item.add_warp_marker", json!({"item": bid, "at": 6.0})).unwrap();
    k.s.run("item.move_warp_marker", json!({"item": bid, "from": 6.0, "to": 6.1})).unwrap();
    k.s.run("group.toggle_suspended", Value::Null).unwrap();
    assert_ne!(item(&k.s, k.a).warp, item(&k.s, k.b).warp);
}

#[test]
fn what_an_item_is_stretched_as_is_one_undo_step_kept_by_a_split_and_shared_by_its_edit_group() {
    let mut k = two(true);
    let id = item(&k.s, k.a).id;
    k.s.view_mut().selection.items = [id].into();
    assert!(!k.s.enabled("item.stretch_as_general"), "it is so already");
    k.s.run("item.stretch_as_voice", Value::Null).unwrap();
    assert!(k.s.enabled("item.stretch_as_general") && !k.s.enabled("item.stretch_as_voice"));
    for track in [k.a, k.b] {
        assert_eq!(item(&k.s, track).stretch_mode, StretchMode::Voice);
        let (left, right) = item(&k.s, track).split_at(4.0);
        assert_eq!((left.stretch_mode, right.stretch_mode), (StretchMode::Voice, StretchMode::Voice));
    }
    k.s.run("item.stretch_as_chords", Value::Null).unwrap();
    // Kept in the file, where one that is not set says nothing.
    let text = serde_json::to_string(&item(&k.s, k.a)).unwrap();
    assert!(text.contains(r#""stretch_mode":"chords""#), "{text}");
    assert_eq!(serde_json::from_str::<Item>(&text).unwrap(), item(&k.s, k.a));
    assert!(k.s.undo() && k.s.undo());
    for track in [k.a, k.b] {
        assert!(!serde_json::to_string(&item(&k.s, track)).unwrap().contains("stretch_mode"));
    }
}

#[test]
fn an_item_is_transposed_by_semitones_and_cents_with_its_length_kept_and_one_undo_each() {
    let mut k = two(false);
    let before = item(&k.s, k.a);
    k.s.view_mut().selection.items = [before.id].into();
    k.s.run("item.adjust_pitch", json!({"semitones": 1})).unwrap();
    k.s.run("item.adjust_pitch", json!({"semitones": 0.01})).unwrap();
    k.s.run("item.adjust_pitch", json!({"semitones": 0.01})).unwrap();
    let it = item(&k.s, k.a);
    assert_eq!(it.transpose, 1.02);
    assert_eq!((it.start, it.len, &it.warp), (before.start, before.len, &before.warp), "its length and map are kept");
    // Cents up and down come back to where they began.
    for _ in 0..2 {
        k.s.run("item.adjust_pitch", json!({"semitones": -0.01})).unwrap();
    }
    assert_eq!(item(&k.s, k.a).transpose, 1.0);
    k.s.run("item.set_pitch", json!({"semitones": 0})).unwrap();
    assert_eq!(item(&k.s, k.a), before, "0 is as recorded");
    assert!(k.s.undo());
    assert_eq!(item(&k.s, k.a).transpose, 1.0);
    assert!(k.s.run("item.set_pitch", json!({"semitones": 25})).is_err(), "two octaves either way at most");
}

#[test]
fn a_varispeed_item_transposed_keeps_the_pitch_its_speed_gave_it_and_tape_speed_clears_a_transpose() {
    let mut k = two(false);
    let id = item(&k.s, k.a).id;
    k.s.view_mut().selection.items = [id].into();
    // Two semitones faster as tape: shorter, and higher by two.
    k.s.run("item.adjust_rate", json!({"semitones": 2})).unwrap();
    let sped = item(&k.s, k.a);
    assert!(sped.varispeed);
    k.s.run("item.adjust_pitch", json!({"semitones": 1})).unwrap();
    let it = item(&k.s, k.a);
    assert!(!it.varispeed, "its pitch is kept from now on");
    assert_eq!(it.transpose, 3.0, "two from its speed and one more");
    assert_eq!((it.len, &it.warp), (sped.len, &sped.warp));
    // Tape speed again: the pitch follows the speed, and the transpose goes.
    k.s.run("item.toggle_varispeed", Value::Null).unwrap();
    let it = item(&k.s, k.a);
    assert!(it.varispeed && it.transpose == 0.0);
    k.s.run("item.set_pitch", json!({"semitones": -3})).unwrap();
    k.s.run("item.adjust_rate", json!({"semitones": 1})).unwrap();
    assert_eq!(item(&k.s, k.a).transpose, 0.0);
}
