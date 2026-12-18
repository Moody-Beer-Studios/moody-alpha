//! Controller lanes, device maps and MIDI out (I-4, I-5, I-6): a track's port and channel
//! and its map, each one undo step; controller lanes named and scaled from the map, renamed;
//! a section moved with its time carries the pedal's changes; the document keeps all of it
//! and reads older ones as they were.

use moody_core::{Error, Session};
use moody_model::midi::{program_of, program_value};
use moody_model::*;
use serde_json::{Value, json};

fn pedal_map() -> DeviceMap {
    let snapshot = Controller {
        control: ControlKind::Cc(69),
        name: "Snapshot".into(),
        kind: ControllerKind::Stepped,
        min: 0,
        max: 127,
        values: vec![(0, "Clean".into()), (1, "Crunch".into()), (2, "Lead".into())],
    };
    let expression = Controller {
        control: ControlKind::Cc(11),
        name: "Expression".into(),
        kind: ControllerKind::Continuous,
        min: 0,
        max: 127,
        values: vec![],
    };
    DeviceMap {
        id: "pedal".into(),
        name: "Pedal".into(),
        channel: Some(4),
        controllers: vec![snapshot, expression],
        programs: vec![
            ProgramName { bank: None, number: 0, name: "Clean Rig".into() },
            ProgramName { bank: Some(1), number: 12, name: "Big Lead".into() },
        ],
    }
}

/// A track "Rig" with sections Verse (0–4 s), Chorus (4–8 s) and Solo (8–12 s), selected,
/// the pedal's map known.
fn session() -> (Session, TrackId) {
    let mut s = Session::new(Project::new());
    s.set_device_maps(vec![pedal_map()]);
    let root = Parent::Root;
    let track = Track::new("Rig");
    let id = track.id;
    s.edit("Set up", |t| {
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track })?;
        let mut props = t.project().props.clone();
        props.sections = vec![Section::new("Verse", 0.0, 4.0), Section::new("Chorus", 4.0, 4.0), Section::new("Solo", 8.0, 4.0)];
        t.apply(Op::SetProject { props })
    })
    .unwrap();
    s.view_mut().selection.tracks = [id].into();
    (s, id)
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

fn props(s: &Session, id: TrackId) -> TrackProps {
    s.project().track(id).unwrap().props.clone()
}

fn lanes(s: &Session, id: TrackId) -> Vec<AutoLane> {
    s.project().track(id).unwrap().automation.lanes.clone()
}

#[test]
fn a_track_is_given_a_port_and_channel_and_back_its_instrument_each_one_step() {
    let (mut s, id) = session();
    step(&mut s, "track.set_midi_output", json!({ "port": "Helix", "channel": 3 }));
    assert_eq!(props(&s, id).midi_out, Some(MidiOut { port: "Helix".into(), channel: 2 }));
    assert_eq!(s.undo_title(), Some("Set where the tracks' MIDI goes"));
    // Another port keeps the channel unless told.
    step(&mut s, "track.set_midi_output", json!({ "port": "Other" }));
    assert_eq!(props(&s, id).midi_out, Some(MidiOut { port: "Other".into(), channel: 2 }));
    step(&mut s, "track.set_midi_output", json!({ "port": "" }));
    assert_eq!(props(&s, id).midi_out, None);
    let why = refused(&mut s, "track.set_midi_output", json!({ "port": "Helix", "channel": 17 }));
    assert_eq!(why, "a MIDI channel is 1 to 16, or 0 to keep the one it has");
}

#[test]
fn a_map_is_set_by_its_id_and_a_port_chosen_then_starts_on_its_channel() {
    let (mut s, id) = session();
    step(&mut s, "track.set_device_map", json!({ "map": "pedal" }));
    assert_eq!(props(&s, id).device_map.as_deref(), Some("pedal"));
    s.run("track.set_midi_output", json!({ "port": "Helix" })).unwrap();
    assert_eq!(props(&s, id).midi_out.unwrap().channel, 4, "the map's channel 5");
    let why = refused(&mut s, "track.set_device_map", json!({ "map": "nope" }));
    assert_eq!(why, "there is no device map \"nope\" (there are pedal)");
    step(&mut s, "track.set_device_map", json!({ "map": "" }));
    assert_eq!(props(&s, id).device_map, None);
}

