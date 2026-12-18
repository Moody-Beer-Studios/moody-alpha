//! What a project does about a helper that died or hangs: a plug-in whose helper died is
//! loaded again by itself with the last settings Moody has of it, which it keeps a copy of
//! without waiting for it; one that keeps dying stays stopped; one whose helper lives and
//! gives nothing, or never finishes loading, is reported as such and not killed. For the
//! CLAP and the VST3 test gains.

use crate::common::studio::*;
use crate::common::*;
use crate::helper::{
    Resume, behaved, bits, bundle_of, config, helper_of, mostly, of_device, signal, studio_hosted, studio_in_helpers, until,
};
use moody_core::Session;
use moody_model::*;
use moody_plugins::{HelperConfig, Hosting, Patience, PluginHandle};
use serde_json::json;
use std::path::{Path, PathBuf};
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

fn gain_id(g: Gain) -> &'static str {
    match g.format {
        PluginFormat::Clap => "moody.test.gain",
        PluginFormat::Vst3 => vst3::GAIN,
    }
}

/// The bundle of the gain's format called `name` in `dir`.
fn named(dir: &Path, name: &str, g: Gain) -> PathBuf {
    dir.join(format!("{name}.{}", g.format.prefix()))
}

/// The gain's value that the state `state` (base64) holds, as an instance in this process
/// reads it.
fn gain_in(bundle: &Path, g: Gain, state: &str) -> Option<f64> {
    let mut here = PluginHandle::load(bundle, gain_id(g)).unwrap();
    here.params();
    here.load_state(&base64::decode(state).unwrap()).unwrap();
    here.param_value(PARAM_GAIN)
}

/// The state the document holds for the first fx of `track`.
fn stored(s: &Studio, track: TrackId) -> Option<String> {
    s.fx(track)[0].kind.plugin_state().map(|state| base64::encode(&state.unwrap()))
}

/// Plays frames until Moody holds a copy of the plug-in's state, taken by itself.
fn until_copied(s: &mut Studio, fx: FxId) -> String {
    until("Moody has a copy of its state", || {
        s.wait(0.02);
        s.plugins.state_kept(fx).is_some()
    });
    s.plugins.state_kept(fx).unwrap()
}

/// Kills the helper of `fx` and plays frames until the plug-in runs in another, by itself.
/// What was heard meanwhile (left), and the longest a frame took.
fn kill_and_wait(s: &mut Studio, fx: FxId) -> (Vec<f32>, Duration) {
    let pid = helper_of(s, fx).unwrap();
    signal(pid, libc::SIGKILL);
    let (mut heard, mut longest) = (Vec::new(), Duration::ZERO);
    until("it runs again in a new helper", || {
        let frame = Instant::now();
        heard.extend(left(&s.wait(0.02)));
        longest = longest.max(frame.elapsed());
        s.plugins.is_running(fx) && helper_of(s, fx).is_some_and(|new| new != pid)
    });
    (heard, longest)
}

/// Plays the first second from its start and gives what was heard.
fn first_second(s: &mut Studio) -> Vec<f32> {
    s.engine.stop();
    s.wait(0.05);
    s.engine.set_loop(None);
    s.engine.seek(0.0);
    s.wait(0.0);
    s.engine.play();
    let heard = s.wait(1.0);
    s.engine.stop();
    s.wait(0.05);
    heard
}

both!(
    a_plugin_whose_helper_dies_is_loaded_again_by_itself_with_its_last_settings_and_plays_as_before,
    a_vst3_plugin_whose_helper_dies_is_loaded_again_by_itself_with_its_last_settings_and_plays_as_before,
    reloads
);

