//! The track header of Track Headers Compared (`#try`, `details/strips.md`): what a height
//! and a width show of it, the headers' right edge, the heights a row lands on, and the
//! level block.

use super::*;

/// Sets the height of the row of track `row`, which is `h` after it.
fn high(rig: &mut Rig, row: usize, h: f32) {
    rig.set_height(row, h);
    assert_eq!(rig.app.layout().rows[row].1, h);
}

/// Every button of the lines under line 1 that the header shows, left to right and down.
fn line_buttons(head: &moody_ui::HeaderLayout) -> Vec<egui::Rect> {
    let all = [head.fx, head.io, head.input, head.monitor, head.instrument, head.auto_rows, head.takes, head.as_one];
    all.into_iter().flatten().collect()
}

#[test]
fn a_row_shows_the_lines_its_height_has_room_for_and_counts_the_rest_in_a_button_that_makes_room() {
    let mut rig = Rig::with_tracks("header-wrap", &["a", "b"]);
    rig.record(0, 1.0, 3.0);
    rig.automate(0, "gain");
    rig.widen_headers(196.0);
    // Selected, so armed: with its input and the monitor button this track has six buttons,
    // which need two lines at 196 wide.
    rig.click(rig.head(0).name.center(), NONE);
    high(&mut rig, 0, 24.0);
    let head = rig.head(0);
    assert!(line_buttons(&head).is_empty() && head.more.is_none() && head.full_h == 68.0, "{head:?}");
    high(&mut rig, 0, 34.0);
    assert!(line_buttons(&rig.head(0)).is_empty(), "the second line begins at 46");

    // 48 has one line: the first buttons, and the count of the others at its end.
    high(&mut rig, 0, 48.0);
    let head = rig.head(0);
    let (more, n) = head.more.expect("the buttons that do not fit are counted");
    assert_eq!((n, rig.texts_in(more)), (2, vec!["+2".to_string()]));
    assert!(head.auto_rows.is_none() && head.takes.is_none(), "{head:?}");
    let shown = line_buttons(&head);
    assert_eq!(shown.len(), 4, "{head:?}");
    let top = head.rect.top() + 24.0;
    assert!(shown.iter().chain([&more]).all(|r| r.top() == top && r.bottom() <= head.rect.bottom()), "{head:?}");
    assert!(shown.last().unwrap().right() < more.left() && more.right() <= head.pan.map_or(head.level.left(), |p| p.left()));

    // The count makes the row as high as all of them need.
    rig.click(more.center(), NONE);
    let head = rig.head(0);
    assert_eq!(rig.app.layout().rows[0].1, 68.0);
    assert!(head.more.is_none() && line_buttons(&head).len() == 6, "{head:?}");
    assert!(head.input.is_some() && head.monitor.is_some(), "{head:?}");
    assert_eq!(rig.texts_in(head.automation.unwrap()), ["read"]);
    assert_eq!(head.takes.unwrap().top(), head.rect.top() + 45.0, "the third line");
    assert_eq!(rig.app.layout().rows[1].1, rig.app.layout().track_h, "the other row keeps its height");
    // Neither freeze nor the format is among them: the menu and the io list have those.
    assert_eq!(head.freeze, None);
}

