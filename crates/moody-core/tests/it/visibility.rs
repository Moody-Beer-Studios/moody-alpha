//! Which tracks are shown (T-8, T-10): hiding single tracks, and visibility sets.

use moody_core::Session;
use moody_model::*;
use serde_json::{Value, json};

struct Tracks {
    s: Session,
    drums: TrackId,
    kick: TrackId,
    snare: TrackId,
    gtr_l: TrackId,
    gtr_r: TrackId,
    vox: TrackId,
    /// On the kick and on the vocal.
    kick_item: ItemId,
    vox_item: ItemId,
}

/// Drums (a folder of Kick and Snare), Gtr L, Gtr R and Vox, with an item on Kick and Vox.
fn band() -> Tracks {
    let mut s = Session::new(Project::new());
    let root = Parent::Root;
    let source =
        Source { id: SourceId::new(), path: "audio/a.wav".into(), hash: "h".into(), rate: 48_000, channels: 1, frames: 480_000 };
    let mut drums = Track::new("Drums");
    let (kick, snare) = (Track::new("Kick"), Track::new("Snare"));
    let (gtr_l, gtr_r, vox) = (Track::new("Gtr L"), Track::new("Gtr R"), Track::new("Vox"));
    let (kick_item, vox_item) = (Item::new(source.id, 0.0, 2.0, 0.0), Item::new(source.id, 1.0, 2.0, 0.0));
    let ids = (drums.id, kick.id, snare.id, gtr_l.id, gtr_r.id, vox.id, kick_item.id, vox_item.id);
    let (kick_lane, vox_lane) = (kick.lanes[0].id, vox.lanes[0].id);
    drums.children = vec![kick, snare];
    s.edit("Set up", |t| {
        t.apply(Op::AddSource(source))?;
        for (n, track) in [drums, gtr_l, gtr_r, vox].into_iter().enumerate() {
            t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: n }, track })?;
        }
        t.apply(Op::InsertItem { lane: kick_lane, item: kick_item })?;
        t.apply(Op::InsertItem { lane: vox_lane, item: vox_item })
    })
    .unwrap();
    let (drums, kick, snare, gtr_l, gtr_r, vox, kick_item, vox_item) = ids;
    Tracks { s, drums, kick, snare, gtr_l, gtr_r, vox, kick_item, vox_item }
}

fn shown(s: &Session) -> Vec<String> {
    let project = s.project();
    s.view().visible_tracks(project).into_iter().map(|(t, _)| t.props.name.clone()).collect()
}

fn hidden(s: &Session) -> usize {
    let project = s.project();
    s.view().hidden_tracks(project).len()
}

fn select(s: &mut Session, tracks: &[TrackId]) {
    s.view_mut().selection.tracks = tracks.iter().copied().collect();
}

fn status(s: &Session) -> Option<(String, bool)> {
    let project = s.project();
    s.view().set_status(project).map(|(set, same)| (set.name.clone(), same))
}

fn sets(s: &Session) -> Vec<VisibilitySet> {
    s.project().props.sets.clone()
}

#[test]
fn hiding_tracks_leaves_the_document_alone_and_takes_them_out_of_the_selection() {
    let mut b = band();
    b.s.run("track.add", json!({ "name": "Keys" })).unwrap();
    let keys = *b.s.view().selection.tracks.iter().next().unwrap();
    b.s.view_mut().selection.items = [b.vox_item].into();
    select(&mut b.s, &[b.gtr_l, b.vox]);
    b.s.run("track.toggle_arm", Value::Null).unwrap();
    let (project, revision, undo) = (b.s.project().clone(), b.s.revision(), b.s.undo_title().map(str::to_string));
    b.s.take_changes();

    b.s.run("track.hide", Value::Null).unwrap();
    assert_eq!(shown(&b.s), ["Drums", "Kick", "Snare", "Gtr R", "Keys"]);
    assert_eq!(hidden(&b.s), 2);
    // Nothing a mix or a recording is made from changes: the engine compiles the document,
    // which holds no view, so hidden tracks keep playing and, armed, recording.
    assert_eq!(b.s.project(), &project);
    assert!(b.s.project().track(b.vox).unwrap().props.armed);
    assert_eq!((b.s.revision(), b.s.undo_title().map(str::to_string)), (revision, undo), "no undo step");
    assert!(b.s.take_changes().is_empty(), "nothing for the journal");
    let selection = &b.s.view().selection;
    assert!(selection.tracks.is_empty() && selection.items.is_empty(), "what cannot be seen is not selected");
    assert!(!b.s.enabled("track.hide"), "nothing is left to hide");
    assert!(b.s.project().track(keys).is_some());

    b.s.run("track.show_all", Value::Null).unwrap();
    assert_eq!(shown(&b.s).len(), 7);
    assert!(!b.s.enabled("track.show_all"));
}

