//! How soon the window asks to come round again by itself: at once while something moves
//! in front, seldom behind another app. Read after frames with no events, as egui answers
//! any event with a frame at once. Each test first waits for the files' analysis, which
//! keeps its own pace while it runs and, on a loaded machine, outlasts the opening frames.

use std::time::Duration;

use crate::rig::*;
use eframe::egui::Key;

/// What the window asks for once the frames that answered events are past.
fn settled(rig: &mut Rig) -> Duration {
    rig.quiet_frame();
    rig.quiet_frame();
    rig.redraw_wait()
}

#[test]
fn playing_in_front_redraws_at_once_and_behind_another_app_ten_times_a_second() {
    let mut rig = Rig::new("pace-playing");
    rig.analysed();
    rig.key(Key::Space, NONE);
    assert!(rig.app.playing());
    assert_eq!(settled(&mut rig), Duration::ZERO, "the playhead moves at the display's rate");

    rig.behind();
    assert_eq!(settled(&mut rig), Duration::from_millis(100));
    assert!(rig.app.playing(), "playback goes on behind another app");
    let before = rig.app.session().view().cursor;
    rig.wait(0.1);
    assert!(rig.app.session().view().cursor > before, "the playhead still moves, at its slower pace");

    rig.in_front();
    assert_eq!(settled(&mut rig), Duration::ZERO, "back in front, at once");
    rig.key(Key::Space, NONE);
}

#[test]
fn stopped_the_window_ticks_four_times_a_second_in_front_and_once_behind_another_app() {
    let mut rig = Rig::new("pace-idle");
    rig.analysed();
    rig.wait(2.0);
    assert!(!rig.app.playing());
    assert_eq!(settled(&mut rig), Duration::from_millis(250));

    rig.behind();
    assert_eq!(settled(&mut rig), Duration::from_secs(1));

    rig.in_front();
    assert_eq!(settled(&mut rig), Duration::from_millis(250));
}

#[test]
fn the_mixer_in_its_own_window_with_the_keys_keeps_moody_in_front() {
    let mut rig = Rig::with_tracks("pace-panel", &["bass"]);
    rig.analysed();
    rig.own_windows();
    rig.open_mixer();
    rig.click(rig.mixer().window.center(), NONE);
    assert_eq!(rig.windows(), ["Mixer"]);
    rig.enter("Mixer");
    rig.key(Key::Space, NONE);
    rig.frame(vec![], NONE);
    assert!(rig.app.playing());
    assert_eq!(settled(&mut rig), Duration::ZERO, "the main window has not the keys, but Moody is in front");
    rig.leave();
    rig.key(Key::Space, NONE);
}
