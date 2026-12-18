//! What a track plays (`Track::played`, C-5): the unmuted items of all its lanes as if on
//! one row, and the edits of lanes themselves.

use moody_model::*;

/// A track whose lanes hold the items given as (start, end, muted), each showing a source
/// of its own from that source's start.
fn track(lanes: &[&[(f64, f64, bool)]]) -> Track {
    let mut track = Track::new("Vocal");
    track.lanes.clear();
    for (n, items) in lanes.iter().enumerate() {
        let mut lane = Lane::new(format!("Take {}", n + 1));
        for (start, end, mute) in items.iter() {
            lane.items.push(Item { mute: *mute, ..Item::new(SourceId::new(), *start, end - start, 0.0) });
        }
        track.lanes.push(lane);
    }
    track
}

/// What plays as (start, end, the lane's place, where in its source the piece starts).
fn heard(track: &Track, audition: Option<LaneId>) -> Vec<(f64, f64, usize, f64)> {
    let place = |lane: LaneId| track.lanes.iter().position(|l| l.id == lane).unwrap();
    track.played(audition).iter().map(|p| (p.item.start, p.item.end(), place(p.lane), p.item.offset().unwrap())).collect()
}

#[test]
fn a_track_plays_the_unmuted_items_of_all_its_lanes_and_nothing_fills_a_gap() {
    let t = track(&[&[(0.0, 2.0, false), (2.0, 6.0, true), (6.0, 8.0, false)], &[(2.0, 4.0, false)], &[(0.0, 8.0, true)]]);
    assert_eq!(heard(&t, None), [(0.0, 2.0, 0, 0.0), (2.0, 4.0, 1, 0.0), (6.0, 8.0, 0, 0.0)], "4 to 6 s is silent");
    assert!(t.played(None).iter().all(|p| !p.item.mute && p.item.fade_in.len == 0.0 && p.item.fade_out.len == 0.0));
    // The order of the lanes means nothing.
    let mut turned = t.clone();
    turned.lanes.reverse();
    let times = |t: &Track| heard(t, None).iter().map(|h| (h.0, h.1)).collect::<Vec<_>>();
    assert_eq!(times(&turned), times(&t));
}

#[test]
fn a_partial_overlap_crossfades_over_the_overlap_whatever_lanes_the_two_are_on() {
    let t = track(&[&[(0.0, 4.0, false)], &[(3.0, 8.0, false)]]);
    let played = t.played(None);
    assert_eq!(heard(&t, None), [(0.0, 4.0, 0, 0.0), (3.0, 8.0, 1, 0.0)]);
    assert_eq!((played[0].item.fade_out.len, played[1].item.fade_in.len), (1.0, 1.0));
    assert_eq!((played[0].item.fade_in.len, played[1].item.fade_out.len), (0.0, 0.0));
    // On one lane it is the same crossfade (D-3).
    let one = track(&[&[(0.0, 4.0, false), (3.0, 8.0, false)]]);
    let fades = |t: &Track| t.played(None).iter().map(|p| (p.item.fade_in.len, p.item.fade_out.len)).collect::<Vec<_>>();
    assert_eq!(fades(&one), fades(&t));
    assert_eq!(one.lanes[0].crossfades().len(), 1);
}

