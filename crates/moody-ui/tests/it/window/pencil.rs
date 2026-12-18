//! One pointer (design page `#tools`): `⌥` is the pencil. It cuts an item, draws an empty
//! MIDI item and a tempo point, deletes an automation point, chooses a take (`takes.rs`),
//! and with `⇧` draws the range; `⌘⌥` stretches. The Editor's lines are in `editor.rs` and `audio_editor.rs`.

use super::*;
use serde_json::json;

#[test]
fn option_click_on_an_item_cuts_it_there_as_one_step_and_an_option_drag_still_copies() {
    let mut rig = Rig::new("pencil-cut");
    rig.click(rig.at(2.0, 0, 0.5), ALT);
    let items = rig.items(0);
    assert_eq!(items.len(), 2, "{items:?}");
    assert!((items[0].end() - 2.0).abs() < 0.05 && (items[1].start - 2.0).abs() < 0.05, "{items:?}");
    assert_eq!(rig.selected_items(), [items[1].id].into(), "the later piece stays selected");
    assert_eq!(rig.undo_title().as_deref(), Some("Split items at time"));
    // A drag from the body still places a copy.
    rig.wait(1.0);
    rig.drag(rig.at(1.0, 1, 0.5), rig.at(6.0, 1, 0.5), ALT);
    assert_eq!(rig.items(1).len(), 2, "copied, not cut");
}

#[test]
fn option_on_empty_space_of_a_midi_track_draws_an_empty_item_and_elsewhere_does_as_without() {
    let mut rig = Rig::with_tracks("pencil-midi-item", &["audio"]);
    rig.app.session_mut().run("track.add_instrument", json!({ "kind": "", "name": "Keys" })).unwrap();
    rig.frame(vec![], NONE);
    rig.click(rig.at(6.0, 1, 0.5), ALT);
    assert_eq!(rig.items(1).len(), 1);
    assert_eq!(rig.undo_title().as_deref(), Some("Add an empty MIDI item"));
    rig.wait(1.0);
    rig.drag(rig.at(10.0, 1, 0.5), rig.at(14.0, 1, 0.5), ALT);
    let items = rig.items(1);
    assert_eq!(items.len(), 2);
    assert!((items[1].start - 10.0).abs() < 0.05 && (items[1].len - 4.0).abs() < 0.05, "{items:?}");
    // On the audio track ⌥ draws nothing: the click places the playhead.
    rig.wait(1.0);
    rig.click(rig.at(8.0, 0, 0.5), ALT);
    assert_eq!(rig.items(0).len(), 1);
    assert!((rig.cursor() - 8.0).abs() < 0.05, "{}", rig.cursor());
}

#[test]
fn option_click_on_an_automation_point_deletes_it() {
    let mut rig = Rig::new("pencil-auto");
    let gain = rig.automate(0, "gain");
    let args = json!({ "lane": gain.to_string(), "seconds": 2.0, "value": -6.0 });
    rig.app.session_mut().run("automation.add_point", args).unwrap();
    rig.frame(vec![], NONE);
    rig.click(rig.on_auto(gain, 2.0, moody_ui::fader_pos(-6.0)), ALT);
    assert!(rig.auto_points(gain).is_empty());
    assert_eq!(rig.undo_title().as_deref(), Some("Delete automation points"));
}

#[test]
fn shift_option_drag_in_the_lanes_draws_the_range_even_over_items() {
    let mut rig = Rig::new("pencil-range");
    let both = Modifiers { shift: true, alt: true, ..NONE };
    rig.drag(rig.at(1.0, 0, 0.5), rig.at(3.0, 1, 0.5), both);
    let range = range(&rig).expect("a range");
    assert!((range.0 - 1.0).abs() < 0.05 && (range.1 - 3.0).abs() < 0.05, "{range:?}");
    assert_eq!(rig.items(0)[0].start, 0.0, "the item under it did not move");
}

#[test]
fn command_option_click_on_an_audio_item_adds_a_warp_marker_and_again_on_it_removes_it() {
    let mut rig = Rig::new("pencil-warp");
    let both = Modifiers { alt: true, ..CMD };
    rig.click(rig.at(2.0, 0, 0.5), both);
    assert_eq!(moody_core::warp::markers(&rig.items(0)[0]).len(), 1, "{:?}", rig.items(0)[0].warp);
    assert_eq!(rig.items(0).len(), 1, "and it is not cut");
    rig.wait(1.0);
    rig.click(rig.at(2.0, 0, 0.5), both);
    assert!(rig.items(0)[0].warp.is_empty());
}

#[test]
fn option_click_on_empty_tempo_space_adds_a_point_at_the_tempo_under_the_pointer() {
    let mut rig = Rig::new("pencil-tempo");
    rig.app.session_mut().run("tempo.set", json!({ "bpm": 60.0, "at_bar": 5 })).unwrap();
    rig.wait(0.1);
    let at = pos2(rig.in_tempo(4.0 * 60.0 + 20.0).x, rig.app.tempo_dot_y(90.0));
    rig.click(at, ALT);
    assert_eq!(rig.points(), [(1, 120.0, false), (3, 90.0, false), (5, 60.0, false)]);
    assert_eq!(rig.app.session().view().cursor, 0.0, "the playhead stays");
}

