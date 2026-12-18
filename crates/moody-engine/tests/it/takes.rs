//! Takes of audio through the actions the window runs, checked in the offline render: what
//! is chosen is what is heard, an edit that should change nothing that is heard renders to
//! the same samples, and a cut that says nothing is not heard.

use moody_core::{Recorded, Session, add_recordings};
use moody_engine::{Audio, KernelCache, Media, Quality, compile, render};
use moody_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const RATE: u32 = 48_000;

struct Rig {
    s: Session,
    media: Media,
    track: TrackId,
}

impl Rig {
    fn new() -> Self {
        let mut s = Session::new(Project::new());
        let root = Parent::Root;
        let track = Track::new("Vocal");
        let id = track.id;
        s.edit("Set up", |t| t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track })).unwrap();
        Self { s, media: Media::new(), track: id }
    }

    /// A 20 s source that rises from `level` by 0.01 a second, so that every stretch of
    /// it is told from every other.
    fn source(&mut self, level: f32) -> Source {
        let id = SourceId::new();
        let frames = RATE as usize * 20;
        let channel = (0..frames).map(|i| level + i as f32 / RATE as f32 * 0.01).collect();
        self.media.insert(id, Audio::new(RATE, vec![channel]));
        Source { id, path: String::new(), hash: String::new(), rate: RATE, channels: 1, frames: frames as u64 }
    }

    /// A recording from `from` to `until`, its file beginning at the start of the song.
    fn record(&mut self, level: f32, from: f64, until: f64) -> ItemId {
        let source = self.source(level);
        let take = Recorded { track: self.track, source, file_start: 0.0, from, until };
        add_recordings(&mut self.s, vec![take]).unwrap()[0]
    }

    /// Two takes from 0 to 10 s, at 0.1 and at 0.2, each on its lane: the second plays.
    fn two_takes() -> Self {
        let mut rig = Self::new();
        rig.record(0.1, 0.0, 10.0);
        rig.record(0.2, 0.0, 10.0);
        rig
    }

    fn track(&self) -> &Track {
        self.s.project().track(self.track).unwrap()
    }

    fn lane(&self, n: usize) -> String {
        self.track().lanes[n].id.to_string()
    }

    fn run(&mut self, action: &str, args: Value) {
        self.s.run(action, args).unwrap_or_else(|e| panic!("{action}: {e}"));
    }

    fn swipe(&mut self, lane: usize, start: f64, end: f64) {
        self.run("lanes.activate", json!({ "lane": self.lane(lane), "start": start, "end": end }));
    }

    /// Each lane's items as (start, end, plays).
    fn shape(&self) -> Vec<Vec<(f64, f64, bool)>> {
        self.track().lanes.iter().map(|l| l.items.iter().map(|i| (i.start, i.end(), !i.mute)).collect()).collect()
    }

    /// The left channel of the first `secs` seconds.
    fn render(&self, secs: f64) -> Vec<f32> {
        let project = self.s.project();
        let plan = compile(project, &self.media, RATE as f64, Quality::Offline, &mut KernelCache::default());
        render(Arc::new(plan), 0.0, secs).iter().step_by(2).copied().collect()
    }
}

fn frame(secs: f64) -> usize {
    (secs * RATE as f64).round() as usize
}

/// What a take at `level` holds at `secs` of the song.
fn sample(level: f32, secs: f64) -> f32 {
    level + frame(secs) as f32 / RATE as f32 * 0.01
}

/// The first frame at which `a` and `b` differ by more than `tolerance`, in seconds.
fn differs(a: &[f32], b: &[f32], tolerance: f32) -> Option<f64> {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).position(|(x, y)| (x - y).abs() > tolerance).map(|i| i as f64 / RATE as f64)
}

#[test]
fn a_stretch_chosen_on_the_other_lane_is_what_is_heard_there_and_nothing_else_changes() {
    let mut rig = Rig::two_takes();
    let last = rig.render(11.0);
    assert!((last[frame(5.0)] - sample(0.2, 5.0)).abs() < 1e-6, "the last recording plays");
    rig.swipe(0, 4.0, 6.0);
    let chosen = rig.render(11.0);
    for secs in [4.01, 5.0, 5.99] {
        assert!((chosen[frame(secs)] - sample(0.1, secs)).abs() < 1e-6, "take 1 at {secs} s: {}", chosen[frame(secs)]);
    }
    // Outside the stretch, but for the ramps at its ends, every sample is as it was.
    let ramp = frame(0.002);
    assert_eq!(differs(&last[..frame(4.0) - ramp], &chosen[..frame(4.0) - ramp], 0.0), None);
    assert_eq!(differs(&last[frame(6.0) + ramp..], &chosen[frame(6.0) + ramp..], 0.0), None);
    // Chosen back, the cuts heal and the render is the same to the sample (C-8).
    rig.swipe(1, 4.0, 6.0);
    assert_eq!(rig.shape(), [[(0.0, 10.0, false)], [(0.0, 10.0, true)]]);
    assert_eq!(differs(&last, &rig.render(11.0), 0.0), None);
}

