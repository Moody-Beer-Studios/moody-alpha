//! The view under a drag: held still against paging, and scrolled by a drag at the edges.

use super::*;
use eframe::egui::Pos2;

/// Seconds of time the lanes show.
fn view_secs(rig: &Rig) -> f64 {
    let l = rig.app.layout();
    l.lanes.width() as f64 / l.pps
}

/// The time under screen x in the lanes, as the view is now.
fn time_at(rig: &Rig, x: f32) -> f64 {
    let l = rig.app.layout();
    l.scroll_t + (x - l.lanes.left()) as f64 / l.pps
}

/// Playing from just before the paging line, with `hold` pressing something that it drags
/// a little: the playhead goes well past the line and the view stays; once let go it pages.
fn held_while_playing(test: &str, hold: impl Fn(&Rig) -> Pos2) {
    let mut rig = Rig::simulated(test, vec![wav(&format!("{test}-one.wav")), wav(&format!("{test}-two.wav"))]);
    let view = view_secs(&rig);
    rig.playhead_to(0.9 * view);
    rig.key(Key::Space, NONE);
    assert!(rig.app.playing());
    let from = hold(&rig);
    rig.press(from, NONE);
    let to = from + vec2(-20.0, 30.0);
    rig.move_to(to, NONE);
    while rig.cursor() < 1.05 * view {
        rig.wait(0.25);
        assert_eq!(rig.app.layout().scroll_t, 0.0, "the view holds still under the press at {}", rig.cursor());
    }
    rig.release(to, NONE);
    rig.wait(0.1);
    assert_eq!(rig.app.layout().scroll_t, 0.0, "a moment to see where it landed");
    rig.wait(0.5);
    let (scroll, cursor) = (rig.app.layout().scroll_t, rig.cursor());
    assert!(scroll > 0.0 && cursor > scroll && cursor < scroll + 0.95 * view, "following goes on: it pages to {cursor}");
}

#[test]
fn a_held_item_drag_keeps_the_view_from_paging_until_it_is_let_go() {
    held_while_playing("hold-item", |rig| rig.at(2.0, 0, 0.6));
}

#[test]
fn a_held_rubber_band_keeps_the_view_from_paging_until_it_is_let_go() {
    held_while_playing("hold-band", |rig| rig.empty_lanes());
}

#[test]
fn an_item_dragged_to_the_right_edge_scrolls_the_view_and_lands_under_the_pointer() {
    let mut rig = Rig::new("edge-right");
    let view = view_secs(&rig);
    let edge = pos2(rig.app.layout().lanes.right() - 4.0, rig.at(2.0, 0, 0.6).y);
    rig.press(rig.at(2.0, 0, 0.6), NONE);
    rig.move_to(rig.at(2.0, 0, 0.6) + vec2(200.0, 0.0), NONE);
    rig.move_to(edge, NONE);
    let before = rig.app.layout().scroll_t;
    rig.hold(1.0, NONE);
    let mid = rig.app.layout().scroll_t;
    assert!(mid > before + 2.0, "resting in the margin, the view scrolls on: {before} to {mid}");
    rig.hold(1.0, NONE);
    let scroll = rig.app.layout().scroll_t;
    assert!(scroll > mid + 2.0, "and goes on scrolling: {mid} to {scroll}");
    rig.release(edge, NONE);
    let item = &rig.items(0)[0];
    assert!(item.end() > view + 8.0, "it went further than the view reached: to {}", item.end());
    // Pressed 2 s into it, it lands with that point under the pointer, on the grid.
    let want = time_at(&rig, edge.x) - 2.0;
    assert!((item.start - want).abs() <= 0.125 + 1e-9, "at {} for {want}", item.start);
    assert!((item.start / 0.25 - (item.start / 0.25).round()).abs() < 1e-6, "snapped to the grid: {}", item.start);
    assert_eq!(rig.app.session().undo_title(), Some("Move items"));
    rig.key(Key::Z, CMD);
    assert_eq!(rig.items(0)[0].start, 0.0, "the drag was one undo step");
    assert_eq!(rig.app.session().undo_title(), Some("Import audio"));
}

