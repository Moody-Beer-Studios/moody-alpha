//! MIDI input on the simulated ports (I-1, R-1, R-7): an armed instrument plays what comes
//! in, stopped or playing, and only while armed; a recording keeps each note where its
//! player heard the song (the output latency taken off); capture keeps what armed tracks
//! heard and lands each stretch where it was played, or at the playhead.

use crate::midi::{Song, factory, hz, onset};
use moody_engine::sim::{OUTPUT_LATENCY_NS, RATE};
use moody_engine::{Drive, Engine, Media, SIM_INPUT};
use moody_model::*;

const LATENCY: f64 = OUTPUT_LATENCY_NS as f64 / 1e9;

fn armed(song: &mut Song, on: bool) {
    let mut props = song.project.track(song.track).unwrap().props.clone();
    props.armed = on;
    Op::SetTrack { id: song.track, props }.apply(&mut song.project).unwrap();
}

fn engine(song: &Song) -> Engine {
    let mut engine = Engine::simulated(Drive::Stepped);
    engine.set_fx_factory(factory(song.heard.clone()));
    engine.set_project(&song.project, &Media::new());
    engine.open().unwrap();
    engine.open_midi();
    engine
}

fn left(x: &[f32]) -> Vec<f32> {
    x.iter().step_by(2).copied().collect()
}

#[test]
fn the_simulated_ports_are_listed_once_midi_is_opened() {
    let song = Song::new();
    let mut engine = Engine::simulated(Drive::Stepped);
    assert!(engine.midi_ports().inputs.is_empty(), "nothing before it is opened");
    engine.set_project(&song.project, &Media::new());
    engine.open_midi();
    assert_eq!(engine.midi_ports().inputs, [SIM_INPUT], "the trackpad's port is open but not listed");
    assert_eq!(engine.midi_ports().outputs, [moody_engine::SIM_OUTPUT]);
    assert!(!engine.sim_midi("Nowhere", 0.0, [0x90, 60, 100]));
}

#[test]
fn an_armed_instrument_plays_what_comes_in_while_stopped_and_not_when_disarmed() {
    let mut song = Song::new();
    armed(&mut song, true);
    let mut engine = engine(&song);
    engine.advance(0.05);
    assert!(engine.sim_midi(SIM_INPUT, 0.0, [0x90, 69, 127]));
    let x = left(&engine.advance_heard(0.2));
    let at = onset(&x, 0).expect("heard");
    assert!(at < 512, "at the next buffer: {at}");
    let f = crate::midi::frequency(&x, at + 100, at + 4800);
    assert!((f - hz(69)).abs() < 0.1, "{f}");
    engine.sim_midi(SIM_INPUT, 0.0, [0x80, 69, 0]);
    let x = left(&engine.advance_heard(0.1));
    assert!(x[512..].iter().all(|s| *s == 0.0), "the note-off ends it");
    // Disarmed, the instrument hears nothing, and a note held when it was disarmed ends.
    engine.sim_midi(SIM_INPUT, 0.0, [0x90, 69, 127]);
    engine.advance(0.1);
    assert_eq!(song.heard.sounding.load(std::sync::atomic::Ordering::Relaxed), 1);
    armed(&mut song, false);
    engine.set_project(&song.project, &Media::new());
    let mut engine_after = engine;
    // An instrument runs while the transport stands, armed or not: its window plays it.
    engine_after.advance(0.05);
    assert_eq!(song.heard.sounding.load(std::sync::atomic::Ordering::Relaxed), 0, "ended when disarmed");
    engine_after.sim_midi(SIM_INPUT, 0.0, [0x90, 72, 127]);
    let x = left(&engine_after.advance_heard(0.1));
    assert!(x.iter().all(|s| *s == 0.0), "not armed, not heard");
}

