//! The Editor on an audio item (16a): a double click opens it in the view last used on the
//! item's track; in the Waveform view the gain line is dragged, drawn and erased, a stretch
//! selected off it is raised, lowered and put back by the keys; the item's fades and gain have handles there,
//! and Stretch adds, moves and removes warp markers. Each change is one undo step.

use crate::rig::*;
use eframe::egui::{self, Key, Pos2, Rect, pos2, vec2};
use moody_model::*;
use serde_json::json;

/// A window with two tracks of a 4 s item each, the first opened in the Editor by a double
/// click. The item plays its source from 0, so a source second is a second on the timeline.
fn opened(test: &str) -> (Rig, ItemId) {
    let mut rig = Rig::new(test);
    let id = rig.items(0)[0].id;
    rig.double_click(rig.at(1.0, 0, 0.5));
    rig.frame(vec![], NONE);
    assert_eq!(rig.app.editor_audio(), Some(id));
    (rig, id)
}

fn line(rig: &Rig) -> GainLine {
    rig.items(0)[0].gain_line.clone()
}

fn levels(rig: &Rig) -> Vec<(f64, f64)> {
    line(rig).points().iter().map(|p| ((p.t * 1e4).round() / 1e4, (p.v * 1e3).round() / 1e3)).collect()
}

fn wave(rig: &Rig) -> moody_ui::WaveLayout {
    rig.editor().audio.expect("the Editor shows an audio item")
}

/// The point at `secs` on the gain line's height for `db`.
fn on_line(rig: &Rig, secs: f64, db: f64) -> Pos2 {
    let e = rig.editor();
    pos2(e.x_of(secs), e.gain_y(db))
}

/// A point at `secs` near the waveform's foot, well off a flat gain line.
fn off_line(rig: &Rig, secs: f64) -> Pos2 {
    let e = rig.editor();
    pos2(e.x_of(secs), e.notes.bottom() - 30.0)
}

fn set_line(rig: &mut Rig, id: ItemId, points: &str) {
    rig.app.session_mut().run("item.set_gain_line", json!({ "item": id.to_string(), "points": points })).unwrap();
    rig.frame(vec![], NONE);
}

#[test]
fn a_double_click_opens_an_audio_item_in_waveform_then_in_the_view_last_used_on_its_track() {
    let (mut rig, first) = opened("audio-editor-open");
    assert_eq!(wave(&rig).view, moody_ui::AudioView::Waveform, "Waveform the first time");
    assert!(rig.texts_in(rig.editor().zone).iter().any(|t| t == "Pitch"));
    // Pitch is chosen on this track: its pitch is found, and the view says how far it has got.
    rig.click(wave(&rig).pitch_button.center(), NONE);
    assert_eq!(wave(&rig).view, moody_ui::AudioView::Pitch);
    rig.frame(vec![], NONE);
    let finding = rig.editor().pitch().and_then(|p| p.finding);
    assert!(finding.is_none() || rig.texts().iter().any(|(_, t)| t.starts_with("Finding the pitch… ")));
    rig.analysed();
    assert_eq!(rig.editor().pitch().unwrap().finding, None, "found");
    // Closed, and opened again on that track's item: in Pitch. The other track's: in Waveform.
    rig.key(Key::Num2, CMD);
    assert!(!rig.app.editor_shown());
    rig.app.session_mut().view_mut().selection.items.clear();
    rig.wait(1.0);
    rig.double_click(rig.at(2.0, 0, 0.5));
    rig.frame(vec![], NONE);
    assert_eq!((rig.app.editor_audio(), wave(&rig).view), (Some(first), moody_ui::AudioView::Pitch));
    rig.wait(1.0);
    rig.double_click(rig.at(2.0, 1, 0.5));
    rig.frame(vec![], NONE);
    assert_eq!((rig.app.editor_audio(), wave(&rig).view), (Some(rig.items(1)[0].id), moody_ui::AudioView::Waveform));
    // ⌘2 shows the selected audio item too.
    rig.key(Key::Num2, CMD);
    rig.app.session_mut().view_mut().selection.items = [first].into();
    rig.key(Key::Num2, CMD);
    assert_eq!(rig.app.editor_audio(), Some(first));
}

#[test]
fn a_drag_on_the_gain_line_moves_it_a_tenth_of_a_db_a_point_as_one_step() {
    let (mut rig, id) = opened("audio-editor-gain-drag");
    // The flat line: a drag makes a point where it was pressed.
    let from = on_line(&rig, 2.0, 0.0);
    rig.press(from, NONE);
    rig.move_to(from - vec2(0.0, 20.0), NONE);
    rig.move_to(from - vec2(0.0, 35.0), NONE);
    assert!(rig.texts_in(rig.editor().zone).iter().any(|t| t == "+3.5 dB"), "{:?}", rig.texts_in(rig.editor().zone));
    rig.release(from - vec2(0.0, 35.0), NONE);
    assert_eq!(levels(&rig), [(2.0, 3.5)]);
    assert_eq!(rig.undo_title().as_deref(), Some("Set the gain line"));
    rig.key(Key::Z, CMD);
    assert!(line(&rig).is_empty(), "one undo step");

    // A point, then the line between two: both of its points move.
    set_line(&mut rig, id, "1:0, 3:-6");
    rig.drag(on_line(&rig, 3.0, -6.0), on_line(&rig, 3.0, -6.0) + vec2(0.0, 20.0), NONE);
    assert_eq!(levels(&rig), [(1.0, 0.0), (3.0, -8.0)]);
    let mid = on_line(&rig, 2.0, line(&rig).db_at(2.0));
    rig.drag(mid, mid + vec2(0.0, 10.0), NONE);
    assert_eq!(levels(&rig), [(1.0, -1.0), (3.0, -9.0)]);
    // ⇧ finer: 0.01 dB a point. (On a point ⇧ at the press selects it instead: on the line
    // before it, which moves it.)
    rig.drag(on_line(&rig, 0.5, -1.0), on_line(&rig, 0.5, -1.0) - vec2(0.0, 50.0), SHIFT);
    assert_eq!(levels(&rig), [(1.0, -0.5), (3.0, -9.0)]);
    // ⇧ is read while dragging: up 10 points plain, 40 with ⇧, 10 plain again, and the level
    // never jumps back to what the whole drag would be at one rate.
    let from = on_line(&rig, 1.0, -0.5);
    rig.press(from, NONE);
    rig.move_to(from - vec2(0.0, 5.0), NONE);
    rig.move_to(from - vec2(0.0, 10.0), NONE);
    rig.move_to(from - vec2(0.0, 10.0), SHIFT);
    rig.move_to(from - vec2(0.0, 50.0), SHIFT);
    assert!(rig.texts_in(rig.editor().zone).iter().any(|t| t == "+0.90 dB"), "{:?}", rig.texts_in(rig.editor().zone));
    rig.move_to(from - vec2(0.0, 50.0), NONE);
    rig.move_to(from - vec2(0.0, 60.0), NONE);
    rig.release(from - vec2(0.0, 60.0), NONE);
    assert_eq!(levels(&rig), [(1.0, 1.9), (3.0, -9.0)]);
}

