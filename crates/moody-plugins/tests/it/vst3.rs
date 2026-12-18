//! Hosting the VST3 test plug-in in this process: listing, processing, parameters both ways,
//! and state, as `host.rs` does for CLAP.

use crate::common::vst3::*;
use crate::common::*;
use moody_plugins::{Fx, ParamChange, PluginFormat, PluginHandle, describe_bundle};

const RATE: f64 = 48000.0;

fn load(id: &str) -> (Bundles, PluginHandle) {
    let (dir, path) = vst3_plugins();
    let handle = PluginHandle::load(&path, id).unwrap();
    (dir, handle)
}

fn impulse(len: usize) -> (Vec<f32>, Vec<f32>) {
    let mut l = vec![0.0; len];
    let mut r = vec![0.0; len];
    l[0] = 1.0;
    r[0] = -1.0;
    (l, r)
}

/// One block of a constant through `fx`: the last sample out.
fn block(fx: &mut dyn Fx, x: f32) -> f32 {
    let (mut l, mut r) = (vec![x; 256], vec![x; 256]);
    fx.process(&mut l, &mut r);
    l[255]
}

#[test]
fn a_module_lists_its_plugins_from_the_factory_without_making_them() {
    let (_dir, path) = vst3_plugins();
    let plugins = describe_bundle(&path).unwrap();
    let ids: Vec<&str> = plugins.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, [GAIN, MONO, SYNTH, SPLIT], "audio modules only, not the split one's controller");
    let gain = &plugins[0];
    assert_eq!(gain.format, PluginFormat::Vst3);
    assert_eq!((gain.name.as_str(), gain.vendor.as_str(), gain.version.as_str()), ("Test Gain", "Moody", "1.0.0"));
    assert_eq!(gain.features, ["Fx", "Tools"]);
    assert_eq!(gain.bundle, path);
    assert!(gain.audio_inputs.is_empty(), "the buses are learnt when it is loaded");
    assert!(gain.is_effect());
    let synth = &plugins[2];
    assert!(synth.is_instrument(), "from its sub-categories");
    assert!(synth.is_effect(), "an instrument goes in a chain too");
}

#[test]
fn loading_learns_the_buses() {
    let (_dir, handle) = load(GAIN);
    let info = handle.info();
    assert_eq!(info.audio_inputs.len(), 1);
    assert!(info.audio_inputs[0].main);
    assert_eq!(info.audio_outputs[0].channels, 2);
    assert_eq!(info.audio_outputs[0].port_type.as_deref(), Some("stereo"));
    assert!(info.is_effect());
    let (_dir, synth) = load(SYNTH);
    assert!(synth.info().audio_inputs.is_empty());
    assert_eq!(synth.info().note_inputs, 1);
    assert!(synth.info().is_instrument());
}

#[test]
fn a_module_that_is_not_a_plugin_is_an_error_not_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("empty.vst3");
    std::fs::write(&path, b"not a library").unwrap();
    assert!(describe_bundle(&path).unwrap_err().0.contains("cannot load"));
    assert!(PluginHandle::load(&path, GAIN).is_err());
    let (_dir, path) = vst3_plugins();
    let missing = PluginHandle::load(&path, "4D6F6F64795465737456535400000099").unwrap_err();
    assert!(missing.0.contains("no plug-in"), "{missing}");
    assert!(PluginHandle::load(&path, "moody.test.gain").unwrap_err().0.contains("not a VST3 class id"));
}

#[test]
fn the_plugin_applies_its_gain_after_the_latency_it_reports() {
    let (_dir, mut handle) = load(GAIN);
    let mut fx = handle.take_fx().unwrap();
    assert!(handle.take_fx().is_none());
    fx.prepare(RATE, 256);
    assert!(fx.is_active());
    handle.set_param(PARAM_GAIN, 0.125);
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
    assert_eq!(handle.param_value(PARAM_THREAD_ERRORS), Some(0.0), "every call came on the thread VST3 wants");
    assert_eq!(handle.param_value(PARAM_ACTIVATIONS), Some(1.0));
}

#[test]
fn a_mono_plugin_keeps_its_buses_gets_both_channels_mixed_and_feeds_both() {
    let (_dir, mut handle) = load(MONO);
    assert_eq!(handle.info().audio_outputs[0].channels, 1);
    let mut fx = handle.take_fx().unwrap();
    fx.prepare(RATE, 128);
    let mut l = vec![0.0; 128];
    let mut r = vec![0.0; 128];
    l[0] = 1.0;
    fx.process(&mut l, &mut r);
    assert_eq!((l[LATENCY], r[LATENCY]), (0.5, 0.5));
}

