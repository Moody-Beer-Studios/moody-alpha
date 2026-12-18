//! Takes as lanes in the core (R-5, C-1 to C-8): a recording lands on a free lane and cuts
//! and mutes what played, a choice is made with a swipe or a click, a cut is moved and
//! crossfaded, a move or an unmute over something that plays lands, and every one of them
//! is one undo step of primitive edits.

use moody_core::{Recorded, Session, add_recordings};
use moody_model::*;
use serde_json::{Value, json};

/// A session with one track holding an item from 0 to 10 s of a 20 s source.
pub(crate) fn fixture() -> (Session, TrackId) {
    let mut s = Session::new(Project::new());
    let root = Parent::Root;
    let source =
        Source { id: SourceId::new(), path: "a.wav".into(), hash: "a".into(), rate: 48_000, channels: 1, frames: 960_000 };
    let track = Track::new("Vocal");
    let (id, lane) = (track.id, track.lanes[0].id);
    let item = Item::new(source.id, 0.0, 10.0, 0.0);
    s.edit("Set up", |t| {
        t.apply(Op::AddSource(source))?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track })?;
        t.apply(Op::InsertItem { lane, item })
    })
    .unwrap();
    s.take_changes();
    (s, id)
}

/// A recording on `track` of what was played from `from` to `until`, with a second of
/// pre-roll in its file and what is left of 20 s after it.
pub(crate) fn record(s: &mut Session, track: TrackId, from: f64, until: f64) -> ItemId {
    let source =
        Source { id: SourceId::new(), path: "b.wav".into(), hash: "b".into(), rate: 48_000, channels: 1, frames: 960_000 };
    add_recordings(s, vec![Recorded { track, source, file_start: from - 1.0, from, until }]).unwrap()[0]
}

/// The fixture with a recording from 3 to 5 s over its item: the item is cut there and
/// the piece under the recording muted. The pieces of the item and the recording.
pub(crate) fn punched() -> (Session, TrackId, [ItemId; 3], ItemId) {
    let (mut s, id) = fixture();
    let take = record(&mut s, id, 3.0, 5.0);
    let pieces: Vec<ItemId> = track(&s, id).lanes[0].items.iter().map(|i| i.id).collect();
    (s, id, [pieces[0], pieces[1], pieces[2]], take)
}

pub(crate) fn track(s: &Session, id: TrackId) -> &Track {
    s.project().track(id).unwrap()
}

/// Each lane's items as (start, end, plays), to the microsecond.
pub(crate) fn shape(s: &Session, id: TrackId) -> Vec<Vec<(f64, f64, bool)>> {
    let us = |t: f64| (t * 1e6).round() / 1e6;
    track(s, id).lanes.iter().map(|l| l.items.iter().map(|i| (us(i.start), us(i.end()), !i.mute)).collect()).collect()
}

/// What the track plays as (start, end, the lane's place).
pub(crate) fn heard(s: &Session, id: TrackId) -> Vec<(f64, f64, usize)> {
    let t = track(s, id);
    let place = |lane: LaneId| t.lanes.iter().position(|l| l.id == lane).unwrap();
    t.played(None).iter().map(|p| (p.item.start, p.item.end(), place(p.lane))).collect()
}

pub(crate) fn lane(s: &Session, id: TrackId, n: usize) -> String {
    track(s, id).lanes[n].id.to_string()
}

/// Runs `action`, which is one undo step: undo brings the document back exactly, redo
/// makes it what the action made it, and the edits the journal gets replay to the same.
pub(crate) fn step(s: &mut Session, action: &str, args: Value) {
    let before = s.project().clone();
    s.take_changes();
    s.run(action, args).unwrap_or_else(|e| panic!("{action}: {e}"));
    let after = s.project().clone();
    assert_ne!(after, before, "{action} changed something");
    let mut replayed = before.clone();
    for op in s.take_changes().into_iter().flat_map(|c| c.ops) {
        op.apply(&mut replayed).unwrap();
    }
    assert_eq!(replayed, after, "{action} is all in its edits");
    assert!(s.undo(), "{action} is an undo step");
    assert_eq!(*s.project(), before, "{action} is one undo step");
    assert!(s.redo());
    assert_eq!(*s.project(), after);
    s.take_changes();
}

