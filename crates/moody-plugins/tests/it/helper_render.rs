//! A render, a freeze or a flatten of a project whose plug-ins are in helpers: its own
//! instances in helpers of their own, told they render offline, waited for at every block;
//! one whose helper dies fails the file instead of leaving a gap in it, and a cancel ends
//! the helpers at once. For the CLAP and the VST3 test gains.

use crate::common::studio::*;
use crate::common::*;
use crate::helper::{helper_of, runs, signal, studio_in_helpers, until};
use moody_core::Session;
use moody_engine::Audio;
use moody_engine::render::{Channels, Depth, Instances, Job, Outcome, Range, Scope, Settings, Source as From, file_names};
use moody_model::*;
use moody_plugins::RenderTask;
use std::path::Path;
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

fn job(s: &Studio, settings: Settings, cells: &[(From, Range)], folder: &Path) -> Job {
    let scope = Scope { project: s.session.project(), selection: None, name: "Song", date: "today", rate: RATE };
    let files = file_names(&scope, &settings, cells, folder).into_iter().map(Result::unwrap).collect();
    Job { project: s.session.project().clone(), media: s.media.clone(), settings, rate: RATE, files }
}

fn float() -> Settings {
    Settings { depth: Depth::Float32, tail: Some(0.0), plugins: Instances::Own, ..Settings::default() }
}

/// A studio in helpers with a track of DC through the gain, set to a half.
fn studio(g: Gain) -> (Studio, TrackId, FxId) {
    let mut s = studio_in_helpers(both(), Session::new(Project::new()));
    let track = s.track(s.dc, |_| {});
    let fx = s.add(track, g);
    set_half(&mut s, g, fx);
    assert!(helper_of(&s, fx).is_some(), "the running one is in a helper");
    (s, track, fx)
}

/// Sets the gain of `fx` to a half, and plays frames until the plug-in in its helper holds
/// it. The value crosses on the control channel and goes in with a block of the helper's
/// audio thread, in its own time: a render that copies the state before then has the old
/// gain. The test gains' state holds nothing else that changes here.
fn set_half(s: &mut Studio, g: Gain, fx: FxId) {
    let state = |s: &Studio| s.plugins.with_handle(fx, |h| h.save_state().unwrap()).unwrap();
    let before = state(s);
    assert!(s.plugins.set_param(fx, PARAM_GAIN, g.value(0.5)));
    until("the plug-in holds the gain set", || {
        s.wait(0.005);
        state(s) != before
    });
}

/// Ticks `task` until its plug-ins are made, while the engine plays on.
fn made(s: &mut Studio, task: &mut RenderTask) {
    let hung = Instant::now() + Duration::from_secs(60);
    while task.helper_pids().is_empty() || task.preparing().is_some_and(|(made, of)| made < of) {
        task.tick(true);
        s.wait(0.005);
        assert!(Instant::now() < hung, "its plug-ins were never made");
    }
}

both!(
    a_render_in_helpers_has_its_own_offline_instance_in_a_helper_of_its_own,
    a_render_in_helpers_has_its_own_offline_vst3_instance_in_a_helper_of_its_own,
    own_helper
);

fn own_helper(g: Gain) {
    let (mut s, track, fx) = studio(g);
    let live = helper_of(&s, fx).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let job = job(&s, float(), &[(From::Master, Range::Song), (From::Track(track), Range::Song)], dir.path());
    s.engine.play();
    let mut task = RenderTask::start(&s.plugins, job, false);
    made(&mut s, &mut task);
    let ours = task.helper_pids();
    assert_eq!(ours.len(), 1);
    assert_ne!(ours[0], live, "a helper of its own");
    let hung = Instant::now() + Duration::from_secs(60);
    while !task.is_done() {
        task.tick(true);
        s.wait(0.005);
        assert!(Instant::now() < hung, "the render never ended");
    }
    assert!(task.missing().is_empty(), "{:?}", task.missing());
    for result in task.results() {
        let result = result.as_ref().unwrap();
        assert_eq!(result.outcome, Outcome::Wrote, "{result:?}");
        let audio = Audio::load_wav(&result.path).unwrap();
        // The item is a second of DC: all of it at the running instance's settings.
        let inside = &audio.channels[0][100..RATE as usize - 100];
        assert!(inside.iter().all(|x| (x - 0.5).abs() < 1e-5), "the running instance's settings, every block");
    }
    // Its helper ends with it; the running one plays on as it was.
    until("the render's helper ended", || !runs(ours[0]));
    assert_eq!(helper_of(&s, fx), Some(live));
    assert_eq!(s.value(fx, PARAM_GAIN), Some(g.value(0.5)));
    assert_eq!(s.value(fx, PARAM_ACTIVATIONS), Some(1.0), "the render made its own instance");
}

