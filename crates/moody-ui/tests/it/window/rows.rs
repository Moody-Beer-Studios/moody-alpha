//! The rows under a track (Track Headers Compared `#try`, stage 3): a track's own
//! automation rows with their header (dot, name, W, cross, value bar), the row where
//! automation is added, and the heights of automation rows and take rows.

use super::*;

fn add_point(rig: &mut Rig, id: moody_model::AutoId, t: f64, v: f64) {
    let args = serde_json::json!({ "lane": id.to_string(), "seconds": t, "value": v });
    rig.app.session_mut().run("automation.add_point", args).unwrap();
    rig.frame(vec![], NONE);
}

/// How high the row with header `head` is: the header ends a point above the next.
fn high(head: egui::Rect) -> f32 {
    head.height() + 1.0
}

fn freeze(rig: &mut Rig, row: usize) {
    let id = rig.tracks()[row].id;
    let mut props = rig.tracks()[row].props.clone();
    props.freeze = Some(moody_model::Freeze::new(moody_model::SourceId::new(), "stale"));
    rig.app.session_mut().edit("Freeze", |t| t.apply(moody_model::Op::SetTrack { id, props })).unwrap();
    rig.frame(vec![], NONE);
}

#[test]
fn the_automation_icon_shows_and_hides_the_rows_of_its_own_track_and_a_those_of_all() {
    let mut rig = Rig::with_tracks("rows-per-track", &["a", "b"]);
    let gain = rig.automate(0, "gain");
    let pan = rig.automate(1, "pan");
    assert_eq!(rig.auto_rows().len(), 2);
    rig.click(rig.head(0).auto_rows.unwrap().center(), NONE);
    assert_eq!(rig.auto_rows().iter().map(|r| r.lane).collect::<Vec<_>>(), [pan], "the other track's stay");
    assert!(rig.app.layout().automation_adds.iter().all(|a| a.track == rig.tracks()[1].id));
    // The mode's word stays on a track with lanes, shown or not.
    assert_eq!(rig.texts_in(rig.head(0).automation.unwrap()), ["read"]);
    rig.click(rig.head(0).auto_rows.unwrap().center(), NONE);
    assert_eq!(rig.auto_rows().len(), 2);
    // A hides all while any shows, and shows all again.
    rig.click(rig.head(1).auto_rows.unwrap().center(), NONE);
    rig.key(Key::A, NONE);
    assert!(rig.auto_rows().is_empty());
    rig.key(Key::A, NONE);
    assert_eq!(rig.auto_rows().iter().map(|r| r.lane).collect::<Vec<_>>(), [gain, pan]);
    // On a track with no lane the icon shows the row where one is added.
    let mut rig = Rig::with_tracks("rows-per-track-none", &["a", "b"]);
    rig.click(rig.head(1).auto_rows.unwrap().center(), NONE);
    assert!(rig.auto_rows().is_empty());
    assert_eq!(rig.texts_in(rig.auto_add(1).head), ["+ Add automation"]);
}

#[test]
fn the_dot_bypasses_a_row_and_undo_puts_it_back() {
    let mut rig = Rig::with_tracks("rows-dot", &["a"]);
    let gain = rig.automate(0, "gain");
    rig.click(rig.auto_row(gain).dot.center(), NONE);
    assert!(rig.auto_lane(gain).bypass);
    assert_eq!(rig.undo_title().as_deref(), Some("Bypass automation lane or turn it back on"));
    rig.key(Key::Z, CMD);
    assert!(!rig.auto_lane(gain).bypass);
    rig.click(rig.auto_row(gain).dot.center(), NONE);
    rig.click(rig.auto_row(gain).dot.center(), NONE);
    assert!(!rig.auto_lane(gain).bypass);
}

