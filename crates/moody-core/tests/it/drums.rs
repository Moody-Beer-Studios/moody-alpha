//! The Drum machine's pads and the Sampler's sound, as actions set them.

use moody_core::Session;
use moody_core::drums::{DRUMS, KIT_MAP, SAMPLER};
use moody_model::{FxKind, PadSound, Project};
use serde_json::json;

fn with(kind: &str) -> (Session, String) {
    let mut s = Session::new(Project::new());
    s.run("track.add_instrument", json!({ "kind": kind })).unwrap();
    let fx = s.project().tracks[0].props.fx[0].id.to_string();
    (s, fx)
}

#[test]
fn a_new_drum_machine_track_has_the_moody_kit_and_its_pads_for_a_drum_map() {
    let (s, _) = with(DRUMS);
    let track = &s.project().tracks[0];
    assert_eq!(track.props.name, "Drums");
    assert_eq!(track.props.drum_map.as_deref(), Some(KIT_MAP));
    let pads = &track.props.fx[0].pads;
    assert_eq!(pads.len(), 16);
    assert_eq!((pads[0].key, pads[0].name.as_str()), (36, "Kick"));
    assert_eq!(pads[0].sound, Some(PadSound::Voice("kick".into())));
    assert_eq!(pads[8].choke, 1, "the open hat is choked by the closed one");
    assert_eq!((pads[15].name.as_str(), &pads[15].sound), ("Pad 16", &None));
}

#[test]
fn a_pad_takes_a_sound_a_name_a_key_and_a_choke_group_and_refuses_a_key_another_pad_has() {
    let (mut s, fx) = with(DRUMS);
    for (id, arg, value) in [
        ("drums.set_pad_sound", "sound", json!("clap")),
        ("drums.rename_pad", "name", json!("Clap 2")),
        ("drums.set_pad_key", "key", json!(40)),
        ("drums.set_pad_choke", "choke", json!(2)),
    ] {
        s.run(id, json!({ "fx": fx, "pad": 14, arg: value })).unwrap();
    }
    let pad = s.project().tracks[0].props.fx[0].pads[13].clone();
    assert_eq!((pad.key, pad.name.as_str(), pad.choke), (40, "Clap 2", 2));
    assert_eq!(pad.sound, Some(PadSound::Voice("clap".into())));
    assert!(s.run("drums.set_pad_key", json!({ "fx": fx, "pad": 14, "key": 36 })).is_err(), "the kick has 36");
    assert!(s.run("drums.clear_pad", json!({ "fx": fx, "pad": 17 })).is_err());
    assert!(s.run("drums.set_pad_sound", json!({ "fx": fx, "pad": 1, "sound": "no/such/file.wav" })).is_err());
}

#[test]
fn files_dropped_on_a_pad_fill_it_and_the_empty_pads_after_it_each_named_after_its_file() {
    let dir = std::env::temp_dir().join(format!("moody-core-drums-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let files: Vec<String> = ["Snap.wav", "Tamb.wav"]
        .iter()
        .map(|n| {
            let p = dir.join(n);
            std::fs::write(&p, b"").unwrap();
            p.to_string_lossy().into_owned()
        })
        .collect();
    let (mut s, fx) = with(DRUMS);
    s.run("drums.fill_pads", json!({ "fx": fx, "pad": 14, "paths": files.join("\n") })).unwrap();
    let pads = &s.project().tracks[0].props.fx[0].pads;
    assert_eq!(pads[13].name, "Snap");
    assert_eq!(pads[14].sound, Some(PadSound::File(files[1].clone())));
    assert_eq!(pads[15].sound, None);
    s.undo();
    assert_eq!(s.project().tracks[0].props.fx[0].pads[13].sound, None, "one undo step");
    // Dropped on the kick, the second file goes to the first empty pad: the kit's sounds stay.
    s.run("drums.fill_pads", json!({ "fx": fx, "pad": 1, "paths": files.join("\n") })).unwrap();
    let pads = &s.project().tracks[0].props.fx[0].pads;
    assert_eq!((pads[0].name.as_str(), pads[1].name.as_str(), pads[13].name.as_str()), ("Snap", "Rim", "Tamb"));
}

#[test]
fn a_sampler_track_plays_the_file_it_is_given() {
    let (mut s, fx) = with(SAMPLER);
    let track = &s.project().tracks[0];
    assert!(matches!(&track.props.fx[0].kind, FxKind::Builtin { name, .. } if name == SAMPLER));
    assert_eq!(track.props.drum_map, None);
    let file = std::env::temp_dir().join(format!("moody-core-sampler-{}.wav", std::process::id()));
    std::fs::write(&file, b"").unwrap();
    s.run("fx.set_file", json!({ "fx": fx, "path": file.to_string_lossy() })).unwrap();
    assert_eq!(s.project().tracks[0].props.fx[0].file.as_deref(), Some(&*file.to_string_lossy()));
}

#[test]
fn an_item_sliced_to_a_drum_machine_gives_a_pad_and_a_note_per_hit_and_is_muted_in_one_undo_step() {
    use moody_model::{Item, Op, Source, SourceId, Track, TrackSlot};
    let mut s = Session::new(Project::new());
    let source = Source {
        id: SourceId::new(),
        path: "audio/loop.wav".into(),
        hash: "h".into(),
        rate: 48_000,
        channels: 1,
        frames: 480_000,
    };
    let track = Track::new("Loop");
    let (lane, source_id) = (track.lanes[0].id, source.id);
    // The item plays seconds 2 to 6 of its file from second 1 of the song.
    let item = Item::new(source.id, 1.0, 4.0, 2.0);
    let item_id = item.id;
    s.edit("Set up", |t| {
        t.apply(Op::AddSource(source))?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: moody_model::Parent::Root, index: 0 }, track })?;
        t.apply(Op::InsertItem { lane, item })
    })
    .unwrap();
    s.view_mut().selection.items = [item_id].into();
    let args = json!({ "folder": "/songs/one" });
    assert!(s.run("item.slice_to_pads", args.clone()).is_err(), "not before its hits are known");
    let onsets = [2.0, 3.0, 4.5].iter().map(|t| moody_analysis::Onset { frame: (t * 48_000.0) as u64, strength: 60.0 }).collect();
    let levels = moody_analysis::Levels { step: 480, energies: Vec::new() };
    s.set_analysis(source_id, std::sync::Arc::new(moody_analysis::Analysis { rate: 48_000, onsets, levels }));
    s.run("item.slice_to_pads", args).unwrap();
    let tracks = &s.project().tracks;
    assert_eq!(tracks.len(), 2);
    let new = &tracks[1];
    assert_eq!((new.props.name.as_str(), new.props.drum_map.as_deref()), ("loop slices", Some(KIT_MAP)));
    let pads = &new.props.fx[0].pads;
    let file = "/songs/one/audio/loop.wav".to_string();
    assert_eq!(pads[0].sound, Some(PadSound::Slice { file: file.clone(), from: 96_000, to: 144_000 }));
    assert_eq!(pads[2].sound, Some(PadSound::Slice { file, from: 216_000, to: 288_000 }), "the last runs to the item's end");
    assert_eq!((pads[0].name.as_str(), pads[3].sound.clone()), ("Slice 1", None));
    let notes = &new.lanes[0].items[0].midi().unwrap().clip.notes;
    assert_eq!(notes.iter().map(|n| n.pitch).collect::<Vec<_>>(), [36, 37, 38]);
    assert_eq!(new.lanes[0].items[0].start, 1.0);
    assert!(tracks[0].lanes[0].items[0].mute, "the item is muted: the slices play it");
    s.undo();
    assert_eq!(s.project().tracks.len(), 1);
    assert!(!s.project().tracks[0].lanes[0].items[0].mute);
}

