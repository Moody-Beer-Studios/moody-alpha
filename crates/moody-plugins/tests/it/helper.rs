//! Plug-ins hosted in a helper process (`moody-host`), behind the same handle and audio
//! half as one hosted here: the sound is bit for bit what the plug-in gives in process,
//! parameters, notes, the transport and state cross, a load holds nothing up, a helper that
//! is late or dead gives silence without the audio thread waiting past its patience or
//! allocating, and the helper goes when its host does. What a project does about a helper
//! that died or hangs is in `helper_reload`. Each runs for CLAP and for VST3
//! where the formats differ.
//!
//! The test plug-ins count what their host does wrong in the process that loaded them, so
//! every test asks the helper for that count (`behaved`): the `Bundles` of a test only sees
//! this process.

use crate::common::studio::*;
use crate::common::*;
use assert_no_alloc::assert_no_alloc;
use moody_core::Session;
use moody_dsp::midi::{MidiEvent, Transport};
use moody_model::*;
use moody_plugins::{Fx, HelperConfig, Hosting, LoadStep, ParamChange, Patience, PluginFx, PluginHandle, PluginInfo, PluginLoad};
use serde_json::json;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

macro_rules! both {
    ($clap:ident, $vst3:ident, $body:ident) => {
        #[test]
        fn $clap() {
            $body(CLAP)
        }

        #[test]
        fn $vst3() {
            $body(VST3)
        }
    };
}

const SLOW: Duration = Duration::from_millis(SLOW_MS);

/// The helper this package builds, with a patience no machine runs out of: a block that
/// came back silent for being late would not be the plug-in's.
pub(crate) fn config() -> HelperConfig {
    patient(Duration::from_secs(30))
}

pub(crate) fn patient(wait: Duration) -> HelperConfig {
    HelperConfig {
        program: env!("CARGO_BIN_EXE_moody-host").into(),
        args: Vec::new(),
        patience: Patience::fixed(wait),
        ..HelperConfig::new()
    }
}

/// What a load needs to know of a plug-in, without opening its bundle here.
pub(crate) fn info(bundle: &Path, id: &str) -> PluginInfo {
    PluginInfo {
        format: moody_plugins::format_of(bundle),
        bundle: bundle.to_owned(),
        id: id.into(),
        name: id.into(),
        vendor: String::new(),
        version: String::new(),
        description: String::new(),
        features: Vec::new(),
        audio_inputs: Vec::new(),
        audio_outputs: Vec::new(),
        note_inputs: 0,
        note_outputs: 0,
        not_an_effect: None,
    }
}

