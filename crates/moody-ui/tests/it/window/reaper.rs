//! Bringing a REAPER user's keys over.

use super::*;
use serde_json::json;

/// What REAPER 7.86's script writes with its factory keys.
fn factory() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/reaper/factory-7.86.txt")
}

#[test]
fn reaper_s_keys_come_over_and_what_does_not_is_reported() {
    let test = "reaper-keys";
    let mut rig = Rig::open_with_files(test, vec![wav("reaper-keys-one.wav")], None, None);
    rig.app.run_menu_with("keymap.from_reaper", json!({ "path": factory().to_string_lossy() }));
    let message = rig.app.message().to_string();
    let report = std::fs::read_to_string(Rig::keymap_path(test).with_file_name("from-reaper.txt")).unwrap();
    // How many depends on the system: a Mac's Control is a key of its own only on a Mac.
    assert!(message.starts_with("From REAPER: ") && message.ends_with("(see from-reaper.txt)"), "{message}");
    assert_eq!(rig.app.keymap_problems(), [""; 0]);
    // REAPER's keys where Moody's differ: R repeats, ⌘R records, M adds a marker.
    let key = |id: &str| rig.app.shortcut(id);
    let cmd = if cfg!(target_os = "macos") { "⌘R" } else { "Ctrl+R" };
    assert_eq!(key("transport.toggle_record").as_deref(), Some(cmd));
    assert_eq!(key("transport.toggle_loop").as_deref(), Some("R"));
    assert_eq!(key("marker.add").as_deref(), Some("M"));
    // What is the same already is not written again, and what is left says why.
    assert!(
        report.contains("Ctrl+T: Track: Insert new track → track.add")
            || report.contains("⌘T: Track: Insert new track → track.add"),
        "{report}"
    );
    assert!(report.contains("Y: Take: Activate take under mouse — Moody has no action like it yet"), "{report}");
    let file = std::fs::read_to_string(Rig::keymap_path(test)).unwrap();
    assert!(!file.contains("\"edit.undo\""), "{file}");

    // R now repeats, where it was Moody's record key: with no range, round the whole song.
    rig.key(Key::R, NONE);
    assert!(rig.app.looping() && !rig.app.recording());
    rig.key(Key::R, NONE);

    // The number keys go to the markers, counted from the start.
    for at in [3.0, 1.0] {
        rig.app.session_mut().view_mut().cursor = at;
        rig.app.session_mut().run("marker.add", json!({})).unwrap();
    }
    rig.key(Key::Num2, NONE);
    assert_eq!(rig.cursor(), 3.0);
    rig.key(Key::Num1, NONE);
    assert_eq!(rig.cursor(), 1.0);
    // ` makes every track small and back; ⌘J, which needs a bar, comes over and asks for it.
    let tall = rig.row_rect(0).height();
    rig.key(Key::Backtick, NONE);
    rig.frame(vec![], NONE);
    assert_eq!(rig.row_rect(0).height(), 24.0);
    rig.key(Key::Backtick, NONE);
    rig.frame(vec![], NONE);
    assert_eq!(rig.row_rect(0).height(), tall);
    assert!(!report.contains("is required"), "{report}");
}

/// A rig whose drags take REAPER's modifiers.
fn reaper_hands(test: &str) -> Rig {
    let mut rig = Rig::new(test);
    // The palette asks for a setting's value, filled in, and Enter sets it.
    rig.app.run_menu_with("setting.modifiers", json!({ "value": "reaper" }));
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.setting("modifiers").as_deref(), Some("reaper"), "{}", rig.app.message());
    rig
}

#[test]
fn with_reaper_s_modifiers_cmd_copies_an_item_shift_leaves_it_unsnapped_and_alt_slips_it() {
    let mut rig = reaper_hands("reaper-mods-item");
    let original = rig.items(0)[0].clone();
    // ⌘-drag: a copy, snapped five seconds on, as Moody's ⌥-drag.
    let (from, to) = (rig.at(2.0, 0, 0.6), rig.at(2.0, 0, 0.6) + vec2(300.0, 0.0));
    rig.drag(from, to, CMD);
    let items = rig.items(0);
    assert_eq!(items.len(), 2, "a copy");
    assert!(items.contains(&original), "the original stays where it was");
    assert_eq!(rig.undo_title(), Some("Duplicate items".into()));
    rig.key(Key::Z, CMD);

    // ⇧-drag: moved, not snapped. A plain one the same distance lands on the grid.
    rig.wait(1.0);
    let (from, to) = (rig.at(2.0, 0, 0.6), rig.at(2.0, 0, 0.6) + vec2(37.0, 0.0));
    rig.drag(from, to, SHIFT);
    let unsnapped = rig.items(0)[0].start;
    rig.key(Key::Z, CMD);
    rig.wait(1.0);
    rig.drag(from, to, NONE);
    let snapped = rig.items(0)[0].start;
    rig.key(Key::Z, CMD);
    assert!(unsnapped != snapped && unsnapped > 0.0, "⇧ {unsnapped}, plain {snapped}");
    assert_eq!(rig.selected_items(), [original.id].into(), "⇧ at the press did not toggle the item out");

    // ⌥-drag: the contents slip, once there is audio beyond the item's end to slip in.
    let session = rig.app.session_mut();
    session.view_mut().selection.items = [original.id].into();
    session.run("item.trim_by", json!({ "end": -1.0 })).unwrap();
    rig.wait(1.0);
    let before = rig.items(0)[0].clone();
    rig.drag(from, from - vec2(60.0, 0.0), ALT);
    let after = rig.items(0)[0].clone();
    assert_eq!((after.start, after.len), (before.start, before.len));
    assert!(after.offset() != before.offset(), "the content slipped");
    assert_eq!(rig.undo_title(), Some("Slip item contents".into()));
    assert!(rig.app.context_menu().is_none(), "REAPER's ⌥ is no ⌃-click");
}