#[test]
fn parameters_are_listed_with_their_units_steps_flags_and_the_plugins_text() {
    let (_dir, handle) = load(GAIN);
    let params = handle.params();
    let names: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Gain", "Peak", "Thread errors", "Latency", "Activations", "Restart", "Poke", "Zoom", "Connected"]);
    let gain = &params[0];
    assert_eq!((gain.min, gain.max, gain.default), (0.0, 1.0, 0.25), "normalised, as it has no steps");
    assert!(gain.automatable && !gain.read_only && !gain.stepped);
    assert!(params[1].read_only && params[2].hidden && params[2].read_only);
    let latency = &params[3];
    assert!(latency.stepped);
    assert_eq!((latency.max, latency.default), (MAX_LATENCY, LATENCY as f64), "a stepped one counts its steps");
    assert_eq!(latency.units, "smp");
    let zoom = &params[PARAM_ZOOM as usize];
    assert!(zoom.is_enum && zoom.stepped && !zoom.automatable);
    assert_eq!((zoom.max, zoom.default), (3.0, 1.0));
    assert_eq!(zoom.module, "Display/Size", "the unit's path");
    assert_eq!(gain.module, "");

    assert_eq!(handle.param_value(PARAM_GAIN), Some(0.25));
    assert_eq!(handle.param_text(PARAM_GAIN, 0.125).as_deref(), Some("0.50"));
    assert_eq!(handle.param_text(PARAM_LATENCY, 64.0).as_deref(), Some("64 smp"), "with its units");
    assert_eq!(handle.param_text(PARAM_ZOOM, 2.0).as_deref(), Some("Large"));
    assert_eq!(handle.param_from_text(PARAM_GAIN, "2"), Some(0.5));
    assert_eq!(handle.param_from_text(PARAM_GAIN, "loud"), None);
    assert_eq!(handle.param_value(1000), None);
}

#[test]
fn parameters_set_from_the_host_reach_the_processor_and_the_controller() {
    let (_dir, mut handle) = load(GAIN);
    let mut fx = handle.take_fx().unwrap();
    fx.prepare(RATE, 256);
    assert_eq!(block(&mut fx, 0.25), 0.25);

    // From the main thread: the controller at once, the processor with the next block.
    handle.set_param(PARAM_GAIN, 0.5);
    assert_eq!(handle.param_value(PARAM_GAIN), Some(0.5));
    assert_eq!(block(&mut fx, 0.25), 0.5);

    // From the audio thread, through Fx.
    fx.set_param(PARAM_GAIN, 0.0);
    assert_eq!(block(&mut fx, 0.25), 0.0);

    // A stepped one is set by its step.
    handle.set_param(PARAM_ZOOM, 3.0);
    assert_eq!(handle.param_value(PARAM_ZOOM), Some(3.0));

    // The processor reports its output peak; the controller is told, and so is Moody.
    let tick = handle.tick();
    let peaks: Vec<f64> = tick
        .param_changes
        .iter()
        .filter_map(|c| match c {
            ParamChange::Value { id: PARAM_PEAK, value } => Some(*value),
            _ => None,
        })
        .collect();
    assert_eq!(peaks, [0.0625, 0.125, 0.0], "one change per block whose peak moved, as a quarter of the peak");
    assert_eq!(handle.param_value(PARAM_PEAK), Some(0.0));
    assert!(handle.tick().param_changes.is_empty());
    assert!(!tick.restart);
    assert_eq!(handle.param_value(PARAM_THREAD_ERRORS), Some(0.0));
}

#[test]
fn values_set_while_stopped_reach_the_processor_through_idle() {
    let (_dir, mut handle) = load(GAIN);
    let mut fx = handle.take_fx().unwrap();
    fx.prepare(RATE, 256);
    handle.set_param(PARAM_GAIN, 0.75);
    fx.idle();
    let state = handle.save_state().unwrap();
    let (_dir2, mut other) = load(GAIN);
    other.load_state(&state).unwrap();
    assert_eq!(other.param_value(PARAM_GAIN), Some(0.75), "the processor had it before any block");
}

#[test]
fn an_edit_in_the_controller_reaches_the_processor_and_comes_back_as_a_gesture() {
    let (_dir, mut handle) = load(GAIN);
    let mut fx = handle.take_fx().unwrap();
    fx.prepare(RATE, 256);
    handle.tick();
    // The test plug-in's controller edits its gain as an editor's knob would.
    handle.set_param(PARAM_POKE, 0.125);
    assert_eq!(handle.param_value(PARAM_GAIN), Some(0.125));
    assert_eq!(block(&mut fx, 1.0), 0.5, "the processor has it");
    let changes: Vec<ParamChange> =
        handle.tick().param_changes.into_iter().filter(|c| !matches!(c, ParamChange::Value { id: PARAM_PEAK, .. })).collect();
    assert_eq!(
        changes,
        [
            ParamChange::Begin { id: PARAM_GAIN },
            ParamChange::Value { id: PARAM_GAIN, value: 0.125 },
            ParamChange::End { id: PARAM_GAIN }
        ]
    );
}

