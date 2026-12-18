//! Lanes and takes: recording over items, choosing with a swipe and an ⌥-click,
//! and working the items in lane rows as any item.

use super::*;

/// The window after a recording from 1 to 3 s over the first track's item: the item is cut
/// there and muted under the recording, which is on a second lane, and the lanes show.
fn punched(test: &str) -> Rig {
    let mut rig = Rig::new(test);
    rig.record(0, 1.0, 3.0);
    assert_eq!(rig.shape(0), [vec![(0.0, 1.0, true), (1.0, 3.0, false), (3.0, 4.0, true)], vec![(1.0, 3.0, true)]]);
    rig.wait(1.0);
    rig
}

#[test]
fn a_recording_over_an_item_lands_on_a_second_lane_and_shows_the_lanes_which_t_hides() {
    let mut rig = Rig::new("takes-record");
    let l = rig.app.layout();
    assert_eq!(l.rows_height, 2.0 * l.track_h, "one lane, no lane rows");
    rig.record(0, 1.0, 3.0);
    let names: Vec<String> = rig.tracks()[0].lanes.iter().map(|l| l.name.clone()).collect();
    assert_eq!(names, ["Take 1", "Take 2"]);
    assert_eq!(rig.heard(0), [(0.0, 1.0, 0), (1.0, 3.0, 1), (3.0, 4.0, 0)]);
    let track = rig.tracks()[0].id;
    assert!(rig.app.session().view().takes_shown.contains(&track), "a second lane shows the lanes");
    // Shown, the first track has grown by a row for each lane and an empty one, and the
    // second moved down.
    let l = rig.app.layout();
    assert_eq!(l.rows_height, 2.0 * l.track_h + 3.0 * l.sub_h, "the two lanes and one empty row");
    rig.click(rig.on_lane(2.0, 3, 0.6), NONE);
    assert_eq!(rig.app.session().view().selection.items.iter().next(), Some(&rig.items(1)[0].id));
    // Hidden, the track keeps its height: the item of the second track is where it was.
    rig.key(Key::T, NONE);
    assert!(rig.app.session().view().takes_shown.is_empty());
    assert_eq!(rig.app.layout().rows_height, 2.0 * rig.app.layout().track_h);
    rig.wait(1.0);
    rig.click(rig.at(2.0, 1, 0.6), NONE);
    assert_eq!(rig.app.session().view().selection.items.iter().next(), Some(&rig.items(1)[0].id));
    // The control in the header shows one track's lanes.
    rig.click(rig.head(0).takes.unwrap().center(), NONE);
    assert!(rig.app.session().view().takes_shown.contains(&track));
    // A recording beside what is there adds no lane.
    rig.record(1, 5.0, 6.0);
    assert_eq!(rig.tracks()[1].lanes.len(), 1);
}

#[test]
fn a_swipe_makes_the_lane_play_over_the_stretch_as_one_undo_step() {
    let mut rig = punched("takes-swipe");
    let before = rig.shape(0);
    // The first lane again in the middle of the take, snapped to the eighth-note grid.
    rig.swipe(rig.on_lane(1.6, 0, 0.5), rig.on_lane(2.4, 0, 0.5));
    assert_eq!(rig.heard(0), [(0.0, 1.0, 0), (1.0, 1.5, 1), (1.5, 2.5, 0), (2.5, 3.0, 1), (3.0, 4.0, 0)]);
    assert_eq!(rig.shape(0)[1], [(1.0, 1.5, true), (1.5, 2.5, false), (2.5, 3.0, true)], "every lane is cut at its ends");
    assert_eq!(rig.app.session().undo_title(), Some("Play lane over a stretch"));
    rig.key(Key::Z, CMD);
    assert_eq!(rig.shape(0), before);
    assert_eq!(rig.app.session().undo_title(), Some("Record"), "the swipe was a single step");
    // A swipe on the take reaches no further than its audio: it begins at 1 s.
    rig.swipe(rig.on_lane(0.5, 1, 0.5), rig.on_lane(1.5, 1, 0.5));
    assert_eq!(rig.shape(0), before);
    // And one across empty space chooses nothing and is no undo step.
    let revision = rig.app.session().revision();
    rig.swipe(rig.on_lane(5.0, 1, 0.5), rig.on_lane(6.0, 1, 0.5));
    assert_eq!((rig.shape(0), rig.app.session().revision()), (before, revision));
}

#[test]
fn a_sideways_drag_of_a_take_swipes_the_comp_and_moves_no_audio() {
    let mut rig = punched("select-swipe");
    let before = rig.app.session().project().clone();
    // Where each lane's audio lies in time: a swipe cuts items and moves none.
    let audio = |rig: &Rig| -> Vec<Vec<i64>> {
        let lanes = rig.tracks()[0].lanes.iter();
        let lie = |i: &Item| ((i.start - i.offset().unwrap()) * 1e6).round() as i64;
        lanes.map(|l| l.items.iter().map(lie).collect::<std::collections::BTreeSet<_>>().into_iter().collect()).collect()
    };
    let lay = audio(&rig);
    // A recording leaves its take selected.
    rig.click(rig.at(8.0, 0, 0.5), NONE);
    rig.wait(1.0);
    // 40 points along the muted piece under the take, from 1.5 s: the first lane plays there.
    let from = rig.on_lane(1.5, 0, 0.6);
    rig.drag(from, from + vec2(40.0, 0.0), CMD);
    let us = |t: f64| (t * 1e6).round() / 1e6;
    let end = us(1.5 + 40.0 / rig.app.layout().pps);
    assert_eq!(rig.heard(0), [(0.0, 1.0, 0), (1.0, 1.5, 1), (1.5, end, 0), (end, 3.0, 1), (3.0, 4.0, 0)]);
    assert_eq!(rig.app.session().undo_title(), Some("Play lane over a stretch"));
    assert_eq!(audio(&rig), lay, "no audio has moved");
    assert_eq!(rig.selected(), 0, "and a swipe selects nothing");
    rig.key(Key::Z, CMD);
    assert_eq!(rig.app.session().project(), &before, "one undo step");
    // Snapped without ⌘.
    rig.wait(1.0);
    rig.drag(rig.on_lane(1.6, 0, 0.6), rig.on_lane(2.4, 0, 0.6), NONE);
    assert_eq!(rig.heard(0), [(0.0, 1.0, 0), (1.0, 1.5, 1), (1.5, 2.5, 0), (2.5, 3.0, 1), (3.0, 4.0, 0)]);
}

