//! Flatten (C-5): the selected pieces of a track become one item of what they played, from
//! the palette, the context menu and `⇧F`; one undo step, for audio once its file is
//! rendered and read; the tracks of an edit group alike; MIDI at once. What the new item
//! sounds like is checked in the engine's offline render (`moody-engine/tests/it/flatten.rs`).

use super::midi_takes::midi_takes;
use super::*;
use std::path::PathBuf;

/// The window after a recording from 1 to 3 s over the first track's item, and a swipe
/// that makes the first take play again from 1.5 to 2.5 s.
fn comped(test: &str) -> Rig {
    let mut rig = Rig::new(test);
    rig.record(0, 1.0, 3.0);
    rig.wait(1.0);
    rig.swipe(rig.on_lane(1.6, 0, 0.5), rig.on_lane(2.4, 0, 0.5));
    assert_eq!(rig.heard(0), [(0.0, 1.0, 0), (1.0, 1.5, 1), (1.5, 2.5, 0), (2.5, 3.0, 1), (3.0, 4.0, 0)]);
    rig
}

/// Selects every item of track `row`.
fn select_track(rig: &mut Rig, row: usize) {
    let ids = rig.tracks()[row].items().map(|i| i.id).collect();
    rig.app.session_mut().view_mut().selection.items = ids;
    rig.frame(vec![], NONE);
}

/// Frames until the flatten is done, in window time and real time.
pub(super) fn until_flattened(rig: &mut Rig) {
    let deadline = Instant::now() + HUNG;
    while rig.app.flattening() {
        assert!(Instant::now() < deadline, "never flattened: {}", rig.app.message());
        std::thread::sleep(std::time::Duration::from_millis(5));
        rig.wait(0.02);
    }
    rig.wait(0.02);
}

/// The files in the project's `audio/` folder.
fn audio_files(rig: &Rig) -> Vec<PathBuf> {
    let dir = rig.app.store().map(|s| s.audio_dir());
    let Some(Ok(read)) = dir.map(std::fs::read_dir) else { return Vec::new() };
    read.map(|e| e.unwrap().path()).collect()
}

#[test]
fn shift_f_flattens_the_selected_pieces_to_one_item_in_a_file_of_its_own_and_undo_brings_the_takes_back() {
    let mut rig = comped("flatten-key");
    let before = rig.tracks()[0].lanes.clone();
    select_track(&mut rig, 0);
    rig.key(Key::F, SHIFT);
    assert!(rig.app.flattening(), "{}", rig.app.message());
    assert_eq!(rig.tracks()[0].lanes, before, "nothing changes until the file is read");
    until_flattened(&mut rig);
    assert_eq!(rig.shape(0), [vec![(0.0, 4.0, true)]], "{}", rig.app.message());
    assert_eq!(rig.undo_title().as_deref(), Some("Flatten items"));
    let item = rig.items(0)[0].clone();
    assert_eq!(rig.selected_items(), [item.id].into(), "the new item is selected");
    let source = rig.app.session().project().source(item.source().unwrap()).unwrap().clone();
    assert!(source.path.starts_with("audio/") && source.path.contains("flat"), "{}", source.path);
    assert_eq!((source.rate, source.frames), (48_000, 4 * 48_000));
    assert_eq!(audio_files(&rig).len(), 1);
    // One step back: the pieces and the takes under them, on their lanes.
    rig.key(Key::Z, CMD);
    assert_eq!(rig.tracks()[0].lanes, before);
    assert_eq!(rig.undo_title().as_deref(), Some("Play lane over a stretch"));
    rig.key(Key::Z, CMD | SHIFT);
    assert_eq!(rig.shape(0), [vec![(0.0, 4.0, true)]]);
}

#[test]
fn flatten_is_in_the_palette_and_in_the_menu_of_an_item_and_of_a_take() {
    let mut rig = comped("flatten-menus");
    rig.right_click(rig.at(0.5, 0, 0.3), NONE);
    assert!(rig.menu_ids().contains(&"item.flatten"), "{:?}", rig.menu_ids());
    assert!(rig.menu_row("Flatten items").x > 0.0);
    rig.key(Key::Escape, NONE);
    rig.right_click(rig.on_lane(2.0, 1, 0.5), NONE);
    assert!(rig.menu_ids().contains(&"item.flatten"), "{:?}", rig.menu_ids());
    rig.choose("Flatten items");
    until_flattened(&mut rig);
    // The piece clicked was the muted middle of the second take: it plays nothing.
    assert_eq!(rig.app.message(), "nothing of the selection plays: there is nothing to flatten");
    select_track(&mut rig, 0);
    rig.palette("Flatten items", &[]);
    until_flattened(&mut rig);
    assert_eq!(rig.shape(0), [vec![(0.0, 4.0, true)]], "{}", rig.app.message());
    assert_eq!(rig.app.shortcut("item.flatten").as_deref(), Some(keys("⇧F").as_str()));
}

