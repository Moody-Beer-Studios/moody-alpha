//! Items on the timeline: moving, trimming, fades, crossfades, cutting with ⌥ and the item selection.

use super::*;

#[test]
fn files_become_tracks_with_waveforms() {
    let rig = Rig::new("files");
    let names: Vec<&str> = rig.tracks().iter().map(|t| t.props.name.as_str()).collect();
    assert_eq!(names, ["files-one", "files-two"]);
    assert_eq!((rig.items(0)[0].start, rig.items(0)[0].len), (0.0, 4.0));
    // None of its own: the colour stays automatic, so that a folder's reaches a track moved into it.
    assert!(rig.tracks().iter().all(|t| t.props.colour.is_none()));
    // Two items of 4 s at 60 points per second, two vertices per point.
    assert!(rig.vertices > 800, "only {} waveform vertices were drawn", rig.vertices);
    assert_eq!(rig.app.session().undo_title(), Some("Import audio"));
}

#[test]
fn a_body_drag_moves_the_item_as_one_undo_step() {
    let mut rig = Rig::new("move");
    let pps = rig.app.layout().pps;
    let (from, to) = (rig.at(2.0, 0, 0.6), rig.at(2.0, 0, 0.6) + vec2(90.0, 0.0));
    // ⌘ suspends snap, so the item moves exactly as far as the pointer.
    rig.drag(from, to, CMD);
    assert!((rig.items(0)[0].start - 90.0 / pps).abs() < 1e-9);
    assert_eq!(rig.selected(), 1);
    assert_eq!(rig.app.session().undo_title(), Some("Move items"));

    rig.key(Key::Z, CMD);
    assert_eq!(rig.items(0)[0].start, 0.0);
    assert_eq!(rig.app.session().undo_title(), Some("Import audio"), "the drag was a single step");
    rig.key(Key::Z, Modifiers { shift: true, ..CMD });
    assert!((rig.items(0)[0].start - 90.0 / pps).abs() < 1e-9);
}

#[test]
fn a_drag_snaps_to_the_grid_and_can_change_track() {
    let mut rig = Rig::new("snap");
    let from = rig.at(2.0, 0, 0.6);
    let to = rig.at(3.15, 1, 0.6);
    rig.drag(from, to, NONE);
    assert!(rig.items(0).is_empty());
    let moved: Vec<f64> = rig.items(1).iter().map(|i| i.start).collect();
    // 120 bpm at 60 points per second: the grid is an eighth note, 0.25 s, so a drag of
    // 1.15 s lands on 1.25 s. What it covers of the item there is cut and muted.
    assert_eq!(moved, [0.0, 1.25, 1.25]);
    assert_eq!(rig.heard(1), [(0.0, 1.25, 0), (1.25, 5.25, 1)]);
}

#[test]
fn a_snapped_drag_puts_an_items_anchor_on_the_grid_and_an_unsnapped_one_moves_it_freely() {
    let mut rig = Rig::new("snap-anchor");
    // As a take fitted to an attack 20 ms before its punch-in (R-10).
    let item = moody_model::Item { anchor: Some(0.02), ..rig.items(0)[0].clone() };
    rig.app.session_mut().edit("Anchor", |t| t.apply(moody_model::Op::SetItem(item))).unwrap();
    rig.drag(rig.at(2.0, 0, 0.6), rig.at(3.15, 0, 0.6), NONE);
    // The grid is 0.25 s: the anchor, not the start, lands on 1.25 s.
    let moved = rig.items(0)[0].clone();
    assert!((moved.start - 1.23).abs() < 1e-9, "{}", moved.start);
    assert!((moved.grid_point() - 1.25).abs() < 1e-9);
    // With ⌘ the item goes as far as the pointer, and keeps its anchor.
    rig.drag(rig.at(3.0, 0, 0.6), rig.at(3.1, 0, 0.6), CMD);
    let free = rig.items(0)[0].clone();
    assert!((free.start - 1.23 - 0.1).abs() < 0.02 && (free.grid_point() - 1.25).abs() > 0.05, "{}", free.start);
    assert_eq!(free.anchor, Some(0.02));
}

#[test]
fn escape_cancels_a_drag() {
    let mut rig = Rig::new("escape");
    let from = rig.at(2.0, 0, 0.6);
    rig.press(from, NONE);
    rig.move_to(from + vec2(200.0, 0.0), NONE);
    assert!(rig.items(0)[0].start > 1.0, "the drag is shown while it happens");
    rig.key(Key::Escape, NONE);
    rig.release(from + vec2(200.0, 0.0), NONE);
    assert_eq!(rig.items(0)[0].start, 0.0);
    assert_eq!(rig.app.session().undo_title(), Some("Import audio"));
}

