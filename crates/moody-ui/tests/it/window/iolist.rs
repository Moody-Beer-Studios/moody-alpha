//! The io list of a track's header (Track Headers Compared, `#try`): the track's input,
//! what it gets, its sends and its output, and the headers a route outlines.

use super::*;
use moody_ui::Routed;
use serde_json::json;

/// Vocal sends to verb and to delay; drums is a folder with kick in it.
fn routed(test: &str) -> (Rig, Vec<TrackId>) {
    let mut rig = Rig::with_tracks(test, &["vocal", "verb", "delay", "drums", "kick"]);
    let ids = rig.track_ids();
    rig.app.session_mut().view_mut().selection.tracks = [ids[4]].into();
    rig.app.session_mut().run("track.move_into", json!({ "parent": ids[3].to_string() })).unwrap();
    rig.on_track(0, "send.add", json!({ "to": ids[1].to_string(), "db": -9.0 }));
    rig.on_track(0, "send.add", json!({ "to": ids[2].to_string(), "db": -12.0, "pre": true }));
    rig.select_no_tracks();
    (rig, ids)
}

fn open(rig: &mut Rig, row: usize) -> moody_ui::IoListLayout {
    rig.click(rig.head(row).io.unwrap().center(), NONE);
    rig.app.io_list_layout().expect("the io list is open")
}

fn list(rig: &Rig) -> moody_ui::IoListLayout {
    rig.app.io_list_layout().expect("the io list is open")
}

fn sends(rig: &Rig, row: usize) -> Vec<(TrackId, f64, bool)> {
    rig.tracks()[row].props.sends.iter().map(|send| (send.to, send.gain_db, send.mute)).collect()
}

#[test]
fn the_io_button_opens_a_list_of_the_tracks_input_sends_and_output_and_closes_it_again() {
    let (mut rig, ids) = routed("io-list");
    let io = open(&mut rig, 0);
    assert_eq!(rig.selected_track_ids(), [ids[0]], "an unselected track becomes the selection");
    assert!(!rig.app.mixer_shown(), "the list, not the mixer");
    assert!(io.rect.top() > rig.head(0).io.unwrap().bottom(), "it hangs under its button");
    let texts = rig.texts_in(io.rect);
    // The rig's tracks are named after the test.
    for says in ["io-list-vocal · I/O", "In", "Input 1 · armed", "Sends", "→ io-list-verb", "→ io-list-delay", "pre"] {
        assert!(texts.iter().any(|t| t == says), "{says}: {texts:?}");
    }
    for says in ["Add a send", "Out", "→ Master"] {
        assert!(texts.iter().any(|t| t == says), "{says}: {texts:?}");
    }
    assert!(io.gets.is_none() && !texts.iter().any(|t| t == "Gets"), "nothing sends to it");
    assert_eq!(io.sends.iter().map(|row| row.to).collect::<Vec<_>>(), [ids[1], ids[2]]);
    // The button again closes it; so does Escape, and a press beside it, which goes on.
    rig.click(rig.head(0).io.unwrap().center(), NONE);
    assert!(rig.app.io_list_layout().is_none());
    open(&mut rig, 0);
    rig.key(Key::Escape, NONE);
    assert!(rig.app.io_list_layout().is_none());
    let io = open(&mut rig, 0);
    let beside = rig.head(4).name.center();
    assert!(!io.rect.contains(beside));
    rig.click(beside, NONE);
    assert!(rig.app.io_list_layout().is_none());
    assert_eq!(rig.selected_track_ids(), [ids[4]]);

    // What gets a send says from whom; a track in a folder plays to the folder.
    let io = open(&mut rig, 1);
    let gets = io.gets.expect("verb gets a send");
    assert_eq!(rig.texts_in(gets), ["Gets", "io-list-vocal"]);
    let io = open(&mut rig, 4);
    assert_eq!(io.out_to, Some(ids[3]));
    assert!(rig.texts_in(io.out).iter().any(|t| t == "→ io-list-drums"), "{:?}", rig.texts_in(io.out));
    // The fx list and the io list are not open together.
    rig.click(rig.head(4).fx.unwrap().center(), NONE);
    assert!(rig.app.io_list_layout().is_none() && rig.app.fx_list_layout().is_some());
    open(&mut rig, 4);
    assert!(rig.app.fx_list_layout().is_none());
}

