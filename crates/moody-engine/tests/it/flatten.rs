//! Flatten (C-5) in the offline render: the track plays the same after it as before, with
//! the pieces' levels, fades, crossfades, direction and stretch in the one new item, and
//! the track's fx, fader and pan still acting on it. Done as the window does it: planned by
//! `moody_core::flatten_plan`, rendered with the job of `moody_engine::flatten`, read back
//! and put in as one undo step by `moody_core::flatten`. No audio device is opened.
//!
//! The tolerance is `EXACT`, 2e-6 of full scale (−114 dB): the file is 32-bit float and is
//! read back at the engine's rate, so what is left is the rounding of one more multiply.

use moody_core::{Flattened, Recorded, Session, add_recordings, flatten, flatten_plan};
use moody_engine::render::{Outcome, Progress, run};
use moody_engine::{Audio, KernelCache, Media, Quality, Rack, compile, render};
use moody_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

const RATE: u32 = 48_000;
const EXACT: f32 = 2e-6;

struct Rig {
    s: Session,
    media: Media,
    track: TrackId,
    /// Whether the next recordings are mono.
    mono: bool,
}

/// Noise that never repeats, so that anything a frame out of line shows.
fn noise(secs: f64, seed: u32) -> Vec<f32> {
    let mut x = 0x2545_f491_u32 ^ seed.wrapping_mul(0x9e37_79b9);
    (0..(secs * RATE as f64) as usize)
        .map(|i| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            let swell = 0.3 + 0.7 * (i as f32 / RATE as f32 * 5.0).sin().abs();
            ((x as f32 / u32::MAX as f32) * 2.0 - 1.0) * 0.5 * swell
        })
        .collect()
}