pub(crate) fn refused(s: &mut Session, action: &str, args: Value) -> String {
    let before = s.project().clone();
    let e = s.run(action, args).unwrap_err().to_string();
    assert_eq!(*s.project(), before, "{action} changed nothing");
    e
}

#[test]
fn a_recording_over_an_item_lands_on_a_free_lane_and_cuts_and_mutes_what_played() {
    let (mut s, id) = fixture();
    let before = s.project().clone();
    let whole = track(&s, id).lanes[0].items[0].clone();
    let take = record(&mut s, id, 3.0, 5.0);
    assert_eq!(s.undo_title(), Some("Record"));
    assert_eq!(shape(&s, id), [vec![(0.0, 3.0, true), (3.0, 5.0, false), (5.0, 10.0, true)], vec![(3.0, 5.0, true)]]);
    assert_eq!(track(&s, id).lanes.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["Take 1", "Take 2"]);
    assert_eq!(track(&s, id).lanes[1].items[0].id, take);
    assert_eq!(heard(&s, id), [(0.0, 3.0, 0), (3.0, 5.0, 1), (5.0, 10.0, 0)]);
    assert!(s.view().takes_shown.contains(&id), "a recording shows the lanes when it adds a second one");
    assert_eq!(s.view().selection.items, [take].into());
    // No audio is lost: every piece trims back out over what was recorded (R-5).
    for piece in &track(&s, id).lanes[0].items {
        let out = piece.trimmed(20.0, 0.0, 10.0);
        assert_eq!((out.start, out.len, out.offset(), out.source()), (0.0, 10.0, whole.offset(), whole.source()));
    }
    // A second take over part of the first: the newest is what plays there.
    record(&mut s, id, 4.0, 6.0);
    assert_eq!(heard(&s, id), [(0.0, 3.0, 0), (3.0, 4.0, 1), (4.0, 6.0, 2), (6.0, 10.0, 0)]);
    assert_eq!(shape(&s, id)[1], [(3.0, 4.0, true), (4.0, 5.0, false)]);
    // The cut at 5 s says nothing any more, with a muted piece on both sides of it: it healed.
    assert_eq!(shape(&s, id)[0][1..], [(3.0, 6.0, false), (6.0, 10.0, true)]);
    // Each recording is one undo step.
    assert!(s.undo() && s.undo());
    assert_eq!(*s.project(), before);
    assert!(s.redo() && s.redo());
    assert_eq!(track(&s, id).lanes.len(), 3);
}

#[test]
fn a_recording_that_overlaps_nothing_shares_the_lane_and_shows_no_lanes() {
    let (mut s, id) = fixture();
    record(&mut s, id, 12.0, 14.0);
    assert_eq!(shape(&s, id), [vec![(0.0, 10.0, true), (12.0, 14.0, true)]]);
    assert!(!s.view().takes_shown.contains(&id));
    // On a track with lanes it goes on the first that is free there.
    record(&mut s, id, 13.0, 15.0);
    record(&mut s, id, 16.0, 17.0);
    assert_eq!(shape(&s, id)[0].last(), Some(&(16.0, 17.0, true)));
    assert_eq!(shape(&s, id)[1], [(13.0, 15.0, true)]);
}