#[test]
fn the_cross_hides_a_row_and_show_all_brings_the_hidden_ones_back() {
    let mut rig = Rig::with_tracks("rows-hide", &["a"]);
    let gain = rig.automate(0, "gain");
    let pan = rig.automate(0, "pan");
    add_point(&mut rig, gain, 1.0, -6.0);
    assert_eq!(rig.texts_in(rig.auto_add(0).head), ["+ Add automation", "Show all"]);
    let undo = rig.undo_title();
    rig.click(rig.auto_row(gain).hide.center(), NONE);
    assert_eq!(rig.auto_rows().iter().map(|r| r.lane).collect::<Vec<_>>(), [pan]);
    assert_eq!(rig.undo_title(), undo, "what is shown is no edit");
    assert_eq!(rig.auto_lane(gain).points.len(), 1, "hidden, it keeps its points and plays");
    assert_eq!(rig.texts_in(rig.auto_add(0).head), ["+ Add automation", "Show all · 1 hidden"]);
    rig.click(rig.auto_add(0).show_all.unwrap().center(), NONE);
    assert_eq!(rig.auto_rows().len(), 2);
    // The list of the add row has the hidden rows first: one comes back alone.
    rig.click(rig.auto_row(gain).hide.center(), NONE);
    rig.click(rig.auto_add(0).add.center(), NONE);
    assert_eq!(rig.menu_ids()[1..3], ["automation.show", "automation.show"], "{:?}", rig.menu_ids());
    rig.choose("Gain");
    assert_eq!(rig.auto_rows().len(), 2);
    // Hiding the last row hides the track's rows, and none is left hidden.
    rig.click(rig.auto_row(gain).hide.center(), NONE);
    rig.click(rig.auto_row(pan).hide.center(), NONE);
    assert!(rig.auto_rows().is_empty() && rig.app.layout().automation_adds.is_empty());
    rig.click(rig.head(0).auto_rows.unwrap().center(), NONE);
    assert_eq!(rig.auto_rows().len(), 2);
}

#[test]
fn a_row_is_added_from_the_add_row_s_list_and_deleted_from_its_name_s() {
    let mut rig = Rig::with_tracks("rows-add", &["a"]);
    rig.click(rig.head(0).auto_rows.unwrap().center(), NONE);
    rig.click(rig.auto_add(0).add.center(), NONE);
    rig.choose("Pan");
    let lanes = rig.tracks()[0].automation.lanes.clone();
    assert_eq!(lanes.iter().map(|l| l.target.clone()).collect::<Vec<_>>(), [moody_model::AutoTarget::Pan]);
    let pan = lanes[0].id;
    // An empty row moves to another parameter in its place.
    rig.click(rig.auto_row(pan).name.left_center() + vec2(6.0, 0.0), NONE);
    assert!(rig.menu_ids().contains(&"automation.set_target"), "{:?}", rig.menu_ids());
    rig.choose("Gain");
    assert_eq!(rig.auto_lane(pan).target, moody_model::AutoTarget::Gain);
    assert_eq!(rig.texts_in(rig.auto_row(pan).head)[0], "Gain");
    rig.key(Key::Z, CMD);
    assert_eq!(rig.auto_lane(pan).target, moody_model::AutoTarget::Pan);
    // One with points says why it stays, and is offered its deletion alone.
    add_point(&mut rig, pan, 1.0, 0.5);
    rig.click(rig.auto_row(pan).name.left_center() + vec2(6.0, 0.0), NONE);
    assert_eq!(rig.menu_ids().iter().filter(|id| !id.is_empty()).collect::<Vec<_>>(), [&"automation.remove"]);
    rig.choose("Delete this row and its points");
    assert!(rig.tracks()[0].automation.lanes.is_empty());
    rig.key(Key::Z, CMD);
    assert_eq!(rig.auto_lane(pan).points.len(), 1);
}

#[test]
fn an_automation_row_is_48_points_and_its_lower_edge_sets_it_from_24_up() {
    let mut rig = Rig::with_tracks("rows-height", &["a"]);
    let gain = rig.automate(0, "gain");
    let pan = rig.automate(0, "pan");
    assert_eq!(high(rig.auto_row(gain).head), 48.0);
    assert_eq!(high(rig.auto_add(0).head), 24.0);
    rig.move_to(rig.sub_edge(rig.auto_row(gain).head), NONE);
    assert_eq!(rig.pointer_shape(), egui::CursorIcon::ResizeVertical);
    rig.drag_sub_edge(rig.auto_row(gain).head, 32.0);
    assert_eq!(high(rig.auto_row(gain).head), 80.0);
    assert_eq!(high(rig.auto_row(pan).head), 48.0, "each has its own");
    assert_eq!(rig.auto_row(pan).head.top(), rig.auto_row(gain).head.bottom() + 1.0);
    // Never under 24, where the value's text has no room; it shows from 40.
    rig.drag_sub_edge(rig.auto_row(gain).head, -200.0);
    assert_eq!(high(rig.auto_row(gain).head), 24.0);
    assert_eq!(rig.texts_in(rig.auto_row(gain).head), ["Gain", "W"]);
    rig.drag_sub_edge(rig.auto_row(gain).head, 17.0);
    assert_eq!(high(rig.auto_row(gain).head), 41.0);
    assert_eq!(rig.texts_in(rig.auto_row(gain).head), ["Gain", "W", "0.0 dB"]);
    // Escape puts back what the drag began with; a double click the 48 of a row.
    rig.wait(1.0);
    let from = rig.sub_edge(rig.auto_row(gain).head);
    rig.press(from, NONE);
    rig.move_to(from + vec2(0.0, 40.0), NONE);
    assert_eq!(high(rig.auto_row(gain).head), 81.0);
    rig.key(Key::Escape, NONE);
    rig.release(from + vec2(0.0, 40.0), NONE);
    assert_eq!(high(rig.auto_row(gain).head), 41.0);
    rig.wait(1.0);
    rig.double_click(rig.sub_edge(rig.auto_row(gain).head));
    assert_eq!(high(rig.auto_row(gain).head), 48.0);
}

