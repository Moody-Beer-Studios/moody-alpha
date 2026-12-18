//! The Editor in the lower zone (I-1, I-2, I-3): the piano roll and the drum grid, opened
//! with `⌘2` or a double click, every gesture one undo step through the note actions, the
//! velocity lane, the keys, drum maps and the view.

use crate::rig::*;
use eframe::egui::{self, Key, Modifiers, Pos2, vec2};
use moody_model::*;
use serde_json::json;

/// 120 bpm: a beat is half a second, a bar two.
const BAR: f64 = 2.0;

/// C, Am, F, G: a bar each, the chords' notes a bar long, softer as they go.
fn chords() -> Clip {
    let chords: [[u8; 3]; 4] = [[60, 64, 67], [57, 60, 64], [53, 57, 60], [55, 59, 62]];
    let mut notes = Vec::new();
    for (bar, chord) in chords.iter().enumerate() {
        for (k, pitch) in chord.iter().enumerate() {
            notes.push(Note::new(bar as i64 * 4 * PPQ, 4 * PPQ, *pitch, 110 - bar as u8 * 15 - k as u8 * 5));
        }
    }
    Clip::new(notes, Vec::new())
}

/// A window with an audio track and an instrument track "Keys" holding a MIDI item of
/// `clip` from 0 for four bars, selected, with the Editor open on it.
fn keys(test: &str, clip: Clip) -> (Rig, ItemId) {
    keys_on(Rig::with_tracks(test, &["audio"]), clip, 4.0 * BAR)
}

/// As `keys`, in `rig`, with an item `len` seconds long.
fn keys_on(mut rig: Rig, clip: Clip, len: f64) -> (Rig, ItemId) {
    rig.app.session_mut().run("track.add_instrument", json!({ "kind": "", "name": "Keys" })).unwrap();
    let lane = rig.tracks()[1].lanes[0].id;
    let item = Item::new_midi(clip, 0.0, len);
    let id = item.id;
    rig.app.session_mut().edit("Add", |t| t.apply(Op::InsertItem { lane, item })).unwrap();
    rig.app.session_mut().view_mut().selection.items = [id].into();
    rig.frame(vec![], NONE);
    rig.key(Key::Num2, CMD);
    rig.frame(vec![], NONE);
    (rig, id)
}

/// A click with `modifiers`, as two clicks soon after each other make a double click.
fn click_with(rig: &mut Rig, at: Pos2, modifiers: Modifiers) {
    rig.press(at, modifiers);
    rig.release(at, modifiers);
}

fn wheel(rig: &mut Rig, at: Pos2, delta: eframe::egui::Vec2, modifiers: Modifiers) {
    rig.move_to(at, modifiers);
    let event = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta,
        modifiers,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    };
    rig.frame(vec![egui::Event::PointerMoved(at), event], modifiers);
}

#[test]
fn command_2_opens_the_editor_on_the_selected_midi_item_and_says_what_it_cannot_edit() {
    let (mut rig, id) = keys("editor-open", chords());
    assert!(rig.app.editor_shown());
    assert_eq!(rig.app.editor_item(), Some(id));
    let e = rig.editor();
    assert_eq!(e.notes_at.len(), 12, "every note of the chords is in sight, fitted on opening");
    assert!(rig.texts_in(e.zone).contains(&"Keys · piano roll".to_string()), "{:?}", rig.texts_in(e.zone));
    assert!(rig.texts_in(e.keys).contains(&"C4".to_string()), "octaves are named");
    // An audio item: the Editor shows its waveform (16a).
    let audio = rig.items(0)[0].id;
    rig.app.session_mut().view_mut().selection.items = [audio].into();
    rig.frame(vec![], NONE);
    assert_eq!((rig.app.editor_item(), rig.app.editor_audio()), (None, Some(audio)));
    assert!(rig.editor().audio.is_some());
    rig.app.session_mut().view_mut().selection.items.clear();
    rig.frame(vec![], NONE);
    assert!(rig.shows("Select an item to edit it, or double-click one"));
    rig.key(Key::Num2, CMD);
    assert!(!rig.app.editor_shown(), "⌘2 closes it");
    rig.app.run_menu("view.toggle_editor");
    assert!(rig.app.editor_shown(), "the View menu's line opens it");
}

#[test]
fn a_double_click_on_a_midi_item_opens_the_editor_on_it() {
    let (mut rig, id) = keys("editor-double", chords());
    rig.key(Key::Num2, CMD);
    rig.app.session_mut().view_mut().selection.items.clear();
    rig.frame(vec![], NONE);
    let at = rig.at(1.0, 1, 0.5);
    rig.double_click(at);
    assert!(rig.app.editor_shown());
    assert_eq!(rig.app.editor_item(), Some(id));
    // On an audio item it opens the Editor too, on that item (16a).
    rig.key(Key::Num2, CMD);
    rig.double_click(rig.at(1.0, 0, 0.5));
    assert!(rig.app.editor_shown());
    assert_eq!(rig.app.editor_audio(), Some(rig.items(0)[0].id));
}

#[test]
fn clicks_shift_clicks_and_a_rubber_band_select_notes() {
    let (mut rig, id) = keys("editor-select", chords());
    rig.click(rig.on_note(0), NONE);
    assert_eq!(rig.selected_notes(id), [0]);
    rig.click(rig.on_note(4), SHIFT);
    assert_eq!(rig.selected_notes(id), [0, 4]);
    rig.click(rig.on_note(0), CMD);
    assert_eq!(rig.selected_notes(id), [4], "⌘ takes a selected note out");
    // A band from empty space over the second bar's upper notes.
    let (from, to) = (rig.in_editor(BAR + 0.1, 66), rig.in_editor(2.0 * BAR - 0.1, 59));
    rig.drag(from, to, NONE);
    assert_eq!(rig.selected_notes(id), [4, 5], "C4 and E4 of the A minor bar");
    // A click on empty space lets go of the notes and places the playhead.
    rig.click(rig.in_editor(3.0 * BAR, 70), NONE);
    assert!(rig.selected_notes(id).is_empty());
    assert!((rig.cursor() - 3.0 * BAR).abs() < 1e-6);
    assert_eq!(rig.selected(), 1, "the item stays selected");
}

#[test]
fn a_drag_moves_notes_in_time_and_pitch_on_the_grid_as_one_step_and_says_where() {
    let (mut rig, id) = keys("editor-move", chords());
    rig.click(rig.on_note(0), NONE);
    rig.click(rig.on_note(1), SHIFT);
    let from = rig.in_editor(0.25, 60);
    rig.press(from, NONE);
    let to = rig.in_editor(1.0 + 0.27, 62);
    rig.move_to(from + (to - from) * 0.5, NONE);
    rig.move_to(to, NONE);
    let label = rig.texts().into_iter().find(|(_, t)| t.starts_with("D4 · ")).map(|(_, t)| t);
    assert_eq!(label.as_deref(), Some("D4 · 1.3.1"), "the pitch and where it starts");
    rig.look_at("mid-drag", rig.editor().notes);
    rig.release(to, NONE);
    let notes = rig.notes_of(id);
    assert!(notes.contains(&(2 * PPQ, 4 * PPQ, 62, 110)) && notes.contains(&(2 * PPQ, 4 * PPQ, 66, 105)), "{notes:?}");
    assert_eq!(rig.undo_title().as_deref(), Some("Move notes"));
    rig.key(Key::Z, CMD);
    assert_eq!(rig.notes_of(id), chords().notes.iter().map(|n| (n.at, n.len, n.pitch, n.vel)).collect::<Vec<_>>());
    // ⌥ copies.
    rig.click(rig.on_note(0), NONE);
    rig.drag(rig.in_editor(0.25, 60), rig.in_editor(0.25 + 3.0 * BAR, 72), ALT);
    assert_eq!(rig.notes_of(id).len(), 13);
    assert!(rig.notes_of(id).contains(&(12 * PPQ, 4 * PPQ, 72, 110)));
    assert_eq!(rig.undo_title().as_deref(), Some("Duplicate notes"));
}

#[test]
fn a_drag_on_a_note_s_end_resizes_it() {
    let (mut rig, id) = keys("editor-resize", chords());
    let r = rig.editor().note(0).unwrap();
    let grab = Pos2::new(r.right() - 2.0, r.center().y);
    let to = Pos2::new(rig.editor().x_of(1.0) - 2.0, r.center().y);
    rig.drag(grab, to, NONE);
    assert_eq!(rig.notes_of(id)[0], (0, 2 * PPQ, 60, 110), "a beat long, its end on the grid");
    assert_eq!(rig.undo_title().as_deref(), Some("Resize notes"));
}

#[test]
fn option_adds_a_note_a_grid_step_long_or_as_long_as_dragged() {
    let (mut rig, id) = keys("editor-draw", Clip::default());
    rig.click(rig.in_editor(1.0 + 0.01, 65), ALT);
    let grid = (rig.notes_of(id)[0].1 as f64 / PPQ as f64, rig.notes_of(id)[0].0);
    assert_eq!(rig.notes_of(id).len(), 1);
    assert_eq!(grid.1, 2 * PPQ, "from the step it was drawn in");
    assert!(grid.0 > 0.0 && grid.0 <= 1.0, "a grid step long: {grid:?}");
    assert_eq!(rig.undo_title().as_deref(), Some("Add a note"));
    rig.drag(rig.in_editor(2.0 + 0.01, 67), rig.in_editor(4.0, 67), ALT);
    assert!(rig.notes_of(id).contains(&(4 * PPQ, 4 * PPQ, 67, 100)), "{:?}", rig.notes_of(id));
    assert_eq!(rig.undo_title().as_deref(), Some("Add a note"), "one step for the drag");
}

#[test]
fn option_click_on_a_note_takes_it_away() {
    let (mut rig, id) = keys("editor-tools", chords());
    rig.click(rig.on_note(2), ALT);
    assert_eq!(rig.notes_of(id).len(), 11);
    assert_eq!(rig.undo_title().as_deref(), Some("Delete notes"));
}

#[test]
fn shift_double_click_selects_every_note_of_that_pitch_to_the_item_s_end() {
    let mut clip = chords();
    clip.notes.push(Note::new(14 * PPQ, PPQ, 60, 90));
    clip.sort();
    let (mut rig, id) = keys("editor-shift-double", clip);
    // The C4 of the second bar, then every C4 after it: not the first bar's.
    let second = rig.notes_of(id).iter().position(|n| n.0 == 4 * PPQ && n.2 == 60).unwrap();
    let at = rig.on_note(second);
    click_with(&mut rig, at, SHIFT);
    click_with(&mut rig, at, SHIFT);
    let picked: Vec<(i64, u8)> =
        rig.selected_notes(id).iter().map(|n| (rig.notes_of(id)[*n].0, rig.notes_of(id)[*n].2)).collect();
    assert_eq!(picked, [(4 * PPQ, 60), (8 * PPQ, 60), (14 * PPQ, 60)]);
}

#[test]
fn the_velocity_lane_sets_a_note_s_velocity_and_several_selected_change_together() {
    let (mut rig, id) = keys("editor-velocity", chords());
    let e = rig.editor();
    let bar = e.bar(9).unwrap();
    rig.drag(bar.center_top(), Pos2::new(bar.center().x, e.velocity_y(40)), NONE);
    assert_eq!(rig.notes_of(id)[9].3, 40);
    assert_eq!(rig.undo_title().as_deref(), Some("Set note velocity"));
    // Two notes selected: the one dragged follows the pointer, the other by as much.
    rig.click(rig.on_note(6), NONE);
    rig.click(rig.on_note(9), SHIFT);
    let (a, b) = (rig.notes_of(id)[6].3, rig.notes_of(id)[9].3);
    let e = rig.editor();
    let bar = e.bar(9).unwrap();
    rig.press(Pos2::new(bar.center().x, e.velocity_y(b)), NONE);
    rig.move_to(Pos2::new(bar.center().x, e.velocity_y(b + 20)), NONE);
    assert!(rig.shows(&format!("Velocity {}", b + 20)), "the drag says the velocity");
    rig.look_at("velocity", rig.editor().velocity.expand(4.0));
    rig.release(Pos2::new(bar.center().x, e.velocity_y(b + 20)), NONE);
    assert_eq!((rig.notes_of(id)[6].3, rig.notes_of(id)[9].3), (a + 20, b + 20));
}

#[test]
fn keys_in_the_editor_delete_nudge_transpose_select_all_and_quantize_notes() {
    let mut clip = chords();
    clip.notes[0].at += PPQ / 16;
    clip.sort();
    let (mut rig, id) = keys("editor-keys", clip);
    let late = rig.notes_of(id).iter().position(|n| n.0 == PPQ / 16).unwrap();
    rig.click(rig.on_note(late), NONE);
    rig.key(Key::ArrowUp, NONE);
    assert_eq!(rig.notes_of(id)[rig.selected_notes(id)[0]].2, 61);
    rig.key(Key::ArrowUp, SHIFT);
    assert_eq!(rig.notes_of(id)[rig.selected_notes(id)[0]].2, 73, "⇧ is an octave");
    rig.key(Key::Q, NONE);
    assert_eq!(rig.notes_of(id)[rig.selected_notes(id)[0]].0, 0, "quantized to the editor's grid");
    assert_eq!(rig.undo_title().as_deref(), Some("Quantize notes"));
    rig.key(Key::ArrowRight, NONE);
    let at = rig.notes_of(id)[rig.selected_notes(id)[0]].0;
    assert!(at > 0 && at <= PPQ, "a grid step later: {at}");
    rig.key(Key::ArrowLeft, SHIFT);
    assert_eq!(rig.app.message(), "", "a bar earlier than the item's start is a fine place for a hidden note");
    rig.key(Key::A, CMD);
    assert_eq!(rig.selected_notes(id).len(), 12);
    assert_eq!(rig.selected(), 1, "⌘A selects notes, not items, in the editor");
    rig.key(Key::Backspace, NONE);
    assert!(rig.notes_of(id).is_empty());
    assert_eq!(rig.undo_title().as_deref(), Some("Delete notes"));
    // A press in the timeline gives the keys back to it.
    rig.key(Key::Z, CMD);
    rig.click(rig.at(1.0, 1, 0.5), NONE);
    rig.key(Key::Backspace, NONE);
    assert!(rig.items(1).is_empty(), "Backspace deletes the item there");
}

