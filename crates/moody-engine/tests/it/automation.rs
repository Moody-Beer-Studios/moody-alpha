//! Automation as heard (X-7): offline renders of a gain curve, pan, mute, a send's level
//! and a built-in's parameter, measured at several times against the lane; compensation for
//! latency before the fader; the same frames whatever the block size; and a lane held by a
//! touch while playing. Every render runs under the no-allocation check (`main.rs`).

use moody_engine::{Audio, Cmd, Drive, Engine, Fx, FxFactory, KernelCache, Media, Processor, Quality, Rack, builtin};
use moody_engine::{compile_in, render, sim};
use moody_model::*;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

const RATE: u32 = 48_000;
const SECS: f64 = 2.0;

/// Delays its input by a whole number of frames, and says so.
struct Late {
    line: Vec<[f32; 2]>,
    at: usize,
}

impl Fx for Late {
    fn prepare(&mut self, _: f64, _: usize) {}
    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            let [a, b] = std::mem::replace(&mut self.line[self.at], [*x, *y]);
            (*x, *y) = (a, b);
            self.at = (self.at + 1) % self.line.len();
        }
    }
    fn latency(&self) -> usize {
        self.line.len()
    }
    fn reset(&mut self) {
        self.line.fill([0.0; 2]);
    }
    fn set_param(&mut self, _: u32, _: f64) {}
}

fn factory() -> FxFactory {
    Rc::new(|slot: &FxSlot| {
        let FxKind::Builtin { name, params } = &slot.kind else { return None };
        match name.as_str() {
            "test.late" => Some(Box::new(Late { line: vec![[0.0; 2]; params["frames"] as usize], at: 0 }) as Box<dyn Fx>),
            _ => builtin(name).map(|b| b.make()),
        }
    })
}

/// A project of tracks that each play two seconds of a constant 1 on both sides.
struct Song {
    project: Project,
    media: Media,
    one: SourceId,
}

impl Song {
    fn new() -> Self {
        let mut song = Self { project: Project::new(), media: Media::new(), one: SourceId::new() };
        let frames = (SECS * RATE as f64) as usize;
        let source =
            Source { id: song.one, path: String::new(), hash: String::new(), rate: RATE, channels: 1, frames: frames as u64 };
        Op::AddSource(source).apply(&mut song.project).unwrap();
        song.media.insert(song.one, Audio::new(RATE, vec![vec![1.0; frames]]));
        song
    }

    fn track(&mut self, change: impl FnOnce(&mut Track)) -> TrackId {
        let mut track = Track::new("Track");
        change(&mut track);
        let (id, lane) = (track.id, track.lanes[0].id);
        let project = &self.project;
        let slot = TrackSlot { parent: Parent::Root, index: project.tracks.len() };
        Op::InsertTrack { slot, track }.apply(&mut self.project).unwrap();
        Op::InsertItem { lane, item: Item::new(self.one, 0.0, SECS, 0.0) }.apply(&mut self.project).unwrap();
        id
    }

    fn plan(&self) -> Arc<moody_engine::Plan> {
        let mut rack = Rack::new(factory());
        let mut kernels = KernelCache::default();
        Arc::new(compile_in(&self.project, &self.media, RATE as f64, Quality::Offline, &mut kernels, &mut rack))
    }

    /// Left and right, rendered from 0.
    fn render(&self) -> (Vec<f32>, Vec<f32>) {
        let out = render(self.plan(), 0.0, SECS);
        (out.iter().step_by(2).copied().collect(), out.iter().skip(1).step_by(2).copied().collect())
    }
}

fn lane(target: AutoTarget, points: &[(f64, f64)]) -> AutoLane {
    let mut lane = AutoLane::mix(target, "Lane");
    lane.points = points.iter().map(|(t, v)| AutoPoint::new(*t, *v)).collect();
    lane
}

fn frame(t: f64) -> usize {
    (t * RATE as f64).round() as usize
}