#[test]
fn a_piece_inside_another_is_heard_for_its_length_and_the_outer_one_comes_back_after_it() {
    let t = track(&[&[(0.0, 10.0, false)], &[(4.0, 6.0, false)]]);
    assert_eq!(heard(&t, None), [(0.0, 4.0, 0, 0.0), (4.0, 6.0, 1, 0.0), (6.0, 10.0, 0, 6.0)]);
    let played = t.played(None);
    assert_eq!(played[0].item.id, played[2].item.id, "both are pieces of the outer item");
    assert!(played.iter().all(|p| p.item.fade_in.len == 0.0 && p.item.fade_out.len == 0.0), "hard cuts: nothing was asked");
    // Two inside one, and one that ends with the outer one.
    let t = track(&[&[(0.0, 10.0, false)], &[(1.0, 2.0, false), (3.0, 4.0, false)], &[(8.0, 10.0, false)]]);
    let got: Vec<(f64, f64, usize)> = heard(&t, None).iter().map(|h| (h.0, h.1, h.2)).collect();
    assert_eq!(got, [(0.0, 1.0, 0), (1.0, 2.0, 1), (2.0, 3.0, 0), (3.0, 4.0, 1), (4.0, 8.0, 0), (8.0, 10.0, 2)]);
    // One inside one inside one.
    let t = track(&[&[(0.0, 10.0, false)], &[(2.0, 8.0, false)], &[(4.0, 6.0, false)]]);
    let got: Vec<(f64, f64, usize)> = heard(&t, None).iter().map(|h| (h.0, h.1, h.2)).collect();
    assert_eq!(got, [(0.0, 2.0, 0), (2.0, 4.0, 1), (4.0, 6.0, 2), (6.0, 8.0, 1), (8.0, 10.0, 0)]);
}

#[test]
fn of_two_that_start_together_the_shorter_is_heard_and_the_longer_comes_after_it() {
    let t = track(&[&[(0.0, 2.0, false)], &[(0.0, 6.0, false)]]);
    assert_eq!(heard(&t, None), [(0.0, 2.0, 0, 0.0), (2.0, 6.0, 1, 2.0)]);
    // Two in the same place: one of them is heard, not both.
    let t = track(&[&[(0.0, 2.0, false)], &[(0.0, 2.0, false)]]);
    assert_eq!(heard(&t, None).len(), 1);
}

#[test]
fn a_crossfade_into_a_piece_shortens_its_own_fade_where_the_two_would_meet() {
    let mut t = track(&[&[(0.0, 4.0, false)], &[(3.0, 5.0, false)]]);
    t.lanes[1].items[0].fade_out.len = 1.8;
    let played = t.played(None);
    assert_eq!((played[1].item.fade_in.len, played[1].item.fade_out.len), (1.0, 1.0));
}

#[test]
fn hearing_a_lane_alone_plays_all_of_that_lane_muted_or_not() {
    let t = track(&[&[(0.0, 4.0, false), (4.0, 8.0, true)], &[(4.0, 8.0, false)]]);
    assert_eq!(heard(&t, None), [(0.0, 4.0, 0, 0.0), (4.0, 8.0, 1, 0.0)]);
    assert_eq!(heard(&t, Some(t.lanes[0].id)), [(0.0, 4.0, 0, 0.0), (4.0, 8.0, 0, 0.0)]);
    assert_eq!(heard(&t, Some(t.lanes[1].id)), [(4.0, 8.0, 1, 0.0)]);
    // A lane of another track changes nothing.
    assert_eq!(heard(&t, Some(LaneId::new())), heard(&t, None));
}

#[test]
fn a_track_recorded_over_is_silent_there_with_a_short_fade_at_the_cuts() {
    let t = track(&[&[(0.0, 10.0, false)], &[(12.0, 14.0, false)]]);
    let silent = t.played_silent(None, 2.0, Some(6.0));
    let got: Vec<(f64, f64, f64)> = silent.iter().map(|p| (p.item.start, p.item.end(), p.item.offset().unwrap())).collect();
    assert_eq!(got, [(0.0, 2.01, 0.0), (5.99, 10.0, 5.99), (12.0, 14.0, 0.0)]);
    assert_eq!((silent[0].item.fade_out, silent[1].item.fade_in), (PUNCH_FADE, PUNCH_FADE));
    assert_eq!(silent[2].item.fade_in.len, 0.0, "a piece that is not cut keeps its edges");
    let to_the_end = t.played_silent(None, 2.0, None);
    assert_eq!(to_the_end.len(), 1);
}

