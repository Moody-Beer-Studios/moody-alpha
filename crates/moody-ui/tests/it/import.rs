//! "Import…" (I-7): audio and MIDI files brought in from the File menu or the palette, at
//! the playhead, as a drop brings them in. The tests name the files: there is no chooser.

use crate::midifile::midi_track;
use crate::rig::*;
use eframe::egui::Key;
use moody_engine::render::smf::{Part, Song};
use moody_model::{Clip, Note, PPQ, Signature, TempoMap, TempoPoint};
use serde_json::json;
use std::path::Path;

fn write_mid(path: &Path) -> Song {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let song = Song {
        tracks: vec![Part { name: "".into(), clip: Clip::new(vec![Note::new(0, 960, 60, 100)], vec![]) }],
        len: 1920,
        ..Song::default()
    };
    std::fs::write(path, song.to_bytes()).unwrap();
    song
}

fn import(rig: &mut Rig, paths: &[&Path]) {
    let paths: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    // Answered beforehand: over what is there, where the project goes on (see `setlist`).
    rig.app.run_menu_with("project.import", json!({ "paths": paths.join("\n"), "tempo": "project" }));
    rig.frame(vec![], NONE);
}

fn select(rig: &mut Rig, row: usize) {
    let id = rig.tracks()[row].id;
    rig.app.session_mut().view_mut().selection.tracks = [id].into();
}

#[test]
fn import_puts_a_mid_on_the_selected_midi_track_at_the_playhead_and_on_a_new_track_when_the_selection_takes_audio() {
    let mut rig = Rig::new("import-midi");
    midi_track(&mut rig, "Keys", Clip::default(), true);
    let file = scratch("import-midi-file").join("Riff.mid");
    let song = write_mid(&file);
    rig.playhead_to(2.0);
    let at = rig.cursor();
    let keys = rig.tracks().iter().position(|t| t.props.name == "Keys").unwrap();
    let before = rig.tracks().len();

    select(&mut rig, keys);
    import(&mut rig, &[&file]);
    assert_eq!(rig.tracks().len(), before, "{:?}", rig.track_names());
    let items = rig.items(keys);
    assert_eq!(items.len(), 2, "{:?}", rig.shape(keys));
    let imported = items.iter().find(|i| i.start > 1.0).expect("an item at the playhead");
    assert!((imported.start - at).abs() < 1e-9, "{}", imported.start);
    assert_eq!(imported.midi().unwrap().clip.notes, song.tracks[0].clip.notes);
    assert_eq!(rig.app.message(), "imported “Riff.mid”: 1 MIDI item");
    assert_eq!(rig.undo_title().as_deref(), Some("Import MIDI"));

    // An audio track selected: the MIDI goes on a track of its own, named after the file.
    select(&mut rig, 0);
    import(&mut rig, &[&file]);
    assert_eq!(rig.tracks().len(), before + 1, "{:?}", rig.track_names());
    assert_eq!(rig.items(0).len(), 1, "nothing on the audio track");
    let new = rig.tracks().into_iter().find(|t| t.props.name == "Riff").expect("a track for the file");
    assert!(new.takes_midi());
    assert!((new.lanes[0].items[0].start - at).abs() < 1e-9);
}

#[test]
fn import_puts_audio_at_the_playhead_on_the_selected_track_several_files_an_undo_step_each() {
    let mut rig = Rig::new("import-audio");
    let (a, b) = (wav("import-audio-a.wav"), wav("import-audio-b.wav"));
    rig.playhead_to(1.0);
    let at = rig.cursor();
    let before = rig.tracks().len();

    select(&mut rig, 1);
    import(&mut rig, &[&a, &b]);
    rig.loaded();
    assert_eq!(rig.tracks().len(), before);
    // Each lands as a recording does (R-5): over the item that was there, which is cut at
    // the playhead and muted from there, and the second over the first.
    assert!((at - 1.0).abs() < 1e-9, "{at}");
    let (cut, first, second) = (vec![(0.0, 1.0, true), (1.0, 4.0, false)], vec![(1.0, 5.0, false)], vec![(1.0, 5.0, true)]);
    assert_eq!(rig.shape(1), [cut.clone(), first, second]);
    assert_eq!(rig.undo_title().as_deref(), Some("Import audio"));
    // As a drop of several files: a step per file.
    rig.app.session_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(rig.shape(1), [cut, vec![(1.0, 5.0, true)]]);
    rig.app.session_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(rig.shape(1), [vec![(0.0, 4.0, true)]]);

    // Nothing selected: a new track, as a drop off the lanes makes.
    rig.app.session_mut().view_mut().selection.tracks.clear();
    import(&mut rig, &[&a]);
    rig.loaded();
    assert_eq!(rig.tracks().len(), before + 1);
    assert!((rig.items(before)[0].start - at).abs() < 1e-9);
    // What cannot be read says so.
    import(&mut rig, &[&scratch("import-audio-none").join("Gone.wav")]);
    assert!(rig.app.message().contains("Gone.wav"), "{}", rig.app.message());
}

