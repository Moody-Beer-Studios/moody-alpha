//! An item's gain line as it is heard (16a): a point at −6 dB halves what follows it, to
//! the sample; a dip stays on its words when the item is slipped, stretched or reversed,
//! since the line is kept by source second; the floor is silence; and the halves of a split
//! play what the whole did. Renders run the processor, which aborts on any allocation (B-5).

use moody_engine::{Audio, KernelCache, Media, Quality, compile, render};
use moody_model::*;
use std::f64::consts::TAU;
use std::sync::Arc;

const RATE: u32 = 48_000;

struct Song {
    project: Project,
    media: Media,
    source: SourceId,
    lane: LaneId,
}

impl Song {
    /// One track, and a source of 6 s of a 220 Hz sine at half scale.
    fn new() -> Self {
        let mut project = Project::new();
        let source = SourceId::new();
        let tone: Vec<f32> =
            (0..RATE as usize * 6).map(|i| (0.5 * (TAU * 220.0 * i as f64 / RATE as f64).sin()) as f32).collect();
        let frames = tone.len() as u64;
        Op::AddSource(Source { id: source, path: String::new(), hash: String::new(), rate: RATE, channels: 1, frames })
            .apply(&mut project)
            .unwrap();
        let mut media = Media::new();
        media.insert(source, Audio::new(RATE, vec![tone]));
        let track = Track::new("Vocal");
        let lane = track.lanes[0].id;
        Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 0 }, track }.apply(&mut project).unwrap();
        Self { project, media, source, lane }
    }

    fn put(&mut self, item: Item) {
        Op::InsertItem { lane: self.lane, item }.apply(&mut self.project).unwrap();
    }

    fn set(&mut self, item: Item) {
        Op::SetItem(item).apply(&mut self.project).unwrap();
    }

    fn items(&self) -> Vec<Item> {
        self.project.lane(self.lane).unwrap().1.items.clone()
    }

    /// The left channel of an offline render from 0 to 6 s.
    fn render(&self) -> Vec<f32> {
        let plan = compile(&self.project, &self.media, RATE as f64, Quality::Offline, &mut KernelCache::default());
        render(Arc::new(plan), 0.0, 6.0).iter().step_by(2).copied().collect()
    }
}

fn line(points: &[(f64, f64)]) -> GainLine {
    GainLine(points.iter().map(|&(t, v)| AutoPoint::new(t, v)).collect())
}

fn frame(t: f64) -> usize {
    (t * RATE as f64).round() as usize
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|s| (*s as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}

#[test]
fn a_point_at_minus_6_db_halves_the_level_after_it_to_the_sample() {
    let mut song = Song::new();
    let item = Item::new(song.source, 1.0, 4.0, 0.5);
    song.put(item.clone());
    let plain = song.render();
    // From 0 dB to −6 dB in half a millisecond, at the source's 2.5 s: 3 s on the timeline.
    song.set(Item { gain_line: line(&[(2.5, 0.0), (2.5005, -6.0)]), ..item });
    let lined = song.render();
    let half = 10f32.powf(-6.0 / 20.0);
    assert_eq!(lined[frame(1.1)..frame(2.99)], plain[frame(1.1)..frame(2.99)], "before the point, nothing changes");
    let worst = (frame(3.01)..frame(4.9)).map(|i| (lined[i] - plain[i] * half).abs()).fold(0.0, f32::max);
    assert!(worst < 1e-6, "after it, every sample at −6 dB: off by {worst}");
    let ratio = rms(&lined[frame(3.1)..frame(4.9)]) / rms(&lined[frame(1.1)..frame(2.9)]);
    assert!((ratio - 0.5012).abs() < 0.001, "{ratio}");
}

/// A word muted by the gain line: the source from 2.0 to 2.2 s at the floor, with 5 ms
/// ramps either side.
fn muted_word() -> GainLine {
    line(&[(1.995, 0.0), (2.0, FADER_FLOOR_DB), (2.2, FADER_FLOOR_DB), (2.205, 0.0)])
}

/// Where on the timeline `item` plays the source's 2.0 to 2.2 s, earlier first.
fn word(item: &Item) -> (f64, f64) {
    let (a, b) = (item.time_of_source(2.0).unwrap(), item.time_of_source(2.2).unwrap());
    (a.min(b), a.max(b))
}

#[test]
fn a_dip_stays_on_its_words_when_the_item_is_slipped_stretched_or_reversed() {
    let plain = Item { gain_line: muted_word(), ..Item::new(SourceId::new(), 1.0, 3.0, 0.5) };
    let slipped = Item { content: Content::Audio { source: SourceId::new(), offset: 0.8 }, ..plain.clone() };
    let warped = Item {
        warp: Warp(vec![WarpMarker { at: 0.5, src: 0.5 }, WarpMarker { at: 1.2, src: 1.5 }, WarpMarker { at: 3.5, src: 3.5 }]),
        ..plain.clone()
    };
    let reversed = Item { reversed: true, ..plain.clone() };
    for (name, item) in [("plain", plain), ("slipped", slipped), ("warped", warped), ("reversed", reversed)] {
        let mut song = Song::new();
        let offset = item.offset().unwrap();
        let item = Item { content: Content::Audio { source: song.source, offset }, ..item };
        song.put(item.clone());
        let out = song.render();
        let (a, b) = word(&item);
        assert!(out[frame(a + 0.001)..frame(b - 0.001)].iter().all(|s| *s == 0.0), "{name}: the word {a:.3}–{b:.3} s is silent");
        for (from, to) in [(a - 0.1, a - 0.01), (b + 0.01, b + 0.1)] {
            let level = rms(&out[frame(from)..frame(to)]);
            assert!(level > 0.3, "{name}: around it, it plays: {level} at {from:.3} s");
        }
    }
}

#[test]
fn the_halves_of_a_split_play_what_the_whole_did() {
    let mut song = Song::new();
    let whole =
        Item { gain_line: line(&[(1.0, 0.0), (3.0, -18.0), (3.5, FADER_FLOOR_DB)]), ..Item::new(song.source, 1.0, 4.0, 0.5) };
    song.put(whole.clone());
    let before = song.render();
    // Split where the line is on its way down.
    let (left, right) = whole.split_at(2.7);
    song.set(left);
    song.put(right);
    assert_eq!(song.items().len(), 2);
    let after = song.render();
    let worst = before.iter().zip(&after).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
    assert!(worst < 1e-6, "off by {worst}");
}
