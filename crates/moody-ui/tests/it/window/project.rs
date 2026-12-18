//! Opening, saving and reopening: ideas, missing files, the journal and locked projects;
//! a new project, Open…, the recent projects and an idea given its place.

use super::*;
use serde_json::json;
use std::path::{Path, PathBuf};

#[test]
fn an_idea_saves_itself_and_opens_again_with_its_waveforms() {
    let home = scratch("idea-home");
    let mut rig = Rig::new("idea");
    assert!(rig.app.store().is_none(), "nothing is written before there is something to keep");
    rig.wait(0.5);
    assert!(rig.app.store().is_none() && rig.app.session().dirty());
    rig.wait(1.0);
    let store = rig.app.store().expect("a second after the last change the idea is saved").clone();
    assert_eq!(store.dir().parent(), Some(home.join("Ideas").as_path()));
    assert!(store.name().starts_with("Idea 20") && store.document().is_file() && !rig.app.session().dirty());

    // An edit is saved too, into the same folder; a drag only once it has ended.
    let from = rig.at(2.0, 0, 0.6);
    rig.press(from, CMD);
    rig.move_to(from + vec2(60.0, 0.0), CMD);
    rig.wait(2.0);
    assert!(rig.app.session().dirty(), "half a drag is not saved");
    rig.release(from + vec2(60.0, 0.0), CMD);
    rig.wait(1.5);
    assert!(!rig.app.session().dirty());
    assert_eq!(std::fs::read_dir(home.join("Ideas")).unwrap().count(), 1);
    let saved = rig.app.session().project().clone();
    assert_eq!(saved.all_tracks()[0].items().next().unwrap().start, 1.0);

    // Peaks were cached under the content hash; both files have the same content.
    let cached: Vec<_> = std::fs::read_dir(home.join("Cache/peaks")).unwrap().flatten().collect();
    assert_eq!(cached.len(), 1);
    assert_eq!(cached[0].file_name().to_string_lossy(), format!("{}.peaks", saved.sources[0].hash));
    assert_eq!(saved.sources[0].hash, saved.sources[1].hash);

    // A second window opens the folder: the same project, with its audio and waveforms.
    let reopened = Rig::open("idea", vec![store.dir().to_path_buf()]);
    assert_eq!(reopened.app.session().project(), &saved);
    assert_eq!(reopened.app.store(), Some(&store));
    assert!(reopened.vertices > 800, "only {} waveform vertices after reopening", reopened.vertices);
    assert!(!reopened.app.session().dirty());
    // And its undo history, kept with it (#history).
    assert_eq!(reopened.app.session().undo_titles(), rig.app.session().undo_titles());
}

