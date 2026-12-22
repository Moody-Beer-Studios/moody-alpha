//! Automation lanes (X-7): `A` shows them under their tracks; a lane is added by choosing
//! what it moves; points are drawn, moved and deleted; the header's mode control; values
//! as text; rows beside take lanes; a frozen track; and writing with touch and latch while
//! the simulated device plays, one undo step a pass.

use super::*;
use moody_model::{AutoMode, AutoTarget};

fn points_of(rig: &Rig, id: moody_model::AutoId) -> Vec<(f64, f64)> {
    rig.auto_points(id)
}

fn add_point(rig: &mut Rig, id: moody_model::AutoId, t: f64, v: f64) {
    let args = serde_json::json!({ "lane": id.to_string(), "seconds": t, "value": v });
    rig.app.session_mut().run("automation.add_point", args).unwrap();
    rig.frame(vec![], NONE);
}

#[test]
fn a_shows_and_hides_the_automation_lanes_under_each_track_that_has_them() {
    let mut rig = Rig::new("auto-toggle");
    let before = rig.app.layout().rows_height;
    let gain = rig.automate(1, "gain");
    // Adding a lane shows the lanes.
    let rows = rig.auto_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].track, rig.tracks()[1].id);
    let l = rig.app.layout();
    assert!(rows[0].rect.top() >= l.lanes.top() + l.rows[1].0 + l.rows[1].1 - 1.0, "under its track: {:?}", rows[0]);
    assert!(rig.app.layout().rows_height > before);
    assert_eq!(rig.texts_in(rows[0].head)[0], "Gain");
    rig.key(Key::A, NONE);
    assert!(rig.auto_rows().is_empty());
    assert_eq!(rig.app.layout().rows_height, before);
    rig.key(Key::A, NONE);
    assert_eq!(rig.auto_row(gain).lane, gain);
    assert_eq!(rig.app.shortcut("automation.toggle"), Some("A".into()));
    let automation = rig.app.menus().into_iter().find(|m| m.title == "Automation").unwrap();
    assert!(automation.lines().into_iter().any(|i| matches!(i, moody_ui::MenuItem::Action { id: "automation.add", .. })));
}

#[test]
fn a_lane_is_added_by_choosing_a_parameter_of_the_track_in_the_palette() {
    let mut rig = Rig::new("auto-palette");
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "utility" }));
    rig.key(Key::K, CMD);
    rig.text("Add automation lane");
    rig.key(Key::Enter, NONE);
    let choices = rig.app.palette_choices().unwrap();
    for title in ["Gain", "Pan", "Mute", "Utility · Gain", "Utility · Width"] {
        assert!(choices.contains(&title.to_string()), "{title} is not offered: {choices:?}");
    }
    rig.text("width");
    rig.key(Key::Enter, NONE);
    let lanes = &rig.tracks()[0].automation.lanes;
    assert_eq!(lanes.len(), 1);
    assert_eq!(lanes[0].name, "Utility · Width");
    assert!(matches!(lanes[0].target, AutoTarget::Param { .. }));
    assert_eq!(rig.undo_title(), Some("Add automation lane".into()));
}

#[test]
fn option_adds_a_point_with_a_click_and_draws_a_stretch_with_a_drag() {
    let mut rig = Rig::new("auto-draw");
    let pan = rig.automate(0, "pan");
    rig.click(rig.on_auto(pan, 1.0, 0.75), ALT);
    let points = points_of(&rig, pan);
    assert_eq!(points.len(), 1);
    assert!((points[0].0 - 1.0).abs() < 1e-6 && (points[0].1 - 0.5).abs() < 0.05, "{points:?}");
    assert_eq!(rig.undo_title(), Some("Add automation point".into()));
    // A stroke from 2 s to 3 s, low to high, shows its value as it goes.
    let (from, to) = (rig.on_auto(pan, 2.0, 0.0), rig.on_auto(pan, 3.0, 1.0));
    rig.press(from, ALT);
    rig.move_to(from + (to - from) * 0.5, ALT);
    rig.move_to(to, ALT);
    let row = rig.auto_row(pan);
    assert!(rig.texts_in(row.rect).contains(&"R100".to_string()), "{:?}", rig.texts_in(row.rect));
    rig.release(to, ALT);
    let lane = rig.auto_lane(pan);
    assert!((lane.value_at(2.0).unwrap() + 1.0).abs() < 0.05, "{:?}", lane.points);
    assert!((lane.value_at(3.0).unwrap() - 1.0).abs() < 0.05, "{:?}", lane.points);
    assert_eq!(rig.undo_title(), Some("Write automation".into()));
    rig.key(Key::Z, CMD);
    assert_eq!(points_of(&rig, pan).len(), 1, "one step");
}

