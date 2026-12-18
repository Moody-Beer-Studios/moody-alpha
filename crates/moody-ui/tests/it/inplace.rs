//! Rendering items in place from the window (D-12): in the background with the test
//! plug-in's own render instance, its progress in the track's `F` button; then a new take
//! plays, with the reverb's tail, sounding as before; one undo step back. A
//! cancel or an edit meanwhile leaves the project as it was and no file behind.

use eframe::egui::Key;
use moody_model::TrackId;
use serde_json::json;
use std::path::PathBuf;

use crate::rig::*;

/// The test gain plug-in at `gain`, then Moody's reverb, on the first track.
fn with_chain(rig: &mut Rig, gain: f64) {
    rig.click(rig.header(0, 0.5), NONE);
    rig.key(Key::K, CMD);
    rig.text("test gain");
    rig.key(Key::Enter, NONE);
    rig.wait(0.05);
    rig.loaded();
    let fx = rig.tracks()[0].props.fx[0].id;
    rig.app.plugins_mut().set_param(fx, 0, gain);
    rig.on_track(0, "fx.add", json!({ "kind": "reverb" }));
    rig.wait(0.05);
}

/// Selects the first item of the first track, by a click on it.
fn select_item(rig: &mut Rig) {
    rig.click(rig.at(1.0, 0, 0.5), NONE);
    assert_eq!(rig.app.session().view().selection.items.len(), 1);
}

/// Frames until the renders in place are done, in window time and real time.
fn until_rendered(rig: &mut Rig) {
    let deadline = std::time::Instant::now() + HUNG;
    while rig.app.rendering_in_place() {
        assert!(std::time::Instant::now() < deadline, "never rendered: {}", rig.app.message());
        std::thread::sleep(std::time::Duration::from_millis(5));
        rig.wait(0.02);
    }
    rig.wait(0.02);
}

fn listen(rig: &mut Rig) -> Vec<f32> {
    rig.playhead_to(0.0);
    rig.key(Key::Space, NONE);
    let heard = rig.listen(1.0);
    rig.key(Key::Space, NONE);
    heard
}

/// The files in the project's `audio/` folder, hidden ones too.
fn audio_files(rig: &Rig) -> Vec<PathBuf> {
    let dir = rig.app.store().map(|s| s.audio_dir());
    let Some(Ok(read)) = dir.map(std::fs::read_dir) else { return Vec::new() };
    read.map(|e| e.unwrap().path()).collect()
}

fn track(rig: &Rig) -> TrackId {
    rig.tracks()[0].id
}

#[test]
fn render_in_place_makes_an_item_with_the_tail_that_plays_in_place_of_the_original_and_undo_takes_it_back() {
    let mut rig = Rig::with_plugins("inplace-take", true, None);
    with_chain(&mut rig, 0.5);
    let before = listen(&mut rig);
    let original = rig.items(0);
    select_item(&mut rig);
    rig.app.run_menu("item.render_in_place");
    assert!(rig.app.in_place_progress(track(&rig)).is_some(), "{}", rig.app.message());
    until_rendered(&mut rig);
    assert_eq!(rig.undo_title(), Some(format!("Render “{}” in place", rig.tracks()[0].props.name)));
    let t = rig.tracks()[0].clone();
    assert_eq!(t.lanes.len(), 2, "the original's lane and the render's");
    assert_eq!(t.lanes[0].items, [moody_model::Item { mute: true, ..original[0].clone() }], "the original is kept, muted");
    let rendered = &t.lanes[1].items[0];
    assert!(rendered.rendered);
    assert!(rendered.len > original[0].len + 0.3, "the reverb's tail is in it: {} s", rendered.len);
    let heard: Vec<_> = t.played(None).into_iter().map(|p| p.item.id).collect();
    assert_eq!(heard, vec![rendered.id], "the render is what plays");
    assert!(rig.app.session().view().selection.items.contains(&rendered.id), "the new item is selected");
    // The file is the project's, in `audio/`, named after the track.
    let files = audio_files(&rig);
    assert_eq!(files.len(), 1, "{files:?}");
    let name = files[0].file_name().unwrap().to_string_lossy().into_owned();
    assert!(name.starts_with(&format!("{} rendered", t.props.name)), "{name}");
    let source = rig.app.session().project().source(rendered.source().unwrap()).unwrap();
    assert!(source.path.starts_with("audio/"), "{}", source.path);

    let after = listen(&mut rig);
    let diff = before.iter().zip(&after).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
    let peak = before.iter().fold(0f32, |m, x| m.max(x.abs()));
    assert!(peak > 0.1 && diff < 1e-4, "it sounds as it did: differs by {diff} (peak {peak})");

    rig.key(Key::Z, CMD);
    assert_eq!(rig.tracks()[0].lanes.len(), 1);
    assert_eq!(rig.items(0), original, "undo brings the original back");
}