#[test]
fn a_row_of_68_points_counts_what_a_third_line_would_hold() {
    // Eight folders deep the lines are short: this track's buttons need three.
    let names = ["f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "leaf"];
    let mut rig = Rig::with_tracks("header-wrap-deep", &names);
    let ids = rig.track_ids();
    for n in 1..ids.len() {
        rig.app.session_mut().view_mut().selection.tracks = [ids[n]].into();
        rig.app.session_mut().run("track.move_into", serde_json::json!({ "parent": ids[n - 1].to_string() })).unwrap();
    }
    rig.frame(vec![], NONE);
    rig.record(8, 1.0, 3.0);
    rig.automate(8, "gain");
    rig.widen_headers(196.0);
    // The pinned rows are over the last row's edge until the rows above it are lower.
    high(&mut rig, 0, 24.0);
    high(&mut rig, 1, 24.0);
    high(&mut rig, 8, 68.0);
    // Selected, so armed: its input and the monitor button are among the buttons.
    rig.click(rig.head(8).name.center(), NONE);
    let head = rig.head(8);
    assert!(head.full_h > 68.0 && rig.tracks()[8].props.armed, "{head:?}");
    let (more, n) = head.more.expect("the third line's buttons are counted");
    assert_eq!(rig.texts_in(more), [format!("+{n}")]);
    assert_eq!(more.top(), head.rect.top() + 45.0, "at the end of the second line");
    assert_eq!(line_buttons(&head).len() + n, 6, "{head:?}");
    rig.click(more.center(), NONE);
    let head = rig.head(8);
    assert_eq!(rig.app.layout().rows[8].1, head.full_h);
    assert!(head.more.is_none() && line_buttons(&head).len() == 6, "{head:?}");
    assert!(head.takes.unwrap().bottom() <= head.rect.bottom(), "{head:?}");
}

#[test]
fn a_narrow_header_gives_up_the_pan_and_then_the_width_of_its_level() {
    let mut rig = Rig::with_tracks("header-trades", &["a"]);
    let at = |rig: &mut Rig, width: f32| {
        rig.widen_headers(width);
        let head = rig.head(0);
        assert_eq!(rig.app.header_width(), width);
        (head.pan.is_some(), head.level.width(), head.thin())
    };
    assert_eq!(at(&mut rig, 196.0), (false, 10.0, true), "the least: no pan, the thin meter");
    assert_eq!(at(&mut rig, 231.0), (false, 10.0, true));
    assert_eq!(at(&mut rig, 232.0), (true, 10.0, true), "the pan comes back first");
    assert_eq!(at(&mut rig, 235.0), (true, 10.0, true));
    assert_eq!(at(&mut rig, 236.0), (true, 40.0, false), "then the level as a block");
    assert_eq!(at(&mut rig, 299.0), (true, 40.0, false));
    assert_eq!(at(&mut rig, 300.0), (true, 64.0, false), "and from 300 the block at its full width");
    // The thin meter is as high as its row, and M, S and R keep to the first line.
    rig.widen_headers(196.0);
    let head = rig.head(0);
    assert!(head.level.height() > 60.0 && head.level.bottom() < head.rect.bottom(), "{head:?}");
    assert!(head.arm.unwrap().right() < head.level.left() && head.arm.unwrap().height() == 18.0, "{head:?}");
    assert!(head.value.is_none(), "the thin meter has no room for its value");
}

#[test]
fn the_right_edge_of_the_headers_is_dragged_between_196_and_520_points_and_everything_left_of_the_lanes_follows() {
    let mut rig = Rig::with_tracks("header-edge", &["a", "b"]);
    rig.record(0, 1.0, 3.0);
    let lane = rig.automate(0, "gain");
    assert_eq!(rig.app.header_width(), 248.0);
    let left = rig.head(0).rect.left();
    rig.move_to(rig.headers_edge(), NONE);
    assert_eq!(rig.pointer_shape(), egui::CursorIcon::ResizeColumn);

    let undo = rig.undo_title();
    rig.widen_headers(320.0);
    assert_eq!(rig.app.header_width(), 320.0);
    assert_eq!(rig.undo_title(), undo, "it is the view's: no undo step");
    let l = rig.app.layout();
    assert_eq!(l.lanes.left(), left + 320.0);
    assert_eq!(rig.head(0).rect.right(), l.lanes.left() - 1.0);
    // The take rows and the automation rows end where the headers do, and the take's S
    // stands under the track's.
    let row = rig.auto_row(lane);
    assert_eq!(row.head.right(), rig.head(0).rect.right());
    assert!(row.value.right() <= row.head.right() && row.value.left() > row.name.left(), "{row:?}");
    let solo = rig.in_take_head(1, "S");
    assert!(rig.head(0).buttons[1].contains(pos2(solo.x, rig.head(0).buttons[1].center().y)), "{solo:?}");

    // It stops at 196 and at 520.
    rig.widen_headers(100.0);
    assert_eq!(rig.app.header_width(), 196.0);
    rig.widen_headers(900.0);
    assert_eq!(rig.app.header_width(), 520.0);

    // Escape during the drag puts it back; a double click on the edge makes it 248.
    let edge = rig.headers_edge();
    rig.press(edge, NONE);
    rig.move_to(edge - vec2(150.0, 0.0), NONE);
    assert_eq!(rig.app.header_width(), 370.0);
    rig.key(Key::Escape, NONE);
    rig.release(edge - vec2(150.0, 0.0), NONE);
    assert_eq!(rig.app.header_width(), 520.0);
    rig.wait(1.0);
    rig.double_click(rig.headers_edge());
    assert_eq!(rig.app.header_width(), 248.0);
}

#[test]
fn the_width_of_the_headers_comes_back_when_the_project_is_reopened() {
    let mut rig = Rig::with_tracks("header-width-reopen", &["a"]);
    rig.widen_headers(300.0);
    rig.app.write();
    rig.wait(0.5);
    rig.wait(1.5);
    let store = rig.app.store().unwrap().clone();
    assert!(std::fs::read_to_string(store.view_file()).unwrap().contains("header_w"));
    let reopened = Rig::open("header-width-reopened", vec![store.dir().to_path_buf()]);
    assert_eq!(reopened.app.header_width(), 300.0);
}

#[test]
fn a_dragged_height_lands_on_one_two_and_three_lines_when_it_comes_within_6_points() {
    let mut rig = Rig::with_tracks("header-snaps", &["a", "b"]);
    for (to, lands) in [(27.0, 24.0), (43.0, 48.0), (53.0, 48.0), (63.0, 68.0), (34.0, 34.0), (58.0, 58.0), (90.0, 90.0)] {
        rig.set_height(0, to);
        assert_eq!(rig.app.layout().rows[0].1, lands, "dragged to {to}");
    }
    // Within 2 points of the tracks' own height it lands on that, as it did: the track then
    // has no height of its own.
    rig.set_height(0, 73.5);
    assert_eq!(rig.app.layout().rows[0].1, rig.app.layout().track_h);
    assert_eq!(rig.app.layout().rows[1].1, rig.app.layout().track_h);
}

#[test]
fn the_level_block_is_dragged_to_set_the_volume_as_one_undo_step() {
    let mut rig = Rig::with_tracks("header-level", &["a", "b"]);
    let (level, value) = (rig.head(1).level, rig.head(1).value.unwrap());
    assert_eq!(level.width(), 40.0);
    // The volume in figures only while the pointer is on the block or holds it.
    assert_eq!(rig.texts_in(value), Vec::<String>::new());
    rig.move_to(level.center(), NONE);
    assert_eq!(rig.texts_in(value), ["0.0 dB"]);
    assert_eq!(rig.pointer_shape(), egui::CursorIcon::ResizeHorizontal);

    // Right is louder, on the law of the meter: a fifth of the block's 60 points of travel
    // from 0 dB is +10.8 dB.
    rig.press(level.center(), NONE);
    rig.move_to(level.center() + vec2(6.0, 0.0), NONE);
    rig.move_to(level.center() + vec2(12.0, 0.0), NONE);
    assert_eq!(rig.texts_in(value), ["+10.8 dB"]);
    rig.release(level.center() + vec2(12.0, 0.0), NONE);
    assert!((rig.gain(1) - 10.8).abs() < 1e-6, "{}", rig.gain(1));
    assert_eq!(rig.gain(0), 0.0);
    assert_eq!(rig.undo_title(), Some("Set track gain".into()));
    rig.key(Key::Z, CMD);
    assert_eq!(rig.gain(1), 0.0, "the drag was one step");

    // Left is quieter; ⇧ is finer.
    rig.drag(level.center(), level.center() - vec2(12.0, 0.0), NONE);
    let quieter = rig.gain(1);
    assert!(quieter < -6.0, "{quieter}");
    rig.key(Key::Z, CMD);
    rig.drag(level.center(), level.center() - vec2(12.0, 0.0), SHIFT);
    let fine = rig.gain(1);
    assert!(fine < 0.0 && fine > -2.0, "{fine} against {quieter}");

    // Escape during a drag puts it back; a double click makes it 0 dB.
    rig.press(level.center(), NONE);
    rig.move_to(level.center() + vec2(12.0, 0.0), NONE);
    assert!(rig.gain(1) > fine);
    rig.key(Key::Escape, NONE);
    rig.release(level.center() + vec2(12.0, 0.0), NONE);
    assert_eq!(rig.gain(1), fine);
    rig.wait(1.0);
    rig.double_click(level.center());
    assert_eq!(rig.gain(1), 0.0);
}

#[test]
fn the_thin_meter_is_dragged_up_and_down_and_a_one_line_row_has_no_room_for_the_value() {
    let mut rig = Rig::with_tracks("header-level-thin", &["a"]);
    rig.widen_headers(196.0);
    let level = rig.head(0).level;
    rig.move_to(level.center(), NONE);
    assert_eq!(rig.pointer_shape(), egui::CursorIcon::ResizeVertical);
    rig.drag(level.center(), level.center() - vec2(0.0, 6.0), NONE);
    let louder = rig.gain(0);
    assert!(louder > 0.0, "up is louder: {louder}");
    rig.drag(level.center(), level.center() + vec2(0.0, 20.0), NONE);
    assert!(rig.gain(0) < louder);
    // A block again, on a row of one line: dragged the same, with nowhere to say the value.
    rig.widen_headers(248.0);
    high(&mut rig, 0, 24.0);
    let head = rig.head(0);
    assert!(head.value.is_none() && !head.thin(), "{head:?}");
    rig.wait(1.0);
    rig.double_click(head.level.center());
    assert_eq!(rig.gain(0), 0.0);
}

#[test]
fn the_level_block_has_a_rail_a_channel_and_each_shows_its_own_side() {
    let paths = vec![flat("header-rails-a.wav", 0.5), flat("header-rails-b.wav", 0.5)];
    let mut rig = Rig::simulated("header-rails", paths);
    rig.widen_headers(320.0);
    rig.on_track(0, "track.set_format", serde_json::json!({ "format": "mono" }));
    rig.on_track(1, "track.set_pan", serde_json::json!({ "pan": -1.0 }));
    rig.select_no_tracks();
    let (mono, stereo) = (rig.head(0), rig.head(1));
    // One rail of 6 in the middle of the block, or two of 4 with 2 between, to the clip mark.
    let rail = |head: &moody_ui::HeaderLayout, top: f32, h: f32| {
        let level = head.level;
        Some(egui::Rect::from_min_max(pos2(level.left(), level.top() + top), pos2(head.clip.left(), level.top() + top + h)))
    };
    assert_eq!(mono.rails, [rail(&mono, 5.0, 6.0), None]);
    assert_eq!(stereo.rails, [rail(&stereo, 3.0, 4.0), rail(&stereo, 9.0, 4.0)]);
    rig.key(Key::Space, NONE);
    rig.wait(0.3);
    rig.wait(0.3);
    // Panned hard left: the upper rail has the level, the lower one nothing.
    let reads = rig.meter(1);
    assert!(reads.db[0] > -12.0 && reads.db[1] <= -60.0, "{reads:?}");
    assert_eq!(rig.meter(0).channels, 1);
    // The thin meter has them upright, side by side under its clip mark.
    rig.widen_headers(196.0);
    let (mono, stereo) = (rig.head(0), rig.head(1));
    let widths = |head: &moody_ui::HeaderLayout| head.rails.map(|r| r.map(|r| (r.width(), r.top() - head.clip.bottom())));
    assert_eq!(widths(&mono), [Some((5.0, 0.0)), None]);
    assert_eq!(widths(&stereo), [Some((3.0, 0.0)), Some((3.0, 0.0))]);
    let [Some(l), Some(r)] = stereo.rails else { unreachable!() };
    assert_eq!(r.left() - l.right(), 2.0);
}

/// Freezes the track on `row` without a render, with a file that is not there.
fn frozen(rig: &mut Rig, row: usize) {
    let id = rig.tracks()[row].id;
    let mut props = rig.tracks()[row].props.clone();
    props.freeze = Some(moody_model::Freeze::new(moody_model::SourceId::new(), "stale"));
    rig.app.session_mut().edit("Freeze", |t| t.apply(moody_model::Op::SetTrack { id, props })).unwrap();
    rig.select_no_tracks();
}

#[test]
fn a_frozen_track_has_no_r_and_keeps_its_gap_and_has_a_snowflake_before_its_name() {
    let mut rig = Rig::with_tracks("header-frozen", &["a", "b"]);
    frozen(&mut rig, 0);
    let (frozen, live) = (rig.head(0), rig.head(1));
    assert!(frozen.arm.is_none() && live.arm.is_some());
    let xs = |r: egui::Rect| (r.left(), r.right());
    assert_eq!(frozen.buttons.map(xs), live.buttons.map(xs), "M and S stay in their columns");
    assert_eq!((frozen.pan.map(xs), xs(frozen.level)), (live.pan.map(xs), xs(live.level)));
    // The snowflake stands on line 1 where the name began, 18 wide, and the name 3 after it.
    let snow = frozen.freeze.expect("a frozen track has its snowflake");
    assert_eq!(live.freeze, None);
    assert_eq!((snow.left(), snow.size()), (live.name.left(), vec2(18.0, 18.0)));
    assert_eq!((snow.top(), frozen.name.left()), (frozen.name.top(), snow.right() + 3.0));
    let header = rig.row_rect(0).with_max_x(rig.app.layout().lanes.left());
    assert_eq!(rig.texts_in(header), ["header-frozen-a", "M", "S"]);
    // A press where R would be arms nothing.
    let r = live.arm.unwrap();
    rig.click(pos2(r.center().x, frozen.buttons[0].center().y), NONE);
    assert!(!rig.tracks()[0].props.armed);
}

#[test]
fn a_folder_s_snowflake_stands_after_its_triangle_and_line_2_has_neither_freeze_nor_format() {
    let mut rig = Rig::with_tracks("header-frozen-folder", &["drums", "kick", "c"]);
    let ids = rig.track_ids();
    rig.app.session_mut().view_mut().selection.tracks = [ids[1]].into();
    rig.app.session_mut().run("track.move_into", serde_json::json!({ "parent": ids[0].to_string() })).unwrap();
    frozen(&mut rig, 0);
    let (folder, inside, other) = (rig.head(0), rig.head(1), rig.head(2));
    let snow = folder.freeze.expect("a frozen folder has its snowflake");
    assert_eq!(snow.left(), folder.triangle.right() + 5.0);
    assert_eq!(folder.name.left(), snow.right() + 3.0);
    // A track frozen with its folder has none: it is unfrozen there.
    assert_eq!((inside.freeze, other.freeze), (None, None));
    // Line 2 of a plain track: fx, io and the automation's icon.
    assert_eq!(line_buttons(&other), [other.fx.unwrap(), other.io.unwrap(), other.auto_rows.unwrap()]);
    assert_eq!(other.full_h, 46.0);
}

#[test]
fn an_armed_track_has_its_input_after_the_io_button() {
    let mut rig = Rig::with_tracks("header-armed", &["a", "b"]);
    rig.select_no_tracks();
    let head = rig.head(0);
    assert!(head.input.is_none(), "{head:?}");
    rig.arm(0, 2);
    let armed = rig.head(0);
    let input = armed.input.expect("an armed track shows its input");
    assert_eq!(rig.texts_in(input), ["2"]);
    assert!(armed.io.unwrap().right() < input.left() && input.right() < armed.auto_rows.unwrap().left(), "{armed:?}");
    // The input opens its menu, as it did.
    rig.click(input.center(), NONE);
    assert!(!rig.app.input_menu().is_empty());
    rig.key(Key::Escape, NONE);
    rig.toggle_arm(0);
    assert!(rig.head(0).input.is_none());
}

#[test]
fn the_io_button_opens_the_io_list_and_no_longer_the_tracks_path_in_the_mixer() {
    let mut rig = Rig::with_tracks("header-io", &["bass", "keys"]);
    let ids = rig.track_ids();
    rig.click(rig.head(1).io.unwrap().center(), NONE);
    assert!(!rig.app.mixer_shown(), "the stopgap is gone");
    assert_eq!(rig.app.io_list_layout().map(|list| list.track), Some(ids[1]));
    assert_eq!(rig.selected_track_ids(), [ids[1]]);
}

#[test]
fn the_dot_beside_fx_bypasses_the_whole_chain_as_one_undo_step_and_an_empty_chain_has_none() {
    let mut rig = Rig::with_tracks("header-chain", &["vocal", "bass"]);
    let ids = rig.track_ids();
    assert!(rig.head(0).fx_dot.is_none(), "no chain, no switch");
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "compressor" }));
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "eq" }));
    rig.click(rig.head(1).name.center(), NONE);
    let head = rig.head(0);
    let (fx, dot) = (head.fx.unwrap(), head.fx_dot.expect("a chain has its switch"));
    assert!(fx.right() < dot.left() && dot.right() < head.io.unwrap().left() && rig.head(1).fx_dot.is_none(), "{head:?}");
    let tip = rig.tip_at(dot.center());
    assert!(tip.iter().any(|t| t == "Bypass the whole chain"), "{tip:?}");

    // Its own track's chain, which becomes the selection; each fx keeps its own switch.
    let own = |rig: &Rig| rig.tracks()[0].props.fx.iter().map(|slot| slot.bypass).collect::<Vec<_>>();
    rig.click(dot.center(), NONE);
    assert!(rig.tracks()[0].props.fx_bypass && own(&rig) == [false, false]);
    assert_eq!(rig.selected_track_ids(), [ids[0]]);
    assert!(rig.app.fx_list_layout().is_none(), "the dot is not the fx button");
    let tip = rig.tip_at(dot.center());
    assert!(tip.iter().any(|t| t == "Switch the chain back on"), "{tip:?}");
    rig.key(Key::Z, CMD);
    assert!(!rig.tracks()[0].props.fx_bypass, "one undo step");
    rig.click(dot.center(), NONE);
    rig.click(dot.center(), NONE);
    assert!(!rig.tracks()[0].props.fx_bypass, "and back on");
}

