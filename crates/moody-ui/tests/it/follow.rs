//! Drums that follow a track in the window (the design page's `follow`): a part made from a
//! bass from the Track menu, shown in the Editor's Follow view, its dot dragged on the pad,
//! a piece turned off, and the Drum grid beside it.

use crate::rig::*;
use eframe::egui::{Key, vec2};
use moody_core::follow::gm;
use moody_model::*;
use serde_json::json;

/// A bass with four bars of a riff (a note on every beat) in two sections, Verse and
/// Chorus; the bass track is selected. At 120 bpm a bar is two seconds.
fn bass(test: &str) -> Rig {
    let mut rig = Rig::new(test);
    let s = rig.app.session_mut();
    s.run("section.add", json!({ "name": "Verse", "bars": 2 })).unwrap();
    s.run("section.add", json!({ "name": "Chorus", "at_bar": 3, "bars": 2 })).unwrap();
    s.run("track.add_instrument", json!({ "kind": "", "name": "Bass" })).unwrap();
    let bass = *s.view().selection.tracks.iter().next().unwrap();
    let lane = s.project().track(bass).unwrap().lanes[0].id;
    let notes = (0..16).map(|i| Note::new(i * PPQ, PPQ / 2, 40, if i % 4 == 0 { 120 } else { 70 })).collect();
    let item = Item::new_midi(Clip::new(notes, Vec::new()), 0.0, 8.0);
    s.edit("Riff", |t| t.apply(Op::InsertItem { lane, item })).unwrap();
    s.view_mut().selection.tracks = [bass].into();
    s.view_mut().selection.items.clear();
    rig.frame(vec![], NONE);
    rig
}

/// The part that follows, on the track called "Drums".
fn part(rig: &Rig) -> Item {
    let track = rig.tracks().into_iter().find(|t| t.props.name == "Drums").expect("a drum track");
    track.lanes.iter().flat_map(|l| l.items.iter()).next().expect("a part on the drum track").clone()
}

/// How many hits of `pitch` the part has in bars `from..until` (counted from 0).
fn hits_in(rig: &Rig, pitch: u8, from: i64, until: i64) -> usize {
    let bar = 4 * PPQ;
    part(rig).midi().unwrap().clip.notes.iter().filter(|n| n.pitch == pitch && n.at >= from * bar && n.at < until * bar).count()
}

/// The bass made into a part from the track header's menu, and the Editor open on it.
fn made(test: &str) -> Rig {
    let mut rig = bass(test);
    let row = rig.track_names().iter().position(|n| n == "Bass").unwrap();
    let head = rig.head(row).rect.center();
    rig.right_click(head, NONE);
    rig.choose("New drums that follow");
    // It asks where the drums go; with no drum track yet, a new one is first.
    assert_eq!(rig.app.palette_choices().unwrap()[0], "A new drum track");
    rig.key(Key::Enter, NONE);
    assert!(part(&rig).follow.is_some(), "the new part follows");
    rig.frame(vec![], NONE);
    assert!(rig.app.follow_layout().is_some(), "the Editor opens on it, in the Follow view");
    rig
}

#[test]
fn new_drums_that_follow_from_the_track_menu_opens_the_follow_view_with_a_dot_per_section() {
    let mut rig = made("follow-new");
    let part = part(&rig);
    assert_eq!(part.name.as_deref(), Some("Follows Bass"));
    assert_eq!((part.start, part.len), (0.0, 8.0), "over the bass's bars");
    let layout = rig.app.follow_layout().expect("the Follow view is shown");
    let names: Vec<_> = layout.dots.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["Verse", "Chorus"]);
    assert!(rig.texts_in(layout.source).iter().any(|t| t.contains("Bass")), "{:?}", rig.texts_in(layout.source));
    assert!(hits_in(&rig, gm::KICK, 0, 4) > 0, "the kick follows the bass");
    rig.look_at("view", layout.zone);
    rig.key(Key::Z, CMD);
    assert!(rig.tracks().iter().all(|t| t.props.name != "Drums"), "one step: the track and its part go together");
}

#[test]
fn dragging_a_section_s_dot_to_many_hits_plays_sixteenth_hats_in_that_section_only() {
    let mut rig = made("follow-drag");
    let layout = rig.app.follow_layout().unwrap();
    // Verse and Chorus start at one point (the riff is the same): Verse is chosen first.
    let verse = layout.dots.iter().find(|d| d.name == "Verse").unwrap();
    assert_eq!(layout.chosen, verse.section);
    let chorus_hats = hits_in(&rig, gm::CLOSED_HAT, 2, 4);
    let to = egui_pos(layout.pad.right() - 2.0, verse.at.y);
    rig.press(verse.at, NONE);
    rig.move_to(verse.at + vec2(20.0, 0.0), NONE);
    rig.move_to(to, NONE);
    rig.look_at("dragging", layout.pad.expand(24.0));
    rig.release(to, NONE);
    let id = rig.app.session().project().props.sections.iter().find(|s| s.name == "Verse").unwrap().id;
    let point = part(&rig).follow.unwrap().point_of(Some(id));
    assert!(point.x > 0.95, "the Verse is at many hits: {point:?}");
    // Sixteenths in the bar without a fill or a crash; the Chorus is as it was.
    assert_eq!(hits_in(&rig, gm::CLOSED_HAT, 0, 1) + hits_in(&rig, gm::OPEN_HAT, 0, 1), 16);
    assert_eq!(hits_in(&rig, gm::CLOSED_HAT, 2, 4), chorus_hats);
    rig.look_at("dragged", rig.app.follow_layout().unwrap().zone);
    rig.key(Key::Z, CMD);
    assert!(part(&rig).follow.unwrap().point_of(Some(id)).x < 0.95, "the drag is one step");
}

