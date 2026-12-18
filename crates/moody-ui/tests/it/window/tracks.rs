//! Track headers: names, buttons, the track selection, reordering, folders and heights.

use super::*;

#[test]
fn a_long_track_name_is_drawn_in_full_at_the_default_height() {
    let mut rig = Rig::with_tracks("header-long", &["Kick"]);
    rig.click(rig.header(0, 0.5), NONE);
    rig.app.session_mut().run("track.rename", serde_json::json!({ "name": "Backing Vocals" })).unwrap();
    rig.frame(vec![], NONE);
    let head = rig.head(0);
    assert!(head.two_lines);
    let name = rig.output.shapes.iter().find_map(|c| match &c.shape {
        egui::Shape::Text(t) if t.galley.text() == "Backing Vocals" => Some(t.clone()),
        _ => None,
    });
    let name = name.expect("the name is drawn");
    assert!(!name.galley.elided, "the name is cut short");
    assert!(name.visual_bounding_rect().right() <= head.buttons[0].left());
    // Under it, the line of buttons, from the fx to the automation's icon: drawings, but
    // for the input of the track, armed by being selected.
    let line = egui::Rect::from_min_max(head.fx.unwrap().min, head.auto_rows.unwrap().max);
    assert_eq!(rig.texts_in(line), ["1"]);
    assert!(line.contains_rect(head.input.unwrap()) && line.contains_rect(head.monitor.unwrap()), "{head:?}");
    assert!(line.top() > name.visual_bounding_rect().bottom());
}

#[test]
fn a_squeezed_row_shows_only_its_first_line_and_its_second_cannot_be_clicked() {
    let mut rig = Rig::with_tracks("header-squeezed", &["Kick", "Bass"]);
    let (was, h) = (rig.head(0), rig.app.layout().track_h);
    rig.drag(rig.grip(0), rig.grip(0) - vec2(0.0, h - 40.0), NONE);
    let head = rig.head(0);
    assert_eq!(head.rect.height(), 39.0, "{head:?}");
    assert!(!head.two_lines && head.fx.is_none() && head.io.is_none() && head.auto_rows.is_none());
    let header = rig.row_rect(0).with_max_x(rig.app.layout().lanes.left());
    // In any order: the name and the buttons are a point apart in height, on one line.
    let mut texts = rig.texts_in(header);
    texts.sort();
    assert_eq!(texts, ["M", "R", "S", "header-squeezed-Kick"]);
    // Where the second line was is now the next row, or nothing of this one.
    rig.click(was.io.unwrap().center(), NONE);
    assert!(rig.app.io_list_layout().is_none());
    rig.click(was.fx.unwrap().center(), NONE);
    assert!(rig.app.fx_list_layout().is_none());
    // The pan and the level are of the first line: they stay, in their columns, and the
    // line that is now alone moves to the middle of the row.
    let (pan, was_pan) = (head.pan.unwrap(), was.pan.unwrap());
    assert_eq!((pan.x_range(), head.level.x_range()), (was_pan.x_range(), was.level.x_range()));
    assert_eq!((pan.top() - head.rect.top(), head.level.top() - head.rect.top()), (10.0, 11.0));
    let pan = pan.center();
    rig.drag(pan, pan - vec2(13.0, 0.0), NONE);
    assert!((pan_of(&rig, 0) + 0.5).abs() < 0.01, "{}", pan_of(&rig, 0));
    assert!(rig.head(1).two_lines, "the other track keeps its height");
}

fn pan_of(rig: &Rig, row: usize) -> f64 {
    rig.tracks()[row].props.pan
}

#[test]
fn dragging_the_pan_of_a_header_pans_its_track_as_one_undo_step_and_the_strip_says_the_same() {
    let mut rig = Rig::with_tracks("header-pan", &["a", "b"]);
    let (pan, value) = (rig.head(0).pan.unwrap(), rig.head(0).value.unwrap());
    // A knob alone: its position is said where the level's value is, under the level, while
    // the pointer is on it or it is dragged.
    assert_eq!(rig.texts_in(pan.union(value)), Vec::<String>::new());
    // As far as on the mixer strip: 13 points left, or up, are half the way to hard left.
    rig.press(pan.center(), NONE);
    rig.move_to(pan.center() - vec2(6.0, 0.0), NONE);
    rig.move_to(pan.center() - vec2(13.0, 0.0), NONE);
    assert_eq!(rig.texts_in(value), ["L50"], "it says where it is while it is dragged");
    rig.release(pan.center() - vec2(13.0, 0.0), NONE);
    assert!((pan_of(&rig, 0) + 0.5).abs() < 0.01, "{}", pan_of(&rig, 0));
    assert_eq!(pan_of(&rig, 1), 0.0);
    assert_eq!(rig.undo_title(), Some("Set track pan".into()));
    // Under the pointer it says it too, in the strip's words; and the strip says the same.
    rig.move_to(pan.center(), NONE);
    assert_eq!(rig.texts_in(value), ["L50"]);
    rig.open_mixer();
    assert!(rig.texts_in(rig.strip(0).pan.unwrap()).contains(&"L50".to_string()));
    rig.key(Key::Z, CMD);
    assert_eq!(pan_of(&rig, 0), 0.0, "the drag was one step");
    assert_ne!(rig.undo_title(), Some("Set track pan".into()));
}

#[test]
fn shift_makes_the_drag_of_a_headers_pan_ten_times_finer() {
    let mut rig = Rig::with_tracks("header-pan-fine", &["a"]);
    let pan = rig.head(0).pan.unwrap().center();
    rig.drag(pan, pan + vec2(13.0, 0.0), SHIFT);
    assert!((pan_of(&rig, 0) - 0.05).abs() < 0.001, "{}", pan_of(&rig, 0));
    assert_eq!(rig.selected_tracks(), 1, "⇧ on the pan selects no range of tracks");
}

#[test]
fn shift_pressed_while_dragging_a_headers_pan_makes_the_rest_finer_and_keeps_what_was_dragged() {
    let mut rig = Rig::with_tracks("header-pan-shift-mid-drag", &["a"]);
    let pan = rig.head(0).pan.unwrap().center();
    rig.press(pan, NONE);
    rig.move_to(pan + vec2(13.0, 0.0), NONE);
    rig.move_to(pan + vec2(13.0, 0.0), SHIFT);
    assert!((pan_of(&rig, 0) - 0.5).abs() < 0.001, "no jump when ⇧ goes down: {}", pan_of(&rig, 0));
    rig.move_to(pan + vec2(26.0, 0.0), SHIFT);
    rig.release(pan + vec2(26.0, 0.0), SHIFT);
    assert!((pan_of(&rig, 0) - 0.55).abs() < 0.001, "{}", pan_of(&rig, 0));
}

#[test]
fn a_double_click_on_a_headers_pan_centres_it_and_a_single_click_changes_nothing() {
    let mut rig = Rig::with_tracks("header-pan-centre", &["a"]);
    rig.on_track(0, "track.set_pan", serde_json::json!({ "pan": 0.7 }));
    let pan = rig.head(0).pan.unwrap().center();
    rig.click(pan, NONE);
    assert_eq!(pan_of(&rig, 0), 0.7);
    rig.wait(1.0);
    rig.double_click(pan);
    assert_eq!(pan_of(&rig, 0), 0.0);
    rig.key(Key::Z, CMD);
    assert_eq!(pan_of(&rig, 0), 0.7);
    // The click left no step of its own: the next one back is the 0.7 itself.
    rig.key(Key::Z, CMD);
    assert_eq!(pan_of(&rig, 0), 0.0);
}

