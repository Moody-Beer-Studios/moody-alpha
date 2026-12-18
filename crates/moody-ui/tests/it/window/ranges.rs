//! Range operations from the keys and the context menu of the ruler (D-5), and sections
//! dragged with their time (D-6): the drop indicator, Escape, ⌥ for a copy, one undo step.

use super::*;

const CMD_ALT: Modifiers = Modifiers { alt: true, ctrl: false, shift: false, mac_cmd: true, command: true };
const CMD_SHIFT: Modifiers = Modifiers { alt: false, ctrl: false, shift: true, mac_cmd: true, command: true };

/// The items of track `row` as (start, end).
fn spans(rig: &Rig, row: usize) -> Vec<(f64, f64)> {
    rig.items(row).iter().map(|i| ((i.start * 1e6).round() / 1e6, (i.end() * 1e6).round() / 1e6)).collect()
}

/// Draws the range from 1 to 2 s over the lanes with ⇧⌥.
fn range_one_to_two(rig: &mut Rig) {
    rig.drag(rig.at(1.0, 0, 0.5), rig.at(2.0, 0, 0.5), PEN);
    assert!(near(range(rig), Some((1.0, 2.0))), "{:?}", range(rig));
}

#[test]
fn the_keys_cut_copy_paste_delete_insert_and_duplicate_time_each_as_one_step() {
    let mut rig = Rig::new("range-keys");
    range_one_to_two(&mut rig);

    rig.key(Key::Backspace, SHIFT);
    assert_eq!(rig.undo_title().as_deref(), Some("Delete time"));
    assert_eq!(spans(&rig, 0), [(0.0, 1.0), (1.0, 3.0)], "the second goes up to close the gap");
    assert_eq!(spans(&rig, 1), [(0.0, 1.0), (1.0, 3.0)], "on every track");
    rig.key(Key::Z, CMD);
    assert_eq!(spans(&rig, 0), [(0.0, 4.0)]);

    rig.app.session_mut().run("range.set", serde_json::json!({ "start": 1.0, "end": 2.0 })).unwrap();
    rig.key(Key::D, CMD_ALT);
    assert_eq!(rig.undo_title().as_deref(), Some("Duplicate time"));
    assert_eq!(spans(&rig, 0), [(0.0, 2.0), (2.0, 3.0), (3.0, 5.0)]);
    assert!(near(range(&rig), Some((2.0, 3.0))), "the range moves onto the copy");
    rig.key(Key::Z, CMD);

    rig.app.session_mut().run("range.set", serde_json::json!({ "start": 1.0, "end": 2.0 })).unwrap();
    rig.key(Key::E, CMD_SHIFT);
    assert_eq!(rig.undo_title().as_deref(), Some("Insert silence"));
    assert_eq!(spans(&rig, 0), [(0.0, 1.0), (2.0, 5.0)]);
    rig.key(Key::Z, CMD);

    // Copy changes nothing; cut takes the time out; paste puts it in at the playhead.
    let before = rig.app.session().project().clone();
    rig.key(Key::C, CMD);
    assert_eq!(*rig.app.session().project(), before);
    assert_eq!(rig.undo_title().as_deref(), Some("Import audio"), "copy made no step");
    rig.key(Key::X, CMD);
    assert_eq!(rig.undo_title().as_deref(), Some("Cut time"));
    assert_eq!(spans(&rig, 0), [(0.0, 1.0), (1.0, 3.0)]);
    rig.playhead_to(0.0);
    rig.key(Key::V, CMD);
    assert_eq!(rig.undo_title().as_deref(), Some("Paste time"));
    assert_eq!(spans(&rig, 0), [(0.0, 1.0), (1.0, 2.0), (2.0, 4.0)], "the second of audio that was cut comes first");
}

#[test]
fn the_ruler_menu_with_a_range_lists_the_range_operations() {
    let mut rig = Rig::new("range-menu");
    range_one_to_two(&mut rig);
    rig.right_click(rig.on_ruler(3.0, 0.15), NONE);
    let ids = rig.menu_ids();
    for id in ["range.cut", "range.copy", "range.paste", "range.delete_time", "range.insert_silence", "range.duplicate"] {
        assert!(ids.contains(&id), "{id} in {ids:?}");
    }
    rig.choose("Delete time");
    assert_eq!(spans(&rig, 1), [(0.0, 1.0), (1.0, 3.0)]);
    assert!(rig.app.context_menu().is_none());
}