#[test]
fn a_drag_of_a_take_up_or_down_lifts_it_and_leaves_the_comp() {
    let mut rig = punched("select-lift");
    let (take, before, heard) = (rig.lane_item(1), rig.app.session().project().clone(), rig.heard(0));
    // 30 points down from the take: onto the empty row, a lane of its own.
    let from = rig.on_lane(2.0, 2, 0.0) - vec2(0.0, 10.0);
    rig.drag(from, from + vec2(0.0, 30.0), NONE);
    assert_eq!(rig.app.session().undo_title(), Some("Move item to lane"));
    assert_ne!(rig.tracks()[0].lanes[1].id, before.all_tracks()[0].lanes[1].id, "it is on a new lane");
    assert_eq!(rig.lane_item(1).start, take.start);
    assert_eq!(rig.heard(0), heard, "the comp is as it was");
    rig.key(Key::Z, CMD);
    assert_eq!(rig.app.session().project(), &before, "one undo step");
    // Once lifted it does not change its mind: brought back level and 60 points along, it
    // has moved in time and nothing was swiped.
    rig.wait(1.0);
    let from = rig.on_lane(2.0, 1, 0.6);
    rig.press(from, NONE);
    rig.move_to(from + vec2(0.0, 10.0), NONE);
    rig.move_to(from + vec2(60.0, 0.0), NONE);
    rig.release(from + vec2(60.0, 0.0), NONE);
    assert_eq!(rig.lane_item(1).start, 2.0);
    assert_eq!(rig.app.session().undo_title(), Some("Move item to lane"));
    // Under 6 points nothing is decided, and let go there it was a click.
    rig.key(Key::Z, CMD);
    rig.wait(1.0);
    rig.drag(from, from + vec2(5.0, 0.0), NONE);
    assert_eq!(rig.app.session().project(), &before);
    assert_eq!(rig.selected_items(), [take.id].into());
}

#[test]
fn a_swipe_there_and_back_leaves_the_lanes_as_they_were() {
    let mut rig = punched("takes-swipe-back");
    let before = rig.shape(0);
    rig.swipe(rig.on_lane(1.6, 0, 0.5), rig.on_lane(2.4, 0, 0.5));
    rig.swipe(rig.on_lane(1.6, 1, 0.5), rig.on_lane(2.4, 1, 0.5));
    assert_eq!(rig.shape(0), before, "the cuts that say nothing healed");
}

#[test]
fn an_option_click_on_a_piece_makes_it_play_and_beside_one_places_the_playhead() {
    let mut rig = punched("takes-click");
    rig.click(rig.on_lane(2.0, 0, 0.5), ALT);
    assert_eq!(rig.heard(0), [(0.0, 1.0, 0), (1.0, 3.0, 0), (3.0, 4.0, 0)]);
    assert_eq!(rig.shape(0)[1], [(1.0, 3.0, false)], "what played there is muted");
    assert_eq!(rig.app.session().undo_title(), Some("Play this take"));
    // Again on the piece, which plays now: it is glued to the pieces beside it.
    rig.wait(1.0);
    rig.click(rig.on_lane(2.0, 0, 0.5), ALT);
    assert_eq!(rig.shape(0)[0], [(0.0, 4.0, true)]);
    rig.wait(1.0);
    rig.click(rig.on_lane(6.0, 1, 0.5), egui::Modifiers { alt: true, ..CMD });
    assert!((rig.cursor() - 6.0).abs() < 1e-3, "{}", rig.cursor());
    // An ⌥-swipe from beside the second take, over its start: it plays from there.
    rig.wait(1.0);
    rig.swipe_beside(rig.on_lane(0.5, 1, 0.5), rig.on_lane(2.0, 1, 0.5));
    assert_eq!(rig.heard(0)[1], (1.0, 2.0, 1), "{:?}", rig.heard(0));
}

#[test]
fn double_clicking_a_lane_name_renames_it_and_its_button_hears_it_alone() {
    let mut rig = punched("takes-rename");
    let name = rig.in_take_head(1, "Take 2");
    rig.click(name, NONE);
    rig.click(name, NONE);
    assert_eq!(rig.app.renaming(), Some("Take 2"));
    rig.key(Key::Backspace, CMD);
    rig.text("Best");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.tracks()[0].lanes[1].name, "Best");
    assert_eq!(rig.app.session().undo_title(), Some("Rename lane"));
    // The first lane is a lane like any other: it has a name of its own to edit.
    let first = rig.in_take_head(0, "Take 1");
    rig.wait(1.0);
    rig.click(first, NONE);
    rig.click(first, NONE);
    assert_eq!(rig.app.renaming(), Some("Take 1"));
    rig.key(Key::Escape, NONE);
    // The button at the right of the row's header hears the lane alone.
    rig.click(rig.in_take_head(1, "S"), NONE);
    assert_eq!(rig.app.session().view().audition, Some(rig.tracks()[0].lanes[1].id));
    rig.click(rig.in_take_head(1, "S"), NONE);
    assert_eq!(rig.app.session().view().audition, None);
    let texts = rig.texts_in(rig.take_head(1));
    assert!(!texts.contains(&"M".to_string()), "a lane has no mute of its own: {texts:?}");
}

#[test]
fn the_edges_of_items_in_lane_rows_trim_them_in_both_directions_as_one_step() {
    let mut rig = punched("takes-trim");
    let (first, take) = (rig.shape(0)[0].clone(), rig.lane_item(1));
    // Left edge outwards, into the pre-roll behind it: the audio stays where it is.
    rig.drag(rig.edge(1.0, false, 1), rig.edge(0.5, false, 1), NONE);
    let trimmed = rig.lane_item(1);
    assert_eq!((trimmed.start, trimmed.len, trimmed.offset().unwrap()), (0.5, 2.5, 0.5));
    assert_eq!(rig.app.session().undo_title(), Some("Trim items"));
    assert_eq!(rig.shape(0)[0], first, "a trim is the item's own: the other lane is as it was");
    // The two play together now from 0.5 to 1 s: a crossfade over the overlap.
    let heard = rig.tracks()[0].played(None);
    assert!((heard[0].item.fade_out.len - 0.5).abs() < 1e-9 && (heard[1].item.fade_in.len - 0.5).abs() < 1e-9);
    // Right edge outwards, then in.
    rig.drag(rig.edge(3.0, true, 1), rig.edge(4.0, true, 1), NONE);
    assert_eq!(rig.lane_item(1).end(), 4.0);
    rig.drag(rig.edge(4.0, true, 1), rig.edge(2.0, true, 1), NONE);
    assert_eq!((rig.lane_item(1).start, rig.lane_item(1).end()), (0.5, 2.0));
    // No further than the source reaches (10 s from the start of the file), nor before it.
    rig.drag(rig.edge(0.5, false, 1), rig.edge(0.0, false, 1), NONE);
    assert_eq!(rig.lane_item(1).start, 0.0);
    rig.drag(rig.edge(0.0, false, 1), rig.on_lane(0.0, 1, 0.5) + vec2(-1.0, 0.0), NONE);
    rig.drag(rig.edge(2.0, true, 1), rig.edge(20.0, true, 1), NONE);
    assert_eq!(rig.lane_item(1).end(), 10.0);
    // One undo step each; the first brings the item back as it was recorded.
    for _ in 0..5 {
        rig.key(Key::Z, CMD);
    }
    assert_eq!(rig.lane_item(1), take);
    assert_eq!(rig.app.session().undo_title(), Some("Record"));
    // A muted piece trims the same way, in its own row.
    rig.drag(rig.edge(3.0, true, 0), rig.edge(2.5, true, 0), NONE);
    assert_eq!(rig.shape(0)[0][1], (1.0, 2.5, false));
}

