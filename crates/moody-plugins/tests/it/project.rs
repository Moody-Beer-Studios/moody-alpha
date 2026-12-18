//! A plug-in in a project: in a chain, heard, rendered, saved, duplicated, missing, restarted,
//! removed and brought back, as the window drives it. Each runs for CLAP and for VST3, with
//! both installed.

use crate::common::studio::*;
use crate::common::*;
use moody_core::{Session, Store};
use moody_model::*;
use serde_json::json;

/// Close enough for sums of floats.
fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

/// The middle of a second, clear of fades and latency.
const MID: usize = RATE as usize / 2;

/// A test for each format.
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

both!(a_plugin_in_a_chain_changes_the_render_as_its_gain_says, a_vst3_plugin_in_a_chain_changes_the_render_too, chain);

fn chain(g: Gain) {
    let mut s = Studio::new();
    let track = s.track(s.dc, |_| {});
    assert!(near(s.render()[MID], 1.0));
    let fx = s.add(track, g);
    assert!(s.plugins.is_running(fx));
    assert_eq!(s.fx(track)[0].kind.name(), "Test Gain");
    assert!(near(s.render()[MID], 1.0), "unity by default");
    s.session.mark_saved();
    s.plugins.set_param(fx, PARAM_GAIN, g.value(0.5));
    // The engine is stopped: the value reaches the plug-in while it idles.
    s.wait(0.01);
    assert_eq!(s.value(fx, PARAM_GAIN), Some(g.value(0.5)));
    assert!(s.session.dirty(), "a plug-in's new settings are a change to the project");
    let render = s.render();
    assert!(near(render[MID], 0.5), "{}", render[MID]);
    // A render is the same every time and leaves the running instance as it was.
    assert_eq!(s.render(), render);
    assert_eq!(s.value(fx, PARAM_GAIN), Some(g.value(0.5)));
    assert_eq!(s.value(fx, PARAM_ACTIVATIONS), Some(1.0), "the render made its own instance");
    // Heard, too.
    s.engine.play();
    let heard = left(&s.wait(0.6));
    assert!(near(heard[MID], 0.5));
    assert_eq!(s.value(fx, PARAM_THREAD_ERRORS), Some(0.0), "every call came on the thread the format wants");
}

both!(settings_survive_save_load_and_render, vst3_settings_survive_save_load_and_render, save_load);

fn save_load(g: Gain) {
    let mut s = Studio::new();
    let track = s.track(s.dc, |_| {});
    let fx = s.add(track, g);
    s.plugins.set_param(fx, PARAM_GAIN, g.value(0.25));
    s.wait(0.01);
    // What the window's save does.
    let dir = tempfile::tempdir().unwrap();
    let store = Store::create(&dir.path().join("Song")).unwrap();
    s.plugins.store_states(&mut s.session);
    store.save(s.session.project()).unwrap();
    s.session.mark_saved();
    assert!(!s.session.dirty());
    let FxKind::Plugin { state, format, .. } = &s.fx(track)[0].kind else { panic!("not a plug-in") };
    assert!(state.is_some(), "the state is in the document");
    assert_eq!(*format, g.format);

    // Another Moody opens it, with the plug-ins installed where they are installed there.
    let (_, project) = Store::open(store.dir()).unwrap();
    let mut other = Studio::with(both(), Session::new(project));
    assert!(near(other.render()[MID], 0.25), "a render from the document's state");
    assert_eq!(other.value(fx, PARAM_GAIN), Some(g.value(0.25)), "the running instance has it too");
    other.engine.play();
    assert!(near(left(&other.wait(0.6))[MID], 0.25));
    // Nothing changed, so nothing is written.
    other.plugins.store_states(&mut other.session);
    assert_eq!(other.session.project().to_json(), std::fs::read_to_string(store.document()).unwrap());
}

both!(a_duplicated_track_keeps_the_plugin_settings, a_duplicated_track_keeps_the_vst3_plugin_settings, duplicate);

