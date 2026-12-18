//! Step 2 of takes as lanes (R-5, C-5): what puts an item on a track lands, and the edits
//! that are not about takes leave a track with several lanes and muted pieces sounding as
//! it should: time cut, put in and copied, sections, a tempo change, split, glue, reverse,
//! stretch, align to what plays, and a clean-up across an edit group.

use crate::quantize::{Song, hits};
use crate::takes::{fixture, heard, punched, record, refused, shape, step, track};
use moody_core::Session;
use moody_model::*;
use serde_json::{Value, json};

/// A session with one instrument track, "Keys", and nothing on it.
fn keys() -> (Session, TrackId) {
    let mut s = Session::new(Project::new());
    let mut track = Track::new("Keys");
    track.props.midi_in = Some(MidiIn::default());
    let id = track.id;
    s.edit("Set up", |t| t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 0 }, track })).unwrap();
    s.view_mut().selection.tracks = [id].into();
    (s, id)
}

/// The playing pieces that lie over one another by more than a crossfade could be.
fn piled(s: &Session, id: TrackId) -> Vec<(f64, f64)> {
    let playing: Vec<&Item> = track(s, id).items().filter(|i| !i.mute).collect();
    let over = |a: &Item, b: &Item| a.end().min(b.end()) - a.start.max(b.start);
    playing.iter().filter(|a| playing.iter().any(|b| a.id != b.id && over(a, b) > 1e-6)).map(|i| (i.start, i.end())).collect()
}

/// What plays from `from` to `to`, as (start, end, lane) counted from `from`, to the
/// microsecond.
fn heard_in(s: &Session, id: TrackId, from: f64, to: f64) -> Vec<(f64, f64, usize)> {
    let us = |t: f64| (t * 1e6).round() / 1e6;
    let inside = heard(s, id).into_iter().filter(|(a, b, _)| *b > from + 1e-6 && *a < to - 1e-6);
    inside.map(|(a, b, lane)| (us(a.max(from) - from), us(b.min(to) - from), lane)).collect()
}

#[test]
fn a_new_midi_item_lands_over_what_plays_and_beside_it_shares_the_lane() {
    let (mut s, id) = keys();
    step(&mut s, "item.add_midi", json!({ "start": 0.0, "len": 4.0 }));
    // Over the end of the first: on a lane of its own, and the first is cut and muted there.
    step(&mut s, "item.add_midi", json!({ "start": 2.0, "len": 4.0 }));
    assert_eq!(shape(&s, id), [vec![(0.0, 2.0, true), (2.0, 4.0, false)], vec![(2.0, 6.0, true)]]);
    assert_eq!(s.view().selection.items.len(), 1);
    assert_eq!(s.view().selection.items.iter().next(), track(&s, id).lanes[1].items.first().map(|i| &i.id));
    // Beside what is there: on the first lane, and not made one with the empty item before it.
    step(&mut s, "item.add_midi", json!({ "start": 6.0, "len": 2.0 }));
    step(&mut s, "item.add_midi", json!({ "start": 8.0, "len": 2.0 }));
    assert_eq!(shape(&s, id)[0], [(0.0, 2.0, true), (2.0, 4.0, false), (6.0, 8.0, true), (8.0, 10.0, true)]);
    assert_eq!(piled(&s, id), []);
}

#[test]
fn time_copied_and_put_in_keeps_the_lanes_and_what_plays_and_lands_on_nothing() {
    let (mut s, id, _, _) = punched();
    let was = heard_in(&s, id, 2.0, 6.0);
    assert_eq!(was, [(0.0, 1.0, 0), (1.0, 3.0, 1), (3.0, 4.0, 0)]);
    // Duplicated: the stretch again straight after itself, lane for lane, muted pieces too.
    s.view_mut().range = Some((2.0, 6.0));
    step(&mut s, "range.duplicate", Value::Null);
    assert_eq!(heard_in(&s, id, 2.0, 6.0), was);
    assert_eq!(heard_in(&s, id, 6.0, 10.0), was);
    let muted: Vec<(f64, f64)> = track(&s, id).items().filter(|i| i.mute).map(|i| (i.start, i.end())).collect();
    assert_eq!(muted, [(3.0, 5.0), (7.0, 9.0)], "the take under the punch came along");
    assert_eq!(track(&s, id).lanes.len(), 2);
    assert_eq!(piled(&s, id), []);
    // Copied and pasted at the playhead: time opens there, so nothing is landed on.
    s.run("range.copy", Value::Null).unwrap();
    s.run("cursor.set", json!({ "seconds": 12.0 })).unwrap();
    step(&mut s, "range.paste", Value::Null);
    assert_eq!(heard_in(&s, id, 12.0, 16.0), was);
    assert_eq!(heard_in(&s, id, 16.0, 18.0), [(0.0, 2.0, 0)], "what was there moved later, whole");
    assert_eq!(track(&s, id).lanes.len(), 2);
    assert_eq!(piled(&s, id), []);
}