#[test]
fn deleting_half_a_bar_says_which_bar_got_a_signature_of_its_own() {
    let mut rig = Rig::new("range-odd");
    rig.app.session_mut().run("range.set", serde_json::json!({ "start": 0.0, "end": 1.0 })).unwrap();
    rig.key(Key::Backspace, SHIFT);
    assert!(rig.app.message().contains("bar 1 is 2/4 now"), "{}", rig.app.message());
    assert_eq!(rig.tempo().signatures()[0].beats_per_bar, 2);
}

/// Intro, Verse and Chorus, two bars (4 s) each from 0 s.
fn three_sections(test: &str) -> Rig {
    let mut rig = Rig::new(test);
    for (name, bar) in [("Intro", 1), ("Verse", 3), ("Chorus", 5)] {
        rig.app.session_mut().run("section.add", serde_json::json!({ "name": name, "at_bar": bar, "bars": 2 })).unwrap();
    }
    rig.wait(1.0);
    rig
}

fn names(rig: &Rig) -> Vec<String> {
    rig.sections().into_iter().filter(|s| !s.is_marker()).map(|s| s.name).collect()
}

#[test]
fn a_section_dragged_onto_the_start_of_another_shows_where_it_lands_and_goes_there_with_its_time() {
    let mut rig = three_sections("section-rearrange");
    let before = rig.app.session().project().clone();
    let (from, to) = (rig.in_sections(10.0), rig.in_sections(0.6));
    rig.press(from, NONE);
    rig.move_to(from + (to - from) * 0.5, NONE);
    rig.move_to(to, NONE);
    assert_eq!(rig.app.section_drop(), Some(0.0), "the start of the Intro, nearest the pointer");
    let lane = rig.app.layout().sections;
    assert_eq!(rig.texts_in(lane).iter().filter(|t| *t == "Chorus").count(), 2, "the section, and its name at the line");
    // Escape: it stays, and letting go does nothing.
    rig.key(Key::Escape, NONE);
    assert_eq!(rig.app.section_drop(), None);
    rig.release(to, NONE);
    assert_eq!(*rig.app.session().project(), before);
    assert_eq!(rig.cursor(), 0.0, "the press that was cancelled does not place the playhead");

    rig.wait(1.0);
    rig.drag(from, to, NONE);
    assert_eq!(names(&rig), ["Chorus", "Intro", "Verse"]);
    assert_eq!(rig.undo_title().as_deref(), Some("Move section with its time"));
    assert_eq!(spans(&rig, 0), [(0.0, 4.0)].map(|(a, b)| (a + 4.0, b + 4.0)), "the Intro's audio moved with the Intro");
    rig.key(Key::Z, CMD);
    assert_eq!(*rig.app.session().project(), before, "one step");

    // ⌥: a copy of the Verse after the Chorus, and the Verse stays.
    rig.wait(1.0);
    rig.drag(rig.in_sections(6.0), rig.in_sections(11.8), ALT);
    assert_eq!(names(&rig), ["Intro", "Verse", "Chorus", "Verse"]);
}

#[test]
fn the_section_menu_moves_duplicates_and_deletes_with_the_time() {
    let mut rig = three_sections("section-menu");
    rig.right_click(rig.in_sections(6.0), NONE);
    let ids = rig.menu_ids();
    for id in ["section.move_earlier", "section.move_later", "section.duplicate", "section.delete_time"] {
        assert!(ids.contains(&id), "{id} in {ids:?}");
    }
    rig.choose("Move section before the one before it");
    assert_eq!(names(&rig), ["Verse", "Intro", "Chorus"]);
    assert_eq!(spans(&rig, 0), [(4.0, 8.0)], "the Intro's audio went after the Verse with it");
    rig.right_click(rig.in_sections(6.0), NONE);
    rig.choose("Delete section with its time");
    assert_eq!(names(&rig), ["Verse", "Chorus"]);
    assert_eq!(spans(&rig, 0), [], "the Intro's audio went with it");
}
