//! Where the M4 features meet in the window: automation of hidden tracks, the header with
//! takes and a mode, ripple with hidden tracks, keys that text fields keep, and the status
//! line when several features have something to say.

use super::*;

const CTRL: Modifiers = Modifiers { alt: false, ctrl: true, shift: false, mac_cmd: false, command: false };

#[test]
fn points_picked_on_a_track_that_is_then_hidden_are_not_deleted_unseen() {
    let mut rig = Rig::new("seam-hidden-points");
    let gain = rig.automate(0, "gain");
    for (t, v) in [(1.0, 0.0), (2.0, -6.0)] {
        let args = serde_json::json!({ "lane": gain.to_string(), "seconds": t, "value": v });
        rig.app.session_mut().run("automation.add_point", args).unwrap();
    }
    rig.frame(vec![], NONE);
    rig.click(rig.on_auto(gain, 1.0, moody_ui::fader_pos(0.0)), NONE);
    rig.on_track(0, "track.hide", serde_json::json!({}));
    rig.frame(vec![], NONE);
    assert!(rig.auto_rows().iter().all(|r| r.lane != gain), "a hidden track's lanes have no rows");
    rig.key(Key::Delete, NONE);
    assert_eq!(rig.auto_points(gain).len(), 2, "nothing deleted out of sight");
    // Shown again, the points are as they were, and no longer picked.
    rig.key(Key::Num0, CTRL);
    rig.key(Key::Delete, NONE);
    assert_eq!(rig.auto_points(gain).len(), 2);
}

#[test]
fn a_capture_during_a_latch_pass_disturbs_neither() {
    let test = "seam-capture-latch";
    let paths = vec![flat(&format!("{test}.wav"), 0.5)];
    let mut rig = Rig::open_on(test, paths, None, Some("capture_minutes = 0.5\n"), Some(moody_engine::Drive::Stepped));
    rig.arm(0, 1);
    let gain = rig.automate(0, "gain");
    rig.on_track(0, "automation.set_mode", serde_json::json!({ "mode": "latch" }));
    rig.open_mixer();
    rig.key(Key::Space, NONE);
    rig.wait(0.25);
    let strip = rig.strip(0);
    rig.drag(rig.fader_cap(&strip, 0.0), rig.fader_cap(&strip, -12.0), NONE);
    let let_go = rig.app.session().view().cursor;
    rig.wait(0.5);
    rig.key(Key::R, SHIFT);
    assert!(rig.app.message().starts_with("captured"), "{}", rig.app.message());
    // The pass goes on holding its value, and is heard, after the capture changed the project.
    for _ in 0..6 {
        rig.wait(0.05);
    }
    assert_eq!(rig.app.held_automation().len(), 1, "still writing");
    let heard = rig.listen(0.1);
    let level = heard[heard.len() - 2];
    assert!((level - 0.5 * moody_dsp::db_to_gain(-12.0)).abs() < 0.01, "{level}");
    rig.key(Key::Space, NONE);
    rig.wait(0.1);
    assert_eq!(rig.undo_title(), Some("Write automation".into()));
    let lane = rig.auto_lane(gain);
    assert!((lane.value_at(let_go + 0.7).unwrap() + 12.0).abs() < 0.5, "held over the capture: {:?}", lane.points);
    let taken = rig.tracks()[0].items().count();
    assert!(taken >= 2, "the capture is there: {taken} items");
    rig.key(Key::Z, CMD);
    assert!(rig.auto_lane(gain).points.is_empty(), "the pass was one step");
    assert_eq!(rig.tracks()[0].items().count(), taken, "and the capture another");
    rig.key(Key::Z, CMD);
    assert_eq!(rig.tracks()[0].items().count(), 1);
}