#[test]
fn a_stroke_puts_a_point_on_each_grid_line_it_bends_at_and_a_straight_one_is_two_points() {
    let mut rig = Rig::new("auto-stroke");
    let pan = rig.automate(0, "pan");
    // A ramp over two seconds, drawn in forty moves of the hand: its two ends.
    let (from, to) = (rig.on_auto(pan, 2.0, 0.1), rig.on_auto(pan, 4.0, 0.9));
    rig.press(from, ALT);
    for n in 1..=40 {
        rig.move_to(from + (to - from) * (n as f32 / 40.0), ALT);
    }
    rig.release(to, ALT);
    let points = points_of(&rig, pan);
    assert_eq!(points.iter().map(|p| p.0).collect::<Vec<_>>(), [2.0, 4.0], "{points:?}");
    rig.key(Key::Z, CMD);
    // Up and down again: the ends and the turn, each on the grid.
    let top = rig.on_auto(pan, 3.0, 0.9);
    let back = rig.on_auto(pan, 4.0, 0.1);
    rig.press(from, ALT);
    for n in 1..=20 {
        rig.move_to(from + (top - from) * (n as f32 / 20.0), ALT);
    }
    for n in 1..=20 {
        rig.move_to(top + (back - top) * (n as f32 / 20.0), ALT);
    }
    rig.release(back, ALT);
    let points = points_of(&rig, pan);
    assert_eq!(points.iter().map(|p| p.0).collect::<Vec<_>>(), [2.0, 3.0, 4.0], "{points:?}");
    assert_eq!(rig.undo_title(), Some("Write automation".into()));
    rig.key(Key::Z, CMD);
    // From right to left it is the same stroke.
    rig.press(to, ALT);
    for n in 1..=40 {
        rig.move_to(to + (from - to) * (n as f32 / 40.0), ALT);
    }
    rig.release(from, ALT);
    let points = points_of(&rig, pan);
    assert_eq!(points.iter().map(|p| p.0).collect::<Vec<_>>(), [2.0, 4.0], "{points:?}");
    assert!(points[0].1 < points[1].1, "{points:?}");
    rig.key(Key::Z, CMD);
    // ⌘ leaves the grid: a wavy hand is still a handful of points, not one a move.
    rig.press(from, STRETCH);
    for n in 1..=200 {
        let x = n as f32 / 200.0;
        let wave = egui::vec2(0.0, 6.0 * (x * 12.0).sin());
        rig.move_to(from + (to - from) * x + wave, STRETCH);
    }
    rig.release(to, STRETCH);
    let count = points_of(&rig, pan).len();
    assert!((4..=30).contains(&count), "{count} points for 200 moves");
}

#[test]
fn a_rubber_band_selects_the_points_of_a_lane_and_option_draws() {
    let mut rig = Rig::new("auto-band");
    let pan = rig.automate(0, "pan");
    for (t, v) in [(1.0, -1.0), (2.0, 1.0), (3.0, -1.0), (4.0, 1.0)] {
        add_point(&mut rig, pan, t, v);
    }
    // From empty space over the two in the middle, the lane's whole height.
    let (from, to) = (rig.on_auto(pan, 1.5, 0.5), rig.on_auto(pan, 3.4, 0.5));
    let row = rig.auto_row(pan).rect;
    rig.press(pos2(from.x, row.top() + 1.0), NONE);
    rig.move_to(pos2((from.x + to.x) * 0.5, row.center().y), NONE);
    rig.move_to(pos2(to.x, row.bottom() - 1.0), NONE);
    rig.look_at("band", row);
    rig.release(pos2(to.x, row.bottom() - 1.0), NONE);
    assert_eq!(rig.app.auto_points_selected(pan), [1, 2]);
    let before = rig.cursor();
    // ⇧ adds to them; the playhead has stayed where it was.
    rig.drag(pos2(rig.on_auto(pan, 3.6, 0.5).x, row.top() + 1.0), pos2(rig.on_auto(pan, 4.4, 0.5).x, row.bottom() - 1.0), SHIFT);
    assert_eq!(rig.app.auto_points_selected(pan), [1, 2, 3]);
    assert_eq!(rig.cursor(), before);
    rig.key(Key::Delete, NONE);
    assert_eq!(points_of(&rig, pan), [(1.0, -1.0)]);
    // ⌥: a click adds a point, a drag draws.
    rig.click(rig.on_auto(pan, 2.0, 0.75), ALT);
    assert_eq!(points_of(&rig, pan).len(), 2);
    assert_eq!(rig.undo_title(), Some("Add automation point".into()));
    rig.drag(rig.on_auto(pan, 5.0, 0.2), rig.on_auto(pan, 6.0, 0.8), ALT);
    assert_eq!(rig.undo_title(), Some("Write automation".into()));
    assert_eq!(points_of(&rig, pan).len(), 4);
    // A plain click on empty space lets go of the points and places the playhead.
    rig.click(rig.on_auto(pan, 7.0, 0.5), NONE);
    assert_eq!((rig.app.auto_points_selected(pan), rig.cursor()), (vec![], 7.0));
}

#[test]
fn a_drag_moves_points_with_their_value_as_text_and_delete_removes_them() {
    let mut rig = Rig::new("auto-select");
    let gain = rig.automate(0, "gain");
    add_point(&mut rig, gain, 1.0, 0.0);
    add_point(&mut rig, gain, 2.0, -6.0);
    let from = rig.on_auto(gain, 2.0, moody_ui::fader_pos(-6.0));
    let to = rig.on_auto(gain, 2.0, moody_ui::fader_pos(-12.0));
    rig.press(from, CMD);
    rig.move_to(from + (to - from) * 0.5, CMD);
    rig.move_to(to, CMD);
    let texts = rig.texts_in(rig.auto_row(gain).rect);
    assert!(texts.iter().any(|t| t.ends_with(" dB")), "the value shows while dragging: {texts:?}");
    rig.release(to, CMD);
    let points = points_of(&rig, gain);
    assert!((points[1].1 + 12.0).abs() < 0.5, "{points:?}");
    assert_eq!(points[1].0, 2.0, "⌘ suspended snap and nothing moved sideways");
    assert_eq!(rig.undo_title(), Some("Move automation point".into()));
    // ⇧ adds the first to the selection; Delete takes both.
    rig.click(rig.on_auto(gain, 1.0, moody_ui::fader_pos(0.0)), Modifiers::SHIFT);
    rig.key(Key::Delete, NONE);
    assert!(points_of(&rig, gain).is_empty());
    assert_eq!(rig.undo_title(), Some("Delete automation points".into()));
    // The items are where they were.
    assert_eq!(rig.items(0).len(), 1);
}