#[test]
fn a_file_that_overlaps_an_item_a_little_crossfades_with_it_and_one_beside_it_shares_its_lane() {
    let mut rig = Rig::new("import-edge");
    let file = wav("import-edge-a.wav");
    select(&mut rig, 1);
    let paths = file.to_string_lossy().into_owned();
    // 40 ms over the end of the item that is there: within `crossfade_max`, a crossfade.
    rig.app.run_menu_with("project.import", json!({ "paths": paths, "at": 3.96 }));
    rig.loaded();
    assert_eq!(rig.shape(1), [vec![(0.0, 4.0, true)], vec![(3.96, 7.96, true)]]);
    let cuts = rig.tracks()[1].cuts();
    assert!(cuts.len() == 1 && (cuts[0].fade - 0.04).abs() < 1e-9, "{cuts:?}");
    // After everything: nothing to land on, so it shares the first lane.
    rig.app.run_menu_with("project.import", json!({ "paths": paths, "at": 9.0 }));
    rig.loaded();
    assert_eq!(rig.shape(1), [vec![(0.0, 4.0, true), (9.0, 13.0, true)], vec![(3.96, 7.96, true)]]);
}

#[test]
fn import_is_in_the_file_menu_and_the_palette_and_without_files_opens_no_chooser_in_a_test() {
    let mut rig = Rig::new("import-menu");
    let file = rig.app.menus().into_iter().find(|m| m.title == "File").unwrap();
    let ids: Vec<&str> = file
        .lines()
        .into_iter()
        .filter_map(|item| match item {
            moody_ui::MenuItem::Action { id, .. } => Some(*id),
            _ => None,
        })
        .collect();
    let at = ids.iter().position(|id| *id == "project.import").expect("Import… in the File menu");
    // After Save and its copies (and "Open a copy", which only a locked project offers),
    // before the renders.
    assert_eq!((ids[at - 1], ids[at + 1]), ("project.save_version", "render.panel"), "{ids:?}");
    let title = file.lines().into_iter().find_map(|item| match item {
        moody_ui::MenuItem::Action { id: "project.import", title, .. } => Some(title.clone()),
        _ => None,
    });
    assert_eq!(title.as_deref(), Some("Import…"));

    rig.key(Key::K, CMD);
    rig.text("import");
    assert!(rig.texts().iter().any(|(_, t)| t == "Import…"), "{:?}", rig.texts());
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.message(), "name the files to import, or drop them on the window");
    assert_eq!(rig.tracks().len(), 2);
}

// ---- a MIDI file's own tempo and signatures --------------------------------------------

/// Two bars of 3/4 at 90 bpm, with a note on the second beat.
fn waltz(test: &str) -> std::path::PathBuf {
    let file = scratch(test).join("Waltz.mid");
    let song = Song {
        tempo: vec![(0, 90.0)],
        signatures: vec![(0, 3, 4)],
        tracks: vec![Part { name: "".into(), clip: Clip::new(vec![Note::new(PPQ, PPQ / 2, 67, 100)], vec![]) }],
        len: 6 * PPQ,
        ..Song::default()
    };
    std::fs::write(&file, song.to_bytes()).unwrap();
    file
}

/// The last track's item, and when its note is heard, in seconds.
fn imported(rig: &Rig) -> (moody_model::Item, f64) {
    let item = rig.tracks().last().unwrap().lanes[0].items[0].clone();
    let note = item.midi().unwrap().clip.notes[0].at;
    let tempo = rig.tempo();
    let secs = tempo.secs_at(tempo.beat_at(item.start) + note as f64 / PPQ as f64);
    (item, secs)
}

fn import_at(rig: &mut Rig, file: &Path, at: f64, tempo: Option<&str>) {
    let mut args = json!({ "paths": file.to_string_lossy(), "at": at, "track": "none" });
    if let Some(tempo) = tempo {
        args["tempo"] = json!(tempo);
    }
    rig.app.run_menu_with("project.import", args);
    rig.frame(vec![], NONE);
}

