//! Templates (`#templates`): saved with the song and the items as ticked, a new song
//! started from one with the tracks ticked, and tracks brought into the open song.

use super::*;
use serde_json::json;

fn run(rig: &mut Rig, id: &str, args: serde_json::Value) {
    rig.app.session_mut().run(id, args).unwrap();
    rig.frame(vec![], NONE);
}

/// The tracks' names without the "<test>-" that `Rig::with_tracks` puts before them.
fn names(rig: &Rig, test: &str) -> Vec<String> {
    let prefix = format!("{test}-");
    rig.track_names().into_iter().map(|n| n.strip_prefix(&prefix).map_or(n.clone(), str::to_string)).collect()
}

/// The open palette's list to tick: its first line, and each row with its tick.
fn ticks(rig: &Rig) -> (String, Vec<(String, bool)>) {
    rig.app.palette_ticks().expect("a list to tick")
}

/// A template of three tracks at 132 bpm, saved from a song with its items, without
/// the palette; the templates folder emptied first.
fn band(test: &str) -> Rig {
    let mut rig = Rig::with_tracks(test, &["Kick", "Bass", "Vocal"]);
    let _ = std::fs::remove_dir_all(rig.app.templates_dir());
    run(&mut rig, "tempo.set", json!({ "bpm": 132.0 }));
    rig.app.run_menu_with("project.save_template", json!({ "name": "Band", "song": "yes", "items": "yes" }));
    assert_eq!(rig.app.message(), "Saved as the template “Band”: 3 tracks, the song, its items");
    rig
}

#[test]
fn saving_a_template_asks_its_name_then_what_it_keeps() {
    let test = "template-save";
    let mut rig = Rig::with_tracks(test, &["Kick", "Bass"]);
    let _ = std::fs::remove_dir_all(rig.app.templates_dir());
    assert!(rig.app.templates().is_empty());
    run(&mut rig, "tempo.set", json!({ "bpm": 96.0 }));
    rig.palette("save as template", &["Band"]);
    let (head, rows) = ticks(&rig);
    assert_eq!(head, "What “Band” keeps · the song");
    let rows: Vec<(&str, bool)> = rows.iter().map(|(n, on)| (n.as_str(), *on)).collect();
    assert_eq!(
        rows,
        [("Tracks, fx and routing", true), ("The song", true), ("Items", false)],
        "the set-up first, items unticked"
    );
    // The set-up stays ticked; the items are ticked with Space.
    rig.text(" ");
    assert!(ticks(&rig).1[0].1, "the set-up is always kept");
    rig.key(Key::ArrowDown, NONE);
    rig.key(Key::ArrowDown, NONE);
    rig.text(" ");
    assert_eq!(ticks(&rig).0, "What “Band” keeps · the song, items");
    rig.key(Key::ArrowUp, NONE);
    rig.text(" ");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.message(), "Saved as the template “Band”: 2 tracks, no song, its items");
    let dir = rig.app.templates_dir().join("Band");
    let (_, saved) = moody_core::Store::open(&dir).unwrap();
    assert_eq!(saved.all_tracks().len(), 2);
    assert_eq!(moody_core::templates::item_count(&saved), 2);
    assert!(!moody_core::templates::has_song(&saved), "96 bpm stayed with the song");
    assert!(rig.app.store().is_some_and(|s| s.dir() != dir), "the song open stays the one open");

    // A name that is taken is asked about once more; Escape keeps the template.
    rig.palette("save as template", &["band"]);
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.palette_choices(), Some(vec!["Replace".to_string()]));
    rig.key(Key::Escape, NONE);
    assert!(rig.app.palette_choices().is_none());
    rig.palette("save as template", &["band"]);
    rig.key(Key::Enter, NONE);
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.message(), "Saved as the template “band”: 2 tracks, the song, no items");
    let (_, saved) = moody_core::Store::open(&dir.with_file_name("band")).unwrap();
    assert_eq!(moody_core::templates::item_count(&saved), 0, "replaced, set-up only");
    assert_eq!(rig.app.templates().len(), 1, "the old spelling went");
    assert_eq!(names(&rig, test), ["Kick", "Bass"]);
}

