//! Recording and monitoring in the window when the input changes between takes to a device
//! at another rate than the output: a one-input interface at 44.1 kHz beside speakers at
//! 48 kHz. On simulated devices; nothing real is opened.

use crate::rig::*;
use eframe::egui::Key;
use moody_engine::SimSpec;
use moody_engine::sim::PLUCK_EVERY;
use std::time::{Duration, Instant};

/// One track with an item of a constant 0.1 from 0 to 3 s, on a built-in pair and a
/// one-input interface at 44.1 kHz.
fn rig(test: &str) -> Rig {
    let devices = vec![SimSpec::new("Built-in", 2, 2), SimSpec::new("Jam", 0, 1).input_at(44_100)];
    Rig::with_devices(test, vec![flat(&format!("{test}.wav"), 0.1)], devices)
}

/// Records on the armed tracks from `at` for about two seconds after the pre-roll, with the
/// settings as they come (two bars of pre-roll, half a second of post-roll), and waits for
/// the take to be an item.
fn record(rig: &mut Rig, at: f64) {
    rig.app.session_mut().view_mut().cursor = at;
    rig.frame(vec![], NONE);
    rig.key(Key::R, NONE);
    assert!(rig.app.recording(), "{}", rig.app.message());
    for _ in 0..24 {
        rig.wait(0.25);
    }
    rig.key(Key::R, NONE);
    // The post-roll runs on the wall clock, so how much the device ran in it varies.
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut ran = 0.0;
    while rig.app.recording() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
        rig.wait(0.02);
        ran += 0.02;
    }
    assert!(!rig.app.recording());
    // Run it on to a whole number of plucks, so that what follows meets them where it
    // always does: a meter read a quarter second late, or a punch point that a pluck's
    // attack falls just before (R-10), failed one run in a few on a busy machine.
    let pad = (ran / PLUCK_EVERY).ceil() * PLUCK_EVERY - ran;
    if pad > 1e-9 {
        rig.wait(pad);
    }
    while rig.app.loading() > 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
        rig.frame(vec![], NONE);
    }
    rig.frame(vec![], NONE);
}

fn loudest(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0f32, |m, s| m.max(s.abs()))
}

/// The pitch of the simulated input's plucks in what was heard (interleaved stereo at
/// 48 kHz), from the left channel's rising zero crossings: those a period of 100 to 480 Hz
/// apart, which leaves out the gaps between plucks and the ripple a resampler leaves in them.
fn pitch(heard: &[f32]) -> f64 {
    let left: Vec<f32> = heard.as_chunks::<2>().0.iter().map(|f| f[0]).collect();
    let rising: Vec<usize> = (1..left.len()).filter(|i| left[i - 1] < 0.0 && left[*i] >= 0.0).collect();
    let periods: Vec<usize> = rising.windows(2).map(|w| w[1] - w[0]).filter(|p| (100..480).contains(p)).collect();
    48_000.0 * periods.len() as f64 / periods.iter().sum::<usize>() as f64
}

#[test]
fn a_take_after_the_input_changed_to_another_rate_is_as_loud_as_its_meter_and_plays_at_its_pitch() {
    let mut rig = rig("rates-take");
    rig.arm(0, 1);
    rig.wait(0.5);
    record(&mut rig, 5.0);
    assert!(rig.app.message().contains("peak -6."), "{}", rig.app.message());
    let first = rig.items(0).last().unwrap().clone();
    let rate_of = |rig: &Rig, item: &moody_model::Item| {
        let source = item.source().expect("an audio item");
        rig.app.session().project().source(source).unwrap().rate
    };
    assert_eq!(rate_of(&rig, &first), 48_000);

    // The input becomes the interface: one channel, 44.1 kHz.
    rig.app.run_menu("audio.panel");
    rig.frame(vec![], NONE);
    rig.settings_choose("audio.input", "Jam");
    assert_eq!(rig.app.devices_chosen().input.as_deref(), Some("Jam"));
    let from = rig.settings_row("audio.now.input").value;
    assert!(from.starts_with("Jam · 44.1 kHz · 1 input · "), "{from}");
    rig.key(Key::Escape, NONE);
    // The status line says the input's rate, as it is not the output's.
    let input = rig.app.layout().status_input.expect("the status line says the input");
    assert_eq!(rig.texts_in(input), ["Jam", "44.1 kHz"]);
    // A pluck begins every half second, at a phase the wall-clock post-roll above leaves
    // open: the meter falls 5 dB in a quarter of a second, so it is read every frame for
    // half a second and its highest is the pluck's peak.
    rig.wait(0.25);
    let mut meter = rig.meter(0);
    for _ in 0..30 {
        rig.wait(1.0 / 60.0);
        let now = rig.meter(0);
        if now.db[0] > meter.db[0] {
            meter = now;
        }
    }
    assert!(meter.input && meter.db[0] > -7.0 && meter.db[0] < -5.0, "the meter shows the new input: {meter:?}");

    for at in [10.0, 20.0] {
        record(&mut rig, at);
        // The level the meter showed is the level of the take, and the window says so.
        assert!(rig.app.message().contains("peak -6."), "{}", rig.app.message());
        assert!(rig.texts().iter().any(|(_, t)| t.contains("peak -6.")), "the status line says it");
        let take = rig.items(0).last().unwrap().clone();
        assert_eq!(rate_of(&rig, &take), 44_100, "the take keeps the input's own rate");
        assert!((take.start - at).abs() < 1e-6 && (take.len - 2.0).abs() < 0.3, "{take:?}");
    }

    // Played back through the 48 kHz output it is as long, as loud and as high as it was.
    rig.toggle_arm(0);
    rig.app.session_mut().view_mut().cursor = 10.0;
    rig.frame(vec![], NONE);
    rig.key(Key::Space, NONE);
    let heard = rig.listen(1.9);
    assert!((loudest(&heard) / 0.5012 - 1.0).abs() < 0.03, "{}", loudest(&heard));
    assert!((pitch(&heard) - 220.0).abs() < 1.0, "the take plays at {} Hz", pitch(&heard));
    let after = rig.listen(1.0);
    assert_eq!(loudest(&after[48_000..]), 0.0, "and ends where its item does");
}