#[test]
fn edges_trim_and_corners_fade() {
    let mut rig = Rig::new("zones");
    let pps = rig.app.layout().pps as f32;
    let y = 0.6;
    // Right edge, 1 s to the left.
    let edge = rig.at(4.0, 0, y) - vec2(3.0, 0.0);
    rig.drag(edge, edge - vec2(pps, 0.0), CMD);
    assert!((rig.items(0)[0].len - 3.0).abs() < 1e-6);
    // Left edge, half a second in: the audio stays where it is.
    let edge = rig.at(0.0, 0, y) + vec2(2.0, 0.0);
    rig.drag(edge, edge + vec2(pps * 0.5, 0.0), CMD);
    let item = rig.items(0)[0].clone();
    assert!((item.start - 0.5).abs() < 1e-6 && (item.offset().unwrap() - 0.5).abs() < 1e-6 && (item.len - 2.5).abs() < 1e-6);
    // Top-left corner: fade in.
    let corner = rig.at(0.5, 0, 0.0) + vec2(5.0, 6.0);
    rig.drag(corner, corner + vec2(pps * 0.25, 0.0), CMD);
    assert!((rig.items(0)[0].fade_in.len - 0.25).abs() < 1e-6);
    // Top centre: gain, a tenth of a decibel per point.
    let top = rig.at(1.75, 0, 0.0) + vec2(0.0, 6.0);
    rig.drag(top, top + vec2(0.0, 30.0), NONE);
    assert!((rig.items(0)[0].gain_db + 3.0).abs() < 1e-6);
    let titles = ["Adjust item gain", "Set fade in", "Trim items", "Trim items", "Import audio"];
    for title in titles {
        assert_eq!(rig.app.session().undo_title(), Some(title));
        rig.key(Key::Z, CMD);
    }
}

#[test]
fn an_item_under_48_points_wide_has_no_fade_corners_and_its_ends_trim() {
    for (wide, fades) in [(40.0, false), (60.0, true)] {
        let mut rig = Rig::new(&format!("narrow-{wide}"));
        let pps = rig.app.layout().pps as f32;
        let edge = rig.at(4.0, 0, 0.6) - vec2(3.0, 0.0);
        rig.drag(edge, edge - vec2(4.0 * pps - wide, 0.0), CMD);
        assert!((rig.items(0)[0].len as f32 * pps - wide).abs() < 1e-3);
        // 3 points in from the left edge and 3 down from the item's top, which is 2 under
        // the row's.
        let corner = rig.at(0.0, 0, 0.0) + vec2(3.0, 5.0);
        rig.drag(corner, corner + vec2(10.0, 0.0), CMD);
        let item = rig.items(0)[0].clone();
        match fades {
            true => {
                assert!(item.start == 0.0 && (item.fade_in.len as f32 * pps - 10.0).abs() < 1e-3, "60 wide: the corner fades")
            }
            false => assert!(item.fade_in.len == 0.0 && (item.start as f32 * pps - 10.0).abs() < 1e-3, "40 wide: the end trims"),
        }
    }
}

#[test]
fn clicks_select_and_place_the_playhead() {
    let mut rig = Rig::new("select");
    let (one, two) = (rig.at(2.0, 0, 0.6), rig.at(2.0, 1, 0.6));
    rig.click(one, NONE);
    assert_eq!(rig.selected(), 1);
    rig.click(two, SHIFT);
    assert_eq!(rig.selected(), 2);
    rig.click(two, SHIFT);
    assert_eq!(rig.selected(), 1);
    rig.key(Key::A, CMD);
    assert_eq!(rig.selected(), 2);
    // A plain click on one of several selected items selects just that one.
    rig.click(two, NONE);
    assert_eq!(rig.selected(), 1);

    // Empty lane: the playhead goes there, on the grid, and the selection is cleared.
    let empty = rig.at(6.04, 0, 0.5);
    rig.click(empty, NONE);
    assert_eq!((rig.selected(), rig.app.session().view().cursor), (0, 6.0));
    // The ruler places it too; with ⌘ exactly.
    let ruler = pos2(rig.at(3.3, 0, 0.0).x, rig.app.layout().ruler.center().y);
    rig.click(ruler, CMD);
    assert!((rig.app.session().view().cursor - 3.3).abs() < 1e-3);
    rig.key(Key::OpenBracket, NONE);
    assert_eq!(rig.app.session().view().cursor, 2.0);
    rig.key(Key::CloseBracket, SHIFT);
    assert_eq!(rig.app.session().view().cursor, 10.0);
    assert_eq!(rig.app.session().undo_title(), Some("Import audio"), "none of this is an edit");
}

#[test]
fn option_cuts_and_the_keys_mute_duplicate_and_delete_the_selection() {
    let mut rig = Rig::new("tools");
    rig.click(rig.at(1.52, 0, 0.5), ALT);
    let starts: Vec<f64> = rig.items(0).iter().map(|i| i.start).collect();
    assert_eq!(starts, [0.0, 1.5]);
    // The later piece is selected: M mutes it, ⌫ deletes it.
    rig.key(Key::M, NONE);
    assert!(rig.items(0)[1].mute && !rig.items(0)[0].mute);
    rig.key(Key::Backspace, NONE);
    assert_eq!(rig.items(0).len(), 1);
    let two = rig.at(1.0, 1, 0.6);
    rig.click(two, NONE);
    rig.key(Key::D, CMD);
    assert_eq!(rig.items(1).len(), 2);
    rig.key(Key::Backspace, NONE);
    assert_eq!(rig.items(1).len(), 1);
}

