//! The track list in the left zone: the whole tree, hidden tracks included, an eye on each
//! row, the sets as chips (the design page's `hiding`).

use crate::rig::*;
use eframe::egui::{Event, Key, Rect, pos2, vec2};
use moody_model::TrackId;
use moody_ui::TrackListChip;
use serde_json::json;
use std::collections::BTreeSet;

/// The selected tracks, in no order.
fn selected(rig: &Rig) -> BTreeSet<TrackId> {
    rig.selected_track_ids().into_iter().collect()
}

fn layout(rig: &Rig) -> moody_ui::TrackListLayout {
    rig.app.track_list_layout().expect("the track list is shown")
}

/// The names of the tracks the timeline shows.
fn shown(rig: &Rig) -> Vec<String> {
    let session = rig.app.session();
    session.view().visible_tracks(session.project()).into_iter().map(|(t, _)| t.props.name.clone()).collect()
}

/// A folder "a" holding "b" and "c", then "d".
fn tree(test: &str) -> Rig {
    let mut rig = Rig::with_tracks(test, &["a", "b", "c", "d"]);
    let ids = rig.track_ids();
    rig.app.session_mut().view_mut().selection.tracks = [ids[1], ids[2]].into();
    rig.app.session_mut().run("track.move_into", json!({ "parent": ids[0].to_string() })).unwrap();
    rig.select_no_tracks();
    rig
}

#[test]
fn control_t_and_the_two_buttons_switch_the_left_zone_between_inspector_and_track_list() {
    let mut rig = tree("track-list-zone");
    let lanes = rig.app.layout().lanes;
    assert!(rig.app.track_list_layout().is_none(), "closed by default");

    rig.key(Key::T, CTRL);
    let list = layout(&rig);
    assert!(rig.app.inspector_layout().is_none());
    assert!(rig.head(0).rect.left() >= list.rect.right(), "the headers lie right of it");
    assert!(rig.app.layout().lanes.width() < lanes.width());
    // I shows the inspector in its place, ⌃T the list again, and ⌃T once more closes the zone.
    rig.key(Key::I, NONE);
    assert!(rig.app.inspector_layout().is_some() && rig.app.track_list_layout().is_none());
    rig.key(Key::T, CTRL);
    assert!(rig.app.inspector_layout().is_none() && rig.app.track_list_layout().is_some());
    rig.key(Key::T, CTRL);
    assert!(rig.app.track_list_layout().is_none() && rig.app.inspector_layout().is_none());
    assert_eq!(rig.app.layout().lanes.width(), lanes.width());

    // The buttons do the same.
    let buttons = |rig: &Rig| (rig.app.layout().inspector_button, rig.app.layout().track_list_button);
    rig.click(buttons(&rig).1.center(), NONE);
    assert!(rig.app.track_list_layout().is_some());
    rig.click(buttons(&rig).0.center(), NONE);
    assert!(rig.app.inspector_layout().is_some() && rig.app.track_list_layout().is_none());
    rig.click(buttons(&rig).1.center(), NONE);
    assert!(rig.app.track_list_layout().is_some() && rig.app.inspector_layout().is_none());
    rig.click(buttons(&rig).1.center(), NONE);
    assert!(rig.app.track_list_layout().is_none() && rig.app.inspector_layout().is_none());
}