#[test]
fn the_pan_of_a_header_works_on_its_own_track_alone_among_several_selected() {
    let mut rig = Rig::with_tracks("header-pan-alone", &["left", "right"]);
    let ids = rig.track_ids();
    rig.on_track(1, "track.set_pan", serde_json::json!({ "pan": 1.0 }));
    rig.click(rig.header(0, 0.5), NONE);
    rig.click(rig.header(1, 0.5), SHIFT);
    assert_eq!(rig.selected_tracks(), 2);
    // Two guitars, one each side: the one dragged goes, the other stays where it was put.
    let pan = rig.head(0).pan.unwrap().center();
    rig.drag(pan, pan - vec2(26.0, 0.0), NONE);
    assert_eq!((pan_of(&rig, 0), pan_of(&rig, 1)), (-1.0, 1.0));
    assert_eq!(rig.selected_track_ids(), [ids[0]], "as the strip's pan, it selects its track");
    // The double click too.
    rig.click(rig.header(1, 0.5), SHIFT);
    rig.wait(1.0);
    rig.double_click(pan);
    assert_eq!((pan_of(&rig, 0), pan_of(&rig, 1)), (0.0, 1.0));
}

#[test]
fn escape_during_a_drag_of_a_headers_pan_puts_it_back() {
    let mut rig = Rig::with_tracks("header-pan-escape", &["a"]);
    let pan = rig.head(0).pan.unwrap().center();
    rig.press(pan, NONE);
    rig.move_to(pan + vec2(20.0, 0.0), NONE);
    assert!(pan_of(&rig, 0) > 0.5);
    rig.key(Key::Escape, NONE);
    rig.release(pan + vec2(20.0, 0.0), NONE);
    assert_eq!(pan_of(&rig, 0), 0.0);
    assert_ne!(rig.undo_title(), Some("Set track pan".into()));
}

#[test]
fn a_folder_and_a_track_with_takes_and_automation_keep_the_pan_on_their_first_line() {
    let mut rig = Rig::with_tracks("header-pan-room", &["a", "b"]);
    // The pan is on line 1 between R and the level, whatever the lines under it hold.
    rig.record(0, 1.0, 3.0);
    rig.automate(0, "gain");
    let head = rig.head(0);
    assert!(head.takes.is_some() && head.automation.is_some(), "{head:?}");
    let (pan, mode) = (head.pan.expect("the pan has room"), head.automation.unwrap());
    assert!(head.arm.unwrap().right() < pan.left() && pan.right() < head.level.left(), "{head:?}");
    assert!(pan.bottom() < mode.top() && pan.bottom() < head.takes.unwrap().top(), "{head:?}");
    // A plain track has it in the same place.
    let plain = rig.head(1);
    assert_eq!((plain.pan.unwrap().left(), plain.pan.unwrap().right()), (pan.left(), pan.right()));
    // A folder pans what plays through it. Inside it the name has a step less room, and the
    // pan stays in its column.
    let ids = rig.track_ids();
    rig.press(rig.header(0, 0.5), NONE);
    rig.move_to(rig.header(0, 0.9), NONE);
    rig.move_to(rig.header(1, 0.5), NONE);
    rig.release(rig.header(1, 0.5), NONE);
    assert_eq!(rig.parent_of(ids[0]), Parent::Track(ids[1]));
    let (folder, inside) = (rig.head(0), rig.head(1));
    assert_eq!((folder.track, inside.track), (ids[1], ids[0]));
    assert!(folder.as_one.is_some() && folder.pan.is_some());
    assert_eq!(inside.pan.map(|r| r.left()), folder.pan.map(|r| r.left()), "{inside:?}");
    assert!(inside.automation.is_some() && inside.takes.is_some(), "{inside:?}");
    let pan = folder.pan.unwrap().center();
    rig.drag(pan, pan + vec2(26.0, 0.0), NONE);
    let folder = rig.app.session().project().track(ids[1]).unwrap().props.pan;
    assert_eq!(folder, 1.0);
}

#[test]
fn the_pan_of_a_header_shows_where_its_automation_has_it_and_stays_there_when_dragged() {
    let mut rig = Rig::with_tracks("header-pan-automated", &["a"]);
    let lane = rig.automate(0, "pan");
    let point = serde_json::json!({ "lane": lane.to_string(), "seconds": 0.0, "value": -0.3 });
    rig.app.session_mut().run("automation.add_point", point).unwrap();
    rig.frame(vec![], NONE);
    let (pan, value) = (rig.head(0).pan.unwrap(), rig.head(0).value.unwrap());
    rig.move_to(pan.center(), NONE);
    assert_eq!(rig.texts_in(value), ["L30"]);
    // Not playing, the lane has the say, as on the strip: the drag changes nothing.
    rig.drag(pan.center(), pan.center() + vec2(13.0, 0.0), NONE);
    rig.move_to(pan.center(), NONE);
    assert_eq!(pan_of(&rig, 0), 0.0);
    assert_eq!(rig.texts_in(value), ["L30"]);
    assert!(rig.app.message().contains("follows its automation"), "{}", rig.app.message());
}

#[test]
fn header_buttons_and_track_keys() {
    let mut rig = Rig::new("headers");
    // Mute, solo and arm sit at the right of the header, in that order.
    let button =
        |rig: &Rig, n: usize, row: usize| if n == 2 { rig.head(row).arm.unwrap() } else { rig.head(row).buttons[n] }.center();
    rig.click(button(&rig, 0, 1), NONE);
    rig.click(button(&rig, 1, 0), NONE);
    rig.click(button(&rig, 2, 0), NONE);
    let state: Vec<(bool, bool, bool)> = rig.tracks().iter().map(|t| (t.props.mute, t.props.solo, t.props.armed)).collect();
    // Solo selected its track, which armed it; its R then disarmed it.
    assert_eq!(state, [(false, true, false), (true, false, false)]);

    // ⌘T adds a track below the selected one.
    rig.click(rig.header(0, 0.5), NONE);
    rig.key(Key::T, CMD);
    let names: Vec<&str> = rig.tracks().iter().map(|t| t.props.name.as_str()).collect();
    assert_eq!(names, ["headers-one", "Track 3", "headers-two"]);
}

#[test]
fn double_clicking_a_track_name_edits_it_in_place() {
    let mut rig = Rig::new("rename");
    rig.click(rig.name_of(1), NONE);
    assert_eq!(rig.app.renaming(), None, "one click only selects");
    rig.click(rig.name_of(1), NONE);
    assert_eq!(rig.app.renaming(), Some("rename-two"));

    // Typing goes to the name: M and ⌘⇧D would otherwise mute and duplicate.
    rig.key(Key::M, NONE);
    rig.key(Key::D, Modifiers { shift: true, ..CMD });
    assert_eq!(rig.tracks().len(), 2);
    rig.key(Key::Backspace, CMD);
    rig.text("Lead");
    rig.frame(vec![Event::Paste(" vox\n".into())], NONE);
    rig.key(Key::Backspace, NONE);
    assert_eq!(rig.app.renaming(), Some("Lead vo"));
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.renaming(), None);
    assert_eq!(rig.track_names(), ["rename-one", "Lead vo"]);
    assert_eq!(rig.app.session().undo_title(), Some("Rename tracks"));
    assert!(rig.tracks().iter().all(|t| !t.props.mute));

    rig.key(Key::Z, CMD);
    assert_eq!(rig.track_names(), ["rename-one", "rename-two"]);
}