#[test]
fn items_in_lane_rows_have_fade_and_gain_handles() {
    let mut rig = punched("takes-handles");
    let take = rig.lane_item(1);
    let pps = rig.app.layout().pps as f32;
    let title = rig.app.session().undo_title().map(str::to_string);
    // The fade-in handle, in the top left corner of the item.
    let corner = rig.on_lane(1.0, 1, 0.0) + vec2(3.0, 5.0);
    rig.drag(corner, corner + vec2(30.0, 0.0), NONE);
    assert!((rig.lane_item(1).fade_in.len - (30.0 / pps) as f64).abs() < 1e-3, "{:?}", rig.lane_item(1).fade_in);
    assert_eq!(rig.app.session().undo_title(), Some("Set fade in"));
    rig.key(Key::Z, CMD);
    assert_eq!((rig.lane_item(1), rig.app.session().undo_title().map(str::to_string)), (take.clone(), title.clone()));
    // The fade-out handle too.
    let corner = rig.on_lane(3.0, 1, 0.0) + vec2(-3.0, 5.0);
    rig.drag(corner, corner - vec2(30.0, 0.0), NONE);
    assert!(rig.lane_item(1).fade_out.len > 0.1);
    rig.key(Key::Z, CMD);
    assert_eq!(rig.lane_item(1), take);
    // The gain handle: up is louder, a tenth of a decibel a point. The level is the piece's.
    let top = rig.on_lane(2.0, 1, 0.0) + vec2(0.0, 5.0);
    rig.drag(top, top - vec2(0.0, 30.0), NONE);
    assert!((rig.lane_item(1).gain_db - take.gain_db - 3.0).abs() < 1e-6, "{}", rig.lane_item(1).gain_db);
    assert_eq!(rig.app.session().undo_title(), Some("Adjust item gain"));
    rig.key(Key::Z, CMD);
    assert_eq!((rig.lane_item(1), rig.app.session().undo_title().map(str::to_string)), (take, title));
}

#[test]
fn a_click_selects_the_take_in_its_lane_row_and_the_piece_that_plays_in_the_tracks_row() {
    let mut rig = punched("takes-select");
    let take = rig.lane_item(1);
    rig.click(rig.at(8.0, 0, 0.5), NONE);
    assert_eq!(rig.selected(), 0);
    rig.wait(1.0);
    rig.click(rig.on_lane(2.0, 1, 0.6), NONE);
    assert_eq!(rig.app.session().view().selection.items, [take.id].into());
    assert_eq!(rig.lane_item(1), take, "a click moves nothing");
    // The muted piece under it, in its own row.
    let under = rig.tracks()[0].lanes[0].items[1].id;
    rig.wait(1.0);
    rig.click(rig.on_lane(2.0, 0, 0.6), NONE);
    assert_eq!(rig.app.session().view().selection.items, [under].into());
    // The track's own row shows what plays: a click there takes the piece that plays.
    rig.wait(1.0);
    rig.click(rig.at(2.0, 0, 0.6), NONE);
    assert_eq!(rig.app.session().view().selection.items, [take.id].into());
    let first = rig.tracks()[0].lanes[0].items[0].id;
    rig.wait(1.0);
    rig.click(rig.at(0.5, 0, 0.6), NONE);
    assert_eq!(rig.app.session().view().selection.items, [first].into());
    // `M` mutes it: nothing comes up to fill the gap. Again, and it plays where it lies.
    rig.wait(1.0);
    rig.click(rig.on_lane(2.0, 0, 0.6), NONE);
    rig.key(Key::M, NONE);
    assert_eq!(rig.heard(0), [(0.0, 1.0, 0), (1.0, 3.0, 0), (3.0, 4.0, 0)], "the muted piece is unmuted and plays");
    assert!(rig.lane_item(1).mute, "and the take it lay under does not");
}

#[test]
fn cmd_click_toggles_a_take_in_the_selection_and_a_lifted_cmd_drag_moves_it_off_the_grid() {
    let mut rig = punched("cmd-click-take");
    let take = rig.lane_item(1).id;
    // A recording leaves its take selected.
    rig.click(rig.at(8.0, 0, 0.5), NONE);
    assert_eq!(rig.selected(), 0);
    rig.click(rig.on_lane(2.0, 1, 0.6), CMD);
    assert_eq!(rig.app.session().view().selection.items, [take].into());
    rig.wait(1.0);
    rig.click(rig.on_lane(2.0, 1, 0.6), CMD);
    assert!(rig.app.session().view().selection.items.is_empty());
    // A ⌘ drag of a take, once lifted, moves it off the grid and leaves it selected.
    let pps = rig.app.layout().pps;
    rig.wait(1.0);
    rig.carry(rig.on_lane(2.0, 1, 0.6), rig.on_lane(2.0, 1, 0.6) + vec2(30.0, 0.0), CMD);
    assert!((rig.lane_item(1).start - (1.0 + 30.0 / pps)).abs() < 1e-9);
    assert_eq!(rig.app.session().view().selection.items, [take].into());
}

#[test]
fn shift_click_toggles_a_take_at_the_press_and_a_plain_draw_click_beside_one_places_the_playhead_on_the_grid() {
    let mut rig = punched("shift-click-take");
    let take = rig.lane_item(1).id;
    rig.click(rig.at(8.0, 0, 0.5), NONE);
    assert_eq!(rig.selected(), 0);
    rig.click(rig.on_lane(2.0, 1, 0.6), SHIFT);
    assert_eq!(rig.selected_items(), [take].into());
    rig.wait(1.0);
    rig.click(rig.on_lane(2.0, 1, 0.6), SHIFT);
    assert_eq!(rig.selected(), 0);
    // Beside the takes the Draw tool has nothing to choose: the playhead goes there, snapped.
    rig.key(Key::Num7, NONE);
    let pps = rig.app.layout().pps;
    rig.click(rig.on_lane(6.0, 1, 0.5) + vec2(0.02 * pps as f32, 0.0), NONE);
    assert!((rig.cursor() - 6.0).abs() < 1e-3, "{}", rig.cursor());
    assert_eq!(rig.selected(), 0);
    rig.key(Key::Num1, NONE);
}