#[test]
fn a_take_row_is_six_tenths_of_its_track_and_its_lower_edge_sets_it_from_18_up() {
    let mut rig = Rig::new("rows-take-height");
    rig.record(0, 1.0, 3.0);
    let rows = rig.take_rows();
    assert_eq!(rows.len(), 2);
    let track_h = rig.app.layout().rows[0].1;
    assert_eq!(high(rows[0].head), (track_h * 0.6).round());
    assert_eq!(rig.texts_in(rows[0].head), ["Take 1", "S"]);
    // S is under its track's.
    assert_eq!(rows[0].solo.center().x, rig.head(0).buttons[1].center().x);
    rig.drag_sub_edge(rows[0].head, 12.0);
    let now = rig.take_rows();
    assert_eq!(high(now[0].head), high(rows[0].head) + 12.0);
    assert_eq!(high(now[1].head), high(rows[1].head), "each has its own");
    assert_eq!(now[1].head.top(), now[0].head.bottom() + 1.0);
    rig.drag_sub_edge(now[0].head, -300.0);
    assert_eq!(high(rig.take_rows()[0].head), 18.0);
    // The row still does what a take row does: its S hears it alone.
    rig.click(rig.take_rows()[1].solo.center(), NONE);
    assert_eq!(rig.app.session().view().audition, Some(rig.take_rows()[1].lane));
    rig.wait(1.0);
    rig.double_click(rig.sub_edge(rig.take_rows()[0].head));
    assert_eq!(high(rig.take_rows()[0].head), high(rows[0].head));
}

#[test]
fn the_heights_of_automation_rows_and_take_rows_come_back_when_the_project_is_reopened() {
    let mut rig = Rig::new("rows-heights-reopen");
    rig.record(0, 1.0, 3.0);
    let gain = rig.automate(0, "gain");
    rig.drag_sub_edge(rig.auto_row(gain).head, 32.0);
    rig.drag_sub_edge(rig.take_rows()[1].head, 31.0);
    let (auto, take) = (high(rig.auto_row(gain).head), high(rig.take_rows()[1].head));
    assert_eq!(auto, 80.0);
    rig.app.write();
    rig.wait(0.5);
    rig.wait(1.5);
    let store = rig.app.store().unwrap().clone();
    // The rig's recording has no file to open again: the take's height is read in the
    // view's file, the automation row's in the window that opens it.
    let file = std::fs::read_to_string(store.view_file()).unwrap();
    let lane = rig.take_rows()[1].lane;
    assert!(file.contains(&format!("\"{lane}\":{take:?}")), "{file}");
    assert!(file.contains(&format!("\"{gain}\":{auto:?}")), "{file}");
}

#[test]
fn the_height_of_an_automation_row_comes_back_when_the_project_is_reopened() {
    let mut rig = Rig::with_tracks("rows-auto-height-reopen", &["a"]);
    let gain = rig.automate(0, "gain");
    rig.drag_sub_edge(rig.auto_row(gain).head, 32.0);
    rig.app.write();
    rig.wait(0.5);
    rig.wait(1.5);
    let store = rig.app.store().unwrap().clone();
    let mut reopened = Rig::open("rows-auto-height-reopened", vec![store.dir().to_path_buf()]);
    // Which tracks show their rows is not kept: the icon shows them again.
    reopened.click(reopened.head(0).auto_rows.unwrap().center(), NONE);
    assert_eq!(high(reopened.auto_row(gain).head), 80.0);
}