#[test]
fn a_new_project_starts_from_a_template_with_the_song_and_the_tracks_ticked() {
    let test = "template-new";
    let mut rig = band(test);
    // ⌘N asks now: Empty first, then the templates with what each holds.
    rig.key(Key::N, CMD);
    assert_eq!(rig.app.palette_choices(), Some(vec!["Empty".to_string(), "Band".to_string()]));
    assert_eq!(rig.app.palette_notes().unwrap()[1], "3 tracks · 132 bpm · 4/4 · with items");
    rig.key(Key::ArrowDown, NONE);
    rig.key(Key::Enter, NONE);
    let (head, rows) = ticks(&rig);
    assert_eq!(head, "Start with · the song, 3 of 3 tracks");
    assert_eq!(rows.len(), 4);
    assert!(rows.iter().all(|(_, on)| *on), "all ticked");
    // ⌘A unticks the tracks, not the song; a click ticks a row; typing narrows.
    rig.key(Key::A, CMD);
    assert_eq!(ticks(&rig).0, "Start with · the song, 0 of 3 tracks");
    let rows = rig.app.palette_rows();
    rig.click(rows[1].center(), NONE);
    rig.text("voc");
    assert_eq!(ticks(&rig).1.len(), 1);
    rig.text(" ");
    assert_eq!(ticks(&rig).0, "Start with · the song, 2 of 3 tracks");
    // Escape goes back to the templates; Enter there asks the tracks again.
    rig.key(Key::Escape, NONE);
    assert_eq!(rig.app.palette_choices().map(|c| c.len()), Some(2));
    rig.key(Key::Escape, NONE);

    rig.app.run_menu_with("project.new", json!({ "template": "Band" }));
    let ids: Vec<String> = ticks(&rig).1.iter().map(|(n, _)| n.clone()).collect();
    assert_eq!(ids.len(), 4);
    rig.key(Key::A, CMD);
    rig.key(Key::ArrowDown, NONE);
    rig.text(" ");
    rig.key(Key::ArrowDown, NONE);
    rig.key(Key::ArrowDown, NONE);
    rig.text(" ");
    rig.key(Key::Enter, NONE);
    rig.settle();
    assert_eq!(rig.app.message(), "A new idea from “Band”: 2 of 3 tracks, its song");
    assert_eq!(names(&rig, test), ["Kick", "Vocal"]);
    let store = rig.app.store().expect("a folder among the ideas").clone();
    assert!(store.dir().starts_with(moody_core::canonical(&rig.app.templates_dir().with_file_name("Ideas")).unwrap()));
    assert_eq!(rig.app.session().project().props.tempo.bpm_at(0.0), 132.0, "the song came");
    assert_eq!(rig.tracks().iter().map(|t| t.items().count()).sum::<usize>(), 2, "the items came");
    assert!(rig.app.session().undo_title().is_none(), "nothing to undo in a new song");

    // Without the song: 120 bpm as a new project has it.
    rig.app.run_menu_with("project.new", json!({ "template": "Band", "tracks": "all", "song": "no" }));
    rig.settle();
    assert_eq!(names(&rig, test), ["Kick", "Bass", "Vocal"]);
    assert_eq!(rig.app.session().project().props.tempo.bpm_at(0.0), 120.0);

    // Empty is a new idea, as ever; the template opens to be changed.
    rig.app.run_menu_with("project.new", json!({ "template": "-" }));
    assert!(rig.tracks().is_empty());
    rig.app.run_menu_with("project.open_template", json!({ "name": "band" }));
    assert_eq!(rig.app.store().unwrap().dir(), rig.app.templates_dir().join("Band"));
}

