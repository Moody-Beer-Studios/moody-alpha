//! The pedal board's actions: nodes, cables, lights, values and the face, each one undo step.

use moody_core::{Error, Session};
use moody_model::board::{Board, Cable, IN, OUT};
use moody_model::*;
use serde_json::{Value, json};

/// A track "Guitar" with a board on it, selected.
fn session() -> (Session, TrackId, FxId) {
    let mut s = Session::new(Project::new());
    let track = Track::new("Guitar");
    let id = track.id;
    s.edit("Set up", |t| t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 0 }, track })).unwrap();
    s.view_mut().selection.tracks = [id].into();
    s.run("fx.add", json!({ "kind": "board" })).unwrap();
    let fx = s.project().track(id).unwrap().props.fx[0].id;
    (s, id, fx)
}

fn board(s: &Session, track: TrackId) -> Board {
    s.project().track(track).unwrap().props.fx[0].board().into_owned()
}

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
fn a_new_board_is_in_straight_to_out_and_a_node_dropped_on_the_cable_goes_in_there() {
    let (mut s, track, fx) = session();
    assert_eq!(board(&s, track).cables, vec![Cable::new(IN, 0, OUT, 0)]);
    step(&mut s, "board.add_node", json!({ "fx": fx.to_string(), "kind": "overdrive", "x": 101, "y": 37, "into": "in>out" }));
    let b = board(&s, track);
    assert_eq!(b.nodes.len(), 1);
    let n = &b.nodes[0];
    assert_eq!((n.id, n.x, n.y, n.kind.name()), (2, 104.0, 40.0, "overdrive"), "on the grid of 8");
    assert_eq!(b.cables, vec![Cable::new(IN, 0, 2, 0), Cable::new(2, 0, OUT, 0)]);
}

#[test]
fn cables_join_outputs_to_inputs_once_and_never_in_a_loop() {
    let (mut s, track, fx) = session();
    let fx = fx.to_string();
    for kind in ["split", "chorus", "mix"] {
        s.run("board.add_node", json!({ "fx": fx, "kind": kind })).unwrap();
    }
    // In → Split; A → Mix 1, B → Chorus → Mix 2; Mix → Out.
    s.run("board.disconnect", json!({ "fx": fx, "to": "out" })).unwrap();
    for (from, to) in [("in", "2"), ("2", "4"), ("2.1", "3"), ("3", "4.1"), ("4", "out")] {
        step(&mut s, "board.connect", json!({ "fx": fx, "from": from, "to": to }));
    }
    assert_eq!(board(&s, track).cables.len(), 5);
    assert!(refused(&mut s, "board.connect", json!({ "fx": fx, "from": "3", "to": "2" })).contains("loop"));
    assert!(refused(&mut s, "board.connect", json!({ "fx": fx, "from": "2", "to": "4" })).contains("already"));
    assert!(refused(&mut s, "board.connect", json!({ "fx": fx, "from": "3.1", "to": "out" })).contains("port"));
    step(&mut s, "board.disconnect", json!({ "fx": fx, "from": "3", "to": "4.1" }));
    assert!(!board(&s, track).cables.contains(&Cable::new(3, 0, 4, 1)));
}

#[test]
fn a_node_taken_away_leaves_its_way_whole_and_takes_its_lanes_and_face_with_it() {
    let (mut s, track, fx) = session();
    let fx = fx.to_string();
    s.run("board.add_node", json!({ "fx": fx, "kind": "fuzz", "into": "in>out" })).unwrap();
    s.run("board.toggle_exposed", json!({ "fx": fx, "key": "n2.fuzz" })).unwrap();
    s.run("automation.add", json!({ "target": format!("fx:{fx}:n2.fuzz") })).unwrap();
    step(&mut s, "board.remove_node", json!({ "fx": fx, "node": 2 }));
    let b = board(&s, track);
    assert!(b.nodes.is_empty() && b.exposed.is_empty());
    assert_eq!(b.cables, vec![Cable::new(IN, 0, OUT, 0)]);
    assert!(s.project().track(track).unwrap().automation.lanes.is_empty());
}

#[test]
fn a_nodes_values_are_the_boards_held_to_their_range_and_automated_under_its_name() {
    let (mut s, track, fx) = session();
    let fx = fx.to_string();
    s.run("board.add_node", json!({ "fx": fx, "kind": "overdrive", "into": "in>out" })).unwrap();
    step(&mut s, "fx.set_params", json!({ "fx": fx, "values": "n2.drive=140 in_gain=6 n2.on=0" }));
    let b = board(&s, track);
    let FxKind::Builtin { params, .. } = &b.nodes[0].kind else { panic!() };
    assert_eq!(params.get("drive"), Some(&100.0));
    assert!(!b.nodes[0].on);
    let FxKind::Builtin { params, .. } = &s.project().track(track).unwrap().props.fx[0].kind else { panic!() };
    assert_eq!(params.get("in_gain"), Some(&6.0));
    assert!(refused(&mut s, "fx.set_params", json!({ "fx": fx, "values": "n2.depth=1" })).contains("Overdrive has the values"));
    s.run("automation.add", json!({ "target": format!("fx:{fx}:n2.drive") })).unwrap();
    let lanes = &s.project().track(track).unwrap().automation.lanes;
    assert_eq!(lanes[0].name, "Pedal board › Overdrive › Drive");
}

