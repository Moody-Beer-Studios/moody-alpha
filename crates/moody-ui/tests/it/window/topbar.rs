//! The top bar (the design page's `top`): the left zone's buttons and the tools at the left,
//! the transport, the position, tempo and signature, the click and the arrangement's chip in
//! the centre, snap and the palette at the right, and what gives way in a narrow window.

use crate::rig::*;
use eframe::egui::{Key, Rect, pos2, vec2};
use moody_ui::{BarLayout, GaveWay};
use serde_json::json;

fn bar(rig: &Rig) -> BarLayout {
    rig.app.layout().bar
}

#[test]
fn the_transport_buttons_play_stop_and_find_the_sections_as_their_keys_do() {
    let mut rig = Rig::with_section("bar-transport");
    // The next section is the one from 4 s; the previous one from inside it is its start.
    rig.click(bar(&rig).next.center(), NONE);
    assert!((rig.cursor() - 4.0).abs() < 1e-6, "{}", rig.cursor());
    rig.stand_at(6.0);
    rig.click(bar(&rig).previous.center(), NONE);
    assert!((rig.cursor() - 4.0).abs() < 1e-6, "{}", rig.cursor());
    // Stop with nothing playing goes to the start.
    rig.click(bar(&rig).stop.center(), NONE);
    assert_eq!(rig.cursor(), 0.0);
}

#[test]
fn play_and_record_start_and_stop_the_transport_and_stop_ends_a_recording() {
    let test = "bar-record";
    let mut rig = Rig::simulated(test, vec![wav(&format!("{test}-one.wav"))]);
    rig.click(bar(&rig).play.center(), NONE);
    assert!(rig.app.playing());
    rig.wait(0.3);
    rig.click(bar(&rig).play.center(), NONE);
    assert!(!rig.app.playing());
    rig.click(bar(&rig).record.center(), NONE);
    assert!(rig.app.recording(), "{}", rig.app.message());
    rig.wait(0.3);
    // The transport stops; the input is kept for the post-roll, then the take ends.
    rig.click(bar(&rig).stop.center(), NONE);
    assert!(!rig.app.playing());
}

#[test]
fn loop_and_pre_roll_are_toggles_and_pre_roll_goes_back_to_its_bars() {
    let mut rig = Rig::new("bar-toggles");
    // Without a range the whole song loops.
    rig.click(bar(&rig).looping.center(), NONE);
    assert!(rig.app.looping());
    rig.click(bar(&rig).looping.center(), NONE);
    assert!(!rig.app.looping());
    rig.app.session_mut().run("range.set", json!({ "start": 1.0, "end": 3.0 })).unwrap();
    rig.click(bar(&rig).looping.center(), NONE);
    assert!(rig.app.looping());
    rig.click(bar(&rig).looping.center(), NONE);
    assert!(!rig.app.looping());
    // Pre-roll: off, back to its 2 bars; set to 3, off and back to 3.
    let bars = |rig: &Rig| rig.app.setting("pre_roll_bars");
    assert_eq!(bars(&rig).as_deref(), Some("2"));
    rig.click(bar(&rig).pre_roll.center(), NONE);
    assert_eq!(bars(&rig).as_deref(), Some("0"));
    rig.click(bar(&rig).pre_roll.center(), NONE);
    assert_eq!(bars(&rig).as_deref(), Some("2"));
    rig.palette("Pre-roll bars", &["3"]);
    rig.click(bar(&rig).pre_roll.center(), NONE);
    rig.click(bar(&rig).pre_roll.center(), NONE);
    assert_eq!(bars(&rig).as_deref(), Some("3"));
}