/// Polls until `done`, for what crosses the processes in its own time.
pub(crate) fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "never: {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The plug-in `id` of `bundle` in a helper of its own, starting with `state`.
pub(crate) fn hosted_with(bundle: &Path, id: &str, config: &HelperConfig, state: Option<&[u8]>) -> PluginHandle {
    let mut load = PluginLoad::start_hosted(&info(bundle, id), None, config, state);
    assert!(load.restores_state(), "the load is a helper's");
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let LoadStep::Done(handle) = load.step().unwrap() {
            assert!(handle.helper_pid().is_some());
            return handle;
        }
        assert!(Instant::now() < deadline, "the helper never loaded {id}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

pub(crate) fn hosted(bundle: &Path, id: &str) -> PluginHandle {
    hosted_with(bundle, id, &config(), None)
}

/// The test bundle of the gain's format in a directory of its own, and its plug-ins' ids.
struct Kit {
    _dir: Bundles,
    bundle: PathBuf,
    gain: &'static str,
    synth: &'static str,
}

fn kit(g: Gain) -> Kit {
    match g.format {
        PluginFormat::Clap => {
            let (dir, bundle) = plugins();
            Kit { _dir: dir, bundle, gain: "moody.test.gain", synth: "moody.test.synth" }
        }
        PluginFormat::Vst3 => {
            let (dir, bundle) = vst3_plugins();
            Kit { _dir: dir, bundle, gain: vst3::GAIN, synth: vst3::SYNTH }
        }
    }
}

/// The library inside a test bundle, and the function that tells how its host behaved.
pub(crate) fn told_by(bundle: &Path) -> (PathBuf, &'static str) {
    match moody_plugins::format_of(bundle) {
        PluginFormat::Clap => {
            (bundle.join("Contents").join("MacOS").join(bundle.file_stem().unwrap()), "moody_test_clap_misbehaviour")
        }
        PluginFormat::Vst3 => (vst3_binary(bundle), "moody_test_vst3_misbehaviour"),
    }
}

/// Fails when the helper that hosts `handle` did to the test plug-in what its format forbids.
pub(crate) fn behaved(handle: &PluginHandle, bundle: &Path) {
    let (library, symbol) = told_by(bundle);
    let said = handle.said_in_helper(&library, symbol).expect("the helper answers");
    assert_eq!(said, "", "the helper misbehaved toward the test plug-in");
    assert_eq!(handle.host_misbehaviour(), 0);
}

/// Noise that never repeats, the same every time.
struct Noise(u32);

impl Noise {
    fn take(&mut self, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|_| {
                self.0 ^= self.0 << 13;
                self.0 ^= self.0 >> 17;
                self.0 ^= self.0 << 5;
                (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
            })
            .collect()
    }
}

pub(crate) fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

/// What an audio thread does with a gain: blocks of all sizes (one longer than the largest
/// it was prepared for), values, a reset and an idle between them. Stereo, or one channel.
fn play_gain(fx: &mut PluginFx, g: Gain, mono: bool) -> Vec<f32> {
    let mut noise = Noise(0x2545_f491);
    let mut out = Vec::new();
    fx.set_param(PARAM_GAIN, g.value(0.5));
    for (n, frames) in [64, 256, 1000, 1, 17, 512, 300].into_iter().enumerate() {
        match n {
            2 => fx.set_param(PARAM_GAIN, g.value(0.25)),
            4 => fx.reset(),
            5 => fx.idle(),
            _ => {}
        }
        let (mut l, mut r) = (noise.take(frames), noise.take(frames));
        if mono {
            let mut spare = vec![0.0; frames];
            fx.process_mono(&mut l, &mut spare);
        } else {
            fx.process(&mut l, &mut r);
            out.extend(&r);
        }
        out.extend(&l);
    }
    out
}

both!(
    a_plugin_in_a_helper_sounds_bit_for_bit_as_it_does_in_process,
    a_vst3_plugin_in_a_helper_sounds_bit_for_bit_as_it_does_in_process,
    same_sound
);

fn same_sound(g: Gain) {
    let kit = kit(g);
    let mut here = PluginHandle::load(&kit.bundle, kit.gain).unwrap();
    let mut there = hosted(&kit.bundle, kit.gain);
    assert_eq!(there.info().name, here.info().name, "what loading it told came across");
    assert_eq!(there.info().audio_outputs, here.info().audio_outputs);
    assert_eq!(there.params(), here.params());
    assert_eq!(there.has_editor(), here.has_editor(), "as it says in process");
    let (mut a, mut b) = (here.take_fx().unwrap(), there.take_fx().unwrap());
    assert!(there.take_fx().is_none());
    assert!(!b.is_active());
    a.prepare(48000.0, 256);
    b.prepare(48000.0, 256);
    assert!(b.is_active());
    assert_eq!((b.latency(), there.latency()), (a.latency(), here.latency()));
    assert_eq!(b.latency(), LATENCY);
    assert_eq!(b.tail(), a.tail());
    assert_eq!(b.tail(), TAIL_FRAMES as f64 / 48000.0);
    assert_eq!(b.takes_notes(), a.takes_notes());
    assert_eq!(there.channels(), here.channels());
    let (dry, wet) = (play_gain(&mut a, g, false), play_gain(&mut b, g, false));
    assert!(dry.iter().any(|x| x.abs() > 0.1), "the plug-in played");
    assert!(bits(&dry) == bits(&wet), "the same frames, to the bit");
    assert_eq!(there.param_value(PARAM_ACTIVATIONS), Some(1.0), "read back with the answer that it was prepared");
    assert_eq!(there.param_value(PARAM_THREAD_ERRORS), Some(0.0), "every call came on the thread the format wants");
    assert!(there.audio_alive());
    drop(b);
    until("its audio half is known to be gone", || !there.audio_alive());
    behaved(&there, &kit.bundle);
}

both!(
    a_plugin_in_a_helper_plays_one_channel_as_it_does_in_process,
    a_vst3_plugin_in_a_helper_plays_one_channel_as_it_does_in_process,
    same_sound_mono
);

fn same_sound_mono(g: Gain) {
    let kit = kit(g);
    let mut here = PluginHandle::load(&kit.bundle, kit.gain).unwrap();
    let mut there = hosted(&kit.bundle, kit.gain);
    let (mut a, mut b) = (here.take_fx().unwrap(), there.take_fx().unwrap());
    // On both sides of a stereo layout and summed, then laid out mono, as a rack does.
    for channels in [2, 1] {
        assert_eq!(b.set_channels(channels), a.set_channels(channels));
        a.prepare(48000.0, 256);
        b.prepare(48000.0, 256);
        assert_eq!(there.channels(), here.channels());
        assert_eq!(there.channels(), Some(channels as u32));
        let (dry, wet) = (play_gain(&mut a, g, true), play_gain(&mut b, g, true));
        assert!(dry.iter().any(|x| x.abs() > 0.1));
        assert!(bits(&dry) == bits(&wet), "{channels} channels: the same frames, to the bit");
    }
    assert_eq!(there.param_value(PARAM_ACTIVATIONS), here.param_value(PARAM_ACTIVATIONS));
    assert_eq!(there.param_value(PARAM_THREAD_ERRORS), Some(0.0));
    behaved(&there, &kit.bundle);
}

/// Plays a block of `x` and gives its last frame: the gain, once the latency is behind.
fn block(fx: &mut PluginFx, x: f32) -> f32 {
    let (mut l, mut r) = (vec![x; 256], vec![x; 256]);
    fx.process(&mut l, &mut r);
    l[255]
}

both!(
    a_parameter_set_from_the_host_is_heard_and_read_back_from_a_helper,
    a_vst3_parameter_set_from_the_host_is_heard_and_read_back_from_a_helper,
    set_and_read
);

fn set_and_read(g: Gain) {
    let kit = kit(g);
    let here = PluginHandle::load(&kit.bundle, kit.gain).unwrap();
    here.params();
    let mut there = hosted(&kit.bundle, kit.gain);
    assert_eq!(there.param_value(PARAM_GAIN), here.param_value(PARAM_GAIN), "its value came with the load");
    let mut fx = there.take_fx().unwrap();
    fx.prepare(48000.0, 256);
    assert_eq!(block(&mut fx, 1.0), 1.0);
    there.set_param(PARAM_GAIN, g.value(0.5));
    assert_eq!(there.param_value(PARAM_GAIN), Some(g.value(0.5)), "held as set meanwhile");
    // It crosses on the control channel and goes in with a block, in its own time.
    until("the value set is heard", || block(&mut fx, 1.0) == 0.5);
    // Out of its range the plug-in holds something else, and that is what comes back.
    let (most, held) = match g.format {
        PluginFormat::Clap => (9.0, 4.0),
        PluginFormat::Vst3 => (2.0, 1.0),
    };
    there.set_param(PARAM_GAIN, most);
    until("the plug-in's own value is read back", || {
        block(&mut fx, 0.0);
        there.tick();
        there.param_value(PARAM_GAIN) == Some(held)
    });
    assert_eq!(block(&mut fx, 0.25), 1.0, "four times");
    // While the transport stands still it is taken in all the same: only idling hands it
    // on here, and what comes back is again the plug-in's own (nothing below its range).
    there.set_param(PARAM_GAIN, -3.0);
    until("an idle audio thread hands it on", || {
        fx.idle();
        there.tick();
        there.param_value(PARAM_GAIN) == Some(0.0)
    });
    assert_eq!(block(&mut fx, 1.0), 0.0);
    there.set_param(PARAM_GAIN, g.value(0.5));
    until("and back", || block(&mut fx, 1.0) == 0.5);
    // The plug-in's texts, the first time from the helper and then from what was kept.
    for value in [g.value(0.5), g.value(1.0), g.value(0.5)] {
        assert_eq!(there.param_text(PARAM_GAIN, value), here.param_text(PARAM_GAIN, value));
    }
    assert_eq!(there.param_text(PARAM_GAIN, g.value(0.5)).as_deref(), Some("0.50"));
    assert_eq!(there.param_from_text(PARAM_GAIN, "1.5"), here.param_from_text(PARAM_GAIN, "1.5"));
    assert_eq!(there.param_from_text(PARAM_GAIN, "loud"), None);
    assert_eq!(there.param_value(PARAM_THREAD_ERRORS), Some(0.0));
    behaved(&there, &kit.bundle);
}

both!(
    a_parameter_the_plugin_changes_arrives_from_a_helper,
    a_vst3_parameter_the_plugin_changes_arrives_from_a_helper,
    plugin_changes
);

fn plugin_changes(g: Gain) {
    let kit = kit(g);
    let mut there = hosted(&kit.bundle, kit.gain);
    let mut fx = there.take_fx().unwrap();
    fx.prepare(48000.0, 256);
    assert!(there.tick().param_changes.is_empty());
    // The gains report their output's peak from the audio thread.
    let (mut changes, peak) = (Vec::new(), g.value(0.75));
    until("the peak it reports arrives", || {
        block(&mut fx, 0.75);
        changes.extend(there.tick().param_changes);
        changes.iter().any(|c| matches!(c, ParamChange::Value { id: PARAM_PEAK, value } if *value == peak))
    });
    until("and is what its value reads", || {
        there.tick();
        there.param_value(PARAM_PEAK) == Some(peak)
    });
    behaved(&there, &kit.bundle);
}

both!(
    a_plugin_in_a_helper_that_asks_for_a_restart_is_prepared_again_with_its_new_latency,
    a_vst3_plugin_in_a_helper_that_asks_for_a_restart_is_prepared_again_with_its_new_latency,
    restart
);

fn restart(g: Gain) {
    let kit = kit(g);
    let mut there = hosted(&kit.bundle, kit.gain);
    let mut fx = there.take_fx().unwrap();
    fx.prepare(48000.0, 256);
    block(&mut fx, 0.0);
    assert!(!there.tick().restart);
    there.set_param(PARAM_LATENCY, 1000.0);
    let mut changed = false;
    until("the restart it asks for arrives", || {
        block(&mut fx, 0.0);
        let tick = there.tick();
        changed |= tick.latency_changed;
        tick.restart
    });
    assert!(changed || g.format == PluginFormat::Clap, "a VST3 plug-in says its latency changed");
    assert!(there.tick().restart, "asked for until it is prepared again");
    assert_eq!(fx.latency(), LATENCY, "the old one holds until then");
    fx.prepare(48000.0, 256);
    assert_eq!((fx.latency(), there.latency()), (1000, 1000));
    assert_eq!(there.param_value(PARAM_ACTIVATIONS), Some(2.0));
    assert!(!there.tick().restart);
    // Prepared again for nothing, it stays as it is, as in process.
    fx.prepare(48000.0, 256);
    assert_eq!(there.param_value(PARAM_ACTIVATIONS), Some(2.0));
    // And at a new rate it is activated again.
    fx.prepare(96000.0, 128);
    assert_eq!(there.param_value(PARAM_ACTIVATIONS), Some(3.0));
    assert_eq!(fx.tail(), TAIL_FRAMES as f64 / 96000.0);
    assert_eq!(there.param_value(PARAM_THREAD_ERRORS), Some(0.0));
    behaved(&there, &kit.bundle);
}

/// What an audio thread does with an instrument: the transport, notes at frames of blocks
/// (one longer than the largest block, with a note in each of its pieces), a block with
/// none and one that was given none.
fn play_synth(fx: &mut PluginFx) -> Vec<f32> {
    let mut out = Vec::new();
    let mut run = |fx: &mut PluginFx, frames: usize, notes: Option<(&[MidiEvent], u32)>| {
        let (mut l, mut r) = (vec![0.0; frames], vec![0.0; frames]);
        if let Some((events, from)) = notes {
            fx.notes(events, from);
        }
        fx.process(&mut l, &mut r);
        out.extend(&l);
        out.extend(&r);
    };
    fx.transport(&Transport {
        playing: true,
        bpm: 97.0,
        beat: 3.5,
        secs: 2.0,
        bar_beat: 0.0,
        bar: 0,
        signature: (3, 4),
        looping: None,
        key: None,
    });
    run(fx, 600, Some((&[MidiEvent::note_on(10, 0, 69, 127), MidiEvent::note_on(300, 0, 76, 64)], 0)));
    run(fx, 200, Some((&[], 0)));
    // Counted from where the block is in the one the events were placed in.
    run(fx, 100, Some((&[MidiEvent::note_off(1040, 0, 69, 0), MidiEvent::note_on(1090, 0, 60, 100)], 1000)));
    run(fx, 256, None);
    run(fx, 64, Some((&[MidiEvent::note_off(0, 0, 76, 0), MidiEvent::note_off(63, 0, 60, 0)], 0)));
    run(fx, 128, None);
    out
}

both!(
    notes_play_the_test_synth_in_a_helper_as_they_do_in_process,
    notes_play_the_vst3_test_synth_in_a_helper_as_they_do_in_process,
    same_notes
);

fn same_notes(g: Gain) {
    let kit = kit(g);
    let mut here = PluginHandle::load(&kit.bundle, kit.synth).unwrap();
    let mut there = hosted(&kit.bundle, kit.synth);
    assert!(there.info().is_instrument());
    let (mut a, mut b) = (here.take_fx().unwrap(), there.take_fx().unwrap());
    a.prepare(48000.0, 256);
    b.prepare(48000.0, 256);
    assert!(a.takes_notes() && b.takes_notes());
    let (dry, wet) = (play_synth(&mut a), play_synth(&mut b));
    assert_eq!(dry.iter().position(|x| *x != 0.0), Some(10), "from the first note's frame");
    assert!(dry[2 * 600 + 2 * 200..].iter().any(|x| x.abs() > 0.05), "the later notes too");
    assert!(dry[dry.len() - 2 * 128..].iter().all(|x| *x == 0.0), "every note ended");
    assert!(bits(&dry) == bits(&wet), "the same frames, to the bit");
    if g.format == PluginFormat::Clap {
        // The CLAP synth tells what it was given: three notes, and the transport.
        until("what the synth was told is read back", || {
            there.tick();
            there.param_value(0) == Some(3.0)
        });
        for (id, what) in [(2, "the tempo"), (3, "the beat"), (4, "playing")] {
            assert_eq!(there.param_value(id), here.param_value(id), "{what}");
        }
        assert_eq!((there.param_value(2), there.param_value(3), there.param_value(4)), (Some(97.0), Some(3.5), Some(1.0)));
    }
    behaved(&there, &kit.bundle);
}

both!(
    state_saved_in_a_helper_restores_in_process_and_the_other_way_round,
    vst3_state_saved_in_a_helper_restores_in_process_and_the_other_way_round,
    state_crosses
);

fn state_crosses(g: Gain) {
    let kit = kit(g);
    // Playing, as a project's plug-ins are: a value reaches the plug-in through its blocks.
    let playing = |mut handle: PluginHandle, value: f64, gain: f32| {
        handle.params();
        let mut fx = handle.take_fx().unwrap();
        fx.prepare(48000.0, 256);
        handle.set_param(PARAM_GAIN, value);
        until("the value is heard", || block(&mut fx, 1.0) == gain);
        (handle, fx)
    };
    let fresh = |value: f64, gain: f32| playing(PluginHandle::load(&kit.bundle, kit.gain).unwrap(), value, gain);
    // Saved in a helper, restored here.
    let (mut there, _fx) = playing(hosted(&kit.bundle, kit.gain), g.value(0.5), 0.5);
    let saved = there.save_state().unwrap();
    assert_eq!(saved, fresh(g.value(0.5), 0.5).0.save_state().unwrap(), "the bytes it gives in process");
    let (mut here, _fx_here) = fresh(g.value(2.0), 2.0);
    here.load_state(&saved).unwrap();
    assert_eq!(here.param_value(PARAM_GAIN), Some(g.value(0.5)));
    // Saved here, restored in the helper: its values are known with the answer.
    let saved = fresh(g.value(0.25), 0.25).0.save_state().unwrap();
    there.load_state(&saved).unwrap();
    assert_eq!(there.param_value(PARAM_GAIN), Some(g.value(0.25)));
    assert_eq!(there.save_state().unwrap(), saved);
    assert!(there.load_state(b"not a state").is_err());
    assert_eq!(there.param_value(PARAM_GAIN), Some(g.value(0.25)), "as it was");
    // And one that starts with it, as a project's plug-ins do, plays with it.
    let mut started = hosted_with(&kit.bundle, kit.gain, &config(), Some(&saved));
    assert_eq!(started.param_value(PARAM_GAIN), Some(g.value(0.25)));
    let mut fx = started.take_fx().unwrap();
    fx.prepare(48000.0, 256);
    block(&mut fx, 1.0);
    assert_eq!(block(&mut fx, 1.0), 0.25);
    behaved(&there, &kit.bundle);
    behaved(&started, &kit.bundle);
}

both!(
    a_slow_plugin_loads_in_a_helper_without_holding_up_its_caller,
    a_slow_vst3_plugin_loads_in_a_helper_without_holding_up_its_caller,
    load_holds_nothing_up
);

fn load_holds_nothing_up(g: Gain) {
    let dir = slow();
    let (bundle, id) = match g.format {
        PluginFormat::Clap => (dir.path().join("moody-slow.clap"), "moody.test.gain"),
        PluginFormat::Vst3 => (dir.path().join("moody-slow.vst3"), vst3::GAIN),
    };
    let woken = Arc::new(AtomicBool::new(false));
    let waker: moody_plugins::Waker = Arc::new({
        let woken = woken.clone();
        move || woken.store(true, Ordering::SeqCst)
    });
    let started = Instant::now();
    let mut load = PluginLoad::start_hosted(&info(&bundle, id), Some(waker), &config(), None);
    let mut longest = started.elapsed();
    let mut waits = 0;
    let handle = loop {
        let step = Instant::now();
        let done = load.due();
        assert!(!load.started(), "none of its phases runs here");
        let stepped = load.step().unwrap();
        longest = longest.max(step.elapsed());
        match stepped {
            LoadStep::Done(handle) => break handle,
            LoadStep::Waiting => assert!(!done),
            LoadStep::Stepped => panic!("a helper's load has no phase on this thread"),
        }
        waits += 1;
        assert!(started.elapsed() < Duration::from_secs(60), "it never loaded");
        std::thread::sleep(Duration::from_millis(2));
    };
    // Its entry and its instance each took their time, in the helper.
    assert!(started.elapsed() >= SLOW * 2, "{:?}", started.elapsed());
    assert!(longest < SLOW / 3, "a call waited {longest:?}");
    assert!(waits > 20, "the caller came round {waits} times meanwhile");
    assert!(woken.load(Ordering::SeqCst), "a window that sleeps is woken when the helper has answered");
    assert_eq!(handle.info().name, "Test Gain");
    behaved(&handle, &bundle);
    // And one given up while it loads is let go of at once.
    let load = PluginLoad::start_hosted(&info(&bundle, id), None, &config(), None);
    let dropped = Instant::now();
    drop(load);
    assert!(dropped.elapsed() < SLOW / 3);
}

#[test]
fn a_plugin_that_cannot_be_loaded_in_a_helper_says_why() {
    let (_dir, bundle) = plugins();
    let failed = |info: PluginInfo, config: HelperConfig| {
        let mut load = PluginLoad::start_hosted(&info, None, &config, None);
        until("the load is over", || load.due());
        load.step().unwrap_err().0
    };
    assert!(failed(info(&bundle, "moody.test.nothing"), config()).contains("no plug-in"));
    let mut nowhere = config();
    nowhere.program = "/nowhere/moody-host".into();
    assert!(failed(info(&bundle, "moody.test.gain"), nowhere).contains("could not start"));
    // A helper that dies while it loads: the bundle that crashes whoever opens it.
    let dir = tempfile::tempdir().unwrap();
    let crash = bundle_unkept(&bundle, dir.path(), "moody-crash");
    assert!(failed(info(&crash, "moody.test.gain"), config()).contains("crashed"));
}

/// A copy of a test bundle under another name in `dir`, never loaded in this process.
fn bundle_unkept(bundle: &Path, dir: &Path, name: &str) -> PathBuf {
    let ext = bundle.extension().unwrap().to_string_lossy();
    let from = told_by(bundle).0;
    let to = dir.join(format!("{name}.{ext}"));
    let binary = to.join(from.strip_prefix(bundle).unwrap()).with_file_name(name);
    std::fs::create_dir_all(binary.parent().unwrap()).unwrap();
    std::fs::copy(from, &binary).unwrap();
    let plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\
         <key>CFBundleExecutable</key><string>{name}</string>\
         <key>CFBundlePackageType</key><string>BNDL</string></dict></plist>\n"
    );
    std::fs::write(to.join("Contents").join("Info.plist"), plist).unwrap();
    to
}

unsafe extern "C" {
    fn _dyld_image_count() -> u32;
    fn _dyld_get_image_name(index: u32) -> *const std::ffi::c_char;
}

/// Whether a library from under a folder whose path has `part` in it is loaded here.
fn loaded_here(part: &str) -> bool {
    // SAFETY: the system's list of this process's libraries; a name may be gone (null) when
    // another thread unloads one meanwhile.
    (0..unsafe { _dyld_image_count() }).any(|i| unsafe {
        let name = _dyld_get_image_name(i);
        !name.is_null() && std::ffi::CStr::from_ptr(name).to_string_lossy().contains(part)
    })
}

both!(
    the_library_of_a_plugin_in_a_helper_is_never_loaded_in_this_process,
    the_library_of_a_vst3_plugin_in_a_helper_is_never_loaded_in_this_process,
    not_loaded_here
);

fn not_loaded_here(g: Gain) {
    let kit = kit(g);
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().file_name().unwrap().to_string_lossy().into_owned();
    let bundle = bundle_unkept(&kit.bundle, dir.path(), "moody-test");
    let mut there = hosted(&bundle, kit.gain);
    let mut fx = there.take_fx().unwrap();
    fx.prepare(48000.0, 256);
    there.set_param(PARAM_GAIN, g.value(0.5));
    until("it plays", || block(&mut fx, 1.0) == 0.5);
    let state = there.save_state().unwrap();
    there.load_state(&state).unwrap();
    assert!(!loaded_here(&part), "loaded, played and saved without its library here");
    behaved(&there, &bundle);
    // And the check sees one that is.
    let _here = PluginHandle::load(&bundle, kit.gain).unwrap();
    assert!(loaded_here(&part));
}

#[test]
fn a_stopped_transport_wakes_the_helper_only_for_what_waits_and_now_and_then() {
    let (_dir, bundle) = plugins();
    let mut gain = hosted(&bundle, "moody.test.gain");
    let mut fx = gain.take_fx().unwrap();
    fx.prepare(48000.0, 256);
    let idles = |gain: &PluginHandle| gain.block_costs().expect("it is in a helper").idles;
    idles(&gain);
    // A stopped transport idles every buffer: hundreds a second, and the helper is woken for
    // one in each 50 ms.
    let started = Instant::now();
    for _ in 0..2000 {
        fx.idle();
    }
    let most = 1 + (started.elapsed().as_millis() / 50) as u64;
    let woken = idles(&gain);
    assert!((1..=most).contains(&woken), "{woken} of 2000 idle blocks went across, at most {most} were to");
    // A value set meanwhile goes at once.
    fx.set_param(PARAM_GAIN, 0.5);
    fx.idle();
    assert_eq!(idles(&gain), 1, "what waits is handed on with the next idle block");
    fx.idle();
    assert_eq!(idles(&gain), 0);
    // And what the plug-in asks for itself, now and then.
    std::thread::sleep(Duration::from_millis(60));
    fx.idle();
    assert_eq!(idles(&gain), 1);
}

#[test]
fn playing_through_a_helper_allocates_nothing_on_this_side() {
    let (_dir, bundle) = plugins();
    let (mut l, mut r, mut spare) = (vec![0.5; 1000], vec![0.5; 1000], vec![0.0; 1000]);
    // An instrument: the transport, notes, blocks longer than its largest, resets, idling.
    let mut synth = hosted(&bundle, "moody.test.synth");
    let mut fx = synth.take_fx().unwrap();
    fx.prepare(48000.0, 256);
    let notes = [MidiEvent::note_on(3, 0, 60, 100), MidiEvent::note_off(700, 0, 60, 0)];
    assert_no_alloc(|| {
        for i in 0..20 {
            fx.transport(&Transport { playing: true, beat: i as f64, ..Default::default() });
            fx.notes(&notes, 0);
            fx.process(&mut l, &mut r);
            fx.reset();
            fx.idle();
            fx.process_mono(&mut l, &mut spare);
            let _ = (fx.latency(), fx.tail(), fx.takes_notes());
        }
    });
    behaved(&synth, &bundle);
    // An effect: values from both threads, and its own changes coming back.
    let mut gain = hosted(&bundle, "moody.test.gain");
    let mut fx = gain.take_fx().unwrap();
    fx.prepare(48000.0, 256);
    gain.set_param(PARAM_GAIN, 2.0);
    assert_no_alloc(|| {
        for i in 0..20 {
            fx.set_param(PARAM_GAIN, 1.0 + i as f64 * 0.1);
            fx.process(&mut l, &mut r);
            fx.idle();
        }
    });
    let mut changes = Vec::new();
    until("its changes come back", || {
        changes.extend(gain.tick().param_changes);
        !changes.is_empty()
    });
    behaved(&gain, &bundle);
}

pub(crate) fn signal(pid: u32, signal: i32) {
    // SAFETY: a signal to a helper this test started.
    assert_eq!(unsafe { libc::kill(pid as i32, signal) }, 0, "no process {pid}");
}

/// Whether process `pid` is there.
pub(crate) fn runs(pid: u32) -> bool {
    // SAFETY: signal 0 only asks.
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

both!(
    killing_the_helper_gives_silence_at_once_without_allocating_and_is_reported,
    killing_a_vst3_plugins_helper_gives_silence_at_once_without_allocating_and_is_reported,
    killed
);

fn killed(g: Gain) {
    let kit = kit(g);
    // A patience that would show: a block that waited it out would take half a minute.
    let mut there = hosted(&kit.bundle, kit.gain);
    let mut fx = there.take_fx().unwrap();
    fx.prepare(48000.0, 256);
    assert_eq!(block(&mut fx, 0.5), 0.5);
    assert_eq!(there.failure(), None);
    behaved(&there, &kit.bundle);
    let pid = there.helper_pid().unwrap();
    signal(pid, libc::SIGKILL);
    let (mut l, mut r) = (vec![0.0; 256], vec![0.0; 256]);
    let (mut longest, mut silent_from) = (Duration::ZERO, None);
    assert_no_alloc(|| {
        for n in 0..400 {
            l.fill(0.5);
            r.fill(0.5);
            let started = Instant::now();
            fx.process(&mut l, &mut r);
            longest = longest.max(started.elapsed());
            let silent = l.iter().chain(&r).all(|x| *x == 0.0);
            // Blocks it still played before the signal landed are its own; none after.
            assert!(silent || (silent_from.is_none() && l[255] == 0.5 && r[255] == 0.5));
            if silent {
                silent_from.get_or_insert(n);
            }
            fx.idle();
            fx.reset();
            fx.set_param(PARAM_GAIN, g.value(1.0));
        }
    });
    assert!(silent_from.is_some_and(|n| n < 300), "silent from block {silent_from:?}");
    assert!(longest < Duration::from_secs(2), "a block waited {longest:?} for a dead helper");
    until("it is reported", || {
        there.tick();
        there.failure().is_some()
    });
    let why = there.failure().unwrap();
    assert!(why.contains("crashed") && why.contains("SIGKILL"), "{why}");
    // What is asked of it fails without waiting, and what it last told is still read.
    let asked = Instant::now();
    assert!(there.save_state().is_err());
    assert!(there.load_state(b"x").is_err());
    assert_eq!(there.param_text(PARAM_GAIN, 0.123), None);
    there.set_param(PARAM_GAIN, 2.0);
    assert!(!there.params().is_empty());
    // Prepared again, as a restart or another device would, it stays silent: not passed through.
    assert!(!fx.set_channels(1));
    fx.prepare(44100.0, 512);
    assert!(asked.elapsed() < Duration::from_secs(2));
    assert_eq!(block(&mut fx, 0.5), 0.0);
    let mut x = vec![0.5; 64];
    fx.process_mono(&mut x, &mut [0.0; 64]);
    assert!(x.iter().all(|v| *v == 0.0));
    until("its process is gone", || !runs(pid));
}

/// Lets a stopped helper run again when its test ends, however it ends: a stopped process
/// would outlive it.
pub(crate) struct Resume(pub u32);

impl Drop for Resume {
    fn drop(&mut self) {
        // SAFETY: a signal to a helper this test started.
        unsafe { libc::kill(self.0 as i32, libc::SIGCONT) };
    }
}

#[test]
fn a_helper_that_misses_the_deadline_gives_a_silent_block_and_is_not_asked_until_it_has_caught_up() {
    let (_dir, bundle) = plugins();
    let patience = Duration::from_millis(300);
    let mut there = hosted_with(&bundle, "moody.test.synth", &patient(patience), None);
    let mut fx = there.take_fx().unwrap();
    fx.prepare(48000.0, 256);
    // With buffers made beforehand: part of this runs where nothing may be allocated.
    let (mut l, mut r) = (vec![0.0; 256], vec![0.0; 256]);
    let mut sounds = |fx: &mut PluginFx, notes: &[MidiEvent]| {
        l.fill(0.0);
        r.fill(0.0);
        fx.notes(notes, 0);
        fx.process(&mut l, &mut r);
        l.iter().any(|x| *x != 0.0)
    };
    // A helper that stands still: there, and never done.
    let pid = there.helper_pid().unwrap();
    let _resume = Resume(pid);
    signal(pid, libc::SIGSTOP);
    let (mut first, mut rest) = (Duration::ZERO, Duration::ZERO);
    assert_no_alloc(|| {
        let started = Instant::now();
        assert!(!sounds(&mut fx, &[MidiEvent::note_on(0, 0, 69, 127)]));
        first = started.elapsed();
        let started = Instant::now();
        for _ in 0..50 {
            assert!(!sounds(&mut fx, &[]));
            fx.idle();
        }
        rest = started.elapsed();
    });
    assert!(first >= patience * 9 / 10 && first < patience * 4, "the block it was asked for waited {first:?}");
    assert!(rest < patience / 2, "the next fifty were not asked for, and took {rest:?}");
    assert_eq!(there.failure(), None, "late is not gone");
    signal(pid, libc::SIGCONT);
    // Caught up, it is asked again; the note of a block it was not asked for was kept, and
    // the one of the block it was late with it had already.
    until("it plays again", || sounds(&mut fx, &[]));
    assert!(!sounds(&mut fx, &[MidiEvent::note_off(0, 0, 69, 0)]) || !sounds(&mut fx, &[]), "and its note ends");
    there.tick();
    assert_eq!(there.failure(), None);
    behaved(&there, &bundle);
}

#[test]
fn a_note_of_a_block_the_helper_was_not_asked_for_is_played_with_the_next() {
    let (_dir, bundle) = plugins();
    let patience = Duration::from_millis(200);
    let mut there = hosted_with(&bundle, "moody.test.synth", &patient(patience), None);
    let mut fx = there.take_fx().unwrap();
    fx.prepare(48000.0, 256);
    let mut run = |notes: &[MidiEvent]| {
        let (mut l, mut r) = (vec![0.0; 256], vec![0.0; 256]);
        fx.notes(notes, 0);
        fx.process(&mut l, &mut r);
        l.iter().any(|x| *x != 0.0)
    };
    let pid = there.helper_pid().unwrap();
    let _resume = Resume(pid);
    signal(pid, libc::SIGSTOP);
    assert!(!run(&[]), "late");
    assert!(!run(&[MidiEvent::note_on(100, 0, 60, 127)]), "not asked: the note waits");
    signal(pid, libc::SIGCONT);
    until("the note sounds once the helper is asked again", || run(&[]));
    until("its count says one note", || {
        there.tick();
        there.param_value(0) == Some(1.0)
    });
    behaved(&there, &bundle);
}

#[test]
fn a_helper_that_stops_reading_holds_nothing_up_and_is_not_responding_until_it_reads_again() {
    let (_dir, bundle) = plugins();
    let stall = Duration::from_millis(300);
    let mut there = hosted_with(&bundle, "moody.test.gain", &HelperConfig { stall, ..config() }, None);
    let pid = there.helper_pid().unwrap();
    let _resume = Resume(pid);
    signal(pid, libc::SIGSTOP);
    // Far more than a pipe holds, as a state of megabytes would be: none of it waits for
    // the helper to read.
    let started = Instant::now();
    for n in 0..20_000 {
        there.editors_away(n % 2 == 0);
    }
    assert!(started.elapsed() < Duration::from_secs(2), "the asks waited {:?}", started.elapsed());
    until("it is not responding", || there.stalled().is_some());
    assert_eq!(there.stalled().as_deref(), Some("its helper stopped reading what Moody asks"));
    assert_eq!(there.failure(), None, "stopped is not gone");
    signal(pid, libc::SIGCONT);
    until("it reads again", || {
        there.tick();
        there.stalled().is_none()
    });
    assert_eq!(there.failure(), None);
    behaved(&there, &bundle);
}

/// The host of the test below: loads a plug-in in a helper, says which process that is and
/// dies as a crash does, without a word to the helper.
#[test]
#[ignore = "run by the_helper_goes_when_its_host_does, as the host that dies"]
fn a_host_that_dies() {
    let Some(bundle) = std::env::var_os("MOODY_TEST_DYING_HOST") else { return };
    let handle = hosted(Path::new(&bundle), "moody.test.gain");
    println!("helper-pid={}", handle.helper_pid().unwrap());
    // SAFETY: this process kills itself, as nothing can be said or tidied after.
    unsafe { libc::kill(libc::getpid(), libc::SIGKILL) };
}

#[test]
fn the_helper_goes_when_its_host_does() {
    // Let go of: the helper is told, and ends.
    let (_dir, bundle) = plugins();
    let mut there = hosted(&bundle, "moody.test.gain");
    let pid = there.helper_pid().unwrap();
    let fx = there.take_fx().unwrap();
    drop(there);
    std::thread::sleep(Duration::from_millis(50));
    assert!(runs(pid), "its audio half still holds it");
    drop(fx);
    until("a helper whose halves are both gone ends", || !runs(pid));
    // A host that dies with no time to say so: this test binary run again as that host.
    let mut host = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "helper::a_host_that_dies", "--nocapture", "--test-threads=1"])
        .env("MOODY_TEST_DYING_HOST", &bundle)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let lines = BufReader::new(host.stdout.take().unwrap()).lines();
    // On the line libtest began with the test's name.
    let pid = lines.map_while(Result::ok).find_map(|l| l.split("helper-pid=").nth(1)?.trim().parse::<u32>().ok());
    let pid = pid.expect("the host said which process its helper is");
    assert!(!host.wait().unwrap().success(), "the host died");
    until("the helper of a host that died ends", || !runs(pid));
    // And one whose host closes its stdin before asking anything.
    let mut bare = Command::new(env!("CARGO_BIN_EXE_moody-host")).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert!(bare.try_wait().unwrap().is_none(), "it waits to be asked");
    drop(bare.stdin.take());
    let ended = Instant::now();
    until("a helper whose stdin closed ends", || bare.try_wait().unwrap().is_some());
    assert!(ended.elapsed() < Duration::from_secs(5));
}

