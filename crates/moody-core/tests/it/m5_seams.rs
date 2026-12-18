//! Where the pieces of M5, built side by side, meet each other and M4: the stretch
//! actions on MIDI items and on selections and edit groups of MIDI and audio, note edits
//! and controller lanes on a frozen track, controller lanes through the automation
//! machinery, and recording and capture of MIDI and audio together.

use crate::quantize::hits;
use moody_analysis::Analysis;
use moody_core::{Error, Session};
use moody_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const RATE: u32 = 48_000;

/// "Mic" with an audio item of four hits (each 30 ms late of the beat at 120 bpm) and
/// "Trigger", a track that takes MIDI with an item of a note on each beat, both from 0 to
/// 2 s of their files, placed at 1 s; and "Ref", whose hits are on the beat.
struct Kit {
    s: Session,
    mic: TrackId,
    trigger: TrackId,
    audio: ItemId,
    midi: ItemId,
}

fn audio_item(s: &mut Session, lane: LaneId, at: &[f64]) -> ItemId {
    let audio = hits(2.0, at);
    let id = SourceId::new();
    let source =
        Source { id, path: format!("audio/{id}.wav"), hash: id.to_string(), rate: RATE, channels: 1, frames: audio.len() as u64 };
    s.set_analysis(id, Arc::new(Analysis::of(RATE, &[audio])));
    let item = Item::new(id, 1.0, 2.0, 0.0);
    let item_id = item.id;
    s.edit("Add", |t| {
        t.apply(Op::AddSource(source))?;
        t.apply(Op::InsertItem { lane, item })
    })
    .unwrap();
    item_id
}

fn beats() -> Clip {
    Clip::new((0..4).map(|i| Note::new(i * PPQ, PPQ / 2, 36, 100)).collect(), Vec::new())
}

fn kit() -> Kit {
    let mut s = Session::new(Project::new());
    let root = Parent::Root;
    let (mic, mut trigger, reference) = (Track::new("Mic"), Track::new("Trigger"), Track::new("Ref"));
    trigger.props.midi_in = Some(MidiIn::default());
    let ids = (mic.id, trigger.id, reference.id);
    let lanes = (mic.lanes[0].id, trigger.lanes[0].id, reference.lanes[0].id);
    let notes = Item::new_midi(beats(), 1.0, 2.0);
    let midi = notes.id;
    s.edit("Set up", |t| {
        for (index, track) in [mic, trigger, reference].into_iter().enumerate() {
            t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index }, track })?;
        }
        t.apply(Op::InsertItem { lane: lanes.1, item: notes })
    })
    .unwrap();
    let audio = audio_item(&mut s, lanes.0, &[0.03, 0.53, 1.03, 1.53]);
    audio_item(&mut s, lanes.2, &[0.0, 0.5, 1.0, 1.5]);
    Kit { s, mic: ids.0, trigger: ids.1, audio, midi }
}

impl Kit {
    fn grouped() -> Kit {
        let mut k = kit();
        k.s.view_mut().selection.tracks = [k.mic, k.trigger].into();
        k.s.run("group.toggle", Value::Null).unwrap();
        k.s.view_mut().selection.tracks.clear();
        k
    }

    fn select(&mut self, items: &[ItemId]) {
        self.s.view_mut().selection.items = items.iter().copied().collect();
    }

    fn get(&self, id: ItemId) -> Item {
        self.s.project().item(id).unwrap().item.clone()
    }

    fn refused(&mut self, id: &str, args: Value) -> String {
        let before = self.s.project().clone();
        let why = match self.s.run(id, args) {
            Err(Error::Refused(why)) => why,
            other => panic!("{id} was not refused: {other:?}"),
        };
        assert!(*self.s.project() == before, "{id} left the project as it was");
        why
    }
}

