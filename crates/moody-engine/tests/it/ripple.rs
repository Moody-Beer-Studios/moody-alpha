//! Range operations as heard (D-5): an offline render of the song after deleting a stretch of
//! time is the render before it with that stretch taken out, sample for sample away from
//! the cut, where the pieces get the split's anti-click ramp.

use moody_core::Session;
use moody_engine::{Audio, KernelCache, Media, Quality, Rack, builtins, compile_in, render};
use moody_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const RATE: u32 = 48_000;

/// A song of two tracks of a signal that never repeats, one with a gain curve, and the
/// media to play it.
fn song() -> (Session, Media) {
    let frames = 12 * RATE as usize;
    let signal: Vec<f32> =
        (0..frames).map(|n| (n as f32 * 0.01).sin() * 0.4 + (n as f32 * 0.0371).sin() * 0.2 + (n % 97) as f32 * 1e-3).collect();
    let source =
        Source { id: SourceId::new(), path: String::new(), hash: String::new(), rate: RATE, channels: 1, frames: frames as u64 };
    let mut media = Media::new();
    media.insert(source.id, Audio::new(RATE, vec![signal]));
    let mut s = Session::new(Project::new());
    let root = Parent::Root;
    let (a, mut b) = (Track::new("A"), Track::new("B"));
    let mut lane = AutoLane::mix(AutoTarget::Gain, "Gain");
    lane.points = vec![AutoPoint::new(0.0, -12.0), AutoPoint::new(10.0, 0.0)];
    b.automation.lanes.push(lane);
    let (al, bl) = (a.lanes[0].id, b.lanes[0].id);
    let mut quiet = Item::new(source.id, 1.0, 6.0, 2.0);
    quiet.gain_db = -6.0;
    s.edit("Set up", |t| {
        t.apply(Op::AddSource(source.clone()))?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track: a })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 1 }, track: b })?;
        t.apply(Op::InsertItem { lane: al, item: Item::new(source.id, 0.0, 10.0, 0.0) })?;
        t.apply(Op::InsertItem { lane: bl, item: quiet })
    })
    .unwrap();
    (s, media)
}

fn rendered(s: &Session, media: &Media, secs: f64) -> Vec<f32> {
    let project = s.project();
    let mut rack = Rack::new(builtins());
    let mut kernels = KernelCache::default();
    let plan = compile_in(project, media, RATE as f64, Quality::Offline, &mut kernels, &mut rack);
    render(Arc::new(plan), 0.0, secs)
}

#[test]
fn a_render_after_deleting_time_is_the_render_before_with_that_stretch_taken_out() {
    let (mut s, media) = song();
    let before = rendered(&s, &media, 10.0);
    s.run("range.set", json!({ "start": 3.0, "end": 5.0 })).unwrap();
    s.run("range.delete_time", Value::Null).unwrap();
    let after = rendered(&s, &media, 8.0);
    let frame = |secs: f64| (secs * RATE as f64).round() as usize * 2;
    // The pieces either side of the cut ramp in and out over 1.5 ms; the gain is set every 64 frames.
    let margin = 256 * 2;
    let cut = frame(3.0);
    let shift = frame(2.0);
    let mut worst = 0.0f32;
    for n in (0..cut - margin).chain(cut + margin..frame(8.0)) {
        let was = if n < cut { before[n] } else { before[n + shift] };
        worst = worst.max((after[n] - was).abs());
    }
    assert!(worst < 1e-6, "off by {worst}");
    assert!(before[cut..cut + margin].iter().any(|x| x.abs() > 0.1), "there is sound at the cut to compare");
}

/// The song with track A's item replaced by two reversed ones, one across each edge of
/// 3..5 s, so a cut that forgets the direction is heard.
fn reversed_song() -> (Session, Media) {
    let (mut s, media) = song();
    let source = s.project().sources[0].id;
    let lane = s.project().tracks[0].lanes[0].id;
    let old = s.project().tracks[0].lanes[0].items[0].id;
    let mut first = Item::new(source, 1.0, 3.0, 0.5);
    first.reversed = true;
    let mut second = Item::new(source, 4.5, 3.5, 4.0);
    second.reversed = true;
    second.sensitivity = Some(0.3);
    s.edit("Reverse", |t| {
        t.apply(Op::RemoveItem(old))?;
        t.apply(Op::InsertItem { lane, item: first })?;
        t.apply(Op::InsertItem { lane, item: second })
    })
    .unwrap();
    (s, media)
}

