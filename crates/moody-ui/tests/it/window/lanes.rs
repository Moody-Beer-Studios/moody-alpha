//! The global lanes and the ruler: sections, markers, signatures, tempo and the range.

use super::*;
use moody_ui::GlobalLane;

#[test]
fn bar_steps_and_the_ruler_follow_a_new_tempo() {
    let mut rig = Rig::new("tempo");
    rig.key(Key::K, CMD);
    rig.text("set tempo");
    assert_eq!(rig.app.palette().unwrap().first(), Some(&"tempo.set"));
    rig.key(Key::Enter, NONE);
    rig.key(Key::Enter, NONE);
    rig.text("60");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.palette(), None);
    assert_eq!(rig.app.session().undo_title(), Some("Set tempo"));
    // At 60 bpm in 4/4 a bar is 4 s.
    rig.key(Key::CloseBracket, NONE);
    assert_eq!(rig.app.session().view().cursor, 4.0);
    rig.key(Key::CloseBracket, NONE);
    assert_eq!(rig.app.session().view().cursor, 8.0);
    assert_eq!(rig.items(0)[0].start, 0.0);
    // Standing on the third bar, the tempo goes back to 120 from there: 2 s bars after
    // two of 4 s.
    rig.key(Key::K, CMD);
    rig.text("set tempo");
    rig.key(Key::Enter, NONE);
    rig.key(Key::Enter, NONE);
    rig.text("120");
    rig.key(Key::Enter, NONE);
    rig.key(Key::CloseBracket, NONE);
    assert_eq!(rig.app.session().view().cursor, 10.0);
    rig.key(Key::OpenBracket, NONE);
    rig.key(Key::OpenBracket, NONE);
    assert_eq!(rig.app.session().view().cursor, 4.0);
}

#[test]
fn shift_option_draws_the_range_snapped_and_a_click_clears_it() {
    let mut rig = Rig::new("range-tool");
    let pen = Modifiers { shift: true, alt: true, ..NONE };
    let title = rig.app.session().undo_title().map(str::to_string);
    // Across both tracks and over items, to the grid (an eighth, 0.25 s).
    rig.drag(rig.at(1.1, 0, 0.6), rig.at(2.6, 1, 0.6), pen);
    assert!(near(range(&rig), Some((1.0, 2.5))), "{:?}", range(&rig));
    // Dragging backwards is the same range; the document and the selection are not touched.
    rig.drag(rig.at(3.1, 0, 0.6), rig.at(1.6, 0, 0.6), pen);
    assert!(near(range(&rig), Some((1.5, 3.0))), "{:?}", range(&rig));
    assert_eq!((rig.app.session().undo_title().map(str::to_string), rig.selected()), (title, 0));
    // An edge is dragged out; the other one stays.
    rig.drag(rig.at(3.0, 0, 0.6), rig.at(3.5, 0, 0.6), pen);
    assert!(near(range(&rig), Some((1.5, 3.5))), "{:?}", range(&rig));
    rig.drag(rig.at(1.5, 1, 0.6), rig.at(0.5, 1, 0.6), pen);
    assert!(near(range(&rig), Some((0.5, 3.5))), "{:?}", range(&rig));
    // A click clears it, and ⌘ takes the range off the grid.
    rig.click(rig.at(2.0, 0, 0.6), pen);
    assert_eq!(range(&rig), None);
    rig.drag(rig.at(1.1, 0, 0.6), rig.at(2.6, 0, 0.6), Modifiers { command: true, mac_cmd: true, ..pen });
    assert!(near(range(&rig), Some((1.1, 2.6))), "{:?}", range(&rig));
}

#[test]
fn the_ruler_draws_the_range_from_its_lower_half() {
    let mut rig = Rig::new("range-ruler");
    // The lower half of the ruler, and the upper.
    let (lower, upper) = (0.65, 0.15);
    rig.drag(rig.on_ruler(1.0, lower), rig.on_ruler(3.0, lower), NONE);
    assert!(near(range(&rig), Some((1.0, 3.0))), "{:?}", range(&rig));
    // The press still places the playhead, as it always did.
    assert!((rig.app.session().view().cursor - 1.0).abs() < 1e-3);
    // The upper half only places the playhead; a click on the lower half does not clear.
    rig.drag(rig.on_ruler(5.0, upper), rig.on_ruler(6.0, upper), NONE);
    assert!(near(range(&rig), Some((1.0, 3.0))));
    assert!((rig.app.session().view().cursor - 5.0).abs() < 1e-3);
    rig.click(rig.on_ruler(6.0, lower), NONE);
    assert!(near(range(&rig), Some((1.0, 3.0))));
}

#[test]
fn escape_undoes_a_range_drag_then_deselects_then_clears_the_range() {
    let mut rig = Rig::new("range-escape");
    let pen = Modifiers { shift: true, alt: true, ..NONE };
    rig.drag(rig.at(1.0, 0, 0.6), rig.at(2.0, 0, 0.6), pen);
    // Mid-drag, Escape puts the old range back.
    rig.press(rig.at(5.0, 0, 0.6), pen);
    rig.move_to(rig.at(6.0, 0, 0.6), pen);
    assert!(near(range(&rig), Some((5.0, 6.0))));
    rig.key(Key::Escape, pen);
    assert!(near(range(&rig), Some((1.0, 2.0))));
    rig.release(rig.at(6.0, 0, 0.6), pen);
    assert!(near(range(&rig), Some((1.0, 2.0))));
    // With something selected, the first Escape is the selection's.
    rig.click(rig.at(3.0, 0, 0.6), NONE);
    assert_eq!(rig.selected(), 1);
    rig.key(Key::Escape, NONE);
    assert!(rig.selected() == 0 && range(&rig).is_some());
    rig.key(Key::Escape, NONE);
    assert_eq!(range(&rig), None);
}

#[test]
fn double_clicking_empty_space_in_the_sections_lane_adds_a_section_and_alt_m_a_marker() {
    let mut rig = Rig::new("section-add");
    rig.click(rig.in_sections(5.0), NONE);
    assert!(rig.sections().is_empty(), "one click adds nothing");
    // The single click placed the playhead, as it does in these lanes.
    assert_eq!(rig.app.session().view().cursor, 5.0);
    rig.wait(1.0);
    rig.double_click(rig.in_sections(5.0));
    let sections = rig.sections();
    // The bar under the pointer, which starts at 4 s, for 8 bars of 2 s.
    assert_eq!((sections[0].name.as_str(), sections[0].start, sections[0].len), ("Section 1", 4.0, 16.0));
    assert!(sections[0].colour.is_some(), "it gets the next colour of the palette");
    assert_eq!(rig.app.session().undo_title(), Some("Add section"));
    assert_eq!(rig.app.session().view().cursor, 5.0, "the playhead stays where it was");

    rig.playhead_to(0.0);
    rig.key(Key::M, ALT);
    assert_eq!(rig.app.session().undo_title(), Some("Add marker"));
    assert_eq!(rig.sections().iter().map(|s| s.is_marker()).collect::<Vec<_>>(), [true, false]);
    assert!(rig.tracks().iter().all(|t| !t.props.mute), "M alone mutes; ⌥M is the marker");
    assert!(rig.vertices > 800, "the lanes did not stop the tracks being drawn");
}

#[test]
fn dragging_a_section_edge_resizes_it_as_one_undo_step_and_its_body_within_itself_moves_nothing() {
    let mut rig = Rig::with_section("section-drag");
    let edge = rig.in_sections(4.0) + vec2(2.0, 0.0);
    rig.drag(edge, edge - vec2(121.0, 0.0), NONE);
    let section = rig.sections()[0].clone();
    // The start snaps to 2 s; the end stays where it was.
    assert_eq!((section.start, section.len), (2.0, 18.0));
    assert_eq!(rig.app.session().undo_title(), Some("Resize section"));
    rig.key(Key::Z, CMD);
    assert_eq!((rig.sections()[0].start, rig.sections()[0].len), (4.0, 16.0));
    assert_eq!(rig.app.session().undo_title(), Some("Add section"), "the drag was a single step");

    rig.wait(1.0);
    // Its end is just past the lanes' right edge.
    rig.scroll_by(2.0);
    let end = rig.in_sections(20.0) - vec2(2.0, 0.0);
    rig.drag(end, end - vec2(240.0, 0.0), NONE);
    assert_eq!((rig.sections()[0].start, rig.sections()[0].len), (4.0, 12.0));

    // The body moves the section's time (D-6); let go over its own stretch, it stays.
    rig.wait(1.0);
    let body = rig.in_sections(8.0);
    rig.drag(body, body + vec2(60.0, 0.0), NONE);
    assert_eq!((rig.sections()[0].start, rig.sections()[0].len), (4.0, 12.0));
    assert_eq!(rig.app.session().undo_title(), Some("Resize section"), "no step");
    assert_eq!(rig.items(0)[0].start, 0.0);
}