#[test]
fn an_armed_hidden_track_captures_over_its_reversed_item_and_the_foot_says_it_is_armed() {
    let test = "seam-capture-hidden";
    let paths = vec![flat(&format!("{test}-a.wav"), 0.5), flat(&format!("{test}-b.wav"), 0.5)];
    let mut rig = Rig::open_on(test, paths, None, Some("capture_minutes = 0.5\n"), Some(moody_engine::Drive::Stepped));
    rig.arm(1, 1);
    rig.app.session_mut().view_mut().selection.items = [rig.items(1)[0].id].into();
    rig.app.session_mut().run("item.toggle_reverse", serde_json::json!({})).unwrap();
    rig.on_track(1, "track.hide", serde_json::json!({}));
    rig.frame(vec![], NONE);
    let foot = rig.app.layout().foot.expect("the foot is shown");
    assert!(rig.texts_in(foot).iter().any(|t| t.contains("1 armed")), "{:?}", rig.texts_in(foot));
    rig.app.session_mut().view_mut().cursor = 1.0;
    rig.key(Key::Space, NONE);
    rig.wait(1.5);
    rig.key(Key::Space, NONE);
    rig.key(Key::R, SHIFT);
    assert!(rig.app.message().starts_with("captured 1 take"), "{}", rig.app.message());
    let track = rig.tracks()[1];
    assert!(track.lanes.len() >= 2, "over the reversed item it lands on a lane of its own: {} lanes", track.lanes.len());
    let items: Vec<_> = track.items().collect();
    let pieces = track.lanes[0].items.len();
    assert_eq!(
        items.iter().filter(|i| i.reversed).count(),
        pieces,
        "the item's pieces stay reversed, the take is not: {items:?}"
    );
    assert_eq!(items.len(), pieces + 1);
    assert!(
        rig.tracks()[0].items().all(|i| !i.reversed) && rig.tracks()[0].lanes.len() == 1,
        "the shown track, not armed, has nothing"
    );
}

/// A range over 0.5–1.5 s, copied, so that every range operation has something to do.
fn with_copied_range(rig: &mut Rig) {
    rig.app.session_mut().run("range.set", serde_json::json!({ "start": 0.5, "end": 1.5 })).unwrap();
    rig.app.session_mut().run("range.copy", serde_json::json!({})).unwrap();
    rig.frame(vec![], NONE);
}

/// ⌘X, ⌘C and ⌘V, as keys and as the clipboard events the real window turns them into,
/// go to the field being typed in: the project, the range and what was copied stay.
#[track_caller]
fn clipboard_keys_stay_in_the_field(rig: &mut Rig, field: &str) {
    let session = rig.app.session();
    let before = (session.project().clone(), session.view().range, session.clipboard().cloned());
    for key in [Key::X, Key::C, Key::V] {
        rig.key(key, CMD);
    }
    rig.frame(vec![Event::Cut, Event::Copy, Event::Paste("x".into())], CMD);
    rig.key(Key::Escape, NONE);
    let session = rig.app.session();
    let after = (session.project().clone(), session.view().range, session.clipboard().cloned());
    assert!(after == before, "{field}: a range operation ran ({:?})", rig.app.message());
}

#[test]
fn clipboard_keys_go_to_the_field_being_typed_in_not_to_the_range() {
    let mut rig = Rig::with_section("seam-fields");
    with_copied_range(&mut rig);
    // A track's name.
    rig.click(rig.name_of(0), NONE);
    rig.click(rig.name_of(0), NONE);
    assert!(rig.app.renaming().is_some());
    clipboard_keys_stay_in_the_field(&mut rig, "a track's name");
    // A section's name.
    rig.name_click(rig.in_sections(10.0));
    assert!(rig.app.lane_text().is_some());
    clipboard_keys_stay_in_the_field(&mut rig, "a section's name");
    // The palette, and Tab there, which elsewhere steps to the next transient.
    rig.key(Key::K, CMD);
    rig.text("add track");
    let cursor = rig.app.session().view().cursor;
    rig.key(Key::Tab, NONE);
    assert_eq!(rig.app.session().view().cursor, cursor);
    clipboard_keys_stay_in_the_field(&mut rig, "the palette");
    // Escape went back from the arguments to the list; once more closes it.
    rig.key(Key::Escape, NONE);
    assert!(rig.app.palette().is_none());
    // A level typed under a fader.
    rig.open_mixer();
    rig.click(rig.strip(0).level.center(), NONE);
    assert!(rig.app.level_typed().is_some());
    clipboard_keys_stay_in_the_field(&mut rig, "a fader's level");
    rig.key(Key::Num1, CMD);
    // The Render panel's name pattern.
    rig.key(Key::Num3, CMD);
    let pattern = rig.app.render_layout().expect("the Render panel is shown").field(moody_ui::Field::Pattern).unwrap();
    rig.click(pattern.center(), NONE);
    clipboard_keys_stay_in_the_field(&mut rig, "the render pattern");
}

