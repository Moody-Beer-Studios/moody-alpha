//! The engine on the simulated device, stepped by hand: playback, track and input meters,
//! recording and a lost device, through the same code a real device runs.

use moody_engine::sim::{self, INPUT_LATENCY_NS, OUTPUT_LATENCY_NS, RATE};
use moody_engine::{Audio, Drive, Engine, Event, Hear, LIVE_BINS_PER_SECOND, Media, Monitor, TakeSpec};
use moody_model::*;
use std::path::PathBuf;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("moody-sim-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub(crate) struct Doc {
    pub project: Project,
    pub media: Media,
    pub source: SourceId,
    /// How long the source is, seconds.
    secs: f64,
}

impl Doc {
    /// A project with one source: two seconds of a constant 0.5.
    pub fn new() -> Self {
        Self::of(vec![0.5f32; 2 * RATE as usize])
    }

    /// A project with one source: `samples`, mono, at the simulated rate.
    pub fn of(samples: Vec<f32>) -> Self {
        let mut project = Project::new();
        let source = SourceId::new();
        let secs = samples.len() as f64 / RATE as f64;
        let op = Op::AddSource(Source {
            id: source,
            path: String::new(),
            hash: String::new(),
            rate: RATE,
            channels: 1,
            frames: samples.len() as u64,
        });
        op.apply(&mut project).unwrap();
        let mut media = Media::new();
        media.insert(source, Audio::new(RATE, vec![samples]));
        Self { project, media, source, secs }
    }

    /// Adds a track, under `parent` or at the top, with the source on it when `item`.
    pub fn track(&mut self, parent: Option<TrackId>, item: bool, change: impl FnOnce(&mut TrackProps)) -> TrackId {
        let mut track = Track::new("Track");
        change(&mut track.props);
        let (id, lane) = (track.id, track.lanes[0].id);
        let project = &self.project;
        let (parent, index) = match parent {
            Some(p) => (Parent::Track(p), self.project.track(p).unwrap().children.len()),
            None => (Parent::Root, project.tracks.len()),
        };
        Op::InsertTrack { slot: TrackSlot { parent, index }, track }.apply(&mut self.project).unwrap();
        if item {
            Op::InsertItem { lane, item: Item::new(self.source, 0.0, self.secs, 0.0) }.apply(&mut self.project).unwrap();
        }
        id
    }