fn reloads(g: Gain) {
    let mut s = studio_in_helpers(both(), Session::new(Project::new()));
    let track = s.track(s.noise, |_| {});
    let fx = s.add(track, g);
    let bundle = bundle_of(&s, g);
    assert_eq!(s.plugins.state_kept(fx), None, "new, with nothing to keep");
    s.plugins.set_param(fx, PARAM_GAIN, g.value(0.5));
    s.engine.set_loop(Some((0.0, 1.0)));
    s.engine.play();
    until("its value has arrived", || {
        s.wait(0.05);
        s.value(fx, PARAM_PEAK).is_some_and(|p| p > 0.0 && p <= g.value(0.5))
    });
    // A moment after its settings changed, Moody has a copy of its state, unasked.
    let copy = until_copied(&mut s, fx);
    assert_eq!(gain_in(&bundle, g, &copy), Some(g.value(0.5)));
    // The change has settled into a step of the history, which writes it into the document.
    until("the step has come", || {
        s.wait(0.02);
        stored(&s, track).is_some()
    });
    assert_eq!(gain_in(&bundle, g, &stored(&s, track).unwrap()), Some(g.value(0.5)));
    let slot = s.fx(track)[0].clone();

    // Its helper dies while it plays.
    s.messages.clear();
    let pid = helper_of(&s, fx).unwrap();
    signal(pid, libc::SIGKILL);
    let (mut heard, mut longest, mut loading) = (Vec::new(), Duration::ZERO, 0);
    until("it runs again in a new helper, by itself", || {
        let frame = Instant::now();
        heard.extend(left(&s.wait(0.02)));
        longest = longest.max(frame.elapsed());
        if s.plugins.is_loading(fx) {
            loading += 1;
            assert_eq!(s.plugins.why_missing(&slot), None, "loading again, not missing");
            assert!(!s.plugins.is_running(fx));
        }
        s.plugins.is_running(fx) && helper_of(&s, fx).is_some_and(|new| new != pid)
    });
    assert!(loading > 0, "it showed as loading meanwhile");
    assert!(longest < Duration::from_secs(2), "a frame waited {longest:?}");
    assert_eq!(s.messages.len(), 1, "told once: {:?}", s.messages);
    let told = &s.messages[0];
    assert!(told.contains("Test Gain") && told.contains("SIGKILL") && told.contains("loaded again"), "{told}");
    // Silent while it was gone, and never the sound that went in.
    assert!(heard.iter().all(|x| x.abs() <= 0.5 + 1e-4), "the dry sound was heard");
    assert!(heard.windows(480).any(|w| w.iter().all(|x| *x == 0.0)), "no silence was heard");
    // Back with the settings of the copy, and heard with them.
    assert_eq!(s.value(fx, PARAM_GAIN), Some(g.value(0.5)));
    assert_eq!(s.plugins.why_missing(&slot), None);
    until("it plays again", || {
        let x = left(&s.wait(0.05));
        x.iter().any(|v| v.abs() > 0.05) && x.iter().all(|v| v.abs() <= 0.5 + 1e-4)
    });
    for _ in 0..10 {
        s.wait(0.02);
    }
    assert_eq!(s.messages.len(), 1);
    // What it plays is what an instance in this process plays with that state, to the bit.
    let wet = first_second(&mut s);
    assert!(wet.iter().any(|x| x.abs() > 0.1));
    s.plugins.store_states(&mut s.session);
    assert_eq!(stored(&s, track).and_then(|state| gain_in(&bundle, g, &state)), Some(g.value(0.5)));
    s.plugins.with_handle(fx, |h| behaved(h, &bundle));
    assert_eq!(s.value(fx, PARAM_THREAD_ERRORS), Some(0.0));
    let project = s.session.project().clone();
    let mut here = Studio::with(both(), Session::new(project));
    assert_eq!(helper_of(&here, fx), None, "in this process");
    let dry = first_second(&mut here);
    assert!(bits(&dry) == bits(&wet), "the same second, to the bit");
}

both!(
    a_project_saved_while_a_helper_is_down_keeps_its_plugins_settings,
    a_project_saved_while_a_vst3_plugins_helper_is_down_keeps_its_settings,
    saved_while_down
);

