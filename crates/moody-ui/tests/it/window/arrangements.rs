//! Arrangements in the window (O-3, O-4): choosing one from the menu and the palette,
//! playing through it, what the Sections lane and the status line say of it, and keeping
//! which one is chosen.

use super::*;
use serde_json::json;

/// 120 bpm, a bar 2 s: sections "A" 0 to 2 s and "B" 2 to 4 s over the two items, and the
/// arrangement "Live" of B, A, B, chosen.
fn live(test: &str) -> Rig {
    let mut rig = Rig::simulated(test, vec![wav(&format!("{test}-one.wav")), wav(&format!("{test}-two.wav"))]);
    let session = rig.app.session_mut();
    session.run("section.add", json!({ "name": "A", "at_bar": 1, "bars": 1 })).unwrap();
    session.run("section.add", json!({ "name": "B", "at_bar": 2, "bars": 1 })).unwrap();
    session.run("arrangement.new", json!({ "name": "Live" })).unwrap();
    session.run("arrangement.move_entry", json!({ "entry": 2, "to": 1 })).unwrap();
    session.run("arrangement.add_entry", json!({ "section": "B" })).unwrap();
    rig.frame(vec![], NONE);
    rig
}

fn chosen(rig: &Rig) -> Option<String> {
    let session = rig.app.session();
    let id = session.view().arrangement?;
    session.project().props.arrangements.iter().find(|a| a.id == id).map(|a| a.name.clone())
}

/// The texts of the bar at the top that say anything of an arrangement.
fn top(rig: &Rig) -> Vec<String> {
    rig.app.layout().bar.arrangement.map(|chip| rig.texts_in(chip)).unwrap_or_default()
}

/// Whether the top bar's chip of the arrangement ends on `text`.
fn says(rig: &Rig, text: &str) -> bool {
    top(rig).iter().any(|t| t.ends_with(text))
}

/// The texts drawn on the block of the section called `name`, in the order of the alphabet.
fn block(rig: &Rig, name: &str) -> Vec<String> {
    let mut texts = rig.texts_in(rig.section_rect(name));
    texts.sort();
    texts
}

#[test]
fn an_arrangement_plays_its_sections_in_its_order_and_stops_after_the_last() {
    let mut rig = live("arrangement-plays");
    assert!(says(&rig, "Live"), "{:?}", top(&rig));
    // The playhead is in no section of it: it plays from its first, B.
    rig.playhead_to(6.0);
    rig.key(Key::Space, NONE);
    rig.wait(0.5);
    assert!((rig.cursor() - 2.5).abs() < 0.1, "half a second into B, not {}", rig.cursor());
    assert!(says(&rig, "Live · 1 of 3"), "{:?}", top(&rig));
    // At the end of B it jumps to A, and plays on into B with no jump.
    rig.wait(1.0);
    rig.wait(1.0);
    assert!((rig.cursor() - 0.5).abs() < 0.1, "half a second into A, not {}", rig.cursor());
    assert!(says(&rig, "Live · 2 of 3"), "{:?}", top(&rig));
    rig.wait(2.0);
    assert!((rig.cursor() - 2.5).abs() < 0.1, "in B again, not {}", rig.cursor());
    assert!(says(&rig, "Live · 3 of 3"), "{:?}", top(&rig));
    // After the last it stops by itself, as Space would: the playhead goes back.
    rig.wait(2.0);
    rig.wait(0.1);
    assert!(!rig.app.playing());
    assert!((rig.cursor() - 6.0).abs() < 1e-6, "back where it was started from, not {}", rig.cursor());

    // From inside a section it plays from there: the rest of A, B, and the end.
    rig.playhead_to(1.0);
    rig.key(Key::Space, NONE);
    rig.wait(0.5);
    assert!((rig.cursor() - 1.5).abs() < 0.1, "{}", rig.cursor());
    rig.wait(2.0);
    assert!(rig.app.playing() && (rig.cursor() - 3.5).abs() < 0.1, "{}", rig.cursor());
    rig.wait(1.0);
    rig.wait(0.1);
    assert!(!rig.app.playing());
}

#[test]
fn the_timeline_as_it_lies_plays_on_past_the_sections_and_round_a_loop() {
    let mut rig = live("arrangement-off");
    // With the range looped the arrangement waits: the loop goes round.
    rig.app.session_mut().run("range.set", json!({ "start": 3.0, "end": 3.5 })).unwrap();
    rig.app.run_menu("transport.toggle_loop");
    rig.playhead_to(3.0);
    rig.key(Key::Space, NONE);
    rig.wait(0.75);
    assert!((rig.cursor() - 3.25).abs() < 0.1, "round the loop, not {}", rig.cursor());
    rig.key(Key::Space, NONE);
    rig.app.run_menu("transport.toggle_loop");

    // Chosen from the Song menu: the timeline as it lies plays past the end of B.
    rig.app.run_menu("arrangement.choose");
    assert_eq!(chosen(&rig), None);
    // The bar is drawn before the menu's line runs: the next frame has no chip.
    rig.frame(vec![], NONE);
    assert!(!says(&rig, "Live"), "{:?}", top(&rig));
    rig.playhead_to(3.5);
    rig.key(Key::Space, NONE);
    rig.wait(1.0);
    assert!(rig.app.playing() && (rig.cursor() - 4.5).abs() < 0.1, "{}", rig.cursor());
    rig.key(Key::Space, NONE);
}