#[test]
fn a_click_on_a_key_selects_the_notes_of_its_pitch() {
    let (mut rig, id) = keys("editor-key-row", chords());
    let key = rig.editor().row(60).unwrap().key.center();
    rig.click(key, NONE);
    assert_eq!(rig.selected_notes(id).iter().map(|n| rig.notes_of(id)[*n].2).collect::<Vec<_>>(), [60, 60, 60]);
}

#[test]
fn the_wheel_scrolls_rows_by_points_and_command_wheel_zooms_time_at_the_pointer() {
    let (mut rig, _) = keys("editor-view", chords());
    let e = rig.editor();
    let (top, pps) = (e.top, e.pps);
    let at = e.notes.center();
    wheel(&mut rig, at, vec2(0.0, -3.5 * e.row_h), NONE);
    let e = rig.editor();
    assert!((e.top - (top + 3.5)).abs() < 0.01, "three and a half rows down: {} from {top}", e.top);
    let first = e.rows[0].lane;
    assert!((first.top() - (e.notes.top() - 0.5 * e.row_h)).abs() < 0.01, "the top cuts the first row in half: {first:?}");
    let t = e.time_at(at.x);
    wheel(&mut rig, at, vec2(0.0, -60.0), CMD);
    let e = rig.editor();
    assert!(e.pps > pps * 1.2, "zoomed in");
    assert!((e.time_at(at.x) - t).abs() < 1e-6, "around the pointer");
}

#[test]
fn the_playhead_moves_in_the_editor_while_playing() {
    let (mut rig, _) = keys("editor-play", chords());
    rig.click(rig.on_ruler(0.0, 0.5), NONE);
    let x0 = rig.editor().x_of(rig.cursor());
    rig.key(Key::Space, NONE);
    rig.wait(0.5);
    // Enter stops in place; Space would take the playhead back.
    rig.key(Key::Enter, NONE);
    assert!(rig.editor().x_of(rig.cursor()) > x0, "it moved on");
}

#[test]
fn the_piano_roll_and_drum_grid_buttons_switch_when_the_item_s_track_is_not_selected() {
    let clip = Clip::new(vec![Note::new(0, PPQ / 4, 36, 100), Note::new(PPQ, PPQ / 4, 38, 100)], vec![]);
    let (mut rig, id) = keys("editor-switch-unselected", clip);
    // Selecting the item in the timeline, as after a recording, leaves no track selected.
    rig.app.session_mut().view_mut().selection.tracks.clear();
    rig.frame(vec![], NONE);
    rig.click(rig.editor().grid.unwrap().center(), NONE);
    assert_eq!(rig.tracks()[1].props.drum_map.as_deref(), Some("General MIDI"), "{}", rig.app.message());
    assert!(rig.editor().drums);
    rig.click(rig.editor().piano.unwrap().center(), NONE);
    assert_eq!(rig.tracks()[1].props.drum_map, None, "{}", rig.app.message());
    assert!(!rig.editor().drums);
    assert_eq!(rig.app.session().view().selection.items, [id].into(), "the item stays the one edited");
}

#[test]
fn the_arrows_move_a_hit_along_the_rows_of_the_drum_grid_and_not_by_semitones() {
    let clip = Clip::new(vec![Note::new(0, PPQ / 4, 38, 100), Note::new(PPQ, PPQ / 4, 42, 100)], vec![]);
    let (mut rig, id) = keys("editor-drum-arrows", clip);
    rig.click(rig.editor().grid.unwrap().center(), NONE);
    let rows: Vec<u8> = rig.editor().rows.iter().map(|r| r.pitch).collect();
    let at = |rig: &Rig| rows.iter().position(|p| *p == rig.notes_of(id)[0].2).expect("the hit is on a row shown");
    let snare = at(&rig);
    assert!(rows[snare + 1] != 37 && rows[snare - 1] != 39, "the rows about the snare are not its semitones: {rows:?}");
    rig.click(rig.on_note(0), NONE);
    rig.key(Key::ArrowDown, NONE);
    assert_eq!(at(&rig), snare + 1, "one row down");
    assert_eq!(rig.undo_title().as_deref(), Some("Move notes"));
    rig.key(Key::ArrowUp, NONE);
    rig.key(Key::ArrowUp, NONE);
    assert_eq!(at(&rig), snare - 1, "and up, to the row above where it was");
    assert_eq!(rig.notes_of(id)[1].2, 42, "the hit not selected stays");
    // At the top row there is nowhere to go, and it says so.
    for _ in 0..snare {
        rig.key(Key::ArrowUp, NONE);
    }
    assert_eq!(at(&rig), 0);
    assert!(rig.app.message().contains("top or bottom row"), "{}", rig.app.message());
}

#[test]
fn the_drum_grid_names_its_rows_from_the_map_and_toggles_and_paints_hits() {
    let clip =
        Clip::new(vec![Note::new(0, PPQ / 4, 36, 100), Note::new(PPQ, PPQ / 4, 38, 100), Note::new(0, PPQ / 4, 99, 80)], vec![]);
    let (mut rig, id) = keys("editor-drums", clip);
    rig.click(rig.editor().grid.unwrap().center(), NONE);
    assert_eq!(rig.tracks()[1].props.drum_map.as_deref(), Some("General MIDI"));
    assert_eq!(rig.undo_title().as_deref(), Some("Set the drum map"));
    let e = rig.editor();
    assert!(e.drums);
    let names: Vec<String> = e.rows.iter().map(|r| r.name.clone()).collect();
    assert_eq!(&names[..4], ["Kick", "Kick 2", "Snare", "Snare 2"], "{names:?}");
    assert_eq!(e.total_rows, 48, "General MIDI's 47, and one for the pitch it does not name");
    assert!(rig.texts_in(e.keys).contains(&"Closed HH".to_string()));
    // Draw: a hit on an empty step, then the same step again takes it away.
    rig.click(rig.in_editor(2.0 + 0.01, 42), ALT);
    assert!(rig.notes_of(id).iter().any(|n| n.0 == 4 * PPQ && n.2 == 42));
    assert_eq!(rig.undo_title().as_deref(), Some("Add notes"));
    rig.click(rig.in_editor(2.0 + 0.01, 42), ALT);
    assert!(!rig.notes_of(id).iter().any(|n| n.2 == 42));
    // A hit goes to the nearest line, the one its diamond is centred on: from just before it too.
    rig.click(rig.in_editor(2.0 - 0.02, 42), ALT);
    assert!(rig.notes_of(id).iter().any(|n| n.0 == 4 * PPQ && n.2 == 42), "{:?}", rig.notes_of(id));
    rig.click(rig.in_editor(2.0 + 0.02, 42), ALT);
    assert!(!rig.notes_of(id).iter().any(|n| n.2 == 42), "either side of the line is the same hit");
    // A drag paints a hit on every step along the row, one step.
    let step = rig.app.layout().editor.unwrap();
    let _ = step;
    rig.drag(rig.in_editor(0.01, 42), rig.in_editor(1.0 - 0.01, 42), ALT);
    let hats: Vec<i64> = rig.notes_of(id).iter().filter(|n| n.2 == 42).map(|n| n.0).collect();
    assert!(hats.len() >= 2 && hats[0] == 0 && hats.windows(2).all(|w| w[1] > w[0]), "{hats:?}");
    assert_eq!(rig.undo_title().as_deref(), Some("Add notes"));
    rig.key(Key::Z, CMD);
    assert!(!rig.notes_of(id).iter().any(|n| n.2 == 42), "one undo takes the row back");
    // Select moves a hit to another drum's row.
    let kick = rig.notes_of(id).iter().position(|n| n.2 == 36).unwrap();
    rig.drag(rig.on_note(kick), rig.in_editor(0.0, 38) + vec2(4.0, 0.0), NONE);
    assert!(rig.notes_of(id).iter().filter(|n| n.2 == 38).count() == 2, "{:?}", rig.notes_of(id));
    // Back to the piano roll.
    rig.click(rig.editor().piano.unwrap().center(), NONE);
    assert_eq!(rig.tracks()[1].props.drum_map, None);
    assert!(!rig.editor().drums);
    // The roll is fitted to the notes again: its rows are pitches now, not the map's drums.
    rig.frame(vec![], NONE);
    assert!(!rig.editor().notes_at.is_empty(), "the item's notes are in sight");
}

#[test]
fn the_editor_pages_back_to_a_playhead_that_a_loop_took_out_of_sight() {
    // On the stepped device, so that no frame that comes late (a loaded machine) changes
    // where the playhead is: without a device it fell back to the engine's 0 after 80 ms.
    let test = "editor-loop-follow";
    let rig = Rig::simulated(test, vec![wav(&format!("{test}-audio.wav"))]);
    let (mut rig, _) = keys_on(rig, Clip::new(vec![Note::new(0, PPQ, 60, 100)], vec![]), 4.0 * BAR);
    let shown = |rig: &Rig| {
        let e = rig.editor();
        let x = e.x_of(rig.cursor());
        x >= e.notes.left() && x <= e.notes.right()
    };
    // The transport takes a seek with the device's next buffer.
    let jump = |rig: &mut Rig, to: f64| {
        rig.click(rig.on_ruler(to, 0.15), CMD);
        rig.wait(0.02);
        assert!((rig.cursor() - to).abs() < 0.1, "{} is not {to}", rig.cursor());
    };
    let from = rig.editor().time_at(rig.editor().notes.center().x);
    rig.playhead_to(from);
    rig.key(Key::Space, NONE);
    rig.wait(0.02);
    // Past the right edge the view pages on, and the loop's start is out of sight.
    let past = rig.editor().time_at(rig.editor().notes.right()) + 1.0;
    jump(&mut rig, past);
    assert!(shown(&rig) && rig.editor().x_of(from) < rig.editor().notes.left());
    // The loop takes the playhead back there: the view goes with it.
    jump(&mut rig, from);
    assert!(shown(&rig), "the playhead is at {} of {:?}", rig.editor().x_of(rig.cursor()), rig.editor().notes);
}

#[test]
fn the_editor_pages_to_a_playhead_that_is_moved_out_of_sight_while_stopped() {
    let test = "editor-follow-stopped";
    let rig = Rig::simulated(test, vec![wav(&format!("{test}-audio.wav"))]);
    let (mut rig, _) = keys_on(rig, Clip::new(vec![Note::new(0, PPQ, 60, 100)], vec![]), 4.0 * BAR);
    let shown = |rig: &Rig| {
        let e = rig.editor();
        let x = e.x_of(rig.cursor());
        x >= e.notes.left() && x <= e.notes.right()
    };
    let start = rig.editor().time_at(rig.editor().notes.center().x);
    let past = rig.editor().time_at(rig.editor().notes.right()) + 1.0;
    rig.playhead_to(past);
    rig.frame(vec![], NONE);
    assert!(shown(&rig), "to the right: the playhead is at {} of {:?}", rig.editor().x_of(rig.cursor()), rig.editor().notes);
    rig.playhead_to(start);
    rig.frame(vec![], NONE);
    assert!(shown(&rig), "to the left: the playhead is at {} of {:?}", rig.editor().x_of(rig.cursor()), rig.editor().notes);
}

#[test]
fn the_editor_follows_a_playing_playhead_until_it_is_scrolled_out_of_sight_and_again_once_it_is_moved() {
    let test = "editor-follow-scrolled";
    let rig = Rig::simulated(test, vec![wav(&format!("{test}-audio.wav"))]);
    let (mut rig, _) = keys_on(rig, Clip::new(vec![Note::new(0, PPQ, 60, 100)], vec![]), 4.0 * BAR);
    let shown = |rig: &Rig| {
        let e = rig.editor();
        let x = e.x_of(rig.cursor());
        x >= e.notes.left() && x <= e.notes.right()
    };
    // Out of sight to the right when play starts: starting to play is where to look.
    let past = rig.editor().time_at(rig.editor().notes.right()) + 1.0;
    rig.playhead_to(past);
    let at = rig.editor().notes.center();
    wheel(&mut rig, at, vec2(4000.0, 0.0), NONE);
    assert!(!shown(&rig), "scrolled back to the start, the playhead is out of sight");
    rig.key(Key::Space, NONE);
    rig.wait(0.05);
    assert!(shown(&rig), "playing from out of sight pages to the playhead");
    // Scrolled away while it plays, the view is left where it was put.
    wheel(&mut rig, at, vec2(4000.0, 0.0), NONE);
    rig.wait(0.2);
    assert!(!shown(&rig), "the view stays on what was scrolled to");
    // A playhead put somewhere else is looked at again.
    rig.click(rig.on_ruler(past + 1.0, 0.15), CMD);
    rig.wait(0.05);
    assert!(shown(&rig), "the playhead is at {} of {:?}", rig.editor().x_of(rig.cursor()), rig.editor().notes);
}

#[test]
fn an_item_opened_while_playing_stays_in_view_when_the_playhead_is_elsewhere() {
    let test = "editor-open-playing";
    let rig = Rig::simulated(test, vec![wav(&format!("{test}-audio.wav"))]);
    let (mut rig, id) = keys_on(rig, Clip::new(vec![Note::new(0, PPQ, 60, 100)], vec![]), 2.0 * BAR);
    rig.key(Key::Num2, CMD);
    rig.app.session_mut().view_mut().selection.items.clear();
    rig.playhead_to(4.0 * BAR);
    rig.key(Key::Space, NONE);
    rig.wait(0.1);
    rig.double_click(rig.at(1.0, 1, 0.5));
    assert_eq!(rig.app.editor_item(), Some(id));
    for _ in 0..10 {
        rig.wait(0.1);
        let e = rig.editor();
        assert!(e.time_at(e.notes.left()) <= 0.0 + 1e-9, "the item is in view, not the playhead at {}", rig.cursor());
    }
    // Once it plays into sight it is followed again.
    rig.click(rig.on_ruler(0.5, 0.15), CMD);
    rig.wait(0.05);
    let e = rig.editor();
    let past = e.time_at(e.notes.right()) + 0.5;
    while rig.cursor() < past {
        rig.wait(0.2);
    }
    let e = rig.editor();
    let x = e.x_of(rig.cursor());
    assert!(x >= e.notes.left() && x <= e.notes.right(), "the view paged on: the playhead is at {x} of {:?}", e.notes);
    // Put somewhere by hand, the playhead is followed again.
    rig.click(rig.on_ruler(6.0 * BAR, 0.15), CMD);
    rig.wait(0.05);
    let e = rig.editor();
    let x = e.x_of(rig.cursor());
    assert!(x >= e.notes.left() && x <= e.notes.right(), "the playhead is at {x} of {:?}", e.notes);
}

