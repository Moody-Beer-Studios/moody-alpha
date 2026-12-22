//! Trackpad drums (the design page's `trackpad`): the Drum grid's Trackpad view, the pads
//! kept with the drum map, and fingers fed as the framework would give them (`touch_trackpad`)
//! playing, recording and step input through the engine's Trackpad port.

use crate::rig::*;
use eframe::egui::Key;
use moody_model::*;
use moody_ui::PadLayout;
use serde_json::json;

/// A drum track on the simulated device whose MIDI item is selected, with the Editor open on
/// it as a drum grid on General MIDI.
fn drums(test: &str) -> (Rig, ItemId) {
    let _ = std::fs::remove_dir_all(Rig::home(test).join("drum-maps"));
    let mut rig = Rig::simulated(test, vec![]);
    rig.app.empty_idea();
    rig.app.session_mut().run("track.add_instrument", json!({ "kind": "", "name": "Drums" })).unwrap();
    let lane = rig.tracks()[0].lanes[0].id;
    let item = Item::new_midi(Clip::default(), 0.0, 4.0);
    let id = item.id;
    rig.app.session_mut().edit("Add", |t| t.apply(Op::InsertItem { lane, item })).unwrap();
    rig.app.session_mut().view_mut().selection.items = [id].into();
    rig.frame(vec![], NONE);
    rig.key(Key::Num2, CMD);
    rig.frame(vec![], NONE);
    rig.click(rig.editor().grid.unwrap().center(), NONE);
    assert!(rig.editor().drums);
    (rig, id)
}

/// A finger landing at (x, y) and lifting `held` seconds later, spreading to `size`.
fn tap(rig: &mut Rig, id: u64, x: f32, y: f32, size: f32, at: f64) {
    rig.app.touch_trackpad(at, &[(id, x, y, size * 0.5)]);
    rig.app.touch_trackpad(at + 0.02, &[(id, x, y, size)]);
    rig.wait(0.02);
    rig.app.touch_trackpad(at + 0.1, &[]);
    rig.wait(0.05);
}

#[test]
fn the_trackpad_view_draws_the_pads_beside_a_narrower_grid_and_a_finger_lights_its_pad() {
    let (mut rig, _) = drums("trackpad-view");
    let before = rig.editor().notes;
    let button = rig.editor().trackpad_button.expect("the drum grid has a Trackpad button");
    assert_eq!(rig.texts_in(button), ["Trackpad"]);
    rig.click(button.center(), NONE);
    let layout = rig.editor();
    let tp = layout.trackpad.clone().expect("the view is on");
    assert!(layout.notes.left() > before.left() + 400.0 && layout.notes.right() == before.right(), "the grid is narrower");
    assert!(tp.side.right() < layout.keys.left(), "the view is left of the drums' names");
    assert_eq!(tp.pads.len(), 8, "2 × 4 at first");
    let names: Vec<Vec<String>> = tp.pads.iter().map(|r| rig.texts_in(*r)).collect();
    let flat: Vec<&str> = names.iter().map(|n| n.first().map_or("", String::as_str)).collect();
    assert_eq!(flat, ["Kick", "Snare", "Low-mid tom", "High tom", "Closed HH", "Open HH", "Ride", "Crash"], "found by name");
    assert!(rig.app.trackpad_plays());
    assert!(rig.status().iter().any(|s| s == "The trackpad plays Drums · Esc gives it back"), "{:?}", rig.status());
    rig.look_at("view", layout.zone);

    // A finger on the snare: it lights.
    rig.app.touch_trackpad(0.0, &[(1, 0.3, 0.2, 0.4)]);
    rig.app.touch_trackpad(0.015, &[(1, 0.3, 0.2, 0.5)]);
    rig.frame(vec![], NONE);
    rig.look_at("hit", tp.picture.expand(8.0));
    assert!(rig.texts_in(tp.side).iter().any(|t| t.starts_with("Snare, 102.")), "{:?}", rig.texts_in(tp.side));
    rig.app.touch_trackpad(0.1, &[]);

    // Escape gives the trackpad back; the view stays.
    rig.key(Key::Escape, NONE);
    assert!(!rig.app.trackpad_plays());
    assert!(rig.editor().trackpad.is_some());
    assert!(!rig.status().iter().any(|s| s.starts_with("The trackpad plays")));
    // A finger now plays nothing.
    rig.app.touch_trackpad(1.0, &[(2, 0.1, 0.1, 0.5)]);
    assert_eq!(rig.app.trackpad_fingers(), 0);
    rig.click(rig.editor().trackpad_play.unwrap().center(), NONE);
    assert!(rig.app.trackpad_plays());
    rig.click(rig.editor().trackpad_button.unwrap().center(), NONE);
    assert!(rig.editor().trackpad.is_none() && !rig.app.trackpad_plays(), "hidden");
}