fn gain(db: f64) -> f32 {
    moody_dsp::db_to_gain(db)
}

#[test]
fn a_gain_curve_shapes_the_output_as_it_is_drawn() {
    let mut song = Song::new();
    let curve = lane(AutoTarget::Gain, &[(0.2, 0.0), (1.0, -24.0), (1.4, -60.0), (1.6, 6.0)]);
    let expected = curve.clone();
    song.track(|t| t.automation.lanes.push(curve));
    let (l, r) = song.render();
    for t in [0.1, 0.2, 0.5, 0.75, 1.0, 1.2, 1.5, 1.7] {
        let want = gain(expected.value_at(t).unwrap());
        let got = l[frame(t)];
        // Ramped from node to node, 64 frames apart: never further off than a node's step.
        assert!((got - want).abs() <= want * 0.01 + 1e-5, "at {t} s: {got} against {want}");
        assert_eq!(l[frame(t)], r[frame(t)]);
    }
    // No step anywhere is bigger than the curve's own slope over a node (the item's own
    // edges ramp in and out more steeply, so they are left out).
    let jump = l[frame(0.1)..frame(1.9)].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    assert!(jump < 0.01, "a jump of {jump}");
}

#[test]
fn a_bent_gain_segment_is_heard_as_the_curve_it_is_without_steps() {
    for bend in [0.8, -0.8] {
        let mut song = Song::new();
        let mut curve = lane(AutoTarget::Gain, &[(0.2, -60.0), (1.6, 0.0)]);
        curve.points[0] = curve.points[0].bent(bend);
        let (expected, mut straight) = (curve.clone(), curve.clone());
        straight.points[0].bend = 0.0;
        song.track(|t| t.automation.lanes.push(curve));
        let (l, _) = song.render();
        for t in [0.2, 0.25, 0.4, 0.9, 1.3, 1.55, 1.6, 1.8] {
            let want = gain(expected.value_at(t).unwrap());
            let got = l[frame(t)];
            assert!((got - want).abs() <= want * 0.01 + 1e-5, "bend {bend} at {t} s: {got} against {want}");
        }
        // It is the bend that is heard, not the line between the points.
        let (bent, line) = (l[frame(0.9)], gain(straight.value_at(0.9).unwrap()));
        assert!(if bend > 0.0 { bent > line * 1.5 } else { bent < line / 1.5 }, "bend {bend}: {bent} against {line}");
        // Taken at every node, as a straight one is: no step bigger than a node's slope.
        let jump = l[frame(0.1)..frame(1.9)].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        assert!(jump < 0.001, "bend {bend}: a jump of {jump}");
    }
}

#[test]
fn a_lane_that_is_off_plays_the_fader_instead() {
    let mut song = Song::new();
    song.track(|t| {
        t.props.gain_db = -6.0;
        t.automation.lanes.push(lane(AutoTarget::Gain, &[(0.0, -20.0)]));
        t.automation.mode = AutoMode::Off;
    });
    let (l, _) = song.render();
    assert!((l[frame(1.0)] - gain(-6.0)).abs() < 1e-5);
}

