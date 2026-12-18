//! One MIDI channel at a time in the Editor (the design page's `channels`): the channel
//! button chooses which channel is drawn and edited, the others are ghosts that only
//! `⌥`-click takes, new notes and events go on the channel shown, and the lanes follow.

use crate::rig::*;
use eframe::egui::{Key, Pos2};
use moody_model::*;
use serde_json::json;

/// 120 bpm: a beat is half a second.
const BEAT: f64 = 0.5;
const WHEEL: ControlKind = ControlKind::Cc(1);

/// A bass on channel 1 (pitch 40, beats 0 and 2) with an upper voice on channel 2 (52 and
/// 55, beats 1 and 3), and the mod wheel on each channel; selected, the Editor open on it.
fn parts(test: &str) -> (Rig, ItemId) {
    let mut rig = Rig::with_tracks(test, &["audio"]);
    rig.app.session_mut().run("track.add_instrument", json!({ "kind": "", "name": "Bass" })).unwrap();
    let lane = rig.tracks()[1].lanes[0].id;
    let on = |ch: u8, n: Note| Note { ch, ..n };
    let notes = vec![
        on(0, Note::new(0, PPQ, 40, 100)),
        on(1, Note::new(PPQ, PPQ, 52, 90)),
        on(0, Note::new(2 * PPQ, PPQ, 40, 100)),
        on(1, Note::new(3 * PPQ, PPQ, 55, 90)),
    ];
    let controls = vec![
        Control { at: 0, ch: 0, kind: WHEEL, value: 30 },
        Control { at: PPQ, ch: 1, kind: WHEEL, value: 90 },
        Control { at: 2 * PPQ, ch: 1, kind: WHEEL, value: 100 },
    ];
    let item = Item::new_midi(Clip::new(notes, controls), 0.0, 8.0 * BEAT);
    let id = item.id;
    rig.app.session_mut().edit("Add", |t| t.apply(Op::InsertItem { lane, item })).unwrap();
    rig.app.session_mut().view_mut().selection.items = [id].into();
    rig.frame(vec![], NONE);
    rig.key(Key::Num2, CMD);
    rig.frame(vec![], NONE);
    (rig, id)
}

fn channels_of(rig: &Rig, id: ItemId) -> Vec<u8> {
    rig.app.session().project().item(id).unwrap().item.midi().unwrap().clip.notes.iter().map(|n| n.ch).collect()
}

/// Chooses `title` in the channel button's menu.
fn choose_channel(rig: &mut Rig, title: &str) {
    rig.click(rig.editor().channel_button.expect("the channel button fits").center(), NONE);
    rig.choose(title);
}

#[test]
fn the_channel_button_shows_one_channel_and_the_others_are_ghosts() {
    let (mut rig, id) = parts("channels-ghosts");
    let e = rig.editor();
    assert_eq!((e.notes_at.len(), e.others.len()), (4, 0), "all channels at first");
    assert!(rig.texts_in(e.zone).contains(&"All channels".to_string()), "{:?}", rig.texts_in(e.zone));
    rig.click(e.channel_button.unwrap().center(), NONE);
    let menu = rig.texts_in(rig.app.context_menu_rect().unwrap());
    assert!(menu.contains(&"2 notes · 1 event".to_string()) && menu.contains(&"2 notes · 2 events".to_string()), "{menu:?}");
    rig.choose("Channel 2");
    let e = rig.editor();
    assert_eq!(e.channel, Some(1));
    let mine: Vec<usize> = e.notes_at.iter().map(|(n, _)| *n).collect();
    assert_eq!(mine, [1, 3], "only channel 2's notes are taken");
    assert_eq!(e.others.iter().map(|(n, _, _)| *n).collect::<Vec<_>>(), [0, 2], "channel 1's are ghosts");
    assert_eq!(e.bars.iter().map(|(n, _)| *n).collect::<Vec<_>>(), [1, 3], "velocity follows the channel");
    rig.look_at("channel-2", e.zone);

    // ⌘A takes only channel 2's notes.
    rig.click(e.ruler.center(), NONE);
    rig.key(Key::A, CMD);
    assert_eq!(rig.selected_notes(id), [1, 3]);
    // A click on a ghost passes through: it is empty space, and lets go of the notes.
    let ghost = rig.editor().others[0].1.center();
    rig.click(ghost, NONE);
    assert!(rig.selected_notes(id).is_empty(), "a ghost cannot be selected");
    // ⌥-click on it goes to its channel.
    rig.click(ghost, ALT);
    assert_eq!(rig.editor().channel, Some(0));
    assert_eq!(rig.editor().others.len(), 2);
}

