//! A hosted plug-in's parameter automated (X-7), CLAP and VST3: the lane reaches the
//! running instance as the host's parameter events, in playback and in an offline render
//! with its own instance, and a touch holds it; all without allocating on the audio thread.

use crate::common::studio::*;
use crate::common::*;
use moody_core::PluginParam;
use moody_model::*;
use serde_json::json;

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

/// A track of a constant 1 through the test gain, its gain parameter automated from half
/// to whole at 0.5 s. The lane's id.
fn automated(s: &mut Studio, g: Gain) -> (TrackId, FxId, AutoId) {
    let track = s.track(s.dc, |_| {});
    let fx = s.add(track, g);
    let params = s.plugins.params(fx);
    let described = params
        .iter()
        .map(|p| PluginParam { id: p.id, name: p.name.clone(), min: p.min, max: p.max, stepped: p.stepped })
        .collect();
    s.session.set_plugin_params(fx, described);
    s.act("automation.add", json!({ "target": format!("fx:{fx}:{PARAM_GAIN}") }));
    let lane = s.session.project().track(track).unwrap().automation.lanes[0].clone();
    assert_eq!(lane.target, AutoTarget::Param { fx, param: PARAM_GAIN.to_string() });
    let points = format!("0:{a} 0.5:{a} 0.5:{b}", a = g.value(0.5), b = g.value(1.0));
    s.act("automation.write", json!({ "lane": lane.id.to_string(), "start": 0.0, "end": 1.0, "points": points }));
    (track, fx, lane.id)
}

both!(a_clap_plugins_parameter_follows_its_lane_in_a_render, a_vst3_plugins_parameter_follows_its_lane_in_a_render, in_a_render);

fn in_a_render(g: Gain) {
    let mut s = Studio::new();
    automated(&mut s, g);
    let out = s.render();
    let at = |t: f64| out[(t * RATE as f64) as usize];
    assert!((at(0.25) - 0.5).abs() < 1e-4, "{}", at(0.25));
    assert!((at(0.75) - 1.0).abs() < 1e-4, "{}", at(0.75));
}

both!(
    a_clap_plugins_parameter_follows_its_lane_and_a_touch_while_playing,
    a_vst3_plugins_parameter_follows_its_lane_and_a_touch_while_playing,
    while_playing
);

fn while_playing(g: Gain) {
    let mut s = Studio::new();
    let (_, fx, lane) = automated(&mut s, g);
    s.engine.play();
    let first = left(&s.wait(0.25));
    assert!((first[first.len() - 1] - 0.5).abs() < 1e-4, "{}", first[first.len() - 1]);
    let second = left(&s.wait(0.5));
    assert!((second[second.len() - 1] - 1.0).abs() < 1e-4, "{}", second[second.len() - 1]);
    // Held by a control in touch: the plug-in hears the value held.
    s.engine.touch(lane, Some(g.value(0.25)));
    let held = left(&s.wait(0.1));
    assert!((held[held.len() - 1] - 0.25).abs() < 1e-4, "{}", held[held.len() - 1]);
    assert_eq!(s.value(fx, PARAM_THREAD_ERRORS), Some(0.0));
}
