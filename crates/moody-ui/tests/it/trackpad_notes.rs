//! Trackpad notes (the design page's `trackpad-notes`): the Piano roll's Trackpad view, the
//! pads made from the key in force and kept with the track, and fingers fed as the framework
//! would give them (`touch_trackpad`) holding, moving, sliding and stepping through the
//! engine's Trackpad port.

use crate::rig::*;
use eframe::egui::Key as K;
use moody_model::*;
use serde_json::json;

/// A MIDI track called `name` on the simulated device, the song in E minor, its item selected
/// and the Editor open on it as a piano roll, the Trackpad view on.
fn notes(test: &str, name: &str) -> (Rig, ItemId) {
    let mut rig = Rig::simulated(test, vec![]);
    rig.app.empty_idea();
    rig.app.session_mut().run("track.add_instrument", json!({ "kind": "", "name": name })).unwrap();
    rig.app.session_mut().run("key.set", json!({ "root": "E", "scale": "minor", "at_bar": 1 })).unwrap();
    let lane = rig.tracks()[0].lanes[0].id;
    let item = Item::new_midi(Clip::default(), 0.0, 8.0);
    let id = item.id;
    rig.app.session_mut().edit("Add", |t| t.apply(Op::InsertItem { lane, item })).unwrap();
    rig.app.session_mut().view_mut().selection.items = [id].into();
    rig.frame(vec![], NONE);
    rig.key(K::Num2, CMD);
    rig.frame(vec![], NONE);
    assert!(!rig.editor().drums);
    let button = rig.editor().trackpad_button.expect("the piano roll has a Trackpad button");
    rig.click(button.center(), NONE);
    (rig, id)
}

/// What each pad says first: its note or chord.
fn pad_names(rig: &Rig) -> Vec<String> {
    let tp = rig.editor().trackpad.unwrap();
    tp.pads.iter().map(|r| rig.texts_in(*r).first().cloned().unwrap_or_default()).collect()
}

fn pads_of(rig: &Rig) -> NotePads {
    rig.tracks()[0].props.pads.expect("set")
}

/// A finger landing at (x, y) at `at`, its window closing 20 ms later.
fn land(rig: &mut Rig, id: u64, x: f32, y: f32, at: f64) {
    rig.app.touch_trackpad(at, &[(id, x, y, 0.3)]);
    rig.app.touch_trackpad(at + 0.02, &[(id, x, y, 0.5)]);
    rig.frame(vec![], NONE);
}

#[test]
fn a_piano_roll_s_trackpad_plays_the_key_in_force_and_its_settings_are_kept_with_the_track() {
    let (mut rig, _) = notes("trackpad-notes-view", "Keys");
    let layout = rig.editor();
    let tp = layout.trackpad.clone().expect("the view is on");
    assert!(tp.side.right() < layout.keys.left(), "the view is left of the piano's keys");
    assert_eq!(rig.texts_in(layout.trackpad_set.unwrap()), ["Pointer"]);
    assert_eq!(pad_names(&rig), ["E", "F#", "G", "A", "B", "C", "D", "E"], "a strip of E minor");
    assert!(rig.texts_in(tp.pads[0]).contains(&"4".to_string()), "a keys track starts at E4: {:?}", rig.texts_in(tp.pads[0]));
    assert!(rig.texts_in(tp.side).contains(&"E minor".to_string()), "{:?}", rig.texts_in(tp.side));
    assert!(rig.app.trackpad_plays());
    rig.look_at("strip", layout.zone);

    // Chords: a column per step, the bass under its triad and seventh.
    rig.click(tp.note_layout(NoteLayout::Chords).center(), NONE);
    assert_eq!(pads_of(&rig).layout, NoteLayout::Chords);
    assert_eq!(rig.undo_title().as_deref(), Some("Set the trackpad's notes"));
    let names = pad_names(&rig);
    assert_eq!(names[7..14], ["Em", "F#dim", "G", "Am", "Bm", "C", "D"]);
    assert_eq!(names[14], "Em7");
    rig.look_at("chords", rig.editor().zone);

    // An octave down, and what holding and moving do.
    let tp = rig.editor().trackpad.unwrap();
    rig.click(tp.octave.unwrap()[0].center(), NONE);
    assert_eq!(pads_of(&rig).octave, 3);
    rig.click(tp.holding(Held::Arpeggio).center(), NONE);
    rig.click(tp.moving(Moves::Bend).center(), NONE);
    assert_eq!((pads_of(&rig).held, pads_of(&rig).moves), (Held::Arpeggio, Moves::Bend));
    rig.key(K::Z, CMD);
    assert_eq!(pads_of(&rig).moves, Moves::ModWheel, "one undo step each");

    // A key change ahead: the pads follow the playhead into it.
    rig.app.session_mut().run("key.set", json!({ "root": "G", "scale": "major", "at_bar": 3 })).unwrap();
    let bar3 = rig.app.session().project().props.tempo.bar_start_secs(2);
    rig.app.session_mut().view_mut().cursor = bar3 + 0.1;
    rig.frame(vec![], NONE);
    assert_eq!(pad_names(&rig)[7], "G", "the chords of G major");

    // Pointer gives the trackpad back: a finger plays nothing then.
    rig.click(rig.editor().trackpad_set.unwrap().center(), NONE);
    assert!(!rig.app.trackpad_plays());
    rig.app.touch_trackpad(1.0, &[(2, 0.1, 0.1, 0.5)]);
    assert_eq!(rig.app.trackpad_fingers(), 0);
}

