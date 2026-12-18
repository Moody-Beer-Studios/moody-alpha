use crate::scratch;
use moody_core::{Copied, Lock, Session, Store, new_idea_dir};
use moody_model::*;
use std::fs;
use std::path::Path;

/// A sample library outside the project, as an absolute path is written on this platform.
const ELSEWHERE: &str = if cfg!(windows) { r"D:\Samples\kick.wav" } else { "/Volumes/Samples/kick.wav" };

fn sample(store: &Store) -> Project {
    let mut project = Project::new();
    let root = Parent::Root;
    let recording = store.audio_dir().join("Guitar 1.wav");
    let sources = [store.source_path(&recording), store.source_path(Path::new(ELSEWHERE))];
    let track = Track::new("Guitar");
    let lane = track.lanes[0].id;
    Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track }.apply(&mut project).unwrap();
    for (n, path) in sources.into_iter().enumerate() {
        let source = Source { id: SourceId::new(), path, hash: format!("h{n}"), rate: 48_000, channels: 1, frames: 96_000 };
        let item = Item::new(source.id, n as f64 * 2.0, 2.0, 0.0);
        Op::AddSource(source).apply(&mut project).unwrap();
        Op::InsertItem { lane, item }.apply(&mut project).unwrap();
    }
    project
}

#[test]
fn a_project_round_trips_through_its_folder() {
    let dir = scratch("round-trip").join("Night Bus");
    let store = Store::create(&dir).unwrap();
    assert!(store.audio_dir().is_dir());
    assert!(!Store::is_project(&dir), "a folder without a document is not a project yet");
    let project = sample(&store);
    store.save(&project).unwrap();
    assert_eq!(store.document(), dir.join("Night Bus.moody"));
    assert!(Store::is_project(&dir) && Store::is_project(&store.document()) && !Store::is_project(&store.audio_dir()));

    // Opened by folder or by document, it is the same project.
    for path in [dir.clone(), store.document()] {
        let (opened, read) = Store::open(&path).unwrap();
        assert_eq!((opened.dir(), opened.name().as_str()), (dir.as_path(), "Night Bus"));
        assert_eq!(read, project);
    }
    // Saving again changes nothing on disk, and leaves no scratch file behind.
    let before = fs::read(store.document()).unwrap();
    store.save(&project).unwrap();
    assert_eq!(fs::read(store.document()).unwrap(), before);
    let mut names: Vec<String> =
        fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    names.sort();
    assert_eq!(names, ["Night Bus.moody", "audio"]);
    assert!(Store::create(&dir).is_err(), "a project is never created over another");
}

#[test]
fn recordings_are_stored_relative_and_survive_moving_the_folder() {
    let root = scratch("move");
    let store = Store::create(&root.join("Song")).unwrap();
    let project = sample(&store);
    assert_eq!(project.sources[0].path, "audio/Guitar 1.wav");
    assert_eq!(project.sources[1].path, ELSEWHERE);
    store.save(&project).unwrap();

    fs::rename(root.join("Song"), root.join("Song (final)")).unwrap();
    let (moved, mut read) = Store::open(&root.join("Song (final)")).unwrap();
    assert_eq!(read, project, "the document is found although the folder has a new name");
    assert_eq!(moved.resolve(&read.sources[0].path), root.join("Song (final)/audio/Guitar 1.wav"));
    assert_eq!(moved.resolve(&read.sources[1].path), Path::new(ELSEWHERE));

    assert!(Store::create(moved.dir()).is_err());
    read.sources[0].hash = "edited".into();
    moved.save(&read).unwrap();
    assert_eq!(Store::open(&moved.dir().join("Song.moody")).unwrap().1, read);
    assert!(!moved.dir().join("Song (final).moody").exists());
}

#[test]
fn saving_an_explicitly_opened_document_preserves_its_neighbour() {
    let dir = scratch("document-choice").join("Band");
    let store = Store::create(&dir).unwrap();
    let original = sample(&store);
    store.save(&original).unwrap();
    let other = dir.join("Alternate.moody");
    fs::write(&other, Project::new().to_json()).unwrap();

    let (selected, mut edit) = Store::open(&other).unwrap();
    edit.tracks.push(Track::new("Solo"));
    selected.save(&edit).unwrap();
    assert_eq!(Store::open(&other).unwrap().1, edit);
    assert_eq!(Store::open(&dir).unwrap().1, original);

    // Naming this folder after a document it already contains must preserve both files.
    assert!(selected.move_to(&dir.with_file_name("Elsewhere").join("Band")).is_err());
    assert_eq!(Store::open(&other).unwrap().1, edit);
    assert_eq!(Store::open(&dir).unwrap().1, original);
}

#[test]
fn opening_reports_what_is_wrong() {
    let dir = scratch("broken");
    assert!(Store::open(&dir).unwrap_err().to_string().contains("holds no project"));
    fs::write(dir.join("broken.moody"), "{ not json").unwrap();
    assert!(Store::open(&dir).unwrap_err().to_string().contains("broken.moody"));
    assert!(Store::open(&dir.join("missing.moody")).is_err());
}