#[test]
fn shift_pressed_while_dragging_a_point_makes_the_rest_finer_and_keeps_what_was_dragged() {
    let mut rig = Rig::new("auto-shift-mid-drag");
    let gain = rig.automate(0, "gain");
    add_point(&mut rig, gain, 2.0, -6.0);
    let from = rig.on_auto(gain, 2.0, moody_ui::fader_pos(-6.0));
    let height = rig.on_auto(gain, 2.0, 0.0).y - rig.on_auto(gain, 2.0, 1.0).y;
    // Up 4 plain, 10 with ⇧ (as 1), 4 plain: as 9 plain all the way.
    rig.press(from, NONE);
    rig.move_to(from - vec2(0.0, 4.0), NONE);
    rig.move_to(from - vec2(0.0, 4.0), SHIFT);
    rig.move_to(from - vec2(0.0, 14.0), SHIFT);
    rig.move_to(from - vec2(0.0, 14.0), NONE);
    rig.move_to(from - vec2(0.0, 18.0), NONE);
    rig.release(from - vec2(0.0, 18.0), NONE);
    let points = points_of(&rig, gain);
    let want = moody_ui::fader_pos(-6.0) + 9.0 / height as f64;
    assert!(want < 1.0, "{want}: the row has room for it");
    assert!((moody_ui::fader_pos(points[0].1) - want).abs() < 1e-3, "{points:?} for {want}");
    assert_eq!(points[0].0, 2.0);
}

#[test]
fn option_dragging_a_segment_bends_it_the_way_the_hand_goes_and_a_double_click_straightens_it() {
    let mut rig = Rig::new("auto-bend");
    let pan = rig.automate(0, "pan");
    add_point(&mut rig, pan, 1.0, -1.0);
    add_point(&mut rig, pan, 3.0, 1.0);
    add_point(&mut rig, pan, 5.0, -1.0);
    let bends = |rig: &Rig| rig.auto_lane(pan).points.iter().map(|p| p.bend).collect::<Vec<f64>>();
    // On the rising segment, halfway: up bends it sooner.
    let on = rig.on_auto(pan, 2.0, 0.5);
    let up = on - egui::vec2(0.0, 40.0);
    rig.press(on, ALT);
    rig.move_to(on + (up - on) * 0.5, ALT);
    rig.move_to(up, ALT);
    assert!(bends(&rig)[0] > 0.0, "the bend shows while dragging");
    rig.release(up, ALT);
    assert!((bends(&rig)[0] - 0.5).abs() < 1e-6, "{:?}", bends(&rig));
    assert_eq!(points_of(&rig, pan), [(1.0, -1.0), (3.0, 1.0), (5.0, -1.0)], "no point moved");
    assert_eq!(rig.undo_title(), Some("Bend automation segment".into()));
    // The segment is taken hold of where it now is, not where the line was.
    let on_curve = |rig: &Rig| {
        let lane = rig.auto_lane(pan);
        rig.on_auto(pan, 2.0, lane.position(lane.value_at(2.0).unwrap()))
    };
    let curve = on_curve(&rig);
    rig.drag(curve, curve - egui::vec2(0.0, 20.0), ALT);
    assert!((bends(&rig)[0] - 0.75).abs() < 1e-6, "{:?}", bends(&rig));
    let curve = on_curve(&rig);
    assert!(on.y - curve.y > 8.0, "the curve left the line: {on:?} {curve:?}");
    // Nothing is under the old line: there ⌥ draws, as on any empty part of the lane.
    rig.drag(on, on + egui::vec2(0.0, 40.0), ALT);
    assert_eq!((bends(&rig)[0], points_of(&rig, pan).len()), (0.75, 4), "{:?}", rig.auto_lane(pan).points);
    rig.key(Key::Z, CMD);
    // On the falling one, up holds it high for longer: the curve follows the hand there too.
    let on = rig.on_auto(pan, 4.0, 0.5);
    rig.drag(on, on - egui::vec2(0.0, 40.0), ALT);
    assert!((bends(&rig)[1] + 0.5).abs() < 1e-6, "{:?}", bends(&rig));
    let lane = rig.auto_lane(pan);
    assert!(lane.value_at(4.0).unwrap() > 0.0, "above the line it was");
    // Without ⌥ a drag there lifts the line (`#autoedit`) and bends nothing.
    rig.drag(curve, curve + egui::vec2(0.0, 30.0), NONE);
    assert_eq!(rig.undo_title(), Some("Lift automation points".into()));
    rig.key(Key::Z, CMD);
    assert!((bends(&rig)[0] - 0.75).abs() < 1e-6);
    // Undo takes one bend back; ⌥-double-click on the curve straightens it.
    rig.key(Key::Z, CMD);
    assert_eq!(bends(&rig)[1], 0.0);
    rig.click(curve, ALT);
    rig.click(curve, ALT);
    assert_eq!(bends(&rig), [0.0, 0.0, 0.0]);
    assert_eq!(rig.undo_title(), Some("Bend automation segment".into()));
}

