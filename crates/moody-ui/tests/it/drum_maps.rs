//! The drum map changed in the drum grid (the design page's `drum-maps`): a drum's name is
//! dragged, renamed in place and has a menu; the map's name is a menu of the maps. Every
//! change is written to the map's file and undone as a step of the history.

use crate::rig::*;
use eframe::egui::{Key, vec2};
use moody_model::*;
use serde_json::json;

/// A drum track whose MIDI item has a kick (36) and a snare (38) hit, selected, with the
/// Editor open on it as a drum grid on General MIDI.
fn drums(test: &str) -> (Rig, ItemId) {
    // The maps of an earlier run of the test are not this one's.
    let _ = std::fs::remove_dir_all(Rig::home(test).join("drum-maps"));
    let mut rig = Rig::with_tracks(test, &["audio"]);
    rig.app.session_mut().run("track.add_instrument", json!({ "kind": "", "name": "Drums" })).unwrap();
    let lane = rig.tracks()[1].lanes[0].id;
    let clip = Clip::new(vec![Note::new(0, PPQ / 4, 36, 110), Note::new(PPQ, PPQ / 4, 38, 100)], vec![]);
    let item = Item::new_midi(clip, 0.0, 2.0);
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

fn map_file(test: &str, name: &str) -> std::path::PathBuf {
    Rig::home(test).join("drum-maps").join(name)
}

/// The rows of a map's file, as (pitch, name), top to bottom.
fn rows_in(path: &std::path::Path) -> Vec<(i64, String)> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let doc: toml_edit::DocumentMut = text.parse().unwrap();
    doc["note"]
        .as_array_of_tables()
        .unwrap()
        .iter()
        .map(|n| (n["pitch"].as_integer().unwrap(), n["name"].as_str().unwrap().to_string()))
        .collect()
}

fn names(rig: &Rig) -> Vec<String> {
    rig.editor().rows.iter().map(|r| r.name.clone()).collect()
}

#[test]
fn dragging_a_drum_s_name_moves_its_row_in_a_copy_of_general_midi_and_undo_takes_it_back() {
    let test = "drum-maps-drag";
    let (mut rig, id) = drums(test);
    assert_eq!(names(&rig)[..3], ["Kick", "Kick 2", "Snare"]);
    let notes = rig.notes_of(id);
    let kick = rig.editor().row(36).unwrap().key;
    let to = kick.center() + vec2(0.0, 2.0 * kick.height());
    rig.press(kick.center(), NONE);
    rig.move_to(kick.center() + vec2(0.0, kick.height()), NONE);
    rig.move_to(to, NONE);
    rig.look_at("dragging", rig.editor().zone);
    rig.release(to, NONE);
    let file = map_file(test, "general-midi-copy.toml");
    assert_eq!(rows_in(&file)[..3], [(35, "Kick 2".into()), (38, "Snare".into()), (36, "Kick".into())]);
    assert_eq!(rig.tracks()[1].props.drum_map.as_deref(), Some("General MIDI copy"), "the track is on the copy");
    assert_eq!(names(&rig)[..3], ["Kick 2", "Snare", "Kick"]);
    assert_eq!(rig.notes_of(id), notes, "no note changed: the hits move with their row");
    rig.look_at("moved", rig.editor().zone);

    // Two steps: the track put on the copy, and the copy made.
    rig.key(Key::Z, CMD);
    assert_eq!(rig.tracks()[1].props.drum_map.as_deref(), Some("General MIDI"));
    assert_eq!(rig.app.session().undo_title(), Some("Move row in “General MIDI copy”"));
    rig.key(Key::Z, CMD);
    assert!(!file.exists(), "undone, the copy's file is gone");
    assert_eq!(rig.app.drum_maps(), ["General MIDI"]);
    rig.key(Key::Z, CMD | SHIFT);
    assert_eq!(rows_in(&file)[2], (36, "Kick".into()), "redone, it is written again");
}

