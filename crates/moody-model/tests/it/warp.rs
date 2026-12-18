//! Warp markers (D-10): the map and its inverse, pinned edges, and edits that knew nothing
//! of warping (split, trim, move) keeping the audio where it was heard; saved, and older
//! projects unchanged.

use moody_model::*;

fn warped() -> Item {
    // 2 s heard from the source at 0.5 s: the first second slower, the next faster.
    let mut item = Item::new(SourceId::new(), 10.0, 2.0, 0.5);
    item.warp = Warp(vec![WarpMarker { at: 0.5, src: 0.5 }, WarpMarker { at: 1.5, src: 1.0 }, WarpMarker { at: 2.5, src: 2.0 }]);
    item
}

#[test]
fn the_map_is_straight_between_markers_and_its_inverse_undoes_it() {
    let w = warped().warp;
    assert_eq!(w.source(1.0), 0.75);
    assert_eq!(w.source(2.0), 1.5);
    // Past the ends, the outer pieces carry on.
    assert_eq!(w.source(0.0), 0.25);
    assert_eq!(w.source(3.0), 2.5);
    for x in [0.0, 0.7, 1.5, 2.2, 3.1] {
        assert!((w.position(w.source(x)) - x).abs() < 1e-12);
    }
    assert_eq!((w.speed_at(1.0), w.speed_at(2.0)), (0.5, 1.0));
    assert!(w.is_valid());
    assert_eq!(Warp::default().source(1.25), 1.25);
    assert_eq!(Warp::default().plain(), Some(0.0));
    assert_eq!(w.plain(), None);
}

#[test]
fn the_item_plays_its_source_through_the_map() {
    let item = warped();
    assert_eq!(item.source_at(10.0), Some(0.5));
    assert_eq!(item.source_at(11.0), Some(1.0));
    assert_eq!(item.time_of_source(1.5), Some(11.5));
    // A source second the item does not reach is not on the timeline.
    assert_eq!(item.time_of_source(2.5), None);
    let reversed = Item { reversed: true, ..item };
    assert_eq!(reversed.source_at(12.0), Some(0.5));
    assert_eq!(reversed.time_of_source(1.0), Some(11.0));
}

#[test]
fn a_split_trim_or_move_keeps_every_second_where_it_was_heard() {
    let item = warped();
    let heard = |i: &Item, t: f64| i.source_at(t).unwrap();
    let (left, right) = item.split_at(11.3);
    for t in [10.1, 10.9, 11.29] {
        assert!((heard(&left, t) - heard(&item, t)).abs() < 1e-12);
    }
    for t in [11.31, 11.8, 11.99] {
        assert!((heard(&right, t) - heard(&item, t)).abs() < 1e-12);
    }
    assert!(left.runs_into(&right));
    let trimmed = item.trimmed(10.0, 10.4, 11.6);
    for t in [10.5, 11.0, 11.5] {
        assert!((heard(&trimmed, t) - heard(&item, t)).abs() < 1e-12);
    }
    // Trimmed out as far as the source allows: to where the map plays its first second.
    let out = item.trimmed(10.0, 0.0, 20.0);
    assert!(out.source_at(out.start).unwrap().abs() < 1e-9, "{}", out.source_at(out.start).unwrap());
    let moved = Item { start: 3.0, ..item.clone() };
    assert_eq!(heard(&moved, 4.0), heard(&item, 11.0));
}

#[test]
fn pinning_keeps_the_edges_and_drops_what_is_outside() {
    let w = warped().warp;
    let p = w.pinned(0.8, 2.2);
    assert_eq!(p.markers().first().unwrap().at, 0.8);
    assert_eq!(p.markers().last().unwrap().at, 2.2);
    assert_eq!(p.markers().len(), 3);
    for x in [0.8, 1.2, 1.5, 2.0, 2.2] {
        assert!((p.source(x) - w.source(x)).abs() < 1e-12);
    }
    // Twice as long from 0.8: the same source, heard over twice the time.
    let s = p.scaled(0.8, 2.0);
    assert!((s.source(0.8 + 2.0 * 0.7) - p.source(1.5)).abs() < 1e-12);
    // Too fast is not a map.
    assert!(!Warp(vec![WarpMarker { at: 0.0, src: 0.0 }, WarpMarker { at: 0.1, src: 1.0 }]).is_valid());
}

#[test]
fn markers_are_saved_and_an_item_without_them_is_written_as_before() {
    let mut project = Project::new();
    let source = SourceId::new();
    Op::AddSource(Source { id: source, path: "a.wav".into(), hash: String::new(), rate: 48_000, channels: 1, frames: 480_000 })
        .apply(&mut project)
        .unwrap();
    let track = Track::new("Drums");
    let lane = track.lanes[0].id;
    let slot = TrackSlot { parent: Parent::Root, index: 0 };
    Op::InsertTrack { slot, track }.apply(&mut project).unwrap();
    let plain = Item::new(source, 0.0, 1.0, 0.0);
    Op::InsertItem { lane, item: plain }.apply(&mut project).unwrap();
    assert!(!project.to_json().contains("warp"));
    let item = Item { warp: warped().warp, ..Item::new(source, 4.0, 2.0, 0.5) };
    Op::InsertItem { lane, item: item.clone() }.apply(&mut project).unwrap();
    let back = Project::from_json(&project.to_json()).unwrap();
    let found = back.tracks[0].lanes[0].items.iter().find(|i| i.id == item.id).unwrap();
    assert_eq!(found.warp, item.warp);
    // One that does not rise is refused.
    let bad = Item { warp: Warp(vec![WarpMarker { at: 1.0, src: 1.0 }, WarpMarker { at: 0.5, src: 2.0 }]), ..item };
    assert!(Op::SetItem(bad).apply(&mut project).is_err());
}
