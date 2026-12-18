//! Putting items rendered in place into the document (D-12): the rendered item, marked so
//! that it plays after the fx, lands as a recording does: on a lane free where it lies,
//! the original muted under it and kept, one undo step.

use moody_core::{Rendered, Session, add_rendered};
use moody_model::*;

/// A session with one track holding items from 1 to 3 s and from 10 to 12 s.
fn fixture() -> (Session, TrackId, Vec<ItemId>) {
    let mut s = Session::new(Project::new());
    let root = Parent::Root;
    let source =
        Source { id: SourceId::new(), path: "a.wav".into(), hash: "a".into(), rate: 48_000, channels: 2, frames: 960_000 };
    let track = Track::new("Vox");
    let (id, lane) = (track.id, track.lanes[0].id);
    let items = [Item::new(source.id, 1.0, 2.0, 0.0), Item::new(source.id, 10.0, 2.0, 5.0)];
    let ids = items.iter().map(|i| i.id).collect();
    s.edit("Set up", |t| {
        t.apply(Op::AddSource(source))?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track })?;
        items.into_iter().try_for_each(|item| t.apply(Op::InsertItem { lane, item }))
    })
    .unwrap();
    (s, id, ids)
}

fn rendered(track: TrackId, start: f64, len: f64) -> Rendered {
    let source = Source {
        id: SourceId::new(),
        path: "audio/Vox rendered.wav".into(),
        hash: format!("r{start}"),
        rate: 48_000,
        channels: 2,
        frames: (len * 48_000.0) as u64,
    };
    Rendered { track, source, start, len, name: "Vox".into() }
}

#[test]
fn a_rendered_item_lands_on_a_free_lane_and_plays_and_the_original_is_kept_muted() {
    let (mut s, vox, items) = fixture();
    let before = s.project().clone();
    let added = add_rendered(&mut s, "Render “Vox” in place", vec![rendered(vox, 1.0, 4.5)]).unwrap();
    let t = s.project().track(vox).unwrap();
    assert_eq!(t.lanes.len(), 2);
    assert_eq!(t.lanes[0].items.iter().map(|i| (i.id, i.mute)).collect::<Vec<_>>(), vec![(items[0], true), (items[1], false)]);
    assert_eq!(t.lanes[0].items[0], Item { mute: true, ..before.track(vox).unwrap().lanes[0].items[0].clone() });
    let item = &t.lanes[1].items[0];
    assert_eq!(item.id, added[0]);
    assert!(item.rendered && (item.start, item.len) == (1.0, 4.5));
    assert_eq!(item.name.as_deref(), Some("Vox"));
    let heard: Vec<(ItemId, f64, f64)> =
        t.played(None).into_iter().map(|p| (p.item.id, p.item.fade_in.len, p.item.fade_out.len)).collect();
    assert_eq!(heard, vec![(added[0], 0.0, 0.0), (items[1], 0.0, 0.0)], "no crossfade over the render's edges");
    assert!(s.project().source(item.source().unwrap()).is_some());
    assert_eq!(s.view().selection.items, added.iter().copied().collect());
    assert_eq!(s.undo_title(), Some("Render “Vox” in place"));
    s.undo();
    assert_eq!(s.project(), &before, "one undo step takes it all back");
}

#[test]
fn the_runs_of_one_track_share_a_lane_where_they_do_not_overlap() {
    let (mut s, vox, _) = fixture();
    add_rendered(&mut s, "Render", vec![rendered(vox, 1.0, 3.0), rendered(vox, 10.0, 3.0)]).unwrap();
    let t = s.project().track(vox).unwrap();
    assert!(t.lanes[0].items.iter().all(|i| i.mute));
    assert_eq!(t.lanes.len(), 2, "the originals on one lane, the renders on another");
    assert_eq!(t.lanes[1].items.len(), 2);
    assert!(t.played(None).iter().all(|p| p.item.rendered));
    // Rendered again, the new render lands over the old one, which is muted and kept.
    let again = t.lanes[1].items[0].start;
    let added = add_rendered(&mut s, "Render", vec![rendered(vox, again, 3.5)]).unwrap();
    let t = s.project().track(vox).unwrap();
    assert_eq!(t.lanes.len(), 3);
    assert!(t.lanes[1].items[0].mute && t.lanes[1].items[0].rendered);
    assert_eq!(t.played(None)[0].item.id, added[0]);
}

#[test]
fn a_rendered_item_is_written_with_its_flag_and_read_back() {
    let (mut s, vox, _) = fixture();
    add_rendered(&mut s, "Render", vec![rendered(vox, 1.0, 3.0)]).unwrap();
    let text = serde_json::to_string(s.project()).unwrap();
    assert_eq!(text.matches("\"rendered\":true").count(), 1);
    let back: Project = serde_json::from_str(&text).unwrap();
    assert_eq!(&back, s.project());
}

#[test]
fn a_frozen_track_refuses_a_rendered_item() {
    let (mut s, vox, _) = fixture();
    let mut props = s.project().track(vox).unwrap().props.clone();
    props.freeze = Some(Freeze::new(SourceId::new(), "k"));
    s.edit("Freeze", |t| t.apply(Op::SetTrack { id: vox, props })).unwrap();
    let why = add_rendered(&mut s, "Render", vec![rendered(vox, 1.0, 3.0)]).unwrap_err().to_string();
    assert!(why.contains("is frozen"), "{why}");
}
