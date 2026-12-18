//! The Arrangement panel (`⌘4`): the entries of the arrangement that plays beside the
//! project's sections; adding by a double click and by a drag, moving an entry by a drag,
//! its count and its cross; the row on top that chooses, makes and applies.

use crate::rig::*;
use eframe::egui::{Key, Rect, vec2};
use moody_ui::{ArrangementButton, ArrangementLayout};
use serde_json::json;

impl Rig {
    /// 120 bpm, a bar 2 s: sections "Intro", "Verse" and "Chorus", a bar each, and the
    /// arrangement "Live" of them as they lie, chosen; the Arrangement panel open.
    fn for_arranging(test: &str) -> Rig {
        let mut rig = Rig::simulated(test, vec![wav(&format!("{test}-one.wav")), wav(&format!("{test}-two.wav"))]);
        let session = rig.app.session_mut();
        for (n, name) in ["Intro", "Verse", "Chorus"].iter().enumerate() {
            session.run("section.add", json!({ "name": name, "at_bar": n + 1, "bars": 1 })).unwrap();
        }
        session.run("arrangement.new", json!({ "name": "Live" })).unwrap();
        rig.key(Key::Num4, CMD);
        assert!(rig.app.arrangement_shown());
        rig.frame(vec![], NONE);
        rig
    }

    fn arranger(&self) -> ArrangementLayout {
        self.app.arrangement_layout().expect("the Arrangement panel is not shown")
    }

    /// What the arrangement chosen plays: each entry's section and how many times.
    fn entries(&self) -> Vec<(String, u32)> {
        let session = self.app.session();
        let project = session.project();
        let chosen = project.props.arrangements.iter().find(|a| Some(a.id) == session.view().arrangement);
        let name = |id| project.props.sections.iter().find(|s| s.id == id).map_or(String::new(), |s| s.name.clone());
        chosen.map_or(Vec::new(), |a| a.entries.iter().map(|e| (name(e.section), e.times)).collect())
    }

    /// The row of the list of sections that shows the one called `name`.
    fn offered(&self, name: &str) -> Rect {
        let id = self.sections().iter().find(|s| s.name == name).unwrap().id;
        self.arranger().available(id).unwrap_or_else(|| panic!("{name} is not in sight"))
    }

    /// The texts of each row of the list of entries, from the top, each row's from the left.
    fn rows_said(&self) -> Vec<Vec<String>> {
        let said = |row: &moody_ui::EntryRow| self.said_in(row.rect);
        self.arranger().rows.iter().map(said).collect()
    }

    /// The texts drawn in `rect`, from the left.
    fn said_in(&self, rect: Rect) -> Vec<String> {
        let mut texts: Vec<(Rect, String)> = self.texts().into_iter().filter(|(r, _)| rect.intersects(*r)).collect();
        texts.sort_by(|a, b| a.0.left().total_cmp(&b.0.left()));
        texts.into_iter().map(|(_, text)| text).collect()
    }
}

fn once(names: &[&str]) -> Vec<(String, u32)> {
    names.iter().map(|n| (n.to_string(), 1)).collect()
}

#[test]
fn the_panel_lists_what_plays_beside_the_sections_and_says_how_long_it_is() {
    let rig = Rig::for_arranging("arranger-lists");
    let panel = rig.arranger();
    let tabs: Vec<String> = panel.tabs.iter().flat_map(|(_, r)| rig.texts_in(*r)).collect();
    assert_eq!(tabs, ["Timeline", "Live"]);
    let buttons: Vec<String> = panel.buttons.iter().flat_map(|(_, r)| rig.texts_in(*r)).collect();
    assert_eq!(buttons, ["New", "Duplicate", "Rename", "Delete", "Apply"]);
    assert_eq!(
        rig.rows_said(),
        [["1", "Intro", "0:02", "-", "×1", "+"], ["2", "Verse", "0:02", "-", "×1", "+"], ["3", "Chorus", "0:02", "-", "×1", "+"]]
            .map(|row| row.map(String::from).to_vec())
    );
    let offered: Vec<Vec<String>> = panel.available.iter().map(|(_, r)| rig.said_in(*r)).collect();
    assert_eq!(offered, [["Intro", "0:02"], ["Verse", "0:02"], ["Chorus", "0:02"]].map(|row| row.map(String::from).to_vec()));
    assert!(rig.shows("Plays · 3 sections · 0:06"));
    assert!(rig.shows("Sections"));
}