#[test]
fn the_band_touches_every_take_under_the_top_row_and_the_items_of_the_lane_rows_it_crosses() {
    let mut rig = punched("rubber-band-takes");
    let take = rig.lane_item(1).id;
    let pieces: Vec<ItemId> = rig.tracks()[0].lanes[0].items.iter().map(|i| i.id).collect();
    let (first, under, last) = (pieces[0], pieces[1], pieces[2]);
    // Across the top row only, from empty space back to 0.5 s: what lies there in every
    // take, the muted piece under the take too, so that a delete clears them all.
    rig.drag(rig.at(8.0, 0, 0.2), rig.at(0.5, 0, 0.8), NONE);
    assert_eq!(rig.app.session().view().selection.items, [first, under, take, last].into());
    // From 3.5 s on: only the last piece lies there.
    rig.wait(1.0);
    rig.drag(rig.at(8.0, 0, 0.2), rig.at(3.5, 0, 0.8), NONE);
    assert_eq!(rig.app.session().view().selection.items, [last].into());
    // From 2 s on, the take and the piece under it, and a delete takes every take there.
    rig.wait(1.0);
    rig.drag(rig.at(8.0, 0, 0.2), rig.at(2.0, 0, 0.8), NONE);
    assert_eq!(rig.app.session().view().selection.items, [under, take, last].into());
    rig.key(Key::Delete, NONE);
    assert_eq!(rig.shape(0), [vec![(0.0, 1.0, true)]]);
    rig.key(Key::Z, CMD);
    // Only the first lane's row, back to 1.5 s: the muted piece too, and not the take.
    rig.wait(1.0);
    rig.drag(rig.on_lane(8.0, 0, 0.2), rig.on_lane(1.5, 0, 0.8), NONE);
    assert_eq!(rig.app.session().view().selection.items, [under, last].into());
}

#[test]
fn a_drag_in_a_lane_row_moves_the_item_to_another_lane_and_a_lane_left_empty_goes() {
    let mut rig = punched("takes-move-item");
    let (take, start) = (rig.lane_item(1), rig.app.session().project().clone());
    // A muted piece dragged to the empty row gets a lane of its own; nothing is heard differently.
    let heard = rig.heard(0);
    rig.drag(rig.on_lane(2.0, 0, 0.6), rig.on_lane(2.0, 2, 0.6) + vec2(5.0, 0.0), NONE);
    assert_eq!(rig.shape(0), [vec![(0.0, 1.0, true), (3.0, 4.0, true)], vec![(1.0, 3.0, true)], vec![(1.0, 3.0, false)]]);
    assert_eq!(rig.heard(0).iter().map(|h| (h.0, h.1)).collect::<Vec<_>>(), heard.iter().map(|h| (h.0, h.1)).collect::<Vec<_>>());
    assert_eq!(rig.app.session().undo_title(), Some("Move item to lane"));
    // The take straight up to the first lane, a little sideways: it stays in time, and the
    // lane it left empty goes.
    rig.wait(1.0);
    rig.drag(rig.on_lane(2.0, 1, 0.6), rig.on_lane(2.0, 0, 0.6) + vec2(5.0, 0.0), NONE);
    assert_eq!(rig.shape(0), [vec![(0.0, 1.0, true), (1.0, 3.0, true), (3.0, 4.0, true)], vec![(1.0, 3.0, false)]]);
    assert_eq!(rig.app.session().view().selection.items, [take.id].into());
    rig.key(Key::Z, CMD);
    rig.key(Key::Z, CMD);
    assert_eq!(rig.app.session().project(), &start, "one undo step each");
    // Onto the first lane and a second later, snapped: it plays where it lands, and what
    // played there is cut and muted.
    rig.wait(1.0);
    rig.carry(rig.on_lane(2.0, 1, 0.6), rig.on_lane(3.05, 0, 0.6), NONE);
    assert!(rig.tracks()[0].lanes[0].items.iter().any(|i| i.id == take.id && i.start == 2.0));
    assert_eq!(rig.heard(0), [(0.0, 1.0, 0), (2.0, 4.0, 0)]);
    assert_eq!(rig.tracks()[0].lanes.len(), 1);
}

#[test]
fn dropping_a_take_on_the_empty_row_makes_a_new_lane_for_it_in_one_undo_step() {
    let mut rig = punched("takes-drop-new-lane");
    let (take, before) = (rig.lane_item(1), rig.app.session().project().clone());
    rig.drag(rig.on_lane(2.0, 1, 0.6), rig.on_lane(2.0, 2, 0.6), NONE);
    let t = rig.tracks()[0];
    assert_eq!(t.lanes.len(), 2, "one lane is added, and the one left empty goes");
    assert_ne!(t.lanes[1].id, before.all_tracks()[0].lanes[1].id);
    assert_eq!(t.lanes[1].items.iter().map(|i| (i.id, i.start)).collect::<Vec<_>>(), [(take.id, take.start)]);
    assert_eq!(rig.heard(0), [(0.0, 1.0, 0), (1.0, 3.0, 1), (3.0, 4.0, 0)], "heard as before");
    // The row under the new lane is empty again, ready for the next.
    assert_eq!(rig.app.layout().rows_height, 2.0 * rig.app.layout().track_h + 3.0 * rig.app.layout().sub_h);
    assert_eq!(rig.app.session().undo_title(), Some("Move item to lane"));
    rig.key(Key::Z, CMD);
    assert_eq!(rig.app.session().project(), &before);
    // A swipe with the Draw tool on the empty row changes nothing.
    rig.swipe(rig.on_lane(1.2, 2, 0.5), rig.on_lane(2.8, 2, 0.5));
    assert_eq!(rig.app.session().project(), &before);
}

#[test]
fn option_cuts_every_take_in_the_track_s_own_row_and_g_joins_a_take_again() {
    let mut rig = punched("take-split-glue");
    let lane = |rig: &Rig| rig.tracks()[0].lanes[1].items.len();
    // In the track's own row `⌥` cuts every take there, at one point, and the later pieces
    // stay selected.
    rig.move_to(rig.at(2.0, 0, 0.5), ALT);
    assert_eq!(rig.app.layout().split, Some(2.0), "the line shows where all takes are cut");
    let l = rig.app.layout();
    let below = rig.on_lane(2.0, 1, 1.0).y;
    rig.look_at(
        "split-line-over-takes",
        egui::Rect::from_min_max(
            pos2(rig.at(1.5, 0, 0.0).x, rig.at(2.0, 0, 0.0).y),
            pos2(rig.at(2.5, 0, 0.0).x, below + l.sub_h),
        ),
    );
    rig.click(rig.at(2.0, 0, 0.5), ALT);
    assert_eq!(lane(&rig), 2, "split in the top row");
    assert_eq!(rig.tracks()[0].lanes[0].items.len(), 4, "the muted piece under it is cut too");
    assert_eq!(
        rig.shape(0),
        [
            vec![(0.0, 1.0, true), (1.0, 2.0, false), (2.0, 3.0, false), (3.0, 4.0, true)],
            vec![(1.0, 2.0, true), (2.0, 3.0, true)]
        ]
    );
    let later: std::collections::BTreeSet<ItemId> = rig.tracks()[0].items().filter(|i| i.start == 2.0).map(|i| i.id).collect();
    assert_eq!(rig.selected_items(), later);
    // The two pieces of the take, selected in its lane row, are glued by G.
    rig.move_to(rig.on_lane(1.5, 1, 0.6), NONE);
    rig.wait(1.0);
    rig.click(rig.on_lane(1.5, 1, 0.6), NONE);
    rig.wait(1.0);
    rig.click(rig.on_lane(2.5, 1, 0.6), SHIFT);
    rig.key(Key::G, NONE);
    assert_eq!(lane(&rig), 1, "glued in the lane row");
}

