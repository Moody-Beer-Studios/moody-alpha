//! The Editor's lane under the notes shows velocity or one of the item's controllers (the
//! design page's `editor`): its name is a menu, and an event is drawn, moved, deleted and
//! erased with ⌥, one undo step each.

use crate::rig::*;
use eframe::egui::{Key, Pos2, Vec2};
use moody_model::*;
use moody_ui::LaneShows;
use serde_json::json;

/// 120 bpm: a beat is half a second.
const BEAT: f64 = 0.5;
const WHEEL: ControlKind = ControlKind::Cc(1);

/// A window with an instrument track "Keys" holding a MIDI item of two bars from 0: two
/// notes and the mod wheel at 30 from the start, selected, with the Editor open on it.
fn keys(test: &str) -> (Rig, ItemId) {
    let mut rig = Rig::with_tracks(test, &["audio"]);
    rig.app.session_mut().run("track.add_instrument", json!({ "kind": "", "name": "Keys" })).unwrap();
    let lane = rig.tracks()[1].lanes[0].id;
    let wheel = Control { at: 0, ch: 0, kind: WHEEL, value: 30 };
    let clip = Clip::new(vec![Note::new(0, PPQ, 60, 100), Note::new(4 * PPQ, PPQ, 64, 90)], vec![wheel]);
    let item = Item::new_midi(clip, 0.0, 8.0 * BEAT);
    let id = item.id;
    rig.app.session_mut().edit("Add", |t| t.apply(Op::InsertItem { lane, item })).unwrap();
    rig.app.session_mut().view_mut().selection.items = [id].into();
    rig.frame(vec![], NONE);
    rig.key(Key::Num2, CMD);
    rig.frame(vec![], NONE);
    (rig, id)
}

/// (tick, value) of the item's events of `kind`.
fn events(rig: &Rig, id: ItemId, kind: ControlKind) -> Vec<(i64, u16)> {
    let placed = rig.app.session().project().item(id).unwrap();
    placed.item.midi().unwrap().clip.controls.iter().filter(|c| c.kind == kind).map(|c| (c.at, c.value)).collect()
}

/// The point in the lane at `secs` and the height of `value`.
fn in_lane(rig: &Rig, secs: f64, value: u16) -> Pos2 {
    let e = rig.editor();
    Pos2::new(e.x_of(secs), e.lanes[0].y_of(value, 127))
}

/// The titles of the open menu's lines.
fn titles(rig: &Rig) -> Vec<String> {
    let lines = rig.app.context_menu().expect("a menu");
    lines
        .into_iter()
        .filter_map(|line| match line {
            moody_ui::MenuItem::Action { title, .. } => Some(title),
            _ => None,
        })
        .collect()
}

/// Shows the mod wheel in the lane, from the menu of its name.
fn show_wheel(rig: &mut Rig) {
    rig.click(rig.editor().lanes[0].label.center(), NONE);
    rig.choose("Mod wheel");
}

#[test]
fn the_lane_s_name_lists_the_item_s_controllers_and_shows_the_one_chosen() {
    let (mut rig, _) = keys("lanes-menu");
    assert!(rig.texts_in(rig.editor().lanes[0].label).iter().any(|t| t == "Velocity"));
    rig.click(rig.editor().lanes[0].label.center(), NONE);
    let menu = rig.texts_in(rig.app.context_menu_rect().unwrap());
    rig.look_at("menu", rig.app.context_menu_rect().unwrap().union(rig.editor().lanes[0].label).expand(8.0));
    for line in ["✓ Velocity", "Mod wheel", "CC 1 ● 1", "Pitch bend", "Pressure", "Other controller…"] {
        assert!(menu.iter().any(|t| t == line), "{line:?} in {menu:?}");
    }
    rig.choose("Mod wheel");
    let e = rig.editor();
    assert_eq!(e.lanes[0].control.kind, Some(WHEEL));
    assert_eq!(e.lanes[0].control.events.len(), 1, "the wheel's one event is a dot");
    assert!(e.bars.is_empty(), "no velocity bars while it shows a controller");
    let name = rig.texts_in(e.lanes[0].label);
    assert!(name.iter().any(|t| t == "Mod wheel") && name.iter().any(|t| t == "CC 1"), "{name:?}");
    // Any controller from the palette, by its name.
    rig.palette("Editor lane: velocity, a CC, the bend or the pressure", &["Brightness"]);
    assert_eq!(rig.editor().lanes[0].control.kind, Some(ControlKind::Cc(74)));
    assert!(rig.shows("No brightness in this item: an ⌥-drag draws it"));
    rig.look_at("empty", rig.editor().lanes[0].rect.union(rig.editor().lanes[0].label).expand(4.0));
    rig.click(rig.editor().lanes[0].label.center(), NONE);
    rig.choose("Velocity");
    assert_eq!(rig.editor().lanes[0].control.kind, None);
    assert!(!rig.editor().bars.is_empty());
}