#[test]
fn the_clipboard_events_of_the_real_window_run_cut_copy_and_paste_time() {
    let mut rig = Rig::new("seam-clipboard-events");
    rig.app.session_mut().run("range.set", serde_json::json!({ "start": 0.5, "end": 1.5 })).unwrap();
    rig.frame(vec![Event::Copy], CMD);
    assert_eq!(rig.app.session().clipboard().map(|c| c.len), Some(1.0));
    rig.frame(vec![Event::Cut], CMD);
    assert_eq!(rig.undo_title(), Some("Cut time".into()));
    rig.app.session_mut().view_mut().cursor = 3.0;
    rig.frame(vec![Event::Paste("whatever the system clipboard holds".into())], CMD);
    assert_eq!(rig.undo_title(), Some("Paste time".into()));
}

#[test]
fn copy_and_paste_time_with_nothing_to_work_on_say_why() {
    let mut rig = Rig::new("seam-no-range");
    rig.click(rig.at(1.0, 0, 0.5), NONE);
    assert_eq!(rig.selected(), 1);
    assert!(rig.app.session().view().range.is_none());
    rig.key(Key::C, CMD);
    assert_eq!(
        rig.app.message(),
        "Copy time works on a time range across all tracks: draw one in the lower half of the ruler, or ⇧⌥-drag in the lanes"
    );
    rig.key(Key::X, CMD);
    assert!(rig.app.message().starts_with("Cut time works on a time range"), "{}", rig.app.message());
    rig.key(Key::V, CMD);
    assert!(rig.app.message().starts_with("Paste time: no time has been copied"), "{}", rig.app.message());
    assert_eq!(rig.items(0).len(), 1, "nothing changed");
    assert_eq!(rig.undo_title(), Some("Import audio".into()));
}

#[test]
fn with_sets_every_line_is_still_in_one_menu_and_the_sets_are_a_group_of_their_own() {
    let mut rig = Rig::with_tracks("seam-menus", &["a", "b", "c"]);
    let ids = rig.track_ids();
    for (n, name) in [(0, "Rhythm"), (2, "Vocals")] {
        rig.app.session_mut().view_mut().selection.tracks = [ids[n]].into();
        rig.app.session_mut().run("set.save", serde_json::json!({ "name": name })).unwrap();
    }
    rig.frame(vec![], NONE);
    let menus = rig.app.menus();
    assert!(menus.iter().all(|menu| menu.title != "More"), "{:?}", menus.last());
    let mut ids: Vec<&str> = menus
        .iter()
        .flat_map(|m| m.lines())
        .filter_map(|i| match i {
            moody_ui::MenuItem::Action { id, .. } => Some(*id),
            _ => None,
        })
        .collect();
    let all = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), all, "an id is in two menus");
    let view = menus.iter().find(|m| m.title == "View").unwrap();
    let first = view
        .lines()
        .into_iter()
        .position(|i| matches!(i, moody_ui::MenuItem::Action { title, .. } if title.starts_with("Show set")))
        .unwrap();
    assert_eq!(*view.lines()[first - 1], moody_ui::MenuItem::Separator, "the sets are a group of their own");
    for menu in &menus {
        assert!(menu.items.first() != Some(&moody_ui::MenuItem::Separator), "{}", menu.title);
        assert!(menu.items.last() != Some(&moody_ui::MenuItem::Separator), "{}", menu.title);
        assert!(!menu.items.windows(2).any(|w| w[0] == w[1] && w[0] == moody_ui::MenuItem::Separator), "{}", menu.title);
    }
}