#[test]
fn zoom_keeps_the_time_under_the_pointer_still() {
    let mut rig = Rig::new("zoom");
    let p = rig.at(2.0, 0, 0.5);
    rig.move_to(p, NONE);
    let before = rig.app.layout();
    rig.frame(vec![Event::Zoom(2.0)], NONE);
    let after = rig.app.layout();
    assert_eq!(after.pps, before.pps * 2.0);
    let under = after.scroll_t + (p.x - after.lanes.left()) as f64 / after.pps;
    assert!((under - 2.0).abs() < 1e-6);
    // Zooming out stops while the timeline still fills most of the view.
    for _ in 0..40 {
        rig.frame(vec![Event::Zoom(0.5)], NONE);
    }
    let l = rig.app.layout();
    assert!(l.pps * 30.0 >= l.lanes.width() as f64 * 0.69, "zoomed out past the content");
    assert!(rig.vertices > 0);
}

#[test]
fn item_edges_and_the_playhead_win_over_the_grid() {
    let mut rig = Rig::new("magnet");
    // With ⌘ the grid is off: the first item now ends off the grid, at about 3.1 s.
    rig.drag(rig.at(3.97, 0, 0.5), rig.at(3.07, 0, 0.5), CMD);
    let edge = rig.items(0)[0].end();
    assert!((edge - 3.1).abs() < 0.01 && (edge / 0.25).fract() > 0.01, "{edge}");

    // The second item, dragged to start two points from that edge, lands on it.
    let grab = rig.at(1.0, 1, 0.6);
    rig.drag(grab, rig.at(1.0 + edge + 0.03, 1, 0.6), NONE);
    assert!((rig.items(1)[0].start - edge).abs() < 1e-9, "{}", rig.items(1)[0].start);
    // The end of an item is drawn to things too: here to the playhead, put off the grid.
    let ruler = rig.app.layout().ruler.center().y;
    rig.click(pos2(rig.at(9.33, 0, 0.0).x, ruler), CMD);
    let playhead = rig.app.session().view().cursor;
    assert!((playhead - 9.33).abs() < 0.01);
    let by = playhead - 0.04 - (edge + 4.0);
    rig.drag(rig.at(edge + 1.0, 1, 0.6), rig.at(edge + 1.0 + by, 1, 0.6), NONE);
    assert!((rig.items(1)[0].end() - playhead).abs() < 1e-9, "{}", rig.items(1)[0].end());
    // Out of reach of any of them it is the grid again, and ⌘ switches both off.
    let start = rig.items(1)[0].start;
    rig.drag(rig.at(start + 1.0, 1, 0.6), rig.at(start + 2.0, 1, 0.6), NONE);
    assert_eq!(rig.items(1)[0].start, 6.25);
    rig.drag(rig.at(7.0, 1, 0.6), rig.at(7.0 + playhead - 4.0 - 6.25 + 0.04, 1, 0.6), CMD);
    assert!((rig.items(1)[0].end() - playhead - 0.04).abs() < 0.01, "{}", rig.items(1)[0].end());

    // A click in the ruler is drawn to an item edge.
    rig.click(pos2(rig.at(edge - 0.04, 0, 0.0).x, ruler), NONE);
    assert!((rig.app.session().view().cursor - edge).abs() < 1e-9);
}

#[test]
fn g_glues_the_selected_pieces_back_together() {
    let mut rig = Rig::new("glue");
    rig.click(rig.at(1.5, 0, 0.5), ALT);
    rig.click(rig.at(2.5, 0, 0.5), ALT);
    assert_eq!(rig.items(0).len(), 3);
    // G joins the selection; with nothing to join it says so.
    rig.key(Key::A, CMD);
    rig.key(Key::G, NONE);
    assert_eq!(rig.items(0).len(), 1);
    assert_eq!((rig.items(0)[0].start, rig.items(0)[0].len), (0.0, 4.0));
    rig.key(Key::G, NONE);
    assert!(rig.app.message().contains("can be glued"), "{}", rig.app.message());
}

#[test]
fn a_drag_is_the_gesture_of_the_keys_at_its_press_whatever_is_let_go_or_pressed_after() {
    let mut rig = Rig::new("keys-at-the-press");
    let original = rig.items(0)[0].clone();
    let (from, to) = (rig.at(2.0, 0, 0.6), rig.at(2.0, 0, 0.6) + vec2(300.0, 0.0));
    rig.press(from, ALT);
    rig.move_to(from + vec2(60.0, 0.0), ALT);
    // ⌥ let go and ⇧ pressed: no line of the table is for ⇧ on its own there, and none is asked.
    rig.move_to(to, SHIFT);
    assert_eq!(rig.items(0).len(), 2, "it is still a copy");
    assert!(rig.app.gesture_said().is_some_and(|does| does.starts_with("Places copies")), "{:?}", rig.app.gesture_said());
    rig.release(to, NONE);
    assert!(rig.items(0).contains(&original));
    assert_eq!(rig.app.session().undo_title(), Some("Duplicate items"));
}