#[test]
fn option_double_clicking_a_section_renames_it_in_place() {
    let mut rig = Rig::with_section("section-rename");
    rig.click(rig.in_sections(10.0), ALT);
    assert_eq!(rig.app.lane_text(), None, "one click only picks it");
    rig.click(rig.in_sections(10.0), ALT);
    assert_eq!(rig.app.lane_text(), Some("Section 1"));

    // Typing goes to the name: M would otherwise mute the items.
    rig.key(Key::Backspace, CMD);
    rig.text("Verse m");
    rig.key(Key::Backspace, NONE);
    assert_eq!(rig.app.lane_text(), Some("Verse "));
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.lane_text(), None);
    assert_eq!(rig.sections()[0].name, "Verse ".trim());
    assert_eq!(rig.app.session().undo_title(), Some("Rename section"));
    assert!(rig.tracks().iter().all(|t| !t.props.mute));
    rig.key(Key::Z, CMD);
    assert_eq!(rig.sections()[0].name, "Section 1");

    rig.wait(1.0);
    rig.click(rig.in_sections(10.0), ALT);
    rig.click(rig.in_sections(10.0), ALT);
    rig.text("X");
    rig.key(Key::Escape, NONE);
    assert_eq!((rig.app.lane_text(), rig.sections()[0].name.as_str()), (None, "Section 1"));
}

#[test]
fn a_click_on_a_section_leaves_the_playhead_and_a_double_click_sets_the_range_to_it() {
    let mut rig = Rig::with_section("section-range");
    let section = rig.sections()[0].clone();
    rig.playhead_to(1.0);
    rig.wait(1.0);
    rig.click(rig.in_sections(10.0), NONE);
    assert_eq!(rig.cursor(), 1.0, "the playhead stays");
    assert_eq!(rig.app.session().view().range, None);
    rig.wait(1.0);
    rig.double_click(rig.in_sections(10.0));
    assert_eq!(rig.app.session().view().range, Some((section.start, section.end())));
    assert_eq!((rig.cursor(), rig.app.lane_text()), (1.0, None), "nothing else: no name to type, the playhead where it was");
    // The action, for the section it is given, and from the section's menu.
    rig.app.session_mut().run("range.clear", serde_json::Value::Null).unwrap();
    rig.app.session_mut().run("range.from_section", serde_json::json!({ "id": section.id.to_string() })).unwrap();
    assert_eq!(rig.app.session().view().range, Some((section.start, section.end())));
}

#[test]
fn backspace_removes_the_section_that_was_clicked_and_not_the_items() {
    let mut rig = Rig::with_section("section-remove");
    rig.click(rig.at(1.0, 0, 0.6), NONE);
    rig.click(rig.in_sections(10.0), NONE);
    rig.key(Key::Backspace, NONE);
    assert!(rig.sections().is_empty());
    assert_eq!(rig.app.session().undo_title(), Some("Remove section"));
    assert_eq!(rig.items(0).len(), 1, "the item that was selected is still there");

    rig.key(Key::Z, CMD);
    assert_eq!(rig.sections().len(), 1);
    // Clicking a track puts the section down, so Backspace is for the items again.
    rig.click(rig.in_sections(10.0), NONE);
    rig.click(rig.at(1.0, 0, 0.6), NONE);
    rig.key(Key::Backspace, NONE);
    assert_eq!(rig.sections().len(), 1);
    assert!(rig.items(0).is_empty());
}

#[test]
fn editing_a_tempo_in_its_lane_changes_the_map() {
    let mut rig = Rig::new("tempo-edit");
    rig.click(rig.in_tempo(10.0), NONE);
    assert_eq!(rig.app.lane_text(), None);
    rig.click(rig.in_tempo(10.0), NONE);
    assert_eq!(rig.app.lane_text(), Some("120"));
    rig.key(Key::Backspace, CMD);
    rig.text("90");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.tempo().points()[0].bpm, 90.0);
    assert_eq!(rig.app.session().undo_title(), Some("Set tempo"));
    rig.key(Key::Z, CMD);
    assert_eq!(rig.tempo().points()[0].bpm, 120.0);

    // The signature has a lane of its own.
    rig.wait(1.0);
    rig.double_click(rig.in_signatures(10.0));
    assert_eq!(rig.app.lane_text(), Some("4/4"));
    rig.key(Key::Backspace, CMD);
    rig.text("6/8");
    rig.key(Key::Enter, NONE);
    let signature = rig.tempo().signatures()[0];
    assert_eq!((signature.beats_per_bar, signature.beat_unit), (6, 8));
    assert_eq!(rig.app.session().undo_title(), Some("Set time signature"));

    // Nonsense is reported and changes nothing.
    rig.wait(1.0);
    rig.double_click(rig.in_tempo(10.0));
    rig.key(Key::Backspace, CMD);
    rig.text("fast");
    rig.key(Key::Enter, NONE);
    assert!(rig.app.message().contains("not a tempo"), "{}", rig.app.message());
    assert_eq!(rig.tempo().points()[0].bpm, 120.0);
}

#[test]
fn double_clicking_empty_tempo_space_adds_a_point_that_backspace_removes_but_never_the_first() {
    let mut rig = Rig::new("tempo-add");
    let bar_3 = rig.in_tempo(5.0 * 60.0);
    rig.double_click(bar_3);
    let points = rig.tempo().points().to_vec();
    assert_eq!(points.len(), 2);
    assert_eq!((points[1].beat, points[1].bpm), (8.0, 120.0), "at the bar under the pointer, with the tempo there");
    assert_eq!(rig.app.session().undo_title(), Some("Set tempo"));

    rig.key(Key::Backspace, NONE);
    assert_eq!(rig.tempo().points().len(), 1);
    assert_eq!(rig.items(0).len(), 1);

    rig.wait(1.0);
    rig.click(rig.in_tempo(10.0), NONE);
    rig.key(Key::Backspace, NONE);
    assert_eq!(rig.tempo().points().len(), 1, "the first point stays");
    assert!(!rig.app.message().is_empty());
}

#[test]
fn a_ramp_is_drawn_and_keeps_its_ramp_when_its_value_is_edited() {
    let test = "tempo-ramp";
    let keymap = "[[bind]]\nkey = \"f5\"\naction = \"tempo.set\"\nargs = { bpm = 60, at_bar = 3, ramp = false }\n\n\
                  [[bind]]\nkey = \"f6\"\naction = \"tempo.set\"\nargs = { bpm = 180, at_bar = 1, ramp = true }\n";
    let mut rig = Rig::open_with_keymap(test, vec![wav(&format!("{test}.wav"))], Some(keymap));
    rig.key(Key::F5, NONE);
    rig.key(Key::F6, NONE);
    assert!(rig.tempo().points()[0].ramp);
    rig.wait(0.1);
    rig.double_click(rig.in_tempo(10.0));
    rig.key(Key::Backspace, CMD);
    rig.text("150");
    rig.key(Key::Enter, NONE);
    assert_eq!((rig.tempo().points()[0].bpm, rig.tempo().points()[0].ramp), (150.0, true));
}

#[test]
fn alt_brackets_jump_between_sections_and_markers() {
    let mut rig = Rig::with_section("section-jump");
    rig.key(Key::M, ALT);
    assert_eq!(rig.app.session().view().cursor, 0.0);
    rig.key(Key::CloseBracket, ALT);
    assert_eq!(rig.app.session().view().cursor, 4.0);
    rig.key(Key::CloseBracket, ALT);
    assert_eq!(rig.app.session().view().cursor, 4.0, "there is none after the last");
    rig.key(Key::OpenBracket, ALT);
    assert_eq!(rig.app.session().view().cursor, 0.0, "the marker at the start");
}