#[test]
fn draw_adds_a_point_at_the_height_pressed_and_a_drag_draws_the_line() {
    let (mut rig, _) = opened("audio-editor-draw");
    rig.click(on_line(&rig, 1.0, -6.0), ALT);
    assert_eq!(levels(&rig), [(1.0, -6.0)]);
    // Drawn from 2 to 3 s, rising from −12 to 0 dB: the line passes through what was drawn.
    rig.drag(on_line(&rig, 2.0, -12.0), on_line(&rig, 3.0, 0.0), ALT);
    let l = line(&rig);
    assert!(l.points().len() > 10, "a point every few points across: {}", l.points().len());
    assert!((l.db_at(2.5) + 6.0).abs() < 0.5, "{}", l.db_at(2.5));
    assert!((l.db_at(1.0) + 6.0).abs() < 1e-3, "the point before it stays: {}", l.db_at(1.0));
    assert_eq!(rig.undo_title().as_deref(), Some("Set the gain line"));
    // The foot of the waveform is silence.
    let foot = pos2(rig.editor().x_of(3.5), rig.editor().notes.bottom() - 1.0);
    rig.click(foot, ALT);
    assert_eq!(line(&rig).db_at(3.5), FADER_FLOOR_DB);
}

#[test]
fn option_click_takes_away_the_point_pressed() {
    let (mut rig, id) = opened("audio-editor-erase");
    set_line(&mut rig, id, "0.5:0, 1:-6, 1.5:0, 2:-6, 3:0");
    rig.click(on_line(&rig, 1.0, -6.0), ALT);
    assert_eq!(levels(&rig), [(0.5, 0.0), (1.5, 0.0), (2.0, -6.0), (3.0, 0.0)]);
    // Beside the points ⌥ is the pencil: it draws one.
    rig.click(off_line(&rig, 2.5), ALT);
    assert_eq!(line(&rig).points().len(), 5);
}

#[test]
fn option_draws_the_gain_line_and_takes_a_point_away() {
    let (mut rig, id) = opened("audio-editor-option");
    set_line(&mut rig, id, "0.5:0, 1:-6");
    rig.click(on_line(&rig, 2.0, -12.0), ALT);
    assert_eq!(levels(&rig), [(0.5, 0.0), (1.0, -6.0), (2.0, -12.0)]);
    rig.click(on_line(&rig, 1.0, -6.0), ALT);
    assert_eq!(levels(&rig), [(0.5, 0.0), (2.0, -12.0)]);
}

#[test]
fn a_stretch_selected_off_the_line_is_raised_and_lowered_by_the_keys_and_put_back_by_backspace() {
    let (mut rig, _) = opened("audio-editor-stretch");
    // After a press in the Editor, without a stretch, ⌫ does not delete the item: it says
    // what to do.
    rig.click(off_line(&rig, 3.0), NONE);
    rig.key(Key::Backspace, NONE);
    assert_eq!(rig.items(0).len(), 1);
    assert!(rig.app.message().starts_with("select a stretch of the waveform first"), "{}", rig.app.message());
    rig.drag(off_line(&rig, 1.0), off_line(&rig, 2.0), NONE);
    let (a, b) = wave(&rig).stretch.expect("a stretch is selected");
    assert!((a - 1.0).abs() < 0.01 && (b - 2.0).abs() < 0.01, "{a} {b}");
    rig.key(Key::ArrowUp, ALT);
    assert_eq!(line(&rig).points().len(), 4, "four points");
    assert_eq!(line(&rig).db_at(1.5), 1.0);
    assert_eq!(line(&rig).db_at(0.5), 0.0, "around it, as it was");
    rig.key(Key::ArrowDown, ALT | SHIFT);
    assert_eq!(line(&rig).db_at(1.5), 0.9);
    rig.key(Key::Backspace, NONE);
    assert!(line(&rig).is_empty(), "back to 0 dB, nothing left: {:?}", line(&rig));
    assert_eq!(rig.items(0).len(), 1);
    // A click lets go of the stretch and places the playhead.
    rig.click(off_line(&rig, 3.0), NONE);
    assert_eq!(wave(&rig).stretch, None);
    assert!((rig.cursor() - 3.0).abs() < 0.3, "{}", rig.cursor());
}

#[test]
fn a_stretch_selects_the_gain_points_inside_it_and_a_drag_on_one_moves_them_all() {
    let (mut rig, id) = opened("audio-editor-gain-select");
    set_line(&mut rig, id, "1:-6, 1.5:-6, 2.5:0, 3:-3");
    let selected = |rig: &Rig| wave(rig).selected;
    // A stretch over the first two takes them, and says so.
    rig.press(off_line(&rig, 0.8), NONE);
    rig.move_to(off_line(&rig, 1.2), NONE);
    rig.move_to(off_line(&rig, 1.7), NONE);
    assert!(rig.texts_in(rig.editor().zone).iter().any(|t| t.ends_with("s · 2 points")), "{:?}", rig.texts_in(rig.editor().zone));
    rig.release(off_line(&rig, 1.7), NONE);
    assert_eq!(selected(&rig), [0, 1]);
    assert!(wave(&rig).stretch.is_some());
    // A drag on one of them 20 points up raises both by 2 dB, the others stay: one step.
    let from = on_line(&rig, 1.0, -6.0);
    rig.press(from, NONE);
    rig.move_to(from - vec2(0.0, 10.0), NONE);
    rig.move_to(from - vec2(0.0, 20.0), NONE);
    assert!(rig.texts_in(rig.editor().zone).iter().any(|t| t == "−4.0 dB · 2 points"), "{:?}", rig.texts_in(rig.editor().zone));
    rig.release(from - vec2(0.0, 20.0), NONE);
    assert_eq!(levels(&rig), [(1.0, -4.0), (1.5, -4.0), (2.5, 0.0), (3.0, -3.0)]);
    rig.key(Key::Z, CMD);
    assert_eq!(levels(&rig), [(1.0, -6.0), (1.5, -6.0), (2.5, 0.0), (3.0, -3.0)], "one undo step");
    // ⇧ at the press adds what a stretch takes; ⌘-click takes one out.
    rig.drag(off_line(&rig, 2.2), off_line(&rig, 2.7), SHIFT);
    assert_eq!(selected(&rig), [0, 1, 2]);
    rig.click(on_line(&rig, 1.5, -6.0), CMD);
    assert_eq!(selected(&rig), [0, 2]);
    // A click on the waveform lets go of them all.
    rig.click(off_line(&rig, 3.5), NONE);
    assert_eq!((selected(&rig), wave(&rig).stretch), (vec![], None));
    // Clicked, with no stretch: a click selects a point alone, ⇧ adds; ⌥↑ raises them, ⌫ removes them.
    rig.click(on_line(&rig, 1.0, -6.0), NONE);
    rig.click(on_line(&rig, 3.0, -3.0), SHIFT);
    assert_eq!(selected(&rig), [0, 3]);
    rig.key(Key::ArrowUp, ALT);
    assert_eq!(levels(&rig), [(1.0, -5.0), (1.5, -6.0), (2.5, 0.0), (3.0, -2.0)]);
    rig.key(Key::Backspace, NONE);
    assert_eq!(levels(&rig), [(1.5, -6.0), (2.5, 0.0)]);
    assert_eq!(rig.items(0).len(), 1, "the item stays");
    // A plain click on one of several selects it alone, on release.
    rig.drag(off_line(&rig, 1.2), off_line(&rig, 2.8), NONE);
    assert_eq!(selected(&rig), [0, 1]);
    rig.click(on_line(&rig, 2.5, 0.0), NONE);
    assert_eq!(selected(&rig), [1]);
    // Escape during a stretch lets go of it; the points it took stay selected.
    rig.press(off_line(&rig, 1.2), NONE);
    rig.move_to(off_line(&rig, 1.4), NONE);
    rig.move_to(off_line(&rig, 1.7), NONE);
    rig.key(Key::Escape, NONE);
    rig.release(off_line(&rig, 1.7), NONE);
    assert_eq!((selected(&rig), wave(&rig).stretch), (vec![0], None));
}