#[test]
fn the_track_list_shows_the_whole_tree_and_its_eyes_hide_and_show_tracks() {
    let mut rig = tree("track-list-eyes");
    let ids = rig.track_ids();
    rig.on_track(3, "track.hide", json!({}));
    rig.click(rig.head(1).name.center(), NONE);
    rig.key(Key::T, CTRL);

    // Every track, the hidden one too, in the order of the tree, set in by depth.
    let list = layout(&rig);
    let rows: Vec<_> = list.rows.iter().map(|row| (row.track, row.depth, row.shown)).collect();
    assert_eq!(rows, [(ids[0], 0, true), (ids[1], 1, true), (ids[2], 1, true), (ids[3], 0, false)]);
    let title = rig.texts_in(list.title);
    assert_eq!(title, ["Tracks", "4 tracks · 1 hidden"]);
    let names = rig.texts_in(list.rows[3].rect);
    assert_eq!(names, ["track-list-eyes-d"], "the hidden track has its row");

    // The eye shows a hidden track and hides a shown one, whatever is selected, and the
    // selection stays; as ⌃H, it is no undo step.
    let undo = rig.undo_title();
    rig.click(list.rows[3].eye.center(), NONE);
    assert!(layout(&rig).rows[3].shown);
    assert_eq!(shown(&rig).len(), 4);
    rig.click(layout(&rig).rows[2].eye.center(), NONE);
    assert!(!layout(&rig).rows[2].shown);
    assert_eq!(rig.selected_track_ids(), [ids[1]]);
    assert_eq!(rig.undo_title(), undo);

    // The folder's eye takes what is in it along; the eye of a track inside brings the
    // folder back with that track alone.
    rig.click(layout(&rig).rows[0].eye.center(), NONE);
    assert_eq!(layout(&rig).rows.iter().filter(|row| row.shown).count(), 1, "only d");
    assert!(rig.selected_track_ids().is_empty(), "what is out of sight is not selected");
    rig.click(layout(&rig).rows[1].eye.center(), NONE);
    assert_eq!(shown(&rig), ["track-list-eyes-a", "track-list-eyes-b", "track-list-eyes-d"]);

    // ⌥ on an eye shows only that track, and the folders above it.
    rig.click(layout(&rig).rows[2].eye.center(), ALT);
    assert_eq!(shown(&rig), ["track-list-eyes-a", "track-list-eyes-c"]);
    // The mixer shows the same tracks.
    rig.open_mixer();
    assert_eq!(rig.mixer().strips.len(), 3, "a, c and the master");

    // All shows every track, and is lit then.
    let all = |rig: &Rig| layout(rig).chips.iter().find(|(chip, _, _)| *chip == TrackListChip::All).unwrap().2;
    rig.click(all(&rig).center(), NONE);
    assert_eq!(shown(&rig).len(), 4);
    assert_eq!(rig.texts_in(layout(&rig).title), ["Tracks", "4 tracks"]);
}

#[test]
fn the_sets_are_chips_that_show_them_and_say_when_what_is_shown_has_changed() {
    let mut rig = tree("track-list-sets");
    rig.key(Key::T, CTRL);
    let chip = |rig: &Rig, which: TrackListChip| layout(rig).chips.into_iter().find(|(chip, _, _)| *chip == which);
    assert_eq!(layout(&rig).chips.iter().map(|(_, text, _)| text.as_str()).collect::<Vec<_>>(), ["All", "+"]);

    // + with nothing selected only says so; with d selected it saves a set of d and shows it.
    rig.click(chip(&rig, TrackListChip::Save).unwrap().2.center(), NONE);
    assert!(rig.app.session().project().props.sets.is_empty());
    rig.click(rig.head(3).name.center(), NONE);
    rig.click(chip(&rig, TrackListChip::Save).unwrap().2.center(), NONE);
    let set = rig.app.session().project().props.sets[0].id;
    assert_eq!(shown(&rig), ["track-list-sets-d"]);
    let (_, text, rect) = chip(&rig, TrackListChip::Set(set)).expect("a chip for the set");
    assert_eq!(text, "track-list-sets-d");
    assert_eq!(rig.texts_in(rect), ["track-list-sets-d"]);

    // Showing a track on top of it: the chip says the set has changed, as the foot does.
    rig.click(layout(&rig).rows[0].eye.center(), NONE);
    assert_eq!(chip(&rig, TrackListChip::Set(set)).unwrap().1, "track-list-sets-d · changed");
    // All, then the set's chip: the set again.
    rig.click(chip(&rig, TrackListChip::All).unwrap().2.center(), NONE);
    assert_eq!(shown(&rig).len(), 4);
    rig.click(chip(&rig, TrackListChip::Set(set)).unwrap().2.center(), NONE);
    assert_eq!(shown(&rig), ["track-list-sets-d"]);
    assert_eq!(chip(&rig, TrackListChip::Set(set)).unwrap().1, "track-list-sets-d");

    // A press on the title or the heading does nothing, and selects nothing; nor does one
    // on the row of a hidden track.
    let before = rig.selected_track_ids();
    rig.click(layout(&rig).title.center(), NONE);
    rig.click(layout(&rig).heading.center(), NONE);
    assert!(!layout(&rig).rows[0].shown);
    rig.click(layout(&rig).rows[0].rect.center(), NONE);
    assert_eq!(rig.selected_track_ids(), before);
}

