//! Hosting the test plug-in in this process: listing, processing, parameters and state.

use crate::common::*;
use moody_plugins::{Fx, ParamChange, PluginHandle, describe_bundle};

const RATE: f64 = 48000.0;

fn gain() -> (Bundles, PluginHandle) {
    let (dir, path) = plugins();
    let handle = PluginHandle::load(&path, "moody.test.gain").unwrap();
    (dir, handle)
}

fn impulse(len: usize) -> (Vec<f32>, Vec<f32>) {
    let mut l = vec![0.0; len];
    let mut r = vec![0.0; len];
    l[0] = 1.0;
    r[0] = -1.0;
    (l, r)
}

#[test]
fn a_bundle_lists_its_plugins_with_their_ports_and_whether_they_are_effects() {
    let (_dir, path) = plugins();
    let plugins = describe_bundle(&path).unwrap();
    let ids: Vec<&str> = plugins.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["moody.test.gain", "moody.test.mono", "moody.test.synth", "moody.test.many"]);

    let gain = &plugins[0];
    assert_eq!((gain.name.as_str(), gain.vendor.as_str(), gain.version.as_str()), ("Test Gain", "Moody", "1.0.0"));
    assert_eq!(gain.features, ["audio-effect", "utility", "stereo"]);
    assert_eq!(gain.bundle, path);
    assert_eq!(gain.audio_inputs.len(), 1);
    assert_eq!(gain.audio_inputs[0].channels, 2);
    assert!(gain.audio_inputs[0].main);
    assert_eq!(gain.audio_outputs[0].port_type.as_deref(), Some("stereo"));
    assert!(gain.is_effect());

    assert_eq!(plugins[1].audio_outputs[0].channels, 1);
    assert!(plugins[1].is_effect());

    let synth = &plugins[2];
    assert!(synth.audio_inputs.is_empty());
    assert_eq!(synth.note_inputs, 1);
    assert!(synth.is_instrument());
    assert!(synth.is_effect(), "an instrument goes in a chain too");
}

#[test]
fn a_bundle_that_is_not_a_plugin_is_an_error_not_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("empty.clap");
    std::fs::write(&path, b"not a library").unwrap();
    assert!(describe_bundle(&path).is_err());
    assert!(PluginHandle::load(&path, "x").is_err());
    let (_dir, path) = plugins();
    assert!(PluginHandle::load(&path, "moody.test.nothing").unwrap_err().0.contains("no plug-in"));
}

#[test]
fn the_plugin_applies_its_gain_after_the_latency_it_reports() {
    let (_dir, mut handle) = gain();
    handle.set_param(PARAM_GAIN, 0.5);
    let mut fx = handle.take_fx().unwrap();
    assert!(handle.take_fx().is_none());
    fx.prepare(RATE, 256);
    assert!(fx.is_active());
    assert_eq!(fx.latency(), LATENCY);
    assert_eq!(handle.latency(), LATENCY);
    assert_eq!(fx.tail(), TAIL_FRAMES as f64 / RATE);

    // Longer than the largest block, so it is processed in pieces.
    let (mut l, mut r) = impulse(1000);
    fx.process(&mut l, &mut r);
    let at = l.iter().position(|s| *s != 0.0).unwrap();
    assert_eq!(at, LATENCY, "the impulse comes out after the reported latency");
    assert_eq!((l[at], r[at]), (0.5, -0.5));
    assert_eq!(l.iter().filter(|s| **s != 0.0).count(), 1);
    assert_eq!(handle.param_value(PARAM_THREAD_ERRORS), Some(0.0), "every call came on the thread CLAP wants");
}

#[test]
fn a_mono_plugin_gets_both_channels_mixed_and_feeds_both() {
    let (_dir, path) = plugins();
    let mut handle = PluginHandle::load(&path, "moody.test.mono").unwrap();
    let mut fx = handle.take_fx().unwrap();
    fx.prepare(RATE, 128);
    let mut l = vec![0.0; 128];
    let mut r = vec![0.0; 128];
    l[0] = 1.0;
    fx.process(&mut l, &mut r);
    assert_eq!((l[LATENCY], r[LATENCY]), (0.5, 0.5));
}

