//! The ghost of files dragged over the timeline (I-7): where each would land if let go,
//! found as the drop finds it, so that the drop then puts it there.

use crate::midifile::midi_track;
use crate::rig::*;
use eframe::egui::{Pos2, Rect, vec2};
use moody_engine::render::smf::{Part, Song};
use moody_model::{Clip, Note};
use serde_json::json;

/// Where item `n` of track `row` spans: from its start to its end, over the track's own row.
fn span(rig: &Rig, row: usize, n: usize) -> Rect {
    let item = &rig.items(row)[n];
    Rect::from_min_max(rig.at(item.start, row, 0.0), rig.at(item.end(), row, 1.0))
}

fn same(a: Rect, b: Rect) -> bool {
    (a.min - b.min).length() < 0.01 && (a.max - b.max).length() < 0.01
}

/// Under the last track, in the lanes.
fn below_the_tracks(rig: &Rig, secs: f64) -> Pos2 {
    rig.at(secs, rig.tracks().len() - 1, 1.0) + vec2(0.0, 30.0)
}

/// Hides the lanes a drop over an item showed, so that the rows are where they were.
fn fold(rig: &mut Rig) {
    rig.app.session_mut().view_mut().takes_shown.clear();
    rig.frame(vec![], NONE);
}

/// A file with two tracks, "Lead" and "Bass", a bar long.
fn groove(test: &str) -> std::path::PathBuf {
    let file = scratch(test).join("Groove.mid");
    let song = Song {
        tracks: vec![
            Part { name: "Lead".into(), clip: Clip::new(vec![Note::new(0, 960, 72, 100)], vec![]) },
            Part { name: "Bass".into(), clip: Clip::new(vec![Note::new(960, 960, 36, 100)], vec![]) },
        ],
        len: 3840,
        ..Song::default()
    };
    std::fs::write(&file, song.to_bytes()).unwrap();
    file
}

#[test]
fn a_hovered_audio_file_shows_a_ghost_where_the_drop_then_puts_it_on_a_track_and_below_the_last() {
    let mut rig = Rig::new("ghost-audio");
    let file = wav("ghost-audio-take.wav");
    let at = rig.at(1.0, 1, 0.5);
    rig.hover_read(&[&file], at);
    let ghosts = rig.app.import_ghosts().to_vec();
    assert_eq!(ghosts.len(), 1);
    assert_eq!((ghosts[0].name.as_str(), &ghosts[0].row), ("ghost-audio-take.wav", &None));
    assert!(rig.texts_in(ghosts[0].item).contains(&"ghost-audio-take.wav".to_string()), "{:?}", rig.texts_in(ghosts[0].item));
    rig.drop_file(&file, at);
    assert!(rig.app.import_ghosts().is_empty());
    // It landed over the item that was there (R-5): on a lane of its own, which shows.
    assert_eq!(rig.shape(1), [vec![(0.0, 1.0, true), (1.0, 4.0, false)], vec![(1.0, 5.0, true)]]);
    fold(&mut rig);
    let n = rig.items(1).iter().position(|i| i.start > 0.5 && !i.mute).expect("the dropped item");
    assert!(same(ghosts[0].item, span(&rig, 1, n)), "{:?} against {:?}", ghosts[0].item, span(&rig, 1, n));

    // Below the last track: a new track's row, where that track then is.
    let at = below_the_tracks(&rig, 2.0);
    rig.hover_read(&[&file], at);
    let ghost = rig.app.import_ghosts()[0].clone();
    let (row, name) = ghost.row.clone().expect("a new track's row");
    assert_eq!(name, "ghost-audio-take");
    assert!(rig.texts_in(row).contains(&name), "{:?}", rig.texts_in(row));
    rig.drop_file(&file, at);
    let last = rig.tracks().len() - 1;
    assert_eq!(rig.tracks()[last].props.name, name);
    assert!(same(ghost.item, span(&rig, last, 0)), "{:?} against {:?}", ghost.item, span(&rig, last, 0));
    assert!((row.top() - rig.at(0.0, last, 0.0).y).abs() < 0.01 && (row.bottom() - rig.at(0.0, last, 1.0).y).abs() < 0.01);

    // A hover that goes leaves nothing drawn.
    rig.hover_read(&[&file], at);
    assert_eq!(rig.app.import_ghosts().len(), 1);
    rig.frame(vec![], NONE);
    assert!(rig.app.import_ghosts().is_empty());
    assert!(!rig.texts().iter().any(|(_, t)| t == "ghost-audio-take.wav"));
}

#[test]
fn a_hovered_mid_shows_its_tracks_where_the_drop_puts_them_on_a_midi_track_and_below_the_last() {
    let mut rig = Rig::new("ghost-midi");
    midi_track(&mut rig, "Keys", Clip::default(), true);
    let file = groove("ghost-midi-file");
    let keys = rig.tracks().iter().position(|t| t.props.name == "Keys").unwrap();
    // Not the last track: the new one goes under it, over another.
    rig.app.session_mut().run("track.add", json!({ "name": "After" })).unwrap();
    rig.frame(vec![], NONE);

    let at = rig.at(1.0, keys, 0.5);
    rig.hover_read(&[&file], at);
    let ghosts = rig.app.import_ghosts().to_vec();
    assert_eq!(ghosts.len(), 2, "{ghosts:?}");
    assert_eq!(ghosts[0].row, None);
    let (row, name) = ghosts[1].row.clone().expect("a row for the file's second track");
    assert_eq!(name, "Bass");
    rig.drop_file(&file, at);
    assert!(rig.app.import_ghosts().is_empty());
    fold(&mut rig);
    let n = rig.items(keys).iter().position(|i| i.start > 0.5 && !i.mute).unwrap();
    assert!(same(ghosts[0].item, span(&rig, keys, n)), "{:?} against {:?}", ghosts[0].item, span(&rig, keys, n));
    assert_eq!(rig.tracks()[keys + 1].props.name, "Bass");
    assert!(same(ghosts[1].item, span(&rig, keys + 1, 0)));
    assert!((row.top() - rig.at(0.0, keys + 1, 0.0).y).abs() < 0.01);

    // Below the last track: both of its tracks new, there.
    let at = below_the_tracks(&rig, 0.5);
    rig.hover_read(&[&file], at);
    let ghosts = rig.app.import_ghosts().to_vec();
    let names: Vec<_> = ghosts.iter().filter_map(|g| g.row.as_ref().map(|r| r.1.clone())).collect();
    assert_eq!(names, ["Lead", "Bass"]);
    rig.drop_file(&file, at);
    let count = rig.tracks().len();
    for (ghost, row) in ghosts.iter().zip([count - 2, count - 1]) {
        assert!(same(ghost.item, span(&rig, row, 0)), "{:?} against {:?}", ghost.item, span(&rig, row, 0));
        assert!((ghost.row.as_ref().unwrap().0.top() - rig.at(0.0, row, 0.0).y).abs() < 0.01);
    }
}