#[test]
fn escape_cancels_a_rename_and_a_click_elsewhere_commits_it() {
    let mut rig = Rig::new("rename-end");
    rig.click(rig.name_of(0), NONE);
    rig.click(rig.name_of(0), NONE);
    rig.text("X");
    rig.key(Key::Escape, NONE);
    assert_eq!((rig.app.renaming(), rig.track_names()[0].as_str()), (None, "rename-end-one"));
    assert_eq!(rig.app.session().undo_title(), Some("Import audio"));

    rig.wait(1.0);
    rig.click(rig.name_of(0), NONE);
    rig.click(rig.name_of(0), NONE);
    rig.key(Key::Backspace, CMD);
    rig.text("Drums");
    rig.click(rig.at(6.0, 1, 0.6), NONE);
    assert_eq!(rig.app.renaming(), None);
    assert_eq!(rig.track_names()[0], "Drums");

    // An empty name is not a name: the old one stays.
    rig.wait(1.0);
    rig.click(rig.name_of(0), NONE);
    rig.click(rig.name_of(0), NONE);
    rig.key(Key::Backspace, CMD);
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.track_names()[0], "Drums");
    assert_eq!(rig.app.message(), "");
}

#[test]
fn two_clicks_on_different_tracks_do_not_edit() {
    let mut rig = Rig::new("rename-two-tracks");
    rig.click(rig.name_of(0), NONE);
    rig.click(rig.name_of(1), NONE);
    assert_eq!(rig.app.renaming(), None);
}

#[test]
fn shift_and_cmd_click_extend_and_toggle_the_track_selection() {
    let mut rig = Rig::new("track-select");
    rig.click(rig.name_of(0), NONE);
    assert_eq!(rig.selected_tracks(), 1);
    rig.click(rig.name_of(1), SHIFT);
    assert_eq!(rig.selected_tracks(), 2);
    rig.click(rig.name_of(0), CMD);
    assert_eq!(rig.selected_tracks(), 1, "⌘ takes one out");
    rig.click(rig.name_of(0), CMD);
    assert_eq!(rig.selected_tracks(), 2, "and puts it back");
    assert_eq!(rig.app.renaming(), None);

    // A header button works on every selected track.
    let mute = rig.head(0).buttons[0].center();
    rig.click(mute, NONE);
    assert!(rig.tracks().iter().all(|t| t.props.mute));
    rig.click(rig.name_of(1), NONE);
    assert_eq!(rig.selected_tracks(), 1);
}

#[test]
fn cmd_shift_d_duplicates_the_selected_tracks_without_their_items() {
    let mut rig = Rig::new("dup-empty");
    rig.click(rig.name_of(0), NONE);
    rig.key(Key::D, Modifiers { shift: true, ..CMD });
    assert_eq!(rig.track_names(), ["dup-empty-one", "dup-empty-one", "dup-empty-two"]);
    assert_eq!((rig.items(0).len(), rig.items(1).len(), rig.items(2).len()), (1, 0, 1));
    assert_eq!(rig.app.session().undo_title(), Some("Duplicate track without content"));
    assert_eq!(rig.app.session().view().selection.tracks, [rig.tracks()[1].id].into());
    assert_eq!(rig.app.shortcut("track.duplicate_empty").as_deref(), Some(keys("⇧⌘D").as_str()));
    // ⌘D is still the items' duplicate.
    assert_eq!(rig.app.shortcut("item.duplicate").as_deref(), Some(keys("⌘D").as_str()));
    rig.key(Key::Z, CMD);
    assert_eq!(rig.tracks().len(), 2);
}

#[test]
fn dragging_a_header_onto_the_middle_of_another_makes_it_a_child() {
    let mut rig = Rig::with_tracks("folder-drop", &["a", "b"]);
    let ids = rig.track_ids();
    // Nothing changes until the drop.
    rig.press(rig.header(0, 0.5), NONE);
    rig.move_to(rig.header(0, 0.9), NONE);
    rig.move_to(rig.header(1, 0.5), NONE);
    assert!(matches!(rig.parent_of(ids[0]), Parent::Root));
    rig.release(rig.header(1, 0.5), NONE);
    assert_eq!(rig.parent_of(ids[0]), Parent::Track(ids[1]));
    assert_eq!(rig.app.session().undo_title(), Some("Move tracks to a place"));
    assert_eq!(rig.selected_track_ids(), [ids[0]]);

    rig.key(Key::Z, CMD);
    assert!(matches!(rig.parent_of(ids[0]), Parent::Root));
    // Dropped back on itself, or let go after Escape, it stays where it was.
    rig.drag(rig.header(0, 0.5), rig.header(0, 0.4), NONE);
    assert!(matches!(rig.parent_of(ids[0]), Parent::Root));
    rig.press(rig.header(0, 0.5), NONE);
    rig.move_to(rig.header(1, 0.5), NONE);
    rig.key(Key::Escape, NONE);
    rig.release(rig.header(1, 0.5), NONE);
    assert!(matches!(rig.parent_of(ids[0]), Parent::Root));
}

#[test]
fn dragging_a_header_between_two_others_reorders_the_tracks() {
    let mut rig = Rig::with_tracks("folder-order", &["a", "b", "c"]);
    let ids = rig.track_ids();
    rig.drag(rig.header(0, 0.5), rig.header(1, 0.9), NONE);
    assert_eq!(rig.track_ids(), [ids[1], ids[0], ids[2]]);
    // To the very top: the upper edge of the first row. And to the very end: below them.
    rig.drag(rig.header(2, 0.5), rig.header(0, 0.1), NONE);
    assert_eq!(rig.track_ids(), [ids[2], ids[1], ids[0]]);
    rig.drag(rig.header(0, 0.5), rig.header(2, 0.95), NONE);
    assert_eq!(rig.track_ids(), [ids[1], ids[0], ids[2]]);
    rig.drag(rig.header(0, 0.5), rig.header(5, 0.5), NONE);
    assert_eq!(rig.track_ids(), [ids[0], ids[2], ids[1]]);
    assert!(rig.track_ids().iter().all(|id| matches!(rig.parent_of(*id), Parent::Root)));
}

#[test]
fn a_click_on_a_header_without_moving_still_selects() {
    let mut rig = Rig::with_tracks("folder-click", &["a", "b"]);
    let ids = rig.track_ids();
    rig.click(rig.header(1, 0.5), NONE);
    assert_eq!(rig.selected_track_ids(), [ids[1]]);
    rig.click(rig.header(0, 0.5), SHIFT);
    assert_eq!(rig.selected_track_ids().len(), 2);
    // A small wobble is still a click.
    rig.drag(rig.header(0, 0.5), rig.header(0, 0.5) + vec2(0.0, 2.0), NONE);
    assert_eq!(rig.track_ids(), ids);
    assert_eq!(rig.selected_track_ids(), [ids[0]]);
}

