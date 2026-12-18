//! Automation (X-7): lanes added by what they move, points added, moved, written and
//! deleted, a track's mode, each one undo step; lanes that follow their items and their fx;
//! a frozen track's; and documents with and without automation through the file.

use moody_core::{Error, PluginParam, Session};
use moody_model::*;
use serde_json::{Value, json};

/// Track "A" with a utility and a send to "B", selected, and an item on A from 1 to 2 s.
fn session() -> (Session, TrackId, TrackId, FxId, SendId) {
    let mut s = Session::new(Project::new());
    let root = Parent::Root;
    let (mut a, b) = (Track::new("A"), Track::new("B"));
    let fx = FxSlot::new(FxKind::builtin("utility"));
    let fx_id = fx.id;
    a.props.fx.push(fx);
    let send = Send::new(b.id, -6.0);
    let send_id = send.id;
    a.props.sends.push(send);
    let (ids, lane) = ([a.id, b.id], a.lanes[0].id);
    let source =
        Source { id: SourceId::new(), path: "x.wav".into(), hash: "h".into(), rate: 48_000, channels: 1, frames: 480_000 };
    let item = Item::new(source.id, 1.0, 1.0, 0.0);
    s.edit("Set up", |t| {
        t.apply(Op::AddSource(source))?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track: b })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track: a })?;
        t.apply(Op::InsertItem { lane, item })
    })
    .unwrap();
    s.view_mut().selection.tracks = [ids[0]].into();
    (s, ids[0], ids[1], fx_id, send_id)
}

fn automation(s: &Session, id: TrackId) -> Automation {
    s.project().track(id).unwrap().automation.clone()
}

fn lane(s: &Session, id: TrackId, n: usize) -> AutoLane {
    automation(s, id).lanes[n].clone()
}

fn points(s: &Session, id: TrackId, n: usize) -> Vec<(f64, f64)> {
    lane(s, id, n).points.iter().map(|p| (p.t, p.v)).collect()
}

/// Runs the action as one undo step, which undo takes back exactly and redo makes again.
fn step(s: &mut Session, id: &str, args: Value) {
    let before = s.project().clone();
    s.run(id, args).unwrap();
    let after = s.project().clone();
    assert_ne!(after, before, "{id} changed nothing");
    assert!(s.undo());
    assert_eq!(*s.project(), before, "undoing {id}");
    assert!(s.redo());
    assert_eq!(*s.project(), after, "redoing {id}");
}

fn refused(s: &mut Session, id: &str, args: Value) -> String {
    let before = s.project().clone();
    let why = match s.run(id, args) {
        Err(Error::Refused(why)) => why,
        other => panic!("{id} was not refused: {other:?}"),
    };
    assert_eq!(*s.project(), before);
    why
}

#[test]
fn a_lane_is_added_by_what_it_moves_named_and_scaled_as_its_control_and_shown() {
    let (mut s, a, _, fx, send) = session();
    assert!(s.view().auto_shown.is_empty());
    step(&mut s, "automation.add", json!({ "target": "gain" }));
    assert_eq!(s.view().auto_shown, [a].into(), "its track's rows show, no other's");
    let gain = lane(&s, a, 0);
    assert_eq!((gain.name.as_str(), gain.law, gain.min, gain.max), ("Gain", Law::Fader, FADER_FLOOR_DB, FADER_TOP_DB));
    s.run("automation.add", json!({ "target": "pan" })).unwrap();
    s.run("automation.add", json!({ "target": "mute" })).unwrap();
    s.run("automation.add", json!({ "target": format!("send:{send}") })).unwrap();
    s.run("automation.add", json!({ "target": format!("fx:{fx}:gain") })).unwrap();
    s.run("automation.add", json!({ "target": format!("fx:{fx}:mono"), "name": "Mono switch" })).unwrap();
    let names: Vec<String> = automation(&s, a).lanes.iter().map(|l| l.name.clone()).collect();
    assert_eq!(names, ["Gain", "Pan", "Mute", "Send → B", "Utility · Gain", "Mono switch"]);
    let laws: Vec<Law> = automation(&s, a).lanes.iter().map(|l| l.law).collect();
    assert_eq!(laws, [Law::Fader, Law::Linear, Law::Step, Law::Fader, Law::Linear, Law::Step]);
    // One lane per thing moved: adding it again changes nothing.
    let before = s.project().clone();
    s.run("automation.add", json!({ "target": "gain" })).unwrap();
    assert_eq!(*s.project(), before);
    assert!(refused(&mut s, "automation.add", json!({ "target": "volume knob" })).contains("not \"volume knob\""));
    assert!(refused(&mut s, "automation.add", json!({ "target": format!("fx:{fx}:nope") })).contains("not \"nope\""));
    assert!(refused(&mut s, "automation.add", json!({ "target": "pan", "track": "master" })).contains("master"));
    step(&mut s, "automation.add", json!({ "target": "gain", "track": "master" }));
    assert_eq!(s.project().props.master.automation.lanes[0].name, "Gain");
}