#[test]
fn the_monitor_button_comes_with_arming_switches_what_the_track_hears_and_goes_when_it_is_disarmed() {
    let mut rig = Rig::with_tracks("header-monitor", &["a", "b"]);
    let ids = rig.track_ids();
    rig.select_no_tracks();
    assert!(rig.head(0).monitor.is_none(), "not on a track that is not armed");
    rig.arm(0, 1);
    let head = rig.head(0);
    let (input, monitor) = (head.input.unwrap(), head.monitor.expect("an armed track has it"));
    assert!(input.right() < monitor.left() && monitor.right() < head.auto_rows.unwrap().left(), "{head:?}");
    assert!(rig.head(1).monitor.is_none());
    // On its own track, and the selection stays as it was.
    rig.click(rig.head(1).name.center(), NONE);
    rig.click(monitor.center(), NONE);
    assert!(rig.tracks()[0].props.monitor && !rig.tracks()[1].props.monitor);
    assert_eq!(rig.selected_track_ids(), [ids[1]]);
    rig.key(Key::Z, CMD);
    assert!(!rig.tracks()[0].props.monitor, "one undo step");
    rig.click(monitor.center(), NONE);
    assert!(rig.tracks()[0].props.monitor);
    // Disarmed, the button is gone, and the monitor with it.
    rig.toggle_arm(0);
    assert!(rig.head(0).monitor.is_none() && rig.head(0).input.is_none() && !rig.tracks()[0].props.monitor);
    // A track that takes MIDI is armed with its input and without it: there is no audio to hear.
    rig.app.session_mut().run("track.add_instrument", serde_json::json!({ "kind": "", "name": "Keys" })).unwrap();
    rig.select_no_tracks();
    let row = rig.tracks().iter().position(|t| t.takes_midi()).expect("a track that takes MIDI");
    if !rig.tracks()[row].props.armed {
        rig.toggle_arm(row);
    }
    assert!(rig.head(row).input.is_some() && rig.head(row).monitor.is_none(), "{:?}", rig.head(row));
}