#[test]
fn folding_a_folder_hides_its_children_and_the_rows_below_still_hit() {
    let mut rig = Rig::with_tracks("folder-fold", &["a", "b", "c"]);
    let ids = rig.track_ids();
    rig.drag(rig.header(2, 0.5), rig.header(0, 0.5), NONE);
    assert_eq!(rig.parent_of(ids[2]), Parent::Track(ids[0]));
    // Shown: a, c (in a), b.
    rig.click(rig.header(2, 0.5), NONE);
    assert_eq!(rig.selected_track_ids(), [ids[1]]);

    rig.click(rig.triangle(0), NONE);
    assert!(rig.app.session().view().folded.contains(&ids[0]));
    assert_eq!(rig.app.session().undo_title(), Some("Move tracks to a place"), "folding is not an undo step");
    // Shown: a, b. The second row is b now, in the headers and in the lanes.
    rig.click(rig.header(1, 0.5), NONE);
    assert_eq!(rig.selected_track_ids(), [ids[1]]);
    rig.click(rig.at(1.0, 1, 0.6), NONE);
    let item = *rig.app.session().view().selection.items.iter().next().unwrap();
    assert_eq!(rig.app.session().project().item(item).unwrap().track.id, ids[1]);

    // Open again: the child is back in the second row. The triangle did not select.
    rig.click(rig.triangle(0), NONE);
    assert!(rig.app.session().view().folded.is_empty());
    assert!(!rig.selected_track_ids().contains(&ids[0]));
    rig.click(rig.header(1, 0.5), NONE);
    assert_eq!(rig.selected_track_ids(), [ids[2]]);
}

#[test]
fn a_track_name_is_edited_at_the_caret() {
    let mut rig = Rig::new("rename-caret");
    rig.click(rig.name_of(1), NONE);
    rig.click(rig.name_of(1), NONE);
    rig.key(Key::Backspace, CMD);
    rig.text("Ld");
    rig.key(Key::ArrowLeft, NONE);
    rig.text("ea");
    assert_eq!(rig.app.renaming(), Some("Lead"));
    rig.key(Key::ArrowLeft, Modifiers { alt: true, ..NONE });
    rig.text("The ");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.track_names()[1], "The Lead");
}

#[test]
fn dragging_one_of_several_selected_headers_moves_them_all_as_one_step() {
    let mut rig = Rig::with_tracks("headers-move", &["a", "b", "c"]);
    let ids = rig.track_ids();
    rig.click(rig.header(0, 0.5), NONE);
    rig.click(rig.header(1, 0.5), SHIFT);
    assert_eq!(rig.selected_tracks(), 2);
    // Below the last: they keep their order.
    rig.wait(1.0);
    rig.drag(rig.header(0, 0.5), rig.header(2, 0.9), NONE);
    assert_eq!(rig.track_ids(), [ids[2], ids[0], ids[1]]);
    assert_eq!(rig.selected_track_ids().len(), 2, "both stay selected");
    assert_eq!(rig.app.session().undo_title(), Some("Move tracks to a place"));
    rig.key(Key::Z, CMD);
    assert_eq!(rig.track_ids(), ids);
    assert_ne!(rig.app.session().undo_title(), Some("Move tracks to a place"), "one step");

    // Onto the middle of the third, they become its children.
    rig.wait(1.0);
    rig.drag(rig.header(1, 0.5), rig.header(2, 0.5), NONE);
    let children: Vec<TrackId> = rig.app.session().project().track(ids[2]).unwrap().children.iter().map(|t| t.id).collect();
    assert_eq!(children, [ids[0], ids[1]]);
    rig.key(Key::Z, CMD);
    // Not onto one of themselves, nor to where they already are.
    assert_eq!(rig.selected_tracks(), 2);
    rig.wait(1.0);
    rig.drag(rig.header(0, 0.5), rig.header(1, 0.5), NONE);
    rig.wait(1.0);
    rig.drag(rig.header(0, 0.5), rig.header(1, 0.9), NONE);
    assert_eq!((rig.track_ids(), rig.app.renaming()), (ids, None));
    assert_ne!(rig.app.session().undo_title(), Some("Move tracks to a place"));
}

#[test]
fn a_click_on_a_track_name_and_then_a_drag_from_it_moves_the_track_and_edits_no_name() {
    let mut rig = Rig::new("header-click-drag");
    let ids: Vec<_> = rig.tracks().iter().map(|t| t.id).collect();
    let x = rig.name_of(0).x;
    // From the name of the first track to below the second's middle.
    let (from, to) = (pos2(x, rig.header(0, 0.3).y), pos2(x, rig.header(0, 2.2).y));
    rig.click(from, NONE);
    rig.drag(from, to, NONE);
    assert_eq!(rig.app.renaming(), None, "no name field opened");
    assert_eq!(rig.tracks().iter().map(|t| t.id).collect::<Vec<_>>(), [ids[1], ids[0]]);
}

#[test]
fn a_renamed_track_opens_with_its_name_selected_so_typing_replaces_it() {
    let mut rig = Rig::new("rename-selected");
    rig.click(rig.name_of(1), NONE);
    rig.click(rig.name_of(1), NONE);
    assert_eq!(rig.app.renaming(), Some("rename-selected-two"));
    rig.text("Lead");
    assert_eq!(rig.app.renaming(), Some("Lead"));
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.track_names()[1], "Lead");
}

#[test]
fn an_arrow_key_keeps_the_name_that_was_selected() {
    let mut rig = Rig::new("rename-arrow");
    for (key, expected) in [(Key::ArrowRight, "rename-arrow-two!"), (Key::ArrowLeft, "!rename-arrow-two")] {
        rig.wait(1.0);
        rig.click(rig.name_of(1), NONE);
        rig.click(rig.name_of(1), NONE);
        rig.key(key, NONE);
        rig.text("!");
        assert_eq!(rig.app.renaming(), Some(expected));
        rig.key(Key::Escape, NONE);
    }
    // ⌘A selects it again after the caret has moved.
    rig.wait(1.0);
    rig.click(rig.name_of(0), NONE);
    rig.click(rig.name_of(0), NONE);
    rig.key(Key::ArrowLeft, NONE);
    rig.key(Key::A, CMD);
    rig.key(Key::Backspace, NONE);
    assert_eq!(rig.app.renaming(), Some(""));
}

#[test]
fn dragging_the_lower_edge_of_a_header_sets_that_tracks_height_and_moves_the_rows_below() {
    let mut rig = Rig::with_tracks("height-drag", &["a", "b", "c"]);
    let default = rig.app.layout().track_h;
    rig.drag(rig.grip(1), rig.grip(1) + vec2(0.0, 40.0), NONE);
    let l = rig.app.layout();
    assert_eq!(l.rows.iter().map(|r| r.1).collect::<Vec<_>>(), [default, default + 40.0, default]);
    assert_eq!(l.rows[2].0, 2.0 * default + 40.0, "the row below starts where the taller one ends");
    assert_eq!(l.rows_height, 3.0 * default + 40.0);
    // Not part of the document, and nothing was selected by it.
    assert_eq!(rig.app.session().undo_title(), Some("Import audio"));
    assert_eq!(rig.selected_tracks(), 0);

    // Lower, with the pointer far above, and the least is kept.
    rig.wait(1.0);
    rig.drag(rig.grip(1), rig.grip(1) - vec2(0.0, 500.0), NONE);
    assert_eq!(rig.app.layout().rows[1].1, 24.0);
}

#[test]
fn escape_during_a_height_drag_puts_the_height_back() {
    let mut rig = Rig::with_tracks("height-escape", &["a", "b"]);
    let default = rig.app.layout().track_h;
    let from = rig.grip(0);
    rig.press(from, NONE);
    rig.move_to(from + vec2(0.0, 30.0), NONE);
    assert_eq!(rig.app.layout().rows[0].1, default + 30.0);
    rig.key(Key::Escape, NONE);
    assert_eq!(rig.app.layout().rows[0].1, default);
}