#[test]
fn a_cut_with_no_crossfade_is_sample_continuous_where_the_audio_carries_on() {
    let mut rig = Rig::two_takes();
    let whole = rig.render(11.0);
    // The swipe cuts both lanes at 4 and 6 s; a click on the second take's piece between
    // them makes it play again, and its lane stays in three pieces.
    rig.swipe(0, 4.0, 6.0);
    let under = rig.track().lanes[1].items[1].id;
    rig.run("lanes.choose", json!({ "item": under.to_string() }));
    assert_eq!(rig.shape()[1], [(0.0, 4.0, true), (4.0, 6.0, true), (6.0, 10.0, true)]);
    assert_eq!(differs(&whole, &rig.render(11.0), 0.0), None, "the cuts at 4 and 6 s are not heard");
    // A cut between two takes is a hard cut: a short ramp each side and nothing more.
    rig.swipe(0, 4.0, 6.0);
    let cut = rig.render(11.0);
    let ramp = frame(0.002);
    assert!((cut[frame(4.0) - ramp] - sample(0.2, 4.0 - 0.002)).abs() < 1e-6);
    assert!((cut[frame(4.0) + ramp] - sample(0.1, 4.0 + 0.002)).abs() < 1e-6);
    let dip = cut[frame(4.0) - ramp..frame(4.0) + ramp].iter().copied().fold(f32::INFINITY, f32::min);
    assert!(dip < 0.05, "the two ramps meet near silence: {dip}");
}

#[test]
fn a_crossfade_at_a_cut_is_both_pieces_over_the_overlap_and_a_cut_moved_moves_no_audio() {
    let mut rig = Rig::two_takes();
    rig.swipe(0, 4.0, 6.0);
    let cut = *rig.track().cuts().iter().find(|c| (c.at - 4.0).abs() < 1e-9).unwrap();
    let ends = json!({ "left": cut.left.to_string(), "right": cut.right.to_string() });
    let mut fade = ends.clone();
    fade["seconds"] = json!(0.2);
    rig.run("lanes.set_cut_fade", fade);
    let out = rig.render(11.0);
    // Equal power: at the cut both are at the root of a half.
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let both = half * sample(0.2, 4.0) + half * sample(0.1, 4.0);
    assert!((out[frame(4.0)] - both).abs() < 1e-4, "{} against {both}", out[frame(4.0)]);
    assert!((out[frame(3.89)] - sample(0.2, 3.89)).abs() < 1e-6 && (out[frame(4.11)] - sample(0.1, 4.11)).abs() < 1e-6);
    let step = out[frame(3.85)..frame(4.15)].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    assert!(step < 1e-3, "no jump through the crossfade: {step}");
    // Moved half a second later, with its crossfade: each take still plays its own time.
    let mut moved = ends;
    moved["to"] = json!(4.5);
    rig.run("lanes.move_cut", moved);
    let out = rig.render(11.0);
    assert!((out[frame(4.2)] - sample(0.2, 4.2)).abs() < 1e-6, "the second take plays on to the cut");
    assert!((out[frame(4.8)] - sample(0.1, 4.8)).abs() < 1e-6, "and the first from it, where it always was");
}

#[test]
fn nothing_fills_where_a_piece_is_muted_and_unmuting_it_brings_it_back() {
    let mut rig = Rig::two_takes();
    rig.swipe(0, 4.0, 6.0);
    let chosen = rig.render(11.0);
    let piece = rig.track().lanes[0].items[1].id;
    rig.s.view_mut().selection.items = [piece].into();
    rig.run("item.toggle_mute", Value::Null);
    let muted = rig.render(11.0);
    let ramp = frame(0.002);
    assert!(muted[frame(4.0) + ramp..frame(6.0) - ramp].iter().all(|v| *v == 0.0), "silence, whatever lies muted beneath");
    assert!((muted[frame(3.0)] - sample(0.2, 3.0)).abs() < 1e-6 && (muted[frame(7.0)] - sample(0.2, 7.0)).abs() < 1e-6);
    rig.run("item.toggle_mute", Value::Null);
    assert_eq!(differs(&chosen, &rig.render(11.0), 0.0), None);
}

#[test]
fn a_recording_over_a_crossfade_takes_its_reach_over() {
    let mut rig = Rig::new();
    rig.record(0.1, 0.0, 10.0);
    // A punch that ends 30 ms before the first take's piece begins again would leave a
    // sliver; its end is within the crossfade's reach, and is taken for it.
    rig.record(0.2, 4.0, 6.0);
    rig.record(0.4, 3.98, 5.97);
    let heard = rig.track().played(None);
    assert!(heard.iter().all(|p| p.item.len > 0.1), "no sliver plays: {:?}", rig.shape());
    let out = rig.render(11.0);
    assert!((out[frame(5.0)] - sample(0.4, 5.0)).abs() < 1e-6);
    assert!((out[frame(3.9)] - sample(0.1, 3.9)).abs() < 1e-6 && (out[frame(6.1)] - sample(0.1, 6.1)).abs() < 1e-6);
}

#[test]
fn a_tempo_change_leaves_what_is_heard_of_takes_that_keep_their_time() {
    for bpm in [60.0, 200.0] {
        let mut rig = Rig::two_takes();
        rig.swipe(0, 0.0, 5.0);
        rig.s.view_mut().selection.items = rig.track().items().map(|i| i.id).collect();
        rig.run("item.set_timebase", json!({ "timebase": "absolute" }));
        let (before, shape) = (rig.render(11.0), rig.shape());
        rig.run("tempo.set", json!({ "bpm": bpm }));
        assert_eq!(rig.shape(), shape, "every piece stays where its audio is");
        assert_eq!(differs(&before, &rig.render(11.0), 0.0), None, "at {bpm} bpm the same is heard");
    }
}
