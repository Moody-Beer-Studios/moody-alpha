//! The gain line as actions (16a): a point is added, moved and removed where it is heard and
//! kept on the source second played there, so it stays on its words when the item is
//! slipped or stretched; a split leaves the line on both halves, which still glue; the
//! line is the item's alone in an edit group; each edit is one undo step, and it is saved.

use crate::warp::{item, two};
use moody_model::*;
use serde_json::{Value, json};

fn select(k: &mut crate::warp::Two, ids: &[ItemId]) {
    k.s.view_mut().selection.items = ids.iter().copied().collect();
}

#[test]
fn a_point_is_added_moved_and_removed_where_it_is_heard_one_undo_step_each() {
    let mut k = two(false);
    let it = item(&k.s, k.a);
    let id = it.id.to_string();
    // The item plays its source from 0.5 s at 1 s: 4 s on the timeline is 3.5 s of source.
    k.s.run("item.add_gain_point", json!({"item": id, "at": 4.0, "db": -6.0})).unwrap();
    let line = item(&k.s, k.a).gain_line;
    assert_eq!(line.points().len(), 1);
    assert!((line.points()[0].t - 3.5).abs() < 1e-9);
    assert!(k.s.run("item.add_gain_point", json!({"item": id, "at": 4.0, "db": 0.0})).is_err(), "one point at a place");
    assert!(k.s.run("item.add_gain_point", json!({"item": id, "at": 12.0, "db": 0.0})).is_err(), "outside the item");

    k.s.run("item.move_gain_point", json!({"item": id, "from": 4.0, "to": 5.0, "db": -12.0})).unwrap();
    let p = item(&k.s, k.a).gain_line.points()[0];
    assert!((p.t - 4.5).abs() < 1e-9 && p.v == -12.0, "{p:?}");
    // Not past the item's end, nor under silence.
    k.s.run("item.move_gain_point", json!({"item": id, "from": 5.0, "to": 30.0, "db": -400.0})).unwrap();
    let p = item(&k.s, k.a).gain_line.points()[0];
    assert!((p.t - 8.5).abs() < 1e-9 && p.v == FADER_FLOOR_DB, "{p:?}");

    k.s.run("item.remove_gain_point", json!({"item": id, "at": 9.0})).unwrap();
    assert!(item(&k.s, k.a).gain_line.is_empty());
    for _ in 0..3 {
        k.s.run("edit.undo", Value::Null).unwrap();
    }
    let p = item(&k.s, k.a).gain_line.points()[0];
    assert!((p.t - 3.5).abs() < 1e-9 && p.v == -6.0, "back to the point as added: {p:?}");
}

#[test]
fn a_slipped_or_moved_item_keeps_its_dip_on_the_same_words() {
    let mut k = two(false);
    let it = item(&k.s, k.a);
    let id = it.id.to_string();
    // A dip at 4 s of the timeline: source 3.5 s.
    for (at, db) in [(3.9, 0.0), (4.0, -20.0), (4.1, 0.0)] {
        k.s.run("item.add_gain_point", json!({"item": id, "at": at, "db": db})).unwrap();
    }
    select(&mut k, &[it.id]);
    k.s.run("item.slip_by", json!({"seconds": 0.5})).unwrap();
    let slipped = item(&k.s, k.a);
    // The audio slides half a second later inside the item, and the dip with it.
    let points = moody_core::gain::gain_points(&slipped);
    assert!((points[1].0 - 4.5).abs() < 1e-9, "{points:?}");
    assert_eq!(slipped.gain_line.db_at(slipped.source_at(4.5).unwrap()), -20.0);

    k.s.run("item.move_by", json!({"seconds": 2.0})).unwrap();
    let moved = item(&k.s, k.a);
    assert!((moody_core::gain::gain_points(&moved)[1].0 - 6.5).abs() < 1e-9);
}

#[test]
fn a_split_leaves_the_line_on_both_halves_which_still_glue() {
    let mut k = two(false);
    let it = item(&k.s, k.a);
    let id = it.id.to_string();
    k.s.run("item.add_gain_point", json!({"item": id, "at": 3.0, "db": -6.0})).unwrap();
    k.s.run("item.add_gain_point", json!({"item": id, "at": 7.0, "db": -18.0})).unwrap();
    let whole = item(&k.s, k.a);
    select(&mut k, &[it.id]);
    k.s.run("item.split_at", json!({"seconds": 5.0})).unwrap();
    let items = k.s.project().track(k.a).unwrap().lanes[0].items.clone();
    assert_eq!(items.len(), 2);
    // Each half plays what the whole played where it is.
    for t in [2.0, 4.9, 5.1, 8.0] {
        let half = items.iter().find(|i| i.start <= t && t < i.end()).unwrap();
        let s = half.source_at(t).unwrap();
        assert_eq!(half.gain_line.db_at(s), whole.gain_line.db_at(whole.source_at(t).unwrap()));
    }
    select(&mut k, &[items[0].id, items[1].id]);
    k.s.run("item.glue", Value::Null).unwrap();
    let glued = k.s.project().track(k.a).unwrap().lanes[0].items.clone();
    assert_eq!(glued.len(), 1);
    assert_eq!(glued[0].gain_line, whole.gain_line);
}