#[test]
fn a_single_click_in_the_sections_and_tempo_lanes_moves_the_playhead_and_a_double_click_does_not() {
    let mut rig = Rig::with_section("lane-click");
    rig.playhead_to(1.0);
    // On the section (4 s for 8 bars): it is picked, and the playhead stays.
    rig.wait(1.0);
    rig.click(rig.in_sections(6.0), NONE);
    assert_eq!(rig.cursor(), 1.0);
    rig.key(Key::Backspace, NONE);
    assert_eq!(rig.sections().len(), 0, "the section under the click was still the one picked");
    let l = rig.app.layout();
    rig.click(rig.in_tempo(((3.1 - l.scroll_t) * l.pps) as f32), NONE);
    assert_eq!(rig.cursor(), 3.0, "snapped like a ruler click");

    // A double click edits or adds, and the playhead is where it was before the first click.
    rig.playhead_to(1.0);
    rig.wait(1.0);
    rig.double_click(rig.in_tempo(5.0 * 60.0));
    assert_eq!(rig.tempo().points().len(), 2);
    assert_eq!(rig.cursor(), 1.0);
    rig.wait(1.0);
    rig.double_click(rig.in_sections(9.0));
    assert_eq!(rig.sections().len(), 1);
    assert_eq!(rig.cursor(), 1.0);
}

#[test]
fn dragging_a_section_does_not_move_the_playhead() {
    let mut rig = Rig::with_section("lane-drag");
    rig.playhead_to(1.0);
    rig.wait(1.0);
    // Into the empty time before it: its 16 s are taken out and put in at 2 s.
    rig.drag(rig.in_sections(6.0), rig.in_sections(2.0), NONE);
    assert_eq!(rig.cursor(), 1.0);
    assert_eq!(rig.sections()[0].start, 2.0, "it moved");
}

#[test]
fn the_ruler_marks_the_range_and_either_marker_drags_that_edge() {
    let mut rig = Rig::new("range-markers");
    assert_eq!(rig.app.layout().range_markers, None);
    rig.app.session_mut().run("range.set", serde_json::json!({ "start": 1.0, "end": 3.0 })).unwrap();
    rig.frame(vec![], NONE);
    let (start, end) = rig.app.layout().range_markers.unwrap();
    let ruler = rig.app.layout().ruler;
    assert!(ruler.contains(start) && ruler.contains(end) && start.y > ruler.center().y);
    assert!((start.x - rig.at(1.0, 0, 0.0).x).abs() < 1.0 && (end.x - rig.at(3.0, 0, 0.0).x).abs() < 1.0);
    let cursor = rig.cursor();
    // The end marker out to 4 s, off the grid with ⌘, and the start marker in to 2 s.
    rig.drag(end, pos2(rig.at(4.1, 0, 0.0).x, end.y), CMD);
    assert!(near(range(&rig), Some((1.0, 4.1))), "{:?}", range(&rig));
    rig.drag(start, pos2(rig.at(2.0, 0, 0.0).x, start.y), NONE);
    assert!(near(range(&rig), Some((2.0, 4.1))), "{:?}", range(&rig));
    assert_eq!(rig.cursor(), cursor, "a marker does not move the playhead");
    // With ⇧⌥ too, and a click on a marker does not clear the range.
    let (start, _) = rig.app.layout().range_markers.unwrap();
    rig.click(start, PEN);
    assert!(near(range(&rig), Some((2.0, 4.1))));
}

#[test]
fn double_click_in_the_signature_lane_edits_or_adds_a_signature_and_one_in_the_tempo_lane_still_edits_tempo() {
    let mut rig = Rig::new("signature-edit");
    // Bars are 120 points wide: the fourth begins at 360.
    let in_bar_4 = rig.in_signatures(3.0 * 120.0 + 30.0);
    rig.click(in_bar_4, ALT);
    rig.click(in_bar_4, ALT);
    assert_eq!(rig.app.lane_text(), Some("4/4"), "prefilled with the signature in force");
    rig.key(Key::Backspace, CMD);
    rig.text("6 8");
    rig.key(Key::Enter, NONE);
    let signatures = rig.tempo().signatures().to_vec();
    assert_eq!(signatures.len(), 2);
    assert_eq!((signatures[1].bar, signatures[1].beats_per_bar, signatures[1].beat_unit), (3, 6, 8));
    assert_eq!(rig.app.session().undo_title(), Some("Set time signature"));
    // The same as is in force at a bar of its own adds nothing, and Escape cancels.
    rig.wait(1.0);
    let in_bar_6 = rig.in_signatures(5.0 * 120.0 + 60.0);
    rig.click(in_bar_6, ALT);
    rig.click(in_bar_6, ALT);
    assert_eq!(rig.app.lane_text(), Some("6/8"));
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.tempo().signatures().len(), 2);
    rig.wait(1.0);
    rig.click(in_bar_6, ALT);
    rig.click(in_bar_6, ALT);
    rig.text("1");
    rig.key(Key::Escape, NONE);
    assert_eq!((rig.app.lane_text(), rig.tempo().signatures().len()), (None, 2));
    // Nonsense is refused and the editor closes.
    rig.wait(1.0);
    rig.click(in_bar_6, ALT);
    rig.click(in_bar_6, ALT);
    rig.key(Key::Backspace, CMD);
    rig.text("0/4");
    rig.key(Key::Enter, NONE);
    assert_eq!((rig.app.lane_text(), rig.tempo().signatures().len()), (None, 2));
    assert!(rig.app.message().contains("whole numbers"), "{}", rig.app.message());
    // A plain double click still edits the tempo.
    rig.wait(1.0);
    rig.double_click(rig.in_tempo(10.0));
    assert_eq!(rig.app.lane_text(), Some("120"));
}

#[test]
fn a_click_on_the_ranges_band_in_the_ruler_turns_it_off_and_on_again() {
    let mut rig = Rig::new("range-toggle");
    rig.app.session_mut().run("range.set", serde_json::json!({ "start": 2.0, "end": 5.0 })).unwrap();
    rig.frame(vec![], NONE);
    let (a, b) = rig.app.layout().range_markers.unwrap();
    let on_band = pos2((a.x + b.x) * 0.5, a.y);
    let cursor = rig.app.session().view().cursor;
    rig.click(on_band, NONE);
    let view = rig.app.session().view();
    assert_eq!((view.range, view.range_off, view.cursor), (None, Some((2.0, 5.0)), cursor), "off, and the playhead stays");
    rig.click(on_band, NONE);
    let view = rig.app.session().view();
    assert_eq!((view.range, view.range_off), (Some((2.0, 5.0)), None));
}

#[test]
fn a_drag_carries_a_signature_to_the_nearest_bar_that_has_none_and_alt_carries_a_copy() {
    let mut rig = Rig::new("signature-carry");
    let run = |rig: &mut Rig, bar: u32, upper: u32| {
        let args = serde_json::json!({ "beats_per_bar": upper, "beat_unit": 4, "at_bar": bar });
        rig.app.session_mut().run("tempo.set_signature", args).unwrap();
    };
    run(&mut rig, 3, 3);
    run(&mut rig, 6, 5);
    let bars = |rig: &Rig| rig.tempo().signatures().iter().map(|s| (s.bar + 1, s.beats_per_bar)).collect::<Vec<_>>();
    // The first signature, beside the first tempo, stays.
    rig.drag(rig.in_signatures(10.0), rig.in_signatures(250.0), NONE);
    assert_eq!(bars(&rig), [(1, 4), (3, 3), (6, 5)]);
    // Bars of 4/4 are 120 points wide: the third begins at 240. A little past the middle
    // of the fourth bar is nearest the fifth.
    rig.drag(rig.in_signatures(245.0), rig.in_signatures(245.0 + 190.0), NONE);
    assert_eq!(bars(&rig), [(1, 4), (5, 3), (6, 5)]);
    assert_eq!(rig.app.session().undo_title(), Some("Move time signature"));
    // A bar that has a signature is stepped over, to the side the pointer is nearer.
    let from = (rig.tempo().bar_start_secs(4) * rig.app.layout().pps) as f32;
    rig.drag(rig.in_signatures(from + 5.0), rig.in_signatures(from + 5.0 + 110.0), NONE);
    assert_eq!(bars(&rig), [(1, 4), (5, 3), (6, 5)]);
    rig.wait(1.0);
    rig.drag(rig.in_signatures(from + 5.0), rig.in_signatures(from + 5.0 + 210.0), NONE);
    assert_eq!(bars(&rig), [(1, 4), (6, 5), (7, 3)]);
    // Backspace removes the one that was carried last.
    rig.key(Key::Backspace, NONE);
    assert_eq!(bars(&rig), [(1, 4), (6, 5)]);
    // With ⌥ a copy goes and the signature stays, the first one too.
    rig.wait(1.0);
    rig.drag(rig.in_signatures(10.0), rig.in_signatures(10.0 + 240.0), ALT);
    assert_eq!(bars(&rig), [(1, 4), (3, 4), (6, 5)]);
    assert_eq!(rig.app.session().undo_title(), Some("Set time signature"));
    let from = (rig.tempo().bar_start_secs(5) * rig.app.layout().pps) as f32;
    rig.drag(rig.in_signatures(from + 5.0), rig.in_signatures(from + 5.0 - 240.0), ALT);
    assert_eq!(bars(&rig), [(1, 4), (3, 4), (4, 5), (6, 5)]);
}