#[test]
fn a_click_on_an_automation_rows_header_selects_its_track_alone_whatever_is_held() {
    let mut rig = Rig::new("auto-head");
    let pan = rig.automate(0, "pan");
    let track = rig.tracks()[0].id;
    rig.click(rig.at(8.0, 0, 0.5), NONE);
    rig.click(rig.auto_row(pan).value.center(), CMD);
    assert_eq!(rig.app.session().view().selection.tracks, [track].into());
    rig.click(rig.auto_row(pan).value.center(), SHIFT);
    assert_eq!(rig.app.session().view().selection.tracks, [track].into());
}

#[test]
fn option_click_deletes_the_point_it_is_on() {
    let mut rig = Rig::new("auto-erase");
    let pan = rig.automate(0, "pan");
    add_point(&mut rig, pan, 1.0, 0.0);
    add_point(&mut rig, pan, 2.0, 0.5);
    rig.click(rig.on_auto(pan, 2.0, 0.75), ALT);
    assert_eq!(points_of(&rig, pan), [(1.0, 0.0)]);
}

#[test]
fn shift_option_drags_the_automation_inside_the_range() {
    let mut rig = Rig::new("auto-range");
    let pan = rig.automate(0, "pan");
    for (t, v) in [(0.0, 0.0), (1.0, 0.0), (1.5, 1.0), (2.0, 0.0), (4.0, 0.0)] {
        add_point(&mut rig, pan, t, v);
    }
    rig.app.session_mut().run("range.set", serde_json::json!({ "start": 1.0, "end": 2.0 })).unwrap();
    let from = rig.on_auto(pan, 1.5, 0.5);
    rig.drag(from, rig.on_auto(pan, 2.5, 0.5), PEN);
    let lane = rig.auto_lane(pan);
    assert!((lane.value_at(2.5).unwrap() - 1.0).abs() < 1e-6, "{:?}", lane.points);
    assert!(lane.value_at(1.5).unwrap().abs() < 1e-6, "{:?}", lane.points);
    assert_eq!(range(&rig), Some((2.0, 3.0)), "the range went with it");
    assert_eq!(rig.undo_title(), Some("Move automation in range".into()));
}

#[test]
fn the_header_steps_through_the_modes_and_says_which() {
    let mut rig = Rig::new("auto-mode");
    assert_eq!(rig.head(0).automation, None, "no lanes, no control");
    rig.automate(0, "gain");
    let control = rig.head(0).automation.expect("the control is on line 2");
    assert_eq!(rig.texts_in(control), ["read"]);
    for (want, mode) in [("touch", AutoMode::Touch), ("latch", AutoMode::Latch), ("off", AutoMode::Off), ("read", AutoMode::Read)]
    {
        rig.click(control.center(), NONE);
        assert_eq!(rig.tracks()[0].automation.mode, mode);
        assert_eq!(rig.texts_in(control), [want]);
    }
    assert!(control.right() <= rig.head(0).level.left(), "clear of the level");
}

#[test]
fn automation_rows_sit_under_take_lanes_and_neither_takes_the_others_presses() {
    let mut rig = Rig::new("auto-takes");
    rig.record(0, 1.0, 3.0);
    let pan = rig.automate(0, "pan");
    let row = rig.auto_row(pan);
    // Under the take rows and the empty one for a new take.
    let takes = rig.tracks()[0].lanes.len();
    assert!(row.rect.top() >= rig.on_lane(0.0, takes, 1.0).y - 1.0, "{row:?}");
    // A swipe on a lane row still chooses; a click on the automation row adds a point
    // there and changes nothing of what plays.
    rig.swipe(rig.on_lane(1.2, 0, 0.5), rig.on_lane(2.0, 0, 0.5));
    let shape = rig.shape(0);
    assert_eq!(rig.heard(0)[2], (1.25, 2.0, 0));
    rig.click(rig.on_auto(pan, 1.5, 0.5), ALT);
    assert_eq!(rig.shape(0), shape);
    assert_eq!(points_of(&rig, pan).len(), 1);
    let names = rig.texts_in(row.head);
    assert_eq!(names[0], "Pan");
}

#[test]
fn a_frozen_track_keeps_its_fx_lanes_and_lets_its_fader_lanes_be_drawn() {
    let mut rig = Rig::new("auto-frozen");
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "utility" }));
    let fx = rig.tracks()[0].props.fx[0].id;
    let width = rig.automate(0, &format!("fx:{fx}:width"));
    let gain = rig.automate(0, "gain");
    let id = rig.tracks()[0].id;
    let mut props = rig.tracks()[0].props.clone();
    props.freeze = Some(moody_model::Freeze::new(moody_model::SourceId::new(), "stale"));
    rig.app.session_mut().edit("Freeze", |t| t.apply(moody_model::Op::SetTrack { id, props })).unwrap();
    rig.frame(vec![], NONE);
    rig.click(rig.on_auto(width, 1.0, 0.5), ALT);
    assert!(points_of(&rig, width).is_empty());
    assert!(rig.app.message().contains("frozen"), "{}", rig.app.message());
    rig.click(rig.on_auto(gain, 1.0, 0.5), ALT);
    assert_eq!(points_of(&rig, gain).len(), 1);
}

