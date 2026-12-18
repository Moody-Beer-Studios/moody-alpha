use moody_core::Session;
use moody_model::*;
use serde_json::json;

/// One track with `a` from 0 to 4 s and `b` from 6 to 9 s, both from a 20 s source; `b`
/// shows the source from 5 s.
struct Fixture {
    s: Session,
    a: ItemId,
    b: ItemId,
}

fn fixture() -> Fixture {
    let mut s = Session::new(Project::new());
    let root = Parent::Root;
    let source =
        Source { id: SourceId::new(), path: "a.wav".into(), hash: "a".into(), rate: 48_000, channels: 1, frames: 960_000 };
    let track = Track::new("Guitar");
    let lane = track.lanes[0].id;
    let (a, b) = (Item::new(source.id, 0.0, 4.0, 0.0), Item::new(source.id, 6.0, 3.0, 5.0));
    let ids = (a.id, b.id);
    s.edit("Set up", |t| {
        t.apply(Op::AddSource(source))?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track })?;
        t.apply(Op::InsertItem { lane, item: a })?;
        t.apply(Op::InsertItem { lane, item: b })
    })
    .unwrap();
    Fixture { s, a: ids.0, b: ids.1 }
}

fn item(s: &Session, id: ItemId) -> Item {
    s.project().item(id).unwrap().item.clone()
}

fn select(s: &mut Session, items: &[ItemId]) {
    s.view_mut().selection.items = items.iter().copied().collect();
}

fn overlap(s: &Session, a: ItemId, b: ItemId) -> f64 {
    let (a, b) = (item(s, a), item(s, b));
    a.end().min(b.end()) - a.start.max(b.start)
}

/// Each lane of the fixture's track as (start, end, plays), to the microsecond.
fn shape(s: &Session) -> Vec<Vec<(f64, f64, bool)>> {
    let us = |t: f64| (t * 1e6).round() / 1e6;
    let lanes = s.project().tracks[0].lanes.iter();
    lanes.map(|l| l.items.iter().map(|i| (us(i.start), us(i.end()), !i.mute)).collect()).collect()
}

#[test]
fn dropping_an_item_deep_onto_another_lands_it_and_mutes_what_it_covers_in_one_undo_step() {
    let mut f = fixture();
    let before = f.s.project().clone();
    select(&mut f.s, &[f.b]);
    f.s.run("item.move_by", json!({ "seconds": -3.0 })).unwrap();
    // The one that moved stays whole, on a lane free there; the one underneath is cut
    // where it begins and muted from there, not trimmed away (DESIGN §7).
    assert_eq!(shape(&f.s), [vec![(0.0, 3.0, true), (3.0, 4.0, false)], vec![(3.0, 6.0, true)]]);
    let a = item(&f.s, f.a);
    assert_eq!((a.start, a.offset()), (0.0, Some(0.0)), "the audio stays where it was");
    assert_eq!(f.s.undo_title(), Some("Move items"));
    assert!(f.s.undo());
    assert_eq!(f.s.project(), &before, "one undo puts both items back");
}

#[test]
fn the_maximum_comes_from_the_argument_and_can_be_turned_off() {
    let mut f = fixture();
    select(&mut f.s, &[f.b]);
    f.s.run("item.move_by", json!({ "seconds": -3.0, "crossfade_max": 1.5 })).unwrap();
    assert_eq!(shape(&f.s), [vec![(0.0, 4.0, true), (3.0, 6.0, true)]], "a second of overlap is a crossfade then");
    f.s.undo();
    f.s.run("item.move_by", json!({ "seconds": -3.0, "crossfade_max": 0.2 })).unwrap();
    assert_eq!(shape(&f.s).len(), 2, "and beyond it the item lands");
    f.s.undo();
    f.s.run("item.move_by", json!({ "seconds": -3.0, "crossfade_max": -1.0 })).unwrap();
    assert!((overlap(&f.s, f.a, f.b) - 1.0).abs() < 1e-9, "a negative maximum leaves the overlap whole");
    assert_eq!(shape(&f.s).len(), 1);
}

#[test]
fn a_short_overlap_is_a_crossfade_and_an_item_dropped_inside_another_is_heard_in_its_place() {
    let mut f = fixture();
    select(&mut f.s, &[f.b]);
    f.s.run("item.move_by", json!({ "seconds": -2.02 })).unwrap();
    assert_eq!(shape(&f.s), [vec![(0.0, 4.0, true), (3.98, 6.98, true)]], "20 ms is within the maximum");
    assert_eq!(f.s.project().tracks[0].lanes[0].crossfades().len(), 1);
    f.s.undo();
    // b dropped wholly inside a: a is cut around it and comes back after it.
    f.s.run("item.move_by", json!({ "seconds": -5.5 })).unwrap();
    assert_eq!(shape(&f.s), [vec![(0.0, 0.5, true), (0.5, 3.5, false), (3.5, 4.0, true)], vec![(0.5, 3.5, true)]]);
}

#[test]
fn a_trim_that_runs_over_a_neighbour_cuts_it_back_too() {
    let mut f = fixture();
    select(&mut f.s, &[f.a]);
    f.s.run("item.trim_by", json!({ "end": 3.0 })).unwrap();
    assert_eq!(item(&f.s, f.a).end(), 7.0);
    let b = item(&f.s, f.b);
    assert!((b.start - 6.95).abs() < 1e-9 && (b.end() - 9.0).abs() < 1e-9);
    assert!((b.offset().unwrap() - 5.95).abs() < 1e-9, "the later item's audio stays where it was");
}