#[test]
fn a_swipe_makes_a_lane_play_over_the_stretch_and_back_leaves_the_lanes_as_they_were() {
    let (mut s, id, _, _) = punched();
    let before = shape(&s, id);
    // The item again over the recording and a little around it: its cuts say nothing now.
    let args = json!({ "lane": lane(&s, id, 0), "start": 2.0, "end": 6.0 });
    step(&mut s, "lanes.activate", args);
    assert_eq!(shape(&s, id), [vec![(0.0, 10.0, true)], vec![(3.0, 5.0, false)]], "the cuts healed (C-8)");
    assert_eq!(heard(&s, id), [(0.0, 10.0, 0)]);
    let args = json!({ "lane": lane(&s, id, 1), "start": 2.0, "end": 6.0 });
    step(&mut s, "lanes.activate", args);
    assert_eq!(shape(&s, id), before, "only where the lane has something: 3 to 5 s");
    // Half of the recording: every lane is cut at the stretch's ends, so that one click
    // switches the same stretch afterwards (C-2).
    let args = json!({ "lane": lane(&s, id, 0), "start": 3.0, "end": 4.0 });
    step(&mut s, "lanes.activate", args);
    assert_eq!(shape(&s, id)[0], [(0.0, 4.0, true), (4.0, 5.0, false), (5.0, 10.0, true)]);
    assert_eq!(shape(&s, id)[1], [(3.0, 4.0, false), (4.0, 5.0, true)]);
    let under = track(&s, id).lanes[1].items[0].id;
    step(&mut s, "lanes.choose", json!({ "item": under.to_string() }));
    assert_eq!(heard(&s, id), [(0.0, 3.0, 0), (3.0, 4.0, 1), (4.0, 5.0, 1), (5.0, 10.0, 0)]);
    // A swipe over nothing of the lane chooses nothing, and never makes silence.
    let was = s.project().clone();
    s.run("lanes.activate", json!({ "lane": lane(&s, id, 1), "start": 7.0, "end": 9.0 })).unwrap();
    assert_eq!(*s.project(), was);
    let args = json!({ "lane": lane(&s, id, 1), "start": 4.0, "end": 4.0 });
    assert!(refused(&mut s, "lanes.activate", args).contains("later"));
}

#[test]
fn a_click_plays_a_piece_over_its_own_length_and_on_one_that_plays_glues_it() {
    let (mut s, id, [_, under, _], take) = punched();
    step(&mut s, "lanes.choose", json!({ "item": under.to_string() }));
    assert_eq!(shape(&s, id), [vec![(0.0, 3.0, true), (3.0, 5.0, true), (5.0, 10.0, true)], vec![(3.0, 5.0, false)]]);
    assert_eq!(heard(&s, id).iter().map(|h| h.2).collect::<Vec<_>>(), [0, 0, 0], "nothing on its own lane was cut");
    // It plays already: it is glued to the pieces beside it that play and carry on.
    step(&mut s, "lanes.choose", json!({ "item": under.to_string() }));
    assert_eq!(shape(&s, id)[0], [(0.0, 10.0, true)]);
    step(&mut s, "lanes.choose", json!({ "item": take.to_string() }));
    assert_eq!(heard(&s, id), [(0.0, 3.0, 0), (3.0, 5.0, 1), (5.0, 10.0, 0)]);
}

#[test]
fn a_cut_moves_with_the_muted_pieces_cut_there_and_gets_a_crossfade_only_when_asked() {
    let (mut s, id, [first, under, last], take) = punched();
    assert_eq!(track(&s, id).cuts().iter().map(|c| (c.at, c.fade)).collect::<Vec<_>>(), [(3.0, 0.0), (5.0, 0.0)]);
    step(&mut s, "lanes.move_cut", json!({ "left": take.to_string(), "right": last.to_string(), "to": 5.5 }));
    assert_eq!(shape(&s, id), [vec![(0.0, 3.0, true), (3.0, 5.5, false), (5.5, 10.0, true)], vec![(3.0, 5.5, true)]]);
    let piece = |s: &Session, item: ItemId| s.project().item(item).unwrap().item.clone();
    assert_eq!(piece(&s, last).offset(), Some(5.5), "no audio moved (C-3)");
    assert_eq!(piece(&s, take).offset(), Some(1.0));
    // A crossfade is both pieces reaching half its length past the cut (C-4).
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
    step(&mut s, "lanes.set_cut_fade", json!({ "left": first.to_string(), "right": take.to_string(), "seconds": 0.2 }));
    assert!(near(piece(&s, first).end(), 3.1) && near(piece(&s, take).start, 2.9));
    let played = track(&s, id).played(None);
    assert!(near(played[0].item.fade_out.len, 0.2) && near(played[1].item.fade_in.len, 0.2));
    assert_eq!(played[0].item.fade_out.shape, FadeShape::EqualPower);
    step(&mut s, "lanes.set_cut_fade", json!({ "left": first.to_string(), "right": take.to_string(), "seconds": 0.0 }));
    assert!(near(piece(&s, first).end(), 3.0) && near(piece(&s, take).start, 3.0));
    // No further than the recording reaches: its file starts a second before it.
    s.run("lanes.move_cut", json!({ "left": first.to_string(), "right": take.to_string(), "to": 0.5 })).unwrap();
    assert_eq!((piece(&s, take).start, piece(&s, under).start, piece(&s, first).end()), (2.0, 2.0, 2.0));
    let args = json!({ "left": first.to_string(), "right": last.to_string(), "to": 4.0 });
    assert!(refused(&mut s, "lanes.move_cut", args).contains("do not meet"));
}