#[test]
fn a_track_given_no_input_has_no_r_no_input_and_no_monitor_and_is_never_armed() {
    let mut rig = Rig::with_tracks("header-no-input", &["a", "b"]);
    let ids = rig.track_ids();
    rig.select_no_tracks();
    rig.arm(0, 2);
    let armed = rig.head(0);
    assert!(armed.arm.is_some() && armed.monitor.is_some());
    // No input is the first line of the menu of inputs.
    rig.click(armed.input.unwrap().center(), NONE);
    let menu = rig.app.input_menu();
    // (The header under the menu is drawn too.)
    assert_eq!(rig.texts_in(menu[0])[0], "No input");
    assert_eq!(rig.texts_in(menu[1])[0], "Input 1");
    rig.click(menu[0].center(), NONE);
    assert!(rig.app.input_menu().is_empty());
    let props = rig.tracks()[0].props.clone();
    assert!(props.no_input && !props.armed && !props.monitor, "{props:?}");
    // R, the input and the monitor are gone; M, S, the pan and the level keep their columns.
    let (head, other) = (rig.head(0), rig.head(1));
    assert!(head.arm.is_none() && head.input.is_none() && head.monitor.is_none(), "{head:?}");
    let x = |r: egui::Rect| (r.left(), r.right());
    assert_eq!(head.buttons.map(x), other.buttons.map(x));
    assert_eq!((head.pan.map(x), x(head.level)), (other.pan.map(x), x(other.level)));
    let room = other.arm.unwrap().translate(vec2(0.0, head.rect.top() - other.rect.top()));
    assert!(rig.texts_in(room).is_empty(), "{:?}", rig.texts_in(room));
    assert_eq!(line_buttons(&head), [head.fx.unwrap(), head.io.unwrap(), head.auto_rows.unwrap()]);
    // Selected, it is not armed by the selection; a press where R was only selects.
    rig.click(room.center(), NONE);
    assert_eq!(rig.selected_track_ids(), [ids[0]]);
    assert!(!rig.tracks()[0].props.armed);
    // A swipe from the other track's R passes over it.
    rig.select_no_tracks();
    rig.drag(other.arm.unwrap().center(), room.center(), NONE);
    assert!(rig.tracks()[1].props.armed && !rig.tracks()[0].props.armed);
    rig.toggle_arm(1);
    // R with it selected records on a new track, as with a frozen track selected.
    rig.click(head.name.center(), NONE);
    rig.key(Key::R, NONE);
    assert_eq!(rig.tracks().len(), 3, "{}", rig.app.message());
    assert!(rig.tracks()[2].props.armed && !rig.tracks()[0].props.armed);
    // The choice was one undo step: past the new track and the two armings, it has its
    // input again, and its R.
    for _ in 0..4 {
        rig.key(Key::Z, CMD);
    }
    assert!(!rig.tracks()[0].props.no_input && rig.head(0).arm.is_some());
}

