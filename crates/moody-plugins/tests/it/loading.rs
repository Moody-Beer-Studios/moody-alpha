//! Plug-ins load in the background of the window: a frame never waits for a whole load, the
//! slot passes the sound through until its instance is ready, and what needs the instance
//! (a render, a save, an editor) does not mistake a loading slot for an empty one. Each runs
//! for CLAP and for VST3, with the test plug-ins in their slow mode.

use crate::common::studio::*;
use crate::common::*;
use moody_core::{Session, Store};
use moody_model::*;
use serde_json::json;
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

fn silent(samples: &[f32]) -> bool {
    samples.iter().all(|x| x.abs() < 1e-6)
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

/// The middle of a second, clear of fades and latency.
const MID: usize = RATE as usize / 2;

/// Runs frames, playing `secs` before each, until no plug-in loads. Returns how long each
/// frame took and what was heard meanwhile.
fn load_while_playing(s: &mut Studio, secs: f64) -> (Vec<Duration>, Vec<f32>) {
    let deadline = Instant::now() + Duration::from_secs(20);
    let (mut frames, mut heard) = (Vec::new(), Vec::new());
    while s.plugins.loading().is_some() || s.plugins.load_due() {
        assert!(Instant::now() < deadline, "the plug-ins never finished loading");
        heard.extend(s.engine.advance_heard(secs));
        let started = Instant::now();
        s.frame();
        frames.push(started.elapsed());
        if !s.plugins.load_due() {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    (frames, heard)
}

both!(
    a_slow_plugin_loads_without_holding_up_a_frame_and_is_heard_once_ready,
    a_slow_vst3_plugin_loads_without_holding_up_a_frame_and_is_heard_once_ready,
    in_the_background
);

fn in_the_background(g: Gain) {
    let mut s = Studio::with(slow(), Session::new(Project::new()));
    // Noise through the plug-in, and the same noise inverted: they cancel when the slot
    // passes the sound through, and once it runs only if its latency is made up for.
    let a = s.track(s.noise, |_| {});
    s.track(s.noise, |p| p.phase = true);
    s.engine.play();
    s.wait(0.05);
    let started = Instant::now();
    s.act_now("fx.add", json!({ "kind": g.key, "track": a.to_string() }));
    let took = started.elapsed();
    assert!(took < SLOW / 3, "the frame that added it took {took:?}");
    let slot = s.fx(a)[0].clone();
    assert!(s.plugins.is_loading(slot.id) && !s.plugins.is_running(slot.id));
    assert_eq!(s.plugins.why_missing(&slot), None, "loading is not missing");
    assert_eq!(s.plugins.loading(), Some((1, 1)));
    assert!(!s.plugins.set_param(slot.id, PARAM_GAIN, g.value(0.5)), "nothing to set yet");

    let (frames, heard) = load_while_playing(&mut s, 0.01);
    assert!(frames.len() >= 4, "a phase a frame: {frames:?}");
    assert!(frames.iter().all(|f| *f < SLOW * 2), "never more than one slow phase in a frame: {frames:?}");
    assert!(frames.iter().filter(|f| **f < SLOW / 3).count() >= 2, "frames came while it loaded: {frames:?}");
    assert!(silent(&left(&heard)), "the slot passed the sound through");
    assert!(s.plugins.is_running(slot.id) && !s.plugins.is_loading(slot.id));
    assert_eq!(s.plugins.loading(), None);
    assert_eq!(s.plugins.with_handle(slot.id, |h| h.latency()), Some(LATENCY));
    s.engine.seek(0.0);
    s.wait(0.0);
    assert!(silent(&left(&s.wait(1.2))), "in, with its latency made up for");
    assert_eq!(s.value(slot.id, PARAM_ACTIVATIONS), Some(1.0), "activated once");
    // And it is what is heard.
    assert!(s.plugins.set_param(slot.id, PARAM_GAIN, g.value(0.5)));
    s.engine.seek(0.0);
    s.wait(0.0);
    assert!(!silent(&left(&s.wait(0.6))));
    assert_eq!(s.value(slot.id, PARAM_THREAD_ERRORS), Some(0.0));
}

both!(two_slow_plugins_never_load_in_the_same_frame, two_slow_vst3_plugins_never_load_in_the_same_frame, two_at_once);

fn two_at_once(g: Gain) {
    let mut s = Studio::with(slow(), Session::new(Project::new()));
    let (a, b) = (s.track(s.dc, |_| {}), s.track(s.dc, |_| {}));
    s.act_now("fx.add", json!({ "kind": g.key, "track": a.to_string() }));
    s.act_now("fx.add", json!({ "kind": g.key, "track": b.to_string() }));
    assert_eq!(s.plugins.loading(), Some((1, 2)));
    let mut counts = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(20);
    while let Some(count) = s.plugins.loading() {
        assert!(Instant::now() < deadline);
        counts.push(count);
        let started = Instant::now();
        s.frame();
        let took = started.elapsed();
        assert!(took < SLOW * 2, "a frame took {took:?}: two loads in it");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(counts.contains(&(2, 2)), "{counts:?}");
    s.frame();
    assert!(s.fx(a).iter().chain(&s.fx(b)).all(|f| s.plugins.is_running(f.id)));
    assert_eq!(s.plugins.loading(), None);
}

/// A project with the test gain on a track of DC at a quarter, saved in `store`.
fn saved_at_a_quarter(g: Gain, dir: &std::path::Path) -> (Store, FxId) {
    let mut s = Studio::with(slow(), Session::new(Project::new()));
    let track = s.track(s.dc, |_| {});
    let fx = s.add(track, g);
    s.plugins.set_param(fx, PARAM_GAIN, g.value(0.25));
    s.wait(0.01);
    let store = Store::create(&dir.join("Song")).unwrap();
    s.plugins.store_states(&mut s.session);
    store.save(s.session.project()).unwrap();
    (store, fx)
}

both!(
    a_save_while_a_plugin_loads_keeps_its_stored_state,
    a_save_while_a_vst3_plugin_loads_keeps_its_stored_state,
    save_while_loading
);

fn save_while_loading(g: Gain) {
    let dir = tempfile::tempdir().unwrap();
    let (store, fx) = saved_at_a_quarter(g, dir.path());
    let bytes = std::fs::read(store.document()).unwrap();
    let (_, project) = Store::open(store.dir()).unwrap();
    let mut s = Studio::opening(slow(), Session::new(project));
    assert!(s.plugins.is_loading(fx));
    // Saved at every step of the load, it is the same file.
    let deadline = Instant::now() + Duration::from_secs(20);
    while s.plugins.is_loading(fx) {
        assert!(Instant::now() < deadline);
        s.plugins.store_states(&mut s.session);
        store.save(s.session.project()).unwrap();
        assert_eq!(std::fs::read(store.document()).unwrap(), bytes, "byte for byte");
        s.frame();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(s.value(fx, PARAM_GAIN), Some(g.value(0.25)), "it loaded with that state");
    s.plugins.store_states(&mut s.session);
    store.save(s.session.project()).unwrap();
    assert_eq!(std::fs::read(store.document()).unwrap(), bytes);
}

both!(a_render_waits_for_the_plugins_being_loaded, a_render_waits_for_the_vst3_plugins_being_loaded, render_waits);

fn render_waits(g: Gain) {
    let dir = tempfile::tempdir().unwrap();
    let (store, fx) = saved_at_a_quarter(g, dir.path());
    let (_, project) = Store::open(store.dir()).unwrap();
    let mut s = Studio::opening(slow(), Session::new(project));
    assert!(s.plugins.is_loading(fx));
    assert!(near(s.render()[MID], 0.25), "the plug-in is in the render");
    // The load is done; the next frame puts it in the engine.
    assert_eq!(s.plugins.loading(), None);
    s.frame();
    assert!(s.plugins.is_running(fx));
    s.engine.play();
    assert!(near(left(&s.wait(0.6))[MID], 0.25));
}

both!(
    a_slot_removed_or_undone_while_it_loads_gets_no_instance,
    a_vst3_slot_removed_or_undone_while_it_loads_gets_no_instance,
    gone_while_loading
);

fn gone_while_loading(g: Gain) {
    let mut s = Studio::with(slow(), Session::new(Project::new()));
    let track = s.track(s.dc, |_| {});
    // Removed while its library opens.
    s.act_now("fx.add", json!({ "kind": g.key, "track": track.to_string() }));
    let fx = s.fx(track)[0].id;
    s.act_now("fx.remove", json!({ "fx": fx.to_string() }));
    assert!(!s.plugins.is_loading(fx));
    // Undone while it is being made, a phase in.
    s.act_now("edit.undo", json!({}));
    assert!(s.plugins.is_loading(fx));
    let deadline = Instant::now() + Duration::from_secs(20);
    while !s.plugins.load_due() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    s.frame();
    assert!(s.session.undo());
    s.frame();
    assert!(!s.plugins.is_loading(fx) && s.plugins.loading().is_none());
    // Nothing turns up later for the slot that is gone.
    std::thread::sleep(SLOW * 2);
    for _ in 0..5 {
        s.wait(0.01);
    }
    assert!(!s.plugins.is_running(fx) && !s.plugins.is_loading(fx));
    assert!(s.fx(track).is_empty());
    // Back again, it loads and runs.
    assert!(s.session.redo());
    s.frame();
    assert!(s.plugins.is_loading(fx));
    s.loaded();
    assert!(s.plugins.is_running(fx));
    s.engine.play();
    assert!(near(left(&s.wait(0.6))[MID], 1.0));
}

both!(
    the_host_dropped_while_plugins_load_lets_go_of_them,
    the_host_dropped_while_vst3_plugins_load_lets_go_of_them,
    dropped_while_loading
);

fn dropped_while_loading(g: Gain) {
    // One being made on this thread, and one of the other format whose library is still
    // opening.
    let other = if g.format == PluginFormat::Clap { VST3 } else { CLAP };
    let mut s = Studio::with(slow(), Session::new(Project::new()));
    let (a, b) = (s.track(s.dc, |_| {}), s.track(s.dc, |_| {}));
    s.act_now("fx.add", json!({ "kind": g.key, "track": a.to_string() }));
    let deadline = Instant::now() + Duration::from_secs(20);
    while !s.plugins.load_due() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    s.frame();
    s.act_now("fx.add", json!({ "kind": other.key, "track": b.to_string() }));
    assert_eq!(s.plugins.loading().map(|(_, of)| of), Some(2));
    let dirs = std::mem::take(&mut s.dirs);
    drop(s);
    // The worker that was still opening finishes and lets go of the library by itself.
    std::thread::sleep(SLOW * 2);
    drop(dirs);
}

both!(a_plugin_that_fails_to_load_ends_missing_with_why, a_vst3_plugin_that_fails_to_load_ends_missing_with_why, fails);

fn fails(g: Gain) {
    let mut s = Studio::with(slow(), Session::new(Project::new()));
    let track = s.track(s.dc, |_| {});
    // Uninstalled since the scan.
    let dir = s.plugin_dir.path().to_owned();
    let ext = match g.format {
        PluginFormat::Clap => "clap",
        PluginFormat::Vst3 => "vst3",
    };
    let bundle = dir.join(format!("moody-slow.{ext}"));
    if cfg!(windows) {
        // Windows deletes no library a process has loaded, as this one has to read what the
        // plug-in counted (`keep`), but lets it be renamed.
        let library = match g.format {
            PluginFormat::Clap => clap_binary(&bundle),
            PluginFormat::Vst3 => vst3_binary(&bundle),
        };
        std::fs::rename(&library, library.with_extension("gone")).unwrap();
    } else if bundle.is_dir() {
        std::fs::remove_dir_all(bundle).unwrap();
    } else {
        // A `.clap` is a file outside macOS.
        std::fs::remove_file(bundle).unwrap();
    }
    s.act_now("fx.add", json!({ "kind": g.key, "track": track.to_string() }));
    let slot = s.fx(track)[0].clone();
    s.loaded();
    assert!(!s.plugins.is_loading(slot.id) && !s.plugins.is_running(slot.id));
    let why = s.plugins.why_missing(&slot).expect("missing");
    assert!(why.contains("Test Gain") && why.contains("could not be loaded"), "{why}");
    assert!(s.messages.contains(&why), "the user is told: {:?}", s.messages);
    s.engine.play();
    assert!(near(left(&s.wait(0.6))[MID], 1.0), "passed through");
}

both!(
    an_editor_asked_for_while_its_plugin_loads_says_it_is_still_loading,
    a_vst3_editor_asked_for_while_its_plugin_loads_says_it_is_still_loading,
    editor_while_loading
);

fn editor_while_loading(g: Gain) {
    let mut s = Studio::with(slow(), Session::new(Project::new()));
    let track = s.track(s.dc, |_| {});
    s.act_now("fx.add", json!({ "kind": g.key, "track": track.to_string() }));
    let fx = s.fx(track)[0].id;
    assert_eq!(s.plugins.open_editor(fx, "Test Gain — Track"), Err("“Test Gain” is still loading".into()));
    s.loaded();
    assert!(s.plugins.is_running(fx));
}

both!(
    what_the_window_asks_each_frame_never_waits_for_a_library_being_opened,
    what_the_window_asks_each_frame_never_waits_for_a_vst3_library_being_opened,
    asked_while_opening
);

fn asked_while_opening(g: Gain) {
    let mut s = Studio::with(slow(), Session::new(Project::new()));
    let track = s.track(s.dc, |_| {});
    s.act_now("fx.add", json!({ "kind": g.key, "track": track.to_string() }));
    let slot = s.fx(track)[0].clone();
    let fx = slot.id;
    // The worker sits in the module's entry, holding the library's lock, for `SLOW_MS`.
    let quick = Duration::from_millis(50);
    let mut asked = 0;
    while !s.plugins.load_due() {
        let started = Instant::now();
        s.frame();
        let _ = (s.plugins.is_loading(fx), s.plugins.is_running(fx), s.plugins.why_missing(&slot));
        let _ = (s.plugins.params(fx), s.plugins.param_value(fx, PARAM_GAIN), s.plugins.param_text(fx, PARAM_GAIN, 1.0));
        let _ = (s.plugins.loading(), s.plugins.editor_wake(), s.plugins.has_editor(fx), s.plugins.editor_is_open(fx));
        let _ = (s.plugins.effects(), s.plugins.open_editor(fx, "Test Gain — Track"));
        let took = started.elapsed();
        // The worker may have finished between the check above and the frame, which then
        // ran a phase of the load: that round says nothing about waiting.
        if s.plugins.load_due() {
            break;
        }
        assert!(took < quick, "a frame's questions took {took:?} while the library opened");
        asked += 1;
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(asked >= 5, "asked {asked} times while it opened");
}