#[test]
fn the_click_button_turns_the_click_on_and_its_right_click_offers_its_bars() {
    let mut rig = Rig::new("bar-click");
    let click = |rig: &Rig| rig.tracks().iter().find(|t| t.is_click()).map(|t| !t.props.mute);
    assert_eq!(click(&rig), None);
    rig.click(bar(&rig).click.center(), NONE);
    assert_eq!(click(&rig), Some(true));
    rig.click(bar(&rig).click.center(), NONE);
    assert_eq!(click(&rig), Some(false));
    rig.right_click(bar(&rig).click.center(), NONE);
    assert_eq!(rig.menu_ids(), ["click.panel"]);
    rig.choose("Edit the click per bar");
    assert!(rig.app.editor_shown() && rig.app.click_shown(), "the line opens the click's bars in the Editor");
}

#[test]
fn a_click_on_the_position_puts_the_other_first_and_a_double_click_types_it() {
    let mut rig = Rig::new("bar-position");
    let front = |rig: &Rig| {
        let b = bar(rig);
        if b.bars.left() < b.time.left() { "bars" } else { "time" }
    };
    assert_eq!(front(&rig), "bars");
    assert_eq!(rig.texts_in(bar(&rig).position), ["BAR", "TIME", "   1. 1. 000", "   0:00.000"]);
    rig.click(bar(&rig).time.center(), NONE);
    assert_eq!(front(&rig), "time");
    rig.wait(1.0);
    rig.click(bar(&rig).bars.center(), NONE);
    assert_eq!(front(&rig), "bars");
    // A double click on the bar: the first click's change is taken back, and the bar is
    // typed. Return moves the playhead there: bar 3, beat 2 at 120 bpm is 4.5 s.
    rig.wait(1.0);
    rig.double_click(bar(&rig).bars.center());
    assert_eq!(front(&rig), "bars");
    rig.text("3 2");
    // While it is typed the keys are its: a digit takes up no tool, Space does not play.
    rig.key(Key::Space, NONE);
    assert!(!rig.app.playing());
    rig.key(Key::Enter, NONE);
    assert!((rig.cursor() - 4.5).abs() < 1e-6, "{}", rig.cursor());
    assert_eq!(rig.app.message(), "Playhead to bar 3 2");
    // The time, and Escape leaves the playhead where it was.
    rig.wait(1.0);
    rig.double_click(bar(&rig).time.center());
    rig.text("1:00");
    rig.key(Key::Escape, NONE);
    assert!((rig.cursor() - 4.5).abs() < 1e-6);
    rig.wait(1.0);
    rig.double_click(bar(&rig).time.center());
    rig.text("0:07.25");
    rig.key(Key::Enter, NONE);
    assert!((rig.cursor() - 7.25).abs() < 1e-6, "{}", rig.cursor());
    assert!(rig.texts_in(bar(&rig).position).contains(&"   0:07.250".to_string()));
    // What is neither is said; a press elsewhere ends the typing as Return does.
    rig.wait(1.0);
    rig.double_click(bar(&rig).bars.center());
    rig.text("soon");
    rig.playhead_to(1.0);
    assert_eq!(rig.app.message(), "“soon” is not a bar and beat");
}

#[test]
fn a_right_click_on_the_tempo_or_the_signature_lists_the_global_lanes() {
    let mut rig = Rig::new("bar-lanes");
    let key_shown = |rig: &Rig| rig.app.layout().keys.height() > 0.0;
    assert!(!key_shown(&rig));
    for (at, shown) in [(bar(&rig).tempo, true), (bar(&rig).signature, false)] {
        rig.right_click(at.center(), NONE);
        assert!(rig.app.context_menu_rect().unwrap().top() >= at.bottom(), "the list hangs under it");
        rig.choose("Key");
        assert_eq!(key_shown(&rig), shown);
    }
}

#[test]
fn the_palette_button_opens_the_palette_and_snap_names_its_grid() {
    let mut rig = Rig::new("bar-palette");
    let snap = rig.texts_in(bar(&rig).snap);
    assert!(snap.len() == 1 && snap[0].starts_with("1/"), "{snap:?}");
    rig.click(bar(&rig).palette.unwrap().center(), NONE);
    assert!(rig.app.palette().is_some());
}