#[test]
fn a_plugins_parameter_is_named_and_scaled_from_what_the_running_plugin_says() {
    let (mut s, a, ..) = session();
    let slot = FxSlot::new(FxKind::plugin(PluginFormat::Clap, "test.gain", "Test Gain"));
    let fx = slot.id;
    let mut props = s.project().track(a).unwrap().props.clone();
    props.fx.push(slot);
    s.edit("Plug-in", |t| t.apply(Op::SetTrack { id: a, props })).unwrap();
    let why = refused(&mut s, "automation.add", json!({ "target": format!("fx:{fx}:7") }));
    assert!(why.contains("not running"), "{why}");
    s.set_plugin_params(fx, vec![PluginParam { id: 7, name: "Gain".into(), min: 0.0, max: 2.0, stepped: false }]);
    step(&mut s, "automation.add", json!({ "target": format!("fx:{fx}:7") }));
    let lane = lane(&s, a, 0);
    assert_eq!((lane.name.as_str(), lane.min, lane.max, lane.law), ("Test Gain · Gain", 0.0, 2.0, Law::Linear));
}

#[test]
fn points_are_added_moved_and_deleted_each_as_one_step_and_held_to_the_range() {
    let (mut s, a, ..) = session();
    s.run("automation.add", json!({ "target": "pan" })).unwrap();
    let id = lane(&s, a, 0).id.to_string();
    step(&mut s, "automation.add_point", json!({ "lane": id, "seconds": 2.0, "value": 0.5 }));
    step(&mut s, "automation.add_point", json!({ "lane": id, "seconds": 1.0, "value": -3.0 }));
    assert_eq!(points(&s, a, 0), [(1.0, -1.0), (2.0, 0.5)]);
    step(&mut s, "automation.set_point", json!({ "lane": id, "point": 0, "seconds": 3.0, "value": 0.25 }));
    assert_eq!(points(&s, a, 0), [(2.0, 0.5), (3.0, 0.25)]);
    // By a part of the control's travel: pan from -1 to 1 is a travel of 2.
    step(&mut s, "automation.move_points", json!({ "lane": id, "points": "0,1", "seconds": -0.5, "by": 0.25 }));
    assert_eq!(points(&s, a, 0), [(1.5, 1.0), (2.5, 0.75)]);
    step(&mut s, "automation.delete_points", json!({ "lane": id, "points": "1" }));
    assert_eq!(points(&s, a, 0), [(1.5, 1.0)]);
    assert!(refused(&mut s, "automation.delete_points", json!({ "lane": id, "points": "4" })).contains("no point"));
    step(&mut s, "automation.remove", json!({ "lane": id }));
    assert!(automation(&s, a).lanes.is_empty());
}

fn bends(s: &Session, id: TrackId, n: usize) -> Vec<f64> {
    lane(s, id, n).points.iter().map(|p| p.bend).collect()
}