#[test]
fn a_mid_in_three_four_goes_in_on_its_own_tempo_or_the_projects_as_answered_and_one_undo_takes_both_back() {
    let mut rig = Rig::new("tempo-answer");
    let file = waltz("tempo-answer-file");
    let before = rig.tracks().len();

    // The file's: its map from bar 1, and its note on its second beat, 60/90 s in.
    import_at(&mut rig, &file, 0.0, Some("file"));
    let tempo = rig.tempo();
    assert_eq!(tempo.points(), [TempoPoint::new(0.0, 90.0, false)]);
    assert_eq!(tempo.signatures(), [Signature { bar: 0, beats_per_bar: 3, beat_unit: 4 }]);
    let (item, note) = imported(&rig);
    assert!((item.len - 4.0).abs() < 1e-9, "six beats at 90: {}", item.len);
    assert!((note - 60.0 / 90.0).abs() < 1e-9, "{note}");
    assert_eq!(
        rig.app.message(),
        "imported “Waltz.mid”: 1 MIDI item, its tempo and signatures overwriting the project's from bar 1"
    );
    assert_eq!(rig.undo_title().as_deref(), Some("Import MIDI"));
    rig.app.session_mut().run("edit.undo", json!({})).unwrap();
    rig.frame(vec![], NONE);
    assert_eq!(rig.tempo(), TempoMap::default());
    assert_eq!(rig.tracks().len(), before);

    // The project's: 120 bpm in 4/4 stays, and the note is on the project's second beat.
    import_at(&mut rig, &file, 0.0, Some("project"));
    assert_eq!(rig.tempo(), TempoMap::default());
    let (item, note) = imported(&rig);
    assert!((item.len - 3.0).abs() < 1e-9, "six beats at 120: {}", item.len);
    assert!((note - 0.5).abs() < 1e-9, "{note}");
    rig.app.session_mut().run("edit.undo", json!({})).unwrap();

    // At bar 2: the project's map up to it, the file's from it on.
    import_at(&mut rig, &file, 2.0, Some("file"));
    let tempo = rig.tempo();
    assert_eq!(tempo.points(), [TempoPoint::new(0.0, 120.0, false), TempoPoint::new(4.0, 90.0, false)]);
    assert_eq!(
        tempo.signatures(),
        [Signature { bar: 0, beats_per_bar: 4, beat_unit: 4 }, Signature { bar: 1, beats_per_bar: 3, beat_unit: 4 }]
    );
    let (item, note) = imported(&rig);
    assert!((item.start - 2.0).abs() < 1e-9 && (note - (2.0 + 60.0 / 90.0)).abs() < 1e-9, "{} {note}", item.start);
}

#[test]
fn the_files_tempo_overwrites_the_projects_changes_after_the_import_and_undo_brings_them_back() {
    let mut rig = Rig::new("tempo-overwrite");
    let file = waltz("tempo-overwrite-file");
    let session = rig.app.session_mut();
    session.run("tempo.set", json!({ "bpm": 140, "at_bar": 4 })).unwrap();
    session.run("tempo.set_signature", json!({ "beats_per_bar": 7, "beat_unit": 8, "at_bar": 5 })).unwrap();
    session.run("tempo.set", json!({ "bpm": 100, "at_bar": 1 })).unwrap();
    let before = rig.tempo();
    assert_eq!((before.points().len(), before.signatures().len()), (2, 2));

    // At bar 2: what the project had from there on is gone, what was before stays.
    let at = before.bar_start_secs(1);
    import_at(&mut rig, &file, at, Some("file"));
    let tempo = rig.tempo();
    assert_eq!(tempo.points(), [TempoPoint::new(0.0, 100.0, false), TempoPoint::new(4.0, 90.0, false)]);
    assert_eq!(
        tempo.signatures(),
        [Signature { bar: 0, beats_per_bar: 4, beat_unit: 4 }, Signature { bar: 1, beats_per_bar: 3, beat_unit: 4 }]
    );
    let (item, _) = imported(&rig);
    assert!((item.start - at).abs() < 1e-9);
    rig.app.session_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(rig.tempo(), before);

    // From the start, the whole map is the file's.
    import_at(&mut rig, &file, 0.0, Some("file"));
    assert_eq!(rig.tempo().points(), [TempoPoint::new(0.0, 90.0, false)]);
    assert_eq!(rig.tempo().signatures(), [Signature { bar: 0, beats_per_bar: 3, beat_unit: 4 }]);
    rig.app.session_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(rig.tempo(), before);
}