#[test]
fn a_document_from_before_one_timeline_is_refused_and_left_as_it_is() {
    let dir = scratch("too-old").join("Night Bus");
    let store = Store::create(&dir).unwrap();
    let project = sample(&store);
    // As format 4 had it: the timeline in a list of compositions.
    let mut doc: serde_json::Value = serde_json::from_str(&project.to_json()).unwrap();
    let mut composition = serde_json::json!({ "id": "019a7000-0000-7000-8000-000000000002", "name": "Main" });
    for key in ["tempo", "tracks"] {
        composition[key] = doc.as_object_mut().unwrap().remove(key).unwrap();
    }
    doc["compositions"] = serde_json::json!([composition]);
    doc["format"] = 4.into();
    let old = serde_json::to_string_pretty(&doc).unwrap();
    fs::write(store.document(), &old).unwrap();

    let why = Store::open(&dir).unwrap_err().to_string();
    assert!(why.contains("Night Bus.moody") && why.contains("format 4, from before takes were lanes without a comp"), "{why}");
    assert_eq!(fs::read_to_string(store.document()).unwrap(), old, "the document is not touched");
    let names: Vec<String> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    assert!(!names.iter().any(|n| n.ends_with(".bak")), "nothing was migrated, so nothing is backed up: {names:?}");
}

#[test]
fn idea_folders_are_dated_and_never_collide() {
    let ideas = scratch("ideas");
    let first = new_idea_dir(&ideas);
    let name = first.file_name().unwrap().to_string_lossy().to_string();
    assert!(name.starts_with("Idea 20") && name.len() == "Idea 2026-11-11 14.32.05".len(), "{name}");
    fs::create_dir_all(&first).unwrap();
    let second = new_idea_dir(&ideas);
    assert_ne!(first, second);
    assert!(!second.exists(), "nothing is created until there is something to save");
}

#[test]
fn a_session_knows_whether_it_has_unsaved_changes() {
    let mut session = Session::new(Project::new());
    assert!(!session.dirty());
    session.run("track.add", serde_json::Value::Null).unwrap();
    assert!(session.dirty());
    session.mark_saved();
    assert!(!session.dirty());
    session.run("cursor.set", serde_json::json!({ "seconds": 3.0 })).unwrap();
    assert!(!session.dirty(), "moving the cursor is not a change to the document");
    session.run("edit.undo", serde_json::Value::Null).unwrap();
    assert!(session.dirty(), "undoing past the saved state is a change too");
}