fn saved_while_down(g: Gain) {
    // The slow bundles: loading again takes long enough to save meanwhile.
    let mut s = studio_in_helpers(slow(), Session::new(Project::new()));
    let bundle = named(s.plugin_dir.path(), "moody-slow", g);
    let track = s.track(s.dc, |_| {});
    let fx = s.add(track, g);
    s.plugins.set_param(fx, PARAM_GAIN, g.value(0.5));
    s.engine.set_loop(Some((0.0, 1.0)));
    s.engine.play();
    until("it is heard", || mostly(&left(&s.wait(0.05)), 0.5));
    until_copied(&mut s, fx);
    // Settled, the change is a step of the history, in the document with the copy.
    until("the step has come", || {
        s.wait(0.02);
        stored(&s, track).is_some()
    });
    signal(helper_of(&s, fx).unwrap(), libc::SIGKILL);
    until("it is being loaded again", || {
        s.wait(0.02);
        s.plugins.is_loading(fx)
    });
    // Saved now, the document has the copy Moody kept.
    s.plugins.store_states(&mut s.session);
    assert!(s.plugins.is_loading(fx), "still down");
    let saved = stored(&s, track).expect("its settings are in the document");
    assert_eq!(gain_in(&bundle, g, &saved), Some(g.value(0.5)));
    until("it runs again", || {
        s.wait(0.02);
        s.plugins.is_running(fx)
    });
    assert_eq!(s.value(fx, PARAM_GAIN), Some(g.value(0.5)));
    s.plugins.store_states(&mut s.session);
    assert_eq!(stored(&s, track), Some(saved.clone()), "and keeps them once it is back");
    s.plugins.with_handle(fx, |h| behaved(h, &bundle));

    // A project opened with those settings, its helper killed before any copy was taken:
    // what it was loaded with is what a save writes and what it comes back with.
    let project = s.session.project().clone();
    drop(s);
    let mut s = studio_in_helpers(slow(), Session::new(project));
    assert_eq!(s.plugins.state_kept(fx), Some(saved.clone()), "what it was loaded with");
    signal(helper_of(&s, fx).unwrap(), libc::SIGKILL);
    until("it is being loaded again", || {
        s.wait(0.02);
        s.plugins.is_loading(fx)
    });
    s.plugins.store_states(&mut s.session);
    assert_eq!(stored(&s, track), Some(saved.clone()));
    until("it runs again", || {
        s.wait(0.02);
        s.plugins.is_running(fx)
    });
    assert_eq!(s.value(fx, PARAM_GAIN), Some(g.value(0.5)));
    s.plugins.store_states(&mut s.session);
    assert_eq!(stored(&s, track), Some(saved));
}

/// Both test plug-ins in the mode that takes `SLOW_MS` over saving a state.
fn heavy() -> Bundles {
    let dir = Bundles::new();
    bundle(dir.path(), "moody-heavy");
    vst3_bundle(dir.path(), "moody-heavy");
    dir
}

both!(
    the_copy_of_a_state_that_is_slow_to_save_is_taken_without_holding_up_a_frame,
    the_copy_of_a_vst3_state_that_is_slow_to_save_is_taken_without_holding_up_a_frame,
    copy_holds_nothing_up
);

fn copy_holds_nothing_up(g: Gain) {
    let mut s = studio_in_helpers(heavy(), Session::new(Project::new()));
    let bundle = named(s.plugin_dir.path(), "moody-heavy", g);
    let track = s.track(s.dc, |_| {});
    let fx = s.add(track, g);
    s.engine.set_loop(Some((0.0, 1.0)));
    s.engine.play();
    s.wait(0.05);
    assert!(s.plugins.set_param(fx, PARAM_GAIN, g.value(0.5)));
    let started = Instant::now();
    let (mut longest, mut frames, mut wake) = (Duration::ZERO, 0, false);
    until("the copy has come", || {
        // A window that sleeps is to come round for it by itself.
        wake |= s.plugins.editor_wake().is_some();
        let frame = Instant::now();
        s.wait(0.01);
        longest = longest.max(frame.elapsed());
        frames += 1;
        s.plugins.state_kept(fx).is_some()
    });
    // Asked for once its settings had rested, and saved in its own time, in the helper.
    assert!(started.elapsed() >= SLOW, "{:?}", started.elapsed());
    assert!(longest < SLOW / 3, "a frame took {longest:?}: none waits for the state");
    assert!(frames > 10 && wake, "{frames} frames came meanwhile");
    assert_eq!(gain_in(&bundle, g, &s.plugins.state_kept(fx).unwrap()), Some(g.value(0.5)));
    assert!(mostly(&left(&s.wait(0.2)), 0.5), "it played on meanwhile");
    // A later change is copied too.
    s.plugins.set_param(fx, PARAM_GAIN, g.value(0.25));
    until("the newer copy has come", || {
        s.wait(0.01);
        s.plugins.state_kept(fx).and_then(|state| gain_in(&bundle, g, &state)) == Some(g.value(0.25))
    });
    assert!(s.messages.is_empty(), "nothing to tell: {:?}", s.messages);
    s.plugins.with_handle(fx, |h| behaved(h, &bundle));
}

both!(
    a_plugin_whose_helper_keeps_dying_stays_stopped_until_its_slot_is_made_again,
    a_vst3_plugin_whose_helper_keeps_dying_stays_stopped_until_its_slot_is_made_again,
    keeps_dying
);