impl Rig {
    fn new() -> Self {
        let mut s = Session::new(Project::new());
        let track = Track::new("Vocal");
        let id = track.id;
        s.edit("Set up", |t| t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 0 }, track })).unwrap();
        Self { s, media: Media::new(), track: id, mono: false }
    }

    /// A recording of stereo noise from `from` to `until`, its file beginning two seconds
    /// before it, so that it trims out and crossfades.
    fn record(&mut self, from: f64, until: f64) -> ItemId {
        let id = SourceId::new();
        let seed = self.s.project().sources.len() as u32 * 2 + 1;
        let secs = until - from + 4.0;
        let mut channels = vec![noise(secs, seed), noise(secs, seed + 1)];
        channels.truncate(if self.mono { 1 } else { 2 });
        let (frames, count) = (channels[0].len() as u64, channels.len() as u16);
        self.media.insert(id, Audio::new(RATE, channels));
        let source = Source { id, path: String::new(), hash: format!("n{seed}"), rate: RATE, channels: count, frames };
        let take = Recorded { track: self.track, source, file_start: from - 2.0, from, until };
        add_recordings(&mut self.s, vec![take]).unwrap()[0]
    }

    fn track(&self) -> &Track {
        self.s.project().track(self.track).unwrap()
    }

    fn run(&mut self, action: &str, args: Value) {
        self.s.run(action, args).unwrap_or_else(|e| panic!("{action}: {e}"));
    }

    fn swipe(&mut self, lane: usize, start: f64, end: f64) {
        let lane = self.track().lanes[lane].id.to_string();
        self.run("lanes.activate", json!({ "lane": lane, "start": start, "end": end }));
    }

    fn select(&mut self, ids: &[ItemId]) {
        self.s.view_mut().selection.items = ids.iter().copied().collect();
    }

    /// The pieces that play, by start.
    fn playing(&self) -> Vec<Item> {
        let mut items: Vec<Item> = self.track().items().filter(|i| !i.mute).cloned().collect();
        items.sort_by(|a, b| a.start.total_cmp(&b.start));
        items
    }

    /// Runs an action on one item.
    fn on(&mut self, item: ItemId, action: &str, args: Value) {
        self.select(&[item]);
        self.run(action, args);
    }

    /// Both channels of the first `secs` seconds, interleaved.
    fn render(&self, secs: f64) -> Vec<f32> {
        let plan = compile(self.s.project(), &self.media, RATE as f64, Quality::Offline, &mut KernelCache::default());
        render(Arc::new(plan), 0.0, secs)
    }

    /// Flattens the selection as the window does; the new items, or why not.
    fn flatten(&mut self) -> Result<Vec<ItemId>, String> {
        let plan = flatten_plan(&self.s).map_err(|e| e.to_string())?;
        let dir = tempfile::tempdir().unwrap();
        let mut files = Vec::new();
        for (n, f) in plan.audio.iter().enumerate() {
            let path = dir.path().join(format!("flat {n}.wav"));
            let job = moody_engine::flatten::job(self.s.project(), f.track, &f.flat, &path, RATE, &self.media)?;
            let compiled = Arc::new(job.compile(&mut Rack::new(moody_engine::builtins())));
            let mut out = Vec::new();
            run(&job, &compiled, &Progress::default(), &[], |_, r| out.push(r));
            assert_eq!(out[0].outcome, Outcome::Wrote, "{:?}", out[0]);
            let audio = Audio::load_wav(&out[0].path).unwrap();
            let id = SourceId::new();
            let frames = audio.frames() as u64;
            let channels = audio.channels.len() as u16;
            let source = Source { id, path: String::new(), hash: format!("f{id}"), rate: RATE, channels, frames };
            self.media.insert(id, audio);
            let offset = f.flat.start - moody_engine::flatten::span(&f.flat, RATE).0;
            files.push(Flattened { flatten: f.clone(), source, offset });
        }
        flatten(&mut self.s, &plan, files).map_err(|e| e.to_string())
    }

    /// Flattens the selection and checks that the first `secs` seconds sound as before.
    fn same_after(&mut self, secs: f64) -> Vec<ItemId> {
        let before = self.render(secs);
        let made = self.flatten().unwrap();
        let after = self.render(secs);
        let peak = before.iter().fold(0f32, |m, x| m.max(x.abs()));
        let (at, diff) = before
            .iter()
            .zip(&after)
            .map(|(a, b)| (a - b).abs())
            .enumerate()
            .fold((0, 0f32), |m, (i, d)| if d > m.1 { (i, d) } else { m });
        assert!(peak > 0.05, "something is heard: {peak}");
        assert!(diff <= EXACT, "before and after differ by {diff} at {:.4} s (peak {peak})", at as f64 / 2.0 / RATE as f64);
        made
    }

    /// Two takes from 1 to 9 s; the first plays from 3 to 5 and from 6 to 7, with a
    /// crossfade at 3 s, a level on one piece and fades on the first and the last.
    fn comped() -> Self {
        let mut rig = Self::new();
        rig.record(1.0, 9.0);
        rig.record(1.0, 9.0);
        rig.swipe(0, 3.0, 5.0);
        rig.swipe(0, 6.0, 7.0);
        let pieces = rig.playing();
        assert_eq!(pieces.len(), 5);
        let (left, right) = (pieces[0].id.to_string(), pieces[1].id.to_string());
        rig.run("lanes.set_cut_fade", json!({ "left": left, "right": right, "seconds": 0.08 }));
        rig.on(pieces[2].id, "item.set_gain", json!({ "db": -6.0 }));
        rig.on(pieces[0].id, "item.set_fade_in", json!({ "seconds": 0.3 }));
        rig.on(pieces[4].id, "item.set_fade_out", json!({ "seconds": 0.5, "shape": "s_curve" }));
        rig
    }

    fn select_all(&mut self) {
        let ids: Vec<ItemId> = self.track().items().map(|i| i.id).collect();
        self.select(&ids);
    }
}

fn fx(name: &str, params: &[(&str, f64)]) -> FxSlot {
    let params: BTreeMap<String, f64> = params.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    FxSlot::new(FxKind::Builtin { name: name.into(), params })
}

#[test]
fn a_comp_flattened_is_one_item_on_one_lane_that_sounds_as_the_comp_did() {
    let mut rig = Rig::comped();
    rig.select_all();
    let made = rig.same_after(10.0);
    let track = rig.track();
    assert_eq!(track.lanes.len(), 1, "the takes under it are gone, and their lane");
    let items = &track.lanes[0].items;
    assert_eq!(items.len(), 1);
    let item = &items[0];
    assert_eq!(made, [item.id]);
    assert!((item.start - 1.0).abs() < 1e-9 && (item.end() - 9.0).abs() < 1e-9, "{} to {}", item.start, item.end());
    assert!(!item.mute && item.gain_db == 0.0 && !item.rendered);
    // The outer fades are the item's own, so they are not heard twice and can be changed.
    assert!((item.fade_in.len - 0.3).abs() < 1e-9, "{:?}", item.fade_in);
    assert!((item.fade_out.len - 0.5).abs() < 1e-9 && item.fade_out.shape == FadeShape::SCurve, "{:?}", item.fade_out);
    assert_eq!(rig.s.view().selection.items, made.iter().copied().collect());
    assert_eq!(rig.s.undo_title(), Some("Flatten items"));
}