/// The line of the open menu that freezes: what it says and whether it can be chosen.
fn freeze_line(rig: &Rig) -> (String, bool) {
    let lines = rig.app.context_menu().expect("no context menu is open");
    let found = lines.iter().find_map(|line| match line {
        moody_ui::MenuItem::Action { id: "track.toggle_freeze", title, enabled, .. } => Some((title.clone(), *enabled)),
        _ => None,
    });
    found.expect("the header's menu has a line that freezes")
}

#[test]
fn the_header_s_menu_freezes_and_says_why_it_cannot() {
    let mut rig = Rig::with_tracks("header-freeze-menu", &["drums", "kick", "c", "d"]);
    let ids = rig.track_ids();
    rig.app.session_mut().view_mut().selection.tracks = [ids[1]].into();
    rig.app.session_mut().run("track.move_into", serde_json::json!({ "parent": ids[0].to_string() })).unwrap();
    rig.select_no_tracks();
    let menu = |rig: &mut Rig, row: usize| {
        rig.key(Key::Escape, NONE);
        rig.right_click(rig.head(row).name.center(), NONE);
        freeze_line(rig)
    };
    // The right click selects the track, which arms it: that is not in the way.
    assert_eq!(menu(&mut rig, 2), ("Freeze track".to_string(), true));
    assert!(rig.tracks()[2].props.armed);
    // Armed by its R it would have to be disarmed first.
    rig.key(Key::Escape, NONE);
    rig.toggle_arm(2);
    rig.toggle_arm(2);
    assert!(rig.tracks()[2].props.armed);
    assert_eq!(menu(&mut rig, 2), ("Disarm to freeze".to_string(), false));
    let at = rig.menu_row("Disarm to freeze");
    rig.click(at, NONE);
    assert!(rig.app.freeze_state(ids[2]) == moody_ui::FreezeState::Live && rig.tracks()[2].props.freeze.is_none());
    rig.toggle_arm(2);
    // A track inside a frozen folder names the folder, and the line cannot be chosen.
    frozen(&mut rig, 0);
    assert_eq!(menu(&mut rig, 1), ("Frozen with header-freeze-menu-drums".to_string(), false));
    // Several selected tracks are said as several.
    rig.key(Key::Escape, NONE);
    rig.app.session_mut().view_mut().selection.tracks = [ids[2], ids[3]].into();
    rig.frame(vec![], NONE);
    rig.right_click(rig.head(2).name.center(), NONE);
    assert_eq!(freeze_line(&rig), ("Freeze tracks".to_string(), true));
}

