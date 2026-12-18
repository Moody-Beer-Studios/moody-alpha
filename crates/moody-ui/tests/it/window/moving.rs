//! Moving about by keys, as REAPER's hands expect (the design page's `reaper-missing`): the
//! ends of the song, the grid and the screen's points, item edges, the range's ends and
//! its length, tracks added to the selection, and the arrows over selected items and points.

use super::*;

#[test]
fn home_and_end_go_to_the_start_and_past_the_last_item() {
    let mut rig = Rig::new("moving-ends");
    rig.key(Key::End, NONE);
    assert_eq!(rig.cursor(), 4.0, "the end of the last item");
    rig.key(Key::Home, NONE);
    assert_eq!(rig.cursor(), 0.0);
}

#[test]
fn arrows_step_by_the_grid_alt_by_a_point_and_shift_draws_the_range() {
    let mut rig = Rig::new("moving-arrows");
    rig.key(Key::ArrowRight, NONE);
    let one = rig.cursor();
    assert!(one > 0.0);
    rig.key(Key::ArrowRight, NONE);
    let two = rig.cursor();
    assert!((two - 2.0 * one).abs() < 1e-6, "{one} then {two}: one grid line each");
    rig.key(Key::ArrowLeft, NONE);
    assert!((rig.cursor() - one).abs() < 1e-6);
    // A point is far less than a grid step.
    rig.key(Key::ArrowRight, ALT);
    let nudged = rig.cursor() - one;
    assert!(nudged > 0.0 && nudged < one / 4.0, "{nudged}");
    // From off the grid, the first step lands on the next line.
    rig.key(Key::ArrowRight, NONE);
    assert!((rig.cursor() - two).abs() < 1e-6);
    // ⇧ takes the range along from where the playhead stood, and back.
    rig.key(Key::ArrowRight, SHIFT);
    rig.key(Key::ArrowRight, SHIFT);
    let end = rig.cursor();
    assert_eq!(range(&rig), Some((two, end)));
    rig.key(Key::ArrowLeft, SHIFT);
    assert_eq!(range(&rig), Some((two, rig.cursor())));
    assert!(rig.cursor() < end);
}

#[test]
fn alt_comma_and_period_go_to_item_edges_and_the_range_is_set_and_shifted_by_keys() {
    let mut rig = Rig::new("moving-edges");
    // The second item is cut shorter, so the edges are not all one.
    let id = rig.items(1)[0].id;
    let session = rig.app.session_mut();
    session.view_mut().selection.items.clear();
    session.view_mut().selection.tracks.clear();
    session.view_mut().selection.items = [id].into();
    session.run("item.trim_by", serde_json::json!({ "end": -1.5 })).unwrap();
    rig.app.session_mut().view_mut().selection.items.clear();
    let period = Key::Period;
    rig.key(period, ALT);
    assert_eq!(rig.cursor(), 2.5, "the nearest edge of any item");
    rig.key(period, ALT);
    assert_eq!(rig.cursor(), 4.0);
    rig.key(Key::Comma, ALT);
    assert_eq!(rig.cursor(), 2.5);

    // ⌥I and ⌥O: the range's ends at the playhead.
    rig.key(Key::Home, NONE);
    rig.key(Key::I, ALT);
    let (start, bar_end) = range(&rig).expect("a range of a bar from here");
    assert_eq!(start, 0.0);
    assert!(bar_end > 0.0);
    rig.key(period, ALT);
    rig.key(Key::O, ALT);
    assert_eq!(range(&rig), Some((0.0, 2.5)));
    // ⇧. moves it on by its own length, ⇧, back; at the start it stays.
    rig.key(period, SHIFT);
    assert_eq!(range(&rig), Some((2.5, 5.0)));
    rig.key(Key::Comma, SHIFT);
    rig.key(Key::Comma, SHIFT);
    assert_eq!(range(&rig), Some((0.0, 2.5)));
}

