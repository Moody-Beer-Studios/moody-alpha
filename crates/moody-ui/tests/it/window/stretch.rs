//! Stretching (D-10, design page `#tools`): with `⌘⌥` an edge dragged stretches the whole
//! item with its ratio written beside the pointer, a click adds a warp marker, a drag in
//! the body adds one and drags it, a drag on one moves it, a click on one removes it; a drag
//! on a marker's foot takes the audio under it along; each one undo step. The waveform is drawn through the
//! map.

use super::*;
use eframe::egui::Shape;
use moody_core::warp::{markers, stretch_of};

/// The stretch's keys: `⌘⌥`, which also takes it off the grid.
const STRETCH: Modifiers = Modifiers { alt: true, ..CMD };

fn stretch(test: &str) -> Rig {
    Rig::new(test)
}

/// The foot of a warp marker at `secs` on the first track, where a plain press takes it.
fn foot(rig: &Rig, secs: f64) -> egui::Pos2 {
    pos2(rig.at(secs, 0, 0.5).x, rig.row_rect(0).bottom() - 4.0)
}

/// How tall the waveform is drawn in the screen column at `secs` on track `row`.
fn column(rig: &Rig, row: usize, secs: f64) -> f32 {
    let (top, bottom) = (rig.at(secs, row, 0.0), rig.at(secs, row, 1.0));
    let x = top.x.round();
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for clipped in &rig.output.shapes {
        let Shape::Mesh(mesh) = &clipped.shape else { continue };
        for v in mesh.vertices.iter().filter(|v| (v.pos.x - x).abs() < 0.5 && v.pos.y > top.y && v.pos.y < bottom.y) {
            (lo, hi) = (lo.min(v.pos.y), hi.max(v.pos.y));
        }
    }
    hi - lo
}

#[test]
fn an_edge_dragged_with_command_option_stretches_the_whole_item_and_says_by_how_much() {
    let mut rig = stretch("stretch-edge");
    let before = column(&rig, 0, 2.0);
    let (from, to) = (rig.at(4.0, 0, 0.5) - vec2(2.0, 0.0), rig.at(5.0, 0, 0.5) - vec2(2.0, 0.0));
    rig.press(from, STRETCH);
    rig.move_to(from + (to - from) * 0.5, STRETCH);
    rig.move_to(to, STRETCH);
    // While it is dragged, the ratio beside the pointer.
    let near = egui::Rect::from_center_size(to, vec2(160.0, 80.0));
    assert!(rig.texts_in(near).iter().any(|t| t == "×1.25"), "{:?}", rig.texts_in(near));
    rig.release(to, STRETCH);
    let item = rig.items(0)[0].clone();
    assert!((item.len - 5.0).abs() < 1e-6, "{}", item.len);
    assert!((stretch_of(&item) - 1.25).abs() < 1e-6);
    assert_eq!(rig.undo_title().as_deref(), Some("Stretch item to"));
    // It says so after its name, and what was at 2 s is drawn at 2.5 s.
    assert!(rig.texts_in(rig.item_rect(0, 0)).iter().any(|t| t.ends_with("· ×1.25")), "{:?}", rig.texts_in(rig.item_rect(0, 0)));
    let after = column(&rig, 0, 2.5);
    assert!((after - before).abs() <= 1.0, "{before} at 2 s, {after} at 2.5 s once stretched");
    // The other track is as it was.
    assert_eq!(rig.items(1)[0].len, 4.0);
    rig.key(Key::Z, CMD);
    assert!(rig.items(0)[0].warp.is_empty() && rig.items(0)[0].len == 4.0);
}

#[test]
fn a_click_adds_a_marker_and_a_drag_on_it_takes_the_audio_along() {
    let mut rig = stretch("stretch-marker");
    rig.click(rig.at(2.0, 0, 0.5), STRETCH);
    assert_eq!(rig.undo_title().as_deref(), Some("Add warp marker"));
    let item = rig.items(0)[0].clone();
    let at = markers(&item);
    assert_eq!(at.len(), 1);
    assert!((at[0].0 - 2.0).abs() < 0.02, "{at:?}");
    let t = at[0].0;
    // Dragged half a second later: what played at the marker plays there; the ends stay.
    rig.wait(1.0);
    rig.drag(foot(&rig, t), foot(&rig, t + 0.5), CMD);
    assert_eq!(rig.undo_title().as_deref(), Some("Move warp marker"));
    let item = rig.items(0)[0].clone();
    assert!((item.source_at(t + 0.5).unwrap() - t).abs() < 0.02);
    assert!((item.source_at(0.0).unwrap()).abs() < 1e-9 && (item.source_at(4.0).unwrap() - 4.0).abs() < 1e-9);
    assert!(rig.texts_in(rig.item_rect(0, 0)).iter().any(|t| t.ends_with("· warped")));
    // ⌘⌥-click on it removes it, and the item plays as recorded again.
    let m = markers(&item)[0].0;
    rig.wait(1.0);
    rig.click(rig.at(m, 0, 0.5), STRETCH);
    assert_eq!(rig.undo_title().as_deref(), Some("Remove warp marker"));
    assert!(rig.items(0)[0].warp.is_empty());
}