#[test]
fn a_draw_drag_writes_an_event_a_grid_step_and_leaves_the_notes() {
    let (mut rig, id) = keys("lanes-draw");
    show_wheel(&mut rig);
    rig.click(rig.editor().grid_choice.unwrap().center(), NONE);
    rig.choose("1/16");
    let notes = rig.notes_of(id);
    // Two beats from beat 4 at a sixteenth: eight steps, rising.
    let (from, to) = (in_lane(&rig, 4.0 * BEAT + 0.01, 20), in_lane(&rig, 6.0 * BEAT - 0.01, 100));
    rig.press(from, ALT);
    for i in 1..=10 {
        rig.move_to(from + (to - from) * (i as f32 / 10.0), ALT);
    }
    rig.look_at("drawing", rig.editor().lanes[0].rect.union(rig.editor().lanes[0].label).expand(4.0));
    rig.release(to, ALT);
    let drawn = events(&rig, id, WHEEL);
    assert_eq!(drawn.len(), 9, "the one at the start and eight drawn: {drawn:?}");
    let ticks: Vec<i64> = drawn[1..].iter().map(|(t, _)| *t).collect();
    assert_eq!(ticks, (0..8).map(|i| 4 * PPQ + i * PPQ / 4).collect::<Vec<_>>());
    assert!(drawn[1..].windows(2).all(|w| w[0].1 <= w[1].1), "they rise with the stroke: {drawn:?}");
    assert_eq!(rig.notes_of(id), notes, "no note changed");
    assert_eq!(rig.undo_title().as_deref(), Some("Draw controller events"));
    rig.look_at("drawn", rig.editor().lanes[0].rect.union(rig.editor().lanes[0].label).expand(4.0));
    rig.key(Key::Z, CMD);
    assert_eq!(events(&rig, id, WHEEL), [(0, 30)], "one undo step");
}

#[test]
fn select_moves_an_event_in_time_and_value_and_backspace_deletes_it() {
    let (mut rig, id) = keys("lanes-move");
    show_wheel(&mut rig);
    rig.app.session_mut().run("control.add", json!({ "kind": "cc1", "beat": 2.0, "value": 64 })).unwrap();
    rig.frame(vec![], NONE);
    let n = rig.editor().lanes[0].control.events.iter().find(|(_, _, v)| *v == 64).unwrap().0;
    let dot = rig.editor().lanes[0].event(n).unwrap();
    // A beat later and 20 higher.
    rig.press(dot, NONE);
    let to = in_lane(&rig, 3.0 * BEAT, 84);
    rig.move_to(dot + (to - dot) * 0.5, NONE);
    rig.move_to(to, NONE);
    assert!(rig.shows("Mod wheel 84 · 1.4.1"), "the label says the value and where: {:?}", rig.texts_in(rig.editor().notes));
    rig.release(to, NONE);
    assert_eq!(events(&rig, id, WHEEL), [(0, 30), (3 * PPQ, 84)]);
    assert_eq!(rig.undo_title().as_deref(), Some("Move controller events"));
    assert!(rig.app.session().view().selection.notes.is_empty());
    rig.key(Key::Backspace, NONE);
    assert_eq!(events(&rig, id, WHEEL), [(0, 30)]);
    assert_eq!(rig.undo_title().as_deref(), Some("Delete controller events"));
    assert_eq!(rig.notes_of(id).len(), 2, "⌫ took the event, not a note");
}

