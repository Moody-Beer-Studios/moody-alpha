//! Capture (R-7) in the window: `⇧R` puts what the armed tracks played on them, as one
//! undo step, whether or not anything was recording.

use crate::rig::*;
use eframe::egui::Key;
use std::time::{Duration, Instant};

fn rig(test: &str) -> Rig {
    let paths = vec![flat(&format!("{test}.wav"), 0.1)];
    let mut rig = Rig::open_on(test, paths, None, Some("capture_minutes = 0.5\n"), Some(moody_engine::Drive::Stepped));
    rig.arm(0, 1);
    rig
}

/// Lets the captured files load, so that their waveforms are drawn.
fn settle(rig: &mut Rig) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while rig.app.loading() > 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
        rig.frame(vec![], NONE);
    }
    rig.frame(vec![], NONE);
}

#[test]
fn shift_r_puts_what_was_played_while_stopped_at_the_playhead_as_one_undo_step() {
    let mut rig = rig("capture-stopped");
    rig.app.session_mut().view_mut().cursor = 5.0;
    rig.frame(vec![], NONE);
    rig.wait(2.0);
    let held = rig.app.layout().status_capture.expect("the status line says what is held");
    assert_eq!(rig.texts_in(held), ["0:02"]);

    rig.key(Key::R, SHIFT);
    settle(&mut rig);
    assert!(rig.app.message().starts_with("captured 1 take (0:02)"), "{}", rig.app.message());
    assert_eq!(rig.undo_title().as_deref(), Some("Capture"));
    let items = rig.items(0);
    assert_eq!(items.len(), 2, "{items:?}");
    let take = items.iter().find(|i| i.start > 4.0).expect("the captured item");
    assert_eq!(take.start, 5.0, "played while stopped, it lands at the playhead");
    assert!((take.len - 2.0).abs() < 0.05, "{}", take.len);
    assert!(!rig.app.playing() && !rig.app.recording(), "a capture leaves the transport alone");
    assert!(rig.app.layout().status_capture.is_none(), "nothing more is held");

    rig.key(Key::Z, CMD);
    assert_eq!(rig.items(0).len(), 1, "one undo takes the capture away");
}

#[test]
fn a_capture_of_playback_lands_where_it_was_heard_and_goes_over_what_is_there_as_a_take() {
    let mut rig = rig("capture-playing");
    rig.app.session_mut().view_mut().cursor = 1.0;
    rig.frame(vec![], NONE);
    rig.key(Key::Space, NONE);
    rig.wait(1.5);
    rig.key(Key::Space, NONE);
    rig.key(Key::R, SHIFT);
    settle(&mut rig);
    assert!(rig.app.message().starts_with("captured 1 take (0:01)"), "{}", rig.app.message());
    let track = rig.tracks()[0];
    assert!(track.lanes.len() >= 2, "over the item it is a take: {} lanes", track.lanes.len());
    let takes: Vec<_> = track.lanes[1..].iter().flat_map(|l| l.items.iter()).filter(|i| i.len > 1.0).collect();
    assert!(takes.iter().any(|i| (i.start - 1.0).abs() < 0.01), "played from 1 s, it starts there: {takes:?}");
    assert_eq!(rig.undo_title().as_deref(), Some("Capture"));
}