#[test]
fn time_cut_and_silence_put_in_go_through_every_lane_alike() {
    let (mut s, id, _, _) = punched();
    // A second out of the middle of the punch: both lanes lose it, the muted piece too.
    s.view_mut().range = Some((3.5, 4.5));
    step(&mut s, "range.delete_time", Value::Null);
    assert_eq!(shape(&s, id)[0], [(0.0, 3.0, true), (3.0, 3.5, false), (3.5, 4.0, false), (4.0, 9.0, true)]);
    assert_eq!(shape(&s, id)[1], [(3.0, 3.5, true), (3.5, 4.0, true)]);
    assert_eq!(heard_in(&s, id, 0.0, 9.0), [(0.0, 3.0, 0), (3.0, 3.5, 1), (3.5, 4.0, 1), (4.0, 9.0, 0)]);
    assert_eq!(piled(&s, id), []);
    // Two seconds of silence at 3.25 s: both lanes open there.
    s.view_mut().range = Some((3.25, 5.25));
    step(&mut s, "range.insert_silence", Value::Null);
    assert_eq!(shape(&s, id)[1], [(3.0, 3.25, true), (5.25, 5.5, true), (5.5, 6.0, true)]);
    assert_eq!(shape(&s, id)[0][1..3], [(3.0, 3.25, false), (5.25, 5.5, false)]);
    assert_eq!(heard_in(&s, id, 3.25, 5.25), [], "nothing comes up to fill the gap");
    assert_eq!(piled(&s, id), []);
}

#[test]
fn a_section_duplicated_with_its_time_takes_the_comp_under_it_along() {
    let (mut s, id, _, _) = punched();
    // Bars 2 and 3 at 120 bpm: 2 to 6 s, the punch in the middle.
    s.run("section.add", json!({ "name": "Verse", "at_bar": 2, "bars": 2 })).unwrap();
    let was = heard_in(&s, id, 2.0, 6.0);
    s.run("cursor.set", json!({ "seconds": 3.0 })).unwrap();
    step(&mut s, "section.duplicate", Value::Null);
    assert_eq!(heard_in(&s, id, 2.0, 6.0), was);
    assert_eq!(heard_in(&s, id, 6.0, 10.0), was);
    assert_eq!(track(&s, id).items().filter(|i| i.mute).count(), 2);
    assert_eq!(piled(&s, id), []);
}

#[test]
fn a_tempo_change_moves_the_pieces_of_every_lane_together() {
    let (mut s, id, _, _) = punched();
    let before = shape(&s, id);
    // Half the tempo: what sits on the beats is twice as far along, muted or not, and
    // audio keeps its length.
    step(&mut s, "tempo.set", json!({ "bpm": 60.0 }));
    let starts = |lanes: &[Vec<(f64, f64, bool)>]| -> Vec<Vec<(f64, bool)>> {
        lanes.iter().map(|l| l.iter().map(|i| (i.0, i.2)).collect()).collect()
    };
    let doubled: Vec<Vec<(f64, bool)>> = starts(&before).iter().map(|l| l.iter().map(|i| (i.0 * 2.0, i.1)).collect()).collect();
    assert_eq!(starts(&shape(&s, id)), doubled);
    // The muted piece is still under the punch, start for start.
    let now = shape(&s, id);
    assert_eq!((now[0][1].0, now[0][1].2), (now[1][0].0, false));
    assert_eq!(piled(&s, id), []);
}

