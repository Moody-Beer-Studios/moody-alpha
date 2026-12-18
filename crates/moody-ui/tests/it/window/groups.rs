//! Edit groups (D-7): what a gesture on one track of a group does to the others.

use super::*;

/// Kick, Snare and OH, each with an item from 0 to 4 s, grouped with `⌘G` on their
/// headers.
fn kit(test: &str) -> Rig {
    let mut rig = Rig::with_tracks(test, &["kick", "snare", "oh"]);
    rig.click(rig.header(0, 0.5), NONE);
    rig.click(rig.header(2, 0.5), SHIFT);
    rig.key(Key::G, CMD);
    rig
}

fn starts(rig: &Rig) -> Vec<f64> {
    (0..3).map(|row| rig.items(row)[0].start).collect()
}

fn group_ids(rig: &Rig) -> Vec<TrackId> {
    rig.app.session().project().props.groups.iter().flat_map(|g| g.tracks.clone()).collect()
}

#[test]
fn command_g_groups_the_selected_tracks_and_a_click_on_one_item_selects_those_beside_it() {
    let mut rig = kit("groups-click");
    assert_eq!(group_ids(&rig), rig.track_ids());
    assert_eq!(rig.app.session().undo_title(), Some("Group or ungroup tracks for editing"));
    rig.click(rig.at(2.0, 1, 0.6), NONE);
    assert_eq!(rig.selected_items().len(), 1, "the item clicked");
    assert_eq!(rig.app.session().group_selection().items.len(), 3, "and the two beside it, shown selected");
    // Again on the same tracks: they are no longer a group.
    rig.click(rig.header(0, 0.5), NONE);
    rig.click(rig.header(2, 0.5), SHIFT);
    rig.key(Key::G, CMD);
    assert!(group_ids(&rig).is_empty());
}

#[test]
fn dragging_one_item_of_a_group_moves_all_of_them_as_one_step() {
    let mut rig = kit("groups-drag");
    let pps = rig.app.layout().pps as f32;
    let from = rig.at(2.0, 1, 0.6);
    rig.drag(from, from + vec2(pps, 0.0), NONE);
    assert_eq!(starts(&rig), [1.0, 1.0, 1.0]);
    assert_eq!(rig.app.session().undo_title(), Some("Move items"));
    rig.key(Key::Z, CMD);
    assert_eq!(starts(&rig), [0.0, 0.0, 0.0]);
    // Dragged down a row, it stays on its tracks and moves in time only.
    let from = rig.at(2.0, 0, 0.6);
    rig.drag(from, rig.at(2.5, 1, 0.6), CMD);
    assert_eq!(starts(&rig), [0.5, 0.5, 0.5]);
    let said = format!(
        "an edit group moves in time only, on its own tracks: suspend edit groups ({}) to edit one track alone",
        keys("⇧⌘G")
    );
    assert!(rig.shows(&said), "{:?}", rig.texts());
}

#[test]
fn the_messages_name_the_key_suspending_groups_is_bound_to_in_the_keymap() {
    let test = "groups-rebound";
    let mut rig = kit(test);
    rig.write_config(test, "keymap.toml", "[[bind]]\nkey = \"alt+shift+e\"\naction = \"group.toggle_suspended\"\n");
    let from = rig.at(2.0, 0, 0.6);
    rig.drag(from, rig.at(2.5, 1, 0.6), CMD);
    let key = keys("⌥⇧E");
    let said =
        format!("an edit group moves in time only, on its own tracks: suspend edit groups ({key}) to edit one track alone");
    assert!(rig.shows(&said), "{:?}", rig.texts());
    rig.key(Key::E, Modifiers { alt: true, shift: true, ..NONE });
    assert!(rig.app.session().view().groups_suspended);
    assert!(rig.shows(&format!("edit groups suspended ({key})")), "{:?}", rig.texts());
}

#[test]
fn trimming_and_fading_one_item_of_a_group_does_the_same_to_all() {
    let mut rig = kit("groups-trim");
    let pps = rig.app.layout().pps as f32;
    let edge = rig.at(4.0, 2, 0.6) - vec2(3.0, 0.0);
    rig.drag(edge, edge - vec2(pps, 0.0), CMD);
    for row in 0..3 {
        assert!((rig.items(row)[0].len - 3.0).abs() < 1e-9);
    }
    let corner = rig.at(0.0, 0, 0.0) + vec2(5.0, 6.0);
    rig.drag(corner, corner + vec2(pps * 0.25, 0.0), CMD);
    for row in 0..3 {
        assert!((rig.items(row)[0].fade_in.len - 0.25).abs() < 1e-6);
    }
}