#[test]
fn a_recording_keeps_each_note_where_its_player_heard_the_song() {
    let mut song = Song::new();
    armed(&mut song, true);
    let mut engine = engine(&song);
    engine.seek(1.0);
    engine.play();
    engine.advance(0.25);
    engine.record_midi(vec![(song.track, MidiIn::default())]);
    let now = engine.pos();
    engine.sim_midi(SIM_INPUT, 0.1, [0x90, 60, 90]);
    engine.sim_midi(SIM_INPUT, 0.1, [0xb0, 1, 64]);
    engine.sim_midi(SIM_INPUT, 0.35, [0x80, 60, 30]);
    // Held across the stop: ended where the recording ends.
    engine.sim_midi(SIM_INPUT, 0.5, [0x90, 64, 100]);
    engine.advance(1.0);
    let end = engine.pos();
    let takes = engine.finish_midi(now, end);
    assert_eq!(takes.len(), 1);
    let take = &takes[0];
    let close = |a: f64, b: f64| (a - b).abs() < 1.0 / RATE as f64;
    assert_eq!(take.notes.len(), 2);
    let (on, off, n) = take.notes[0];
    assert!(close(on, now + 0.1 - LATENCY), "{on} against {}", now + 0.1 - LATENCY);
    assert!(close(off, now + 0.35 - LATENCY), "{off}");
    assert_eq!((n.pitch, n.vel, n.off_vel), (60, 90, 30));
    assert!(close(take.notes[1].0, now + 0.5 - LATENCY));
    assert_eq!(take.notes[1].1, end, "held across the end");
    assert_eq!(take.controls.len(), 1);
    assert!(matches!(take.controls[0].1.kind, ControlKind::Cc(1)) && take.controls[0].1.value == 64);
    assert!(!engine.recording_midi());
}

#[test]
fn a_note_recorded_through_latent_fx_lands_where_its_player_heard_the_song() {
    let mut song = Song::new();
    armed(&mut song, true);
    // A limiter after the instrument: the mix leaves the graph its look-ahead late.
    let mut props = song.project.track(song.track).unwrap().props.clone();
    props.fx.push(FxSlot::new(FxKind::builtin("limiter")));
    Op::SetTrack { id: song.track, props }.apply(&mut song.project).unwrap();
    let late = (moody_dsp::fx::limiter::LOOKAHEAD_SECS * RATE as f64).round() / RATE as f64;
    let mut engine = engine(&song);
    engine.seek(1.0);
    engine.play();
    engine.advance(0.25);
    let close = |a: f64, b: f64| (a - b).abs() < 1.0 / RATE as f64;
    let now = engine.pos();
    assert!(close(now, 1.25 - late), "the playhead is where the song is heard: {now}");
    engine.record_midi(vec![(song.track, MidiIn::default())]);
    engine.sim_midi(SIM_INPUT, 0.1, [0x90, 60, 90]);
    engine.sim_midi(SIM_INPUT, 0.35, [0x80, 60, 30]);
    engine.advance(1.0);
    let takes = engine.finish_midi(now, engine.pos());
    let (on, off, _) = takes[0].notes[0];
    assert!(close(on, now + 0.1 - LATENCY), "{on} against {}", now + 0.1 - LATENCY);
    assert!(close(off, now + 0.35 - LATENCY), "{off}");
}

#[test]
fn capture_keeps_what_armed_tracks_heard_where_it_was_played_and_not_twice() {
    let mut song = Song::new();
    armed(&mut song, true);
    let mut engine = engine(&song);
    engine.set_midi_capture(300.0, vec![(song.track, MidiIn::default())]);
    // Stopped, with the playhead at 4 s: the stretch lands there.
    engine.set_playhead(4.0);
    engine.advance(0.05);
    engine.sim_midi(SIM_INPUT, 0.0, [0x90, 60, 100]);
    engine.sim_midi(SIM_INPUT, 0.25, [0x80, 60, 0]);
    engine.advance(0.5);
    // Then played from 1 s.
    engine.seek(1.0);
    engine.play();
    engine.advance(0.1);
    let now = engine.pos();
    engine.sim_midi(SIM_INPUT, 0.2, [0x90, 62, 100]);
    engine.sim_midi(SIM_INPUT, 0.3, [0x80, 62, 0]);
    engine.advance(0.5);
    assert!(engine.midi_capture_held() > 0.5);
    let takes = engine.capture_midi();
    assert_eq!(takes.len(), 2, "{takes:?}");
    let played = takes.iter().find(|t| t.playing).unwrap();
    let stood = takes.iter().find(|t| !t.playing).unwrap();
    assert!((stood.notes[0].0 - 4.0).abs() < 1e-9 && (stood.notes[0].1 - 4.25).abs() < 0.01, "{:?}", stood.notes);
    assert!((played.notes[0].0 - (now + 0.2 - LATENCY)).abs() < 1.0 / RATE as f64);
    assert!(engine.capture_midi().is_empty(), "nothing twice");
    // A track no longer armed lets go.
    engine.sim_midi(SIM_INPUT, 0.0, [0x90, 64, 100]);
    engine.advance(0.1);
    engine.set_midi_capture(300.0, vec![]);
    assert!(engine.capture_midi().is_empty());
}