#[test]
fn a_press_on_a_row_selects_its_track_as_a_press_on_its_header_does() {
    let mut rig = tree("track-list-select");
    let ids = rig.track_ids();
    rig.on_track(3, "track.hide", json!({}));
    rig.key(Key::T, CTRL);
    let row = |rig: &Rig, n: usize| layout(rig).rows[n].rect.center();

    rig.click(row(&rig, 1), NONE);
    assert_eq!(selected(&rig), BTreeSet::from([ids[1]]));
    rig.click(row(&rig, 0), NONE);
    assert_eq!(selected(&rig), BTreeSet::from([ids[0]]), "alone");
    // ⌘ toggles a track in the selection; ⇧ adds the rows from the anchor to this one.
    rig.click(row(&rig, 2), CMD);
    assert_eq!(selected(&rig), BTreeSet::from([ids[0], ids[2]]));
    rig.click(row(&rig, 0), CMD);
    assert_eq!(selected(&rig), BTreeSet::from([ids[2]]));
    rig.click(row(&rig, 0), SHIFT);
    assert_eq!(selected(&rig), BTreeSet::from([ids[0], ids[1], ids[2]]));
    // A header's anchor counts here too, and the anchor is the same.
    rig.click(rig.head(1).name.center(), NONE);
    rig.click(row(&rig, 2), SHIFT);
    assert_eq!(selected(&rig), BTreeSet::from([ids[1], ids[2]]));
    // The hidden track's row selects nothing: what is out of sight is never selected.
    rig.click(row(&rig, 3), NONE);
    assert_eq!(selected(&rig), BTreeSet::from([ids[1], ids[2]]));
    // The eye of a selected track's row still hides it, and the selection lets it go.
    rig.click(layout(&rig).rows[2].eye.center(), NONE);
    assert_eq!(selected(&rig), BTreeSet::from([ids[1]]));
}

#[test]
fn the_track_list_is_kept_with_the_view() {
    let mut rig = Rig::with_tracks("track-list-kept", &["a"]);
    rig.wait(1.5);
    let store = rig.app.store().expect("the project is kept").clone();
    rig.key(Key::T, CTRL);
    rig.wait(1.5);
    drop(rig);
    let reopened = Rig::open("track-list-kept", vec![store.dir().to_path_buf()]);
    assert!(reopened.app.track_list_layout().is_some());
}

#[test]
fn the_filter_narrows_the_rows_and_has_the_keys_while_it_is_typed_in() {
    let mut rig = tree("track-list-filter");
    let ids = rig.track_ids();
    rig.key(Key::T, CTRL);
    let rows = |rig: &Rig| layout(rig).rows.iter().map(|row| row.track).collect::<Vec<_>>();
    assert_eq!(rig.texts_in(layout(&rig).filter), ["Filter tracks"]);

    // A press in the field gives it the keys: what is typed narrows the rows to the tracks
    // whose name has it, with the folders above them, whatever the case.
    rig.click(layout(&rig).filter.center(), NONE);
    rig.text("FILTER-C");
    assert_eq!(rig.app.track_list_filter(), ("FILTER-C", true));
    assert_eq!(rows(&rig), [ids[0], ids[2]], "c, and the folder a above it");
    assert_eq!(rig.texts_in(layout(&rig).title), ["Tracks", "4 tracks"], "the title counts them all");

    // No key binding runs meanwhile: a digit, space and a letter type.
    for (key, text) in [(Key::Num2, "2"), (Key::Space, " "), (Key::I, "i")] {
        rig.frame(
            vec![
                Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: NONE },
                Event::Text(text.into()),
            ],
            NONE,
        );
        let release = Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers: NONE };
        rig.frame(vec![release], NONE);
    }
    assert!(!rig.app.playing());
    assert!(rig.app.track_list_layout().is_some(), "I typed, and did not show the inspector");
    assert_eq!(rig.app.track_list_filter().0, "FILTER-C2 i");
    assert!(rows(&rig).is_empty());
    assert_eq!(rig.texts_in(layout(&rig).rect).last().unwrap(), "No track's name has “FILTER-C2 i”");
    for _ in 0..3 {
        rig.key(Key::Backspace, NONE);
    }

    // Return leaves it keeping the text; the keys are the window's again.
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.track_list_filter(), ("FILTER-C", false));
    assert_eq!(rows(&rig), [ids[0], ids[2]]);
    rig.key(Key::Space, NONE);
    assert!(rig.app.playing(), "Space plays again");
    rig.key(Key::Space, NONE);

    // A press elsewhere leaves it keeping the text too; Escape empties it and leaves it.
    rig.click(layout(&rig).filter.center(), NONE);
    rig.click(rig.head(0).name.center(), NONE);
    assert_eq!(rig.app.track_list_filter(), ("FILTER-C", false));
    rig.click(layout(&rig).filter.center(), NONE);
    rig.key(Key::Escape, NONE);
    assert_eq!(rig.app.track_list_filter(), ("", false));
    assert_eq!(rows(&rig).len(), 4);
    assert_eq!(rig.selected_track_ids(), [ids[0]], "Escape left the selection alone");

    // Closing the list while it has the keys gives them back.
    rig.click(layout(&rig).filter.center(), NONE);
    rig.click(rig.app.layout().track_list_button.center(), NONE);
    assert!(rig.app.track_list_layout().is_none());
    assert!(!rig.app.track_list_filter().1);
}