#[test]
fn the_height_goes_to_all_selected_tracks_when_the_header_is_one_of_them() {
    let mut rig = Rig::with_tracks("height-selected", &["a", "b", "c"]);
    let default = rig.app.layout().track_h;
    rig.click(rig.header(0, 0.5), NONE);
    rig.click(rig.header(1, 0.5), CMD);
    assert_eq!(rig.selected_tracks(), 2);
    rig.wait(1.0);
    rig.drag(rig.grip(1), rig.grip(1) + vec2(0.0, 30.0), NONE);
    let heights: Vec<f32> = rig.app.layout().rows.iter().map(|r| r.1).collect();
    assert_eq!(heights, [default + 30.0, default + 30.0, default]);
    assert_eq!(rig.selected_tracks(), 2, "the selection stays");

    // A header that is not selected sets only its own height.
    rig.wait(1.0);
    rig.drag(rig.grip(2), rig.grip(2) + vec2(0.0, 10.0), NONE);
    let heights: Vec<f32> = rig.app.layout().rows.iter().map(|r| r.1).collect();
    assert_eq!(heights, [default + 30.0, default + 30.0, default + 10.0]);

    // And a double-click on the edge of a selected one puts all of them back.
    rig.wait(1.0);
    rig.click(rig.grip(0), NONE);
    rig.click(rig.grip(0), NONE);
    let heights: Vec<f32> = rig.app.layout().rows.iter().map(|r| r.1).collect();
    assert_eq!(heights, [default, default, default + 10.0]);
}

#[test]
fn a_double_click_on_the_lower_edge_puts_the_default_height_back() {
    let mut rig = Rig::with_tracks("height-reset", &["a", "b"]);
    let default = rig.app.layout().track_h;
    rig.drag(rig.grip(0), rig.grip(0) + vec2(0.0, 50.0), NONE);
    assert_eq!(rig.app.layout().rows[0].1, default + 50.0);
    rig.wait(1.0);
    rig.click(rig.grip(0), NONE);
    assert_eq!(rig.app.layout().rows[0].1, default + 50.0, "one click leaves it");
    rig.click(rig.grip(0), NONE);
    assert_eq!(rig.app.layout().rows[0].1, default);
    assert_eq!(rig.app.layout().rows[1].0, default);
}

#[test]
fn zooming_the_tracks_scales_a_height_of_its_own_with_the_others() {
    let mut rig = Rig::with_tracks("height-zoom", &["a", "b"]);
    let default = rig.app.layout().track_h;
    rig.drag(rig.grip(0), rig.grip(0) + vec2(0.0, default), NONE);
    assert_eq!(rig.app.layout().rows[0].1, 2.0 * default);
    rig.key(Key::Minus, Modifiers { alt: true, ..CMD });
    rig.wait(1.0);
    let l = rig.app.layout();
    assert!(l.track_h < default, "{} was {default}", l.track_h);
    assert!((l.rows[0].1 / l.rows[1].1 - 2.0).abs() < 1e-3, "{:?}", l.rows);
}

#[test]
fn the_heights_of_tracks_come_back_when_the_project_is_reopened() {
    let mut rig = Rig::with_tracks("height-reopen", &["a", "b"]);
    let default = rig.app.layout().track_h;
    rig.drag(rig.grip(1), rig.grip(1) + vec2(0.0, 36.0), NONE);
    rig.app.write();
    rig.wait(0.5);
    rig.wait(1.5);
    let store = rig.app.store().unwrap().clone();
    assert!(std::fs::read_to_string(store.view_file()).unwrap().contains("track_scales"));
    let reopened = Rig::open("height-reopened", vec![store.dir().to_path_buf()]);
    let heights: Vec<f32> = reopened.app.layout().rows.iter().map(|r| r.1).collect();
    assert_eq!(heights, [default, default + 36.0]);
}

#[test]
fn the_edge_grip_leaves_the_other_header_gestures_alone() {
    let mut rig = Rig::with_tracks("height-gestures", &["a", "b", "c"]);
    rig.drag(rig.grip(0), rig.grip(0) + vec2(0.0, 30.0), NONE);
    // A click above the edge selects as ever; a drag from there still reorders.
    rig.wait(1.0);
    rig.click(rig.header(1, 0.5), NONE);
    assert_eq!(rig.selected_tracks(), 1);
    let before = rig.track_names();
    rig.drag(rig.header(1, 0.5), rig.header(2, 0.9), NONE);
    assert_ne!(rig.track_names(), before);
    // The heights belong to the tracks, not to the places: the taller one is still first.
    assert!(rig.app.layout().rows[0].1 > rig.app.layout().track_h);
}

#[test]
fn an_item_dragged_across_a_folded_folder_lands_on_the_track_below_it() {
    let (mut rig, ids) = folded_middle("drag-over-fold");
    let (from, to) = (rig.at(2.0, 0, 0.6), rig.at(2.0, 2, 0.6));
    rig.drag(from, to, CMD);
    // It lands on the item there, which is muted under it.
    assert_eq!([0, 4].map(|n| items_of(&rig, ids[n])), [0, 2]);
    assert_eq!([1, 2, 3].map(|n| items_of(&rig, ids[n])), [1, 1, 1], "the folder and the hidden children are as they were");
    assert_eq!(rig.app.session().undo_title(), Some("Move items"));
}

#[test]
fn an_alt_drag_across_a_folded_folder_copies_to_the_track_below_it() {
    let (mut rig, ids) = folded_middle("alt-drag-over-fold");
    let (from, to) = (rig.at(2.0, 0, 0.6), rig.at(2.0, 2, 0.6));
    rig.drag(from, to, ALT);
    assert_eq!([0, 4].map(|n| items_of(&rig, ids[n])), [1, 2]);
    assert_eq!([1, 2, 3].map(|n| items_of(&rig, ids[n])), [1, 1, 1]);
}

#[test]
fn items_on_several_tracks_dragged_across_a_folded_folder_keep_their_distance() {
    let (mut rig, ids) = folded_middle("block-over-fold");
    // Select the items of a and of the folder, and drag the folder's one a row down.
    rig.click(rig.at(2.0, 0, 0.6), NONE);
    rig.click(rig.at(2.0, 1, 0.6), SHIFT);
    assert_eq!(rig.selected(), 2);
    rig.wait(1.0);
    rig.drag(rig.at(2.0, 1, 0.6), rig.at(2.0, 2, 0.6), CMD);
    assert_eq!([0, 1, 4].map(|n| items_of(&rig, ids[n])), [0, 1, 2]);
    assert_eq!([2, 3].map(|n| items_of(&rig, ids[n])), [1, 1], "the hidden children are untouched");
}

#[test]
fn an_item_dropped_on_a_folded_folders_row_goes_on_the_folder_track_itself() {
    let (mut rig, ids) = folded_middle("drop-on-fold");
    let (from, to) = (rig.at(2.0, 0, 0.6), rig.at(2.0, 1, 0.6));
    rig.drag(from, to, CMD);
    assert_eq!([0, 1, 2, 3, 4].map(|n| items_of(&rig, ids[n])), [0, 2, 1, 1, 1]);
}

fn armed(rig: &Rig) -> Vec<bool> {
    rig.tracks().iter().map(|t| t.props.armed).collect()
}