#[test]
fn a_segment_is_bent_in_one_step_and_its_point_keeps_the_bend_when_it_moves() {
    let (mut s, a, ..) = session();
    s.run("automation.add", json!({ "target": "pan" })).unwrap();
    let id = lane(&s, a, 0).id.to_string();
    s.run("automation.add_point", json!({ "lane": id, "seconds": 1.0, "value": -1.0 })).unwrap();
    s.run("automation.add_point", json!({ "lane": id, "seconds": 3.0, "value": 1.0 })).unwrap();
    step(&mut s, "automation.set_bend", json!({ "lane": id, "point": 0, "bend": 0.5 }));
    assert_eq!(bends(&s, a, 0), [0.5, 0.0]);
    // Held to −1…1; the same bend again changes nothing.
    step(&mut s, "automation.set_bend", json!({ "lane": id, "point": 0, "bend": -7.0 }));
    assert_eq!(bends(&s, a, 0), [-1.0, 0.0]);
    let before = s.project().clone();
    s.run("automation.set_bend", json!({ "lane": id, "point": 0, "bend": -1.0 })).unwrap();
    assert_eq!(*s.project(), before);
    assert!(refused(&mut s, "automation.set_bend", json!({ "lane": id, "point": 1, "bend": 0.5 })).contains("last point"));
    assert!(refused(&mut s, "automation.set_bend", json!({ "lane": id, "point": 2, "bend": 0.5 })).contains("no point"));
    // Moved, alone or with others, a point takes its bend along.
    step(&mut s, "automation.set_point", json!({ "lane": id, "point": 0, "seconds": 0.5, "value": -0.5 }));
    assert_eq!((points(&s, a, 0), bends(&s, a, 0)), (vec![(0.5, -0.5), (3.0, 1.0)], vec![-1.0, 0.0]));
    step(&mut s, "automation.move_points", json!({ "lane": id, "points": "0,1", "seconds": 1.0 }));
    assert_eq!(bends(&s, a, 0), [-1.0, 0.0]);
    // A point added on the curve goes on bent, so the curve all but stays.
    let before = lane(&s, a, 0);
    let on = before.value_at(2.5).unwrap();
    step(&mut s, "automation.add_point", json!({ "lane": id, "seconds": 2.5, "value": on }));
    let after = lane(&s, a, 0);
    assert_eq!(after.points[0].bend, -1.0);
    assert!(after.points[1].bend < -0.5, "{:?}", after.points);
    for t in [1.6, 2.0, 2.5, 3.0, 3.5, 3.9] {
        let (was, is) = (before.value_at(t).unwrap(), after.value_at(t).unwrap());
        assert!((was - is).abs() < 0.06, "at {t}: {was} became {is}");
    }
    // A switch has nothing to bend.
    s.run("automation.add", json!({ "target": "mute" })).unwrap();
    let mute = lane(&s, a, 1).id.to_string();
    s.run("automation.add_point", json!({ "lane": mute, "seconds": 1.0, "value": 0.0 })).unwrap();
    s.run("automation.add_point", json!({ "lane": mute, "seconds": 2.0, "value": 1.0 })).unwrap();
    assert!(refused(&mut s, "automation.set_bend", json!({ "lane": mute, "point": 0, "bend": 0.5 })).contains("nothing to bend"));
}

#[test]
fn written_points_may_say_a_bend_and_a_range_carries_its_curve_along() {
    let (mut s, a, ..) = session();
    s.run("automation.add", json!({ "target": "pan" })).unwrap();
    let id = lane(&s, a, 0).id.to_string();
    step(&mut s, "automation.write", json!({ "lane": id, "start": 1.0, "end": 3.0, "points": "1:-1:0.6 3:1" }));
    assert_eq!((points(&s, a, 0), bends(&s, a, 0)), (vec![(1.0, -1.0), (3.0, 1.0)], vec![0.6, 0.0]));
    assert!(
        refused(&mut s, "automation.write", json!({ "lane": id, "start": 1.0, "end": 3.0, "points": "1:-1:x" }))
            .contains("1:-1:x")
    );
    let before = lane(&s, a, 0);
    s.view_mut().range = Some((1.5, 2.5));
    step(&mut s, "automation.move_range", json!({ "lane": id, "seconds": 5.0 }));
    let after = lane(&s, a, 0);
    // The stretch plays five seconds later as it did, as near as one bend says a part of a curve.
    for t in [1.5, 1.75, 2.0, 2.25, 2.499] {
        let (was, is) = (before.value_at(t).unwrap(), after.value_at(t + 5.0).unwrap());
        assert!((was - is).abs() < 0.06, "at {t}: {was} became {is}");
    }
    // Before where it was the curve is the same bend again.
    assert_eq!(after.points[0].bend, 0.6);
    assert_eq!(after.value_at(1.25), before.value_at(1.25));
}

#[test]
fn a_lane_plays_its_points_along_its_law_and_holds_before_and_after_them() {
    let mut gain = AutoLane::mix(AutoTarget::Gain, "Gain");
    assert_eq!(gain.value_at(1.0), None);
    gain.points = vec![AutoPoint::new(1.0, -24.0), AutoPoint::new(2.0, 6.0)];
    assert_eq!(gain.value_at(0.0), Some(-24.0));
    assert_eq!(gain.value_at(3.0), Some(6.0));
    // Halfway along the fader's law between −24 and +6 is not halfway in dB.
    let half = gain.value_at(1.5).unwrap();
    assert!((fader_pos(half) - 0.56).abs() < 1e-9, "{half}");
    let mut mute = AutoLane::mix(AutoTarget::Mute, "Mute");
    mute.points = vec![AutoPoint::new(1.0, 0.0), AutoPoint::new(2.0, 1.0)];
    assert_eq!(mute.value_at(1.99), Some(0.0));
    assert_eq!(mute.value_at(2.0), Some(1.0));
    // Two points at one time are a jump: the later holds from there.
    let mut pan = AutoLane::mix(AutoTarget::Pan, "Pan");
    pan.points = vec![AutoPoint::new(1.0, -1.0), AutoPoint::new(1.0, 1.0), AutoPoint::new(2.0, 1.0)];
    assert_eq!(pan.value_at(0.999), Some(-1.0));
    assert_eq!(pan.value_at(1.0), Some(1.0));
}