#[test]
fn a_track_that_clipped_keeps_its_clip_mark_until_it_is_clicked() {
    let mut rig = Rig::simulated("header-clip", vec![flat("header-clip.wav", 0.9)]);
    let id = rig.tracks()[0].id;
    rig.on_track(0, "track.set_gain", serde_json::json!({ "db": 6.0 }));
    rig.select_no_tracks();
    assert!(!rig.app.header_clipped(id));
    rig.key(Key::Space, NONE);
    rig.wait(0.5);
    rig.wait(0.5);
    assert!(rig.app.header_clipped(id), "{:?}", rig.meter(0));
    rig.key(Key::Space, NONE);
    // The meter's own mark goes out after a while; the header's stays.
    for _ in 0..6 {
        rig.wait(0.5);
    }
    assert!(!rig.meter(0).clip && rig.app.header_clipped(id));
    let gain = rig.gain(0);
    rig.click(rig.head(0).clip.center(), NONE);
    assert!(!rig.app.header_clipped(id));
    assert_eq!(rig.gain(0), gain, "the click is the mark's, not the level's");
}

#[test]
fn zooming_the_tracks_out_stops_at_a_headers_one_line_of_24_points() {
    let mut rig = Rig::with_tracks("zoom-floor", &["a", "b"]);
    for _ in 0..20 {
        rig.app.run_menu_with("view.zoom_tracks_out", serde_json::json!({}));
        rig.frame(vec![], NONE);
    }
    let layout = rig.app.layout();
    assert_eq!(layout.track_h, 24.0);
    assert!(layout.rows.iter().all(|row| row.1 == 24.0), "{:?}", layout.rows);
    // M, S and R still fit whole.
    let head = rig.head(0);
    assert!(head.rect.contains_rect(head.arm.unwrap()), "{head:?}");
    rig.look_at("lowest", head.rect.union(rig.head(1).rect));
}