#[test]
fn command_wheel_zooms_in_to_the_samples_and_command_option_wheel_the_waveform_s_height() {
    let (mut rig, _) = opened("audio-editor-zoom");
    let at = rig.editor().notes.center();
    for _ in 0..40 {
        wheel(&mut rig, at, vec2(0.0, -200.0), CMD);
    }
    let e = rig.editor();
    assert_eq!(e.pps, 48_000.0 * 16.0, "16 points a sample at most");
    let before = wave(&rig).zoom;
    wheel(&mut rig, at, vec2(0.0, -100.0), CMD | ALT);
    assert!(wave(&rig).zoom > before, "taller");
}

#[test]
fn a_fade_s_corner_sets_and_bends_it_a_double_click_cycles_its_shape_and_the_gain_tab_sets_the_item_s_gain() {
    let (mut rig, _) = opened("audio-editor-handles");
    let pps = rig.editor().pps as f32;
    // The fade in's corner, half a second in: not snapped, one undo step.
    let corner = wave(&rig).handles.corners[0].expect("the fade in's corner").center();
    rig.press(corner, NONE);
    rig.move_to(corner + vec2(0.25 * pps, 0.0), NONE);
    rig.move_to(corner + vec2(0.5 * pps, 0.0), NONE);
    assert!(rig.texts_in(rig.editor().zone).iter().any(|t| t == "Fade in · 0.500 s"), "{:?}", rig.texts_in(rig.editor().zone));
    rig.release(corner + vec2(0.5 * pps, 0.0), NONE);
    let fade = rig.items(0)[0].fade_in;
    assert!((fade.len - 0.5).abs() < 1e-3, "{}", fade.len);
    assert_eq!(rig.undo_title().as_deref(), Some("Set fade in"));
    // Its dot, pulled down: bent, the length kept.
    let dot = wave(&rig).handles.dots[0].expect("the dot where the fade ends");
    rig.drag(dot, dot + vec2(0.0, 30.0), NONE);
    let bent = rig.items(0)[0].fade_in;
    assert!(bent.bend != fade.bend && (bent.len - fade.len).abs() < 1e-9, "{bent:?}");
    // Escape takes a drag back.
    rig.press(dot, NONE);
    rig.move_to(dot + vec2(0.3 * pps, 0.0), NONE);
    rig.key(Key::Escape, NONE);
    rig.release(dot + vec2(0.3 * pps, 0.0), NONE);
    assert_eq!(rig.items(0)[0].fade_in, bent);
    // A double click on it: the next shape.
    rig.wait(1.0);
    rig.double_click(wave(&rig).handles.dots[0].unwrap());
    assert_eq!(rig.items(0)[0].fade_in.shape, bent.shape.next());
    // The fade out's corner, from the other end.
    let corner = wave(&rig).handles.corners[1].expect("the fade out's corner").center();
    rig.drag(corner, corner - vec2(0.25 * pps, 0.0), NONE);
    assert!((rig.items(0)[0].fade_out.len - 0.25).abs() < 1e-3, "{}", rig.items(0)[0].fade_out.len);

    // The gain tab: 0.1 dB a point, up louder; a double click puts it back.
    let tab = wave(&rig).handles.gain.expect("the gain tab");
    assert!(rig.texts_in(tab).iter().any(|t| t == "0.0 dB"), "{:?}", rig.texts_in(tab));
    rig.drag(tab.center(), tab.center() - vec2(0.0, 25.0), NONE);
    assert!((rig.items(0)[0].gain_db - 2.5).abs() < 1e-9, "{}", rig.items(0)[0].gain_db);
    assert!(rig.texts_in(tab).iter().any(|t| t == "+2.5 dB"), "{:?}", rig.texts_in(tab));
    assert_eq!(line(&rig), GainLine::default(), "the item's gain, not the gain line");
    rig.wait(1.0);
    rig.double_click(tab.center());
    assert_eq!(rig.items(0)[0].gain_db, 0.0);
}

fn markers(rig: &Rig) -> Vec<(f64, f64)> {
    let round = |x: f64| (x * 1e3).round() / 1e3;
    moody_core::warp::markers(&rig.items(0)[0]).into_iter().map(|(t, m)| (round(t), round(m.src))).collect()
}

#[test]
fn command_option_click_adds_a_warp_marker_a_drag_moves_it_and_the_sound_and_another_click_removes_it() {
    let (mut rig, _) = opened("audio-editor-warp");
    let pps = rig.editor().pps as f32;
    rig.click(off_line(&rig, 1.0), STRETCH);
    assert_eq!(markers(&rig).len(), 1, "{:?}", markers(&rig));
    let (at, src) = markers(&rig)[0];
    // Dragged half a second later, not snapped (⌘): the sound under it goes with it.
    let x = rig.editor().x_of(at);
    rig.drag(pos2(x, off_line(&rig, at).y), pos2(x + 0.5 * pps, off_line(&rig, at).y), STRETCH);
    assert_eq!(markers(&rig), [(((at + 0.5) * 1e3).round() / 1e3, src)]);
    assert_eq!(rig.undo_title().as_deref(), Some("Move warp marker"));
    // A drag where there is none adds one there and drags it.
    let under = rig.items(0)[0].source_at(3.0).unwrap();
    rig.drag(off_line(&rig, 3.0), off_line(&rig, 3.0) + vec2(0.1 * pps, 0.0), STRETCH);
    assert_eq!(markers(&rig).len(), 2, "{:?}", markers(&rig));
    assert_eq!(markers(&rig)[1], (3.1, (under * 1e3).round() / 1e3), "the sound that was under the pointer");
    // A click on the first removes it.
    let x = rig.editor().x_of(markers(&rig)[0].0);
    rig.click(pos2(x, off_line(&rig, 1.0).y), STRETCH);
    assert_eq!(markers(&rig).len(), 1, "{:?}", markers(&rig));
}