#[test]
fn a_mid_with_a_tempo_of_its_own_is_asked_about_in_the_palette_and_one_without_is_not() {
    // An empty project: where it goes on after the place, more is asked (see `setlist`).
    let mut rig = Rig::open("tempo-question", vec![]);
    let file = waltz("tempo-question-file");
    let before = rig.tracks().len();
    // A tempo of the project's own to keep: one never set is not asked about (below).
    rig.app.session_mut().run("tempo.set", json!({ "bpm": 100 })).unwrap();

    import_at(&mut rig, &file, 0.0, None);
    assert!(rig.app.palette().is_some(), "the question is asked");
    assert_eq!(rig.tracks().len(), before, "nothing is imported before the answer");
    let texts: Vec<String> = rig.texts().into_iter().map(|(_, t)| t).collect();
    for shown in [
        "“Waltz.mid” has a tempo map of its own · Enter chooses · Esc imports nothing",
        "Keep the project's tempo and signatures",
        "100 bpm · 4/4",
        "Overwrite with the file's tempo and signatures",
        "90 bpm · 3/4 from bar 1",
    ] {
        assert!(texts.iter().any(|t| t == shown), "{shown:?} not in {texts:?}");
    }
    // Escape: nothing.
    rig.key(Key::Escape, NONE);
    assert!(rig.app.palette().is_none());
    assert_eq!(rig.tracks().len(), before);

    // Asked again, and answered with the file's.
    import_at(&mut rig, &file, 0.0, None);
    rig.key(Key::ArrowDown, NONE);
    rig.key(Key::Enter, NONE);
    assert!(rig.app.palette().is_none());
    assert_eq!(rig.tracks().len(), before + 1);
    assert_eq!(rig.tempo().signatures()[0].beats_per_bar, 3);
    // Its map is the project's now: after it, nothing to ask.
    import_at(&mut rig, &file, 4.0, None);
    assert!(rig.app.palette().is_none());
    assert_eq!(rig.tracks().len(), before + 2);

    // A file with no tempo map of its own goes straight in.
    let plain = scratch("tempo-question-plain").join("Plain.mid");
    write_mid(&plain);
    import_at(&mut rig, &plain, 8.0, None);
    assert!(rig.app.palette().is_none());
    assert_eq!(rig.tracks().len(), before + 3);
}

/// A file as another program writes one: format 0, one chunk of the conductor's meta
/// events and a controller, at `ppq` ticks to the quarter. `meta` is tick, signature
/// (beats, unit) or tempo (bpm, as 0 beats).
fn format_0(path: &Path, ppq: u16, meta: &[(u64, u32, u32)], cc_at: u64) {
    use moody_engine::render::smf::{Event, Smf, meta as kind};
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut track = vec![(0, Event::Meta(kind::TRACK_NAME, b"Pedal".to_vec()))];
    for &(tick, a, b) in meta {
        let event = match a {
            0 => Event::Meta(kind::TEMPO, ((60_000_000.0 / b as f64).round() as u32).to_be_bytes()[1..].to_vec()),
            _ => Event::Meta(kind::TIME_SIGNATURE, vec![a as u8, b.trailing_zeros() as u8, 24, 8]),
        };
        track.push((tick, event));
    }
    track.push((0, Event::Channel(vec![0xc0, 14])));
    track.push((cc_at, Event::Channel(vec![0xb0, 69, 1])));
    track.sort_by_key(|e| e.0);
    std::fs::write(path, Smf { format: 0, ppq, tracks: vec![track] }.write()).unwrap();
}

/// The project of `rig` as a `.mid` of its MIDI tracks, imported with its tempo into a
/// project of its own: the map that comes back.
fn round_trip(rig: &Rig, test: &str) -> TempoMap {
    let project = rig.app.session().project();
    let tracks: Vec<_> = project.tracks.iter().filter(|t| t.takes_midi()).collect();
    let end = project.tracks_flat().iter().flat_map(|(t, _)| t.items()).map(|i| i.end()).fold(0.0, f64::max);
    let song = moody_engine::render::song(project, &tracks, "Round", 0.0, end);
    let file = scratch(&format!("{test}-file")).join("Round.mid");
    std::fs::write(&file, song.to_bytes()).unwrap();
    let mut back = Rig::open(test, vec![]);
    import_at(&mut back, &file, 0.0, Some("file"));
    back.tempo()
}