#[test]
fn a_note_sounded_from_the_window_plays_for_its_length_and_is_not_recorded() {
    // Not armed: the Editor's notes are heard whatever the track listens to.
    let song = Song::new();
    let mut engine = engine(&song);
    engine.advance(0.05);
    engine.record_midi(vec![(song.track, MidiIn::default())]);
    engine.try_note(song.track, 0, 69, 100, 0.1);
    let x = left(&engine.advance_heard(0.3));
    let at = onset(&x, 0).expect("heard");
    assert!(at < 512, "at the next buffer: {at}");
    let f = crate::midi::frequency(&x, at + 100, at + 4000);
    assert!((f - hz(69)).abs() < 0.1, "{f}");
    assert!(x[RATE as usize / 5..].iter().all(|s| *s == 0.0), "it ends after its length");
    assert_eq!(song.heard.sounding.load(std::sync::atomic::Ordering::Relaxed), 0);
    // Another on the same track ends the one before it as it begins.
    engine.try_note(song.track, 0, 60, 100, 5.0);
    engine.advance(0.05);
    engine.try_note(song.track, 0, 62, 100, 5.0);
    let x = left(&engine.advance_heard(0.1));
    assert_eq!(song.heard.sounding.load(std::sync::atomic::Ordering::Relaxed), 1);
    let f = crate::midi::frequency(&x, 2000, 4400);
    assert!((f - hz(62)).abs() < 0.5, "{f}");
    let takes = engine.finish_midi(0.0, 1.0);
    assert!(takes.iter().all(|t| t.notes.is_empty()), "nothing of it is recorded");
}

#[test]
fn the_trackpad_plays_the_track_it_is_given_armed_or_not_and_no_other() {
    let mut song = Song::new();
    let mut engine = engine(&song);
    let pad = engine.trackpad_in();
    engine.advance(0.05);
    assert!(pad.send([0x99, 69, 127]), "the port is open");
    let x = left(&engine.advance_heard(0.1));
    assert!(x.iter().all(|s| *s == 0.0), "no track plays it yet");
    pad.send([0x89, 69, 0]);
    // An armed track that hears every port still does not hear the trackpad.
    armed(&mut song, true);
    engine.set_project(&song.project, &Media::new());
    engine.advance(0.05);
    pad.send([0x90, 69, 127]);
    let x = left(&engine.advance_heard(0.1));
    assert!(x.iter().all(|s| *s == 0.0), "every port leaves the trackpad out");
    pad.send([0x80, 69, 0]);
    armed(&mut song, false);
    engine.set_project(&song.project, &Media::new());
    engine.set_trackpad(Some(song.track));
    engine.advance(0.05);
    pad.send([0x90, 69, 127]);
    let x = left(&engine.advance_heard(0.2));
    let at = onset(&x, 0).expect("the track the trackpad plays hears it, not armed");
    let f = crate::midi::frequency(&x, at + 100, at + 4800);
    assert!((f - hz(69)).abs() < 0.1, "{f}");
    pad.send([0x80, 69, 0]);
    engine.set_trackpad(None);
    engine.advance(0.1);
    pad.send([0x90, 72, 127]);
    let x = left(&engine.advance_heard(0.1));
    assert!(x.iter().all(|s| *s == 0.0), "given back, not heard");
}

#[test]
fn step_input_hears_the_trackpad_while_it_plays_a_track_and_marks_its_notes() {
    let song = Song::new();
    let mut engine = engine(&song);
    let pad = engine.trackpad_in();
    engine.set_step_midi(Some(MidiIn::default()));
    pad.send([0x90, 36, 100]);
    engine.advance(0.02);
    assert!(engine.step_notes().is_empty(), "not while it plays no track");
    engine.set_trackpad(Some(song.track));
    pad.send([0x90, 38, 90]);
    engine.sim_midi(SIM_INPUT, 0.0, [0x90, 40, 80]);
    engine.advance(0.02);
    let notes = engine.step_notes();
    let got: Vec<_> = notes.iter().map(|n| (n.pitch, n.pad)).collect();
    assert_eq!(got, [(38, true), (40, false)]);
}