#[test]
fn clean_up_deletes_what_does_not_play_and_moves_what_plays_up() {
    let (mut s, id, _, _) = punched();
    let played = heard(&s, id).iter().map(|h| (h.0, h.1)).collect::<Vec<_>>();
    s.view_mut().selection.tracks = [id].into();
    step(&mut s, "lanes.clean_up", Value::Null);
    assert_eq!(shape(&s, id), [vec![(0.0, 3.0, true), (3.0, 5.0, true), (5.0, 10.0, true)]]);
    assert_eq!(heard(&s, id).iter().map(|h| (h.0, h.1)).collect::<Vec<_>>(), played);
    assert!(refused(&mut s, "lanes.clean_up", Value::Null).contains("nothing to clean up"));
}

#[test]
fn lanes_are_renamed_and_reordered_and_shown_and_heard_alone() {
    let (mut s, id, _, _) = punched();
    let second = lane(&s, id, 1);
    step(&mut s, "lane.rename", json!({ "lane": second, "name": " Best " }));
    assert_eq!(track(&s, id).lanes[1].name, "Best");
    assert!(refused(&mut s, "lane.rename", json!({ "lane": second, "name": "  " })).contains("needs a name"));
    // The order of the lanes means nothing for what is heard, the first one included.
    let played = heard(&s, id).iter().map(|h| (h.0, h.1)).collect::<Vec<_>>();
    step(&mut s, "lane.move", json!({ "lane": second, "by": -1.0 }));
    assert_eq!(track(&s, id).lanes[0].name, "Best");
    assert_eq!(heard(&s, id).iter().map(|h| (h.0, h.1)).collect::<Vec<_>>(), played);
    // Showing the lanes and hearing one alone are the window's, not undo steps.
    let title = s.undo_title().map(String::from);
    s.view_mut().selection.tracks = [id].into();
    s.run("lanes.toggle", Value::Null).unwrap();
    assert!(!s.view().takes_shown.contains(&id));
    s.run("lanes.toggle_all", Value::Null).unwrap();
    assert!(s.view().takes_shown.contains(&id));
    s.run("lane.audition", json!({ "lane": second })).unwrap();
    assert_eq!(s.view().audition.map(|l| l.to_string()), Some(second.clone()));
    s.run("lane.audition", json!({ "lane": second })).unwrap();
    assert_eq!(s.view().audition, None);
    assert_eq!(s.undo_title().map(String::from), title);
}

#[test]
fn an_item_moves_and_copies_among_the_lanes_and_a_lane_left_empty_goes() {
    let (mut s, id, [_, under, _], take) = punched();
    let played = heard(&s, id).iter().map(|h| (h.0, h.1)).collect::<Vec<_>>();
    // A muted piece to a lane of its own: nothing is heard differently.
    step(&mut s, "lane.move_item", json!({ "item": under.to_string(), "lane": "new" }));
    assert_eq!(shape(&s, id), [vec![(0.0, 3.0, true), (5.0, 10.0, true)], vec![(3.0, 5.0, true)], vec![(3.0, 5.0, false)]]);
    assert_eq!(heard(&s, id).iter().map(|h| (h.0, h.1)).collect::<Vec<_>>(), played);
    // The recording to the first lane, where there is room now: its lane is left empty and goes.
    let args = json!({ "item": take.to_string(), "lane": lane(&s, id, 0) });
    step(&mut s, "lane.move_item", args);
    assert_eq!(shape(&s, id), [vec![(0.0, 3.0, true), (3.0, 5.0, true), (5.0, 10.0, true)], vec![(3.0, 5.0, false)]]);
    // A copy that plays lands where it lies: what played there is cut and muted.
    step(&mut s, "lane.copy_item", json!({ "item": take.to_string(), "lane": "new", "seconds": 3.0 }));
    assert_eq!(shape(&s, id)[0], [(0.0, 3.0, true), (3.0, 5.0, true), (5.0, 6.0, true), (6.0, 8.0, false), (8.0, 10.0, true)]);
    assert_eq!(shape(&s, id)[2], [(6.0, 8.0, true)]);
    assert_eq!(s.view().selection.items.len(), 1, "the copy is selected alone");
    assert!(!s.view().selection.items.contains(&take));
}

