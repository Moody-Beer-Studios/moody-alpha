//! The document across M4: a project an older build wrote reads and writes back byte for
//! byte, and a project using every feature M4 added to the document round-trips.

use moody_core::{Rendered, Session, Store, add_rendered};
use moody_model::*;
use serde_json::json;

/// Written by the model as it was before M4 (commit 2784713): a folder with a track, an
/// item with a fade and a name, a send, fx, a click region, sections, a marker, a tempo
/// change and a signature. Since moved to format 5, its one composition up into the project,
/// and called format 6, which changed nothing it holds.
const PRE_M4: &str = include_str!("pre-m4.json");

#[test]
fn a_project_written_before_m4_is_written_back_as_it_was() {
    let project = Project::from_json(PRE_M4).unwrap();
    assert_eq!(project.to_json(), PRE_M4);
    // And through the store, as the window saves it.
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("document-pre-m4");
    let _ = std::fs::remove_dir_all(&dir);
    let store = Store::create(&dir.join("Old")).unwrap();
    store.save(&project).unwrap();
    assert_eq!(std::fs::read_to_string(store.document()).unwrap(), PRE_M4);
    let (_, opened) = Store::open(&store.document()).unwrap();
    assert_eq!(opened, project);
}

#[test]
fn a_project_using_every_m4_feature_round_trips() {
    let mut s = Session::new(Project::from_json(PRE_M4).unwrap());
    let tracks: Vec<(TrackId, String)> = s.project().tracks_flat().iter().map(|(t, _)| (t.id, t.props.name.clone())).collect();
    let kick = tracks.iter().find(|(_, n)| n == "Kick").unwrap().0;
    let drums = tracks.iter().find(|(_, n)| n == "Drums").unwrap().0;
    // Automation of a track's fader and of an fx, a mode, and the master's fader.
    s.view_mut().selection.tracks = [kick].into();
    s.run("automation.add", json!({ "target": "gain" })).unwrap();
    s.run("automation.set_mode", json!({ "mode": "latch" })).unwrap();
    s.view_mut().selection.tracks = [drums].into();
    let eq = s.project().track(drums).unwrap().props.fx[0].id;
    s.run("automation.add", json!({ "target": format!("fx:{eq}:gain_2") })).unwrap();
    let lane = s.project().track(drums).unwrap().automation.lanes[0].id;
    s.run("automation.add_point", json!({ "lane": lane.to_string(), "seconds": 1.0, "value": 3.0 })).unwrap();
    s.edit("Master lane", |t| {
        let mut props = t.project().props.clone();
        let mut lane = AutoLane::mix(AutoTarget::Gain, "Master");
        lane.points = vec![AutoPoint::new(0.0, -6.0), AutoPoint::new(2.0, 0.0)];
        props.master.automation.lanes.push(lane);
        t.apply(Op::SetProject { props })
    })
    .unwrap();
    // A reversed item with a sensitivity of its own.
    let item = s.project().track(kick).unwrap().items().next().unwrap().id;
    s.view_mut().selection.items = [item].into();
    s.run("item.toggle_reverse", json!({})).unwrap();
    s.run("item.set_transient_sensitivity", json!({ "percent": 35.0 })).unwrap();
    // A visibility set, and the song's time edited over all of it.
    s.view_mut().selection.tracks = [kick].into();
    s.run("set.save", json!({ "name": "Kick only" })).unwrap();
    s.run("range.set", json!({ "start": 1.0, "end": 1.5 })).unwrap();
    s.run("range.duplicate", json!({})).unwrap();
    // An edit group (`⌘G` on the folder), and Kick's item rendered in place while groups
    // are suspended, as only then a track of a group renders alone.
    s.view_mut().selection.tracks = [drums].into();
    s.run("group.toggle", json!({})).unwrap();
    s.run("group.toggle_suspended", json!({})).unwrap();
    let file = Source {
        id: SourceId::new(),
        path: "audio/Hit rendered.wav".into(),
        hash: "r".into(),
        rate: 48_000,
        channels: 2,
        frames: 96_000,
    };
    let render = Rendered { track: kick, source: file, start: 1.0, len: 2.0, name: "Hit".into() };
    add_rendered(&mut s, "Render “Kick” in place", vec![render]).unwrap();
    // M5: an instrument track hearing one port, with a MIDI item of notes and events.
    s.run("track.add_instrument", json!({ "kind": "", "name": "Keys" })).unwrap();
    s.run("track.set_midi_input", json!({ "port": "Keys", "channel": 3 })).unwrap();
    s.run("item.add_midi", json!({ "start": 2.0 })).unwrap();
    s.run("note.add", json!({ "beat": 0.5, "pitch": 62, "velocity": 90, "channel": 3 })).unwrap();
    let keys = *s.view().selection.items.iter().next().unwrap();
    s.edit("Events", |t| {
        let mut item = t.project().item(keys).unwrap().item.clone();
        if let Content::Midi(midi) = &mut item.content {
            midi.clip_mut().controls.push(Control { at: 0, ch: 2, kind: ControlKind::Cc(1), value: 40 });
        }
        t.apply(Op::SetItem(item))
    })
    .unwrap();

    let project = s.project().clone();
    let text = project.to_json();
    for field in [
        "\"rendered\": true",
        "\"groups\"",
        "\"reversed\": true",
        "\"sensitivity\": 0.35",
        "\"sets\"",
        "\"automation\"",
        "\"mode\": \"latch\"",
        "\"midi_in\"",
        "\"480 960 62 90 ch3\"",
        "\"0 cc1 40 ch3\"",
    ] {
        assert!(text.contains(field), "{field} is not written");
    }
    let back = Project::from_json(&text).unwrap();
    assert_eq!(back, project);
    assert_eq!(back.to_json(), text);
}