fn sig(bar: u32, beats_per_bar: u32, beat_unit: u32) -> Signature {
    Signature { bar, beats_per_bar, beat_unit }
}

/// Where the bars `bars` (from 1, as Reaper counts them) start, in seconds.
#[track_caller]
fn assert_bars(tempo: &TempoMap, bars: &[(u32, f64)]) {
    for &(bar, secs) in bars {
        let at = tempo.bar_start_secs(bar - 1);
        assert!((at - secs).abs() < 1e-4, "bar {bar} starts at {at}, not {secs}");
    }
}

// The four tests below hold what Reaper 7 made of the same files: each was written by its
// test, the folder given to `tools/reaper_midi_tempo.py` (which inserts each file into an
// empty project with "Import MIDI tempo map" ticked and asks `TimeMap_GetMeasureInfo` for
// every bar), and the bar numbers and their starts in seconds copied here.

#[test]
fn a_signature_after_a_pickup_goes_back_to_the_bar_line_and_no_bar_is_short() {
    let mut rig = Rig::open("reaper-pickup", vec![]);
    let file = scratch("reaper-pickup-file").join("Pickup.mid");
    // A beat at 93 bpm, then 70: the program that wrote it had a first bar of one beat, so
    // its signatures all stand a beat after a bar line of the file's own 4/4.
    let meta = [(0, 4, 4), (0, 0, 93), (960, 0, 70), (8640, 8, 8), (8640, 0, 70), (24000, 2, 8), (24960, 8, 8)];
    format_0(&file, 960, &meta, 30000);

    import_at(&mut rig, &file, 0.0, None);
    let tempo = rig.tempo();
    assert_eq!(tempo.points(), [TempoPoint::new(0.0, 93.0, false), TempoPoint::new(1.0, 70.0, false)]);
    // Reaper: 8/8 at bar 3, 2/8 at bar 7 (the file's one bar of it is two here: the 8/8
    // after it stands a whole 2/8 bar further), 8/8 at bar 9.
    assert_eq!(tempo.signatures(), [sig(0, 4, 4), sig(2, 8, 8), sig(6, 2, 8), sig(8, 8, 8)]);
    assert_bars(&tempo, &[(3, 6.645162), (7, 20.359450), (9, 22.073736)]);
    assert_eq!(
        rig.app.message(),
        "imported “Pickup.mid”: 1 MIDI item, with its tempo and signatures: 93 bpm · 4/4 · 4 changes after; \
         2 signatures inside a bar went to the nearest bar line"
    );
    assert_eq!(round_trip(&rig, "reaper-pickup-back"), tempo);
}

#[test]
fn a_file_whose_first_signature_is_15_128ths_into_a_bar_alternates_eight_and_nine_eighths_from_bar_three() {
    let mut rig = Rig::open("reaper-odd", vec![]);
    let file = scratch("reaper-odd-file").join("Odd.mid");
    // The tempo restated 450 ticks in starts no bar; the signatures are all 450 ticks late.
    let meta = [(0, 4, 4), (0, 0, 74), (450, 0, 74), (8130, 8, 8), (8130, 0, 74), (11970, 9, 8), (16290, 8, 8), (20130, 9, 8)];
    format_0(&file, 960, &meta, 24450);

    import_at(&mut rig, &file, 0.0, None);
    let tempo = rig.tempo();
    assert_eq!(tempo.points(), [TempoPoint::new(0.0, 74.0, false)]);
    assert_eq!(tempo.signatures(), [sig(0, 4, 4), sig(2, 8, 8), sig(3, 9, 8), sig(4, 8, 8), sig(5, 9, 8)]);
    assert_bars(&tempo, &[(3, 6.486488), (4, 9.729732), (5, 13.378381), (6, 16.621626)]);
    assert!(rig.app.message().ends_with("4 signatures inside a bar went to the nearest bar line"), "{}", rig.app.message());
    // The controller the file has where its last 9/8 ends: 15 128ths into Moody's bar 7.
    let item = rig.tracks().last().unwrap().lanes[0].items[0].clone();
    let at = item.midi().unwrap().clip.controls.last().unwrap().at as f64 / PPQ as f64;
    assert_eq!(tempo.bar_at(at), (6, 450.0 / 960.0));
    assert_eq!(round_trip(&rig, "reaper-odd-back"), tempo);
}