#[test]
fn a_hidden_folder_hides_what_is_in_it_and_showing_one_of_them_brings_back_only_its_way() {
    let mut b = band();
    select(&mut b.s, &[b.drums]);
    b.s.run("track.hide", Value::Null).unwrap();
    assert_eq!(shown(&b.s), ["Gtr L", "Gtr R", "Vox"]);
    assert_eq!(hidden(&b.s), 3, "the folder and its two tracks");

    b.s.run("track.show", json!({ "track": b.kick.to_string() })).unwrap();
    assert_eq!(shown(&b.s), ["Drums", "Kick", "Gtr L", "Gtr R", "Vox"]);
    assert_eq!(b.s.view().hidden, [b.snare].into(), "the snare stays hidden, now on its own");
    let refused = b.s.run("track.show", json!({ "track": b.vox.to_string() }));
    assert!(refused.unwrap_err().to_string().contains("“Vox” is not hidden"));
}

#[test]
fn one_track_is_hidden_shown_or_shown_alone_by_its_id_whatever_is_selected() {
    let mut b = band();
    select(&mut b.s, &[b.vox]);
    let toggle =
        |s: &mut Session, id: TrackId, only: bool| s.run("track.toggle_hidden", json!({ "track": id.to_string(), "only": only }));
    toggle(&mut b.s, b.gtr_l, false).unwrap();
    assert_eq!(shown(&b.s), ["Drums", "Kick", "Snare", "Gtr R", "Vox"]);
    assert_eq!(b.s.view().selection.tracks, [b.vox].into(), "the selection stays");
    // A track inside a hidden folder comes back with the folder, alone in it, as track.show does.
    toggle(&mut b.s, b.drums, false).unwrap();
    toggle(&mut b.s, b.snare, false).unwrap();
    assert_eq!(shown(&b.s), ["Drums", "Snare", "Gtr R", "Vox"]);
    toggle(&mut b.s, b.gtr_l, false).unwrap();
    assert_eq!(shown(&b.s), ["Drums", "Snare", "Gtr L", "Gtr R", "Vox"]);
    // Only: that track, what is in it and the folders above it, as track.show_only does.
    toggle(&mut b.s, b.kick, true).unwrap();
    assert_eq!(shown(&b.s), ["Drums", "Kick"]);
    toggle(&mut b.s, b.drums, true).unwrap();
    assert_eq!(shown(&b.s), ["Drums", "Kick", "Snare"]);
    assert!(toggle(&mut b.s, TrackId::new(), false).is_err());
    // With nothing selected it still works: the track is named.
    select(&mut b.s, &[]);
    toggle(&mut b.s, b.vox, false).unwrap();
    assert_eq!(shown(&b.s), ["Drums", "Kick", "Snare", "Vox"]);
}

#[test]
fn the_master_and_the_monitor_hide_by_name_and_only_show_all_brings_them_back_with_the_tracks() {
    let mut b = band();
    let undo = b.s.undo_title().map(str::to_string);
    b.s.run("track.toggle_hidden", json!({ "track": "monitor" })).unwrap();
    b.s.run("track.toggle_hidden", json!({ "track": "master" })).unwrap();
    assert_eq!((b.s.view().hidden_ends(), hidden(&b.s)), (2, 0));
    assert!(b.s.enabled("track.show_all") && b.s.undo_title() == undo.as_deref());
    // They are no part of what is shown of the tracks.
    select(&mut b.s, &[b.vox]);
    b.s.run("track.show_only", Value::Null).unwrap();
    assert_eq!(b.s.view().hidden_ends(), 2);
    b.s.run("track.show", json!({ "track": "master" })).unwrap();
    assert!(!b.s.view().master_hidden && b.s.view().monitor_hidden);
    let refused = b.s.run("track.show", json!({ "track": "master" }));
    assert!(refused.unwrap_err().to_string().contains("the master is not hidden"));
    b.s.run("track.show_all", Value::Null).unwrap();
    assert_eq!((b.s.view().hidden_ends(), shown(&b.s).len()), (0, 6));
}