#[test]
fn cmd_against_snapping_is_read_while_a_drag_goes_on_and_the_line_named_follows_it() {
    let mut rig = Rig::new("keys-read-live");
    let from = rig.at(2.0, 0, 0.6);
    rig.press(from, NONE);
    rig.move_to(from + vec2(60.0, 0.0), NONE);
    assert!(rig.app.gesture_said().is_some_and(|does| does.starts_with("Moves the selected items")));
    rig.move_to(from + vec2(61.0, 0.0), CMD);
    assert!(rig.app.gesture_said().is_some_and(|does| does.starts_with("As the plain drag, not snapped")));
    rig.release(from + vec2(61.0, 0.0), CMD);
}

#[test]
fn an_alt_drag_places_a_copy_and_leaves_the_item() {
    let mut rig = Rig::new("alt-drag");
    let original = rig.items(0)[0].clone();
    // Five seconds on, clear of the original: over it, a copy would land on it.
    let (from, to) = (rig.at(2.0, 0, 0.6), rig.at(2.0, 0, 0.6) + vec2(300.0, 0.0));
    rig.press(from, ALT);
    rig.move_to(from + vec2(60.0, 0.0), ALT);
    rig.move_to(to, ALT);
    assert_eq!(rig.items(0).len(), 2, "the copy follows the pointer while the drag lasts");
    rig.release(to, ALT);

    let items = rig.items(0);
    assert_eq!(items.len(), 2);
    assert!(items.contains(&original), "the original stays where it was");
    let copy = items.iter().find(|i| i.id != original.id).unwrap();
    assert_eq!((copy.start, copy.len, copy.offset().unwrap(), copy.source()), (5.0, 4.0, 0.0, original.source()));
    assert_eq!(rig.app.session().view().selection.items, [copy.id].into());
    assert_eq!(rig.app.session().undo_title(), Some("Duplicate items"));
    rig.key(Key::Z, CMD);
    assert_eq!(rig.items(0), [original]);
    assert_eq!(rig.app.session().undo_title(), Some("Import audio"), "the drag was a single step");
}

#[test]
fn the_alt_key_is_read_when_the_drag_starts() {
    let mut rig = Rig::new("alt-late");
    // ⌥ pressed during a plain drag does not turn it into a copy.
    let (from, to) = (rig.at(2.0, 0, 0.6), rig.at(2.0, 0, 0.6) + vec2(120.0, 0.0));
    rig.press(from, NONE);
    rig.move_to(to, ALT);
    rig.release(to, ALT);
    assert_eq!(rig.items(0).len(), 1);
    assert_eq!(rig.app.session().undo_title(), Some("Move items"));

    // And one that began with ⌥ stays a copy when it is let go.
    let (from, to) = (rig.at(4.0, 0, 0.6), rig.at(4.0, 0, 0.6) + vec2(0.0, 80.0));
    rig.press(from, ALT);
    rig.move_to(to, NONE);
    rig.release(to, NONE);
    // The copy lands on the second track's item, which is cut where the copy begins.
    assert_eq!((rig.items(0).len(), rig.items(1).len()), (1, 3));
    assert_eq!(rig.heard(1), [(0.0, 2.0, 0), (2.0, 6.0, 1)]);
}

#[test]
fn dragging_the_edge_of_a_crossfade_trims_one_item_and_changes_its_length() {
    let (mut rig, a, b) = overlapped("crossfade-edge");
    let pps = rig.app.layout().pps as f32;
    let before = rig.app.session().project().clone();
    // The left edge is the start of the later item: the crossfade zone wins over the trim zone.
    rig.drag(rig.at(3.0, 0, 0.6), rig.at(3.0, 0, 0.6) + vec2(pps * 0.2, 0.0), CMD);
    let (first, second) = (item_of(&rig, a), item_of(&rig, b));
    assert!((second.start - 3.2).abs() < 1e-6 && (first.end() - 3.5).abs() < 1e-6);
    assert!((second.offset().unwrap() - 1.2).abs() < 1e-6, "the audio stays where it was");
    assert_eq!(rig.app.session().undo_title(), Some("Move crossfade"));
    rig.key(Key::Z, CMD);
    assert_eq!(rig.app.session().project(), &before, "one undo step");
    // The right edge is the end of the earlier item.
    let edge = rig.at(3.5, 0, 0.6) - vec2(1.0, 0.0);
    rig.drag(edge, edge - vec2(pps * 0.1, 0.0), CMD);
    assert!((item_of(&rig, a).end() - 3.4).abs() < 0.02 && (item_of(&rig, b).start - 3.0).abs() < 1e-6);
}