#[test]
fn recordings_get_a_fresh_file_named_after_the_track() {
    let dir = std::env::temp_dir().join(format!("moody-store-rec-{}", std::process::id())).join("Song");
    let _ = std::fs::remove_dir_all(&dir);
    let store = moody_core::Store::create(&dir).unwrap();
    let first = store.recording_path("Gtr L/R").unwrap();
    assert_eq!(first.parent().unwrap(), store.audio_dir());
    let name = first.file_name().unwrap().to_string_lossy().to_string();
    assert!(name.starts_with("Gtr L-R 20") && name.ends_with(".wav"), "{name}");
    std::fs::write(&first, b"").unwrap();
    assert_ne!(store.recording_path("Gtr L/R").unwrap(), first);
    assert_eq!(store.source_path(&first), format!("audio/{name}"));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_copy_is_a_whole_project_beside_the_original_and_leaves_it_alone() {
    let root = scratch("copy").join("Song");
    let store = Store::create(&root).unwrap();
    let project = sample(&store);
    store.save(&project).unwrap();
    fs::write(store.audio_dir().join("Guitar 1.wav"), b"recording").unwrap();
    fs::write(root.join("comments.jsonl"), "{}\n").unwrap();
    fs::create_dir_all(root.join(".moody")).unwrap();
    fs::write(root.join(".moody/lock"), "held").unwrap();
    fs::write(store.view_file(), "{}").unwrap();
    let before = fs::read(store.document()).unwrap();

    // The copy is of the project as it is open, with a change that is not saved.
    let mut changed = project.clone();
    changed.sources[0].hash = "changed".into();
    let (copy, copied) = store.copy_to_sibling(&changed).unwrap();
    assert_eq!(copy.dir(), root.parent().unwrap().join("Song copy"));
    assert_eq!(copied, Copied { linked: 1, referred: 0 });
    assert_eq!(fs::read(store.document()).unwrap(), before, "the original is as it was");
    assert!(Store::is_project(copy.dir()) && copy.document().ends_with("Song copy.moody"));

    let (opened, read) = Store::open(copy.dir()).unwrap();
    assert_eq!(read, changed, "the copy plays the same items");
    assert_eq!(fs::read(opened.resolve(&read.sources[0].path)).unwrap(), b"recording", "its audio is in its own folder");
    assert_eq!(opened.resolve(&read.sources[1].path), Path::new(ELSEWHERE));
    assert!(copy.dir().join("comments.jsonl").is_file() && copy.view_file().is_file());
    assert!(!copy.lock_file().exists(), "the other's lock is not carried over");
    // It is editable and has a lock of its own.
    let lock = Lock::acquire(&opened).expect("nobody holds the copy");
    assert!(copy.lock_file().is_file() && store.lock_file().is_file());
    drop(lock);

    // A second copy does not take the name of the first.
    let (again, _) = store.copy_to_sibling(&project).unwrap();
    assert_eq!(again.dir(), root.parent().unwrap().join("Song copy 2"));
}

#[test]
fn two_copies_to_the_same_folder_leave_the_winners_project_intact() {
    let root = scratch("copy-race");
    let store = Store::create(&root.join("Original")).unwrap();
    let dest = root.join("Versions/Mix");
    let ready = std::sync::Barrier::new(2);
    std::thread::scope(|threads| {
        let workers = ["Guitar", "Drums"].map(|name| {
            let (store, dest, ready) = (&store, &dest, &ready);
            threads.spawn(move || {
                let mut project = Project::new();
                project.tracks.push(Track::new(name));
                ready.wait();
                store.copy_to(dest, &project).map(|_| project)
            })
        });
        let winners: Vec<_> = workers.into_iter().filter_map(|worker| worker.join().unwrap().ok()).collect();
        assert_eq!(winners.len(), 1);
        assert_eq!(Store::open(&dest).unwrap().1, winners[0]);
    });
}

#[test]
fn a_recording_that_cannot_be_linked_is_referred_to_and_never_copied() {
    let root = scratch("copy-refer").join("Song");
    let store = Store::create(&root).unwrap();
    let project = sample(&store);
    store.save(&project).unwrap();
    // The file of the recording is not there to link.
    let (copy, copied) = store.copy_to_sibling(&project).unwrap();
    assert_eq!(copied, Copied { linked: 0, referred: 1 });
    let (opened, read) = Store::open(copy.dir()).unwrap();
    assert_eq!(opened.resolve(&read.sources[0].path), store.audio_dir().join("Guitar 1.wav"));
    assert!(fs::read_dir(copy.audio_dir()).unwrap().next().is_none());
}

#[test]
fn a_copy_keeps_frozen_tracks_frozen_with_their_files_linked() {
    let root = scratch("copy-frozen").join("Song");
    let store = Store::create(&root).unwrap();
    let mut project = sample(&store);
    let id = SourceId::new();
    let guitar = project.tracks[0].id;
    let props = TrackProps { freeze: Some(Freeze::new(id, "k")), ..project.track(guitar).unwrap().props.clone() };
    Op::SetTrack { id: guitar, props }.apply(&mut project).unwrap();
    fs::create_dir_all(store.freeze_dir()).unwrap();
    fs::write(store.freeze_dir().join(format!("{id}.wav")), b"frozen").unwrap();
    // A file no frozen track plays is left behind.
    fs::write(store.freeze_dir().join("old.wav"), b"old").unwrap();
    store.save(&project).unwrap();
    let (copy, _) = store.copy_to_sibling(&project).unwrap();
    let file = copy.freeze_dir().join(format!("{id}.wav"));
    assert_eq!(fs::read(&file).unwrap(), b"frozen");
    assert!(!copy.freeze_dir().join("old.wav").exists());
    let (_, read) = Store::open(copy.dir()).unwrap();
    assert_eq!(read.track(guitar).unwrap().props.freeze.as_ref().map(|f| f.id), Some(id));
}

#[test]
fn an_idea_moved_to_its_place_takes_everything_and_its_document_is_named_after_it() {
    let root = scratch("move-idea");
    let idea = Store::create(&new_idea_dir(&root.join("Ideas"))).unwrap();
    let project = sample(&idea);
    idea.save(&project).unwrap();
    fs::write(idea.audio_dir().join("Guitar 1.wav"), b"riff").unwrap();
    fs::create_dir_all(idea.view_file().parent().unwrap()).unwrap();
    fs::write(idea.view_file(), "{}").unwrap();
    let to = root.join("Songs").join("Night Bus");
    let moved = idea.move_to(&to).unwrap();
    assert_eq!(moved.dir(), to.as_path());
    assert!(!idea.dir().exists(), "nothing is left among the ideas");
    assert_eq!(
        fs::read_dir(moved.dir()).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "moody")).count(),
        1
    );
    let (reopened, read) = Store::open(&to).unwrap();
    assert_eq!((reopened.document(), read), (to.join("Night Bus.moody"), project));
    assert_eq!(fs::read(moved.audio_dir().join("Guitar 1.wav")).unwrap(), b"riff");
    assert!(moved.view_file().is_file());

    // A place that is taken is refused, and the project stays where it was.
    let other = Store::create(&root.join("Taken")).unwrap();
    assert!(moved.move_to(other.dir()).unwrap_err().0.contains("there already"));
    assert!(Store::is_project(moved.dir()));
}
