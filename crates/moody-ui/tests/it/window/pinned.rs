//! The master's and the monitor's rows, pinned under the tracks' headers
//! (`timeline/pinned.rs`): the tracks scroll beneath them, and every press there is theirs.

use super::*;
use moody_ui::PinnedRow;

/// The pinned rows while both are shown.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pinned {
    rect: egui::Rect,
    master: PinnedRow,
    monitor: PinnedRow,
}

fn pinned(rig: &Rig) -> Pinned {
    let pins = rig.app.layout().pinned.expect("the pinned rows are there");
    Pinned { rect: pins.rect, master: pins.master.expect("the master's"), monitor: pins.monitor.expect("the monitor's") }
}

/// How high the master's and the monitor's rows are; none for a hidden one.
fn heights(rig: &Rig) -> [Option<f32>; 2] {
    let pins = rig.app.layout().pinned;
    let h = |row: Option<PinnedRow>| row.map(|row| row.rect.height() + 1.0);
    [h(pins.and_then(|p| p.master)), h(pins.and_then(|p| p.monitor))]
}

/// More tracks than the window has room for.
fn many(test: &str) -> Rig {
    let names: Vec<String> = (1..=30).map(|n| format!("t{n}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut rig = Rig::with_tracks(test, &names);
    rig.select_no_tracks();
    rig
}

/// Scrolls the tracks down by `points` with the wheel, the pointer at `at`.
fn wheel_down(rig: &mut Rig, at: egui::Pos2, points: f32) {
    let wheel = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -points),
        modifiers: NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    };
    rig.frame(vec![Event::PointerMoved(at), wheel], NONE);
    rig.wait(0.1);
}

fn master_gain(rig: &Rig) -> f64 {
    rig.app.session().project().props.master.gain_db
}

#[test]
fn the_master_and_the_monitor_stay_under_the_headers_while_the_tracks_scroll_beneath_them() {
    let mut rig = many("pinned-scroll");
    let (pins, layout) = (pinned(&rig), rig.app.layout());
    // The master, then the monitor, at the timeline's end; the lanes end at their line.
    assert_eq!(rig.texts_in(pins.master.rect), ["Master"]);
    assert_eq!(rig.texts_in(pins.monitor.rect), ["Monitor", "M", "Dim", "Mono", "Swap"]);
    assert_eq!(pins.monitor.rect.top(), pins.master.rect.bottom() + 1.0);
    assert_eq!(layout.lanes.bottom(), pins.rect.top());
    assert_eq!((pins.master.rect.height(), pins.master.rect.left()), (47.0, 0.0));
    // In the tracks' columns, and as wide as the headers.
    let head = rig.head(0);
    assert_eq!((pins.master.level.left(), pins.master.level.right()), (head.level.left(), head.level.right()));
    assert_eq!(pins.monitor.mute.map(|m| (m.left(), m.right())), Some((head.buttons[0].left(), head.buttons[0].right())));
    assert_eq!(pins.master.name.left(), head.name.left());
    assert_eq!(pins.master.rect.right(), head.rect.right());
    // The wheel scrolls the tracks, on the lanes and on the pinned rows; the rows stay.
    wheel_down(&mut rig, layout.lanes.center(), 100.0);
    wheel_down(&mut rig, pins.master.name.center(), 30.0);
    assert_eq!(rig.app.layout().scroll_y, 130.0);
    assert_eq!(pinned(&rig), pins);
    // A track whose header reaches under the master's row: it is cut off there, and a
    // press where its M would be is the master's, not its own.
    let under = (0..30).find(|row| rig.head(*row).buttons[0].center().y > pins.rect.top() + 4.0).expect("a row under them");
    let m = rig.head(under).buttons[0].center();
    assert!(pins.rect.contains(m), "{m:?} {pins:?}");
    rig.click(m, NONE);
    rig.click(rig.head(under).name.center(), NONE);
    assert!(!rig.tracks()[under].props.mute && rig.selected_track_ids().is_empty());
    assert!(!rig.texts_in(pins.rect).iter().any(|t| t.starts_with("pinned-scroll-t")), "{:?}", rig.texts_in(pins.rect));
    // What is pointed at there is the row's own: the monitor's Mute shares the tracks' M column.
    let tip = rig.tip_at(m);
    assert!(tip.iter().all(|t| t != "track.toggle_mute"), "no tip of a button under the rows: {tip:?}");
    // Scrolled to the end, the last track is clear of them.
    wheel_down(&mut rig, layout.lanes.center(), 5000.0);
    assert!(rig.head(29).rect.bottom() < pins.rect.top());
    // A press on a pinned row selects nothing among the tracks, and renames nothing.
    rig.click(rig.head(29).name.center(), NONE);
    let selected = rig.selected_track_ids();
    rig.double_click(pins.master.name.center());
    rig.click(pins.monitor.name.center(), NONE);
    rig.click(pos2(layout.lanes.center().x, pins.master.lane.center().y), NONE);
    assert_eq!(rig.selected_track_ids(), selected);
    assert!(rig.app.renaming().is_none() && rig.tracks().len() == 30);
    // A dragged track let go on them goes to the end of the list, above them.
    let first = rig.tracks()[0].id;
    wheel_down(&mut rig, layout.lanes.center(), -5000.0);
    rig.drag(rig.head(0).name.center(), pins.monitor.name.center(), NONE);
    assert_eq!(rig.tracks().last().map(|t| t.id), Some(first));
}

