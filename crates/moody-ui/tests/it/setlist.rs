//! A MIDI file inserted as new time (I-7): the setlist case, a song put in between two
//! others. Everything from the place on moves later by the file's length, rounded up to
//! whole bars or exact, and the file's tempo and signatures hold in its stretch only.

use crate::rig::*;
use eframe::egui::Key;
use moody_engine::render::smf::{Part, Song};
use moody_model::{Clip, Item, Note, Op, PPQ, Section};
use serde_json::json;
use std::path::{Path, PathBuf};

/// Writes "{name}.mid": one track with a note on its second beat, `ticks` long.
fn song_file(test: &str, name: &str, tempo: &[(i64, f64)], signature: Option<(u32, u32)>, ticks: i64) -> PathBuf {
    let file = scratch(&format!("{test}-{name}")).join(format!("{name}.mid"));
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let song = Song {
        tempo: tempo.to_vec(),
        signatures: signature.map(|(n, unit)| (0, n, unit)).into_iter().collect(),
        tracks: vec![Part { name: "".into(), clip: Clip::new(vec![Note::new(PPQ, PPQ / 2, 60, 100)], vec![]) }],
        len: ticks,
        ..Song::default()
    };
    std::fs::write(&file, song.to_bytes()).unwrap();
    file
}

fn import(rig: &mut Rig, files: &[&Path], at: f64, tempo: Option<&str>) {
    let paths: Vec<String> = files.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    let mut args = json!({ "paths": paths.join("\n"), "at": at, "track": "none" });
    if let Some(tempo) = tempo {
        args["tempo"] = json!(tempo);
    }
    rig.app.run_menu_with("project.import", args);
    rig.frame(vec![], NONE);
}

/// The items of the track called `name`.
fn items_of(rig: &Rig, name: &str) -> Vec<Item> {
    let track = rig.tracks().into_iter().find(|t| t.props.name == name).unwrap_or_else(|| panic!("no track {name}"));
    track.lanes[0].items.clone()
}

fn points(rig: &Rig) -> Vec<(f64, f64)> {
    rig.tempo().points().iter().map(|p| (p.beat, p.bpm)).collect()
}

fn signatures(rig: &Rig) -> Vec<(u32, u32, u32)> {
    rig.tempo().signatures().iter().map(|s| (s.bar, s.beats_per_bar, s.beat_unit)).collect()
}

fn undo(rig: &mut Rig) {
    rig.app.session_mut().run("edit.undo", json!({})).unwrap();
    rig.frame(vec![], NONE);
}

/// Where the second song starts: 2 bars of 4/4 at 100 bpm in.
const SECOND: f64 = 4.8;

/// An empty project with two songs one after the other, each with its own tempo: "First",
/// 2 bars of 4/4 at 100 bpm, and "Last", 2 bars of 3/4 at 140 bpm and 150 from its second
/// bar, under a section of its name.
fn two_songs(test: &str) -> Rig {
    let mut rig = Rig::open(test, vec![]);
    assert!(rig.tracks().is_empty());
    let first = song_file(test, "First", &[(0, 100.0)], None, 8 * PPQ);
    let last = song_file(test, "Last", &[(0, 140.0), (3 * PPQ, 150.0)], Some((3, 4)), 6 * PPQ);
    import(&mut rig, &[&first], 0.0, Some("file"));
    import(&mut rig, &[&last], SECOND, Some("file"));
    let len = items_of(&rig, "Last")[0].len;
    rig.app
        .session_mut()
        .edit("Section", |t| {
            let mut props = t.project().props.clone();
            props.sections = vec![Section::new("Last", SECOND, len)];
            t.apply(Op::SetProject { props })
        })
        .unwrap();
    rig.frame(vec![], NONE);
    assert_eq!(points(&rig), [(0.0, 100.0), (8.0, 140.0), (11.0, 150.0)]);
    assert_eq!(signatures(&rig), [(0, 4, 4), (2, 3, 4)]);
    rig
}

/// A bar and a half of 6/8 at 90 bpm: 4.5 beats, 3 s; two bars are 4 s.
fn middle(test: &str) -> PathBuf {
    song_file(test, "Middle", &[(0, 90.0)], Some((6, 8)), 9 * PPQ / 2)
}