#[test]
fn a_written_stretch_replaces_the_points_in_it_and_keeps_the_curve_on_either_side() {
    let (mut s, a, ..) = session();
    s.run("automation.add", json!({ "target": "pan" })).unwrap();
    let id = lane(&s, a, 0).id.to_string();
    for (t, v) in [(0.0, -1.0), (4.0, 1.0)] {
        s.run("automation.add_point", json!({ "lane": id, "seconds": t, "value": v })).unwrap();
    }
    step(&mut s, "automation.write", json!({ "lane": id, "start": 1.0, "end": 3.0, "points": "1.5:0 2.5:0" }));
    assert_eq!(points(&s, a, 0), [(0.0, -1.0), (1.0, -0.5), (1.5, 0.0), (2.5, 0.0), (3.0, 0.5), (4.0, 1.0)]);
    s.view_mut().range = Some((1.2, 2.8));
    step(&mut s, "automation.clear_range", json!({ "lane": id }));
    let left = points(&s, a, 0);
    assert!(left.iter().all(|(t, _)| *t <= 1.2 || *t >= 2.8), "{left:?}");
}

#[test]
fn a_pass_is_thinned_to_the_points_that_shape_it() {
    let lane = AutoLane::mix(AutoTarget::Pan, "Pan");
    // A straight ramp written at 60 points a second, then held.
    let mut pass: Vec<AutoPoint> = (0..=60).map(|n| AutoPoint::new(n as f64 / 60.0, n as f64 / 60.0)).collect();
    pass.extend((61..=120).map(|n| AutoPoint::new(n as f64 / 60.0, 1.0)));
    let thinned = automation::thin(&lane, &pass, 0.002);
    assert_eq!(thinned.len(), 3, "{thinned:?}");
    let mut mute = AutoLane::mix(AutoTarget::Mute, "Mute");
    mute.points.clear();
    let switch = [0.0, 0.0, 1.0, 1.0, 1.0, 0.0].iter().enumerate().map(|(n, v)| AutoPoint::new(n as f64, *v)).collect::<Vec<_>>();
    let kept: Vec<f64> = automation::thin(&mute, &switch, 0.002).iter().map(|p| p.t).collect();
    assert_eq!(kept, [0.0, 2.0, 5.0]);
}

#[test]
fn the_mode_is_set_on_the_selected_tracks_or_the_master() {
    let (mut s, a, ..) = session();
    step(&mut s, "automation.set_mode", json!({ "mode": "latch" }));
    assert_eq!(automation(&s, a).mode, AutoMode::Latch);
    step(&mut s, "automation.set_mode", json!({ "mode": "off", "track": "master" }));
    assert_eq!(s.project().props.master.automation.mode, AutoMode::Off);
    assert!(refused(&mut s, "automation.set_mode", json!({ "mode": "write" })).contains("not \"write\""));
}

#[test]
fn automation_follows_items_moved_and_copied_along_their_track() {
    let (mut s, a, ..) = session();
    s.run("automation.add", json!({ "target": "pan" })).unwrap();
    let id = lane(&s, a, 0).id.to_string();
    // A bump under the item (1 to 2 s) on a flat line.
    for (t, v) in [(0.0, 0.0), (1.0, 0.0), (1.2, 1.0), (1.8, 1.0), (2.0, 0.0), (6.0, 0.0)] {
        s.run("automation.add_point", json!({ "lane": id, "seconds": t, "value": v })).unwrap();
    }
    let item = s.project().track(a).unwrap().lanes[0].items[0].id;
    s.view_mut().selection.items = [item].into();
    step(&mut s, "item.move_by", json!({ "seconds": 3.0 }));
    let curve = lane(&s, a, 0);
    assert_eq!(curve.value_at(4.5), Some(1.0), "the bump came along");
    assert_eq!(curve.value_at(1.5), Some(0.0), "and left its old place");
    assert_eq!(curve.value_at(6.0), Some(0.0), "the curve after it is as it was");
    // Not when asked not to.
    let before = lane(&s, a, 0);
    s.run("item.move_by", json!({ "seconds": -1.0, "automation": false })).unwrap();
    assert_eq!(lane(&s, a, 0), before);
    s.run("item.move_by", json!({ "seconds": 1.0, "automation": false })).unwrap();
    step(&mut s, "item.duplicate", json!({}));
    let curve = lane(&s, a, 0);
    assert_eq!(curve.value_at(4.5), Some(1.0), "the original keeps its bump");
    assert_eq!(curve.value_at(5.5), Some(1.0), "and the copy has one");
}