/// The helper this package builds, with the patience the engine's device asks for: the
/// simulated one's.
pub(crate) fn of_device() -> HelperConfig {
    let helper = HelperConfig { patience: Patience::of_device(), ..config() };
    assert!(helper.patience.follows_device());
    helper
}

/// A studio whose plug-ins are hosted in helpers from the first on, its plug-ins loaded.
pub(crate) fn studio_in_helpers(plugin_dir: Bundles, session: Session) -> Studio {
    studio_hosted(plugin_dir, session, of_device())
}

pub(crate) fn studio_hosted(plugin_dir: Bundles, session: Session, helper: HelperConfig) -> Studio {
    let mut s = Studio::opening_in(plugin_dir, session, Hosting::Helper(helper));
    s.loaded();
    s
}

pub(crate) fn helper_of(s: &Studio, fx: FxId) -> Option<u32> {
    s.plugins.with_handle(fx, |h| h.helper_pid()).flatten()
}

pub(crate) fn bundle_of(s: &Studio, g: Gain) -> PathBuf {
    s.plugin_dir.path().join(match g.format {
        PluginFormat::Clap => "moody-test.clap",
        PluginFormat::Vst3 => "moody-test.vst3",
    })
}

/// Most of `samples` are `value`.
pub(crate) fn mostly(samples: &[f32], value: f32) -> bool {
    samples.iter().filter(|x| (**x - value).abs() < 1e-5).count() > samples.len() * 3 / 4
}

