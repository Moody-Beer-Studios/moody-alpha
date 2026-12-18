//! An item's own controller events, as the Editor's controller lane edits them: drawn,
//! moved, set and deleted as one undo step each, selected by their places, and split and
//! glued with the item.

use moody_core::Session;
use moody_model::*;
use serde_json::json;

/// 120 bpm: a beat is half a second.
const BEAT: f64 = 0.5;

/// A session with a MIDI item of four beats from 0 and two notes, selected alone.
fn song() -> (Session, ItemId) {
    let mut s = Session::new(Project::new());
    s.run("track.add_instrument", json!({ "kind": "", "name": "Keys" })).unwrap();
    let track = *s.view().selection.tracks.iter().next().unwrap();
    let lane = s.project().track(track).unwrap().lanes[0].id;
    let clip = Clip::new(vec![Note::new(0, PPQ, 60, 100), Note::new(2 * PPQ, PPQ, 62, 100)], Vec::new());
    let item = Item::new_midi(clip, 0.0, 4.0 * BEAT);
    let id = item.id;
    s.edit("Add", |t| t.apply(Op::InsertItem { lane, item })).unwrap();
    s.view_mut().selection.items = [id].into();
    (s, id)
}

fn clip(s: &Session, id: ItemId) -> Clip {
    s.project().item(id).unwrap().item.midi().unwrap().clip.as_ref().clone()
}

/// (tick, value) of the item's events of `kind`.
fn events(s: &Session, id: ItemId, kind: ControlKind) -> Vec<(i64, u16)> {
    clip(s, id).controls.iter().filter(|c| c.kind == kind).map(|c| (c.at, c.value)).collect()
}

fn selected(s: &Session) -> Vec<usize> {
    s.view().selection.controls.iter().map(|(_, n)| *n).collect()
}

#[test]
fn a_drawn_stroke_writes_an_event_a_step_over_what_was_there_as_one_step() {
    let (mut s, id) = song();
    let wheel = ControlKind::Cc(1);
    s.run("control.add", json!({ "kind": "cc1", "beat": 1.0, "value": 10 })).unwrap();
    s.run("control.add", json!({ "kind": "cc64", "beat": 1.0, "value": 127 })).unwrap();
    // Two beats at a sixteenth: eight events, the one at beat 1 drawn over.
    let beats: Vec<String> = (0..8).map(|i| format!("{}", 0.5 + i as f64 * 0.25)).collect();
    let values: Vec<String> = (0..8).map(|i| format!("{}", i * 16)).collect();
    s.run("control.draw", json!({ "kind": "cc1", "beats": beats.join(","), "values": values.join(",") })).unwrap();
    let drawn = events(&s, id, wheel);
    assert_eq!(drawn.len(), 8);
    assert_eq!(drawn[0], (PPQ / 2, 0));
    assert_eq!(drawn[2], (PPQ, 32), "the 10 at beat 1 was drawn over");
    assert_eq!(events(&s, id, ControlKind::Cc(64)), [(PPQ, 127)], "another controller stays");
    assert_eq!(clip(&s, id).notes.len(), 2, "no note changed");
    assert_eq!(selected(&s).len(), 8, "the stroke is selected");
    assert!(s.view().selection.notes.is_empty());
    assert!(s.undo());
    assert_eq!(events(&s, id, wheel), [(PPQ, 10)], "one undo step takes the stroke back");
}

#[test]
fn selected_events_move_in_time_and_value_and_are_deleted() {
    let (mut s, id) = song();
    let wheel = ControlKind::Cc(1);
    s.run("control.draw", json!({ "kind": "cc1", "beats": "1,2", "values": "40,120" })).unwrap();
    s.run("control.select", json!({ "events": "1" })).unwrap();
    s.run("control.move", json!({ "beats": 0.5, "by": 20 })).unwrap();
    assert_eq!(events(&s, id, wheel), [(PPQ, 40), (5 * PPQ / 2, 127)], "a value stops at the most it can be");
    assert_eq!(selected(&s), [1], "the event moved stays selected");
    s.run("control.set_value", json!({ "value": 64 })).unwrap();
    assert_eq!(events(&s, id, wheel)[1].1, 64);
    let e = s.run("control.move", json!({ "beats": 4.0 })).unwrap_err().to_string();
    assert!(e.contains("out of the item"), "{e}");
    s.run("control.delete", json!({})).unwrap();
    assert_eq!(events(&s, id, wheel), [(PPQ, 40)]);
    assert!(s.view().selection.controls.is_empty());
    assert!(s.undo());
    assert_eq!(events(&s, id, wheel).len(), 2);
}

#[test]
fn selecting_notes_lets_go_of_the_events_and_the_other_way_round() {
    let (mut s, _) = song();
    s.run("control.add", json!({ "kind": "bend", "beat": 0.0, "value": 8192 })).unwrap();
    assert_eq!(selected(&s), [0]);
    s.run("note.select", json!({ "notes": "all" })).unwrap();
    assert!(s.view().selection.controls.is_empty());
    s.run("control.select", json!({ "events": "all" })).unwrap();
    assert!(s.view().selection.notes.is_empty());
}

#[test]
fn what_cannot_be_drawn_is_refused_in_words() {
    let (mut s, id) = song();
    let before = clip(&s, id);
    for (args, says) in [
        (json!({ "kind": "cc200", "beat": 0.0, "value": 1 }), "no controller"),
        (json!({ "kind": "cc1", "beat": 0.0, "value": 128 }), "0 to 127"),
        (json!({ "kind": "bend", "beat": 9.0, "value": 8192 }), "inside the item"),
    ] {
        let e = s.run("control.add", args).unwrap_err().to_string();
        assert!(e.contains(says), "{e}");
    }
    assert!(s.run("control.add", json!({ "kind": "bend", "beat": 0.0, "value": 16383 })).is_ok(), "a bend goes to 16383");
    assert!(s.undo());
    assert_eq!(clip(&s, id), before);
}