#[test]
fn dragging_the_body_of_a_crossfade_slides_it_and_moves_no_audio() {
    let (mut rig, a, b) = overlapped("crossfade-body");
    let pps = rig.app.layout().pps as f32;
    let (a0, b0) = (item_of(&rig, a), item_of(&rig, b));
    rig.drag(rig.at(3.25, 0, 0.6), rig.at(3.25, 0, 0.6) - vec2(pps * 0.1, 0.0), CMD);
    let (a1, b1) = (item_of(&rig, a), item_of(&rig, b));
    assert!((b1.start - 2.9).abs() < 1e-6 && (a1.end() - 3.4).abs() < 1e-6, "both edges moved by the same amount");
    // Where each item's source plays on the timeline has not changed.
    assert!((b1.start - b1.offset().unwrap() - (b0.start - b0.offset().unwrap())).abs() < 1e-6);
    assert!((a1.start - a1.offset().unwrap() - (a0.start - a0.offset().unwrap())).abs() < 1e-6);
    assert_eq!(rig.app.session().undo_title(), Some("Move crossfade"));
}

#[test]
fn double_clicking_a_crossfade_cycles_its_shape_for_both_sides() {
    let (mut rig, a, b) = overlapped("crossfade-shape");
    let at = rig.at(3.25, 0, 0.6);
    assert_eq!(item_of(&rig, a).fade_out.shape, FadeShape::EqualPower);
    rig.click(at, NONE);
    rig.click(at, NONE);
    assert_eq!((item_of(&rig, a).fade_out.shape, item_of(&rig, b).fade_in.shape), (FadeShape::Linear, FadeShape::Linear));
    assert_eq!(rig.app.session().undo_title(), Some("Set crossfade shape"));
    rig.wait(1.0);
    rig.click(at, NONE);
    rig.click(at, NONE);
    assert_eq!(item_of(&rig, a).fade_out.shape, FadeShape::EqualPower);
}

#[test]
fn an_alt_double_click_on_a_crossfade_takes_it_away() {
    let (mut rig, a, b) = overlapped("crossfade-remove");
    let at = rig.at(3.25, 0, 0.6);
    assert!(item_of(&rig, a).end() > item_of(&rig, b).start);
    rig.click(at, ALT);
    rig.click(at, ALT);
    assert!((item_of(&rig, a).end() - item_of(&rig, b).start).abs() < 1e-9, "the two meet with no overlap");
    assert_eq!(rig.app.session().undo_title(), Some("Set crossfade length"));
    assert_eq!(rig.tracks()[0].lanes[0].items.len(), 2, "no copy was made by the ⌥ press");
}

#[test]
fn moving_an_item_far_over_another_lands_it_and_within_the_setting_crossfades() {
    let mut rig = Rig::new("crossfade-drop");
    let first = rig.items(0)[0].id;
    // Item two dragged up onto the first, with ⌘ so that nothing snaps: what it covers is
    // cut and muted, not trimmed away, and it lies on a lane of its own, which shows.
    let from = rig.at(2.0, 1, 0.6);
    rig.drag(from, rig.at(4.0, 0, 0.6), CMD);
    assert_eq!(rig.shape(0), [vec![(0.0, 2.0, true), (2.0, 4.0, false)], vec![(2.0, 6.0, true)]]);
    assert_eq!(item_of(&rig, first).end(), 2.0);
    assert_eq!(rig.app.session().undo_title(), Some("Move items"));
    assert!(rig.app.session().view().takes_shown.contains(&rig.tracks()[0].id));
    rig.key(Key::Z, CMD);
    // Up to the 50 ms of the setting it is a crossfade, on the lane it is on.
    let pps = rig.app.layout().pps as f32;
    let from = rig.at(2.0, 1, 0.6);
    rig.drag(from, rig.at(2.0, 0, 0.6) + vec2(3.97 * pps, 0.0), CMD);
    assert_eq!(rig.tracks()[0].lanes.len(), 1);
    assert_eq!(rig.tracks()[0].lanes[0].crossfades().len(), 1);
}

#[test]
fn an_option_click_cut_leaves_only_the_later_piece_selected() {
    let mut rig = Rig::new("split-selection");
    rig.click(rig.at(1.52, 0, 0.5), ALT);
    let pieces = rig.items(0);
    assert_eq!(pieces.len(), 2);
    assert_eq!(rig.app.session().view().selection.items, [pieces[1].id].into());
}