#[test]
fn the_face_shows_up_to_eight_values_each_under_a_name_of_its_own() {
    let (mut s, track, fx) = session();
    let fx = fx.to_string();
    s.run("board.add_node", json!({ "fx": fx, "kind": "split" })).unwrap();
    step(&mut s, "board.toggle_exposed", json!({ "fx": fx, "key": "n2.balance" }));
    step(&mut s, "board.rename_exposed", json!({ "fx": fx, "key": "n2.balance", "name": "Amp A ↔ B" }));
    assert_eq!(board(&s, track).exposed[0].name.as_deref(), Some("Amp A ↔ B"));
    for key in ["in_gain", "gate", "gate_threshold", "out_level", "width", "pan", "n2.crossover"] {
        s.run("board.toggle_exposed", json!({ "fx": fx, "key": key })).unwrap();
    }
    assert!(refused(&mut s, "board.toggle_exposed", json!({ "fx": fx, "key": "n2.on" })).contains("8 values"));
    assert!(refused(&mut s, "board.toggle_exposed", json!({ "fx": fx, "key": "n9.drive" })).contains("no node 9"));
    step(&mut s, "board.toggle_exposed", json!({ "fx": fx, "key": "n2.balance" }));
    assert_eq!(board(&s, track).exposed.len(), 7);
}

#[test]
fn a_board_does_not_go_inside_a_board_and_its_actions_want_a_board() {
    let (mut s, track, fx) = session();
    assert!(refused(&mut s, "board.add_node", json!({ "fx": fx.to_string(), "kind": "board" })).contains("inside a board"));
    s.run("fx.add", json!({ "kind": "eq" })).unwrap();
    let eq = s.project().track(track).unwrap().props.fx[1].id;
    assert!(refused(&mut s, "board.add_node", json!({ "fx": eq.to_string(), "kind": "fuzz" })).contains("not a pedal board"));
}

#[test]
fn a_node_added_from_a_cable_is_wired_from_its_output_and_takes_a_cable_pulled_off() {
    let (mut s, track, fx) = session();
    let fx = fx.to_string();
    s.run("board.add_node", json!({ "fx": fx, "kind": "overdrive", "into": "in>out" })).unwrap();
    step(&mut s, "board.add_node", json!({ "fx": fx, "kind": "chorus", "from": "2", "unplug": "2>out" }));
    let b = board(&s, track);
    assert!(b.cables.contains(&Cable::new(2, 0, 3, 0)), "{:?}", b.cables);
    assert!(!b.cables.contains(&Cable::new(2, 0, OUT, 0)), "pulled off Out");
    // A cable that is not there is refused, and nothing changes.
    assert!(s.run("board.add_node", json!({ "fx": fx, "kind": "tremolo", "from": "3", "unplug": "2>out" })).is_err());
    assert_eq!(board(&s, track).nodes.len(), 2);
}

#[test]
fn a_control_cable_moves_a_value_by_an_amount_wired_again_changes_it_and_never_loops() {
    let (mut s, track, fx) = session();
    let fx = fx.to_string();
    for kind in ["lfo", "filter", "env"] {
        s.run("board.add_node", json!({ "fx": fx, "kind": kind })).unwrap();
    }
    // 2 LFO, 3 Filter, 4 Env.
    step(&mut s, "board.wire", json!({ "fx": fx, "from": "2", "to": 3, "value": "cutoff", "amount": 30 }));
    let wire =
        |s: &Session| board(s, track).wires.iter().map(|w| (w.from, w.out, w.to, w.value.clone(), w.amount)).collect::<Vec<_>>();
    assert_eq!(wire(&s), [(2, 0, 3, "cutoff".to_string(), 0.3)]);
    step(&mut s, "board.wire", json!({ "fx": fx, "from": "2", "to": 3, "value": "cutoff", "amount": -250 }));
    assert_eq!(wire(&s), [(2, 0, 3, "cutoff".to_string(), -1.0)], "one cable, its amount held to −100 %");
    assert!(refused(&mut s, "board.wire", json!({ "fx": fx, "from": "3", "to": 2, "value": "rate" })).contains("no control"));
    assert!(
        refused(&mut s, "board.wire", json!({ "fx": fx, "from": "2.1", "to": 3, "value": "cutoff" })).contains("one control")
    );
    assert!(refused(&mut s, "board.wire", json!({ "fx": fx, "from": "2", "to": 3, "value": "colour" })).contains("Filter has"));
    s.run("board.wire", json!({ "fx": fx, "from": "4", "to": 2, "value": "rate" })).unwrap();
    assert!(refused(&mut s, "board.wire", json!({ "fx": fx, "from": "2", "to": 4, "value": "attack" })).contains("loop"));
    step(&mut s, "board.unwire", json!({ "fx": fx, "from": "2", "to": 3, "value": "cutoff" }));
    // A node taken away takes its control cables.
    step(&mut s, "board.remove_node", json!({ "fx": fx, "node": 4 }));
    assert!(board(&s, track).wires.is_empty());
}