/// The fixture with a second item from 12 to 14 s on the same lane, selected.
fn two_items() -> (Session, TrackId, ItemId) {
    let (mut s, id) = fixture();
    let second = record(&mut s, id, 12.0, 14.0);
    (s, id, second)
}

#[test]
fn an_item_moved_a_little_over_one_that_plays_crossfades_with_it() {
    let (mut s, id, second) = two_items();
    step(&mut s, "item.move_by", json!({ "seconds": -2.03 }));
    assert_eq!(shape(&s, id), [vec![(0.0, 10.0, true), (9.97, 11.97, true)]], "up to crossfade_max it is a crossfade");
    let first = &track(&s, id).lanes[0].items[0];
    let moved = s.project().item(second).unwrap().item;
    assert_eq!((first.fade_out.shape, moved.fade_in.shape), (FadeShape::EqualPower, FadeShape::EqualPower));
    let played = track(&s, id).played(None);
    assert!((played[0].item.fade_out.len - 0.03).abs() < 1e-9);
}

#[test]
fn an_item_moved_far_over_one_that_plays_lands_as_a_recording_does() {
    let (mut s, id, second) = two_items();
    step(&mut s, "item.move_by", json!({ "seconds": -4.0 }));
    // What it covers is cut and muted, not trimmed away, and it goes to a lane free there.
    assert_eq!(shape(&s, id), [vec![(0.0, 8.0, true), (8.0, 10.0, false)], vec![(8.0, 10.0, true)]]);
    assert_eq!(heard(&s, id), [(0.0, 8.0, 0), (8.0, 10.0, 1)]);
    assert_eq!(track(&s, id).lanes[1].items[0].id, second);
    assert!(s.view().takes_shown.contains(&id));
    // Into the middle: the item under it comes back after it.
    step(&mut s, "item.move_by", json!({ "seconds": -5.0 }));
    assert_eq!(heard(&s, id), [(0.0, 3.0, 0), (3.0, 5.0, 1), (5.0, 8.0, 0)]);
    assert_eq!(shape(&s, id)[0], [(0.0, 3.0, true), (3.0, 5.0, false), (5.0, 8.0, true), (8.0, 10.0, false)]);
    // Asked to leave overlaps alone, a move cuts nothing.
    let (mut s, id, _) = two_items();
    s.run("item.move_by", json!({ "seconds": -4.0, "crossfade_max": -1.0 })).unwrap();
    assert_eq!(shape(&s, id), [vec![(0.0, 10.0, true), (8.0, 10.0, true)]]);
}

#[test]
fn an_item_unmuted_over_one_that_plays_takes_its_place_and_a_muted_one_leaves_silence() {
    let (mut s, id, [_, under, _], take) = punched();
    s.view_mut().selection.items = [under].into();
    step(&mut s, "item.toggle_mute", Value::Null);
    assert_eq!(heard(&s, id), [(0.0, 3.0, 0), (3.0, 5.0, 0), (5.0, 10.0, 0)]);
    assert!(s.project().item(take).unwrap().item.mute, "what played there is muted");
    // Muting is the item's own: nothing comes up to fill the gap.
    step(&mut s, "item.toggle_mute", Value::Null);
    assert_eq!(heard(&s, id), [(0.0, 3.0, 0), (5.0, 10.0, 0)]);
    // Two that are unmuted together leave each other alone: what was selected plays.
    s.view_mut().selection.items = [under, take].into();
    step(&mut s, "item.toggle_mute", Value::Null);
    assert!(track(&s, id).items().all(|i| !i.mute));
}