/// A stereo track of noise and a mono one of DC, each through the gain, set to a half and
/// a quarter; then the first second, played from the start.
fn two_tracks(s: &mut Studio, g: Gain) -> (FxId, FxId, Vec<f32>) {
    let a = s.track(s.noise, |_| {});
    let fx_a = s.add(a, g);
    let b = s.track(s.dc, |p| p.format = ChannelFormat::Mono);
    let fx_b = s.add(b, g);
    assert!(s.plugins.set_param(fx_a, PARAM_GAIN, g.value(0.5)));
    assert!(s.plugins.set_param(fx_b, PARAM_GAIN, g.value(0.25)));
    s.engine.set_loop(Some((0.0, 1.0)));
    s.engine.play();
    // Each value has arrived once its plug-in's peak is its gain's: of DC a quarter, of
    // noise no more than a half.
    until("both values have arrived", || {
        s.wait(0.05);
        let noise = s.value(fx_a, PARAM_PEAK).is_some_and(|p| p > 0.0 && p <= g.value(0.5));
        noise && s.value(fx_b, PARAM_PEAK) == Some(g.value(0.25))
    });
    s.engine.stop();
    s.wait(0.05);
    s.engine.set_loop(None);
    s.engine.seek(0.0);
    s.wait(0.0);
    s.engine.play();
    let heard = s.wait(1.0);
    (fx_a, fx_b, heard)
}

