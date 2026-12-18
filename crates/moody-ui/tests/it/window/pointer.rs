//! One press, one part of the window: what lies over the window has the pointer whole, and
//! the part a press went to keeps it until it is let go (`pointer.rs`).

use crate::rig::*;
use eframe::egui::{self, Modifiers, vec2};

const NONE: Modifiers = Modifiers::NONE;

#[test]
fn a_press_with_the_input_menu_open_closes_it_and_presses_no_button_under_it() {
    let mut rig = Rig::with_tracks("pointer-input-menu", &["Kick"]);
    // The input is on the header of an armed track, as a selected one is.
    rig.click(rig.head(0).name.center(), NONE);
    rig.click(rig.head(0).input.unwrap().center(), NONE);
    assert!(!rig.app.input_menu().is_empty());
    let snap = rig.app.layout().bar.snap.center();
    rig.click(snap, NONE);
    assert!(rig.app.input_menu().is_empty(), "the press was the menu's");
    assert_ne!(rig.app.setting("snap").as_deref(), Some("off"), "and not the button's as well");
    rig.click(snap, NONE);
    assert_eq!(rig.app.setting("snap").as_deref(), Some("off"));
}

#[test]
fn a_press_under_the_palette_closes_it_and_reaches_nothing_else() {
    let mut rig = Rig::open("pointer-palette", vec![wav("pointer-palette")]);
    rig.loaded();
    rig.key(egui::Key::K, Modifiers::COMMAND);
    assert!(rig.shows("Search actions"));
    let (item, snap) = (rig.at(0.5, 0, 0.5), rig.app.layout().bar.snap.center());
    rig.click(snap, NONE);
    assert!(!rig.shows("Search actions"));
    assert_ne!(rig.app.setting("snap").as_deref(), Some("off"));
    assert_eq!(rig.selected(), 0);
    rig.click(item, NONE);
    assert_eq!(rig.selected(), 1);
}

#[test]
fn a_drag_out_of_the_lanes_is_let_go_by_the_lanes_and_presses_nothing_it_ends_over() {
    let mut rig = Rig::simulated("pointer-held", vec![wav("pointer-held")]);
    rig.loaded();
    let from = rig.at(0.5, 0, 0.5);
    // What plays, in the status line: a press on it opens the settings window.
    let output = rig.app.layout().status_output.expect("the status line names the output").center();
    let start = rig.items(0)[0].start;
    rig.press(from, NONE);
    rig.move_to(from + vec2(40.0, 0.0), NONE);
    rig.move_to(output, NONE);
    rig.release(output, NONE);
    assert!(rig.items(0)[0].start != start, "the lanes let go of their own drag");
    assert!(!rig.shows("Settings"), "the status line had no press to answer");
    rig.click(output, NONE);
    assert!(rig.shows("Settings"));
}