fn keeps_dying(g: Gain) {
    let mut s = studio_in_helpers(both(), Session::new(Project::new()));
    let bundle = bundle_of(&s, g);
    let track = s.track(s.dc, |_| {});
    let fx = s.add(track, g);
    s.plugins.set_param(fx, PARAM_GAIN, g.value(0.5));
    s.engine.set_loop(Some((0.0, 1.0)));
    s.engine.play();
    until("it is heard", || mostly(&left(&s.wait(0.05)), 0.5));
    until_copied(&mut s, fx);
    let slot = s.fx(track)[0].clone();
    s.messages.clear();
    // Twice it is loaded again.
    for round in 1..=2 {
        kill_and_wait(&mut s, fx);
        assert_eq!(s.messages.len(), round, "{:?}", s.messages);
        assert!(s.messages[round - 1].contains("loaded again"));
        until("it plays again", || mostly(&left(&s.wait(0.05)), 0.5));
    }
    // The third time within a minute it stays stopped, and says so.
    let pid = helper_of(&s, fx).unwrap();
    signal(pid, libc::SIGKILL);
    until("the user is told", || {
        s.wait(0.02);
        s.messages.len() > 2
    });
    for _ in 0..25 {
        s.wait(0.02);
    }
    assert_eq!(s.messages.len(), 3, "{:?}", s.messages);
    assert!(s.messages[2].contains("3 times") && s.messages[2].contains("not loaded again"), "{}", s.messages[2]);
    assert!(!s.plugins.is_loading(fx));
    assert_eq!(helper_of(&s, fx), Some(pid), "no new helper");
    let why = s.plugins.why_missing(&slot).expect("shown as missing");
    assert!(why.contains("stopped") && s.plugins.is_missing(&slot), "{why}");
    assert!(left(&s.wait(0.2)).iter().all(|x| *x == 0.0), "silent, not passed through");
    // Saved now, the project has the settings Moody kept of it.
    s.plugins.store_states(&mut s.session);
    assert_eq!(stored(&s, track).and_then(|state| gain_in(&bundle, g, &state)), Some(g.value(0.5)));

    // Its slot made again by hand, it runs, with those settings and a clean record.
    s.act("fx.remove", json!({ "fx": fx.to_string() }));
    s.act("edit.undo", json!({}));
    assert!(s.plugins.is_running(fx) && s.plugins.why_missing(&slot).is_none());
    assert_ne!(helper_of(&s, fx), Some(pid));
    assert_eq!(s.value(fx, PARAM_GAIN), Some(g.value(0.5)));
    until("it plays again", || mostly(&left(&s.wait(0.05)), 0.5));
    s.messages.clear();
    kill_and_wait(&mut s, fx);
    assert!(s.messages.len() == 1 && s.messages[0].contains("loaded again"), "{:?}", s.messages);
    s.plugins.with_handle(fx, |h| behaved(h, &bundle));
}

both!(
    a_helper_that_lives_and_gives_nothing_is_reported_as_not_responding_and_the_report_is_taken_back,
    a_vst3_plugins_helper_that_lives_and_gives_nothing_is_reported_as_not_responding_and_the_report_is_taken_back,
    not_responding
);

fn not_responding(g: Gain) {
    // A patience and a limit that a test can sit out: a block is given up after 20 ms, and a
    // helper that gave nothing for 300 ms is said not to respond.
    let helper =
        HelperConfig { patience: Patience::fixed(Duration::from_millis(20)), stall: Duration::from_millis(300), ..config() };
    let mut s = studio_hosted(both(), Session::new(Project::new()), helper);
    let bundle = bundle_of(&s, g);
    let track = s.track(s.dc, |_| {});
    let fx = s.add(track, g);
    s.plugins.set_param(fx, PARAM_GAIN, g.value(0.5));
    s.engine.set_loop(Some((0.0, 1.0)));
    s.engine.play();
    until("it is heard", || mostly(&left(&s.wait(0.05)), 0.5));
    let slot = s.fx(track)[0].clone();
    assert_eq!(s.plugins.why_missing(&slot), None);
    // The helper stands still: alive, and never done.
    let pid = helper_of(&s, fx).unwrap();
    let _resume = Resume(pid);
    s.messages.clear();
    let stopped = Instant::now();
    signal(pid, libc::SIGSTOP);
    let reports = |s: &Studio, what: &str| s.messages.iter().filter(|m| m.contains(what)).count();
    until("it is reported as not responding", || {
        s.wait(0.02);
        reports(&s, "is not responding") > 0
    });
    assert!(stopped.elapsed() >= Duration::from_millis(250), "after the limit, not before: {:?}", stopped.elapsed());
    let why = s.plugins.why_missing(&slot).expect("shown on its slot");
    assert!(why.contains("Test Gain") && why.contains("not responding"), "{why}");
    assert!(s.plugins.is_running(fx) && !s.plugins.is_loading(fx));
    assert_eq!(s.plugins.with_handle(fx, |h| h.failure()), Some(None), "not dead");
    assert_eq!(helper_of(&s, fx), Some(pid), "and not killed");
    // Frames go on, silent, and what waits for its state has the copy instead.
    let asked = Instant::now();
    s.plugins.store_states(&mut s.session);
    assert!(left(&s.wait(0.3)).iter().all(|x| *x == 0.0));
    assert!(asked.elapsed() < Duration::from_secs(2), "{:?}", asked.elapsed());
    assert_eq!(reports(&s, "is not responding"), 1, "told once: {:?}", s.messages);
    assert_eq!(reports(&s, "responding again"), 0);
    // It goes on, and the report is taken back.
    signal(pid, libc::SIGCONT);
    until("the report is taken back", || {
        s.wait(0.02);
        reports(&s, "responding again") > 0
    });
    assert_eq!(s.plugins.why_missing(&slot), None);
    until("it plays again", || mostly(&left(&s.wait(0.05)), 0.5));
    assert_eq!(helper_of(&s, fx), Some(pid), "the same helper");
    assert_eq!(s.value(fx, PARAM_GAIN), Some(g.value(0.5)));
    s.plugins.with_handle(fx, |h| behaved(h, &bundle));
}