#[test]
fn a_section_is_added_by_a_double_click_or_dragged_to_a_place_and_an_entry_is_dragged_to_another() {
    let mut rig = Rig::for_arranging("arranger-drags");
    rig.double_click(rig.offered("Chorus").center());
    assert_eq!(rig.entries(), once(&["Intro", "Verse", "Chorus", "Chorus"]), "after the last");
    assert_eq!(rig.undo_title().as_deref(), Some("Add section to arrangement"));

    // Dragged onto the upper half of the second row, it goes before it.
    let second = rig.arranger().rows[1].rect;
    rig.drag(rig.offered("Chorus").center(), second.center() - vec2(0.0, 7.0), NONE);
    assert_eq!(rig.entries(), once(&["Intro", "Chorus", "Verse", "Chorus", "Chorus"]));
    // While it is dragged a line shows the place.
    rig.press(rig.offered("Intro").center(), NONE);
    rig.move_to(second.center(), NONE);
    rig.move_to(second.center() + vec2(0.0, 8.0), NONE);
    assert_eq!(rig.arranger().drop.map(|(place, _)| place), Some(2));
    // Let go away from the list, nothing is added; nor after Escape.
    let away = rig.arranger().sections.center_bottom() - vec2(0.0, 10.0);
    rig.move_to(away, NONE);
    assert_eq!(rig.arranger().drop, None);
    rig.release(away, NONE);
    rig.press(rig.offered("Intro").center(), NONE);
    rig.move_to(second.center(), NONE);
    rig.key(Key::Escape, NONE);
    rig.release(second.center(), NONE);
    assert_eq!(rig.entries().len(), 5);

    // An entry dragged up: the last to the top. And down: the first to after the third.
    let rows = rig.arranger().rows;
    rig.drag(rows[4].rect.left_center() + vec2(60.0, 0.0), rows[0].rect.left_center() + vec2(60.0, -8.0), NONE);
    assert_eq!(rig.entries(), once(&["Chorus", "Intro", "Chorus", "Verse", "Chorus"]));
    assert_eq!(rig.undo_title().as_deref(), Some("Move entry in arrangement"));
    rig.drag(rows[0].rect.left_center() + vec2(60.0, 0.0), rows[2].rect.left_center() + vec2(60.0, 8.0), NONE);
    assert_eq!(rig.entries(), once(&["Intro", "Chorus", "Chorus", "Verse", "Chorus"]));
    // Dropped on itself it stays, and that is no undo step.
    rig.drag(rows[1].rect.left_center() + vec2(60.0, 0.0), rows[1].rect.left_center() + vec2(90.0, 6.0), NONE);
    assert_eq!(rig.entries(), once(&["Intro", "Chorus", "Chorus", "Verse", "Chorus"]));

    // A click on an entry puts the playhead on its section.
    rig.click(rows[3].rect.left_center() + vec2(60.0, 0.0), NONE);
    assert_eq!(rig.cursor(), 2.0, "the Verse begins at 2 s");
}

#[test]
fn an_entrys_count_is_set_by_its_buttons_and_its_cross_takes_it_out() {
    let mut rig = Rig::for_arranging("arranger-count");
    let row = rig.arranger().rows[2].clone();
    rig.click(row.more.center(), NONE);
    rig.click(row.more.center(), NONE);
    assert_eq!(rig.entries()[2], ("Chorus".into(), 3));
    assert_eq!(rig.undo_title().as_deref(), Some("Set how many times an entry plays"));
    assert!(rig.texts_in(row.rect).contains(&"×3".to_string()));
    assert!(rig.shows("Plays · 5 sections · 0:10"));
    // Its block in the Sections lane says so too, under the window while it is open.
    rig.key(Key::Num4, CMD);
    assert!(rig.texts_in(rig.section_rect("Chorus")).contains(&"3×3".to_string()));
    rig.key(Key::Num4, CMD);
    rig.click(row.less.center(), NONE);
    assert_eq!(rig.entries()[2].1, 2);
    // At one, fewer does nothing.
    let first = rig.arranger().rows[0].clone();
    let undo = rig.undo_title();
    rig.click(first.less.center(), NONE);
    assert_eq!((rig.entries()[0].1, rig.undo_title()), (1, undo));

    rig.click(first.remove.center(), NONE);
    assert_eq!(rig.entries(), [("Verse".to_string(), 1), ("Chorus".to_string(), 2)]);
    assert_eq!(rig.undo_title().as_deref(), Some("Take entry out of arrangement"));
}

