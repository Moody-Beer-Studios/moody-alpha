//! Outputs of a track's own (T-5), the monitor section (X-8) and choosing a device, on
//! simulated devices of 2, 4 and 8 outputs, one that fails to open and one that goes away.

use moody_engine::sim::RATE;
use moody_engine::{Drive, Engine, Event, Listen, Media, SimSpec};
use moody_model::*;

// Any allocation inside the simulated callbacks aborts the test run (B-5): the new paths
fn devices() -> Vec<SimSpec> {
    vec![SimSpec::new("Speakers", 2, 2), SimSpec::new("Quad", 4, 2), SimSpec::new("Helix", 8, 8), SimSpec::broken("Broken", 4, 2)]
}

/// A project of tracks that each play a constant: a track at 0.5, one at 0.25.
struct Doc {
    project: Project,
    media: Media,
}

impl Doc {
    fn new() -> Self {
        Self { project: Project::new(), media: Media::new() }
    }

    fn track(&mut self, level: f32, change: impl FnOnce(&mut TrackProps)) -> TrackId {
        let source = SourceId::new();
        let samples = vec![level; 4 * RATE as usize];
        let frames = samples.len() as u64;
        Op::AddSource(Source { id: source, path: String::new(), hash: String::new(), rate: RATE, channels: 1, frames })
            .apply(&mut self.project)
            .unwrap();
        self.media.insert(source, moody_engine::Audio::new(RATE, vec![samples]));
        let mut track = Track::new("Track");
        change(&mut track.props);
        let (id, lane) = (track.id, track.lanes[0].id);
        let project = &self.project;
        let slot = TrackSlot { parent: Parent::Root, index: project.tracks.len() };
        Op::InsertTrack { slot, track }.apply(&mut self.project).unwrap();
        Op::InsertItem { lane, item: Item::new(source, 0.0, 4.0, 0.0) }.apply(&mut self.project).unwrap();
        id
    }

    fn master(&mut self, change: impl FnOnce(&mut Master)) {
        let mut props = self.project.props.clone();
        change(&mut props.master);
        Op::SetProject { props }.apply(&mut self.project).unwrap();
    }

    fn engine(&self, output: &str) -> Engine {
        let mut engine = Engine::simulated_with(Drive::Stepped, devices());
        engine.set_project(&self.project, &self.media);
        engine.choose(moody_engine::Choice { output: Some(output.into()), ..Default::default() }).unwrap();
        engine.open().unwrap();
        engine
    }
}