#[test]
fn the_master_s_level_block_sets_its_gain_as_one_undo_step_and_shows_its_meter() {
    let mut rig = Rig::simulated("pinned-master", vec![flat("pinned-master.wav", 0.5)]);
    let pins = pinned(&rig);
    let block = pins.master.level;
    assert_eq!(master_gain(&rig), 0.0);
    let from = block.center();
    rig.drag(from, from - vec2(12.0, 0.0), NONE);
    let quieter = master_gain(&rig);
    assert!(quieter < -1.0, "{quieter}");
    assert_eq!(rig.undo_title().as_deref(), Some("Set master gain"));
    assert!(rig.selected_track_ids().len() <= 1, "the master is not a track");
    rig.key(Key::Z, CMD);
    assert_eq!(master_gain(&rig), 0.0, "one undo step");
    // Escape takes the drag back; a click alone is no edit; two presses are 0 dB.
    let undo = rig.undo_title();
    rig.press(from, NONE);
    rig.move_to(from - vec2(20.0, 0.0), NONE);
    assert!(master_gain(&rig) < -1.0);
    assert!(rig.texts_in(pins.master.rect).iter().any(|t| t.ends_with(" dB")), "the value is written while it is held");
    rig.key(Key::Escape, NONE);
    rig.release(from - vec2(20.0, 0.0), NONE);
    assert_eq!((master_gain(&rig), rig.undo_title()), (0.0, undo.clone()));
    rig.wait(1.0);
    rig.click(from, NONE);
    assert_eq!(rig.undo_title(), undo);
    rig.app.session_mut().run("master.set_gain", serde_json::json!({ "db": -6.0 })).unwrap();
    rig.wait(1.0);
    rig.double_click(from);
    assert_eq!(master_gain(&rig), 0.0);
    // While the simulated device plays, the block shows the master's level.
    let quiet = rig.app.master_meter();
    assert!(quiet.db[0] <= -60.0, "{quiet:?}");
    rig.key(Key::Space, NONE);
    rig.wait(0.5);
    let meter = rig.app.master_meter();
    assert!(meter.db[0] > -30.0 && meter.db[1] > -30.0, "{meter:?}");
    rig.look_at("meter", pins.rect);
    rig.key(Key::Space, NONE);
    // A right click opens the Master menu, as on its strip.
    rig.right_click(pins.master.name.center(), NONE);
    assert!(rig.menu_ids().contains(&"fx.add"), "{:?}", rig.menu_ids());
}

#[test]
fn the_master_s_fx_button_opens_the_list_of_its_chain() {
    let mut rig = Rig::with_tracks("pinned-fx", &["a"]);
    let pins = pinned(&rig);
    let fx = pins.master.fx.expect("line 2 has the master's fx");
    rig.click(fx.center(), NONE);
    let list = rig.app.fx_list_layout().expect("the list is open");
    assert_eq!((list.track, list.rows.len(), list.chain), (None, 0, None));
    assert!(rig.texts_in(list.rect).iter().any(|t| t == "Master · fx"), "{:?}", rig.texts_in(list.rect));
    // The button again closes it.
    rig.click(fx.center(), NONE);
    assert!(rig.app.fx_list_layout().is_none());
    rig.app.session_mut().run("fx.add", serde_json::json!({ "track": "master", "kind": "eq" })).unwrap();
    rig.click(fx.center(), NONE);
    let list = rig.app.fx_list_layout().unwrap();
    assert_eq!(list.rows.len(), 1);
    // Its dot bypasses the fx, as on a track's list; Add fx asks which.
    rig.click(list.rows[0].dot.center(), NONE);
    assert!(rig.app.session().project().props.master.fx[0].bypass);
    rig.click(list.add.unwrap().center(), NONE);
    assert!(rig.app.palette_choices().is_some(), "the palette asks which fx");
}