/// Every item of the project is whole: a MIDI item has no warp, no fades and plays
/// forwards, and the document can be written and read.
fn sound(s: &Session) {
    for track in s.project().all_tracks() {
        for item in track.items().filter(|i| i.is_midi()) {
            assert!(item.warp.is_empty(), "a MIDI item with a warp map");
            assert!(!item.reversed && item.fade_in.len == 0.0 && item.fade_out.len == 0.0);
        }
    }
    let text = serde_json::to_string(s.project()).unwrap();
    serde_json::from_str::<Project>(&text).unwrap();
}

// 1. The stretch work's actions on MIDI items.

#[test]
fn every_timing_action_refuses_a_midi_item_in_words_and_leaves_it_alone() {
    let mut k = kit();
    let midi = k.midi;
    k.select(&[midi]);
    let id = midi.to_string();
    for (action, args, word) in [
        ("item.add_warp_marker", json!({ "item": id, "at": 2.0 }), "audio"),
        ("item.move_warp_marker", json!({ "item": id, "from": 2.0, "to": 2.1 }), "audio"),
        ("item.remove_warp_marker", json!({ "item": id, "at": 2.0 }), "audio"),
        ("item.stretch_to", json!({ "item": id, "start": 1.0, "end": 4.0 }), "audio"),
        ("item.set_stretch", json!({ "ratio": 1.5 }), "audio"),
        ("item.quantize_transients", json!({}), "audio"),
        ("item.align_to_track", json!({ "reference": "Ref" }), "audio"),
        ("item.split_at_transients", json!({}), "transients"),
        ("item.toggle_reverse", json!({}), "audio"),
        ("item.set_fade_in", json!({ "seconds": 0.1 }), "MIDI"),
    ] {
        let why = k.refused(action, args);
        assert!(why.contains(word), "{action}: {why}");
    }
    // What is offered only for warped items is not offered for it.
    assert!(!k.s.enabled("item.clear_warp"));
    assert!(!k.s.enabled("item.even_out_levels"), "one item has nothing to be evened with");
    sound(&k.s);
}

#[test]
fn a_selection_of_midi_and_audio_is_stretched_quantized_and_evened_on_its_audio_alone() {
    let mut k = kit();
    let (audio, midi) = (k.audio, k.midi);
    let notes = k.get(midi);
    k.select(&[audio, midi]);
    k.s.run("item.quantize_transients", json!({})).unwrap();
    assert!(!k.get(audio).warp.is_empty(), "the audio's hits are pulled to the grid");
    assert_eq!(k.get(midi), notes, "the notes are where they were: Quantize notes is theirs");
    k.s.undo();
    k.s.run("item.set_stretch", json!({ "ratio": 1.25 })).unwrap();
    assert_eq!(k.get(audio).len, 2.5);
    assert_eq!(k.get(midi), notes);
    k.s.undo();
    k.s.run("item.align_to_track", json!({ "reference": "Ref" })).unwrap();
    assert!((k.get(audio).start - 0.97).abs() < 1e-3, "30 ms earlier, onto Ref's hits: {}", k.get(audio).start);
    assert_eq!(k.get(midi), notes);
    k.s.undo();
    k.s.run("item.split_at_transients", json!({})).unwrap();
    assert_eq!(k.s.project().track(k.trigger).unwrap().lanes[0].items.len(), 1, "notes are not cut at hits");
    assert!(k.s.project().track(k.mic).unwrap().lanes[0].items.len() > 1);
    k.s.undo();
    // Two items, one of them audio: nothing to even out, said in words.
    let why = k.refused("item.even_out_levels", json!({}));
    assert!(why.contains("two or more selected audio items"), "{why}");
    sound(&k.s);
}

// A trigger beside its mic in an edit group (C-7 comps them as one).