#[test]
fn a_bypassed_lane_plays_the_controls_own_value_and_a_touch_does_not_reach_it() {
    // The fader's lane.
    let mut song = Song::new();
    let mut curve = lane(AutoTarget::Gain, &[(0.0, -20.0)]);
    curve.bypass = true;
    let id = curve.id;
    let track = song.track(|t| {
        t.props.gain_db = -6.0;
        t.automation.mode = AutoMode::Touch;
        t.automation.lanes.push(curve);
    });
    let (l, _) = song.render();
    assert!((l[frame(1.0)] - gain(-6.0)).abs() < 1e-5, "{}", l[frame(1.0)]);
    let mut engine = Engine::simulated(Drive::Stepped);
    engine.set_project(&song.project, &song.media);
    engine.open().unwrap();
    engine.play();
    engine.touch(id, Some(-40.0));
    let heard = engine.advance_heard(0.1);
    assert!((heard[heard.len() - 2] - gain(-6.0)).abs() < 1e-5, "a pass does not write it: {}", heard[heard.len() - 2]);
    // Read again, it plays its points.
    let mut automation = song.project.track(track).unwrap().automation.clone();
    automation.lanes[0].bypass = false;
    Op::SetAutomation { owner: AutoOwner::Track(track), automation }.apply(&mut song.project).unwrap();
    let (l, _) = song.render();
    assert!((l[frame(1.0)] - gain(-20.0)).abs() < 1e-5, "{}", l[frame(1.0)]);

    // An fx's parameter stays where the document has it, and the file frozen with the
    // lane read no longer fits.
    let mut song = Song::new();
    let mut utility = FxSlot::new(FxKind::builtin("utility"));
    let FxKind::Builtin { params, .. } = &mut utility.kind else { unreachable!() };
    params.insert("gain".into(), -3.0);
    let target = AutoTarget::Param { fx: utility.id, param: "gain".into() };
    let track = song.track(|t| {
        t.props.fx.push(utility.clone());
        let mut lane = AutoLane::new(target, "Utility · Gain", Law::Linear, -60.0, 24.0);
        lane.points = vec![AutoPoint::new(0.0, -12.0)];
        t.automation.lanes.push(lane);
    });
    let key = moody_engine::freeze::key(&song.project, song.project.track(track).unwrap());
    let (l, _) = song.render();
    assert!((l[frame(1.0)] - gain(-12.0)).abs() < 1e-4, "{}", l[frame(1.0)]);
    let mut automation = song.project.track(track).unwrap().automation.clone();
    automation.lanes[0].bypass = true;
    Op::SetAutomation { owner: AutoOwner::Track(track), automation }.apply(&mut song.project).unwrap();
    let (l, _) = song.render();
    assert!((l[frame(1.0)] - gain(-3.0)).abs() < 1e-4, "{}", l[frame(1.0)]);
    assert_ne!(moody_engine::freeze::key(&song.project, song.project.track(track).unwrap()), key);
}

#[test]
fn pan_moves_the_sound_from_left_to_right() {
    let mut song = Song::new();
    song.track(|t| t.automation.lanes.push(lane(AutoTarget::Pan, &[(0.5, -1.0), (1.5, 1.0)])));
    let (l, r) = song.render();
    let at = |t: f64| (l[frame(t)], r[frame(t)]);
    assert_eq!(at(0.25), (1.0, 0.0));
    let (ml, mr) = at(1.0);
    assert!((ml - 1.0).abs() < 1e-3 && (mr - 1.0).abs() < 1e-3, "centred: {ml} {mr}");
    let (ql, qr) = at(1.25);
    assert!((ql - 0.5).abs() < 2e-3 && (qr - 1.0).abs() < 1e-3, "R50: {ql} {qr}");
    assert_eq!(at(1.75), (0.0, 1.0));
}

#[test]
fn a_mute_lane_silences_the_track_and_its_sends_between_its_points_without_a_click() {
    let mut song = Song::new();
    let fx_return = song.track(|_| {});
    // The return plays nothing of its own: only what the send brings.
    let item = song.project.track(fx_return).unwrap().lanes[0].items[0].id;
    Op::RemoveItem(item).apply(&mut song.project).unwrap();
    let send = Send::new(fx_return, -6.0);
    song.track(|t| {
        t.props.mute = true;
        t.props.sends.push(send.clone());
        t.automation.lanes.push(lane(AutoTarget::Mute, &[(0.0, 0.0), (0.5, 1.0), (1.5, 0.0)]));
    });
    let (l, _) = song.render();
    let heard = 1.0 + gain(-6.0);
    // The button says muted; the lane is what plays.
    assert!((l[frame(0.25)] - heard).abs() < 1e-4, "{}", l[frame(0.25)]);
    assert_eq!(l[frame(1.0)], 0.0, "muted, the send too");
    assert!((l[frame(1.75)] - heard).abs() < 1e-4);
    let jump = l.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    assert!(jump < heard / 32.0, "the switch is ramped over a node: {jump}");
}