fn duplicate(g: Gain) {
    let mut s = Studio::new();
    let track = s.track(s.dc, |_| {});
    let fx = s.add(track, g);
    s.plugins.set_param(fx, PARAM_GAIN, g.value(0.5));
    s.wait(0.01);
    s.act("track.duplicate", json!({}));
    let tracks = &s.session.project().tracks;
    assert_eq!(tracks.len(), 2);
    let copy = tracks[1].props.fx[0].id;
    assert_ne!(copy, fx);
    assert_eq!(s.value(copy, PARAM_GAIN), Some(g.value(0.5)));
    assert!(near(s.render()[MID], 1.0), "two tracks at half");
    // Settings of the copy are its own.
    s.plugins.set_param(copy, PARAM_GAIN, g.value(2.0));
    s.wait(0.01);
    assert_eq!(s.value(fx, PARAM_GAIN), Some(g.value(0.5)));
    assert!(near(s.render()[MID], 2.5));
}

both!(
    a_missing_plugin_passes_the_sound_and_its_slot_comes_back_as_it_was,
    a_missing_vst3_plugin_passes_the_sound_and_its_slot_comes_back_as_it_was,
    missing
);

fn missing(g: Gain) {
    let mut s = Studio::new();
    let id = match g.format {
        PluginFormat::Clap => "com.nobody.verb",
        PluginFormat::Vst3 => "00000000000000000000000000000BAD",
    };
    let missing = FxSlot::new(FxKind::Plugin {
        format: g.format,
        id: id.into(),
        name: "Verb".into(),
        state: Some("c29tZXRoaW5nIG9ubHkgVmVyYiByZWFkcw==".into()),
    });
    let track = s.track(s.dc, |p| p.fx = vec![missing.clone()]);
    let dir = tempfile::tempdir().unwrap();
    let store = Store::create(&dir.path().join("Song")).unwrap();
    store.save(s.session.project()).unwrap();
    let bytes = std::fs::read(store.document()).unwrap();

    let (_, project) = Store::open(store.dir()).unwrap();
    let mut s = Studio::with(both(), Session::new(project));
    s.frame();
    assert!(near(s.render()[MID], 1.0), "passed through");
    s.engine.play();
    assert!(near(left(&s.wait(0.6))[MID], 1.0));
    let why = s.plugins.why_missing(&missing).unwrap();
    assert!(why.contains("Verb") && why.contains("not installed"), "{why}");
    assert!(s.messages.iter().any(|m| m.contains("Verb")), "the user is told: {:?}", s.messages);
    assert!(!s.plugins.is_missing(&FxSlot::new(FxKind::builtin("utility"))));
    // Edits elsewhere and saves leave the slot alone.
    s.session.view_mut().selection.tracks = [track].into();
    s.act("track.toggle_phase", json!({}));
    s.act("track.toggle_phase", json!({}));
    s.plugins.store_states(&mut s.session);
    store.save(s.session.project()).unwrap();
    assert_eq!(std::fs::read(store.document()).unwrap(), bytes, "byte for byte");
    assert_eq!(s.fx(track), [missing]);
}

/// A track of noise through the test gain, and the same noise inverted on a track without
/// fx: they cancel only if the plug-in's latency is made up for.
fn null_pair(s: &mut Studio, g: Gain) -> FxId {
    let a = s.track(s.noise, |_| {});
    let fx = s.add(a, g);
    s.track(s.noise, |p| p.phase = true);
    fx
}

/// Whether nine in ten samples are `value`: a loop's edges have fades.
fn mostly(samples: &[f32], value: f32) -> bool {
    samples.iter().filter(|x| near(**x, value)).count() * 10 >= samples.len() * 9
}

fn silent(samples: &[f32]) -> bool {
    samples.iter().all(|x| x.abs() < 1e-6)
}

both!(the_latency_a_plugin_reports_is_compensated, the_latency_a_vst3_plugin_reports_is_compensated, compensated);

fn compensated(g: Gain) {
    let mut s = Studio::new();
    let fx = null_pair(&mut s, g);
    assert_eq!(s.plugins.with_handle(fx, |h| h.latency()), Some(LATENCY));
    let render = s.render();
    assert!(silent(&render), "the render nulls");
    assert!(render.len() == RATE as usize);
    s.engine.play();
    let heard = left(&s.wait(1.2));
    assert!(silent(&heard), "playback nulls");
    // Not inverted, the copy adds to it instead.
    s.act("track.toggle_phase", json!({}));
    assert!(!silent(&s.render()));
}