#[test]
fn the_global_lanes_have_a_part_at_the_top_of_the_track_list_with_an_eye_each() {
    let mut rig = tree("track-list-lanes");
    rig.key(Key::T, CTRL);
    let lanes = |rig: &Rig| layout(rig).lanes;
    assert_eq!(rig.texts_in(layout(&rig).lanes_heading), ["GLOBAL LANES"]);
    let names: Vec<_> = lanes(&rig).iter().flat_map(|(_, row, _)| rig.texts_in(*row)).collect();
    assert_eq!(names, ["Sections", "Comments", "Signature", "Key", "Tempo"]);
    assert!(layout(&rig).heading.top() >= lanes(&rig)[4].1.bottom(), "above the tracks");

    // The eye of Key shows it; that of Sections hides it.
    let eye = |rig: &Rig, n: usize| lanes(rig)[n].2.center();
    rig.click(eye(&rig, 3), NONE);
    rig.click(eye(&rig, 0), NONE);
    let shown: Vec<_> = moody_ui::GlobalLane::ALL.into_iter().filter(|l| rig.app.shown_lanes().has(*l)).collect();
    assert_eq!(shown, [moody_ui::GlobalLane::Signature, moody_ui::GlobalLane::Key, moody_ui::GlobalLane::Tempo]);
    assert_eq!(rig.app.layout().sections.height(), 0.0);
    // The filter leaves the part whole.
    rig.click(layout(&rig).filter.center(), NONE);
    rig.text("zzz");
    assert_eq!(lanes(&rig).len(), 5);
}

/// The names of all tracks in the tree's order, with their depths.
fn tree_names(rig: &Rig) -> Vec<(String, usize)> {
    rig.app.session().project().tracks_flat().into_iter().map(|(t, d)| (t.props.name.clone(), d)).collect()
}

fn row_of(rig: &Rig, name: &str) -> moody_ui::TrackListRow {
    let id = rig.tracks().iter().find(|t| t.props.name.ends_with(name)).map(|t| t.id);
    let id = id.or_else(|| {
        rig.app.session().project().tracks_flat().iter().find(|(t, _)| t.props.name.ends_with(name)).map(|(t, _)| t.id)
    });
    layout(rig).rows.into_iter().find(|row| Some(row.track) == id).expect("no such row")
}

#[test]
fn a_right_click_on_a_row_opens_the_tracks_menu_as_its_header_does() {
    let mut rig = tree("track-list-menu");
    rig.key(Key::T, CTRL);
    let d = row_of(&rig, "-d");
    rig.right_click(d.rect.center(), NONE);
    assert_eq!(rig.selected_track_ids(), [d.track]);
    let ids = rig.menu_ids();
    assert!(ids.contains(&"track.rename") && ids.contains(&"track.delete"), "{ids:?}");
    rig.look_at("menu", rig.app.context_menu_rect().unwrap().union(d.rect).expand(6.0));
    rig.choose("Delete tracks");
    assert!(!rig.track_ids().contains(&d.track));
}

#[test]
fn a_double_click_on_a_row_renames_its_track() {
    let mut rig = tree("track-list-rename");
    rig.key(Key::T, CTRL);
    let d = row_of(&rig, "-d");
    rig.click(d.rect.center(), NONE);
    rig.click(d.rect.center(), NONE);
    rig.text("Drums");
    rig.look_at("typing", d.rect.expand(4.0));
    assert!(rig.texts_in(d.rect).iter().any(|t| t.contains("Drums")), "{:?}", rig.texts_in(d.rect));
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.app.session().project().track(d.track).unwrap().props.name, "Drums");
}