#[test]
fn a_marker_inside_a_section_is_drawn_over_it_and_can_be_picked_dragged_and_renamed() {
    let mut rig = Rig::with_section("marker-in-section");
    // A marker at 8 s, inside the section that runs from 4 s to 20 s.
    rig.playhead_to(8.0);
    rig.key(Key::M, ALT);
    let marker = rig.sections().into_iter().find(|s| s.is_marker()).unwrap();
    assert_eq!(marker.start, 8.0);
    rig.wait(1.0);
    // Its flag is the marker's, not the section's: a drag moves the marker.
    let flag = rig.in_sections(8.0) + vec2(6.0, -4.0);
    rig.drag(flag, flag + vec2(60.0, 0.0), NONE);
    let sections = rig.sections();
    assert_eq!(sections.iter().find(|s| !s.is_marker()).map(|s| s.start), Some(4.0), "the section stayed");
    assert_eq!(sections.iter().find(|s| s.is_marker()).map(|s| s.start), Some(9.0));
    assert_eq!(rig.app.session().undo_title(), Some("Move section"));
    // A double click on it renames it, not the section.
    rig.wait(1.0);
    let flag = rig.in_sections(9.0) + vec2(6.0, -4.0);
    rig.double_click(flag);
    assert_eq!(rig.app.lane_text(), Some(marker.name.as_str()));
    // Elsewhere in the section, the section is still what is hit.
    rig.key(Key::Escape, NONE);
    rig.wait(1.0);
    rig.drag(rig.in_sections(14.0), rig.in_sections(2.0), NONE);
    let sections = rig.sections();
    assert_eq!(sections.iter().find(|s| !s.is_marker()).map(|s| s.start), Some(2.0));
    assert_eq!(sections.iter().find(|s| s.is_marker()).map(|s| s.start), Some(7.0), "the marker in it goes with it");
}

/// "Section 1" from 4 s to 20 s and "Section 2" before it, from 0 s to 4 s, both made by
/// double-clicking.
fn two_sections(test: &str) -> Rig {
    let mut rig = Rig::with_section(test);
    rig.double_click(rig.in_sections(1.0));
    let spans: Vec<(f64, f64)> = rig.sections().iter().map(|s| (s.start, s.len)).collect();
    assert_eq!(spans, [(0.0, 4.0), (4.0, 16.0)], "the new one runs up to the one that follows");
    rig.wait(1.0);
    rig
}

fn span(rig: &Rig, name: &str) -> (f64, f64) {
    let section = rig.sections().into_iter().find(|s| s.name == name).unwrap();
    (section.start, section.len)
}

