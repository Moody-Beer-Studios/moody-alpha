//! Transients (D-8) and evening out levels (D-11) in the window: found in the background
//! once a file is loaded, shown with ⌥T, stepped through with Tab, snapped to, split at;
//! levels evened from the menu.

use super::*;
use std::path::PathBuf;

/// A 4 s, 48 kHz stereo file of noise hits at 0.3 s and every 0.25 s after it, alternately
/// at `level` and half of it, or every `every` seconds when given.
pub(crate) fn hits_wav(name: &str, level: f32, every: f64) -> PathBuf {
    hits_from(name, level, 0.3, every)
}

/// As `hits_wav`, the first hit at `first`.
fn hits_from(name: &str, level: f32, first: f64, every: f64) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let mut x = vec![0.0f32; 48_000 * 4];
    let mut seed = 0x2545_f491_u32;
    let mut at = first;
    let mut n = 0;
    while at < 3.8 {
        let start = (at * 48_000.0) as usize;
        let gain = if n % 2 == 0 { level } else { level * 0.5 };
        for (i, s) in x[start..].iter_mut().take(4_800).enumerate() {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            *s += gain * ((seed as f32 / u32::MAX as f32) * 2.0 - 1.0) * (-(i as f32) / 600.0).exp();
        }
        at += every;
        n += 1;
    }
    let stereo: Vec<f32> = x.iter().flat_map(|s| [*s, *s]).collect();
    moody_engine::save_wav(&path, 48_000, &stereo).unwrap();
    path
}

/// The hits of `hits_wav` every 0.25 s.
fn hit_times() -> Vec<f64> {
    (0..14).map(|n| 0.3 + 0.25 * n as f64).collect()
}

fn alt() -> Modifiers {
    Modifiers { alt: true, ..Modifiers::NONE }
}

fn cursor(rig: &Rig) -> f64 {
    rig.app.session().view().cursor
}

#[test]
fn alt_t_shows_the_transients_and_tab_steps_through_them() {
    let mut rig = Rig::open("transients-show", vec![hits_wav("transients-show.wav", 0.6, 0.25)]);
    rig.analysed();
    let item = rig.items(0)[0].clone();
    let found = rig.app.session().transients(&item).unwrap();
    assert_eq!(found.len(), 14, "{found:?}");
    assert!(found.iter().zip(hit_times()).all(|(f, w)| (f - w).abs() < 0.001), "{found:?}");
    let plain = rig.vertices;
    rig.key(Key::T, alt());
    assert!(rig.app.session().view().transients_shown);
    // Seven vertices a marker: a line and its notch.
    assert_eq!(rig.vertices - plain, 14 * 7);
    rig.key(Key::T, alt());
    assert_eq!(rig.vertices, plain, "⌥T again hides them");
    // Tab and ⇧Tab move the cursor from hit to hit, shown or not.
    rig.key(Key::Tab, NONE);
    assert!((cursor(&rig) - 0.3).abs() < 0.001, "{}", cursor(&rig));
    rig.key(Key::Tab, NONE);
    rig.key(Key::Tab, NONE);
    assert!((cursor(&rig) - 0.8).abs() < 0.001, "{}", cursor(&rig));
    rig.key(Key::Tab, SHIFT);
    assert!((cursor(&rig) - 0.55).abs() < 0.001, "{}", cursor(&rig));
}

#[test]
fn transients_too_close_to_tell_apart_are_not_drawn_until_zoomed_in() {
    // Every 40 ms: 2.4 points apart at the opening zoom.
    let mut rig = Rig::open("transients-dense", vec![hits_wav("transients-dense.wav", 0.6, 0.04)]);
    rig.analysed();
    let plain = rig.vertices;
    rig.key(Key::T, alt());
    assert_eq!(rig.vertices, plain, "too dense to draw");
    while rig.app.layout().pps * 0.04 < 6.0 {
        rig.key(Key::Equals, CMD);
    }
    assert!(rig.vertices > plain + 7 * 10, "zoomed in, they show");
}