#[test]
fn a_split_of_an_item_that_plays_under_another_cuts_that_one_too_so_that_the_same_is_heard() {
    let (mut s, id, [_, under, _], take) = punched();
    // The long take plays whole again, with the punch still playing inside it.
    let pieces: Vec<Item> = track(&s, id).lanes[0].items.clone();
    s.view_mut().selection.items = pieces.iter().map(|i| i.id).collect();
    s.run("item.glue", Value::Null).unwrap_err();
    let muted = pieces.iter().find(|i| i.id == under).unwrap().clone();
    s.edit("Unmute", |t| t.apply(Op::SetItem(Item { mute: false, ..muted }))).unwrap();
    s.run("item.glue", Value::Null).unwrap();
    assert_eq!(shape(&s, id), [vec![(0.0, 10.0, true)], vec![(3.0, 5.0, true)]]);
    assert_eq!(heard(&s, id), [(0.0, 3.0, 0), (3.0, 5.0, 1), (5.0, 10.0, 0)]);
    // The long take alone is selected and split under the punch.
    let long = track(&s, id).lanes[0].items[0].id;
    s.view_mut().selection.items = [long].into();
    s.run("cursor.set", json!({ "seconds": 4.0 })).unwrap();
    step(&mut s, "item.split_at_cursor", Value::Null);
    assert_eq!(shape(&s, id), [vec![(0.0, 4.0, true), (4.0, 10.0, true)], vec![(3.0, 4.0, true), (4.0, 5.0, true)]]);
    assert_eq!(heard(&s, id), [(0.0, 3.0, 0), (3.0, 4.0, 1), (4.0, 5.0, 1), (5.0, 10.0, 0)], "the punch still plays to its end");
    // Of the item split, the later half is selected; the punch's halves are not.
    assert_eq!(s.view().selection.items, [track(&s, id).lanes[0].items[1].id].into());
    assert!(track(&s, id).items().all(|i| i.id != take || i.end() == 4.0));
    // A muted item under the punch is cut alone: nothing it does is heard.
    s.run("edit.undo", Value::Null).unwrap();
    let whole = track(&s, id).lanes[0].items[0].clone();
    s.edit("Mute", |t| t.apply(Op::SetItem(Item { mute: true, ..whole }))).unwrap();
    s.view_mut().selection.items = [long].into();
    step(&mut s, "item.split_at_cursor", Value::Null);
    assert_eq!(shape(&s, id), [vec![(0.0, 4.0, false), (4.0, 10.0, false)], vec![(3.0, 5.0, true)]]);
}

#[test]
fn glue_reverse_and_stretch_are_the_items_own_on_a_track_with_takes() {
    let (mut s, id, [_, under, _], take) = punched();
    let before = shape(&s, id);
    // Every lane cut at 4 s, and glued again with everything selected.
    s.run("select.none", Value::Null).unwrap();
    s.run("cursor.set", json!({ "seconds": 4.0 })).unwrap();
    s.run("item.split_at_cursor", Value::Null).unwrap();
    s.run("select.all_items", Value::Null).unwrap();
    step(&mut s, "item.glue", Value::Null);
    assert_eq!(shape(&s, id), before, "muted halves are glued as playing ones are");
    // Reversed, a muted piece and a playing one stay where and what they were.
    s.view_mut().selection.items = [under, take].into();
    step(&mut s, "item.toggle_reverse", Value::Null);
    assert_eq!(shape(&s, id), before);
    assert!(track(&s, id).items().filter(|i| i.reversed).count() == 2);
    // Stretched, the punch grows over the piece after it: an overlap like any other, a
    // crossfade, and nothing is cut or muted for it.
    s.view_mut().selection.items = [take].into();
    step(&mut s, "item.set_stretch", json!({ "ratio": 1.5 }));
    assert_eq!(shape(&s, id)[1], [(3.0, 6.0, true)]);
    assert_eq!(shape(&s, id)[0], before[0]);
    let cuts = track(&s, id).cuts();
    assert!(cuts.iter().any(|c| c.left == take && (c.fade - 1.0).abs() < 1e-9), "{cuts:?}");
}