#[test]
fn a_band_from_empty_lane_space_is_drawn_while_dragged_and_selects_the_events_it_holds() {
    let (mut rig, id) = keys("lanes-band");
    show_wheel(&mut rig);
    for (beat, value) in [(2.0, 64), (3.0, 80), (5.0, 100)] {
        rig.app.session_mut().run("control.add", json!({ "kind": "cc1", "beat": beat, "value": value })).unwrap();
    }
    rig.frame(vec![], NONE);
    let from = in_lane(&rig, 1.5 * BEAT, 120);
    let to = in_lane(&rig, 3.5 * BEAT, 40);
    rig.press(from, NONE);
    rig.move_to(from + (to - from) * 0.5, NONE);
    rig.move_to(to, NONE);
    rig.look_at("band", rig.editor().lanes[0].rect.expand(4.0));
    rig.release(to, NONE);
    let wheel: Vec<usize> =
        rig.editor().lanes[0].control.events.iter().filter(|(_, _, v)| [64, 80].contains(v)).map(|e| e.0).collect();
    let selected: Vec<usize> =
        rig.app.session().view().selection.controls.iter().filter(|(i, _)| *i == id).map(|(_, n)| *n).collect();
    assert_eq!(selected, wheel, "the two events inside the band");
}

#[test]
fn erase_takes_every_event_it_passes_as_one_step() {
    let (mut rig, id) = keys("lanes-erase");
    show_wheel(&mut rig);
    rig.app
        .session_mut()
        .run("control.draw", json!({ "kind": "cc1", "beats": "1,2,3,4,5", "values": "10,20,30,40,50" }))
        .unwrap();
    rig.frame(vec![], NONE);
    // `⌥` pressed on the dot at beat 2, then a line to beat 4.5 that rises through the dots at
    // beats 3 and 4, in a few quick moves that jump over them.
    let (from, to) = (in_lane(&rig, 2.0 * BEAT, 20), in_lane(&rig, 4.5 * BEAT, 45));
    rig.press(from, ALT);
    for i in 1..=4 {
        rig.move_to(from + (to - from) * (i as f32 / 4.0), ALT);
    }
    rig.release(to, ALT);
    assert_eq!(events(&rig, id, WHEEL), [(0, 30), (PPQ, 10), (5 * PPQ, 50)]);
    assert_eq!(rig.undo_title().as_deref(), Some("Delete controller events"));
}

#[test]
fn option_on_an_event_deletes_it_and_those_dragged_over() {
    let (mut rig, id) = keys("lanes-option-erase");
    show_wheel(&mut rig);
    rig.app
        .session_mut()
        .run("control.draw", json!({ "kind": "cc1", "beats": "1,2,3,4,5", "values": "10,20,30,40,50" }))
        .unwrap();
    rig.frame(vec![], NONE);
    rig.click(in_lane(&rig, 2.0 * BEAT, 20), ALT);
    assert_eq!(events(&rig, id, WHEEL), [(0, 30), (PPQ, 10), (3 * PPQ, 30), (4 * PPQ, 40), (5 * PPQ, 50)]);
    rig.wait(1.0);
    rig.drag(in_lane(&rig, 3.0 * BEAT, 30), in_lane(&rig, 4.0 * BEAT, 40), ALT);
    assert_eq!(events(&rig, id, WHEEL), [(0, 30), (PPQ, 10), (5 * PPQ, 50)]);
    assert_eq!(rig.undo_title().as_deref(), Some("Delete controller events"));
}