#[test]
fn a_lane_that_loses_its_last_item_goes_and_comes_back_with_undo() {
    let (mut s, id, _, take) = punched();
    s.view_mut().selection.items = [take].into();
    step(&mut s, "item.delete", Value::Null);
    assert_eq!(track(&s, id).lanes.len(), 1);
    assert_eq!(heard(&s, id), [(0.0, 3.0, 0), (5.0, 10.0, 0)], "nothing fills where the take played");
    // The last lane of a track stays when it is emptied.
    s.run("select.all_items", Value::Null).unwrap();
    s.run("item.delete", Value::Null).unwrap();
    assert_eq!(shape(&s, id), [vec![]]);
    assert!(s.undo() && s.undo());
    assert_eq!(track(&s, id).lanes.len(), 2);
}

#[test]
fn a_split_with_nothing_selected_cuts_every_lane_and_a_duplicated_track_has_lanes_of_its_own() {
    let (mut s, id, _, _) = punched();
    s.run("select.none", Value::Null).unwrap();
    s.run("cursor.set", json!({ "seconds": 4.0 })).unwrap();
    step(&mut s, "item.split_at_cursor", Value::Null);
    assert_eq!(shape(&s, id)[0], [(0.0, 3.0, true), (3.0, 4.0, false), (4.0, 5.0, false), (5.0, 10.0, true)]);
    assert_eq!(shape(&s, id)[1], [(3.0, 4.0, true), (4.0, 5.0, true)]);
    s.view_mut().selection.tracks = [id].into();
    s.run("track.duplicate", Value::Null).unwrap();
    let copy = *s.view().selection.tracks.iter().next().unwrap();
    assert_ne!(copy, id);
    assert_eq!(shape(&s, copy), shape(&s, id));
    assert_eq!(heard(&s, copy), heard(&s, id));
    let ids = |t: TrackId| track(&s, t).lanes.iter().map(|l| l.id).collect::<Vec<_>>();
    assert!(ids(copy).iter().all(|l| !ids(id).contains(l)));
}

/// A second track under the first, empty.
fn second_track(s: &mut Session) -> TrackId {
    let track = Track::new("Double");
    let id = track.id;
    s.edit("Add", |t| t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 1 }, track })).unwrap();
    s.take_changes();
    id
}

#[test]
fn the_selected_pieces_go_with_the_one_that_is_moved_to_a_lane_each_as_far_from_it_as_it_was() {
    let (mut s, id, [_, under, _], take) = punched();
    let other = second_track(&mut s);
    s.view_mut().selection.items = [under, take].into();
    // In time on its own lane: both go, and the take cuts what it comes to lie over.
    let args = json!({ "item": take.to_string(), "lane": lane(&s, id, 1), "seconds": 1.0 });
    step(&mut s, "lane.move_item", args);
    assert_eq!(shape(&s, id)[0], [(0.0, 3.0, true), (4.0, 6.0, false), (5.0, 6.0, false), (6.0, 10.0, true)]);
    assert_eq!(shape(&s, id)[1], [(4.0, 6.0, true)]);
    assert!(s.undo());
    // To the first lane free on another track: the piece of the lane above the take's
    // goes to the lane above, which is the first, and the take to one made under it.
    let args = json!({ "item": under.to_string(), "lane": "free", "track": other.to_string() });
    step(&mut s, "lane.move_item", args);
    assert_eq!(shape(&s, other), [vec![(3.0, 5.0, false)], vec![(3.0, 5.0, true)]]);
    assert_eq!(shape(&s, id), [vec![(0.0, 3.0, true), (5.0, 10.0, true)]], "the lane they left empty went");
    assert_eq!(s.view().selection.items, [under, take].into());
    assert!(s.undo());
    // Copies of both, which are what is selected then.
    let args = json!({ "item": take.to_string(), "lane": "free", "track": other.to_string() });
    step(&mut s, "lane.copy_item", args);
    let lanes = [vec![(3.0, 5.0, true)], vec![(3.0, 5.0, false)]];
    assert_eq!(shape(&s, other), lanes, "there is no lane above the first: the piece from above finds room under it");
    assert_eq!(s.view().selection.items.len(), 2);
    assert!(!s.view().selection.items.contains(&take));
    // One that is not selected goes alone.
    s.view_mut().selection.items = [under].into();
    s.run("lane.move_item", json!({ "item": take.to_string(), "lane": "new" })).unwrap();
    assert_eq!(shape(&s, id)[0][1], (3.0, 5.0, false));
}