#[test]
fn a_warp_of_the_mic_in_a_group_with_a_trigger_is_refused_whole_and_says_how_to_go_on() {
    let mut k = Kit::grouped();
    let (audio, midi) = (k.audio, k.midi);
    let id = audio.to_string();
    k.select(&[audio]);
    // The notes cannot be stretched with the audio, so the two would come apart: refused,
    // naming the track, as every edit a group cannot make alike.
    for (action, args) in [
        ("item.move_warp_marker", json!({ "item": id, "from": 2.0, "to": 2.1 })),
        ("item.set_stretch", json!({ "ratio": 1.25 })),
        ("item.stretch_to", json!({ "item": id, "start": 1.0, "end": 4.0 })),
        ("item.quantize_transients", json!({})),
        ("item.align_to_track", json!({ "reference": "Ref" })),
    ] {
        let why = k.refused(action, args);
        assert!(why.contains("Trigger") && why.contains("suspend edit groups"), "{action}: {why}");
    }
    // Suspended, the mic is timed alone.
    k.s.run("group.toggle_suspended", Value::Null).unwrap();
    k.s.run("item.quantize_transients", json!({})).unwrap();
    assert!(!k.get(audio).warp.is_empty());
    assert!(k.get(midi).warp.is_empty());
    sound(&k.s);
}

#[test]
fn splitting_at_transients_in_a_group_cuts_the_trigger_where_the_mic_is_cut() {
    let mut k = Kit::grouped();
    let (audio, midi) = (k.audio, k.midi);
    // Notes have no transients of their own: with only the trigger chosen it says so.
    k.select(&[midi]);
    let why = k.refused("item.split_at_transients", json!({}));
    assert!(why.contains("no transients"), "{why}");
    k.select(&[audio]);
    k.s.run("item.split_at_transients", json!({})).unwrap();
    let shape = |k: &Kit, t: TrackId| -> Vec<(f64, f64)> {
        k.s.project().track(t).unwrap().lanes[0].items.iter().map(|i| (i.start, i.len)).collect()
    };
    assert!(shape(&k, k.mic).len() > 1, "cut at the mic's hits");
    assert_eq!(shape(&k, k.mic), shape(&k, k.trigger));
    sound(&k.s);
}

// 2. A frozen track: what its file holds is its notes and what its instrument is sent.

fn frozen_keys() -> (Session, TrackId, ItemId) {
    let mut s = Session::new(Project::new());
    let root = Parent::Root;
    let mut keys = Track::new("Keys");
    keys.props.midi_in = Some(MidiIn::default());
    keys.props.fx.push(FxSlot::new(FxKind::builtin("test.synth")));
    let (id, lane) = (keys.id, keys.lanes[0].id);
    let item = Item::new_midi(beats(), 1.0, 2.0);
    let item_id = item.id;
    let mut bend = AutoLane::controller(AutoTarget::Bend, "Pitch bend", false, 0.0, 16383.0);
    bend.points = vec![AutoPoint::new(0.0, 8192.0), AutoPoint::new(1.0, 12000.0)];
    let bend_id = bend.id;
    s.edit("Set up", |t| {
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track: keys })?;
        t.apply(Op::InsertItem { lane, item })?;
        let mut automation = t.project().track(id).unwrap().automation.clone();
        automation.lanes.push(bend);
        t.apply(Op::SetAutomation { owner: AutoOwner::Track(id), automation })
    })
    .unwrap();
    let props = TrackProps { freeze: Some(Freeze::new(SourceId::new(), "k")), ..s.project().track(id).unwrap().props.clone() };
    s.edit("Freeze “Keys”", |t| t.apply(Op::SetTrack { id, props })).unwrap();
    s.view_mut().selection.tracks = [id].into();
    s.view_mut().selection.items = [item_id].into();
    _ = bend_id;
    (s, id, item_id)
}

