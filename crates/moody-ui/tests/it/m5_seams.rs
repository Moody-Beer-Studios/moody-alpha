//! Where the pieces of M5, built side by side, meet each other and M4 in the window: the
//! Editor while its item is deleted, cut, moved, hidden, frozen, a take or undone away;
//! its keys beside the timeline's and the text fields'; a recording and a capture of audio
//! and MIDI together; ⌘⌥ stretching take rows; the status line full of M5's notices.

use crate::rig::*;
use crate::window::midi_takes::midi_takes;
use eframe::egui::{Key, vec2};
use moody_model::*;
use serde_json::json;

const KEYS: &str = moody_engine::SIM_INPUT;

/// Four quarter notes from C4, a semitone apart.
fn scale() -> Clip {
    Clip::new((0..4).map(|i| Note::new(i * PPQ, PPQ, 60 + i as u8, 100)).collect(), Vec::new())
}

/// A window with an audio track and two instrument tracks, "Keys" holding a MIDI item of
/// `scale` from 0 to 4 s, selected, with the Editor open on it and the keys in it.
fn editing(test: &str) -> (Rig, ItemId) {
    let mut rig = Rig::with_tracks(test, &["audio"]);
    for name in ["Keys", "Pad"] {
        rig.app.session_mut().run("track.add_instrument", json!({ "kind": "", "name": name })).unwrap();
    }
    let lane = rig.tracks()[1].lanes[0].id;
    let item = Item::new_midi(scale(), 0.0, 4.0);
    let id = item.id;
    rig.app.session_mut().edit("Add", |t| t.apply(Op::InsertItem { lane, item })).unwrap();
    select(&mut rig, &[id]);
    rig.key(Key::Num2, CMD);
    rig.frame(vec![], NONE);
    assert_eq!(rig.app.editor_item(), Some(id));
    (rig, id)
}

fn select(rig: &mut Rig, items: &[ItemId]) {
    let selection = &mut rig.app.session_mut().view_mut().selection;
    (selection.items, selection.notes) = (items.iter().copied().collect(), Default::default());
    rig.frame(vec![], NONE);
}

fn run(rig: &mut Rig, action: &str, args: serde_json::Value) {
    rig.app.session_mut().run(action, args).unwrap_or_else(|e| panic!("{action}: {e}"));
    rig.frame(vec![], NONE);
}

/// Every key the Editor has, pressed; the frame after each must draw.
fn every_editor_key(rig: &mut Rig) {
    for (key, mods) in [
        (Key::A, CMD),
        (Key::ArrowUp, NONE),
        (Key::ArrowDown, SHIFT),
        (Key::ArrowLeft, NONE),
        (Key::ArrowRight, SHIFT),
        (Key::Q, NONE),
        (Key::Delete, NONE),
        (Key::Backspace, NONE),
    ] {
        rig.key(key, mods);
    }
}

fn midi_items(rig: &Rig) -> Vec<Item> {
    rig.tracks().iter().flat_map(|t| t.items()).filter(|i| i.is_midi()).cloned().collect()
}

#[test]
fn the_editor_lets_go_of_an_item_that_is_deleted_and_its_keys_then_change_nothing() {
    let (mut rig, id) = editing("m5-editor-deleted");
    rig.key(Key::A, CMD);
    assert_eq!(rig.selected_notes(id).len(), 4, "⌘A in the editor selects its notes");
    // Deleted from under it, as a macro or the palette would.
    rig.app.session_mut().view_mut().selection.items = [id].into();
    run(&mut rig, "item.delete", json!({}));
    assert_eq!(rig.app.editor_item(), None);
    assert!(rig.app.session().view().selection.notes.is_empty(), "no note of an item that is gone stays selected");
    assert!(rig.shows("Select an item to edit it, or double-click one"));
    let before = rig.app.session().project().clone();
    every_editor_key(&mut rig);
    assert!(*rig.app.session().project() == before, "with nothing to edit the editor's keys change nothing");
    // Undone back, and selected again, it is edited again.
    rig.key(Key::Z, CMD);
    select(&mut rig, &[id]);
    assert_eq!(rig.app.editor_item(), Some(id));
    assert_eq!(rig.editor().notes_at.len(), 4);
    // Undone out of existence (the edit that made it), with its notes selected.
    rig.key(Key::A, CMD);
    rig.key(Key::Z, CMD);
    rig.key(Key::Z, CMD);
    rig.frame(vec![], NONE);
    assert!(midi_items(&rig).is_empty());
    assert_eq!(rig.app.editor_item(), None);
    every_editor_key(&mut rig);
    assert!(midi_items(&rig).is_empty());
}

