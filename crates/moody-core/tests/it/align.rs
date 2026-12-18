//! Align timing to a track (O-7), with no model: the offset that lines the most hits up
//! is found to the sample, the item moved by it as one undo step, then each hit still a
//! little off pulled onto its partner with a warp marker unless told not to; in an edit
//! group the members move together.

use crate::quantize::{Song, hits};
use moody_core::align::offset;
use moody_model::*;
use serde_json::{Value, json};

const RATE: f64 = 48_000.0;

/// Hits on whole samples.
fn at(samples: &[i64], by: i64) -> Vec<f64> {
    samples.iter().map(|s| (s + by) as f64 / RATE).collect()
}

const GUIDE: [i64; 6] = [24_000, 47_000, 73_000, 96_500, 120_100, 143_900];

fn start_at(song: &mut Song, id: ItemId, start: f64) {
    let item = Item { start, ..song.get(id) };
    song.s.edit("Place", |t| t.apply(Op::SetItem(item))).unwrap();
}

#[test]
fn a_late_copy_is_moved_back_by_its_offset_to_the_sample() {
    let mut song = Song::new(2);
    let guide = song.put(0, hits(4.0, &at(&GUIDE, 0)));
    let late = song.put(1, hits(4.0, &at(&GUIDE, 1_234)));
    start_at(&mut song, guide, 1.0);
    start_at(&mut song, late, 1.0);
    song.select(&[late]);
    song.s.run("item.align_to_track", json!({ "reference": "T0", "local": false })).unwrap();
    let item = song.get(late);
    let want = 1.0 - 1_234.0 / RATE;
    assert!((item.start - want).abs() <= 0.5 / RATE, "{} for {want}: {} samples off", item.start, (item.start - want) * RATE);
    assert!(item.warp.is_empty());
    assert_eq!(song.s.view().selection.items.len(), 1);
    song.s.run("edit.undo", Value::Null).unwrap();
    assert_eq!(song.get(late).start, 1.0);
}

#[test]
fn then_each_hit_still_off_is_pulled_onto_its_partner() {
    let mut song = Song::new(2);
    let guide = song.put(0, hits(4.0, &at(&GUIDE, 0)));
    start_at(&mut song, guide, 1.0);
    // Played 40 ms late as a whole, and each hit a few milliseconds off besides.
    let wobble = [0, 300, -250, 180, -120, 0];
    let played: Vec<f64> = GUIDE.iter().zip(wobble).map(|(s, w)| (s + 1_920 + w) as f64 / RATE).collect();
    let id = song.put(1, hits(4.0, &played));
    start_at(&mut song, id, 1.0);
    song.select(&[id]);
    song.s.run("item.align_to_track", json!({ "reference": "T0" })).unwrap();
    let heard = song.heard(id);
    let want: Vec<f64> = at(&GUIDE, 0).iter().map(|t| t + 1.0).collect();
    assert_eq!(heard.len(), want.len(), "{heard:?}");
    for (h, w) in heard.iter().zip(&want) {
        assert!((h - w).abs() < 0.0005, "{h} for {w}: {heard:?}");
    }
    assert!(!song.get(id).warp.is_empty());
}

#[test]
fn an_item_is_not_aligned_to_its_own_track_nor_to_nothing() {
    let mut song = Song::new(3);
    let id = song.put(0, hits(4.0, &at(&GUIDE, 0)));
    song.select(&[id]);
    assert!(song.s.run("item.align_to_track", json!({ "reference": "T0" })).is_err());
    assert!(song.s.run("item.align_to_track", json!({ "reference": "T2" })).is_err());
}

#[test]
fn in_an_edit_group_the_mics_move_together() {
    let mut song = Song::new(3);
    song.put(0, hits(4.0, &at(&GUIDE, 0)));
    let di = song.put(1, hits(4.0, &at(&GUIDE, 960)));
    let mic = song.put(2, hits(4.0, &at(&GUIDE, 1_100)));
    song.s.view_mut().selection.tracks = [song.tracks[1].0, song.tracks[2].0].into();
    song.s.run("group.toggle", Value::Null).unwrap();
    for id in [di, mic] {
        start_at(&mut song, id, 1.0);
    }
    let guide = song.s.project().track(song.tracks[0].0).unwrap().lanes[0].items[0].id;
    start_at(&mut song, guide, 1.0);
    song.select(&[di]);
    song.s.run("item.align_to_track", json!({ "reference": "T0", "local": false })).unwrap();
    let (a, b) = (song.get(di), song.get(mic));
    // The DI's hits come first, so they decide; the mic keeps its distance behind it.
    assert!((a.start - (1.0 - 960.0 / RATE)).abs() <= 0.5 / RATE, "{}", a.start);
    assert_eq!(a.start, b.start);
}

#[test]
fn the_offset_alone_is_the_one_most_hits_agree_on() {
    let refs = [1.0, 2.0, 3.0, 4.0];
    // Three hits 50 ms late, one stray: the stray does not pull it.
    let hits = [1.05, 2.05, 2.5, 4.05];
    let d = offset(&hits, &refs, 0.5).unwrap();
    assert!((d + 0.05).abs() < 1e-9, "{d}");
    assert_eq!(offset(&[1.0], &[3.0], 0.5), None);
}