#[test]
fn the_header_says_the_value_at_the_playhead_in_the_parameters_units() {
    let mut rig = Rig::new("auto-value");
    let gain = rig.automate(0, "gain");
    let pan = rig.automate(0, "pan");
    add_point(&mut rig, gain, 0.0, -6.0);
    add_point(&mut rig, pan, 0.0, -0.3);
    add_point(&mut rig, pan, 2.0, 1.0);
    assert_eq!(rig.texts_in(rig.auto_row(gain).value), ["−6.0 dB"]);
    assert_eq!(rig.texts_in(rig.auto_row(pan).value), ["L30"]);
    rig.stand_at(2.0);
    assert_eq!(rig.texts_in(rig.auto_row(pan).value), ["R100"]);
    // The mixer's strip follows the lane too.
    rig.open_mixer();
    let strip = rig.strip(0);
    assert!(rig.texts_in(strip.rect).contains(&"R100".to_string()), "{:?}", rig.texts_in(strip.rect));
    assert!(rig.texts_in(strip.level).contains(&"−6.0 dB".to_string()));
}

/// A simulated window playing a flat file on one track, its gain automated, the mixer open.
fn playing(test: &str, mode: &str) -> (Rig, moody_model::AutoId) {
    let mut rig = Rig::simulated(test, vec![flat(&format!("{test}.wav"), 0.5)]);
    let gain = rig.automate(0, "gain");
    rig.on_track(0, "automation.set_mode", serde_json::json!({ "mode": mode }));
    rig.open_mixer();
    (rig, gain)
}

#[test]
fn touch_writes_what_the_fader_does_while_held_and_one_undo_step_when_the_transport_stops() {
    let (mut rig, gain) = playing("auto-touch", "touch");
    rig.key(Key::Space, NONE);
    rig.wait(0.5);
    let strip = rig.strip(0);
    let cap = rig.fader_cap(&strip, 0.0);
    rig.press(cap, NONE);
    let down = rig.fader_cap(&strip, -20.0);
    rig.move_to(down, NONE);
    for _ in 0..10 {
        rig.wait(0.05);
    }
    // Heard at once: the engine plays the value held.
    let heard = rig.listen(0.1);
    let level = heard[heard.len() - 2];
    assert!((level - 0.5 * 0.1).abs() < 0.005, "{level}");
    assert_eq!(rig.texts_in(rig.auto_row(gain).value), ["−20.0 dB"]);
    rig.release(down, NONE);
    for _ in 0..6 {
        rig.wait(0.05);
    }
    rig.key(Key::Space, NONE);
    rig.wait(0.1);
    assert_eq!(rig.undo_title(), Some("Write automation".into()));
    assert_eq!(rig.tracks()[0].props.gain_db, 0.0, "the fader's own value stays");
    let lane = rig.auto_lane(gain);
    assert!(lane.points.len() <= 8, "thinned: {:?}", lane.points);
    let first = lane.points[0].t;
    assert!((lane.value_at(first + 0.3).unwrap() + 20.0).abs() < 0.5, "{:?}", lane.points);
    // Back to where it was (the fader's 0 dB) after it was let go.
    assert!(lane.value_at(lane.points.last().unwrap().t + 0.1).unwrap().abs() < 1e-6, "{:?}", lane.points);
    rig.key(Key::Z, CMD);
    assert!(rig.auto_lane(gain).points.is_empty(), "the pass was one step");
}

#[test]
fn latch_holds_the_last_value_until_the_transport_stops() {
    let (mut rig, gain) = playing("auto-latch", "latch");
    rig.key(Key::Space, NONE);
    rig.wait(0.25);
    let strip = rig.strip(0);
    let cap = rig.fader_cap(&strip, 0.0);
    let down = rig.fader_cap(&strip, -12.0);
    rig.drag(cap, down, NONE);
    let let_go = rig.app.session().view().cursor;
    for _ in 0..10 {
        rig.wait(0.05);
    }
    assert_eq!(rig.app.held_automation().len(), 1, "still writing after the fader was let go");
    rig.key(Key::Space, NONE);
    rig.wait(0.1);
    let lane = rig.auto_lane(gain);
    assert!((lane.value_at(let_go + 0.4).unwrap() + 12.0).abs() < 0.5, "held on: {:?}", lane.points);
    assert!(rig.app.held_automation().is_empty());
}

#[test]
fn a_control_whose_lane_reads_stays_with_its_lane_and_says_why() {
    let (mut rig, gain) = playing("auto-read", "read");
    rig.app
        .session_mut()
        .run("automation.add_point", serde_json::json!({ "lane": gain.to_string(), "seconds": 0.0, "value": -6.0 }))
        .unwrap();
    rig.frame(vec![], NONE);
    let strip = rig.strip(0);
    let cap = rig.fader_cap(&strip, -6.0);
    rig.drag(cap, rig.fader_cap(&strip, 0.0), NONE);
    assert_eq!(rig.tracks()[0].props.gain_db, 0.0);
    assert_eq!(rig.auto_points(gain), [(0.0, -6.0)]);
    assert!(rig.app.message().contains("follows its automation"), "{}", rig.app.message());
}