#[test]
fn folding_and_hiding_are_apart() {
    let mut b = band();
    select(&mut b.s, &[b.snare]);
    b.s.run("track.hide", Value::Null).unwrap();
    b.s.run("track.toggle_folded", json!({ "track": b.drums.to_string() })).unwrap();
    assert_eq!(shown(&b.s), ["Drums", "Gtr L", "Gtr R", "Vox"]);
    assert_eq!(hidden(&b.s), 1, "folded tracks are not counted as hidden");
    b.s.run("track.toggle_folded", json!({ "track": b.drums.to_string() })).unwrap();
    assert_eq!(shown(&b.s), ["Drums", "Kick", "Gtr L", "Gtr R", "Vox"], "unfolding does not show the hidden snare");
    b.s.run("track.show_all", Value::Null).unwrap();
    assert_eq!(shown(&b.s).len(), 6);
}

#[test]
fn select_all_and_moves_go_by_the_tracks_shown() {
    let mut b = band();
    select(&mut b.s, &[b.drums, b.gtr_l]);
    b.s.run("track.hide", Value::Null).unwrap();
    b.s.run("select.all_items", Value::Null).unwrap();
    assert_eq!(b.s.view().selection.items, [b.vox_item].into(), "the kick's item is out of sight");
    // One row up from Vox is Gtr R; up two would be the hidden Gtr L, which is not a row.
    b.s.run("item.move_by", json!({ "tracks": -5 })).unwrap();
    let on = b.s.project().item(b.vox_item).unwrap().track.id;
    assert_eq!(on, b.gtr_r, "the move stops at the first row shown");
    assert_eq!(b.s.project().item(b.kick_item).unwrap().track.id, b.kick);
}

#[test]
fn only_the_selected_tracks_are_shown_with_the_folders_above_them() {
    let mut b = band();
    select(&mut b.s, &[b.snare, b.vox]);
    b.s.run("track.show_only", Value::Null).unwrap();
    assert_eq!(shown(&b.s), ["Drums", "Snare", "Vox"]);
    assert_eq!(status(&b.s), None, "it is no set");
}

#[test]
fn a_set_is_saved_from_the_selection_and_recalled_by_name_place_or_id() {
    let mut b = band();
    select(&mut b.s, &[b.drums, b.gtr_l]);
    b.s.run("set.save", Value::Null).unwrap();
    let saved = sets(&b.s);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].name, "Drums + Gtr L", "named after the selected tracks");
    assert_eq!(saved[0].shown, [b.drums, b.kick, b.snare, b.gtr_l], "with what is inside a selected folder");
    assert_eq!(shown(&b.s), ["Drums", "Kick", "Snare", "Gtr L"], "saving shows it");
    assert_eq!(status(&b.s), Some(("Drums + Gtr L".into(), true)));
    assert_eq!(b.s.undo_title(), Some("Save a visibility set of the selected tracks"));

    select(&mut b.s, &[b.gtr_l]);
    b.s.run("set.save", json!({ "name": "Guitar" })).unwrap();
    assert_eq!(shown(&b.s), ["Gtr L"]);
    b.s.run("set.recall", json!({ "set": "1" })).unwrap();
    assert_eq!(shown(&b.s), ["Drums", "Kick", "Snare", "Gtr L"]);
    b.s.run("set.recall", json!({ "set": "guitar" })).unwrap();
    assert_eq!(status(&b.s), Some(("Guitar".into(), true)));
    b.s.run("set.recall", json!({ "set": saved[0].id.to_string() })).unwrap();
    assert_eq!(status(&b.s), Some(("Drums + Gtr L".into(), true)));
    assert!(b.s.run("set.recall", json!({ "set": "3" })).unwrap_err().to_string().contains("no visibility set \"3\""));

    // A second set of the same tracks gets a name of its own.
    select(&mut b.s, &[b.drums, b.gtr_l]);
    b.s.run("set.save", Value::Null).unwrap();
    assert_eq!(sets(&b.s)[2].name, "Drums + Gtr L 2");
    // Many selected tracks are counted.
    select(&mut b.s, &[b.drums, b.gtr_l, b.gtr_r, b.vox]);
    b.s.run("set.save", Value::Null).unwrap();
    assert_eq!(sets(&b.s)[3].name, "Drums + Gtr L + 2 more");
}