#[test]
fn the_song_menu_and_the_palette_play_an_arrangement_by_name_and_a_section_adds_itself() {
    let mut rig = live("arrangement-menu");
    let song = |rig: &Rig| -> Vec<String> {
        let menus = rig.app.menus();
        let song = menus.iter().find(|m| m.title == "Song").unwrap();
        song.lines()
            .into_iter()
            .filter_map(|item| match item {
                moody_ui::MenuItem::Action { title, .. } => Some(title.clone()),
                _ => None,
            })
            .collect()
    };
    assert!(song(&rig).iter().any(|t| t == "Play arrangement “Live”"), "{:?}", song(&rig));
    rig.app.run_menu("arrangement.choose");
    assert_eq!(chosen(&rig), None);
    rig.palette("Play arrangement “Live”", &[]);
    assert_eq!(chosen(&rig).as_deref(), Some("Live"));

    // A section's own menu adds it to the arrangement chosen, after the last.
    rig.right_click(rig.section_rect("A").center(), NONE);
    assert!(rig.menu_ids().contains(&"arrangement.add_entry"));
    rig.choose("Add section to arrangement");
    let session = rig.app.session();
    let project = session.project();
    let names: Vec<&str> =
        project.props.arrangements[0].played(&project.props.sections).iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["B", "A", "B", "A"]);
    assert_eq!(rig.undo_title().as_deref(), Some("Add section to arrangement"));
}

#[test]
fn a_section_says_where_it_plays_in_the_arrangement_chosen() {
    let mut rig = live("arrangement-places");
    assert_eq!(block(&rig, "A"), ["2", "A"]);
    assert_eq!(block(&rig, "B"), ["1·3", "B"]);
    // Left out of it, it says nothing; nor does any while the timeline plays as it lies.
    rig.app.session_mut().run("arrangement.remove_entry", json!({ "entry": 2 })).unwrap();
    rig.frame(vec![], NONE);
    assert_eq!(block(&rig, "A"), ["A"]);
    assert_eq!(block(&rig, "B"), ["1·2", "B"]);
    rig.app.run_menu("arrangement.choose");
    rig.frame(vec![], NONE);
    assert_eq!(block(&rig, "B"), ["B"]);
}

#[test]
fn recording_is_off_while_an_arrangement_is_chosen_and_says_so() {
    let mut rig = live("arrangement-no-record");
    assert_eq!(chosen(&rig).as_deref(), Some("Live"));
    let tracks = rig.tracks().len();
    rig.key(Key::R, NONE);
    assert!(!rig.app.recording());
    assert_eq!(rig.app.message(), "cannot record while “Live” plays: choose Timeline to record");
    assert_eq!(rig.tracks().len(), tracks, "no armed track is made for it");
    // With the timeline chosen it records again.
    rig.app.session_mut().view_mut().arrangement = None;
    rig.frame(vec![], NONE);
    rig.key(Key::R, NONE);
    assert!(rig.app.recording());
}

#[test]
fn next_and_previous_entry_step_at_the_bar_line_while_playing_and_move_the_playhead_when_stopped() {
    let test = "arrangement-step";
    let mut rig = Rig::simulated(test, vec![wav(&format!("{test}-one.wav")), wav(&format!("{test}-two.wav"))]);
    let session = rig.app.session_mut();
    // 120 bpm, a bar 2 s: A 0 to 4 s, B 4 to 8 s, C 8 to 12 s; "Live" plays A, C, B.
    for (n, name) in ["A", "B", "C"].iter().enumerate() {
        session.run("section.add", json!({ "name": name, "at_bar": 2 * n + 1, "bars": 2 })).unwrap();
    }
    session.run("arrangement.new", json!({ "name": "Live" })).unwrap();
    session.run("arrangement.move_entry", json!({ "entry": 3, "to": 2 })).unwrap();
    rig.frame(vec![], NONE);
    // Stopped, it moves the playhead to the next entry's section: C.
    rig.playhead_to(1.0);
    rig.app.run_menu("arrangement.next_entry");
    assert!((rig.cursor() - 8.0).abs() < 1e-6, "{}", rig.cursor());
    rig.app.run_menu("arrangement.previous_entry");
    assert!(rig.cursor().abs() < 1e-6, "{}", rig.cursor());
    // Playing bar 1 of A, Next waits for bar 2's line and plays C from there.
    rig.key(Key::Space, NONE);
    rig.wait(1.0);
    rig.app.run_menu("arrangement.next_entry");
    rig.wait(0.5);
    assert!((rig.cursor() - 1.5).abs() < 0.1, "still in A until the bar line: {}", rig.cursor());
    assert!(says(&rig, "Live · 1 of 3"), "{:?}", top(&rig));
    rig.wait(1.0);
    rig.wait(0.1);
    assert!((rig.cursor() - 8.6).abs() < 0.15, "C from the bar line: {}", rig.cursor());
    assert!(says(&rig, "Live · 2 of 3"), "{:?}", top(&rig));
    // Previous from C: at C's next bar line (10 s), back to A.
    rig.app.run_menu("arrangement.previous_entry");
    rig.wait(1.0);
    rig.wait(0.5);
    assert!((rig.cursor() - 0.2).abs() < 0.15, "A again: {}", rig.cursor());
    assert!(says(&rig, "Live · 1 of 3"), "{:?}", top(&rig));
    // After A, C follows as the arrangement has it.
    rig.wait(2.0);
    rig.wait(2.0);
    assert!(rig.cursor() > 8.0 && rig.cursor() < 12.0, "C after A: {}", rig.cursor());
}