both!(a_latency_change_after_instantiation_is_followed, a_vst3_latency_change_after_instantiation_is_followed, latency_change);

fn latency_change(g: Gain) {
    let mut s = Studio::new();
    let fx = null_pair(&mut s, g);
    s.engine.play();
    s.wait(0.1);
    s.plugins.set_param(fx, PARAM_LATENCY, 1000.0);
    // The new latency asks for a restart; the slot is left out of the plan until the audio
    // thread has let go of it, then prepared again and put back.
    for _ in 0..4 {
        s.wait(0.01);
    }
    assert_eq!(s.plugins.with_handle(fx, |h| h.latency()), Some(1000));
    assert_eq!(s.value(fx, PARAM_ACTIVATIONS), Some(2.0));
    s.engine.seek(0.0);
    s.wait(0.0);
    assert!(silent(&left(&s.wait(1.2))), "playback nulls with the new latency");
    assert!(silent(&s.render()), "and so does a render");
    assert_eq!(s.value(fx, PARAM_THREAD_ERRORS), Some(0.0));
}

both!(a_restart_request_is_honoured_while_playing, a_vst3_restart_request_is_honoured_while_playing, restart);

fn restart(g: Gain) {
    let mut s = Studio::new();
    let track = s.track(s.dc, |_| {});
    let fx = s.add(track, g);
    s.plugins.set_param(fx, PARAM_GAIN, g.value(0.5));
    s.engine.set_loop(Some((0.0, 1.0)));
    s.engine.play();
    s.wait(0.1);
    for n in 0..3 {
        s.plugins.set_param(fx, PARAM_RESTART, 1.0);
        for _ in 0..4 {
            s.wait(0.05);
        }
        assert_eq!(s.value(fx, PARAM_ACTIVATIONS), Some(2.0 + n as f64));
    }
    let heard = left(&s.wait(0.3));
    assert!(mostly(&heard, 0.5), "plays on as it did");
    assert_eq!(s.value(fx, PARAM_GAIN), Some(g.value(0.5)), "a restart keeps the settings");
    assert_eq!(s.value(fx, PARAM_THREAD_ERRORS), Some(0.0));
}

both!(removing_the_slot_while_playing_and_undoing_is_safe, removing_a_vst3_slot_while_playing_and_undoing_is_safe, remove_undo);

fn remove_undo(g: Gain) {
    let mut s = Studio::new();
    let track = s.track(s.dc, |_| {});
    let fx = s.add(track, g);
    s.plugins.set_param(fx, PARAM_GAIN, g.value(0.5));
    s.engine.set_loop(Some((0.0, 1.0)));
    s.engine.play();
    s.wait(0.1);
    for _ in 0..3 {
        s.act("fx.remove", json!({ "fx": fx.to_string() }));
        s.wait(0.05);
        assert!(mostly(&left(&s.wait(0.05)), 1.0), "gone from the sound");
        assert!(!s.plugins.is_running(fx), "and let go of once the audio thread gave it back");
        s.act("edit.undo", json!({}));
        assert!(s.plugins.is_running(fx));
        s.wait(0.05);
        assert!(mostly(&left(&s.wait(0.05)), 0.5), "back, with its settings");
        assert_eq!(s.value(fx, PARAM_GAIN), Some(g.value(0.5)));
    }
}

#[test]
fn an_edit_in_a_vst3_plugins_controller_is_heard_and_is_a_change_to_the_project() {
    let mut s = Studio::new();
    let track = s.track(s.dc, |_| {});
    let fx = s.add(track, VST3);
    s.engine.play();
    s.wait(0.1);
    s.session.mark_saved();
    // The test plug-in's controller turns its own gain knob, as its editor would.
    s.plugins.with_handle(fx, |h| h.set_param(vst3::PARAM_POKE, VST3.value(0.5)));
    s.wait(0.05);
    assert!(s.session.dirty(), "an edit in the plug-in is a change to the project");
    assert_eq!(s.value(fx, PARAM_GAIN), Some(VST3.value(0.5)));
    assert!(mostly(&left(&s.wait(0.3)), 0.5), "and is heard");
    s.plugins.store_states(&mut s.session);
    let state = s.fx(track)[0].kind.plugin_state().unwrap().unwrap();
    assert_eq!(&state[..4], b"MVS3", "both of its states, in Moody's container");
}

