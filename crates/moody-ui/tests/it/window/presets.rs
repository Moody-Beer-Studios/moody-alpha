//! Track presets (DESIGN §6): saved from a track, made into one, put on others.

use super::*;
use moody_model::{FxKind, Input};
use serde_json::json;

/// The tracks' names without the "<test>-" that `Rig::with_tracks` puts before them.
fn names(rig: &Rig, test: &str) -> Vec<String> {
    let prefix = format!("{test}-");
    rig.track_names().into_iter().map(|n| n.strip_prefix(&prefix).map_or(n.clone(), str::to_string)).collect()
}

fn run(rig: &mut Rig, id: &str, args: serde_json::Value) {
    rig.app.session_mut().run(id, args).unwrap();
    rig.frame(vec![], NONE);
}

/// Guitar with a utility, input 3, a colour, a send to Verb, its fader down and muted.
fn guitar(test: &str) -> Rig {
    let mut rig = Rig::with_tracks(test, &["Guitar", "Verb"]);
    let [guitar, verb] = rig.track_ids()[..] else { unreachable!() };
    rig.app.session_mut().view_mut().selection.tracks = [guitar].into();
    run(&mut rig, "fx.add", json!({ "kind": "utility" }));
    run(&mut rig, "track.set_input", json!({ "first": 3 }));
    run(&mut rig, "track.set_colour", json!({ "colour": "#336699" }));
    run(&mut rig, "send.add", json!({ "to": verb.to_string(), "db": -9.0 }));
    run(&mut rig, "track.set_gain", json!({ "db": -12.0 }));
    run(&mut rig, "track.toggle_mute", json!({}));
    rig
}

#[test]
fn a_saved_track_preset_makes_a_track_with_its_set_up() {
    let test = "preset-save-add";
    let mut rig = guitar(test);
    rig.palette("Save track preset", &["Amp"]);
    assert!(Rig::home(test).join("track-presets/Amp.json").exists());
    assert_eq!(rig.app.track_presets().iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Amp"]);

    rig.palette("Add track from preset", &["Amp"]);
    // Under the selected track, with the name the track had.
    assert_eq!(names(&rig, test), ["Guitar", "Guitar", "Verb"]);
    let (old, new) = (rig.tracks()[0].props.clone(), rig.tracks()[1].props.clone());
    assert_eq!(new.fx.len(), 1);
    assert_eq!(new.fx[0].kind, FxKind::builtin("utility"));
    assert_ne!(new.fx[0].id, old.fx[0].id, "an instance of its own");
    assert_eq!(new.input, Some(Input { first: 3, count: 1 }));
    assert_eq!(new.colour, old.colour);
    assert_eq!(new.sends.len(), 1);
    assert_eq!((new.sends[0].to, new.sends[0].gain_db), (rig.track_ids()[2], -9.0));
    // The mix of the song is not a set-up.
    assert_eq!((new.gain_db, new.mute), (0.0, false));
    assert_eq!(rig.selected_track_ids(), [rig.track_ids()[1]]);
}

#[test]
fn a_preset_put_on_a_track_replaces_its_set_up_and_keeps_its_name_and_mix() {
    let test = "preset-apply";
    let mut rig = guitar(test);
    rig.palette("Save track preset", &["Amp"]);
    let verb = rig.track_ids()[1];
    rig.app.session_mut().view_mut().selection.tracks = [verb].into();
    run(&mut rig, "fx.add", json!({ "kind": "reverb" }));
    run(&mut rig, "track.set_gain", json!({ "db": -3.0 }));
    rig.palette("Apply track preset", &["Amp"]);
    let props = rig.tracks()[1].props.clone();
    assert_eq!(props.name, format!("{test}-Verb"));
    assert_eq!(props.fx.iter().map(|f| f.kind.clone()).collect::<Vec<_>>(), [FxKind::builtin("utility")]);
    assert_eq!(props.gain_db, -3.0);
    // Its send was to itself: not made, and said.
    assert!(props.sends.is_empty());
    assert!(rig.status().iter().any(|s| s.contains("no send to") && s.contains("Verb”")), "{:?}", rig.status());
    rig.key(Key::Z, CMD);
    assert_eq!(rig.tracks()[1].props.fx[0].kind, FxKind::builtin("reverb"), "one undo step");
}

#[test]
fn a_preset_saved_again_replaces_the_old_and_one_removed_is_gone() {
    let test = "preset-replace";
    let mut rig = guitar(test);
    rig.palette("Save track preset", &["Amp"]);
    run(&mut rig, "fx.add", json!({ "kind": "reverb" }));
    rig.palette("Save track preset", &["Amp"]);
    assert!(rig.status().iter().any(|s| s.contains("replaced")), "{:?}", rig.status());
    let presets = rig.app.track_presets();
    assert_eq!(presets.len(), 1);
    assert_eq!(presets[0].fx.len(), 2);
    rig.palette("Remove track preset", &["Amp"]);
    assert!(rig.app.track_presets().is_empty());
    assert!(!Rig::home(test).join("track-presets/Amp.json").exists());
}

#[test]
fn a_preset_file_added_by_hand_is_offered_and_a_broken_one_is_reported() {
    let test = "preset-by-hand";
    let mut rig = Rig::with_tracks(test, &["Kick"]);
    let text = r#"{ "name": "Clean", "track": "DI", "input": { "first": 2, "count": 1 } }"#;
    rig.write_config(test, "track-presets/clean.json", text);
    rig.write_config(test, "track-presets/broken.json", "{ \"name\": ");
    assert_eq!(rig.app.track_presets().iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Clean"]);
    assert!(rig.app.track_preset_problems().iter().any(|p| p.starts_with("track-presets/broken.json: line 1")));
    rig.palette("Add track from preset", &["Clean"]);
    assert_eq!(names(&rig, test), ["Kick", "DI"]);
    assert_eq!(rig.tracks()[1].props.input, Some(Input { first: 2, count: 1 }));
}
