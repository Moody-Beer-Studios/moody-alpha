//! Controller lanes, device maps and MIDI out in the window (I-4, I-5, I-6): a pedal
//! track's port, channel and map on its header's menu; a lane added by its name in the
//! map; stepped values drawn as labelled blocks; a program lane; a lane renamed; a map
//! file with a mistake; the maps after a project is opened again; the strip's output row;
//! and looks at all of it.

use crate::rig::*;
use eframe::egui::{Key, Rect};
use moody_model::*;
use serde_json::json;

const OUT: &str = moody_engine::SIM_OUTPUT;

/// A window on the simulated devices, whose MIDI ports are the simulated ones, with a
/// track that takes MIDI and has no instrument, selected.
fn pedal(test: &str) -> (Rig, usize) {
    let mut rig = Rig::simulated(test, vec![wav(&format!("{test}-one.wav"))]);
    rig.loaded();
    rig.palette("Add instrument track", &["No instrument"]);
    let row = rig.tracks().iter().position(|t| t.takes_midi()).unwrap();
    rig.on_track(row, "track.rename", json!({ "name": "Pedal" }));
    (rig, row)
}

/// The pedal on the simulated output, channel 1, named by the example pedal's map.
fn mapped(test: &str) -> (Rig, usize) {
    let (mut rig, row) = pedal(test);
    rig.on_track(row, "track.set_midi_output", json!({ "port": OUT, "channel": 1 }));
    rig.on_track(row, "track.set_device_map", json!({ "map": "example-pedal" }));
    (rig, row)
}

fn menu_texts(rig: &Rig) -> Vec<String> {
    rig.app.input_menu().into_iter().map(|r| rig.texts_in(r).join("")).collect()
}

fn click_menu(rig: &mut Rig, text: &str) {
    let rows = rig.app.input_menu();
    let at =
        rows.iter().position(|r| rig.texts_in(*r).join("") == text).unwrap_or_else(|| panic!("no {text}: {:?}", menu_texts(rig)));
    rig.click(rows[at].center(), NONE);
}

#[test]
fn the_header_menu_chooses_the_port_then_its_channel_and_the_device_map() {
    let (mut rig, row) = pedal("ctl-menu");
    rig.click(rig.head(row).input.unwrap().center(), NONE);
    assert_eq!(
        menu_texts(&rig),
        [
            "No input",
            "All MIDI",
            moody_engine::SIM_INPUT,
            "→ Instrument",
            &format!("→ {OUT} …"),
            "No device map",
            "Map: General MIDI controllers",
            "Map: Example pedal"
        ]
    );
    click_menu(&mut rig, &format!("→ {OUT} …"));
    let channels = menu_texts(&rig);
    assert_eq!(channels.len(), 16, "its channels next: {channels:?}");
    assert_eq!(channels[2], format!("{OUT} · ch 3"));
    click_menu(&mut rig, &format!("{OUT} · ch 3"));
    assert!(rig.app.input_menu().is_empty());
    assert_eq!(rig.tracks()[row].props.midi_out, Some(MidiOut { port: OUT.into(), channel: 2 }));
    assert_eq!(rig.undo_title().as_deref(), Some("Set where the tracks' MIDI goes"));
    rig.click(rig.head(row).input.unwrap().center(), NONE);
    click_menu(&mut rig, "Map: Example pedal");
    assert_eq!(rig.tracks()[row].props.device_map.as_deref(), Some("example-pedal"));
    assert_eq!(rig.tracks()[row].props.midi_out.as_ref().map(|o| o.channel), Some(2), "the channel chosen stays");
    assert_eq!(rig.undo_title().as_deref(), Some("Set the tracks' device map"));
    // No longer silent: its MIDI goes to a port.
    assert!(!rig.texts().iter().any(|(_, t)| t.contains("has no instrument")), "{:?}", rig.texts());
    // Back to its instrument.
    rig.click(rig.head(row).input.unwrap().center(), NONE);
    click_menu(&mut rig, "→ Instrument");
    assert_eq!(rig.tracks()[row].props.midi_out, None);
    rig.key(Key::Z, CMD);
    assert_eq!(rig.tracks()[row].props.midi_out.as_ref().map(|o| o.channel), Some(2));
}

