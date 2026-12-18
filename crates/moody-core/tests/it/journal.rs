use crate::scratch;
use moody_core::{Change, Error, Journal, Session, Store};
use moody_model::*;
use serde_json::{Value, json};
use std::fs;

/// A session with two tracks and an item, already saved, so the journal starts from it.
fn session_with_item() -> (Session, ItemId) {
    let mut s = Session::new(Project::new());
    let root = Parent::Root;
    let source = Source {
        id: SourceId::new(),
        path: "audio/take.wav".into(),
        hash: "h".into(),
        rate: 48_000,
        channels: 1,
        frames: 480_000,
    };
    let (first, second) = (Track::new("Guitar"), Track::new("Bass"));
    let lane = first.lanes[0].id;
    let item = Item::new(source.id, 1.0, 4.0, 2.0);
    let id = item.id;
    s.edit("Set up", |t| {
        t.apply(Op::AddSource(source))?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track: first })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index: 1 }, track: second })?;
        t.apply(Op::InsertItem { lane, item })
    })
    .unwrap();
    s.take_changes();
    (s, id)
}

fn replay(start: &Project, changes: &[Change]) -> Project {
    let mut project = start.clone();
    for op in changes.iter().flat_map(|c| c.ops.iter().cloned()) {
        op.apply(&mut project).unwrap();
    }
    project
}

#[test]
fn a_session_replayed_from_its_changes_equals_the_live_one() {
    let (mut s, item) = session_with_item();
    let start = s.project().clone();
    s.view_mut().selection.items = [item].into();
    let mut drained = Vec::new();

    s.run("item.set_gain", json!({ "db": -3.0 })).unwrap();
    s.run("cursor.set", json!({ "seconds": 2.5 })).unwrap();
    s.run("item.split_at_cursor", Value::Null).unwrap();
    // A drag: many previews, one change.
    for seconds in [0.5, 1.0, 2.0] {
        s.preview("item.move_by", json!({ "seconds": seconds })).unwrap();
    }
    drained.extend(s.take_changes());
    assert_eq!(drained.len(), 2, "a drag in progress has not been journalled");
    // Any other action ends the drag, keeping it: one change for the whole drag.
    s.run("track.add", Value::Null).unwrap();
    drained.extend(s.take_changes());
    assert_eq!(drained.len(), 4);

    s.preview("item.move_by", json!({ "seconds": 1.0 })).unwrap();
    s.commit_preview();
    // A drag that is cancelled leaves nothing.
    s.preview("item.trim_by", json!({ "start": 0.5 })).unwrap();
    s.preview("item.trim_by", json!({ "start": 0.25 })).unwrap();
    s.cancel_preview();
    // A failing action leaves nothing, even after it applied an edit.
    let before = s.project().clone();
    let failed = s.edit("Doomed", |t| {
        t.apply(Op::RemoveItem(item))?;
        Err::<(), _>(Error::Refused("no".into()))
    });
    assert!(failed.is_err() && s.project() == &before);
    assert!(s.run("item.set_gain", json!({ "db": "loud" })).is_err());
    s.run("select.all_items", Value::Null).unwrap();
    s.run("item.toggle_mute", Value::Null).unwrap();
    s.run("edit.undo", Value::Null).unwrap();
    s.run("edit.undo", Value::Null).unwrap();
    s.run("edit.redo", Value::Null).unwrap();
    s.run("item.duplicate", Value::Null).unwrap();
    s.run("edit.undo", Value::Null).unwrap();
    s.run("edit.redo", Value::Null).unwrap();
    drained.extend(s.take_changes());
    // Changes are handed out once.
    assert!(s.take_changes().is_empty());

    assert_eq!(replay(&start, &drained), *s.project());
    assert!(drained.iter().any(|c| c.title.starts_with("Undo ")) && drained.iter().any(|c| c.title.starts_with("Redo ")));
    assert!(drained.iter().all(|c| !c.ops.is_empty()));
}