#[test]
fn a_missing_file_is_reported_and_the_rest_still_opens() {
    let mut rig = Rig::new("missing");
    rig.app.write();
    let store = rig.app.store().unwrap().clone();
    std::fs::remove_file(wav("missing-two.wav")).unwrap();
    let options = Options {
        paths: vec![store.document()],
        started: Instant::now(),
        audio: false,
        simulated: None,
        ideas_dir: scratch("missing-ideas"),
        cache_dir: scratch("missing-cache"),
        machine_path: scratch("missing-cache").join("settings.json"),
        settings_path: scratch("missing-cache").join("settings.toml"),
        themes_dir: scratch("missing-cache").join("themes"),
        keymap_path: scratch("missing-cache").join("keymap.toml"),
        plugin_dirs: Vec::new(),
        finder: false,
        title_bar: false,
        assistant: Some(crate::rig::stand_in()),
        reports: None,
        updates: None,
    };
    let mut reopened = Rig::with_app("missing-reopened", App::new(options));
    for _ in 0..500 {
        reopened.frame(vec![], NONE);
        if reopened.app.loading() == 0 && reopened.app.session().project().all_tracks().len() == 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    reopened.frame(vec![], NONE);
    assert_eq!(reopened.app.session().project().all_tracks().len(), 2);
    assert!(reopened.app.message().contains("missing-two.wav"), "{}", reopened.app.message());
    assert!(reopened.vertices > 400, "the file that is there still shows its waveform");
}

#[test]
fn edits_made_just_before_a_crash_come_back_and_are_saved() {
    let mut rig = Rig::new("crash");
    rig.wait(1.5);
    let store = rig.app.store().expect("the idea is saved").clone();
    let journal = store.dir().join(".moody").join("journal");
    assert_eq!(std::fs::read_to_string(&journal).unwrap().lines().count(), 1, "a saved document has an empty journal");

    let from = rig.at(2.0, 0, 0.6);
    rig.drag(from, from + vec2(60.0, 0.0), CMD);
    rig.wait(0.2);
    assert!(rig.app.session().dirty(), "not saved yet");
    let edited = rig.app.session().project().clone();
    assert_ne!(rig.items(0)[0].start, 0.0);
    assert_eq!(std::fs::read_to_string(&journal).unwrap().lines().count(), 2);
    // The app is dropped without `on_exit`, as a crash would.
    drop(rig);
    assert_ne!(moody_core::Store::open(store.dir()).unwrap().1, edited, "the document on disk is the old one");

    let reopened = Rig::open("crash", vec![store.dir().to_path_buf()]);
    assert_eq!(reopened.app.session().project(), &edited);
    assert_eq!(reopened.app.message(), "Recovered 1 change from before the crash");
    assert!(!reopened.app.session().dirty());
    assert_eq!(moody_core::Store::open(store.dir()).unwrap().1, edited);
    assert_eq!(std::fs::read_to_string(&journal).unwrap().lines().count(), 1);
}

#[test]
fn a_journal_that_cannot_be_written_is_reported_and_tried_again_at_the_next_save() {
    let mut rig = Rig::new("journal-error");
    rig.wait(1.5);
    let store = rig.app.store().unwrap().clone();
    let moody = store.dir().join(".moody");
    std::fs::remove_dir_all(&moody).unwrap();
    // A file where the folder was: the journal cannot be written, and neither started.
    std::fs::write(&moody, "").unwrap();
    let from = rig.at(2.0, 0, 0.6);
    rig.drag(from, from + vec2(60.0, 0.0), CMD);
    // The open file still takes the entry; it is the next journal that cannot be started.
    rig.wait(1.5);
    assert!(!rig.app.session().dirty(), "the app saves all the same");
    assert!(rig.app.message().starts_with("no crash journal"), "{}", rig.app.message());
    std::fs::remove_file(&moody).unwrap();
    let from = rig.at(2.0, 1, 0.6);
    rig.drag(from, from + vec2(60.0, 0.0), CMD);
    rig.wait(1.5);
    assert!(moody.join("journal").is_file(), "the next save started a journal again");
}

#[test]
fn zoom_and_scroll_are_kept_with_the_project_and_deleting_moody_loses_only_them() {
    let mut rig = Rig::new("view");
    rig.wait(1.5);
    let store = rig.app.store().unwrap().clone();
    // Zooming at the right end of the content moves the scroll as well.
    let p = rig.at(3.5, 0, 0.5);
    rig.move_to(p, NONE);
    rig.frame(vec![Event::Zoom(3.0)], NONE);
    let before = rig.app.layout();
    assert!(before.pps > 100.0 && before.scroll_t > 0.0);
    rig.wait(0.5);
    assert!(!store.view_file().exists(), "not written while it has only just changed");
    rig.wait(1.0);
    assert!(store.view_file().is_file());

    let reopened = Rig::open("view", vec![store.dir().to_path_buf()]);
    let after = reopened.app.layout();
    assert_eq!((after.pps, after.scroll_t, after.track_h), (before.pps, before.scroll_t, before.track_h));
    drop(reopened);

    // Garbage is ignored; without the folder the project is as it was.
    std::fs::write(store.view_file(), "{\"pps\": -4}").unwrap();
    let ignored = Rig::open("view", vec![store.dir().to_path_buf()]);
    assert_eq!(ignored.app.message(), "");
    drop(ignored);
    std::fs::remove_dir_all(store.dir().join(".moody")).unwrap();
    let bare = Rig::open("view", vec![store.dir().to_path_buf()]);
    assert_ne!(bare.app.layout().pps, before.pps);
    assert_eq!(bare.tracks().len(), 2);
}

#[cfg(unix)]
#[test]
fn the_range_and_the_loop_are_kept_with_the_project() {
    let mut rig = Rig::new("view-range");
    rig.wait(1.5);
    let store = rig.app.store().unwrap().clone();
    rig.app.session_mut().view_mut().range = Some((1.0, 3.0));
    rig.key(Key::L, NONE);
    assert!(rig.app.looping(), "{}", rig.app.message());
    rig.wait(1.5);
    let reopened = Rig::open("view-range", vec![store.dir().to_path_buf()]);
    assert_eq!(range(&reopened), Some((1.0, 3.0)));
    assert!(reopened.app.looping());
}

#[test]
fn a_project_open_in_another_process_is_read_only() {
    let mut first = Rig::new("read-only");
    first.wait(1.5);
    let store = first.app.store().expect("saved after a second").clone();
    assert!(store.lock_file().is_file(), "an open project is locked");
    assert!(first.app.read_only().is_none());
    drop(first);
    assert!(!store.lock_file().exists(), "closing the window releases the lock");

    // Another Moody, a different process, has it open.
    let mut other = std::process::Command::new("sleep").arg("60").spawn().unwrap();
    let host = moody_core::host_name();
    let lock = format!("{{\"pid\":{},\"host\":\"{host}\",\"time\":1}}\n", other.id());
    std::fs::create_dir_all(store.lock_file().parent().unwrap()).unwrap();
    std::fs::write(store.lock_file(), &lock).unwrap();
    let on_disk = |name: &str| std::fs::read(store.dir().join(name)).ok();
    let document = std::fs::read(store.document()).unwrap();
    let journal = on_disk(".moody/journal");
    let _ = std::fs::remove_file(store.view_file());

    let mut rig = Rig::open("read-only", vec![store.dir().to_path_buf()]);
    assert!(rig.app.read_only().unwrap().starts_with(&format!("Read-only: open in another Moody (pid {}", other.id())));
    // Edits work in memory ...
    let from = rig.at(2.0, 0, 0.6);
    rig.press(from, CMD);
    rig.move_to(from + vec2(60.0, 0.0), CMD);
    rig.release(from + vec2(60.0, 0.0), CMD);
    assert!(rig.app.session().dirty());
    let moved = rig.app.session().project().all_tracks()[0].items().next().unwrap().start;
    assert_eq!(moved, 1.0);
    // ... but nothing reaches the folder, however long they wait.
    rig.wait(5.0);
    rig.key(Key::S, CMD);
    rig.wait(5.0);
    assert!(rig.app.session().dirty());
    assert_eq!(std::fs::read(store.document()).unwrap(), document);
    assert_eq!(on_disk(".moody/journal"), journal);
    assert!(!store.view_file().exists());
    assert_eq!(std::fs::read_to_string(store.lock_file()).unwrap(), lock, "the other's lock is left alone");
    // Recording is refused.
    rig.key(Key::R, NONE);
    assert!(rig.app.message().contains("read-only"), "{}", rig.app.message());
    assert_eq!(std::fs::read_dir(store.audio_dir()).map_or(0, |d| d.count()), 0);
    assert!(rig.app.read_only().is_some(), "the notice stays");
    drop(rig);
    assert_eq!(std::fs::read_to_string(store.lock_file()).unwrap(), lock);

    // Once that process is gone, the lock is stale and the project opens as usual.
    other.kill().unwrap();
    other.wait().unwrap();
    let rig = Rig::open("read-only", vec![store.dir().to_path_buf()]);
    assert!(rig.app.read_only().is_none());
    assert!(std::fs::read_to_string(store.lock_file()).unwrap().contains(&std::process::id().to_string()));
}

#[cfg(unix)]
#[test]
fn a_locked_project_offers_a_copy_that_opens_editable_and_leaves_the_original_alone() {
    let mut first = Rig::new("open-copy");
    first.wait(1.5);
    let store = first.app.store().expect("saved after a second").clone();
    assert!(!in_file_menu(&first), "not offered when nothing holds the project");
    drop(first);
    let mut other = std::process::Command::new("sleep").arg("60").spawn().unwrap();
    let lock = format!("{{\"pid\":{},\"host\":\"{}\",\"time\":1}}\n", other.id(), moody_core::host_name());
    std::fs::create_dir_all(store.lock_file().parent().unwrap()).unwrap();
    std::fs::write(store.lock_file(), &lock).unwrap();
    let document = std::fs::read(store.document()).unwrap();

    let mut rig = Rig::open("open-copy", vec![store.dir().to_path_buf()]);
    assert!(rig.app.read_only().unwrap().contains("Open a copy"), "the notice says what to do");
    assert!(in_file_menu(&rig), "it is in the File menu");
    rig.key(Key::K, CMD);
    assert!(rig.app.palette().unwrap().contains(&"project.open_copy"), "and in the palette");
    rig.key(Key::Escape, NONE);
    // A change made while read-only goes with the copy.
    let from = rig.at(2.0, 0, 0.6);
    rig.drag(from, from + vec2(60.0, 0.0), CMD);
    let moved = rig.items(0)[0].start;
    assert_eq!(moved, 1.0);
    let items: Vec<_> = rig.tracks().iter().flat_map(|t| t.items().map(|i| (i.start, i.len))).collect();

    rig.app.run_menu("project.open_copy");
    rig.frame(vec![], NONE);
    let copy = rig.app.store().unwrap().clone();
    assert_eq!(copy.dir(), store.dir().parent().unwrap().join(format!("{} copy", store.name())));
    assert!(rig.app.read_only().is_none(), "the copy is editable");
    assert!(rig.app.message().starts_with("Opened a copy"), "{}", rig.app.message());
    assert!(rig.app.message().contains("none copied"), "{}", rig.app.message());
    let now: Vec<_> = rig.tracks().iter().flat_map(|t| t.items().map(|i| (i.start, i.len))).collect();
    assert_eq!(now, items, "the same items, with the change");
    assert!(copy.lock_file().is_file(), "with a lock of its own");
    assert_eq!(std::fs::read_to_string(store.lock_file()).unwrap(), lock, "the other's lock is left alone");
    assert_eq!(std::fs::read(store.document()).unwrap(), document, "the original is as it was");
    assert!(!in_file_menu(&rig));

    // Edits are saved to the copy now.
    rig.wait(1.0);
    let from = rig.at(2.0, 0, 0.6);
    rig.drag(from, from + vec2(60.0, 0.0), CMD);
    rig.wait(5.0);
    let (_, saved) = moody_core::Store::open(copy.dir()).unwrap();
    assert_ne!(saved.all_tracks()[0].items().next().unwrap().start, moved, "the edit reached the copy");
    assert_eq!(std::fs::read(store.document()).unwrap(), document);
    other.kill().unwrap();
    other.wait().unwrap();
}

/// The folder as the file system has it.
fn real(dir: &Path) -> PathBuf {
    moody_core::canonical(dir).unwrap()
}

#[test]
fn a_new_project_takes_the_place_of_the_last_which_is_saved_first_and_offered_as_recent() {
    let mut rig = Rig::new("new-project");
    rig.wait(1.5);
    let idea = rig.app.store().expect("saved after a second").clone();
    // An edit not saved yet is saved before the new project takes its place.
    let from = rig.at(2.0, 0, 0.6);
    rig.drag(from, from + vec2(60.0, 0.0), CMD);
    rig.app.run_menu("project.new");
    // One frame: the title is sent once, and a frame after it holds no command.
    rig.frame(vec![], NONE);
    let commands = rig.output.viewport_output.values().flat_map(|v| v.commands.iter());
    let title =
        commands.filter_map(|c| if let egui::ViewportCommand::Title(t) = c { Some(t.as_str()) } else { None }).next_back();
    assert_eq!(title, Some("Moody"), "the window no longer carries the other's name");
    assert!(rig.tracks().is_empty() && rig.app.store().is_none(), "an empty idea with no folder yet");
    assert!(rig.app.session().undo_title().is_none(), "with no undo steps of the other");
    let (_, saved) = moody_core::Store::open(idea.dir()).unwrap();
    assert_eq!(saved.all_tracks()[0].items().next().unwrap().start, 1.0, "the edit was saved first");

    // It gets a folder of its own among the ideas once there is something in it.
    rig.key(Key::T, CMD);
    rig.wait(1.5);
    let second = rig.app.store().expect("saved after a second").clone();
    assert_ne!(real(second.dir()), real(idea.dir()));

    // The recent projects but the one open, in the palette: type, Enter, open.
    rig.key(Key::O, CMD | SHIFT);
    assert_eq!(rig.app.palette_choices(), Some(vec![idea.name()]));
    assert_eq!(rig.app.palette_notes(), Some(vec!["an idea".to_string()]));
    rig.text("idea");
    rig.key(Key::Enter, NONE);
    rig.settle();
    assert_eq!(real(rig.app.store().unwrap().dir()), real(idea.dir()));
    assert_eq!(rig.tracks().len(), 2);
    rig.key(Key::O, CMD | SHIFT);
    assert_eq!(rig.app.palette_choices(), Some(vec![second.name()]), "the latest first, the open one left out");
    rig.key(Key::Escape, NONE);
    rig.key(Key::K, CMD);
    rig.text("open recent");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.palette_choices(), Some(vec![second.name()]), "from the palette's search as well");
    rig.key(Key::Escape, NONE);

    // Open… by its path, the folder or the document; one that holds no project is refused.
    rig.app.run_menu_with("project.open", json!({ "path": second.document() }));
    assert_eq!(real(rig.app.store().unwrap().dir()), real(second.dir()));
    rig.app.run_menu_with("project.open", json!({ "path": second.audio_dir() }));
    assert!(rig.app.message().ends_with("holds no project"), "{}", rig.app.message());
    rig.app.run_menu_with("project.open", json!({ "path": second.dir() }));
    assert!(rig.app.message().ends_with("is open already"), "{}", rig.app.message());
    rig.key(Key::O, CMD);
    assert!(rig.app.message().starts_with("name the project to open"), "with no chooser: {}", rig.app.message());
}