#[test]
fn a_song_inserted_between_two_moves_the_second_with_its_tempo_and_section_and_undo_takes_it_all_back() {
    let mut rig = two_songs("setlist-insert");
    let file = middle("setlist-insert");
    let before = rig.app.session().project().clone();
    let (first, last) = (items_of(&rig, "First"), items_of(&rig, "Last"));

    // Asked, as the project goes on after the place: keep first, then overwrite, then insert.
    import(&mut rig, &[&file], SECOND, None);
    assert_eq!(*rig.app.session().project(), before, "nothing is imported before the answer");
    assert_eq!(
        rig.app.palette_choices().unwrap(),
        [
            "Keep the project's tempo and signatures",
            "Overwrite with the file's tempo and signatures",
            "Insert the file as new time, rounded up to whole bars",
            "Insert the file as new time, at its exact length",
        ]
    );
    assert_eq!(
        rig.app.palette_notes().unwrap(),
        ["140 bpm · 3/4 · 1 change after", "90 bpm · 6/8 from bar 3", "2 bars · 90 bpm · 6/8", "4.5 beats · 90 bpm · 6/8"]
    );
    // As drawn: each answer and its note whole on its row.
    let rows = rig.app.palette_rows();
    assert_eq!(rows.len(), 4);
    for (row, (title, note)) in rows.iter().zip(rig.app.palette_choices().unwrap().iter().zip(rig.app.palette_notes().unwrap())) {
        // (The track behind the palette shows through beside them.)
        let shown = rig.texts_in(*row);
        assert!(shown.contains(title) && shown.contains(&note), "{shown:?}");
        let right = rig.texts().into_iter().filter(|(r, _)| row.intersects(*r)).map(|(r, _)| r.right()).fold(0.0, f32::max);
        assert!(right < row.right() - 8.0, "the note ends inside its row: {right} in {row:?}");
    }
    rig.key(Key::ArrowDown, NONE);
    rig.key(Key::ArrowDown, NONE);
    rig.key(Key::Enter, NONE);
    assert!(rig.app.palette().is_none());
    assert_eq!(rig.app.message(), "imported “Middle.mid”: 1 MIDI item, inserted as 2 bars of new time at bar 3");

    // The file's tempo and signature hold in its two bars; then the second song's go on.
    assert_eq!(points(&rig), [(0.0, 100.0), (8.0, 90.0), (14.0, 140.0), (17.0, 150.0)]);
    assert_eq!(signatures(&rig), [(0, 4, 4), (2, 6, 8), (4, 3, 4)]);
    assert_eq!(items_of(&rig, "First"), first, "the first song is untouched");
    let moved = items_of(&rig, "Last");
    assert!((moved[0].start - (SECOND + 4.0)).abs() < 1e-9 && (moved[0].len - last[0].len).abs() < 1e-9, "{moved:?}");
    assert_eq!(moved[0].midi().unwrap().clip, last[0].midi().unwrap().clip);
    let sections = rig.sections();
    assert!((sections[0].start - (SECOND + 4.0)).abs() < 1e-9 && (sections[0].len - last[0].len).abs() < 1e-9, "{sections:?}");
    // The file's notes in the stretch, on its own beats: the file's length, a beat at 90 in.
    let item = &items_of(&rig, "Middle")[0];
    assert!((item.start - SECOND).abs() < 1e-9 && (item.len - 3.0).abs() < 1e-9, "{item:?}");
    let tempo = rig.tempo();
    let note = tempo.secs_at(tempo.beat_at(item.start) + 1.0);
    assert!((note - (SECOND + 60.0 / 90.0)).abs() < 1e-9, "{note}");

    // One step, and undone the project is exactly what it was.
    assert_eq!(rig.undo_title().as_deref(), Some("Import MIDI"));
    undo(&mut rig);
    assert_eq!(*rig.app.session().project(), before);
}