#[test]
fn a_note_drawn_goes_on_the_channel_shown_and_set_channel_moves_the_selection() {
    let (mut rig, id) = parts("channels-draw");
    choose_channel(&mut rig, "Channel 2");
    let at = rig.editor().at(2.5 * BEAT, 60);
    rig.click(at, ALT);
    let notes = rig.notes_of(id);
    let drawn = notes.iter().position(|n| n.2 == 60).expect("a note was drawn");
    assert_eq!(channels_of(&rig, id)[drawn], 1, "on channel 2");

    // Moved to channel 3 from the button's menu: it leaves the notes shown.
    rig.app.session_mut().view_mut().selection.notes = [(id, drawn)].into();
    choose_channel(&mut rig, "Set channel of the selection…");
    rig.text("3");
    rig.key(Key::Enter, NONE);
    assert_eq!(channels_of(&rig, id)[drawn], 2, "on channel 3 now");
    assert!(rig.editor().others.iter().any(|(n, _, ch)| *n == drawn && *ch == 2), "a ghost of channel 3");
    assert_eq!(rig.app.session().undo_title(), Some("Set the channel of notes"));
}

#[test]
fn a_controller_lane_shows_and_draws_the_channel_shown() {
    let (mut rig, id) = parts("channels-lane");
    rig.click(rig.editor().lanes[0].label.center(), NONE);
    rig.choose("Mod wheel");
    assert_eq!(rig.editor().lanes[0].control.events.len(), 3, "every channel's events with All channels");
    choose_channel(&mut rig, "Channel 2");
    let lane = rig.editor().lanes[0].clone();
    assert_eq!(lane.control.events.iter().map(|(n, ..)| *n).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(lane.control.others.len(), 1, "channel 1's wheel is a line behind");
    rig.look_at("lane", lane.rect);
    // Drawn with ⌥: on channel 2, and channel 1's event stays.
    let at = Pos2::new(rig.editor().x_of(3.0 * BEAT + 0.01), lane.y_of(64, 127));
    rig.click(at, ALT);
    let controls = rig.app.session().project().item(id).unwrap().item.midi().unwrap().clip.controls.clone();
    let wheel: Vec<(i64, u8, u16)> = controls.iter().filter(|c| c.kind == WHEEL).map(|c| (c.at, c.ch, c.value)).collect();
    assert!(wheel.contains(&(3 * PPQ, 1, 64)), "{wheel:?}");
    assert!(wheel.contains(&(0, 0, 30)), "channel 1's event is left alone: {wheel:?}");
}

#[test]
fn the_channel_shown_stays_with_its_item_and_next_channel_goes_round() {
    let (mut rig, id) = parts("channels-kept");
    choose_channel(&mut rig, "Channel 2");
    rig.app.session_mut().view_mut().selection.items.clear();
    rig.frame(vec![], NONE);
    rig.app.session_mut().view_mut().selection.items = [id].into();
    rig.frame(vec![], NONE);
    assert_eq!(rig.editor().channel, Some(1), "the item comes back on its channel");
    rig.palette("Editor: next channel", &[]);
    assert_eq!(rig.editor().channel, None, "past the last channel used: all of them");
}