/// A render of the VST3 test gain as a sampler (it fills memory for `SAMPLES_MS` once its
/// state is set, silent until then), its own instance settling for `settle`: the first
/// block it rendered, and the whole of it.
fn sampler_render(settle: Duration) -> (f32, Vec<f32>) {
    let dir = Bundles::new();
    vst3_bundle(dir.path(), "moody-sampler");
    let mut s = studio_in_helpers(dir, Session::new(Project::new()));
    let track = s.track(s.dc, |_| {});
    let fx = s.add(track, VST3);
    set_half(&mut s, VST3, fx);
    s.plugins.set_render_settle(settle);
    let out = tempfile::tempdir().unwrap();
    let mut task = RenderTask::start(&s.plugins, job(&s, float(), &[(From::Track(track), Range::Song)], out.path()), false);
    let hung = Instant::now() + Duration::from_secs(60);
    while !task.is_done() {
        task.tick(true);
        s.wait(0.005);
        assert!(Instant::now() < hung, "the render never ended");
    }
    let result = task.results()[0].as_ref().unwrap();
    assert_eq!(result.outcome, Outcome::Wrote, "{result:?}");
    let audio = Audio::load_wav(&result.path).unwrap().channels[0].to_vec();
    (audio[..512].iter().fold(0.0, |p, x| p.max(x.abs())), audio)
}

#[test]
fn a_render_waits_for_its_own_instance_to_load_its_samples_and_hears_it_from_the_first_frame() {
    let (first, audio) = sampler_render(moody_plugins::RenderPlugins::SETTLE);
    let inside = &audio[100..RATE as usize - 100];
    assert!(inside.iter().all(|x| (x - 0.5).abs() < 1e-5), "the gain from the start, first block peaking at {first}");
}

#[test]
fn a_render_that_does_not_wait_for_a_sampler_starts_before_its_samples_are_in() {
    let (first, _) = sampler_render(Duration::ZERO);
    assert_eq!(first, 0.0, "what the wait is for");
}

both!(
    a_render_whose_helper_dies_fails_the_file_and_writes_nothing,
    a_render_whose_vst3_helper_dies_fails_the_file_and_writes_nothing,
    died
);

fn died(g: Gain) {
    let (mut s, track, fx) = studio(g);
    let dir = tempfile::tempdir().unwrap();
    let cells = [(From::Track(track), Range::Song), (From::Master, Range::Song)];
    let mut task = RenderTask::start(&s.plugins, job(&s, float(), &cells, dir.path()), false);
    made(&mut s, &mut task);
    // Made, and its graph not compiled yet: it dies before its first block.
    let pid = task.helper_pids()[0];
    signal(pid, libc::SIGKILL);
    task.wait();
    for result in task.results() {
        let result = result.as_ref().unwrap();
        let Outcome::Failed(why) = &result.outcome else { panic!("{result:?}") };
        assert!(why.contains("“Test Gain”") && why.contains("stopped while it rendered"), "{why}");
        assert!(!result.path.exists());
    }
    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().path()).collect();
    assert!(left.is_empty(), "no file, and no part of one: {left:?}");
    // The running one did not notice.
    assert_eq!(s.plugins.with_handle(fx, |h| h.failure()), Some(None));
}

#[test]
fn a_render_cancelled_while_a_helper_hangs_ends_at_once_and_ends_the_helper() {
    let (mut s, track, _) = studio(CLAP);
    let dir = tempfile::tempdir().unwrap();
    // Long enough not to be over before its helper is stopped: two minutes of 16-bit mono.
    let settings = Settings {
        depth: Depth::Int16,
        channels: Channels::Mono,
        tail: Some(120.0),
        plugins: Instances::Own,
        ..Settings::default()
    };
    let mut task = RenderTask::start(&s.plugins, job(&s, settings, &[(From::Track(track), Range::Song)], dir.path()), false);
    made(&mut s, &mut task);
    while task.preparing().is_some() {
        task.tick(true);
    }
    let pid = task.helper_pids()[0];
    signal(pid, libc::SIGSTOP);
    std::thread::sleep(Duration::from_millis(50));
    assert!(!task.is_done());
    let cancelled = Instant::now();
    task.cancel();
    task.wait();
    assert!(cancelled.elapsed() < Duration::from_secs(2), "it waited {:?} for the helper", cancelled.elapsed());
    assert_eq!(task.results()[0].as_ref().unwrap().outcome, Outcome::Cancelled);
    until("the stopped helper ended", || !runs(pid));
    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().path()).collect();
    assert!(left.is_empty(), "{left:?}");
}