#[test]
fn back_at_the_left_edge_the_view_scrolls_back_and_stops_at_time_zero() {
    let mut rig = Rig::new("edge-left");
    let y = rig.at(2.0, 0, 0.6).y;
    let (right, left) = (pos2(rig.app.layout().lanes.right() - 4.0, y), pos2(rig.app.layout().lanes.left() + 4.0, y));
    rig.press(rig.at(2.0, 0, 0.6), CMD);
    rig.move_to(right, CMD);
    rig.hold(1.5, CMD);
    assert!(rig.app.layout().scroll_t > 5.0);
    rig.move_to(pos2(rig.app.layout().lanes.center().x, y), CMD);
    rig.move_to(left, CMD);
    rig.hold(4.0, CMD);
    assert_eq!(rig.app.layout().scroll_t, 0.0, "not before time zero");
    rig.release(left, CMD);
    assert_eq!(rig.items(0)[0].start, 0.0, "it is let go at the start, which the pointer is 2 s short of");
    // And from further right, so that it lands under the pointer at the start.
    rig.press(rig.at(1.0, 0, 0.6), CMD);
    rig.move_to(right, CMD);
    rig.hold(1.0, CMD);
    let near = pos2(rig.app.layout().lanes.left() + 80.0, y);
    rig.move_to(near, CMD);
    let edge = pos2(rig.app.layout().lanes.left() + 10.0, y);
    rig.move_to(edge, CMD);
    rig.hold(3.0, CMD);
    assert_eq!(rig.app.layout().scroll_t, 0.0);
    rig.release(edge, CMD);
    assert!((rig.items(0)[0].start - (time_at(&rig, edge.x) - 1.0).max(0.0)).abs() < 1e-6);
}

#[test]
fn a_rubber_band_keeps_its_anchor_in_time_while_the_view_scrolls() {
    let mut rig = Rig::new("edge-band");
    let ids: Vec<_> = rig.tracks().iter().map(|t| t.lanes[0].items[0].id).collect();
    rig.click(rig.at(2.0, 0, 0.6), NONE);
    rig.app.session_mut().run("item.move_by", serde_json::json!({ "seconds": 30.0 })).unwrap();
    rig.click(rig.empty_lanes(), NONE);
    assert_eq!(rig.selected(), 0);
    // To the right, so that the moved item is in view and the other is not.
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(-1500.0, 0.0),
        modifiers: NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    };
    let middle = rig.app.layout().lanes.center();
    rig.frame(vec![Event::PointerMoved(middle), wheel], NONE);
    rig.wait(0.1);
    let scroll = rig.app.layout().scroll_t;
    assert!(scroll > 15.0, "{scroll}");
    let anchor = rig.empty_lanes();
    let anchored = time_at(&rig, anchor.x);
    assert!(anchored > 34.0, "the band begins after the moved item: {anchored}");
    rig.press(anchor, NONE);
    let edge = pos2(rig.app.layout().lanes.left() + 4.0, rig.at(0.0, 0, 0.5).y);
    rig.move_to(anchor + vec2(-100.0, -20.0), NONE);
    rig.move_to(edge, NONE);
    // However wide the lanes are, the view has time to get back.
    rig.hold(4.0, NONE);
    assert_eq!(rig.app.layout().scroll_t, 0.0, "scrolled back to the start");
    assert_eq!(
        rig.selected_items(),
        ids.iter().copied().collect(),
        "the band reaches from its anchor, out of sight, to the pointer"
    );
    rig.release(edge, NONE);
    assert_eq!(rig.selected_items().len(), 2);
}

#[test]
fn a_drag_begun_inside_the_margin_scrolls_only_once_it_moves_towards_the_edge() {
    let mut rig = Rig::new("edge-inside");
    let view = view_secs(&rig);
    rig.click(rig.at(2.0, 0, 0.6), NONE);
    // The item reaches into the margin at the right edge.
    rig.app.session_mut().run("item.move_by", serde_json::json!({ "seconds": view - 1.0 })).unwrap();
    rig.wait(0.1);
    let right = rig.app.layout().lanes.right();
    let from = pos2(right - 12.0, rig.at(0.0, 0, 0.5).y);
    rig.press(from, CMD);
    rig.move_to(from + vec2(0.0, 8.0), CMD);
    rig.hold(1.0, CMD);
    assert_eq!(rig.app.layout().scroll_t, 0.0, "a drag that has not gone towards the edge does not scroll");
    rig.move_to(from + vec2(-8.0, 8.0), CMD);
    rig.hold(0.5, CMD);
    assert_eq!(rig.app.layout().scroll_t, 0.0, "nor one that goes away from it");
    rig.move_to(from + vec2(8.0, 8.0), CMD);
    rig.hold(1.0, CMD);
    assert!(rig.app.layout().scroll_t > 1.0, "towards it, it does: {}", rig.app.layout().scroll_t);
    rig.release(from + vec2(8.0, 8.0), CMD);
}