#[test]
fn the_editor_follows_its_item_through_a_split_a_glue_a_move_to_another_track_and_a_cut_of_time() {
    let (mut rig, _) = editing("m5-editor-cut");
    rig.key(Key::A, CMD);
    // Split at 2 s: the editor stays on the piece that kept the id, with only its notes selected.
    run(&mut rig, "item.split_at", json!({ "seconds": 2.0 }));
    let pieces = midi_items(&rig);
    assert_eq!(pieces.len(), 2);
    let on = rig.app.editor_item().expect("it edits one of the pieces");
    assert!(pieces.iter().any(|p| p.id == on));
    let count = |rig: &Rig, id: ItemId| rig.notes_of(id).len();
    assert!(rig.selected_notes(on).iter().all(|n| *n < count(&rig, on)), "no note is selected that is not there");
    rig.key(Key::ArrowUp, NONE);
    // Glued back, the item is whole and edited.
    select(&mut rig, &pieces.iter().map(|p| p.id).collect::<Vec<_>>());
    run(&mut rig, "item.glue", json!({}));
    let whole = midi_items(&rig);
    assert_eq!(whole.len(), 1);
    assert_eq!(rig.app.editor_item(), Some(whole[0].id));
    assert_eq!(rig.editor().notes_at.len(), 4);
    // Moved to the track below: the editor's head names that track.
    select(&mut rig, &[whole[0].id]);
    run(&mut rig, "item.move_by", json!({ "seconds": 1.0, "tracks": 1 }));
    assert_eq!(rig.tracks()[2].lanes[0].items.len(), 1);
    assert_eq!(rig.app.editor_item(), Some(whole[0].id));
    let zone = rig.editor().zone;
    assert!(rig.texts_in(zone).contains(&"Pad · piano roll".to_string()), "{:?}", rig.texts_in(zone));
    // The time it lies in deleted (1 to 5 s): it goes, and the editor says what it wants.
    rig.key(Key::A, CMD);
    run(&mut rig, "range.set", json!({ "start": 0.5, "end": 5.5 }));
    run(&mut rig, "range.delete_time", json!({}));
    assert!(midi_items(&rig).is_empty());
    assert_eq!(rig.app.editor_item(), None);
    every_editor_key(&mut rig);
    rig.key(Key::Z, CMD);
    assert_eq!(midi_items(&rig).len(), 1);
}

#[test]
fn hiding_the_track_of_the_edited_item_closes_it_and_a_frozen_track_s_notes_are_refused_in_words() {
    let (mut rig, id) = editing("m5-editor-hidden");
    rig.key(Key::A, CMD);
    rig.on_track(1, "track.hide", json!({}));
    assert_eq!(rig.app.editor_item(), None, "what is hidden is not selected, so not edited");
    every_editor_key(&mut rig);
    assert_eq!(rig.notes_of(id).len(), 4, "the hidden item's notes are as they were");
    run(&mut rig, "track.show_all", json!({}));
    select(&mut rig, &[id]);
    assert_eq!(rig.app.editor_item(), Some(id));
    // Frozen: every gesture and key of the editor is refused, saying why.
    let track = rig.tracks()[1].clone();
    let props = TrackProps { freeze: Some(Freeze::new(SourceId::new(), "k")), ..track.props.clone() };
    rig.app.session_mut().edit("Freeze", |t| t.apply(Op::SetTrack { id: track.id, props })).unwrap();
    rig.frame(vec![], NONE);
    let notes = rig.notes_of(id);
    rig.click(rig.on_note(0), NONE);
    rig.key(Key::ArrowUp, NONE);
    assert!(rig.app.message().contains("“Keys” is frozen"), "{}", rig.app.message());
    rig.key(Key::Delete, NONE);
    rig.key(Key::Q, NONE);
    let (from, to) = (rig.on_note(1), rig.on_note(1) + vec2(40.0, -20.0));
    rig.drag(from, to, NONE);
    assert!(rig.app.message().contains("“Keys” is frozen"), "{}", rig.app.message());
    rig.key(Key::Num7, NONE);
    rig.click(rig.in_editor(3.6, 72), NONE);
    assert_eq!(rig.notes_of(id), notes, "nothing of a frozen track's notes changed");
}

