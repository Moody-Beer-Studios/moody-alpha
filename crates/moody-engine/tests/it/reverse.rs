//! Reversed items (D-13): the engine plays an item's stretch of its source from the end
//! back, mono and stereo, at the source's rate and resampled, with fades where they are
//! drawn, and split pieces of a reversed item play on into each other as the whole did.
//! Renders run the processor, which aborts on any allocation (B-5).

use moody_engine::{Audio, KernelCache, Media, Quality, compile, render};
use moody_model::*;
use std::sync::Arc;

const RATE: u32 = 48_000;

/// Noise that is the same on every run, so that a reversal shows in every sample.
fn noise(frames: usize, seed: u32) -> Vec<f32> {
    let mut x = 0x2545_f491_u32 ^ seed;
    (0..frames)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            ((x as f32 / u32::MAX as f32) * 2.0 - 1.0) * 0.5
        })
        .collect()
}

struct Song {
    project: Project,
    media: Media,
    source: SourceId,
    lane: LaneId,
}

impl Song {
    /// One track, and a source of `channels` channels at `rate`, 2 s long.
    fn new(rate: u32, channels: usize) -> Self {
        let mut project = Project::new();
        let source = SourceId::new();
        let audio: Vec<Vec<f32>> = (0..channels).map(|c| noise(rate as usize * 2, c as u32 + 1)).collect();
        let frames = audio[0].len() as u64;
        Op::AddSource(Source { id: source, path: String::new(), hash: String::new(), rate, channels: channels as u16, frames })
            .apply(&mut project)
            .unwrap();
        let mut media = Media::new();
        media.insert(source, Audio::new(rate, audio));
        let track = Track::new("Track");
        let lane = track.lanes[0].id;
        let slot = TrackSlot { parent: Parent::Root, index: 0 };
        Op::InsertTrack { slot, track }.apply(&mut project).unwrap();
        Self { project, media, source, lane }
    }

    fn put(&mut self, item: Item) {
        Op::InsertItem { lane: self.lane, item }.apply(&mut self.project).unwrap();
    }

    /// Left and right of an offline render from `from` to `to` at 48 kHz.
    fn render(&self, from: f64, to: f64) -> (Vec<f32>, Vec<f32>) {
        let plan = compile(&self.project, &self.media, RATE as f64, Quality::Offline, &mut KernelCache::default());
        let out = render(Arc::new(plan), from, to);
        (out.iter().step_by(2).copied().collect(), out.iter().skip(1).step_by(2).copied().collect())
    }
}

/// The largest difference between `a` and `b` reversed, leaving out `edge` frames at
/// each end, where the item's anti-click ramps are.
fn reversal_error(a: &[f32], b: &[f32], edge: usize) -> f32 {
    assert_eq!(a.len(), b.len());
    let n = a.len();
    (edge..n - edge).map(|i| (a[i] - b[n - 1 - i]).abs()).fold(0.0, f32::max)
}

#[test]
fn a_reversed_item_plays_the_forward_render_of_its_stretch_backwards() {
    // An item from 0.5 s to 1.5 s showing the source from 0.3 s, mono and stereo.
    for channels in [1, 2] {
        let mut song = Song::new(RATE, channels);
        let item = Item::new(song.source, 0.5, 1.0, 0.3);
        song.put(item.clone());
        let forward = song.render(0.5, 1.5);
        let mut reversed = item.clone();
        reversed.reversed = true;
        Op::SetItem(reversed).apply(&mut song.project).unwrap();
        let backward = song.render(0.5, 1.5);
        // 2 ms: the 1.5 ms anti-click ramps at the item's edges are where they are drawn.
        let edge = 96;
        assert_eq!(reversal_error(&forward.0, &backward.0, edge), 0.0, "left of {channels} channels");
        assert_eq!(reversal_error(&forward.1, &backward.1, edge), 0.0, "right of {channels} channels");
        // And it is the source itself, read backwards: its first frame is the stretch's last.
        let source = &song.media.get(song.source).unwrap().channels[0];
        let last = (0.3 * RATE as f64) as usize + RATE as usize - 1;
        assert_eq!(backward.0[edge], source[last - edge]);
        assert!(backward.0.iter().any(|x| x.abs() > 0.1));
    }
}