#[test]
fn alt_shift_down_adds_the_next_track_to_the_selection() {
    let mut rig = Rig::new("moving-tracks");
    rig.click(rig.header(0, 0.5), NONE);
    assert_eq!(rig.selected_tracks(), 1);
    rig.key(Key::ArrowDown, Modifiers { shift: true, ..ALT });
    assert_eq!(rig.selected_tracks(), 2);
    rig.key(Key::ArrowDown, ALT);
    assert_eq!(rig.selected_tracks(), 1, "plain ⌥↓ still selects one");
}

#[test]
fn the_quote_key_brings_the_playhead_into_sight() {
    let mut rig = Rig::new("moving-reveal");
    rig.key(Key::End, NONE);
    let at = rig.app.layout().lanes;
    // Zoomed in far, the playhead at the end is out of sight until asked for.
    for _ in 0..12 {
        rig.key(Key::Equals, CMD);
    }
    rig.key(Key::Home, NONE);
    rig.app.session_mut().view_mut().cursor = 4.0;
    rig.wait(0.1);
    let x = rig.at(4.0, 0, 0.5).x;
    assert!(!(at.left()..at.right()).contains(&x), "out of sight first: {x}");
    rig.key(Key::Quote, NONE);
    let x = rig.at(4.0, 0, 0.5).x;
    assert!((at.left()..at.right()).contains(&x), "in sight: {x}");
}

#[test]
fn alt_and_a_number_goes_to_that_section_once_the_one_playing_has_ended() {
    let test = "moving-queue";
    let mut rig = Rig::simulated(test, vec![wav(&format!("{test}-one.wav")), wav(&format!("{test}-two.wav"))]);
    let session = rig.app.session_mut();
    // 120 bpm, a bar 2 s: A 0 to 4 s, B 4 to 8 s, C 8 to 12 s.
    for (n, name) in ["A", "B", "C"].iter().enumerate() {
        session.run("section.add", serde_json::json!({ "name": name, "at_bar": 2 * n + 1, "bars": 2 })).unwrap();
    }
    rig.frame(vec![], NONE);
    // Stopped, it goes there at once.
    rig.key(Key::Num2, ALT);
    assert!((rig.cursor() - 4.0).abs() < 1e-6, "{}", rig.cursor());
    // Playing in A, ⌥3 waits for A's end, a bar line past the next, and plays C from there.
    rig.playhead_to(0.5);
    rig.key(Key::Space, NONE);
    rig.wait(0.5);
    rig.key(Key::Num3, ALT);
    assert_eq!(rig.app.message(), "“C” after this one");
    rig.wait(2.0);
    assert!(rig.cursor() > 2.5 && rig.cursor() < 4.0, "still in A past its first bar: {}", rig.cursor());
    rig.wait(1.0);
    rig.wait(0.1);
    assert!(rig.cursor() > 8.0 && rig.cursor() < 9.0, "C from A's end: {}", rig.cursor());
    // And on as the timeline lies; stopped, nothing is left queued.
    rig.wait(2.0);
    assert!(rig.cursor() > 10.0, "{}", rig.cursor());
    rig.key(Key::Space, NONE);
    rig.key(Key::Num1, ALT);
    assert!(rig.cursor().abs() < 1e-6);
}

/// Where on the screen `secs` lies, as a part of the lanes' width from their left.
fn across(rig: &Rig, secs: f64) -> f32 {
    let lanes = rig.app.layout().lanes;
    (rig.at(secs, 0, 0.5).x - lanes.left()) / lanes.width()
}

/// A key of the zooms, and a frame for the view it gave to be drawn.
fn zoom(rig: &mut Rig, mods: Modifiers) {
    rig.key(Key::Num0, mods);
    rig.frame(vec![], NONE);
}