#[test]
fn midi_goes_by_its_own_cables_from_a_node_that_gives_it_to_one_that_takes_it() {
    let (mut s, track, fx) = session();
    let fx = fx.to_string();
    for kind in ["midi_in", "midi_cv", "osc"] {
        s.run("board.add_node", json!({ "fx": fx, "kind": kind })).unwrap();
    }
    step(&mut s, "board.connect_midi", json!({ "fx": fx, "from": 2, "to": 3 }));
    assert_eq!(board(&s, track).midi, [moody_model::board::MidiCable { from: 2, to: 3 }]);
    assert!(board(&s, track).takes_notes());
    assert!(refused(&mut s, "board.connect_midi", json!({ "fx": fx, "from": 2, "to": 3 })).contains("already"));
    assert!(refused(&mut s, "board.connect_midi", json!({ "fx": fx, "from": 2, "to": 4 })).contains("takes it"));
    assert!(
        refused(&mut s, "board.connect", json!({ "fx": fx, "from": "in", "to": "4" })).contains("port"),
        "an osc takes no sound"
    );
    step(&mut s, "board.disconnect_midi", json!({ "fx": fx, "from": 2, "to": 3 }));
}

#[test]
fn an_instrument_track_can_start_from_the_modular_which_takes_notes() {
    let mut s = Session::new(Project::new());
    s.run("track.add_instrument", json!({ "kind": "modular" })).unwrap();
    let track = &s.project().tracks[0];
    assert_eq!(track.props.name, "Modular");
    assert!(track.props.midi_in.is_some());
    let b = track.props.fx[0].board().into_owned();
    b.check().unwrap();
    assert!(b.takes_notes());
    assert!(!b.wires.is_empty() && b.cables.iter().any(|c| c.to == OUT));
}

#[test]
fn the_modular_sequencer_starts_two_tracks_the_second_hearing_the_first_s_midi_out() {
    let mut s = Session::new(Project::new());
    s.run("track.add_instrument", json!({ "kind": "modular_sequencer" })).unwrap();
    let (sequencer, bass) = (&s.project().tracks[0], &s.project().tracks[1]);
    assert_eq!((sequencer.props.name.as_str(), bass.props.name.as_str()), ("Sequencer", "Bass"));
    let b = sequencer.props.fx[0].board().into_owned();
    b.check().unwrap();
    assert!(b.sends_midi());
    assert_eq!(bass.props.midi_in.as_ref().unwrap().track, Some(sequencer.id));
    assert!(s.undo());
    assert!(s.project().tracks.is_empty(), "one undo step");
}

#[test]
fn a_track_hears_another_s_midi_out_but_not_one_without_it_nor_its_own() {
    let mut s = Session::new(Project::new());
    s.run("track.add_instrument", json!({ "kind": "modular_sequencer" })).unwrap();
    s.run("track.add_instrument", json!({ "kind": "modular" })).unwrap();
    let ids: Vec<TrackId> = s.project().tracks.iter().map(|t| t.id).collect();
    let port = |id: TrackId| format!("{}{id}", moody_model::TRACK_PORT_PREFIX);
    s.view_mut().selection.tracks = [ids[2]].into();
    s.run("track.set_midi_input", json!({ "port": port(ids[0]) })).unwrap();
    assert_eq!(s.project().tracks[2].props.midi_in.as_ref().unwrap().track, Some(ids[0]));
    assert!(matches!(s.run("track.set_midi_input", json!({ "port": port(ids[1]) })), Err(Error::Refused(_))));
    s.view_mut().selection.tracks = [ids[0]].into();
    assert!(matches!(s.run("track.set_midi_input", json!({ "port": port(ids[0]) })), Err(Error::Refused(_))));
    // A port again.
    s.view_mut().selection.tracks = [ids[2]].into();
    s.run("track.set_midi_input", json!({ "port": "" })).unwrap();
    assert_eq!(s.project().tracks[2].props.midi_in.as_ref().unwrap().track, None);
}