#[test]
fn a_lane_is_added_by_the_name_its_map_gives_it_and_draws_its_values_as_named_blocks() {
    let (mut rig, row) = mapped("ctl-blocks");
    rig.key(Key::K, CMD);
    rig.text("Add automation lane");
    rig.key(Key::Enter, NONE);
    let choices = rig.app.palette_choices().unwrap();
    assert_eq!(&choices[..6], ["Snapshot", "Expression", "Drive", "Program", "Pitch bend", "Pressure"], "the map's first");
    assert!(
        choices.contains(&"Gain".to_string()) && choices.contains(&"CC 0".to_string()) && choices.contains(&"CC 127".to_string())
    );
    assert!(!choices.contains(&"CC 69".to_string()), "named above, not twice");
    rig.text("snapshot");
    rig.key(Key::Enter, NONE);
    let lane = rig.tracks()[row].automation.lanes[0].clone();
    assert_eq!((lane.name.as_str(), lane.target.clone()), ("CC 69 · Snapshot", AutoTarget::Cc { number: 69 }));
    assert!(lane.stepped() && lane.min == 0.0 && lane.max == 2.0, "{lane:?}");
    // ⌥ draws: Clean from the start, Crunch from 4 s, Lead from 8 s.
    rig.click(rig.on_auto(lane.id, 0.0, 0.0), ALT);
    rig.click(rig.on_auto(lane.id, 4.0, 0.5), ALT);
    rig.click(rig.on_auto(lane.id, 8.0, 1.0), ALT);
    assert_eq!(rig.auto_points(lane.id), [(0.0, 0.0), (4.0, 1.0), (8.0, 2.0)]);
    let r = rig.auto_row(lane.id);
    // Off the last point, which says its bar and value under the pointer.
    rig.move_to(rig.on_auto(lane.id, 10.0, 0.5), NONE);
    let texts = rig.texts_in(r.rect);
    assert_eq!(texts, ["Clean", "Crunch", "Lead"], "a block each, named");
    // Each name inside its own block.
    let found = |name: &str| rig.texts().into_iter().find(|(rect, t)| t == name && r.rect.contains(rect.center())).unwrap().0;
    let x = |t: f64| rig.on_auto(lane.id, t, 0.0).x;
    assert!(found("Clean").left() >= x(0.0) && found("Clean").right() <= x(4.0));
    assert!(found("Crunch").left() >= x(4.0) && found("Crunch").right() <= x(8.0));
    assert!(found("Lead").left() >= x(8.0));
    // The header says the value at the playhead by its name.
    rig.stand_at(5.0);
    assert_eq!(rig.texts_in(r.value), ["Crunch"]);
    assert_eq!(rig.texts_in(r.name), ["CC 69 · Snapshot"]);
}

#[test]
fn a_program_lane_reads_its_programs_by_number_and_name() {
    let (mut rig, row) = mapped("ctl-program");
    let lane = rig.automate(row, "program");
    for (t, v) in [(0.0, 0.0), (2.0, 12.0), (6.0, 5.0)] {
        rig.app.session_mut().run("automation.add_point", json!({ "lane": lane.to_string(), "seconds": t, "value": v })).unwrap();
    }
    rig.frame(vec![], NONE);
    let texts = rig.texts_in(rig.auto_row(lane).rect);
    assert_eq!(texts, ["0 · Clean Rig", "12 · Big Lead", "5"], "a program the map does not name by its number");
    assert_eq!(rig.texts_in(rig.auto_row(lane).name), ["Program"]);
}

#[test]
fn a_lane_is_renamed_and_named_after_its_map_again() {
    let (mut rig, row) = mapped("ctl-rename");
    let lane = rig.automate(row, "cc:69");
    rig.app.session_mut().run("automation.rename", json!({ "lane": lane.to_string(), "name": "Scenes" })).unwrap();
    rig.frame(vec![], NONE);
    assert_eq!(rig.texts_in(rig.auto_row(lane).name), ["Scenes"]);
    assert_eq!(rig.undo_title().as_deref(), Some("Rename automation lane"));
    rig.app.session_mut().run("automation.rename", json!({ "lane": lane.to_string(), "name": "" })).unwrap();
    rig.frame(vec![], NONE);
    assert_eq!(rig.texts_in(rig.auto_row(lane).name), ["CC 69 · Snapshot"]);
    // Without a map it is the controller's number.
    rig.on_track(row, "track.set_device_map", json!({ "map": "" }));
    assert_eq!(rig.texts_in(rig.auto_row(lane).name), ["CC 69"]);
}