#[test]
fn cmd_0_fits_the_song_and_cmd_shift_0_the_range_or_the_items_and_back() {
    let mut rig = Rig::new("moving-zoom");
    for _ in 0..12 {
        rig.key(Key::Equals, CMD);
    }
    zoom(&mut rig, CMD);
    let (start, end) = (across(&rig, 0.0), across(&rig, 4.0));
    assert!((0.0..0.05).contains(&start) && end > 0.85 && end <= 1.0, "the song across the lanes: {start} to {end}");
    // The range fills the lanes.
    rig.app.session_mut().run("range.set", serde_json::json!({ "start": 1.0, "end": 1.5 })).unwrap();
    zoom(&mut rig, Modifiers { shift: true, ..CMD });
    let (start, end) = (across(&rig, 1.0), across(&rig, 1.5));
    assert!(start > 0.0 && start < 0.05 && end > 0.95 && end < 1.0, "the range: {start} to {end}");
    // With no range, the items selected; and the same again goes back.
    rig.app.session_mut().view_mut().range = None;
    zoom(&mut rig, CMD);
    let whole = across(&rig, 4.0);
    rig.click(rig.item_rect(1, 0).center(), NONE);
    let item = rig.items(1)[0].clone();
    zoom(&mut rig, Modifiers { shift: true, ..CMD });
    let (start, end) = (across(&rig, item.start), across(&rig, item.start + item.len));
    assert!((0.0..0.05).contains(&start) && end > 0.9 && end < 1.0, "the item: {start} to {end}");
    zoom(&mut rig, Modifiers { shift: true, ..CMD });
    assert!((across(&rig, 4.0) - whole).abs() < 1e-3, "back to the song");
    // Nothing to zoom to says so.
    rig.app.session_mut().view_mut().selection.items.clear();
    zoom(&mut rig, Modifiers { shift: true, ..CMD });
    assert_eq!(rig.app.message(), "select a range or items to zoom to");
}

#[test]
fn cmd_alt_0_gives_the_selected_track_the_room_and_small_and_tall_go_back() {
    let mut rig = Rig::new("moving-heights");
    let tall = rig.row_rect(0).height();
    let heights = |rig: &mut Rig, to: &str| {
        rig.app.run_menu_with("view.track_heights", serde_json::json!({ "to": to }));
        rig.frame(vec![], NONE);
    };
    heights(&mut rig, "small");
    assert_eq!(rig.row_rect(0).height(), 24.0);
    assert_eq!(rig.row_rect(1).height(), 24.0);
    heights(&mut rig, "small");
    assert_eq!(rig.row_rect(0).height(), tall, "the same again goes back");
    // With no track selected it says so.
    rig.key(Key::Num0, Modifiers { alt: true, ..CMD });
    assert_eq!(rig.app.message(), "select a track to give it the room");
    // The selected track gets what the others, kept small, leave.
    rig.click(rig.header(1, 0.5), NONE);
    rig.key(Key::Num0, Modifiers { alt: true, ..CMD });
    rig.frame(vec![], NONE);
    assert_eq!(rig.row_rect(0).height(), 24.0);
    assert!(rig.row_rect(1).height() > 3.0 * tall, "{}", rig.row_rect(1).height());
    assert!(rig.row_rect(1).bottom() <= rig.app.layout().lanes.bottom() + 1.0, "all of it in sight");
    rig.key(Key::Num0, Modifiers { alt: true, ..CMD });
    rig.frame(vec![], NONE);
    assert_eq!(rig.row_rect(1).height(), tall, "and back");
}

#[test]
fn cmd_j_asks_for_the_bar_to_go_to() {
    let mut rig = Rig::new("moving-jump");
    rig.key(Key::J, CMD);
    assert!(rig.app.palette().is_some(), "it asks");
    rig.text("2");
    rig.key(Key::Enter, NONE);
    assert!(rig.app.palette().is_none());
    let at = rig.cursor();
    rig.app.session_mut().run("cursor.to_bar", serde_json::json!({ "bar": "2" })).unwrap();
    assert!(at > 0.0 && at == rig.cursor(), "{at}");
}

