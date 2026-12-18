//! A render to files with plug-ins in it: its own instances, with the settings the running
//! ones have, told they render offline, made a phase a frame while playback goes on, and
//! the running instances left as they were; or the running instances themselves, lent by
//! the engine and given back after, running as they play: not activated again, not told they
//! render offline. For CLAP and for VST3.

use crate::common::studio::*;
use crate::common::*;
use moody_engine::Audio;
use moody_engine::render::{Depth, Instances, Job, Outcome, Range, Scope, Settings, Source as From, file_names};
use moody_model::*;
use moody_plugins::RenderTask;
use std::path::Path;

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

fn job(s: &Studio, cells: &[(From, Range)], folder: &Path) -> Job {
    job_with(s, Instances::Own, cells, folder)
}

fn job_with(s: &Studio, plugins: Instances, cells: &[(From, Range)], folder: &Path) -> Job {
    let settings = Settings { depth: Depth::Float32, tail: Some(0.0), plugins, ..Settings::default() };
    let scope = Scope { project: s.session.project(), selection: None, name: "Song", date: "today", rate: RATE };
    let files = file_names(&scope, &settings, cells, folder).into_iter().map(Result::unwrap).collect();
    Job { project: s.session.project().clone(), media: s.media.clone(), settings, rate: RATE, files }
}

/// How many instances of the test plug-in in `dir` were told to render offline.
fn offline(dir: &Path, g: Gain) -> u32 {
    counted(dir, g, "offline")
}

/// A count the test plug-in in `dir` keeps (`moody_test_<format>_<what>`).
fn counted(dir: &Path, g: Gain, what: &str) -> u32 {
    let (binary, format) = match g.format {
        PluginFormat::Clap => (clap_binary(&dir.join("moody-test.clap")), "clap"),
        PluginFormat::Vst3 => (vst3_binary(&dir.join("moody-test.vst3")), "vst3"),
    };
    let symbol = format!("moody_test_{format}_{what}");
    // SAFETY: the test plug-in's library, loaded already, with this function in it.
    unsafe {
        let library = libloading::Library::new(&binary).unwrap();
        let count: libloading::Symbol<unsafe extern "C" fn() -> u32> = library.get(symbol.as_bytes()).unwrap();
        count()
    }
}

both!(
    a_render_has_its_own_offline_instance_with_the_running_settings,
    a_render_has_its_own_offline_vst3_instance_with_the_running_settings,
    own_instance
);