#[test]
fn option_arrows_move_the_track_selection_and_the_selected_track_is_the_armed_one() {
    let mut rig = Rig::with_tracks("select-arms", &["a", "b", "c"]);
    let ids = rig.track_ids();
    let selected = |rig: &Rig| rig.app.session().view().selection.tracks.iter().copied().collect::<Vec<_>>();
    let (undo, dirty) = (rig.undo_title(), rig.app.session().dirty());
    rig.click(rig.header(0, 0.5), NONE);
    assert_eq!(armed(&rig), [true, false, false]);
    assert_eq!((rig.undo_title(), rig.app.session().dirty()), (undo, dirty), "no edit, and nothing to undo or save");
    rig.key(Key::ArrowDown, Modifiers::ALT);
    assert_eq!(selected(&rig), [ids[1]]);
    assert_eq!(armed(&rig), [false, true, false], "the arming goes with the selection");
    rig.key(Key::ArrowDown, Modifiers::ALT);
    rig.key(Key::ArrowDown, Modifiers::ALT);
    assert_eq!(selected(&rig), [ids[2]], "it stops at the last track");
    rig.key(Key::ArrowUp, Modifiers::ALT);
    assert_eq!(selected(&rig), [ids[1]]);
    // R on another track arms it and selects nothing; it stays armed as the selection moves.
    rig.click(rig.head(0).arm.unwrap().center(), NONE);
    assert_eq!(selected(&rig), [ids[1]]);
    assert_eq!(armed(&rig), [true, true, false]);
    rig.key(Key::ArrowDown, Modifiers::ALT);
    assert_eq!(armed(&rig), [true, false, true]);
    // R on the selected track disarms it, and it stays so until it is selected again.
    rig.click(rig.head(2).arm.unwrap().center(), NONE);
    assert_eq!(armed(&rig), [true, false, false]);
    rig.frame(vec![], NONE);
    assert_eq!(armed(&rig), [true, false, false]);
}

#[test]
fn with_the_setting_off_selecting_a_track_arms_nothing() {
    let test = "select-arms-off";
    let mut rig = Rig::open_with_files(test, vec![wav(&format!("{test}.wav"))], None, Some("arm_selected = \"off\"\n"));
    rig.click(rig.header(0, 0.5), NONE);
    assert_eq!(armed(&rig), [false]);
    rig.click(rig.head(0).arm.unwrap().center(), NONE);
    assert_eq!(armed(&rig), [true]);
}

#[test]
fn a_folders_row_shows_a_block_wherever_a_track_inside_it_has_an_item() {
    let mut rig = Rig::with_tracks("folder-overview", &["bus", "a", "b"]);
    let ids = rig.track_ids();
    rig.app.session_mut().view_mut().selection.tracks = [ids[1], ids[2]].into();
    rig.app.session_mut().run("track.move_into", serde_json::json!({ "parent": ids[0].to_string() })).unwrap();
    rig.frame(vec![], NONE);
    assert_eq!(rig.parent_of(ids[2]), Parent::Track(ids[0]));
    // Both inside play from 0 to 4 s: one block. A plain track has none.
    assert_eq!((rig.app.folder_overview(ids[0]), rig.app.folder_overview(ids[1])), (vec![(0.0, 4.0)], vec![]));
    // Items that only touch end a block, as a cut through all of them would; a gap does too.
    rig.drag(rig.at(1.0, 2, 0.6), rig.at(5.0, 2, 0.6), NONE);
    assert_eq!(rig.app.folder_overview(ids[0]), [(0.0, 4.0), (4.0, 8.0)]);
    rig.drag(rig.at(5.0, 2, 0.6), rig.at(7.0, 2, 0.6), NONE);
    assert_eq!(rig.app.folder_overview(ids[0]), [(0.0, 4.0), (6.0, 10.0)]);
    // Where they overlap it is one, folded or not.
    rig.drag(rig.at(7.0, 2, 0.6), rig.at(3.0, 2, 0.6), NONE);
    assert_eq!(rig.app.folder_overview(ids[0]), [(0.0, 6.0)]);
    // The folder's own item lies lower: the strip above it is the block's, which selects
    // the items of the tracks inside and not the folder's own.
    rig.click(rig.at(1.0, 0, 0.04), NONE);
    let own = rig.items(0)[0].id;
    assert!(rig.selected() == 2 && !rig.app.session().view().selection.items.contains(&own));
    rig.click(rig.at(1.0, 0, 0.6), NONE);
    assert_eq!(rig.selected(), 1);
    rig.key(Key::Backspace, NONE);
    assert!(rig.items(0).is_empty());
    assert_eq!(rig.app.folder_overview(ids[0]), [(0.0, 6.0)]);
}

#[test]
fn a_block_of_a_folder_selects_moves_copies_and_deletes_the_items_under_it() {
    let mut rig = Rig::with_tracks("folder-block", &["bus", "a", "b", "out"]);
    let ids = rig.track_ids();
    rig.app.session_mut().view_mut().selection.tracks = [ids[1], ids[2]].into();
    rig.app.session_mut().run("track.move_into", serde_json::json!({ "parent": ids[0].to_string() })).unwrap();
    rig.frame(vec![], NONE);
    rig.click(rig.at(1.0, 0, 0.6), NONE);
    rig.key(Key::Backspace, NONE);
    let starts = |rig: &Rig, row: usize| rig.items(row).iter().map(|i| i.start).collect::<Vec<_>>();
    let chosen = |rig: &Rig| rig.app.session().view().selection.items.clone();
    let under: std::collections::BTreeSet<_> = [rig.items(1)[0].id, rig.items(2)[0].id].into();
    // A click on the block selects what is under it, in every track inside and no other.
    rig.click(rig.at(1.0, 0, 0.5), NONE);
    assert_eq!(chosen(&rig), under);
    // ⌘ takes them out again and puts them back; ⇧ too.
    rig.click(rig.at(1.0, 0, 0.5), CMD);
    assert!(chosen(&rig).is_empty());
    rig.click(rig.at(1.0, 3, 0.5), NONE);
    rig.click(rig.at(1.0, 0, 0.5), SHIFT);
    assert_eq!(chosen(&rig).len(), 3);
    // Some of them selected: half lit. A plain click leaves just the block's.
    rig.click(rig.at(1.0, 1, 0.5), NONE);
    rig.click(rig.at(1.0, 0, 0.5), NONE);
    assert_eq!(chosen(&rig), under);
    // A drag takes them along the time, as one step, and not to another row.
    rig.drag(rig.at(1.0, 0, 0.5), rig.at(3.0, 2, 0.5), NONE);
    assert_eq!((starts(&rig, 1), starts(&rig, 2), starts(&rig, 3)), (vec![2.0], vec![2.0], vec![0.0]));
    assert_eq!(rig.app.folder_overview(ids[0]), [(2.0, 6.0)]);
    rig.key(Key::Z, CMD);
    assert_eq!((starts(&rig, 1), starts(&rig, 2)), (vec![0.0], vec![0.0]));
    // ⌥ leaves them and places copies.
    rig.drag(rig.at(1.0, 0, 0.5), rig.at(7.0, 0, 0.5), ALT);
    assert_eq!((starts(&rig, 1), starts(&rig, 2)), (vec![0.0, 6.0], vec![0.0, 6.0]));
    assert_eq!(rig.app.folder_overview(ids[0]), [(0.0, 4.0), (6.0, 10.0)]);
    // Backspace deletes what a block selected.
    rig.click(rig.at(7.0, 0, 0.5), NONE);
    rig.key(Key::Backspace, NONE);
    assert_eq!((starts(&rig, 1), starts(&rig, 2), starts(&rig, 3)), (vec![0.0], vec![0.0], vec![0.0]));
}