#[test]
fn a_row_is_dragged_into_a_folder_and_back_out_as_a_header_is() {
    let mut rig = tree("track-list-drag");
    rig.key(Key::T, CTRL);
    let names =
        |rig: &Rig| tree_names(rig).into_iter().map(|(n, d)| (n.rsplit('-').next().unwrap().to_string(), d)).collect::<Vec<_>>();
    let s = |v: &[(&str, usize)]| v.iter().map(|(n, d)| (n.to_string(), *d)).collect::<Vec<_>>();
    assert_eq!(names(&rig), s(&[("a", 0), ("b", 1), ("c", 1), ("d", 0)]));
    // d onto the top edge of b: first in the folder.
    let (d, b) = (row_of(&rig, "-d"), row_of(&rig, "-b"));
    rig.press(d.rect.center(), NONE);
    rig.move_to(d.rect.center() - vec2(0.0, 20.0), NONE);
    rig.move_to(b.rect.left_top() + vec2(40.0, 2.0), NONE);
    rig.look_at("held", layout(&rig).rows.iter().fold(Rect::NOTHING, |r, row| r.union(row.rect)).expand(4.0));
    rig.release(b.rect.left_top() + vec2(40.0, 2.0), NONE);
    assert_eq!(names(&rig), s(&[("a", 0), ("d", 1), ("b", 1), ("c", 1)]));
    rig.key(Key::Z, CMD);
    assert_eq!(names(&rig), s(&[("a", 0), ("b", 1), ("c", 1), ("d", 0)]));
    // c above a: out of the folder, first of all.
    let (c, a) = (row_of(&rig, "-c"), row_of(&rig, "-a"));
    rig.drag(c.rect.center(), a.rect.left_top() + vec2(40.0, 1.0), NONE);
    assert_eq!(names(&rig), s(&[("c", 0), ("a", 0), ("b", 1), ("d", 0)]));
    // Escape during a drag moves nothing.
    let a = row_of(&rig, "-a");
    let d = row_of(&rig, "-d");
    rig.press(d.rect.center(), NONE);
    rig.move_to(a.rect.left_top() + vec2(40.0, 1.0), NONE);
    rig.key(Key::Escape, NONE);
    rig.release(a.rect.left_top() + vec2(40.0, 1.0), NONE);
    assert_eq!(names(&rig), s(&[("c", 0), ("a", 0), ("b", 1), ("d", 0)]));
}

#[test]
fn selecting_a_row_brings_its_track_into_sight_in_the_timeline_by_the_least_scroll() {
    let names: Vec<String> = (1..=24).map(|n| format!("t{n}")).collect();
    let mut rig = Rig::with_tracks("track-list-reveal", &names.iter().map(String::as_str).collect::<Vec<_>>());
    rig.key(Key::T, CTRL);
    // Where the row of track `n` is in the lanes, as scrolled: its top and its bottom.
    let span = |rig: &Rig, n: usize| {
        let l = rig.app.layout();
        let (top, h) = l.rows[n];
        (l.lanes.top() + top - l.scroll_y, l.lanes.top() + top + h - l.scroll_y)
    };
    let lanes = rig.app.layout().lanes;
    assert!(span(&rig, 23).0 > lanes.bottom(), "the last track is out of sight");
    // The last row: scrolled just far enough that its lower edge is the lanes'.
    let row = layout(&rig).rows[23].rect;
    assert!(layout(&rig).rect.contains(row.center()), "the list shows its last row");
    rig.click(row.center(), NONE);
    assert_eq!(selected(&rig), [rig.track_ids()[23]].into());
    assert!((span(&rig, 23).1 - lanes.bottom()).abs() < 0.5, "{:?} {lanes:?}", span(&rig, 23));
    // One in sight: nothing moves.
    let scroll = rig.app.layout().scroll_y;
    let in_sight = (0..24).find(|n| span(&rig, *n).0 > lanes.top() + 1.0).unwrap();
    rig.wait(1.0);
    rig.click(layout(&rig).rows[in_sight].rect.center(), NONE);
    assert_eq!(rig.app.layout().scroll_y, scroll);
    // One above: its top becomes the lanes'.
    rig.wait(1.0);
    rig.click(layout(&rig).rows[1].rect.center(), NONE);
    assert!((span(&rig, 1).0 - lanes.top()).abs() < 0.5);
    // With ⇧ the row clicked is the one brought into sight.
    rig.wait(1.0);
    rig.click(layout(&rig).rows[20].rect.center(), SHIFT);
    assert_eq!(selected(&rig).len(), 20);
    assert!((span(&rig, 20).1 - lanes.bottom()).abs() < 0.5);
}