#[test]
fn saving_an_idea_moves_it_with_its_recordings_to_the_place_it_is_given_and_keeps_its_undo_steps() {
    let songs = scratch("place-idea-songs");
    let mut rig = Rig::new("place-idea");
    rig.wait(1.5);
    let idea = rig.app.store().expect("saved after a second").clone();
    std::fs::write(idea.audio_dir().join("Guitar 1.wav"), b"riff").unwrap();
    let from = rig.at(2.0, 0, 0.6);
    rig.drag(from, from + vec2(60.0, 0.0), CMD);

    // With no chooser to ask with, Save says what it needs and the idea stays an idea.
    rig.key(Key::S, CMD);
    assert!(rig.app.message().contains("until it is given a place"), "{}", rig.app.message());
    // With a name suggested, as worktrees get them, beside the last project with a place.
    let suggested = PathBuf::from(rig.app.message().rsplit(", ").next().unwrap());
    let name = suggested.file_name().unwrap().to_string_lossy().to_string();
    let (adjective, who) = name.split_once('-').expect("an adjective and a name");
    assert!(adjective.chars().chain(who.chars()).all(|c| c.is_ascii_lowercase()), "{name}");
    assert!(!suggested.exists());
    assert_eq!(rig.app.store(), Some(&idea));
    assert!(!rig.app.session().dirty(), "saved among the ideas all the same");

    let to = songs.join("Night Bus");
    rig.app.run_menu_with("project.save", json!({ "path": to }));
    let placed = rig.app.store().unwrap().clone();
    assert_eq!((placed.dir(), placed.name()), (to.as_path(), "Night Bus".to_string()));
    assert_eq!(
        rig.app.message(),
        format!("Saved as Night Bus, in {}", songs.display().to_string().replace(&std::env::var("HOME").unwrap(), "~"))
    );
    assert!(!idea.dir().exists(), "nothing is left among the ideas");
    assert!(placed.document().is_file() && placed.lock_file().is_file());
    assert_eq!(std::fs::read(placed.audio_dir().join("Guitar 1.wav")).unwrap(), b"riff");
    assert!(!rig.app.session().dirty() && rig.tracks().len() == 2);

    // The undo steps stay, and what is done after is saved in the new place.
    rig.key(Key::Z, CMD);
    rig.wait(1.5);
    let (_, saved) = moody_core::Store::open(&to).unwrap();
    assert_eq!(saved.all_tracks()[0].items().next().unwrap().start, 0.0, "the move was undone and saved there");

    // It has its place: Save only saves, and is not moved again.
    rig.app.run_menu_with("project.save", json!({ "path": songs.join("Elsewhere") }));
    assert!(rig.app.message().ends_with("has its place already"), "{}", rig.app.message());
    rig.key(Key::S, CMD);
    assert_eq!(rig.app.store(), Some(&placed));

    // Among the recent projects under its new place, not the old one.
    rig.key(Key::N, CMD);
    rig.key(Key::O, CMD | SHIFT);
    assert_eq!(rig.app.palette_choices(), Some(vec!["Night Bus".to_string()]));
    assert!(rig.app.palette_notes().unwrap()[0].ends_with("place-idea-songs"), "{:?}", rig.app.palette_notes());
    rig.key(Key::Escape, NONE);

    // A new idea given a place before it had a folder gets one there.
    rig.key(Key::T, CMD);
    rig.app.run_menu_with("project.save", json!({ "path": songs.join("Blank") }));
    assert_eq!(rig.app.store().unwrap().dir(), songs.join("Blank"));
    assert!(rig.app.store().unwrap().document().is_file());
    rig.app.run_menu_with("project.new", json!({}));
    rig.app.run_menu_with("project.save", json!({ "path": to }));
    assert!(rig.app.message().ends_with("is there already"), "{}", rig.app.message());
}