both!(
    a_project_plays_through_helpers_as_it_does_in_process,
    a_project_plays_through_vst3_helpers_as_it_does_in_process,
    same_project
);

fn same_project(g: Gain) {
    let mut here = Studio::new();
    let (here_a, here_b, dry) = two_tracks(&mut here, g);
    let mut there = studio_in_helpers(both(), Session::new(Project::new()));
    let (fx_a, fx_b, wet) = two_tracks(&mut there, g);
    assert!(helper_of(&there, fx_a).is_some() && helper_of(&there, fx_b).is_some());
    assert_ne!(helper_of(&there, fx_a), helper_of(&there, fx_b), "a helper each");
    assert!(dry.iter().any(|x| x.abs() > 0.1));
    assert!(bits(&dry) == bits(&wet), "the same second, to the bit");
    assert_eq!(there.plugins.with_handle(fx_a, |h| h.latency()), Some(LATENCY));
    assert_eq!(there.plugins.with_handle(fx_b, |h| h.channels()), Some(Some(1)), "laid out mono on the mono track");
    assert_eq!(there.plugins.has_editor(fx_a), here.plugins.has_editor(here_a));
    assert!(there.plugins.why_missing(&there.session.project().tracks[0].props.fx[0]).is_none());
    // Its settings go into the document as they do from here, and a render (in process,
    // with those settings) is the same.
    for s in [&mut here, &mut there] {
        s.engine.stop();
        s.wait(0.05);
        s.plugins.store_states(&mut s.session);
    }
    let states = |s: &Studio| -> Vec<Option<String>> {
        let tracks = &s.session.project().tracks;
        tracks.iter().map(|t| t.props.fx[0].kind.plugin_state().map(|state| base64::encode(&state.unwrap()))).collect()
    };
    assert_eq!(states(&there), states(&here));
    assert!(states(&there).iter().all(Option::is_some));
    assert!(bits(&there.render()) == bits(&here.render()));
    for fx in [fx_a, fx_b] {
        assert_eq!(there.value(fx, PARAM_THREAD_ERRORS), Some(0.0));
        let bundle = bundle_of(&there, g);
        there.plugins.with_handle(fx, |h| behaved(h, &bundle));
    }
    // The project a studio of helpers made opens in process with its settings, and the
    // other way round.
    let (project_there, project_here) = (there.session.project().clone(), here.session.project().clone());
    drop((here, there));
    let reopened = Studio::with(both(), Session::new(project_there));
    assert_eq!(reopened.value(fx_a, PARAM_GAIN), Some(g.value(0.5)));
    assert_eq!(helper_of(&reopened, fx_a), None, "in process");
    let reopened = studio_in_helpers(both(), Session::new(project_here));
    assert!(helper_of(&reopened, here_a).is_some());
    assert_eq!(reopened.value(here_a, PARAM_GAIN), Some(g.value(0.5)));
    assert_eq!(reopened.value(here_b, PARAM_GAIN), Some(g.value(0.25)));
}

