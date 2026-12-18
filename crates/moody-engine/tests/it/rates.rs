//! An input at another rate than the output, and an input changed between takes: a USB
//! interface at 44.1 kHz beside speakers at 48 kHz, after a first take on another device.

use moody_engine::sim::{self, INPUT_LATENCY_NS, OUTPUT_LATENCY_NS, RATE};
use moody_engine::{Audio, Choice, Drive, Engine, Hear, Media, Monitor, SimSpec, Take, TakeSpec};
use moody_model::*;
use std::path::PathBuf;

const DB6: f32 = sim::LEVELS[0];
const LATE: i64 = (INPUT_LATENCY_NS * RATE as u64 / 1_000_000_000) as i64;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("moody-rates-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// An engine on `devices` with one empty track, its output open.
fn engine(devices: Vec<SimSpec>) -> (Engine, TrackId) {
    let mut project = Project::new();
    let track = Track::new("Track");
    let id = track.id;
    let slot = TrackSlot { parent: Parent::Root, index: 0 };
    Op::InsertTrack { slot, track }.apply(&mut project).unwrap();
    let mut engine = Engine::simulated_with(Drive::Stepped, devices);
    engine.set_project(&project, &Media::new());
    engine.open().unwrap();
    (engine, id)
}

/// The built-in pair, and a one-input interface at `rate`.
fn with_jam(rate: u32) -> Vec<SimSpec> {
    vec![SimSpec::new("Built-in", 2, 2), SimSpec::new("Jam", 0, 1).input_at(rate)]
}

fn choose_input(engine: &mut Engine, name: &str) {
    engine.choose(Choice { input: Some(name.into()), ..Choice::default() }).unwrap();
    let _ = engine.tick();
}

/// Records `secs` of input channel `first` (from 0) with the transport running.
fn take(engine: &mut Engine, path: PathBuf, first: u16, secs: f64) -> (Take, f64, f64) {
    engine.play();
    engine.advance(0.2);
    let began = engine.pos();
    engine.record(vec![TakeSpec { path, first, count: 1 }]).unwrap();
    engine.advance(secs);
    let take = engine.finish().remove(0).unwrap();
    engine.stop();
    engine.advance(0.1);
    (take, began, secs)
}

fn loudest(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0f32, |m, s| m.max(s.abs()))
}

fn close(got: f32, want: f32) -> bool {
    (got / want - 1.0).abs() < 0.02
}

/// The pitch of the plucks in `samples` at `rate`: from the rising zero crossings while one
/// sounds.
fn pitch(samples: &[f32], rate: u32) -> f64 {
    let rising: Vec<usize> = (1..samples.len()).filter(|i| samples[i - 1] < 0.0 && samples[*i] >= 0.0).collect();
    let periods: Vec<usize> = rising.windows(2).map(|w| w[1] - w[0]).filter(|p| *p < rate as usize / 100).collect();
    rate as f64 * periods.len() as f64 / periods.iter().sum::<usize>() as f64
}