#[test]
fn a_command_option_drag_on_a_marker_moves_it_where_a_click_on_it_removes_it() {
    let mut rig = stretch("stretch-marker-cmd-alt");
    rig.click(rig.at(2.0, 0, 0.5), STRETCH);
    let t = markers(&rig.items(0)[0])[0].0;
    // Taken hold of halfway up the item, not only by its foot: the press does not remove it.
    rig.wait(1.0);
    rig.drag(rig.at(t, 0, 0.5), rig.at(t + 0.5, 0, 0.5), STRETCH);
    let item = rig.items(0)[0].clone();
    let at = markers(&item);
    assert_eq!(at.len(), 1, "moved, not removed: {at:?}");
    assert!((at[0].0 - (t + 0.5)).abs() < 0.02, "{at:?}");
    assert!((item.source_at(t + 0.5).unwrap() - t).abs() < 0.02, "the audio under it went along");
    assert_eq!(rig.undo_title().as_deref(), Some("Move warp marker"));
    // Let go where it was pressed, it is removed.
    rig.wait(1.0);
    rig.click(rig.at(at[0].0, 0, 0.5), STRETCH);
    assert!(rig.items(0)[0].warp.is_empty());
    assert_eq!(rig.undo_title().as_deref(), Some("Remove warp marker"));
}

#[test]
fn the_pointer_shows_a_marker_can_be_moved_over_its_foot_and_with_command_option_down_it() {
    let mut rig = stretch("stretch-marker-cursor");
    rig.click(rig.at(2.0, 0, 0.5), STRETCH);
    let t = markers(&rig.items(0)[0])[0].0;
    rig.wait(1.0);
    rig.move_to(foot(&rig, t), NONE);
    assert_eq!(rig.pointer_shape(), egui::CursorIcon::ResizeHorizontal, "the foot, not the item's body");
    rig.move_to(rig.at(t, 0, 0.5), NONE);
    assert_eq!(rig.pointer_shape(), egui::CursorIcon::Grab, "above the foot the item moves");
    rig.move_to(rig.at(t, 0, 0.5), STRETCH);
    assert_eq!(rig.pointer_shape(), egui::CursorIcon::ResizeHorizontal, "⌘⌥ takes it anywhere down");
}

#[test]
fn a_drag_in_the_body_adds_a_marker_and_moves_it_as_one_step() {
    let mut rig = stretch("stretch-body");
    rig.drag(rig.at(3.0, 0, 0.5), rig.at(2.5, 0, 0.5), STRETCH);
    let item = rig.items(0)[0].clone();
    assert_eq!(markers(&item).len(), 1);
    assert!((item.source_at(2.5).unwrap() - 3.0).abs() < 0.02);
    assert_eq!(rig.undo_title().as_deref(), Some("Move warp marker"));
    rig.key(Key::Z, CMD);
    assert!(rig.items(0)[0].warp.is_empty());
}

#[test]
fn the_waveform_is_drawn_through_the_map() {
    let mut rig = stretch("stretch-wave");
    // The tone fades out: the column at 1 s is taller than at 3 s.
    let (early, late) = (column(&rig, 0, 1.0), column(&rig, 0, 3.0));
    assert!(early > late + 2.0, "{early} {late}");
    // What was at 3 s is dragged to 1.2 s: drawn there now, as tall as it was.
    rig.drag(rig.at(3.0, 0, 0.5), rig.at(1.2, 0, 0.5), STRETCH);
    let moved = column(&rig, 0, 1.2);
    assert!((moved - late).abs() <= 1.5, "{moved} where {late} was");
}

#[test]
fn stretch_and_clear_warp_are_in_the_item_menus() {
    let mut rig = stretch("stretch-menus");
    rig.click(rig.at(2.0, 0, 0.5), NONE);
    rig.right_click(rig.at(1.0, 0, 0.5), NONE);
    let ids = rig.menu_ids();
    assert!(ids.contains(&"item.set_stretch") && ids.contains(&"item.clear_warp"), "{ids:?}");
    rig.choose("Clear warp");
    assert!(rig.items(0)[0].warp.is_empty());
}