#[test]
fn set_length_changes_the_overlap_about_its_centre_and_zero_takes_it_out() {
    let mut f = fixture();
    select(&mut f.s, &[f.b]);
    f.s.run("item.move_by", json!({ "seconds": -3.0, "crossfade_max": -1.0 })).unwrap();
    select(&mut f.s, &[f.a, f.b]);
    // The overlap runs from 3 to 4 s.
    f.s.run("crossfade.set_length", json!({ "seconds": 0.2 })).unwrap();
    assert!((item(&f.s, f.b).start - 3.4).abs() < 1e-9 && (item(&f.s, f.a).end() - 3.6).abs() < 1e-9);
    f.s.run("crossfade.set_length", json!({ "seconds": 0.0 })).unwrap();
    assert!(f.s.project().item(f.a).unwrap().lane.crossfades().is_empty());
}

#[test]
fn set_shape_changes_both_sides() {
    let mut f = fixture();
    select(&mut f.s, &[f.b]);
    f.s.run("item.move_by", json!({ "seconds": -3.0, "crossfade_max": -1.0 })).unwrap();
    select(&mut f.s, &[f.a, f.b]);
    f.s.run("crossfade.set_shape", json!({ "shape": "linear" })).unwrap();
    assert_eq!(item(&f.s, f.a).fade_out.shape, FadeShape::Linear);
    assert_eq!(item(&f.s, f.b).fade_in.shape, FadeShape::Linear);
    assert!(f.s.run("crossfade.set_shape", json!({ "shape": "wobbly" })).is_err());
    // Items that do not overlap have nothing to set.
    select(&mut f.s, &[f.a]);
    assert!(f.s.run("crossfade.set_length", json!({ "seconds": 0.1 })).is_err());
}

#[test]
fn crossfade_set_moves_the_edges_of_the_crossfade_by_name() {
    let mut f = fixture();
    select(&mut f.s, &[f.b]);
    f.s.run("item.move_by", json!({ "seconds": -3.0, "crossfade_max": -1.0 })).unwrap();
    let (start, end) = (item(&f.s, f.b).start, item(&f.s, f.a).end());
    f.s.run("crossfade.set", json!({ "earlier": f.a.to_string(), "start": start - 0.1, "end": end - 0.1 })).unwrap();
    assert!((item(&f.s, f.b).start - (start - 0.1)).abs() < 1e-9 && (item(&f.s, f.a).end() - (end - 0.1)).abs() < 1e-9);
    assert_eq!(item(&f.s, f.b).end(), 6.0, "the far edges do not move");
}

#[test]
fn crossfade_selected_items_extends_touching_items_towards_each_other() {
    let mut f = fixture();
    // Bring b up to a's end, so that they touch.
    select(&mut f.s, &[f.b]);
    f.s.run("item.move_by", json!({ "seconds": -2.0 })).unwrap();
    select(&mut f.s, &[f.a, f.b]);
    f.s.run("item.crossfade", serde_json::Value::Null).unwrap();
    let (a, b) = (item(&f.s, f.a), item(&f.s, f.b));
    assert!((a.end() - 4.025).abs() < 1e-9 && (b.start - 3.975).abs() < 1e-9);
    assert!((b.offset().unwrap() - 4.975).abs() < 1e-9);
}

#[test]
fn the_crossfade_actions_can_be_found_under_other_names() {
    let f = fixture();
    for id in ["item.crossfade", "crossfade.set_length", "crossfade.set_shape", "crossfade.set"] {
        assert!(!f.s.action(id).unwrap().also.is_empty(), "{id}");
    }
}

#[test]
fn overlaps_are_crossfades_only_where_one_item_runs_into_another() {
    let mut f = fixture();
    let lane = |f: &Fixture| f.s.project().item(f.a).unwrap().lane.clone();
    assert!(lane(&f).crossfades().is_empty());
    select(&mut f.s, &[f.b]);
    // Touching is not overlapping: a split makes no crossfade.
    f.s.run("item.move_by", json!({ "seconds": -2.0 })).unwrap();
    assert!(lane(&f).crossfades().is_empty());
    f.s.run("item.move_by", json!({ "seconds": -0.03 })).unwrap();
    let found = lane(&f).crossfades();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].earlier, found[0].later), (f.a, f.b));
    // The fades that are heard are exactly the overlap, whatever the items say.
    let heard = moody_model::lanes::with_crossfades(&lane(&f).items);
    assert!((heard[0].fade_out.len - 0.03).abs() < 1e-9 && (heard[1].fade_in.len - 0.03).abs() < 1e-9);
    let played = f.s.project().tracks[0].played(None);
    assert!((played[0].item.fade_out.len - 0.03).abs() < 1e-9 && (played[1].item.fade_in.len - 0.03).abs() < 1e-9);
}

#[test]
fn crossfade_is_limited_by_the_source() {
    let mut f = fixture();
    // The second item shows the start of its source: it cannot extend to the left.
    let b = item(&f.s, f.b);
    f.s.edit("Rewind", |t| {
        let mut b = b.clone();
        b.content = Content::Audio { source: b.source().unwrap(), offset: 0.0 };
        t.apply(Op::SetItem(b))
    })
    .unwrap();
    select(&mut f.s, &[f.b]);
    f.s.run("item.move_by", json!({ "seconds": -2.0 })).unwrap();
    select(&mut f.s, &[f.a, f.b]);
    f.s.run("item.crossfade", json!({ "crossfade_max": 0.1 })).unwrap();
    assert!((overlap(&f.s, f.a, f.b) - 0.1).abs() < 1e-9, "the earlier item reaches the whole way");
    assert_eq!(item(&f.s, f.b).start, 4.0);
}