#[test]
fn a_signature_half_a_bar_on_goes_to_the_next_bar_line() {
    let mut rig = Rig::open("reaper-half", vec![]);
    let file = scratch("reaper-half-file").join("Half.mid");
    // Two beats after a line of 7/4, then 17 and a half bars of the 4/4 that made.
    format_0(&file, 960, &[(0, 7, 4), (0, 0, 93), (1920, 0, 93), (116160, 4, 4), (181440, 7, 4)], 190000);

    import_at(&mut rig, &file, 0.0, None);
    let tempo = rig.tempo();
    assert_eq!(tempo.points(), [TempoPoint::new(0.0, 93.0, false)]);
    assert_eq!(tempo.signatures(), [sig(0, 7, 4), sig(17, 4, 4), sig(35, 7, 4)]);
    assert_bars(&tempo, &[(18, 76.774159), (36, 123.225751)]);
    assert_eq!(round_trip(&rig, "reaper-half-back"), tempo);
}

#[test]
fn a_tempo_change_on_a_signature_goes_to_the_bar_line_with_it_and_one_on_its_own_keeps_its_time() {
    let mut rig = Rig::open("reaper-horizon", vec![]);
    let file = scratch("reaper-horizon-file").join("Horizon.mid");
    // A beat of pickup, as 03 of the owner's files has: every signature a beat late, each
    // with its tempo, and a tempo on its own (the 100 at beat 9) between two of them.
    let meta = [(0, 4, 4), (0, 0, 110), (4800, 6, 4), (4800, 0, 165), (8640, 0, 100), (16320, 4, 4), (16320, 0, 110)];
    format_0(&file, 960, &meta, 20000);

    import_at(&mut rig, &file, 0.0, None);
    let tempo = rig.tempo();
    // The bars are Reaper's: 6/4 at bar 2, 4/4 at bar 4.
    assert_eq!(tempo.signatures(), [sig(0, 4, 4), sig(1, 6, 4), sig(3, 4, 4)]);
    // So is the tempo. 165 goes to bar 2 with its signature, a beat early, and 110 to bar 4.
    // The 100 between them stays at the file's time, 5 beats of 110 and 4 of 165 in: here
    // that is half a beat later than its tick, at beat 9.5, since 165 began a beat early.
    let points = tempo.points();
    assert_eq!(
        (points[0], points[1], points[3]),
        (TempoPoint::new(0.0, 110.0, false), TempoPoint::new(4.0, 165.0, false), TempoPoint::new(16.0, 110.0, false))
    );
    assert!((points[2].beat - 9.5).abs() < 1e-9 && points[2].bpm == 100.0, "{:?}", points[2]);
    let lone = 5.0 * 60.0 / 110.0 + 4.0 * 60.0 / 165.0;
    assert!((tempo.secs_at(points[2].beat) - lone).abs() < 1e-9);
    assert_bars(&tempo, &[(2, 2.181818)]);
    assert_eq!(round_trip(&rig, "reaper-horizon-back"), tempo);
}

#[test]
fn a_project_with_no_tempo_of_its_own_and_nothing_after_the_place_takes_the_files_without_asking() {
    let mut rig = Rig::open("tempo-unasked", vec![]);
    let file = waltz("tempo-unasked-file");
    let before = rig.tracks().len();

    import_at(&mut rig, &file, 0.0, None);
    assert!(rig.app.palette().is_none(), "nothing is asked");
    assert_eq!(rig.tempo().points(), [TempoPoint::new(0.0, 90.0, false)]);
    assert_eq!(rig.tempo().signatures(), [sig(0, 3, 4)]);
    assert_eq!(rig.app.message(), "imported “Waltz.mid”: 1 MIDI item, with its tempo and signatures: 90 bpm · 3/4");
    assert!(rig.texts().iter().any(|(_, t)| t == rig.app.message()), "the status line says so");
    // One step: the item and the tempo go back together.
    assert_eq!(rig.undo_title().as_deref(), Some("Import MIDI"));
    rig.app.session_mut().run("edit.undo", json!({})).unwrap();
    rig.frame(vec![], NONE);
    assert_eq!(rig.tempo(), TempoMap::default());
    assert_eq!(rig.tracks().len(), before);

    // Later in the empty project too: from that bar on.
    import_at(&mut rig, &file, 4.0, None);
    assert!(rig.app.palette().is_none());
    assert_eq!(rig.tempo().signatures(), [sig(0, 4, 4), sig(2, 3, 4)]);
    rig.app.session_mut().run("edit.undo", json!({})).unwrap();

    // Something after the place: there is a project to keep, so it is asked.
    let plain = scratch("tempo-unasked-plain").join("Plain.mid");
    write_mid(&plain);
    import_at(&mut rig, &plain, 8.0, None);
    assert_eq!(rig.tracks().len(), before + 1);
    import_at(&mut rig, &file, 0.0, None);
    assert!(rig.app.palette().is_some(), "asked: an item is after the place");
    rig.key(Key::Escape, NONE);
    // After everything it is not.
    import_at(&mut rig, &file, 12.0, None);
    assert!(rig.app.palette().is_none());
    assert_eq!(rig.tempo().signatures(), [sig(0, 4, 4), sig(6, 3, 4)]);
}