#[test]
fn the_view_scrolls_by_tenths_and_the_range_is_nudged_by_the_grid() {
    let mut rig = Rig::new("moving-scroll");
    for _ in 0..6 {
        rig.key(Key::Equals, CMD);
    }
    rig.frame(vec![], NONE);
    let (before, width) = (rig.at(1.0, 0, 0.5).x, rig.app.layout().lanes.width());
    rig.app.run_menu_with("view.scroll", serde_json::json!({ "x": 1 }));
    rig.frame(vec![], NONE);
    let moved = before - rig.at(1.0, 0, 0.5).x;
    assert!((moved - 0.1 * width).abs() < 1.0, "a tenth of {width}, not {moved}");

    // The grid line after 1 s, as the arrows find it.
    rig.app.session_mut().view_mut().cursor = 1.0;
    rig.key(Key::ArrowRight, NONE);
    let line = rig.cursor();
    rig.app.session_mut().run("range.set", serde_json::json!({ "start": 1.0, "end": 2.0 })).unwrap();
    rig.app.run_menu_with("range.nudge", serde_json::json!({}));
    let (start, end) = range(&rig).unwrap();
    assert!((start - line).abs() < 1e-6 && (end - start - 1.0).abs() < 1e-6, "{start} to {end}");
    rig.app.run_menu_with("range.nudge", serde_json::json!({ "steps": -1, "edge": "end" }));
    let (again, shorter) = range(&rig).unwrap();
    assert!(again == start && shorter < end, "only the end moves: {again} to {shorter}");
    rig.app.session_mut().view_mut().range = None;
    rig.app.run_menu_with("range.nudge", serde_json::json!({}));
    assert_eq!(rig.app.message(), "there is no range to nudge");
}

#[test]
fn the_playhead_goes_to_where_the_audio_crosses_zero() {
    let mut rig = Rig::new("moving-zero");
    // The rig's sound is sin(0.05 n) at 48 kHz: it crosses zero every 63 frames or so.
    let half = std::f64::consts::PI / 0.05 / 48_000.0;
    rig.app.session_mut().view_mut().cursor = 1.0;
    rig.app.run_menu("cursor.next_zero");
    let next = rig.cursor();
    assert!(next > 1.0 && next < 1.0 + half + 1e-4, "{next}");
    assert!(((next * 48_000.0).round() * 0.05).sin().abs() < 0.05, "a frame near zero: {next}");
    rig.app.run_menu("cursor.previous_zero");
    let previous = rig.cursor();
    assert!(previous < next && previous > next - half - 1e-4, "{previous}");
    // Past the items there is no audio to cross.
    rig.app.session_mut().view_mut().cursor = 20.0;
    rig.app.run_menu("cursor.next_zero");
    assert_eq!(rig.app.message(), "no audio crosses zero after the playhead");
}

/// Each track's item cut in two at 2 s, nothing selected.
fn halves(test: &str) -> Rig {
    let mut rig = Rig::new(test);
    let session = rig.app.session_mut();
    session.run("cursor.set", serde_json::json!({ "seconds": 2.0 })).unwrap();
    session.run("select.all_items", serde_json::json!({})).unwrap();
    session.run("item.split_at_cursor", serde_json::json!({})).unwrap();
    session.view_mut().selection.items.clear();
    session.run("cursor.set", serde_json::json!({ "seconds": 0.5 })).unwrap();
    rig.frame(vec![], NONE);
    rig
}

fn selected_items(rig: &Rig) -> Vec<moody_model::ItemId> {
    rig.app.session().view().selection.items.iter().copied().collect()
}