/// The largest difference between `after` and what `before` sounds like with `f` mapping
/// each frame of `after` to one of `before` (None: not compared), stereo frames.
fn worst(before: &[f32], after: &[f32], f: impl Fn(usize) -> Option<usize>) -> f32 {
    (0..after.len() / 2)
        .filter_map(|n| f(n).map(|m| (n, m)))
        .flat_map(|(n, m)| [(after[2 * n] - before[2 * m]).abs(), (after[2 * n + 1] - before[2 * m + 1]).abs()])
        .fold(0.0, f32::max)
}

#[test]
fn reversed_items_across_the_edges_of_a_deleted_range_play_what_they_did_on_either_side() {
    let (mut s, media) = reversed_song();
    let before = rendered(&s, &media, 10.0);
    s.run("range.set", json!({ "start": 3.0, "end": 5.0 })).unwrap();
    s.run("range.delete_time", Value::Null).unwrap();
    let after = rendered(&s, &media, 8.0);
    let at = |secs: f64| (secs * RATE as f64).round() as usize;
    let (cut, shift, margin) = (at(3.0), at(2.0), 256);
    let off = worst(&before, &after, |n| match n {
        n if n + margin < cut => Some(n),
        n if n > cut + margin => Some(n + shift),
        _ => None,
    });
    assert!(off < 1e-6, "off by {off}");
    let items = &s.project().tracks[0].lanes[0].items;
    assert!(items.iter().all(|i| i.reversed), "the pieces stay reversed");
    assert!(items.iter().any(|i| i.sensitivity == Some(0.3)), "and keep their sensitivity");
}

#[test]
fn reversed_items_cut_and_pasted_back_and_duplicated_sound_as_they_did() {
    let (mut s, media) = reversed_song();
    let before = rendered(&s, &media, 10.0);
    let at = |secs: f64| (secs * RATE as f64).round() as usize;
    let margin = 256;
    let near = |n: usize, edges: &[usize]| edges.iter().any(|e| n + margin > *e && n < e + margin);

    s.run("range.set", json!({ "start": 3.0, "end": 5.0 })).unwrap();
    s.run("range.cut", Value::Null).unwrap();
    s.view_mut().cursor = 3.0;
    s.run("range.paste", Value::Null).unwrap();
    let pasted = rendered(&s, &media, 10.0);
    let off = worst(&before, &pasted, |n| (!near(n, &[at(3.0), at(5.0)])).then_some(n));
    assert!(off < 1e-6, "cut and pasted back: off by {off}");

    // The same signal again, in a source of its own.
    let (mut s, media) = reversed_song();
    s.run("range.set", json!({ "start": 3.0, "end": 5.0 })).unwrap();
    s.run("range.duplicate", Value::Null).unwrap();
    let doubled = rendered(&s, &media, 12.0);
    let off = worst(&before, &doubled, |n| match n {
        n if near(n, &[at(3.0), at(5.0), at(7.0)]) => None,
        n if n < at(5.0) => Some(n),
        n => Some(n - at(2.0)),
    });
    assert!(off < 1e-6, "duplicated: off by {off}");
}

/// The song with track A's item replaced by two warped ones (D-10), one across each edge of
/// 3..5 s, each with a marker inside that makes it play faster, then slower.
fn warped_song() -> (Session, Media) {
    let (mut s, media) = song();
    let source = s.project().sources[0].id;
    let lane = s.project().tracks[0].lanes[0].id;
    let old = s.project().tracks[0].lanes[0].items[0].id;
    let mut first = Item::new(source, 1.0, 3.0, 0.5);
    first.warp = Warp(vec![WarpMarker { at: 0.5, src: 0.5 }, WarpMarker { at: 1.7, src: 2.2 }, WarpMarker { at: 3.5, src: 3.5 }]);
    let mut second = Item::new(source, 4.5, 3.5, 4.0);
    second.warp =
        Warp(vec![WarpMarker { at: 4.0, src: 4.0 }, WarpMarker { at: 6.0, src: 5.2 }, WarpMarker { at: 7.5, src: 7.5 }]);
    s.edit("Warp", |t| {
        t.apply(Op::RemoveItem(old))?;
        t.apply(Op::InsertItem { lane, item: first })?;
        t.apply(Op::InsertItem { lane, item: second })
    })
    .unwrap();
    (s, media)
}