#[test]
fn mono_takes_flatten_to_a_mono_file_that_sounds_as_they_did_on_a_panned_track() {
    let mut rig = Rig::new();
    rig.mono = true;
    rig.record(0.0, 4.0);
    rig.record(1.0, 3.0);
    rig.swipe(0, 1.5, 2.5);
    rig.s.view_mut().selection.tracks = [rig.track].into_iter().collect();
    rig.run("track.set_pan", json!({ "pan": 1.0 }));
    rig.select_all();
    let made = rig.same_after(4.5);
    let source = rig.s.project().item(made[0]).unwrap().item.source().unwrap();
    assert_eq!(rig.s.project().source(source).unwrap().channels, 1, "the file is mono, as the takes were");
    // One stereo take among them, and the file is stereo.
    rig.mono = false;
    rig.record(1.0, 3.0);
    rig.select_all();
    let made = rig.same_after(4.5);
    let source = rig.s.project().item(made[0]).unwrap().item.source().unwrap();
    assert_eq!(rig.s.project().source(source).unwrap().channels, 2);
}

#[test]
fn undo_of_a_flatten_brings_the_pieces_and_the_takes_back() {
    let mut rig = Rig::comped();
    rig.select_all();
    let (before, heard) = (rig.track().clone(), rig.render(10.0));
    rig.flatten().unwrap();
    assert!(rig.s.undo());
    assert_eq!(rig.track().lanes, before.lanes);
    assert_eq!(rig.render(10.0), heard);
    assert!(rig.s.redo());
    assert_eq!(rig.track().lanes.len(), 1);
}

#[test]
fn the_fx_fader_pan_and_polarity_of_the_track_act_on_the_flattened_item_as_on_the_pieces() {
    let mut rig = Rig::comped();
    let mut props = rig.track().props.clone();
    props.fx = vec![fx("compressor", &[("threshold", -24.0), ("ratio", 6.0)]), fx("reverb", &[("decay", 0.6)])];
    (props.gain_db, props.pan, props.phase) = (-4.0, -0.3, true);
    let id = rig.track;
    rig.s.edit("Chain", |t| t.apply(Op::SetTrack { id, props })).unwrap();
    rig.select_all();
    rig.same_after(11.0);
}

#[test]
fn reversed_stretched_and_off_the_sample_grid_pieces_flatten_to_what_they_played() {
    let mut rig = Rig::new();
    let a = rig.record(0.500_013, 2.300_007);
    let b = rig.record(2.300_007, 4.100_011);
    let c = rig.record(4.6, 6.0);
    rig.on(a, "item.toggle_reverse", json!({}));
    rig.on(b, "item.set_gain", json!({ "db": 3.5 }));
    rig.on(c, "item.set_stretch", json!({ "ratio": 1.25 }));
    rig.select(&[a, b, c]);
    let made = rig.same_after(8.0);
    let item = rig.track().items().find(|i| i.id == made[0]).unwrap().clone();
    assert!((item.start - 0.500_013).abs() < 1e-9, "{}", item.start);
    assert!(!item.reversed && item.warp.is_empty(), "the file holds the sound; the item plays it plainly");
    assert_eq!(rig.track().items().count(), 1, "one item, with silence where there was a gap");
}

#[test]
fn a_piece_that_crossfades_with_one_left_out_keeps_that_crossfade() {
    let mut rig = Rig::comped();
    let pieces = rig.playing();
    // From the second piece on: the first, which fades into it, stays as it is.
    let ids: Vec<ItemId> = pieces[1..].iter().map(|i| i.id).collect();
    rig.select(&ids);
    let made = rig.same_after(10.0);
    let track = rig.track();
    let cuts = track.cuts();
    assert!(cuts.iter().any(|c| c.left == pieces[0].id && c.right == made[0] && (c.fade - 0.08).abs() < 1e-6), "{cuts:?}");
    // The muted rest of the first piece's take lies wholly under the new item and went; the
    // muted piece under the first piece is not under it and stays.
    let muted: Vec<(f64, f64)> = track.items().filter(|i| i.mute).map(|i| (i.start, i.end())).collect();
    assert_eq!(muted.len(), 1, "{muted:?}");
    assert!(muted[0].1 < 3.1, "{muted:?}");
}