#[test]
fn hiding_or_showing_on_top_of_a_set_changes_it_and_updating_takes_that_in() {
    let mut b = band();
    select(&mut b.s, &[b.drums, b.gtr_l]);
    b.s.run("set.save", json!({ "name": "Rhythm" })).unwrap();
    select(&mut b.s, &[b.snare]);
    b.s.run("track.hide", Value::Null).unwrap();
    assert_eq!(status(&b.s), Some(("Rhythm".into(), false)), "changed");
    b.s.run("set.recall", json!({ "set": "Rhythm" })).unwrap();
    assert_eq!(status(&b.s), Some(("Rhythm".into(), true)), "recalling puts it back");

    b.s.run("track.show", json!({ "track": b.vox.to_string() })).unwrap();
    assert_eq!(status(&b.s), Some(("Rhythm".into(), false)));
    b.s.run("set.update", json!({ "set": "Rhythm" })).unwrap();
    assert_eq!(status(&b.s), Some(("Rhythm".into(), true)));
    assert_eq!(sets(&b.s)[0].shown, [b.drums, b.kick, b.snare, b.gtr_l, b.vox]);

    // A track added later is shown now, and not part of the set until it is updated.
    b.s.run("track.add", json!({ "name": "Keys" })).unwrap();
    assert!(shown(&b.s).contains(&"Keys".to_string()));
    assert_eq!(status(&b.s), Some(("Rhythm".into(), false)));
    b.s.run("set.recall", json!({ "set": "Rhythm" })).unwrap();
    assert!(!shown(&b.s).contains(&"Keys".to_string()));

    b.s.run("track.show_all", Value::Null).unwrap();
    assert_eq!(status(&b.s), None, "showing all leaves no set");
}

#[test]
fn a_set_naming_a_track_inside_a_folder_shows_the_folder_and_not_the_rest_of_it() {
    let mut b = band();
    select(&mut b.s, &[b.kick]);
    b.s.run("set.save", json!({ "name": "Kick" })).unwrap();
    assert_eq!(shown(&b.s), ["Drums", "Kick"]);
    // Also when the folder was hidden before.
    select(&mut b.s, &[b.drums]);
    b.s.run("track.show_all", Value::Null).unwrap();
    b.s.view_mut().selection.tracks = [b.drums].into();
    b.s.run("track.hide", Value::Null).unwrap();
    b.s.run("set.recall", json!({ "set": "Kick" })).unwrap();
    assert_eq!(shown(&b.s), ["Drums", "Kick"]);
}

#[test]
fn sets_are_renamed_and_deleted_as_undo_steps_and_keep_their_tracks_through_renames() {
    let mut b = band();
    select(&mut b.s, &[b.vox]);
    b.s.run("set.save", json!({ "name": "Vocals" })).unwrap();
    select(&mut b.s, &[b.vox]);
    b.s.run("track.rename", json!({ "name": "Lead" })).unwrap();
    b.s.run("set.rename", json!({ "set": "Vocals", "name": "Lead vocal" })).unwrap();
    assert_eq!(b.s.undo_title(), Some("Rename a visibility set"));
    assert!(b.s.run("set.rename", json!({ "set": "1", "name": " " })).is_err(), "a set needs a name");
    select(&mut b.s, &[b.gtr_l]);
    b.s.run("set.save", json!({ "name": "Gtr" })).unwrap();
    let taken = b.s.run("set.rename", json!({ "set": "Gtr", "name": "lead VOCAL" }));
    assert!(taken.unwrap_err().to_string().contains("already a visibility set"));
    b.s.run("set.recall", json!({ "set": "Lead vocal" })).unwrap();
    assert_eq!(shown(&b.s), ["Lead"], "found by id after the track's rename");

    b.s.run("set.delete", json!({ "set": "Lead vocal" })).unwrap();
    assert_eq!(status(&b.s), None);
    assert_eq!(sets(&b.s).len(), 1);
    b.s.undo();
    assert_eq!(sets(&b.s).len(), 2);
    assert_eq!(shown(&b.s), ["Lead"], "undo leaves what is shown alone");
}

#[test]
fn deleted_tracks_drop_out_of_sets_and_undo_brings_them_back() {
    let mut b = band();
    select(&mut b.s, &[b.gtr_l, b.gtr_r]);
    b.s.run("set.save", json!({ "name": "Guitars" })).unwrap();
    select(&mut b.s, &[b.gtr_r]);
    b.s.run("track.delete", Value::Null).unwrap();
    assert_eq!(sets(&b.s)[0].shown, [b.gtr_l]);
    b.s.undo();
    assert_eq!(sets(&b.s)[0].shown, [b.gtr_l, b.gtr_r]);
}

#[test]
fn sets_are_saved_with_the_document_and_older_documents_have_none() {
    let mut b = band();
    select(&mut b.s, &[b.vox]);
    b.s.run("set.save", json!({ "name": "Vocals" })).unwrap();
    let text = b.s.project().to_json();
    assert!(text.contains("\"sets\"") && text.contains("Vocals"));
    assert_eq!(&Project::from_json(&text).unwrap(), b.s.project());
    // A project without sets is written as before: no key for them.
    assert!(!Project::new().to_json().contains("\"sets\""));
    // The edit goes to the journal as any other.
    let changes = b.s.take_changes();
    assert!(changes.iter().any(|c| c.title == "Save a visibility set of the selected tracks"));
}