#[test]
fn warped_items_across_the_edges_of_a_deleted_range_play_what_they_did_on_either_side() {
    let (mut s, media) = warped_song();
    let before = rendered(&s, &media, 10.0);
    s.run("range.set", json!({ "start": 3.0, "end": 5.0 })).unwrap();
    s.run("range.delete_time", Value::Null).unwrap();
    let after = rendered(&s, &media, 8.0);
    let at = |secs: f64| (secs * RATE as f64).round() as usize;
    let (cut, shift, margin) = (at(3.0), at(2.0), 256);
    let off = worst(&before, &after, |n| match n {
        n if n + margin < cut => Some(n),
        n if n > cut + margin => Some(n + shift),
        _ => None,
    });
    assert!(off < 1e-6, "off by {off}");
    let items = &s.project().tracks[0].lanes[0].items;
    assert!(items.len() == 2 && items.iter().all(|i| !i.warp.is_empty()), "both pieces keep their maps");
    // Undone, it is the song it was.
    s.undo();
    assert_eq!(rendered(&s, &media, 10.0), before);
}

#[test]
fn warped_items_cut_pasted_duplicated_and_copied_sound_as_they_did() {
    let (mut s, media) = warped_song();
    let before = rendered(&s, &media, 10.0);
    let at = |secs: f64| (secs * RATE as f64).round() as usize;
    let margin = 256;
    let near = |n: usize, edges: &[usize]| edges.iter().any(|e| n + margin > *e && n < e + margin);

    s.run("range.set", json!({ "start": 3.0, "end": 5.0 })).unwrap();
    s.run("range.cut", Value::Null).unwrap();
    s.view_mut().cursor = 3.0;
    s.run("range.paste", Value::Null).unwrap();
    let pasted = rendered(&s, &media, 10.0);
    let off = worst(&before, &pasted, |n| (!near(n, &[at(3.0), at(5.0)])).then_some(n));
    assert!(off < 1e-6, "cut and pasted back: off by {off}");
    s.undo();
    s.undo();

    // The stretch twice: 3..5 s again from 5 s, the rest two seconds later.
    s.run("range.set", json!({ "start": 3.0, "end": 5.0 })).unwrap();
    s.run("range.duplicate", Value::Null).unwrap();
    let doubled = rendered(&s, &media, 12.0);
    let off = worst(&before, &doubled, |n| match n {
        n if near(n, &[at(3.0), at(5.0), at(7.0)]) => None,
        n if n < at(5.0) => Some(n),
        n if n < at(7.0) => Some(n - at(2.0)),
        n => Some(n - at(2.0)),
    });
    assert!(off < 1e-6, "duplicated: off by {off}");
    s.undo();

    // A copy of an item by itself, later on an empty stretch of the other track's time.
    let first = s.project().tracks[0].lanes[0].items[0].id;
    s.view_mut().selection.items = [first].into();
    s.run("item.duplicate_to", json!({ "seconds": 9.0 })).unwrap();
    let alone = |project: &Project, keep: usize| -> Vec<f32> {
        let mut p = project.clone();
        let track = &mut p.tracks;
        track.truncate(1);
        let item = track[0].lanes[0].items[keep].clone();
        track[0].lanes[0].items = vec![item];
        let mut rack = Rack::new(builtins());
        let mut kernels = KernelCache::default();
        let plan = compile_in(&p, &media, RATE as f64, Quality::Offline, &mut kernels, &mut rack);
        render(Arc::new(plan), 0.0, 14.0)
    };
    let project = s.project().clone();
    let items = &project.tracks[0].lanes[0].items;
    let copy = items.iter().position(|i| i.start >= 9.0).expect("the copy");
    let original = items.iter().position(|i| i.id == first).unwrap();
    let (x, y) = (alone(&project, original), alone(&project, copy));
    let off = worst(&x, &y, |n| (n >= at(10.0) && n < at(13.0)).then(|| n - at(9.0)));
    assert!(off < 1e-6, "a copy plays through the same map: off by {off}");
}