#[test]
fn parameters_set_from_the_host_reach_the_audio_and_changes_come_back() {
    let (_dir, mut handle) = gain();
    let params = handle.params();
    let names: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Gain", "Peak", "Thread errors", "Latency", "Activations", "Restart"]);
    assert_eq!((params[0].min, params[0].max, params[0].default), (0.0, 4.0, 1.0));
    assert!(params[0].automatable && !params[0].read_only);
    assert!(params[1].read_only && params[2].hidden);
    assert_eq!(handle.param_text(PARAM_GAIN, 0.5).as_deref(), Some("0.50"));
    assert_eq!(handle.param_from_text(PARAM_GAIN, "1.5"), Some(1.5));
    assert_eq!(handle.param_from_text(PARAM_GAIN, "loud"), None);

    let mut fx = handle.take_fx().unwrap();
    fx.prepare(RATE, 256);
    let block = |fx: &mut dyn Fx| {
        let (mut l, mut r) = (vec![0.25; 256], vec![0.25; 256]);
        fx.process(&mut l, &mut r);
        l[255]
    };
    assert_eq!(block(&mut fx), 0.25);

    // From the main thread, through the queue to the next block.
    handle.set_param(PARAM_GAIN, 2.0);
    assert_eq!(block(&mut fx), 0.5);
    assert_eq!(handle.param_value(PARAM_GAIN), Some(2.0));

    // From the audio thread, through Fx.
    fx.set_param(PARAM_GAIN, 0.0);
    assert_eq!(block(&mut fx), 0.0);

    // The plug-in reports its output peak as a read-only parameter from `process`.
    let tick = handle.tick();
    let peaks: Vec<f64> = tick
        .param_changes
        .iter()
        .filter_map(|c| match c {
            ParamChange::Value { id: PARAM_PEAK, value } => Some(*value),
            _ => None,
        })
        .collect();
    assert_eq!(peaks, [0.25, 0.5, 0.0], "one change per block whose peak moved");
    assert!(handle.tick().param_changes.is_empty());
    assert!(!tick.restart);
}

#[test]
fn state_saved_from_one_instance_restores_in_another() {
    let (_dir, mut handle) = gain();
    handle.set_param(PARAM_GAIN, 3.0);
    let state = handle.save_state().unwrap();
    drop(handle);

    let (_dir2, mut other) = gain();
    assert_eq!(other.param_value(PARAM_GAIN), Some(1.0));
    other.load_state(&state).unwrap();
    assert_eq!(other.param_value(PARAM_GAIN), Some(3.0));
    assert!(other.load_state(b"nonsense").is_err());

    let (_dir3, path) = plugins();
    let synth = PluginHandle::load(&path, "moody.test.synth").unwrap();
    assert!(synth.save_state().is_err(), "a plug-in without clap.state says so");
}

#[test]
fn preparing_again_at_a_new_rate_reactivates_and_reset_clears_the_delay() {
    let (_dir, mut handle) = gain();
    let mut fx = handle.take_fx().unwrap();
    fx.prepare(RATE, 64);
    let (mut l, mut r) = impulse(32);
    fx.process(&mut l, &mut r);
    fx.reset();
    let (mut l, mut r) = (vec![0.0; 128], vec![0.0; 128]);
    fx.process(&mut l, &mut r);
    assert!(l.iter().all(|s| *s == 0.0), "the impulse in the delay was cleared");

    fx.prepare(96000.0, 512);
    assert!(fx.is_active());
    assert_eq!(fx.tail(), TAIL_FRAMES as f64 / 96000.0);
    let (mut l, mut r) = impulse(512);
    fx.process(&mut l, &mut r);
    assert_eq!(l[LATENCY], 1.0);
    assert_eq!(handle.param_value(PARAM_THREAD_ERRORS), Some(0.0));
}

#[test]
fn a_handle_dropped_before_its_fx_leaves_the_fx_working() {
    let (_dir, mut handle) = gain();
    let mut fx = handle.take_fx().unwrap();
    fx.prepare(RATE, 128);
    drop(handle);
    let (mut l, mut r) = impulse(128);
    fx.process(&mut l, &mut r);
    assert_eq!(l[LATENCY], 1.0);
}