#[test]
fn the_editor_edits_the_notes_of_a_take_and_the_track_plays_the_edit() {
    let mut rig = Rig::with_tracks("m5-editor-take", &["keys", "kick"]);
    midi_takes(&mut rig, 0);
    // Take 2's piece (from C4) that plays from 1 to 2 s.
    let take = rig.tracks()[0].lanes[1].items[1].id;
    select(&mut rig, &[take]);
    rig.key(Key::Num2, CMD);
    rig.frame(vec![], NONE);
    assert_eq!(rig.app.editor_item(), Some(take));
    assert_eq!(rig.editor().notes_at.len(), 2, "the notes in the piece");
    let tempo = rig.tempo();
    let heard = |rig: &Rig| -> Vec<u8> {
        let played = rig.tracks()[0].played_midi(None, &tempo);
        played.notes.iter().filter(|n| n.on >= 1.0 - 1e-6 && n.on < 2.0 - 1e-6).map(|n| n.note.pitch).collect()
    };
    assert_eq!(heard(&rig), [62, 63]);
    rig.key(Key::A, CMD);
    rig.key(Key::ArrowUp, SHIFT);
    assert_eq!(rig.undo_title().as_deref(), Some("Move notes"));
    assert_eq!(heard(&rig), [74, 75], "an octave up, as the track plays them");
    assert_eq!(rig.tracks()[0].lanes[0].items[0].midi().unwrap().clip.notes[0].pitch, 48, "the other takes are as they were");
}

#[test]
fn keys_typed_into_the_palette_or_a_name_stay_there_while_the_editor_has_the_keys() {
    let (mut rig, id) = editing("m5-editor-fields");
    rig.key(Key::A, CMD);
    let notes = rig.notes_of(id);
    let undo = rig.undo_title();
    // The palette: Q is a letter, Backspace rubs it out.
    rig.key(Key::K, CMD);
    assert!(rig.app.palette().is_some());
    rig.text("q");
    rig.key(Key::Q, NONE);
    rig.key(Key::Backspace, NONE);
    rig.key(Key::ArrowUp, NONE);
    rig.key(Key::A, CMD);
    rig.key(Key::Escape, NONE);
    assert!(rig.app.palette().is_none());
    // A track's name.
    rig.click(rig.name_of(1), NONE);
    rig.click(rig.name_of(1), NONE);
    assert!(rig.app.renaming().is_some());
    for key in [Key::Q, Key::Backspace, Key::Delete, Key::ArrowLeft, Key::ArrowUp] {
        rig.key(key, NONE);
    }
    rig.key(Key::Escape, NONE);
    assert_eq!(rig.notes_of(id), notes);
    assert_eq!(rig.undo_title(), undo, "no edit was made");
    assert_eq!(midi_items(&rig).len(), 1, "and Backspace deleted no item");
}

#[test]
fn the_panels_of_the_lower_zone_take_turns_and_the_editor_has_the_keys_only_while_it_is_shown() {
    let (mut rig, id) = editing("m5-editor-zone");
    rig.key(Key::A, CMD);
    assert_eq!(rig.selected_notes(id).len(), 4);
    rig.key(Key::Num1, CMD);
    assert!(rig.app.mixer_shown() && !rig.app.editor_shown());
    // Render is a window of its own: it opens beside the mixer, which stays in the zone.
    rig.key(Key::Num3, CMD);
    assert!(rig.app.render_shown() && !rig.app.editor_shown() && rig.app.mixer_shown());
    // With another panel in the zone, ⌘A is the timeline's.
    rig.key(Key::A, CMD);
    assert!(rig.selected() >= 2, "every item is selected: {}", rig.selected());
    rig.key(Key::Num3, CMD);
    rig.key(Key::Num2, CMD);
    assert!(rig.app.editor_shown() && !rig.app.render_shown() && !rig.app.mixer_shown());
    assert!(rig.app.editor_item().is_some());
    // Back in the editor the arrow keys are its own again.
    select(&mut rig, &[id]);
    rig.key(Key::A, CMD);
    rig.key(Key::ArrowUp, NONE);
    assert_eq!(rig.notes_of(id)[0].2, 61);
    // A press in the timeline gives the keys back: ⌘A selects items, not notes.
    rig.click(rig.at(6.0, 0, 0.5), NONE);
    rig.key(Key::A, CMD);
    assert!(rig.selected() >= 2);
}