#[test]
fn a_take_after_the_input_changed_to_another_rate_and_width_holds_the_new_inputs_signal() {
    let dir = scratch("changed");
    let (mut engine, _) = engine(with_jam(44_100));
    engine.open_input().unwrap();
    assert_eq!(engine.input(), Some(("Built-in", RATE, 2)));
    let (first, ..) = take(&mut engine, dir.join("first.wav"), 1, 1.0);
    assert_eq!((first.rate, first.frames), (RATE, RATE as u64));
    assert!(close(first.peak, sim::LEVELS[1]), "the second input of the first device: {}", first.peak);

    choose_input(&mut engine, "Jam");
    assert_eq!(engine.input(), Some(("Jam", 44_100, 1)));
    engine.advance(0.3);
    assert_eq!(engine.take_input_peaks().len(), 1, "the meters are the new input's");
    engine.advance(1.0);
    let meter = engine.take_input_peaks()[0];
    assert!(close(meter, DB6), "the meter shows the new input: {meter}");

    for n in 0..3 {
        let (second, began, secs) = take(&mut engine, dir.join(format!("second {n}.wav")), 0, 2.0);
        assert_eq!((second.rate, second.channels, second.lost), (44_100, 1, 0));
        assert!(second.frames.abs_diff((secs * 44_100.0) as u64) <= 1, "two seconds of its own frames: {}", second.frames);
        assert!(close(second.peak, DB6), "take {n} is as loud as the meter said: {}", second.peak);
        let audio = Audio::load_wav(&second.path).unwrap();
        assert_eq!(audio.rate, 44_100);
        assert_eq!(loudest(&audio.channels[0]), second.peak, "the peak told is the file's");
        // Sample for sample what the input gave from some frame of its own clock on, one
        // latency late: nothing scaled, converted or left out.
        let given = |k: u64| sim::signal_at(0, k as f64 * RATE as f64 / 44_100.0 - LATE as f64);
        let samples = &audio.channels[0];
        let first = (0..44_100 * 30).find(|k| samples.iter().enumerate().all(|(i, s)| *s == given(k + i as u64)));
        assert!(first.is_some(), "take {n} is the input's signal from some frame of its clock on");
        assert!((pitch(&audio.channels[0], 44_100) - sim::PLUCK_HZ).abs() < 1.0, "at its own rate the pitch is right");
        // Placed where the transport was when its first frame was played to.
        let expected = began - (OUTPUT_LATENCY_NS + INPUT_LATENCY_NS) as f64 / 1e9;
        let start = second.start.unwrap();
        assert!((start - expected).abs() < 1.5 / 44_100.0, "take {n} placed at {start}, expected {expected}");
    }

    // And back: nothing of the 44.1 kHz input is left behind.
    choose_input(&mut engine, "Built-in");
    let (third, ..) = take(&mut engine, dir.join("third.wav"), 0, 1.0);
    assert_eq!((third.rate, third.frames), (RATE, RATE as u64));
    assert!(close(third.peak, DB6), "{}", third.peak);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What an armed track hears of an input at `rate` over `secs`, the left channel.
fn heard(engine: &mut Engine, secs: f64) -> Vec<f32> {
    engine.advance_heard(secs).as_chunks::<2>().0.iter().map(|f| f[0]).collect()
}

fn monitored_at(rate: u32) {
    let dir = scratch(&format!("monitor-{rate}"));
    let (mut engine, track) = engine(vec![SimSpec::new("Pair", 2, 2).input_at(rate)]);
    engine.open_input().unwrap();
    engine.advance(0.3);
    assert_eq!(loudest(&heard(&mut engine, 0.5)), 0.0, "{rate}: nothing monitors yet");
    // Set while the stream is already open.
    engine.set_monitors(vec![Monitor { track, input: Input { first: 1, count: 1 }, when: Hear::Always }]);
    engine.advance(0.2);
    let check = |engine: &mut Engine, what: &str| {
        let left = heard(engine, 4.0);
        assert!(close(loudest(&left), DB6), "{rate}, {what}: as loud as the input: {}", loudest(&left));
        let hz = pitch(&left, RATE);
        assert!((hz - sim::PLUCK_HZ).abs() < 1.0, "{rate}, {what}: at the input's pitch, not {hz} Hz");
        // A pluck sounds for 0.4 s of every 0.5: were the ring to run dry or be dropped
        // from, more of it would be silent.
        let silent = left.iter().filter(|s| **s == 0.0).count() as f64 / left.len() as f64;
        assert!((silent - 0.2).abs() < 0.01, "{rate}, {what}: {silent} of it is silent");
    };
    check(&mut engine, "stopped");
    engine.play();
    engine.advance(0.1);
    check(&mut engine, "playing");
    let (taken, ..) = take(&mut engine, dir.join("take.wav"), 0, 1.0);
    assert!(close(taken.peak, DB6));
    check(&mut engine, "after a recording");
    // An input that comes back is heard again.
    engine.close_input();
    let _ = engine.tick();
    assert_eq!(loudest(&heard(&mut engine, 0.5)), 0.0);
    engine.open_input().unwrap();
    engine.advance(0.2);
    check(&mut engine, "opened again");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_input_at_44100_is_monitored_through_an_output_at_48000() {
    monitored_at(44_100);
}

#[test]
fn an_input_faster_than_the_output_is_monitored_too() {
    // The simulated output runs at 48 kHz only: 52 245 Hz into it is 48 kHz into 44.1.
    monitored_at(52_245);
    monitored_at(96_000);
}

#[test]
fn monitoring_starts_when_the_input_changes_to_one_at_another_rate() {
    let (mut engine, track) = engine(with_jam(44_100));
    engine.set_monitors(vec![Monitor { track, input: Input { first: 1, count: 1 }, when: Hear::Always }]);
    engine.open_input().unwrap();
    engine.advance(0.2);
    assert!(close(loudest(&heard(&mut engine, 1.0)), DB6));
    choose_input(&mut engine, "Jam");
    engine.advance(0.2);
    let left = heard(&mut engine, 2.0);
    assert!(close(loudest(&left), DB6), "{}", loudest(&left));
    assert!((pitch(&left, RATE) - sim::PLUCK_HZ).abs() < 1.0);
}