#[test]
fn with_an_item_selected_the_arrows_go_to_the_item_beside_it_and_shift_adds_it() {
    let mut rig = halves("moving-items");
    let (one, two) = (rig.items(0), rig.items(1));
    assert_eq!((one.len(), two.len()), (2, 2));
    rig.click(rig.item_rect(0, 0).center(), NONE);
    assert_eq!(selected_items(&rig), [one[0].id]);
    let cursor = rig.cursor();
    rig.key(Key::ArrowRight, NONE);
    assert_eq!(selected_items(&rig), [one[1].id], "the next item along the track");
    rig.key(Key::ArrowRight, NONE);
    assert_eq!(selected_items(&rig), [one[1].id], "at the end of the track it stays");
    rig.key(Key::ArrowDown, NONE);
    assert_eq!(selected_items(&rig), [two[1].id], "the item below, at the same time");
    rig.key(Key::ArrowLeft, NONE);
    assert_eq!(selected_items(&rig), [two[0].id]);
    rig.key(Key::ArrowUp, NONE);
    assert_eq!(selected_items(&rig), [one[0].id]);
    // ⇧ adds the one beside instead of moving to it.
    rig.key(Key::ArrowRight, SHIFT);
    rig.key(Key::ArrowDown, SHIFT);
    let mut all = vec![one[0].id, one[1].id, two[1].id];
    all.sort();
    let mut got = selected_items(&rig);
    got.sort();
    assert_eq!(got, all);
    assert_eq!((rig.cursor(), range(&rig)), (cursor, None), "the playhead and the range stay where they were");
    // With nothing selected ← and → step the playhead again.
    rig.app.session_mut().view_mut().selection.items.clear();
    rig.key(Key::ArrowRight, NONE);
    assert!(rig.cursor() > cursor);
}

#[test]
fn the_arrows_scroll_the_item_they_go_to_into_sight() {
    let mut rig = halves("moving-items-reveal");
    rig.click(rig.item_rect(0, 0).center(), NONE);
    // Zoomed in so far that the second half is out of sight.
    let span = |rig: &Rig| {
        let l = rig.app.layout();
        (l.scroll_t, l.scroll_t + l.lanes.width() as f64 / l.pps)
    };
    while span(&rig).1 - span(&rig).0 > 1.0 {
        rig.key(Key::Equals, CMD);
    }
    assert!(span(&rig).1 < 2.0, "{:?}", span(&rig));
    rig.key(Key::ArrowRight, NONE);
    let (start, end) = span(&rig);
    assert!(start <= 2.0 && end > 2.0, "the view is {start} to {end}");
}

#[test]
fn with_automation_points_selected_left_and_right_go_to_the_point_beside_them() {
    let mut rig = halves("moving-points");
    let pan = rig.automate(0, "pan");
    for (t, v) in [(1.0, -1.0), (2.0, 1.0), (3.0, -1.0)] {
        let args = serde_json::json!({ "lane": pan.to_string(), "seconds": t, "value": v });
        rig.app.session_mut().run("automation.add_point", args).unwrap();
    }
    rig.frame(vec![], NONE);
    let row = rig.auto_row(pan).rect;
    let (from, to) = (rig.on_auto(pan, 1.5, 0.5), rig.on_auto(pan, 2.5, 0.5));
    rig.drag(pos2(from.x, row.top() + 1.0), pos2(to.x, row.bottom() - 1.0), NONE);
    assert_eq!(rig.app.auto_points_selected(pan), [1]);
    let cursor = rig.cursor();
    rig.key(Key::ArrowRight, NONE);
    assert_eq!(rig.app.auto_points_selected(pan), [2]);
    rig.key(Key::ArrowRight, NONE);
    assert_eq!(rig.app.auto_points_selected(pan), [2], "the last point stays");
    rig.key(Key::ArrowLeft, NONE);
    rig.key(Key::ArrowLeft, NONE);
    assert_eq!(rig.app.auto_points_selected(pan), [0]);
    rig.key(Key::ArrowRight, SHIFT);
    assert_eq!(rig.app.auto_points_selected(pan), [0, 1]);
    assert_eq!((rig.cursor(), rig.selected()), (cursor, 0), "the playhead stays, and no item was selected");
    // Delete still takes the points.
    rig.key(Key::Delete, NONE);
    assert_eq!(rig.auto_points(pan).len(), 1);
}
