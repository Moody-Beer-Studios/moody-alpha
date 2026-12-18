//! Takes of MIDI in the window (C-7): the gestures on lane rows do on MIDI takes what they
//! do on audio takes.

use super::*;
use moody_core::{RecordedMidi, add_recordings_with_midi};
use moody_model::{Clip, MidiIn, Note, Op, PPQ, TempoMap, Track};

/// 120 bpm: a tick is this long.
const TICK: f64 = 0.5 / PPQ as f64;

/// Eight quarter notes from beat 0, a semitone apart, from `pitch`; the third is held for
/// three beats when `held`, across the first cut.
pub fn phrase(pitch: u8, held: bool) -> Clip {
    let len = |i: i64| if held && i == 1 { 3 * PPQ } else { PPQ };
    let notes = (0..8).filter(|i| !held || !(2..4).contains(i)).map(|i| Note::new(i * PPQ, len(i), pitch + i as u8, 100));
    Clip::new(notes.collect(), Vec::new())
}

/// Makes the track on `row` an instrument track with three MIDI takes from 0 to 4 s in
/// place of its audio item, each on its lane: take 1 plays to 1 s (its second note held
/// across that cut), take 2 to 2 s and take 3 from there. Its lanes are shown.
pub fn midi_takes(rig: &mut Rig, row: usize) {
    let track = rig.tracks()[row].clone();
    let s = rig.app.session_mut();
    s.edit("Keys", |t| {
        for item in track.items() {
            t.apply(Op::RemoveItem(item.id))?;
        }
        let mut props = track.props.clone();
        props.midi_in = Some(MidiIn::default());
        t.apply(Op::SetTrack { id: track.id, props })
    })
    .unwrap();
    for (n, pitch) in [48u8, 60, 72].into_iter().enumerate() {
        let clip = phrase(pitch, n == 0);
        let notes = clip.notes.iter().map(|n| (n.at as f64 * TICK, n.end() as f64 * TICK, *n)).collect();
        let take = RecordedMidi { track: track.id, notes, controls: Vec::new(), from: 0.0, until: 4.0 };
        add_recordings_with_midi(s, vec![], vec![take]).unwrap();
    }
    let lane = |s: &moody_core::Session, n: usize| s.project().track(track.id).unwrap().lanes[n].id.to_string();
    for (n, start, end) in [(0, 0.0, 1.0), (1, 1.0, 2.0)] {
        s.run("lanes.activate", serde_json::json!({ "lane": lane(s, n), "start": start, "end": end })).unwrap();
    }
    s.view_mut().takes_shown.insert(track.id);
    rig.frame(vec![], NONE);
}

/// A window whose first track has three MIDI takes (`midi_takes`), above an audio track
/// with an item from 0 to 4 s.
fn keys(test: &str) -> Rig {
    let mut rig = Rig::with_tracks(test, &["keys", "kick"]);
    midi_takes(&mut rig, 0);
    rig
}

/// What a track plays: (on, off, pitch), milliseconds.
fn played(track: &Track, tempo: &TempoMap) -> Vec<(i64, i64, u8)> {
    let ms = |t: f64| (t * 1e3).round() as i64;
    track.played_midi(None, tempo).notes.iter().map(|n| (ms(n.on), ms(n.off), n.note.pitch)).collect()
}

#[test]
fn a_swipe_on_a_midi_lane_makes_it_play_over_the_stretch_as_one_undo_step() {
    let mut rig = keys("midi-takes-swipe");
    assert_eq!(rig.heard(0), [(0.0, 1.0, 0), (1.0, 2.0, 1), (2.0, 4.0, 2)]);
    let before = rig.shape(0);
    rig.swipe(rig.on_lane(2.5, 0, 0.5), rig.on_lane(3.5, 0, 0.5));
    assert_eq!(rig.heard(0), [(0.0, 1.0, 0), (1.0, 2.0, 1), (2.0, 2.5, 2), (2.5, 3.5, 0), (3.5, 4.0, 2)]);
    assert_eq!(rig.app.session().undo_title(), Some("Play lane over a stretch"));
    let heard = played(rig.tracks()[0], &rig.tempo());
    assert!(heard.contains(&(2500, 3000, 53)) && heard.contains(&(3500, 4000, 79)), "{heard:?}");
    rig.key(Key::Z, CMD);
    assert_eq!(rig.shape(0), before);
}

#[test]
fn a_note_held_across_a_cut_between_midi_takes_ends_there_and_a_click_brings_its_take_back() {
    let mut rig = keys("midi-takes-cut");
    let held = |rig: &Rig| played(rig.tracks()[0], &rig.tempo()).into_iter().find(|n| n.2 == 49).unwrap();
    assert_eq!(held(&rig), (500, 1000, 49), "held for three beats in its take, cut where the next take plays");
    // An ⌥-click on take 1's muted piece from 1 to 2 s: it plays there too.
    rig.click(rig.on_lane(1.5, 0, 0.5), ALT);
    assert_eq!(rig.app.session().undo_title(), Some("Play this take"));
    assert_eq!(rig.heard(0), [(0.0, 1.0, 0), (1.0, 2.0, 0), (2.0, 4.0, 2)]);
    assert_eq!(held(&rig), (500, 2000, 49), "its two pieces carry on: the note is whole again, cut or not");
    rig.key(Key::Z, CMD);
    assert_eq!(held(&rig), (500, 1000, 49));
}