#[test]
fn a_song_inserted_at_its_exact_length_ends_in_a_bar_of_its_own_and_what_follows_keeps_its_bars() {
    let mut rig = two_songs("setlist-exact");
    let file = middle("setlist-exact");
    let before = rig.app.session().project().clone();
    let last = items_of(&rig, "Last");
    import(&mut rig, &[&file], SECOND, None);
    for _ in 0..3 {
        rig.key(Key::ArrowDown, NONE);
    }
    rig.key(Key::Enter, NONE);
    assert_eq!(
        rig.app.message(),
        "imported “Middle.mid”: 1 MIDI item, inserted as 4.5 beats of new time at bar 3; \
         bar 4 is 3/8 now, so that the bars after it keep their beats"
    );
    // A bar of 6/8 and half a one, which is a bar of 3/8; the second song starts bar 5.
    assert_eq!(points(&rig), [(0.0, 100.0), (8.0, 90.0), (12.5, 140.0), (15.5, 150.0)]);
    assert_eq!(signatures(&rig), [(0, 4, 4), (2, 6, 8), (3, 3, 8), (4, 3, 4)]);
    let moved = items_of(&rig, "Last");
    assert!((moved[0].start - (SECOND + 3.0)).abs() < 1e-9, "{moved:?}");
    assert!((rig.tempo().bar_start_secs(4) - moved[0].start).abs() < 1e-9, "it starts on a bar line");
    assert_eq!(moved[0].midi().unwrap().clip, last[0].midi().unwrap().clip);
    undo(&mut rig);
    assert_eq!(*rig.app.session().project(), before);

    // A file that is whole bars as it is has one answer to insert it.
    let whole = song_file("setlist-exact", "Whole", &[(0, 90.0)], Some((6, 8)), 6 * PPQ);
    import(&mut rig, &[&whole], SECOND, None);
    assert_eq!(rig.app.palette_choices().unwrap()[2..], ["Insert the file as new time: what follows moves later".to_string()]);
    assert_eq!(rig.app.palette_notes().unwrap()[2], "2 bars · 90 bpm · 6/8");
    rig.key(Key::Escape, NONE);
    assert_eq!(*rig.app.session().project(), before, "Escape imports nothing");
}

#[test]
fn several_files_inserted_in_one_import_end_up_one_after_the_other_a_step_each() {
    let mut rig = two_songs("setlist-several");
    let middle = middle("setlist-several");
    // No tempo of its own: it goes in on the tempo and signature of the place, a bar of 3/4 at 140.
    let plain = song_file("setlist-several", "Plain", &[], None, 2 * PPQ);
    let before = rig.app.session().project().clone();
    let last = items_of(&rig, "Last")[0].start;

    // Asked once, about the first; the answer goes for both.
    import(&mut rig, &[&middle, &plain], SECOND, None);
    rig.key(Key::ArrowDown, NONE);
    rig.key(Key::ArrowDown, NONE);
    rig.key(Key::Enter, NONE);
    assert!(rig.app.palette().is_none());
    let bar = 3.0 * 60.0 / 140.0;
    assert!((items_of(&rig, "Middle")[0].start - SECOND).abs() < 1e-9);
    assert!((items_of(&rig, "Plain")[0].start - (SECOND + 4.0)).abs() < 1e-9, "{:?}", items_of(&rig, "Plain"));
    assert!((items_of(&rig, "Last")[0].start - (last + 4.0 + bar)).abs() < 1e-9, "{:?}", items_of(&rig, "Last"));
    // The last song's own 140 moves with it, though the plain file before it has the same.
    assert_eq!(points(&rig), [(0.0, 100.0), (8.0, 90.0), (14.0, 140.0), (17.0, 140.0), (20.0, 150.0)]);
    assert_eq!(signatures(&rig), [(0, 4, 4), (2, 6, 8), (4, 3, 4)]);
    assert_eq!(rig.app.message(), "imported “Plain.mid”: 1 MIDI item, inserted as 1 bar of new time at bar 5");

    undo(&mut rig);
    assert!(rig.tracks().iter().all(|t| t.props.name != "Plain"));
    assert!((items_of(&rig, "Last")[0].start - (last + 4.0)).abs() < 1e-9);
    undo(&mut rig);
    assert_eq!(*rig.app.session().project(), before);

    // The exact length for each: 3 s, then the two beats of the plain file.
    import(&mut rig, &[&middle, &plain], SECOND, Some("insert-exact"));
    assert!((items_of(&rig, "Plain")[0].start - (SECOND + 3.0)).abs() < 1e-9, "{:?}", items_of(&rig, "Plain"));
    assert!((items_of(&rig, "Last")[0].start - (last + 3.0 + bar * 2.0 / 3.0)).abs() < 1e-9);
    assert_eq!(signatures(&rig), [(0, 4, 4), (2, 6, 8), (3, 3, 8), (4, 2, 4), (5, 3, 4)]);
}