#[test]
fn a_touch_pass_leaves_a_bypassed_lane_alone_and_the_fader_sets_the_volume() {
    let (mut rig, gain) = playing("auto-touch-bypassed", "touch");
    add_point(&mut rig, gain, 0.0, -6.0);
    rig.app.session_mut().run("automation.toggle_bypass", serde_json::json!({ "lane": gain.to_string() })).unwrap();
    rig.frame(vec![], NONE);
    rig.key(Key::Space, NONE);
    rig.wait(0.25);
    let strip = rig.strip(0);
    // The fader stands at its own value: the lane does not move it.
    let cap = rig.fader_cap(&strip, 0.0);
    rig.drag(cap, rig.fader_cap(&strip, -12.0), NONE);
    rig.wait(0.1);
    assert!(rig.app.held_automation().is_empty(), "no pass on a bypassed lane");
    rig.key(Key::Space, NONE);
    rig.wait(0.1);
    assert_eq!(rig.auto_points(gain), [(0.0, -6.0)], "its points stay as they were");
    assert!((rig.tracks()[0].props.gain_db + 12.0).abs() < 0.5, "{}", rig.tracks()[0].props.gain_db);
    assert_eq!(rig.undo_title(), Some("Set track gain".into()));
}

#[test]
fn a_band_from_a_track_row_with_no_item_in_it_selects_the_points_it_holds() {
    let mut rig = Rig::new("auto-band-from-row");
    let pan = rig.automate(0, "pan");
    for (t, v) in [(3.0, 0.0), (5.0, -0.5), (6.0, 0.5)] {
        add_point(&mut rig, pan, t, v);
    }
    // From the track's own row, past its item's end, down over the lane under it.
    let row = rig.auto_row(pan).rect;
    let to = pos2(rig.on_auto(pan, 6.5, 0.5).x, row.bottom() - 1.0);
    rig.press(rig.at(4.5, 0, 0.3), NONE);
    rig.move_to(pos2(to.x - 20.0, row.center().y), NONE);
    rig.move_to(to, NONE);
    rig.release(to, NONE);
    assert_eq!((rig.selected(), rig.app.auto_points_selected(pan)), (0, vec![1, 2]));
    rig.key(Key::Delete, NONE);
    assert_eq!(points_of(&rig, pan), [(3.0, 0.0)]);
    rig.key(Key::Z, CMD);
    // With an item in the band it is the item's, and the points are let go of.
    rig.drag(rig.at(4.5, 0, 0.3), to, NONE);
    assert_eq!(rig.app.auto_points_selected(pan), [1, 2]);
    rig.drag(rig.at(4.5, 0, 0.3), pos2(rig.on_auto(pan, 2.5, 0.5).x, row.bottom() - 1.0), NONE);
    assert_eq!((rig.selected(), rig.app.auto_points_selected(pan)), (1, vec![]));
}

#[test]
fn a_band_takes_the_points_of_every_lane_it_crosses_and_they_move_and_go_together() {
    let mut rig = Rig::new("auto-band-lanes");
    let (one, two) = (rig.automate(0, "pan"), rig.automate(1, "pan"));
    for (lane, t) in [(one, 5.0), (one, 6.0), (one, 8.0), (two, 5.0), (two, 7.0)] {
        add_point(&mut rig, lane, t, 0.0);
    }
    let (top, foot) = (rig.auto_row(one).rect, rig.auto_row(two).rect);
    let to = pos2(rig.on_auto(two, 7.5, 0.5).x, foot.bottom() - 1.0);
    rig.press(pos2(rig.on_auto(one, 4.5, 0.5).x, top.top() + 1.0), NONE);
    rig.move_to(pos2(to.x - 20.0, top.bottom()), NONE);
    rig.move_to(to, NONE);
    rig.release(to, NONE);
    assert_eq!((rig.app.auto_points_selected(one), rig.app.auto_points_selected(two)), (vec![0, 1], vec![0, 1]));
    assert_eq!(rig.selected(), 0, "a band from an automation lane leaves the items");
    // A drag of one of them takes them all: a second later, a quarter of the travel up.
    rig.drag(rig.on_auto(one, 5.0, 0.5), rig.on_auto(one, 6.0, 0.75), NONE);
    let near = |points: Vec<(f64, f64)>, want: &[(f64, f64)]| {
        assert_eq!(points.len(), want.len(), "{points:?}");
        for (p, w) in points.iter().zip(want) {
            assert!((p.0 - w.0).abs() < 1e-6 && (p.1 - w.1).abs() < 0.02, "{points:?} is not {want:?}");
        }
    };
    near(points_of(&rig, one), &[(6.0, 0.5), (7.0, 0.5), (8.0, 0.0)]);
    near(points_of(&rig, two), &[(6.0, 0.5), (8.0, 0.5)]);
    assert_eq!(rig.undo_title(), Some("Move automation points".into()));
    // They stay selected where they went, one undo takes them all back, and Delete all away.
    assert_eq!((rig.app.auto_points_selected(one), rig.app.auto_points_selected(two)), (vec![0, 1], vec![0, 1]));
    rig.key(Key::Z, CMD);
    near(points_of(&rig, two), &[(5.0, 0.0), (7.0, 0.0)]);
    near(points_of(&rig, one), &[(5.0, 0.0), (6.0, 0.0), (8.0, 0.0)]);
    rig.key(Key::Delete, NONE);
    assert_eq!((points_of(&rig, one), points_of(&rig, two)), (vec![(8.0, 0.0)], vec![]));
    assert_eq!(rig.undo_title(), Some("Delete automation points".into()));
}

