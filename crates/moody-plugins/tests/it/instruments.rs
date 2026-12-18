//! The test instruments hosted (I-1, M5): an instrument track of each format plays the
//! notes of a MIDI item at their pitches from their frames, live and in a render, under
//! the no-allocation check; CLAP gets controllers as MIDI and both get the transport (the
//! VST3 process context had none before).

use crate::common::studio::*;
use crate::common::*;
use moody_model::*;
use serde_json::json;
use std::path::Path;

/// The test synth of a format, as `track.add_instrument` names it.
fn synth(format: PluginFormat) -> String {
    match format {
        PluginFormat::Clap => "clap:moody.test.synth".into(),
        PluginFormat::Vst3 => format!("vst3:{}", vst3::SYNTH),
    }
}

/// An instrument track of the format with an item of `clip` from 0.25 s, two seconds long.
fn studio(format: PluginFormat, clip: Clip) -> (Studio, TrackId, FxId) {
    let mut s = Studio::new();
    s.act("track.add_instrument", json!({ "kind": synth(format) }));
    let track = *s.session.view().selection.tracks.iter().next().unwrap();
    let lane = s.session.project().track(track).unwrap().lanes[0].id;
    s.session.edit("Notes", |t| t.apply(Op::InsertItem { lane, item: Item::new_midi(clip, 0.25, 2.0) })).unwrap();
    s.frame();
    let fx = s.fx(track)[0].id;
    (s, track, fx)
}

fn hz(pitch: u8) -> f64 {
    440.0 * 2f64.powf((pitch as f64 - 69.0) / 12.0)
}

/// The frequency of `x` from `a` to `b`, by its rising zero crossings.
fn frequency(x: &[f32], a: usize, b: usize) -> f64 {
    let crossings: Vec<f64> = (a + 1..b)
        .filter(|&i| x[i - 1] < 0.0 && x[i] >= 0.0)
        .map(|i| i as f64 - 1.0 + x[i - 1] as f64 / (x[i - 1] - x[i]) as f64)
        .collect();
    (crossings.len() - 1) as f64 * RATE as f64 / (crossings[crossings.len() - 1] - crossings[0])
}

fn frame(secs: f64) -> usize {
    (secs * RATE as f64).round() as usize
}

/// What the VST3 synth in `dir` says (`moody_test_vst3_synth`).
fn vst3_said(dir: &Path, what: u32) -> f64 {
    // SAFETY: the test plug-in's library, loaded already, with this function in it.
    unsafe {
        let library = libloading::Library::new(vst3_binary(&dir.join("moody-test.vst3"))).unwrap();
        let said: libloading::Symbol<unsafe extern "C" fn(u32) -> f64> = library.get(b"moody_test_vst3_synth").unwrap();
        said(what)
    }
}

/// A4 for a beat from the item's start, then E5 for half a beat on its third beat.
fn tune() -> Clip {
    Clip::new(vec![Note::new(0, PPQ, 69, 127), Note::new(2 * PPQ, PPQ / 2, 76, 127)], vec![])
}

fn plays_its_notes(format: PluginFormat) {
    let (s, _, _) = studio(format, tune());
    // Offline, through the render's own instance.
    let out = s.plugins.render(s.session.project(), &s.media, RATE as f64, 0.0, 2.0);
    let x = left(&out);
    let onset = x.iter().position(|v| v.abs() > 1e-6);
    assert_eq!(onset, Some(frame(0.25)), "on its frame");
    assert!((x[frame(0.25)] - 0.25).abs() < 1e-5, "velocity 127 is the voice's whole level");
    let f = frequency(&x, frame(0.3), frame(0.7));
    assert!((f - 440.0).abs() < 0.05, "{f}");
    assert!(x[frame(0.75)..frame(1.25)].iter().all(|v| *v == 0.0), "ended on its beat");
    assert_eq!(x[frame(0.75)..].iter().position(|v| v.abs() > 1e-6).map(|i| i + frame(0.75)), Some(frame(1.25)));
    let f = frequency(&x, frame(1.27), frame(1.49));
    assert!((f - hz(76)).abs() < 0.1, "{f}");
}