#[test]
fn align_goes_by_what_the_reference_track_plays_not_by_its_first_lane() {
    const RATE: f64 = 48_000.0;
    let at = |by: i64| -> Vec<f64> {
        [24_000i64, 47_000, 73_000, 96_500, 120_100, 143_900].iter().map(|s| (s + by) as f64 / RATE).collect()
    };
    let mut song = Song::new(2);
    // The reference's first take, early by 3 000 samples, then the take that plays, on a
    // second lane: the first is muted under it.
    let place = |song: &mut Song, id: ItemId| {
        let item = Item { start: 1.0, ..song.get(id) };
        song.s.edit("Place", |t| t.apply(Op::SetItem(item))).unwrap();
    };
    let first = song.put(0, hits(4.0, &at(-3_000)));
    place(&mut song, first);
    let source = SourceId::new();
    let audio = hits(4.0, &at(0));
    let frames = audio.len() as u64;
    song.s.set_analysis(source, std::sync::Arc::new(moody_analysis::Analysis::of(RATE as u32, &[audio])));
    let file =
        Source { id: source, path: "audio/second.wav".into(), hash: String::new(), rate: RATE as u32, channels: 1, frames };
    let take = moody_core::Recorded { track: song.tracks[0].0, source: file, file_start: 1.0, from: 1.0, until: 5.0 };
    moody_core::add_recordings(&mut song.s, vec![take]).unwrap();
    assert!(song.get(first).mute);
    let late = song.put(1, hits(4.0, &at(1_234)));
    place(&mut song, late);
    song.select(&[late]);
    song.s.run("item.align_to_track", json!({ "reference": "T0", "local": false })).unwrap();
    // Lined up with the take that plays; with the muted one it would have gone to 0.912 s.
    let (got, want) = (song.get(late).start, 1.0 - 1_234.0 / RATE);
    assert!((got - want).abs() <= 0.5 / RATE, "{got} for {want}: {} samples off", (got - want) * RATE);
}

#[test]
fn a_clean_up_on_one_track_of_an_edit_group_cleans_them_all_up_alike() {
    let (mut s, id) = fixture();
    // A second track beside it with the same item, grouped, and both punched together.
    let twin = Track::new("Twin");
    let (other, lane) = (twin.id, twin.lanes[0].id);
    let source = track(&s, id).lanes[0].items[0].source().unwrap();
    s.edit("Twin", |t| {
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 1 }, track: twin })?;
        t.apply(Op::InsertItem { lane, item: Item::new(source, 0.0, 10.0, 0.0) })
    })
    .unwrap();
    s.view_mut().selection.tracks = [id, other].into();
    s.run("group.toggle", Value::Null).unwrap();
    record(&mut s, id, 3.0, 5.0);
    record(&mut s, other, 3.0, 5.0);
    assert_eq!(shape(&s, id), shape(&s, other));
    assert_eq!(track(&s, other).lanes.len(), 2);
    s.view_mut().selection.tracks = [id].into();
    step(&mut s, "lanes.clean_up", Value::Null);
    let clean = vec![vec![(0.0, 3.0, true), (3.0, 5.0, true), (5.0, 10.0, true)]];
    assert_eq!(shape(&s, id), clean);
    assert_eq!(shape(&s, other), clean, "the other track of the group too");
    assert!(refused(&mut s, "lanes.clean_up", Value::Null).contains("nothing to clean up"));
}

#[test]
fn the_cursor_steps_through_the_transients_of_what_plays_not_of_the_takes_under_it() {
    const RATE: f64 = 48_000.0;
    let mut song = Song::new(1);
    // The first take hits at 0.5 s; the take recorded over it, which plays, at 1 s.
    let first = song.put(0, hits(4.0, &[0.5]));
    let source = SourceId::new();
    let audio = hits(4.0, &[1.0]);
    let frames = audio.len() as u64;
    song.s.set_analysis(source, std::sync::Arc::new(moody_analysis::Analysis::of(RATE as u32, &[audio])));
    let file =
        Source { id: source, path: "audio/second.wav".into(), hash: String::new(), rate: RATE as u32, channels: 1, frames };
    let take = moody_core::Recorded { track: song.tracks[0].0, source: file, file_start: 0.0, from: 0.0, until: 4.0 };
    moody_core::add_recordings(&mut song.s, vec![take]).unwrap();
    assert!(song.get(first).mute);
    song.select(&[]);
    song.s.run("cursor.set", json!({ "seconds": 0.0 })).unwrap();
    song.s.run("cursor.next_transient", Value::Null).unwrap();
    assert!((song.s.view().cursor - 1.0).abs() < 0.01, "{}", song.s.view().cursor);
    // Selected, the muted take is stepped through as any item.
    song.select(&[first]);
    song.s.run("cursor.set", json!({ "seconds": 0.0 })).unwrap();
    song.s.run("cursor.next_transient", Value::Null).unwrap();
    assert!((song.s.view().cursor - 0.5).abs() < 0.01, "{}", song.s.view().cursor);
}