#[test]
fn only_what_is_selected_is_flattened_and_what_else_plays_among_it_refuses() {
    let mut rig = comped("flatten-part");
    // The three pieces from 1 to 3 s: the take's two ends and the stretch chosen between.
    let inside = |i: &&Item| !i.mute && i.start >= 0.99 && i.end() <= 3.01;
    let middle: Vec<ItemId> = rig.tracks()[0].items().filter(inside).map(|i| i.id).collect();
    assert_eq!(middle.len(), 3);
    rig.app.session_mut().view_mut().selection.items = middle.iter().copied().collect();
    rig.app.run_menu("item.flatten");
    until_flattened(&mut rig);
    // The muted pieces under the new item went with them; the pieces beside it stay.
    assert_eq!(rig.shape(0), [vec![(0.0, 1.0, true), (1.0, 3.0, true), (3.0, 4.0, true)]], "{}", rig.app.message());
    // The two outer pieces alone: the flattened one plays between them.
    rig.key(Key::Z, CMD);
    let before = rig.tracks()[0].lanes.clone();
    let outside = |i: &&Item| !i.mute && (i.end() <= 1.01 || i.start >= 2.99);
    let outer: Vec<ItemId> = rig.tracks()[0].items().filter(outside).map(|i| i.id).collect();
    assert_eq!(outer.len(), 2);
    rig.app.session_mut().view_mut().selection.items = outer.iter().copied().collect();
    let files = audio_files(&rig).len();
    rig.app.run_menu("item.flatten");
    assert!(!rig.app.flattening());
    let said = rig.app.message().to_string();
    assert!(said.contains("something else plays among the selected pieces of “flatten-part-one”"), "{said}");
    assert_eq!(rig.tracks()[0].lanes, before);
    assert_eq!(audio_files(&rig).len(), files, "no new file");
}

#[test]
fn a_track_changed_while_it_is_flattened_is_left_alone_and_no_file_stays_behind() {
    let mut rig = comped("flatten-changed");
    select_track(&mut rig, 0);
    rig.app.run_menu("item.flatten");
    assert!(rig.app.flattening());
    // Meanwhile a piece is muted: what was rendered is no longer what plays.
    let first = rig.tracks()[0].lanes[0].items[0].id;
    rig.app.session_mut().view_mut().selection.items = [first].into();
    rig.app.session_mut().run("item.toggle_mute", serde_json::json!({})).unwrap();
    let changed = rig.tracks()[0].lanes.clone();
    until_flattened(&mut rig);
    assert!(rig.app.message().contains("changed while its items were flattened"), "{}", rig.app.message());
    assert_eq!(rig.tracks()[0].lanes, changed);
    assert_eq!(rig.undo_title().as_deref(), Some("Mute or unmute items"));
    assert!(audio_files(&rig).is_empty(), "{:?}", audio_files(&rig));
}

#[test]
fn a_flatten_under_way_is_cancelled_with_the_renders_in_place() {
    let mut rig = comped("flatten-cancel");
    let before = rig.tracks()[0].lanes.clone();
    select_track(&mut rig, 0);
    rig.app.run_menu("item.flatten");
    assert!(rig.app.flattening());
    rig.app.run_menu("inplace.cancel");
    assert_eq!(rig.app.message(), "Flatten cancelled");
    until_flattened(&mut rig);
    assert_eq!(rig.tracks()[0].lanes, before);
    assert!(audio_files(&rig).is_empty(), "{:?}", audio_files(&rig));
}

#[test]
fn several_tracks_flatten_each_on_its_own_as_one_undo_step() {
    let mut rig = comped("flatten-tracks");
    rig.key(Key::A, CMD);
    assert_eq!(rig.selected_items().len(), 9);
    rig.app.run_menu("item.flatten");
    until_flattened(&mut rig);
    assert_eq!(rig.shape(0), [vec![(0.0, 4.0, true)]], "{}", rig.app.message());
    assert_eq!(rig.shape(1), [vec![(0.0, 4.0, true)]]);
    assert_eq!(rig.selected_items().len(), 2);
    assert_ne!(rig.items(0)[0].source(), rig.items(1)[0].source(), "a file each");
    assert_eq!(audio_files(&rig).len(), 2);
    rig.key(Key::Z, CMD);
    assert_eq!(rig.tracks()[0].lanes.len(), 2);
    assert_eq!(rig.undo_title().as_deref(), Some("Play lane over a stretch"), "both tracks were one step");
}