#[test]
fn the_monitor_s_row_switches_and_sets_the_level_of_this_machine_with_no_undo_step() {
    let mut rig = Rig::with_tracks("pinned-monitor", &["a"]);
    let pins = pinned(&rig);
    let undo = rig.undo_title();
    assert_eq!(rig.app.monitor_state(), (0.0, [false; 4]));
    // Dim, Mono and Swap on line 2, Mute in the M column: in the order the strip has them.
    let [dim, mono, swap] = pins.monitor.words.map(|r| r.expect("a row of 48 has the words"));
    rig.click(pins.monitor.mute.unwrap().center(), NONE);
    assert_eq!(rig.app.monitor_state().1, [false, false, false, true]);
    rig.click(pins.monitor.mute.unwrap().center(), NONE);
    for (n, word) in [dim, mono, swap].into_iter().enumerate() {
        rig.click(word.center(), NONE);
        assert!(rig.app.monitor_state().1[n], "{n}");
        rig.click(word.center(), NONE);
    }
    assert_eq!(rig.app.monitor_state().1, [false; 4]);
    // The level: heard as it goes, taken back by Escape, 0 dB at a second press.
    let from = pins.monitor.level.center();
    rig.press(from, NONE);
    rig.move_to(from - vec2(15.0, 0.0), NONE);
    assert!(rig.app.monitor_state().0 < -1.0);
    rig.key(Key::Escape, NONE);
    rig.release(from - vec2(15.0, 0.0), NONE);
    assert_eq!(rig.app.monitor_state().0, 0.0);
    rig.wait(1.0);
    rig.drag(from, from - vec2(15.0, 0.0), NONE);
    assert!(rig.app.monitor_state().0 < -1.0);
    rig.wait(1.0);
    rig.double_click(from);
    assert_eq!(rig.app.monitor_state().0, 0.0);
    assert_eq!(rig.undo_title(), undo, "this machine's: never an undo step");
}

#[test]
fn the_foot_and_the_headers_width_are_as_they_were_beside_the_pinned_rows() {
    let mut rig = Rig::with_tracks("pinned-foot", &["a", "b", "c"]);
    rig.select_no_tracks();
    let before = pinned(&rig);
    assert!(rig.app.layout().foot.is_none());
    // The foot counts the hidden track alone, under the pinned rows, which make room.
    rig.on_track(1, "track.hide", serde_json::json!({}));
    let (pins, foot) = (pinned(&rig), rig.app.layout().foot.expect("a track is hidden"));
    assert!(rig.texts_in(foot).iter().any(|t| t == "1 hidden"), "{:?}", rig.texts_in(foot));
    assert_eq!((foot.top(), pins.rect.bottom()), (before.rect.bottom() - foot.height(), foot.top()));
    assert_eq!(rig.app.layout().lanes.bottom(), pins.rect.top());
    rig.click(foot.center(), NONE);
    assert!(rig.app.layout().foot.is_none() && pinned(&rig) == before);
    // The headers' edge is taken hold of beside the pinned rows, and they follow the width.
    let width = rig.app.header_width();
    let edge = pos2(rig.app.layout().lanes.left() - 2.0, before.monitor.rect.center().y);
    rig.wait(1.0);
    rig.drag(edge, edge + vec2(40.0, 0.0), NONE);
    assert_eq!(rig.app.header_width(), width + 40.0);
    assert_eq!(pinned(&rig).master.rect.right(), before.master.rect.right() + 40.0);
    assert_eq!(pinned(&rig).master.level.right(), rig.head(0).level.right());
    // Lower tracks, lower rows: line 1 alone, the monitor's Mute still there.
    let mut low = Rig::open_with_files("pinned-low", vec![wav("pinned-low.wav")], None, Some("track_height = 24\n"));
    let pins = pinned(&low);
    assert_eq!(pins.master.rect.height(), 23.0);
    assert!(pins.master.fx.is_none() && pins.monitor.words == [None; 3] && pins.monitor.mute.is_some());
    low.click(pins.monitor.mute.unwrap().center(), NONE);
    assert!(low.app.monitor_state().1[3]);
}