#[test]
fn the_notes_and_controller_lanes_of_a_frozen_instrument_track_cannot_be_changed() {
    let (mut s, track, item) = frozen_keys();
    let id = item.to_string();
    let lane = s.project().track(track).unwrap().automation.lanes[0].id.to_string();
    // Copying changes nothing, so it is free: its paste is not.
    s.run("note.copy", json!({ "item": id, "notes": "0" })).unwrap();
    for (action, args) in [
        ("note.add", json!({ "item": id, "beat": 0.25, "pitch": 64 })),
        ("note.delete", json!({ "item": id, "notes": "0" })),
        ("note.move", json!({ "item": id, "notes": "0", "beats": 0.5 })),
        ("note.transpose", json!({ "item": id, "notes": "0", "semitones": 2 })),
        ("note.set_velocity", json!({ "item": id, "notes": "0", "velocity": 20 })),
        ("note.resize", json!({ "item": id, "notes": "0", "end": 0.25 })),
        ("note.duplicate_to", json!({ "item": id, "notes": "0", "beats": 0.5 })),
        ("note.split", json!({ "item": id, "notes": "0", "beat": 0.25 })),
        ("note.add_many", json!({ "item": id, "beats": "0.25, 0.75", "pitch": 38 })),
        ("note.cut", json!({ "item": id, "notes": "0" })),
        ("note.paste", json!({ "item": id, "beat": 0.5 })),
        ("note.duplicate", json!({ "item": id, "notes": "0" })),
        ("note.toggle_mute", json!({ "item": id, "notes": "0" })),
        ("item.add_midi", json!({ "start": 4.0 })),
        // The bend is heard through the instrument: it is in the file.
        ("automation.add_point", json!({ "lane": lane, "seconds": 0.5, "value": 3000.0 })),
        ("automation.remove", json!({ "lane": lane })),
        ("automation.add", json!({ "target": "cc:1" })),
        ("automation.set_mode", json!({ "mode": "off" })),
        // Sent to a port, the instrument would not be what is heard.
        ("track.set_midi_output", json!({ "port": "Pedal", "channel": 1 })),
    ] {
        let before = s.project().clone();
        match s.run(action, args) {
            Err(Error::Refused(why)) => assert!(why.contains("“Keys” is frozen"), "{action}: {why}"),
            other => panic!("{action} on a frozen track was not refused: {other:?}"),
        }
        assert!(*s.project() == before, "{action} changed the project");
    }
    // Its fader's lane plays after the file and stays free.
    s.run("automation.add", json!({ "target": "gain" })).unwrap();
}

// 4. Controller lanes through the automation machinery.

fn pedal() -> (Session, TrackId, String) {
    let mut s = Session::new(Project::new());
    let root = Parent::Root;
    let mut track = Track::new("Pedal");
    track.props.midi_out = Some(MidiOut { port: "Helix".into(), channel: 0 });
    track.props.device_map = Some("pedal".into());
    let id = track.id;
    s.set_device_maps(vec![DeviceMap {
        id: "pedal".into(),
        name: "Pedal".into(),
        channel: None,
        controllers: vec![],
        programs: vec![ProgramName { bank: Some(300), number: 12, name: "Big Lead".into() }],
    }]);
    s.edit("Set up", |t| t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track })).unwrap();
    s.view_mut().selection.tracks = [id].into();
    s.run("automation.add", json!({ "target": "program" })).unwrap();
    let lane = s.project().track(id).unwrap().automation.lanes[0].id.to_string();
    (s, id, lane)
}

fn points(s: &Session, track: TrackId, lane: usize) -> Vec<(f64, f64)> {
    s.project().track(track).unwrap().automation.lanes[lane].points.iter().map(|p| (p.t, p.v)).collect()
}