#[test]
fn a_flatten_is_refused_where_something_else_plays_among_the_selected_pieces() {
    let mut rig = Rig::comped();
    let pieces = rig.playing();
    let before = rig.track().clone();
    // The first and the last piece: the three between them play too.
    rig.select(&[pieces[0].id, pieces[4].id]);
    let why = rig.flatten().unwrap_err();
    assert!(why.contains("something else plays among the selected pieces of “Vocal”"), "{why}");
    assert_eq!(rig.track().lanes, before.lanes);
    // Muted pieces alone play nothing.
    let muted: Vec<ItemId> = rig.track().items().filter(|i| i.mute).map(|i| i.id).collect();
    rig.select(&muted);
    assert!(rig.flatten().unwrap_err().contains("nothing of the selection plays"));
    rig.select(&[]);
    assert!(rig.flatten().unwrap_err().contains("select the pieces to flatten"));
}

#[test]
fn a_frozen_track_refuses_to_be_flattened() {
    let mut rig = Rig::comped();
    let mut props = rig.track().props.clone();
    props.freeze = Some(Freeze::new(SourceId::new(), "k"));
    let id = rig.track;
    rig.s.edit("Freeze", |t| t.apply(Op::SetTrack { id, props })).unwrap();
    rig.select_all();
    let why = rig.flatten().unwrap_err();
    assert!(why.contains("“Vocal” is frozen"), "{why}");
}

#[test]
fn a_piece_inside_another_flattens_with_it_and_the_outer_one_comes_back_after_it() {
    let mut rig = Rig::new();
    let outer = rig.record(1.0, 6.0);
    let inner = rig.record(2.5, 3.5);
    // Both play: the recording landed, and the outer one is unmuted again as a whole.
    let muted: Vec<ItemId> = rig.track().items().filter(|i| i.mute).map(|i| i.id).collect();
    for id in muted {
        let found = rig.track().items().find(|i| i.id == id).unwrap().clone();
        rig.s.edit("Unmute", |t| t.apply(Op::SetItem(Item { mute: false, ..found }))).unwrap();
    }
    assert!(rig.track().items().all(|i| !i.mute));
    let _ = (outer, inner);
    rig.select_all();
    rig.same_after(7.0);
    assert_eq!(rig.track().items().count(), 1);
}

#[test]
fn a_piece_cut_short_under_a_long_crossfade_flattens_to_what_played() {
    let mut rig = Rig::new();
    let a = rig.record(1.0, 6.0);
    let b = rig.record(3.0, 8.0);
    let c = rig.record(4.0, 5.0);
    // All three play as they were recorded: the first fades into the second over three
    // seconds, and the third is heard inside the second while the first still fades out.
    let (id, mut lanes) = (rig.track, rig.track().lanes.clone());
    let mut all: Vec<Item> = lanes.iter().flat_map(|l| l.items.clone()).collect();
    let source = |id: ItemId| all.iter().find(|i| i.id == id).unwrap().source().unwrap();
    let whole = [(source(a), 1.0, 5.0), (source(b), 3.0, 5.0), (source(c), 4.0, 1.0)];
    all = whole.iter().map(|(source, start, len)| Item::new(*source, *start, *len, 2.0)).collect();
    lanes.truncate(3);
    assert_eq!(lanes.len(), 3);
    for (lane, item) in lanes.iter_mut().zip(all) {
        lane.items = vec![item];
    }
    let was = rig.track().lanes.clone();
    rig.s
        .edit("Pile up", |t| {
            for item in was.iter().flat_map(|l| &l.items) {
                t.apply(Op::RemoveItem(item.id))?;
            }
            for lane in &lanes {
                t.apply(Op::InsertItem { lane: lane.id, item: lane.items[0].clone() })?;
            }
            Ok(())
        })
        .unwrap();
    let _ = id;
    let heard: Vec<(f64, f64)> = rig.track().played(None).iter().map(|p| (p.item.start, p.item.end())).collect();
    assert_eq!(heard, [(1.0, 6.0), (3.0, 4.0), (4.0, 5.0), (5.0, 8.0)]);
    rig.select_all();
    rig.same_after(9.0);
    assert_eq!(rig.track().items().count(), 1);
}