#[test]
fn a_row_inside_a_folded_folder_is_selected_without_scrolling_or_unfolding() {
    let mut rig = tree("track-list-reveal-folded");
    let ids = rig.track_ids();
    rig.app.session_mut().run("track.toggle_folded", json!({ "track": ids[0].to_string() })).unwrap();
    rig.key(Key::T, CTRL);
    let (rows, scroll) = (shown(&rig), rig.app.layout().scroll_y);
    assert_eq!(rows.len(), 2, "the folder is folded");
    rig.click(layout(&rig).rows[1].rect.center(), NONE);
    assert_eq!(selected(&rig), [ids[1]].into());
    assert_eq!((shown(&rig), rig.app.layout().scroll_y), (rows, scroll));
}

#[test]
fn the_master_and_the_monitor_end_the_list_with_an_eye_and_their_menus() {
    let mut rig = tree("track-list-ends");
    rig.key(Key::T, CTRL);
    let ends = layout(&rig).ends;
    assert_eq!(ends.iter().map(|(id, _, _)| *id).collect::<Vec<_>>(), ["master", "monitor"]);
    assert_eq!(ends[0].1.top(), layout(&rig).rows[3].rect.bottom());
    // Its eye hides the monitor's row, as the foot counts, and brings it back.
    rig.click(ends[1].2.center(), NONE);
    let pins = rig.app.layout().pinned.unwrap();
    assert!(pins.master.is_some() && pins.monitor.is_none());
    rig.look_at("list", layout(&rig).rect);
    rig.click(ends[1].2.center(), NONE);
    assert!(rig.app.layout().pinned.unwrap().monitor.is_some());
    // A press on a row selects nothing; the right button opens its menu.
    rig.click(ends[0].1.center(), NONE);
    assert!(selected(&rig).is_empty());
    rig.right_click(ends[1].1.center(), NONE);
    rig.choose("Hide monitor track");
    // All shows it again.
    let all = layout(&rig).chips[0].2;
    rig.click(all.center(), NONE);
    assert!(rig.app.layout().pinned.unwrap().monitor.is_some());
}

#[test]
fn a_row_dragged_to_the_bottom_and_the_top_of_the_track_list_scrolls_it() {
    let names: Vec<String> = (0..40).map(|n| format!("{n:02}")).collect();
    let mut rig = Rig::with_tracks("track-list-edge", &names.iter().map(String::as_str).collect::<Vec<_>>());
    rig.key(Key::T, CTRL);
    let (ids, zone) = (rig.track_ids(), layout(&rig).rect);
    let (bottom, top) = (pos2(zone.left() + 40.0, zone.bottom() - 4.0), pos2(zone.left() + 40.0, zone.top() + 4.0));
    assert!(layout(&rig).rows[39].rect.top() > zone.bottom(), "more rows than the zone has room for");
    let first = layout(&rig).rows[0].rect.center();
    rig.press(first, NONE);
    rig.move_to(first + vec2(0.0, 30.0), NONE);
    rig.move_to(bottom, NONE);
    rig.hold(4.0, NONE);
    assert!(layout(&rig).rows[39].rect.bottom() <= zone.bottom(), "scrolled to the last row");
    rig.look_at("bottom", zone);
    rig.release(bottom, NONE);
    let mut moved = ids[1..].to_vec();
    moved.push(ids[0]);
    assert_eq!(rig.track_ids(), moved, "it lands after the last track");
    let last = layout(&rig).rows[39].rect.center();
    rig.press(last, NONE);
    rig.move_to(last - vec2(0.0, 30.0), NONE);
    rig.move_to(top, NONE);
    rig.hold(4.0, NONE);
    let row = layout(&rig).rows[0].rect;
    assert!(row.top() >= zone.top() && row.top() < zone.top() + 30.0, "up to the first row, not on to the chips: {row}");
    rig.look_at("top", zone);
    rig.release(top, NONE);
    assert_eq!(rig.track_ids(), ids);
}