#[test]
fn an_alt_drag_of_a_take_copies_it_to_another_lane_or_a_new_one() {
    let mut rig = punched("take-copy");
    let (take, start) = (rig.lane_item(1), rig.app.session().project().clone());
    // On the empty row under the last lane: a lane of its own, the original stays where it
    // is, muted under its copy, which plays.
    rig.drag(rig.on_lane(2.0, 1, 0.6), rig.on_lane(2.0, 2, 0.6) + vec2(5.0, 0.0), ALT);
    let t = rig.tracks()[0];
    assert_eq!(t.lanes.len(), 3);
    assert_eq!(t.lanes[1].items, [Item { mute: true, ..take.clone() }]);
    let copy = t.lanes[2].items[0].clone();
    assert_eq!((copy.start, copy.len, copy.mute), (take.start, take.len, false));
    assert_eq!(rig.app.session().view().selection.items, [copy.id].into(), "the copy is selected");
    assert_eq!(rig.app.session().undo_title(), Some("Copy item to lane"));
    rig.key(Key::Z, CMD);
    assert_eq!(rig.app.session().project(), &start, "one undo step");
    // Without ⌥ the same drag moves it.
    rig.wait(1.0);
    rig.drag(rig.on_lane(2.0, 1, 0.6), rig.on_lane(2.0, 2, 0.6) + vec2(5.0, 0.0), NONE);
    assert_eq!(rig.app.session().undo_title(), Some("Move item to lane"));
}

#[test]
fn a_ctrl_drag_of_a_take_in_its_lane_slips_its_content_and_leaves_it_where_it_is() {
    let mut rig = punched("take-slip");
    // Cut short first, so that there is audio to slip.
    let id = rig.lane_item(1).id;
    let session = rig.app.session_mut();
    session.view_mut().selection.items = [id].into();
    session.run("item.trim_by", serde_json::json!({ "end": -1.0 })).unwrap();
    rig.wait(1.0);
    let before = rig.lane_item(1);
    let at = rig.on_lane(1.5, 1, 0.6);
    // Down a lane too: with ⌃ the take changes neither its lane nor its place.
    rig.drag(at, rig.on_lane(1.5, 2, 0.6) - vec2(40.0, 0.0), CTRL);
    let after = rig.lane_item(1);
    assert_eq!(rig.tracks()[0].lanes.len(), 2, "no lane is made");
    assert_eq!((after.start, after.len), (before.start, before.len));
    assert!(after.offset() != before.offset(), "the content slipped");
    assert_eq!(rig.undo_title(), Some("Slip item contents".into()));
    assert!(rig.app.context_menu().is_none(), "a drag is not a click");
}

#[test]
fn a_take_dragged_to_another_tracks_lanes_or_own_row_moves_there_and_plays() {
    let mut rig = two_with_takes("take-to-track");
    let (take, start) = (rig.lane_item(1), rig.app.session().project().clone());
    let theirs = rig.tracks()[1].lanes[1].items.len();
    // Onto the second lane of the second track.
    let to = in_lane_of(&rig, 2.0, 1, 1, 0.6) + vec2(5.0, 0.0);
    rig.drag(rig.on_lane(2.0, 1, 0.6), to, NONE);
    let t = rig.tracks();
    assert_eq!(t[0].lanes.len(), 1, "the lane it left empty goes");
    assert_eq!(t[1].lanes[1].items.len(), theirs + 1);
    assert!(t[1].lanes[1].items.iter().any(|i| i.id == take.id && i.start == take.start && !i.mute));
    assert_eq!(rig.app.session().undo_title(), Some("Move item to lane"));
    rig.key(Key::Z, CMD);
    assert_eq!(rig.app.session().project(), &start);

    // Onto the empty row under the lanes of the second track: a lane of its own there.
    rig.wait(1.0);
    let rows = rig.tracks()[1].lanes.len();
    rig.drag(rig.on_lane(2.0, 1, 0.6), in_lane_of(&rig, 2.0, 1, rows, 0.5) + vec2(5.0, 0.0), NONE);
    assert_eq!(rig.tracks()[1].lanes.len(), rows + 1);
    assert_eq!(rig.tracks()[1].lanes[rows].items[0].id, take.id);
    rig.key(Key::Z, CMD);

    // Onto the second track's own row: it lands as a recording does, on the first lane
    // free there, which is a new one, and what played there is muted.
    rig.wait(1.0);
    rig.drag(rig.on_lane(2.0, 1, 0.6), rig.at(2.0, 1, 0.5) + vec2(5.0, 0.0), NONE);
    let t = rig.tracks();
    assert_eq!(t[1].lanes[2].items.iter().map(|i| (i.id, i.mute)).collect::<Vec<_>>(), [(take.id, false)]);
    assert_eq!(rig.heard(1), [(0.0, 1.0, 0), (1.0, 3.0, 2), (3.0, 4.0, 0)]);
    assert_eq!(t[0].lanes.len(), 1);
}

#[test]
fn the_line_between_two_pieces_in_the_tracks_row_moves_the_cut_as_one_step_and_escape_cancels() {
    let mut rig = punched("takes-cut");
    let before = rig.app.session().project().clone();
    let cut = rig.at(1.0, 0, 0.5);
    // Both pieces are trimmed, and the muted piece cut at the same place follows.
    rig.drag(cut, rig.at(1.5, 0, 0.5), NONE);
    assert_eq!(rig.shape(0), [vec![(0.0, 1.5, true), (1.5, 3.0, false), (3.0, 4.0, true)], vec![(1.5, 3.0, true)]]);
    assert_eq!(rig.app.session().undo_title(), Some("Move cut"));
    assert_eq!(rig.lane_item(1).offset(), Some(1.5), "no audio moves");
    rig.key(Key::Z, CMD);
    assert_eq!(rig.app.session().project(), &before, "one undo step");
    // From a point or two beside the line too, and off the grid with ⌘.
    rig.wait(1.0);
    let pps = rig.app.layout().pps;
    rig.drag(cut + vec2(3.0, 0.0), cut + vec2(3.0 - 20.0, 0.0), CMD);
    assert!((rig.lane_item(1).start - (1.0 - 20.0 / pps)).abs() < 1e-9, "{}", rig.lane_item(1).start);
    rig.key(Key::Z, CMD);
    // Escape in the middle of the drag puts the cut back, and the drag does not start again.
    rig.wait(1.0);
    rig.press(cut, NONE);
    rig.move_to(rig.at(1.5, 0, 0.5), NONE);
    assert_eq!(rig.lane_item(1).start, 1.5, "the drag is seen while it goes");
    rig.key(Key::Escape, NONE);
    rig.move_to(rig.at(1.6, 0, 0.5), NONE);
    rig.release(rig.at(1.6, 0, 0.5), NONE);
    assert_eq!(rig.app.session().project(), &before);
    // In a lane's own row the same edge trims that piece alone.
    rig.wait(1.0);
    rig.drag(rig.edge(1.0, false, 1), rig.edge(1.0, false, 1) + vec2(30.0, 0.0), NONE);
    assert_eq!(rig.shape(0), [vec![(0.0, 1.0, true), (1.0, 3.0, false), (3.0, 4.0, true)], vec![(1.5, 3.0, true)]]);
}

