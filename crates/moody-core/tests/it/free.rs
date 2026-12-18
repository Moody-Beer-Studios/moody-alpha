//! Playing free (R-12): the grid fitted to a take played without a click, by itself after
//! a first recording with the click off and from a take's actions; nothing moves.

use crate::quantize::hits;
use moody_analysis::Analysis;
use moody_core::{Recorded, Session, add_recordings};
use moody_model::*;
use serde_json::json;
use std::sync::Arc;

const RATE: u32 = 48_000;

/// A project with one empty track, "Guitar".
fn empty() -> (Session, TrackId) {
    let mut s = Session::new(Project::new());
    let track = Track::new("Guitar");
    let id = track.id;
    s.edit("Set up", |t| t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 0 }, track })).unwrap();
    (s, id)
}

/// Beats from `start` whose distance goes from `from` to `to` seconds evenly, `n` of them.
fn played(start: f64, n: usize, from: f64, to: f64) -> Vec<f64> {
    let mut t = start;
    (0..n)
        .map(|i| {
            let now = t;
            t += from + (to - from) * i as f64 / (n - 1).max(1) as f64;
            now
        })
        .collect()
}

/// A recording from 0 of hits at `at`, until a second after the last; analysed at once.
fn record(s: &mut Session, track: TrackId, at: &[f64]) -> ItemId {
    let until = at.last().unwrap() + 1.0;
    let audio = hits(until + 0.5, at);
    let id = SourceId::new();
    let source = Source { id, path: "idea.wav".into(), hash: "idea".into(), rate: RATE, channels: 1, frames: audio.len() as u64 };
    let item = add_recordings(s, vec![Recorded { track, source, file_start: 0.0, from: 0.0, until }]).unwrap()[0];
    s.set_analysis(id, Arc::new(Analysis::of(RATE, &[audio])));
    item
}

fn tempo(s: &Session) -> TempoMap {
    s.project().props.tempo.clone()
}

/// How far `secs` is from the nearest bar line, seconds.
fn off_bar(tempo: &TempoMap, secs: f64) -> f64 {
    let bar = tempo.bar_at_secs(secs).round() as u32;
    (tempo.bar_start_secs(bar) - secs).abs()
}

#[test]
fn a_first_recording_without_a_click_gets_a_grid_that_starts_a_bar_on_its_first_beat() {
    let (mut s, guitar) = empty();
    let beats = played(1.3, 24, 0.625, 0.625);
    let take = record(&mut s, guitar, &beats);
    assert_eq!(s.undo_title(), Some("Fit the grid to the take"));
    let map = tempo(&s);
    assert_eq!(map.points().len(), 2, "a lead in and one tempo: {:?}", map.points());
    assert!((map.bpm_at(map.beat_at(5.0)) - 96.0).abs() < 0.5, "{}", map.bpm_at(map.beat_at(5.0)));
    // Two beats before the first fit in 1.3 s: a bar of two, then 4/4 from bar 2 on.
    assert!((map.bar_start_secs(1) - 1.3).abs() < 0.002, "{}", map.bar_start_secs(1));
    assert_eq!(map.signature_at_bar(0).beats_per_bar, 2);
    assert_eq!(map.signature_at_bar(1).beats_per_bar, 4);
    for b in beats.iter().step_by(4) {
        assert!(off_bar(&map, *b) < 0.02, "a bar line at {b}");
    }
    let note = s.view().note.clone().unwrap();
    assert!(note.starts_with("The grid follows Guitar: 96 bpm in 4/4, its first beat starts bar 2"), "{note}");
    // Nothing moved for the grid; undone, the grid is the new project's.
    let fitted = s.project().item(take).unwrap().item.clone();
    s.undo();
    assert_eq!(s.project().item(take).unwrap().item, &fitted);
    assert_eq!(tempo(&s), TempoMap::default());
}

#[test]
fn a_player_who_slows_has_a_bar_line_on_every_bar_played() {
    let (mut s, guitar) = empty();
    // From 100 to 88 bpm.
    let beats = played(2.0, 33, 0.6, 60.0 / 88.0);
    record(&mut s, guitar, &beats);
    let map = tempo(&s);
    assert!(map.points().len() > 3, "{:?}", map.points());
    for b in beats.iter().step_by(4) {
        assert!(off_bar(&map, *b) < 0.01, "a bar line at {b}: {}", off_bar(&map, *b));
    }
    let note = s.view().note.clone().unwrap();
    assert!(note.contains("bar by bar"), "{note}");
    // At one steady tempo the bars stray, but the first beat still starts one.
    s.run("tempo.fit_to_take_steady", json!({})).unwrap();
    let steady = tempo(&s);
    assert_eq!(steady.points().len(), 2, "{:?}", steady.points());
    assert!(off_bar(&steady, beats[0]) < 0.002);
}