    pub fn engine(&self) -> Engine {
        let mut engine = Engine::simulated(Drive::Stepped);
        engine.set_project(&self.project, &self.media);
        let opened = engine.open().unwrap();
        assert_eq!(opened, Event::Opened { device: "Simulated".into(), rate: RATE, channels: 2 });
        engine
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn the_simulated_device_plays_exactly_what_was_stepped_and_meters_every_track() {
    let mut doc = Doc::new();
    let plain = doc.track(None, true, |_| {});
    let lower = doc.track(None, true, |p| p.gain_db = -6.0);
    let muted = doc.track(None, true, |p| p.mute = true);
    let empty = doc.track(None, false, |_| {});
    let left = doc.track(None, true, |p| p.pan = -1.0);
    let folder = doc.track(None, false, |p| p.gain_db = -6.0);
    let child = doc.track(Some(folder), true, |p| p.pan = 1.0);
    let mut engine = doc.engine();
    assert_eq!((engine.device(), engine.rate()), (Some("Simulated"), Some(RATE)));

    engine.play();
    engine.advance(0.5);
    assert_eq!(engine.pos(), 0.5, "the transport moves by exactly what was stepped");
    engine.advance(0.25);
    assert_eq!(engine.pos(), 0.75);
    let peaks = engine.take_track_peaks();
    let ids: Vec<TrackId> = peaks.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, [plain, lower, muted, empty, left, folder, child], "every track, in the order of the tree");
    let half_down = 0.5 * 10f32.powf(-6.0 / 20.0);
    // A folder is a bus with a level of its own; the child's is before the folder's fader.
    let expect = [[0.5, 0.5], [half_down; 2], [0.0; 2], [0.0; 2], [0.5, 0.0], [0.0, half_down], [0.0, 0.5]];
    for ((id, got), want) in peaks.iter().zip(expect) {
        assert!(near(got[0], want[0]) && near(got[1], want[1]), "{id:?}: {got:?}, expected {want:?}");
    }
    // The master is their sum.
    let master = engine.take_peak();
    assert!(near(master[0], 0.5 + half_down + 0.5) && near(master[1], 0.5 + 2.0 * half_down), "{master:?}");

    // Read again: only what came since.
    assert!(engine.take_track_peaks().iter().all(|(_, p)| *p == [0.0, 0.0]));
    // An edit swaps the plan; the meters carry on.
    let mut props = doc.project.track(plain).unwrap().props.clone();
    props.gain_db = -12.0;
    Op::SetTrack { id: plain, props }.apply(&mut doc.project).unwrap();
    engine.set_project(&doc.project, &doc.media);
    // The fader glides there, which the meter sees too: read once it has arrived.
    engine.advance(0.05);
    let _ = engine.take_track_peaks();
    engine.advance(0.05);
    let quarter = 0.5 * 10f32.powf(-12.0 / 20.0);
    assert!(near(engine.take_track_peaks()[0].1[0], quarter));

    engine.stop();
    // The stop fades the items out over 10 ms, which the meters see.
    engine.advance(0.05);
    let _ = engine.take_track_peaks();
    engine.advance(0.15);
    assert_eq!(engine.pos(), 0.85, "stopped, the transport stays");
    assert!(engine.take_track_peaks().iter().all(|(_, p)| *p == [0.0, 0.0]), "stopped, every meter is 0");
    assert!(engine.load().callbacks > 0);
}

#[test]
fn input_peaks_per_channel_follow_the_simulated_signal() {
    let mut engine = Doc::new().engine();
    assert!(engine.take_input_peaks().is_empty(), "no input yet");
    assert_eq!(engine.input_channels(), Some(2));
    engine.open_input().unwrap();
    assert_eq!(engine.input(), Some(("Simulated", RATE, 2)));
    engine.advance(1.0);
    let peaks = engine.take_input_peaks();
    assert_eq!(peaks.len(), 2);
    for (got, want) in peaks.iter().zip(sim::LEVELS) {
        assert!((got / want - 1.0).abs() < 0.02, "{got} for a level of {want}");
    }
    assert!((engine.take_input_peak() / sim::LEVELS[0] - 1.0).abs() < 0.02);
    // In the gap between two plucks there is nothing.
    engine.advance(0.42);
    let _ = engine.take_input_peaks();
    engine.advance(0.07);
    assert!(engine.take_input_peaks().iter().all(|p| *p == 0.0));
}

/// Bins of `samples` as `LiveTake` lays them out.
fn bins(samples: &[f32], count: usize) -> Vec<(f32, f32)> {
    let per = RATE as f64 / LIVE_BINS_PER_SECOND;
    (0..count)
        .map(|i| {
            let (a, b) = ((i as f64 * per) as usize, ((i + 1) as f64 * per) as usize);
            samples[a..b].iter().fold((0.0f32, 0.0f32), |(lo, hi), v| (lo.min(*v), hi.max(*v)))
        })
        .collect()
}

#[test]
fn a_recording_on_the_simulated_device_has_its_signal_and_lands_where_the_transport_was() {
    let dir = scratch("record");
    let mut engine = Doc::new().engine();
    engine.seek(10.0);
    engine.play();
    engine.open_input().unwrap();
    engine.advance(0.3);
    let (began, clock) = (engine.pos(), (0.3 * RATE as f64) as i64);
    assert!(engine.live_takes(0).is_empty(), "nothing is recorded yet");
    let takes = vec![
        TakeSpec { path: dir.join("both.wav"), first: 0, count: 2 },
        TakeSpec { path: dir.join("second.wav"), first: 1, count: 1 },
    ];
    engine.record(takes).unwrap();

    // The waveform grows while recording; the caller keeps what it has and asks for more.
    let mut have: Vec<Vec<Vec<(f32, f32)>>> = vec![vec![Vec::new(); 2], vec![Vec::new()]];
    let mut recording = None;
    for _ in 0..7 {
        engine.advance(0.1);
        let live = engine.live_takes(have[0][0].len());
        assert_eq!(live.len(), 2);
        assert_eq!(*recording.get_or_insert(live[0].recording), live[0].recording);
        assert_eq!((live[0].rate, live[0].first), (RATE, have[0][0].len()));
        assert!(!live[0].channels[0].is_empty(), "the waveform grows");
        for (kept, take) in have.iter_mut().zip(&live) {
            for (kept, new) in kept.iter_mut().zip(&take.channels) {
                kept.extend_from_slice(new);
            }
        }
    }
    let live = engine.live_takes(0);
    let expected = began - (OUTPUT_LATENCY_NS + INPUT_LATENCY_NS) as f64 / 1e9;
    assert!((live[0].start.unwrap() - expected).abs() < 0.1 / RATE as f64, "live start {:?}", live[0].start);
    assert_eq!(live[0].frames, (0.7 * RATE as f64) as u64);

    let done = engine.finish();
    assert!(engine.live_takes(0).is_empty(), "nothing is live after finishing");
    let both = done[0].as_ref().unwrap();
    assert_eq!((both.rate, both.channels, both.frames, both.lost), (RATE, 2, (0.7 * RATE as f64) as u64, 0));
    let start = both.start.unwrap();
    assert!((start - expected).abs() < 0.1 / RATE as f64, "placed at {start}, expected {expected}");
    assert!((both.round_trip - 0.012).abs() < 1e-9);

    // The files hold the signal captured from one input latency before recording began.
    let first = clock - (INPUT_LATENCY_NS * RATE as u64 / 1_000_000_000) as i64;
    let audio = Audio::load_wav(&both.path).unwrap();
    let second = Audio::load_wav(&dir.join("second.wav")).unwrap();
    for (c, channel) in audio.channels.iter().enumerate() {
        assert!(channel.iter().enumerate().all(|(i, s)| *s == sim::signal(c, first + i as i64)), "channel {c}");
    }
    assert_eq!(second.channels[0], audio.channels[1]);

    // The live waveform is the file's.
    let n = have[0][0].len();
    assert!(n >= 690, "{n} bins");
    assert_eq!(have[0][0], bins(&audio.channels[0], n));
    assert_eq!(have[0][1], bins(&audio.channels[1], n));
    assert_eq!(have[1][0], bins(&second.channels[0], n));
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a limiter delays the mix by, seconds: its look-ahead in whole frames.
fn limiter_late() -> f64 {
    (moody_dsp::fx::limiter::LOOKAHEAD_SECS * RATE as f64).round() / RATE as f64
}

#[test]
fn the_playhead_and_a_recording_go_by_what_is_heard_through_latent_fx() {
    let dir = scratch("latent");
    let mut doc = Doc::new();
    doc.track(None, true, |p| p.fx = vec![FxSlot::new(FxKind::builtin("limiter"))]);
    let late = limiter_late();
    assert!(late > 0.001, "the limiter is latent");
    let close = |a: f64, b: f64| (a - b).abs() < 0.1 / RATE as f64;
    let mut engine = doc.engine();
    engine.seek(10.0);
    engine.play();
    engine.open_input().unwrap();
    engine.advance(0.001);
    assert_eq!(engine.pos(), 10.0, "nothing before the start has been heard yet");
    engine.advance(0.299);
    let began = engine.pos();
    assert!(close(began, 10.3 - late), "the playhead is where the song is heard: {began}");

    // A take lands where its player heard the song: the fx's latency off, with the devices'.
    engine.record(vec![TakeSpec { path: dir.join("take.wav"), first: 0, count: 1 }]).unwrap();
    engine.advance(0.5);
    let done = engine.finish();
    let start = done[0].as_ref().unwrap().start.unwrap();
    let expected = began - (OUTPUT_LATENCY_NS + INPUT_LATENCY_NS) as f64 / 1e9;
    assert!(close(start, expected), "placed at {start}, expected {expected}");

    // Stopped, the playhead stays where the listener was, and playing on carries on from there.
    let heard = engine.pos();
    engine.stop();
    engine.advance(0.1);
    assert_eq!(engine.pos(), heard, "the transport stands where it was heard");
    engine.play();
    engine.advance(0.2);
    assert!(close(engine.pos(), heard + 0.2 - late), "{}", engine.pos());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A project whose one track plays two seconds of noise through a short reverb.
fn reverberant() -> Doc {
    let mut doc = Doc::new();
    let mut x = 0x2545_f491_u32;
    let noise = (0..2 * RATE).map(|_| {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        0.5 * (x as f32 / u32::MAX as f32 - 0.5)
    });
    doc.media.insert(doc.source, Audio::new(RATE, vec![noise.collect()]));
    let params = [("decay".to_string(), 0.5)].into_iter().collect();
    doc.track(None, true, |p| p.fx = vec![FxSlot::new(FxKind::Builtin { name: "reverb".into(), params })]);
    doc
}

fn loudest(heard: &[f32]) -> f32 {
    heard.iter().fold(0.0, |a, x| a.max(x.abs()))
}

#[test]
fn stopped_the_fx_ring_out_and_then_the_graph_rests() {
    let mut engine = reverberant().engine();
    engine.play();
    let playing = loudest(&engine.advance_heard(0.5));
    engine.stop();
    // The stop is taken in at the next buffer; from the one after, only the tail is left.
    engine.advance(0.03);
    let tail = engine.advance_heard(0.1);
    assert!(loudest(&tail) > 0.001, "the reverb rings on: {}", loudest(&tail));
    assert!(loudest(&tail) < 0.5 * playing, "the items stopped: {} against {playing}", loudest(&tail));
    assert_eq!(engine.pos(), 0.5, "the transport stands while it rings");
    // Long after, the tail is under the floor and the graph rests: nothing at all.
    engine.advance(8.0);
    assert!(engine.advance_heard(0.1).iter().all(|x| *x == 0.0), "the graph rests once the tail is gone");
}

#[test]
fn a_stopped_transport_put_back_still_rings_out_and_playing_starts_afresh() {
    let mut engine = reverberant().engine();
    engine.play();
    engine.advance(0.5);
    // Space: stop, and the playhead back where it started.
    engine.stop();
    engine.seek(0.0);
    engine.advance(0.03);
    assert!(loudest(&engine.advance_heard(0.1)) > 0.001, "the seek does not cut the tail");
    // Playing from past the item's end: what rang is gone.
    engine.seek(4.0);
    engine.play();
    assert!(engine.advance_heard(0.1).iter().all(|x| *x == 0.0), "a start owes nothing to what rang before");
}

/// The left channel of what was heard.
fn left(heard: &[f32]) -> Vec<f32> {
    heard.iter().step_by(2).copied().collect()
}

/// The largest step between two frames of `x`.
fn steepest(x: &[f32]) -> f32 {
    x.windows(2).fold(0.0, |a, w| a.max((w[1] - w[0]).abs()))
}

/// The most a gain moves in a frame when it is changed by hand: unity to silence in 10 ms.
const STEP: f32 = 100.0 / RATE as f32;

#[test]
fn a_mute_and_a_fader_moved_by_hand_glide_and_a_start_takes_them_at_once() {
    let mut doc = Doc::new();
    let track = doc.track(None, true, |_| {});
    let mut engine = doc.engine();
    let set = |doc: &mut Doc, engine: &mut Engine, change: &dyn Fn(&mut TrackProps)| {
        let mut props = doc.project.track(track).unwrap().props.clone();
        change(&mut props);
        Op::SetTrack { id: track, props }.apply(&mut doc.project).unwrap();
        engine.set_project(&doc.project, &doc.media);
    };
    engine.seek(0.5);
    engine.play();
    engine.advance(0.1);
    // Muted while it plays: down to nothing over about 10 ms, with no step to hear.
    set(&mut doc, &mut engine, &|p| p.mute = true);
    let x = left(&engine.advance_heard(0.05));
    assert!(x[0] > 0.49 && *x.last().unwrap() == 0.0, "from {} to {}", x[0], x.last().unwrap());
    assert!(steepest(&x) <= 0.5 * STEP * 1.01, "no step: {}", steepest(&x));
    let fading = x.iter().filter(|s| **s != 0.0 && !near(**s, 0.5)).count();
    assert!((400..=520).contains(&fading), "about 10 ms: {fading} frames");
    // The fader and the pan too: unmuted at -6 dB, hard left.
    set(&mut doc, &mut engine, &|p| (p.mute, p.gain_db, p.pan) = (false, -6.0, -1.0));
    let heard = engine.advance_heard(0.05);
    let (x, right) = (left(&heard), heard.iter().skip(1).step_by(2).copied().collect::<Vec<f32>>());
    assert!(steepest(&x) <= 0.5 * STEP * 1.01 && steepest(&right) == 0.0, "{} {}", steepest(&x), steepest(&right));
    assert!(near(*x.last().unwrap(), 0.5 * 10f32.powf(-6.0 / 20.0)), "{}", x.last().unwrap());

    // Changed while stopped, a start plays at the new level from its first frame: nothing
    // is on it but the transport's own fade in, 5 ms from nothing.
    engine.stop();
    engine.advance(0.05);
    set(&mut doc, &mut engine, &|p| (p.gain_db, p.pan) = (0.0, 0.0));
    engine.seek(0.5);
    engine.play();
    let x = left(&engine.advance_heard(0.05));
    let first = x.iter().position(|s| *s != 0.0).expect("it plays");
    let fade = (0.005 * RATE as f64) as usize;
    for (i, s) in x[first..].iter().enumerate() {
        let want = 0.5 * ((i + 1) as f32 / fade as f32).min(1.0);
        assert!(near(*s, want), "frame {i} after the start: {s}, expected {want}");
    }
}

#[test]
fn the_master_fader_moved_by_hand_glides() {
    let mut doc = Doc::new();
    doc.track(None, true, |_| {});
    let mut engine = doc.engine();
    engine.seek(0.5);
    engine.play();
    engine.advance(0.1);
    doc.project.props.master.gain_db = -12.0;
    engine.set_project(&doc.project, &doc.media);
    let x = left(&engine.advance_heard(0.05));
    assert!(x[0] > 0.49 && near(*x.last().unwrap(), 0.5 * 10f32.powf(-12.0 / 20.0)), "{} {}", x[0], x.last().unwrap());
    assert!(steepest(&x) <= 0.5 * STEP * 1.01 && steepest(&x) > 0.0, "no step: {}", steepest(&x));
}

#[test]
fn an_fx_bypassed_by_hand_is_faded_out_and_in() {
    for mono in [false, true] {
        let mut doc = Doc::new();
        let params = [("gain".to_string(), -12.0)].into_iter().collect();
        let utility = FxSlot::new(FxKind::Builtin { name: "utility".into(), params });
        let track = doc.track(None, true, |p| {
            p.fx = vec![utility];
            p.format = if mono { ChannelFormat::Mono } else { ChannelFormat::Stereo };
        });
        let mut engine = doc.engine();
        let quiet = 0.5 * 10f32.powf(-12.0 / 20.0);
        let bypass = |doc: &mut Doc, engine: &mut Engine, on: bool| {
            let mut props = doc.project.track(track).unwrap().props.clone();
            props.fx[0].bypass = on;
            Op::SetTrack { id: track, props }.apply(&mut doc.project).unwrap();
            engine.set_project(&doc.project, &doc.media);
        };
        engine.seek(0.5);
        engine.play();
        let x = left(&engine.advance_heard(0.1));
        assert!(near(*x.last().unwrap(), quiet), "through the fx: {}", x.last().unwrap());
        for (on, to) in [(true, 0.5), (false, quiet), (true, 0.5)] {
            bypass(&mut doc, &mut engine, on);
            let x = left(&engine.advance_heard(0.05));
            assert!(near(*x.last().unwrap(), to), "mono {mono}, bypass {on}: {}", x.last().unwrap());
            assert!(steepest(&x) <= 0.5 * STEP * 1.01 && steepest(&x) > 0.0, "mono {mono}, bypass {on}: {}", steepest(&x));
        }
    }
}

fn opened() -> Event {
    Event::Opened { device: "Simulated".into(), rate: RATE, channels: 2 }
}

#[test]
fn a_lost_device_pauses_the_transport_where_the_audio_stopped_and_stays_paused_when_it_is_back() {
    let mut engine = Doc::new().engine();
    engine.open_input().unwrap();
    engine.play();
    engine.advance(0.1);
    engine.sim_unplug();
    engine.advance(0.1);
    assert_eq!(engine.pos(), 0.1, "an unplugged device makes no callbacks");
    let events = engine.tick();
    assert!(events.contains(&Event::InputLost) && events.contains(&Event::Changed), "{events:?}");
    assert!(!engine.playing(), "the transport is paused");
    assert_eq!((engine.input(), engine.device()), (None, None));
    assert!(engine.output_missing() && engine.input_missing());
    // It stays away, and the engine keeps trying.
    for _ in 0..5 {
        let events = engine.tick();
        assert!(matches!(events.as_slice(), [Event::Failed(_)]), "{events:?}");
        engine.advance(0.1);
    }
    assert_eq!(engine.pos(), 0.1);

    engine.sim_plug();
    let events = engine.tick();
    assert_eq!(events, [opened(), Event::InputOpened { device: "Simulated".into(), rate: RATE, channels: 2 }]);
    assert!(!engine.output_missing() && !engine.input_missing());
    engine.advance(0.2);
    assert!(!engine.playing(), "a device that comes back does not start playing by itself");
    assert_eq!(engine.pos(), 0.1, "ready at the same position");
    engine.play();
    engine.advance(0.1);
    assert!((engine.pos() - 0.2).abs() < 1e-9);
    assert!(engine.tick().is_empty());
}

#[test]
fn a_play_sent_just_before_the_device_goes_does_not_start_when_it_is_back() {
    let mut engine = Doc::new().engine();
    engine.advance(0.1);
    engine.play();
    engine.sim_unplug();
    assert!(engine.tick().contains(&Event::Changed));
    engine.sim_plug();
    assert_eq!(engine.tick(), [opened()]);
    engine.advance(0.1);
    assert!(!engine.playing());
    assert_eq!(engine.pos(), 0.0);
}

#[test]
fn a_recording_cut_off_by_a_lost_device_keeps_what_came_in_and_its_place() {
    let dir = scratch("lost");
    let mut engine = Doc::new().engine();
    engine.seek(4.0);
    engine.play();
    engine.open_input().unwrap();
    engine.advance(0.2);
    let began = engine.pos();
    engine.record(vec![TakeSpec { path: dir.join("take.wav"), first: 0, count: 1 }]).unwrap();
    engine.advance(0.5);
    engine.sim_unplug();
    engine.advance(0.5);
    assert!(engine.tick().contains(&Event::InputLost));
    let done = engine.finish();
    let take = done[0].as_ref().unwrap();
    assert_eq!((take.frames, take.lost), ((0.5 * RATE as f64) as u64, 0));
    let expected = began - (OUTPUT_LATENCY_NS + INPUT_LATENCY_NS) as f64 / 1e9;
    assert!((take.start.unwrap() - expected).abs() < 0.1 / RATE as f64, "{:?}", take.start);
    let audio = Audio::load_wav(&take.path).unwrap();
    assert_eq!(audio.channels[0].len(), take.frames as usize, "the file is whole");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_lost_input_is_opened_again_by_itself_once_it_is_back() {
    let mut engine = Doc::new().engine();
    engine.open_input().unwrap();
    engine.advance(0.5);
    assert!(engine.take_input_peaks()[0] > 0.4);
    engine.sim_unplug_input();
    assert_eq!(engine.tick(), [Event::InputLost]);
    for _ in 0..3 {
        engine.advance(0.5);
        assert!(engine.tick().is_empty(), "it keeps trying, quietly");
    }
    assert!(engine.device().is_some(), "the output plays on");
    assert!(engine.take_input_peaks().iter().all(|p| *p == 0.0), "nothing comes in");
    engine.sim_plug();
    assert_eq!(engine.tick(), [Event::InputOpened { device: "Simulated".into(), rate: RATE, channels: 2 }]);
    engine.advance(0.5);
    assert!(engine.take_input_peaks()[0] > 0.4);

    // Closed by hand, it is not wanted any more.
    engine.close_input();
    assert!(!engine.input_missing());
    engine.advance(0.1);
    assert!(engine.tick().is_empty());
    assert_eq!(engine.input(), None);
}

// ---- input monitoring (R-8) -----------------------------------------------------------

/// The loudest sample of the left and of the right channel of interleaved stereo.
fn peaks(heard: &[f32]) -> [f32; 2] {
    heard.as_chunks::<2>().0.iter().fold([0.0f32; 2], |[l, r], f| [l.max(f[0].abs()), r.max(f[1].abs())])
}

/// An engine with one empty track, changed by `change`, hearing input `first` at `when`;
/// the input is open and the ring has filled.
fn monitoring(first: u16, when: Hear, change: impl FnOnce(&mut TrackProps)) -> (Engine, Doc, TrackId) {
    let mut doc = Doc::new();
    let track = doc.track(None, false, change);
    let mut engine = doc.engine();
    engine.set_monitors(vec![Monitor { track, input: Input { first, count: 1 }, when }]);
    engine.open_input().unwrap();
    engine.advance(0.1);
    let _ = engine.take_track_peaks();
    let _ = engine.take_peak();
    (engine, doc, track)
}

const DB6: f32 = 0.501_187_2;

/// Within 2 %: the plucks' sampled peaks fall a little short of their level.
fn close(got: f32, want: f32) -> bool {
    (got / want - 1.0).abs() < 0.02
}

#[test]
fn a_monitored_input_is_heard_through_its_track_a_few_buffers_late() {
    let (mut engine, _doc, track) = monitoring(1, Hear::Always, |_| {});
    let start = (0.1 * RATE as f64) as i64;
    let heard = engine.advance_heard(1.0);
    assert_eq!(heard.len(), 2 * RATE as usize);
    let [l, r] = peaks(&heard);
    assert!(close(l, DB6) && close(r, DB6), "{l} {r}");
    // Two buffers of the ring and the input's own latency late, sample for sample.
    let late = 2 * sim::BUFFER as i64 + (INPUT_LATENCY_NS * RATE as u64 / 1_000_000_000) as i64;
    for (i, frame) in heard.as_chunks::<2>().0.iter().enumerate() {
        let want = sim::signal(0, start + i as i64 - late);
        assert!(frame[0] == want && frame[1] == want, "frame {i}: {frame:?}, expected {want}");
    }
    // Stopped, the track's meter and the master show it.
    let meter = engine.take_track_peaks().into_iter().find(|(id, _)| *id == track).unwrap().1;
    assert!(close(meter[0], DB6) && close(meter[1], DB6), "{meter:?}");
    let master = engine.take_peak();
    assert!(close(master[0], DB6), "{master:?}");
    // And while playing.
    engine.play();
    let [l, _] = peaks(&engine.advance_heard(0.5));
    assert!(close(l, DB6));
}

#[test]
fn monitoring_follows_the_channel_the_fader_the_pan_and_the_mute() {
    let level = |first, change: fn(&mut TrackProps)| {
        let (mut engine, ..) = monitoring(first, Hear::Always, change);
        peaks(&engine.advance_heard(1.0))
    };
    let [l, r] = level(2, |_| {});
    assert!(close(l, sim::LEVELS[1]) && close(r, sim::LEVELS[1]), "input 2 is −18 dBFS: {l} {r}");
    let [l, _] = level(1, |p| p.gain_db = -6.0);
    assert!(close(l, DB6 * DB6), "6 dB less through the fader: {l}");
    let [l, r] = level(1, |p| p.pan = -1.0);
    assert!(close(l, DB6) && r == 0.0, "hard left: {l} {r}");
    assert_eq!(level(1, |p| p.mute = true), [0.0, 0.0], "a muted track hears nothing");
}

#[test]
fn a_stereo_input_is_heard_left_and_right_and_none_is_heard_without_monitors() {
    let mut doc = Doc::new();
    let track = doc.track(None, false, |_| {});
    let mut engine = doc.engine();
    engine.open_input().unwrap();
    engine.advance(0.1);
    assert_eq!(peaks(&engine.advance_heard(1.0)), [0.0, 0.0], "nothing monitors");
    engine.set_monitors(vec![Monitor { track, input: Input { first: 1, count: 2 }, when: Hear::Always }]);
    let [l, r] = peaks(&engine.advance_heard(1.0));
    assert!(close(l, sim::LEVELS[0]) && close(r, sim::LEVELS[1]), "{l} {r}");
    engine.set_monitors(Vec::new());
    engine.advance(0.1);
    assert_eq!(peaks(&engine.advance_heard(1.0)), [0.0, 0.0], "monitoring ended");
    // Closing the input ends it too, and opening it again brings it back.
    engine.set_monitors(vec![Monitor { track, input: Input { first: 1, count: 2 }, when: Hear::Always }]);
    engine.close_input();
    let _ = engine.tick();
    assert_eq!(peaks(&engine.advance_heard(0.5)), [0.0, 0.0]);
    engine.open_input().unwrap();
    assert!(peaks(&engine.advance_heard(1.0))[0] > 0.4);
}

#[test]
fn heard_only_while_stopped_is_not_heard_while_playing() {
    let (mut engine, ..) = monitoring(1, Hear::Stopped, |_| {});
    assert!(close(peaks(&engine.advance_heard(1.0))[0], DB6));
    engine.play();
    engine.advance(0.01);
    assert_eq!(peaks(&engine.advance_heard(1.0)), [0.0, 0.0]);
    engine.stop();
    engine.advance(0.01);
    assert!(close(peaks(&engine.advance_heard(1.0))[0], DB6));
}

#[test]
fn heard_between_two_points_switches_on_at_the_first_to_the_frame() {
    let from = 1.0;
    let (mut engine, ..) = monitoring(1, Hear::Between { from, until: Some(2.0) }, |_| {});
    assert_eq!(peaks(&engine.advance_heard(0.5)), [0.0, 0.0], "not while stopped");
    engine.seek(0.0);
    engine.play();
    let heard = engine.advance_heard(2.5);
    let at = |secs: f64| (secs * RATE as f64).round() as usize * 2;
    assert_eq!(peaks(&heard[..at(from)]), [0.0, 0.0], "nothing before the punch-in point");
    assert!(close(peaks(&heard[at(from)..at(2.0)])[0], DB6));
    assert_eq!(peaks(&heard[at(2.0)..]), [0.0, 0.0], "nothing after the punch-out point");
}

#[test]
fn the_monitoring_path_never_allocates_on_the_audio_thread() {
    // The allocator of this test binary aborts on any allocation inside the callbacks; a
    // long run with plan swaps and an input that comes and goes would have hit one.
    let (mut engine, mut doc, track) = monitoring(1, Hear::Always, |_| {});
    for n in 0..20 {
        engine.advance(0.05);
        let mut props = doc.project.track(track).unwrap().props.clone();
        props.gain_db = -(n as f64);
        Op::SetTrack { id: track, props }.apply(&mut doc.project).unwrap();
        engine.set_project(&doc.project, &doc.media);
        if n % 5 == 0 {
            engine.close_input();
            engine.open_input().unwrap();
        }
        let _ = engine.tick();
    }
}

#[test]
fn the_simulated_device_offers_only_its_own_rate() {
    let mut engine = Doc::new().engine();
    assert!(engine.set_rate(Some(44_100)).is_err());
    assert_eq!(engine.rate(), Some(RATE), "it reopens at its own rate");
}

#[test]
fn the_simulated_device_runs_on_its_own_in_real_time() {
    let mut engine = Engine::simulated(Drive::RealTime);
    engine.open().unwrap();
    engine.play();
    engine.advance(10.0);
    assert!(engine.pos() < 0.1, "a device running in real time is not stepped by hand");
    std::thread::sleep(std::time::Duration::from_millis(300));
    let pos = engine.pos();
    assert!(pos > 0.15 && pos < 1.0, "{pos}");
    engine.close();
    let closed = engine.pos();
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert_eq!(engine.pos(), closed);
}

#[test]
fn the_simulated_device_standing_in_for_a_real_one_is_woken_for_each_buffer_and_hands_on_its_workgroup() {
    let mut engine = Engine::simulated(Drive::Device);
    engine.set_buffer(Some(64)).unwrap();
    engine.open().unwrap();
    engine.play();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let load = engine.load();
    // A buffer of 64 is due every 1.3 ms: woken for each, nearly all of them were called back.
    assert!(load.callbacks > 150, "{}", load.callbacks);
    assert!((0.15..1.0).contains(&engine.pos()), "{}", engine.pos());
    assert_eq!(engine.workgroup().is_some(), cfg!(target_os = "macos"), "a workgroup of its own where the system has them");
    engine.close();
    assert!(engine.workgroup().is_none(), "none once it stopped");
}

/// Delays by a whole number of frames, and says so, to give the graph delay lines.
struct Late(Vec<f32>, usize);

impl moody_engine::Fx for Late {
    fn prepare(&mut self, _: f64, _: usize) {}
    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        for x in l.iter_mut().chain(r.iter_mut()) {
            *x = std::mem::replace(&mut self.0[self.1], *x);
            self.1 = (self.1 + 1) % self.0.len();
        }
    }
    fn latency(&self) -> usize {
        self.0.len() / 2
    }
    fn reset(&mut self) {
        self.0.fill(0.0);
    }
    fn set_param(&mut self, _: u32, _: f64) {}
}

#[test]
fn the_mix_path_never_allocates_on_the_audio_thread() {
    // Folders, sends both ways of the fader, built-in and latent fx on tracks and the
    // master, and edits while playing that add tracks past the buses the audio thread
    // had, change parameters, bypass, move and remove fx, and seek. The allocator of
    // this test binary aborts on any allocation inside the callbacks.
    let mut doc = Doc::new();
    let late = |frames: usize| FxSlot::new(FxKind::builtin(format!("late {frames}")));
    let folder = doc.track(None, false, |p| p.fx = vec![FxSlot::new(FxKind::builtin("utility"))]);
    let a = doc.track(Some(folder), true, |p| p.fx = vec![late(64)]);
    let ret = doc.track(None, false, |p| p.fx = vec![late(16), FxSlot::new(FxKind::builtin("utility"))]);
    // Every built-in, on a track that plays, its parameters moved as it runs.
    let all = doc.track(None, true, |p| {
        p.fx = moody_engine::BUILTINS.iter().map(|b| FxSlot::new(FxKind::builtin(b.name))).collect();
    });
    // A click whose bars have patterns of their own, changed as it plays (M-5).
    let click = doc.track(None, false, |_| {});
    let lane = doc.project.track(click).unwrap().lanes[0].id;
    let mut region = Item::click(ClickPattern { subdivision: 2, ..ClickPattern::default() }, 0.0, 8.0);
    Op::InsertItem { lane, item: region.clone() }.apply(&mut doc.project).unwrap();
    let mut engine = Engine::simulated(Drive::Stepped);
    engine.set_fx_factory(std::rc::Rc::new(|slot: &FxSlot| {
        let FxKind::Builtin { name, .. } = &slot.kind else { return None };
        match name.strip_prefix("late ") {
            Some(frames) => Some(Box::new(Late(vec![0.0; 2 * frames.parse::<usize>().unwrap()], 0)) as Box<dyn moody_engine::Fx>),
            None => moody_engine::builtin(name).map(|b| b.make()),
        }
    }));
    let edit = |doc: &mut Doc, id: TrackId, change: &dyn Fn(&mut TrackProps)| {
        let mut props = doc.project.track(id).unwrap().props.clone();
        change(&mut props);
        Op::SetTrack { id, props }.apply(&mut doc.project).unwrap();
    };
    edit(&mut doc, a, &|p| p.sends = vec![Send { pre: true, ..Send::new(ret, -6.0) }]);
    let mut props = doc.project.props.clone();
    props.master.fx = vec![late(8)];
    Op::SetProject { props }.apply(&mut doc.project).unwrap();
    engine.set_project(&doc.project, &doc.media);
    engine.open().unwrap();
    engine.play();
    for n in 0..40 {
        engine.advance(0.02);
        let track = doc.track(Some(folder), true, |_| {});
        edit(&mut doc, track, &|p| p.sends = vec![Send::new(ret, -12.0)]);
        edit(&mut doc, folder, &|p| {
            let FxKind::Builtin { params, .. } = &mut p.fx[0].kind else { unreachable!() };
            params.insert("gain".into(), -(n as f64));
            p.fx[0].bypass = n % 3 == 0;
        });
        if n % 4 == 0 {
            edit(&mut doc, ret, &|p| p.fx.rotate_left(1));
        }
        edit(&mut doc, all, &|p| {
            for slot in &mut p.fx {
                let FxKind::Builtin { name, params } = &mut slot.kind else { unreachable!() };
                for desc in moody_engine::builtin(name).unwrap().params {
                    params.insert(desc.name.into(), desc.value_at((n as f64 * 0.37 + desc.id as f64 * 0.11).fract()));
                }
            }
            if n % 5 == 0 {
                p.fx.rotate_left(1);
            }
        });
        if n == 20 {
            edit(&mut doc, a, &|p| p.fx.clear());
        }
        if let Content::Click(pattern) = &mut region.content {
            let levels = (0..16).map(|k| if (k + n) % 3 == 0 { 1.0 } else { 0.0 }).collect();
            pattern.set_bar(
                (n % 4) as u32,
                Some(BarClick { bar: 0, subdivision: 1 + (n % 4) as u32, levels, ..BarClick::default() }),
            );
        }
        Op::SetItem(region.clone()).apply(&mut doc.project).unwrap();
        engine.set_project(&doc.project, &doc.media);
        if n % 7 == 0 {
            engine.seek(0.1);
        }
        let _ = engine.tick();
    }
    assert!(engine.take_peak()[0] > 0.0);
}

#[test]
fn an_fx_lent_to_a_render_leaves_the_mix_once_the_audio_thread_is_out_of_it_and_plays_again_when_given_back() {
    use moody_engine::Lend;
    let mut doc = Doc::new();
    let params = [("gain".to_string(), -12.0)].into_iter().collect();
    let utility = FxSlot::new(FxKind::Builtin { name: "utility".into(), params });
    let id = utility.id;
    doc.track(None, true, |p| p.fx = vec![utility]);
    let mut engine = doc.engine();
    let quiet = 0.5 * 10f32.powf(-12.0 / 20.0);
    let last = |heard: Vec<f32>| *left(&heard).last().unwrap();
    engine.seek(0.2);
    engine.play();
    assert!(near(last(engine.advance_heard(0.05)), quiet));
    assert!(matches!(engine.lend_fx(FxSlot::new(FxKind::builtin("utility")).id), Lend::Absent));
    // Asked, it leaves the plan; it is handed over once the audio thread is out of it.
    assert!(matches!(engine.lend_fx(id), Lend::Waiting));
    assert!(engine.lending());
    engine.advance(0.01);
    let Lend::Lent(mut fx, _) = engine.lend_fx(id) else { panic!("not lent once the audio thread let go of it") };
    assert!(matches!(engine.lend_fx(id), Lend::Waiting), "lent once");
    assert!(near(last(engine.advance_heard(0.05)), 0.5), "its slot passes the sound meanwhile");
    // It runs where it is lent to, as it did.
    let (mut l, mut r) = (vec![0.5f32; 64], vec![0.5f32; 64]);
    fx.prepare(RATE as f64, 64);
    fx.process(&mut l, &mut r);
    assert!(near(l[63], quiet));
    assert!(engine.return_fx(id, Some(fx)));
    assert!(!engine.lending());
    assert!(near(last(engine.advance_heard(0.05)), quiet), "back in the mix");
    // A lend let go of before it is handed over.
    assert!(matches!(engine.lend_fx(id), Lend::Waiting));
    assert!(engine.return_fx(id, None));
    assert!(!engine.lending());
    assert!(near(last(engine.advance_heard(0.05)), quiet));
}

#[test]
fn each_track_says_what_it_cost_the_audio_thread_against_the_sound_mixed() {
    let mut doc = Doc::new();
    let plain = doc.track(None, true, |_| {});
    let heavy = doc.track(None, true, |p| {
        p.fx.extend((0..4).map(|_| FxSlot::new(FxKind::builtin("shimmer"))));
    });
    let mut engine = doc.engine();
    let _ = engine.take_costs();

    engine.play();
    engine.advance(0.5);
    let costs = engine.take_costs();
    assert!((costs.mixed - 0.5).abs() < 0.01, "the sound mixed: {}", costs.mixed);
    let ids: Vec<TrackId> = costs.tracks.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, [plain, heavy], "every track, in the order of the tree");
    let [(_, plain_secs), (_, heavy_secs)] = costs.tracks[..] else { unreachable!() };
    assert!(plain_secs > 0.0 && heavy_secs > 0.0, "{costs:?}");
    // Four shimmers are many times an item played plainly.
    assert!(heavy_secs > 4.0 * plain_secs, "{costs:?}");

    // Read again: only what came since.
    assert_eq!(engine.take_costs(), moody_engine::Costs { tracks: vec![(plain, 0.0), (heavy, 0.0)], master: 0.0, mixed: 0.0 });
}