#[test]
fn render_in_place_is_in_the_item_menu_and_the_items_context_menu() {
    let mut rig = Rig::with_plugins("inplace-menus", true, None);
    rig.right_click(rig.at(1.0, 0, 0.5), NONE);
    assert!(rig.menu_ids().contains(&"item.render_in_place"), "{:?}", rig.menu_ids());
    rig.key(Key::Escape, NONE);
    let item = rig.app.menus().into_iter().find(|m| m.title == "Item").unwrap();
    let ids: Vec<&str> = item
        .lines()
        .into_iter()
        .filter_map(|line| match line {
            moody_ui::MenuItem::Action { id, .. } => Some(*id),
            _ => None,
        })
        .collect();
    assert!(ids.contains(&"item.render_in_place") && ids.contains(&"inplace.cancel"), "{ids:?}");
}

#[test]
fn a_render_in_place_cancelled_from_the_button_before_the_name_leaves_nothing_behind() {
    let mut rig = Rig::with_plugins("inplace-cancel", true, None);
    with_chain(&mut rig, 1.0);
    let original = rig.items(0);
    select_item(&mut rig);
    // The render's instance waits to be made, so the render is still under way.
    rig.app.plugins().pause_loads(true);
    rig.app.run_menu("item.render_in_place");
    // The render fills the snowflake's place before the name, and a press there stops it.
    rig.select_no_tracks();
    let button = rig.head(0).freeze.expect("a render in place shows before the name");
    rig.click(button.center(), NONE);
    rig.wait(0.05);
    assert!(!rig.app.rendering_in_place());
    assert!(rig.app.message().contains("cancelled"), "{}", rig.app.message());
    rig.app.plugins().pause_loads(false);
    rig.wait(0.1);
    assert_eq!(rig.tracks()[0].lanes.len(), 1);
    assert_eq!(rig.items(0), original);
    assert_eq!(rig.tracks()[0].props.freeze, None, "the button did not freeze it");
    assert!(audio_files(&rig).is_empty(), "no file is left: {:?}", audio_files(&rig));
}

#[test]
fn an_item_changed_while_it_renders_in_place_gets_nothing_and_the_status_line_says_so() {
    let mut rig = Rig::with_plugins("inplace-changed", true, None);
    with_chain(&mut rig, 1.0);
    select_item(&mut rig);
    rig.app.plugins().pause_loads(true);
    rig.app.run_menu("item.render_in_place");
    assert!(rig.app.rendering_in_place());
    rig.app.session_mut().run("item.set_gain", json!({ "db": -6.0 })).unwrap();
    let changed = rig.items(0);
    rig.app.plugins().pause_loads(false);
    until_rendered(&mut rig);
    assert!(rig.app.message().contains("changed while it was being rendered in place"), "{}", rig.app.message());
    assert_eq!(rig.tracks()[0].lanes.len(), 1);
    assert_eq!(rig.items(0), changed);
    assert!(audio_files(&rig).is_empty(), "the file went: {:?}", audio_files(&rig));
}