#[test]
fn a_double_click_renames_a_row_in_place_and_tab_goes_on_to_the_next() {
    let test = "drum-maps-rename";
    let (mut rig, _) = drums(test);
    rig.write_config(test, "drum-maps/kit.toml", "# my kit\nname = \"Studio kit\"\n[[note]]\npitch = 36\nname = \"Kick\"\n[[note]]\npitch = 38 # rimshots too\nname = \"Snare\"\n");
    let track = rig.tracks()[1].id.to_string();
    rig.app.session_mut().run("track.set_drum_map", json!({ "track": track, "map": "Studio kit" })).unwrap();
    rig.frame(vec![], NONE);
    let kick = rig.editor().row(36).unwrap().key.center();
    rig.double_click(kick);
    rig.key(Key::A, CMD);
    rig.text("Big kick");
    rig.look_at("typing", rig.editor().keys.with_max_x(rig.editor().keys.right() + 120.0));
    rig.frame(
        vec![eframe::egui::Event::Key { key: Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: NONE }],
        NONE,
    );
    rig.key(Key::A, CMD);
    rig.text("Rim");
    rig.key(Key::Enter, NONE);
    let file = map_file(test, "kit.toml");
    assert_eq!(rows_in(&file), [(36, "Big kick".into()), (38, "Rim".into())]);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.starts_with("# my kit") && text.contains("# rimshots too"), "the file's comments stay:\n{text}");
    rig.key(Key::Z, CMD);
    assert_eq!(rows_in(&file)[1], (38, "Snare".into()));
}

#[test]
fn a_drum_s_right_click_menu_changes_its_pitch_adds_and_removes_rows() {
    let test = "drum-maps-menu";
    let (mut rig, _) = drums(test);
    let snare = rig.editor().row(38).unwrap().key.center();
    rig.right_click(snare, NONE);
    let ids = rig.menu_ids();
    assert_eq!(ids, ["drum_map.rename_row", "drum_map.set_pitch", "drum_map.add_row", "drum_map.remove_row"]);
    rig.choose("Change pitch…");
    rig.text("F#6");
    rig.key(Key::Enter, NONE);
    let file = map_file(test, "general-midi-copy.toml");
    assert!(rows_in(&file).contains(&(90, "Snare".into())), "F#6 is 90");
    // The item's hit on 38 has no row now: it shows under the map's rows, by its note.
    let notes = rig.editor().notes.center();
    let wheel = eframe::egui::Event::MouseWheel {
        unit: eframe::egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -5000.0),
        modifiers: NONE,
        phase: eframe::egui::TouchPhase::Move,
        source: eframe::egui::MouseWheelSource::Wheel,
    };
    rig.frame(vec![eframe::egui::Event::PointerMoved(notes), wheel], NONE);
    assert!(names(&rig).contains(&"D2 · 38".to_string()), "{:?}", names(&rig));
    rig.look_at("no-row", rig.editor().zone);
    // A double click on it adds it to the map and types its name.
    let top = rig.editor().rows.iter().find(|r| r.pitch == 38).map(|r| r.key.center());
    let Some(at) = top else { panic!("the row of 38 is not in sight") };
    rig.double_click(at);
    rig.key(Key::A, CMD);
    rig.text("Snare 3");
    rig.key(Key::Enter, NONE);
    assert_eq!(rows_in(&file).last(), Some(&(38, "Snare 3".into())));
    // Removed: only from the map.
    rig.right_click(rig.editor().row(38).unwrap().key.center(), NONE);
    rig.choose("Remove row");
    assert!(!rows_in(&file).iter().any(|(p, _)| *p == 38));
}

#[test]
fn the_map_s_name_is_a_menu_that_makes_renames_and_deletes_maps() {
    let test = "drum-maps-name";
    let (mut rig, _) = drums(test);
    rig.click(rig.editor().map_button.expect("the map's name fits").center(), NONE);
    assert!(rig.texts_in(rig.app.context_menu_rect().unwrap()).contains(&"built in".to_string()));
    rig.choose("New map from the notes in this item…");
    rig.text("Two piece");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.tracks()[1].props.drum_map.as_deref(), Some("Two piece"));
    let file = map_file(test, "two-piece.toml");
    assert_eq!(rows_in(&file), [(36, "Kick".into()), (38, "Snare".into())], "a row for each pitch the item plays");
    rig.click(rig.editor().map_button.unwrap().center(), NONE);
    rig.choose("Rename map…");
    rig.text("Duo");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.tracks()[1].props.drum_map.as_deref(), Some("Duo"), "the track follows its map's name");
    assert!(rig.app.drum_maps().contains(&"Duo".to_string()));
    rig.click(rig.editor().map_button.unwrap().center(), NONE);
    rig.choose("Delete map");
    assert!(!file.exists());
    rig.key(Key::Z, CMD);
    assert!(file.exists(), "undone, the map is back");
    assert!(rig.app.drum_maps().contains(&"Duo".to_string()));
}