#[test]
fn the_input_of_the_io_list_opens_its_choice_in_place_and_a_line_of_it_gives_that_input() {
    let (mut rig, ids) = routed("io-list-input");
    let io = open(&mut rig, 0);
    assert!(io.inputs.is_empty());
    rig.click(io.input.unwrap().center(), NONE);
    let chosen = list(&rig);
    assert!(chosen.inputs.len() >= 3, "{chosen:?}");
    assert!(chosen.rect.height() > io.rect.height() && chosen.inputs[0].top() >= chosen.input.unwrap().bottom());
    assert!(rig.texts_in(chosen.inputs[1]).iter().any(|t| t == "Input 1 ✓"), "{:?}", rig.texts_in(chosen.inputs[1]));
    assert!(rig.app.input_menu().is_empty(), "in the list, not in the header's menu");
    // The line again folds the choice away.
    rig.click(chosen.input.unwrap().center(), NONE);
    assert!(list(&rig).inputs.is_empty());
    rig.click(io.input.unwrap().center(), NONE);
    rig.click(list(&rig).inputs[2].center(), NONE);
    assert!(rig.app.io_list_layout().is_none(), "the list closes on a choice");
    assert_eq!(rig.tracks()[0].props.input.map(|i| (i.first, i.count)), Some((2, 1)));
    assert_eq!(rig.selected_track_ids(), [ids[0]]);
    rig.key(Key::Z, CMD);
    assert_eq!(rig.tracks()[0].props.input, None, "one undo step");
}

#[test]
fn no_input_is_the_first_choice_of_the_io_list_and_its_line_gives_the_track_an_input_again() {
    let (mut rig, ids) = routed("io-list-no-input");
    let io = open(&mut rig, 0);
    rig.click(io.input.unwrap().center(), NONE);
    let chosen = list(&rig);
    assert!(rig.texts_in(chosen.inputs[0]).iter().any(|t| t == "No input"));
    assert!(rig.texts_in(chosen.inputs[1]).iter().any(|t| t == "Input 1 ✓"));
    rig.click(chosen.inputs[0].center(), NONE);
    assert!(rig.app.io_list_layout().is_none(), "the list closes on a choice");
    let props = rig.tracks()[0].props.clone();
    assert!(props.no_input && !props.armed, "{props:?}");
    assert_eq!(rig.selected_track_ids(), [ids[0]]);
    let head = rig.head(0);
    assert!(head.arm.is_none() && head.input.is_none(), "selected, and still not armed: {head:?}");
    // The line stays, reads No input, and says where an input comes from.
    let io = open(&mut rig, 0);
    let line = io.input.expect("the line stays");
    let texts = rig.texts_in(line);
    assert!(texts.ends_with(&["In".to_string(), "No input".to_string()]), "{texts:?}");
    let tip = rig.tip_at(pos2(line.center().x, line.center().y));
    assert!(tip.iter().any(|t| t.starts_with("No input:") && t.ends_with("Click to give it one")), "{tip:?}");
    rig.click(line.center(), NONE);
    let chosen = list(&rig);
    assert!(rig.texts_in(chosen.inputs[0]).iter().any(|t| t == "No input ✓"), "{:?}", rig.texts_in(chosen.inputs[0]));
    rig.click(chosen.inputs[2].center(), NONE);
    let props = rig.tracks()[0].props.clone();
    assert!(!props.no_input && props.input.map(|i| (i.first, i.count)) == Some((2, 1)), "{props:?}");
    assert!(rig.head(0).arm.is_some());
    rig.key(Key::Z, CMD);
    assert!(rig.tracks()[0].props.no_input, "one undo step");
    // A folder is given no input the same way.
    let io = open(&mut rig, 3);
    rig.click(io.input.unwrap().center(), NONE);
    rig.click(list(&rig).inputs[0].center(), NONE);
    assert!(rig.tracks()[3].props.no_input && rig.head(3).arm.is_none());
}