#[test]
fn a_frozen_track_refuses_a_flatten() {
    let mut rig = comped("flatten-frozen");
    let track = rig.tracks()[0].clone();
    let mut props = track.props.clone();
    props.freeze = Some(moody_model::Freeze::new(moody_model::SourceId::new(), "k"));
    rig.app.session_mut().edit("Freeze", |t| t.apply(moody_model::Op::SetTrack { id: track.id, props })).unwrap();
    select_track(&mut rig, 0);
    rig.app.run_menu("item.flatten");
    assert!(!rig.app.flattening());
    assert!(rig.app.message().contains("is frozen: unfreeze it to flatten its items"), "{}", rig.app.message());
    assert_eq!(rig.tracks()[0].lanes, track.lanes);
}

#[test]
fn the_tracks_of_an_edit_group_are_flattened_alike_from_a_selection_on_one() {
    let mut rig = Rig::with_tracks("flatten-group", &["kick", "snare"]);
    rig.click(rig.header(0, 0.5), NONE);
    rig.click(rig.header(1, 0.5), SHIFT);
    rig.key(Key::G, CMD);
    // Both recorded over together, then the first take chosen again in the middle: the
    // choice is made on both, lane for lane.
    let ids = rig.track_ids();
    let source = |n: usize| moody_model::Source {
        id: moody_model::SourceId::new(),
        path: format!("take {n}.wav"),
        hash: format!("take{n}"),
        rate: 48_000,
        channels: 1,
        frames: 48_000 * 10,
    };
    let takes = (0..2).map(|n| moody_core::Recorded { track: ids[n], source: source(n), file_start: 0.0, from: 1.0, until: 3.0 });
    moody_core::add_recordings(rig.app.session_mut(), takes.collect()).unwrap();
    rig.wait(1.0);
    rig.swipe(rig.on_lane(1.6, 0, 0.5), rig.on_lane(2.4, 0, 0.5));
    assert_eq!(rig.shape(0), rig.shape(1));
    assert_eq!(rig.heard(1).len(), 5);
    // The kick's pieces alone are selected.
    select_track(&mut rig, 0);
    rig.app.run_menu("item.flatten");
    until_flattened(&mut rig);
    assert_eq!(rig.shape(0), [vec![(0.0, 4.0, true)]], "{}", rig.app.message());
    assert_eq!(rig.shape(1), [vec![(0.0, 4.0, true)]]);
    rig.key(Key::Z, CMD);
    assert_eq!(rig.shape(0).len(), 2);
    assert_eq!(rig.shape(0), rig.shape(1));
}

#[test]
fn midi_takes_flatten_at_once_to_one_item_of_the_notes_heard() {
    let mut rig = Rig::with_tracks("flatten-midi", &["keys", "kick"]);
    midi_takes(&mut rig, 0);
    let tempo = rig.tempo();
    let notes = |rig: &Rig| -> Vec<(i64, i64, u8, u8)> {
        let ms = |t: f64| (t * 1e3).round() as i64;
        rig.tracks()[0].played_midi(None, &tempo).notes.iter().map(|n| (ms(n.on), ms(n.off), n.note.pitch, n.vel)).collect()
    };
    assert_eq!(rig.tracks()[0].lanes.len(), 3);
    // One piece is turned down: its level is in the velocities heard.
    let quiet = rig.tracks()[0].played(None)[1].item.id;
    rig.app.session_mut().view_mut().selection.items = [quiet].into();
    rig.app.session_mut().run("item.set_gain", serde_json::json!({ "db": -6.0 })).unwrap();
    let before = notes(&rig);
    assert!(before.len() >= 6 && before.iter().any(|n| n.3 == 50), "{before:?}");
    let lanes = rig.tracks()[0].lanes.clone();
    select_track(&mut rig, 0);
    rig.app.run_menu("item.flatten");
    assert!(!rig.app.flattening(), "no file to render");
    assert_eq!(rig.shape(0), [vec![(0.0, 4.0, true)]], "{}", rig.app.message());
    assert_eq!(notes(&rig), before, "the same notes, as long and as loud");
    let item = rig.items(0)[0].clone();
    assert!(item.is_midi() && item.gain_db == 0.0);
    assert_eq!(rig.undo_title().as_deref(), Some("Flatten items"));
    assert!(audio_files(&rig).is_empty());
    rig.key(Key::Z, CMD);
    assert_eq!(rig.tracks()[0].lanes, lanes);
}