#[test]
fn what_is_at_the_left_of_a_header_stays_where_it_is_in_every_frame_of_a_drag_of_the_edge() {
    let mut rig = Rig::with_tracks("header-edge-still", &["kick"]);
    // The name in the first header, as the frame drew it.
    let name = |rig: &Rig| {
        let line = rig.head(0).rect;
        let found =
            rig.texts().into_iter().find(|(r, text)| text.contains("kick") && line.intersects(*r) && r.left() < line.center().x);
        found.unwrap().0.left()
    };
    let (edge, at) = (rig.headers_edge(), name(&rig));
    rig.press(edge, NONE);
    for step in 1..=6 {
        // The frame that reads the pointer is the one that once drew the headers shifted.
        rig.move_to(edge + vec2(step as f32 * 17.0, 0.0), NONE);
        assert_eq!(name(&rig), at, "the name moved in frame {step} of the drag");
    }
    rig.release(edge + vec2(102.0, 0.0), NONE);
    assert_eq!((rig.app.header_width(), name(&rig)), (350.0, at));
}

#[test]
fn a_row_with_line_1_alone_has_it_in_the_middle_of_its_height_and_one_with_buttons_under_it_at_its_top() {
    let mut rig = Rig::with_tracks("headers-line-1", &["a", "b"]);
    // (the row's height, where M begins, where the level block begins), from the row's top.
    for (h, letters, level) in [(48.0, 3.0, 4.0), (24.0, 2.0, 3.0), (34.0, 7.0, 8.0), (68.0, 3.0, 4.0)] {
        high(&mut rig, 0, h);
        let head = rig.head(0);
        let top = head.rect.top();
        let [mute, solo] = head.buttons;
        let (arm, pan) = (head.arm.unwrap(), head.pan.unwrap());
        // M, S and R are 19 by 18, and the name and the pan are as high as they are.
        for letter in [mute, solo, arm] {
            assert_eq!((letter.top() - top, letter.size()), (letters, egui::vec2(19.0, 18.0)), "{h}");
        }
        assert_eq!((head.name.top(), head.name.bottom()), (mute.top(), mute.bottom()), "{h}");
        assert_eq!((pan.top(), pan.bottom()), (mute.top(), mute.bottom()), "{h}");
        assert_eq!((head.level.top() - top, head.level.height()), (level, 16.0), "{h}");
        // The lines of buttons, where there are any, still begin 24 down.
        assert_eq!(head.fx.map(|fx| fx.top() - top), (h >= 46.0).then_some(24.0), "{h}");
    }
}

#[test]
fn the_lanes_buttons_tooltip_shows_the_key_that_opens_the_lanes_unless_it_has_one_itself() {
    let own = "[[bind]]\nkey = \"y\"\naction = \"lanes.toggle\"\n";
    for (test, keymap, key) in [("header-tip-lanes", None, "T"), ("header-tip-lanes-own", Some(own), "Y")] {
        let mut rig = Rig::open_with_keymap(test, vec![wav(&format!("{test}.wav"))], keymap);
        rig.record(0, 1.0, 3.0);
        let lanes = rig.head(0).takes.expect("a track with takes has the button");
        let texts = rig.tip_at(lanes.center());
        let at = texts.iter().position(|t| t == "Show or hide lanes").unwrap_or_else(|| panic!("no tooltip: {texts:?}"));
        assert_eq!(texts[at + 1..at + 3], [key, "lanes.toggle"], "{test}");
        rig.wait(0.5);
        rig.look_at("tip", lanes.expand2(vec2(60.0, 10.0)).with_max_y(lanes.bottom() + 60.0).with_max_x(lanes.right() + 260.0));
    }
}