#[test]
fn an_option_click_on_one_track_of_a_group_cuts_all_of_them_at_the_same_place() {
    let mut rig = kit("groups-split");
    rig.click(rig.at(1.5, 2, 0.6), ALT);
    for row in 0..3 {
        let pieces: Vec<(f64, f64)> = rig.items(row).iter().map(|i| (i.start, i.len)).collect();
        assert_eq!(pieces, [(0.0, 1.5), (1.5, 2.5)]);
    }
    assert_eq!(rig.app.session().undo_title(), Some("Split items at time"));
}

#[test]
fn a_swipe_on_one_tracks_take_comps_every_track_of_the_group() {
    let mut rig = kit("groups-swipe");
    // Recorded over again from 1 to 3 s on all three at once.
    let takes = rig.track_ids().into_iter().map(|track| moody_core::Recorded {
        track,
        source: moody_model::Source {
            id: moody_model::SourceId::new(),
            path: format!("take-{track}.wav"),
            hash: track.to_string(),
            rate: 48_000,
            channels: 1,
            frames: 48_000 * 10,
        },
        file_start: 0.0,
        from: 1.0,
        until: 3.0,
    });
    moody_core::add_recordings(rig.app.session_mut(), takes.collect()).unwrap();
    rig.frame(vec![], NONE);
    // Back to the first take in the middle of the recording, on Kick's first lane row.
    rig.swipe(rig.on_lane(1.6, 0, 0.5), rig.on_lane(2.4, 0, 0.5));
    for row in 0..3 {
        assert_eq!(rig.heard(row), [(0.0, 1.0, 0), (1.0, 1.5, 1), (1.5, 2.5, 0), (2.5, 3.0, 1), (3.0, 4.0, 0)], "row {row}");
    }
    assert_eq!(rig.app.session().undo_title(), Some("Play lane over a stretch"));
}

#[test]
fn suspended_a_group_lets_one_item_be_dragged_alone_and_says_so() {
    let mut rig = kit("groups-suspended");
    rig.key(Key::G, Modifiers { shift: true, ..CMD });
    assert!(rig.app.session().view().groups_suspended);
    assert!(rig.shows(&format!("edit groups suspended ({})", keys("⇧⌘G"))));
    let pps = rig.app.layout().pps as f32;
    let from = rig.at(2.0, 1, 0.6);
    rig.drag(from, from + vec2(pps, 0.0), NONE);
    assert_eq!(starts(&rig), [0.0, 1.0, 0.0]);
    rig.key(Key::G, Modifiers { shift: true, ..CMD });
    assert!(!rig.shows(&format!("edit groups suspended ({})", keys("⇧⌘G"))));
    // Back at work, a move of Kick is refused: Snare no longer lines up with it.
    let from = rig.at(2.0, 0, 0.6);
    rig.drag(from, from + vec2(pps, 0.0), NONE);
    assert_eq!(starts(&rig), [0.0, 1.0, 0.0]);
    assert!(rig.texts().iter().any(|(_, t)| {
        t.starts_with("“groups-suspended-snare” has an item here that does not line up with the one on “groups-suspended-kick”")
    }));
}

/// Guitar, a folder of Dry and Fx (the input beside what the pedal makes of it), and
/// Other outside it; each with an item from 0 to 4 s. Rows: Guitar, Dry, Fx, Other.
fn helix(test: &str) -> Rig {
    let mut rig = Rig::with_tracks(test, &["guitar", "dry", "fx", "other"]);
    let ids = rig.track_ids();
    rig.drag(rig.header(1, 0.5), rig.header(0, 0.5), NONE);
    rig.drag(rig.header(2, 0.5), rig.header(0, 0.5), NONE);
    assert_eq!((rig.parent_of(ids[1]), rig.parent_of(ids[2])), (Parent::Track(ids[0]), Parent::Track(ids[0])));
    rig
}

/// `helix` with the folder's switch pressed: Dry and Fx are edited as one.
fn helix_as_one(test: &str) -> Rig {
    let mut rig = helix(test);
    rig.click(rig.head(0).as_one.unwrap().center(), NONE);
    assert!(rig.tracks()[0].props.edit_as_one);
    rig
}

fn grouped(rig: &Rig) -> Vec<Vec<TrackId>> {
    rig.app.session().project().edit_groups().into_iter().map(|g| g.tracks).collect()
}

fn armed(rig: &Rig) -> Vec<bool> {
    rig.tracks().iter().map(|t| t.props.armed).collect()
}

