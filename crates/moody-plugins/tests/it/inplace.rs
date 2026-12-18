//! Rendering items in place (D-12) through a hosted plug-in, with its own offline instance
//! as any render: playback right after is what it was, its latency included, and the
//! running instance is left as it was. For CLAP and for VST3.

use crate::common::studio::*;
use crate::common::*;
use moody_core::{Rendered, add_rendered};
use moody_engine::Audio;
use moody_engine::inplace;
use moody_engine::render::Outcome;
use moody_model::*;
use moody_plugins::RenderTask;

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

/// What the device plays of the song from the start, for `secs`.
fn playback(s: &mut Studio, secs: f64) -> Vec<f32> {
    s.engine.seek(0.0);
    s.wait(0.0);
    s.engine.play();
    let heard = left(&s.wait(secs));
    s.engine.stop();
    s.wait(0.0);
    heard
}

both!(
    a_track_through_a_plugin_plays_the_same_after_render_in_place,
    a_track_through_a_vst3_plugin_plays_the_same_after_render_in_place,
    same_through_plugin
);

fn same_through_plugin(g: Gain) {
    let mut s = Studio::new();
    let track = s.track(s.noise, |_| {});
    let fx = s.add(track, g);
    s.plugins.set_param(fx, PARAM_GAIN, g.value(0.5));
    s.plugins.set_param(fx, PARAM_LATENCY, 300.0);
    // Another track without latency, so that the plug-in's is made up for.
    s.track(s.dc, |p| p.gain_db = -20.0);
    for _ in 0..4 {
        s.wait(0.01);
    }
    let before = playback(&mut s, 1.3);

    let t = s.session.project().track(track).unwrap().clone();
    let item = t.lanes[0].items[0].clone();
    let runs = inplace::runs(&t, &[(item.start, item.end())]);
    let dir = tempfile::tempdir().unwrap();
    let paths = vec![dir.path().join("Track rendered.wav")];
    s.plugins.store_states(&mut s.session);
    let job = inplace::job(s.session.project(), track, &runs, &paths, RATE, &s.media).unwrap();
    let mut task = RenderTask::start(&s.plugins, job, true);
    while !task.is_done() {
        task.tick(true);
        s.wait(0.005);
    }
    let result = task.results()[0].clone().unwrap();
    assert_eq!(result.outcome, Outcome::Wrote);
    let audio = Audio::load_wav(&result.path).unwrap();
    let len = inplace::heard_len(&audio, runs[0]);
    assert!(inplace::grow(&t, &runs, &[len]).is_none());
    let id = SourceId::new();
    let frames = audio.frames() as u64;
    s.media.insert(id, audio);
    let source = Source { id, path: "rendered".into(), hash: "r".into(), rate: RATE, channels: 2, frames };
    let rendered = Rendered { track, source, start: runs[0].from, len, name: "Track".into() };
    add_rendered(&mut s.session, "Render in place", vec![rendered]).unwrap();
    s.frame();
    let after = playback(&mut s, 1.3);

    let n = before.len().min(after.len());
    let diff = (0..n).map(|i| (before[i] - after[i]).abs()).fold(0f32, f32::max);
    let peak = before.iter().fold(0f32, |m, x| m.max(x.abs()));
    assert!(peak > 0.3, "something is heard: {peak}");
    assert!(diff < 1e-6, "playback before and after differs by {diff}");
    assert_eq!(s.value(fx, PARAM_GAIN), Some(g.value(0.5)), "the running instance is as it was");
    assert_eq!(s.value(fx, PARAM_THREAD_ERRORS), Some(0.0));
}