#[test]
fn a_stop_that_goes_back_shows_the_playhead_near_the_left_edge_of_the_editor() {
    let test = "editor-stop-back";
    let rig = Rig::simulated(test, vec![wav(&format!("{test}-audio.wav"))]);
    let (mut rig, _) = keys_on(rig, Clip::new(vec![Note::new(0, PPQ, 60, 100)], vec![]), 4.0 * BAR);
    let e = rig.editor();
    let from = e.time_at(e.notes.left() + 0.5 * e.notes.width());
    rig.playhead_to(from);
    rig.key(Key::Space, NONE);
    // Play on until the view has paged past where it started.
    while rig.editor().time_at(rig.editor().notes.left()) <= from {
        rig.wait(0.1);
    }
    rig.key(Key::Space, NONE);
    rig.frame(vec![], NONE);
    assert!((rig.cursor() - from).abs() < 1e-6, "Space went back to {from}: {}", rig.cursor());
    let e = rig.editor();
    let share = (e.x_of(from) - e.notes.left()) / e.notes.width();
    assert!(share > 0.0 && share < 0.1, "the playhead is near the left edge, at {share}");
}

#[test]
fn a_held_note_holds_the_roll_still_while_playing_until_it_is_let_go() {
    let test = "editor-hold";
    let (mut rig, _) = keys_on(Rig::simulated(test, vec![wav(&format!("{test}-audio.wav"))]), chords(), 4.0 * BAR);
    let first = |rig: &Rig| rig.editor().time_at(rig.editor().notes.left());
    let start = first(&rig);
    let e = rig.editor();
    let line = e.time_at(e.notes.left() + 0.95 * e.notes.width());
    rig.playhead_to(line - 0.2);
    rig.key(Key::Space, NONE);
    let from = rig.on_note(0);
    rig.press(from, NONE);
    rig.move_to(from + vec2(0.0, -30.0), NONE);
    while rig.cursor() < line + 0.5 {
        rig.wait(0.1);
        assert_eq!(first(&rig), start, "the roll holds still under the press at {}", rig.cursor());
    }
    rig.release(from + vec2(0.0, -30.0), NONE);
    rig.wait(0.1);
    assert_eq!(first(&rig), start, "a moment to see where it landed");
    rig.wait(0.5);
    assert!(first(&rig) > start && first(&rig) < rig.cursor(), "then it pages to the playhead");
}

#[test]
fn a_note_dragged_to_the_side_of_the_roll_scrolls_it_and_lands_under_the_pointer() {
    let (mut rig, id) = keys_on(Rig::with_tracks("editor-edge", &["audio"]), chords(), 16.0 * BAR);
    let first = |rig: &Rig| rig.editor().time_at(rig.editor().notes.left());
    let start = first(&rig);
    let from = rig.in_editor(1.0, 60);
    let edge = Pos2::new(rig.editor().notes.right() - 4.0, from.y);
    rig.press(from, NONE);
    rig.move_to(from + vec2(100.0, 0.0), NONE);
    rig.move_to(edge, NONE);
    rig.hold(1.0, NONE);
    assert!(first(&rig) > start + 2.0, "the roll scrolled from {start} to {}", first(&rig));
    rig.release(edge, NONE);
    // Pressed a second into the note, on the grid near the pointer less that second.
    let want = rig.editor().time_at(edge.x) - 1.0;
    let moved = rig.notes_of(id).into_iter().find(|n| (n.2, n.3) == (60, 110)).unwrap();
    let got = moved.0 as f64 / PPQ as f64 * 0.5;
    assert!((got - want).abs() < 0.13, "at {got} for {want}");
    assert_eq!(rig.undo_title().as_deref(), Some("Move notes"));
}

#[test]
fn a_hit_is_painted_at_the_start_of_an_item_that_begins_inside_a_grid_step() {
    let mut rig = Rig::with_tracks("editor-first-hit", &["audio"]);
    rig.app.session_mut().run("track.add_instrument", json!({ "kind": "", "name": "Drums" })).unwrap();
    let lane = rig.tracks()[1].lanes[0].id;
    // It starts a little after the bar line, as one recorded or trimmed does.
    let start = BAR + 0.03;
    let item = Item::new_midi(Clip::new(vec![], vec![]), start, 2.0 * BAR);
    let id = item.id;
    rig.app.session_mut().edit("Add", |t| t.apply(Op::InsertItem { lane, item })).unwrap();
    rig.app.session_mut().view_mut().selection.items = [id].into();
    rig.frame(vec![], NONE);
    rig.key(Key::Num2, CMD);
    rig.frame(vec![], NONE);
    rig.click(rig.editor().grid.unwrap().center(), NONE);
    // Nearer the line before the item than the next one: the hit goes where the item starts.
    rig.click(rig.in_editor(start + 0.005, 36), ALT);
    assert_eq!(rig.notes_of(id).iter().map(|n| (n.0, n.2)).collect::<Vec<_>>(), [(0, 36)], "at the item's start");
    // The same place again takes it away, and the piano roll draws there too.
    rig.click(rig.in_editor(start + 0.005, 36), ALT);
    assert!(rig.notes_of(id).is_empty());
    rig.click(rig.editor().piano.unwrap().center(), NONE);
    rig.frame(vec![], NONE);
    let pitch = rig.editor().rows[0].pitch;
    rig.click(rig.in_editor(start + 0.02, pitch), ALT);
    assert_eq!(rig.notes_of(id).iter().map(|n| (n.0, n.2)).collect::<Vec<_>>(), [(0, pitch)], "{}", rig.app.message());
}

/// Sets the key through the chooser in the editor's head.
fn choose_key(rig: &mut Rig, root: u8, scale: Scale) {
    rig.click(rig.editor().key_button.expect("the key's button").center(), NONE);
    let menu = rig.editor().key_menu.expect("the chooser is open");
    rig.click(menu.roots[root as usize].1.center(), NONE);
    let menu = rig.editor().key_menu.expect("it stays open for the scale");
    rig.click(menu.scales.iter().find(|(s, _)| *s == scale).unwrap().1.center(), NONE);
}

#[test]
fn the_key_is_chosen_in_the_editor_s_head_and_marks_its_rows() {
    let (mut rig, _) = keys("editor-key", chords());
    let head = |rig: &Rig, text: &str| rig.texts_in(rig.editor().zone).iter().any(|t| t == text);
    assert!(head(&rig, "Key: none"), "{:?}", rig.texts_in(rig.editor().zone));
    choose_key(&mut rig, 9, Scale::Minor);
    assert_eq!(rig.editor().key, Some(moody_model::Key::new(9, Scale::Minor)));
    assert!(head(&rig, "Key: A Minor"));
    assert_eq!(rig.undo_title().as_deref(), Some("Set the key"));
    rig.look_at("chooser", rig.editor().zone);
    // A press beside the chooser closes it and does nothing else; its roots are named.
    let beside = rig.in_editor(7.0, 62);
    rig.click(beside, NONE);
    assert!(rig.editor().key_menu.is_none());
    assert!(head(&rig, "A3"), "{:?}", rig.texts_in(rig.editor().keys));
    rig.look_at("a-minor", rig.editor().zone);
    // No key again: the rows are the keyboard's.
    rig.click(rig.editor().key_button.unwrap().center(), NONE);
    rig.click(rig.editor().key_menu.unwrap().none.center(), NONE);
    assert_eq!(rig.editor().key, None);
    assert!(rig.editor().key_menu.is_none() && head(&rig, "Key: none"));
    // A change further on (the Key lane's): the keyboard and the button show the key at
    // the playhead, the notes are marked by the key where they start.
    choose_key(&mut rig, 9, Scale::Minor);
    rig.click(rig.in_editor(7.0, 62), NONE);
    rig.app.session_mut().run("key.set", json!({ "root": "E", "scale": "major", "at_bar": 3 })).unwrap();
    rig.frame(vec![], NONE);
    let e = rig.editor();
    assert_eq!(e.key_at(1.0).map(|k| k.name()).as_deref(), Some("A Minor"));
    assert_eq!(e.key_at(4.0).map(|k| k.name()).as_deref(), Some("E Major"));
    assert!(head(&rig, "Key: A Minor"), "at the playhead, in bar 1");
    rig.look_at("two-keys", rig.editor().zone);
    rig.app.session_mut().run("cursor.set", json!({ "seconds": 5.0 })).unwrap();
    rig.frame(vec![], NONE);
    assert!(head(&rig, "Key: E Major") && head(&rig, "E4"), "{:?}", rig.texts_in(rig.editor().zone));
    // The chooser changes the key in force at the playhead, from where it began.
    choose_key(&mut rig, 4, Scale::Lydian);
    let all: Vec<_> = rig.editor().key_changes.iter().map(|(at, k)| (*at, k.name())).collect();
    assert_eq!(all, [(0.0, "A Minor".to_string()), (4.0, "E Lydian".to_string())]);
    rig.click(rig.in_editor(7.0, 62), NONE);
    // The drum grid has no key.
    rig.click(rig.editor().grid.unwrap().center(), NONE);
    assert!(rig.editor().key_button.is_none());
}

#[test]
fn a_key_only_marks_notes_and_leaves_drawing_dragging_and_command_as_they_are() {
    let (mut rig, id) = keys("editor-in-key", chords());
    choose_key(&mut rig, 9, Scale::Minor);
    rig.click(rig.in_editor(7.0, 62), NONE);
    // Drawn on C#4's row it is a C#4, on the grid; ⌘ still only lets go of the grid.
    rig.click(rig.in_editor(5.0 + 0.01, 61), ALT);
    assert!(rig.notes_of(id).iter().any(|n| n.0 == 10 * PPQ && n.2 == 61), "{:?}", rig.notes_of(id));
    rig.key(Key::Z, CMD);
    rig.click(rig.in_editor(5.0 + 0.01, 61), STRETCH);
    assert!(rig.notes_of(id).iter().any(|n| n.0 != 10 * PPQ && n.2 == 61), "{:?}", rig.notes_of(id));
    rig.key(Key::Z, CMD);
    // Dragged to D#4's row, C4 is a D#4.
    rig.drag(rig.in_editor(0.25, 60), rig.in_editor(0.25, 63), NONE);
    assert_eq!(rig.notes_of(id)[0].2, 63, "{:?}", rig.notes_of(id));
    rig.click(rig.in_editor(7.0, 62), NONE);
    let notes = rig.editor().notes;
    rig.look_at("outside", egui::Rect::from_min_max(rig.editor().keys.min, egui::pos2(notes.left() + 420.0, notes.bottom())));
}

#[test]
fn the_editor_says_when_its_item_is_muted() {
    let (mut rig, _) = keys("editor-muted", chords());
    let head = |rig: &Rig| rig.texts().iter().any(|(_, t)| t.contains("muted: M unmutes"));
    assert!(!head(&rig));
    rig.app.run_menu("item.toggle_mute");
    rig.frame(vec![], NONE);
    assert!(head(&rig), "{:?}", rig.texts_in(rig.editor().zone));
    rig.look_at("muted", rig.editor().zone);
    rig.app.run_menu("item.toggle_mute");
    rig.frame(vec![], NONE);
    assert!(!head(&rig));
}

#[test]
fn a_drum_map_file_names_the_rows_and_one_with_mistakes_is_reported() {
    let test = "editor-drum-map";
    let (mut rig, _) = keys(test, Clip::new(vec![Note::new(0, PPQ / 4, 36, 100)], vec![]));
    rig.write_config(
        test,
        "drum-maps/kit.toml",
        "name = \"Studio kit\"\n[[note]]\npitch = 36\nname = \"Big kick\"\n[[note]]\npitch = 38\nname = \"Snare\"\n",
    );
    rig.write_config(test, "drum-maps/broken.toml", "[[note]]\npitch = 300\nname = \"Huge\"\n");
    assert_eq!(rig.app.drum_maps(), ["General MIDI", "Studio kit"]);
    rig.click(rig.editor().grid.unwrap().center(), NONE);
    rig.click(rig.editor().map_button.unwrap().center(), NONE);
    rig.choose("Studio kit");
    assert_eq!(rig.tracks()[1].props.drum_map.as_deref(), Some("Studio kit"));
    let names: Vec<String> = rig.editor().rows.iter().map(|r| r.name.clone()).collect();
    assert_eq!(names, ["Big kick", "Snare"]);
    rig.frame(vec![], NONE);
    assert!(
        rig.texts().iter().any(|(_, t)| t.contains("drum-maps/broken.toml")),
        "the status line reports the broken map: {:?}",
        rig.texts()
    );
}

#[test]
fn look_at_the_editor() {
    let (mut rig, _) = keys("editor-look", chords());
    let e = rig.editor();
    rig.look_at("piano-roll", e.zone);
    rig.shortest_lower_zone();
    rig.look_at("piano-roll-least", rig.editor().zone);
    rig.app.session_mut().run("setting.theme", json!({ "value": "light" })).ok();
    rig.app.run_menu("theme.toggle");
    rig.frame(vec![], NONE);
    rig.frame(vec![], NONE);
    rig.look_at("piano-roll-light", rig.editor().zone);
}