#[test]
fn a_pad_sent_to_a_track_of_its_own_is_played_there_from_the_kits_midi_and_comes_back() {
    let (mut s, fx) = with(DRUMS);
    s.run("fx.set_param", json!({ "fx": fx, "param": "pad3_tune", "value": -3.0 })).unwrap();
    s.run("drums.pad_to_track", json!({ "fx": fx, "pad": 3 })).unwrap();
    let tracks = &s.project().tracks;
    let (kit, own) = (&tracks[0], &tracks[1]);
    assert_eq!(own.props.name, "Snare");
    assert_eq!(own.props.midi_in.as_ref().and_then(|m| m.track), Some(kit.id), "it hears the kit");
    assert_eq!(kit.props.fx[0].pads[2].out, Some(own.id));
    let pads = &own.props.fx[0].pads;
    assert_eq!(pads.iter().filter(|p| p.sound.is_some()).count(), 1, "the snare alone");
    assert_eq!((pads[2].key, pads[2].out), (38, None));
    let moody_model::FxKind::Builtin { params, .. } = &own.props.fx[0].kind else { panic!() };
    assert_eq!(params.get("pad3_tune"), Some(&-3.0), "with its values");
    assert!(s.run("drums.pad_to_track", json!({ "fx": fx, "pad": 3 })).is_err(), "once");
    assert!(s.run("drums.pad_to_track", json!({ "fx": fx, "pad": 16 })).is_err(), "an empty pad");
    s.run("drums.pad_to_kit", json!({ "fx": fx, "pad": 3 })).unwrap();
    assert_eq!(s.project().tracks[0].props.fx[0].pads[2].out, None);
    assert_eq!(s.project().tracks.len(), 1, "its track goes");
    s.undo();
    // Deleting the pad's track by hand puts it back in its kit too.
    let own = s.project().tracks[1].id;
    s.view_mut().selection.tracks = [own].into();
    s.run("track.delete", serde_json::Value::Null).unwrap();
    assert_eq!(s.project().tracks[0].props.fx[0].pads[2].out, None);
    s.undo();
    s.undo();
    s.undo();
    assert_eq!(s.project().tracks.len(), 1, "one undo step");
}

#[test]
fn a_kit_loaded_into_a_drum_machine_replaces_its_pads_and_values_and_a_track_can_start_with_one() {
    let mut s = Session::new(Project::new());
    s.run("track.add_instrument", json!({ "kind": "drums:boom" })).unwrap();
    let pads = s.project().tracks[0].props.fx[0].pads.clone();
    assert_eq!(pads[0].sound, Some(PadSound::Voice("boom_kick".into())));
    assert_eq!(pads[15].name, "High conga");
    let fx = s.project().tracks[0].props.fx[0].id.to_string();
    s.run("fx.set_param", json!({ "fx": fx, "param": "pad1_tune", "value": 5.0 })).unwrap();
    s.run("drums.set_kit", json!({ "fx": fx, "kit": "punch" })).unwrap();
    let slot = &s.project().tracks[0].props.fx[0];
    assert_eq!(slot.pads[0].sound, Some(PadSound::Voice("punch_kick".into())));
    assert_eq!(slot.pads[11].sound, None, "the punch kit has 11 pads");
    let moody_model::FxKind::Builtin { params, .. } = &slot.kind else { panic!() };
    assert!(!params.contains_key("pad1_tune"), "the values start anew");
    assert!(s.run("drums.set_kit", json!({ "fx": fx, "kit": "eight-oh-eight" })).is_err());
    s.undo();
    assert_eq!(s.project().tracks[0].props.fx[0].pads[0].sound, Some(PadSound::Voice("boom_kick".into())));
}
