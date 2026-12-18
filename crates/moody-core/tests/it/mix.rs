//! The mix actions: polarity, fx, sends and the master, each one undo step.

use moody_core::{Error, Session};
use moody_model::*;
use serde_json::{Value, json};

/// Two top-level tracks, "A" selected, and a folder with a child.
fn session() -> (Session, [TrackId; 4]) {
    let mut s = Session::new(Project::new());
    let root = Parent::Root;
    let (a, b, folder, child) = (Track::new("A"), Track::new("B"), Track::new("Folder"), Track::new("Child"));
    let ids = [a.id, b.id, folder.id, child.id];
    s.edit("Set up", |t| {
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track: a })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 1 }, track: b })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 2 }, track: folder })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Track(ids[2]), index: 0 }, track: child })
    })
    .unwrap();
    s.view_mut().selection.tracks = [ids[0]].into();
    (s, ids)
}

fn props(s: &Session, id: TrackId) -> TrackProps {
    s.project().track(id).unwrap().props.clone()
}

fn master(s: &Session) -> Master {
    s.project().props.master.clone()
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
fn polarity_toggles_on_the_selected_tracks() {
    let (mut s, [a, ..]) = session();
    step(&mut s, "track.toggle_phase", json!({}));
    assert!(props(&s, a).phase);
    step(&mut s, "track.toggle_phase", json!({}));
    assert!(!props(&s, a).phase);
}

#[test]
fn fx_are_added_set_bypassed_moved_and_removed_by_id() {
    let (mut s, [a, b, ..]) = session();
    step(&mut s, "fx.add", json!({ "kind": "utility" }));
    step(&mut s, "fx.add", json!({ "kind": "utility", "track": b.to_string(), "index": 0 }));
    step(&mut s, "fx.add", json!({ "kind": "utility", "index": 0 }));
    let chain = props(&s, a).fx;
    assert_eq!(chain.len(), 2);
    let (first, second) = (chain[0].id.to_string(), chain[1].id.to_string());
    let why = refused(&mut s, "fx.add", json!({ "kind": "reverb 9000" }));
    assert!(why.contains("utility"), "{why}");

    step(&mut s, "fx.set_param", json!({ "fx": second, "param": "gain", "value": 100.0 }));
    let FxKind::Builtin { params, .. } = &props(&s, a).fx[1].kind else { unreachable!() };
    assert_eq!(params["gain"], 24.0, "held to its range");
    let why = refused(&mut s, "fx.set_param", json!({ "fx": second, "param": "drive", "value": 1.0 }));
    assert!(why.contains("width"), "{why}");

    step(&mut s, "fx.toggle_bypass", json!({ "fx": first }));
    assert!(props(&s, a).fx[0].bypass);

    step(&mut s, "fx.move", json!({ "fx": first, "index": -1 }));
    assert_eq!(props(&s, a).fx[1].id.to_string(), first);
    step(&mut s, "fx.move", json!({ "fx": first, "index": 0, "track": "master" }));
    assert_eq!(props(&s, a).fx.len(), 1);
    assert_eq!(master(&s).fx[0].id.to_string(), first, "the same fx, so the same instance, on the master");

    step(&mut s, "fx.remove", json!({ "fx": first }));
    assert!(master(&s).fx.is_empty());
    let why = refused(&mut s, "fx.remove", json!({ "fx": first }));
    assert!(why.contains("no fx"), "{why}");
}

#[test]
fn a_whole_chain_is_bypassed_in_one_step_and_each_fx_keeps_its_own_switch() {
    let (mut s, [a, b, ..]) = session();
    let why = refused(&mut s, "fx.toggle_chain_bypass", json!({}));
    assert!(why.contains("no fx"), "{why}");
    step(&mut s, "fx.add", json!({ "kind": "utility" }));
    step(&mut s, "fx.add", json!({ "kind": "eq" }));
    let first = props(&s, a).fx[0].id.to_string();
    step(&mut s, "fx.toggle_bypass", json!({ "fx": first }));

    step(&mut s, "fx.toggle_chain_bypass", json!({}));
    assert_eq!(s.undo_title(), Some("Bypass a track's whole fx chain or turn it back on"));
    let p = props(&s, a);
    assert!(p.fx_bypass && p.fx.iter().all(|slot| p.fx_out(slot)));
    assert_eq!([p.fx[0].bypass, p.fx[1].bypass], [true, false], "each as it was, for when the chain comes back");
    // An fx's own switch still works under it.
    step(&mut s, "fx.toggle_bypass", json!({ "fx": first }));
    step(&mut s, "fx.toggle_chain_bypass", json!({ "track": a.to_string() }));
    let p = props(&s, a);
    assert!(!p.fx_bypass && !p.fx_out(&p.fx[0]));

    // With several tracks: on for all unless all are on; one without fx is passed over.
    s.run("fx.add", json!({ "kind": "utility", "track": b.to_string() })).unwrap();
    s.run("fx.toggle_chain_bypass", json!({ "track": b.to_string() })).unwrap();
    s.view_mut().selection.tracks = s.project().all_tracks().iter().map(|t| t.id).collect();
    step(&mut s, "fx.toggle_chain_bypass", json!({}));
    assert!(props(&s, a).fx_bypass && props(&s, b).fx_bypass);
    assert!(s.project().all_tracks().iter().filter(|t| t.props.fx.is_empty()).all(|t| !t.props.fx_bypass));
    step(&mut s, "fx.toggle_chain_bypass", json!({}));
    assert!(!props(&s, a).fx_bypass && !props(&s, b).fx_bypass);
    let why = refused(&mut s, "fx.toggle_chain_bypass", json!({ "track": "master" }));
    assert!(why.contains("no fx"), "{why}");

    // Saved and opened again, it is as it was.
    step(&mut s, "fx.toggle_chain_bypass", json!({ "track": a.to_string() }));
    let back = Project::from_json(&s.project().to_json()).unwrap();
    assert_eq!(back, *s.project());
    assert!(back.track(a).unwrap().props.fx_bypass);
}

#[test]
fn an_fx_is_copied_as_it_stands_into_its_chain_or_another_and_its_lanes_stay_with_the_source() {
    let (mut s, [a, b, ..]) = session();
    step(&mut s, "fx.add", json!({ "kind": "utility" }));
    step(&mut s, "fx.add", json!({ "kind": "eq" }));
    let source = props(&s, a).fx[0].clone();
    let fx = source.id.to_string();
    step(&mut s, "fx.set_param", json!({ "fx": fx, "param": "gain", "value": -6.0 }));
    step(&mut s, "fx.toggle_bypass", json!({ "fx": fx }));
    s.run("automation.add", json!({ "target": format!("fx:{fx}:gain") })).unwrap();
    let source = props(&s, a).fx[0].clone();

    // Beside itself, in its own chain.
    step(&mut s, "fx.copy", json!({ "fx": fx, "index": 1 }));
    assert_eq!(s.undo_title(), Some("Copy fx"));
    let chain = props(&s, a).fx;
    assert_eq!(chain.len(), 3);
    assert_eq!((&chain[0], &chain[1].kind, chain[1].bypass), (&source, &source.kind, true), "the source is as it was");
    assert_ne!(chain[1].id, source.id, "a slot of its own, so an instance of its own");
    // To another track, and last on the master.
    step(&mut s, "fx.copy", json!({ "fx": fx, "index": 0, "track": b.to_string() }));
    step(&mut s, "fx.copy", json!({ "fx": fx, "track": "master" }));
    assert_eq!((&props(&s, b).fx[0].kind, &master(&s).fx[0].kind), (&source.kind, &source.kind));
    let lanes = |s: &Session, id| s.project().track(id).unwrap().automation.lanes.len();
    assert_eq!((lanes(&s, a), lanes(&s, b)), (1, 0), "the copy is not automated");
    assert_eq!(s.project().track(a).unwrap().automation.lanes[0].target.fx(), Some(source.id));
    let why = refused(&mut s, "fx.copy", json!({ "fx": moody_model::FxId::new().to_string() }));
    assert!(why.contains("no fx"), "{why}");
}

#[test]
fn several_parameters_of_an_fx_are_set_in_one_step() {
    let (mut s, [a, ..]) = session();
    step(&mut s, "fx.add", json!({ "kind": "eq" }));
    let fx = props(&s, a).fx[0].id.to_string();
    step(&mut s, "fx.set_params", json!({ "fx": fx, "values": "freq_2=1234.5, gain_2=30 type_2=2.7" }));
    let FxKind::Builtin { params, .. } = &props(&s, a).fx[0].kind else { unreachable!() };
    assert_eq!((params["freq_2"], params["gain_2"], params["type_2"]), (1234.5, 24.0, 3.0), "held to range, a choice whole");
    assert_eq!(s.undo_title(), Some("Set fx parameters"));
    s.undo();
    let FxKind::Builtin { params, .. } = &props(&s, a).fx[0].kind else { unreachable!() };
    assert!(params.is_empty(), "one undo step takes both back");
    let why = refused(&mut s, "fx.set_params", json!({ "fx": fx, "values": "freq_2=1000 drive=3" }));
    assert!(why.contains("not \"drive\""), "{why}");
    let why = refused(&mut s, "fx.set_params", json!({ "fx": fx, "values": "freq_2" }));
    assert!(why.contains("name=value"), "{why}");
    let FxKind::Builtin { params, .. } = &props(&s, a).fx[0].kind else { unreachable!() };
    assert!(params.is_empty(), "a refused list sets none of it");
}

#[test]
fn removing_an_fx_twice_is_refused() {
    let (mut s, _) = session();
    step(&mut s, "fx.add", json!({ "kind": "utility", "track": "master" }));
    let first = master(&s).fx[0].id.to_string();
    step(&mut s, "fx.remove", json!({ "fx": first }));
    let why = refused(&mut s, "fx.remove", json!({ "fx": first }));
    assert!(why.contains("no fx"), "{why}");
}

#[test]
fn the_master_takes_fx_and_a_level() {
    let (mut s, _) = session();
    s.view_mut().selection.tracks.clear();
    let why = refused(&mut s, "fx.add", json!({ "kind": "utility" }));
    assert!(why.contains("select a track"), "{why}");
    step(&mut s, "fx.add", json!({ "kind": "utility", "track": "master" }));
    assert_eq!(master(&s).fx.len(), 1);
    step(&mut s, "master.set_gain", json!({ "db": -3.0 }));
    assert_eq!(master(&s).gain_db, -3.0);
}

#[test]
fn sends_are_added_levelled_switched_and_removed() {
    let (mut s, [a, b, ..]) = session();
    step(&mut s, "send.add", json!({ "to": b.to_string(), "db": -6.0 }));
    let send = props(&s, a).sends[0].clone();
    assert_eq!((send.to, send.gain_db, send.pre, send.mute), (b, -6.0, false, false));
    let id = send.id.to_string();
    step(&mut s, "send.set_level", json!({ "send": id, "db": -12.0 }));
    step(&mut s, "send.toggle_pre", json!({ "send": id }));
    step(&mut s, "send.toggle_mute", json!({ "send": id }));
    let send = props(&s, a).sends[0].clone();
    assert_eq!((send.gain_db, send.pre, send.mute), (-12.0, true, true));
    step(&mut s, "send.remove", json!({ "send": id }));
    assert!(props(&s, a).sends.is_empty());
}

#[test]
fn a_send_that_would_loop_is_refused_with_the_reason() {
    let (mut s, [a, b, folder, child]) = session();
    let why = refused(&mut s, "send.add", json!({ "to": a.to_string() }));
    assert!(why.contains("itself"), "{why}");
    s.run("send.add", json!({ "to": b.to_string() })).unwrap();
    s.view_mut().selection.tracks = [b].into();
    let why = refused(&mut s, "send.add", json!({ "to": a.to_string() }));
    assert_eq!(why, "\"A\" already feeds \"B\", so a send back would loop");
    // A child feeds its folder, so the folder cannot send to it.
    s.view_mut().selection.tracks = [folder].into();
    let why = refused(&mut s, "send.add", json!({ "to": child.to_string() }));
    assert!(why.contains("would loop"), "{why}");
    // Nor can a track move into a folder that sends to it.
    s.run("send.add", json!({ "to": a.to_string() })).unwrap();
    s.view_mut().selection.tracks = [a].into();
    let before = s.project().clone();
    let result = s.run("track.move_into", json!({ "parent": folder.to_string() }));
    assert!(
        matches!(&result, Err(Error::Model(moody_model::Error::Invalid(why))) if why.contains("back into itself")),
        "{result:?}"
    );
    assert_eq!(*s.project(), before);
}

#[test]
fn deleting_a_track_takes_the_sends_to_it_and_undo_brings_them_back() {
    let (mut s, [a, b, ..]) = session();
    s.run("send.add", json!({ "to": b.to_string() })).unwrap();
    s.view_mut().selection.tracks = [b].into();
    step(&mut s, "track.delete", json!({}));
    assert!(props(&s, a).sends.is_empty());
}

#[test]
fn a_duplicated_track_has_fx_and_sends_of_its_own() {
    let (mut s, [a, b, ..]) = session();
    s.run("fx.add", json!({ "kind": "utility" })).unwrap();
    s.run("send.add", json!({ "to": b.to_string() })).unwrap();
    s.run("track.duplicate_empty", json!({})).unwrap();
    let copy = *s.view().selection.tracks.iter().next().unwrap();
    let (original, copied) = (props(&s, a), props(&s, copy));
    assert_eq!((copied.fx.len(), copied.sends.len()), (1, 1));
    assert_ne!(copied.fx[0].id, original.fx[0].id);
    assert_ne!(copied.sends[0].id, original.sends[0].id);
    assert_eq!((copied.fx[0].kind.clone(), copied.sends[0].to), (original.fx[0].kind.clone(), b));
}

#[test]
fn a_top_level_track_and_the_master_get_outputs_of_their_own_as_one_step_each() {
    let (mut s, [a, _, folder, _]) = session();
    step(&mut s, "track.set_output", json!({ "to": "3-4" }));
    assert_eq!(props(&s, a).output, Some(Output { first: 3, count: 2 }));
    step(&mut s, "track.set_output", json!({ "to": "5", "track": folder.to_string() }));
    assert_eq!(props(&s, folder).output, Some(Output { first: 5, count: 1 }));
    step(&mut s, "track.set_output", json!({ "to": "master" }));
    assert_eq!(props(&s, a).output, None);

    step(&mut s, "track.set_output", json!({ "to": "7–8", "track": "master" }));
    assert_eq!(master(&s).output, Some(Output::pair(7)));
    // Back on 1–2 is no output of its own: the document reads as before.
    step(&mut s, "track.set_output", json!({ "to": "1-2", "track": "master" }));
    assert_eq!(master(&s).output, None);
}

#[test]
fn an_output_for_a_track_in_a_folder_or_out_of_range_is_refused_in_words() {
    let (mut s, [_, _, _, child]) = session();
    let why = refused(&mut s, "track.set_output", json!({ "to": "3-4", "track": child.to_string() }));
    assert_eq!(why, "\"Child\" plays through its folder \"Folder\"; give the folder an output instead");
    assert_eq!(
        refused(&mut s, "track.set_output", json!({ "to": "left" })),
        "outputs are a pair such as \"3-4\", or one such as \"3\", not \"left\""
    );
    assert!(refused(&mut s, "track.set_output", json!({ "to": "3-5" })).contains("side by side"));
    assert!(refused(&mut s, "track.set_output", json!({ "to": "0" })).contains("a pair such as"));
    s.view_mut().selection.tracks.clear();
    assert!(refused(&mut s, "track.set_output", json!({ "to": "3-4" })).contains("select a track"));
}

#[test]
fn the_project_s_sample_rate_is_set_and_left_to_the_files_again() {
    let (mut s, _) = session();
    step(&mut s, "project.set_rate", json!({ "rate": "96000" }));
    assert_eq!(s.project().record_rate, Some(96_000));
    step(&mut s, "project.set_rate", json!({ "rate": "44.1" }));
    assert_eq!(s.project().record_rate, Some(44_100));
    // The same again is no step.
    let steps = s.undo_title().map(str::to_string);
    s.run("project.set_rate", json!({ "rate": "44.1 kHz" })).unwrap();
    assert_eq!(s.undo_title().map(str::to_string), steps);
    assert!(refused(&mut s, "project.set_rate", json!({ "rate": "fast" })).contains("not a sample rate"));
    step(&mut s, "project.set_rate", json!({ "rate": "files" }));
    assert_eq!(s.project().record_rate, None);
}

#[test]
fn a_convolution_takes_a_wav_file_as_its_response_and_gives_it_back() {
    let (mut s, [a, ..]) = session();
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("a-convolution-takes-a-wav-file");
    std::fs::create_dir_all(&dir).unwrap();
    let (file, text) = (dir.join("Hall.wav"), dir.join("notes.txt"));
    std::fs::write(&file, b"only its name is read here").unwrap();
    std::fs::write(&text, b"").unwrap();
    step(&mut s, "fx.add", json!({ "kind": "convolution" }));
    step(&mut s, "fx.add", json!({ "kind": "utility" }));
    let fx = |s: &Session, n: usize| props(s, a).fx[n].clone();
    let id = fx(&s, 0).id.to_string();
    let path = file.to_string_lossy().into_owned();
    step(&mut s, "fx.set_file", json!({ "fx": id, "path": path }));
    let FxKind::Builtin { params, .. } = &fx(&s, 0).kind else { panic!() };
    assert_eq!((params.get("response"), fx(&s, 0).file.as_deref()), (Some(&5.0), Some(path.as_str())));
    for (args, why) in [
        (json!({ "fx": id, "path": text.to_string_lossy() }), "WAV"),
        (json!({ "fx": id, "path": dir.join("gone.wav").to_string_lossy() }), "no file"),
        (json!({ "fx": fx(&s, 1).id.to_string(), "path": path }), "only a convolution"),
    ] {
        let said = refused(&mut s, "fx.set_file", args);
        assert!(said.contains(why), "{said}");
    }
    // An empty path takes the file away, and the response it was.
    step(&mut s, "fx.set_file", json!({ "fx": id, "path": "" }));
    let FxKind::Builtin { params, .. } = &fx(&s, 0).kind else { panic!() };
    assert_eq!((params.get("response"), fx(&s, 0).file.as_deref()), (None, None));
}

#[test]
fn an_fx_is_replaced_in_its_place_keeping_its_bypass_and_the_values_it_shares() {
    let (mut s, [a, ..]) = session();
    for kind in ["utility", "delay", "eq"] {
        s.run("fx.add", json!({ "kind": kind })).unwrap();
    }
    let delay = props(&s, a).fx[1].id.to_string();
    s.run("fx.set_params", json!({ "fx": delay, "values": "time=200 feedback=60 mode=1" })).unwrap();
    s.run("fx.toggle_bypass", json!({ "fx": delay })).unwrap();
    s.run("automation.add", json!({ "target": format!("fx:{delay}:feedback") })).unwrap();
    s.run("automation.add", json!({ "target": format!("fx:{delay}:mode") })).unwrap();

    step(&mut s, "fx.replace", json!({ "fx": delay, "kind": "tape" }));
    let chain = props(&s, a).fx;
    assert_eq!(chain.iter().map(|slot| slot.kind.key()).collect::<Vec<_>>(), ["utility", "tape", "eq"]);
    let tape = &chain[1];
    assert!(tape.bypass, "bypassed as the delay was");
    let FxKind::Builtin { params, .. } = &tape.kind else { unreachable!() };
    assert_eq!((params["time"], params["feedback"]), (200.0, 60.0), "time and feedback carried over");
    assert!(!params.contains_key("mode"), "the tape echo has no mode");
    let targets: Vec<String> = s.project().track(a).unwrap().automation.lanes.iter().map(|l| l.target.key()).collect();
    assert_eq!(targets, [format!("fx:{}:feedback", tape.id)], "the feedback's lane moved over, the mode's went");

    // The one in place changes nothing; an fx takes no instrument's place, nor the other way.
    let tape = tape.id.to_string();
    let before = s.project().clone();
    s.run("fx.replace", json!({ "fx": tape, "kind": "tape" })).unwrap();
    assert_eq!(*s.project(), before);
    assert!(refused(&mut s, "fx.replace", json!({ "fx": tape, "kind": "piano" })).contains("instrument"));
    assert!(refused(&mut s, "fx.replace", json!({ "fx": tape, "kind": "reverb 9000" })).contains("built-in"));
}

#[test]
fn an_instrument_is_replaced_by_an_instrument_and_the_track_keeps_its_midi() {
    let (mut s, ..) = session();
    s.run("track.add_instrument", json!({ "kind": "piano" })).unwrap();
    let id = *s.view().selection.tracks.iter().next().unwrap();
    let piano = props(&s, id).fx[0].id.to_string();
    assert!(refused(&mut s, "fx.replace", json!({ "fx": piano, "kind": "eq" })).contains("instrument"));
    step(&mut s, "fx.replace", json!({ "fx": piano, "kind": "drums:boom" }));
    let p = props(&s, id);
    assert!(moody_core::drums::is_drums(&p.fx[0]));
    assert!(p.midi_in.is_some(), "it still hears MIDI");
    assert_eq!(p.drum_map.as_deref(), Some(moody_core::drums::KIT_MAP), "the pads are its drum map");
}