#[test]
fn look_at_the_drum_grid() {
    let mut notes = Vec::new();
    for step in 0..16 {
        let at = step * PPQ / 4;
        notes.push(Note::new(at, PPQ / 4, 42, if step % 2 == 0 { 100 } else { 60 }));
        if step % 8 == 0 || step == 10 {
            notes.push(Note::new(at, PPQ / 4, 36, 120));
        }
        if step % 8 == 4 {
            notes.push(Note::new(at, PPQ / 4, 38, 110));
        }
    }
    let (mut rig, _) = keys("editor-look-drums", Clip::new(notes, vec![]));
    rig.click(rig.editor().grid.unwrap().center(), NONE);
    rig.look_at("drum-grid", rig.editor().zone);
}

/// Which notes of `id` are muted, by their places.
fn muted(rig: &Rig, id: ItemId) -> Vec<usize> {
    let item = rig.app.session().project().item(id).unwrap().item.clone();
    item.midi().unwrap().clip.notes.iter().enumerate().filter(|(_, n)| n.mute).map(|(n, _)| n).collect()
}

/// A click on the Editor's ruler: the playhead goes there and the notes stay selected.
fn cursor_to(rig: &mut Rig, secs: f64) {
    let e = rig.editor();
    rig.click(Pos2::new(e.x_of(secs), e.ruler.center().y), NONE);
    assert!((rig.cursor() - secs).abs() < 1e-6);
}

#[test]
fn command_c_x_and_v_copy_cut_and_paste_notes_at_the_cursor_and_into_another_item() {
    // The C chord alone, in an item of four bars.
    let clip = Clip::new(chords().notes[..3].to_vec(), Vec::new());
    let (mut rig, id) = keys("editor-clipboard", clip);
    let lane = rig.tracks()[1].lanes[0].id;
    let other = Item::new_midi(Clip::default(), 4.0 * BAR, 4.0 * BAR);
    let other_id = other.id;
    rig.app.session_mut().edit("Add", |t| t.apply(Op::InsertItem { lane, item: other })).unwrap();
    rig.click(rig.on_note(0), NONE);
    rig.click(rig.on_note(2), SHIFT);
    // As the window sends ⌘C: a clipboard event.
    rig.frame(vec![egui::Event::Copy], CMD);
    assert_eq!(rig.notes_of(id).len(), 3, "a copy changes nothing");
    assert_eq!(rig.undo_title().as_deref(), Some("Add"));
    // A click on empty space lets go of the notes and puts the cursor on bar 3: the paste
    // goes there with no note selected, since notes were copied last.
    rig.click(rig.in_editor(2.0 * BAR, 72), NONE);
    assert!(rig.selected_notes(id).is_empty());
    rig.key(Key::V, CMD);
    assert_eq!(rig.app.message(), "");
    let notes = rig.notes_of(id);
    assert_eq!(&notes[3..], [(8 * PPQ, 4 * PPQ, 60, 110), (8 * PPQ, 4 * PPQ, 67, 100)], "pitches kept, from the cursor");
    assert_eq!(rig.selected_notes(id), [3, 4], "what was pasted is selected");
    assert_eq!(rig.undo_title().as_deref(), Some("Paste notes"));
    assert_eq!(rig.items(1).len(), 2, "no time was pasted");
    // ⌘X takes them out again, one step.
    rig.key(Key::X, CMD);
    assert_eq!(rig.notes_of(id).len(), 3);
    assert_eq!(rig.undo_title().as_deref(), Some("Cut notes"));
    // Into the other item: selected in the timeline, the Editor shows it; a press in the
    // Editor gives it the keys and places the cursor.
    rig.click(rig.at(5.0 * BAR, 1, 0.5), NONE);
    assert_eq!(rig.app.editor_item(), Some(other_id));
    rig.click(rig.in_editor(5.0 * BAR, 72), NONE);
    rig.key(Key::V, CMD);
    assert_eq!(rig.notes_of(other_id), [(4 * PPQ, 4 * PPQ, 60, 110), (4 * PPQ, 4 * PPQ, 67, 100)], "{}", rig.app.message());
    assert_eq!(rig.selected_notes(other_id), [0, 1]);
    // Time copied afterwards is what ⌘V pastes, in the Editor too.
    rig.app.session_mut().run("range.set", json!({ "start": 0.0, "end": BAR })).unwrap();
    rig.app.session_mut().run("range.copy", json!({})).unwrap();
    rig.click(rig.in_editor(6.0 * BAR, 72), NONE);
    rig.key(Key::V, CMD);
    assert_eq!(rig.undo_title().as_deref(), Some("Paste time"));
}

#[test]
fn with_no_note_selected_the_editor_leaves_cut_copy_duplicate_s_g_and_m_to_the_timeline() {
    let (mut rig, id) = keys("editor-keys-timeline", chords());
    // A press in the Editor that selects no note: it has the keys.
    rig.click(rig.in_editor(BAR, 72), NONE);
    assert!(rig.selected_notes(id).is_empty());
    rig.key(Key::M, NONE);
    assert!(rig.items(1)[0].mute, "M mutes the item");
    assert!(muted(&rig, id).is_empty());
    rig.key(Key::M, NONE);
    rig.key(Key::S, NONE);
    assert_eq!(rig.items(1).len(), 2, "S splits the item at the cursor");
    assert_eq!(rig.undo_title().as_deref(), Some("Split items at cursor"));
    rig.key(Key::Z, CMD);
    rig.key(Key::D, CMD);
    assert_eq!(rig.items(1).len(), 2, "⌘D duplicates the item");
    rig.key(Key::Z, CMD);
    rig.key(Key::C, CMD);
    assert!(rig.app.message().contains("works on a time range"), "⌘C is Copy time: {}", rig.app.message());
    assert_eq!(rig.notes_of(id).len(), 12);
}

#[test]
fn command_d_s_g_and_m_duplicate_split_glue_and_mute_the_selected_notes() {
    let clip = Clip::new(chords().notes[..3].to_vec(), Vec::new());
    let (mut rig, id) = keys("editor-keys-notes", clip);
    rig.key(Key::A, CMD);
    rig.key(Key::D, CMD);
    assert_eq!(rig.notes_of(id).len(), 6);
    assert_eq!(rig.notes_of(id)[3], (4 * PPQ, 4 * PPQ, 60, 110), "the copies follow on, a bar later");
    assert_eq!(rig.selected_notes(id), [3, 4, 5], "and are selected");
    assert_eq!(rig.undo_title().as_deref(), Some("Duplicate notes"));
    assert_eq!(rig.items(1).len(), 1, "the item is not duplicated");
    // S cuts the selected notes at the cursor, which the ruler places without letting go of them.
    cursor_to(&mut rig, 1.5 * BAR);
    rig.key(Key::S, NONE);
    assert_eq!(rig.notes_of(id).len(), 9, "{}", rig.app.message());
    assert_eq!(rig.selected_notes(id).len(), 6, "both pieces of each");
    assert_eq!(rig.undo_title().as_deref(), Some("Split notes"));
    assert_eq!(rig.items(1).len(), 1, "the item is not split");
    // G makes them whole again.
    rig.key(Key::G, NONE);
    assert_eq!(rig.notes_of(id).len(), 6);
    assert_eq!(rig.notes_of(id)[3], (4 * PPQ, 4 * PPQ, 60, 110));
    assert_eq!(rig.undo_title().as_deref(), Some("Glue notes"));
    // M mutes them, and M again unmutes; the item is left alone.
    rig.key(Key::M, NONE);
    assert_eq!(muted(&rig, id), [3, 4, 5]);
    assert!(!rig.items(1)[0].mute);
    assert_eq!(rig.undo_title().as_deref(), Some("Mute or unmute notes"));
    let played = rig.tracks()[1].played_midi(None, &rig.tempo());
    assert_eq!(played.notes.len(), 3, "the muted notes are not played");
    rig.look_at("muted-notes", rig.editor().zone);
    rig.key(Key::M, NONE);
    assert!(muted(&rig, id).is_empty());
    rig.key(Key::Z, CMD);
    assert_eq!(muted(&rig, id), [3, 4, 5], "one step each");
}

#[test]
fn m_mutes_the_selected_note() {
    let (mut rig, id) = keys("editor-mute-tool", chords());
    rig.click(rig.on_note(4), NONE);
    rig.key(Key::M, NONE);
    assert_eq!(muted(&rig, id), [4]);
    assert_eq!(rig.undo_title().as_deref(), Some("Mute or unmute notes"));
    rig.key(Key::M, NONE);
    assert!(muted(&rig, id).is_empty());
}

#[test]
fn the_drum_grid_s_keys_duplicate_and_mute_hits_and_s_says_hits_have_no_length() {
    let clip = Clip::new(vec![Note::new(0, PPQ / 4, 36, 100), Note::new(PPQ, PPQ / 4, 38, 100)], vec![]);
    let (mut rig, id) = keys("editor-drum-keys", clip);
    rig.click(rig.editor().grid.unwrap().center(), NONE);
    rig.key(Key::A, CMD);
    rig.key(Key::D, CMD);
    let hits: Vec<(i64, u8)> = rig.notes_of(id).iter().map(|n| (n.0, n.2)).collect();
    assert_eq!(hits, [(0, 36), (PPQ, 38), (PPQ + PPQ / 4, 36), (2 * PPQ + PPQ / 4, 38)], "after the last hit's end");
    rig.key(Key::M, NONE);
    assert_eq!(muted(&rig, id), [2, 3]);
    rig.look_at("muted-hits", rig.editor().zone);
    let before = rig.notes_of(id);
    rig.key(Key::S, NONE);
    assert!(rig.app.message().contains("hits have no length to split"), "{}", rig.app.message());
    assert_eq!(rig.notes_of(id), before);
    assert_eq!(rig.items(1).len(), 1, "nor is the item split");
}

/// The right end of note `n`, where a press takes its end.
fn end_of(rig: &Rig, n: usize) -> Pos2 {
    let r = rig.editor().note(n).unwrap();
    Pos2::new(r.right() - 2.0, r.center().y)
}

/// The C and A minor chords of `chords`, a bar each, all selected.
fn two_chords(test: &str) -> (Rig, ItemId) {
    let (mut rig, id) = keys(test, Clip::new(chords().notes[..6].to_vec(), Vec::new()));
    rig.key(Key::A, CMD);
    (rig, id)
}

#[test]
fn option_on_a_selected_note_s_end_stretches_the_selected_notes_together() {
    let (mut rig, id) = two_chords("editor-stretch");
    // The end of an A minor note, at the end of bar 2, to the end of bar 3.
    let from = end_of(&rig, 3);
    let to = Pos2::new(rig.editor().x_of(3.0 * BAR) - 2.0, from.y);
    rig.press(from, STRETCH);
    rig.move_to(from + (to - from) * 0.5, STRETCH);
    rig.move_to(to, STRETCH);
    assert!(rig.shows("×1.50 · 4.1.1"), "the drag says the factor and where the end is: {:?}", rig.texts_in(rig.editor().notes));
    rig.look_at("stretching", rig.editor().zone);
    rig.release(to, STRETCH);
    let notes: Vec<(i64, i64)> = rig.notes_of(id).iter().map(|n| (n.0, n.1)).collect();
    assert_eq!(notes[0], (0, 6 * PPQ), "the first chord starts where it did, half as long again");
    assert_eq!(notes[3], (6 * PPQ, 6 * PPQ), "the second starts where the first ends, and ends on bar 4");
    assert_eq!(rig.selected_notes(id).len(), 6);
    assert_eq!(rig.undo_title().as_deref(), Some("Stretch notes"));
    rig.key(Key::Z, CMD);
    assert_eq!(rig.notes_of(id)[3], (4 * PPQ, 4 * PPQ, 57, 95), "one step");
}

#[test]
fn option_on_an_end_stretches_toward_the_other_end_and_a_plain_drag_still_resizes_each_note() {
    let (mut rig, id) = two_chords("editor-stretch-alt");
    // The start of the selection, with ⌥, a bar later: its end stays.
    let r = rig.editor().note(0).unwrap();
    let from = Pos2::new(r.left() + 2.0, r.center().y);
    let to = Pos2::new(rig.editor().x_of(BAR) + 2.0, from.y);
    rig.drag(from, to, ALT);
    let notes: Vec<(i64, i64)> = rig.notes_of(id).iter().map(|n| (n.0, n.1)).collect();
    assert_eq!((notes[0], notes[3]), ((4 * PPQ, 2 * PPQ), (6 * PPQ, 2 * PPQ)), "halved toward the end of bar 2");
    assert_eq!(rig.undo_title().as_deref(), Some("Stretch notes"));
    assert_eq!(rig.notes_of(id).len(), 6, "⌥ on an end copies nothing");
    rig.key(Key::Z, CMD);
    // Without ⌥ every selected note's end moves by as much, as before.
    let from = end_of(&rig, 3);
    let to = Pos2::new(rig.editor().x_of(1.5 * BAR) - 2.0, from.y);
    rig.drag(from, to, NONE);
    let notes: Vec<(i64, i64)> = rig.notes_of(id).iter().map(|n| (n.0, n.1)).collect();
    assert_eq!((notes[0], notes[3]), ((0, 2 * PPQ), (4 * PPQ, 2 * PPQ)), "each two beats shorter, none moved");
    assert_eq!(rig.undo_title().as_deref(), Some("Resize notes"));
}

/// The start of note `n`, where a press takes its start.
fn start_of(rig: &Rig, n: usize) -> Pos2 {
    let r = rig.editor().note(n).unwrap();
    Pos2::new(r.left() + 2.0, r.center().y)
}

/// The notes of `id` from the lowest pitch up, as (start, end, pitch), of those starting in
/// bar `bar` (from 0).
fn chord_in(rig: &Rig, id: ItemId, bar: i64) -> Vec<(i64, i64, u8)> {
    let mut notes: Vec<_> =
        rig.notes_of(id).into_iter().filter(|n| n.0 / (4 * PPQ) == bar).map(|(at, len, p, _)| (at, at + len, p)).collect();
    notes.sort_by_key(|n| n.2);
    notes
}