#[test]
fn a_lane_added_below_shows_another_controller_and_removing_it_leaves_its_events() {
    let (mut rig, id) = keys("lanes-add");
    let rows = rig.editor().notes.height();
    rig.click(rig.editor().lanes[0].label.center(), NONE);
    rig.choose("Add a lane below");
    let e = rig.editor();
    assert_eq!(e.lanes.iter().map(|l| l.shows).collect::<Vec<_>>(), [LaneShows::Velocity, LaneShows::Control(WHEEL)]);
    assert!(rig.shows("Added a lane for the mod wheel"), "the item's own controller first");
    assert_eq!(e.lanes[1].control.events.len(), 1);
    assert!(!e.bars.is_empty(), "the velocity lane still has its bars");
    assert_eq!(e.notes.height(), rows - 48.0 - 4.0, "the grid gives the lane its height");
    assert!(e.lanes[1].rect.top() > e.lanes[0].rect.bottom(), "below the first");
    rig.look_at("two", e.lanes[0].label.union(e.lanes[1].rect).expand(4.0));
    // Each lane's menu leaves out what the other shows.
    rig.click(rig.editor().lanes[1].label.center(), NONE);
    let menu = titles(&rig);
    assert!(menu.iter().all(|t| !t.ends_with("Velocity")) && menu.iter().any(|t| t == "✓ Mod wheel"), "{menu:?}");
    rig.choose("Pitch bend");
    assert_eq!(rig.editor().lanes[1].shows, LaneShows::Control(ControlKind::PitchBend));
    // A lane for a kind another lane shows is refused, in words.
    rig.palette("Editor lane: velocity, a CC, the bend or the pressure", &["bend"]);
    assert_eq!(rig.app.message(), "lane 2 shows the pitch bend already");
    assert_eq!(rig.editor().lanes[0].shows, LaneShows::Velocity);
    // Removed: the events stay in the item.
    rig.click(rig.editor().lanes[0].label.center(), NONE);
    rig.choose("Mod wheel");
    rig.click(rig.editor().lanes[0].label.center(), NONE);
    rig.choose("Remove lane");
    assert_eq!(rig.editor().lanes.len(), 1);
    assert_eq!(rig.editor().lanes[0].shows, LaneShows::Control(ControlKind::PitchBend));
    assert!(rig.shows("Removed the lane for the mod wheel: its events stay in the item"));
    assert_eq!(events(&rig, id, WHEEL), [(0, 30)]);
    // The last lane stays.
    rig.click(rig.editor().lanes[0].label.center(), NONE);
    let remove = rig.app.context_menu().unwrap().into_iter().find_map(|line| match line {
        moody_ui::MenuItem::Action { title, enabled, .. } if title == "Remove lane" => Some(enabled),
        _ => None,
    });
    assert_eq!(remove, Some(false), "not the last");
    rig.key(Key::Escape, NONE);
    rig.palette("Editor: remove a lane", &[]);
    assert!(rig.shows("The last lane stays: choose what it shows"));
    assert_eq!(rig.undo_title().as_deref(), Some("Add"), "none of it is an edit");
}

#[test]
fn a_lane_is_not_added_where_the_grid_would_keep_fewer_than_six_rows() {
    let (mut rig, _) = keys("lanes-room");
    let mut added = 0;
    while added < 20 && !rig.shows("No room for another lane: the grid keeps six rows. Make the Editor taller") {
        rig.palette("Editor: add a lane below", &[]);
        added += 1;
    }
    let e = rig.editor();
    assert!(added < 20, "the room ran out");
    assert!(e.notes.height() >= 6.0 * e.row_h, "the grid keeps six rows: {} for rows of {}", e.notes.height(), e.row_h);
    assert!(e.lanes.len() > 2 && e.lanes.iter().all(|l| l.rect.height() == 48.0), "{:?}", e.lanes.len());
}