#[test]
fn tracks_are_imported_from_a_template_below_the_selection_as_one_undo_step() {
    let test = "template-import";
    let mut rig = band(test);
    // Another song of two tracks, the first selected.
    rig.app.run_menu_with("project.new", json!({ "template": "-" }));
    rig.key(Key::T, CMD);
    rig.key(Key::T, CMD);
    let ids = rig.track_ids();
    rig.app.session_mut().view_mut().selection.tracks = [ids[0]].into();
    rig.app.run_menu("track.import");
    assert_eq!(rig.app.palette_choices().unwrap()[0], "Band");
    rig.key(Key::Enter, NONE);
    let (head, rows) = ticks(&rig);
    assert_eq!(head, "Tracks to import · 0 of 3 tracks");
    assert_eq!(rows.first().map(|r| r.0.as_str()), Some("Its song"));
    assert_eq!(rows.last().map(|r| (r.0.as_str(), r.1)), Some(("With their items", false)), "unticked from a template");
    rig.key(Key::Enter, NONE);
    assert!(rig.app.palette_note().starts_with("Tick something first"), "{}", rig.app.palette_note());
    rig.text("vocal");
    rig.text(" ");
    rig.key(Key::Enter, NONE);
    assert!(rig.app.message().starts_with("Imported a track from “Band”"), "{}", rig.app.message());
    assert_eq!(names(&rig, test), ["Track 1", "Vocal", "Track 2"], "below the selected track");
    assert_eq!(rig.tracks()[1].items().count(), 0, "set-up only");
    assert_eq!(rig.app.session().project().props.tempo.bpm_at(0.0), 120.0, "this song's tempo stays");
    rig.key(Key::Z, CMD);
    assert_eq!(names(&rig, test), ["Track 1", "Track 2"], "one undo step");

    // With their items and the song: the recordings are copied into this song's folder.
    rig.app.run_menu_with("track.import", json!({ "from": "Band", "tracks": "", "items": "" }));
    rig.key(Key::Escape, NONE);
    let template = moody_core::Store::open(&rig.app.templates_dir().join("Band")).unwrap().1;
    let bass = template.all_tracks().into_iter().find(|t| t.props.name.ends_with("Bass")).unwrap().id;
    rig.app.run_menu_with("track.import", json!({ "from": "Band", "tracks": bass.to_string(), "items": "yes", "song": "yes" }));
    assert!(rig.app.message().starts_with("Imported a track from “Band” with its song"), "{}", rig.app.message());
    rig.settle();
    let here = rig.app.store().unwrap().clone();
    let source = &rig.app.session().project().sources[0];
    assert!(!std::path::Path::new(&source.path).is_absolute(), "inside this song's folder: {}", source.path);
    assert!(here.resolve(&source.path).is_file());
    assert_eq!(rig.app.session().project().props.tempo.bpm_at(0.0), 132.0);
}

#[test]
fn a_start_without_a_project_begins_from_the_template_the_settings_name() {
    let test = "template-start";
    let mut rig = band(test);
    // Chosen in the settings window from the templates there are, after "Ask which".
    rig.key(Key::Comma, CMD);
    rig.settings_show("Files");
    assert_eq!(rig.settings_row("start_template").value, "Ask which");
    rig.click(rig.settings_row("start_template").control.center(), NONE);
    let offered: Vec<String> = rig.app.settings_layout().unwrap().menu.iter().map(|(_, said)| said.clone()).collect();
    assert_eq!(offered, ["Ask which", "Band"]);
    rig.key(Key::Escape, NONE);
    rig.settings_choose("start_template", "Band");
    let row = rig.settings_row("start_template");
    assert!(row.value == "Band" && row.changed && row.reset.is_some());
    let settings = Rig::home(test).join("settings.toml");
    assert!(std::fs::read_to_string(&settings).unwrap().contains("start_template = \"Band\""));
    drop(rig);

    // Without "template" as the start, the template waits.
    let rig = Rig::restart(test, vec![]);
    assert!(rig.app.store().is_none() && rig.tracks().is_empty(), "a new idea");
    drop(rig);

    // With it: every track and the song, asking nothing.
    std::fs::write(&settings, "start_with = \"template\"\nstart_template = \"band\"\n").unwrap();
    let mut rig = Rig::restart(test, vec![]);
    rig.settle();
    assert!(rig.app.palette().is_none(), "nothing asked");
    assert_eq!(rig.app.message(), "A new idea from “Band”: 3 of 3 tracks, its song");
    assert_eq!(names(&rig, test), ["Kick", "Bass", "Vocal"]);
    assert_eq!(rig.app.session().project().props.tempo.bpm_at(0.0), 132.0);
    drop(rig);

    // None named asks, as ⌘N does.
    std::fs::write(&settings, "start_with = \"template\"\n").unwrap();
    let mut rig = Rig::restart(test, vec![]);
    assert_eq!(rig.app.palette_choices(), Some(vec!["Empty".to_string(), "Band".to_string()]));
    rig.key(Key::Escape, NONE);
    drop(rig);

    // One that has gone is a new idea, and said.
    std::fs::write(&settings, "start_with = \"template\"\nstart_template = \"Duo\"\n").unwrap();
    let rig = Rig::restart(test, vec![]);
    assert!(rig.tracks().is_empty());
    assert!(rig.app.message().starts_with("The template “Duo” is no longer in"), "{}", rig.app.message());
    assert!(rig.app.message().ends_with(": a new idea instead"), "{}", rig.app.message());
    let templates = rig.app.templates_dir();
    drop(rig);
    std::fs::remove_dir_all(templates).unwrap();
    let rig = Rig::restart(test, vec![]);
    assert_eq!(rig.app.message(), "There are no templates yet: a new idea instead");
    drop(rig);
    let _ = std::fs::remove_file(&settings);
}