#[test]
fn a_trimmed_edge_is_drawn_to_a_transient_shown() {
    let mut rig = Rig::open("transients-snap", vec![hits_wav("transients-snap.wav", 0.6, 0.25)]);
    rig.analysed();
    // The left edge dragged to just before the hit at 0.8 s lands on the grid without
    // transients shown, on the hit with them.
    let edge = rig.at(0.0, 0, 0.6) + vec2(1.0, 0.0);
    let to = rig.at(0.77, 0, 0.6);
    rig.drag(edge, to, NONE);
    let start = rig.items(0)[0].start;
    assert!((start - 0.8).abs() > 0.005, "without transients shown it is the grid's: {start}");
    rig.key(Key::Z, CMD);
    rig.key(Key::T, alt());
    rig.drag(edge, to, NONE);
    let start = rig.items(0)[0].start;
    assert!((start - 0.8).abs() < 0.001, "drawn to the hit: {start}");
}

#[test]
fn split_at_transients_from_the_items_menu() {
    let mut rig = Rig::open("transients-split", vec![hits_wav("transients-split.wav", 0.6, 0.25)]);
    rig.analysed();
    rig.click(rig.at(1.0, 0, 0.6), NONE);
    rig.right_click(rig.at(1.0, 0, 0.6), NONE);
    rig.choose("Split items at transients");
    let starts: Vec<f64> = rig.items(0).iter().map(|i| i.start).collect();
    assert_eq!(starts.len(), 15, "{starts:?}");
    assert_eq!(rig.undo_title().as_deref(), Some("Split items at transients"));
    rig.key(Key::Z, CMD);
    assert_eq!(rig.items(0).len(), 1);
}

#[test]
fn remove_silence_from_the_items_menu_and_the_tracks() {
    // A hit every second from 0.3 s, each dying away within a tenth of one.
    let mut rig = Rig::open("remove-silence", vec![hits_wav("remove-silence.wav", 0.6, 1.0)]);
    rig.analysed();
    let whole = rig.items(0)[0].clone();
    rig.look_at("before", rig.row_rect(0));
    rig.click(rig.at(whole.start + 1.0, 0, 0.6), NONE);
    rig.right_click(rig.at(whole.start + 1.0, 0, 0.6), NONE);
    rig.choose("Remove silence from items");
    let pieces = rig.items(0);
    let starts: Vec<f64> = pieces.iter().map(|i| i.start - whole.start).collect();
    assert_eq!(pieces.len(), 4, "a piece for each hit: {starts:?}");
    for (piece, hit) in pieces.iter().zip([0.3, 1.3, 2.3, 3.3]) {
        let (from, to) = (piece.start - whole.start, piece.end() - whole.start);
        assert!(from <= hit && hit - from < 0.05 && to - hit < 0.4, "{hit} s is kept, with little around it: {from}..{to}");
    }
    rig.look_at("after", rig.row_rect(0));
    assert_eq!(rig.undo_title().as_deref(), Some("Remove silence from items"));
    rig.key(Key::Z, CMD);
    assert_eq!(rig.items(0).len(), 1);

    // From the track's own menu, without an item selected.
    rig.key(Key::Escape, NONE);
    rig.right_click(rig.head(0).name.center(), NONE);
    rig.choose("Remove silence from tracks");
    assert_eq!(rig.items(0).len(), 4);
    assert_eq!(rig.undo_title().as_deref(), Some("Remove silence from tracks"));
}

#[test]
fn option_cuts_between_notes_and_with_snap_off_exactly_at_the_pointer() {
    // Hits every half second from 0.55 s: each 50 ms after a beat at 120 bpm.
    let mut rig = Rig::open("split-between-notes", vec![hits_from("split-between-notes.wav", 0.6, 0.55, 0.5)]);
    rig.analysed();
    let first = rig.items(0)[0].start;
    rig.click(rig.at(first + 0.5, 0, 0.5), ALT);
    let pieces = rig.items(0);
    assert_eq!(pieces.len(), 2);
    let cut = pieces[1].start - first;
    assert!((cut - (0.55 - moody_core::attacks::BEFORE_ATTACK)).abs() < 0.001, "just before the late note: {cut}");
    assert!((pieces[1].grid_point() - first - 0.5).abs() < 1e-6, "and meets the grid at the beat: {:?}", pieces[1].anchor);
    rig.look_at("between-notes", rig.row_rect(0));

    // With snap off, exactly where pressed, off the grid.
    rig.click(rig.app.layout().bar.snap.center(), NONE);
    let at = rig.at(first + 1.5, 0, 0.5);
    rig.click(at, ALT);
    let pieces = rig.items(0);
    assert_eq!(pieces.len(), 3);
    assert!((pieces[2].start - first - 1.5).abs() < 0.01, "{:?}", pieces[2]);
    // It keeps the anchor of the piece it was cut from: no new grid point was asked for.
    assert!((pieces[2].grid_point() - first - 0.5).abs() < 1e-6, "{:?}", pieces[2].anchor);
}