#[test]
fn command_option_stretches_a_take_in_its_row_as_on_any_item() {
    let mut rig = Rig::new("m5-stretch-take");
    rig.record(0, 1.0, 3.0);
    rig.frame(vec![], NONE);
    let stretch = eframe::egui::Modifiers { alt: true, ..CMD };
    // A ⌘⌥-click in the take's row adds a marker to the take; another on it takes it away.
    rig.click(rig.on_lane(2.0, 1, 0.5), stretch);
    assert_eq!(rig.undo_title().as_deref(), Some("Add warp marker"));
    let markers = moody_core::warp::markers(&rig.tracks()[0].lanes[1].items[0]);
    assert_eq!(markers.len(), 1, "on the take under the pointer");
    assert!(rig.tracks()[0].lanes[0].items.iter().all(|i| i.warp.is_empty()), "the other take is as it was");
    // In the track's own row it works on the piece that plays there: the same take.
    rig.click(rig.at(2.5, 0, 0.3), stretch);
    assert_eq!(moody_core::warp::markers(&rig.tracks()[0].lanes[1].items[0]).len(), 2);
    rig.click(rig.on_lane(markers[0].0, 1, 0.5), stretch);
    assert_eq!(rig.undo_title().as_deref(), Some("Remove warp marker"));
    assert_eq!(moody_core::warp::markers(&rig.tracks()[0].lanes[1].items[0]).len(), 1);
}

/// The test plug-ins' window with an instrument track of the test synth under the audio
/// track, both armed: the audio from input 1, the instrument from the simulated keyboard.
fn band(test: &str, settings: Option<&str>) -> Rig {
    let mut rig = Rig::with_plugins(test, true, settings);
    rig.palette("Add instrument track", &["Test Synth"]);
    rig.loaded();
    rig.arm(0, 1);
    rig.select_no_tracks();
    rig.toggle_arm(1);
    rig
}

fn play_two_notes(rig: &mut Rig) {
    for (after, bytes) in [(0.25, [0x90, 60, 100]), (0.75, [0x80, 60, 0]), (0.5, [0x90, 67, 40]), (1.0, [0x80, 67, 0])] {
        assert!(rig.app.simulate_midi(KEYS, after, bytes));
    }
}

#[test]
fn an_audio_and_an_instrument_track_recorded_in_a_folder_edited_as_one_line_up_and_are_edited_as_one() {
    let mut rig = band("m5-record-both", None);
    // Both go into a folder edited as one, under it on rows 1 and 2; armed as they were.
    let inside = rig.track_ids();
    run(&mut rig, "track.add", json!({ "name": "Band" }));
    let folder = rig.selected_track_ids()[0];
    rig.app.session_mut().view_mut().selection.tracks = inside.iter().copied().collect();
    run(&mut rig, "track.move_into", json!({ "parent": folder.to_string() }));
    rig.app.session_mut().view_mut().selection.tracks = [folder].into();
    run(&mut rig, "track.toggle_edit_as_one", json!({}));
    assert_eq!(rig.track_ids(), [folder, inside[0], inside[1]]);
    rig.app.session_mut().view_mut().cursor = 5.0;
    rig.frame(vec![], NONE);
    rig.key(Key::R, NONE);
    rig.wait(4.0);
    assert!(rig.app.recording());
    play_two_notes(&mut rig);
    rig.wait(1.5);
    rig.key(Key::R, NONE);
    rig.wait(0.1);
    rig.key(Key::R, NONE);
    rig.settle();
    // Once measured, the take is matched to the level of what it was recorded over (R-11).
    rig.analysed();
    assert_eq!(rig.app.session().undo_titles()[..2], ["Match take's level", "Record"]);
    let audio = rig.items(1).into_iter().find(|i| i.start >= 4.9).expect("the audio take");
    let midi = rig.items(2).into_iter().find(|i| i.is_midi()).expect("the MIDI take");
    let groups = rig.app.session().project().edit_groups();
    assert_eq!(groups.len(), 1, "the folder's tracks (D-7)");
    assert_eq!((groups[0].folder, &groups[0].tracks), (Some(folder), &inside));
    assert!(rig.app.session().project().props.groups.is_empty(), "recording makes no group by hand");
    // They line up, so the group's edits reach both: a move of one moves the other.
    assert!((audio.start - midi.start).abs() < 1e-6 && (audio.len - midi.len).abs() < 1e-6, "{audio:?}\n{midi:?}");
    select(&mut rig, &[audio.id]);
    run(&mut rig, "item.move_by", json!({ "seconds": 1.0 }));
    let moved = rig.items(2).into_iter().find(|i| i.id == midi.id).unwrap();
    assert!((moved.start - midi.start - 1.0).abs() < 1e-9);
    // One undo step for the move, one for the take's level, one for the recording of both.
    rig.key(Key::Z, CMD);
    rig.key(Key::Z, CMD);
    rig.key(Key::Z, CMD);
    assert!(rig.items(2).iter().all(|i| !i.is_midi()));
    assert_eq!(rig.undo_title().as_deref(), Some("Edit a folder's tracks as one or each alone"));
}