#[test]
fn in_an_edit_group_the_line_is_the_items_alone() {
    let mut k = two(true);
    let id = item(&k.s, k.a).id.to_string();
    k.s.run("item.add_gain_point", json!({"item": id, "at": 4.0, "db": -6.0})).unwrap();
    assert_eq!(item(&k.s, k.a).gain_line.points().len(), 1);
    assert!(item(&k.s, k.b).gain_line.is_empty());
}

#[test]
fn the_line_is_cleared_on_the_selected_items_and_saved_with_the_project() {
    let mut k = two(false);
    let it = item(&k.s, k.a);
    let id = it.id.to_string();
    k.s.run("item.add_gain_point", json!({"item": id, "at": 4.0, "db": -6.0})).unwrap();
    let text = k.s.project().to_json();
    let back = Project::from_json(&text).unwrap();
    assert_eq!(back.track(k.a).unwrap().lanes[0].items[0].gain_line, item(&k.s, k.a).gain_line);
    // An item without one writes nothing of it.
    assert_eq!(text.matches("gain_line").count(), 1);

    select(&mut k, &[it.id]);
    k.s.run("item.clear_gain_line", Value::Null).unwrap();
    assert!(item(&k.s, k.a).gain_line.is_empty());
    assert!(k.s.run("item.clear_gain_line", Value::Null).is_err(), "nothing left to clear");
}

#[test]
fn a_stretch_is_raised_muted_and_put_back_by_four_points_on_its_words() {
    let mut k = two(false);
    let it = item(&k.s, k.a);
    let id = it.id.to_string();
    // Timeline 4 to 5 s is source 3.5 to 4.5 s.
    k.s.run("item.raise_gain_over", json!({"item": id, "from": 4.0, "to": 5.0, "db": -1.0})).unwrap();
    k.s.run("item.raise_gain_over", json!({"item": id, "from": 4.0, "to": 5.0, "db": -1.0})).unwrap();
    let line = item(&k.s, k.a).gain_line;
    let at: Vec<(f64, f64)> = line.points().iter().map(|p| ((p.t * 1e6).round() / 1e6, p.v)).collect();
    assert_eq!(at, [(3.49, 0.0), (3.5, -2.0), (4.5, -2.0), (4.51, 0.0)], "four points, moved twice");

    k.s.run("item.mute_gain_over", json!({"item": id, "from": 4.2, "to": 4.4})).unwrap();
    let line = item(&k.s, k.a).gain_line;
    assert_eq!(line.db_at(3.8), FADER_FLOOR_DB);
    assert_eq!(line.points().len(), 8);

    // Back to 0 dB over all of it: nothing is left.
    k.s.run("item.reset_gain_over", json!({"item": id, "from": 3.9, "to": 5.1})).unwrap();
    assert!(item(&k.s, k.a).gain_line.is_empty(), "{:?}", item(&k.s, k.a).gain_line);
    assert!(k.s.run("item.reset_gain_over", json!({"item": id, "from": 3.9, "to": 5.1})).is_err(), "nothing to do");
    assert!(k.s.run("item.raise_gain_over", json!({"item": id, "from": 30.0, "to": 31.0, "db": 1.0})).is_err(), "outside");
}

#[test]
fn the_line_is_set_whole_from_its_points_as_text() {
    let mut k = two(false);
    let id = item(&k.s, k.a).id.to_string();
    k.s.run("item.set_gain_line", json!({"item": id, "points": "2:-6, 1:0"})).unwrap();
    let line = item(&k.s, k.a).gain_line;
    assert_eq!(line.points().iter().map(|p| (p.t, p.v)).collect::<Vec<_>>(), [(1.0, 0.0), (2.0, -6.0)]);
    assert!(k.s.run("item.set_gain_line", json!({"item": id, "points": "1:0, 1.0001:3"})).is_err(), "one place");
    assert!(k.s.run("item.set_gain_line", json!({"item": id, "points": "here"})).is_err());
    k.s.run("item.set_gain_line", json!({"item": id, "points": ""})).unwrap();
    assert!(item(&k.s, k.a).gain_line.is_empty());
}