#[test]
fn with_reaper_s_modifiers_alt_on_an_edge_stretches_the_item() {
    let mut rig = reaper_hands("reaper-mods-edge");
    let (from, to) = (rig.at(4.0, 0, 0.5) - vec2(2.0, 0.0), rig.at(5.0, 0, 0.5) - vec2(2.0, 0.0));
    rig.drag(from, to, ALT);
    let item = rig.items(0)[0].clone();
    assert!((item.len - 5.0).abs() < 1e-6, "{}", item.len);
    assert!((moody_core::warp::stretch_of(&item) - 1.25).abs() < 1e-6);
    assert_eq!(rig.undo_title(), Some("Stretch item to".into()));
    rig.key(Key::Z, CMD);
}

#[test]
fn with_reaper_s_modifiers_command_option_still_adds_moves_and_removes_warp_markers() {
    let mut rig = reaper_hands("reaper-hands-warp");
    let stretch = Modifiers { alt: true, ..CMD };
    let markers = |rig: &Rig| moody_core::warp::markers(&rig.items(0)[0]);
    rig.click(rig.at(2.0, 0, 0.5), stretch);
    assert_eq!(markers(&rig).len(), 1, "{}", rig.app.message());
    assert_eq!(rig.items(0).len(), 1, "not copied or slipped");
    let t = markers(&rig)[0].0;
    rig.wait(1.0);
    rig.drag(rig.at(t, 0, 0.5), rig.at(t + 0.5, 0, 0.5), stretch);
    assert!((markers(&rig)[0].0 - (t + 0.5)).abs() < 0.02, "{:?}", markers(&rig));
    rig.wait(1.0);
    rig.drag(rig.at(3.0, 0, 0.5), rig.at(3.2, 0, 0.5), stretch);
    assert_eq!(markers(&rig).len(), 2, "a drag in the body adds one");
    assert_eq!(rig.items(0)[0].start, 0.0, "and the item stayed");
    rig.wait(1.0);
    rig.click(rig.at(t + 0.5, 0, 0.5), stretch);
    assert_eq!(markers(&rig).len(), 1);
}

#[test]
fn moody_s_own_modifiers_stay_as_they_were_without_the_setting() {
    let mut rig = Rig::new("reaper-mods-off");
    let original = rig.items(0)[0].clone();
    let (from, to) = (rig.at(2.0, 0, 0.6), rig.at(2.0, 0, 0.6) + vec2(300.0, 0.0));
    rig.drag(from, to, CMD);
    assert_eq!(rig.items(0).len(), 1, "⌘ moves, not snapped: no copy");
    assert!(rig.items(0)[0].start != original.start);
    rig.key(Key::Z, CMD);
    // ⌃ on an edge is Moody's own way to stretch from it.
    rig.wait(1.0);
    let (from, to) = (rig.at(4.0, 0, 0.5) - vec2(2.0, 0.0), rig.at(5.0, 0, 0.5) - vec2(2.0, 0.0));
    rig.drag(from, to, CTRL);
    assert_eq!(rig.undo_title(), Some("Stretch item to".into()));
    assert!(rig.app.context_menu().is_none());
}

#[test]
fn settings_keys_starts_with_reaper_s_script_its_keys_and_its_modifiers() {
    let test = "reaper-settings";
    let mut rig = Rig::new(test);
    rig.key(Key::Comma, CMD);
    rig.settings_show("Keys");
    for id in ["keys.reaper_script", "keys.from_reaper", "modifiers"] {
        rig.settings_row(id);
    }
    let choices = rig.settings_row("modifiers").choices;
    let reaper = choices.iter().find(|(_, said)| *said == "reaper").expect("reaper is offered").0;
    rig.click(reaper.center(), NONE);
    assert_eq!(rig.app.setting("modifiers").as_deref(), Some("reaper"));
    rig.app.run_menu_with("keymap.from_reaper", json!({ "path": factory().to_string_lossy() }));
    rig.wait(0.1);
    let row = rig.settings_row("keys.from_reaper");
    let said = rig.texts_in(row.rect).join(" ");
    assert!(said.contains(" bound · ") && said.contains(" left"), "{said}");
}

#[test]
fn reaper_s_shift_keys_transpose_an_item_by_semitones_and_cents_and_its_label_says_so() {
    let test = "reaper-pitch";
    let mut rig = Rig::open_with_files(test, vec![wav("reaper-pitch-one.wav")], None, None);
    rig.app.run_menu_with("keymap.from_reaper", json!({ "path": factory().to_string_lossy() }));
    let item = rig.items(0)[0].clone();
    rig.app.session_mut().view_mut().selection.items = [item.id].into();
    // ⇧0 up a semitone, twice; ⇧9 down one; ⇧8 up a cent, ⇧7 down two.
    for (key, times) in [(Key::Num0, 2), (Key::Num9, 1), (Key::Num8, 1), (Key::Num7, 2)] {
        for _ in 0..times {
            rig.key(key, SHIFT);
        }
    }
    let now = rig.items(0)[0].clone();
    assert_eq!(now.transpose, 0.99);
    assert_eq!((now.start, now.len), (item.start, item.len), "its length is kept");
    rig.frame(vec![], NONE);
    let label = rig.texts_in(rig.item_rect(0, 0));
    assert!(label.iter().any(|t| t.contains("+0.99 st")), "{label:?}");
    rig.look_at("label", rig.item_rect(0, 0));
}