#[test]
fn state_holds_the_component_and_the_controller_and_restores_in_another() {
    let (_dir, mut handle) = load(GAIN);
    let mut fx = handle.take_fx().unwrap();
    fx.prepare(RATE, 256);
    handle.set_param(PARAM_GAIN, 0.75);
    handle.set_param(PARAM_ZOOM, 3.0);
    block(&mut fx, 0.0);
    let state = handle.save_state().unwrap();
    assert_eq!(&state[..4], b"MVS3");
    drop(fx);
    drop(handle);

    let (_dir2, mut other) = load(GAIN);
    assert_eq!((other.param_value(PARAM_GAIN), other.param_value(PARAM_ZOOM)), (Some(0.25), Some(1.0)));
    other.load_state(&state).unwrap();
    assert_eq!(other.param_value(PARAM_GAIN), Some(0.75), "the controller was given the component's state");
    assert_eq!(other.param_value(PARAM_ZOOM), Some(3.0), "and its own");
    let mut fx = other.take_fx().unwrap();
    fx.prepare(RATE, 256);
    assert_eq!(block(&mut fx, 1.0), 3.0, "the processor has it");
    assert!(other.load_state(b"nonsense").is_err());
    assert!(other.load_state(b"MVS3\x01\x05\x00").is_err(), "cut short");
}

#[test]
fn a_plugin_with_a_controller_of_its_own_is_connected_and_works_the_same() {
    let (_dir, mut handle) = load(SPLIT);
    assert_eq!(handle.param_value(PARAM_CONNECTED), Some(1.0), "the two sides greeted each other through the host");
    let mut fx = handle.take_fx().unwrap();
    fx.prepare(RATE, 256);
    handle.set_param(PARAM_GAIN, 0.5);
    assert_eq!(block(&mut fx, 0.25), 0.5);
    // What only the processor knows reaches its controller through the host.
    handle.tick();
    assert_eq!(handle.param_value(PARAM_ACTIVATIONS), Some(1.0));
    assert_eq!(handle.param_value(PARAM_PEAK), Some(0.125));
    handle.set_param(PARAM_ZOOM, 2.0);
    let state = handle.save_state().unwrap();
    let (_dir2, mut other) = load(SPLIT);
    other.load_state(&state).unwrap();
    assert_eq!((other.param_value(PARAM_GAIN), other.param_value(PARAM_ZOOM)), (Some(0.5), Some(2.0)));
    // An edit in its controller reaches its processor.
    handle.set_param(PARAM_POKE, 0.25);
    assert_eq!(block(&mut fx, 0.25), 0.25);
    handle.tick();
    assert_eq!(handle.param_value(PARAM_THREAD_ERRORS), Some(0.0));
}

#[test]
fn a_latency_change_asks_for_a_restart_and_holds_from_the_next_activation() {
    let (_dir, mut handle) = load(GAIN);
    let mut fx = handle.take_fx().unwrap();
    fx.prepare(RATE, 256);
    block(&mut fx, 0.0);
    handle.set_param(PARAM_LATENCY, 1000.0);
    let tick = handle.tick();
    assert!(tick.latency_changed && tick.restart);
    // Prepared again, as the engine does on a restart: what waits reaches the processor first.
    fx.prepare(RATE, 256);
    assert_eq!(fx.latency(), 1000);
    assert_eq!(handle.param_value(PARAM_ACTIVATIONS), Some(2.0));
    assert!(!handle.tick().restart);
    handle.set_param(PARAM_RESTART, 1.0);
    assert!(handle.tick().restart, "a reload is a restart");
    fx.prepare(RATE, 256);
    assert_eq!(handle.param_value(PARAM_ACTIVATIONS), Some(3.0));
    assert_eq!(handle.param_value(PARAM_THREAD_ERRORS), Some(0.0));
}

#[test]
fn preparing_again_at_a_new_rate_reactivates_and_reset_clears_the_delay() {
    let (_dir, mut handle) = load(GAIN);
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
    let (_dir, mut handle) = load(GAIN);
    let mut fx = handle.take_fx().unwrap();
    fx.prepare(RATE, 128);
    drop(handle);
    let (mut l, mut r) = impulse(128);
    fx.process(&mut l, &mut r);
    assert_eq!(l[LATENCY], 1.0);
}