#[test]
fn a_selected_block_has_an_items_handles_and_option_cuts_through_it() {
    let mut rig = Rig::with_tracks("folder-handles", &["bus", "a", "b"]);
    let ids = rig.track_ids();
    rig.app.session_mut().view_mut().selection.tracks = [ids[1], ids[2]].into();
    rig.app.session_mut().run("track.move_into", serde_json::json!({ "parent": ids[0].to_string() })).unwrap();
    rig.frame(vec![], NONE);
    rig.click(rig.at(1.0, 0, 0.6), NONE);
    rig.key(Key::Backspace, NONE);
    // "b" ends a second before "a": the block's right edge is "a"'s alone.
    rig.drag(rig.at(3.98, 2, 0.6), rig.at(3.0, 2, 0.6), NONE);
    let spans = |rig: &Rig, row: usize| rig.items(row).iter().map(|i| (i.start, i.end())).collect::<Vec<_>>();
    assert_eq!((spans(&rig, 1), spans(&rig, 2)), (vec![(0.0, 4.0)], vec![(0.0, 3.0)]));
    rig.click(rig.at(2.0, 0, 0.6), NONE);
    // The left edge trims both, which start on it; the right edge only the one that ends there.
    rig.drag(rig.at(0.02, 0, 0.6), rig.at(1.0, 0, 0.6), NONE);
    assert_eq!((spans(&rig, 1), spans(&rig, 2)), (vec![(1.0, 4.0)], vec![(1.0, 3.0)]));
    assert_eq!(rig.undo_title(), Some("Trim items".into()));
    rig.drag(rig.at(3.98, 0, 0.6), rig.at(3.5, 0, 0.6), NONE);
    assert_eq!((spans(&rig, 1), spans(&rig, 2)), (vec![(1.0, 3.5)], vec![(1.0, 3.0)]));
    assert_eq!(rig.selected(), 2, "the block stays what is selected");
    // A block has no fade handles: its top corner trims, as the rest of the edge does.
    rig.drag(rig.at(1.02, 0, 0.06), rig.at(1.5, 0, 0.06), NONE);
    assert!([1, 2].iter().all(|row| rig.items(*row)[0].fade_in.len == 0.0));
    assert_eq!((spans(&rig, 1), spans(&rig, 2)), (vec![(1.5, 3.5)], vec![(1.5, 3.0)]));
    rig.key(Key::Z, CMD);
    // The top middle is the level of all under it; two clicks there put it back to 0 dB
    // and leave the folder open.
    let level = rig.at(2.25, 0, 0.06);
    rig.drag(level, pos2(level.x, level.y + 30.0), NONE);
    let gains = |rig: &Rig| [1, 2].map(|row| rig.items(row)[0].gain_db);
    assert!(gains(&rig).iter().all(|db| (*db + 3.0).abs() < 1e-6), "{:?}", gains(&rig));
    let rows = rig.app.layout().headers.len();
    rig.click(level, NONE);
    rig.click(level, NONE);
    assert_eq!((gains(&rig), rig.app.layout().headers.len()), ([0.0, 0.0], rows));
    // The Split tool cuts every track inside where it clicks; two clicks soon after each
    // other with the Select tool fold the folder.
    rig.click(rig.at(2.0, 0, 0.6), ALT);
    assert_eq!((rig.items(1).len(), rig.items(2).len()), (2, 2));
    assert_eq!(rig.app.folder_overview(ids[0]), [(1.0, 2.0), (2.0, 3.5)]);
    let rows = rig.app.layout().headers.len();
    rig.click(rig.at(2.5, 0, 0.6), NONE);
    rig.click(rig.at(2.5, 0, 0.6), NONE);
    assert_eq!(rig.app.layout().headers.len(), rows - 2, "folded");
    // The Range tool on the folder's row: the range, over all the tracks inside.
    rig.drag(rig.at(1.0, 0, 0.6), rig.at(2.0, 0, 0.6), PEN);
    assert_eq!(rig.app.session().view().range, Some((1.0, 2.0)));
    assert_eq!(rig.selected_track_ids().len(), 3);
}

/// The tracks' names without the "<test>-" that `Rig::with_tracks` puts before them.
fn below_names(rig: &Rig, test: &str) -> Vec<String> {
    let prefix = format!("{test}-");
    rig.track_names().into_iter().map(|n| n.strip_prefix(&prefix).map_or(n.clone(), str::to_string)).collect()
}

#[test]
fn a_double_click_under_the_last_track_adds_one_at_the_bottom() {
    let test = "below-double";
    let mut rig = Rig::with_tracks(test, &["Kick", "Bass"]);
    // With the first selected, a new track would go under it; this one goes last.
    rig.click(rig.header(0, 0.5), NONE);
    rig.click(rig.empty_lanes(), NONE);
    assert_eq!(below_names(&rig, test), ["Kick", "Bass"], "one click adds nothing");
    rig.wait(1.0);
    rig.double_click(rig.empty_lanes());
    assert_eq!(below_names(&rig, test), ["Kick", "Bass", "Track 3"]);
    assert_eq!(rig.selected_track_ids(), [rig.track_ids()[2]]);
    rig.key(Key::Z, CMD);
    assert_eq!(below_names(&rig, test), ["Kick", "Bass"], "one undo step");

    // In the headers' column too.
    rig.wait(1.0);
    rig.double_click(rig.header(2, 0.5));
    assert_eq!(below_names(&rig, test), ["Kick", "Bass", "Track 3"]);
}

#[test]
fn a_double_click_on_a_track_or_two_clicks_apart_adds_none() {
    let test = "below-not";
    let mut rig = Rig::with_tracks(test, &["Kick"]);
    rig.double_click(rig.at(20.0, 0, 0.5));
    rig.double_click(rig.header(0, 0.5));
    rig.click(rig.empty_lanes(), NONE);
    rig.wait(1.0);
    rig.click(rig.empty_lanes(), NONE);
    assert_eq!(below_names(&rig, test), ["Kick"]);
}

#[test]
fn a_ctrl_click_on_a_fold_triangle_opens_the_menu_and_folds_nothing() {
    let mut rig = Rig::with_tracks("folder-ctrl-click", &["a", "b"]);
    let ids = rig.track_ids();
    rig.drag(rig.header(1, 0.5), rig.header(0, 0.5), NONE);
    assert_eq!(rig.parent_of(ids[1]), Parent::Track(ids[0]));
    rig.click(rig.triangle(0), CTRL);
    assert!(rig.app.session().view().folded.is_empty(), "the press was not the triangle's");
    assert!(!rig.menu_ids().is_empty(), "it is a right click: the track's menu is open");
    rig.key(Key::Escape, NONE);
    // The lower edge of a header is not taken hold of either.
    let h = rig.head(0).rect.height();
    rig.drag(rig.grip(0), rig.grip(0) + vec2(0.0, 30.0), CTRL);
    assert_eq!(rig.head(0).rect.height(), h);
}