#[test]
fn a_start_without_a_project_gives_what_the_setting_says() {
    let test = "start-with";
    let mut rig = Rig::new(test);
    rig.wait(1.5);
    let idea = rig.app.store().expect("saved after a second").clone();
    drop(rig);
    let settings = Rig::home(test).join("settings.toml");

    let rig = Rig::restart(test, vec![]);
    assert!(rig.app.store().is_none() && rig.tracks().is_empty(), "a new idea, as before");
    drop(rig);

    std::fs::write(&settings, "start_with = \"last\"\n").unwrap();
    let rig = Rig::restart(test, vec![]);
    assert_eq!(real(rig.app.store().expect("the project of last time").dir()), real(idea.dir()));
    assert_eq!(rig.tracks().len(), 2);
    drop(rig);

    std::fs::write(&settings, "start_with = \"recent\"\n").unwrap();
    let mut rig = Rig::restart(test, vec![]);
    assert_eq!(rig.app.palette_choices(), Some(vec![idea.name()]), "the recent ones to choose from");
    assert_eq!(rig.app.palette_note(), "Open a recent project, or Escape for a new idea");
    rig.key(Key::Escape, NONE);
    assert!(rig.app.palette().is_none() && rig.app.store().is_none(), "over a new idea");
    let _ = std::fs::remove_file(&settings);
}