#[test]
fn a_program_with_its_bank_keeps_its_value_through_duplicate_time_cut_paste_and_a_track_copy() {
    use moody_model::midi::{program_of, program_value};
    let (mut s, track, lane) = pedal();
    let big = program_value(Some(300), 12);
    for (t, v) in [(0.0, 5.0), (4.0, big), (6.0, 7.0)] {
        s.run("automation.add_point", json!({ "lane": lane, "seconds": t, "value": v })).unwrap();
    }
    assert_eq!(program_of(points(&s, track, 0)[1].1), (Some(300), 12));
    // The stretch with the banked program, twice over.
    s.run("range.set", json!({ "start": 3.0, "end": 5.0 })).unwrap();
    s.run("range.duplicate", Value::Null).unwrap();
    let after = points(&s, track, 0);
    assert!(after.iter().any(|(t, v)| *v == big && *t >= 5.0), "the copy holds the banked program: {after:?}");
    assert!(after.iter().all(|(_, v)| *v == 5.0 || *v == 7.0 || *v == big), "no value in between: {after:?}");
    s.undo();
    // Cut and pasted later: the same whole value, not one read off a ramp.
    s.run("range.set", json!({ "start": 3.5, "end": 5.0 })).unwrap();
    s.run("range.cut", Value::Null).unwrap();
    assert!(points(&s, track, 0).iter().all(|(_, v)| *v == 5.0 || *v == 7.0 || *v == big));
    s.run("cursor.set", json!({ "seconds": 8.0 })).unwrap();
    s.run("range.paste", Value::Null).unwrap();
    let after = points(&s, track, 0);
    assert!(after.iter().any(|(t, v)| *v == big && *t >= 8.0), "{after:?}");
    assert!(after.iter().all(|(_, v)| *v == 5.0 || *v == 7.0 || *v == big), "{after:?}");
    // A copy of the track sends what it sends.
    s.view_mut().selection.tracks = [track].into();
    s.run("track.duplicate", Value::Null).unwrap();
    let copy = s.project().tracks[1].clone();
    assert_eq!(copy.props.midi_out, s.project().track(track).unwrap().props.midi_out);
    assert_eq!(copy.automation.lanes[0].points.len(), after.len());
    assert_eq!(copy.automation.lanes[0].target, AutoTarget::Program);
}

#[test]
fn a_controller_lane_is_read_or_off_and_its_mode_says_why_it_is_not_written_from_a_fader() {
    let (mut s, track, _) = pedal();
    // Touch and latch record a control that is moved while playing: no control of the
    // window sends a program, so on a track with only controller lanes they would write
    // nothing; they are still modes of the track (its fader's lane may come later).
    for mode in ["touch", "latch", "read", "off"] {
        s.run("automation.set_mode", json!({ "mode": mode })).unwrap();
    }
    assert_eq!(s.project().track(track).unwrap().automation.mode, AutoMode::Off);
    // Written values land on the lane as whole steps.
    s.run("automation.set_mode", json!({ "mode": "read" })).unwrap();
    let lane = s.project().track(track).unwrap().automation.lanes[0].id.to_string();
    s.run("automation.write", json!({ "lane": lane, "start": 1.0, "end": 2.0, "points": "1:3.4 1.5:90.7" })).unwrap();
    let written = points(&s, track, 0);
    assert!(written.iter().all(|(_, v)| v.fract() == 0.0), "a program is a whole number: {written:?}");
}

#[test]
fn controller_lanes_follow_the_items_of_their_track_as_the_mix_s_lanes_do() {
    let mut k = kit();
    let (trigger, midi) = (k.trigger, k.midi);
    k.s.view_mut().selection.tracks = [trigger].into();
    k.s.run("automation.add", json!({ "target": "cc:74" })).unwrap();
    let lane = k.s.project().track(trigger).unwrap().automation.lanes[0].id.to_string();
    for (t, v) in [(0.0, 0.0), (0.5, 0.0), (1.0, 100.0), (1.5, 0.0), (8.0, 0.0)] {
        k.s.run("automation.add_point", json!({ "lane": lane, "seconds": t, "value": v })).unwrap();
    }
    k.select(&[midi]);
    k.s.run("item.move_by", json!({ "seconds": 2.0 })).unwrap();
    let after = points(&k.s, trigger, 0);
    assert!(after.iter().any(|(t, v)| (*t - 3.0).abs() < 1e-9 && *v == 100.0), "the sweep went with its notes: {after:?}");
}

// The document, macros.