/// The peak of each channel of an interleaved block, past the first 10 ms (the items'
/// anti-click ramps).
fn peaks(heard: &[f32], channels: usize) -> Vec<f32> {
    let skip = RATE as usize / 100 * channels;
    let mut out = vec![0.0f32; channels];
    for frame in heard[skip..].chunks_exact(channels) {
        for (o, s) in out.iter_mut().zip(frame) {
            *o = o.max(s.abs());
        }
    }
    out
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn a_track_with_outputs_of_its_own_plays_there_and_not_in_the_master() {
    let mut doc = Doc::new();
    doc.track(0.5, |_| {});
    doc.track(0.25, |p| p.output = Some(Output::pair(3)));
    let mut engine = doc.engine("Quad");
    assert_eq!(engine.channels(), Some(4));
    engine.play();
    let heard = peaks(&engine.advance_heard_all(0.5), 4);
    assert!(near(heard[0], 0.5) && near(heard[1], 0.5), "the mix on 1–2: {heard:?}");
    assert!(near(heard[2], 0.25) && near(heard[3], 0.25), "the track on 3–4: {heard:?}");
    // The master's meter is the master's alone.
    assert!(near(engine.take_peak()[0], 0.5));
}

#[test]
fn one_output_gets_left_and_right_halved_and_the_master_can_go_elsewhere() {
    let mut doc = Doc::new();
    doc.track(0.5, |p| p.pan = -1.0);
    doc.track(0.25, |p| p.output = Some(Output { first: 8, count: 1 }));
    doc.master(|m| m.output = Some(Output::pair(5)));
    let mut engine = doc.engine("Helix");
    engine.play();
    let heard = peaks(&engine.advance_heard_all(0.5), 8);
    let want = [0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.25];
    assert!(heard.iter().zip(want).all(|(h, w)| near(*h, w)), "{heard:?}");
}

#[test]
fn outputs_the_device_does_not_have_fall_back_to_the_master_on_1_and_2() {
    let mut doc = Doc::new();
    doc.track(0.5, |_| {});
    doc.track(0.25, |p| p.output = Some(Output::pair(3)));
    doc.master(|m| m.output = Some(Output::pair(5)));
    assert!(!moody_engine::has_output(Output::pair(3), Some(2)) && moody_engine::has_output(Output::pair(3), None));
    let mut engine = doc.engine("Speakers");
    engine.play();
    let heard = peaks(&engine.advance_heard_all(0.5), 2);
    assert!(near(heard[0], 0.75) && near(heard[1], 0.75), "{heard:?}");

    // On a device that has 3–4 but not 5–6, the track goes there and the master stays on 1–2.
    engine.choose(moody_engine::Choice { output: Some("Quad".into()), ..Default::default() }).unwrap();
    let heard = peaks(&engine.advance_heard_all(0.5), 4);
    assert!(near(heard[0], 0.5) && near(heard[2], 0.25), "{heard:?}");
}

#[test]
fn the_monitor_section_works_on_the_master_s_outputs_alone_and_not_on_its_meter() {
    let mut doc = Doc::new();
    doc.track(0.5, |p| p.pan = -1.0);
    doc.track(0.25, |p| p.output = Some(Output::pair(3)));
    let mut engine = doc.engine("Quad");
    engine.play();
    engine.set_listen(Listen { gain: 0.1, mono: false, swap: false });
    engine.advance(0.1);
    let heard = peaks(&engine.advance_heard_all(0.5), 4);
    assert!(near(heard[0], 0.05) && heard[1] == 0.0, "dimmed: {heard:?}");
    assert!(near(heard[2], 0.25), "the track's own outputs are not dimmed: {heard:?}");
    assert!(near(engine.take_peak()[0], 0.5), "the meter reads the master, before the monitor section");

    engine.set_listen(Listen { gain: 1.0, mono: true, swap: false });
    engine.advance(0.1);
    let heard = peaks(&engine.advance_heard_all(0.5), 4);
    assert!(near(heard[0], 0.25) && near(heard[1], 0.25), "mono: {heard:?}");
    engine.set_listen(Listen { gain: 1.0, mono: false, swap: true });
    engine.advance(0.1);
    let heard = peaks(&engine.advance_heard_all(0.5), 4);
    assert!(heard[0] == 0.0 && near(heard[1], 0.5), "swapped: {heard:?}");
    engine.set_listen(Listen { gain: 0.0, mono: false, swap: false });
    engine.advance(0.1);
    let heard = peaks(&engine.advance_heard_all(0.5), 4);
    assert!(heard[0] == 0.0 && heard[1] == 0.0 && near(heard[2], 0.25), "muted: {heard:?}");
}

#[test]
fn the_monitor_fx_play_on_the_master_s_outputs_alone_and_never_in_a_render() {
    let mut doc = Doc::new();
    doc.track(0.5, |p| p.pan = -1.0);
    doc.track(0.25, |p| p.output = Some(Output::pair(3)));
    let mut engine = doc.engine("Quad");
    engine.play();
    let utility = |db: f64| {
        let mut slot = FxSlot::new(FxKind::Builtin { name: "utility".into(), params: [("gain".to_string(), db)].into() });
        slot.id = "00000000-0000-4000-8000-000000000001".parse().unwrap();
        slot
    };
    engine.set_monitor_fx(vec![utility(-6.0206)]);
    engine.advance(0.1);
    let heard = peaks(&engine.advance_heard_all(0.5), 4);
    assert!(near(heard[0], 0.25), "the master's outputs hear it: {heard:?}");
    assert!(near(heard[2], 0.25), "a track's own outputs do not: {heard:?}");
    assert!(near(engine.take_peak()[0], 0.5), "nor does the master's meter");
    // A change of a parameter is heard.
    engine.set_monitor_fx(vec![utility(0.0)]);
    engine.advance(0.1);
    let heard = peaks(&engine.advance_heard_all(0.5), 4);
    assert!(near(heard[0], 0.5), "{heard:?}");
    engine.set_monitor_fx(vec![utility(-60.0)]);
    engine.advance(0.1);
    // A render's graph is compiled with a rack of its own, so it never has them.
    let mut rack = moody_engine::Rack::default();
    let mut kernels = moody_engine::KernelCache::default();
    let plan =
        moody_engine::compile_in(&doc.project, &doc.media, RATE as f64, moody_engine::Quality::Offline, &mut kernels, &mut rack);
    let rendered = moody_engine::render(std::sync::Arc::new(plan), 0.0, 0.5);
    assert!(near(rendered.iter().fold(0f32, |m, x| m.max(x.abs())), 0.5));
    engine.set_monitor_fx(Vec::new());
    engine.advance(0.1);
    assert!(near(peaks(&engine.advance_heard_all(0.5), 4)[0], 0.5));
}

#[test]
fn a_change_of_the_monitor_gain_glides_rather_than_jumps() {
    let mut doc = Doc::new();
    doc.track(0.5, |_| {});
    let mut engine = doc.engine("Speakers");
    engine.play();
    engine.advance(0.1);
    engine.set_listen(Listen { gain: 0.0, mono: false, swap: false });
    let heard = engine.advance_heard(0.1);
    let biggest_step = heard
        .as_chunks::<2>()
        .0
        .iter()
        .map(|f| f[0])
        .collect::<Vec<_>>()
        .windows(2)
        .map(|w| (w[0] - w[1]).abs())
        .fold(0.0, f32::max);
    assert!(biggest_step < 0.01, "{biggest_step}");
    assert_eq!(heard[heard.len() - 2], 0.0);
}

#[test]
fn the_devices_are_listed_and_the_one_chosen_is_opened_with_its_outputs() {
    let mut engine = Engine::simulated_with(Drive::Stepped, devices());
    let list = engine.devices().unwrap();
    let names: Vec<(&str, u16, bool)> = list.outputs.iter().map(|d| (d.name.as_str(), d.channels, d.default)).collect();
    assert_eq!(names, [("Speakers", 2, true), ("Quad", 4, false), ("Helix", 8, false), ("Broken", 4, false)]);
    assert_eq!(engine.open().unwrap(), Event::Opened { device: "Speakers".into(), rate: RATE, channels: 2 });
    let opened = engine.choose(moody_engine::Choice { output: Some("Helix".into()), ..Default::default() }).unwrap();
    assert_eq!(opened, Some(Event::Opened { device: "Helix".into(), rate: RATE, channels: 8 }));
    assert_eq!((engine.device(), engine.channels(), engine.fallback()), (Some("Helix"), Some(8), None));
}

#[test]
fn a_device_that_fails_to_open_gives_way_to_the_default_and_says_so() {
    let mut engine = Engine::simulated_with(Drive::Stepped, devices());
    engine.open().unwrap();
    let opened = engine.choose(moody_engine::Choice { output: Some("Broken".into()), ..Default::default() }).unwrap();
    assert_eq!(opened, Some(Event::Opened { device: "Speakers".into(), rate: RATE, channels: 2 }));
    assert_eq!(engine.fallback(), Some("Broken could not be opened; using Speakers"));
    // It is not tried again every second.
    for _ in 0..3 {
        engine.advance(0.5);
        assert!(engine.tick().is_empty());
    }
}

#[test]
fn changing_the_device_while_playing_plays_on_from_where_it_was() {
    let mut doc = Doc::new();
    doc.track(0.5, |_| {});
    let mut engine = doc.engine("Speakers");
    engine.play();
    engine.advance(0.5);
    engine.choose(moody_engine::Choice { output: Some("Quad".into()), ..Default::default() }).unwrap();
    assert!(engine.playing());
    engine.advance(0.25);
    assert!((engine.pos() - 0.75).abs() < 1e-9, "{}", engine.pos());
    assert!(near(peaks(&engine.advance_heard_all(0.2), 4)[0], 0.5));
}

#[test]
fn a_device_in_use_that_goes_away_pauses_falls_back_and_comes_back_paused() {
    let mut doc = Doc::new();
    doc.track(0.5, |_| {});
    let mut engine = doc.engine("Helix");
    engine.open_input().unwrap();
    engine.play();
    engine.advance(0.5);
    assert!(engine.sim_remove("Helix"));
    let events = engine.tick();
    assert!(events.contains(&Event::Changed), "{events:?}");
    assert!(!engine.playing(), "paused where the audio stopped");
    let events = engine.tick();
    assert!(events.contains(&Event::Opened { device: "Speakers".into(), rate: RATE, channels: 2 }), "{events:?}");
    assert_eq!(engine.fallback(), Some("Helix is not connected; using Speakers"));
    // The input went with it, and is opened again on the default.
    let _ = engine.tick();
    assert_eq!(engine.input().map(|i| i.0), Some("Speakers"));

    engine.sim_add(SimSpec::new("Helix", 8, 8));
    let events = engine.tick();
    assert!(events.contains(&Event::Changed), "the device chosen is back: {events:?}");
    let events = engine.tick();
    assert!(events.contains(&Event::Opened { device: "Helix".into(), rate: RATE, channels: 8 }), "{events:?}");
    assert_eq!(engine.fallback(), None);
    engine.advance(0.2);
    assert!(!engine.playing(), "nothing starts playing by itself");
}

#[test]
fn the_input_chosen_is_opened_and_the_devices_cannot_change_while_recording() {
    let dir = std::env::temp_dir().join(format!("moody-outputs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut engine = Engine::simulated_with(Drive::Stepped, devices());
    engine.open().unwrap();
    engine.choose(moody_engine::Choice { input: Some("Helix".into()), ..Default::default() }).unwrap();
    assert_eq!(engine.input_channels(), Some(8));
    engine.open_input().unwrap();
    assert_eq!(engine.input(), Some(("Helix", RATE, 8)));
    engine.advance(0.2);
    assert_eq!(engine.take_input_peaks().len(), 8);
    // Chosen again while it is open, it moves.
    engine.choose(moody_engine::Choice { input: Some("Quad".into()), ..Default::default() }).unwrap();
    assert_eq!(engine.input(), Some(("Quad", RATE, 2)));

    engine.record(vec![moody_engine::TakeSpec { path: dir.join("take.wav"), first: 0, count: 1 }]).unwrap();
    let refused = engine.choose(moody_engine::Choice { output: Some("Helix".into()), ..Default::default() });
    assert_eq!(refused.unwrap_err().0, "stop recording before changing the audio devices");
    engine.advance(0.1);
    let _ = engine.finish();
    let _ = std::fs::remove_dir_all(&dir);
}