#[test]
fn a_warp_marker_is_dragged_without_keys_anywhere_down_it_and_command_takes_it_off_the_grid() {
    let (mut rig, _) = opened("audio-editor-warp-plain");
    let pps = rig.editor().pps as f32;
    // With ⌘⌥ held the badge says a click stretches, and the click adds a marker.
    rig.move_to(off_line(&rig, 1.0), STRETCH);
    assert_eq!(rig.app.pencil(), Some(moody_ui::Pencil::Stretch));
    rig.click(off_line(&rig, 1.0), STRETCH);
    let (at, src) = markers(&rig)[0];
    // Without keys the pointer shows it moves sideways, at its foot and halfway up.
    rig.wait(1.0);
    let x = rig.editor().x_of(at);
    let half = pos2(x, rig.editor().notes.center().y + 20.0);
    rig.move_to(half, NONE);
    assert_eq!(rig.pointer_shape(), egui::CursorIcon::ResizeHorizontal);
    // A plain click takes hold of it and changes nothing.
    rig.click(half, NONE);
    assert_eq!(markers(&rig), [(at, src)]);
    // A ⌘-drag moves it and the sound under it exactly with the pointer.
    rig.wait(1.0);
    rig.drag(half, half + vec2(0.237 * pps, 0.0), CMD);
    let (to, kept) = markers(&rig)[0];
    assert!((to - (at + 0.237)).abs() < 2e-3, "{to} from {at}");
    assert_eq!(kept, src, "the sound under it went along");
    assert_eq!(rig.undo_title().as_deref(), Some("Move warp marker"));
    // A plain drag lands it on the Editor's grid: on a sixteenth at 120 bpm or finer.
    rig.wait(1.0);
    let x = rig.editor().x_of(to);
    rig.drag(pos2(x, off_line(&rig, to).y), pos2(x + 0.3 * pps, off_line(&rig, to).y), NONE);
    let (snapped, _) = markers(&rig)[0];
    assert!((snapped * 16.0 - (snapped * 16.0).round()).abs() < 0.02, "on the grid: {snapped}");
    assert!((snapped - (to + 0.3)).abs() < 0.13, "near the pointer: {snapped}");
    assert_eq!(markers(&rig).len(), 1, "and no second marker");
}

fn wheel(rig: &mut Rig, at: Pos2, delta: egui::Vec2, modifiers: egui::Modifiers) {
    rig.move_to(at, modifiers);
    let event = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta,
        modifiers,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    };
    rig.frame(vec![egui::Event::PointerMoved(at), event], modifiers);
}

// ---- The Pitch view (16a, step 3) -------------------------------------------------------

/// A voice on "ah" whose pitch at a time is `hz`: its harmonics up to 5 kHz, as three
/// formants make them, 30 ms in and out.
fn sung(secs: f64, hz: impl Fn(f64) -> f64) -> Vec<f32> {
    let rate = 48_000.0;
    let formants = [(700.0, 90.0, 1.0), (1200.0, 110.0, 0.6), (2600.0, 160.0, 0.3)];
    let loud = |f: f64| formants.iter().map(|(at, w, l)| l / (1.0 + ((f - at) / (w * 0.5)).powi(2)).sqrt()).sum::<f64>();
    let (mut phase, len) = (0.0f64, (secs * rate) as usize);
    (0..len)
        .map(|i| {
            let f = hz(i as f64 / rate);
            phase += f / rate;
            let (mut sum, mut k) = (0.0, 1.0);
            while k * f < 5000.0 {
                sum += loud(k * f) * (std::f64::consts::TAU * k * phase).sin();
                k += 1.0;
            }
            let edge = (i.min(len - 1 - i) as f64 / (0.03 * rate)).min(1.0);
            (0.25 * sum * f / 1000.0 * edge) as f32
        })
        .collect()
}

/// Quiet noise, `secs` long: a breath.
fn breath(secs: f64, level: f32) -> Vec<f32> {
    let mut x = 0x2545_f491_4f6c_dd1du64;
    (0..(secs * 48_000.0) as usize)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            ((x >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * level
        })
        .collect()
}

/// A stereo file of `x` in Cargo's temp folder.
fn file(name: &str, x: &[f32]) -> std::path::PathBuf {
    let path = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let stereo: Vec<f32> = x.iter().flat_map(|s| [*s, *s]).collect();
    moody_engine::save_wav(&path, 48_000, &stereo).unwrap();
    path
}

/// Three notes sung with vibrato and a breath between them: G3, A3 and a C4 45 cents flat.
fn phrase() -> Vec<f32> {
    let vib = |hz: f64| move |t: f64| hz * 2f64.powf(0.35 / 12.0 * (std::f64::consts::TAU * 5.5 * t).sin());
    let mut x = sung(0.7, vib(196.0));
    x.extend(breath(0.15, 0.02));
    x.extend(sung(0.7, vib(220.0)));
    x.extend(breath(0.15, 0.02));
    x.extend(sung(0.9, vib(255.0)));
    x
}

/// The Editor opened on the only item of `path`, in the Pitch view, once its pitch is found.
fn in_pitch(test: &str, path: std::path::PathBuf) -> Rig {
    let mut rig = Rig::open(test, vec![path]);
    rig.analysed();
    rig.double_click(rig.at(0.3, 0, 0.5));
    rig.frame(vec![], NONE);
    rig.click(wave(&rig).pitch_button.center(), NONE);
    rig.analysed();
    rig.frame(vec![], NONE);
    rig
}

#[test]
fn the_pitch_view_finds_the_notes_sung_on_their_rows_and_names_the_one_selected() {
    let mut rig = in_pitch("audio-editor-pitch", file("audio-editor-pitch.wav", &phrase()));
    let e = rig.editor();
    let view = e.pitch().expect("the Pitch view").clone();
    assert_eq!(view.finding, None);
    assert!(!view.no_single_pitch);
    let bars: Vec<Rect> = view.notes.iter().map(|(_, r)| *r).collect();
    assert_eq!(bars.len(), 3, "{bars:?}");
    // G3, A3, and the flat C4 on the row of C4, in order, where they are sung.
    for (bar, (pitch, from)) in bars.iter().zip([(55.0, 0.0), (57.0, 0.85), (60.0, 1.7)]) {
        assert!((bar.center().y - e.pitch_y(pitch)).abs() < 0.5, "{pitch}: {bar:?}");
        assert!((e.time_at(bar.left()) - from).abs() < 0.05, "{pitch} starts at {}", e.time_at(bar.left()));
        assert!((3.0..=8.0).contains(&bar.height()));
    }
    // The rows were fitted to them.
    assert!(e.notes.y_range().contains(e.pitch_y(55.0)) && e.notes.y_range().contains(e.pitch_y(60.0)));
    // A click selects a note and says what it is; another takes its place; ⇧ adds.
    rig.click(bars[0].center(), NONE);
    let said = |rig: &Rig, start: &str| rig.texts_in(rig.editor().notes).into_iter().find(|t| t.starts_with(start));
    let g3 = said(&rig, "G3 ").expect("G3 is named");
    assert!(g3.contains(" ct · ±") && g3.ends_with("Hz"), "{g3}");
    rig.click(bars[2].center(), NONE);
    let c4 = said(&rig, "C4 −").expect("C4 is named");
    assert!(c4.contains("between B3 and C4"), "{c4}");
    assert!(said(&rig, "G3 ").is_none(), "one selected");
    rig.click(bars[1].center(), SHIFT);
    assert_eq!(rig.editor().pitch().unwrap().selected.len(), 2);
    // A click off them lets go of them and places the playhead.
    let off = pos2(rig.editor().x_of(2.2), rig.editor().pitch_y(72.0));
    rig.click(off, NONE);
    assert!(rig.editor().pitch().unwrap().selected.is_empty());
    assert!((rig.cursor() - 2.2).abs() < 0.3, "{}", rig.cursor());
}