both!(
    a_slow_plugin_loads_in_a_helper_without_holding_up_a_frame_and_is_heard_once_ready,
    a_slow_vst3_plugin_loads_in_a_helper_without_holding_up_a_frame_and_is_heard_once_ready,
    frames_go_on
);

fn frames_go_on(g: Gain) {
    let mut s = studio_in_helpers(slow(), Session::new(Project::new()));
    let track = s.track(s.dc, |_| {});
    s.engine.set_loop(Some((0.0, 1.0)));
    s.engine.play();
    s.wait(0.05);
    let started = Instant::now();
    s.act_now("fx.add", json!({ "kind": g.key, "track": track.to_string() }));
    let mut longest = started.elapsed();
    let slot = s.fx(track)[0].clone();
    assert!(s.plugins.is_loading(slot.id) && !s.plugins.is_running(slot.id));
    assert_eq!(s.plugins.why_missing(&slot), None, "loading is not missing");
    let (mut frames, mut heard) = (0, Vec::new());
    while s.plugins.loading().is_some() || s.plugins.load_due() {
        assert!(started.elapsed() < Duration::from_secs(60), "it never loaded");
        heard.extend(s.engine.advance_heard(0.01));
        let frame = Instant::now();
        s.frame();
        longest = longest.max(frame.elapsed());
        frames += 1;
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(started.elapsed() >= SLOW * 2);
    assert!(longest < SLOW / 3, "a frame took {longest:?}: none waits for any of the load");
    assert!(frames > 20, "{frames} frames came while it loaded");
    assert!(mostly(&left(&heard), 1.0), "the slot passed the sound through meanwhile");
    assert!(s.plugins.is_running(slot.id));
    assert!(helper_of(&s, slot.id).is_some());
    assert!(s.plugins.set_param(slot.id, PARAM_GAIN, g.value(0.5)));
    until("it is heard", || mostly(&left(&s.wait(0.05)), 0.5));
    assert_eq!(s.value(slot.id, PARAM_ACTIVATIONS), Some(1.0));
    let bundle = s.plugin_dir.path().join(if g.format == PluginFormat::Clap { "moody-slow.clap" } else { "moody-slow.vst3" });
    s.plugins.with_handle(slot.id, |h| behaved(h, &bundle));
}

#[test]
fn a_restart_asked_for_in_a_helper_is_followed_by_the_engine() {
    let mut s = studio_in_helpers(both(), Session::new(Project::new()));
    // Noise through the plug-in and the same noise inverted: they cancel only while the
    // plug-in's latency is made up for.
    let a = s.track(s.noise, |_| {});
    let fx = s.add(a, CLAP);
    s.track(s.noise, |p| p.phase = true);
    let silent = |x: &[f32]| x.iter().all(|v| v.abs() < 1e-6);
    s.engine.play();
    s.wait(0.1);
    s.plugins.set_param(fx, PARAM_LATENCY, 1000.0);
    until("the engine has prepared it again with its new latency", || {
        s.wait(0.01);
        s.plugins.with_handle(fx, |h| h.latency()) == Some(1000) && s.value(fx, PARAM_ACTIVATIONS) == Some(2.0)
    });
    for _ in 0..4 {
        s.wait(0.01);
    }
    s.engine.seek(0.0);
    s.wait(0.0);
    assert!(silent(&left(&s.wait(1.2))), "playback nulls with the new latency");
    assert_eq!(s.value(fx, PARAM_THREAD_ERRORS), Some(0.0));
    let bundle = bundle_of(&s, CLAP);
    s.plugins.with_handle(fx, |h| behaved(h, &bundle));
}

#[test]
fn the_app_hosts_in_helpers_of_its_own_binary_unless_the_environment_asks_for_its_process() {
    // What the app reads as it starts (`Hosting::from_env`), without changing this process's
    // environment under the tests beside this one.
    assert_eq!(moody_plugins::HOST_ENV, "MOODY_PLUGIN_HOST");
    assert!(matches!(Hosting::asked(Some("process")), Hosting::InProcess));
    for value in [None, Some("helper"), Some("anything else")] {
        let Hosting::Helper(helper) = Hosting::asked(value) else { panic!("{value:?} asks for helpers") };
        assert!(helper.patience.follows_device());
        // The running binary run again, never a `moody-host` an earlier build left beside it.
        assert_eq!(helper.program, std::env::current_exe().unwrap());
        assert_eq!(helper.args, [moody_plugins::SERVE_HOST]);
    }
    // What cannot be its own helper, as a test binary, has the `moody-host` this package builds.
    let helper = HelperConfig::new();
    assert_eq!(helper.program.file_name().unwrap(), "moody-host");
    assert!(helper.program.is_file() && helper.args.is_empty());
    // A `Plugins` nobody told, as in the tests, hosts in its own process.
    let mut s = Studio::new();
    let track = s.track(s.dc, |_| {});
    let fx = s.add_gain(track);
    assert_eq!(helper_of(&s, fx), None);
    assert_eq!(s.plugins.with_handle(fx, |h| h.failure()), Some(None));
}