#[test]
fn an_item_dragged_to_the_foot_of_the_lanes_scrolls_down_the_rows() {
    let test = "edge-down";
    let mut rig = Rig::open(test, (0..14).map(|n| wav(&format!("{test}-{n}.wav"))).collect());
    let lanes = rig.app.layout().lanes;
    let foot = pos2(rig.at(2.0, 0, 0.6).x, lanes.bottom() - 4.0);
    rig.press(rig.at(2.0, 0, 0.6), CMD);
    rig.move_to(rig.at(2.0, 1, 0.6), CMD);
    rig.move_to(foot, CMD);
    rig.hold(3.0, CMD);
    let row = (0..14).find(|n| rig.at(0.0, *n, 0.0).y <= foot.y && foot.y < rig.at(0.0, *n, 1.0).y);
    assert_eq!(row, Some(13), "scrolled down to the last row");
    assert_eq!(rig.app.layout().scroll_t, 0.0, "and not along time");
    rig.release(foot, CMD);
    assert!(rig.items(0).is_empty());
    let starts: Vec<f64> = rig.items(13).iter().map(|i| i.start).collect();
    assert_eq!(starts, [0.0, 0.0], "it lands on the track under the pointer");
}

/// Fourteen tracks, more than the lanes have room for.
fn many_tracks(test: &str) -> Rig {
    let names: Vec<String> = (0..14).map(|n| format!("{n:02}")).collect();
    Rig::with_tracks(test, &names.iter().map(String::as_str).collect::<Vec<_>>())
}

#[test]
fn a_header_dragged_to_the_foot_and_the_top_of_the_lanes_scrolls_the_rows() {
    let mut rig = many_tracks("edge-header");
    let (ids, lanes, x) = (rig.track_ids(), rig.app.layout().lanes, rig.header(0, 0.5).x);
    let (foot, top) = (pos2(x, lanes.bottom() - 4.0), pos2(x, lanes.top() + 4.0));
    rig.press(rig.header(0, 0.5), NONE);
    rig.move_to(rig.header(1, 0.5), NONE);
    rig.hold(0.5, NONE);
    assert_eq!(rig.header(0, 0.0).y, lanes.top(), "away from the edges nothing scrolls");
    rig.move_to(foot, NONE);
    rig.hold(0.5, NONE);
    let part_way = rig.header(0, 0.0).y;
    assert!(part_way < lanes.top() - 50.0, "resting in the margin, the rows scroll: {part_way}");
    rig.hold(4.0, NONE);
    assert!((rig.header(13, 1.0).y - lanes.bottom()).abs() < 1.0, "to the last row and no further");
    assert_eq!(rig.app.layout().scroll_t, 0.0, "and not along time");
    rig.look("foot");
    rig.release(foot, NONE);
    let mut moved = ids[1..].to_vec();
    moved.push(ids[0]);
    assert_eq!(rig.track_ids(), moved, "it lands after the last track");
    // And back up, past the edge, where it goes before the first row.
    rig.press(rig.header(13, 0.5), NONE);
    rig.move_to(rig.header(12, 0.5), NONE);
    rig.move_to(top, NONE);
    rig.move_to(top - vec2(0.0, 12.0), NONE);
    rig.hold(4.0, NONE);
    assert_eq!(rig.header(0, 0.0).y, lanes.top(), "back at the first row");
    rig.release(top - vec2(0.0, 12.0), NONE);
    assert_eq!(rig.track_ids(), ids);
}

#[test]
fn a_header_dragged_over_the_foot_scrolls_until_the_last_row_is_clear_of_it() {
    let mut rig = many_tracks("edge-header-foot");
    rig.click(rig.header(1, 0.5), NONE);
    rig.app.session_mut().run("track.hide", serde_json::json!({})).unwrap();
    rig.wait(0.1);
    let foot = rig.app.layout().foot.expect("a track is hidden");
    rig.press(rig.header(0, 0.5), NONE);
    rig.move_to(rig.header(1, 0.5), NONE);
    rig.move_to(pos2(rig.header(0, 0.5).x, foot.top() - 4.0), NONE);
    rig.hold(5.0, NONE);
    let end = rig.header(12, 1.0).y;
    assert!(
        (end - foot.top().min(rig.app.layout().lanes.bottom())).abs() < 1.0,
        "the last row ends at {end}, the foot is {foot}"
    );
}
