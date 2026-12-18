//! The engine's audio callback allocates nothing with a hosted plug-in, CLAP or VST3, in the graph, through
//! parameter changes, restarts, channel formats, idling, seeks and edits. The checking allocator (in `main.rs`)
//! aborts the whole test binary on a violation; run this module alone to see which test.
//!
//! Only the host's side is checked: the plug-in library has its own allocator.

use crate::common::studio::*;
use crate::common::*;
use moody_engine::Threads;
use serde_json::json;

#[test]
fn the_mix_path_with_a_hosted_plugin_never_allocates_on_the_audio_thread() {
    mix_path(Threads::ONE, 0);
}

#[test]
fn the_mix_path_never_allocates_on_the_threads_that_help_the_audio_thread_either() {
    let helped = mix_path(Threads { count: 4, parallel_from: std::time::Duration::ZERO }, 0);
    assert!(helped > 0, "the other threads mixed");
}

#[test]
fn neither_the_renderer_that_runs_ahead_nor_the_audio_thread_that_plays_its_rings_allocates() {
    // On the stepped device the renderer runs inside the callback, under the same check.
    mix_path(Threads::ONE, 200);
}

/// Plays and edits a song with a hosted plug-in on `threads`, rendering ahead by `ahead` ms;
/// how many tracks the threads besides the device's mixed.
fn mix_path(threads: Threads, ahead: u32) -> u64 {
    let mut s = Studio::new();
    s.engine.set_threads(threads);
    s.engine.set_anticipate(ahead);
    let a = s.track(s.noise, |_| {});
    let fx = s.add_gain(a);
    let b = s.track(s.dc, |_| {});
    s.act("fx.add", json!({ "kind": "clap:moody.test.mono", "track": b.to_string() }));
    s.act("fx.add", json!({ "kind": GAIN_ID, "track": "master" }));
    // Automation of the fader, the pan, a mute and the plug-in's gain (X-7), held now and then.
    let params = s.plugins.params(fx);
    let described = params.iter().map(|p| moody_core::PluginParam {
        id: p.id,
        name: p.name.clone(),
        min: p.min,
        max: p.max,
        stepped: p.stepped,
    });
    s.session.set_plugin_params(fx, described.collect());
    for target in ["gain".to_string(), "pan".into(), "mute".into(), format!("fx:{fx}:{PARAM_GAIN}")] {
        s.act("automation.add", json!({ "target": target, "track": a.to_string() }));
    }
    let lanes = s.session.project().track(a).unwrap().automation.lanes.clone();
    for (lane, points) in lanes.iter().zip(["0:-6 1:0", "0:-1 1:1", "0:0 0.5:1 0.6:0", "0:0.5 1:1"]) {
        s.act("automation.write", json!({ "lane": lane.id.to_string(), "start": 0.0, "end": 1.0, "points": points }));
    }
    s.engine.set_loop(Some((0.0, 1.0)));
    for n in 0..30 {
        if n % 4 == 2 {
            s.engine.touch(lanes[0].id, Some(-3.0 - n as f64));
        } else if n % 4 == 3 {
            s.engine.touch(lanes[0].id, None);
        }
        if n % 10 == 5 {
            s.engine.stop();
        } else if n % 10 == 0 {
            s.engine.play();
        }
        // Values from the main thread while playing and while idle, a latency change and a
        // restart, which take the slot out of the plan and back.
        s.plugins.set_param(fx, PARAM_GAIN, 0.5 + n as f64 * 0.05);
        if n % 7 == 3 {
            s.plugins.set_param(fx, PARAM_LATENCY, 32.0 * n as f64);
        }
        if n % 9 == 4 {
            s.plugins.set_param(fx, PARAM_RESTART, 1.0);
        }
        if n % 6 == 2 {
            s.act("track.toggle_phase", json!({}));
        }
        // Mono and back, which lays the plug-in out again (E-8).
        if n % 11 == 6 {
            let format = if n % 22 < 11 { "mono" } else { "stereo" };
            s.act("track.set_format", json!({ "format": format, "track": a.to_string() }));
            s.act("track.set_format", json!({ "format": format, "track": b.to_string() }));
        }
        if n == 12 {
            s.act("fx.remove", json!({ "fx": fx.to_string() }));
        }
        if n == 13 {
            s.act("edit.undo", json!({}));
        }
        if n % 8 == 1 {
            s.engine.seek(0.25);
        }
        s.wait(0.02);
    }
    assert!(s.engine.take_peak()[0] > 0.0);
    assert_eq!(s.value(fx, PARAM_THREAD_ERRORS), Some(0.0));
    assert!(s.value(fx, PARAM_ACTIVATIONS).unwrap() >= 2.0, "it was restarted");
    assert_eq!(s.engine.load().ahead > 0.0, ahead > 0, "the renderer ran");
    s.engine.tracks_helped()
}