#[test]
fn edits_since_the_last_save_survive_a_crash() {
    let dir = scratch("journal-crash").join("Night Bus");
    let store = Store::create(&dir).unwrap();
    let (mut s, item) = session_with_item();
    store.save(s.project()).unwrap();
    s.mark_saved();
    let mut journal = Journal::start(&store).unwrap();

    s.view_mut().selection.items = [item].into();
    s.run("item.set_gain", json!({ "db": -6.0 })).unwrap();
    journal.append(&s.take_changes()).unwrap();
    s.run("track.add", Value::Null).unwrap();
    s.run("edit.undo", Value::Null).unwrap();
    s.run("track.add", Value::Null).unwrap();
    journal.append(&s.take_changes()).unwrap();
    let live = s.project().clone();
    drop((s, journal)); // the crash

    let moved = dir.with_file_name("Renamed");
    fs::rename(&dir, &moved).unwrap();
    let (store, mut project) = Store::open(&moved).unwrap();
    assert_ne!(project, live);
    assert_eq!(Journal::recover(&store, &mut project).unwrap(), 4);
    assert_eq!(project, live);

    // Once saved and restarted there is nothing left to recover.
    store.save(&project).unwrap();
    let mut journal = Journal::start(&store).unwrap();
    let (store, mut reopened) = Store::open(&moved).unwrap();
    assert_eq!(Journal::recover(&store, &mut reopened).unwrap(), 0);
    assert_eq!(reopened, live);
    journal.restart(&store).unwrap();
}

#[test]
fn a_journal_for_another_version_of_the_document_is_ignored() {
    let dir = scratch("journal-stale").join("Song");
    let store = Store::create(&dir).unwrap();
    let (mut s, _) = session_with_item();
    store.save(s.project()).unwrap();
    let mut journal = Journal::start(&store).unwrap();
    s.run("track.add", Value::Null).unwrap();
    journal.append(&s.take_changes()).unwrap();

    // Saved after the journal started, and the journal never restarted.
    store.save(s.project()).unwrap();
    let (store, mut project) = Store::open(&dir).unwrap();
    let saved = project.clone();
    assert_eq!(Journal::recover(&store, &mut project).unwrap(), 0);
    assert_eq!(project, saved);
}

#[test]
fn a_torn_or_broken_entry_ends_the_replay_but_keeps_what_came_before() {
    let dir = scratch("journal-torn").join("Song");
    let store = Store::create(&dir).unwrap();
    let (mut s, _) = session_with_item();
    store.save(s.project()).unwrap();
    let start = s.project().clone();
    let mut journal = Journal::start(&store).unwrap();
    s.run("track.add", Value::Null).unwrap();
    s.run("track.add", Value::Null).unwrap();
    let changes = s.take_changes();
    journal.append(&changes).unwrap();
    let after_two = s.project().clone();
    s.run("track.add", Value::Null).unwrap();
    journal.append(&s.take_changes()).unwrap();
    let path = dir.join(".moody/journal");
    let full = fs::read_to_string(&path).unwrap();

    let recover = |text: &str| {
        fs::write(&path, text).unwrap();
        let (store, mut project) = Store::open(&dir).unwrap();
        let n = Journal::recover(&store, &mut project).unwrap();
        (n, project)
    };
    // Crash in mid-write of the third entry.
    let torn = &full[..full.len() - 20];
    assert_eq!(recover(torn), (2, after_two.clone()));
    // Garbage in the middle: everything after it is dropped too.
    let lines: Vec<&str> = full.lines().collect();
    assert_eq!(recover(&format!("{}\n{}\nnot json\n{}\n", lines[0], lines[1], lines[3])), (1, replay(&start, &changes[..1])));
    // A valid first edit in a failed entry must be rolled back too.
    let bad = json!({ "title": "Bad", "ops": [Op::SetRecordRate(Some(96_000)), Op::RemoveTrack(TrackId::new())] });
    assert_eq!(recover(&format!("{}\n{bad}\n{}\n", lines[0], lines[1])), (0, start.clone()));
    // No header, or no file: nothing.
    assert_eq!(recover("").0, 0);
    fs::remove_file(&path).unwrap();
    let (store, mut project) = Store::open(&dir).unwrap();
    assert_eq!(Journal::recover(&store, &mut project).unwrap(), 0);
}

#[test]
fn deleting_the_working_folder_loses_nothing_that_was_saved() {
    let dir = scratch("journal-delete").join("Song");
    let store = Store::create(&dir).unwrap();
    let (mut s, _) = session_with_item();
    store.save(s.project()).unwrap();
    let mut journal = Journal::start(&store).unwrap();
    s.run("track.add", Value::Null).unwrap();
    journal.append(&s.take_changes()).unwrap();
    let saved = Store::open(&dir).unwrap().1;

    fs::remove_dir_all(dir.join(".moody")).unwrap();
    let (store, mut project) = Store::open(&dir).unwrap();
    assert_eq!(project, saved);
    assert_eq!(Journal::recover(&store, &mut project).unwrap(), 0);
    assert_eq!(project, saved);
}