#[test]
fn a_sound_with_no_single_pitch_says_so() {
    let rig = in_pitch("audio-editor-no-pitch", file("audio-editor-no-pitch.wav", &breath(2.0, 0.5)));
    assert!(rig.editor().pitch().expect("the Pitch view").no_single_pitch);
    assert!(rig.texts().iter().any(|(_, t)| t.starts_with("No single pitch here")));
}

/// The values the notes of the only item have, by the source second each edit is kept at.
fn shifts(rig: &Rig) -> Vec<(f64, f64)> {
    rig.items(0)[0].pitch.notes.iter().map(|e| (e.at, e.values.shift)).collect()
}

/// The bars of the notes in sight, in order.
fn bars(rig: &Rig) -> Vec<Rect> {
    rig.editor().pitch().expect("the Pitch view").notes.iter().map(|(_, r)| *r).collect()
}

#[test]
fn a_note_dragged_up_two_rows_is_shifted_two_semitones_heard_there_and_undone_in_one_step() {
    let mut rig = in_pitch("audio-editor-pitch-drag", file("audio-editor-pitch-drag.wav", &phrase()));
    let a3 = bars(&rig)[1];
    let row = rig.editor().row_h;
    rig.press(a3.center(), NONE);
    rig.move_to(a3.center() - vec2(0.0, row), NONE);
    rig.move_to(a3.center() - vec2(0.0, 2.0 * row), NONE);
    assert!(rig.texts_in(rig.editor().zone).iter().any(|t| t == "B3 · +2"), "{:?}", rig.texts_in(rig.editor().zone));
    rig.release(a3.center() - vec2(0.0, 2.0 * row), NONE);
    let edits = shifts(&rig);
    assert_eq!(edits.len(), 1, "only the note dragged: {edits:?}");
    assert!((edits[0].0 - 1.2).abs() < 0.1 && edits[0].1 == 2.0, "{edits:?}");
    assert_eq!(rig.undo_title().as_deref(), Some("Move sung notes"));
    // It is drawn where it is heard, and named so; the timeline says the item is tuned.
    rig.frame(vec![], NONE);
    assert!((bars(&rig)[1].center().y - rig.editor().pitch_y(59.0)).abs() < 0.5, "{:?}", bars(&rig)[1]);
    assert!(rig.texts_in(rig.editor().notes).iter().any(|t| t.starts_with("B3 ")), "{:?}", rig.texts_in(rig.editor().notes));
    assert!(rig.texts().iter().any(|(_, t)| t.ends_with("· tuned")), "the item says it is tuned");
    rig.key(Key::Z, CMD);
    assert!(rig.items(0)[0].pitch.is_empty(), "one undo step");
    rig.frame(vec![], NONE);
    assert!((bars(&rig)[1].center().y - rig.editor().pitch_y(57.0)).abs() < 0.5);
    assert!(!rig.texts().iter().any(|(_, t)| t.ends_with("· tuned")));

    // ⌘: to the cent.
    let a3 = bars(&rig)[1];
    rig.drag(a3.center(), a3.center() - vec2(0.0, 1.37 * row), CMD);
    assert!((shifts(&rig)[0].1 - 1.37).abs() < 1e-9, "{:?}", shifts(&rig));
}

/// The warp markers of the only item that moved, each by how far: (where now, how far).
fn moved_markers(rig: &Rig) -> Vec<(f64, f64)> {
    let it = rig.items(0)[0].clone();
    assert_eq!((it.start, it.offset()), (0.0, Some(0.0)), "the frame is the timeline");
    it.warp.markers().iter().map(|m| (m.at, m.at - m.src)).filter(|(_, by)| by.abs() > 1e-9).collect()
}

#[test]
fn a_note_dragged_sideways_starts_on_the_grid_its_neighbours_give_way_and_shift_keeps_one_direction() {
    let mut rig = in_pitch("audio-editor-pitch-time", file("audio-editor-pitch-time.wav", &phrase()));
    let plain = rig.items(0)[0].clone();
    let a3 = bars(&rig)[1];
    rig.press(a3.center(), NONE);
    rig.move_to(a3.center() + vec2(15.0, 0.0), NONE);
    rig.move_to(a3.center() + vec2(30.0, 0.0), NONE);
    let said = rig.texts_in(rig.editor().zone);
    assert!(said.iter().any(|t| t.starts_with("A3 · 0 · +") && t.ends_with(" s")), "{said:?}");
    rig.release(a3.center() + vec2(30.0, 0.0), NONE);
    assert_eq!(rig.undo_title().as_deref(), Some("Move sung notes"));
    // Its two edges moved by as much, its start onto the Editor's grid; the G3 and the C4
    // are heard where they were.
    let moved = moved_markers(&rig);
    assert_eq!(moved.len(), 2, "{moved:?}");
    let (start, later) = moved[0];
    assert!(later > 0.0 && (moved[1].1 - later).abs() < 1e-9, "{moved:?}");
    // The grid is in beats.
    let beat = 60.0 / rig.app.session().project().props.tempo.bpm_at(0.0);
    let grid = rig.app.editor_grid() * beat;
    assert!(((start / grid) - (start / grid).round()).abs() < 1e-6, "{start} is on the grid of {grid} s");
    let it = rig.items(0)[0].clone();
    for t in [0.3, 2.2] {
        assert!((it.source_at(t).unwrap() - plain.source_at(t).unwrap()).abs() < 1e-9, "{t}");
    }
    assert!(it.pitch.is_empty(), "in time alone");
    rig.key(Key::Z, CMD);
    assert!(rig.items(0)[0].warp.is_empty(), "one undo step");

    // ⇧ held: mostly sideways keeps the pitch, then mostly up keeps the time.
    let row = rig.editor().row_h;
    let a3 = bars(&rig)[1];
    rig.press(a3.center(), NONE);
    rig.move_to(a3.center() + vec2(30.0, -0.5 * row), SHIFT);
    assert!(rig.texts_in(rig.editor().zone).iter().any(|t| t.starts_with("A3 · 0 · +")));
    rig.move_to(a3.center() + vec2(30.0, -5.0 * row), SHIFT);
    rig.release(a3.center() + vec2(30.0, -5.0 * row), SHIFT);
    assert!(moved_markers(&rig).is_empty(), "the time kept");
    assert_eq!(shifts(&rig).iter().map(|(_, by)| *by).collect::<Vec<_>>(), [5.0]);
    rig.key(Key::Z, CMD);

    // ⌘: not snapped, as far as the pointer went.
    let a3 = bars(&rig)[1];
    let want = rig.editor().time_at(a3.center().x + 23.0) - rig.editor().time_at(a3.center().x);
    rig.drag(a3.center(), a3.center() + vec2(23.0, 0.0), CMD);
    let moved = moved_markers(&rig);
    assert!(moved.len() == 2 && (moved[0].1 - want).abs() < 1e-9, "{moved:?} for {want}");
}