#[test]
fn set_pads_gives_a_pad_a_drum_in_the_map_s_file_and_each_layout_keeps_its_own() {
    let test = "trackpad-set-pads";
    let (mut rig, _) = drums(test);
    rig.app.run_menu("trackpad.view");
    rig.click(rig.editor().trackpad_set.unwrap().center(), NONE);
    assert!(!rig.app.trackpad_plays());
    let tp = rig.editor().trackpad.unwrap();
    rig.click(tp.pads[2].center(), NONE);
    let tp = rig.editor().trackpad.unwrap();
    assert!(rig.texts_in(tp.side).contains(&"PAD 3 PLAYS".to_string()), "{:?}", rig.texts_in(tp.side));
    rig.look_at("set", rig.editor().zone);
    let crash = tp.drum(Some(49)).expect("Crash is a chip");
    rig.click(crash.center(), NONE);
    let file = Rig::home(test).join("drum-maps").join("general-midi-copy.toml");
    let text = std::fs::read_to_string(&file).expect("General MIDI was copied");
    assert!(text.contains("[pads]") && text.contains("\"Crash\""), "{text}");
    assert_eq!(rig.texts_in(rig.editor().trackpad.unwrap().pads[2]), ["Crash"]);

    // Three columns, then back: the 2 × 4 pads are as they were.
    let three = rig.editor().trackpad.unwrap().layout(PadLayout::Three);
    rig.click(three.center(), NONE);
    let tp = rig.editor().trackpad.unwrap();
    assert_eq!(tp.pads.len(), 3);
    assert_eq!(rig.texts_in(tp.pads[2]), ["Closed HH"]);
    assert!(std::fs::read_to_string(&file).unwrap().contains("layout = \"3c\""));
    rig.click(tp.layout(PadLayout::TwoByFour).center(), NONE);
    assert_eq!(rig.texts_in(rig.editor().trackpad.unwrap().pads[2]), ["Crash"]);

    // Undone, the layout and then the pad go back.
    rig.key(Key::Z, CMD);
    rig.key(Key::Z, CMD);
    assert_eq!(rig.editor().trackpad.unwrap().pads.len(), 8);
    rig.key(Key::Z, CMD);
    assert_eq!(rig.texts_in(rig.editor().trackpad.unwrap().pads[2]), ["Low-mid tom"]);
    // A pad set by the palette's action, by the drum's name.
    rig.app.run_menu_with("trackpad.set_pad", json!({ "pad": 1, "drum": "Kick 2" }));
    rig.frame(vec![], NONE);
    assert_eq!(rig.texts_in(rig.editor().trackpad.unwrap().pads[0]), ["Kick 2"]);
}

#[test]
fn with_step_input_fingers_down_together_are_one_step_that_moves_on_when_every_finger_has_lifted() {
    let (mut rig, id) = drums("trackpad-step");
    rig.app.run_menu("trackpad.view");
    let tp = rig.editor().trackpad.unwrap();
    rig.click(tp.step[1].center(), NONE);
    assert!(rig.app.stepping(), "the view's switch is Step input's");
    let start = rig.app.session().view().cursor;
    // Kick, then the snare while the kick is still down.
    rig.app.touch_trackpad(0.0, &[(1, 0.1, 0.1, 0.4)]);
    rig.app.touch_trackpad(0.02, &[(1, 0.1, 0.1, 0.5)]);
    rig.wait(0.1);
    rig.app.touch_trackpad(0.2, &[(1, 0.1, 0.1, 0.5), (2, 0.3, 0.1, 0.2)]);
    rig.app.touch_trackpad(0.22, &[(1, 0.1, 0.1, 0.5), (2, 0.3, 0.1, 0.3)]);
    rig.wait(0.1);
    assert!(rig.notes_of(id).is_empty(), "nothing is written while a finger is down");
    // The kick lifts: the snare is still down.
    rig.app.touch_trackpad(0.4, &[(2, 0.3, 0.1, 0.3)]);
    rig.wait(0.1);
    assert!(rig.notes_of(id).is_empty());
    rig.app.touch_trackpad(0.5, &[]);
    rig.wait(0.1);
    let notes = rig.notes_of(id);
    assert_eq!(notes.iter().map(|n| (n.0, n.2)).collect::<Vec<_>>(), [(0, 36), (0, 38)], "one step: {notes:?}");
    assert!(notes[1].3 < notes[0].3, "the snare landed softer: {notes:?}");
    assert!(rig.app.session().view().cursor > start, "the playhead moved on a step");
    assert_eq!(rig.undo_title().as_deref(), Some("Write a step"));
    // A finger at a time builds the next one.
    tap(&mut rig, 3, 0.9, 0.9, 0.4, 1.0);
    assert_eq!(rig.notes_of(id).last().map(|n| (n.0 > 0, n.2)), Some((true, 49)), "the crash, a step on");
}

#[test]
fn an_armed_drum_track_records_what_the_trackpad_plays_and_a_finger_down_takes_a_click() {
    let (mut rig, _) = drums("trackpad-record");
    rig.app.run_menu("trackpad.view");
    let track = rig.tracks()[0].id;
    rig.app.session_mut().view_mut().selection.tracks = [track].into();
    rig.app.session_mut().view_mut().cursor = 5.0;
    rig.frame(vec![], NONE);
    rig.key(Key::R, NONE);
    rig.wait(4.0);
    assert!(rig.app.recording());
    rig.wait(0.25);
    tap(&mut rig, 1, 0.1, 0.1, 0.5, 10.0);
    // While a finger is down a click is the trackpad's: the selection stays.
    let items = rig.app.session().view().selection.items.clone();
    rig.app.touch_trackpad(11.0, &[(2, 0.6, 0.1, 0.5)]);
    rig.click(rig.at(1.0, 0, 0.5), NONE);
    assert_eq!(rig.app.session().view().selection.items, items, "the click went to the drums");
    rig.app.touch_trackpad(11.1, &[]);
    rig.wait(0.5);
    rig.key(Key::R, NONE);
    rig.wait(0.1);
    rig.key(Key::R, NONE);
    assert!(!rig.app.recording());
    let take = rig.items(0).into_iter().find(|i| i.is_midi() && i.start >= 4.9).expect("the take");
    let heard: Vec<(u8, u8)> = take.midi().unwrap().clip.notes.iter().map(|n| (n.pitch, n.vel)).collect();
    assert_eq!(heard, [(36, 102), (47, 102)], "the kick, then the low tom");
}