#[test]
fn a_continuous_lane_is_a_curve_and_says_its_value_while_a_point_is_dragged() {
    let (mut rig, row) = mapped("ctl-curve");
    let lane = rig.automate(row, "cc:11");
    assert_eq!(rig.auto_lane(lane).name, "CC 11 · Expression");
    assert!(!rig.auto_lane(lane).stepped());
    rig.click(rig.on_auto(lane, 1.0, 0.25), ALT);
    let from = rig.on_auto(lane, 1.0, 0.25);
    rig.press(from, NONE);
    rig.move_to(rig.on_auto(lane, 1.0, 0.5), NONE);
    rig.move_to(rig.on_auto(lane, 1.0, 0.75), NONE);
    let texts = rig.texts_in(rig.auto_row(lane).rect);
    assert!(texts.iter().any(|t| t.ends_with(" · 95")), "bar and value: {texts:?}");
    rig.release(rig.on_auto(lane, 1.0, 0.75), NONE);
}

#[test]
fn a_map_file_with_a_mistake_is_used_as_far_as_it_goes_and_says_where() {
    let test = "ctl-file";
    let (mut rig, row) = pedal(test);
    let text = "name = \"Amp\"\nchannel = 2\n\n[[controller]]\ncc = 200\nname = \"Gain\"\n\n[[controller]]\ncc = 12\nname = \"Mode\"\nkind = \"stepped\"\nvalues = [\"A\", \"B\"]\n\n[drum]\nrows = 1\n";
    rig.write_config(test, "device-maps/amp.toml", text);
    assert_eq!(rig.app.device_map_problems(), ["device-maps/amp.toml: line 4: controller 1: cc is a whole number from 0 to 127"]);
    let amp = rig.app.device_maps().iter().find(|m| m.id == "amp").expect("the rest of it is there").clone();
    assert_eq!((amp.name.as_str(), amp.channel, amp.controllers.len()), ("Amp", Some(1), 1));
    assert!(rig.shows("device-maps/amp.toml: line 4: controller 1: cc is a whole number from 0 to 127"), "on the status line");
    // A port chosen afterwards starts on the map's channel.
    rig.on_track(row, "track.set_device_map", json!({ "map": "amp" }));
    rig.on_track(row, "track.set_midi_output", json!({ "port": OUT }));
    assert_eq!(rig.tracks()[row].props.midi_out.as_ref().map(|o| o.channel), Some(1));
    let lane = rig.automate(row, "cc:12");
    assert_eq!((rig.auto_lane(lane).name.as_str(), rig.auto_lane(lane).max), ("CC 12 · Mode", 1.0));
    // A file that is not TOML at all says its line, and leaves the others alone.
    rig.write_config(test, "device-maps/amp.toml", "name = \"Amp\n");
    assert_eq!(rig.app.device_map_problems().len(), 1);
    assert!(
        rig.app.device_map_problems()[0].starts_with("device-maps/amp.toml: line 1: "),
        "{:?}",
        rig.app.device_map_problems()
    );
    assert!(rig.app.device_maps().iter().any(|m| m.id == "example-pedal"));
}

#[test]
fn a_project_opened_from_its_folder_still_names_its_lanes_by_the_device_maps() {
    let test = "ctl-reopen";
    let (mut rig, row) = mapped(test);
    // A map of the user's own as well as Moody's.
    rig.write_config(test, "device-maps/amp.toml", "name = \"Amp\"\n\n[[controller]]\ncc = 12\nname = \"Gain\"\n");
    rig.app.write();
    let document = rig.app.store().unwrap().document();
    drop(rig);
    // Moody started again on the project, with the same config folder.
    let mut rig = Rig::reopen(test, &document);
    let ids: Vec<&str> = rig.app.session().device_maps().iter().map(|m| m.id.as_str()).collect();
    assert!(ids.contains(&"example-pedal") && ids.contains(&"amp"), "the session has the maps: {ids:?}");
    let lane = rig.automate(row, "cc:11");
    assert_eq!(rig.auto_lane(lane).name, "CC 11 · Expression");
    rig.on_track(row, "track.set_device_map", json!({ "map": "amp" }));
    let lane = rig.automate(row, "cc:12");
    assert_eq!(rig.auto_lane(lane).name, "CC 12 · Gain");
}

#[test]
fn the_strip_says_where_the_midi_goes_and_freezing_says_there_is_no_audio() {
    let (mut rig, row) = mapped("ctl-strip");
    rig.open_mixer();
    let strip = rig.strip(row);
    assert_eq!(rig.texts_in(strip.output), [format!("→ ch 1 · {OUT}")]);
    // A click there chooses the port in the palette.
    rig.click(strip.output.center(), NONE);
    assert_eq!(rig.app.palette_choices().unwrap(), ["Instrument", OUT]);
    rig.key(Key::Escape, NONE);
    rig.on_track(row, "item.add_midi", json!({ "start": 0.0 }));
    rig.app.run_menu("track.freeze");
    rig.frame(vec![], NONE);
    let said = format!("“Pedal” plays to {OUT} ch 1: its MIDI leaves Moody, so there is no audio to render");
    assert!(rig.texts().iter().any(|(_, t)| t.starts_with(&said)), "{:?}", rig.texts());
    assert!(rig.tracks()[row].props.freeze.is_none());
}