/// Ticks `task` and the studio until it is done.
fn finished(s: &mut Studio, task: &mut RenderTask) {
    let hung = Instant::now() + Duration::from_secs(60);
    while !task.is_done() {
        task.tick(true);
        s.wait(0.005);
        assert!(Instant::now() < hung, "the render never ended");
    }
}

both!(
    a_render_that_reuses_the_playing_instance_starts_no_helper_runs_it_as_it_plays_and_gives_it_back,
    a_render_that_reuses_the_playing_vst3_instance_starts_no_helper_runs_it_as_it_plays_and_gives_it_back,
    reused
);

fn reused(g: Gain) {
    let (mut s, track, fx) = studio(g);
    let live = helper_of(&s, fx).unwrap();
    let activations = s.value(fx, PARAM_ACTIVATIONS);
    let dir = tempfile::tempdir().unwrap();
    let settings = Settings { plugins: Instances::Playing, ..float() };
    let job = job(&s, settings, &[(From::Master, Range::Song), (From::Track(track), Range::Song)], dir.path());
    let mut task = RenderTask::start(&s.plugins, job, false);
    let hung = Instant::now() + Duration::from_secs(60);
    let mut lent = false;
    while !task.is_done() {
        task.tick(true);
        s.wait(0.005);
        lent |= s.engine.lending();
        assert!(task.helper_pids().is_empty(), "no helper of its own");
        assert!(Instant::now() < hung, "the render never ended");
    }
    assert!(lent, "the engine lent it");
    assert!(task.missing().is_empty(), "{:?}", task.missing());
    for result in task.results() {
        let result = result.as_ref().unwrap();
        assert_eq!(result.outcome, Outcome::Wrote, "{result:?}");
        let audio = Audio::load_wav(&result.path).unwrap();
        let inside = &audio.channels[0][100..RATE as usize - 100];
        assert!(inside.iter().all(|x| (x - 0.5).abs() < 1e-5), "its settings, every block");
    }
    // Given back in the frame after, in the same helper, and it plays as before.
    s.wait(0.005);
    assert!(!s.engine.lending());
    assert_eq!(helper_of(&s, fx), Some(live));
    s.engine.seek(0.0);
    s.engine.play();
    let heard = crate::common::studio::left(&s.wait(0.5));
    assert!(heard[RATE as usize / 4..].iter().all(|x| (x - 0.5).abs() < 1e-5), "it plays through it again");
    assert_eq!(s.value(fx, PARAM_ACTIVATIONS), activations, "never activated again: it rendered as it plays");
}

#[test]
fn a_render_whose_reused_helper_dies_fails_the_file_and_the_plugin_is_loaded_again() {
    let (mut s, track, fx) = studio(CLAP);
    let live = helper_of(&s, fx).unwrap();
    // Its settings copied here, as a death a moment after a change would not find them.
    until("its settings copied", || {
        s.wait(0.005);
        s.plugins.state_kept(fx).is_some()
    });
    let dir = tempfile::tempdir().unwrap();
    let settings = Settings { channels: Channels::Mono, tail: Some(120.0), plugins: Instances::Playing, ..float() };
    let mut task = RenderTask::start(&s.plugins, job(&s, settings, &[(From::Track(track), Range::Song)], dir.path()), false);
    let hung = Instant::now() + Duration::from_secs(60);
    while task.preparing().is_some() {
        task.tick(true);
        s.wait(0.005);
        assert!(Instant::now() < hung, "it was never lent");
    }
    signal(live, libc::SIGKILL);
    finished(&mut s, &mut task);
    let result = task.results()[0].as_ref().unwrap();
    let Outcome::Failed(why) = &result.outcome else { panic!("{result:?}") };
    assert!(why.contains("“Test Gain”") && why.contains("stopped while it rendered"), "{why}");
    assert!(!result.path.exists());
    // The slot gets a new helper, as one that died while it played does, and plays again.
    until("a new helper", || {
        s.wait(0.005);
        s.plugins.wait_for_loads();
        helper_of(&s, fx).is_some_and(|pid| pid != live)
    });
    s.wait(0.005);
    assert!(!s.engine.lending());
    s.engine.seek(0.0);
    s.engine.play();
    let heard = crate::common::studio::left(&s.wait(0.5));
    let through = &heard[RATE as usize / 4..];
    assert!(through.iter().all(|x| (x - 0.5).abs() < 1e-5), "it plays through the new one: {:?}", &through[..4]);
}