#[test]
fn a_sends_level_follows_its_lane() {
    let mut song = Song::new();
    let fx_return = song.track(|_| {});
    let item = song.project.track(fx_return).unwrap().lanes[0].items[0].id;
    Op::RemoveItem(item).apply(&mut song.project).unwrap();
    // Before the fader, which is down.
    let send = Send { pre: true, ..Send::new(fx_return, FADER_FLOOR_DB) };
    let target = AutoTarget::Send { send: send.id };
    song.track(|t| {
        t.props.gain_db = FADER_FLOOR_DB;
        t.props.sends.push(send.clone());
        t.automation.lanes.push(lane(target, &[(0.5, -12.0), (1.5, 0.0)]));
    });
    let (l, _) = song.render();
    assert!((l[frame(0.25)] - gain(-12.0)).abs() < 1e-4, "{}", l[frame(0.25)]);
    assert!((l[frame(1.75)] - 1.0).abs() < 1e-4, "{}", l[frame(1.75)]);
}

#[test]
fn a_built_ins_parameter_follows_its_lane() {
    let mut song = Song::new();
    let utility = FxSlot::new(FxKind::builtin("utility"));
    let target = AutoTarget::Param { fx: utility.id, param: "gain".into() };
    song.track(|t| {
        t.props.fx.push(utility.clone());
        let mut lane = AutoLane::new(target, "Utility · Gain", Law::Linear, -60.0, 24.0);
        lane.points = vec![AutoPoint::new(0.0, -12.0), AutoPoint::new(0.8, -12.0), AutoPoint::new(1.2, 6.0)];
        t.automation.lanes.push(lane);
    });
    let (l, _) = song.render();
    assert!((l[frame(0.5)] - gain(-12.0)).abs() < 1e-4, "{}", l[frame(0.5)]);
    // The utility glides 20 ms behind what it is given.
    assert!((l[frame(1.5)] - gain(6.0)).abs() < 1e-4, "{}", l[frame(1.5)]);
    let mid = l[frame(1.0)];
    assert!(mid > gain(-6.0) && mid < gain(0.0), "on its way: {mid}");
}

#[test]
fn a_point_moves_the_sound_it_is_drawn_over_though_an_fx_before_the_fader_is_late() {
    let mut song = Song::new();
    // A tenth of a second late; the render drops it, so the song starts at its start.
    song.track(|t| {
        let late = BTreeMap::from([("frames".to_string(), (RATE / 10) as f64)]);
        t.props.fx.push(FxSlot::new(FxKind::Builtin { name: "test.late".into(), params: late }));
        t.automation.lanes.push(lane(AutoTarget::Mute, &[(0.0, 0.0), (1.0, 1.0)]));
    });
    let (l, _) = song.render();
    assert_eq!(l[frame(0.95)], 1.0);
    assert_eq!(l[frame(1.05)], 0.0, "muted where it was drawn, not a tenth earlier or later");
}

#[test]
fn the_master_fader_follows_its_lane() {
    let mut song = Song::new();
    song.track(|_| {});
    let mut props = song.project.props.clone();
    props.master.automation.lanes.push(lane(AutoTarget::Gain, &[(0.5, 0.0), (0.5, -20.0)]));
    Op::SetProject { props }.apply(&mut song.project).unwrap();
    let (l, _) = song.render();
    assert_eq!(l[frame(0.25)], 1.0);
    assert!((l[frame(1.0)] - gain(-20.0)).abs() < 1e-5);
}