#[test]
fn removing_an_fx_or_a_send_takes_its_lanes_and_moving_an_fx_moves_them() {
    let (mut s, a, b, fx, send) = session();
    s.run("automation.add", json!({ "target": format!("fx:{fx}:gain") })).unwrap();
    s.run("automation.add", json!({ "target": format!("send:{send}") })).unwrap();
    s.run("fx.move", json!({ "fx": fx.to_string(), "index": 0, "track": b.to_string() })).unwrap();
    assert_eq!(automation(&s, a).lanes.len(), 1);
    assert_eq!(automation(&s, b).lanes[0].target.fx(), Some(fx));
    step(&mut s, "fx.remove", json!({ "fx": fx.to_string() }));
    assert!(automation(&s, b).lanes.is_empty());
    step(&mut s, "send.remove", json!({ "send": send.to_string() }));
    assert!(automation(&s, a).lanes.is_empty());
}

#[test]
fn a_duplicated_track_automates_its_own_fx_and_sends() {
    let (mut s, a, _, fx, send) = session();
    s.run("automation.add", json!({ "target": format!("fx:{fx}:gain") })).unwrap();
    s.run("automation.add", json!({ "target": format!("send:{send}") })).unwrap();
    s.run("track.duplicate", json!({})).unwrap();
    let copy = *s.view().selection.tracks.first().unwrap();
    assert_ne!(copy, a);
    let track = s.project().track(copy).unwrap();
    let lanes = &track.automation.lanes;
    assert_eq!(lanes[0].target.fx(), Some(track.props.fx[0].id));
    assert_eq!(lanes[1].target, AutoTarget::Send { send: track.props.sends[0].id });
    assert!(lanes.iter().all(|l| automation(&s, a).lanes.iter().all(|o| o.id != l.id)));
}