#[test]
fn in_the_narrowest_window_the_centre_stays_whole_and_nothing_gives_way() {
    let mut rig = Rig::new("bar-narrow");
    rig.size = vec2(960.0, 600.0);
    rig.frame(vec![], NONE);
    rig.frame(vec![], NONE);
    let b = bar(&rig);
    // Without the tools' group the bar fits whole even here.
    assert_eq!(b.gave_way, GaveWay::Nothing);
    assert!((b.centre.center().x - 480.0).abs() < 1.0 && b.centre.left() > b.track_list.right());
    assert!(b.snap.left() > b.centre.right() && b.snap.right() <= 960.0);
}

#[test]
fn the_title_bar_names_the_window_and_a_press_on_it_leaves_the_next_press_to_the_window() {
    let mut rig = Rig::new("bar-title");
    rig.app.set_title_bar(true);
    rig.frame(vec![], NONE);
    let top = bar(&rig).rect.top();
    assert!(top > 0.0, "the top bar is under the title bar");
    let title = Rect::from_min_max(pos2(0.0, 0.0), pos2(bar(&rig).rect.right(), top));
    assert_eq!(rig.texts_in(title), ["Moody"]);
    // The system moves the window from the press and keeps its release: the next press,
    // on a button, is the window's all the same.
    rig.press(title.center(), NONE);
    rig.click(bar(&rig).snap.center(), NONE);
    assert_eq!(rig.app.setting("snap").as_deref(), Some("off"));
    // A double click zooms the window; the system does that, nothing of the project changes.
    rig.double_click(title.center());
    assert_eq!(rig.app.setting("snap").as_deref(), Some("off"));
}

#[test]
fn the_snap_button_turns_snap_off_for_every_project_and_cmd_then_snaps() {
    let mut rig = Rig::new("bar-snap");
    let snap = bar(&rig).snap.center();
    rig.click(snap, NONE);
    assert_eq!(rig.app.setting("snap").as_deref(), Some("off"));
    assert!(rig.texts_in(bar(&rig).snap)[0].starts_with("1/"), "off, it still names what ⌘ snaps to");
    // 120 bpm at 60 points per second: the grid is 0.25 s. Off, a drag of 1.15 s is 1.15 s.
    let (from, by) = (rig.at(2.0, 0, 0.6), vec2(69.0, 0.0));
    rig.drag(from, from + by, NONE);
    assert!((rig.items(0)[0].start - 1.15).abs() < 1e-6, "{}", rig.items(0)[0].start);
    // ⌘ does the opposite of the switch: it snaps, to the grid and to what is near.
    rig.key(Key::Z, CMD);
    rig.drag(from, from + by, CMD);
    assert_eq!(rig.items(0)[0].start, 1.25);
    assert!(rig.app.gesture_said().is_some_and(|does| does.starts_with("As the plain drag, not snapped")));
    // N turns it back on, and the drag snaps again.
    rig.key(Key::Z, CMD);
    rig.key(Key::N, NONE);
    assert_eq!(rig.app.setting("snap").as_deref(), Some("on"));
    rig.drag(from, from + by, NONE);
    assert_eq!(rig.items(0)[0].start, 1.25);
}