#[test]
fn the_same_plugin_in_both_formats_is_offered_twice_and_each_runs_as_its_own() {
    let mut s = Studio::new();
    let track = s.track(s.dc, |_| {});
    let a = s.add(track, CLAP);
    let b = s.add(track, VST3);
    let kinds: Vec<(PluginFormat, String)> = s
        .fx(track)
        .iter()
        .map(|slot| match &slot.kind {
            FxKind::Plugin { format, name, .. } => (*format, name.clone()),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(kinds, [(PluginFormat::Clap, "Test Gain".into()), (PluginFormat::Vst3, "Test Gain".into())]);
    s.plugins.set_param(a, PARAM_GAIN, CLAP.value(0.5));
    s.plugins.set_param(b, PARAM_GAIN, VST3.value(0.5));
    s.wait(0.01);
    assert!(near(s.render()[MID], 0.25), "one after the other");
    assert_eq!(s.plugins.with_handle(b, |h| h.info().format), Some(PluginFormat::Vst3));
}

#[test]
fn adding_a_plugin_is_one_undo_step_and_unknown_ones_are_refused() {
    let mut s = Studio::new();
    let track = s.track(s.dc, |_| {});
    let fx = s.add_gain(track);
    s.plugins.set_param(fx, PARAM_GAIN, 3.0);
    s.wait(0.01);
    // The change of its settings is a step of its own, ended by the action that follows.
    s.act("edit.undo", json!({}));
    s.wait(0.01);
    assert_eq!(s.value(fx, PARAM_GAIN), Some(1.0), "the change undone first");
    s.act("edit.undo", json!({}));
    assert!(s.fx(track).is_empty());
    s.wait(0.01);
    assert!(!s.plugins.is_running(fx));
    s.act("edit.redo", json!({}));
    s.act("edit.redo", json!({}));
    s.wait(0.01);
    assert_eq!(s.fx(track)[0].id, fx);
    assert_eq!(s.value(fx, PARAM_GAIN), Some(3.0), "it comes back as it went");
    assert!(near(s.render()[MID], 3.0));

    let refused = |s: &mut Studio, args| match s.session.run("fx.add", args) {
        Err(moody_core::Error::Refused(why)) => why,
        other => panic!("not refused: {other:?}"),
    };
    let why = refused(&mut s, json!({ "kind": "clap:com.nobody.verb" }));
    assert!(why.contains("no installed plug-in"), "{why}");
    let wrong = format!("clap:{}", vst3::GAIN);
    assert!(refused(&mut s, json!({ "kind": wrong })).contains("no installed plug-in"), "an id is of its format");
    let set = s.session.run("fx.set_param", json!({ "fx": fx.to_string(), "param": "gain", "value": 1.0 }));
    assert!(matches!(set, Err(moody_core::Error::Refused(_))));
    let names: Vec<String> = s.plugins.effects().iter().map(|e| format!("{} {}", e.key, e.vendor)).collect();
    let v = |id: &str| format!("vst3:{id} Moody");
    let own = [
        "eq",
        "compressor",
        "limiter",
        "gate",
        "saturator",
        "reverb",
        "shimmer",
        "plate",
        "spring",
        "gated",
        "reverse",
        "convolution",
        "cloud",
        "delay",
        "tape",
        "pitch_delay",
        "reverse_delay",
        "multi_tap",
        "granular_delay",
        "stutter",
        "overdrive",
        "distortion",
        "fuzz",
        "chorus",
        "flanger",
        "phaser",
        "vibrato",
        "tremolo",
        "amp",
        "cab",
        "wah",
        "octaver",
        "synth",
        "drums",
        "sampler",
        "piano",
        "board",
        "utility",
        "tuner",
        "analyser",
        "loudness",
    ]
    .map(|b| format!("{b} Moody"));
    assert_eq!(
        names,
        [
            &own[..],
            &[
                "clap:moody.test.gain Moody".into(),
                v(vst3::GAIN),
                "clap:moody.test.many Moody".into(),
                "clap:moody.test.mono Moody".into(),
                v(vst3::MONO),
                v(vst3::SPLIT),
            ],
        ]
        .concat()
    );
}