#[test]
fn the_row_on_top_shows_one_its_play_mark_chooses_what_plays_and_it_makes_and_applies_one() {
    let mut rig = Rig::for_arranging("arranger-top");
    let chosen = |rig: &Rig| rig.app.session().view().arrangement;
    let live = chosen(&rig);
    // A tab shows; what plays stays.
    rig.click(rig.arranger().tab(None).unwrap().center(), NONE);
    assert_eq!(chosen(&rig), live);
    assert!(rig.arranger().rows.is_empty());
    assert!(rig.shows("The timeline is shown. Choose an arrangement above to change it; its ▶ makes it what plays"));
    // Its ▶ makes it what plays.
    rig.click(rig.arranger().play(None).unwrap().center(), NONE);
    assert_eq!(chosen(&rig), None);
    rig.click(rig.arranger().play(live).unwrap().center(), NONE);
    assert_eq!(chosen(&rig), live);
    rig.click(rig.arranger().tab(live).unwrap().center(), NONE);
    assert_eq!(rig.arranger().rows.len(), 3);

    rig.click(rig.arranger().button(ArrangementButton::New).unwrap().center(), NONE);
    let names =
        |rig: &Rig| -> Vec<String> { rig.app.session().project().props.arrangements.iter().map(|a| a.name.clone()).collect() };
    assert_eq!(names(&rig), ["Live", "Arrangement 1"]);
    assert_eq!(rig.arranger().tabs.len(), 3);
    // Rename asks for the name in the palette.
    rig.click(rig.arranger().button(ArrangementButton::Rename).unwrap().center(), NONE);
    rig.text("Radio edit");
    rig.key(Key::Enter, NONE);
    assert_eq!(names(&rig), ["Live", "Radio edit"]);
    rig.click(rig.arranger().button(ArrangementButton::Delete).unwrap().center(), NONE);
    assert_eq!((names(&rig), chosen(&rig)), (vec!["Live".to_string()], None));

    // Chorus first, applied: the song is in that order, and the timeline plays as it lies.
    rig.click(rig.arranger().tab(live).unwrap().center(), NONE);
    let rows = rig.arranger().rows;
    rig.drag(rows[2].rect.left_center() + vec2(60.0, 0.0), rows[0].rect.left_center() + vec2(60.0, -8.0), NONE);
    rig.click(rig.arranger().button(ArrangementButton::Apply).unwrap().center(), NONE);
    let order: Vec<String> = rig.sections().iter().map(|s| s.name.clone()).collect();
    assert_eq!(order, ["Chorus", "Intro", "Verse"]);
    assert_eq!(rig.undo_title().as_deref(), Some("Apply arrangement to the timeline"));
    assert_eq!(chosen(&rig), None);
    // ⌘4 again closes it.
    rig.key(Key::Num4, CMD);
    assert!(!rig.app.arrangement_shown());
}

#[test]
fn the_entry_that_plays_is_followed_while_an_entry_repeats() {
    let mut rig = Rig::for_arranging("arranger-plays");
    let row = rig.arranger().rows[0].clone();
    rig.click(row.more.center(), NONE);
    rig.playhead_to(0.0);
    rig.key(Key::Space, NONE);
    // The Intro twice, 2 s each: at 3 s it is in its second time round, at 1 s of it.
    rig.wait(1.0);
    rig.wait(2.0);
    assert!((rig.cursor() - 1.0).abs() < 0.1, "{}", rig.cursor());
    assert!(rig.texts().iter().any(|(_, t)| t.ends_with("Live · 2 of 4")), "the second of four sections played");
    rig.wait(2.0);
    assert!((rig.cursor() - 3.0).abs() < 0.1, "on into the Verse: {}", rig.cursor());
    rig.key(Key::Space, NONE);
}

#[test]
fn an_arrangement_shown_is_changed_while_another_plays_on_unchanged() {
    let mut rig = Rig::for_arranging("arranger-shown");
    let live = rig.app.session().view().arrangement;
    rig.app.session_mut().run("arrangement.new", json!({ "name": "Short" })).unwrap();
    rig.frame(vec![], NONE);
    let list = |rig: &Rig, name: &str| -> Vec<u32> {
        let project = rig.app.session().project();
        project.props.arrangements.iter().find(|a| a.name == name).map(|a| a.entries.iter().map(|e| e.times).collect()).unwrap()
    };
    let (live_before, short_before) = (list(&rig, "Live"), list(&rig, "Short"));
    rig.click(rig.arranger().play(live).unwrap().center(), NONE);
    let short = rig.app.session().project().props.arrangements.iter().find(|a| a.name == "Short").map(|a| a.id);
    rig.click(rig.arranger().tab(short).unwrap().center(), NONE);
    rig.key(eframe::egui::Key::Space, NONE);
    // A section double-clicked goes into Short, shown; Live plays on, as it was.
    let section = rig.arranger().available[0].1.center();
    rig.click(section, NONE);
    rig.click(section, NONE);
    assert_eq!(list(&rig, "Short").len(), short_before.len() + 1);
    assert_eq!(list(&rig, "Live"), live_before);
    assert_eq!(rig.app.session().view().arrangement, live);
    assert!(rig.app.playing());
    assert!(rig.texts_in(rig.arranger().zone).iter().any(|t| t.starts_with("Not playing · 4 sections")));
}

#[test]
fn a_click_on_an_entry_while_playing_queues_it_outlined_from_the_next_bar_line() {
    let mut rig = Rig::for_arranging("arranger-queue");
    rig.playhead_to(0.0);
    rig.key(Key::Space, NONE);
    rig.wait(0.5);
    let chorus = rig.arranger().rows[2].rect;
    rig.click(chorus.left_center() + vec2(60.0, 0.0), NONE);
    assert_eq!(rig.app.entry_waiting_now(), Some(2), "the Chorus waits");
    // Intro is a bar: at its end (2 s) the Chorus (4 to 6 s) plays, and nothing waits.
    rig.wait(1.0);
    rig.wait(1.0);
    assert!((rig.cursor() - 4.5).abs() < 0.15, "the Chorus: {}", rig.cursor());
    assert_eq!(rig.app.entry_waiting_now(), None);
}