#[test]
fn an_alt_drag_away_from_a_cut_makes_a_crossfade_whose_shape_a_double_click_cycles() {
    let mut rig = punched("takes-cut-fade");
    let cut = rig.at(1.0, 0, 0.5);
    let pps = rig.app.layout().pps;
    rig.drag(cut, cut + vec2(6.0, 0.0), ALT);
    let found = rig.tracks()[0].cuts()[0];
    assert!((found.at - 1.0).abs() < 1e-9 && (found.fade - 12.0 / pps).abs() < 1e-9, "{found:?}");
    assert_eq!(rig.app.session().undo_title(), Some("Set crossfade at cut"));
    // Both pieces reach half of it past the cut; the muted piece beneath is left as it was.
    let half = 6.0 / pps;
    assert_eq!(rig.shape(0)[0][1], (1.0, 3.0, false));
    assert!((rig.lane_item(1).start - (1.0 - half)).abs() < 1e-9);
    assert_eq!(rig.lane_item(1).fade_in.shape, FadeShape::EqualPower);
    // A double click anywhere on it takes its shape round, as on any crossfade (D-3).
    rig.wait(1.0);
    rig.double_click(cut + vec2(2.0, 0.0));
    assert_eq!(rig.app.session().undo_title(), Some("Set crossfade shape"));
    assert_eq!(
        (rig.lane_item(1).fade_in.shape, rig.tracks()[0].lanes[0].items[0].fade_out.shape),
        (FadeShape::Linear, FadeShape::Linear)
    );
    // A plain drag on the crossfade moves the cut, and the crossfade with it.
    rig.wait(1.0);
    rig.drag(cut, rig.at(1.5, 0, 0.5), NONE);
    let found = rig.tracks()[0].cuts()[0];
    assert!((found.at - 1.5).abs() < 1e-9 && (found.fade - 12.0 / pps).abs() < 1e-9, "{found:?}");
    // `⌥`-drag back to the cut takes the crossfade out again.
    rig.wait(1.0);
    let cut = rig.at(1.5, 0, 0.5);
    rig.press(cut, ALT);
    rig.move_to(cut + vec2(10.0, 0.0), ALT);
    rig.move_to(cut, ALT);
    rig.release(cut, ALT);
    assert_eq!(rig.tracks()[0].cuts()[0].fade, 0.0);
    // So does an `⌥`-double-click on the crossfade.
    rig.wait(1.0);
    rig.drag(cut, cut + vec2(6.0, 0.0), ALT);
    assert!(rig.tracks()[0].cuts()[0].fade > 0.0);
    rig.wait(1.0);
    rig.click(cut, ALT);
    rig.click(cut, ALT);
    let found = rig.tracks()[0].cuts()[0];
    assert!((found.at - 1.5).abs() < 1e-9 && found.fade == 0.0, "{found:?}");
}

#[test]
fn pieces_on_a_track_with_takes_are_not_named_over_their_waveform() {
    let rig = punched("takes-no-names");
    let row = rig.row_rect(0).with_min_x(rig.app.layout().lanes.left());
    assert_eq!(rig.texts_in(row), Vec::<String>::new());
}

#[test]
fn alt_click_on_a_piece_in_a_lane_row_chooses_it_and_on_one_that_plays_glues_it() {
    let mut rig = punched("takes-alt-click");
    let alt_click = |rig: &mut Rig| {
        let pos = rig.on_lane(2.0, 0, 0.6);
        rig.wait(1.0);
        rig.click(pos, ALT);
    };
    // A plain double click chooses nothing.
    rig.double_click(rig.on_lane(2.0, 0, 0.6));
    assert_eq!(rig.heard(0), [(0.0, 1.0, 0), (1.0, 3.0, 1), (3.0, 4.0, 0)]);
    // The muted piece of the first lane: it plays over its own length.
    alt_click(&mut rig);
    assert_eq!(rig.heard(0), [(0.0, 1.0, 0), (1.0, 3.0, 0), (3.0, 4.0, 0)]);
    assert_eq!(rig.app.session().undo_title(), Some("Play this take"));
    assert_eq!(rig.tracks()[0].lanes[0].items.len(), 3, "and is not glued by that");
    // Again, now that it plays: it is glued to its neighbours that carry on.
    alt_click(&mut rig);
    assert_eq!(rig.shape(0), [vec![(0.0, 4.0, true)], vec![(1.0, 3.0, false)]]);
}

#[test]
fn where_nothing_plays_the_muted_piece_beneath_shows_dim_on_the_row_and_is_selected_and_unmuted_there() {
    let mut rig = punched("takes-dim");
    let (take, under) = (rig.lane_item(1).id, rig.tracks()[0].lanes[0].items[1].id);
    rig.click(rig.on_lane(2.0, 1, 0.6), NONE);
    rig.key(Key::M, NONE);
    assert_eq!(rig.heard(0), [(0.0, 1.0, 0), (3.0, 4.0, 0)], "nothing comes up to fill the gap");
    // The row shows the first lane's piece there (unnamed, as every piece of a track with
    // takes is): a click on it finds that one.
    rig.wait(1.0);
    rig.click(rig.at(2.0, 0, 0.5), NONE);
    assert_eq!(rig.selected_items(), [under].into());
    // A rubber band over the row takes it too, with the muted take over it.
    rig.wait(1.0);
    rig.drag(rig.at(8.0, 0, 0.2), rig.at(1.5, 0, 0.8), NONE);
    assert!(rig.selected_items().contains(&under) && rig.selected_items().contains(&take));
    // `M` makes it play.
    rig.wait(1.0);
    rig.click(rig.at(2.0, 0, 0.5), NONE);
    rig.key(Key::M, NONE);
    assert_eq!(rig.heard(0), [(0.0, 1.0, 0), (1.0, 3.0, 0), (3.0, 4.0, 0)]);
    // With the lanes hidden it is the same row.
    rig.key(Key::Z, CMD);
    rig.key(Key::T, NONE);
    rig.wait(1.0);
    rig.click(rig.at(2.0, 0, 0.5), NONE);
    assert_eq!(rig.selected_items(), [under].into());
}