#[test]
fn a_project_using_everything_m5_added_reads_back_as_it_was_written_to_the_last_bit() {
    let mut k = kit();
    let (audio, midi, trigger, mic) = (k.audio, k.midi, k.trigger, k.mic);
    // Warp markers from a quantize, pieces from a split at hits (times that are no round
    // numbers), a port, a channel, a device map, a drum map, controller lanes, notes edited.
    k.select(&[audio]);
    k.s.run("item.quantize_transients", json!({ "strength": 70.0 })).unwrap();
    k.s.run("item.split_at_transients", json!({})).unwrap();
    k.s.view_mut().selection.tracks = [trigger].into();
    k.s.run("track.set_midi_output", json!({ "port": "Helix", "channel": 4 })).unwrap();
    k.s.run("track.set_drum_map", json!({ "map": "General MIDI" })).unwrap();
    for target in ["program", "cc:69", "bend", "pressure"] {
        k.s.run("automation.add", json!({ "target": target })).unwrap();
    }
    let lane = k.s.project().track(trigger).unwrap().automation.lanes[1].id.to_string();
    k.s.run("automation.add_point", json!({ "lane": lane, "seconds": 1.0 / 3.0, "value": 2.0 })).unwrap();
    k.select(&[midi]);
    k.s.run("note.quantize", json!({ "item": midi.to_string(), "notes": "all", "grid": 1.0 / 3.0, "strength": 50.0 })).unwrap();
    k.s.run("item.move_by", json!({ "seconds": 0.1 })).unwrap();
    let project = k.s.project().clone();
    assert!(project.track(mic).unwrap().items().any(|i| !i.warp.is_empty()));
    let text = project.to_json();
    let back = Project::from_json(&text).unwrap();
    assert!(back == project, "the document read back is not the project that was written");
    assert_eq!(back.to_json(), text);
}

#[test]
fn a_macro_of_m5_s_actions_is_one_undo_step_and_stops_whole_where_a_step_is_refused() {
    use moody_core::{Macro, MacroStep, Macros};
    let step = |action: &str, args: Value| MacroStep { action: action.into(), args };
    let mut k = kit();
    let (midi, trigger) = (k.midi, k.trigger);
    let id = midi.to_string();
    let macros = Macros::new(vec![
        Macro {
            id: "macro.tighten".into(),
            title: "Tighten the trigger".into(),
            steps: vec![
                step("note.select", json!({ "item": id, "notes": "all" })),
                step("note.quantize", json!({ "item": id, "notes": "all", "grid": 0.5 })),
                step("note.set_velocity", json!({ "item": id, "notes": "all", "velocity": 90 })),
                step("automation.add", json!({ "target": "cc:11" })),
            ],
        },
        Macro {
            id: "macro.wrong".into(),
            title: "Stretch the notes".into(),
            steps: vec![
                step("note.transpose", json!({ "item": id, "notes": "all", "semitones": 12 })),
                step("item.set_stretch", json!({ "ratio": 2.0 })),
            ],
        },
    ]);
    k.select(&[midi]);
    k.s.view_mut().selection.tracks = [trigger].into();
    let before = k.s.project().clone();
    k.s.run_macro(&macros, "macro.tighten").unwrap();
    assert_eq!(k.s.undo_title(), Some("Tighten the trigger"));
    assert!(k.get(midi).midi().unwrap().clip.notes.iter().all(|n| n.vel == 90));
    assert_eq!(k.s.project().track(trigger).unwrap().automation.lanes.len(), 1);
    assert!(k.s.undo());
    assert!(*k.s.project() == before, "one undo takes back every step");
    // A step that MIDI refuses takes the whole macro back, in its words.
    k.select(&[midi]);
    let why = k.s.run_macro(&macros, "macro.wrong").unwrap_err().to_string();
    assert!(why.contains("only audio items are stretched"), "{why}");
    assert!(*k.s.project() == before, "the transpose before it was not kept");
}