#[test]
fn controller_lanes_are_named_and_scaled_from_the_map_and_renamed() {
    let (mut s, id) = session();
    // Without a map: by number, the whole range, continuous.
    step(&mut s, "automation.add", json!({ "target": "cc:69" }));
    let l = &lanes(&s, id)[0];
    assert_eq!((l.name.as_str(), l.stepped(), l.min, l.max), ("CC 69", false, 0.0, 127.0));
    // Given the map, a lane named after it is named after the map.
    s.run("track.set_device_map", json!({ "map": "pedal" })).unwrap();
    let l = &lanes(&s, id)[0];
    assert_eq!(l.name, "CC 69 · Snapshot");
    step(&mut s, "automation.add", json!({ "target": "cc:11" }));
    step(&mut s, "automation.add", json!({ "target": "program" }));
    step(&mut s, "automation.add", json!({ "target": "bend" }));
    let all = lanes(&s, id);
    let (expr, program, bend) = (&all[1], &all[2], &all[3]);
    assert_eq!((expr.name.as_str(), expr.stepped(), expr.max), ("CC 11 · Expression", false, 127.0));
    assert_eq!((program.name.as_str(), program.stepped()), ("Program", true));
    assert_eq!(program.max, program_value(Some(1), 12), "up to the highest program it names");
    assert_eq!((bend.name.as_str(), bend.max), ("Pitch bend", 16383.0));
    // A lane added on a mapped track: stepped, held to its labelled values.
    step(&mut s, "automation.remove", json!({ "lane": all[0].id.to_string() }));
    s.run("automation.add", json!({ "target": "cc:69" })).unwrap();
    let snap = lanes(&s, id).last().unwrap().clone();
    assert_eq!((snap.stepped(), snap.min, snap.max), (true, 0.0, 2.0));
    s.run("automation.add_point", json!({ "lane": snap.id.to_string(), "seconds": 1.0, "value": 7.0 })).unwrap();
    assert_eq!(lanes(&s, id).last().unwrap().points, [AutoPoint::new(1.0, 2.0)], "held to Lead");
    // Renamed, and back.
    step(&mut s, "automation.rename", json!({ "lane": snap.id.to_string(), "name": "Scenes" }));
    assert_eq!(lanes(&s, id).last().unwrap().name, "Scenes");
    step(&mut s, "automation.rename", json!({ "lane": snap.id.to_string(), "name": "" }));
    assert_eq!(lanes(&s, id).last().unwrap().name, "CC 69 · Snapshot");
    let why = refused(&mut s, "automation.add", json!({ "target": "cc:69", "track": "master" }));
    assert_eq!(why, "the master sends no MIDI: a controller lane goes on a track");
}

#[test]
fn the_map_reads_values_and_programs_by_name() {
    let map = pedal_map();
    assert_eq!(map.label(&AutoTarget::Cc { number: 69 }, 1.0).as_deref(), Some("Crunch"));
    assert_eq!(map.label(&AutoTarget::Cc { number: 69 }, 5.0), None);
    assert_eq!(map.label(&AutoTarget::Program, 0.0).as_deref(), Some("0 · Clean Rig"));
    assert_eq!(map.label(&AutoTarget::Program, program_value(Some(1), 12)).as_deref(), Some("12 · Big Lead"));
    assert_eq!(map.label(&AutoTarget::Program, 12.0), None, "in another bank");
    assert_eq!(program_of(program_value(Some(300), 99)), (Some(300), 99));
    assert_eq!(program_of(program_value(None, 99)), (None, 99));
    assert_eq!(program_of(program_value(Some(0), 0)), (Some(0), 0));
}

/// A snapshot per section: Clean, Crunch, Lead.
fn snapshots(s: &mut Session, id: TrackId) -> AutoId {
    s.run("track.set_device_map", json!({ "map": "pedal" })).unwrap();
    s.run("automation.add", json!({ "target": "cc:69" })).unwrap();
    let lane = lanes(s, id)[0].id;
    for (t, v) in [(0.0, 0.0), (4.0, 1.0), (8.0, 2.0)] {
        s.run("automation.add_point", json!({ "lane": lane.to_string(), "seconds": t, "value": v })).unwrap();
    }
    lane
}

