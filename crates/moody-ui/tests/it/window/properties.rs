//! The Properties window (the design page's `info`): what the selected item is made of.

use super::*;

#[test]
fn cmd_i_shows_what_the_selected_item_is_made_of_follows_the_selection_and_closes_again() {
    let mut rig = Rig::with_tracks("properties", &["bass", "keys"]);
    rig.click(rig.at(1.0, 0, 0.5), NONE);
    assert!(rig.app.properties_rect().is_none());
    rig.key(Key::I, CMD);
    let said = |rig: &Rig| rig.texts_in(rig.app.properties_rect().expect("the window is not shown"));
    let item = rig.items(0)[0].clone();
    let has = |rig: &Rig, text: &str| said(rig).iter().any(|t| t == text);
    assert!(has(&rig, "properties-bass") && has(&rig, "properties-bass.wav"), "{:?}", said(&rig));
    assert!(has(&rig, "1.1 · 0:00.000"), "its start, in bars and in time: {:?}", said(&rig));
    assert!(said(&rig).iter().any(|t| t.ends_with(&format!("· 0:{:06.3}", item.len))), "its length: {:?}", said(&rig));
    rig.look_at("one", rig.app.properties_rect().unwrap().expand(8.0));

    // It follows the selection, and says how many when there are several.
    rig.click(rig.at(1.0, 1, 0.5), NONE);
    assert!(has(&rig, "properties-keys.wav") && !has(&rig, "properties-bass.wav"), "{:?}", said(&rig));
    rig.click(rig.at(1.0, 0, 0.5), SHIFT);
    assert!(has(&rig, "2 items") && has(&rig, "2 files"), "{:?}", said(&rig));
    rig.key(Key::Escape, NONE);
    rig.click(rig.empty_lanes(), NONE);
    assert!(has(&rig, "No item is selected.") && !has(&rig, "Item"), "{:?}", said(&rig));
    assert_eq!(rig.undo_title(), Some("Import audio".into()), "looking is no edit");

    rig.key(Key::I, CMD);
    assert!(rig.app.properties_rect().is_none());
}

#[test]
fn properties_in_an_items_menu_shows_the_window_on_that_item_and_leaves_it_open() {
    let mut rig = Rig::with_tracks("properties-menu", &["bass", "keys"]);
    rig.right_click(rig.at(1.0, 1, 0.5), NONE);
    rig.choose("Properties…");
    rig.frame(vec![], NONE);
    let said = rig.texts_in(rig.app.properties_rect().expect("the window is not shown"));
    assert!(said.contains(&"properties-menu-keys.wav".to_string()), "{said:?}");
    rig.right_click(rig.at(1.0, 0, 0.5), NONE);
    rig.choose("Properties…");
    rig.frame(vec![], NONE);
    let said = rig.texts_in(rig.app.properties_rect().expect("the menu's line does not close it"));
    assert!(said.contains(&"properties-menu-bass.wav".to_string()), "{said:?}");
}

#[test]
fn the_file_block_says_what_the_file_is_and_used_by_selects_the_items_that_play_it() {
    let mut rig = Rig::with_tracks("properties-file", &["bass", "keys"]);
    // Two items of one file, and one of another.
    rig.click(rig.at(1.0, 0, 0.5), NONE);
    rig.app.session_mut().run("item.split_at", serde_json::json!({ "seconds": 2.0 })).unwrap();
    rig.playhead_to(3.0);
    rig.click(rig.at(2.5, 0, 0.5), NONE);
    let second = rig.selected_items();
    rig.key(Key::I, CMD);
    rig.frame(vec![], NONE);
    let said = |rig: &Rig| rig.texts_in(rig.app.properties_rect().expect("the window is not shown"));
    let has = |rig: &Rig, text: &str| said(rig).iter().any(|t| t == text);
    assert!(has(&rig, "FILE") && has(&rig, "properties-file-bass.wav"), "{:?}", said(&rig));
    assert!(has(&rig, "WAV · 48 kHz · mono") || has(&rig, "WAV · 48 kHz · stereo"), "its format: {:?}", said(&rig));
    assert!(said(&rig).iter().any(|t| t.ends_with(" kB") || t.ends_with(" MB")), "its size: {:?}", said(&rig));
    assert!(has(&rig, "2 items"), "what plays it: {:?}", said(&rig));
    rig.look_at("file", rig.app.properties_rect().unwrap().expand(8.0));

    // A press on the window is the window's: the item under it stays selected.
    let rect = rig.app.properties_rect().unwrap();
    rig.click(rect.left_top() + vec2(150.0, 6.0), NONE);
    assert_eq!(rig.selected_items(), second);
    assert!(rig.app.properties_rect().is_some());

    rig.click(rig.app.properties_link().expect("the line is not drawn").center(), NONE);
    let both: std::collections::BTreeSet<_> = rig.items(0).iter().map(|i| i.id).collect();
    assert_eq!(rig.selected_items(), both, "the two items of the bass's file, not the keys'");
    assert!(rig.cursor().abs() < 1e-9, "the playhead is on the first: {}", rig.cursor());
    assert!(has(&rig, "2 items") && has(&rig, "1 file"), "the window follows: {:?}", said(&rig));
    assert_eq!(rig.undo_title(), Some("Split items at time".into()), "selecting is no edit");

    // By name, for the selected item's file, as the palette and the File menu run it.
    rig.click(rig.at(1.0, 1, 0.5), NONE);
    rig.palette("Select the items that play a file", &["properties-file-bass.wav"]);
    assert_eq!(rig.selected_items(), both);
}

#[test]
fn the_folders_button_shows_the_file_in_the_finder_and_the_palette_does_too_by_name() {
    let mut rig = Rig::with_tracks("properties-reveal", &["bass", "keys"]);
    rig.click(rig.at(1.0, 0, 0.5), NONE);
    rig.key(Key::I, CMD);
    rig.frame(vec![], NONE);
    let button = rig.app.properties_reveal().expect("the folder has its button");
    rig.look_at("folder", rig.app.properties_rect().unwrap().expand(8.0));
    rig.click(button.center(), NONE);
    let file = |rig: &Rig| rig.app.revealed().last().and_then(|f| f.file_name()).map(|n| n.to_string_lossy().to_string());
    assert_eq!(file(&rig).as_deref(), Some("properties-reveal-bass.wav"));
    assert!(rig.app.properties_rect().is_some(), "the window stays");
    // The keys' file, by name.
    rig.palette("Show a file in the Finder", &["properties-reveal-keys.wav"]);
    assert_eq!(file(&rig).as_deref(), Some("properties-reveal-keys.wav"));
    assert_eq!(rig.app.revealed().len(), 2);
}
