//! Editing by keys, as REAPER's hands expect (the design page's `reaper-missing`): splitting
//! at the range, a warp marker at the playhead, a track's volume a step, normalising, and
//! saving as and a new version.

use super::*;
use serde_json::json;

fn select_items(rig: &mut Rig, items: &[ItemId]) {
    let view = rig.app.session_mut().view_mut();
    view.selection.tracks.clear();
    view.selection.items = items.iter().copied().collect();
}

#[test]
fn shift_s_splits_at_both_ends_of_the_range_leaving_the_middle_selected() {
    let mut rig = Rig::new("editing-split-range");
    rig.app.session_mut().run("range.set", json!({ "start": 1.0, "end": 2.0 })).unwrap();
    // The first track's item alone, when it is selected.
    let first = rig.items(0)[0].id;
    select_items(&mut rig, &[first]);
    rig.key(Key::S, SHIFT);
    let spans: Vec<(f64, f64)> = rig.items(0).iter().map(|i| (i.start, i.end())).collect();
    assert_eq!(spans, [(0.0, 1.0), (1.0, 2.0), (2.0, 4.0)]);
    assert_eq!(rig.items(1).len(), 1, "the other track's is not cut");
    let selected: Vec<f64> =
        rig.items(0).iter().filter(|i| rig.app.session().view().selection.items.contains(&i.id)).map(|i| i.start).collect();
    assert_eq!(selected, [1.0], "the piece inside the range");
    assert_eq!(rig.undo_title().as_deref(), Some("Split items at the range"));
    // With nothing selected, every item under the range.
    select_items(&mut rig, &[]);
    rig.app.session_mut().run("range.set", json!({ "start": 2.5, "end": 3.0 })).unwrap();
    rig.key(Key::S, SHIFT);
    assert_eq!((rig.items(0).len(), rig.items(1).len()), (5, 3));
}

#[test]
fn shift_w_puts_a_warp_marker_at_the_playhead_on_the_item_under_it() {
    let mut rig = Rig::new("editing-warp");
    let second = rig.items(1)[0].id;
    select_items(&mut rig, &[second]);
    rig.app.session_mut().view_mut().cursor = 1.5;
    rig.key(Key::W, SHIFT);
    assert!(rig.items(0)[0].warp.is_empty(), "not the one that is not selected");
    assert!(!rig.items(1)[0].warp.is_empty(), "the selected one has a marker");
    // Past the items there is nothing to put one on.
    rig.app.session_mut().view_mut().cursor = 10.0;
    rig.key(Key::W, SHIFT);
    assert_eq!(rig.app.message(), "there is no audio item under the playhead for a warp marker");
}

#[test]
fn a_tracks_volume_goes_a_step_up_to_the_top_of_its_fader() {
    let mut rig = Rig::new("editing-track-gain");
    rig.click(rig.header(0, 0.5), NONE);
    let gain = |rig: &Rig| rig.app.session().project().all_tracks()[0].props.gain_db;
    rig.app.run_menu_with("track.adjust_gain", json!({ "db": 1 }));
    assert_eq!(gain(&rig), 1.0);
    rig.app.run_menu_with("track.adjust_gain", json!({ "db": 20 }));
    assert_eq!(gain(&rig), 12.0, "no further than the fader goes");
    rig.app.run_menu_with("track.adjust_gain", json!({ "db": -2 }));
    assert_eq!(gain(&rig), 10.0);
}

#[test]
fn normalising_sets_each_items_gain_from_its_loudest_sample_or_all_by_the_loudest() {
    let mut rig = Rig::new("editing-normalise");
    // The rig's sound fades from full to silence over 4 s: from 2 s on it peaks at a half.
    let (first, second) = (rig.items(0)[0].id, rig.items(1)[0].id);
    select_items(&mut rig, &[first]);
    rig.app.session_mut().run("item.trim_by", json!({ "start": 2.0 })).unwrap();
    let gains = |rig: &Rig| (rig.items(0)[0].gain_db, rig.items(1)[0].gain_db);
    select_items(&mut rig, &[first, second]);
    rig.app.run_menu_with("item.normalise", json!({}));
    let (a, b) = gains(&rig);
    assert!((a - 6.02).abs() < 0.05 && b.abs() < 0.05, "each for itself: {a} and {b}");
    assert_eq!(rig.undo_title().as_deref(), Some("Set the gain of each item"));
    rig.app.run_menu_with("item.normalise", json!({ "each": false }));
    let (a, b) = gains(&rig);
    assert!(a.abs() < 0.05 && b.abs() < 0.05, "both by the loudest: {a} and {b}");
    select_items(&mut rig, &[]);
    rig.app.run_menu_with("item.normalise", json!({}));
    assert_eq!(rig.app.message(), "select audio items to normalise");
}

#[test]
fn save_as_and_a_new_version_open_a_copy_beside_and_leave_the_one_before() {
    let songs = scratch("editing-save-as-songs");
    let mut rig = Rig::new("editing-save-as");
    rig.wait(1.5);
    // An idea has no versions until it has a place.
    rig.key(Key::S, Modifiers { alt: true, ..CMD });
    assert!(rig.app.message().contains("until it is given a place"), "{}", rig.app.message());
    rig.app.run_menu_with("project.save", json!({ "path": songs.join("Night Bus") }));
    let first = rig.app.store().unwrap().clone();

    rig.key(Key::S, Modifiers { alt: true, ..CMD });
    let second = rig.app.store().unwrap().clone();
    assert_eq!(second.dir(), songs.join("Night Bus 2"));
    assert!(rig.app.message().starts_with("Saved a new version, Night Bus 2"), "{}", rig.app.message());
    assert!(first.document().is_file() && second.document().is_file());
    rig.key(Key::S, Modifiers { alt: true, ..CMD });
    assert_eq!(rig.app.store().unwrap().dir(), songs.join("Night Bus 3"));

    rig.app.run_menu_with("project.save_as", json!({ "path": songs.join("Elsewhere") }));
    assert_eq!(rig.app.store().unwrap().dir(), songs.join("Elsewhere"));
    assert_eq!(rig.items(0).len(), 1, "with what it held");
    rig.app.run_menu_with("project.save_as", json!({ "path": songs.join("Night Bus") }));
    assert!(rig.app.message().contains("is there already"), "{}", rig.app.message());
}

#[test]
fn an_items_rate_goes_up_a_semitone_as_tape_does() {
    let mut rig = Rig::new("editing-rate");
    let first = rig.items(0)[0].id;
    select_items(&mut rig, &[first]);
    rig.app.run_menu_with("item.adjust_rate", json!({ "semitones": 1 }));
    let item = rig.items(0)[0].clone();
    assert!(item.varispeed, "the pitch follows the speed");
    assert!((item.len - 4.0 / 2f64.powf(1.0 / 12.0)).abs() < 1e-6, "shorter by a semitone's ratio: {}", item.len);
    rig.app.run_menu_with("item.adjust_rate", json!({ "semitones": -1 }));
    assert!((rig.items(0)[0].len - 4.0).abs() < 1e-6, "and back");
}