#[test]
fn a_long_note_beside_an_answer_ends_in_an_ellipsis_inside_the_palette() {
    let mut rig = Rig::open("tempo-long-note", vec![]);
    let file = scratch("tempo-long-note-file").join("Long.mid");
    let song = Song {
        tempo: (0..1500).map(|n| (n * PPQ, 123.45 + (n % 2) as f64)).collect(),
        signatures: vec![(0, 12, 16)],
        tracks: vec![Part { name: "".into(), clip: Clip::new(vec![Note::new(0, PPQ, 60, 100)], vec![]) }],
        len: 1500 * PPQ,
        ..Song::default()
    };
    std::fs::write(&file, song.to_bytes()).unwrap();
    rig.app.session_mut().run("tempo.set", json!({ "bpm": 100 })).unwrap();

    // The longest a note gets: a tempo with decimals, many changes, a late bar.
    let at = rig.tempo().bar_start_secs(999);
    import_at(&mut rig, &file, at, None);
    let palette = rig.app.palette_rect().expect("the question is asked");
    assert_eq!(rig.app.palette_notes().unwrap()[1], "123.45 bpm · 12/16 · 1499 changes after from bar 1000");
    let (rect, shown) = rig.texts().into_iter().find(|(_, t)| t.starts_with("123.45 bpm")).expect("the note");
    assert!(shown.ends_with('…') && shown.starts_with("123.45 bpm · 12/16 · 1499 changes"), "{shown}");
    assert!(rect.right() <= palette.right() - 13.0, "{rect:?} in {palette:?}");
}

#[test]
fn a_projects_tempo_map_exported_to_a_mid_and_imported_with_its_tempo_is_the_same_map() {
    let mut rig = Rig::open("tempo-round-trip", vec![]);
    midi_track(&mut rig, "Pedal", crate::midifile::pedal_clip(), true);
    let sig = |bar, beats_per_bar, beat_unit| Signature { bar, beats_per_bar, beat_unit };
    // Steps only: a ramp goes into a file as steps.
    let map = TempoMap::new(
        vec![TempoPoint::new(0.0, 96.0, false), TempoPoint::new(8.0, 140.0, false), TempoPoint::new(13.5, 72.5, false)],
        vec![sig(0, 4, 4), sig(2, 7, 8), sig(4, 2, 4), sig(5, 4, 4)],
    )
    .unwrap();
    let set = map.clone();
    rig.app
        .session_mut()
        .edit("Tempo", |t| {
            moody_core::retime(t, |old| {
                *old = set;
                Ok(())
            })
        })
        .unwrap();
    let project = rig.app.session().project();
    let tracks: Vec<_> = project.tracks.iter().filter(|t| t.takes_midi()).collect();
    let song = moody_engine::render::song(project, &tracks, "Round", 0.0, map.bar_start_secs(7));
    let file = scratch("tempo-round-trip-file").join("Round.mid");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, song.to_bytes()).unwrap();

    let mut back = Rig::open("tempo-round-trip-back", vec![]);
    import_at(&mut back, &file, 0.0, Some("file"));
    assert_eq!(back.tempo(), map);
}