#[test]
fn escape_while_the_fader_writes_in_touch_lets_the_lane_go_back_to_its_curve() {
    let (mut rig, _) = playing("auto-touch-escape", "touch");
    rig.key(Key::Space, NONE);
    rig.wait(0.5);
    let strip = rig.strip(0);
    let cap = rig.fader_cap(&strip, 0.0);
    rig.press(cap, NONE);
    let down = rig.fader_cap(&strip, -20.0);
    rig.move_to(down, NONE);
    for _ in 0..6 {
        rig.wait(0.05);
    }
    assert_eq!(rig.app.held_automation().len(), 1, "held while the button is down");
    rig.key(Key::Escape, NONE);
    for _ in 0..4 {
        rig.wait(0.05);
    }
    assert!(rig.app.held_automation().is_empty(), "Escape let the control go, as the button would");
    rig.release(down, NONE);
    rig.key(Key::Space, NONE);
}

/// A gain lane with points at 1 to 6 s, at −12, −6, −6, −6, −6 and −12 dB.
fn plateau(test: &str) -> (Rig, moody_model::AutoId) {
    let mut rig = Rig::new(test);
    let gain = rig.automate(0, "gain");
    for (t, v) in [(1.0, -12.0), (2.0, -6.0), (3.0, -6.0), (4.0, -6.0), (5.0, -6.0), (6.0, -12.0)] {
        add_point(&mut rig, gain, t, v);
    }
    (rig, gain)
}

#[test]
fn a_drag_on_the_line_lifts_its_two_points_with_a_new_point_just_outside_each_edge() {
    let (mut rig, gain) = plateau("auto-lift-line");
    let on = rig.on_auto(gain, 2.5, moody_ui::fader_pos(-6.0));
    let row = rig.auto_row(gain);
    rig.move_to(on, NONE);
    assert!(rig.texts_in(row.rect).contains(&"Lift this line".to_string()), "{:?}", rig.texts_in(row.rect));
    rig.look_at("hover", row.rect.with_max_x(rig.on_auto(gain, 7.0, 0.0).x));
    rig.press(on, NONE);
    rig.move_to(on - vec2(0.0, 4.0), NONE);
    rig.move_to(on - vec2(0.0, 8.0), NONE);
    let texts = rig.texts_in(row.rect);
    assert!(texts.iter().any(|t| t.contains("−6.0 dB → ") && t.starts_with('+')), "the lift says by how much: {texts:?}");
    rig.look_at("lifting", row.rect.with_max_x(rig.on_auto(gain, 7.0, 0.0).x));
    rig.release(on - vec2(0.0, 8.0), NONE);
    let points = points_of(&rig, gain);
    assert_eq!(points.len(), 8, "{points:?}");
    assert!((points[1].0 - 1.99).abs() < 1e-9 && (points[1].1 + 6.0).abs() < 0.1, "the edge before, on the ramp: {points:?}");
    assert!((points[4].0 - 3.01).abs() < 1e-9 && (points[4].1 + 6.0).abs() < 1e-6, "the edge after: {points:?}");
    assert!(points[2].1 > -6.0 && (points[2].1 - points[3].1).abs() < 1e-6, "both went up together: {points:?}");
    assert_eq!(points[5].1, -6.0, "the rest stay");
    assert_eq!(rig.app.auto_points_selected(gain), [2, 3], "the lifted points are selected");
    assert_eq!(rig.undo_title(), Some("Lift automation points".into()));
    rig.key(Key::Z, CMD);
    assert_eq!(points_of(&rig, gain).len(), 6, "one undo step");
}

#[test]
fn a_drag_on_a_line_between_selected_points_lifts_them_all_and_a_drag_on_a_point_adds_none() {
    let (mut rig, gain) = plateau("auto-lift-selection");
    for (n, t) in [2.0, 3.0, 4.0, 5.0].into_iter().enumerate() {
        rig.click(rig.on_auto(gain, t, moody_ui::fader_pos(-6.0)), if n == 0 { NONE } else { SHIFT });
    }
    assert_eq!(rig.app.auto_points_selected(gain), [1, 2, 3, 4]);
    let on = rig.on_auto(gain, 3.5, moody_ui::fader_pos(-6.0));
    rig.move_to(on, NONE);
    let row = rig.auto_row(gain);
    assert!(rig.texts_in(row.rect).contains(&"Lift the 4 selected points".to_string()), "{:?}", rig.texts_in(row.rect));
    rig.drag(on, on + vec2(0.0, 6.0), NONE);
    let points = points_of(&rig, gain);
    assert_eq!(points.len(), 8, "{points:?}");
    assert!((2..6).all(|n| points[n].1 < -6.0 && (points[n].1 - points[2].1).abs() < 1e-6), "all four went down: {points:?}");
    assert!((points[1].0 - 1.99).abs() < 1e-9 && (points[6].0 - 5.01).abs() < 1e-9, "{points:?}");
    assert_eq!(rig.app.auto_points_selected(gain), [2, 3, 4, 5]);
    // A drag on one of them moves the four and adds nothing.
    let point = rig.on_auto(gain, 3.0, moody_ui::fader_pos(points[3].1));
    rig.drag(point, point - vec2(0.0, 6.0), NONE);
    assert_eq!(points_of(&rig, gain).len(), 8);
    assert_eq!(rig.undo_title(), Some("Move automation points".into()));
}

