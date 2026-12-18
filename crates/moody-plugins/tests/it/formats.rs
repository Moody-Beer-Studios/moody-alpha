//! A plug-in on a mono track (E-8): laid out mono when it offers that, else given the mono
//! signal on both sides and summed; switching the track's format, and undoing it, keeps the
//! instance and its settings. Each runs for CLAP and for VST3, with both installed.

use crate::common::studio::*;
use crate::common::*;
use moody_model::*;
use serde_json::json;

/// Most of `samples` are `value`, give or take.
fn mostly(samples: &[f32], value: f32) -> bool {
    samples.iter().filter(|x| (**x - value).abs() < 1e-5).count() > samples.len() * 3 / 4
}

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

fn channels(s: &Studio, fx: FxId) -> Option<u32> {
    s.plugins.with_handle(fx, |h| h.channels()).flatten()
}

/// Runs frames until the engine has laid out what it held.
fn settle(s: &mut Studio) {
    for _ in 0..4 {
        s.wait(0.02);
    }
}

both!(
    a_plugin_that_offers_mono_is_laid_out_mono_when_its_track_is_and_back_without_losing_its_settings,
    a_vst3_plugin_that_offers_mono_is_laid_out_mono_when_its_track_is_and_back_without_losing_its_settings,
    switch
);

fn switch(g: Gain) {
    let mut s = Studio::new();
    let track = s.track(s.dc, |_| {});
    let fx = s.add(track, g);
    s.plugins.set_param(fx, PARAM_GAIN, g.value(0.5));
    s.engine.set_loop(Some((0.0, 1.0)));
    s.engine.play();
    s.wait(0.1);
    assert_eq!(channels(&s, fx), Some(2));
    assert_eq!(s.value(fx, PARAM_ACTIVATIONS), Some(1.0));
    s.act("track.set_format", json!({ "format": "mono" }));
    settle(&mut s);
    assert_eq!(channels(&s, fx), Some(1), "mono ports");
    assert_eq!(s.value(fx, PARAM_ACTIVATIONS), Some(2.0), "the same instance, activated again with them");
    assert!(mostly(&left(&s.wait(0.2)), 0.5), "plays on with its settings");
    assert_eq!(s.fx(track).len(), 1);
    // A render makes its own instance, mono too, with the settings the running one has.
    assert!(mostly(&s.render()[1000..], 0.5));
    s.act("edit.undo", json!({}));
    settle(&mut s);
    assert_eq!(channels(&s, fx), Some(2));
    assert_eq!(s.value(fx, PARAM_ACTIVATIONS), Some(3.0));
    assert!(mostly(&left(&s.wait(0.2)), 0.5));
    assert_eq!(s.value(fx, PARAM_GAIN), Some(g.value(0.5)));
    assert_eq!(s.value(fx, PARAM_THREAD_ERRORS), Some(0.0), "every call came on the thread the format wants");
}

both!(a_plugin_added_to_a_mono_track_starts_mono, a_vst3_plugin_added_to_a_mono_track_starts_mono, added_to_mono);

fn added_to_mono(g: Gain) {
    let mut s = Studio::new();
    let track = s.track(s.dc, |p| p.format = ChannelFormat::Mono);
    let fx = s.add(track, g);
    assert_eq!(channels(&s, fx), Some(1));
    assert_eq!(s.value(fx, PARAM_ACTIVATIONS), Some(1.0), "laid out before it was first activated");
    s.plugins.set_param(fx, PARAM_GAIN, g.value(0.25));
    s.engine.play();
    s.wait(0.05);
    assert!(mostly(&left(&s.wait(0.2)), 0.25));
}

#[test]
fn a_mono_only_plugin_runs_as_it_is_on_either_format_and_is_never_held() {
    let mut s = Studio::new();
    let track = s.track(s.dc, |_| {});
    s.act("fx.add", json!({ "kind": "clap:moody.test.mono", "track": track.to_string() }));
    let fx = s.fx(track)[0].id;
    assert_eq!(channels(&s, fx), Some(1));
    s.engine.play();
    s.wait(0.05);
    assert!(mostly(&left(&s.wait(0.2)), 1.0));
    s.act("track.set_format", json!({ "format": "mono" }));
    settle(&mut s);
    assert_eq!(s.value(fx, PARAM_ACTIVATIONS), Some(1.0), "nothing to lay out");
    assert!(mostly(&left(&s.wait(0.2)), 1.0));
}