#[test]
fn shift_on_a_note_s_start_strums_each_selected_chord_low_to_high_and_back() {
    let (mut rig, id) = two_chords("editor-strum");
    // 20 points right, 2 ms each: 40 ms is 0.08 of a beat at 120 bpm, 77 ticks.
    let from = start_of(&rig, 0);
    let to = from + vec2(20.0, 0.0);
    rig.press(from, SHIFT);
    rig.move_to(from + vec2(10.0, 0.0), SHIFT);
    rig.move_to(to, SHIFT);
    assert!(rig.shows("Strum low to high · 40 ms"), "the drag says how long: {:?}", rig.texts_in(rig.editor().notes));
    rig.look_at("strumming", rig.editor().zone);
    rig.release(to, SHIFT);
    let bar = 4 * PPQ;
    assert_eq!(chord_in(&rig, id, 0), [(0, bar, 60), (39, bar, 64), (77, bar, 67)], "from the lowest, the ends staying");
    assert_eq!(chord_in(&rig, id, 1), [(bar, 2 * bar, 57), (bar + 39, 2 * bar, 60), (bar + 77, 2 * bar, 64)], "every chord");
    assert_eq!(rig.selected_notes(id).len(), 6);
    assert_eq!(rig.undo_title().as_deref(), Some("Strum notes"));
    // Back past where it started: high to low. A ⇧-press on the same note within 0.5 s would be
    // a ⇧ double click.
    rig.wait(0.6);
    let from = start_of(&rig, 0);
    rig.press(from, SHIFT);
    rig.move_to(from - vec2(20.0, 0.0), SHIFT);
    rig.move_to(from - vec2(40.0, 0.0), SHIFT);
    assert!(rig.shows("Strum high to low · 40 ms"), "{:?}", rig.texts_in(rig.editor().notes));
    rig.release(from - vec2(40.0, 0.0), SHIFT);
    assert_eq!(chord_in(&rig, id, 0), [(77, bar, 60), (39, bar, 64), (0, bar, 67)]);
    rig.key(Key::Z, CMD);
    rig.key(Key::Z, CMD);
    assert_eq!(
        rig.notes_of(id),
        Clip::new(chords().notes[..6].to_vec(), Vec::new())
            .notes
            .iter()
            .map(|n| (n.at, n.len, n.pitch, n.vel))
            .collect::<Vec<_>>(),
        "one step each"
    );
}

#[test]
fn shift_on_a_note_s_end_lets_the_chords_go_one_after_another_and_on_the_body_still_moves() {
    let (mut rig, id) = two_chords("editor-strum-ends");
    // 15 points left: the highest lets go first, 30 ms before the lowest.
    let from = end_of(&rig, 3);
    rig.drag(from, from - vec2(15.0, 0.0), SHIFT);
    let bar = 4 * PPQ;
    assert_eq!(chord_in(&rig, id, 1), [(bar, 2 * bar + 58, 57), (bar, 2 * bar + 29, 60), (bar, 2 * bar, 64)], "the starts stay");
    assert_eq!(rig.undo_title().as_deref(), Some("Strum notes"));
    rig.key(Key::Z, CMD);
    // ⇧ on the body is the move it was.
    let r = rig.editor().note(0).unwrap();
    rig.drag(r.center(), Pos2::new(rig.editor().x_of(0.5 * BAR) + r.center().x - r.left(), r.center().y), SHIFT);
    assert_eq!(rig.undo_title().as_deref(), Some("Move notes"));
}

#[test]
fn command_option_spreads_selected_hits_of_the_drum_grid() {
    let hits = [0, PPQ, 2 * PPQ].map(|at| Note::new(at, PPQ / 4, 36, 100));
    let (mut rig, id) = keys("editor-stretch-drums", Clip::new(hits.to_vec(), vec![]));
    rig.click(rig.editor().grid.unwrap().center(), NONE);
    rig.key(Key::A, CMD);
    // The last hit, from beat 3 to beat 5: the first stays, the middle one lands between.
    rig.drag(rig.on_note(2), rig.in_editor(2.0, 36), STRETCH);
    let starts: Vec<i64> = rig.notes_of(id).iter().map(|n| n.0).collect();
    assert_eq!(starts, [0, 2 * PPQ, 4 * PPQ], "{}", rig.app.message());
    assert_eq!(rig.undo_title().as_deref(), Some("Stretch notes"));
    // The first hit taken: the last stays.
    rig.drag(rig.on_note(0), rig.in_editor(1.0, 36), STRETCH);
    let starts: Vec<i64> = rig.notes_of(id).iter().map(|n| n.0).collect();
    assert_eq!(starts, [2 * PPQ, 3 * PPQ, 4 * PPQ]);
}

#[test]
fn option_arrows_raise_and_lower_velocities_and_the_palette_levels_and_tilts_them() {
    let (mut rig, id) = keys("editor-velocity-tools", chords());
    let velocity = |rig: &Rig, n: usize| rig.notes_of(id)[n].3;
    // One note of each bar: 110, 95, 80, 65.
    for (n, modifiers) in [(0, NONE), (3, SHIFT), (6, SHIFT), (9, SHIFT)] {
        rig.click(rig.on_note(n), modifiers);
    }
    rig.key(Key::ArrowUp, ALT);
    assert_eq!([0, 3, 6, 9].map(|n| velocity(&rig, n)), [111, 96, 81, 66]);
    assert_eq!(rig.notes_of(id)[0].2, 60, "⌥↑ is not a semitone up");
    assert_eq!(rig.undo_title().as_deref(), Some("Raise or lower note velocities"));
    let down = Modifiers { alt: true, shift: true, ..NONE };
    rig.key(Key::ArrowDown, down);
    assert_eq!([0, 3, 6, 9].map(|n| velocity(&rig, n)), [101, 86, 71, 56], "⇧ is ten");
    rig.palette("Tilt note velocities", &["15"]);
    assert_eq!([0, 3, 6, 9].map(|n| velocity(&rig, n)), [86, 81, 76, 71], "{}", rig.app.message());
    rig.palette("Level note velocities", &[]);
    assert_eq!([0, 3, 6, 9].map(|n| velocity(&rig, n)), [79, 79, 79, 79], "{}", rig.app.message());
    assert_eq!(velocity(&rig, 1), 105, "the others are as they were");
}

#[test]
fn option_drag_in_the_velocity_lane_tilts_the_selected_notes() {
    let (mut rig, id) = keys("editor-velocity-tilt", chords());
    let velocity = |rig: &Rig, n: usize| rig.notes_of(id)[n].3;
    // One note of each of the first three bars: 110, 95, 80.
    for (n, modifiers) in [(0, NONE), (3, SHIFT), (6, SHIFT)] {
        rig.click(rig.on_note(n), modifiers);
    }
    // The last one's bar, 20 up: the first comes down by as much, the middle one stays.
    let e = rig.editor();
    let x = e.bar(6).unwrap().center().x;
    rig.press(Pos2::new(x, e.velocity_y(80)), ALT);
    rig.move_to(Pos2::new(x, e.velocity_y(100)), ALT);
    assert!(rig.shows("Tilt +20"), "the drag says the tilt: {:?}", rig.texts_in(rig.editor().zone));
    rig.look_at("tilting", rig.editor().velocity.expand(24.0));
    rig.release(Pos2::new(x, e.velocity_y(100)), ALT);
    assert_eq!([0, 3, 6].map(|n| velocity(&rig, n)), [90, 95, 100]);
    assert_eq!(rig.undo_title().as_deref(), Some("Tilt note velocities"));
    // The first one's bar taken instead: it follows the pointer too, and the slope turns back.
    let e = rig.editor();
    let x = e.bar(0).unwrap().center().x;
    rig.drag(Pos2::new(x, e.velocity_y(90)), Pos2::new(x, e.velocity_y(110)), ALT);
    assert_eq!([0, 3, 6].map(|n| velocity(&rig, n)), [110, 95, 80]);
    // Notes of one chord start together: ⌥ has nothing to tilt, and they move as without it.
    rig.click(rig.on_note(0), NONE);
    rig.click(rig.on_note(1), SHIFT);
    let e = rig.editor();
    let x = e.bar(0).unwrap().center().x;
    rig.drag(Pos2::new(x, e.velocity_y(110)), Pos2::new(x, e.velocity_y(100)), ALT);
    assert_eq!([0, 1].map(|n| velocity(&rig, n)), [100, 95]);
    assert_eq!(rig.undo_title().as_deref(), Some("Set note velocity"));
}

#[test]
fn the_velocity_bars_of_selected_notes_are_drawn_over_the_others_and_taken_first() {
    // A kick, a snare and a soft hat on beats 1 and 2, and a muted kick on beat 3.
    let hit = |beat: i64, pitch: u8, vel: u8| Note::new(beat * PPQ, PPQ / 4, pitch, vel);
    let mut notes: Vec<Note> = (0..2).flat_map(|beat| [hit(beat, 36, 110), hit(beat, 38, 125), hit(beat, 42, 50)]).collect();
    notes.push(Note { mute: true, ..hit(2, 36, 110) });
    notes.push(hit(2, 42, 50));
    let (mut rig, id) = keys("editor-velocity-selected", Clip::new(notes, vec![]));
    rig.click(rig.editor().grid.unwrap().center(), NONE);
    let hats: Vec<usize> = (0..8).filter(|n| rig.notes_of(id)[*n].2 == 42).collect();
    let before: Vec<usize> = rig.editor().bars.iter().map(|(n, _)| *n).collect();
    assert_eq!(before, (0..8).collect::<Vec<_>>(), "with nothing selected the bars are in the notes' order");
    rig.look_at("none-selected", rig.editor().velocity.expand(6.0));
    // The hats' row: their short bars stood behind the kick's and the snare's.
    rig.click(rig.editor().row(42).unwrap().key.center(), NONE);
    assert_eq!(rig.selected_notes(id), hats);
    let drawn: Vec<usize> = rig.editor().bars.iter().map(|(n, _)| *n).collect();
    assert_eq!(drawn[5..], hats[..], "the selected notes' bars are drawn last, over the others: {drawn:?}");
    rig.look_at("hats-selected", rig.editor().velocity.expand(6.0));
    // A press on the stack, above the hat's bar and inside the snare's, takes the hats.
    let e = rig.editor();
    let x = e.bar(hats[0]).unwrap().center().x;
    rig.drag(Pos2::new(x, e.velocity_y(100)), Pos2::new(x, e.velocity_y(70)), NONE);
    let velocities: Vec<u8> = rig.notes_of(id).iter().map(|n| n.3).collect();
    assert_eq!(velocities, [110, 125, 70, 110, 125, 70, 110, 70], "the hats alone, all three");
    assert_eq!(rig.selected_notes(id), hats, "and they stay selected");
}

/// The point in the Editor's ruler at `secs`.
fn in_ruler(rig: &Rig, secs: f64) -> Pos2 {
    let e = rig.editor();
    Pos2::new(e.x_of(secs), e.ruler.center().y)
}

#[test]
fn the_item_s_ends_are_dragged_in_the_editor_s_ruler_to_trim_it_as_in_the_timeline() {
    let (mut rig, id) = keys("editor-item-ends", chords());
    let lane = rig.tracks()[1].lanes[0].id;
    // Another item further on, off the grid: an end is drawn to its edge.
    let next = 5.0 * BAR + 0.013;
    let other = Item::new_midi(Clip::default(), next, BAR);
    rig.app.session_mut().edit("Add", |t| t.apply(Op::InsertItem { lane, item: other })).unwrap();
    rig.click(rig.on_note(0), NONE);
    let notes = rig.notes_of(id);
    // The end, from bar 5 back to bar 4: the last chord is hidden, not gone.
    let (from, to) = (in_ruler(&rig, 4.0 * BAR), in_ruler(&rig, 3.0 * BAR + 0.02));
    rig.press(from, NONE);
    rig.move_to(from + (to - from) * 0.5, NONE);
    rig.move_to(to, NONE);
    assert!(rig.shows("End · 4.1.1"), "the drag says where the end is: {:?}", rig.texts_in(rig.editor().zone));
    rig.look_at("end-dragged", rig.editor().zone);
    rig.release(to, NONE);
    let item = rig.items(1)[0].clone();
    assert_eq!((item.start, item.len), (0.0, 3.0 * BAR));
    assert_eq!(rig.notes_of(id), notes, "the notes are kept, where they were");
    assert_eq!(rig.editor().notes_at.len(), 9, "those past the end are not drawn as heard");
    assert_eq!(rig.undo_title().as_deref(), Some("Trim items"));
    assert_eq!(rig.selected_notes(id), [0], "the selected note stays selected");
    rig.key(Key::Z, CMD);
    assert_eq!(rig.items(1)[0].len, 4.0 * BAR, "one step");
    // Longer, toward the next item: its start draws the end to it.
    rig.drag(in_ruler(&rig, 4.0 * BAR), in_ruler(&rig, next - 0.02), NONE);
    assert!((rig.items(1)[0].end() - next).abs() < 1e-9, "{}", rig.items(1)[0].end());
    rig.key(Key::Z, CMD);
    // The start, a bar later: the notes stay on their bars.
    rig.drag(in_ruler(&rig, 0.0), in_ruler(&rig, BAR + 0.02), NONE);
    let item = rig.items(1)[0].clone();
    assert_eq!((item.start, item.len), (BAR, 3.0 * BAR));
    let e = rig.editor();
    assert_eq!(e.notes_at.len(), 9);
    assert!((e.note(3).unwrap().left() - e.x_of(BAR)).abs() < 0.5, "the A minor chord is still on bar 2");
    rig.key(Key::Z, CMD);
    // A click on an end in the ruler is a click on the ruler: the playhead goes there.
    rig.click(in_ruler(&rig, 4.0 * BAR) + vec2(2.0, 0.0), NONE);
    assert!((rig.cursor() - 4.0 * BAR).abs() < 0.02, "{}", rig.cursor());
    assert_eq!(rig.items(1)[0].len, 4.0 * BAR);
}