#[test]
fn a_double_click_on_the_signature_types_it_from_the_playheads_bar_on() {
    let mut rig = Rig::new("bar-signature");
    let signatures = |rig: &Rig| -> Vec<(u32, u32, u32)> {
        let tempo = &rig.app.session().project().props.tempo;
        tempo.signatures().iter().map(|s| (s.bar + 1, s.beats_per_bar, s.beat_unit)).collect()
    };
    assert_eq!(signatures(&rig), [(1, 4, 4)]);
    // At bar 1 it is the song's only signature that changes.
    rig.double_click(bar(&rig).signature.center());
    rig.text("3/4");
    rig.key(Key::Enter, NONE);
    assert_eq!(signatures(&rig), [(1, 3, 4)]);
    assert_eq!(rig.undo_title().as_deref(), Some("Set time signature"));
    rig.key(eframe::egui::Key::Z, CMD);
    assert_eq!(signatures(&rig), [(1, 4, 4)]);
    // At bar 9 one is added there and bar 1 keeps 4/4 (8 bars of 4/4 at 120 is 16 s).
    rig.playhead_to(16.0);
    rig.wait(1.0);
    rig.double_click(bar(&rig).signature.center());
    rig.look_at("typing", bar(&rig).signature.expand2(vec2(20.0, 4.0)));
    rig.text("7 8");
    rig.key(Key::Enter, NONE);
    assert_eq!(signatures(&rig), [(1, 4, 4), (9, 7, 8)]);
    assert!(rig.texts_in(bar(&rig).signature).contains(&"7/8".to_string()), "{:?}", rig.texts_in(bar(&rig).signature));
    // Again at bar 9, 6/8 changes that one; the value in force does nothing; Escape leaves it.
    rig.wait(1.0);
    rig.double_click(bar(&rig).signature.center());
    rig.text("6/8");
    rig.key(Key::Enter, NONE);
    assert_eq!(signatures(&rig), [(1, 4, 4), (9, 6, 8)]);
    let steps = rig.undo_title();
    rig.wait(1.0);
    rig.double_click(bar(&rig).signature.center());
    rig.text("6/8");
    rig.key(Key::Enter, NONE);
    rig.wait(1.0);
    rig.double_click(bar(&rig).signature.center());
    rig.text("5/4");
    rig.key(Key::Escape, NONE);
    assert_eq!((signatures(&rig), rig.undo_title()), (vec![(1, 4, 4), (9, 6, 8)], steps));
    // What is not a signature is said; a press elsewhere ends the typing as Return does.
    rig.wait(1.0);
    rig.double_click(bar(&rig).signature.center());
    rig.text("soon");
    rig.playhead_to(1.0);
    assert_eq!(rig.app.message(), "“soon” is not a signature: write it as 6/8");
}

/// Whether some text drawn in the last frame starts with `start`.
fn says(rig: &Rig, start: &str) -> bool {
    rig.texts().iter().any(|(_, t)| t.starts_with(start))
}

#[test]
fn a_press_on_a_button_keeps_its_tooltip_up_and_changes_what_it_says_in_place() {
    let mut rig = Rig::with_tracks("bar-tip-press", &["vocal"]);
    let comments = bar(&rig).comments.unwrap().center();
    let shown = rig.app.comments_shown();
    let (before, after) = if shown { ("Hide comments", "Show comments") } else { ("Show comments", "Hide comments") };
    assert!(rig.tip_at(comments).iter().any(|t| t.starts_with(before)));
    // In every frame of the press and after it: never a frame without the tip.
    rig.press(comments, NONE);
    assert_ne!(rig.app.comments_shown(), shown);
    assert!(says(&rig, before) || says(&rig, after), "the tip is up in the frame of the press");
    rig.frame(vec![], NONE);
    assert!(says(&rig, after) && !says(&rig, before), "and says what a press does now");
    rig.release(comments, NONE);
    assert!(says(&rig, after), "let go");
    // A pixel's move of the hand in the press does not hide it either.
    rig.move_to(comments + vec2(1.0, 0.0), NONE);
    assert!(says(&rig, after));
    // Off the button it goes, and back on it waits its rest again.
    rig.move_to(comments + vec2(0.0, 200.0), NONE);
    rig.frame(vec![], NONE);
    assert!(!says(&rig, after));
    rig.move_to(comments, NONE);
    rig.frame(vec![], NONE);
    assert!(!says(&rig, after), "a tip comes after a rest");
}