#[test]
fn a_muted_piece_moved_to_another_track_with_the_selection_lies_under_what_plays_there() {
    let (mut s, id, [_, under, _], take) = punched();
    let other = second_track(&mut s);
    s.view_mut().selection.items = [under, take].into();
    step(&mut s, "item.move_by", json!({ "seconds": 0.0, "tracks": 1 }));
    assert_eq!(shape(&s, other), [vec![(3.0, 5.0, true)], vec![(3.0, 5.0, false)]]);
    assert_eq!(heard(&s, other), [(3.0, 5.0, 0)]);
    assert_eq!(track(&s, id).lanes.len(), 1);
    // And a copy of both back.
    step(&mut s, "item.duplicate_to", json!({ "seconds": 0.0, "tracks": -1 }));
    assert_eq!(shape(&s, id), [vec![(0.0, 3.0, true), (3.0, 5.0, true), (5.0, 10.0, true)], vec![(3.0, 5.0, false)]]);
}

#[test]
fn select_all_takes_what_is_on_the_selected_tracks_and_a_crossfade_at_a_cut_takes_a_shape() {
    let (mut s, id, [first, ..], take) = punched();
    let other = second_track(&mut s);
    let extra = Item::new(track(&s, id).lanes[0].items[0].source().unwrap(), 0.0, 1.0, 0.0);
    let to = track(&s, other).lanes[0].id;
    s.edit("Add", |t| t.apply(Op::InsertItem { lane: to, item: extra.clone() })).unwrap();
    s.view_mut().selection.tracks = [id].into();
    s.run("select.all_items", Value::Null).unwrap();
    assert_eq!(s.view().selection.items.len(), 4, "every lane's pieces, muted too, and not the other track's");
    s.view_mut().selection.tracks = [other].into();
    s.run("select.all_items", Value::Null).unwrap();
    assert_eq!(s.view().selection.items, [extra.id].into());
    s.view_mut().selection.tracks.clear();
    s.run("select.all_items", Value::Null).unwrap();
    assert_eq!(s.view().selection.items.len(), 5, "with no track selected, everything");
    // The crossfade of two pieces on different lanes is one, to the crossfade actions.
    s.run("lanes.set_cut_fade", json!({ "left": first.to_string(), "right": take.to_string(), "seconds": 0.2 })).unwrap();
    s.view_mut().selection.items = [first, take].into();
    step(&mut s, "crossfade.set_shape", json!({ "shape": "linear" }));
    let played = track(&s, id).played(None);
    assert_eq!((played[0].item.fade_out.shape, played[1].item.fade_in.shape), (FadeShape::Linear, FadeShape::Linear));
    step(&mut s, "crossfade.set_length", json!({ "seconds": 0.1 }));
    assert!((track(&s, id).cuts()[0].fade - 0.1).abs() < 1e-9);
}

#[test]
fn a_new_lane_has_a_colour_of_its_own_which_is_kept_with_the_project() {
    let (mut s, id, ..) = punched();
    record(&mut s, id, 3.0, 5.0);
    let colours = |s: &Session| track(s, id).lanes.iter().map(|l| l.colour).collect::<Vec<_>>();
    assert_eq!(colours(&s), [None, Some(1), Some(2)]);
    let take = track(&s, id).lanes[1].items[0].id;
    s.run("lane.move_item", json!({ "item": take.to_string(), "lane": "new" })).unwrap();
    assert_eq!(colours(&s), [None, Some(2), Some(3)], "the lane that went took its colour with it, and the others keep theirs");
    let text = s.project().to_json();
    assert_eq!(Project::from_json(&text).unwrap(), *s.project());
}

#[test]
fn a_frozen_track_refuses_a_recording_and_a_choice() {
    let (mut s, id, [_, under, _], _) = punched();
    let mut props = track(&s, id).props.clone();
    props.freeze = Some(Freeze::new(SourceId::new(), "k"));
    s.edit("Freeze", |t| t.apply(Op::SetTrack { id, props })).unwrap();
    assert!(refused(&mut s, "lanes.choose", json!({ "item": under.to_string() })).contains("frozen"));
    let args = json!({ "lane": lane(&s, id, 0), "start": 2.0, "end": 6.0 });
    assert!(refused(&mut s, "lanes.activate", args).contains("frozen"));
}
