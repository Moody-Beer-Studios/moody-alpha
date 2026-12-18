//! A plug-in on a pedal board: loaded under the node's own id, heard, rendered, and its
//! settings kept in the board's node.

use crate::common::studio::*;
use crate::common::*;
use moody_model::*;
use serde_json::json;

const MID: usize = RATE as usize / 2;

#[test]
fn a_plugin_on_a_board_is_heard_rendered_and_keeps_its_settings_in_its_node() {
    let mut s = Studio::new();
    let track = s.track(s.dc, |_| {});
    s.act("fx.add", json!({ "kind": "board", "track": track.to_string() }));
    let board = s.fx(track)[0].id;
    s.act("board.add_node", json!({ "fx": board.to_string(), "kind": CLAP.key, "into": "in>out" }));
    let node = board.of_node(2);
    s.plugins.wait_for_loads();
    s.wait(0.05);
    assert!(s.plugins.is_running(node), "the node's plug-in runs under its own id");
    s.plugins.set_param(node, PARAM_GAIN, CLAP.value(0.5));
    s.wait(0.01);
    assert!(s.session.dirty(), "its new settings are a change to the project");
    let render = s.render();
    assert!((render[MID] - 0.5).abs() < 1e-5, "{}", render[MID]);
    s.plugins.store_states(&mut s.session);
    let slot = &s.fx(track)[0];
    let graph = slot.board();
    let FxKind::Plugin { state, .. } = &graph.node(2).unwrap().kind else { panic!("not a plug-in") };
    assert!(state.is_some(), "the node holds its settings");
    s.engine.play();
    let heard = left(&s.wait(0.6));
    assert!((heard[MID] - 0.5).abs() < 1e-5, "{}", heard[MID]);
}