#[test]
fn cmd_click_toggles_an_item_in_the_selection_and_cmd_during_a_drag_still_means_no_snap() {
    let mut rig = Rig::new("cmd-click-item");
    let (one, two) = (rig.at(2.0, 0, 0.6), rig.at(2.0, 1, 0.6));
    rig.click(one, NONE);
    rig.click(two, CMD);
    assert_eq!(rig.selected(), 2, "⌘ adds");
    rig.click(two, CMD);
    assert_eq!(rig.selected(), 1, "and takes out");
    assert_eq!(rig.app.session().view().selection.items, [rig.items(0)[0].id].into());

    // A ⌘ press on an unselected item that turns into a drag drags, off the grid, and
    // takes the selection along with it.
    let pps = rig.app.layout().pps;
    rig.drag(two, two + vec2(90.0, 0.0), CMD);
    assert!((rig.items(1)[0].start - 90.0 / pps).abs() < 1e-9);
    assert!((rig.items(0)[0].start - 90.0 / pps).abs() < 1e-9);
    assert_eq!(rig.selected(), 2);
    // So does one on a selected item: it is not taken out of the selection.
    let moved = rig.at(2.0 + 90.0 / pps, 0, 0.6);
    rig.wait(1.0);
    rig.drag(moved, moved + vec2(30.0, 0.0), CMD);
    assert_eq!(rig.selected(), 2);
    assert!((rig.items(0)[0].start - 120.0 / pps).abs() < 1e-9);
}

#[test]
fn a_drag_from_empty_space_selects_what_the_band_touches_and_shift_or_cmd_adds() {
    let mut rig = Rig::new("rubber-band");
    let (first, second) = (rig.items(0)[0].id, rig.items(1)[0].id);
    let undo = rig.app.session().undo_title().map(str::to_owned);
    rig.key(Key::A, CMD);
    // Over both tracks: both items, and the selection it replaces is gone.
    rig.click(rig.at(2.0, 1, 0.6), NONE);
    rig.wait(1.0);
    rig.drag(rig.at(8.0, 0, 0.2), rig.at(3.0, 1, 0.8), NONE);
    assert_eq!(rig.app.session().view().selection.items, [first, second].into());
    // Over one track only, in its own row.
    rig.wait(1.0);
    rig.drag(rig.at(8.0, 1, 0.3), rig.at(3.0, 1, 0.7), NONE);
    assert_eq!(rig.app.session().view().selection.items, [second].into());
    // ⇧ and ⌘ add to it.
    rig.wait(1.0);
    rig.drag(rig.at(8.0, 0, 0.3), rig.at(3.0, 0, 0.7), SHIFT);
    assert_eq!(rig.app.session().view().selection.items, [first, second].into());
    rig.click(rig.at(8.0, 0, 0.5), NONE);
    assert_eq!(rig.selected(), 0, "a click on empty space still clears");
    rig.drag(rig.at(8.0, 0, 0.3), rig.at(3.0, 0, 0.7), NONE);
    rig.wait(1.0);
    rig.drag(rig.at(8.0, 1, 0.3), rig.at(3.0, 1, 0.7), CMD);
    assert_eq!(rig.app.session().view().selection.items, [first, second].into());
    // A band that touches nothing selects nothing, and none of this is an edit or moves
    // the playhead.
    rig.wait(1.0);
    let cursor = rig.app.session().view().cursor;
    rig.drag(rig.at(9.0, 0, 0.3), rig.at(8.0, 1, 0.7), NONE);
    assert_eq!(rig.selected(), 0);
    assert_eq!(rig.app.session().view().cursor, cursor);
    assert_eq!(rig.app.session().undo_title().map(str::to_owned), undo);
}

#[test]
fn a_fade_is_made_logarithmic_by_the_corner_and_its_handle_then_sets_its_length() {
    let mut rig = Rig::new("fade-handle");
    let pps = rig.app.layout().pps as f32;
    // The corner makes the fade, in the shape new item fades have.
    let corner = rig.at(0.0, 0, 0.0) + vec2(5.0, 6.0);
    rig.drag(corner, corner + vec2(pps, 0.0), CMD);
    assert_eq!(rig.items(0)[0].fade_in, moody_model::Fade { len: 1.0, shape: FadeShape::Logarithmic, ..Default::default() });
    rig.wait(1.0);
    // The handle is where the fade ends, well away from the corner; a drag there changes it.
    let handle = rig.at(1.0, 0, 0.0) + vec2(0.0, 6.0);
    rig.drag(handle, handle + vec2(pps * 0.5, 0.0), CMD);
    let fade = rig.items(0)[0].fade_in;
    assert!((fade.len - 1.5).abs() < 1e-6 && fade.shape == FadeShape::Logarithmic, "{fade:?}");
    assert_eq!(rig.app.session().undo_title(), Some("Set fade in"));
    rig.key(Key::Z, CMD);
    assert_eq!(rig.items(0)[0].fade_in.len, 1.0, "one step for the drag");
    // The fade out has its handle at the other end, and it can be pulled in from there.
    rig.wait(1.0);
    let corner = rig.at(4.0, 0, 0.0) + vec2(-5.0, 6.0);
    rig.drag(corner, corner - vec2(pps, 0.0), CMD);
    assert!((rig.items(0)[0].fade_out.len - 1.0).abs() < 1e-6);
    rig.wait(1.0);
    let handle = rig.at(3.0, 0, 0.0) + vec2(0.0, 6.0);
    rig.drag(handle, handle - vec2(pps * 0.5, 0.0), CMD);
    assert!((rig.items(0)[0].fade_out.len - 1.5).abs() < 1e-6);
    // With the fade at zero length the corner is still the way in, and the frame draws.
    rig.wait(1.0);
    rig.drag(rig.at(1.0, 0, 0.0) + vec2(0.0, 6.0), rig.at(0.0, 0, 0.0) + vec2(0.0, 6.0), CMD);
    assert_eq!(rig.items(0)[0].fade_in.len, 0.0);
    rig.wait(1.0);
    let corner = rig.at(0.0, 0, 0.0) + vec2(5.0, 6.0);
    rig.drag(corner, corner + vec2(30.0, 0.0), CMD);
    assert!(rig.items(0)[0].fade_in.len > 0.0, "the corner works on a fade of no length");
}