#[test]
fn playback_in_blocks_of_any_size_plays_the_same_frames_as_a_render() {
    let mut song = Song::new();
    let utility = FxSlot::new(FxKind::builtin("utility"));
    let target = AutoTarget::Param { fx: utility.id, param: "width".into() };
    song.track(|t| {
        t.props.fx.push(utility.clone());
        t.automation.lanes.push(lane(AutoTarget::Gain, &[(0.0, -30.0), (1.9, 3.0)]));
        t.automation.lanes.push(lane(AutoTarget::Pan, &[(0.0, -0.7), (1.0, 0.4)]));
        let mut width = AutoLane::new(target, "Width", Law::Linear, 0.0, 200.0);
        width.points = vec![AutoPoint::new(0.3, 0.0), AutoPoint::new(1.3, 200.0)];
        t.automation.lanes.push(width);
    });
    let rendered = render(song.plan(), 0.0, SECS);
    let (mut processor, mut control) = Processor::new(song.plan());
    control.send(Cmd::Seek(0.0));
    control.send(Cmd::Play);
    let mut played = vec![0.0f32; rendered.len()];
    let mut at = 0;
    for size in [1usize, 37, 64, 129, 500, 1024, 7].iter().cycle() {
        let end = (at + size * 2).min(played.len());
        processor.process(&mut played[at..end], 2);
        at = end;
        if at == played.len() {
            break;
        }
    }
    assert_eq!(played, rendered);
}

#[test]
fn a_touched_lane_plays_the_value_held_at_once_and_its_points_again_when_let_go() {
    let mut song = Song::new();
    let curve = lane(AutoTarget::Gain, &[(0.0, 0.0)]);
    let id = curve.id;
    song.track(|t| {
        t.automation.mode = AutoMode::Touch;
        t.automation.lanes.push(curve);
    });
    let mut engine = Engine::simulated(Drive::Stepped);
    engine.set_project(&song.project, &song.media);
    engine.open().unwrap();
    engine.play();
    let heard = engine.advance_heard(0.1);
    assert_eq!(heard[heard.len() - 2], 1.0);
    engine.touch(id, Some(-20.0));
    let heard = engine.advance_heard(0.1);
    assert!((heard[heard.len() - 2] - gain(-20.0)).abs() < 1e-5);
    engine.touch(id, None);
    let heard = engine.advance_heard(0.1);
    assert_eq!(heard[heard.len() - 2], 1.0);
    assert_eq!(sim::RATE, RATE);
}

#[test]
fn a_freeze_holds_the_lanes_of_its_fx_and_leaves_its_fader_lanes_to_play_live() {
    let mut song = Song::new();
    let utility = FxSlot::new(FxKind::builtin("utility"));
    let width = AutoTarget::Param { fx: utility.id, param: "width".into() };
    let track = song.track(|t| {
        t.props.fx.push(utility.clone());
        t.automation.lanes.push(lane(AutoTarget::Gain, &[(0.0, -6.0)]));
    });
    let plain = moody_engine::freeze::key(&song.project, song.project.track(track).unwrap());
    let mut with_fx = song.project.track(track).unwrap().clone();
    let mut fx_lane = AutoLane::new(width, "Width", Law::Linear, 0.0, 200.0);
    fx_lane.points.push(AutoPoint::new(0.5, 50.0));
    with_fx.automation.lanes.push(fx_lane);
    // The fader's lane is not in the file; the fx's is.
    let mut without_gain = song.project.track(track).unwrap().clone();
    without_gain.automation.lanes.clear();
    assert_eq!(moody_engine::freeze::key(&song.project, &without_gain), plain);
    assert_ne!(moody_engine::freeze::key(&song.project, &with_fx), plain);
    let slot = TrackSlot { parent: Parent::Root, index: 0 };
    Op::RemoveTrack(track).apply(&mut song.project).unwrap();
    Op::InsertTrack { slot, track: with_fx }.apply(&mut song.project).unwrap();
    let dir = std::env::temp_dir();
    let job = moody_engine::freeze::job(&song.project, track, SourceId::new(), &dir, RATE, &song.media).unwrap();
    let lanes = &job.project.track(track).unwrap().automation.lanes;
    assert_eq!(lanes.len(), 1);
    assert!(lanes[0].target.fx().is_some());
}