#[test]
fn a_split_leaves_each_half_the_events_inside_it() {
    let (mut s, _) = song();
    s.run("control.draw", json!({ "kind": "cc1", "beats": "0.5,1.5,2.5,3.5", "values": "1,2,3,4" })).unwrap();
    s.run("item.split_at", json!({ "seconds": 2.0 * BEAT })).unwrap();
    let tempo = s.project().props.tempo.clone();
    let mut halves: Vec<Item> = s.project().all_tracks().into_iter().flat_map(|t| t.items()).cloned().collect();
    halves.sort_by(|a, b| a.start.total_cmp(&b.start));
    let inside = |item: &Item| -> Vec<u16> {
        let midi = item.midi().unwrap();
        let window = midi.window(item.start, item.end(), &tempo);
        midi.clip.controls.iter().filter(|c| Midi::starts_in(c.at, window)).map(|c| c.value).collect()
    };
    assert_eq!(halves.len(), 2);
    assert_eq!(inside(&halves[0]), [1, 2]);
    assert_eq!(inside(&halves[1]), [3, 4]);
}

#[test]
fn events_copied_or_cut_paste_at_the_cursor_over_those_of_their_kind_and_copying_notes_forgets_them() {
    let (mut s, id) = song();
    let wheel = ControlKind::Cc(1);
    s.run("control.draw", json!({ "kind": "cc1", "beats": "0,0.5", "values": "10,20" })).unwrap();
    s.run("control.add", json!({ "kind": "cc1", "beat": 2.5, "value": 99 })).unwrap();
    s.run("control.select", json!({ "events": "0,1" })).unwrap();
    s.run("control.copy", json!({})).unwrap();
    assert_eq!(s.control_clip().map(|c| c.len()), Some(2));
    // At beat 2: the 99 between the two pasted is drawn over.
    s.view_mut().cursor = 2.0 * BEAT;
    s.run("control.paste", json!({ "item": id.to_string() })).unwrap();
    assert_eq!(events(&s, id, wheel), [(0, 10), (PPQ / 2, 20), (2 * PPQ, 10), (5 * PPQ / 2, 20)]);
    assert_eq!(selected(&s), [2, 3], "the pasted are selected");
    assert_eq!(s.undo_title(), Some("Paste controller events"));
    // Past the item's end the rest is left out; outside it, refused.
    s.run("control.paste", json!({ "item": id.to_string(), "beat": 3.75 })).unwrap();
    assert_eq!(events(&s, id, wheel).last(), Some(&(15 * PPQ / 4, 10)));
    assert!(s.run("control.paste", json!({ "item": id.to_string(), "beat": 5.0 })).is_err());
    // Cut takes them out; notes copied empty the events' clipboard.
    s.run("control.select", json!({ "events": "0" })).unwrap();
    s.run("control.cut", json!({})).unwrap();
    assert_eq!(events(&s, id, wheel)[0], (PPQ / 2, 20));
    assert_eq!(s.control_clip().map(|c| c.len()), Some(1));
    s.run("note.copy", json!({ "item": id.to_string(), "notes": "0" })).unwrap();
    assert!(s.control_clip().is_none() && s.note_clip().is_some());
}

#[test]
fn an_item_s_events_move_to_the_track_s_row_and_back_into_the_selected_items() {
    let (mut s, id) = song();
    let wheel = ControlKind::Cc(1);
    s.run("control.draw", json!({ "kind": "cc1", "beats": "0,1,2", "values": "10,60,30" })).unwrap();
    s.run("control.add", json!({ "kind": "cc64", "beat": 1.0, "value": 127 })).unwrap();
    s.run("control.to_automation", json!({ "kind": "cc1" })).unwrap();
    assert_eq!(s.undo_title(), Some("Controller to track automation"));
    assert!(events(&s, id, wheel).is_empty(), "the item's are removed");
    assert_eq!(events(&s, id, ControlKind::Cc(64)).len(), 1, "another controller stays");
    let track = s.project().item(id).unwrap().track.clone();
    let row = track.automation.of(&AutoTarget::Cc { number: 1 }).expect("a row for the wheel").clone();
    // Each value holds to the next: the row jumps at each event.
    assert_eq!(row.value_at(0.5 * BEAT), Some(10.0));
    assert_eq!(row.value_at(1.5 * BEAT), Some(60.0));
    assert_eq!(row.value_at(3.0 * BEAT), Some(30.0));
    // Back: the row's points over the selected item become events, and leave the row.
    s.view_mut().selection.items = [id].into();
    s.run("automation.to_items", json!({ "lane": row.id.to_string() })).unwrap();
    assert_eq!(s.undo_title(), Some("Automation to items"));
    let back = events(&s, id, wheel);
    assert_eq!(back.first(), Some(&(0, 10)));
    assert!(back.contains(&(PPQ, 60)) && back.contains(&(2 * PPQ, 30)), "{back:?}");
    assert!(back.iter().all(|(_, v)| [10, 60, 30].contains(v)), "held values, no ramp: {back:?}");
    let row = s.project().item(id).unwrap().track.automation.of(&AutoTarget::Cc { number: 1 }).unwrap().clone();
    assert!(row.points.is_empty(), "{:?}", row.points);
    assert!(s.run("control.to_automation", json!({ "kind": "cc7" })).is_err(), "no volume events to move");
}