#[test]
fn double_clicking_a_fade_handle_cycles_its_shape_as_one_undo_step() {
    let mut rig = Rig::new("fade-shape");
    let pps = rig.app.layout().pps as f32;
    let corner = rig.at(0.0, 0, 0.0) + vec2(5.0, 6.0);
    rig.drag(corner, corner + vec2(pps, 0.0), CMD);
    let handle = rig.at(1.0, 0, 0.0) + vec2(0.0, 6.0);
    let shape = |rig: &Rig| rig.items(0)[0].fade_in.shape;
    for want in [FadeShape::EqualPower, FadeShape::Linear, FadeShape::SCurve, FadeShape::Logarithmic] {
        rig.wait(1.0);
        rig.click(handle, NONE);
        rig.click(handle, NONE);
        assert_eq!(shape(&rig), want);
        assert_eq!(rig.app.session().undo_title(), Some("Set fade in"));
        assert_eq!(rig.items(0)[0].fade_in.len, 1.0, "the length stays");
    }
    // One click does nothing to the shape, and one step undoes one change.
    rig.wait(1.0);
    rig.click(handle, NONE);
    assert_eq!(shape(&rig), FadeShape::Logarithmic);
    rig.key(Key::Z, CMD);
    assert_eq!(shape(&rig), FadeShape::SCurve);
    // The corner does it too when the fade exists, and so does the fade out's handle.
    rig.wait(1.0);
    let at = rig.at(0.0, 0, 0.0) + vec2(5.0, 6.0);
    rig.click(at, NONE);
    rig.click(at, NONE);
    assert_eq!(shape(&rig), FadeShape::Logarithmic);
    rig.wait(1.0);
    let out = rig.at(4.0, 0, 0.0) + vec2(-5.0, 6.0);
    rig.drag(out, out - vec2(pps, 0.0), CMD);
    let out = rig.at(3.0, 0, 0.0) + vec2(0.0, 6.0);
    rig.wait(1.0);
    rig.click(out, NONE);
    rig.click(out, NONE);
    assert_eq!((rig.items(0)[0].fade_out.shape, shape(&rig)), (FadeShape::EqualPower, FadeShape::Logarithmic));
}

#[test]
fn dragging_a_fade_handle_up_or_down_bends_it_in_the_same_undo_step_as_its_length() {
    let mut rig = Rig::new("fade-bend");
    let pps = rig.app.layout().pps as f32;
    let corner = rig.at(0.0, 0, 0.0) + vec2(5.0, 6.0);
    rig.drag(corner, corner + vec2(pps, 0.0), CMD);
    assert_eq!(rig.items(0)[0].fade_in.bend, 0.0, "a drag along does not bend");
    rig.wait(1.0);
    let handle = rig.at(1.0, 0, 0.0) + vec2(0.0, 6.0);
    rig.drag(handle, handle + vec2(pps * 0.5, -40.0), CMD);
    let fade = rig.items(0)[0].fade_in;
    assert!((fade.len - 1.5).abs() < 1e-6 && (fade.bend - 0.425).abs() < 1e-6, "{fade:?}");
    assert_eq!(fade.shape, FadeShape::Logarithmic, "the shape stays");
    assert_eq!(rig.app.session().undo_title(), Some("Set fade in"));
    rig.key(Key::Z, CMD);
    let fade = rig.items(0)[0].fade_in;
    assert!((fade.len - 1.0).abs() < 1e-6 && fade.bend == 0.0, "one step for both: {fade:?}");
    // Down bends the other way, and a long way stops at the end of the range.
    rig.wait(1.0);
    rig.drag(handle, handle + vec2(0.0, 400.0), CMD);
    assert_eq!(rig.items(0)[0].fade_in.bend, -1.0);
    // A little wobble while the length is what is meant leaves the bend alone.
    rig.key(Key::Z, CMD);
    rig.wait(1.0);
    rig.drag(handle, handle + vec2(pps * 0.5, 5.0), CMD);
    let fade = rig.items(0)[0].fade_in;
    assert!((fade.len - 1.5).abs() < 1e-6 && fade.bend == 0.0, "{fade:?}");
    // Nor does a double-click lose the bend when it cycles the shape.
    rig.wait(1.0);
    let handle = rig.at(1.5, 0, 0.0) + vec2(0.0, 6.0);
    rig.drag(handle, handle + vec2(0.0, -24.0), CMD);
    let bent = rig.items(0)[0].fade_in.bend;
    assert!((bent - 0.225).abs() < 1e-6, "{bent}");
    rig.wait(1.0);
    rig.click(handle, NONE);
    rig.click(handle, NONE);
    let fade = rig.items(0)[0].fade_in;
    assert_eq!((fade.shape, fade.bend), (FadeShape::EqualPower, bent));
}