#[test]
fn a_start_with_the_project_of_last_time_gone_opens_the_latest_still_there_and_says_so() {
    let test = "start-with-gone";
    let mut rig = Rig::new(test);
    rig.wait(1.5);
    let older = rig.app.store().expect("saved after a second").clone();
    drop(rig);
    let mut rig = Rig::restart(test, vec![]);
    rig.key(Key::T, CMD);
    rig.wait(1.5);
    let latest = rig.app.store().expect("a second idea, saved").clone();
    assert_ne!(real(latest.dir()), real(older.dir()));
    drop(rig);
    let settings = Rig::home(test).join("settings.toml");
    std::fs::write(&settings, "start_with = \"last\"\n").unwrap();
    std::fs::remove_dir_all(latest.dir()).unwrap();

    let rig = Rig::restart(test, vec![]);
    assert_eq!(real(rig.app.store().expect("the latest still there").dir()), real(older.dir()));
    let said = rig.app.message();
    assert!(said.starts_with(&format!("{} is no longer in", latest.name())), "{said}");
    assert!(said.ends_with(&format!("opened {} instead", older.name())), "{said}");
    drop(rig);

    let rig = Rig::restart(test, vec![]);
    assert_eq!(real(rig.app.store().unwrap().dir()), real(older.dir()));
    assert!(rig.app.message().is_empty(), "said once: {}", rig.app.message());
    drop(rig);

    std::fs::remove_dir_all(older.dir()).unwrap();
    let rig = Rig::restart(test, vec![]);
    assert!(rig.app.store().is_none(), "a new idea");
    assert!(rig.app.message().ends_with("a new idea instead"), "{}", rig.app.message());
    let _ = std::fs::remove_file(&settings);
}

#[test]
fn the_tracks_selected_are_kept_with_the_project() {
    let test = "selection-kept";
    let mut rig = Rig::with_tracks(test, &["a", "b", "c"]);
    let ids = rig.track_ids();
    rig.click(rig.header(0, 0.5), NONE);
    rig.click(rig.header(2, 0.5), CMD);
    assert_eq!(rig.app.session().view().selection.tracks, [ids[0], ids[2]].into());
    rig.app.write();
    // The view is written once it has been still for a second.
    rig.wait(0.5);
    rig.wait(1.5);
    let store = rig.app.store().expect("the idea is saved").clone();

    let reopened = Rig::open(&format!("{test}-again"), vec![store.dir().to_path_buf()]);
    assert_eq!(reopened.app.session().view().selection.tracks, [ids[0], ids[2]].into());
}
