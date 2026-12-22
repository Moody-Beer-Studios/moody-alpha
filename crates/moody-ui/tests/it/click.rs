//! The click's bars (M-5), a view of the Editor: the bars of the click region it shows, a
//! drag in a bar setting its clicks in one undo step, a bar's own split, a double click
//! giving it back to the region, and the region's sound and split. How it is opened: the
//! click's menu, a double click on a region. Nothing plays and no device is opened.

use crate::rig::*;
use eframe::egui::{Pos2, pos2};
use moody_model::ClickSound;
use moody_ui::ClickLayout;

impl Rig {
    /// A window with one track and a click track above it, the Editor open on the click
    /// region's bars.
    fn for_click(test: &str) -> Rig {
        let mut rig = Rig::open(test, vec![wav(&format!("{test}.wav"))]);
        rig.app.run_menu("click.toggle");
        rig.app.run_menu("click.panel");
        rig.frame(vec![], NONE);
        assert!(rig.app.click_shown());
        rig
    }

    fn click_panel(&self) -> ClickLayout {
        self.app.click_layout().expect("the click's bars are not shown")
    }

    /// The pattern of the click region.
    fn pattern(&self) -> moody_model::ClickPattern {
        self.items(0)[0].click_pattern().unwrap().clone()
    }

    /// Where the mark of `pitch` is for click `n` of `bar`.
    fn click_pitch(&self, bar: u32, n: usize, pitch: i8) -> Pos2 {
        let c = self.click_panel().bar(bar).expect("the bar is not shown").pitch_cells[n];
        pos2(c.center().x, c.center().y - (c.height() * 0.5 - 4.0) * pitch as f32 / 12.0)
    }

    /// A point in click `n` of `bar` (from 0), `up` of the way up its column.
    fn click_cell(&self, bar: u32, n: usize, up: f32) -> Pos2 {
        let c = self.click_panel().bar(bar).expect("the bar is not shown").cells[n];
        pos2(c.center().x, c.bottom() - c.height() * up)
    }
}

#[test]
fn the_click_panel_shows_the_bars_of_the_click_region_and_a_drag_sets_a_bar_in_one_undo_step() {
    let mut rig = Rig::for_click("click-panel");
    let panel = rig.click_panel();
    let texts = rig.texts_in(panel.strip);
    assert_eq!(&texts[..4], ["1", "4/4", "2", "3"], "{texts:?}");
    assert_eq!(panel.bar(0).unwrap().levels, [1.0, 0.6, 0.6, 0.6]);

    // A drag low across the second bar silences what it passes; the first click stays.
    let steps = rig.app.session().undo_title().map(str::to_string);
    rig.press(rig.click_cell(1, 1, 0.05), NONE);
    rig.move_to(rig.click_cell(1, 2, 0.05), NONE);
    rig.move_to(rig.click_cell(1, 3, 0.9), NONE);
    rig.release(rig.click_cell(1, 3, 0.9), NONE);
    assert_eq!(rig.click_panel().bar(1).unwrap().levels, [1.0, 0.0, 0.0, 1.0], "the last one up high: an accent");
    assert_eq!(rig.undo_title().as_deref(), Some("Set the click of a bar"));
    rig.app.session_mut().undo();
    assert_eq!(rig.app.session().undo_title().map(str::to_string), steps, "the drag was one step");
    rig.app.session_mut().redo();

    // ⌘ sets any level, not only the four steps.
    rig.drag(rig.click_cell(0, 2, 0.42), rig.click_cell(0, 2, 0.42), CMD);
    assert_eq!(rig.click_panel().bar(0).unwrap().levels[2], 0.4);

    // Its own split: eighths in the third bar.
    let two = rig.click_panel().bar(2).unwrap().splits[1].1.center();
    rig.click(two, NONE);
    assert_eq!(rig.click_panel().bar(2).unwrap().levels.len(), 8);
    assert_eq!(rig.pattern().bars.iter().map(|b| b.bar).collect::<Vec<_>>(), [0, 1, 2]);

    // A double click on its number gives a bar back to the region; a click moves the
    // playhead there.
    let head = rig.click_panel().bar(1).unwrap().head.center();
    rig.click(head, NONE);
    assert_eq!(rig.cursor(), 2.0);
    rig.click(head, NONE);
    assert_eq!(rig.pattern().bars.iter().map(|b| b.bar).collect::<Vec<_>>(), [0, 2]);
    assert_eq!(rig.click_panel().bar(1).unwrap().levels, [1.0, 0.6, 0.6, 0.6]);

    // The region's own sound and split, bars of their own kept.
    let rim = rig.click_panel().sounds.iter().find(|(s, _)| *s == ClickSound::Rim).unwrap().1.center();
    rig.click(rim, NONE);
    let three = rig.click_panel().splits[2].1.center();
    rig.click(three, NONE);
    let pattern = rig.pattern();
    assert_eq!((pattern.sound, pattern.subdivision, pattern.bars.len()), (ClickSound::Rim, 3, 2));
    assert_eq!(rig.click_panel().bar(3).unwrap().levels.len(), 12);
    // An own bar is outlined and its number in the accent; the panel says what it does.
    assert!(rig.texts_in(rig.click_panel().zone).iter().any(|t| t.starts_with("Above pitch, below level")));
}