fn own_instance(g: Gain) {
    let mut s = Studio::new();
    let track = s.track(s.dc, |_| {});
    let fx = s.add(track, g);
    s.plugins.set_param(fx, PARAM_GAIN, g.value(0.5));
    s.wait(0.01);
    let dir = tempfile::tempdir().unwrap();
    let job = job(&s, &[(From::Master, Range::Song), (From::Track(track), Range::Song)], dir.path());
    assert_eq!(offline(s.plugin_dir.path(), g), 0);
    s.engine.play();
    let heard_before = left(&s.wait(0.6));
    let mut task = RenderTask::start(&s.plugins, job, false);
    // A frame at a time, while the engine plays on.
    // However long the machine takes over it: only a render that hangs fails here (a count
    // of frames ran out when other builds had the processors).
    let mut frames = 0;
    let mut heard = Vec::new();
    let hung = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while !task.is_done() {
        task.tick(true);
        heard.extend(left(&s.wait(0.005)));
        frames += 1;
        assert!(std::time::Instant::now() < hung, "the render never ended");
        if frames > 2_000 {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    assert!(frames > 2, "the instance was made over several frames");
    for result in task.results() {
        let result = result.as_ref().unwrap();
        assert_eq!(result.outcome, Outcome::Wrote);
        let audio = Audio::load_wav(&result.path).unwrap();
        let mid = audio.channels[0][RATE as usize / 2];
        assert!((mid - 0.5).abs() < 1e-5, "the running instance's settings: {mid}");
    }
    assert!(task.missing().is_empty());
    assert!(offline(s.plugin_dir.path(), g) >= 1, "it was told to render offline");
    // The running instance is as it was, and so is what it plays.
    assert_eq!(s.value(fx, PARAM_GAIN), Some(g.value(0.5)));
    assert_eq!(s.value(fx, PARAM_ACTIVATIONS), Some(1.0), "the render made its own instance");
    assert_eq!(s.value(fx, PARAM_THREAD_ERRORS), Some(0.0));
    // The item ends a second in; until then playback went on at 0.5.
    let until_end = &heard[..heard.len().min(RATE as usize * 3 / 10)];
    assert!(until_end.iter().chain(&heard_before[RATE as usize / 4..]).all(|x| (x - 0.5).abs() < 1e-5), "playback went on");
}

#[test]
fn a_plugin_that_is_not_installed_renders_dry_and_fails_a_strict_render() {
    let mut s = Studio::new();
    let track = s.track(s.dc, |_| {});
    let fx = s.add_gain(track);
    let mut project = s.session.project().clone();
    let slot = project.tracks[0].props.fx.iter_mut().find(|f| f.id == fx).unwrap();
    slot.kind = FxKind::plugin(PluginFormat::Clap, "com.nowhere.gain", "Nowhere Gain");
    s.session = moody_core::Session::new(project);
    let dir = tempfile::tempdir().unwrap();
    let cells = [(From::Master, Range::Song)];
    let mut task = RenderTask::start(&s.plugins, job(&s, &cells, dir.path()), false);
    task.wait();
    assert_eq!(task.missing(), ["“Nowhere Gain” is not installed; rendered dry"]);
    let result = task.results()[0].clone().unwrap();
    assert_eq!(result.outcome, Outcome::Wrote);
    assert!((Audio::load_wav(&result.path).unwrap().channels[0][RATE as usize / 2] - 1.0).abs() < 1e-6, "dry");

    let mut strict = RenderTask::start(&s.plugins, job(&s, &cells, dir.path()), true);
    strict.wait();
    let result = strict.results()[0].clone().unwrap();
    assert!(matches!(&result.outcome, Outcome::Failed(why) if why.contains("Nowhere Gain")), "{result:?}");
    assert!(!result.path.exists());
}

#[test]
fn a_render_cancelled_while_its_plugins_load_writes_nothing() {
    let mut s = Studio::new();
    let track = s.track(s.dc, |_| {});
    s.add_gain(track);
    let dir = tempfile::tempdir().unwrap();
    let mut task = RenderTask::start(&s.plugins, job(&s, &[(From::Master, Range::Song)], dir.path()), false);
    assert!(task.preparing().is_some());
    task.cancel();
    assert!(task.is_done());
    assert_eq!(task.results()[0].as_ref().unwrap().outcome, Outcome::Cancelled);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

both!(
    a_render_that_reuses_the_playing_instance_runs_it_as_it_plays_and_gives_it_back,
    a_render_that_reuses_the_playing_vst3_instance_runs_it_as_it_plays_and_gives_it_back,
    reused
);

fn reused(g: Gain) {
    let mut s = Studio::new();
    // A mono track: taken as it is laid out, not tried with two channels and so activated again.
    let track = s.track(s.dc, |p| p.format = ChannelFormat::Mono);
    let fx = s.add(track, g);
    s.plugins.set_param(fx, PARAM_GAIN, g.value(0.5));
    s.wait(0.01);
    let dir = tempfile::tempdir().unwrap();
    let cells = [(From::Master, Range::Song), (From::Track(track), Range::Song)];
    let offline_before = offline(s.plugin_dir.path(), g);
    let activations = s.value(fx, PARAM_ACTIVATIONS);
    let path = s.plugin_dir.path().to_owned();
    let instances = || (g.format == PluginFormat::Clap).then(|| counted(&path, g, "instances"));
    let made_before = instances();
    let mut task = RenderTask::start(&s.plugins, job_with(&s, Instances::Playing, &cells, dir.path()), false);
    assert!(task.borrows());
    let hung = std::time::Instant::now() + std::time::Duration::from_secs(120);
    let mut lent = false;
    while !task.is_done() {
        task.tick(true);
        s.wait(0.005);
        lent |= s.engine.lending();
        assert_eq!(instances(), made_before, "no instance was made for it");
        assert!(std::time::Instant::now() < hung, "the render never ended");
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
    // As it plays: never activated again (its latency is what playback has) nor offline.
    assert_eq!(offline(s.plugin_dir.path(), g), offline_before, "not told it renders offline");
    // The frame after the render gives it back, and it plays as before.
    s.wait(0.005);
    assert!(!s.engine.lending());
    assert_eq!(s.value(fx, PARAM_ACTIVATIONS), activations, "never activated again");
    assert_eq!(s.value(fx, PARAM_GAIN), Some(g.value(0.5)));
    s.engine.seek(0.0);
    s.engine.play();
    let heard = left(&s.wait(0.5));
    assert!(heard[RATE as usize / 4..].iter().all(|x| (x - 0.5).abs() < 1e-5), "it plays through it again");
    assert_eq!(s.value(fx, PARAM_THREAD_ERRORS), Some(0.0));
}

#[test]
fn a_second_render_that_reuses_the_playing_instances_waits_for_the_first_and_one_cancelled_gives_them_back() {
    let mut s = Studio::new();
    let track = s.track(s.dc, |_| {});
    let fx = s.add_gain(track);
    s.plugins.set_param(fx, PARAM_GAIN, 0.5);
    s.wait(0.01);
    let dir = tempfile::tempdir().unwrap();
    let cells = [(From::Track(track), Range::Song)];
    let mut first = RenderTask::start(&s.plugins, job_with(&s, Instances::Playing, &cells, &dir.path().join("1")), false);
    let mut second = RenderTask::start(&s.plugins, job_with(&s, Instances::Playing, &cells, &dir.path().join("2")), false);
    let hung = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while !first.is_done() {
        first.tick(true);
        second.tick(true);
        s.wait(0.005);
        assert!(second.borrowing(), "the second waits while the first has it");
        assert!(std::time::Instant::now() < hung, "the render never ended");
    }
    // The first gave it back; the second is lent it, and cancelled before it took it, gives
    // it back unused.
    for _ in 0..4 {
        s.wait(0.005);
    }
    assert!(s.engine.lending());
    second.cancel();
    assert_eq!(second.results()[0].as_ref().unwrap().outcome, Outcome::Cancelled);
    drop(second);
    s.wait(0.005);
    assert!(!s.engine.lending());
    assert_eq!(first.results()[0].as_ref().unwrap().outcome, Outcome::Wrote);
    s.engine.seek(0.0);
    s.engine.play();
    let heard = left(&s.wait(0.5));
    assert!(heard[RATE as usize / 4..].iter().all(|x| (x - 0.5).abs() < 1e-5), "it plays through it again");
}

/// A render that reuses the playing instances, started while another plug-in still loads: the
/// engine's compile that lending sets off asks the factory for the loading one (MOODY-3, "RefCell
/// already borrowed" when the plug-ins lent with their own state held).
#[test]
fn a_render_that_reuses_the_playing_instances_while_another_plugin_loads_does_not_panic() {
    let mut s = Studio::new();
    let track = s.track(s.dc, |_| {});
    let fx = s.add_gain(track);
    s.plugins.set_param(fx, PARAM_GAIN, 0.5);
    s.wait(0.01);
    s.act_now("fx.add", serde_json::json!({ "kind": CLAP.key, "track": track.to_string() }));
    let dir = tempfile::tempdir().unwrap();
    let cells = [(From::Track(track), Range::Song)];
    let mut task = RenderTask::start(&s.plugins, job_with(&s, Instances::Playing, &cells, dir.path()), false);
    let hung = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while !task.is_done() {
        task.tick(true);
        s.wait(0.005);
        assert!(std::time::Instant::now() < hung, "the render never ended");
    }
    assert_eq!(task.results()[0].as_ref().unwrap().outcome, Outcome::Wrote);
    s.wait(0.005);
    assert!(!s.engine.lending());
}