#[test]
fn an_item_held_still_over_another_stays_where_it_is() {
    let mut rig = Rig::new("drag-steady");
    let first = rig.items(0)[0].id;
    let from = rig.at(2.0, 1, 0.6);
    rig.press(from, NONE);
    let mut worst: f64 = 0.0;
    // Every place a few points apart over the end of the first item, held for some frames:
    // snapping to the edges the drag itself moves made the item flip between two places.
    for step in 0..60 {
        let to = rig.at(4.0, 0, 0.6) + vec2(step as f32 * 3.0, 0.0);
        rig.move_to(to, NONE);
        let start = |rig: &Rig| rig.items(0).into_iter().find(|i| i.id != first).map(|i| i.start);
        let held = start(&rig);
        for _ in 0..4 {
            rig.move_to(to, NONE);
            if let (Some(a), Some(b)) = (held, start(&rig)) {
                worst = worst.max((a - b).abs());
            }
        }
    }
    rig.release(rig.at(4.0, 0, 0.6), NONE);
    assert_eq!(worst, 0.0, "the item moved while the pointer stood still");
}

#[test]
fn items_of_a_taller_track_are_hit_where_they_are_drawn() {
    let mut rig = Rig::with_tracks("height-hit", &["a", "b"]);
    let default = rig.app.layout().track_h;
    rig.drag(rig.grip(0), rig.grip(0) + vec2(0.0, 100.0), NONE);
    // The lower part of the taller row is the item, not the row below.
    let low = rig.at(2.0, 0, 0.9);
    assert!(low.y - rig.app.layout().lanes.top() > default + 50.0);
    rig.drag(low, low + vec2(30.0, 0.0), CMD);
    assert!(rig.items(0)[0].start > 0.0 && rig.items(1)[0].start == 0.0);
    assert_eq!(rig.selected(), 1);
    // The second track's item is where its row is drawn, further down.
    rig.wait(1.0);
    let second = rig.at(2.0, 1, 0.5);
    assert!(second.y - rig.app.layout().lanes.top() > default + 100.0);
    rig.drag(second, second + vec2(30.0, 0.0), CMD);
    assert!(rig.items(1)[0].start > 0.0);
    // A drag down from the taller row lands in the next one, whatever their heights.
    rig.wait(1.0);
    rig.key(Key::Escape, NONE);
    rig.drag(rig.at(2.0, 0, 0.9), rig.at(2.0, 1, 0.5), CMD);
    // It lands on the item there, which is cut where it begins.
    assert_eq!((rig.items(0).len(), rig.items(1).len()), (0, 3), "{:?}", rig.app.layout().rows);
}

#[test]
fn a_double_click_on_the_level_handle_puts_every_selected_item_back_to_zero() {
    let mut rig = Rig::new("level-reset");
    rig.key(Key::A, CMD);
    let top = rig.at(2.0, 0, 0.0) + vec2(0.0, 6.0);
    rig.drag(top, top + vec2(0.0, 30.0), NONE);
    assert!((rig.items(0)[0].gain_db + 3.0).abs() < 1e-6 && (rig.items(1)[0].gain_db + 3.0).abs() < 1e-6);
    rig.wait(1.0);
    rig.double_click(top);
    assert_eq!((rig.items(0)[0].gain_db, rig.items(1)[0].gain_db), (0.0, 0.0));
    assert_eq!(rig.app.session().undo_title(), Some("Set item gain"));
    assert_eq!(rig.selected_items().len(), 2, "the selection stays");
    // On an item that is not selected it is that one alone.
    rig.key(Key::Z, CMD);
    rig.key(Key::Escape, NONE);
    rig.wait(1.0);
    rig.double_click(top);
    assert_eq!(rig.items(0)[0].gain_db, 0.0);
    assert!((rig.items(1)[0].gain_db + 3.0).abs() < 1e-6);
}

#[test]
fn cmd_click_on_the_level_handle_takes_a_selected_item_out_as_on_its_body() {
    let mut rig = Rig::new("level-cmd-click");
    rig.key(Key::A, CMD);
    assert_eq!(rig.selected(), 2);
    let top = rig.at(2.0, 0, 0.0) + vec2(0.0, 6.0);
    rig.click(top, CMD);
    assert_eq!(rig.selected(), 1);
    rig.wait(1.0);
    rig.click(top, CMD);
    assert_eq!(rig.selected(), 2);
    assert_eq!(rig.items(0)[0].gain_db, 0.0, "no level was changed");
}