#[test]
fn a_lane_is_bypassed_and_read_again_in_one_step_each_and_a_frozen_tracks_fx_lane_is_not() {
    let (mut s, a, _, fx, _) = session();
    s.run("automation.add", json!({ "target": "gain" })).unwrap();
    s.run("automation.add", json!({ "target": format!("fx:{fx}:gain") })).unwrap();
    let (gain, param) = (lane(&s, a, 0).id.to_string(), lane(&s, a, 1).id.to_string());
    s.run("automation.add_point", json!({ "lane": gain, "seconds": 1.0, "value": -6.0 })).unwrap();
    assert_eq!(automation(&s, a).value_at(&AutoTarget::Gain, 1.0), Some(-6.0));

    step(&mut s, "automation.toggle_bypass", json!({ "lane": gain }));
    assert_eq!(s.undo_title(), Some("Bypass automation lane or turn it back on"));
    assert!(lane(&s, a, 0).bypass && !lane(&s, a, 1).bypass, "that lane alone");
    assert_eq!(automation(&s, a).value_at(&AutoTarget::Gain, 1.0), None, "the fader's own value plays");
    assert_eq!(points(&s, a, 0), [(1.0, -6.0)], "its points stay");
    // Through the file.
    let text = s.project().to_json();
    assert!(text.contains(r#""bypass": true"#));
    let back = Project::from_json(&text).unwrap();
    assert_eq!((&back, back.to_json()), (s.project(), text));
    step(&mut s, "automation.toggle_bypass", json!({ "lane": gain }));
    assert!(!lane(&s, a, 0).bypass);
    assert!(!s.project().to_json().contains("\"bypass\""), "off, it is not written");
    let why = refused(&mut s, "automation.toggle_bypass", json!({ "lane": AutoId::new().to_string() }));
    assert!(why.contains("lane"), "{why}");

    // Frozen: the lanes of its fx are in the file, its fader's play after it.
    let mut props = s.project().track(a).unwrap().props.clone();
    props.freeze = Some(Freeze::new(SourceId::new(), "k"));
    s.edit("Freeze", |t| t.apply(Op::SetTrack { id: a, props })).unwrap();
    let why = refused(&mut s, "automation.toggle_bypass", json!({ "lane": param }));
    assert!(why.contains("frozen"), "{why}");
    step(&mut s, "automation.toggle_bypass", json!({ "lane": gain }));
}

#[test]
fn a_frozen_track_refuses_changes_to_its_fx_lanes_but_not_its_fader_lanes() {
    let (mut s, a, _, fx, _) = session();
    s.run("automation.add", json!({ "target": format!("fx:{fx}:gain") })).unwrap();
    let mut props = s.project().track(a).unwrap().props.clone();
    props.freeze = Some(Freeze::new(SourceId::new(), "k"));
    s.edit("Freeze", |t| t.apply(Op::SetTrack { id: a, props })).unwrap();
    let fx_lane = lane(&s, a, 0).id.to_string();
    let why = refused(&mut s, "automation.add_point", json!({ "lane": fx_lane, "seconds": 1.0, "value": -6.0 }));
    assert!(why.contains("frozen"), "{why}");
    refused(&mut s, "automation.set_mode", json!({ "mode": "off" }));
    step(&mut s, "automation.add", json!({ "target": "gain" }));
    let gain = lane(&s, a, 1).id.to_string();
    step(&mut s, "automation.add_point", json!({ "lane": gain, "seconds": 1.0, "value": -6.0 }));
}

#[test]
fn automation_goes_through_the_file_and_a_document_without_it_reads_and_writes_as_before() {
    let (mut s, a, _, fx, _) = session();
    let plain = s.project().to_json();
    assert!(!plain.contains("automation"));
    assert_eq!(Project::from_json(&plain).unwrap().to_json(), plain);
    s.run("automation.add", json!({ "target": format!("fx:{fx}:width") })).unwrap();
    s.run("automation.add", json!({ "target": "gain", "track": "master" })).unwrap();
    let id = lane(&s, a, 0).id.to_string();
    s.run("automation.add_point", json!({ "lane": id, "seconds": 1.25, "value": 150.0 })).unwrap();
    s.run("automation.set_mode", json!({ "mode": "touch" })).unwrap();
    let text = s.project().to_json();
    let back = Project::from_json(&text).unwrap();
    assert_eq!(back, *s.project());
    assert_eq!(back.track(a).unwrap().automation.mode, AutoMode::Touch);
}

#[test]
fn points_of_several_lanes_move_and_are_deleted_in_one_step_and_stop_together_at_zero() {
    let (mut s, a, ..) = session();
    s.run("automation.add", json!({ "target": "pan" })).unwrap();
    s.run("automation.add", json!({ "target": "gain" })).unwrap();
    let (pan, gain) = (lane(&s, a, 0).id.to_string(), lane(&s, a, 1).id.to_string());
    step(&mut s, "automation.add_point", json!({ "lane": pan, "seconds": 1.0, "value": 0.0 }));
    step(&mut s, "automation.add_point", json!({ "lane": gain, "seconds": 2.0, "value": 0.0 }));
    step(&mut s, "automation.add_point", json!({ "lane": gain, "seconds": 3.0, "value": 0.0 }));
    // The earliest of them all stops at zero, and the others keep their distance to it.
    let picks = format!("{pan}:0;{gain}:0");
    step(&mut s, "automation.move_points", json!({ "picks": picks, "seconds": -5.0 }));
    assert_eq!((points(&s, a, 0), points(&s, a, 1)), (vec![(0.0, 0.0)], vec![(1.0, 0.0), (3.0, 0.0)]));
    step(&mut s, "automation.delete_points", json!({ "picks": picks }));
    assert_eq!((points(&s, a, 0), points(&s, a, 1)), (vec![], vec![(3.0, 0.0)]));
}

#[test]
fn automation_rows_show_and_hide_a_track_at_a_time_and_all_at_once() {
    let (mut s, a, b, _, _) = session();
    s.run("automation.add", json!({ "target": "gain" })).unwrap();
    s.run("automation.add", json!({ "target": "pan" })).unwrap();
    s.run("automation.add", json!({ "target": "gain", "track": b.to_string() })).unwrap();
    assert_eq!(s.view().auto_shown, [a, b].into());
    let undo = s.undo_len();

    // One track's, by its id: the other's stay.
    s.run("automation.toggle", json!({ "track": a.to_string() })).unwrap();
    assert_eq!(s.view().auto_shown, [b].into());
    // Every track's: hidden while any shows, then all that have lanes.
    s.run("automation.toggle", json!({})).unwrap();
    assert!(s.view().auto_shown.is_empty());
    s.run("automation.toggle", json!({})).unwrap();
    assert_eq!(s.view().auto_shown, [a, b].into());
    // A track without lanes shows its rows too, by its id: that is where one is added.
    s.run("automation.remove", json!({ "lane": lane(&s, b, 0).id.to_string() })).unwrap();
    s.run("automation.toggle", json!({})).unwrap();
    s.run("automation.toggle", json!({})).unwrap();
    assert_eq!(s.view().auto_shown, [a].into(), "all is those with lanes");
    s.run("automation.toggle", json!({ "track": b.to_string() })).unwrap();
    assert_eq!(s.view().auto_shown, [a, b].into());
    assert_eq!(s.undo_len(), undo + 1, "showing and hiding is not a step: only the removal was");
}

#[test]
fn a_row_is_hidden_alone_and_the_last_one_hides_the_track_s_rows_with_none_left_hidden() {
    let (mut s, a, _, _, _) = session();
    s.run("automation.add", json!({ "target": "gain" })).unwrap();
    s.run("automation.add", json!({ "target": "pan" })).unwrap();
    let (gain, pan) = (lane(&s, a, 0).id, lane(&s, a, 1).id);
    let before = s.project().clone();

    s.run("automation.hide", json!({ "lane": gain.to_string() })).unwrap();
    assert_eq!(s.view().auto_hidden, [gain].into());
    assert!(s.view().auto_shown.contains(&a));
    s.run("automation.show", json!({ "lane": gain.to_string() })).unwrap();
    assert!(s.view().auto_hidden.is_empty());

    // Show all, by the track.
    s.run("automation.hide", json!({ "lane": pan.to_string() })).unwrap();
    s.run("automation.show", json!({ "track": a.to_string() })).unwrap();
    assert!(s.view().auto_hidden.is_empty());

    // The last one hidden: the rows go, and showing them again shows them all.
    s.run("automation.hide", json!({ "lane": gain.to_string() })).unwrap();
    s.run("automation.hide", json!({ "lane": pan.to_string() })).unwrap();
    assert!(s.view().auto_hidden.is_empty() && !s.view().auto_shown.contains(&a));

    // The icon brings back what was hidden.
    s.run("automation.toggle", json!({ "track": a.to_string() })).unwrap();
    s.run("automation.hide", json!({ "lane": gain.to_string() })).unwrap();
    s.run("automation.toggle", json!({ "track": a.to_string() })).unwrap();
    assert_eq!(s.view().auto_hidden, [gain].into(), "hidden, the rows keep what was hidden among them");
    s.run("automation.toggle", json!({ "track": a.to_string() })).unwrap();
    assert!(s.view().auto_hidden.is_empty() && s.view().auto_shown.contains(&a));
    assert_eq!(*s.project(), before, "none of it is in the document");
    let why = refused(&mut s, "automation.hide", json!({ "lane": AutoId::new().to_string() }));
    assert!(why.contains("lane"), "{why}");
}

#[test]
fn an_empty_lane_moves_to_another_parameter_in_its_place_and_one_with_points_does_not() {
    let (mut s, a, _, fx, _) = session();
    s.run("automation.add", json!({ "target": "gain" })).unwrap();
    s.run("automation.add", json!({ "target": "pan" })).unwrap();
    let (gain, pan) = (lane(&s, a, 0), lane(&s, a, 1));
    s.run("automation.toggle_bypass", json!({ "lane": gain.id.to_string() })).unwrap();

    step(&mut s, "automation.set_target", json!({ "lane": gain.id.to_string(), "target": format!("fx:{fx}:gain") }));
    let moved = lane(&s, a, 0);
    assert_eq!(moved.target, AutoTarget::Param { fx, param: "gain".into() });
    assert_eq!((moved.id, moved.bypass), (gain.id, true), "the same lane, in its place, with its switch");
    assert_ne!(moved.name, "Gain", "named after what it moves now");
    assert_eq!(lane(&s, a, 1), pan);
    assert_eq!(s.undo_title(), Some("Move automation lane to another parameter"));

    // Not onto a parameter that has a lane, and not with points.
    let why = refused(&mut s, "automation.set_target", json!({ "lane": moved.id.to_string(), "target": "pan" }));
    assert!(why.contains("already"), "{why}");
    s.run("automation.add_point", json!({ "lane": pan.id.to_string(), "seconds": 1.0, "value": 0.5 })).unwrap();
    let why = refused(&mut s, "automation.set_target", json!({ "lane": pan.id.to_string(), "target": "gain" }));
    assert!(why.contains("points"), "{why}");
    let why = refused(&mut s, "automation.set_target", json!({ "lane": moved.id.to_string(), "target": "nothing" }));
    assert!(why.contains("nothing"), "{why}");
}

/// Pan from 1 to 4 s: -0.5, 0, 0.5, 0 at each second.
fn pan_curve() -> (Session, TrackId, String) {
    let (mut s, a, ..) = session();
    s.run("automation.add", json!({ "target": "pan" })).unwrap();
    let id = lane(&s, a, 0).id.to_string();
    let points = "1:-0.5 2:0 3:0.5 4:0";
    s.run("automation.write", json!({ "lane": id, "start": 1.0, "end": 4.0, "points": points })).unwrap();
    (s, a, id)
}

fn near(got: &[(f64, f64)], want: &[(f64, f64)]) {
    assert_eq!(got.len(), want.len(), "{got:?} against {want:?}");
    for (g, w) in got.iter().zip(want) {
        assert!((g.0 - w.0).abs() < 1e-9 && (g.1 - w.1).abs() < 1e-9, "{got:?} against {want:?}");
    }
}

#[test]
fn lifted_points_move_together_and_a_new_point_at_each_edge_keeps_the_curve_beyond() {
    let (mut s, a, id) = pan_curve();
    // A quarter of pan's travel is 0.5.
    step(&mut s, "automation.lift_points", json!({ "lane": id, "points": "1,2", "by": 0.25 }));
    near(&points(&s, a, 0), &[(1.0, -0.5), (1.99, -0.005), (2.0, 0.5), (3.0, 1.0), (3.01, 0.495), (4.0, 0.0)]);
    // A point that stays within the ramp already holds the edge: none is added there.
    step(&mut s, "automation.lift_points", json!({ "lane": id, "points": "2,3", "by": -0.25 }));
    near(&points(&s, a, 0), &[(1.0, -0.5), (1.99, -0.005), (2.0, 0.0), (3.0, 0.5), (3.01, 0.495), (4.0, 0.0)]);
    // The first point, from time zero: nothing before it to hold.
    let (mut s, a, id) = pan_curve();
    s.run("automation.add_point", json!({ "lane": id, "seconds": 0.0, "value": 0.0 })).unwrap();
    step(&mut s, "automation.lift_points", json!({ "lane": id, "points": "0", "by": 0.25, "ramp": 0.5 }));
    near(&points(&s, a, 0), &[(0.0, 0.5), (0.5, -0.25), (1.0, -0.5), (2.0, 0.0), (3.0, 0.5), (4.0, 0.0)]);
}

#[test]
fn points_tilt_from_one_end_scale_toward_the_foot_and_squeeze_toward_their_middle() {
    let (mut s, a, id) = pan_curve();
    // Pan from -1 to 1: -0.5 is at 0.25 of the travel, 0.5 at 0.75.
    step(&mut s, "automation.shape_points", json!({ "lane": id, "points": "0,1,2", "shape": "tilt_right", "by": -0.25 }));
    near(&points(&s, a, 0), &[(1.0, -0.5), (2.0, -0.25), (3.0, 0.0), (4.0, 0.0)]);
    s.undo();
    step(&mut s, "automation.shape_points", json!({ "lane": id, "points": "0,1,2", "shape": "tilt_left", "by": 0.25 }));
    near(&points(&s, a, 0), &[(1.0, 0.0), (2.0, 0.25), (3.0, 0.5), (4.0, 0.0)]);
    s.undo();
    // The highest from 0.75 to 0.375 of the travel: everything halves toward the foot.
    step(&mut s, "automation.shape_points", json!({ "lane": id, "points": "0,1,2", "shape": "scale", "by": -0.375 }));
    near(&points(&s, a, 0), &[(1.0, -0.75), (2.0, -0.5), (3.0, -0.25), (4.0, 0.0)]);
    s.undo();
    // Squeezed to nothing: all at the middle of their span.
    step(&mut s, "automation.shape_points", json!({ "lane": id, "points": "0,1,2", "shape": "squeeze", "by": -0.25 }));
    near(&points(&s, a, 0), &[(1.0, 0.0), (2.0, 0.0), (3.0, 0.0), (4.0, 0.0)]);
    s.undo();
    assert!(
        refused(&mut s, "automation.shape_points", json!({ "lane": id, "points": "1", "shape": "scale", "by": 0.1 }))
            .contains("two")
    );
    assert!(
        refused(&mut s, "automation.shape_points", json!({ "lane": id, "points": "0,1", "shape": "bend", "by": 0.1 }))
            .contains("tilt")
    );
}

#[test]
fn a_typed_value_sets_the_first_point_and_moves_the_others_by_the_same_difference() {
    let (mut s, a, id) = pan_curve();
    step(&mut s, "automation.set_values", json!({ "lane": id, "points": "1", "value": -0.25 }));
    near(&points(&s, a, 0), &[(1.0, -0.5), (2.0, -0.25), (3.0, 0.5), (4.0, 0.0)]);
    // Held to the lane's range, each on its own.
    step(&mut s, "automation.set_values", json!({ "lane": id, "points": "0,2", "value": 0.0 }));
    near(&points(&s, a, 0), &[(1.0, 0.0), (2.0, -0.25), (3.0, 1.0), (4.0, 0.0)]);
}