#[test]
fn the_border_over_a_lane_drags_its_height_and_the_view_keeps_the_lanes() {
    let test = "lanes-height";
    let (mut rig, id) = keys(test);
    // Saved first, as a project opened from its folder is: the view is kept beside it.
    rig.app.write();
    rig.palette("Editor: add a lane below", &[]);
    let border = rig.editor().lanes[1].border.center();
    let foot = rig.editor().lanes[1].rect.bottom();
    // 40 points up: 88 high. Escape takes a drag back.
    rig.press(border, NONE);
    rig.move_to(border - Vec2::new(0.0, 20.0), NONE);
    rig.move_to(border - Vec2::new(0.0, 40.0), NONE);
    assert_eq!(rig.editor().lanes[1].rect.height(), 88.0);
    rig.look_at("taller", rig.editor().lanes[0].label.union(rig.editor().lanes[1].rect).expand(4.0));
    rig.key(Key::Escape, NONE);
    rig.release(border - Vec2::new(0.0, 40.0), NONE);
    assert_eq!(rig.editor().lanes[1].rect.height(), 48.0, "Escape gave its height back");
    rig.drag(border, border - Vec2::new(0.0, 40.0), NONE);
    let e = rig.editor();
    assert_eq!(e.lanes[1].rect.height(), 88.0);
    assert_eq!(e.lanes[1].rect.bottom(), foot, "the lane grows upwards");
    assert_eq!(e.lanes[0].rect.height(), 48.0, "the other lane keeps its height");
    // Never past 160.
    rig.drag(rig.editor().lanes[1].border.center(), rig.editor().lanes[1].border.center() - Vec2::new(0.0, 200.0), NONE);
    assert_eq!(rig.editor().lanes[1].rect.height(), 160.0);
    // Kept with the view, for the track.
    rig.wait(2.0);
    let document = rig.app.store().unwrap().document();
    drop(rig);
    let mut rig = Rig::reopen(&format!("{test}-again"), &document);
    rig.app.session_mut().view_mut().selection.items = [id].into();
    rig.frame(vec![], NONE);
    if !rig.app.editor_shown() {
        rig.key(Key::Num2, CMD);
    }
    let e = rig.editor();
    let lanes: Vec<_> = e.lanes.iter().map(|l| (l.shows, l.rect.height())).collect();
    assert_eq!(lanes, [(LaneShows::Velocity, 48.0), (LaneShows::Control(WHEEL), 160.0)]);
}

#[test]
fn a_controller_lane_renamed_names_the_controller_on_the_track_and_an_empty_name_gives_its_own_back() {
    let (mut rig, _) = keys("lanes-rename");
    show_wheel(&mut rig);
    rig.click(rig.editor().lanes[0].label.center(), NONE);
    rig.choose("Rename…");
    rig.look_at("typing", rig.editor().lanes[0].label.union(rig.editor().lanes[0].rect).expand(4.0));
    rig.text("Vibrato");
    rig.key(Key::Enter, NONE);
    let keys = rig.tracks()[1].clone();
    assert_eq!(keys.props.control_names.get("cc1").map(String::as_str), Some("Vibrato"));
    assert_eq!(rig.undo_title().as_deref(), Some("Name a controller of the tracks"));
    assert_eq!(rig.editor().lanes[0].control.name, "Vibrato");
    assert!(rig.texts_in(rig.editor().lanes[0].label).iter().any(|t| t == "Vibrato"));
    rig.look_at("renamed", rig.editor().lanes[0].label.union(rig.editor().lanes[0].rect).expand(4.0));
    // The menu goes by it too; an empty name gives Mod wheel back.
    rig.click(rig.editor().lanes[0].label.center(), NONE);
    assert!(titles(&rig).iter().any(|t| t == "✓ Vibrato"), "{:?}", titles(&rig));
    rig.choose("Rename…");
    rig.key(Key::Backspace, NONE);
    rig.key(Key::Enter, NONE);
    assert!(rig.tracks()[1].props.control_names.is_empty());
    assert_eq!(rig.editor().lanes[0].control.name, "Mod wheel");
    // Velocity has no other name.
    rig.click(rig.editor().lanes[0].label.center(), NONE);
    rig.choose("Velocity");
    rig.click(rig.editor().lanes[0].label.center(), NONE);
    let rename = rig.app.context_menu().unwrap().into_iter().find_map(|line| match line {
        moody_ui::MenuItem::Action { title, enabled, .. } if title == "Rename…" => Some(enabled),
        _ => None,
    });
    assert_eq!(rename, Some(false));
}

