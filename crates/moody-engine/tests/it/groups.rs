//! Edit groups (D-7) as they are heard: two tracks of an edit group playing the same file,
//! one with its polarity inverted, cancel to silence; after a long run of edits made on
//! either of them, they still do. That is what keeping phase means.

use moody_core::Session;
use moody_engine::{Audio, KernelCache, Media, Quality, compile, render};
use moody_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const RATE: u32 = 48_000;

fn noise(frames: usize) -> Vec<f32> {
    let mut x = 0x2545_f491_u32;
    (0..frames)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            ((x as f32 / u32::MAX as f32) * 2.0 - 1.0) * 0.5
        })
        .collect()
}

struct Pair {
    s: Session,
    media: Media,
    a: TrackId,
    b: TrackId,
}

/// Tracks A and B, B's polarity inverted, each with an item from 1 to 9 s of the same 20 s
/// file of noise, grouped.
fn pair() -> Pair {
    let mut s = Session::new(Project::new());
    let root = Parent::Root;
    let audio = noise(RATE as usize * 20);
    let source = Source {
        id: SourceId::new(),
        path: String::new(),
        hash: String::new(),
        rate: RATE,
        channels: 1,
        frames: audio.len() as u64,
    };
    let mut media = Media::new();
    media.insert(source.id, Audio::new(RATE, vec![audio]));
    let (a, mut b) = (Track::new("A"), Track::new("B"));
    b.props.phase = true;
    let ids = (a.id, b.id);
    let lanes = [a.lanes[0].id, b.lanes[0].id];
    let id = source.id;
    s.edit("Set up", |t| {
        t.apply(Op::AddSource(source))?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track: a })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 1 }, track: b })?;
        for lane in lanes {
            t.apply(Op::InsertItem { lane, item: Item::new(id, 1.0, 8.0, 0.5) })?;
        }
        Ok(())
    })
    .unwrap();
    s.view_mut().selection.tracks = [ids.0, ids.1].into();
    s.run("group.toggle", Value::Null).unwrap();
    Pair { s, media, a: ids.0, b: ids.1 }
}

impl Pair {
    /// The loudest sample of an offline render of the mix from 0 to 20 s.
    fn loudest(&self) -> f32 {
        let project = self.s.project();
        let plan = compile(project, &self.media, RATE as f64, Quality::Offline, &mut KernelCache::default());
        render(Arc::new(plan), 0.0, 20.0).into_iter().map(f32::abs).fold(0.0, f32::max)
    }

    fn items(&self, track: TrackId) -> Vec<Item> {
        self.s.project().track(track).unwrap().lanes[0].items.clone()
    }
}

struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn between(&mut self, a: f64, b: f64) -> f64 {
        a + (self.next() % 1_000_000) as f64 / 1_000_000.0 * (b - a)
    }
}

#[test]
fn two_grouped_tracks_in_opposite_polarity_stay_silent_through_a_long_run_of_edits() {
    let mut p = pair();
    assert!(p.loudest() < 1e-6, "they cancel to begin with");
    let mut dice = Dice(0x51_7cc1_b727_220a);
    for _ in 0..200 {
        let track = if dice.below(2) == 0 { p.a } else { p.b };
        let items = p.items(track);
        if items.is_empty() {
            break;
        }
        let item = items[dice.below(items.len())].clone();
        let selection = &mut p.s.view_mut().selection;
        selection.items = [item.id].into();
        let (action, args) = match dice.below(10) {
            0 | 1 => ("item.move_by", json!({ "seconds": dice.between(-0.5, 0.5) })),
            2 => ("item.trim_by", json!({ "start": dice.between(-0.2, 0.4), "end": dice.between(-0.4, 0.2) })),
            3 | 4 => ("item.split_at", json!({ "seconds": dice.between(item.start, item.end()) })),
            5 => ("item.slip_by", json!({ "seconds": dice.between(-0.1, 0.1) })),
            6 => ("item.set_fade_in", json!({ "seconds": dice.between(0.0, 0.3) })),
            7 => ("item.set_fade_out", json!({ "seconds": dice.between(0.0, 0.3), "shape": "linear" })),
            8 if items.len() > 3 => ("item.delete", Value::Null),
            _ => ("item.duplicate", Value::Null),
        };
        _ = p.s.run(action, args);
    }
    assert!(p.items(p.a).len() > 5, "the run left a good many items: {}", p.items(p.a).len());
    let loudest = p.loudest();
    assert!(loudest < 1e-6, "the sum of the two is silent to rounding, but peaks at {loudest}");

    // The same with B a sample late is far from silent: the test hears a slip of one sample.
    p.s.run("group.toggle_suspended", Value::Null).unwrap();
    let on_b = p.items(p.b).iter().map(|i| i.id).collect();
    p.s.view_mut().selection.items = on_b;
    p.s.run("item.move_by", json!({ "seconds": 1.0 / RATE as f64 })).unwrap();
    assert!(p.loudest() > 0.1, "a sample apart, the noise no longer cancels");
}