#[test]
fn the_switch_on_a_folders_header_has_its_tracks_edited_as_one_in_one_undo_step() {
    let mut rig = helix("as-one-switch");
    let ids = rig.track_ids();
    let heads: Vec<bool> = (0..4).map(|row| rig.head(row).as_one.is_some()).collect();
    assert_eq!(heads, [true, false, false, false], "only the folder has the switch");
    let head = rig.head(0);
    let switch = head.as_one.unwrap();
    // Among the buttons under the name, after the automation's.
    assert!(switch.top() >= head.name.bottom() && head.auto_rows.unwrap().right() < switch.left(), "{head:?}");
    assert!(rig.texts_in(head.name).contains(&"as-one-switch-guitar".to_string()), "the name is whole beside it");
    rig.click(switch.center(), NONE);
    assert!(rig.tracks()[0].props.edit_as_one);
    assert_eq!(grouped(&rig), [[ids[1], ids[2]]]);
    assert!(group_ids(&rig).is_empty(), "no group is made by hand");
    assert_eq!(rig.undo_title().as_deref(), Some("Edit a folder's tracks as one or each alone"));
    rig.key(Key::Z, CMD);
    assert!(!rig.tracks()[0].props.edit_as_one && grouped(&rig).is_empty());
    // From the palette and from the header's menu, on the folder; not on a track with nothing inside.
    rig.palette("Edit a folder's tracks as one or each alone", &[]);
    assert!(rig.tracks()[0].props.edit_as_one);
    rig.right_click(rig.name_of(0), NONE);
    rig.choose("Edit a folder's tracks as one or each alone");
    assert!(!rig.tracks()[0].props.edit_as_one);
    rig.click(rig.header(3, 0.5), NONE);
    assert!(!rig.app.session().enabled("track.toggle_edit_as_one"));
}

#[test]
fn splitting_one_track_of_a_folder_edited_as_one_splits_the_other_too() {
    let mut rig = helix_as_one("as-one-split");
    rig.click(rig.at(1.0, 1, 0.6), NONE);
    assert_eq!(rig.app.session().group_selection().items.len(), 2, "Fx's item is shown selected beside Dry's");
    rig.playhead_to(2.0);
    rig.key(Key::S, NONE);
    let pieces: Vec<Vec<(f64, f64)>> = (0..4).map(|row| rig.items(row).iter().map(|i| (i.start, i.end())).collect()).collect();
    assert_eq!(pieces[1].len(), 2);
    assert_eq!(pieces[2], pieces[1], "Fx is cut where Dry is");
    assert_eq!((pieces[0].len(), pieces[3].len()), (1, 1), "the folder itself and the track outside it are not");
    rig.key(Key::Z, CMD);
    assert_eq!((rig.items(1).len(), rig.items(2).len()), (1, 1), "one step for both");
}

#[test]
fn arming_one_track_of_a_folder_edited_as_one_arms_and_disarms_them_all() {
    let mut rig = helix_as_one("as-one-arm");
    rig.click(rig.head(1).arm.unwrap().center(), NONE);
    assert_eq!(armed(&rig), [false, true, true, false], "Dry and Fx; not the folder, nor the track outside");
    assert_eq!(rig.undo_title().as_deref(), Some("Arm or disarm tracks"));
    rig.key(Key::Z, CMD);
    assert_eq!(armed(&rig), [false; 4], "one step");
    rig.click(rig.head(2).arm.unwrap().center(), NONE);
    assert_eq!(armed(&rig), [false, true, true, false]);
    rig.click(rig.head(1).arm.unwrap().center(), NONE);
    assert_eq!(armed(&rig), [false; 4], "disarming one disarms both");
    // The switch off: each is armed alone again.
    rig.click(rig.head(0).as_one.unwrap().center(), NONE);
    rig.click(rig.head(1).arm.unwrap().center(), NONE);
    assert_eq!(armed(&rig), [false, true, false, false]);
}

#[test]
fn a_recording_on_the_tracks_of_a_folder_edited_as_one_is_edited_as_one() {
    let mut rig = helix_as_one("as-one-record");
    rig.record(1, 1.0, 3.0);
    rig.record(2, 1.0, 3.0);
    assert!(group_ids(&rig).is_empty(), "recording makes no group by hand");
    assert_eq!(rig.shape(2), rig.shape(1));
    // Back to the first take in the middle of the recording, on Dry: Fx follows lane for lane.
    rig.wait(1.0);
    rig.swipe(in_lane_of(&rig, 1.6, 1, 0, 0.5), in_lane_of(&rig, 2.4, 1, 0, 0.5));
    assert_eq!(rig.undo_title().as_deref(), Some("Play lane over a stretch"));
    let want = [(0.0, 1.0, 0), (1.0, 1.5, 1), (1.5, 2.5, 0), (2.5, 3.0, 1), (3.0, 4.0, 0)];
    assert_eq!((rig.heard(1), rig.heard(2)), (want.to_vec(), want.to_vec()));
    // And a cut through the recording is made on both.
    rig.click(rig.at(1.2, 2, 0.6), NONE);
    rig.playhead_to(1.25);
    rig.key(Key::S, NONE);
    assert_eq!(rig.shape(2), rig.shape(1));
    assert!(rig.heard(1).iter().any(|(_, end, _)| (*end - 1.25).abs() < 1e-6), "{:?}", rig.heard(1));
}