#[test]
fn the_mix_path_with_a_hosted_vst3_plugin_never_allocates_on_the_audio_thread() {
    let mut s = Studio::new();
    let a = s.track(s.noise, |_| {});
    let fx = s.add(a, VST3);
    let b = s.track(s.dc, |_| {});
    s.act("fx.add", json!({ "kind": format!("vst3:{}", crate::common::vst3::MONO), "track": b.to_string() }));
    s.act("fx.add", json!({ "kind": format!("vst3:{}", crate::common::vst3::SPLIT), "track": "master" }));
    s.engine.set_loop(Some((0.0, 1.0)));
    for n in 0..30 {
        if n % 10 == 5 {
            s.engine.stop();
        } else if n % 10 == 0 {
            s.engine.play();
        }
        // Values from the main thread while playing and while idle, edits in the controller,
        // a latency change and a restart, which take the slot out of the plan and back.
        s.plugins.set_param(fx, PARAM_GAIN, VST3.value(0.5 + n as f64 * 0.05));
        if n % 5 == 1 {
            s.plugins.set_param(fx, crate::common::vst3::PARAM_POKE, VST3.value(0.75));
        }
        if n % 7 == 3 {
            s.plugins.set_param(fx, PARAM_LATENCY, 32.0 * n as f64);
        }
        if n % 9 == 4 {
            s.plugins.set_param(fx, PARAM_RESTART, 1.0);
        }
        if n % 6 == 2 {
            s.act("track.toggle_phase", json!({}));
        }
        // Mono and back, which lays the plug-in out again (E-8).
        if n % 11 == 6 {
            let format = if n % 22 < 11 { "mono" } else { "stereo" };
            s.act("track.set_format", json!({ "format": format, "track": a.to_string() }));
            s.act("track.set_format", json!({ "format": format, "track": b.to_string() }));
        }
        if n == 12 {
            s.act("fx.remove", json!({ "fx": fx.to_string() }));
        }
        if n == 13 {
            s.act("edit.undo", json!({}));
        }
        if n % 8 == 1 {
            s.engine.seek(0.25);
        }
        s.wait(0.02);
    }
    assert!(s.engine.take_peak()[0] > 0.0);
    assert_eq!(s.value(fx, PARAM_THREAD_ERRORS), Some(0.0));
    assert!(s.value(fx, PARAM_ACTIVATIONS).unwrap() >= 2.0, "it was restarted");
}

#[test]
fn the_mix_path_never_allocates_on_the_audio_thread_while_plugins_load() {
    let mut s = Studio::with(slow(), moody_core::Session::new(moody_model::Project::new()));
    let a = s.track(s.noise, |_| {});
    s.engine.set_loop(Some((0.0, 1.0)));
    s.engine.play();
    s.wait(0.02);
    for g in [CLAP, VST3] {
        s.act_now("fx.add", json!({ "kind": g.key, "track": a.to_string() }));
    }
    // Played through both loads, each slot passing the sound through and then swapped in.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while s.plugins.loading().is_some() || s.plugins.load_due() {
        assert!(std::time::Instant::now() < deadline);
        s.wait(0.02);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    for _ in 0..5 {
        s.wait(0.02);
    }
    assert!(s.fx(a).iter().all(|f| s.plugins.is_running(f.id)));
    assert!(s.engine.take_peak()[0] > 0.0);
}
