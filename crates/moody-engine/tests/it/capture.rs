//! Capture (R-7) on the simulated device: what the armed input played is kept in a ring
//! whatever the transport does, and handed out sample for sample, each stretch where it
//! was heard.

use moody_engine::sim::{self, INPUT_LATENCY_NS, OUTPUT_LATENCY_NS, RATE};
use moody_engine::{Audio, CaptureSpec, Captured, Drive, Engine, Media, TakeSpec, capture_bytes};
use moody_model::*;
use std::path::PathBuf;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("moody-capture-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Frames of the input's own latency, and of the round trip.
const IN: i64 = (INPUT_LATENCY_NS * RATE as u64 / 1_000_000_000) as i64;
const TRIP: i64 = ((INPUT_LATENCY_NS + OUTPUT_LATENCY_NS) * RATE as u64 / 1_000_000_000) as i64;

/// An engine on the stepped simulated device with an empty project, the input open and
/// capture keeping `ring` seconds of `tracks` (each with its input, counted from 1).
fn engine(ring: f64, tracks: &[(TrackId, u16, u16)]) -> Engine {
    let project = Project::new();
    let mut engine = Engine::simulated(Drive::Stepped);
    engine.set_project(&project, &Media::new());
    engine.open().unwrap();
    engine.set_capture(ring, specs(tracks));
    engine.open_input().unwrap();
    engine
}

fn specs(tracks: &[(TrackId, u16, u16)]) -> Vec<CaptureSpec> {
    tracks.iter().map(|&(track, first, count)| CaptureSpec { track, input: Input { first, count } }).collect()
}

/// Captures into `dir`, a file per stretch, and checks every one was written.
fn capture(engine: &mut Engine, dir: &std::path::Path) -> Vec<Captured> {
    let mut n = 0;
    let taken = engine.capture(|track| {
        n += 1;
        dir.join(format!("{track} {n}.wav"))
    });
    taken.into_iter().map(|c| c.unwrap()).collect()
}

/// Whether `file` holds input channels `first..` of the signal from signal frame `from`.
fn holds(file: &Captured, first: usize, from: i64) -> bool {
    let audio = Audio::load_wav(&file.path).unwrap();
    assert_eq!(audio.channels.len(), file.channels as usize);
    assert_eq!(audio.channels[0].len() as u64, file.frames);
    audio
        .channels
        .iter()
        .enumerate()
        .all(|(c, samples)| samples.iter().enumerate().all(|(i, s)| *s == sim::signal(first + c, from + i as i64)))
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.1 / RATE as f64
}

#[test]
fn a_capture_while_stopped_is_the_last_of_the_input_at_the_playhead_over_a_wrap_of_the_ring() {
    let dir = scratch("stopped");
    let track = TrackId::new();
    let mut engine = engine(2.0, &[(track, 1, 2)]);
    engine.seek(3.0);
    engine.advance(3.5);
    assert!((engine.capture_held() - 2.0).abs() < 1e-9, "held {}", engine.capture_held());

    let taken = capture(&mut engine, &dir);
    assert_eq!(taken.len(), 1, "{taken:?}");
    let file = &taken[0];
    assert_eq!((file.track, file.rate, file.channels, file.frames, file.playing), (track, RATE, 2, 2 * RATE as u64, false));
    assert_eq!(file.start, 3.0, "played while stopped, it lands at the playhead");
    // The last frame taken in is the one handed over last: the clock less the input latency.
    let last = (3.5 * RATE as f64) as i64 - IN;
    assert!(holds(file, 0, last - 2 * RATE as i64), "the last two seconds, sample for sample");

    // What was handed out is not handed out again; the ring runs on.
    assert_eq!(engine.capture_held(), 0.0);
    assert!(capture(&mut engine, &dir).is_empty());
    engine.advance(1.0);
    let again = capture(&mut engine, &dir);
    assert_eq!(again.len(), 1);
    assert!(holds(&again[0], 0, last), "it carries on from where the last capture ended");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_was_played_with_the_transport_running_lands_where_it_was_heard() {
    let dir = scratch("playing");
    let track = TrackId::new();
    let mut engine = engine(10.0, &[(track, 2, 1)]);
    engine.seek(10.0);
    engine.advance(1.0);
    engine.play();
    engine.advance(2.0);
    engine.stop();
    engine.advance(1.0);

    let taken = capture(&mut engine, &dir);
    assert_eq!(taken.len(), 3, "stopped, playing, stopped: {taken:?}");
    // The transport started with the buffer at one second; the input heard it a round trip
    // later. Before that the input was played while the playhead stood at 10, from the
    // first buffer on (what came in before it is too short to keep).
    let started = RATE as i64 + TRIP - IN;
    let (before, played, after) = (&taken[0], &taken[1], &taken[2]);
    assert_eq!((before.start, before.playing, before.channels), (10.0, false, 1));
    assert!(holds(before, 1, TRIP - IN));
    assert_eq!(before.frames, RATE as u64);
    assert!(played.playing);
    assert!(close(played.start, 10.0), "{}", played.start);
    assert!(holds(played, 1, started));
    assert_eq!(played.frames, 2 * RATE as u64);
    // Stopped, the playhead stands two seconds on.
    assert!(!after.playing);
    assert!(close(after.start, 12.0), "{}", after.start);
    assert!(holds(after, 1, started + 2 * RATE as i64));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_loop_gives_one_stretch_per_pass_each_at_the_loop_start() {
    let dir = scratch("loop");
    let track = TrackId::new();
    let mut engine = engine(10.0, &[(track, 1, 1)]);
    engine.set_loop(Some((10.0, 11.0)));
    engine.seek(10.0);
    engine.play();
    engine.advance(3.75);

    let taken = capture(&mut engine, &dir);
    // Before the first buffer the transport had not been heard of: too short to keep.
    assert_eq!(taken.len(), 4, "three passes and part of a fourth: {taken:?}");
    for (n, pass) in taken.iter().enumerate() {
        assert!(pass.playing);
        assert!(close(pass.start, 10.0), "pass {n} at {}", pass.start);
        let first = TRIP - IN + n as i64 * RATE as i64;
        assert!(holds(pass, 0, first), "pass {n}");
        let whole = if n < 3 { RATE as u64 } else { (3.75 * RATE as f64) as u64 - 3 * RATE as u64 - TRIP as u64 };
        assert_eq!(pass.frames, whole, "pass {n}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_track_armed_part_way_has_only_what_came_after_and_one_disarmed_has_nothing() {
    let dir = scratch("armed");
    let (first, second, third) = (TrackId::new(), TrackId::new(), TrackId::new());
    let mut engine = engine(10.0, &[(first, 1, 1), (third, 2, 1)]);
    engine.advance(1.0);
    engine.set_capture(10.0, specs(&[(first, 1, 1), (second, 2, 1)]));
    engine.advance(1.0);

    let taken = capture(&mut engine, &dir);
    assert_eq!(taken.iter().map(|c| c.track).collect::<Vec<_>>(), vec![first, second], "oldest first; the third let go");
    assert_eq!(taken[0].frames, 2 * RATE as u64 - TRIP as u64);
    assert!(holds(&taken[0], 0, TRIP - IN));
    // The second has what came in once it was armed.
    assert_eq!(taken[1].frames, RATE as u64);
    assert!(holds(&taken[1], 1, RATE as i64 - IN));
    assert_eq!(taken[1].start, 0.0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_was_recorded_is_left_out_and_a_lost_input_splits_the_stretch() {
    let dir = scratch("recorded");
    let track = TrackId::new();
    let mut engine = engine(20.0, &[(track, 1, 1)]);
    engine.advance(1.0);
    engine.record(vec![TakeSpec { path: dir.join("take.wav"), first: 0, count: 1 }]).unwrap();
    engine.advance(1.0);
    let take = engine.finish().remove(0).unwrap();
    engine.advance(1.0);
    engine.sim_unplug_input();
    let _ = engine.tick();
    engine.advance(0.5);
    engine.sim_plug();
    let _ = engine.tick();
    assert!(engine.input().is_some(), "the input is back");
    engine.advance(1.0);

    let taken = capture(&mut engine, &dir);
    assert_eq!(taken.len(), 3, "before the recording, after it, after the gap: {taken:?}");
    let total: u64 = taken.iter().map(|c| c.frames).sum();
    assert_eq!(total + take.frames, 4 * RATE as u64 - TRIP as u64, "everything that came in, once");
    assert!(holds(&taken[0], 0, TRIP - IN));
    assert!(holds(&taken[1], 0, TRIP - IN + (taken[0].frames + take.frames) as i64));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_ring_takes_four_bytes_a_frame_a_channel() {
    // Five minutes at 48 kHz: 57.6 MB for a mono track, 115.2 MB for a stereo one.
    assert_eq!(capture_bytes(300.0, 48_000, 1), 57_600_000);
    assert_eq!(capture_bytes(300.0, 48_000, 2), 115_200_000);
}

#[test]
fn the_capture_path_never_allocates_on_the_audio_thread() {
    // The allocator of this test binary aborts on any allocation inside the callbacks:
    // capture with a loop going round, arming and disarming, and captures between.
    let dir = scratch("alloc");
    let (a, b) = (TrackId::new(), TrackId::new());
    let mut engine = engine(1.0, &[(a, 1, 2)]);
    engine.set_loop(Some((0.0, 0.3)));
    engine.play();
    for n in 0..12 {
        engine.advance(0.2);
        let tracks: &[(TrackId, u16, u16)] = if n % 2 == 0 { &[(a, 1, 2), (b, 2, 1)] } else { &[(a, 1, 2)] };
        engine.set_capture(1.0, specs(tracks));
        if n % 4 == 3 {
            capture(&mut engine, &dir);
        }
        let _ = engine.tick();
    }
    let _ = std::fs::remove_dir_all(&dir);
}