#[test]
fn a_full_status_line_keeps_the_message_and_the_problems_inside_the_window() {
    let test = "seam-status";
    let paths = vec![flat(&format!("{test}-a.wav"), 0.5), flat(&format!("{test}-b.wav"), 0.5)];
    let keymap = "[[bind]]\nkey = \"y\"\naction = \"no.such\"\n";
    let mut rig = Rig::open_on(test, paths, Some(keymap), Some("capture_minutes = 0.5\n"), Some(moody_engine::Drive::Stepped));
    rig.arm(1, 1);
    rig.on_track(1, "track.hide", serde_json::json!({}));
    rig.wait(2.0);
    // Not whole bars, over a hidden track: the range note says both.
    rig.app.session_mut().run("range.set", serde_json::json!({ "start": 0.5, "end": 1.25 })).unwrap();
    rig.key(Key::Backspace, SHIFT);
    let line: Vec<(egui::Rect, String)> = rig.texts().into_iter().filter(|(r, _)| r.top() > 860.0).collect();
    let find = |part: &str| line.iter().find(|(_, t)| t.contains(part)).unwrap_or_else(|| panic!("{part}: {line:?}")).0;
    for part in ["1 hidden track changed too", "keymap.toml"] {
        assert!(find(part).right() <= 1440.0, "{part} goes past the window: {line:?}");
    }
    assert!(find("1 hidden track").left() < find("keymap.toml").left(), "what was just done comes first");
}

/// Kick, Snare and OH, each with an item from 0 to 4 s, grouped with `⌘G` on their headers.
fn grouped_kit(test: &str) -> Rig {
    let mut rig = Rig::with_tracks(test, &["kick", "snare", "oh"]);
    rig.click(rig.header(0, 0.5), NONE);
    rig.click(rig.header(2, 0.5), SHIFT);
    rig.key(Key::G, CMD);
    assert_eq!(rig.app.session().project().props.groups.len(), 1);
    rig
}

#[test]
fn dragging_an_item_of_a_group_with_a_hidden_track_moves_that_too_and_says_so() {
    let mut rig = grouped_kit("seam-group-hidden");
    rig.on_track(1, "track.hide", serde_json::json!({}));
    rig.frame(vec![], NONE);
    let pps = rig.app.layout().pps as f32;
    let from = rig.at(2.0, 0, 0.6);
    rig.drag(from, from + vec2(pps, 0.0), NONE);
    let starts: Vec<f64> = rig.tracks().iter().map(|t| t.lanes[0].items[0].start).collect();
    assert_eq!(starts, [1.0, 1.0, 1.0], "the hidden track moved with them");
    assert!(rig.shows("1 hidden track changed too"), "{}", rig.app.message());
}

#[test]
fn render_in_place_on_a_track_of_a_working_edit_group_is_refused_in_words() {
    let mut rig = grouped_kit("seam-group-inplace");
    rig.click(rig.at(1.0, 0, 0.5), NONE);
    rig.app.run_menu("item.render_in_place");
    assert!(!rig.app.rendering_in_place());
    let said = format!(
        "is in the edit group “Group 1”, whose takes would come apart: suspend edit groups ({}) to render it in place alone",
        keys("⇧⌘G")
    );
    assert!(rig.app.message().contains(&said), "{}", rig.app.message());
    rig.frame(vec![], NONE);
    let name = rig.tracks()[0].props.name.clone();
    assert!(rig.shows(&format!("“{name}” {said}")), "{:?}", rig.texts());
    assert_eq!(rig.tracks()[0].lanes.len(), 1);
}

#[test]
fn the_edit_group_keys_stay_in_a_track_name_being_typed() {
    let mut rig = grouped_kit("seam-group-keys");
    let groups = rig.app.session().project().props.groups.clone();
    rig.click(rig.name_of(0), NONE);
    rig.click(rig.name_of(0), NONE);
    assert!(rig.app.renaming().is_some());
    rig.key(Key::G, CMD);
    rig.key(Key::G, CMD | SHIFT);
    assert_eq!(rig.app.session().project().props.groups, groups, "⌘G ungrouped nothing");
    assert!(!rig.app.session().view().groups_suspended, "⇧⌘G suspended nothing");
    rig.key(Key::Escape, NONE);
}