#[test]
fn turning_off_a_piece_takes_its_hits_out_and_keep_as_notes_stops_following() {
    let mut rig = made("follow-pieces");
    let layout = rig.app.follow_layout().unwrap();
    let hats = layout.pieces.iter().find(|(n, _)| *n == "hats").expect("a Hats chip").1;
    rig.click(hats.center(), NONE);
    assert!(!part(&rig).follow.unwrap().pieces.hats);
    assert_eq!(hits_in(&rig, gm::CLOSED_HAT, 0, 4) + hits_in(&rig, gm::OPEN_HAT, 0, 4), 0);
    let keep = rig.app.follow_layout().unwrap().keep;
    let notes = part(&rig).midi().unwrap().clip.notes.len();
    rig.click(keep.center(), NONE);
    assert!(part(&rig).follow.is_none(), "kept as notes, it follows no more");
    assert_eq!(part(&rig).midi().unwrap().clip.notes.len(), notes, "with the same notes");
    rig.frame(vec![], NONE);
    assert!(rig.app.follow_layout().is_none(), "a plain part opens in the Drum grid");
    assert!(rig.editor().drums);
}

#[test]
fn the_drum_grid_button_shows_the_part_s_notes_and_a_hand_edit_makes_them_plain_notes() {
    let mut rig = made("follow-grid");
    let grid = rig.app.follow_layout().unwrap().grid_view;
    rig.click(grid.center(), NONE);
    assert!(rig.app.follow_layout().is_none());
    assert!(rig.editor().drums, "the Drum grid is shown");
    assert!(part(&rig).follow.is_some(), "only looking does not stop it following");
    // The grid's switch has Follow too, and it goes back.
    let back = rig.editor().follow_view.expect("a Follow button in the Drum grid's head");
    assert!(rig.texts_in(back).iter().any(|t| t == "Follow"), "{:?}", rig.texts_in(back));
    rig.look_at("grid-head", back.expand2(vec2(10.0, 4.0)).union(rig.editor().grid.unwrap().expand(4.0)));
    rig.click(back.center(), NONE);
    assert!(rig.app.follow_layout().is_some(), "Follow brings the view back");
    rig.click(rig.app.follow_layout().unwrap().grid_view.center(), NONE);
    let notes = part(&rig).midi().unwrap().clip.notes.len();
    rig.click(rig.on_note(0), NONE);
    rig.key(Key::Delete, NONE);
    assert_eq!(part(&rig).midi().unwrap().clip.notes.len(), notes - 1);
    assert!(part(&rig).follow.is_none(), "an edit in the grid makes plain notes");
    rig.key(Key::Z, CMD);
    assert!(part(&rig).follow.is_some(), "undo makes it follow again");
}

#[test]
fn drums_that_follow_go_on_a_drum_track_chosen_and_play_its_map_s_keys() {
    let test = "follow-on-kit";
    let maps = Rig::home(test).join("drum-maps");
    let _ = std::fs::remove_dir_all(&maps);
    std::fs::create_dir_all(&maps).unwrap();
    let rows = [(24, "Kick"), (26, "Snare"), (27, "Hi-Hat Closed"), (28, "Hi-Hat Open"), (33, "Crash"), (34, "Ride")];
    let text: String = rows.iter().map(|(p, n)| format!("[[note]]\npitch = {p}\nname = \"{n}\"\n\n")).collect();
    std::fs::write(maps.join("studio.toml"), format!("name = \"Studio\"\n\n{text}")).unwrap();
    let mut rig = bass(test);
    let s = rig.app.session_mut();
    s.run("track.add_instrument", json!({ "kind": "", "name": "Kit" })).unwrap();
    let kit = *s.view().selection.tracks.iter().next().unwrap();
    s.edit("Map", |t| {
        let mut props = t.project().track(kit).unwrap().props.clone();
        props.drum_map = Some("Studio".into());
        t.apply(Op::SetTrack { id: kit, props })
    })
    .unwrap();
    let bass_id = rig.tracks().into_iter().find(|t| t.props.name == "Bass").unwrap().id;
    rig.app.session_mut().view_mut().selection.tracks = [bass_id].into();
    rig.frame(vec![], NONE);
    let row = rig.track_names().iter().position(|n| n == "Bass").unwrap();
    rig.right_click(rig.head(row).rect.center(), NONE);
    rig.choose("New drums that follow");
    let choices = rig.app.palette_choices().unwrap();
    assert_eq!(choices[..2], ["Kit".to_string(), "A new drum track".to_string()], "the free drum track first");
    rig.key(Key::Enter, NONE);
    assert!(rig.tracks().iter().all(|t| t.props.name != "Drums"), "no new track");
    let track = rig.app.session().project().track(kit).unwrap().clone();
    let part = track.lanes.iter().flat_map(|l| l.items.iter()).next().expect("the part is on Kit").clone();
    let pitches: std::collections::BTreeSet<u8> = part.midi().unwrap().clip.notes.iter().map(|n| n.pitch).collect();
    assert!(pitches.contains(&24) && pitches.contains(&26), "kick and snare on the map's keys: {pitches:?}");
    assert!(!pitches.contains(&36) && !pitches.contains(&38), "not on General MIDI's: {pitches:?}");
    assert!(rig.app.follow_layout().is_some());
}

fn egui_pos(x: f32, y: f32) -> eframe::egui::Pos2 {
    eframe::egui::pos2(x, y)
}