/// Hits played late or early of the sixteenths at 120 bpm (0.125 s apart).
const LOOSE: [f64; 7] = [0.27, 0.74, 1.28, 1.73, 2.26, 2.77, 3.24];

/// A 4 s, 48 kHz file of noise hits at `LOOSE`.
fn loose_drums(name: &str) -> std::path::PathBuf {
    let path = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let mut x = vec![0.0f32; 48_000 * 4];
    let mut seed = 0x2545_f491_u32;
    for at in LOOSE {
        let start = (at * 48_000.0) as usize;
        for (i, s) in x[start..].iter_mut().take(6_000).enumerate() {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            *s += 0.7 * ((seed as f32 / u32::MAX as f32) * 2.0 - 1.0) * (-(i as f32) / 700.0).exp();
        }
    }
    let stereo: Vec<f32> = x.iter().flat_map(|s| [*s, *s]).collect();
    moody_engine::save_wav(&path, 48_000, &stereo).unwrap();
    path
}

#[test]
fn quantize_from_the_palette_puts_the_hits_on_the_grid_where_they_are_drawn() {
    let mut rig = Rig::open("stretch-quantize", vec![loose_drums("stretch-quantize.wav")]);
    rig.analysed();
    rig.key(Key::T, ALT);
    rig.click(rig.at(0.5, 0, 0.6), NONE);
    rig.palette("Quantize transients", &["", "", "", ""]);
    assert_eq!(rig.undo_title().as_deref(), Some("Quantize transients"));
    let item = rig.items(0)[0].clone();
    let heard = rig.app.session().transients(&item).unwrap();
    let grid = [0.25, 0.75, 1.25, 1.75, 2.25, 2.75, 3.25];
    assert_eq!(heard.len(), grid.len(), "{heard:?}");
    for (h, g) in heard.iter().zip(grid) {
        assert!((h - g).abs() < 0.001, "{h} for {g}: {heard:?}");
    }
    // A warp marker on each hit, and the item says it is warped.
    assert_eq!(markers(&item).len(), grid.len());
    assert!(rig.texts_in(rig.item_rect(0, 0)).iter().any(|t| t.ends_with("· warped")));
}

#[test]
fn a_stretched_item_says_what_it_is_stretched_as_and_its_menu_has_the_others() {
    let mut rig = Rig::new("stretch-as");
    rig.click(rig.at(1.0, 0, 0.6), NONE);
    let name = |rig: &mut Rig| rig.texts_in(rig.item_rect(0, 0)).into_iter().find(|t| t.starts_with("stretch-as-one"));
    rig.palette("Stretch as a voice", &[]);
    assert_eq!(rig.items(0)[0].stretch_mode, moody_model::StretchMode::Voice);
    assert_eq!(name(&mut rig).as_deref(), Some("stretch-as-one"), "it is not stretched yet, and sounds as it did");
    rig.app.session_mut().run("item.set_stretch", serde_json::json!({ "ratio": 1.5 })).unwrap();
    rig.wait(0.1);
    assert_eq!(name(&mut rig).as_deref(), Some("stretch-as-one · ×1.50 · voice"));
    rig.right_click(rig.at(1.0, 0, 0.6), NONE);
    rig.move_to(rig.menu_row("Stretch"), NONE);
    rig.wait(0.2);
    let sub = rig.app.context_submenu_rect().unwrap();
    let texts = rig.texts_in(sub);
    assert!(texts.contains(&"Stretch as any sound".to_string()), "{texts:?}");
    rig.choose("Stretch as held chords");
    assert_eq!(name(&mut rig).as_deref(), Some("stretch-as-one · ×1.50 · chords"));
    assert_eq!(rig.undo_title().as_deref(), Some("Stretch as held chords"));
}

#[test]
fn a_varispeed_item_says_so_beside_its_ratio() {
    let mut rig = Rig::new("stretch-varispeed");
    rig.click(rig.at(1.0, 0, 0.6), NONE);
    rig.app.session_mut().run("item.set_stretch", serde_json::json!({ "ratio": 1.5 })).unwrap();
    rig.palette("Varispeed", &[]);
    assert!(rig.items(0)[0].varispeed);
    assert_eq!(rig.undo_title().as_deref(), Some("Varispeed"));
    let names = rig.texts_in(rig.item_rect(0, 0));
    assert!(names.contains(&"stretch-varispeed-one · ×1.50 · varispeed".to_string()), "{names:?}");
    rig.key(Key::Z, CMD);
    assert!(!rig.items(0)[0].varispeed);
    assert!(rig.texts_in(rig.item_rect(0, 0)).contains(&"stretch-varispeed-one · ×1.50".to_string()));
}
