//! Tracks mixed on several threads (ARCHITECTURE §7): what the simulated device plays is the
//! same to the bit with one thread and with four, through folders, sends before and after
//! the fader with lanes, mono tracks, an instrument, a latent fx, a mute lane and the edits,
//! seeks and stops of playing. Every block runs under the no-allocation check (`main.rs`),
//! the workers' too.

use crate::midi::{Heard, factory, synth_slot};
use moody_engine::sim::RATE;
use moody_engine::{Audio, Drive, Engine, Event, Media, Threads};
use moody_model::*;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

const SECS: f64 = 3.0;

pub(crate) fn noise(seed: u32, secs: f64) -> Vec<f32> {
    let mut x = seed.max(1);
    (0..(secs * RATE as f64) as usize)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            0.5 * (x as f32 / u32::MAX as f32 - 0.5)
        })
        .collect()
}

fn fx(name: &str, params: &[(&str, f64)]) -> FxSlot {
    let params: BTreeMap<String, f64> = params.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    FxSlot::new(FxKind::Builtin { name: name.into(), params })
}

fn lane(target: AutoTarget, points: &[(f64, f64)]) -> AutoLane {
    let mut lane = AutoLane::mix(target, "Lane");
    lane.points = points.iter().map(|(t, v)| AutoPoint::new(*t, *v)).collect();
    lane
}

pub(crate) struct Song {
    pub project: Project,
    pub media: Media,
    sources: Vec<SourceId>,
    pub(crate) heard: Arc<Heard>,
}

impl Song {
    /// Folders, sends, lanes, mono, an instrument and a latent fx, and `plain` tracks more of
    /// noise through an EQ, so that there is work to share.
    pub(crate) fn new(plain: usize) -> Self {
        let heard = Arc::new(Heard::default());
        heard.log.lock().unwrap().reserve(1 << 16);
        let mut song = Song { project: Project::new(), media: Media::new(), sources: Vec::new(), heard };
        for seed in 1..=4 {
            let id = SourceId::new();
            let samples = noise(seed * 7919, SECS);
            let frames = samples.len() as u64;
            Op::AddSource(Source { id, path: String::new(), hash: String::new(), rate: RATE, channels: 1, frames })
                .apply(&mut song.project)
                .unwrap();
            song.media.insert(id, Audio { rate: RATE, channels: vec![samples.into()] });
            song.sources.push(id);
        }
        let aux = song.track(None, None, |t| t.props.fx = vec![fx("reverb", &[("decay", 0.4)])]);
        let bus = song.track(None, None, |t| t.props.fx = vec![fx("compressor", &[]), fx("eq", &[])]);
        song.track(Some(bus), Some(0), |t| t.props.fx = vec![fx("reverb", &[("decay", 0.2)])]);
        song.track(Some(bus), Some(1), |t| {
            t.props.format = ChannelFormat::Mono;
            t.props.phase = true;
            t.props.pan = -0.4;
            t.props.fx = vec![fx("saturator", &[])];
        });
        song.track(Some(bus), Some(2), |t| {
            let send = Send { pre: true, ..Send::new(aux, -6.0) };
            t.automation.lanes.push(lane(AutoTarget::Send { send: send.id }, &[(0.0, -30.0), (1.5, 0.0), (2.5, -12.0)]));
            t.props.sends.push(send);
            t.props.gain_db = -3.0;
        });
        song.track(None, Some(3), |t| {
            let send = Send::new(aux, -9.0);
            t.props.sends.push(send);
            t.props.fx = vec![fx("limiter", &[]), fx("delay", &[])];
            t.automation.lanes.push(lane(AutoTarget::Gain, &[(0.0, -12.0), (2.0, 0.0)]));
            t.automation.lanes.push(lane(AutoTarget::Mute, &[(0.0, 0.0), (1.0, 1.0), (1.3, 0.0)]));
        });
        let keys = song.track(None, None, |t| {
            t.props.fx = vec![synth_slot(), fx("eq", &[])];
            t.props.sends.push(Send::new(aux, -12.0));
        });
        let lane_id = song.project.track(keys).unwrap().lanes[0].id;
        let clip = Clip::new((0..12).map(|k| Note::new(k * PPQ / 2, PPQ / 3, 60 + (k as u8 % 7), 100)).collect(), vec![]);
        Op::InsertItem { lane: lane_id, item: Item::new_midi(clip, 0.0, SECS) }.apply(&mut song.project).unwrap();
        let folder = song.track(None, None, |t| t.props.fx = vec![fx("eq", &[])]);
        for k in 0..plain {
            let parent = if k % 3 == 0 { Some(folder) } else { None };
            song.track(parent, Some(k % 4), |t| {
                t.props.fx = vec![fx("eq", &[]), fx("compressor", &[]), fx("reverb", &[("decay", 0.3)])]
            });
        }
        song
    }