#[test]
fn option_shows_under_the_pointer_where_it_will_cut() {
    let mut rig = Rig::open("split-preview", vec![hits_from("split-preview.wav", 0.6, 0.55, 0.5)]);
    rig.analysed();
    let first = rig.items(0)[0].start;
    let beat = rig.at(first + 0.5, 0, 0.5);
    rig.move_to(beat, NONE);
    assert_eq!(rig.app.layout().split, None, "only with ⌥");
    rig.move_to(beat, ALT);
    // On the beat the cut moves to just before the note played a little late, and the line
    // shows it there, not under the pointer.
    let shown = rig.app.layout().split.expect("a line where it will cut");
    assert!((shown - first - (0.55 - moody_core::attacks::BEFORE_ATTACK)).abs() < 0.001, "before the note: {shown}");
    let x = rig.app.layout().lanes.left() + ((shown - rig.app.layout().scroll_t) * rig.app.layout().pps) as f32;
    rig.look_at("line-before-the-note", egui::Rect::from_center_size(pos2(x, beat.y), vec2(120.0, 80.0)));
    // With snap off, exactly under the pointer.
    rig.click(rig.app.layout().bar.snap.center(), NONE);
    let off = rig.at(first + 1.37, 0, 0.5);
    rig.move_to(off, ALT);
    let exact = rig.app.layout().split.expect("a line with snap off too");
    assert!((exact - first - 1.37).abs() < 0.01, "under the pointer: {exact}");
    // A click cuts where the line was.
    rig.click(rig.app.layout().bar.snap.center(), NONE);
    rig.move_to(beat, ALT);
    rig.click(beat, ALT);
    assert!((rig.items(0)[1].start - shown).abs() < 1e-9, "cut where shown");
    // Off any item there is nothing to cut, and no line.
    rig.move_to(rig.empty_lanes(), ALT);
    assert_eq!(rig.app.layout().split, None);
}

#[test]
fn even_out_brings_the_selected_items_to_one_level() {
    let paths = vec![hits_wav("even-loud.wav", 0.8, 0.25), hits_wav("even-quiet.wav", 0.2, 0.25)];
    let mut rig = Rig::open("transients-even", paths);
    rig.analysed();
    rig.click(rig.at(1.0, 0, 0.6), NONE);
    rig.click(rig.at(1.0, 1, 0.6), SHIFT);
    rig.right_click(rig.at(1.0, 1, 0.6), NONE);
    rig.choose("Even out item levels");
    rig.frame(vec![], NONE);
    let heard = |rig: &Rig, row: usize| {
        let item = &rig.items(row)[0];
        rig.app.session().loudness(item).unwrap() + item.gain_db
    };
    assert!((heard(&rig, 0) - heard(&rig, 1)).abs() < 0.05, "{} {}", heard(&rig, 0), heard(&rig, 1));
    // 12 dB apart, met halfway.
    let gains: Vec<f64> = (0..2).map(|row| rig.items(row)[0].gain_db).collect();
    assert!((gains[0] + 6.02).abs() < 0.1 && (gains[1] - 6.02).abs() < 0.1, "{gains:?}");
}

#[test]
fn tab_steps_over_the_transients_of_hidden_tracks() {
    let files = vec![hits_wav("transients-hidden-a.wav", 0.6, 0.25), hits_wav("transients-hidden-b.wav", 0.6, 0.4)];
    let mut rig = Rig::open("transients-hidden", files);
    rig.analysed();
    rig.key(Key::Tab, NONE);
    rig.key(Key::Tab, NONE);
    assert!((cursor(&rig) - 0.55).abs() < 0.001, "both tracks' hits: {}", cursor(&rig));
    rig.on_track(0, "track.hide", serde_json::json!({}));
    rig.app.session_mut().view_mut().cursor = 0.0;
    rig.key(Key::Tab, NONE);
    rig.key(Key::Tab, NONE);
    assert!((cursor(&rig) - 0.7).abs() < 0.001, "only the shown track's: {}", cursor(&rig));
}