#[test]
fn each_pinned_row_is_resized_alone_by_its_upper_edge() {
    let mut rig = many("pinned-resize");
    let before = pinned(&rig);
    let bottom = before.rect.bottom();
    let undo = rig.undo_title();
    // The monitor's edge up: it is higher, the master keeps its height and moves up with it.
    let edge = |row: PinnedRow| pos2(row.name.center().x, row.rect.top() + 1.0);
    rig.drag(edge(before.monitor), edge(before.monitor) - vec2(0.0, 40.0), NONE);
    assert_eq!(heights(&rig), [Some(48.0), Some(88.0)]);
    let pins = pinned(&rig);
    assert_eq!((pins.rect.bottom(), rig.app.layout().lanes.bottom()), (bottom, pins.rect.top()));
    rig.look_at("monitor-88", pins.rect);
    // The master's down: one line, and it lands on it from near by. The monitor stays.
    rig.drag(edge(pins.master), edge(pins.master) + vec2(0.0, 21.0), NONE);
    assert_eq!(heights(&rig), [Some(24.0), Some(88.0)]);
    rig.look_at("master-24", pinned(&rig).rect);
    // Never so high that the tracks go.
    let pins = pinned(&rig);
    rig.wait(1.0);
    rig.drag(edge(pins.master), pos2(edge(pins.master).x, 0.0), NONE);
    assert_eq!(heights(&rig), [Some(520.0), Some(88.0)], "as high as a track gets");
    let from = edge(pinned(&rig).monitor);
    rig.drag(from, pos2(from.x, 0.0), NONE);
    assert_eq!(rig.app.layout().lanes.height(), 72.0);
    // Escape takes a drag back.
    let tall = heights(&rig);
    let from = edge(pinned(&rig).monitor);
    rig.wait(1.0);
    rig.press(from, NONE);
    rig.move_to(from + vec2(0.0, 40.0), NONE);
    rig.frame(vec![], NONE);
    assert_eq!(heights(&rig)[1], Some(tall[1].unwrap() - 40.0));
    rig.key(Key::Escape, NONE);
    rig.release(from + vec2(0.0, 40.0), NONE);
    assert_eq!(heights(&rig), tall);
    // A second press puts the height back; none of it is an undo step.
    rig.wait(1.0);
    rig.double_click(edge(pinned(&rig).master));
    rig.frame(vec![], NONE);
    assert_eq!(heights(&rig), [Some(48.0), tall[1]]);
    assert_eq!((rig.undo_title(), rig.selected_track_ids().len()), (undo, 0), "the view's: no undo step");
}

#[test]
fn the_master_and_the_monitor_are_hidden_from_their_menus_and_shown_again_by_the_foot() {
    let mut rig = Rig::with_tracks("pinned-hide", &["a", "b"]);
    rig.right_click(pinned(&rig).monitor.name.center(), NONE);
    assert_eq!(rig.menu_ids().last(), Some(&"track.toggle_hidden"));
    rig.look("monitor-menu");
    rig.choose("Hide monitor track");
    rig.frame(vec![], NONE);
    assert_eq!(heights(&rig), [Some(48.0), None]);
    let layout = rig.app.layout();
    let foot = layout.foot.expect("the foot counts it");
    assert!(rig.texts_in(foot).iter().any(|t| t == "1 hidden"), "{:?}", rig.texts_in(foot));
    assert_eq!(layout.pinned.unwrap().rect.bottom(), foot.top());
    // Muted out of sight, the foot says why nothing is heard.
    rig.palette("Mute the monitors or unmute them", &[]);
    assert!(rig.texts_in(foot).iter().any(|t| t.contains("monitor muted")), "{:?}", rig.texts_in(foot));
    rig.right_click(layout.pinned.unwrap().master.unwrap().level.center(), NONE);
    rig.choose("Hide master track");
    rig.frame(vec![], NONE);
    let layout = rig.app.layout();
    assert!(layout.pinned.is_none() && layout.lanes.bottom() == foot.top());
    assert!(rig.texts_in(foot).iter().any(|t| t.starts_with("2 hidden")), "{:?}", rig.texts_in(foot));
    rig.look("both-hidden");
    // Beside the foot nothing is pressed.
    rig.click(pos2(layout.lanes.center().x, foot.center().y), NONE);
    // Kept with the project's view, and shown by a click on the foot.
    rig.app.write();
    rig.wait(0.5);
    rig.wait(1.5);
    let dir = rig.app.store().unwrap().dir().to_path_buf();
    let reopened = Rig::open("pinned-hide-reopened", vec![dir]);
    assert_eq!(heights(&reopened), [None; 2]);
    rig.click(foot.center(), NONE);
    rig.frame(vec![], NONE);
    assert_eq!(heights(&rig), [Some(48.0); 2]);
    assert!(rig.app.layout().foot.is_none());
}