#[test]
fn a_double_click_on_an_event_types_its_value_and_one_off_the_events_adds_the_value_held_there() {
    let (mut rig, id) = keys("lanes-double");
    show_wheel(&mut rig);
    let dot = rig.editor().lanes[0].event(0).unwrap();
    rig.double_click(dot);
    rig.look_at("typing", rig.editor().lanes[0].rect.expand(4.0));
    rig.text("99");
    rig.key(Key::Enter, NONE);
    assert_eq!(events(&rig, id, WHEEL), [(0, 99)]);
    assert_eq!(rig.undo_title().as_deref(), Some("Set controller values"));
    // Escape leaves it as it was; a value out of range is refused in words.
    rig.double_click(rig.editor().lanes[0].event(0).unwrap());
    rig.text("5");
    rig.key(Key::Escape, NONE);
    assert_eq!(events(&rig, id, WHEEL), [(0, 99)]);
    rig.double_click(rig.editor().lanes[0].event(0).unwrap());
    rig.text("300");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.message(), "“300” is not a value: a whole number from 0 to 127");
    assert_eq!(events(&rig, id, WHEEL), [(0, 99)]);
    // Off the events, at beat 2 low in the lane: the 99 held there.
    rig.double_click(in_lane(&rig, 2.0 * BEAT, 10));
    assert_eq!(events(&rig, id, WHEEL), [(0, 99), (2 * PPQ, 99)]);
    assert_eq!(rig.undo_title().as_deref(), Some("Add a controller event"));
}

#[test]
fn command_c_and_command_v_copy_and_paste_events_when_events_were_selected_last() {
    let (mut rig, id) = keys("lanes-paste");
    show_wheel(&mut rig);
    rig.click(rig.editor().lanes[0].event(0).unwrap(), NONE);
    rig.key(Key::C, CMD);
    assert_eq!(rig.app.session().control_clip().map(|c| c.len()), Some(1), "the event, not the notes");
    rig.app.session_mut().view_mut().cursor = 4.0 * BEAT;
    rig.key(Key::V, CMD);
    assert_eq!(events(&rig, id, WHEEL), [(0, 30), (4 * PPQ, 30)]);
    assert_eq!(rig.undo_title().as_deref(), Some("Paste controller events"));
    assert_eq!(rig.notes_of(id).len(), 2);
    // ⌘X takes the selected (the pasted) out.
    rig.key(Key::X, CMD);
    assert_eq!(events(&rig, id, WHEEL), [(0, 30)]);
    assert_eq!(rig.undo_title().as_deref(), Some("Cut controller events"));
}

