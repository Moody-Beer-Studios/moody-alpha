//! Layouts (the design page's `model`): a layout is a name for what is open and where,
//! chosen from the status line's chip.

use crate::rig::*;
use eframe::egui::Key;

impl Rig {
    /// The words of the status line's layout chip.
    fn chip(&self) -> Vec<String> {
        let chip = self.app.layout().status_piece("layout").expect("the status line has the layout chip");
        self.texts_in(chip)
    }

    /// Chooses the layout `name` from the chip's menu.
    fn choose_layout(&mut self, name: &str) {
        let chip = self.app.layout().status_piece("layout").unwrap();
        self.click(chip.center(), NONE);
        self.choose(name);
    }
}

#[test]
fn a_layout_puts_the_panels_where_it_says_says_changed_once_they_move_and_update_keeps_what_is_open() {
    let mut rig = Rig::with_tracks("layouts", &["bass", "keys"]);
    assert_eq!(rig.chip(), ["Layout"], "none chosen yet");

    // Edit: the Editor below and the Inspector at the left.
    rig.choose_layout("Edit");
    assert!(rig.app.editor_shown() && !rig.app.mixer_shown());
    assert!(rig.app.inspector_layout().is_some(), "the inspector is at the left");
    assert_eq!(rig.chip(), ["Edit"]);
    assert_eq!(rig.app.message(), "Layout: Edit");

    // Opening the mixer changes the window, not the layout.
    rig.open_mixer();
    assert_eq!(rig.chip(), ["Edit", "· changed"]);
    rig.look_at("chip", rig.app.layout().status_piece("layout").unwrap().expand(40.0));

    // Update keeps it; another layout and back again brings the mixer back.
    rig.click(rig.app.layout().status_piece("layout").unwrap().center(), NONE);
    assert_eq!(rig.menu_ids()[..3], ["view.layout", "view.layout", "view.layout"]);
    rig.look_at("menu", rig.app.context_menu_rect().unwrap().expand(12.0));
    rig.choose("Update “Edit”");
    assert_eq!(rig.chip(), ["Edit"]);
    assert_eq!(rig.app.message(), "Updated the layout “Edit”");
    let file = std::fs::read_to_string(rig.app.layouts_path()).expect("the layouts are written");
    assert!(file.contains("name = \"Edit\"\nleft = \"inspector\"\nbelow = \"mixer\""), "{file}");

    rig.choose_layout("Mix");
    assert!(rig.app.mixer_shown() && rig.app.inspector_layout().is_none());
    rig.choose_layout("Edit");
    assert!(rig.app.mixer_shown() && rig.app.inspector_layout().is_some());
    assert_eq!(rig.chip(), ["Edit"]);
}

#[test]
fn save_layout_as_keeps_a_mixer_in_a_window_of_its_own_and_choosing_it_again_brings_the_window_back() {
    let mut rig = Rig::with_tracks("layouts-screens", &["bass"]);
    rig.own_windows();
    rig.choose_layout("Edit");
    rig.palette("Panel in a window of its own", &["mixer"]);
    assert_eq!(rig.windows(), ["Mixer"]);
    assert!(rig.app.editor_shown(), "the Editor stays below");
    rig.palette("Save layout as", &["Two screens"]);
    assert_eq!(rig.chip(), ["Two screens"]);

    rig.choose_layout("Record");
    assert!(rig.windows().is_empty(), "Record has the mixer below: {:?}", rig.windows());
    assert!(rig.app.mixer_shown() && !rig.app.editor_shown());
    rig.choose_layout("Two screens");
    assert_eq!(rig.windows(), ["Mixer"]);
    assert!(rig.app.editor_shown() && rig.app.lower_zone().is_some());

    // Deleted, it is gone from the menu and the window stays as it is.
    rig.click(rig.app.layout().status_piece("layout").unwrap().center(), NONE);
    rig.choose("Delete “Two screens”");
    assert_eq!(rig.chip(), ["Layout"]);
    assert_eq!(rig.windows(), ["Mixer"]);
    let file = std::fs::read_to_string(rig.app.layouts_path()).unwrap();
    assert!(!file.contains("Two screens") && file.contains("name = \"Mix\""), "{file}");
}

// The three sets of headers (Record, Mix, Compact) went on 2026-12-15: one header for every
// track. Nothing offers them any more, and a layouts file that still names one is read.
#[test]
fn the_header_sets_are_gone_and_files_that_still_name_one_load_without_a_problem() {
    let test = "header-sets";
    let mut rig = Rig::with_tracks(test, &["bass", "keys"]);
    rig.right_click(rig.head(1).name.center(), NONE);
    assert!(!rig.menu_ids().contains(&"view.header_preset"), "{:?}", rig.menu_ids());
    rig.key(Key::Escape, NONE);
    rig.key(Key::K, CMD);
    rig.text("headers show");
    let found = rig.app.palette().unwrap();
    assert!(!found.contains(&"view.header_preset") && !found.contains(&"setting.headers"), "{found:?}");
    rig.key(Key::Escape, NONE);

    // What a Moody from before wrote: a set of headers in the settings and in a layout.
    let old = "[[layout]]\nname = \"Stage\"\nheaders = \"compact\"\nleft = \"tracks\"\nbelow = \"mixer\"\nheight = 300\n";
    std::fs::write(Rig::home(test).join("layouts.toml"), old).unwrap();
    std::fs::write(Rig::home(test).join("settings.toml"), "headers = \"mix\"\nsnap_distance = 20\n").unwrap();
    drop(rig);
    let mut rig = Rig::restart(test, vec![]);
    assert_eq!(rig.app.settings_problems(), [""; 0]);
    assert_eq!(rig.app.layout_problems(), [""; 0]);
    assert_eq!(rig.app.setting("snap_distance").as_deref(), Some("20"));
    rig.choose_layout("Stage");
    assert!(rig.app.mixer_shown() && rig.app.track_list_layout().is_some());
    assert_eq!(rig.chip(), ["Stage"]);
    // Kept again, it no longer says so.
    rig.key(Key::E, NONE);
    rig.palette("Update the layout", &[]);
    let file = std::fs::read_to_string(rig.app.layouts_path()).unwrap();
    assert!(file.contains("name = \"Stage\"") && !file.contains("headers"), "{file}");
}

#[test]
fn putting_back_the_built_in_layouts_brings_back_a_deleted_one_and_keeps_ones_own() {
    let mut rig = Rig::with_tracks("layouts-restore", &["bass"]);
    rig.choose_layout("Mix");
    rig.click(rig.app.layout().status_piece("layout").unwrap().center(), NONE);
    rig.choose("Delete “Mix”");
    rig.choose_layout("Edit");
    rig.open_mixer();
    rig.palette("Update the layout", &[]);
    rig.palette("Save layout as", &["Mine"]);

    rig.click(rig.app.layout().status_piece("layout").unwrap().center(), NONE);
    rig.look_at("menu", rig.app.context_menu_rect().unwrap().expand(12.0));
    rig.choose("Put back Record, Edit and Mix");
    assert_eq!(rig.app.message(), "Put back the layouts Record, Edit and Mix");
    let file = std::fs::read_to_string(rig.app.layouts_path()).unwrap();
    assert!(file.contains("name = \"Mix\"") && file.contains("name = \"Mine\""), "{file}");

    rig.choose_layout("Edit");
    assert!(!rig.app.mixer_shown(), "Edit is as it came again");
    rig.choose_layout("Mix");
    assert!(rig.app.mixer_shown());
}
