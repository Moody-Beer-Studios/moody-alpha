//! Quantize transients (D-9): hits with known offsets from the grid land on it at 100 %,
//! halfway at 50 %, a hit farther than the maximum shift stays; toward a reference track's
//! hits instead; and in an edit group the timing is decided once and the same map put on
//! every member, whatever each one's own audio.

use moody_analysis::Analysis;
use moody_core::{Session, transients};
use moody_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const RATE: u32 = 48_000;

/// Decaying noise bursts at `at` seconds, in a file `secs` long.
pub(crate) fn hits(secs: f64, at: &[f64]) -> Vec<f32> {
    let mut x = vec![0.0f32; (secs * RATE as f64) as usize];
    let mut seed = 0x2545_f491_u32;
    for t in at {
        let start = (t * RATE as f64).round() as usize;
        for (i, s) in x[start..].iter_mut().take(RATE as usize / 8).enumerate() {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            *s += 0.8 * ((seed as f32 / u32::MAX as f32) * 2.0 - 1.0) * (-(i as f32) / 1200.0).exp();
        }
    }
    x
}

pub(crate) struct Song {
    pub s: Session,
    pub tracks: Vec<(TrackId, LaneId)>,
}

impl Song {
    pub fn new(tracks: usize) -> Self {
        let mut s = Session::new(Project::new());
        let root = Parent::Root;
        let made: Vec<Track> = (0..tracks).map(|n| Track::new(format!("T{n}"))).collect();
        let ids = made.iter().map(|t| (t.id, t.lanes[0].id)).collect();
        s.edit("Set up", |t| {
            for (index, track) in made.into_iter().enumerate() {
                t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index }, track })?;
            }
            Ok(())
        })
        .unwrap();
        Self { s, tracks: ids }
    }

    /// An item on `track` from 0 playing `audio` from its start, analysed as the window would.
    pub fn put(&mut self, track: usize, audio: Vec<f32>) -> ItemId {
        let id = SourceId::new();
        let frames = audio.len() as u64;
        let len = frames as f64 / RATE as f64;
        let source = Source { id, path: format!("audio/{id}.wav"), hash: String::new(), rate: RATE, channels: 1, frames };
        self.s.set_analysis(id, Arc::new(Analysis::of(RATE, &[audio])));
        let item = Item::new(id, 0.0, len, 0.0);
        let (item_id, lane) = (item.id, self.tracks[track].1);
        self.s
            .edit("Add", |t| {
                t.apply(Op::AddSource(source))?;
                t.apply(Op::InsertItem { lane, item })
            })
            .unwrap();
        item_id
    }

    pub fn get(&self, id: ItemId) -> Item {
        self.s.project().item(id).unwrap().item.clone()
    }

    /// Where `id` plays its hits now.
    pub fn heard(&self, id: ItemId) -> Vec<f64> {
        let item = self.get(id);
        transients::of_item(self.s.analysis(item.source().unwrap()).unwrap(), &item)
    }

    pub fn select(&mut self, items: &[ItemId]) {
        self.s.view_mut().selection.items = items.iter().copied().collect();
    }
}

fn close(got: &[f64], want: &[f64], by: f64) {
    assert_eq!(got.len(), want.len(), "{got:?} for {want:?}");
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() <= by, "{g} for {w} in {got:?}");
    }
}

/// At 120 bpm a sixteenth is 0.125 s. Off by +20 ms, −15 ms, +30 ms, +4 ms, and +60 ms
/// (beyond a 50 ms maximum).
const OFF: [(f64, f64); 5] = [(0.5, 0.020), (1.0, -0.015), (1.5, 0.030), (2.0, 0.004), (2.5, 0.060)];

fn played() -> Vec<f64> {
    OFF.iter().map(|(g, d)| g + d).collect()
}