#[test]
fn a_send_is_added_switched_off_set_and_removed_in_the_io_list_each_as_one_undo_step() {
    let (mut rig, ids) = routed("io-list-sends");
    let before = sends(&rig, 0);
    let io = open(&mut rig, 0);
    // Add a send lists what it can reach: not itself, nor what it sends to already.
    rig.click(io.add.unwrap().center(), NONE);
    let adding = list(&rig);
    assert!(adding.add.is_none());
    assert_eq!(adding.dests.iter().map(|(to, _)| *to).collect::<Vec<_>>(), [ids[3], ids[4]]);
    let kick = adding.dests[1].1;
    assert_eq!(rig.texts_in(kick), ["→ io-list-sends-kick"]);
    rig.click(kick.center(), NONE);
    let io = list(&rig);
    assert_eq!(sends(&rig, 0)[2], (ids[4], 0.0, false), "at 0 dB, as the action adds it");
    assert!(io.sends.len() == 3 && io.add.is_some() && io.dests.is_empty(), "{io:?}");
    rig.key(Key::Z, CMD);
    assert_eq!(sends(&rig, 0), before, "adding is one step");
    let io = list(&rig);

    // The dot switches it off and on.
    rig.click(io.sends[0].dot.center(), NONE);
    assert!(sends(&rig, 0)[0].2 && !sends(&rig, 0)[1].2);
    assert!(rig.app.io_list_layout().is_some(), "the list stays");
    rig.key(Key::Z, CMD);
    assert_eq!(sends(&rig, 0), before, "switching off is one step");

    // Its level block is dragged, finer with ⇧, and written in it while it is held.
    let level = io.sends[0].level;
    rig.press(level.center(), NONE);
    rig.move_to(level.center() + vec2(12.0, 0.0), NONE);
    let coarse = sends(&rig, 0)[0].1;
    assert!(coarse > -9.0, "{coarse}");
    let says = format!("−{:.1}", -coarse);
    assert!(rig.texts_in(level).contains(&says), "{says}: {:?}", rig.texts_in(level));
    rig.release(level.center() + vec2(12.0, 0.0), NONE);
    assert_eq!(sends(&rig, 0)[0].1, coarse);
    rig.key(Key::Z, CMD);
    assert_eq!(sends(&rig, 0), before, "a drag is one step");
    rig.press(level.center(), SHIFT);
    rig.move_to(level.center() + vec2(12.0, 0.0), SHIFT);
    let fine = sends(&rig, 0)[0].1;
    rig.release(level.center() + vec2(12.0, 0.0), SHIFT);
    assert!(fine > -9.0 && fine - -9.0 < (coarse - -9.0) * 0.2, "{fine} against {coarse}");
    rig.key(Key::Z, CMD);

    // Escape while it is held puts it back, and the list stays.
    rig.press(level.center(), NONE);
    rig.move_to(level.center() + vec2(-20.0, 0.0), NONE);
    assert!(sends(&rig, 0)[0].1 < -9.0);
    rig.key(Key::Escape, NONE);
    rig.release(level.center() + vec2(-20.0, 0.0), NONE);
    assert_eq!(sends(&rig, 0), before);
    assert!(rig.app.io_list_layout().is_some(), "Escape ended the drag, not the list");

    // Two presses put it at 0 dB.
    rig.wait(1.0);
    rig.double_click(level.center());
    assert_eq!(sends(&rig, 0)[0].1, 0.0);
    rig.key(Key::Z, CMD);
    assert_eq!(sends(&rig, 0), before);

    // The cross removes it.
    rig.move_to(io.sends[0].rect.center(), NONE);
    rig.click(io.sends[0].remove.center(), NONE);
    assert_eq!(sends(&rig, 0), [before[1]]);
    assert_eq!(list(&rig).sends.len(), 1);
    rig.key(Key::Z, CMD);
    assert_eq!(sends(&rig, 0), before, "removing is one step");
}

#[test]
fn the_output_of_the_io_list_inverts_the_polarity_sets_the_volume_and_asks_where_a_top_level_track_plays() {
    let (mut rig, ids) = routed("io-list-out");
    let io = open(&mut rig, 0);
    rig.click(io.phase.center(), NONE);
    assert!(rig.tracks()[0].props.phase);
    rig.key(Key::Z, CMD);
    assert!(!rig.tracks()[0].props.phase, "one undo step");
    // The track's own level block, as the header's.
    rig.drag(io.level.center(), io.level.center() + vec2(-15.0, 0.0), NONE);
    let gain = rig.gain(0);
    assert!(gain < 0.0 && rig.app.io_list_layout().is_some(), "{gain}");
    rig.key(Key::Z, CMD);
    assert_eq!(rig.gain(0), 0.0);
    // A top-level track's output asks in the palette.
    rig.click(io.out_name.center(), NONE);
    assert!(rig.app.io_list_layout().is_none());
    assert!(rig.app.palette().is_some(), "it asks for the outputs");
    rig.key(Key::Escape, NONE);
    // A track in a folder plays through it: the press does nothing.
    let io = open(&mut rig, 4);
    rig.click(io.out_name.center(), NONE);
    assert!(rig.app.io_list_layout().is_some() && rig.app.palette().is_none());
    assert_eq!(rig.parent_of(ids[4]), Parent::Track(ids[3]));
}