#[test]
fn a_main_thread_that_is_busy_for_long_is_reported_too_while_the_plugin_plays_on() {
    // The plug-in that takes 300 ms over saving its state, with a limit of 100 ms: its
    // helper's audio thread plays on while its main thread does not answer.
    let helper = HelperConfig { stall: Duration::from_millis(100), ..of_device() };
    let mut s = studio_hosted(heavy(), Session::new(Project::new()), helper);
    let bundle = named(s.plugin_dir.path(), "moody-heavy", CLAP);
    let track = s.track(s.dc, |_| {});
    let fx = s.add(track, CLAP);
    s.engine.set_loop(Some((0.0, 1.0)));
    s.engine.play();
    s.wait(0.05);
    s.messages.clear();
    s.plugins.set_param(fx, PARAM_GAIN, 0.5);
    let reports = |s: &Studio, what: &str| s.messages.iter().filter(|m| m.contains(what)).count();
    let mut heard = Vec::new();
    until("it is reported as not responding while it saves its state", || {
        heard.extend(left(&s.wait(0.01)));
        reports(&s, "is not responding") > 0
    });
    assert!(s.messages.iter().any(|m| m.contains("does not answer")), "{:?}", s.messages);
    until("and the report is taken back when it has", || {
        heard.extend(left(&s.wait(0.01)));
        reports(&s, "responding again") > 0
    });
    assert!(!heard.windows(480).any(|w| w.iter().all(|x| *x == 0.0)), "its audio thread played on");
    assert!(s.plugins.state_kept(fx).is_some(), "and its state came");
    s.plugins.with_handle(fx, |h| behaved(h, &bundle));
}

#[test]
fn a_load_that_never_answers_is_reported_and_waited_for() {
    // A helper that starts and never says a word: any program that sits there. It ends by
    // itself soon after, should the test not have ended it.
    let helper = HelperConfig {
        program: "/bin/sleep".into(),
        args: vec!["20".into()],
        load_stall: Duration::from_millis(300),
        ..of_device()
    };
    let mut s = Studio::opening_in(both(), Session::new(Project::new()), Hosting::Helper(helper));
    let track = s.track(s.dc, |_| {});
    let started = Instant::now();
    s.act_now("fx.add", json!({ "kind": CLAP.key, "track": track.to_string() }));
    let slot = s.fx(track)[0].clone();
    assert!(s.plugins.is_loading(slot.id));
    assert_eq!(s.plugins.why_missing(&slot), None, "loading is not missing, for a while");
    until("the load is reported", || {
        s.wait(0.02);
        !s.messages.is_empty()
    });
    assert!(started.elapsed() >= Duration::from_millis(300));
    for _ in 0..10 {
        s.wait(0.02);
    }
    assert_eq!(s.messages.len(), 1, "told once: {:?}", s.messages);
    assert!(s.messages[0].contains("Test Gain") && s.messages[0].contains("very long to load"), "{}", s.messages[0]);
    let why = s.plugins.why_missing(&slot).expect("shown on its slot");
    assert!(why.contains("very long to load"), "{why}");
    assert!(s.plugins.is_loading(slot.id) && !s.plugins.is_running(slot.id), "still waited for");
    // Given up with its slot.
    s.act_now("fx.remove", json!({ "fx": slot.id.to_string() }));
    assert!(!s.plugins.is_loading(slot.id));
}
