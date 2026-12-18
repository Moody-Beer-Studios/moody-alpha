//! Reversing an item in the window (D-13): ⌥R and the menus, the item says it is reversed,
//! and its waveform is drawn back to front.

use super::*;
use eframe::egui::Shape;

/// How tall the waveform is drawn, on average over the screen columns of the first and
/// of the last quarter of the item of track `row`: the rig's file is a tone that fades
/// out, so forward the first is the taller.
fn wave_ends(rig: &Rig, row: usize) -> (f32, f32) {
    let item = &rig.items(row)[0];
    let (left, right) = (rig.at(item.start, row, 0.0), rig.at(item.end(), row, 1.0));
    let quarter = (right.x - left.x) / 4.0;
    // Per column, the highest and lowest point drawn in the row.
    let mut columns: std::collections::BTreeMap<i32, (f32, f32)> = Default::default();
    for clipped in &rig.output.shapes {
        let Shape::Mesh(mesh) = &clipped.shape else { continue };
        for v in mesh.vertices.iter().filter(|v| v.pos.y > left.y && v.pos.y < right.y && v.pos.x > left.x && v.pos.x < right.x) {
            let c = columns.entry(v.pos.x.round() as i32).or_insert((f32::MAX, f32::MIN));
            *c = (c.0.min(v.pos.y), c.1.max(v.pos.y));
        }
    }
    let mean = |from: f32, to: f32| {
        let spans: Vec<f32> = columns.range(from as i32..to as i32).map(|(_, (lo, hi))| hi - lo).collect();
        spans.iter().sum::<f32>() / spans.len().max(1) as f32
    };
    (mean(left.x, left.x + quarter), mean(right.x - quarter, right.x))
}

#[test]
fn alt_r_reverses_the_selected_item_which_says_so_and_draws_back_to_front() {
    let mut rig = Rig::new("reverse-key");
    let (first, last) = wave_ends(&rig, 0);
    assert!(first > last * 1.5, "forward, the tone fades out: {first} {last}");
    rig.click(rig.at(1.0, 0, 0.6), NONE);
    rig.key(Key::R, Modifiers { alt: true, ..Modifiers::NONE });
    assert!(rig.items(0)[0].reversed);
    assert_eq!(rig.undo_title().as_deref(), Some("Reverse items"));
    let names = rig.texts_in(rig.item_rect(0, 0));
    assert!(names.contains(&"reverse-key-one · reversed".to_string()), "{names:?}");
    let (first, last) = wave_ends(&rig, 0);
    assert!(last > first * 1.5, "reversed, it swells: {first} {last}");
    // The other item is as it was.
    assert!(!rig.items(1)[0].reversed);
    assert!(rig.texts_in(rig.item_rect(1, 0)).contains(&"reverse-key-two".to_string()));
    rig.key(Key::Z, CMD);
    assert!(!rig.items(0)[0].reversed);
}

#[test]
fn reverse_is_in_the_items_context_menu() {
    let mut rig = Rig::new("reverse-menu");
    rig.click(rig.at(1.0, 1, 0.6), NONE);
    rig.right_click(rig.at(1.0, 1, 0.6), NONE);
    assert!(rig.menu_ids().contains(&"item.toggle_reverse"));
    rig.choose("Reverse items");
    assert!(rig.items(1)[0].reversed && !rig.items(0)[0].reversed);
}