#[test]
fn the_io_button_and_the_names_in_its_list_outline_the_headers_they_are_connected_to() {
    let (mut rig, ids) = routed("io-list-routes");
    assert!(rig.app.layout().routed.is_empty());
    // Under the pointer, the button of vocal shows where it sends to.
    rig.move_to(rig.head(0).io.unwrap().center(), NONE);
    assert_eq!(rig.app.layout().routed, [(ids[1], Routed::To), (ids[2], Routed::To)]);
    // That of verb, who sends to it.
    rig.move_to(rig.head(1).io.unwrap().center(), NONE);
    assert_eq!(rig.app.layout().routed, [(ids[0], Routed::From)]);
    // A send that is off is no route.
    let send = rig.tracks()[0].props.sends[1].id;
    rig.app.session_mut().run("send.toggle_mute", json!({ "send": send.to_string() })).unwrap();
    rig.move_to(rig.head(0).io.unwrap().center(), NONE);
    assert_eq!(rig.app.layout().routed, [(ids[1], Routed::To)]);
    rig.move_to(rig.head(0).name.center(), NONE);
    assert!(rig.app.layout().routed.is_empty());

    // In the list, the name of a send outlines its target, and the folder's that folder.
    let io = open(&mut rig, 0);
    rig.move_to(io.heading.center(), NONE);
    assert!(rig.app.layout().routed.is_empty(), "{:?}", rig.app.layout().routed);
    rig.move_to(io.sends[1].name.left_center() + vec2(8.0, 0.0), NONE);
    assert_eq!(rig.app.layout().routed, [(ids[2], Routed::To)]);
    rig.move_to(io.out_name.left_center() + vec2(8.0, 0.0), NONE);
    assert!(rig.app.layout().routed.is_empty(), "the master has no header");
    let io = open(&mut rig, 4);
    rig.move_to(io.out_name.left_center() + vec2(8.0, 0.0), NONE);
    assert_eq!(rig.app.layout().routed, [(ids[3], Routed::To)]);
}

#[test]
fn the_format_and_the_polarity_stand_in_the_heading_and_do_nothing_on_a_frozen_track() {
    let (mut rig, _) = routed("io-list-title");
    let io = open(&mut rig, 0);
    // The polarity is the last thing of the heading, the format before it: neither is on
    // the output's line, which begins with where the track plays to.
    assert!(io.heading.contains_rect(io.format) && io.heading.contains_rect(io.phase), "{io:?}");
    assert!(io.format.right() < io.phase.left() && io.phase.right() <= io.rect.right() - 10.0, "{io:?}");
    assert_eq!(rig.texts_in(io.heading), ["io-list-title-vocal · I/O"]);
    assert_eq!(rig.texts_in(io.out)[..2], ["Out".to_string(), "→ Master".to_string()]);
    rig.click(io.format.center(), NONE);
    rig.click(io.phase.center(), NONE);
    let props = rig.tracks()[0].props.clone();
    assert!(props.phase && props.format == moody_model::ChannelFormat::Mono);
    assert!(rig.tip_at(io.format.center()).iter().any(|line| line.contains("Mono: make it stereo")));
    assert!(rig.tip_at(io.phase.center()).iter().any(|line| line.contains("Polarity inverted: put it back")));

    // Frozen, they are what was rendered: a press changes nothing and says why.
    let id = rig.tracks()[0].id;
    let mut frozen = props.clone();
    frozen.freeze = Some(moody_model::Freeze::new(moody_model::SourceId::new(), "stale"));
    rig.app.session_mut().edit("Freeze", |t| t.apply(moody_model::Op::SetTrack { id, props: frozen.clone() })).unwrap();
    rig.frame(vec![], NONE);
    let io = list(&rig);
    rig.click(io.format.center(), NONE);
    rig.click(io.phase.center(), NONE);
    assert_eq!(rig.tracks()[0].props, frozen, "{}", rig.app.message());
    assert!(rig.app.message().contains("is frozen: unfreeze it to change its format or its polarity"), "{}", rig.app.message());
    assert!(rig.tip_at(io.format.center()).iter().any(|line| line.contains("Mono. Frozen: unfreeze to change it")));
    assert!(rig.app.io_list_layout().is_some(), "the list stays open");
}