#[test]
fn a_note_on_the_item_s_start_keeps_its_handles_and_the_line_beside_it_takes_the_item() {
    let (mut rig, id) = keys("editor-item-ends-notes", chords());
    // Inside the first note, at its start: the note is resized, not the item.
    let r = rig.editor().note(0).unwrap();
    let from = Pos2::new(r.left() + 2.0, r.center().y);
    rig.drag(from, Pos2::new(rig.editor().x_of(0.5), from.y), NONE);
    assert_eq!(rig.undo_title().as_deref(), Some("Resize notes"));
    assert_eq!(rig.items(1)[0].start, 0.0);
    rig.key(Key::Z, CMD);
    // On the line in a row with no note there: the item's start, half a bar later.
    let from = Pos2::new(rig.editor().x_of(0.0) + 1.0, rig.in_editor(0.0, 70).y);
    rig.drag(from, Pos2::new(rig.editor().x_of(0.5 * BAR) + 1.0, from.y), NONE);
    assert_eq!(rig.undo_title().as_deref(), Some("Trim items"));
    assert_eq!(rig.items(1)[0].start, 0.5 * BAR);
    assert_eq!(rig.notes_of(id).len(), 12);
    rig.key(Key::Z, CMD);
    // With ⌥ the line is not taken: a press there draws.
    rig.click(Pos2::new(rig.editor().x_of(0.0) + 1.0, rig.in_editor(0.0, 70).y), ALT);
    assert_eq!(rig.undo_title().as_deref(), Some("Add a note"));
}

/// Adds a MIDI item of `clip` after the edited one on its lane, from `start` for `len`
/// seconds, and zooms the Editor out to twice the time, so that both are in sight.
fn neighbour(rig: &mut Rig, clip: Clip, start: f64, len: f64) -> ItemId {
    let lane = rig.tracks()[1].lanes[0].id;
    let item = Item::new_midi(clip, start, len);
    let id = item.id;
    rig.app.session_mut().edit("Add", |t| t.apply(Op::InsertItem { lane, item })).unwrap();
    let e = rig.editor();
    wheel(rig, e.notes.left_top() + vec2(1.0, 20.0), vec2(0.0, 200.0 * 2f32.ln()), CMD);
    id
}

#[test]
fn a_press_on_a_ghost_of_the_next_item_edits_that_item_and_takes_the_note() {
    let (mut rig, id) =
        keys_on(Rig::with_tracks("editor-ghosts", &["audio"]), Clip::new(chords().notes[..6].to_vec(), vec![]), 2.0 * BAR);
    let next = Clip::new(vec![Note::new(0, 4 * PPQ, 62, 100), Note::new(4 * PPQ, 2 * PPQ, 65, 60)], vec![]);
    let other = neighbour(&mut rig, next, 2.0 * BAR, 2.0 * BAR);
    let e = rig.editor();
    assert_eq!(e.ghosts.iter().map(|(item, ..)| *item).collect::<Vec<_>>(), [other, other], "its two notes, beside the item");
    assert!(e.ghosts.iter().all(|(_, r, _)| r.left() >= e.x_of(2.0 * BAR) - 0.5 && e.notes.contains_rect(*r)));
    assert_eq!(e.bars.len(), 6, "no ghosts in the velocity lane");
    rig.look_at("ghosts", e.zone);
    let ghost = e.ghosts[0].1.center();
    // Select all and a rubber band from the item's ground keep to the item.
    rig.key(Key::A, CMD);
    assert_eq!(rig.selected_notes(id).len(), 6);
    rig.drag(e.notes.left_top() + vec2(4.0, 4.0), e.notes.right_bottom() - vec2(10.0, 4.0), NONE);
    assert_eq!(rig.app.session().view().selection.notes.len(), 6, "the band takes the item's own notes only");
    // A click on a ghost goes over to its item, where the view is, and selects the note.
    rig.click(ghost, NONE);
    assert_eq!(rig.app.editor_item(), Some(other));
    assert_eq!(rig.selected_items(), [other].into());
    assert_eq!(rig.selected_notes(other), [0]);
    let now = rig.editor();
    assert_eq!((now.pps, now.scroll_t, now.top), (e.pps, e.scroll_t, e.top), "the view stays");
    assert_eq!(now.notes_at.len(), 2);
    assert_eq!(now.ghosts.len(), 6, "and the first item's notes are the ghosts now");
    // A drag on a ghost of the first item goes back over and moves that note, in one step.
    let before = rig.notes_of(id)[0];
    let from = rig.editor().ghosts.iter().find(|(item, ..)| *item == id).unwrap().1.center();
    rig.drag(from, from + vec2(0.0, -2.0 * rig.editor().row_h), NONE);
    assert_eq!(rig.app.editor_item(), Some(id));
    assert_eq!(rig.notes_of(id).iter().filter(|n| n.2 == before.2 + 2 && n.0 == before.0).count(), 1, "moved up two semitones");
    assert_eq!(rig.undo_title().as_deref(), Some("Move notes"));
    // ⌥ on a ghost goes over and deletes the note.
    rig.wait(1.0);
    rig.click(rig.editor().ghosts.iter().find(|(item, ..)| *item == other).unwrap().1.center(), ALT);
    assert_eq!(rig.app.editor_item(), Some(other));
    assert_eq!(rig.notes_of(other).len(), 1);
}

#[test]
fn the_pencil_in_the_next_item_s_span_edits_that_item_and_draws_in_it() {
    let (mut rig, id) = keys_on(Rig::with_tracks("editor-neighbour-draw", &["audio"]), Clip::new(vec![], vec![]), 2.0 * BAR);
    let next = Clip::new(vec![Note::new(0, 4 * PPQ, 62, 100)], vec![]);
    let other = neighbour(&mut rig, next, 2.0 * BAR, 2.0 * BAR);
    let e = rig.editor();
    rig.look_at("neighbour-span", e.zone);
    // A plain click on the neighbour's ground places the playhead and changes nothing else.
    rig.click(rig.in_editor(3.0 * BAR, 70), NONE);
    assert_eq!(rig.app.editor_item(), Some(id));
    assert!((rig.cursor() - 3.0 * BAR).abs() < 1e-6);
    // ⌥ there goes over to it and draws.
    rig.wait(1.0);
    rig.click(rig.in_editor(3.0 * BAR + 0.01, 70), ALT);
    assert_eq!(rig.app.editor_item(), Some(other));
    assert_eq!(rig.selected_items(), [other].into());
    assert_eq!(rig.notes_of(other).len(), 2, "{}", rig.app.message());
    assert!(rig.notes_of(other).iter().any(|n| n.2 == 70 && n.0 == 4 * PPQ), "a bar into the item: {:?}", rig.notes_of(other));
    assert!(rig.notes_of(id).is_empty());
    let now = rig.editor();
    assert_eq!((now.pps, now.scroll_t, now.top), (e.pps, e.scroll_t, e.top), "the view stays");
    // Going over is no step: one undo takes the note away, and the Editor stays.
    assert_eq!(rig.undo_title().as_deref(), Some("Add a note"));
    rig.key(Key::Z, CMD);
    assert_eq!(rig.notes_of(other).len(), 1);
    assert_eq!(rig.app.editor_item(), Some(other));
    // Beyond every item there is nothing to draw in.
    let beyond = Pos2::new(now.notes.right() - 6.0, rig.in_editor(0.0, 70).y);
    assert!(now.time_at(beyond.x) > 4.0 * BAR);
    rig.wait(1.0);
    rig.click(beyond, ALT);
    assert_eq!((rig.notes_of(id).len(), rig.notes_of(other).len()), (0, 1));
    assert!(rig.app.message().contains("inside an item"), "{}", rig.app.message());
}

#[test]
fn the_drum_grid_shows_the_next_item_s_hits_as_ghosts_and_paints_in_its_span() {
    let (mut rig, id) = seven_hats("editor-ghosts-drums");
    let kicks = (0..4).map(|n| Note::new(n * PPQ, PPQ / 4, 36, 110)).chain([Note::new(PPQ, PPQ / 4, 38, 90)]).collect();
    let other = neighbour(&mut rig, Clip::new(kicks, vec![]), BAR, BAR);
    let e = rig.editor();
    assert_eq!(e.ghosts.len(), 5);
    assert!(e.ghosts.iter().all(|(item, r, _)| *item == other && r.center().x >= e.x_of(BAR) - 0.5));
    rig.look_at("ghosts", e.zone);
    rig.key(Key::A, CMD);
    assert_eq!(rig.selected_notes(id).len(), 7);
    // ⌥ on a ghost hit goes over and clears it.
    rig.click(e.ghosts[0].1.center(), ALT);
    assert_eq!(rig.app.editor_item(), Some(other));
    assert_eq!((rig.notes_of(id).len(), rig.notes_of(other).len()), (7, 4));
    // ⌥ on the first item's ground, a hi-hat line with none, goes back and paints one.
    rig.wait(1.0);
    let row = rig.editor().row(42).unwrap().lane.center().y;
    rig.click(Pos2::new(rig.editor().x_of(7.0 * BAR / 8.0), row), ALT);
    assert_eq!(rig.app.editor_item(), Some(id));
    assert_eq!((rig.notes_of(id).len(), rig.notes_of(other).len()), (8, 4), "{}", rig.app.message());
}

#[test]
fn takes_of_a_track_are_not_each_other_s_ghosts() {
    let mut rig = Rig::with_tracks("editor-ghosts-takes", &["keys", "kick"]);
    crate::window::midi_takes::midi_takes(&mut rig, 0);
    // A piece of a take: the other takes hold notes over the same seconds.
    let take = rig.tracks()[0].lanes[1].items[1].id;
    rig.app.session_mut().view_mut().selection.items = [take].into();
    rig.frame(vec![], NONE);
    rig.key(Key::Num2, CMD);
    rig.frame(vec![], NONE);
    assert_eq!(rig.app.editor_item(), Some(take));
    assert!(!rig.editor().notes_at.is_empty());
    let same_lane: Vec<ItemId> = rig.tracks()[0].lanes[1].items.iter().map(|i| i.id).collect();
    let ghosts = rig.editor().ghosts;
    assert!(ghosts.iter().all(|(id, ..)| same_lane.contains(id)), "only items on the same lane are ghosts");
}

/// A bar-long item in the drum grid with hi-hats on its first seven eighths, the row
/// selected by its name.
fn seven_hats(test: &str) -> (Rig, ItemId) {
    let hats = (0..7).map(|n| Note::new(n * PPQ / 2, PPQ / 2, 42, 100)).collect();
    let (mut rig, id) = keys_on(Rig::with_tracks(test, &["audio"]), Clip::new(hats, vec![]), BAR);
    rig.click(rig.editor().grid.unwrap().center(), NONE);
    let name = rig.editor().row(42).unwrap().key.center();
    rig.click(name, NONE);
    (rig, id)
}

#[test]
fn command_d_is_the_notes_however_hits_were_selected_until_a_press_outside_the_editor() {
    let (mut rig, id) = seven_hats("editor-duplicate-focus");
    // A rubber band over three hits of the drum grid.
    let lane = rig.editor().row(42).unwrap().lane;
    let (from, to) =
        (Pos2::new(rig.editor().x_of(0.1), lane.top() - 3.0), Pos2::new(rig.editor().x_of(0.9), lane.bottom() + 3.0));
    rig.drag(from, to, NONE);
    assert_eq!(rig.selected_notes(id), [1, 2, 3]);
    rig.key(Key::D, CMD);
    assert_eq!((rig.notes_of(id).len(), rig.items(1).len()), (10, 1), "{}", rig.app.message());
    rig.key(Key::Z, CMD);
    // A bar taken in the velocity lane, of a hit that was not selected: the keys stay the Editor's.
    let bar = rig.editor().bar(5).unwrap().center();
    rig.click(bar, NONE);
    assert_eq!(rig.selected_notes(id), [5]);
    rig.key(Key::D, CMD);
    assert_eq!((rig.notes_of(id).len(), rig.items(1).len()), (8, 1), "{}", rig.app.message());
    rig.key(Key::Z, CMD);
    // A press in the timeline's ruler gives the keys back: the notes stay selected, and
    // ⌘D is the item's.
    rig.click(rig.on_ruler(0.5, 0.5), NONE);
    assert_eq!(rig.selected_notes(id), [5]);
    rig.key(Key::D, CMD);
    assert_eq!((rig.notes_of(id).len(), rig.items(1).len()), (7, 2), "{}", rig.app.message());
}

#[test]
fn command_d_on_hits_that_fill_the_item_lengthens_it_and_shows_the_copies() {
    let (mut rig, id) = seven_hats("editor-duplicate-grows");
    let hits = 7;
    assert_eq!(rig.selected_notes(id).len(), hits);
    rig.key(Key::D, CMD);
    assert_eq!(rig.app.message(), "");
    assert_eq!(rig.notes_of(id).len(), 2 * hits);
    assert_eq!(rig.items(1)[0].len, 2.0 * BAR, "the item holds the copies, to the end of their bar");
    let e = rig.editor();
    let seen = rig.selected_notes(id).iter().filter(|n| e.note(**n).is_some_and(|r| e.notes.contains_rect(r))).count();
    assert_eq!(seen, hits, "every copy is drawn, in sight");
    assert_eq!(rig.undo_title().as_deref(), Some("Duplicate notes"));
    rig.key(Key::Z, CMD);
    assert_eq!((rig.notes_of(id).len(), rig.items(1)[0].len), (hits, BAR), "one step takes both back");
    // The Edit menu's line does the same.
    rig.key(Key::A, CMD);
    rig.app.run_menu("note.duplicate");
    rig.frame(vec![], NONE);
    assert_eq!((rig.notes_of(id).len(), rig.items(1)[0].len), (2 * hits, 2.0 * BAR));
}