#[test]
fn the_clap_test_synth_plays_the_notes_of_a_midi_item() {
    plays_its_notes(PluginFormat::Clap);
}

#[test]
fn the_vst3_test_synth_plays_the_notes_of_a_midi_item() {
    plays_its_notes(PluginFormat::Vst3);
}

fn live(format: PluginFormat) -> (Studio, FxId) {
    let (mut s, _, fx) = studio(format, tune());
    s.engine.seek(0.0);
    s.engine.play();
    let x = left(&s.wait(1.5));
    let onset = x.iter().position(|v| v.abs() > 1e-6).unwrap();
    // The device's output latency is not taken off what is played: the onset is where the
    // transport put it.
    assert_eq!(onset, frame(0.25), "live, on its frame");
    (s, fx)
}

#[test]
fn a_clap_instrument_is_told_the_transport_and_gets_controllers_as_midi() {
    let mut controls = tune();
    controls.controls.push(Control { at: 0, ch: 0, kind: ControlKind::Cc(1), value: 99 });
    let (mut s, _, fx) = studio(PluginFormat::Clap, controls);
    s.engine.play();
    s.wait(1.5);
    s.engine.stop();
    s.wait(0.05);
    assert_eq!(s.value(fx, moody_test_clap_ids::NOTES), Some(2.0));
    assert_eq!(s.value(fx, moody_test_clap_ids::CC), Some(1099.0), "CC 1 at 99");
    assert_eq!(s.value(fx, moody_test_clap_ids::TEMPO), Some(120.0));
    let beat = s.value(fx, moody_test_clap_ids::BEAT).unwrap();
    assert!(beat > 2.8 && beat < 3.1, "a second and a half in at 120: {beat}");
    let (_s, _) = live(PluginFormat::Clap);
}

#[test]
fn a_vst3_instrument_is_told_the_transport_in_its_process_context() {
    let (mut s, _) = live(PluginFormat::Vst3);
    let dir = s.plugin_dir.path().to_owned();
    assert_eq!(vst3_said(&dir, 0), 2.0, "both notes");
    assert_eq!(vst3_said(&dir, 1), 120.0, "the tempo");
    let beat = vst3_said(&dir, 2);
    assert!(beat > 2.8 && beat < 3.1, "quarter notes from the start: {beat}");
    assert_eq!(vst3_said(&dir, 3), 0.0, "bar 1 starts at 0");
    assert_eq!(vst3_said(&dir, 4), 1.0, "playing");
    s.engine.stop();
    s.wait(0.05);
    s.engine.seek(2.5);
    s.engine.play();
    s.wait(0.1);
    assert_eq!(vst3_said(&dir, 3), 4.0, "bar 2 starts at 4 quarter notes");
}

#[test]
fn an_instrument_in_a_track_s_chain_gives_it_every_midi_input() {
    let mut s = Studio::new();
    let track = s.track(s.dc, |_| {});
    s.act("fx.add", json!({ "kind": synth(PluginFormat::Clap), "track": track.to_string() }));
    assert!(s.session.project().track(track).unwrap().takes_midi());
    let installed = s.session.installed().iter().find(|p| p.id == "moody.test.synth").unwrap().clone();
    assert!(installed.instrument);
    assert!(!s.session.installed().iter().find(|p| p.id == "moody.test.gain").unwrap().instrument);
}

/// The CLAP synth's parameters, as `moody-test-clap` numbers them.
mod moody_test_clap_ids {
    pub const NOTES: u32 = 0;
    pub const CC: u32 = 1;
    pub const TEMPO: u32 = 2;
    pub const BEAT: u32 = 3;
}