#[test]
fn a_files_tempo_is_taken_to_the_precision_the_file_has_and_a_round_one_comes_back_round() {
    let mut rig = Rig::open("file-bpm", vec![]);
    let file = scratch("file-bpm-file").join("Exact.mid");
    // 90 is 666 667 microseconds a beat in a file, which reads back as 89.99995; 109.7544
    // is 546 675, which reads back as 109.75442… Neither is rounded to fewer decimals than
    // tell it from its neighbours: what is taken writes the same microseconds again.
    let us = |bpm: f64| (60_000_000.0 / bpm).round();
    {
        use moody_engine::render::smf::{Event, Smf, meta as kind};
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let tempo = |us: f64| Event::Meta(kind::TEMPO, (us as u32).to_be_bytes()[1..].to_vec());
        let track = vec![
            (0, Event::Meta(kind::TIME_SIGNATURE, vec![4, 2, 24, 8])),
            (0, tempo(us(90.0))),
            (0, Event::Channel(vec![0xc0, 14])),
            (3840, tempo(us(109.7544))),
            (7680, tempo(500_001.0)),
            (12000, Event::Channel(vec![0xb0, 69, 1])),
        ];
        std::fs::write(&file, Smf { format: 0, ppq: 960, tracks: vec![track] }.write()).unwrap();
    }

    import_at(&mut rig, &file, 0.0, None);
    let bpms: Vec<f64> = rig.tempo().points().iter().map(|p| p.bpm).collect();
    assert_eq!(bpms[0], 90.0);
    assert_eq!(bpms[1], 109.7544);
    // 500 001 microseconds is 119.99976…: four decimals are enough to say that and no other.
    assert_eq!(bpms[2], 119.9998);
    for bpm in bpms {
        assert!([us(90.0), us(109.7544), 500_001.0].contains(&us(bpm)), "{bpm} is not what the file holds");
    }
}

/// A copy of one of the engine's MPEG test files (a second of a 440 Hz sine) as `name`.
fn mpeg(test: &str, file: &str, name: &str) -> std::path::PathBuf {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../moody-engine/tests/files").join(file);
    let to = scratch(test).join(name);
    std::fs::copy(from, &to).unwrap();
    to
}

#[test]
fn the_sound_of_an_mpeg_video_or_an_mp3_is_converted_into_the_projects_audio_and_imported_as_a_wav_is() {
    let mut rig = Rig::new("import-mpeg");
    let video = mpeg("import-mpeg-files", "tone-mpeg1.mpg", "Holiday.mpg");
    rig.playhead_to(1.0);
    let at = rig.cursor();
    let before = rig.tracks().len();

    rig.app.session_mut().view_mut().selection.tracks.clear();
    // Converted off the frame: a second of sound is done before the next one, as a rule.
    import(&mut rig, &[&video]);
    rig.settle();
    assert_eq!(rig.app.message(), "imported the sound of “Holiday.mpg” as audio/Holiday.wav");
    assert_eq!(rig.tracks().len(), before + 1);
    let track = rig.tracks()[before].clone();
    assert_eq!(track.props.name, "Holiday");
    let item = &track.lanes[0].items[0];
    assert!((item.start - at).abs() < 1e-9 && (1.0..1.1).contains(&item.len), "{item:?}");
    let source = rig.app.session().project().source(item.source().unwrap()).unwrap().clone();
    assert_eq!(source.path, "audio/Holiday.wav", "inside the project, which plays it wherever it goes");
    let store = rig.app.store().unwrap().clone();
    assert!(store.resolve(&source.path).is_file());
    assert_eq!((source.rate, source.channels), (44_100, 2));
    assert_eq!(rig.undo_title().as_deref(), Some("Import audio"));
    assert!(video.is_file(), "the video is left as it was");

    // An MP3 dragged over the lanes shows its length, and lands where it is let go.
    let song = mpeg("import-mpeg-files-mp3", "tone.mp3", "Song.mp3");
    let over = rig.at(6.0, 1, 0.5);
    rig.hover_read(&[&song], over);
    let ghost = rig.app.import_ghosts()[0].item;
    let secs = (ghost.width() / rig.app.layout().pps as f32) as f64;
    assert!((1.0..1.1).contains(&secs), "the ghost is {secs} s long");
    rig.drop_file(&song, over);
    rig.settle();
    assert_eq!(rig.app.message(), "imported the sound of “Song.mp3” as audio/Song.wav");
    assert!(rig.app.session().project().sources.iter().any(|s| s.path == "audio/Song.wav"));

    // The same video again takes a name of its own beside the first.
    import(&mut rig, &[&video]);
    rig.settle();
    assert_eq!(rig.app.message(), "imported the sound of “Holiday.mpg” as audio/Holiday (2).wav");
    let row = rig.tracks().len() - 1;
    rig.look_at("imported", rig.row_rect(row));

    // What cannot be read says so, and leaves nothing in `audio/`.
    let broken = scratch("import-mpeg-broken").join("Broken.mpg");
    std::fs::write(&broken, b"not video").unwrap();
    import(&mut rig, &[&broken]);
    rig.settle();
    assert_eq!(rig.app.message(), "“Broken.mpg” is not an MPEG program stream");
    let names: Vec<String> =
        std::fs::read_dir(store.audio_dir()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert!(!names.iter().any(|n| n.starts_with("Broken")), "{names:?}");
}