#[test]
fn insert_is_offered_only_where_the_project_goes_on_and_enter_keeps_what_is_there() {
    let mut rig = two_songs("setlist-question");
    let file = middle("setlist-question");
    let tempo = rig.tempo();
    let end = tempo.bar_start_secs(4);
    let before = rig.app.session().project().clone();

    // After the last song nothing lies: the question about the tempo alone, as ever.
    import(&mut rig, &[&file], end, None);
    assert_eq!(
        rig.app.palette_choices().unwrap(),
        ["Keep the project's tempo and signatures", "Overwrite with the file's tempo and signatures"]
    );
    rig.key(Key::Escape, NONE);

    // The tempo of the place already, and more after it: over what is there, or inserted.
    let same = song_file("setlist-question", "Same", &[(0, 140.0), (3 * PPQ, 150.0)], Some((3, 4)), 4 * PPQ);
    import(&mut rig, &[&same], SECOND, None);
    assert_eq!(rig.app.palette_note(), "The project goes on where “Same.mid” lands · Enter chooses · Esc imports nothing");
    assert_eq!(
        rig.app.palette_choices().unwrap(),
        [
            "Import over what is there",
            "Insert the file as new time, rounded up to whole bars",
            "Insert the file as new time, at its exact length",
        ]
    );
    assert_eq!(
        rig.app.palette_notes().unwrap(),
        ["", "2 bars · 140 bpm · 3/4 · 1 change after", "4 beats · 140 bpm · 3/4 · 1 change after"]
    );
    // Enter: the first answer, and nothing that was there moves.
    let last = items_of(&rig, "Last");
    rig.key(Key::Enter, NONE);
    assert!(rig.app.palette().is_none());
    assert_eq!(rig.app.message(), "imported “Same.mid”: 1 MIDI item");
    assert_eq!(items_of(&rig, "Last"), last);
    assert_eq!(rig.tempo(), tempo);
    assert!((items_of(&rig, "Same")[0].start - SECOND).abs() < 1e-9);
    undo(&mut rig);

    // Off a bar line a file's first bar cannot start: not asked, and told to, not inserted.
    import(&mut rig, &[&file], 1.0, None);
    assert!(rig.app.palette().is_none());
    undo(&mut rig);
    assert_eq!(*rig.app.session().project(), before);
    import(&mut rig, &[&file], 1.0, Some("insert"));
    assert_eq!(rig.app.message(), "“Middle.mid” is not inserted: it is not imported onto a bar line");
    assert_eq!(*rig.app.session().project(), before);

    // The palette finds Import… by what it is for.
    for words in ["insert time", "setlist"] {
        rig.key(Key::K, CMD);
        rig.text(words);
        assert!(rig.texts().iter().any(|(_, t)| t == "Import…"), "{words}: {:?}", rig.texts());
        rig.key(Key::Escape, NONE);
    }
}

#[test]
fn a_mid_dropped_on_the_bar_line_between_two_songs_asks_and_goes_in_between_them() {
    let mut rig = two_songs("setlist-drop");
    let file = middle("setlist-drop");
    let last = items_of(&rig, "Last")[0].start;
    // On the first song's lane, where the second begins: it snaps to the bar line.
    rig.drop_file(&file, rig.at(SECOND, 0, 0.5));
    let choices = rig.app.palette_choices().expect("the question");
    assert_eq!(choices.len(), 4, "{choices:?}");
    rig.key(Key::ArrowDown, NONE);
    rig.key(Key::ArrowDown, NONE);
    rig.key(Key::Enter, NONE);
    // The first song's track takes MIDI: the file's item goes on it, after the song's own.
    let first = items_of(&rig, "First");
    assert_eq!(first.len(), 2, "{first:?}");
    assert!((first[1].start - SECOND).abs() < 1e-9 && (first[1].len - 3.0).abs() < 1e-9, "{first:?}");
    assert!((items_of(&rig, "Last")[0].start - (last + 4.0)).abs() < 1e-9);
}