#[test]
fn a_bass_starts_two_octaves_down() {
    let (rig, _) = notes("trackpad-notes-bass", "Bass");
    let tp = rig.editor().trackpad.unwrap();
    assert!(rig.texts_in(tp.pads[0]).contains(&"2".to_string()), "{:?}", rig.texts_in(tp.pads[0]));
}

#[test]
fn an_armed_track_records_a_note_held_as_long_as_its_finger_stays_and_the_mod_wheel_it_moved() {
    let (mut rig, _) = notes("trackpad-notes-record", "Keys");
    let track = rig.tracks()[0].id;
    rig.app.session_mut().view_mut().selection.tracks = [track].into();
    // After the item: a take of its own.
    rig.app.session_mut().view_mut().cursor = 9.0;
    rig.frame(vec![], NONE);
    rig.key(K::R, NONE);
    rig.wait(4.0);
    assert!(rig.app.recording());
    // G4, held half a second while it moves up, then slid to A4.
    land(&mut rig, 1, 0.3, 0.1, 10.0);
    rig.wait(0.2);
    rig.app.touch_trackpad(10.2, &[(1, 0.3, 0.6, 0.5)]);
    rig.frame(vec![], NONE);
    rig.look_at("held", rig.editor().trackpad.unwrap().picture.expand(8.0));
    rig.wait(0.3);
    rig.app.touch_trackpad(10.5, &[(1, 0.44, 0.6, 0.5)]);
    rig.wait(0.3);
    rig.app.touch_trackpad(10.8, &[]);
    rig.wait(0.3);
    rig.key(K::R, NONE);
    rig.wait(0.1);
    rig.key(K::R, NONE);
    assert!(!rig.app.recording());
    let take = rig.items(0).into_iter().find(|i| i.is_midi() && i.start >= 8.9).expect("the take");
    let clip = &take.midi().unwrap().clip;
    let notes: Vec<(u8, i64)> = clip.notes.iter().map(|n| (n.pitch, n.len)).collect();
    assert_eq!(notes.iter().map(|n| n.0).collect::<Vec<_>>(), [67, 69], "G4, then A4 slid to: {notes:?}");
    // Held for most of a second at the test's tempo: far longer than a tap's grid step.
    assert!(notes[0].1 > PPQ / 2, "{notes:?}");
    assert!(clip.notes[1].at <= clip.notes[0].end(), "legato: no gap between G4 and A4");
    let wheel: Vec<u16> = clip.controls.iter().filter(|c| c.kind == ControlKind::Cc(1)).map(|c| c.value).collect();
    assert!(wheel.iter().any(|v| *v > 40) && wheel.last() == Some(&0), "up, then back at rest: {wheel:?}");
}

#[test]
fn with_step_input_a_chord_pad_is_one_step() {
    let (mut rig, id) = notes("trackpad-notes-step", "Keys");
    let track = rig.tracks()[0].id.to_string();
    rig.app.session_mut().run("track.set_pads", json!({ "layout": "chords", "octave": 4, "track": track })).unwrap();
    rig.frame(vec![], NONE);
    let tp = rig.editor().trackpad.unwrap();
    rig.click(tp.step[1].center(), NONE);
    assert!(rig.app.stepping());
    // The middle row's first pad: E minor's triad, E4 G4 B4.
    land(&mut rig, 1, 0.05, 0.5, 0.0);
    rig.wait(0.1);
    assert!(rig.notes_of(id).is_empty(), "nothing is written while the finger is down");
    rig.app.touch_trackpad(0.3, &[]);
    rig.wait(0.1);
    let notes = rig.notes_of(id);
    assert_eq!(notes.iter().map(|n| (n.0, n.2)).collect::<Vec<_>>(), [(0, 64), (0, 67), (0, 71)], "{notes:?}");
    assert_eq!(rig.undo_title().as_deref(), Some("Write a step"));
}