#[test]
fn a_controller_moved_to_the_track_s_row_says_so_in_the_lane_and_the_row_says_when_items_have_it_too() {
    let (mut rig, id) = keys("lanes-convert");
    show_wheel(&mut rig);
    rig.app.session_mut().run("control.add", json!({ "kind": "cc1", "beat": 4.0, "value": 90 })).unwrap();
    rig.frame(vec![], NONE);
    rig.click(rig.editor().lanes[0].label.center(), NONE);
    rig.choose("Controller to track automation");
    assert!(events(&rig, id, WHEEL).is_empty());
    assert_eq!(rig.undo_title().as_deref(), Some("Controller to track automation"));
    let row = rig.tracks()[1].automation.of(&AutoTarget::Cc { number: 1 }).expect("a row for the wheel").id;
    assert_eq!(rig.auto_points(row).first(), Some(&(0.0, 30.0)));
    assert!(rig.texts_in(rig.editor().lanes[0].rect).iter().any(|t| t == "also automated on the track"));
    // Drawn into the item again: the row says the items have it too.
    rig.app.session_mut().run("control.add", json!({ "item": id.to_string(), "kind": "cc1", "beat": 2.0, "value": 64 })).unwrap();
    rig.frame(vec![], NONE);
    rig.on_track(1, "automation.toggle", json!({}));
    let head = rig.auto_row(row).head;
    assert!(rig.texts_in(head).iter().any(|t| t == "also in items"), "{:?}", rig.texts_in(head));
    rig.look_at("row", head.expand(4.0));
    rig.look_at("lane", rig.editor().lanes[0].rect.union(rig.editor().lanes[0].label).expand(4.0));
    // And back, from the row's menu, for the selected item.
    rig.app.session_mut().view_mut().selection.items = [id].into();
    rig.right_click(head.center(), NONE);
    rig.choose("Automation to items");
    assert_eq!(rig.undo_title().as_deref(), Some("Automation to items"));
    assert!(rig.auto_points(row).is_empty());
    assert_eq!(events(&rig, id, WHEEL)[0], (0, 30));
}

#[test]
fn the_program_lane_shows_each_program_as_a_block_with_its_name() {
    let (mut rig, id) = keys("lanes-program");
    let program = |bank, value, at| Control { at, ch: 0, kind: ControlKind::Program { bank }, value };
    let mut clip = rig.app.session().project().item(id).unwrap().item.midi().unwrap().clip.as_ref().clone();
    clip.controls.extend([program(None, 4, 0), program(Some(1), 12, 4 * PPQ)]);
    clip.sort();
    let mut item = rig.app.session().project().item(id).unwrap().item.clone();
    if let Content::Midi(m) = &mut item.content {
        *m.clip_mut() = clip;
    }
    rig.app.session_mut().edit("Programs", |t| t.apply(Op::SetItem(item))).unwrap();
    rig.frame(vec![], NONE);
    rig.click(rig.editor().lanes[0].label.center(), NONE);
    assert!(titles(&rig).iter().any(|t| t == "Program"), "{:?}", titles(&rig));
    rig.choose("Program");
    let e = rig.editor();
    assert_eq!(e.lanes[0].control.events.len(), 2, "both banks in the one lane");
    let texts = rig.texts_in(e.lanes[0].rect);
    assert!(
        texts.iter().any(|t| t == "4") && texts.iter().any(|t| t == "12 (bank 1)"),
        "named as the timeline names them: {texts:?}"
    );
    rig.look_at("program", e.lanes[0].rect.union(e.lanes[0].label).expand(4.0));
    // Draw writes a program; moving one up changes its number.
    rig.app.session_mut().run("control.add", json!({ "kind": "program", "beat": 2.0, "value": 7 })).unwrap();
    rig.frame(vec![], NONE);
    assert_eq!(rig.editor().lanes[0].control.events.len(), 3);
}

#[test]
fn a_right_click_on_a_controller_event_opens_the_events_menu() {
    let (mut rig, id) = keys("lanes-event-menu");
    show_wheel(&mut rig);
    rig.app.session_mut().run("control.add", json!({ "kind": "cc1", "beat": 2.0, "value": 64 })).unwrap();
    rig.frame(vec![], NONE);
    let n = rig.editor().lanes[0].control.events.iter().find(|(_, _, v)| *v == 64).unwrap().0;
    let dot = rig.editor().lanes[0].event(n).unwrap();
    rig.right_click(dot, NONE);
    let ids = rig.menu_ids();
    assert!(ids.contains(&"control.delete") && ids.contains(&"control.to_automation"), "{ids:?}");
    rig.choose("Delete controller events");
    assert_eq!(events(&rig, id, WHEEL), [(0, 30)]);
    // The lane's empty space has no menu.
    rig.right_click(in_lane(&rig, 5.0 * BEAT, 100), NONE);
    assert!(rig.app.context_menu().is_none());
}