#[test]
fn a_first_recording_with_the_click_on_leaves_the_grid_alone() {
    let (mut s, guitar) = empty();
    s.run("click.toggle", json!({})).unwrap();
    record(&mut s, guitar, &played(1.3, 24, 0.625, 0.625));
    assert_eq!(tempo(&s), TempoMap::default());
    assert_ne!(s.undo_title(), Some("Fit the grid to the take"));
}

#[test]
fn a_take_with_no_beat_leaves_the_grid_alone_and_says_so() {
    let (mut s, guitar) = empty();
    record(&mut s, guitar, &[0.5, 0.9, 2.3]);
    assert_eq!(tempo(&s), TempoMap::default());
    assert_eq!(s.view().note.as_deref(), Some("no steady beat in the take: the grid stays as it was"));
}

#[test]
fn the_tempo_can_be_halved_doubled_and_the_bar_moved_a_beat_later() {
    let (mut s, guitar) = empty();
    let beats = played(1.3, 24, 0.625, 0.625);
    record(&mut s, guitar, &beats);
    let bpm = |s: &Session| {
        let map = tempo(s);
        map.bpm_at(map.beat_at(5.0))
    };
    s.run("tempo.fit_to_take_half", json!({})).unwrap();
    assert!((bpm(&s) - 48.0).abs() < 0.5, "{}", bpm(&s));
    s.run("tempo.fit_to_take_double", json!({})).unwrap();
    assert!((bpm(&s) - 192.0).abs() < 1.0, "{}", bpm(&s));
    s.run("tempo.fit_to_take", json!({})).unwrap();
    assert!(off_bar(&tempo(&s), beats[0]) < 0.002);
    // A beat later, and again: the bar starts on the second beat, then the third.
    s.run("tempo.fit_to_take_later", json!({})).unwrap();
    assert!(off_bar(&tempo(&s), beats[1]) < 0.002, "{}", off_bar(&tempo(&s), beats[1]));
    assert!(off_bar(&tempo(&s), beats[0]) > 0.1);
    s.run("tempo.fit_to_take_later", json!({})).unwrap();
    assert!(off_bar(&tempo(&s), beats[2]) < 0.002, "{}", off_bar(&tempo(&s), beats[2]));
    assert_eq!(s.undo_title(), Some("Move the bar lines a beat later in this take"));
}

#[test]
fn fitting_the_grid_keeps_a_midi_item_where_it_sounds() {
    let (mut s, guitar) = empty();
    s.run("click.toggle", json!({})).unwrap();
    let take = record(&mut s, guitar, &played(1.3, 24, 0.625, 0.625));
    // A MIDI item at 3 s with a note on each of its first four beats at 120 bpm.
    let notes: Vec<Note> = (0..4).map(|i| Note::new(i * PPQ, PPQ / 2, 60, 100)).collect();
    let midi = Item::new_midi(Clip::new(notes, Vec::new()), 3.0, 4.0);
    let keys = Track::new("Keys");
    let (keys_lane, midi_id) = (keys.lanes[0].id, midi.id);
    s.edit("Keys", |t| {
        t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 1 }, track: keys })?;
        t.apply(Op::InsertItem { lane: keys_lane, item: midi })
    })
    .unwrap();
    let heard = |s: &Session| {
        let item = s.project().item(midi_id).unwrap().item.clone();
        let Content::Midi(m) = &item.content else { unreachable!() };
        m.heard(item.start, item.end(), &s.project().props.tempo)
    };
    let before = heard(&s);
    s.view_mut().selection.items = [take].into();
    s.run("tempo.fit_to_take", json!({})).unwrap();
    assert_ne!(tempo(&s), TempoMap::default());
    let after = heard(&s);
    assert_eq!(before.len(), after.len());
    for (a, b) in before.iter().zip(&after) {
        assert!((a.0 - b.0).abs() < 0.001 && (a.1 - b.1).abs() < 0.001, "{a:?} against {b:?}");
    }
}
