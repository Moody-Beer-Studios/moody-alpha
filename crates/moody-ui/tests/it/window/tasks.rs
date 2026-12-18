//! Render, Media files and the Arrangement: tasks, each in a window of its own, never in
//! the lower zone (the design page's `lower`).

use crate::rig::*;
use eframe::egui::{Key, pos2};

#[test]
fn render_media_files_and_the_arrangement_open_in_windows_of_their_own_and_leave_the_lower_zone_as_it_was() {
    let mut rig = Rig::with_tracks("task-windows", &["bass", "keys"]);
    rig.app.session_mut().run("section.add", serde_json::json!({ "name": "Verse", "at_bar": 1, "bars": 2 })).unwrap();
    rig.own_windows();
    rig.open_mixer();
    let zone = rig.app.lower_zone().expect("the mixer is in the zone");

    // ⌘3: Render is a window, and the mixer stays where it was.
    rig.key(Key::Num3, CMD);
    assert_eq!(rig.windows(), ["Render"]);
    assert!(rig.app.render_shown() && rig.app.mixer_shown());
    assert_eq!(rig.app.lower_zone(), Some(zone));
    rig.enter("Render");
    let panel = rig.app.render_layout().expect("drawn in its window");
    assert_eq!(panel.zone.size(), rig.window_size(), "it fills its window");
    assert!(!panel.grip.is_positive(), "a window has no edge to drag");
    assert!(rig.texts_in(panel.matrix).iter().any(|t| t == "Verse"));
    rig.look("render");
    rig.leave();

    // ⌘4: the Arrangement, a tall window with its lists one over the other.
    rig.key(Key::Num4, CMD);
    assert_eq!(rig.windows(), ["Render", "Arrangement"]);
    rig.enter("Arrangement");
    let arranger = rig.app.arrangement_layout().expect("drawn in its window");
    assert!(arranger.sections.top() > arranger.entries.bottom(), "the sections are under what plays");
    assert!(rig.texts_in(arranger.sections).iter().any(|t| t == "Verse"));
    let foot: Vec<String> = arranger.buttons.iter().flat_map(|(_, r)| rig.texts_in(*r)).collect();
    assert_eq!(foot, ["New", "Duplicate", "Rename", "Delete", "Apply"]);
    assert!(arranger.buttons.iter().all(|(_, r)| r.top() > arranger.sections.bottom()), "the buttons are at the foot");
    rig.look("arrangement");
    // A button pressed there acts: New makes an arrangement, named in the palette.
    rig.click(arranger.buttons[0].1.center(), NONE);
    rig.leave();
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.session().project().props.arrangements.len(), 1);

    // Media files, from the File menu's action.
    rig.app.run_menu("media.panel");
    rig.frame(vec![], NONE);
    assert_eq!(rig.windows(), ["Render", "Arrangement", "Media files"]);
    rig.enter("Media files");
    let media = rig.app.media_layout().expect("drawn in its window");
    assert!(!media.grip.is_positive());
    rig.look("media");

    // The window's own close button closes it, and its key opens it again.
    rig.close_second_window("Render");
    assert!(!rig.app.render_shown());
    assert_eq!(rig.windows(), ["Arrangement", "Media files"]);
    rig.key(Key::Num3, CMD);
    assert!(rig.windows().contains(&"Render".to_string()));
    assert_eq!(rig.app.lower_zone(), Some(zone), "the zone never changed");
}

#[test]
fn where_the_system_gives_no_second_window_a_task_is_drawn_inside_the_main_one_and_its_cross_closes_it() {
    let mut rig = Rig::with_tracks("task-inside", &["bass"]);
    rig.key(Key::Num3, CMD);
    assert!(rig.app.render_shown() && rig.app.lower_zone().is_none());
    let window = rig.task_window("Render");
    let title = window.with_max_y(window.top() + 24.0);
    assert_eq!(rig.texts_in(title), ["Render"]);
    // What it covers is its own: a press on the window does not reach the lanes.
    let before = rig.app.session().view().cursor;
    rig.click(pos2(title.center().x - 100.0, title.center().y), NONE);
    assert_eq!(rig.app.session().view().cursor, before);
    rig.look("render-inside");
    // A second one opens a step down and to the right, over the first.
    rig.key(Key::Num4, CMD);
    let arranger = rig.task_window("Arrangement");
    assert!(arranger.top() > window.top());
    // The cross at the end of the title line closes it, as its key does.
    let cross = pos2(window.right() - 13.0, window.top() + 12.0);
    rig.key(Key::Num4, CMD);
    rig.click(cross, NONE);
    assert!(!rig.app.render_shown());
    assert!(rig.app.task_windows().is_empty());
}
