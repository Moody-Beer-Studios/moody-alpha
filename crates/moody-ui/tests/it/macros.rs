//! Macros (A-4): read from `macros.toml`, found in the palette, bound to keys, run as one
//! undo step or not at all.

use crate::rig::*;
use eframe::egui::Key;

const FADES: &str = "\
[macro.short_fades]
title = \"Short fades on the selected items\"
steps = [
  { action = \"item.set_fade_in\", args = { seconds = 0.25 } },
  { action = \"item.set_fade_out\", args = { seconds = 0.5 } },
]
";

fn fades(rig: &Rig) -> (f64, f64) {
    let item = &rig.items(0)[0];
    (item.fade_in.len, item.fade_out.len)
}

#[test]
fn a_macro_in_the_file_is_found_in_the_palette_and_runs_as_one_undo_step() {
    let test = "macro-palette";
    let mut rig = Rig::new(test);
    rig.write_config(test, "macros.toml", FADES);
    assert_eq!(rig.app.macro_problems(), [""; 0]);
    rig.stand_at(2.0);
    let before = fades(&rig);
    rig.key(Key::K, CMD);
    rig.text("short fades");
    assert_eq!(rig.app.palette().unwrap().first(), Some(&"macro.short_fades"));
    // Shown under its title, marked by its id.
    let row = rig.app.palette_rows()[0];
    assert_eq!(rig.texts_in(row), ["Short fades on the selected items", "macro.short_fades"]);
    rig.key(Key::Enter, NONE);
    assert!(rig.app.palette().is_none());
    assert_eq!(fades(&rig), (0.25, 0.5));
    assert_eq!(rig.undo_title().as_deref(), Some("Short fades on the selected items"));
    rig.key(Key::Z, CMD);
    assert_eq!(fades(&rig), before, "one undo takes back both steps");

    // The menu bar has it, after the line that opens the file.
    let menus = rig.app.menus();
    let menu = menus.iter().find(|m| m.title == "Macros").expect("a Macros menu");
    let ids: Vec<&str> = menu
        .lines()
        .into_iter()
        .filter_map(|item| match item {
            moody_ui::MenuItem::Action { id, .. } => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!(ids, ["macros.open_file", "macro.short_fades"]);
}

#[test]
fn a_key_bound_to_a_macro_runs_it() {
    let test = "macro-key";
    let mut rig = Rig::new(test);
    // The keymap is read again with the macros, so the order the files come in does not matter.
    rig.write_config(test, "keymap.toml", "[[bind]]\nkey = \"x\"\naction = \"macro.short_fades\"\n");
    assert_eq!(rig.app.keymap_problems(), ["bind 1 (x): there is no action \"macro.short_fades\""]);
    rig.write_config(test, "macros.toml", FADES);
    assert_eq!(rig.app.keymap_problems(), [""; 0]);
    assert_eq!(rig.app.shortcut("macro.short_fades").as_deref(), Some("X"));
    rig.stand_at(2.0);
    rig.key(Key::X, NONE);
    assert_eq!(fades(&rig), (0.25, 0.5));
    assert_eq!(rig.undo_title().as_deref(), Some("Short fades on the selected items"));
}

#[test]
fn a_macro_that_fails_changes_nothing_and_says_which_step() {
    let test = "macro-fails";
    let mut rig = Rig::new(test);
    let text = "[macro.tidy]\nsteps = [\n  { action = \"item.set_gain\", args = { db = -6 } },\n  { action = \"track.add\" },\n  \
                { action = \"select.none\" },\n  { action = \"item.delete\" },\n]\n";
    rig.write_config(test, "macros.toml", text);
    rig.stand_at(2.0);
    let (project, undo) = (rig.app.session().project().clone(), rig.undo_title());
    rig.palette("tidy", &[]);
    assert_eq!(rig.app.session().project(), &project);
    assert_eq!(rig.undo_title(), undo);
    assert_eq!(rig.app.message(), "Tidy: step 4 (Delete items): item.delete has nothing to work on");
    assert_eq!(rig.selected(), 1, "the selection is as it was");
}

#[test]
fn a_broken_macros_file_keeps_what_it_can_and_says_where() {
    let test = "macro-broken";
    let mut rig = Rig::new(test);
    let text = "\
[macro.good]
steps = [{ action = \"track.add\" }]

[macro.unknown]
steps = [
  { action = \"track.add\" },
  { action = \"item.reverse\" },
]

[macro.window]
steps = [{ action = \"view.toggle_mixer\" }]

[macro.a]
steps = [{ action = \"macro.b\" }]

[macro.b]
steps = [{ action = \"macro.a\" }]

[macro.typo]
setps = []

[bind]
key = 1
";
    rig.write_config(test, "macros.toml", text);
    assert_eq!(
        rig.app.macro_problems(),
        [
            "line 4: macro.unknown: step 2: there is no action \"item.reverse\"",
            "line 11: macro.window: step 1: \"view.toggle_mixer\" is a command of the window, not an edit of the project; a macro \
         holds edits only, so that it is one undo step",
            "line 13: macro.a: step 1.1: macros call each other in a circle: macro.a → macro.b → macro.a",
            "line 16: macro.b: step 1.1: macros call each other in a circle: macro.b → macro.a → macro.b",
            "line 20: macro.typo: \"setps\" is not part of a macro (title, steps)",
            "line 22: \"bind\" is not understood: macros are written as [macro.<name>]",
        ]
    );
    rig.key(Key::K, CMD);
    rig.text("macro");
    let listed = rig.app.palette().unwrap();
    assert!(listed.contains(&"macro.good") && !listed.iter().any(|id| ["macro.unknown", "macro.a", "macro.window"].contains(id)));
    rig.key(Key::Escape, NONE);
    // Said where the other files' problems are: the status line.
    let said = "macros.toml: line 4: macro.unknown: step 2: there is no action \"item.reverse\" (and 5 more)";
    assert!(rig.shows(said), "{:?}", rig.texts());

    // A file that is not TOML is reported by its line and leaves no macros.
    rig.write_config(test, "macros.toml", "[macro.good]\nsteps = [{ action = \"track.add\" }\n");
    assert_eq!(rig.app.macro_problems().len(), 1);
    assert!(rig.app.macro_problems()[0].starts_with("line 2: "), "{:?}", rig.app.macro_problems());
    rig.key(Key::K, CMD);
    rig.text("good");
    assert!(!rig.app.palette().unwrap().contains(&"macro.good"));
}