#[test]
fn the_handles_of_the_box_round_selected_points_tilt_and_scale_them() {
    let (mut rig, gain) = plateau("auto-shape");
    for (n, t) in [2.0, 3.0, 4.0, 5.0].into_iter().enumerate() {
        rig.click(rig.on_auto(gain, t, moody_ui::fader_pos(-6.0)), if n == 0 { NONE } else { SHIFT });
    }
    let b = rig.app.auto_shape_box(gain).expect("a box round the four");
    assert_eq!(b.which, [1, 2, 3, 4]);
    let right = b.handle(moody_ui::AutoHandle::TiltRight);
    rig.move_to(right, NONE);
    let row = rig.auto_row(gain);
    assert!(rig.texts_in(row.rect).contains(&"Tilt the right end".to_string()), "{:?}", rig.texts_in(row.rect));
    rig.press(right, NONE);
    rig.move_to(right + vec2(0.0, 5.0), NONE);
    rig.move_to(right + vec2(0.0, 10.0), NONE);
    let texts = rig.texts_in(row.rect);
    assert!(texts.iter().any(|t| t.starts_with("Tilt the right end: ") && t.ends_with("at the end")), "{texts:?}");
    rig.look_at("tilting", row.rect.with_max_x(rig.on_auto(gain, 7.0, 0.0).x));
    rig.release(right + vec2(0.0, 10.0), NONE);
    let points = points_of(&rig, gain);
    assert_eq!(points.len(), 6, "a handle adds no points");
    assert!((points[1].1 + 6.0).abs() < 1e-6, "the first stays: {points:?}");
    assert!(points[4].1 < points[3].1 && points[3].1 < points[2].1 && points[2].1 < -6.0, "lower toward the end: {points:?}");
    assert_eq!(rig.undo_title(), Some("Tilt or scale automation points".into()));
    // The top middle scales toward the floor: lower, still in order.
    let top = rig.app.auto_shape_box(gain).unwrap().handle(moody_ui::AutoHandle::Scale);
    rig.drag(top, top + vec2(0.0, 6.0), NONE);
    let scaled = points_of(&rig, gain);
    assert!((1..5).all(|n| scaled[n].1 < points[n].1), "{scaled:?}");
    assert!(scaled[4].1 < scaled[1].1);
}

#[test]
fn the_rows_head_types_the_value_of_the_selected_points_and_the_others_move_with_the_first() {
    let (mut rig, gain) = plateau("auto-typed");
    rig.click(rig.on_auto(gain, 1.0, moody_ui::fader_pos(-12.0)), NONE);
    rig.click(rig.on_auto(gain, 2.0, moody_ui::fader_pos(-6.0)), SHIFT);
    rig.click(rig.on_auto(gain, 3.0, moody_ui::fader_pos(-6.0)), SHIFT);
    let row = rig.auto_row(gain);
    let texts = rig.texts_in(row.head);
    assert!(texts.contains(&"−12.0 dB …".to_string()) && texts.contains(&"3 pts".to_string()), "{texts:?}");
    rig.look_at("selected", row.head);
    rig.click(row.value.center(), NONE);
    rig.look_at("typing", row.head);
    rig.text("-3");
    rig.key(Key::Enter, NONE);
    let points = points_of(&rig, gain);
    let want = [-3.0, 3.0, 3.0, -6.0, -6.0, -12.0];
    assert!(points.iter().zip(want).all(|(p, v)| (p.1 - v).abs() < 1e-6), "{points:?}");
    assert_eq!(rig.undo_title(), Some("Set the value of automation points".into()));
    assert_eq!(rig.app.auto_points_selected(gain), [0, 1, 2]);
}

#[test]
fn a_point_under_the_pointer_says_its_bar_and_value() {
    let (mut rig, gain) = plateau("auto-hover");
    rig.move_to(rig.on_auto(gain, 2.0, moody_ui::fader_pos(-6.0)), NONE);
    let texts = rig.texts_in(rig.auto_row(gain).rect);
    // At 120 BPM in 4/4, 2 s is the second bar's first beat.
    assert!(texts.contains(&"2.1 · −6.0 dB".to_string()), "{texts:?}");
    rig.look_at("hover", rig.auto_row(gain).rect.with_max_x(rig.on_auto(gain, 4.0, 0.0).x));
}

#[test]
fn the_palette_and_a_bound_key_set_the_selected_points_value_starting_from_the_first_ones() {
    let test = "auto-typed-palette";
    let (mut rig, gain) = plateau(test);
    rig.click(rig.on_auto(gain, 1.0, moody_ui::fader_pos(-12.0)), NONE);
    rig.click(rig.on_auto(gain, 2.0, moody_ui::fader_pos(-6.0)), SHIFT);
    rig.key(Key::K, CMD);
    rig.text("Set the value of the selected points");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.palette_field().map(|(text, _)| text.to_string()), Some("−12.0 dB".into()), "the first one's value");
    rig.text("-9");
    rig.key(Key::Enter, NONE);
    let points = points_of(&rig, gain);
    assert!((points[0].1 + 9.0).abs() < 1e-6 && (points[1].1 + 3.0).abs() < 1e-6, "{points:?}");
    assert_eq!(rig.undo_title(), Some("Set the value of automation points".into()));
    // A key bound to it asks for the value in the palette.
    rig.write_config(test, "keymap.toml", "[[bind]]\nkey = \"alt+shift+v\"\naction = \"automation.set_selected_values\"\n");
    rig.key(Key::V, Modifiers { alt: true, shift: true, ..NONE });
    assert_eq!(rig.app.palette_field().map(|(text, _)| text.to_string()), Some("−9.0 dB".into()));
    rig.text("-12");
    rig.key(Key::Enter, NONE);
    let points = points_of(&rig, gain);
    assert!((points[0].1 + 12.0).abs() < 1e-6 && (points[1].1 + 6.0).abs() < 1e-6, "{points:?}");
}