#[test]
fn midi_items_that_overlap_are_cut_in_the_middle_of_the_overlap_and_clicks_take_no_part() {
    let mut t = Track::new("Keys");
    t.lanes[0].items.push(Item::new_midi(Clip::default(), 0.0, 4.0));
    let mut lane = Lane::new("Take 2");
    lane.items.push(Item::new_midi(Clip::default(), 3.0, 4.0));
    lane.items.push(Item::click(ClickPattern::default(), 0.0, 8.0));
    lane.items.push(Item::click(ClickPattern::default(), 2.0, 8.0));
    t.lanes.push(lane);
    let played = t.played(None);
    let of = |midi: bool| -> Vec<(f64, f64)> {
        played.iter().filter(|p| p.item.is_midi() == midi).map(|p| (p.item.start, p.item.end())).collect()
    };
    assert_eq!(of(true), [(0.0, 3.5), (3.5, 7.0)]);
    assert_eq!(of(false), [(0.0, 8.0), (2.0, 10.0)]);
}

/// A project with a track of two lanes: an item from 0 to 10 s on the first and one from
/// 2 to 8 s on the second, both showing a 20 s source from its start.
fn project() -> (Project, TrackId, LaneId, LaneId) {
    let mut p = Project::new();
    let source =
        Source { id: SourceId::new(), path: "a.wav".into(), hash: "h".into(), rate: 48_000, channels: 1, frames: 960_000 };
    let track = Track::new("Vocal");
    let (id, first) = (track.id, track.lanes[0].id);
    let mut take = Lane::new("Take 2");
    take.items.push(Item::new(source.id, 2.0, 6.0, 0.0));
    let lane = take.id;
    for op in [
        Op::AddSource(source.clone()),
        Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 0 }, track },
        Op::InsertItem { lane: first, item: Item::new(source.id, 0.0, 10.0, 0.0) },
        Op::InsertLane { track: id, index: 1, lane: take },
    ] {
        op.apply(&mut p).unwrap();
    }
    (p, id, first, lane)
}

#[test]
fn lane_edits_undo_exactly() {
    let (mut p, id, first, lane) = project();
    let start = p.clone();
    let mut third = Lane::new("Take 3");
    third.items.push(Item::new(p.sources[0].id, 1.0, 1.0, 0.0));
    let third_id = third.id;
    let ops = [
        Op::InsertLane { track: id, index: 0, lane: third },
        Op::SetLane { id: lane, name: "Best".into() },
        Op::MoveLane { id: third_id, index: 2 },
        Op::RemoveLane(first),
    ];
    let mut inverses = Vec::new();
    for op in ops {
        inverses.push(op.apply(&mut p).unwrap());
    }
    let t = p.track(id).unwrap();
    assert_eq!(t.lanes.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["Best", "Take 3"]);
    assert_eq!(Project::from_json(&p.to_json()).unwrap(), p, "the JSON keeps all of it");
    for inverse in inverses.into_iter().rev() {
        inverse.apply(&mut p).unwrap();
    }
    assert_eq!(p, start);
}

#[test]
fn any_lane_can_go_but_the_last_one_of_a_track() {
    let (mut p, id, first, lane) = project();
    Op::RemoveLane(first).apply(&mut p).unwrap();
    assert_eq!(p.track(id).unwrap().lanes[0].id, lane, "there is no main lane: the first one went");
    let before = p.clone();
    assert!(matches!(Op::RemoveLane(lane).apply(&mut p), Err(Error::Invalid(_))));
    assert!(matches!(Op::MoveLane { id: lane, index: 1 }.apply(&mut p), Err(Error::Invalid(_))));
    assert!(matches!(Op::InsertLane { track: id, index: 2, lane: Lane::new("Take 9") }.apply(&mut p), Err(Error::Invalid(_))));
    assert_eq!(p, before, "a refused edit changes nothing");
}

#[test]
fn a_track_is_written_with_its_lanes_and_no_comp() {
    let (p, ..) = project();
    let doc: serde_json::Value = serde_json::from_str(&p.to_json()).unwrap();
    let written = &doc["tracks"][0];
    assert!(written.get("comp").is_none() && written.get("comps").is_none(), "{written}");
    assert!(written["lanes"][0].get("mute").is_none(), "a lane has a name and its items: {written}");
    assert_eq!(doc["format"], 6);
}