#[test]
fn a_note_is_heard_when_it_is_clicked_and_at_each_pitch_a_drag_or_an_arrow_takes_it_to() {
    let (mut rig, id) = keys("editor-hear", chords());
    rig.click(rig.on_note(0), NONE);
    assert_eq!(rig.app.sounded(), [60], "the note clicked");
    // A drag sounds each pitch it comes to, once; along the time it is silent.
    let from = rig.in_editor(0.25, 60);
    rig.press(from, NONE);
    rig.move_to(rig.in_editor(0.75, 60), NONE);
    rig.move_to(rig.in_editor(0.75, 61), NONE);
    rig.move_to(rig.in_editor(0.80, 61), NONE);
    rig.move_to(rig.in_editor(0.80, 62), NONE);
    rig.release(rig.in_editor(0.80, 62), NONE);
    assert_eq!(rig.app.sounded(), [60, 60, 61, 62]);
    // The arrows too, and not a nudge along the time.
    rig.key(Key::ArrowUp, NONE);
    rig.key(Key::ArrowDown, SHIFT);
    rig.key(Key::ArrowRight, NONE);
    assert_eq!(rig.app.sounded()[4..], [63, 51]);
    assert!(rig.notes_of(id).iter().any(|n| n.2 == 51), "{:?}", rig.notes_of(id));
    // A note drawn is heard, and a key of the keyboard pressed.
    rig.click(rig.in_editor(3.0 * BAR + 0.01, 72), ALT);
    assert_eq!(rig.app.sounded().last(), Some(&72));
    let key = rig.editor().row(65).unwrap().key.center();
    rig.click(key, NONE);
    assert_eq!(rig.app.sounded().last(), Some(&65));
}

#[test]
fn option_on_empty_space_draws_a_note_and_copies_on_a_note() {
    let (mut rig, id) = keys("editor-option-draw", chords());
    rig.click(rig.in_editor(3.0 * BAR + 0.01, 72), ALT);
    assert_eq!(rig.notes_of(id).len(), 13);
    assert!(rig.notes_of(id).iter().any(|n| n.0 == 12 * PPQ && n.2 == 72), "{:?}", rig.notes_of(id));
    assert_eq!(rig.undo_title().as_deref(), Some("Add a note"));
    // A drag sets its length.
    rig.drag(rig.in_editor(2.0 + 0.01, 70), rig.in_editor(4.0, 70), ALT);
    assert!(rig.notes_of(id).contains(&(4 * PPQ, 4 * PPQ, 70, 100)), "{:?}", rig.notes_of(id));
    // On a note ⌥ copies it, as before.
    rig.click(rig.on_note(0), NONE);
    rig.drag(rig.in_editor(0.25, 60), rig.in_editor(0.25 + 3.0 * BAR, 69), ALT);
    assert_eq!(rig.undo_title().as_deref(), Some("Duplicate notes"));
    // Without ⌥ a click on empty space draws nothing.
    let before = rig.notes_of(id).len();
    rig.click(rig.in_editor(3.0 * BAR + 0.01, 66), NONE);
    assert_eq!(rig.notes_of(id).len(), before);
}

#[test]
fn option_click_on_a_note_deletes_it_and_an_option_drag_from_it_still_copies() {
    let (mut rig, id) = keys("editor-option-erase", chords());
    rig.click(rig.on_note(2), ALT);
    assert_eq!(rig.notes_of(id).len(), 11);
    assert!(!rig.notes_of(id).iter().any(|n| n.0 == 0 && n.2 == 67), "{:?}", rig.notes_of(id));
    assert_eq!(rig.undo_title().as_deref(), Some("Delete notes"));
    rig.drag(rig.in_editor(0.25, 60), rig.in_editor(0.25 + 3.0 * BAR, 69), ALT);
    assert_eq!(rig.undo_title().as_deref(), Some("Duplicate notes"));
    assert_eq!(rig.notes_of(id).len(), 12);
}

#[test]
fn with_option_held_the_badge_says_a_note_is_erased_and_empty_space_drawn_on() {
    let (mut rig, _) = keys("editor-option-badge", chords());
    rig.move_to(rig.on_note(2), ALT);
    assert_eq!(rig.app.pencil(), Some(moody_ui::Pencil::Erase));
    let at = rig.on_note(2);
    rig.look_at("erase", egui::Rect::from_center_size(at + vec2(12.0, 12.0), vec2(80.0, 60.0)));
    rig.move_to(rig.in_editor(3.0 * BAR + 0.01, 72), ALT);
    assert_eq!(rig.app.pencil(), Some(moody_ui::Pencil::Draw));
    rig.move_to(rig.in_editor(3.0 * BAR + 0.01, 72), NONE);
    assert_eq!(rig.app.pencil(), None);
}

#[test]
fn option_click_on_a_hit_clears_it() {
    let clip = Clip::new(vec![Note::new(0, PPQ / 4, 36, 100), Note::new(4 * PPQ, PPQ / 4, 42, 100)], vec![]);
    let (mut rig, id) = keys("editor-option-clear", clip);
    rig.click(rig.editor().grid.unwrap().center(), NONE);
    rig.click(rig.on_note(1), ALT);
    assert_eq!(rig.notes_of(id), [(0, PPQ / 4, 36, 100)]);
}

#[test]
fn option_paints_a_hit_in_the_drum_grid() {
    let clip = Clip::new(vec![Note::new(0, PPQ / 4, 36, 100)], vec![]);
    let (mut rig, id) = keys("editor-option-paint", clip);
    rig.click(rig.editor().grid.unwrap().center(), NONE);
    rig.click(rig.in_editor(2.0 + 0.01, 42), ALT);
    assert!(rig.notes_of(id).iter().any(|n| n.0 == 4 * PPQ && n.2 == 42), "{:?}", rig.notes_of(id));
    assert_eq!(rig.app.sounded().last(), Some(&42), "and it is heard");
    assert_eq!(rig.undo_title().as_deref(), Some("Add notes"));
}

#[test]
fn option_arrows_step_through_the_notes_and_cmd_arrows_nudge_them_finely() {
    let (mut rig, id) = keys("editor-step", chords());
    let notes = rig.notes_of(id);
    let before = rig.undo_title();
    let mut order: Vec<usize> = (0..notes.len()).collect();
    order.sort_by_key(|n| (notes[*n].0, notes[*n].2));
    // With none selected ⌥→ takes the first, and each is heard as it is reached.
    rig.key(Key::ArrowRight, ALT);
    assert_eq!(rig.selected_notes(id), [order[0]]);
    assert_eq!(rig.app.sounded().last().copied(), Some(notes[order[0]].2));
    rig.key(Key::ArrowRight, ALT);
    rig.key(Key::ArrowRight, ALT);
    assert_eq!(rig.selected_notes(id), [order[2]]);
    rig.key(Key::ArrowLeft, ALT);
    assert_eq!(rig.selected_notes(id), [order[1]]);
    assert_eq!(rig.app.sounded().last().copied(), Some(notes[order[1]].2));
    assert_eq!(rig.undo_title(), before, "selecting is not an edit");
    // At the first it stays.
    rig.key(Key::ArrowLeft, ALT);
    rig.key(Key::ArrowLeft, ALT);
    assert_eq!(rig.selected_notes(id), [order[0]]);
    // ⌘→ is a 128th note later, off the grid.
    let at = notes[order[0]].0;
    rig.key(Key::ArrowRight, CMD);
    assert_eq!(rig.notes_of(id)[rig.selected_notes(id)[0]].0, at + PPQ / 32);
    rig.key(Key::ArrowLeft, CMD);
    assert_eq!(rig.notes_of(id)[rig.selected_notes(id)[0]].0, at);
}

#[test]
fn escape_takes_a_drag_of_notes_back_and_lets_go_of_a_band_and_of_the_playhead() {
    let (mut rig, id) = keys("editor-escape", chords());
    let (notes, step) = (rig.notes_of(id), rig.undo_title());
    // Notes dragged: back where they were, and nothing more on letting go.
    let (from, to) = (rig.in_editor(0.25, 60), rig.in_editor(1.27, 62));
    rig.press(from, NONE);
    rig.move_to(from + (to - from) * 0.5, NONE);
    rig.move_to(to, NONE);
    rig.key(Key::Escape, NONE);
    rig.move_to(to + vec2(20.0, 0.0), NONE);
    rig.release(to + vec2(20.0, 0.0), NONE);
    assert_eq!(rig.notes_of(id), notes, "the notes are back");
    assert_eq!(rig.undo_title(), step, "and nothing was done");
    assert_eq!(rig.selected_notes(id), [0], "what the press selected stays selected");
    // A copy made with ⌥ goes away again.
    let (first, later) = (rig.on_note(0), rig.in_editor(1.27, 60));
    rig.press(first, ALT);
    rig.move_to(first + (later - first) * 0.5, ALT);
    rig.move_to(later, ALT);
    rig.key(Key::Escape, NONE);
    rig.release(later, ALT);
    assert_eq!(rig.notes_of(id), notes);
    // A rubber band: let go of, with what it took so far, and letting go places no playhead.
    let (from, to) = (rig.in_editor(BAR + 0.1, 66), rig.in_editor(2.0 * BAR - 0.1, 59));
    let (cursor, further) = (rig.cursor(), rig.in_editor(3.0 * BAR - 0.1, 52));
    rig.press(from, NONE);
    rig.move_to(to, NONE);
    rig.key(Key::Escape, NONE);
    rig.move_to(further, NONE);
    rig.release(further, NONE);
    assert_eq!(rig.selected_notes(id), [4, 5], "the band took no more");
    assert_eq!(rig.cursor(), cursor);
    // ⇧ adds to them, and ⌘ on empty space places the playhead off the grid.
    rig.drag(rig.in_editor(0.1, 70), rig.in_editor(BAR - 0.1, 66), SHIFT);
    assert_eq!(rig.selected_notes(id), [2, 4, 5], "the G of the first bar as well");
    rig.click(rig.in_editor(1.03, 70), CMD);
    assert!((rig.cursor() - 1.03).abs() < 0.01 && rig.selected_notes(id).is_empty(), "{}", rig.cursor());
    // The playhead in the ruler: exactly at a ⌘ press, dragged on the grid, and it stays
    // where it got to when Escape lets go of it.
    rig.press(in_ruler(&rig, 2.03), CMD);
    assert!((rig.cursor() - 2.03).abs() < 0.01, "{}", rig.cursor());
    rig.move_to(in_ruler(&rig, 3.01), NONE);
    assert!((rig.cursor() - 3.0).abs() < 1e-6, "{}", rig.cursor());
    rig.key(Key::Escape, NONE);
    let later = in_ruler(&rig, 5.0);
    rig.move_to(later, NONE);
    rig.release(later, NONE);
    assert!((rig.cursor() - 3.0).abs() < 1e-6, "{}", rig.cursor());
}

#[test]
fn the_head_s_quantize_button_works_at_the_strength_chosen_and_keys_add_rows_with_shift() {
    let mut clip = chords();
    clip.notes[0].at += PPQ / 16;
    clip.sort();
    let (mut rig, id) = keys("editor-head", clip);
    let late = rig.notes_of(id).iter().position(|n| n.0 == PPQ / 16).unwrap();
    rig.click(rig.on_note(late), NONE);
    let e = rig.editor();
    let half = e.strengths.iter().find(|(s, _)| *s == 50).expect("a button for 50%").1.center();
    rig.click(half, NONE);
    assert_eq!(rig.notes_of(id)[late].0, PPQ / 16, "choosing a strength changes no note");
    rig.click(e.quantize.unwrap().center(), NONE);
    assert_eq!(rig.notes_of(id)[rig.selected_notes(id)[0]].0, PPQ / 32, "half of the way to the grid");
    assert_eq!(rig.undo_title().as_deref(), Some("Quantize notes"));
    // A key selects its row; ⇧ and ⌘ on another add that row.
    let row = |rig: &Rig, pitch: u8| rig.editor().row(pitch).unwrap().key.center();
    let pitches = |rig: &Rig| rig.selected_notes(id).iter().map(|n| rig.notes_of(id)[*n].2).collect::<Vec<_>>();
    rig.click(row(&rig, 64), NONE);
    assert_eq!(pitches(&rig), [64, 64]);
    rig.click(row(&rig, 67), SHIFT);
    rig.click(row(&rig, 53), CMD);
    let mut all = pitches(&rig);
    all.sort();
    assert_eq!(all, [53, 64, 64, 67]);
}

#[test]
fn the_invert_settings_turn_the_editor_s_cmd_wheel_round_but_never_a_pinch() {
    let settings = "invert_zoom_vertical = \"on\"\ninvert_zoom_horizontal = \"on\"\n";
    let rig = Rig::open_with_files("editor-invert-zoom", vec![wav("editor-invert-zoom-audio.wav")], None, Some(settings));
    let (mut rig, _) = keys_on(rig, chords(), 4.0 * BAR);
    let e = rig.editor();
    let at = e.notes.center();
    wheel(&mut rig, at, vec2(0.0, 60.0), CMD | ALT);
    let taller = rig.editor();
    assert!(taller.row_h > e.row_h && taller.pps == e.pps, "up makes the rows taller: {} to {}", e.row_h, taller.row_h);
    wheel(&mut rig, at, vec2(0.0, 60.0), CMD);
    let zoomed = rig.editor();
    assert!(zoomed.pps > taller.pps, "up zooms time in: {} to {}", taller.pps, zoomed.pps);
    rig.frame(vec![egui::Event::PointerMoved(at), egui::Event::Zoom(1.25)], NONE);
    assert!((rig.editor().pps - zoomed.pps * 1.25).abs() < 1e-6, "a pinch goes as the fingers do");
}

#[test]
fn shift_turns_the_wheel_sideways_and_option_zooms_the_rows_with_the_wheel_and_the_pinch() {
    let (mut rig, _) = keys("editor-wheel-keys", chords());
    let e = rig.editor();
    let at = e.notes.center();
    wheel(&mut rig, at, vec2(0.0, -40.0), SHIFT);
    let now = rig.editor();
    assert!((now.scroll_t - (e.scroll_t + 40.0 / e.pps)).abs() < 1e-6 && now.top == e.top, "time, not rows: {}", now.scroll_t);
    wheel(&mut rig, at, vec2(0.0, -60.0), CMD | ALT);
    let zoomed = rig.editor();
    assert!(zoomed.row_h > now.row_h && zoomed.pps == now.pps, "the rows, not time: {}", zoomed.row_h);
    // A pinch zooms time, with ⌥ the rows.
    rig.frame(vec![egui::Event::PointerMoved(at), egui::Event::Zoom(1.25)], NONE);
    let pinched = rig.editor();
    assert!((pinched.pps - zoomed.pps * 1.25).abs() < 1e-6 && pinched.row_h == zoomed.row_h, "{}", pinched.pps);
    rig.frame(vec![egui::Event::PointerMoved(at), egui::Event::Zoom(0.8)], ALT);
    assert!(rig.editor().row_h < pinched.row_h && rig.editor().pps == pinched.pps);
}