#[test]
fn dragging_a_pan_knob_up_turns_it_right_on_a_header_and_on_a_strip() {
    let mut rig = Rig::with_tracks("pan-knob-up", &["a", "b"]);
    let pan = rig.head(0).pan.unwrap().center();
    rig.drag(pan, pan - vec2(0.0, 13.0), NONE);
    assert!((pan_of(&rig, 0) - 0.5).abs() < 0.01, "{}", pan_of(&rig, 0));
    rig.open_mixer();
    let knob = rig.strip(1).pan.unwrap();
    rig.drag(knob.center(), knob.center() - vec2(0.0, 26.0), NONE);
    assert!((pan_of(&rig, 1) - 1.0).abs() < 0.01, "{}", pan_of(&rig, 1));
    assert!(rig.texts_in(knob).contains(&"R100".to_string()), "{:?}", rig.texts_in(knob));
}

#[test]
fn a_swipe_over_m_s_or_r_sets_every_track_passed_as_one_undo_step() {
    let mut rig = Rig::with_tracks("swipe", &["a", "b", "c", "d"]);
    let mute = |rig: &Rig, row: usize| rig.head(row).buttons[0].center();
    let muted = |rig: &Rig| rig.tracks().iter().map(|t| t.props.mute).collect::<Vec<_>>();
    // Mute switches at the press; the swipe gives the tracks passed the same state.
    rig.press(mute(&rig, 0), NONE);
    assert_eq!(muted(&rig), [true, false, false, false]);
    rig.move_to(mute(&rig, 1), NONE);
    rig.move_to(mute(&rig, 2), NONE);
    rig.release(mute(&rig, 2), NONE);
    assert_eq!(muted(&rig), [true, true, true, false]);
    rig.key(Key::Z, CMD);
    assert_eq!(muted(&rig), [false; 4], "one undo step");
    // From a muted track the swipe unmutes, over muted and unmuted alike.
    rig.click(mute(&rig, 3), NONE);
    rig.click(mute(&rig, 1), NONE);
    rig.drag(mute(&rig, 1), mute(&rig, 3), NONE);
    assert_eq!(muted(&rig), [false; 4]);
    // Arming swipes too, and selects nothing; Escape takes a swipe back.
    let arm = |rig: &Rig, row: usize| rig.head(row).arm.unwrap().center();
    // A selected track arms by being selected: with none selected, R alone arms.
    rig.select_no_tracks();
    let selected = rig.app.session().view().selection.tracks.clone();
    rig.drag(arm(&rig, 0), arm(&rig, 3), NONE);
    let armed: Vec<bool> = rig.tracks().iter().map(|t| t.props.armed).collect();
    assert!(armed.iter().all(|a| *a), "{armed:?} {:?} {}", rig.app.gesture_said(), rig.app.message());
    assert_eq!(rig.app.session().view().selection.tracks, selected);
    rig.press(arm(&rig, 0), NONE);
    rig.move_to(arm(&rig, 2), NONE);
    rig.key(Key::Escape, NONE);
    rig.release(arm(&rig, 2), NONE);
    assert!(rig.tracks().iter().all(|t| t.props.armed));
}

#[test]
fn cmd_click_on_s_solos_one_track_and_unsolo_and_unmute_all_clear_every_track() {
    let mut rig = Rig::with_tracks("solo-alone", &["a", "b", "c"]);
    let solo = |rig: &Rig, row: usize| rig.head(row).buttons[1].center();
    let soloed = |rig: &Rig| rig.tracks().iter().map(|t| t.props.solo).collect::<Vec<_>>();
    rig.drag(solo(&rig, 0), solo(&rig, 1), NONE);
    assert_eq!(soloed(&rig), [true, true, false]);
    let selected = rig.app.session().view().selection.tracks.clone();
    rig.click(solo(&rig, 2), CMD);
    assert_eq!(soloed(&rig), [false, false, true]);
    assert_eq!(rig.app.session().view().selection.tracks, selected, "⌘ on S selects nothing");
    assert_eq!(rig.app.session().undo_title(), Some("Solo tracks alone"));
    // ⌘ on M is a plain press.
    rig.click(rig.head(0).buttons[0].center(), CMD);
    assert!(rig.tracks()[0].props.mute);
    for title in ["Unsolo all", "Unmute all"] {
        rig.key(Key::K, CMD);
        rig.text(title);
        rig.key(Key::Enter, NONE);
    }
    assert!(rig.tracks().iter().all(|t| !t.props.solo && !t.props.mute));
    assert!(rig.app.menus().iter().any(|m| m.title == "Track"
        && m.lines().into_iter().any(|i| matches!(i, moody_ui::MenuItem::Action { id: "track.unmute_all", .. }))));
}

#[test]
fn t_folds_and_unfolds_the_selected_folder() {
    let mut rig = Rig::with_tracks("folder-t", &["a", "b", "c"]);
    let ids = rig.track_ids();
    rig.drag(rig.header(2, 0.5), rig.header(0, 0.5), NONE);
    assert_eq!(rig.parent_of(ids[2]), Parent::Track(ids[0]));
    rig.click(rig.header(0, 0.5), NONE);
    rig.key(Key::T, NONE);
    assert!(rig.app.session().view().folded.contains(&ids[0]));
    rig.key(Key::T, NONE);
    assert!(rig.app.session().view().folded.is_empty());
}

/// The common track height and the pixels a second after a `⌘`-wheel of `up` points over the
/// lanes, `with` the settings file given and `alt` for the height.
fn wheel_zoomed(test: &str, settings: Option<&str>, alt: bool, up: f32) -> ((f32, f64), (f32, f64)) {
    let mut rig = Rig::open_with_files(test, vec![wav(&format!("{test}-a.wav")), wav(&format!("{test}-b.wav"))], None, settings);
    let mods = Modifiers { alt, ..CMD };
    let l = rig.app.layout();
    let at = l.lanes.center();
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, up),
        modifiers: mods,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    };
    rig.move_to(at, mods);
    rig.frame(vec![egui::Event::PointerMoved(at), wheel], mods);
    // A wheel's first notch is held back a moment, in case the middle button goes down.
    rig.wait(0.2);
    let after = rig.app.layout();
    ((l.track_h, l.pps), (after.track_h, after.pps))
}

#[test]
fn a_cmd_wheel_up_zooms_out_unless_the_settings_invert_that_axis() {
    let ((h0, _), (h1, _)) = wheel_zoomed("invert-off-height", None, true, 40.0);
    assert!(h1 < h0, "up makes the tracks lower: {h0} to {h1}");
    let ((_, p0), (_, p1)) = wheel_zoomed("invert-off-time", None, false, 40.0);
    assert!(p1 < p0, "up zooms time out: {p0} to {p1}");
    // Each setting turns its own axis round and leaves the other.
    let vertical = Some("invert_zoom_vertical = \"on\"\n");
    let ((h0, _), (h1, _)) = wheel_zoomed("invert-on-height", vertical, true, 40.0);
    assert!(h1 > h0, "up makes the tracks taller: {h0} to {h1}");
    let ((_, p0), (_, p1)) = wheel_zoomed("invert-on-time-kept", vertical, false, 40.0);
    assert!(p1 < p0, "time is as ever: {p0} to {p1}");
    let horizontal = Some("invert_zoom_horizontal = \"on\"\n");
    let ((_, p0), (_, p1)) = wheel_zoomed("invert-on-time", horizontal, false, 40.0);
    assert!(p1 > p0, "up zooms time in: {p0} to {p1}");
}