#[test]
fn cmd_a_takes_everything_on_the_selected_track_and_a_level_drag_changes_every_selected_piece_by_as_much() {
    let mut rig = two_with_takes("takes-select-all");
    rig.click(rig.head(0).rect.left_top() + vec2(40.0, 12.0), NONE);
    assert_eq!(rig.selected_track_ids(), [rig.tracks()[0].id]);
    rig.key(Key::A, CMD);
    let all: std::collections::BTreeSet<ItemId> = rig.tracks()[0].items().map(|i| i.id).collect();
    assert_eq!(rig.selected_items(), all, "every lane's pieces, muted ones too, and none of the other track");
    // One of them turned down in its lane row, three decibels: all of them are.
    let set = |rig: &mut Rig, n: usize, db: f64| {
        let mut item = rig.tracks()[0].lanes[0].items[n].clone();
        item.gain_db = db;
        rig.app.session_mut().edit("test", |t| t.apply(moody_model::Op::SetItem(item))).unwrap();
    };
    set(&mut rig, 0, -6.0);
    rig.frame(vec![], NONE);
    let top = rig.on_lane(2.0, 1, 0.0) + vec2(0.0, 5.0);
    rig.drag(top, top + vec2(0.0, 30.0), NONE);
    let levels: Vec<f64> = rig.tracks()[0].items().map(|i| i.gain_db).collect();
    assert!(levels.iter().zip([-9.0, -3.0, -3.0, -3.0]).all(|(got, want)| (got - want).abs() < 1e-9), "{levels:?}");
    assert_eq!(rig.app.session().undo_title(), Some("Adjust item gain"));
    assert_eq!(rig.selected_items(), all, "the drag leaves them selected");
    // With no track selected, everything there is.
    rig.key(Key::Escape, NONE);
    rig.key(Key::Escape, NONE);
    assert!(rig.selected_track_ids().is_empty(), "{:?}", rig.selected_track_ids());
    rig.key(Key::A, CMD);
    assert_eq!(rig.selected(), rig.tracks().iter().map(|t| t.items().count()).sum::<usize>());
}

#[test]
fn a_drag_of_one_selected_piece_in_a_lane_row_moves_all_and_lanes_left_empty_go_when_it_is_let_go() {
    let mut rig = two_with_takes("takes-move-all");
    let before = rig.app.session().project().clone();
    let height = rig.app.layout().rows_height;
    // The take and the muted piece under it, by a rubber band over both lanes.
    rig.drag(rig.on_lane(2.5, 2, 0.5), rig.on_lane(1.5, 0, 0.5), NONE);
    let (take, under) = (rig.lane_item(1).id, rig.tracks()[0].lanes[0].items[1].id);
    assert_eq!(rig.selected_items(), [take, under].into());
    // Lifted, then sideways in its own row: both go, each on its lane, and what plays is
    // cut for the take.
    rig.wait(1.0);
    rig.carry(rig.on_lane(2.0, 1, 0.6), rig.on_lane(2.5, 1, 0.6), NONE);
    let lanes = [vec![(0.0, 1.0, true), (1.5, 3.5, false), (3.0, 3.5, false), (3.5, 4.0, true)], vec![(1.5, 3.5, true)]];
    assert_eq!(rig.shape(0), lanes);
    assert_eq!(rig.selected_items(), [take, under].into());
    rig.key(Key::Z, CMD);
    assert_eq!(rig.app.session().project(), &before, "one undo step");
    // Onto the other track's second lane row: the take lands there and the piece from the
    // lane above it on the lane above. While the drag goes, no row moves: the lane it has
    // emptied keeps its place until it is let go.
    rig.wait(1.0);
    let to = in_lane_of(&rig, 2.0, 1, 1, 0.6) + vec2(5.0, 0.0);
    rig.press(rig.on_lane(2.0, 1, 0.6), NONE);
    rig.move_to(to, NONE);
    assert_eq!(rig.tracks()[0].lanes.len(), 1, "the take's lane is empty and gone from the track");
    assert_eq!(rig.app.layout().rows_height, height, "and still has its row");
    rig.release(to, NONE);
    assert!(rig.app.layout().rows_height < height, "let go, the track that is left with one lane folds");
    let t = rig.tracks();
    assert_eq!(t[0].lanes.len(), 1);
    assert!(t[1].lanes[1].items.iter().any(|i| i.id == take && !i.mute));
    assert!(t[1].lanes[0].items.iter().any(|i| i.id == under && i.mute));
    assert_eq!(rig.heard(1).iter().filter(|h| h.2 == 1).count(), 1, "only the take plays of the two lanes' pieces there");
    rig.key(Key::Z, CMD);
    assert_eq!(rig.app.session().project(), &before, "one undo step");
    // With `⌥` they are copied there, and the copies are selected.
    assert_eq!(rig.app.layout().rows_height, height, "the lanes that came back are shown again");
    rig.wait(1.0);
    rig.drag(rig.on_lane(2.0, 1, 0.6), to, ALT);
    assert_eq!(rig.tracks()[0], &before.all_tracks()[0].clone(), "the originals stay");
    assert_eq!(rig.selected(), 2);
    assert!(rig.selected_items().is_disjoint(&[take, under].into()));
}

#[test]
fn an_item_dragged_over_one_that_plays_opens_the_lanes_when_it_is_let_go_and_not_while_it_is_dragged() {
    let mut rig = Rig::new("takes-open-on-drop");
    // The first track showed its lanes once, and is back to one.
    rig.record(0, 1.0, 3.0);
    rig.key(Key::Z, CMD);
    assert!(rig.app.session().view().takes_shown.contains(&rig.tracks()[0].id));
    let height = rig.app.layout().rows_height;
    assert_eq!(height, 2.0 * rig.app.layout().track_h);
    // The second track's item, up and two seconds later: it lands on a lane of its own.
    rig.wait(1.0);
    let (from, to) = (rig.at(1.0, 1, 0.6), rig.at(3.0, 0, 0.6));
    rig.press(from, NONE);
    rig.move_to(from + (to - from) * 0.5, NONE);
    rig.move_to(to, NONE);
    assert_eq!(rig.tracks()[0].lanes.len(), 2, "the drag is seen as it will land");
    assert_eq!(rig.app.layout().rows_height, height, "and no row moves under the pointer");
    rig.release(to, NONE);
    assert_eq!(rig.app.layout().rows_height, height + 3.0 * rig.app.layout().sub_h, "let go, the lanes show");
    assert_eq!(rig.heard(0), [(0.0, 2.0, 0), (2.0, 6.0, 1)]);
}

#[test]
fn a_press_on_the_row_finds_the_piece_of_the_lane_that_is_heard_alone() {
    let mut rig = punched("takes-alone-press");
    let (under, take) = (rig.tracks()[0].lanes[0].items[1].id, rig.lane_item(1).id);
    rig.click(rig.at(2.0, 0, 0.5), NONE);
    assert_eq!(rig.selected_items(), [take].into(), "what plays");
    // Take 1 alone: the row draws all of it, so its muted middle is what is under the pointer.
    rig.click(rig.in_take_head(0, "S"), NONE);
    rig.wait(1.0);
    rig.click(rig.at(2.0, 0, 0.5), NONE);
    assert_eq!(rig.selected_items(), [under].into());
    // No cut is drawn there, so a drag on where one was moves nothing of the cut.
    let before = rig.shape(0);
    rig.wait(1.0);
    rig.drag(rig.at(1.0, 0, 0.5), rig.at(1.0, 0, 0.5) + vec2(0.0, 2.0), NONE);
    assert_eq!(rig.shape(0), before);
}