#[test]
fn the_arrow_keys_shift_the_notes_selected_and_backspace_puts_them_back_as_sung() {
    let mut rig = in_pitch("audio-editor-pitch-keys", file("audio-editor-pitch-keys.wav", &phrase()));
    // Nothing selected: the keys say what to do, and ⌫ does not delete the item.
    rig.click(pos2(rig.editor().x_of(2.2), rig.editor().pitch_y(72.0)), NONE);
    rig.key(Key::ArrowUp, NONE);
    assert!(rig.app.message().starts_with("select a note first"), "{}", rig.app.message());
    rig.key(Key::Backspace, NONE);
    assert_eq!(rig.items(0).len(), 1);
    let b = bars(&rig);
    rig.click(b[0].center(), NONE);
    rig.click(b[2].center(), SHIFT);
    rig.key(Key::ArrowUp, NONE);
    rig.key(Key::ArrowUp, SHIFT);
    rig.key(Key::ArrowDown, ALT);
    rig.key(Key::ArrowUp, ALT | SHIFT);
    let edits = shifts(&rig);
    assert_eq!(edits.len(), 2, "G3 and C4: {edits:?}");
    assert!(edits.iter().all(|(_, s)| (s - 12.96).abs() < 1e-9), "{edits:?}");
    rig.key(Key::Backspace, NONE);
    assert!(rig.items(0)[0].pitch.is_empty());
    assert_eq!(rig.items(0).len(), 1);
    // ⌘A takes every note.
    rig.key(Key::A, CMD);
    assert_eq!(rig.editor().pitch().unwrap().selected.len(), 3);
}

#[test]
fn a_project_with_a_tuned_item_finds_its_notes_when_opened_so_that_it_is_heard_tuned() {
    let test = "audio-editor-pitch-reopened";
    let mut rig = in_pitch(test, file("audio-editor-pitch-reopened.wav", &phrase()));
    rig.click(bars(&rig)[1].center(), NONE);
    rig.key(Key::ArrowUp, NONE);
    assert_eq!(shifts(&rig).len(), 1);
    rig.app.write();
    let document = rig.app.store().unwrap().document();
    drop(rig);
    let mut rig = Rig::reopen(&format!("{test}-again"), &document);
    rig.analysed();
    let item = rig.items(0)[0].clone();
    assert_eq!(item.pitch.notes.len(), 1, "the edit was kept");
    assert!(!rig.app.editor_shown(), "with no Editor shown");
    assert!(rig.app.session().sung(item.source().unwrap()).is_some(), "its notes are found, for the engine to tune by");
}

/// The middle of the Pitch view's head button `what`.
fn head(rig: &Rig, what: moody_ui::PitchButton) -> Pos2 {
    let view = rig.editor().pitch().expect("the Pitch view").clone();
    view.head.iter().find(|(b, _)| *b == what).map(|(_, r)| r.center()).unwrap_or_else(|| panic!("{what:?} in {:?}", view.head))
}

/// The values of the item's note edit nearest source second `at`.
fn values_near(rig: &Rig, at: f64) -> Option<NoteValues> {
    let item = rig.items(0)[0].clone();
    item.pitch.notes.iter().find(|e| (e.at - at).abs() < 0.4).map(|e| e.values)
}

#[test]
fn the_head_corrects_sets_vibrato_and_ends_and_puts_back_on_the_notes_selected_or_all() {
    use moody_ui::PitchButton::*;
    let mut rig = in_pitch("audio-editor-pitch-head", file("audio-editor-pitch-head.wav", &phrase()));
    // None selected: Correct works on every note, at 100%.
    rig.click(head(&rig, Correct), NONE);
    let item = rig.items(0)[0].clone();
    assert_eq!(item.pitch.notes.len(), 3);
    assert!(item.pitch.notes.iter().all(|e| e.values.centre == 1.0), "{:?}", item.pitch.notes);
    assert_eq!(values_near(&rig, 2.15).unwrap().shift, 0.0, "the flat C4 goes to C4, the nearer");
    // A strength chosen changes nothing until Correct, or Q, runs at it on the note selected.
    rig.click(head(&rig, Strength(75)), NONE);
    assert_eq!(values_near(&rig, 0.35).unwrap().centre, 1.0);
    rig.click(bars(&rig)[0].center(), NONE);
    rig.key(Key::Q, NONE);
    assert_eq!(values_near(&rig, 0.35).unwrap().centre, 0.75);
    assert_eq!(values_near(&rig, 1.2).unwrap().centre, 1.0, "the others as they were");
    // V and E at the amounts chosen.
    rig.click(head(&rig, VibratoAmount(0)), NONE);
    rig.key(Key::V, NONE);
    rig.click(head(&rig, EndsAmount(150)), NONE);
    rig.click(head(&rig, Ends), NONE);
    let g3 = values_near(&rig, 0.35).unwrap();
    assert_eq!((g3.vibrato, g3.into.amount, g3.out.amount), (0.0, 1.5, 1.5));
    // As sung on the note selected; the others keep theirs.
    rig.click(head(&rig, AsSung), NONE);
    assert!(values_near(&rig, 0.35).is_none());
    assert_eq!(rig.items(0)[0].pitch.notes.len(), 2);
    // Wave shows and hides the sound behind the notes.
    assert!(rig.app.editor_wave());
    rig.click(head(&rig, Wave), NONE);
    assert!(!rig.app.editor_wave());
}

#[test]
fn a_band_selects_the_notes_it_touches_and_shift_adds() {
    let mut rig = in_pitch("audio-editor-pitch-tools", file("audio-editor-pitch-tools.wav", &phrase()));
    let b = bars(&rig);
    let from = pos2(b[0].left() + 10.0, b[1].top() - 20.0);
    rig.drag(from, pos2(b[1].right() - 10.0, b[0].bottom() + 10.0), NONE);
    assert_eq!(rig.editor().pitch().unwrap().selected.len(), 2, "G3 and A3");
    rig.drag(pos2(b[2].left() + 10.0, b[2].top() - 10.0), pos2(b[2].right() - 10.0, b[2].bottom() + 10.0), SHIFT);
    assert_eq!(rig.editor().pitch().unwrap().selected.len(), 3, "⇧ adds the C4");
    rig.key(Key::ArrowUp, NONE);
    assert_eq!(rig.items(0)[0].pitch.notes.len(), 3);
}