#[test]
fn a_long_name_wraps_to_the_lines_the_row_has_and_ends_in_an_ellipsis_at_the_character() {
    let mut rig = Rig::with_tracks("rows-name", &["a"]);
    let gain = rig.automate(0, "gain");
    let name = "Helix Native · Amp 2 · Presence of the second cabinet's far microphone";
    rig.app.session_mut().run("automation.rename", serde_json::json!({ "lane": gain.to_string(), "name": name })).unwrap();
    rig.frame(vec![], NONE);
    let lines = |rig: &Rig| -> Vec<String> {
        let row = rig.auto_row(gain);
        rig.texts_in(row.name).into_iter().filter(|t| t != "W").collect()
    };
    // 48 points: two lines, the last cut with "…".
    let two = lines(&rig);
    assert_eq!(two.len(), 2, "{two:?}");
    assert!(two[1].ends_with('…') && !two[0].ends_with('…'), "{two:?}");
    let said: String = two.concat();
    assert!(name.replace(' ', "").starts_with(said.trim_end_matches('…').replace(' ', "").as_str()), "{two:?}");
    rig.drag_sub_edge(rig.auto_row(gain).head, -24.0);
    let one = lines(&rig);
    assert!(one.len() == 1 && one[0].ends_with('…'), "{one:?}");
    rig.drag_sub_edge(rig.auto_row(gain).head, 96.0);
    let all = lines(&rig);
    assert!(all.len() >= 3 && all.iter().all(|l| !l.ends_with('…')), "{all:?}");
    assert_eq!(all.concat().replace(' ', ""), name.replace(' ', ""));
}

#[test]
fn a_frozen_track_s_chain_rows_are_baked_and_its_volume_row_stays_live() {
    let mut rig = Rig::with_tracks("rows-frozen", &["a"]);
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "utility" }));
    let fx = rig.tracks()[0].props.fx[0].id;
    let width = rig.automate(0, &format!("fx:{fx}:width"));
    let gain = rig.automate(0, "gain");
    freeze(&mut rig, 0);
    let (baked, live) = (rig.auto_row(width), rig.auto_row(gain));
    assert!(baked.frozen && !live.frozen);
    assert!(!rig.texts_in(baked.head).contains(&"W".to_string()), "a snowflake in W's place");
    assert!(rig.texts_in(live.head).contains(&"W".to_string()));
    // Its dot and its name do nothing.
    rig.click(baked.dot.center(), NONE);
    assert!(!rig.auto_lane(width).bypass);
    rig.click(baked.name.left_center() + vec2(6.0, 0.0), NONE);
    assert!(rig.app.context_menu().is_none());
    let tip = rig.tip_at(baked.name.left_center() + vec2(6.0, 0.0));
    assert!(tip.iter().any(|t| t.to_lowercase().contains("frozen: this row is baked into the render")), "{tip:?}");
    // The volume's row is as on any track.
    rig.click(live.dot.center(), NONE);
    assert!(rig.auto_lane(gain).bypass);
}

#[test]
fn w_says_the_track_writes_and_a_click_switches_the_track_between_read_and_touch() {
    let mut rig = Rig::with_tracks("rows-write", &["a"]);
    let gain = rig.automate(0, "gain");
    let pan = rig.automate(0, "pan");
    rig.click(rig.auto_row(gain).write.center(), NONE);
    assert_eq!(rig.tracks()[0].automation.mode, moody_model::AutoMode::Touch);
    assert_eq!(rig.texts_in(rig.head(0).automation.unwrap()), ["touch"]);
    // The mode is the track's: the other row's W switches it back.
    rig.click(rig.auto_row(pan).write.center(), NONE);
    assert_eq!(rig.tracks()[0].automation.mode, moody_model::AutoMode::Read);
}

#[test]
fn dragging_the_value_s_bar_sets_what_the_row_moves() {
    let mut rig = Rig::with_tracks("rows-bar", &["a"]);
    let pan = rig.automate(0, "pan");
    let bar = rig.auto_row(pan).bar;
    rig.move_to(bar.center(), NONE);
    assert_eq!(rig.pointer_shape(), egui::CursorIcon::ResizeHorizontal);
    // A row with no points follows its control: the drag sets the track's pan.
    rig.drag(bar.center(), bar.center() + vec2(bar.width() * 0.25, 0.0), NONE);
    let to = rig.tracks()[0].props.pan;
    assert!((to - 0.5).abs() < 0.05, "{to}");
    assert!(rig.auto_lane(pan).points.is_empty());
    rig.key(Key::Z, CMD);
    assert_eq!(rig.tracks()[0].props.pan, 0.0);
    // A click alone is no edit.
    let undo = rig.undo_title();
    rig.click(bar.center(), NONE);
    assert_eq!(rig.undo_title(), undo);
}