#[test]
fn shift_click_on_a_selected_note_keeps_the_others_and_the_piano_roll_button_does_nothing_on_the_piano_roll() {
    let (mut rig, id) = keys("editor-shift-selected", chords());
    rig.click(rig.on_note(0), NONE);
    rig.click(rig.on_note(4), SHIFT);
    rig.wait(1.0);
    rig.click(rig.on_note(0), SHIFT);
    assert_eq!(rig.selected_notes(id), [0, 4], "⇧ adds and never takes out");
    let undo = rig.undo_title();
    rig.click(rig.editor().piano.unwrap().center(), NONE);
    assert_eq!(rig.undo_title(), undo, "the piano roll is what is shown");
    assert!(!rig.editor().drums);
}

/// The Grid button's text, as drawn in the head.
fn grid_says(rig: &Rig) -> String {
    let r = rig.editor().grid_choice.expect("the Grid button fits");
    rig.texts_in(r).join(" ")
}

/// Opens the Grid button's menu and chooses `title` in it.
fn choose_grid(rig: &mut Rig, title: &str) {
    rig.click(rig.editor().grid_choice.unwrap().center(), NONE);
    rig.choose(title);
}

#[test]
fn a_grid_chosen_by_hand_holds_at_any_zoom_and_quintuplets_put_notes_on_fifths_of_a_beat() {
    let (mut rig, id) = keys("editor-grid", Clip::default());
    assert!(grid_says(&rig).starts_with("Grid: auto, 1/"), "it follows the zoom until chosen: {}", grid_says(&rig));
    rig.click(rig.editor().grid_choice.unwrap().center(), NONE);
    let ids = rig.menu_ids();
    assert_eq!(ids.len(), 14, "Follows the zoom, seven values, five divisions and Other tuplet: {ids:?}");
    rig.choose("1/8");
    assert_eq!((rig.app.editor_grid(), grid_says(&rig).as_str()), (0.5, "Grid: 1/8"));
    // Drawn on it.
    rig.click(rig.in_editor(1.0 + 0.01, 65), ALT);
    assert_eq!(rig.notes_of(id), [(2 * PPQ, PPQ / 2, 65, 100)], "an eighth long, from the eighth it was drawn in");
    // 1/16 quintuplets: five steps to a beat, each 192 ticks.
    choose_grid(&mut rig, "1/16");
    choose_grid(&mut rig, "Quintuplets");
    assert_eq!(grid_says(&rig), "Grid: 1/16 quintuplets");
    assert!((rig.app.editor_grid() - 0.2).abs() < 1e-12);
    assert_eq!(rig.app.message(), "Grid: 1/16 quintuplets");
    rig.key(Key::Z, CMD);
    rig.click(rig.in_editor(2.0 + 0.16, 60), ALT);
    assert_eq!(rig.notes_of(id), [(4 * PPQ + 192, 192, 60, 100)], "on the second fifth of beat 5, a fifth long");
    // Moved, it lands on a fifth of a beat.
    let note = rig.on_note(0);
    rig.drag(note, note + vec2(rig.editor().x_of(0.33) - rig.editor().x_of(0.0), 0.0), NONE);
    assert_eq!(rig.notes_of(id)[0].0, 4 * PPQ + 4 * 192, "0.66 of a beat later is nearest three fifths later");
    // Nudged by a step.
    rig.key(Key::ArrowRight, NONE);
    assert_eq!(rig.notes_of(id)[0].0, 5 * PPQ, "a fifth later is the next beat");
    // Zooming leaves a chosen grid as it is.
    let middle = rig.editor().notes.center();
    wheel(&mut rig, middle, vec2(0.0, -200.0), CMD);
    assert!((rig.app.editor_grid() - 0.2).abs() < 1e-12);
}

#[test]
fn quantize_pulls_to_a_tuplet_grid_and_any_tuplet_is_typed_in_the_palette() {
    let (mut rig, id) = keys("editor-grid-tuplets", Clip::new(vec![Note::new(100, 240, 60, 100)], Vec::new()));
    rig.palette("Editor grid", &["1/16"]);
    rig.palette("Editor grid: straight, dotted or a tuplet", &["Quintuplets"]);
    assert_eq!(grid_says(&rig), "Grid: 1/16 quintuplets", "both lines of the palette");
    rig.click(rig.on_note(0), NONE);
    rig.key(Key::Q, NONE);
    assert_eq!(rig.notes_of(id)[0].0, 192, "100 ticks is nearer the first fifth of the beat than the start");
    // Other tuplet… asks in the palette: 7 in the time of 8 sixteenths.
    choose_grid(&mut rig, "Other tuplet…");
    rig.text("7:8");
    rig.key(Key::Enter, NONE);
    assert_eq!(grid_says(&rig), "Grid: 1/16 · 7:8");
    assert!((rig.app.editor_grid() - 0.25 * 8.0 / 7.0).abs() < 1e-12);
    // What is not a tuplet is said, and the grid stays.
    rig.palette("Editor grid: other tuplet…", &["4"]);
    assert_eq!(rig.app.message(), "4 alone is no tuplet: type n:m, such as 4:3");
    assert_eq!(grid_says(&rig), "Grid: 1/16 · 7:8");
    // Back to following the zoom, the division kept.
    choose_grid(&mut rig, "Follows the zoom");
    assert!(grid_says(&rig).starts_with("Grid: auto, 1/") && grid_says(&rig).ends_with("· 7:8"), "{}", grid_says(&rig));
    choose_grid(&mut rig, "Straight");
    assert!(!grid_says(&rig).contains('·'));
}

#[test]
fn a_right_click_on_a_note_selects_it_and_opens_the_notes_menu() {
    let (mut rig, id) = keys("editor-note-menu", chords());
    rig.click(rig.on_note(0), NONE);
    rig.click(rig.on_note(1), SHIFT);
    // On one of the selected: the selection stays.
    rig.right_click(rig.on_note(1), NONE);
    assert_eq!(rig.selected_notes(id), [0, 1]);
    let ids = rig.menu_ids();
    for line in ["note.cut", "note.transpose", "note.set_channel", "note.set_velocity", "note.delete"] {
        assert!(ids.contains(&line), "{line}: {ids:?}");
    }
    rig.look_at("menu", rig.app.context_menu_rect().unwrap().expand(6.0));
    rig.choose("Delete notes");
    assert_eq!(rig.app.session().project().item(id).unwrap().item.midi().unwrap().clip.notes.len(), 10);
    // On one not selected: that one alone.
    rig.right_click(rig.on_note(4), NONE);
    assert_eq!(rig.selected_notes(id).len(), 1);
    rig.key(Key::Escape, NONE);
    // On empty space: paste, select all and add, and the selection stays.
    rig.right_click(rig.in_editor(3.0 * BAR + 0.2, 70), NONE);
    assert_eq!(rig.menu_ids(), ["note.paste", "editor.select_all", "note.add"]);
    assert_eq!(rig.selected_notes(id).len(), 1);
}

/// Strikes `pitches` on the simulated keyboard together, at `vel`, and lets them go.
fn strike(rig: &mut Rig, pitches: &[u8], vel: u8) {
    for (n, pitch) in pitches.iter().enumerate() {
        assert!(rig.app.simulate_midi(moody_engine::SIM_INPUT, 0.01 * n as f64, [0x90, *pitch, vel]), "the port is open");
        assert!(rig.app.simulate_midi(moody_engine::SIM_INPUT, 0.2, [0x80, *pitch, 0]));
    }
    rig.wait(0.1);
    rig.wait(0.1);
}

#[test]
fn step_input_writes_what_is_played_a_grid_step_each_with_rests_a_chord_taken_back_and_a_tie() {
    let rig = Rig::simulated("editor-step", vec![wav("editor-step.wav")]);
    let (mut rig, id) = keys_on(rig, Clip::default(), BAR);
    choose_grid(&mut rig, "1/8");
    let button = rig.editor().step.expect("the Step button");
    assert_eq!(rig.texts_in(button), ["Step"]);
    rig.click(button.center(), NONE);
    assert!(rig.app.stepping());
    let eighth = PPQ / 2;
    strike(&mut rig, &[60], 100);
    strike(&mut rig, &[62], 80);
    assert_eq!(rig.notes_of(id), [(0, eighth, 60, 100), (eighth, eighth, 62, 80)], "an eighth each, as played");
    assert!((rig.app.session().view().cursor - 0.5).abs() < 1e-9, "the playhead a step on");
    // A chord is one step, one undo step.
    strike(&mut rig, &[64, 67, 71], 90);
    assert_eq!(rig.notes_of(id).len(), 5);
    assert!(rig.notes_of(id)[2..].iter().all(|n| n.0 == 2 * eighth && n.1 == eighth), "{:?}", rig.notes_of(id));
    assert_eq!(rig.undo_title().as_deref(), Some("Write a step"));
    // → leaves a rest; ⌫ takes the chord back and the playhead goes back to it.
    rig.key(Key::ArrowRight, NONE);
    assert!((rig.app.session().view().cursor - 1.0).abs() < 1e-9);
    rig.key(Key::Backspace, NONE);
    assert_eq!(rig.notes_of(id).len(), 2, "the chord is gone");
    assert!((rig.app.session().view().cursor - 0.5).abs() < 1e-9);
    // ⇥ ties the last step on by a step.
    strike(&mut rig, &[65], 70);
    rig.key(Key::Tab, NONE);
    assert_eq!(rig.notes_of(id)[2], (2 * eighth, 2 * eighth, 65, 70), "a quarter now");
    assert!((rig.app.session().view().cursor - 1.0).abs() < 1e-9);
    rig.key(Key::Z, CMD);
    assert_eq!(rig.notes_of(id)[2].1, eighth, "the tie was its own undo step");
    // Past the item's end the item grows to hold it.
    rig.app.session_mut().view_mut().cursor = 2.0;
    rig.frame(vec![], NONE);
    rig.key(Key::ArrowRight, NONE);
    rig.key(Key::ArrowLeft, NONE);
    strike(&mut rig, &[72], 100);
    let item = rig.items(1).into_iter().find(|i| i.id == id).unwrap();
    assert!((item.len - 2.25).abs() < 1e-9, "grown to the step's end: {}", item.len);
    rig.look_at("step", rig.editor().zone);
    // Escape ends it.
    rig.key(Key::Escape, NONE);
    assert!(!rig.app.stepping());
}

#[test]
fn with_reaper_s_modifiers_cmd_copies_notes_and_alt_moves_them() {
    let (mut rig, id) = keys("editor-reaper-mods", chords());
    rig.app.run_menu_with("setting.modifiers", json!({ "value": "reaper" }));
    rig.key(Key::Enter, NONE);
    rig.click(rig.on_note(0), NONE);
    rig.drag(rig.in_editor(0.25, 60), rig.in_editor(0.25 + 3.0 * BAR, 72), CMD);
    assert_eq!(rig.notes_of(id).len(), 13);
    assert!(rig.notes_of(id).contains(&(12 * PPQ, 4 * PPQ, 72, 110)));
    assert_eq!(rig.undo_title().as_deref(), Some("Duplicate notes"));
    rig.key(Key::Z, CMD);
    // REAPER's ⌥ edits velocity there, which a drag of Moody's does not: it moves.
    rig.drag(rig.in_editor(0.25, 60), rig.in_editor(0.25, 62), ALT);
    assert_eq!(rig.notes_of(id).len(), 12);
    assert_eq!(rig.undo_title().as_deref(), Some("Move notes"));
}

#[test]
fn reaper_s_editor_keys_insert_a_note_invert_go_to_the_ends_zoom_the_rows_and_step_to_the_next_item() {
    let (mut rig, id) = keys("editor-reaper-keys", chords());
    // A second MIDI item after the first, on the same track.
    let lane = rig.tracks()[1].lanes[0].id;
    let next = Item::new_midi(chords(), 4.0 * BAR, 2.0 * BAR);
    let next_id = next.id;
    rig.app.session_mut().edit("Add", |t| t.apply(Op::InsertItem { lane, item: next })).unwrap();
    rig.click(rig.on_note(0), NONE);
    rig.key(Key::I, Modifiers { shift: true, ..CMD });
    assert_eq!(rig.selected_notes(id).len(), 11, "every note but the one clicked");
    assert!(!rig.selected_notes(id).contains(&0));
    rig.key(Key::End, NONE);
    assert_eq!(rig.cursor(), 4.0 * BAR, "the item's end");
    rig.key(Key::Home, NONE);
    assert_eq!(rig.cursor(), 0.0);
    // A note at the playhead, at the pitch sounded last, a step of the grid long.
    rig.app.session_mut().view_mut().cursor = 1.5 * BAR;
    rig.key(Key::I, NONE);
    let added: Vec<_> = rig.notes_of(id).into_iter().filter(|n| n.0 == 6 * PPQ).collect();
    assert_eq!(added.len(), 1, "{:?}", rig.notes_of(id));
    assert_eq!(added[0].2, *rig.app.sounded().last().unwrap_or(&60));
    assert_eq!(rig.undo_title().as_deref(), Some("Add a note"));
    let row = rig.editor().row_h;
    rig.key(Key::PageUp, NONE);
    rig.frame(vec![], NONE);
    assert!((rig.editor().row_h - row * 1.25).abs() < 0.01, "{row} then {}", rig.editor().row_h);
    rig.key(Key::PageDown, NONE);
    rig.frame(vec![], NONE);
    assert!((rig.editor().row_h - row).abs() < 0.01);
    // ⌥N edits the next item on the track, ⌥⇧N the one before.
    rig.key(Key::N, ALT);
    rig.frame(vec![], NONE);
    assert_eq!(rig.app.editor_item(), Some(next_id));
    rig.key(Key::N, ALT);
    assert_eq!(rig.app.message(), "there is no MIDI item after this one on its track");
    rig.key(Key::N, Modifiers { shift: true, ..ALT });
    rig.frame(vec![], NONE);
    assert_eq!(rig.app.editor_item(), Some(id));
}