#[test]
fn an_ends_handle_dragged_sets_that_end_of_the_notes_selected_and_a_double_click_puts_it_back() {
    use moody_ui::NoteEnd;
    let mut rig = in_pitch("audio-editor-pitch-ends", file("audio-editor-pitch-ends.wav", &phrase()));
    let b = bars(&rig);
    rig.click(b[0].center(), NONE);
    rig.click(b[1].center(), SHIFT);
    let view = rig.editor().pitch().unwrap().clone();
    assert_eq!(view.handles.len(), 4, "two a note: {:?}", view.handles);
    let g3 = view.notes[0].0;
    let at = view.handles.iter().find(|(n, e, _)| *n == g3 && *e == NoteEnd::In).unwrap().2;
    // Up: the amount, 1% a point, on both notes.
    rig.press(at, NONE);
    rig.move_to(at - vec2(0.0, 20.0), NONE);
    rig.move_to(at - vec2(0.0, 40.0), NONE);
    let said = rig.texts_in(rig.editor().zone);
    assert!(said.iter().any(|t| t.starts_with("In 140% · ")), "{said:?}");
    rig.release(at - vec2(0.0, 40.0), NONE);
    for s in [0.35, 1.2] {
        assert!((values_near(&rig, s).unwrap().into.amount - 1.4).abs() < 1e-9, "{:?}", values_near(&rig, s));
    }
    // ⇧ keeps the direction gone further: sideways away from the note, 2 ms a point.
    let at = rig.editor().pitch().unwrap().handles.iter().find(|(n, e, _)| *n == g3 && *e == NoteEnd::In).unwrap().2;
    rig.press(at, NONE);
    rig.move_to(at + vec2(-15.0, -5.0), SHIFT);
    rig.move_to(at + vec2(-30.0, -10.0), SHIFT);
    rig.release(at + vec2(-30.0, -10.0), SHIFT);
    let v = values_near(&rig, 0.35).unwrap();
    assert!((v.into.amount - 1.4).abs() < 1e-9, "the amount stays: {v:?}");
    assert!(v.into.len.is_some_and(|l| l >= 0.06 - 1e-9), "60 ms longer: {v:?}");
    // A double click puts both values of the end back as sung, on both notes.
    let at = rig.editor().pitch().unwrap().handles.iter().find(|(n, e, _)| *n == g3 && *e == NoteEnd::In).unwrap().2;
    rig.double_click(at);
    for s in [0.35, 1.2] {
        let v = values_near(&rig, s).unwrap_or_default();
        assert_eq!((v.into.amount, v.into.len), (1.0, None), "{v:?}");
    }
}

/// The diamond of note `n` in the Pitch view.
fn formant_of(rig: &Rig, n: usize) -> moody_ui::FormantHandle {
    *rig.editor().pitch().unwrap().formants.iter().find(|h| h.note == n).expect("the note's diamond")
}

#[test]
fn a_formant_handle_dragged_moves_the_formants_of_the_notes_selected_and_a_double_click_puts_them_back() {
    let mut rig = in_pitch("audio-editor-pitch-formant", file("audio-editor-pitch-formant.wav", &phrase()));
    let b = bars(&rig);
    assert!(rig.editor().pitch().unwrap().formants.is_empty(), "no note is selected or moved");
    rig.click(b[0].center(), NONE);
    rig.click(b[1].center(), SHIFT);
    let view = rig.editor().pitch().unwrap().clone();
    let (g3, a3) = (view.notes[0].0, view.notes[1].0);
    assert_eq!(view.formants.len(), 2, "{:?}", view.formants);
    let at = formant_of(&rig, g3).at;
    assert!(at.y > b[0].bottom() && (at.x - b[0].center().x).abs() < 1.0, "under the middle of the bar: {at:?}, {:?}", b[0]);
    // Up 30 points: 1.5 semitones on both notes, the pitch untouched.
    rig.press(at, NONE);
    rig.move_to(at - vec2(0.0, 15.0), NONE);
    rig.move_to(at - vec2(0.0, 30.0), NONE);
    let said = rig.texts_in(rig.editor().zone);
    assert!(said.iter().any(|t| t == "Formant +1.50 st · smaller"), "{said:?}");
    rig.release(at - vec2(0.0, 30.0), NONE);
    for s in [0.35, 1.2] {
        let v = values_near(&rig, s).unwrap();
        assert_eq!((v.formant, v.shift), (1.5, 0.0), "{v:?}");
    }
    assert!(rig.texts_in(rig.editor().zone).iter().any(|t| t.ends_with(" · formant +1.5 st")), "the note's label says so");
    // ⇧ at the press is finer: down 30 points is 0.3.
    let at = formant_of(&rig, g3).at;
    rig.press(at, SHIFT);
    rig.move_to(at + vec2(0.0, 15.0), SHIFT);
    rig.move_to(at + vec2(0.0, 30.0), SHIFT);
    rig.release(at + vec2(0.0, 30.0), SHIFT);
    assert_eq!(values_near(&rig, 1.2).unwrap().formant, 1.2);
    // ⇧ is read while dragging, and what was dragged before it changed stays: down 10 plain
    // (−0.5), 20 with ⇧ (−0.2), up 20 plain (+1.0).
    let at = formant_of(&rig, g3).at;
    rig.press(at, NONE);
    rig.move_to(at + vec2(0.0, 5.0), NONE);
    rig.move_to(at + vec2(0.0, 10.0), NONE);
    rig.move_to(at + vec2(0.0, 10.0), SHIFT);
    rig.move_to(at + vec2(0.0, 30.0), SHIFT);
    let said = rig.texts_in(rig.editor().zone);
    assert!(said.iter().any(|t| t == "Formant +0.50 st · smaller"), "{said:?}");
    rig.move_to(at + vec2(0.0, 30.0), NONE);
    rig.move_to(at + vec2(0.0, 10.0), NONE);
    rig.release(at + vec2(0.0, 10.0), NONE);
    assert_eq!(values_near(&rig, 1.2).unwrap().formant, 1.5);
    rig.key(Key::Z, CMD);
    assert_eq!(values_near(&rig, 1.2).unwrap().formant, 1.2, "one undo step");
    // Escape takes a drag back.
    let at = formant_of(&rig, g3).at;
    rig.press(at, NONE);
    rig.move_to(at - vec2(0.0, 20.0), NONE);
    rig.key(Key::Escape, NONE);
    rig.release(at - vec2(0.0, 20.0), NONE);
    assert_eq!(values_near(&rig, 1.2).unwrap().formant, 1.2);
    // A note moved and not selected shows its diamond, faint and not taken.
    rig.click(b[2].center(), NONE);
    let faint = formant_of(&rig, a3);
    assert!(!faint.selected && faint.formant == 1.2, "{faint:?}");
    rig.click(b[0].center(), NONE);
    rig.click(b[1].center(), SHIFT);
    // A double click puts both back as sung.
    rig.double_click(formant_of(&rig, g3).at);
    for s in [0.35, 1.2] {
        assert_eq!(values_near(&rig, s).unwrap_or_default().formant, 0.0);
    }
}

#[test]
fn escape_takes_back_the_drag_of_an_ends_handle() {
    use moody_ui::NoteEnd;
    let mut rig = in_pitch("audio-editor-pitch-ends-escape", file("audio-editor-pitch-ends-escape.wav", &phrase()));
    rig.click(bars(&rig)[0].center(), NONE);
    let at = rig.editor().pitch().unwrap().handles.iter().find(|(_, e, _)| *e == NoteEnd::In).unwrap().2;
    rig.press(at, NONE);
    rig.move_to(at - vec2(0.0, 20.0), NONE);
    rig.move_to(at - vec2(0.0, 40.0), NONE);
    rig.key(Key::Escape, NONE);
    rig.release(at - vec2(0.0, 40.0), NONE);
    assert!(values_near(&rig, 0.35).is_none(), "{:?}", values_near(&rig, 0.35));
}