#[test]
fn a_resampled_reversed_item_is_the_reversed_forward_render() {
    // A 44.1 kHz source played at 48 kHz goes through the resampler both ways.
    let mut song = Song::new(44_100, 1);
    let item = Item::new(song.source, 0.25, 1.0, 0.5);
    song.put(item.clone());
    let forward = song.render(0.25, 1.25);
    Op::SetItem(Item { reversed: true, ..item }).apply(&mut song.project).unwrap();
    let backward = song.render(0.25, 1.25);
    // Reversed, the resampler reads the same places from the other side: equal but for
    // rounding in where they are.
    let error = reversal_error(&forward.0, &backward.0, 200);
    assert!(error < 1e-4, "{error}");
}

#[test]
fn reversing_twice_plays_as_before() {
    let mut song = Song::new(RATE, 2);
    let item = Item::new(song.source, 0.1, 1.2, 0.2);
    song.put(item.clone());
    let before = song.render(0.0, 1.5);
    Op::SetItem(Item { reversed: true, ..item.clone() }).apply(&mut song.project).unwrap();
    assert_ne!(song.render(0.0, 1.5), before);
    Op::SetItem(Item { reversed: false, ..item }).apply(&mut song.project).unwrap();
    assert_eq!(song.render(0.0, 1.5), before);
}

#[test]
fn fades_shape_the_reversed_sound_where_they_are_drawn() {
    let mut song = Song::new(RATE, 1);
    let mut item = Item::new(song.source, 0.0, 1.0, 0.5);
    item.reversed = true;
    item.fade_in = Fade { len: 0.25, shape: FadeShape::Linear, bend: 0.0 };
    song.put(item);
    let (left, _) = song.render(0.0, 1.0);
    let source = &song.media.get(song.source).unwrap().channels[0];
    let last = (1.5 * RATE as f64) as usize - 1;
    // Halfway through the fade the reversed source plays at half its level.
    let at = (0.125 * RATE as f64) as usize;
    let gain = left[at] / source[last - at];
    assert!((gain - 0.5).abs() < 1e-3, "{gain}");
    // After the fade it plays whole.
    let at = (0.5 * RATE as f64) as usize;
    assert!((left[at] - source[last - at]).abs() < 1e-6);
}

#[test]
fn the_pieces_of_a_split_reversed_item_play_as_the_whole_did() {
    let mut song = Song::new(RATE, 1);
    let mut item = Item::new(song.source, 0.2, 1.0, 0.4);
    item.reversed = true;
    song.put(item.clone());
    let whole = song.render(0.0, 1.4);
    let (left, right) = item.split_at(0.7);
    assert!(left.runs_into(&right), "the halves of a split carry on into each other");
    Op::SetItem(left).apply(&mut song.project).unwrap();
    song.put(right);
    // No anti-click ramp where they meet: they are one sound.
    assert_eq!(song.render(0.0, 1.4), whole);
}

#[test]
fn trimming_a_reversed_item_keeps_what_is_left_where_it_was() {
    let mut song = Song::new(RATE, 1);
    let mut item = Item::new(song.source, 0.2, 1.0, 0.4);
    item.reversed = true;
    song.put(item.clone());
    let whole = song.render(0.0, 1.4).0;
    // Both edges in by 0.1 s: what plays in between is unchanged.
    let trimmed = item.trimmed(2.0, 0.3, 1.1);
    assert_eq!((trimmed.start, trimmed.len), (0.3, 0.8));
    assert!((trimmed.offset().unwrap() - 0.5).abs() < 1e-12, "the end trimmed moves the offset; the start does not");
    Op::SetItem(trimmed).apply(&mut song.project).unwrap();
    let after = song.render(0.0, 1.4).0;
    let (a, b) = ((0.3 * RATE as f64) as usize + 96, (1.1 * RATE as f64) as usize - 96);
    assert_eq!(after[a..b], whole[a..b]);
    // Out as far as the source goes: its start is now at the item's end.
    let out = item.trimmed(2.0, 0.0, 5.0);
    assert!((out.end() - (item.end() + 0.4)).abs() < 1e-12 && (out.start - 0.0).abs() < 1e-12, "{out:?}");
    assert!((out.source_at(out.end()).unwrap() - 0.0).abs() < 1e-12);
}