/// A song for the pedal: sections, a Snapshot lane that changes with them and a program
/// lane, and an expression swell.
pub fn song(test: &str) -> (Rig, usize, AutoId, AutoId, AutoId) {
    let (mut rig, row) = mapped(test);
    for (name, bar, bars) in [("Verse", 1.0, 2.0), ("Chorus", 3.0, 2.0), ("Solo", 5.0, 2.0)] {
        rig.app.session_mut().run("section.add", json!({ "name": name, "at_bar": bar, "bars": bars })).unwrap();
    }
    let program = rig.automate(row, "program");
    let snapshot = rig.automate(row, "cc:69");
    let expression = rig.automate(row, "cc:11");
    let add = |rig: &mut Rig, lane: AutoId, t: f64, v: f64| {
        rig.app.session_mut().run("automation.add_point", json!({ "lane": lane.to_string(), "seconds": t, "value": v })).unwrap();
    };
    for (t, v) in [(0.0, 0.0), (8.0, 12.0)] {
        add(&mut rig, program, t, v);
    }
    for (t, v) in [(0.0, 0.0), (4.0, 1.0), (8.0, 2.0)] {
        add(&mut rig, snapshot, t, v);
    }
    for (t, v) in [(0.0, 0.0), (6.0, 0.0), (8.0, 127.0), (11.0, 90.0)] {
        add(&mut rig, expression, t, v);
    }
    rig.frame(vec![], NONE);
    (rig, row, program, snapshot, expression)
}

#[test]
fn moving_the_chorus_carries_its_pedal_changes() {
    let (mut rig, row, _, snapshot, _) = song("ctl-section");
    let chorus = rig.sections().into_iter().find(|s| s.name == "Chorus").unwrap();
    // Range-cut the verse: everything after it, the pedal's changes too, comes 4 s earlier.
    rig.app.session_mut().view_mut().range = Some((0.0, 4.0));
    rig.app.session_mut().view_mut().selection.tracks = rig.tracks().iter().map(|t| t.id).collect();
    rig.app.session_mut().run("range.cut", json!({})).unwrap();
    rig.frame(vec![], NONE);
    let lane = rig.auto_lane(snapshot);
    let at = |t: f64| lane.value_at(t).unwrap();
    assert_eq!((at(0.0), at(3.9), at(4.0)), (1.0, 1.0, 2.0), "the chorus's snapshot from the start, the solo's 4 s on");
    let moved = rig.sections().into_iter().find(|s| s.id == chorus.id).unwrap();
    assert!(moved.start.abs() < 1e-9, "{moved:?}");
    // Undone, it is where it was.
    rig.key(Key::Z, CMD);
    let lane = rig.auto_lane(snapshot);
    assert_eq!(lane.value_at(4.0), Some(1.0));
    assert!(rig.tracks()[row].automation.lanes.len() == 3);
}

#[test]
fn a_pedal_song_reads_its_programs_and_snapshots_by_name_under_its_sections() {
    let (mut rig, _, program, snapshot, expression) = song("ctl-song");
    rig.stand_at(9.0);
    let rows = [rig.auto_row(program), rig.auto_row(snapshot), rig.auto_row(expression)];
    let texts: Vec<Vec<String>> = rows.iter().map(|r| rig.texts_in(r.rect)).collect();
    assert_eq!(texts[0], ["0 · Clean Rig", "12 · Big Lead"]);
    assert_eq!(texts[1], ["Clean", "Crunch", "Lead"]);
    assert!(texts[2].is_empty(), "a curve, no names: {:?}", texts[2]);
    assert_eq!(rig.texts_in(rows[1].value), ["Lead"]);
    assert_eq!(rig.texts_in(rows[2].value), ["115"]);
}

/// Where a song's pedal track and its lanes are, with the sections above: for looking.
pub fn pedal_area(rig: &Rig, last: AutoId) -> Rect {
    let l = rig.app.layout();
    Rect::from_min_max(
        eframe::egui::pos2(0.0, l.lanes.top() - 90.0),
        eframe::egui::pos2(l.lanes.left() + 700.0, rig.auto_row(last).rect.bottom() + 4.0),
    )
}