#[test]
fn a_press_on_m_keeps_its_tooltip_up_and_a_swipe_from_it_hides_it() {
    let mut rig = Rig::with_tracks("header-tip-press", &["vocal", "bass", "drums"]);
    let mute = rig.head(0).buttons[0].center();
    let tip = |rig: &Rig| rig.texts().iter().any(|(_, t)| t == "track.toggle_mute");
    rig.tip_at(mute);
    assert!(tip(&rig), "{:?}", rig.texts());
    rig.press(mute, NONE);
    assert!(rig.tracks()[0].props.mute && tip(&rig), "the tip is up while M is held");
    rig.frame(vec![], NONE);
    assert!(tip(&rig));
    rig.release(mute, NONE);
    assert!(tip(&rig), "and when it is let go");
    rig.frame(vec![], NONE);
    assert!(tip(&rig));
    // A swipe down the Ms is a drag: no tip over it, and none at once where it ends.
    rig.press(mute, NONE);
    let below = rig.head(2).buttons[0].center();
    rig.move_to(mute + (below - mute) * 0.5, NONE);
    assert!(!tip(&rig), "no tip in a swipe");
    rig.move_to(below, NONE);
    rig.release(below, NONE);
    assert!(!tip(&rig));
}

#[test]
fn a_lit_letter_under_the_pointer_is_lined_at_its_very_edge_and_covers_what_it_covers_at_rest() {
    let mut rig = Rig::with_tracks("header-letter-edge", &["vocal"]);
    let m = rig.head(0).buttons[0];
    rig.click(m.center(), NONE);
    rig.move_to(m.center() + vec2(0.0, 300.0), NONE);
    rig.frame(vec![], NONE);
    let rest = rig.render();
    rig.move_to(m.center(), NONE);
    rig.frame(vec![], NONE);
    let lit = rig.render();
    let px = |p: egui::Pos2| ((p.x * PIXELS_PER_POINT) as u32, (p.y * PIXELS_PER_POINT) as u32);
    // The first pixel inside the left edge is the line's, not the fill's showing around it.
    let (x, y) = px(m.left_center());
    assert_ne!(rest.get_pixel(x, y), lit.get_pixel(x, y), "no line at the edge");
    // And nothing is drawn outside the button that is not there at rest.
    let ((x0, y0), (x1, y1)) = (px(m.min), px(m.max));
    for x in x0 - 2..x1 + 2 {
        for y in [y0 - 1, y0 - 2, y1, y1 + 1] {
            assert_eq!(rest.get_pixel(x, y), lit.get_pixel(x, y), "at {x}, {y}");
        }
    }
}

#[test]
fn the_right_edge_of_the_headers_is_taken_hold_of_from_the_ruler_down_to_the_foot() {
    let mut rig = Rig::with_tracks("header-edge-whole", &["a", "b", "c"]);
    // A hidden track gives the track list its foot.
    rig.on_track(2, "track.hide", serde_json::json!({}));
    let l = rig.app.layout();
    let tempo = l.tempo.height();
    assert!(tempo > 0.0 && l.ruler.height() > 0.0, "{l:?}");
    let places = [
        ("beside the ruler", l.ruler.center().y),
        ("beside the Tempo lane", l.tempo.center().y),
        ("on the Tempo lane's lower edge", l.tempo.bottom() - 2.0),
        ("beside a track", l.lanes.top() + rig.down(0, 0.5)),
        ("under the last track", l.lanes.top() + l.rows_height + 40.0),
        ("beside the foot", l.lanes.bottom() - 4.0),
    ];
    for (n, (place, y)) in places.into_iter().enumerate() {
        let (at, wide) = (pos2(rig.app.layout().lanes.left() - 2.0, y), 260.0 + 10.0 * n as f32);
        rig.wait(1.0);
        rig.move_to(at, NONE);
        assert_eq!(rig.pointer_shape(), egui::CursorIcon::ResizeColumn, "{place}");
        rig.press(at, NONE);
        let to = pos2(at.x + wide - rig.app.header_width(), y);
        rig.move_to(to, NONE);
        assert_eq!(rig.app.header_width(), wide, "{place}");
        assert!(rig.app.gesture_said().is_some_and(|does| does.starts_with("Sets the width of the headers")), "{place}");
        rig.release(to, NONE);
        assert_eq!(rig.app.header_width(), wide, "{place}");
    }
    // Nothing else answered: the Tempo lane is as high, every lane is shown, the hidden
    // track is hidden still.
    let after = rig.app.layout();
    assert_eq!((after.tempo.height(), after.lane_eyes.len(), rig.app.layout().headers.len()), (tempo, l.lane_eyes.len(), 2));
    // Escape and the double click, beside the ruler.
    let at = pos2(after.lanes.left() - 2.0, after.ruler.center().y);
    let was = rig.app.header_width();
    rig.wait(1.0);
    rig.press(at, NONE);
    rig.move_to(at + vec2(60.0, 0.0), NONE);
    rig.key(Key::Escape, NONE);
    rig.release(at + vec2(60.0, 0.0), NONE);
    assert_eq!(rig.app.header_width(), was);
    rig.wait(1.0);
    rig.double_click(at);
    assert_eq!(rig.app.header_width(), 248.0);
    // Five points left of the lanes it is the Tempo lane's own lower edge again.
    let l = rig.app.layout();
    let grip = pos2(l.lanes.left() - 5.0, l.tempo.bottom() - 2.0);
    rig.move_to(grip, NONE);
    assert_eq!(rig.pointer_shape(), egui::CursorIcon::ResizeVertical);
}
