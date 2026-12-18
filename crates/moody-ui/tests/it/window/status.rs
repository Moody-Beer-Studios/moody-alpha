//! The status line's clicks (the design page's `status`): the message's history, the undo
//! history, the plug-ins loading and what each track costs.

use crate::rig::*;
use eframe::egui::Key;
use serde_json::json;

fn titles(rig: &Rig) -> Vec<String> {
    let lines = rig.app.context_menu().expect("a menu is open");
    let title = |line: &moody_ui::MenuItem| match line {
        moody_ui::MenuItem::Action { title, .. } => Some(title.clone()),
        _ => None,
    };
    lines.iter().filter_map(title).collect()
}

#[test]
fn a_click_on_the_message_lists_the_last_messages_newest_first() {
    let mut rig = Rig::with_tracks("status-messages", &["vocal"]);
    // Snap off says so, and on again.
    rig.key(Key::N, NONE);
    let first = rig.app.message().to_string();
    assert!(!first.is_empty());
    rig.key(Key::N, NONE);
    let second = rig.app.message().to_string();
    assert!(!second.is_empty() && second != first, "{first} / {second}");
    let line = rig.app.layout().status;
    let at = eframe::egui::pos2(line.left() + 200.0, line.center().y);
    rig.click(at, NONE);
    assert_eq!(titles(&rig), [second.clone(), first]);
    assert!(rig.menu_ids().iter().all(|id| id.is_empty()), "lines that only say");
    // Choosing one runs nothing and closes the menu.
    rig.choose(&second);
    assert!(rig.app.context_menu().is_none());
}

#[test]
fn a_click_on_the_last_undo_step_lists_the_history_and_a_line_takes_back_to_it() {
    let mut rig = Rig::with_tracks("status-undo", &["vocal"]);
    let before = rig.app.session().undo_titles().len();
    rig.on_track(0, "track.rename", json!({ "name": "lead" }));
    rig.on_track(0, "track.toggle_mute", json!({}));
    rig.on_track(0, "track.set_colour", json!({ "colour": "#ff0000" }));
    let steps: Vec<String> = rig.app.session().undo_titles().iter().map(|t| format!("Undo {t}")).collect();
    assert_eq!(steps.len(), before + 3);
    let piece = rig.app.layout().status_piece("undo").expect("the last undo step is on the line");
    rig.click(piece.center(), NONE);
    let mut lines = steps.clone();
    lines.push("Show the whole history".into());
    assert_eq!(titles(&rig), lines, "the next first, then the History window");
    // The second line takes back two steps: the colour and the mute; the name stays.
    rig.choose(&steps[1]);
    assert_eq!(rig.app.session().undo_titles().len(), before + 1);
    assert_eq!(rig.tracks()[0].props.name, "lead");
    assert!(!rig.tracks()[0].props.mute);
    // Redo brings them back one by one.
    rig.key(Key::Z, CMD | SHIFT);
    assert!(rig.tracks()[0].props.mute);
    // The last line shows every step, in the History window.
    rig.click(piece.center(), NONE);
    rig.choose("Show the whole history");
    assert!(rig.app.history_shown());
}

/// The lines of the open menu that say something, each with what it says on the right.
fn said(rig: &Rig) -> Vec<(String, Option<String>)> {
    let lines = rig.app.context_menu().expect("a menu is open");
    let line = |line: &moody_ui::MenuItem| match line {
        moody_ui::MenuItem::Action { title, shortcut, .. } => Some((title.clone(), shortcut.clone())),
        _ => None,
    };
    lines.iter().filter_map(line).collect()
}

#[test]
fn a_click_on_the_load_lists_what_each_track_costs_the_costliest_first() {
    let test = "status-costs";
    let mut rig = Rig::simulated(test, ["vocal", "bass", "keys"].map(|n| wav(&format!("{test}-{n}.wav"))).to_vec());
    for _ in 0..3 {
        rig.on_track(1, "fx.add", json!({ "kind": "shimmer" }));
    }
    rig.wait(0.1);
    let load = rig.app.layout().status_piece("load").expect("the load is on the line, while a device plays");
    rig.click(load.center(), NONE);
    let lines = said(&rig);
    assert_eq!(lines[0].0, "Nothing has played yet");
    assert_eq!(lines.last().unwrap(), &("Audio settings…".to_string(), None));
    rig.key(Key::Escape, NONE);

    rig.key(Key::Space, NONE);
    rig.wait(0.3);
    rig.wait(0.3);
    rig.click(load.center(), NONE);
    let lines = said(&rig);
    let names: Vec<&str> = lines.iter().map(|(t, _)| t.trim_start_matches("status-costs-")).collect();
    assert_eq!(names[0], "bass", "the track with three shimmers costs the most: {lines:?}");
    // The two plain tracks cost about alike: either may come first.
    let mut plain = names[1..3].to_vec();
    plain.sort();
    assert_eq!(plain, ["keys", "vocal"]);
    assert_eq!(names[3..], ["Master", "Audio settings…"]);
    let share = |s: &Option<String>| {
        s.as_deref().is_some_and(|s| s.ends_with('%') && s.trim_start_matches('<').trim_end_matches('%').parse::<f32>().is_ok())
    };
    assert!(lines[..4].iter().all(|(_, s)| share(s)), "a share of real time on every line: {lines:?}");
    // Its last line goes on to the settings window, as the load did before.
    rig.choose("Audio settings…");
    assert_eq!(rig.app.settings_layout().expect("the settings window opens").place.name(), "Audio");
}