/// G3 gliding up to A3 over 30 ms at 0.7 s, legato, with vibrato: two notes that touch.
fn stepped() -> Vec<f32> {
    let vib = |t: f64| 2f64.powf(0.35 / 12.0 * (std::f64::consts::TAU * 5.5 * t).sin());
    sung(1.4, move |t| 196.0 * 2f64.powf(2.0 / 12.0 * ((t - 0.685) / 0.03).clamp(0.0, 1.0)) * vib(t))
}

/// The cuts of the Pitch view in sight.
fn cuts(rig: &Rig) -> Vec<moody_ui::PitchCut> {
    rig.editor().pitch().expect("the Pitch view").cuts.clone()
}

#[test]
fn option_click_on_a_sung_note_cuts_it() {
    let mut rig = in_pitch("audio-editor-pitch-option", file("audio-editor-pitch-option.wav", &stepped()));
    let b = bars(&rig);
    assert_eq!(b.len(), 2, "{b:?}");
    rig.click(b[0].center(), ALT);
    assert_eq!(bars(&rig).len(), 3, "{:?}", bars(&rig));
}

#[test]
fn option_cuts_a_note_at_a_step_onto_two_rows_and_a_cut_is_moved_and_removed_giving_back_the_first_note_s_values() {
    let mut rig = in_pitch("audio-editor-pitch-cuts", file("audio-editor-pitch-cuts.wav", &stepped()));
    let b = bars(&rig);
    assert_eq!(b.len(), 2, "{b:?}");
    let c = cuts(&rig);
    assert_eq!(c.len(), 1, "a cut where they touch: {c:?}");
    assert!((c[0].at - 0.7).abs() < 0.03, "{c:?}");
    // G3 without vibrato, to see whose values the joined note keeps.
    rig.click(b[0].center(), NONE);
    rig.click(head(&rig, moody_ui::PitchButton::VibratoAmount(0)), NONE);
    rig.click(head(&rig, moody_ui::PitchButton::Vibrato), NONE);
    assert_eq!(values_near(&rig, 0.35).map(|v| v.vibrato), Some(0.0));
    // A double click on the cut removes it: one note, with G3's values.
    rig.double_click(c[0].line.center());
    assert_eq!(bars(&rig).len(), 1, "joined: {:?}", bars(&rig));
    assert!(cuts(&rig).is_empty());
    let item = rig.items(0)[0].clone();
    assert_eq!(item.pitch.notes.len(), 1, "{:?}", item.pitch);
    assert_eq!(item.pitch.notes[0].values.vibrato, 0.0);
    // An ⌥-click at the step cuts it again, and each piece finds its own row.
    let joined = bars(&rig)[0];
    rig.click(pos2(rig.editor().x_of(0.7), joined.center().y), ALT);
    let b = bars(&rig);
    assert_eq!(b.len(), 2, "cut: {b:?}");
    let e = rig.editor();
    assert!((b[0].center().y - e.pitch_y(55.0)).abs() < 0.5, "G3 on its row: {:?}", b[0]);
    assert!((b[1].center().y - e.pitch_y(57.0)).abs() < 0.5, "A3 on its row: {:?}", b[1]);
    // A drag moves the cut, and the notes are found again either side of it.
    let c = cuts(&rig);
    assert_eq!(c.len(), 1);
    let (from, to) = (c[0].line.center(), c[0].line.center() + vec2(30.0, 0.0));
    rig.press(from, NONE);
    rig.move_to(from + vec2(15.0, 0.0), NONE);
    rig.move_to(to, NONE);
    assert!(rig.texts_in(rig.editor().zone).iter().any(|t| t.starts_with("Cut · ")));
    rig.release(to, NONE);
    let moved = cuts(&rig);
    assert_eq!(moved.len(), 1);
    let want = c[0].at + rig.editor().time_at(to.x) - rig.editor().time_at(from.x);
    assert!((moved[0].at - want).abs() < 0.01, "{} for {want}", moved[0].at);
    assert!((bars(&rig)[0].right() - to.x).abs() < 2.0, "G3 ends at the cut: {:?}", bars(&rig));
}

#[test]
fn an_end_of_a_note_is_dragged_in_time_and_a_click_there_selects_the_note() {
    let mut rig = in_pitch("audio-editor-pitch-stretch", file("audio-editor-pitch-stretch.wav", &phrase()));
    let a3 = bars(&rig)[1];
    let end = pos2(a3.right() - 2.0, a3.center().y);
    // A click inside its end selects it.
    rig.click(end, NONE);
    assert_eq!(rig.editor().pitch().unwrap().selected.len(), 1);
    assert!(rig.items(0)[0].warp.markers().is_empty());
    // A drag with ⌘ moves the end, not snapped: the sound is stretched to it.
    rig.press(end, STRETCH);
    rig.move_to(end + vec2(10.0, 0.0), CMD);
    rig.move_to(end + vec2(20.0, 0.0), CMD);
    assert!(rig.texts_in(rig.editor().zone).iter().any(|t| t.starts_with("End · ")));
    rig.release(end + vec2(20.0, 0.0), CMD);
    assert!(!rig.items(0)[0].warp.markers().is_empty(), "warped");
    let after = bars(&rig);
    assert_eq!(after.len(), 3);
    assert!((after[1].right() - (a3.right() + 20.0)).abs() < 2.0, "{:?} for {}", after[1], a3.right() + 20.0);
    assert!((after[1].left() - a3.left()).abs() < 1.0, "its start stays: {:?}", after[1]);
}

/// Four spoken-like bursts of noise, each a quarter of a second, at 0.8, 0.2, 0.8 and 0.4.
fn words() -> Vec<f32> {
    let mut x = vec![0.0f32; 48_000 * 5];
    let mut seed = 0x2545_f491_u32;
    for (n, level) in [0.8f32, 0.2, 0.8, 0.4].into_iter().enumerate() {
        let start = 24_000 + n * 48_000;
        for (i, s) in x[start..start + 12_000].iter_mut().enumerate() {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            *s = level * ((seed as f32 / u32::MAX as f32) * 2.0 - 1.0) * (-(i as f32) / 4800.0).exp();
        }
    }
    x
}

#[test]
fn gain_line_s_menu_clears_the_line_and_evens_out_the_words_as_one_step_each() {
    let mut rig = Rig::open("audio-editor-words", vec![file("audio-editor-words.wav", &words())]);
    rig.analysed();
    rig.double_click(rig.at(0.2, 0, 0.5));
    rig.frame(vec![], NONE);
    let button = wave(&rig).gain_menu.expect("the Waveform view has Gain line ▾");
    assert_eq!(rig.texts_in(button), ["Gain line ▾"]);
    rig.click(button.center(), NONE);
    assert_eq!(rig.menu_ids(), ["item.clear_gain_line", "item.even_out_words"]);
    rig.look("menu");
    rig.choose("Even out words");
    assert_eq!(rig.undo_title().as_deref(), Some("Even out words"));
    // The quiet word is raised, the loud ones lowered.
    let evened = line(&rig);
    assert!(evened.db_at(1.6) > 6.0 && evened.db_at(0.6) < -1.0, "{evened:?}");
    rig.look_at("evened", rig.editor().notes);
    rig.click(button.center(), NONE);
    rig.choose("Clear the gain line");
    assert!(line(&rig).is_empty());
}