#[test]
fn monitoring_set_to_always_after_a_take_hears_an_input_at_another_rate() {
    let mut rig = rig("rates-monitor");
    rig.arm(0, 1);
    rig.wait(0.5);
    record(&mut rig, 5.0);
    rig.app.run_menu("audio.panel");
    rig.frame(vec![], NONE);
    rig.settings_choose("audio.input", "Jam");
    rig.key(Key::Escape, NONE);
    rig.wait(0.5);
    assert_eq!(loudest(&rig.listen(1.0)), 0.0, "the track's monitor is off");
    let id = rig.tracks()[0].id;
    rig.app.session_mut().run("track.toggle_monitor", serde_json::json!({ "track": id.to_string() })).unwrap();

    rig.palette("Setting: Input monitoring", &["always"]);
    assert_eq!(rig.app.setting("monitoring").as_deref(), Some("always"));
    rig.wait(0.5);
    let stopped = rig.listen(2.0);
    assert!((loudest(&stopped) / 0.5012 - 1.0).abs() < 0.03, "stopped, the input is heard: {}", loudest(&stopped));
    assert!((pitch(&stopped) - 220.0).abs() < 1.0, "at its own pitch, not {} Hz", pitch(&stopped));
    assert!(!rig.texts().iter().any(|(_, t)| t.contains("monitoring is off")), "nothing stands in its way");

    // Playing, where nothing else sounds, and after another take.
    rig.app.session_mut().view_mut().cursor = 30.0;
    rig.frame(vec![], NONE);
    rig.key(Key::Space, NONE);
    rig.wait(0.2);
    let playing = rig.listen(2.0);
    assert!((loudest(&playing) / 0.5012 - 1.0).abs() < 0.03, "playing: {}", loudest(&playing));
    rig.key(Key::Space, NONE);
    record(&mut rig, 40.0);
    rig.wait(0.3);
    let again = rig.listen(2.0);
    assert!((loudest(&again) / 0.5012 - 1.0).abs() < 0.03, "after a take: {}", loudest(&again));
    assert!((pitch(&again) - 220.0).abs() < 1.0);
}

#[test]
fn a_punch_plays_and_keeps_the_input_past_its_end_until_space_which_puts_the_playhead_back() {
    let mut rig = rig("punch-plays-on");
    rig.arm(0, 1);
    rig.wait(0.5);
    // A punch from 5 to 6 s, asked for with the playhead at 4.5 s.
    rig.app.session_mut().view_mut().range = Some((5.0, 6.0));
    rig.app.session_mut().view_mut().cursor = 4.5;
    rig.frame(vec![], NONE);
    let before = rig.items(0).len();
    rig.key(Key::R, NONE);
    assert!(rig.app.recording(), "{}", rig.app.message());
    let deadline = Instant::now() + Duration::from_secs(30);
    while rig.cursor() < 7.5 && Instant::now() < deadline {
        rig.wait(0.25);
    }
    // Well past the punch-out and its post-roll: nothing has stopped.
    assert!(rig.cursor() >= 7.5 && rig.app.playing() && rig.app.recording(), "at {}", rig.cursor());
    rig.key(Key::Space, NONE);
    while (rig.app.recording() || rig.app.loading() > 0) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
        rig.wait(0.02);
    }
    rig.frame(vec![], NONE);
    assert!(!rig.app.playing() && !rig.app.recording());
    // The take is the punch; what came in after it is behind its right edge.
    let take = rig.items(0).last().unwrap().clone();
    assert_eq!(rig.items(0).len(), before + 1);
    // Once its file is analysed, its edges may have been fitted to the attacks there (R-10),
    // the punch-in kept as its grid point.
    let near = |t: f64, at: f64| (t - at).abs() <= moody_core::attacks::MOST;
    assert!((take.grid_point() - 5.0).abs() < 1e-6, "{:?}", take.anchor);
    assert!(near(take.start, 5.0) && near(take.end(), 6.0), "{} to {}", take.start, take.end());
    let source = rig.app.session().project().source(take.source().unwrap()).unwrap().clone();
    let held = source.frames as f64 / source.rate as f64 - take.offset().unwrap() - take.len;
    assert!(held > 1.0, "{held} s of input are kept past the punch-out");
    assert_eq!(rig.cursor(), 4.5, "Space puts the playhead back where it was");
}