#[test]
fn a_midi_lanes_button_hears_it_alone_and_its_name_is_edited() {
    let mut rig = keys("midi-takes-buttons");
    for name in ["Take 1", "Take 2", "Take 3", "New take"] {
        assert!(rig.shows(name), "{name}");
    }
    rig.click(rig.in_take_head(1, "S"), NONE);
    assert_eq!(rig.app.session().view().audition, Some(rig.tracks()[0].lanes[1].id));
    rig.click(rig.in_take_head(1, "S"), NONE);
    let name = rig.in_take_head(2, "Take 3");
    rig.click(name, NONE);
    rig.click(name, NONE);
    assert_eq!(rig.app.renaming(), Some("Take 3"));
    rig.key(Key::Backspace, CMD);
    rig.text("Solo");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.tracks()[0].lanes[2].name, "Solo");
}

#[test]
fn a_midi_take_dragged_to_the_empty_row_gets_a_lane_and_alt_copies_it() {
    let mut rig = keys("midi-takes-move");
    // Take 2's piece from 1 to 2 s, which plays.
    let (take, heard) = (rig.tracks()[0].lanes[1].items[1].clone(), played(rig.tracks()[0], &rig.tempo()));
    rig.drag(rig.on_lane(1.5, 1, 0.6), rig.on_lane(1.5, 3, 0.6), NONE);
    let t = rig.tracks()[0];
    assert_eq!(t.lanes.len(), 4, "one lane is added");
    assert_eq!(t.lanes[3].items.iter().map(|i| i.id).collect::<Vec<_>>(), [take.id]);
    assert_eq!(played(rig.tracks()[0], &rig.tempo()), heard, "and the same is heard");
    assert_eq!(rig.app.session().undo_title(), Some("Move item to lane"));
    // With ⌥ it is copied: the copy has the take's notes and plays in its place.
    let (from, to) = (rig.on_lane(1.5, 3, 0.6), rig.on_lane(1.5, 4, 0.6));
    rig.press(from, ALT);
    rig.move_to(from + vec2(0.0, 10.0), ALT);
    rig.move_to(to, ALT);
    rig.release(to, ALT);
    let t = rig.tracks()[0];
    assert_eq!(t.lanes.len(), 5);
    assert_eq!(t.lanes[4].items[0].midi().unwrap().clip, t.lanes[3].items[0].midi().unwrap().clip);
    assert_eq!(rig.app.session().undo_title(), Some("Copy item to lane"));
    assert_eq!(played(rig.tracks()[0], &rig.tempo()), heard);
}

#[test]
fn a_swipe_on_a_midi_lane_chooses_on_the_audio_track_of_its_edit_group_too() {
    let mut rig = Rig::with_tracks("midi-takes-group", &["trigger", "kick"]);
    let (trigger, kick) = (rig.tracks()[0].clone(), rig.tracks()[1].id);
    let s = rig.app.session_mut();
    s.edit("Trigger", |t| {
        for item in trigger.items().chain(t.project().track(kick).unwrap().items()).cloned().collect::<Vec<_>>() {
            t.apply(Op::RemoveItem(item.id))?;
        }
        let mut props = trigger.props.clone();
        props.midi_in = Some(MidiIn::default());
        t.apply(Op::SetTrack { id: trigger.id, props })
    })
    .unwrap();
    s.view_mut().selection.tracks = [trigger.id, kick].into();
    s.run("group.toggle", serde_json::Value::Null).unwrap();
    // Recorded together three times: each track of the group with three takes.
    for n in 0..3 {
        let clip = phrase(36 + n, false);
        let notes = clip.notes.iter().map(|n| (n.at as f64 * TICK, n.end() as f64 * TICK, *n)).collect();
        let midi = RecordedMidi { track: trigger.id, notes, controls: Vec::new(), from: 0.0, until: 4.0 };
        let source = moody_model::Source {
            id: moody_model::SourceId::new(),
            path: format!("kick{n}.wav"),
            hash: format!("kick{n}"),
            rate: 48_000,
            channels: 1,
            frames: 48_000 * 10,
        };
        let audio = moody_core::Recorded { track: kick, source, file_start: 0.0, from: 0.0, until: 4.0 };
        add_recordings_with_midi(s, vec![audio], vec![midi]).unwrap();
    }
    rig.frame(vec![], NONE);
    assert_eq!(rig.heard(0), [(0.0, 4.0, 2)]);
    assert_eq!(rig.heard(1), rig.heard(0));
    rig.swipe(rig.on_lane(1.0, 0, 0.5), rig.on_lane(2.0, 0, 0.5));
    assert_eq!(rig.heard(0), [(0.0, 1.0, 2), (1.0, 2.0, 0), (2.0, 4.0, 2)]);
    assert_eq!(rig.shape(1), rig.shape(0), "the mic is cut and chosen the same over the same stretch");
    rig.key(Key::Z, CMD);
    assert_eq!((rig.heard(0), rig.heard(1)), (vec![(0.0, 4.0, 2)], vec![(0.0, 4.0, 2)]), "one step, for both tracks");
}