#[test]
fn a_section_edge_dragged_over_its_neighbour_overlaps_it_and_the_lane_grows_a_row_that_the_tracks_follow() {
    let mut rig = two_sections("section-overlap");
    let before = rig.app.layout();
    assert_eq!(rig.section_rows(), 1);
    // The end of Section 2, from 4 s to 8 s: over the start of Section 1.
    let end = rig.in_sections(4.0) - vec2(2.0, 0.0);
    rig.drag(end, end + vec2(240.0, 0.0), NONE);
    assert_eq!((span(&rig, "Section 2"), span(&rig, "Section 1")), ((0.0, 8.0), (4.0, 16.0)));
    assert_eq!(rig.app.session().undo_title(), Some("Resize section"));
    let l = rig.app.layout();
    assert_eq!(rig.section_rows(), 2);
    assert_eq!(l.sections.height(), 2.0 * before.sections.height());
    assert_eq!((l.sections.top(), l.sections.bottom()), (before.sections.top(), l.signatures.top()));
    assert_eq!(l.lanes.top(), before.lanes.top() + before.sections.height(), "all below moved down a row");
    assert_eq!(rig.at(0.0, 0, 0.0).y, l.lanes.top());
    // The one that starts first has the first row, the other the second; each name is in
    // its own region and nowhere else.
    let (upper, lower) = (rig.section_rect("Section 2"), rig.section_rect("Section 1"));
    assert_eq!((upper.top(), upper.bottom(), lower.bottom()), (l.sections.top(), lower.top(), l.sections.bottom()));
    assert_eq!(rig.texts_in(upper.shrink(1.0)), ["Section 2"]);
    assert_eq!(rig.texts_in(lower.shrink(1.0)), ["Section 1"]);

    // Where they overlap each is picked in its row: Backspace removes the one clicked.
    rig.wait(1.0);
    rig.click(rig.in_section_row(6.0, 1), NONE);
    rig.key(Key::Backspace, NONE);
    assert_eq!(rig.sections().iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Section 2"]);
    assert_eq!(rig.app.layout().lanes.top(), before.lanes.top(), "one row again");
    rig.key(Key::Z, CMD);
    rig.wait(1.0);
    rig.click(rig.in_section_row(6.0, 0), NONE);
    rig.key(Key::Backspace, NONE);
    assert_eq!(rig.sections().iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Section 1"]);
    rig.key(Key::Z, CMD);

    // An edge is dragged in its row too: the start of Section 1, back to 2 s.
    rig.wait(1.0);
    let start = rig.in_section_row(4.0, 1) + vec2(2.0, 0.0);
    rig.drag(start, start - vec2(121.0, 0.0), NONE);
    assert_eq!((span(&rig, "Section 2"), span(&rig, "Section 1")), ((0.0, 8.0), (2.0, 18.0)));
    // The resize that made the overlap is one step back, and the lane is one row again.
    rig.key(Key::Z, CMD);
    rig.key(Key::Z, CMD);
    assert_eq!((span(&rig, "Section 2"), rig.app.layout().lanes.top()), ((0.0, 4.0), before.lanes.top()));
}

#[test]
fn a_section_is_added_inside_another_from_the_range_and_by_a_double_click_in_the_room_beside_it() {
    let mut rig = Rig::with_section("section-nest");
    // The range from 8 s to 12 s, inside Section 1 (4 s to 20 s): the menu adds one over it.
    rig.app.session_mut().run("range.set", serde_json::json!({ "start": 8.0, "end": 12.0 })).unwrap();
    rig.right_click(rig.in_sections(10.0), NONE);
    rig.choose("Add section");
    assert_eq!((span(&rig, "Section 1"), span(&rig, "Section 2")), ((4.0, 16.0), (8.0, 4.0)));
    assert_eq!(rig.section_rows(), 2);
    // The one that holds the other is the upper.
    assert!(rig.section_rect("Section 1").bottom() <= rig.section_rect("Section 2").top());
    assert_eq!(rig.texts_in(rig.section_rect("Section 2").shrink(1.0)), ["Section 2"]);

    // The second row is empty after 12 s: a double click there adds one from the bar under
    // it (14 s) to where the section it is in ends.
    rig.wait(1.0);
    rig.double_click(rig.in_section_row(15.0, 1));
    assert_eq!(span(&rig, "Section 3"), (14.0, 6.0));
    assert_eq!(rig.section_rows(), 2, "beside Section 2, in its row");
    assert_eq!(rig.section_rect("Section 3").top(), rig.section_rect("Section 2").top());
    // An ⌥-double-click on the one inside renames that one.
    rig.wait(1.0);
    rig.name_click(rig.in_section_row(10.0, 1));
    assert_eq!(rig.app.lane_text(), Some("Section 2"));
    rig.key(Key::Escape, NONE);
    rig.wait(1.0);
    rig.name_click(rig.in_section_row(10.0, 0));
    assert_eq!(rig.app.lane_text(), Some("Section 1"));
}

#[test]
fn a_marker_over_overlapping_sections_is_grabbed_by_its_flag_and_by_its_pole_in_every_row() {
    let mut rig = two_sections("marker-rows");
    let end = rig.in_sections(4.0) - vec2(2.0, 0.0);
    rig.drag(end, end + vec2(240.0, 0.0), NONE);
    rig.playhead_to(6.0);
    rig.key(Key::M, ALT);
    let marker = |rig: &Rig| rig.sections().into_iter().find(|s| s.is_marker()).unwrap();
    let name = marker(&rig).name;
    // Its name is drawn in the first row, over the section there.
    let l = rig.app.layout();
    let flag = rig.in_section_row(6.0, 0) + vec2(6.0, -4.0);
    let texts = rig.texts_in(egui::Rect::from_center_size(flag, vec2(4.0, 4.0)));
    assert!(texts.contains(&name), "{texts:?}");
    assert_eq!(l.sections.height(), 40.0);
    rig.wait(1.0);
    rig.drag(flag, flag + vec2(60.0, 0.0), NONE);
    assert_eq!(marker(&rig).start, 7.0);
    // Its pole goes down through the second row, and there it is the marker that moves.
    rig.wait(1.0);
    let pole = rig.in_section_row(7.0, 1) + vec2(1.0, 0.0);
    rig.drag(pole, pole + vec2(60.0, 0.0), NONE);
    assert_eq!(marker(&rig).start, 8.0);
    assert_eq!((span(&rig, "Section 2"), span(&rig, "Section 1")), ((0.0, 8.0), (4.0, 16.0)), "the sections stayed");
}

#[test]
fn a_long_name_is_cut_off_at_the_end_of_its_section() {
    let mut rig = two_sections("section-name-clip");
    rig.name_click(rig.in_sections(1.0));
    rig.key(Key::Backspace, CMD);
    rig.text("A name much longer than the two bars it is given");
    rig.key(Key::Enter, NONE);
    let name = "A name much longer than the two bars it is given";
    let short = rig.section_rect(name);
    let drawn: Vec<egui::Rect> = rig.texts().into_iter().filter(|(_, text)| text == name).map(|(r, _)| r).collect();
    assert_eq!(drawn.len(), 1);
    assert!(drawn[0].right() <= short.right() && drawn[0].left() >= short.left(), "{:?} in {short:?}", drawn[0]);
    // The next one's name starts clear of it.
    assert_eq!(rig.texts_in(rig.section_rect("Section 1").shrink(1.0)), ["Section 1"]);
}

#[test]
fn dragging_a_tempo_point_sideways_moves_it_to_a_bar_and_up_or_down_changes_its_tempo() {
    let mut rig = Rig::with_tempo_point("tempo-drag");
    let on_point = rig.in_tempo(4.0 * 60.0 + 10.0);
    // Two bars later (a bar is 2 s, 120 points), with the tempo untouched.
    rig.drag(on_point, on_point + vec2(250.0, 0.0), NONE);
    assert_eq!(rig.points(), [(1, 120.0, false), (5, 120.0, false)], "to the bar nearest the pointer");
    assert_eq!(rig.app.session().undo_title(), Some("Move tempo change"));
    // Up 20 points is 10 bpm more; the value shows as the point's label while it moves.
    rig.wait(1.0);
    let on_point = rig.in_tempo(8.0 * 60.0 + 10.0);
    rig.press(on_point, NONE);
    rig.move_to(on_point - vec2(0.0, 20.0), NONE);
    assert_eq!(rig.points()[1], (5, 130.0, false), "previewed while the button is down");
    rig.release(on_point - vec2(0.0, 20.0), NONE);
    assert_eq!(rig.points(), [(1, 120.0, false), (5, 130.0, false)]);
    assert_eq!(rig.app.session().undo_title(), Some("Move tempo change"));
    // Both at once, down 10 points and back a bar.
    rig.wait(1.0);
    let on_point = rig.in_tempo(8.0 * 60.0 + 10.0);
    rig.drag(on_point, on_point + vec2(-120.0, 10.0), NONE);
    assert_eq!(rig.points(), [(1, 120.0, false), (4, 125.0, false)]);
    // One undo step each.
    rig.key(Key::Z, CMD);
    assert_eq!(rig.points(), [(1, 120.0, false), (5, 130.0, false)]);
    rig.key(Key::Z, CMD);
    rig.key(Key::Z, CMD);
    assert_eq!(rig.points(), [(1, 120.0, false), (3, 120.0, false)]);
    // The drag was not a click: the playhead stayed where it was.
    assert_eq!(rig.app.session().view().cursor, 0.0);
}

#[test]
fn the_first_tempo_point_takes_a_new_tempo_from_a_drag_but_cannot_move_in_time() {
    let mut rig = Rig::with_tempo_point("tempo-first");
    let on_first = rig.in_tempo(10.0);
    rig.drag(on_first, on_first + vec2(100.0, -10.0), NONE);
    assert_eq!(rig.points(), [(1, 125.0, false), (3, 120.0, false)]);
    assert_eq!(rig.tempo().points()[0].beat, 0.0);
    // A point does not land on another one: it stays where it last was.
    rig.wait(1.0);
    rig.app.session_mut().run("tempo.set", serde_json::json!({ "bpm": 100.0, "at_bar": 5 })).unwrap();
    rig.wait(0.1);
    let before = rig.points();
    let on_point = rig.in_tempo(8.0 * 60.0 + 10.0);
    // Straight onto the bar of the other point (bars are shorter by the tempo of the first).
    let onto = rig.in_tempo((rig.tempo().bar_start_secs(2) * rig.app.layout().pps) as f32 + 10.0);
    rig.press(on_point, NONE);
    rig.move_to(onto, NONE);
    rig.release(onto, NONE);
    assert_eq!(rig.points(), before);
}

#[test]
fn alt_click_on_a_tempo_point_takes_it_round_step_ramp_per_second_and_ramp_per_beat() {
    let mut rig = Rig::with_tempo_point("tempo-ramp-toggle");
    let on_point = rig.in_tempo(4.0 * 60.0 + 10.0);
    let per_second = |rig: &Rig| rig.tempo().points()[1].per_second;
    rig.click(on_point, ALT);
    assert_eq!(rig.points(), [(1, 120.0, false), (3, 120.0, true)]);
    assert!(per_second(&rig), "first the ramp that is even per second");
    assert_eq!(rig.app.session().undo_title(), Some("Set tempo"));
    assert_eq!(rig.app.session().view().cursor, 0.0, "it is not a click on the lane");
    rig.wait(1.0);
    rig.click(on_point, ALT);
    assert_eq!(rig.points(), [(1, 120.0, false), (3, 120.0, true)]);
    assert!(!per_second(&rig), "then the one that is even per beat");
    rig.wait(1.0);
    rig.click(on_point, ALT);
    assert_eq!(rig.points(), [(1, 120.0, false), (3, 120.0, false)]);
    assert!(!per_second(&rig));
    // A signature is not a tempo point: ⌥ still means what it did there.
    assert_eq!(rig.tempo().signatures().len(), 1);
    // Frames draw every kind.
    rig.click(on_point, ALT);
    rig.wait(0.1);
}

#[test]
fn option_adds_a_tempo_point_at_the_bar_and_the_tempo_under_the_pointer() {
    let mut rig = Rig::new("tempo-draw");
    // Points of 120 at the start and 60 at bar 5 give the lane a scale: 60 at the foot, 120 at the top.
    rig.app.session_mut().run("tempo.set", serde_json::json!({ "bpm": 60.0, "at_bar": 5 })).unwrap();
    rig.wait(0.1);
    let undo = rig.app.session().undo_title().map(str::to_string);
    assert_eq!(undo.as_deref(), Some("Set tempo"));
    // Half way up, in bar 3 (the click is nearer to its line than to bar 4's).
    let at = pos2(rig.in_tempo(4.0 * 60.0 + 20.0).x, rig.app.tempo_dot_y(90.0));
    rig.click(at, ALT);
    assert_eq!(rig.points(), [(1, 120.0, false), (3, 90.0, false), (5, 60.0, false)]);
    assert_eq!(rig.app.session().undo_title(), Some("Set tempo"));
    assert_eq!(rig.app.session().view().cursor, 0.0, "the playhead stays");
    rig.key(Key::Z, CMD);
    assert_eq!(rig.points(), [(1, 120.0, false), (5, 60.0, false)]);
    // Nearer the top, a faster tempo; at an existing point nothing is added.
    rig.wait(1.0);
    rig.click(pos2(rig.in_tempo(2.0 * 60.0 + 10.0).x, rig.app.tempo_dot_y(120.0)), ALT);
    assert_eq!(rig.points(), [(1, 120.0, false), (2, 120.0, false), (5, 60.0, false)]);
    rig.wait(1.0);
    rig.click(pos2(rig.in_tempo(2.0 * 60.0 + 10.0).x, rig.app.tempo_dot_y(120.0) + 2.0), ALT);
    assert_eq!(rig.points().len(), 3);
}

#[test]
fn a_value_in_a_lane_opens_selected_so_typing_replaces_it_and_an_arrow_keeps_it() {
    let mut rig = Rig::with_section("lane-selected");
    rig.name_click(rig.in_sections(10.0));
    rig.text("Verse");
    assert_eq!(rig.app.lane_text(), Some("Verse"));
    rig.key(Key::Escape, NONE);
    rig.wait(1.0);
    rig.name_click(rig.in_sections(10.0));
    rig.key(Key::ArrowRight, NONE);
    rig.text("!");
    assert_eq!(rig.app.lane_text(), Some("Section 1!"));
}

#[test]
fn the_four_global_lanes_sit_under_the_ruler_in_order_and_the_tracks_start_below_them() {
    let mut rig = Rig::new("lanes-order");
    assert!(!rig.app.shown_lanes().has(GlobalLane::Key), "Key is hidden until it is wanted");
    show_key_lane(&mut rig);
    let l = rig.app.layout();
    assert_eq!((l.ruler.bottom(), l.sections.bottom()), (l.sections.top(), l.signatures.top()));
    assert_eq!((l.signatures.bottom(), l.keys.bottom(), l.tempo.bottom()), (l.keys.top(), l.tempo.top(), l.lanes.top()));
    assert_eq!((l.sections.height(), l.signatures.height(), l.keys.height(), l.tempo.height()), (20.0, 20.0, 20.0, 44.0));
    for name in ["Sections", "Signature", "Key", "Tempo"] {
        let found = rig.texts().into_iter().find(|(r, text)| text == name && r.right() < l.lanes.left());
        assert!(found.is_some(), "no {name:?} in the header column");
    }
}

#[test]
fn a_signature_is_picked_dragged_and_typed_in_its_own_lane_and_the_tempo_lane_at_the_same_time_does_not_touch_it() {
    let mut rig = with_signature_and_tempo("signature-lane");
    let bars = |rig: &Rig| rig.tempo().signatures().iter().map(|s| (s.bar + 1, s.beats_per_bar, s.beat_unit)).collect::<Vec<_>>();
    assert_eq!(bars(&rig), [(1, 4, 4), (3, 3, 4)]);
    // A click, a drag and a double click in the Tempo lane at bar 3 leave the signature alone.
    let revision = rig.app.session().revision();
    rig.click(rig.in_tempo_at(250.0, 0.9), NONE);
    rig.key(Key::Backspace, NONE);
    rig.wait(1.0);
    rig.drag(rig.in_tempo_at(250.0, 0.9), rig.in_tempo_at(400.0, 0.9), NONE);
    rig.wait(1.0);
    rig.double_click(rig.in_tempo_at(250.0, 0.9));
    assert_eq!(rig.app.lane_text(), None, "no signature is typed in the Tempo lane");
    assert_eq!((bars(&rig), rig.tempo().points().len()), (vec![(1, 4, 4), (3, 3, 4)], 3));
    rig.key(Key::Z, CMD);
    assert!(rig.app.session().revision() >= revision);
    // In its own lane a click picks it, and Backspace removes it.
    rig.wait(1.0);
    rig.click(rig.in_signatures(250.0), NONE);
    rig.key(Key::Backspace, NONE);
    assert_eq!(bars(&rig), [(1, 4, 4)]);
    rig.key(Key::Z, CMD);
    assert_eq!(bars(&rig), [(1, 4, 4), (3, 3, 4)]);
    // A drag carries it to another bar.
    rig.wait(1.0);
    rig.drag(rig.in_signatures(250.0), rig.in_signatures(250.0 + 240.0), NONE);
    assert_eq!(bars(&rig), [(1, 4, 4), (5, 3, 4)]);
    rig.key(Key::Z, CMD);
    // A double click types its value.
    rig.wait(1.0);
    rig.double_click(rig.in_signatures(250.0));
    assert_eq!(rig.app.lane_text(), Some("3/4"));
    rig.key(Key::Backspace, CMD);
    rig.text("6/8");
    rig.key(Key::Enter, NONE);
    assert_eq!(bars(&rig), [(1, 4, 4), (3, 6, 8)]);
    // And on nothing it adds one, at the bar under the pointer (bar 2, from 120 to 240).
    rig.wait(1.0);
    rig.double_click(rig.in_signatures(190.0));
    assert_eq!(rig.app.lane_text(), Some("4/4"));
    rig.key(Key::Backspace, CMD);
    rig.text("7/8");
    rig.key(Key::Enter, NONE);
    assert_eq!(bars(&rig), [(1, 4, 4), (2, 7, 8), (3, 6, 8)]);
}

#[test]
fn a_tempo_point_is_dragged_sideways_and_up_and_down_in_the_tempo_lane_and_half_a_bpm_a_point_at_any_height() {
    let mut rig = with_signature_and_tempo("tempo-lane-drag");
    assert_eq!(rig.points(), [(1, 120.0, false), (5, 60.0, false)]);
    // Sideways to bar 6 (without the point the bars are 90 points wide from bar 5 at 420), and 10 points up.
    let from = rig.in_tempo(420.0 + 4.0);
    rig.drag(from, from + vec2(120.0, -10.0), NONE);
    assert_eq!(rig.points(), [(1, 120.0, false), (6, 65.0, false)]);
    assert_eq!(rig.app.session().undo_title(), Some("Move tempo change"));
    rig.key(Key::Z, CMD);
    // A taller lane changes nothing about that.
    rig.wait(1.0);
    rig.drag(rig.tempo_grip(), rig.tempo_grip() + vec2(0.0, 100.0), NONE);
    rig.wait(1.0);
    let from = rig.in_tempo(420.0 + 4.0);
    rig.drag(from, from + vec2(0.0, 20.0), NONE);
    assert_eq!(rig.points(), [(1, 120.0, false), (5, 50.0, false)]);
}

#[test]
fn dragging_the_lower_edge_of_the_tempo_header_makes_the_lane_taller_and_the_tracks_follow() {
    let mut rig = Rig::with_tracks("tempo-height", &["a", "b"]);
    let before = rig.app.layout();
    rig.drag(rig.tempo_grip(), rig.tempo_grip() + vec2(0.0, 60.0), NONE);
    let after = rig.app.layout();
    assert_eq!(after.tempo.height(), before.tempo.height() + 60.0);
    assert_eq!(after.lanes.top(), before.lanes.top() + 60.0, "the track lanes move down by the same amount");
    assert_eq!(
        (after.ruler.top(), after.sections.top(), after.signatures.top()),
        (before.ruler.top(), before.sections.top(), before.signatures.top())
    );
    assert_eq!(after.signatures.height(), 20.0);
    assert_eq!(rig.app.session().undo_title(), Some("Import audio"), "a view, not an undo step");
    // Items are hit where they are drawn.
    rig.wait(1.0);
    let at = rig.at(2.0, 1, 0.5);
    assert!(at.y > after.lanes.top());
    rig.drag(at, at + vec2(30.0, 0.0), CMD);
    assert!(rig.items(1)[0].start > 0.0 && rig.items(0)[0].start == 0.0);
    // The playhead and the grid run through the lanes: the ruler and the tracks are as far apart as the lanes are tall.
    assert_eq!(after.tempo.bottom(), after.lanes.top());

    // The most and the least.
    rig.wait(1.0);
    rig.drag(rig.tempo_grip(), rig.tempo_grip() + vec2(0.0, 600.0), NONE);
    assert_eq!(rig.app.layout().tempo.height(), 240.0);
    rig.wait(1.0);
    rig.drag(rig.tempo_grip(), rig.tempo_grip() - vec2(0.0, 600.0), NONE);
    assert_eq!(rig.app.layout().tempo.height(), 20.0);
}

#[test]
fn escape_in_a_tempo_height_drag_and_a_double_click_put_the_height_back_and_only_the_header_has_the_grip() {
    let mut rig = Rig::new("tempo-height-reset");
    let default = rig.app.layout().tempo.height();
    let from = rig.tempo_grip();
    rig.press(from, NONE);
    rig.move_to(from + vec2(0.0, 50.0), NONE);
    assert_eq!(rig.app.layout().tempo.height(), default + 50.0);
    rig.key(Key::Escape, NONE);
    assert_eq!(rig.app.layout().tempo.height(), default);
    rig.release(from, NONE);
    assert_eq!(rig.app.layout().tempo.height(), default);

    rig.wait(1.0);
    rig.drag(from, from + vec2(0.0, 50.0), NONE);
    assert_eq!(rig.app.layout().tempo.height(), default + 50.0);
    rig.wait(1.0);
    rig.double_click(rig.tempo_grip());
    assert_eq!(rig.app.layout().tempo.height(), default);

    // Along the lane itself the foot belongs to the points: a drag there does not resize.
    rig.wait(1.0);
    let l = rig.app.layout();
    let foot = pos2(l.tempo.center().x, l.tempo.bottom() - 2.0);
    rig.drag(foot, foot + vec2(0.0, 50.0), NONE);
    assert_eq!(rig.app.layout().tempo.height(), default);
}

#[test]
fn the_height_of_the_tempo_lane_comes_back_when_the_project_is_reopened() {
    let mut rig = Rig::with_tracks("tempo-height-reopen", &["a"]);
    rig.drag(rig.tempo_grip(), rig.tempo_grip() + vec2(0.0, 36.0), NONE);
    let tall = rig.app.layout().tempo.height();
    rig.app.write();
    rig.wait(0.5);
    rig.wait(1.5);
    let store = rig.app.store().unwrap().clone();
    assert!(std::fs::read_to_string(store.view_file()).unwrap().contains("tempo_h"));
    let reopened = Rig::open("tempo-height-reopened", vec![store.dir().to_path_buf()]);
    assert_eq!(reopened.app.layout().tempo.height(), tall);
}

#[test]
fn a_right_click_on_the_empty_signature_lane_and_on_the_empty_tempo_lane_give_their_own_menus() {
    let mut rig = Rig::new("context-lanes");
    rig.right_click(rig.in_signatures(300.0), NONE);
    let ids = rig.menu_ids();
    assert!(ids.contains(&"tempo.set_signature") && !ids.contains(&"tempo.set"), "{ids:?}");
    rig.key(Key::Escape, NONE);
    rig.wait(1.0);
    rig.right_click(rig.in_tempo_at(300.0, 0.8), NONE);
    let ids = rig.menu_ids();
    assert!(ids.contains(&"tempo.set") && !ids.contains(&"tempo.set_signature"), "{ids:?}");
    rig.key(Key::Escape, NONE);
}

/// Shows the Key lane, hidden by default, from the palette.
fn show_key_lane(rig: &mut Rig) {
    rig.palette("Show or hide a global lane", &["key"]);
    assert!(rig.app.shown_lanes().has(GlobalLane::Key));
}

/// The key changes as "bar name", bars counted from 1.
fn keys(rig: &Rig) -> Vec<String> {
    let project = rig.app.session().project();
    project.props.keys.iter().map(|c| format!("{} {}", c.bar + 1, c.key.name())).collect()
}

#[test]
fn a_double_click_in_the_key_lane_adds_or_edits_a_key_change_typed_as_root_and_scale() {
    let mut rig = Rig::new("key-edit");
    show_key_lane(&mut rig);
    // Bars are 120 points wide: the third begins at 240.
    rig.double_click(rig.in_keys(240.0 + 30.0));
    assert_eq!(rig.app.lane_text(), Some("C Major"), "one to start from");
    rig.key(Key::Backspace, CMD);
    rig.text("a minor");
    rig.key(Key::Enter, NONE);
    assert_eq!(keys(&rig), ["3 A Minor"]);
    assert_eq!(rig.app.session().undo_title(), Some("Set the key"));
    let labels = rig.texts_in(rig.app.layout().keys);
    assert_eq!(labels, ["A Minor"], "drawn at its bar");
    // A root alone keeps the scale in force; on the mark itself it changes that change.
    rig.wait(1.0);
    rig.double_click(rig.in_keys(600.0 + 30.0));
    assert_eq!(rig.app.lane_text(), Some("A Minor"), "prefilled with the key in force");
    rig.key(Key::Backspace, CMD);
    rig.text("E");
    rig.key(Key::Enter, NONE);
    rig.wait(1.0);
    rig.double_click(rig.in_keys(240.0 + 10.0));
    rig.key(Key::Backspace, CMD);
    rig.text("F# lydian");
    rig.key(Key::Enter, NONE);
    assert_eq!(keys(&rig), ["3 F# Lydian", "6 E Minor"]);
    // Nonsense is refused and says how a key is written.
    rig.wait(1.0);
    rig.double_click(rig.in_keys(840.0 + 30.0));
    rig.key(Key::Backspace, CMD);
    rig.text("loud");
    rig.key(Key::Enter, NONE);
    assert_eq!(keys(&rig).len(), 2);
    assert!(rig.app.message().contains("is not a key"), "{}", rig.app.message());
    rig.look_at("lanes", {
        let l = rig.app.layout();
        eframe::egui::Rect::from_min_max(pos2(0.0, l.sections.top()), pos2(l.lanes.left() + 900.0, l.tempo.bottom()))
    });
}

#[test]
fn a_key_change_is_carried_to_another_bar_copied_with_alt_and_removed_with_backspace() {
    let mut rig = Rig::new("key-carry");
    show_key_lane(&mut rig);
    for (root, bar) in [("A", 1), ("E", 4)] {
        rig.app.session_mut().run("key.set", serde_json::json!({ "root": root, "scale": "minor", "at_bar": bar })).unwrap();
    }
    rig.frame(vec![], NONE);
    // The fourth bar begins at 360: carried two bars on.
    rig.drag(rig.in_keys(365.0), rig.in_keys(365.0 + 245.0), NONE);
    assert_eq!(keys(&rig), ["1 A Minor", "6 E Minor"]);
    assert_eq!(rig.app.session().undo_title(), Some("Move key change"));
    // With ⌥ a copy goes and the change stays.
    rig.wait(1.0);
    rig.drag(rig.in_keys(5.0), rig.in_keys(5.0 + 240.0), ALT);
    assert_eq!(keys(&rig), ["1 A Minor", "3 A Minor", "6 E Minor"]);
    // Backspace removes the one carried last; a click picks another.
    rig.key(Key::Backspace, NONE);
    assert_eq!(keys(&rig), ["1 A Minor", "6 E Minor"]);
    rig.wait(1.0);
    rig.click(rig.in_keys(605.0), NONE);
    rig.key(Key::Backspace, NONE);
    assert_eq!(keys(&rig), ["1 A Minor"]);
}

/// The names of the global lanes shown.
fn shown_lanes(rig: &Rig) -> Vec<&'static str> {
    GlobalLane::ALL.into_iter().filter(|lane| rig.app.shown_lanes().has(*lane)).map(GlobalLane::title).collect()
}

/// The names written in the header column left of the global lanes, top to bottom.
fn lane_labels(rig: &Rig) -> Vec<String> {
    let l = rig.app.layout();
    let column = egui::Rect::from_min_max(pos2(0.0, l.ruler.bottom()), pos2(l.lanes.left() - 1.0, l.lanes.top() - 1.0));
    rig.texts_in(column)
}

#[test]
fn each_global_lane_hides_on_its_own_and_control_g_hides_them_all_and_brings_back_those_shown() {
    let mut rig = with_signature_and_tempo("lanes-hiding");
    assert_eq!(shown_lanes(&rig), ["Sections", "Signature", "Tempo"]);
    assert_eq!(lane_labels(&rig), ["Sections", "Signature", "Tempo"]);
    assert_eq!(rig.app.layout().keys.height(), 0.0, "a hidden lane has no height");
    let corner = rig.app.layout().hidden_lanes.expect("the corner says lanes are hidden");
    assert_eq!(rig.texts_in(corner), ["2 global lanes hidden ▾"], "Key and Comments");

    // ⌃G hides them all: the tracks start under the ruler, their headers with them.
    let undo = rig.undo_title();
    rig.key(Key::G, CTRL);
    let l = rig.app.layout();
    assert_eq!(shown_lanes(&rig), [] as [&str; 0]);
    assert_eq!(l.lanes.top(), l.ruler.bottom());
    assert_eq!(rig.head(0).rect.top(), rig.at(0.0, 0, 0.0).y, "the header lines up with its lane");
    assert!(lane_labels(&rig).is_empty());
    assert_eq!(rig.texts_in(l.hidden_lanes.unwrap()), ["5 global lanes hidden ▾"]);
    assert_eq!(rig.undo_title(), undo, "a change of the view, no undo step");
    // ⌃G again brings back those it hid.
    rig.key(Key::G, CTRL);
    assert_eq!(shown_lanes(&rig), ["Sections", "Signature", "Tempo"]);

    // One lane by its name from the palette: the lanes under it move up.
    let tempo_top = rig.app.layout().tempo.top();
    rig.palette("Show or hide a global lane", &["signature"]);
    assert_eq!(shown_lanes(&rig), ["Sections", "Tempo"]);
    let l = rig.app.layout();
    assert_eq!((l.tempo.top(), l.sections.bottom()), (tempo_top - 20.0, l.tempo.top()));
    assert_eq!(lane_labels(&rig), ["Sections", "Tempo"]);
    assert_eq!(rig.head(0).rect.top(), rig.at(0.0, 0, 0.0).y);
    // A press where the Signature lane was is one in the Tempo lane now.
    rig.double_click(pos2(l.lanes.left() + 270.0, l.tempo.top() + 6.0));
    assert_eq!(rig.tempo().points().len(), 3, "a tempo point was added, no signature field opened");
    assert_eq!(rig.app.lane_text(), None);
    rig.key(Key::G, CTRL);
    rig.key(Key::G, CTRL);
    assert_eq!(shown_lanes(&rig), ["Sections", "Tempo"], "⌃G brings back what was shown, not the default");
    // Hidden and shown again with ⌃G gone round: it remembers only until a lane is toggled.
    rig.key(Key::G, CTRL);
    rig.palette("Show or hide a global lane", &["key"]);
    assert_eq!(shown_lanes(&rig), ["Key"]);
    rig.key(Key::G, CTRL);
    rig.key(Key::G, CTRL);
    assert_eq!(shown_lanes(&rig), ["Key"]);
}

#[test]
fn the_eye_on_a_lanes_label_the_right_click_on_the_labels_and_the_corner_show_and_hide_lanes() {
    let mut rig = Rig::new("lanes-eyes");
    // The eye on the Tempo lane's label hides it.
    let eye = |rig: &Rig, lane: GlobalLane| rig.app.layout().lane_eyes.into_iter().find(|(l, _)| *l == lane).map(|(_, r)| r);
    let tempo = eye(&rig, GlobalLane::Tempo).expect("the Tempo lane has an eye");
    rig.move_to(tempo.center(), NONE);
    rig.click(tempo.center(), NONE);
    assert_eq!(shown_lanes(&rig), ["Sections", "Signature"]);
    assert!(eye(&rig, GlobalLane::Tempo).is_none());

    // A right click on the labels lists the five with ticks, and ⌃G.
    let sections = rig.app.layout().sections;
    rig.right_click(pos2(sections.left() - 100.0, sections.center().y), NONE);
    assert_eq!(rig.menu_ids(), ["view.toggle_lane"; 5].into_iter().chain(["view.toggle_global_lanes"]).collect::<Vec<_>>());
    let lines: Vec<_> = (rig.app.context_menu().unwrap().into_iter())
        .filter_map(|line| match line {
            moody_ui::MenuItem::Action { title, shortcut, .. } => Some((title, shortcut)),
            _ => None,
        })
        .collect();
    let line = |title: &str, key: Option<&str>| (title.to_string(), key.map(str::to_string));
    let ticked = ["✓ Sections", "Comments", "✓ Signature", "Key", "Tempo"].map(|title| line(title, None));
    assert_eq!(lines, [ticked.as_slice(), &[line("Hide all global lanes", Some(crate::rig::keys("⌃G").as_str()))]].concat());
    rig.choose("Key");
    assert_eq!(shown_lanes(&rig), ["Sections", "Signature", "Key"]);
    assert!(rig.app.context_menu().is_none());

    // The corner above the headers says how many are hidden; a click there lists them too.
    let corner = rig.app.layout().hidden_lanes.expect("lanes are hidden");
    assert_eq!(rig.texts_in(corner), ["2 global lanes hidden ▾"], "Comments and Tempo");
    rig.click(corner.center(), NONE);
    assert!(rig.app.context_menu_rect().unwrap().top() >= corner.bottom(), "the list hangs under the corner");
    rig.choose("Tempo");
    assert_eq!(shown_lanes(&rig), ["Sections", "Signature", "Key", "Tempo"]);
    rig.click(rig.app.layout().hidden_lanes.unwrap().center(), NONE);
    rig.choose("Comments");
    assert_eq!(shown_lanes(&rig), ["Sections", "Comments", "Signature", "Key", "Tempo"]);
    assert!(rig.app.layout().hidden_lanes.is_none(), "nothing hidden, nothing said");
    // ⌃G hides all; the list then offers to show them.
    rig.key(Key::G, CTRL);
    rig.click(rig.app.layout().hidden_lanes.unwrap().center(), NONE);
    rig.choose("Show the global lanes");
    assert_eq!(shown_lanes(&rig), ["Sections", "Comments", "Signature", "Key", "Tempo"]);
}

#[test]
fn a_hidden_lanes_signature_and_tempo_changes_are_written_beside_their_bar_in_the_ruler() {
    let mut rig = with_signature_and_tempo("lanes-ruler-marks");
    let ruler = |rig: &Rig| rig.texts_in(rig.app.layout().ruler);
    assert!(!ruler(&rig).iter().any(|text| text.contains("3/4")), "{:?}", ruler(&rig));
    rig.palette("Show or hide a global lane", &["signature"]);
    // The signature at bar 3; the tempo point at bar 5 is in its own lane still.
    let marks = ruler(&rig);
    assert!(marks.contains(&"3/4".to_string()), "{marks:?}");
    assert!(!marks.iter().any(|text| text.contains("♩")), "{marks:?}");
    rig.key(Key::G, CTRL);
    let marks = ruler(&rig);
    assert!(marks.contains(&"3/4".to_string()) && marks.contains(&"♩60".to_string()), "{marks:?}");
    // Beside the bar's number, after it.
    let texts = rig.texts();
    let at = |want: &str| texts.iter().find(|(r, text)| text == want && rig.app.layout().ruler.contains_rect(*r)).unwrap().0;
    assert!(at("3/4").left() > at("3").right() && (at("3/4").center().y - at("3").center().y).abs() < 3.0);
}

#[test]
fn which_global_lanes_are_shown_is_kept_with_the_view() {
    let mut rig = Rig::new("lanes-kept");
    rig.wait(1.5);
    let store = rig.app.store().expect("the project is kept").clone();
    rig.palette("Show or hide a global lane", &["sections"]);
    rig.palette("Show or hide a global lane", &["key"]);
    rig.wait(1.5);
    drop(rig);
    let reopened = Rig::open("lanes-kept", vec![store.dir().to_path_buf()]);
    assert_eq!(shown_lanes(&reopened), ["Signature", "Key", "Tempo"]);
}

#[test]
fn a_range_drawn_in_the_ruler_snaps_to_the_grid_and_to_an_items_edge_only_on_its_track() {
    let mut rig = Rig::new("range-ruler-grid");
    // The second track's item ends off the grid.
    let id = rig.items(1)[0].id;
    let session = rig.app.session_mut();
    session.view_mut().selection.items = [id].into();
    session.run("item.trim_by", serde_json::json!({ "end": -0.37 })).unwrap();
    session.view_mut().selection.items.clear();
    rig.frame(vec![], NONE);
    let edge = rig.items(1)[0].end();
    assert!((edge - 3.63).abs() < 1e-6);
    let lower = 0.65;
    // Inside the ruler the item's edge is not reached for: the end is on the grid.
    rig.drag(rig.on_ruler(1.0, lower), rig.on_ruler(edge, lower), NONE);
    let (start, end) = range(&rig).unwrap();
    assert!((start - 1.0).abs() < 1e-3 && (end - edge).abs() > 1e-3, "{:?}", range(&rig));
    let clear = |rig: &mut Rig| rig.app.session_mut().view_mut().range = None;
    clear(&mut rig);
    // Down on the track whose item ends there, the end is drawn to the edge.
    rig.drag(rig.on_ruler(1.0, lower), rig.at(edge + 0.01, 1, 0.5), NONE);
    assert!(near(range(&rig), Some((1.0, edge))), "{:?}", range(&rig));
    clear(&mut rig);
    // On the other track, which has no edge there, it is the grid again.
    rig.drag(rig.on_ruler(1.0, lower), rig.at(edge + 0.01, 0, 0.5), NONE);
    assert!((range(&rig).unwrap().1 - edge).abs() > 1e-3, "{:?}", range(&rig));
    clear(&mut rig);
    // A flag dragged down onto the track is drawn there too.
    rig.drag(rig.on_ruler(1.0, lower), rig.on_ruler(3.0, lower), NONE);
    rig.drag(rig.on_ruler(3.0, lower), rig.at(edge - 0.01, 1, 0.5), NONE);
    assert!(near(range(&rig), Some((1.0, edge))), "{:?}", range(&rig));
}