#[test]
fn a_section_moved_with_its_time_carries_the_pedal_changes_in_it() {
    let (mut s, id) = session();
    snapshots(&mut s, id);
    let solo = s.project().props.sections.iter().find(|x| x.name == "Solo").unwrap().id;
    s.run("section.move_to", json!({ "id": solo.to_string(), "to": 0.0 })).unwrap();
    let lane = &lanes(&s, id)[0];
    let at = |t: f64| lane.value_at(t).unwrap();
    assert_eq!((at(0.0), at(3.9), at(4.0), at(7.9), at(8.0), at(11.9)), (2.0, 2.0, 0.0, 0.0, 1.0, 1.0), "Solo, Verse, Chorus");
}

#[test]
fn a_range_cut_and_paste_carries_the_pedal_changes() {
    let (mut s, id) = session();
    snapshots(&mut s, id);
    s.run("range.set", json!({ "start": 4.0, "end": 8.0 })).unwrap();
    s.run("range.cut", json!({})).unwrap();
    let lane = &lanes(&s, id)[0];
    assert_eq!((lane.value_at(3.9), lane.value_at(4.0)), (Some(0.0), Some(2.0)), "the chorus gone, the solo moved up");
    s.run("cursor.set", json!({ "seconds": 8.0 })).unwrap();
    s.run("range.paste", json!({})).unwrap();
    let lane = &lanes(&s, id)[0];
    assert_eq!((lane.value_at(7.9), lane.value_at(8.0), lane.value_at(12.0)), (Some(2.0), Some(1.0), Some(2.0)));
}

#[test]
fn the_document_keeps_the_port_the_map_and_the_controller_lanes() {
    let (mut s, id) = session();
    s.run("track.set_midi_output", json!({ "port": "Helix", "channel": 2 })).unwrap();
    snapshots(&mut s, id);
    s.run("automation.add", json!({ "target": "program" })).unwrap();
    let text = s.project().to_json();
    assert!(text.contains("\"midi_out\": {") && text.contains("\"device_map\": \"pedal\""), "{text}");
    assert!(text.contains("\"cc\": {") && text.contains("\"program\""), "{text}");
    let back = Project::from_json(&text).unwrap();
    assert_eq!(back, *s.project());
    assert_eq!(back.to_json(), text);
    // A track without them writes neither.
    let plain = Project::new();
    let mut with_track = plain.clone();
    let root = Parent::Root;
    Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track: Track::new("x") }.apply(&mut with_track).unwrap();
    let text = with_track.to_json();
    assert!(!text.contains("midi_out") && !text.contains("device_map"));
}

#[test]
fn a_controller_named_on_the_track_names_its_row_over_the_map_and_an_empty_name_gives_the_map_s_back() {
    let (mut s, id) = session();
    s.run("track.set_device_map", json!({ "map": "pedal" })).unwrap();
    s.run("automation.add", json!({ "target": "cc:11" })).unwrap();
    step(&mut s, "track.name_controller", json!({ "control": "cc11", "name": "Wah" }));
    assert_eq!(s.undo_title(), Some("Name a controller of the tracks"));
    assert_eq!(props(&s, id).control_names.get("cc11").map(String::as_str), Some("Wah"));
    assert_eq!(lanes(&s, id)[0].name, "CC 11 · Wah", "the row takes the name");
    // A row added afterwards is named so too.
    step(&mut s, "track.name_controller", json!({ "control": "bend", "name": "Whammy" }));
    s.run("automation.add", json!({ "target": "bend" })).unwrap();
    assert_eq!(lanes(&s, id)[1].name, "Pitch bend · Whammy");
    step(&mut s, "track.name_controller", json!({ "control": "cc11" }));
    assert!(!props(&s, id).control_names.contains_key("cc11"));
    assert_eq!(lanes(&s, id)[0].name, "CC 11 · Expression", "the map's name back");
    let why = refused(&mut s, "track.name_controller", json!({ "control": "cc200", "name": "x" }));
    assert_eq!(why, "“cc200” is no controller: cc0 to cc127, bend, pressure or program");
}