#[test]
fn with_option_or_control_held_a_badge_beside_the_pointer_says_what_a_press_would_do() {
    use moody_ui::Pencil;
    let mut rig = Rig::with_tracks("pencil-badge", &["audio"]);
    rig.app.session_mut().run("track.add_instrument", json!({ "kind": "", "name": "Keys" })).unwrap();
    rig.frame(vec![], NONE);
    let on_item = rig.at(2.0, 0, 0.5);
    rig.move_to(on_item, NONE);
    assert_eq!(rig.app.pencil(), None, "nothing without ⌥");
    rig.move_to(on_item, ALT);
    assert_eq!(rig.app.pencil(), Some(Pencil::Cut));
    rig.look_at("cut", egui::Rect::from_center_size(on_item + vec2(12.0, 12.0), vec2(80.0, 60.0)));
    rig.move_to(on_item, Modifiers { alt: true, ..CMD });
    assert_eq!(rig.app.pencil(), Some(Pencil::Stretch));
    rig.move_to(on_item, Modifiers { alt: true, shift: true, ..NONE });
    assert_eq!(rig.app.pencil(), Some(Pencil::Range));
    let empty_midi = rig.at(8.0, 1, 0.5);
    rig.move_to(empty_midi, ALT);
    assert_eq!(rig.app.pencil(), Some(Pencil::Draw));
    rig.look_at("draw", egui::Rect::from_center_size(empty_midi + vec2(12.0, 12.0), vec2(80.0, 60.0)));
    rig.move_to(rig.at(8.0, 0, 0.5), ALT);
    assert_eq!(rig.app.pencil(), None, "an audio track's empty row draws nothing");
    // `⌃` on an audio item: its edge stretches, its body slips.
    rig.move_to(on_item, CTRL);
    assert_eq!(rig.app.pencil(), Some(Pencil::Slip));
    rig.look_at("slip", egui::Rect::from_center_size(on_item + vec2(12.0, 12.0), vec2(80.0, 60.0)));
    let end = rig.items(0)[0].end();
    let edge = rig.at(end, 0, 0.5) - vec2(2.0, 0.0);
    rig.move_to(edge, CTRL);
    assert_eq!(rig.app.pencil(), Some(Pencil::Stretch));
    rig.look_at("stretch-edge", egui::Rect::from_center_size(edge + vec2(12.0, 12.0), vec2(80.0, 60.0)));
    rig.move_to(rig.at(8.0, 0, 0.5), CTRL);
    assert_eq!(rig.app.pencil(), None, "nothing to slip on empty space");
}

#[test]
fn with_select_a_warp_marker_is_dragged_by_its_foot_and_option_click_on_the_foot_removes_it() {
    let mut rig = Rig::new("pencil-warp-foot");
    rig.click(rig.at(2.0, 0, 0.5), Modifiers { alt: true, ..CMD });
    let marker = |rig: &Rig| moody_core::warp::markers(&rig.items(0)[0]);
    assert_eq!(marker(&rig).len(), 1);
    rig.wait(1.0);
    let foot = |rig: &Rig, secs: f64| pos2(rig.at(secs, 0, 0.5).x, rig.row_rect(0).bottom() - 4.0);
    rig.drag(foot(&rig, 2.0), foot(&rig, 2.5), NONE);
    assert_eq!(rig.items(0).len(), 1, "the item did not move or split");
    assert_eq!(rig.items(0)[0].start, 0.0, "the item did not move");
    let moved = marker(&rig);
    assert_eq!(moved.len(), 1, "{moved:?}");
    assert!((moved[0].0 - 2.5).abs() < 0.1, "the marker went with the pointer: {moved:?}");
    rig.wait(1.0);
    rig.click(foot(&rig, 2.5), ALT);
    assert!(rig.items(0)[0].warp.is_empty(), "removed");
    assert_eq!(rig.items(0).len(), 1, "and not cut");
}

#[test]
fn option_held_in_the_upper_ruler_plays_the_whole_mix_from_there_and_puts_the_transport_back() {
    let mut rig = Rig::new("pencil-listen");
    rig.playhead_to(0.5);
    let at = rig.on_ruler(2.0, 0.15);
    rig.press(at, ALT);
    assert!(rig.app.playing(), "it plays while held");
    assert!(rig.app.listening());
    assert!((rig.app.session().view().cursor - 2.0).abs() < 0.3, "from the pointer");
    rig.move_to(rig.on_ruler(3.0, 0.15), ALT);
    assert!((rig.app.session().view().cursor - 3.0).abs() < 0.3, "{}", rig.app.session().view().cursor);
    rig.release(rig.on_ruler(3.0, 0.15), ALT);
    assert!(!rig.app.playing() && !rig.app.listening());
    assert!((rig.app.session().view().cursor - 0.5).abs() < 1e-6, "the playhead is where it was");
    // Playing, it keeps playing once let go.
    rig.key(Key::Space, NONE);
    rig.press(at, ALT);
    rig.release(at, ALT);
    assert!(rig.app.playing());
}