#[test]
fn without_a_click_the_clicks_menu_line_says_how_to_get_one() {
    let mut rig = Rig::new("click-none");
    rig.app.run_menu("click.panel");
    rig.frame(vec![], NONE);
    assert!(!rig.app.editor_shown());
    assert!(rig.shows("there is no click yet: C adds a click track"));
}

#[test]
fn a_double_click_on_a_click_region_opens_its_bars_in_the_editor_until_another_item_is_selected() {
    let mut rig = Rig::open("click-double", vec![wav("click-double.wav")]);
    rig.app.run_menu("click.toggle");
    rig.frame(vec![], NONE);
    assert!(!rig.app.editor_shown());
    // The click track is the first row.
    rig.double_click(rig.at(1.0, 0, 0.5));
    rig.frame(vec![], NONE);
    assert!(rig.app.click_shown(), "the Editor shows the region's bars");
    let bars = rig.click_panel();
    assert_eq!(bars.bars[0].levels, [1.0, 0.6, 0.6, 0.6]);
    let line = rig.texts_in(bars.zone);
    assert!(line.iter().any(|t| t.starts_with("Click · bars 1–")), "{line:?}");
    rig.look_at("bars", bars.zone);

    // The cross at the line's end hides the Editor, as on a MIDI item.
    rig.click(bars.close.center(), NONE);
    assert!(!rig.app.editor_shown());
    rig.app.run_menu("view.toggle_editor");
    rig.frame(vec![], NONE);
    assert!(rig.app.click_shown(), "shown again on what is selected");

    // An audio item selected is what the Editor shows then.
    let audio = rig.items(1)[0].id;
    rig.app.session_mut().view_mut().selection.items = [audio].into();
    rig.frame(vec![], NONE);
    assert_eq!(rig.app.editor_audio(), Some(audio));
    assert!(!rig.app.click_shown());
}

#[test]
fn a_drag_over_the_levels_pitches_the_clicks_it_passes_and_sounds_them_in_one_undo_step() {
    let mut rig = Rig::for_click("click-pitch");
    let steps = rig.app.session().undo_title().map(str::to_string);
    rig.press(rig.click_pitch(1, 0, 12), NONE);
    rig.move_to(rig.click_pitch(1, 1, 4), NONE);
    rig.move_to(rig.click_pitch(1, 2, -5), NONE);
    assert!(rig.shows("−5 st"), "the pitch beside the pointer");
    rig.look_at("drag", rig.click_panel().zone);
    rig.release(rig.click_pitch(1, 2, -5), NONE);
    assert!(!rig.shows("−5 st"));
    assert_eq!(rig.click_panel().bar(1).unwrap().pitches, [Some(12), Some(4), Some(-5), None]);
    assert_eq!(rig.click_panel().bar(1).unwrap().levels, [1.0, 0.6, 0.6, 0.6]);
    assert_eq!(rig.app.clicks_sounded(), [12, 4, -5]);
    rig.app.session_mut().undo();
    assert_eq!(rig.app.session().undo_title().map(str::to_string), steps, "the drag was one step");
    rig.app.session_mut().redo();
    rig.frame(vec![], NONE);

    // A level set after keeps the pitch; a double click takes the pitch away.
    rig.click(rig.click_cell(1, 1, 0.95), NONE);
    assert_eq!(rig.click_panel().bar(1).unwrap().levels[1], 1.0);
    assert_eq!(rig.click_panel().bar(1).unwrap().pitches[1], Some(4));
    rig.double_click(rig.click_pitch(1, 1, 4));
    assert_eq!(rig.click_panel().bar(1).unwrap().pitches, [Some(12), None, Some(-5), None]);

    // Escape takes a drag back, and a silent click has no pitch.
    rig.press(rig.click_pitch(0, 1, 7), NONE);
    rig.key(eframe::egui::Key::Escape, NONE);
    rig.release(rig.click_pitch(0, 1, 7), NONE);
    assert_eq!(rig.click_panel().bar(0).unwrap().pitches, [None; 4]);
    rig.click(rig.click_cell(0, 3, 0.02), NONE);
    rig.click(rig.click_pitch(0, 3, 7), NONE);
    assert_eq!(rig.click_panel().bar(0).unwrap().pitches, [None; 4]);
    assert!(rig.shows("a silent click has no pitch: give it a level first"));
}

#[test]
fn a_right_click_on_a_bar_makes_every_bar_like_it() {
    let mut rig = Rig::for_click("click-spread");
    rig.click(rig.click_pitch(1, 2, 5), NONE);
    rig.right_click(rig.click_cell(1, 0, 0.5), NONE);
    rig.frame(vec![], NONE);
    rig.look_at("menu", rig.click_panel().zone);
    let line = rig.texts().iter().find(|(_, t)| t == "Every bar like this one").expect("the bar's menu").0.center();
    rig.click(line, NONE);
    assert!(rig.pattern().bars.is_empty());
    for bar in [0, 1, 3] {
        assert_eq!(rig.click_panel().bar(bar).unwrap().pitches, [None, None, Some(5), None]);
    }
    rig.look_at("spread", rig.click_panel().zone);
}