#[test]
fn a_capture_puts_the_audio_and_the_midi_played_on_their_tracks_in_one_step_under_an_open_editor() {
    let mut rig = band("m5-capture-both", Some("capture_minutes = 0.5\n"));
    // A MIDI item where the capture will land, open in the Editor with its notes selected.
    let lane = rig.tracks()[1].lanes[0].id;
    let item = Item::new_midi(scale(), 5.0, 2.0);
    let id = item.id;
    rig.app.session_mut().edit("Add", |t| t.apply(Op::InsertItem { lane, item })).unwrap();
    select(&mut rig, &[id]);
    rig.key(Key::Num2, CMD);
    rig.key(Key::A, CMD);
    assert_eq!(rig.app.editor_item(), Some(id));
    rig.app.session_mut().view_mut().cursor = 5.0;
    rig.frame(vec![], NONE);
    play_two_notes(&mut rig);
    rig.wait(2.0);
    rig.key(Key::R, SHIFT);
    rig.settle();
    assert_eq!(rig.undo_title().as_deref(), Some("Capture"), "{}", rig.app.message());
    let keys = rig.tracks()[1].clone();
    assert!(keys.has_takes(), "over the item that was there, the capture is a take");
    assert!(keys.items().any(|i| i.id == id), "and the item it went over is a take too");
    assert!(rig.items(0).iter().any(|i| i.start >= 4.9), "the audio heard meanwhile is on its track");
    // The editor shows a MIDI item that exists, and its keys work on that one.
    let on = rig.app.editor_item().expect("the editor has an item");
    assert!(keys.items().any(|i| i.id == on && i.is_midi()));
    let count = rig.notes_of(on).len();
    assert!(rig.selected_notes(on).iter().all(|n| *n < count));
    every_editor_key(&mut rig);
    // One step takes all of the capture away.
    while rig.undo_title().as_deref() != Some("Capture") {
        rig.key(Key::Z, CMD);
    }
    rig.key(Key::Z, CMD);
    assert!(!rig.tracks()[1].has_takes());
    assert!(rig.items(0).iter().all(|i| i.start < 4.9));
}

#[test]
fn a_status_line_full_of_m5_s_notices_keeps_the_message_and_every_notice_inside_the_window() {
    let test = "m5-status";
    let mut rig = Rig::simulated(test, vec![wav(&format!("{test}.wav"))]);
    // Three instrument tracks with no instrument, a pedal on a port that is not there, and
    // a device map and a drum map with mistakes.
    for name in ["Keys with a long name", "Strings from the other room", "Drums played on the pads", "Pedal board"] {
        rig.app.session_mut().run("track.add_instrument", json!({ "kind": "", "name": name })).unwrap();
    }
    rig.frame(vec![], NONE);
    rig.on_track(4, "track.set_midi_output", json!({ "port": "Helix Floor MIDI", "channel": 1 }));
    rig.write_config(test, "device-maps/pedal.toml", "name = \"Pedal\"\n[[controller]]\ncc = 300\nname = \"Nope\"\n");
    rig.write_config(test, "drum-maps/kit.toml", "[[note]]\npitch = 400\nname = \"Nope\"\n");
    rig.wait(1.5);
    // And something just done that has a note of its own.
    run(&mut rig, "range.set", json!({ "start": 0.5, "end": 1.25 }));
    rig.key(Key::Backspace, SHIFT);
    let line: Vec<(eframe::egui::Rect, String)> = rig.texts().into_iter().filter(|(r, _)| r.top() > 860.0).collect();
    assert!(line.iter().any(|(_, t)| t == "3 tracks have no instrument: their MIDI is silent"), "{line:?}");
    assert!(line.iter().any(|(_, t)| t.contains("which is not there")), "{line:?}");
    assert!(line.iter().all(|(r, _)| r.right() <= 1440.0 && r.left() >= 0.0), "past the window: {line:?}");
    let message = rig.app.message().to_string();
    assert!(!message.is_empty());
    let said = line.iter().find(|(_, t)| *t == message).unwrap_or_else(|| panic!("the message is not drawn whole: {line:?}"));
    // The notices before it are few, however many tracks they are about: it has room.
    assert!(said.0.left() < 720.0, "the notices push the message to {}: {line:?}", said.0.left());
    // No two pieces of it are drawn over each other.
    let mut spans: Vec<(f32, f32)> = line.iter().map(|(r, _)| (r.left(), r.right())).collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert!(spans.windows(2).all(|w| w[0].1 <= w[1].0 + 0.5), "overlapping: {line:?}");
    rig.look_at("status", eframe::egui::Rect::from_min_max(eframe::egui::pos2(0.0, 868.0), eframe::egui::pos2(1440.0, 900.0)));
}