    pub(crate) fn track(&mut self, parent: Option<TrackId>, source: Option<usize>, change: impl FnOnce(&mut Track)) -> TrackId {
        let mut track = Track::new("Track");
        change(&mut track);
        let (id, lane) = (track.id, track.lanes[0].id);
        let (parent, index) = match parent {
            Some(p) => (Parent::Track(p), self.project.track(p).unwrap().children.len()),
            None => (Parent::Root, self.project.tracks.len()),
        };
        Op::InsertTrack { slot: TrackSlot { parent, index }, track }.apply(&mut self.project).unwrap();
        if let Some(s) = source {
            Op::InsertItem { lane, item: Item::new(self.sources[s], 0.0, SECS, 0.0) }.apply(&mut self.project).unwrap();
        }
        id
    }

    pub(crate) fn engine(&self, threads: Threads) -> Engine {
        let mut engine = Engine::simulated(Drive::Stepped);
        engine.set_threads(threads);
        engine.set_fx_factory(factory(self.heard.clone()));
        engine.set_project(&self.project, &self.media);
        assert_eq!(engine.open().unwrap(), Event::Opened { device: "Simulated".into(), rate: RATE, channels: 2 });
        engine
    }

    /// What the device plays through a start, a seek, an edit while playing, a stop and its
    /// ringing out.
    fn played(&self, threads: Threads) -> Vec<f32> {
        let mut engine = self.engine(threads);
        let heard = self.play(&mut engine);
        if threads.count > 1 {
            assert!(engine.tracks_helped() > 100, "the other threads mixed: {}", engine.tracks_helped());
        }
        heard
    }

    fn play(&self, engine: &mut Engine) -> Vec<f32> {
        engine.play();
        let mut heard = engine.advance_heard(0.8);
        engine.seek(0.3);
        heard.extend(engine.advance_heard(0.6));
        let mut edited = self.project.clone();
        edited.tracks[1].props.gain_db = -9.0;
        engine.set_project(&edited, &self.media);
        heard.extend(engine.advance_heard(0.7));
        engine.stop();
        heard.extend(engine.advance_heard(0.5));
        heard
    }
}

const FOUR: Threads = Threads { count: 4, parallel_from: Duration::ZERO };

#[test]
fn four_threads_play_what_one_plays_to_the_bit() {
    let song = Song::new(9);
    let one = song.played(Threads::ONE);
    assert!(one.iter().fold(0.0f32, |m, x| m.max(x.abs())) > 0.05, "something plays");
    let four = song.played(FOUR);
    assert_eq!(one.len(), four.len());
    let first = one.iter().zip(&four).position(|(a, b)| a.to_bits() != b.to_bits());
    assert_eq!(first, None, "the first frame that differs");
}

#[test]
fn the_thread_count_can_change_while_playing() {
    let song = Song::new(3);
    let mut engine = song.engine(Threads::ONE);
    engine.play();
    let mut heard = engine.advance_heard(0.3);
    engine.set_threads(FOUR);
    heard.extend(engine.advance_heard(0.3));
    engine.set_threads(Threads { count: 2, ..FOUR });
    heard.extend(engine.advance_heard(0.3));
    let alone = song.played_straight();
    assert_eq!(heard.len(), alone.len());
    assert!(heard.iter().zip(&alone).all(|(a, b)| a.to_bits() == b.to_bits()));
}

impl Song {
    fn played_straight(&self) -> Vec<f32> {
        let mut engine = self.engine(Threads::ONE);
        engine.play();
        engine.advance_heard(0.9)
    }
}

/// Not a test of the result: prints how long a block of a heavy song takes with one thread
/// and with four, for the report. `cargo test -p moody-engine --test it parallel::timing --
/// --ignored --nocapture`.
#[test]
#[ignore]
fn timing() {
    let song = Song::new(60);
    for threads in [Threads::ONE, FOUR] {
        let mut engine = song.engine(threads);
        engine.play();
        engine.advance(0.2);
        let started = Instant::now();
        engine.advance(2.0);
        let per_block = started.elapsed().as_secs_f64() / (2.0 * RATE as f64 / moody_engine::sim::BUFFER as f64);
        println!("{} thread(s): {:.0} µs a block of {} frames", threads.count, per_block * 1e6, moody_engine::sim::BUFFER);
    }
}