#[test]
fn at_full_strength_every_hit_lands_on_the_grid_but_one_beyond_the_maximum_shift() {
    let mut song = Song::new(1);
    let id = song.put(0, hits(3.5, &played()));
    close(&song.heard(id), &played(), 0.0005);
    song.select(&[id]);
    song.s.run("item.quantize_transients", json!({ "strength": 100, "max_shift": 50, "grid": 16 })).unwrap();
    let want: Vec<f64> = OFF.iter().map(|(g, d)| if d.abs() <= 0.05 { *g } else { g + d }).collect();
    close(&song.heard(id), &want, 0.0005);
    // The edges stay, and it is one undo step.
    let item = song.get(id);
    assert!(item.source_at(0.0).unwrap().abs() < 1e-9 && (item.source_at(item.end()).unwrap() - item.len).abs() < 1e-9);
    song.s.run("edit.undo", Value::Null).unwrap();
    assert!(song.get(id).warp.is_empty());
}

#[test]
fn at_half_strength_each_hit_goes_halfway() {
    let mut song = Song::new(1);
    let id = song.put(0, hits(3.5, &played()));
    song.select(&[id]);
    song.s.run("item.quantize_transients", json!({ "strength": 50 })).unwrap();
    let want: Vec<f64> = OFF.iter().map(|(g, d)| if d.abs() <= 0.05 { g + d / 2.0 } else { g + d }).collect();
    close(&song.heard(id), &want, 0.0005);
    // Again, the rest of the way.
    song.s.run("item.quantize_transients", json!({ "strength": 100 })).unwrap();
    let want: Vec<f64> = OFF.iter().map(|(g, d)| if d.abs() <= 0.05 { *g } else { g + d }).collect();
    close(&song.heard(id), &want, 0.0005);
}

#[test]
fn toward_a_reference_track_each_hit_meets_the_nearest_of_its_hits() {
    let mut song = Song::new(2);
    let guide = [0.51, 0.99, 1.52, 2.0];
    song.put(0, hits(3.0, &guide));
    let late = [0.53, 1.01, 1.50, 2.03];
    let id = song.put(1, hits(3.0, &late));
    song.select(&[id]);
    song.s.run("item.quantize_transients", json!({ "reference": "T0" })).unwrap();
    close(&song.heard(id), &guide, 0.0005);
    assert!(song.s.run("item.quantize_transients", json!({ "reference": "Nobody" })).is_err());
}

#[test]
fn in_an_edit_group_the_timing_is_decided_once_and_every_mic_gets_the_same_map() {
    let mut song = Song::new(2);
    // A kick close-miked, and a room mic that hears it 3 ms later, and a snare only it has.
    let kick = played();
    let room: Vec<f64> = kick.iter().map(|t| t + 0.003).chain([3.04]).collect();
    let a = song.put(0, hits(3.5, &kick));
    let b = song.put(1, hits(3.5, &room));
    song.s.view_mut().selection.tracks = [song.tracks[0].0, song.tracks[1].0].into();
    song.s.run("group.toggle", Value::Null).unwrap();
    song.select(&[a]);
    song.s.run("item.quantize_transients", json!({})).unwrap();
    let (ia, ib) = (song.get(a), song.get(b));
    assert!(!ia.warp.is_empty());
    assert_eq!(ia.warp, ib.warp, "the same map, to the bit");
    // The kick's hits are on the grid; the room's stay 3 ms behind them, as the mics were.
    let want: Vec<f64> = OFF.iter().map(|(g, d)| if d.abs() <= 0.05 { *g } else { g + d }).collect();
    close(&song.heard(a), &want, 0.0005);
    let room_heard = song.heard(b);
    for (r, k) in room_heard.iter().zip(&want) {
        assert!((r - k - 0.003).abs() < 0.0006, "{r} for {k}");
    }
    // The snare only the room mic has was quantized too: from 3.04 to 3.0.
    assert!(room_heard.iter().any(|t| (t - 3.0).abs() < 0.0005), "{room_heard:?}");
}

#[test]
fn the_decisions_alone_move_hits_toward_targets_within_the_maximum() {
    use moody_core::quantize::{Target, merged, moves};
    let tempo = TempoMap::default();
    let grid = Target::Grid { tempo: &tempo, beats: 0.25 };
    let m = moves(&[0.13, 0.31, 0.49], &grid, 1.0, 0.05);
    assert_eq!(m.len(), 3);
    assert!((m[0].1 - 0.125).abs() < 1e-12 && m[1] == (0.31, 0.31) && (m[2].1 - 0.5).abs() < 1e-12);
    assert_eq!(merged(vec![0.5, 0.1, 0.505, 0.2]), vec![0.1, 0.2, 0.5]);
}