#[test]
fn shift_wins_over_cmd_on_a_take_as_on_an_item_and_toggles_at_the_press() {
    let mut rig = punched("shift-cmd-take");
    let take = rig.lane_item(1).id;
    rig.click(rig.at(8.0, 0, 0.5), NONE);
    let at = rig.on_lane(2.0, 1, 0.6);
    rig.press(at, SHIFT | CMD);
    assert_eq!(rig.selected_items(), [take].into());
    rig.release(at, SHIFT | CMD);
    rig.wait(1.0);
    // Taken out at the press, where ⌘ alone waits for the release.
    rig.press(at, SHIFT | CMD);
    assert_eq!(rig.selected(), 0);
    rig.release(at, SHIFT | CMD);
}

/// A steady tone at `amp`, `secs` long, mono.
fn tone(amp: f32, secs: f64) -> Vec<f32> {
    (0..(48_000.0 * secs) as usize).map(|i| amp * (i as f32 * 0.05).sin()).collect()
}

#[test]
fn a_quieter_retake_is_matched_to_what_it_replaced_once_measured_and_not_during_a_drag() {
    use moody_core::Analysis;
    use std::sync::Arc;
    let mut rig = Rig::new("takes-retake-level");
    // Its own measure of the file, which fades out, comes first and is set aside.
    rig.analysed();
    let old = rig.items(0)[0].source().unwrap();
    rig.app.session_mut().set_analysis(old, Arc::new(Analysis::of(48_000, &[tone(0.5, 4.0)])));
    rig.record(0, 1.0, 3.0);
    rig.wait(1.0);
    let take = rig.items(0).into_iter().find(|i| !i.mute && i.start == 1.0).unwrap();
    // Measured while the second track's item is held in a drag: matched once it is let go.
    let grab = rig.at(2.0, 1, 0.6);
    rig.press(grab, NONE);
    rig.move_to(grab + vec2(20.0, 0.0), NONE);
    rig.app.session_mut().set_analysis(take.source().unwrap(), Arc::new(Analysis::of(48_000, &[tone(0.25, 10.0)])));
    rig.frame(vec![], NONE);
    let gain = |rig: &Rig| rig.app.session().project().item(take.id).unwrap().item.gain_db;
    assert_eq!(gain(&rig), 0.0, "not while the drag is held");
    rig.release(grab + vec2(20.0, 0.0), NONE);
    rig.frame(vec![], NONE);
    assert!((gain(&rig) - 6.02).abs() < 0.1, "{}", gain(&rig));
    assert_eq!(rig.app.session().undo_titles()[..2], ["Match take's level", "Move items"]);
}

#[test]
fn the_arrows_step_through_what_plays_in_the_tracks_own_row_and_never_into_the_take_lanes() {
    let mut rig = punched("takes-arrows");
    let ids: Vec<_> = rig.items(0).iter().map(|i| i.id).collect();
    // Lane 1: 0–1 plays, 1–3 muted under the take, 3–4 plays; lane 2: the take, 1–3.
    let (first, under, last, take) = (ids[0], ids[1], ids[2], ids[3]);
    let selected = |rig: &Rig| rig.app.session().view().selection.items.iter().copied().collect::<Vec<_>>();
    rig.click(rig.at(0.5, 0, 0.6), NONE);
    assert_eq!(selected(&rig), [first]);
    rig.key(Key::ArrowRight, NONE);
    assert_eq!(selected(&rig), [take], "the take that plays, not what lies muted beneath it");
    rig.key(Key::ArrowRight, NONE);
    assert_eq!(selected(&rig), [last]);
    rig.key(Key::ArrowLeft, NONE);
    rig.key(Key::ArrowLeft, NONE);
    assert_eq!(selected(&rig), [first]);
    // Down goes past the take lanes to the next track.
    rig.key(Key::ArrowDown, NONE);
    assert_eq!(selected(&rig), [rig.items(1)[0].id]);
    rig.key(Key::ArrowUp, NONE);
    assert_eq!(selected(&rig), [take], "back up, the piece most over it");
    assert!(!selected(&rig).contains(&under));
}

#[test]
fn from_a_take_selected_in_its_lane_row_the_arrows_go_on_through_the_tracks_own_row() {
    let mut rig = punched("takes-arrows-from-lane");
    let ids: Vec<_> = rig.items(0).iter().map(|i| i.id).collect();
    let selected = |rig: &Rig| rig.app.session().view().selection.items.iter().copied().collect::<Vec<_>>();
    // The muted piece under the take, chosen in the first lane row.
    rig.click(rig.on_lane(2.0, 0, 0.5), NONE);
    assert_eq!(selected(&rig), [ids[1]]);
    let cursor = rig.cursor();
    rig.key(Key::ArrowRight, NONE);
    assert_eq!(selected(&rig), [ids[2]], "the next piece that plays");
    assert_eq!(rig.cursor(), cursor, "not the playhead");
}

#[test]
fn the_arrows_stop_on_a_muted_piece_shown_dim_so_m_can_bring_it_back() {
    let mut rig = punched("takes-arrows-dim");
    let (first, under) = (rig.items(0)[0].id, rig.tracks()[0].lanes[0].items[1].id);
    // The take muted: nothing plays from 1 to 3 s, and the piece under it shows dim.
    rig.click(rig.on_lane(2.0, 1, 0.6), NONE);
    rig.key(Key::M, NONE);
    rig.wait(1.0);
    rig.click(rig.at(0.5, 0, 0.6), NONE);
    assert_eq!(rig.selected_items(), [first].into());
    rig.key(Key::ArrowRight, NONE);
    assert_eq!(rig.selected_items(), [under].into());
    rig.key(Key::M, NONE);
    assert_eq!(rig.heard(0), [(0.0, 1.0, 0), (1.0, 3.0, 0), (3.0, 4.0, 0)]);
}

#[test]
fn t_opens_and_closes_the_lanes_of_the_selected_items_track_and_shift_t_every_tracks() {
    let mut rig = punched("takes-t");
    let track = rig.tracks()[0].id;
    let shown = |rig: &Rig| rig.app.session().view().takes_shown.contains(&track);
    assert!(shown(&rig));
    rig.click(rig.at(0.5, 0, 0.6), NONE);
    rig.key(Key::T, NONE);
    assert!(!shown(&rig), "the selected item's track closes");
    rig.key(Key::T, NONE);
    assert!(shown(&rig));
    // ⇧T: every track's lanes, whatever is selected.
    rig.key(Key::T, SHIFT);
    assert!(!shown(&rig));
    // With an item selected on a track with one lane, T is every track's lanes too.
    rig.click(rig.at(0.5, 1, 0.6), NONE);
    rig.key(Key::T, NONE);
    assert!(shown(&rig));
}
