//! Recording round a loop (R-6) on the simulated device, stepped by hand: the one file
//! runs on through every pass, the engine says to the frame where each pass begins in
//! it, and what lands is a take a pass of which the last one played to the end is heard.

use moody_core::{CutShort, Pass, Recorded, RecordedMidi, Session, add_loop_recordings, passes};
use moody_engine::sim::{INPUT_LATENCY_NS, OUTPUT_LATENCY_NS, RATE};
use moody_engine::{Audio, Drive, Engine, KernelCache, Media, MidiTake, Quality, SIM_INPUT, Take, TakeSpec, compile, render};
use moody_model::*;
use std::path::PathBuf;
use std::sync::Arc;

/// What the simulated device takes to play a sound and hear it again, seconds.
const ROUND_TRIP: f64 = (OUTPUT_LATENCY_NS + INPUT_LATENCY_NS) as f64 / 1e9;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("moody-loop-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn engine() -> Engine {
    let mut engine = Engine::simulated(Drive::Stepped);
    engine.set_project(&Project::new(), &Media::new());
    engine.open().unwrap();
    engine
}

/// Records the first input from `start` round the loop `looped` for `secs`: the take,
/// and where the transport was when it was stopped.
fn record_round(name: &str, looped: (f64, f64), start: f64, secs: f64) -> (Take, f64) {
    let mut engine = engine();
    engine.open_input().unwrap();
    engine.set_loop(Some(looped));
    engine.seek(start);
    engine.record(vec![TakeSpec { path: scratch(name).join("take.wav"), first: 0, count: 1 }]).unwrap();
    engine.play();
    engine.advance(secs);
    let stopped = engine.pos();
    let take = engine.finish().remove(0).unwrap();
    (take, stopped)
}

fn frames(secs: f64) -> u64 {
    (secs * RATE as f64).round() as u64
}

#[test]
fn every_pass_of_a_loop_begins_a_loops_length_of_frames_after_the_one_before() {
    // Half a second of pre-roll, then a loop of 0.7 s: two whole passes and 0.3 s of a third.
    let (take, stopped) = record_round("frames", (10.0, 10.7), 9.5, 0.5 + 0.7 + 0.7 + 0.3);
    let start = take.start.unwrap();
    assert!((start - (9.5 - ROUND_TRIP)).abs() < 2.0 / RATE as f64, "frame 0 is where the transport began, heard: {start}");
    // The loop's end comes round in the file a round trip after the output played it.
    let first = frames(10.7 - start);
    assert_eq!(take.passes, [(first, 10.0), (first + frames(0.7), 10.0)]);
    assert_eq!(take.frames, frames(2.2), "one file, running on through the passes");
    assert!((stopped - 10.3).abs() < 1e-9, "{stopped}");

    // A loop that is not a whole number of frames long is as many frames as the output
    // played of it: the next whole one, every pass.
    let odd = 1000.4 / RATE as f64;
    let (take, _) = record_round("odd", (10.0, 10.0 + odd), 10.0, 0.1);
    assert!(take.passes.len() >= 4, "{:?}", take.passes);
    assert!(take.passes.windows(2).all(|w| w[1].0 - w[0].0 == 1001 && w[1].1 == 10.0), "{:?}", take.passes);

    // Without a loop there are no passes.
    let mut engine = engine();
    engine.open_input().unwrap();
    engine.seek(3.0);
    engine.record(vec![TakeSpec { path: scratch("none").join("take.wav"), first: 0, count: 1 }]).unwrap();
    engine.play();
    engine.advance(1.0);
    assert!(engine.finish().remove(0).unwrap().passes.is_empty());
}

/// A session with one track, and the media of what lands on it.
struct Song {
    s: Session,
    media: Media,
    track: TrackId,
}

impl Song {
    fn new() -> Self {
        let mut s = Session::new(Project::new());
        let track = Track::new("Guitar");
        let id = track.id;
        s.edit("Set up", |t| t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 0 }, track })).unwrap();
        Self { s, media: Media::new(), track: id }
    }

    fn source(&mut self, take: &Take) -> Source {
        let id = SourceId::new();
        self.media.insert(id, Audio::load_wav(&take.path).unwrap());
        Source { id, path: String::new(), hash: String::new(), rate: take.rate, channels: take.channels, frames: take.frames }
    }

    /// Lands the passes of `take`, recorded from `from` round a loop that ends at `end`
    /// and stopped at `until`, as the window does.
    fn land(&mut self, take: &Take, from: f64, until: f64, end: f64) -> Vec<Pass> {
        let source = self.source(take);
        let all = passes(take.start.unwrap(), take.rate, &take.passes, from, until, end);
        let recorded = |p: &Pass| Recorded {
            track: self.track,
            source: source.clone(),
            file_start: p.file_start,
            from: p.from,
            until: p.until,
        };
        let whole = all.iter().any(|p| p.complete);
        let plays: Vec<Recorded> = all.iter().filter(|p| p.complete || !whole).map(recorded).collect();
        let short = CutShort { takes: all.iter().filter(|p| !p.complete && whole).map(recorded).collect(), midi: Vec::new() };
        add_loop_recordings(&mut self.s, plays, Vec::new(), short).unwrap();
        all
    }

    fn track(&self) -> &Track {
        self.s.project().track(self.track).unwrap()
    }

    fn render(&self, secs: f64) -> Vec<f32> {
        let plan = compile(self.s.project(), &self.media, RATE as f64, Quality::Offline, &mut KernelCache::default());
        render(Arc::new(plan), 0.0, secs).iter().step_by(2).copied().collect()
    }
}

#[test]
fn the_passes_land_a_lane_each_and_the_last_one_played_to_the_end_is_heard() {
    let (take, stopped) = record_round("lands", (10.0, 10.7), 9.5, 0.5 + 0.7 + 0.7 + 0.3);
    let mut song = Song::new();
    let all = song.land(&take, 10.0, stopped, 10.7);
    assert_eq!(all.iter().map(|p| p.complete).collect::<Vec<_>>(), [true, true, false]);
    let lanes: Vec<Vec<(f64, f64, bool)>> =
        song.track().lanes.iter().map(|l| l.items.iter().map(|i| (i.start, i.end(), i.mute)).collect()).collect();
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    assert_eq!(lanes.len(), 3, "a lane a pass: {lanes:?}");
    // The stopped pass ends where the file does: a round trip before the stop, with no post-roll.
    for (lane, (end, mute)) in lanes.iter().zip([(10.7, true), (10.7, false), (10.3 - ROUND_TRIP, true)]) {
        assert_eq!(lane.len(), 1, "nothing is cut: {lanes:?}");
        let (a, b, m) = lane[0];
        assert!(near(a, 10.0) && near(b, end) && m == mute, "{lanes:?}");
    }
    assert_eq!(song.s.project().sources.len(), 1, "one file, three items of it");
    // Each pass is where it was played in the file: a loop's length of frames apart.
    let offsets: Vec<u64> = song.track().items().map(|i| frames(i.offset().unwrap())).collect();
    let first = frames(10.0 - take.start.unwrap());
    assert_eq!(offsets, [first, first + frames(0.7), first + 2 * frames(0.7)]);

    // What is heard is the second pass: the file from where that pass begins, and so
    // the same as that stretch of the file alone on a track.
    let heard = song.render(11.0);
    let mut alone = Song::new();
    let source = alone.source(&take);
    let lane = alone.track().lanes[0].id;
    let item = Item::new(source.id, 10.0, 0.7, (first + frames(0.7)) as f64 / RATE as f64);
    alone.s.edit("One", |t| t.apply(Op::AddSource(source)).and_then(|_| t.apply(Op::InsertItem { lane, item }))).unwrap();
    assert!(heard == alone.render(11.0), "the last complete pass, to the sample");
    assert!(heard[frames(10.0) as usize..frames(10.7) as usize].iter().any(|s| s.abs() > 0.01), "and it is not silence");
    assert!(heard[..frames(9.99) as usize].iter().all(|s| *s == 0.0), "the pre-roll is behind the edge");
    // The passes differ, so that it is told which one is heard.
    let file = &alone.media.get(alone.s.project().sources[0].id).unwrap().channels[0];
    let pass = |n: u64| &file[(first + n * frames(0.7)) as usize..][..frames(0.25) as usize];
    assert!(pass(0) != pass(1) && pass(1) != pass(2));

    // One undo step for the whole recording.
    assert!(song.s.undo());
    assert!(song.track().items().next().is_none() && song.s.project().sources.is_empty());
}

#[test]
fn a_loop_that_was_stopped_in_its_first_pass_is_one_take_that_plays() {
    let (take, stopped) = record_round("short", (10.0, 10.7), 9.5, 0.5 + 0.4);
    assert!(take.passes.is_empty());
    let mut song = Song::new();
    song.land(&take, 10.0, stopped, 10.7);
    let items: Vec<(f64, f64, bool)> = song.track().items().map(|i| (i.start, i.end(), i.mute)).collect();
    assert_eq!(items.len(), 1);
    assert!((items[0].0 - 10.0).abs() < 1e-9 && (items[0].1 - (10.4 - ROUND_TRIP)).abs() < 1e-6 && !items[0].2, "{items:?}");
}

#[test]
fn midi_recorded_round_a_loop_is_a_take_for_each_pass_and_a_held_note_ends_with_its_pass() {
    let mut song = Song::new();
    let mut props = song.track().props.clone();
    props.midi_in = Some(MidiIn::default());
    props.armed = true;
    let track = song.track;
    song.s.edit("Keys", |t| t.apply(Op::SetTrack { id: track, props })).unwrap();
    let mut engine = Engine::simulated(Drive::Stepped);
    engine.set_project(song.s.project(), &Media::new());
    engine.open().unwrap();
    engine.open_midi();
    engine.set_loop(Some((1.0, 2.0)));
    engine.seek(0.5);
    engine.record_midi(vec![(track, MidiIn::default())]);
    engine.play();
    // A note in the first pass held across the loop point, nothing in the second, a note
    // in the third, and one in the fourth, which is stopped.
    for (after, bytes) in [
        (1.2, [0x90, 60, 100]),
        (1.7, [0x80, 60, 0]),
        (2.5 + 0.3, [0x90, 64, 100]),
        (2.5 + 0.5, [0x80, 64, 0]),
        (3.5 + 0.2, [0x90, 67, 100]),
        (3.5 + 0.3, [0x80, 67, 0]),
    ] {
        assert!(engine.sim_midi(SIM_INPUT, after, bytes));
    }
    engine.advance(0.5 + 3.0 + 0.5);
    let until = engine.pos();
    let takes: Vec<MidiTake> = engine.finish_midi(0.5, until);
    let passes: Vec<(usize, bool, Vec<u8>)> =
        takes.iter().map(|t| (t.pass, t.ended.is_some(), t.notes.iter().map(|n| n.2.pitch).collect())).collect();
    assert_eq!(passes, [(0, true, vec![60]), (1, true, vec![]), (2, true, vec![64]), (3, false, vec![67])]);
    let (on, off, _) = takes[0].notes[0];
    let latency = OUTPUT_LATENCY_NS as f64 / 1e9;
    assert!((on - (1.7 - latency)).abs() < 0.002 && (off - 2.0).abs() < 1e-6, "it ends where its pass ended: {on} {off}");
    assert!(takes.iter().all(|t| t.ended.is_none_or(|at| (at - 2.0).abs() < 1e-6)));

    // Landed as the window does: the passes in which something was played, the stopped
    // one beneath.
    let recorded =
        |t: &MidiTake, from: f64, until: f64| RecordedMidi { track, notes: t.notes.clone(), controls: vec![], from, until };
    let plays = vec![recorded(&takes[0], 1.0, 2.0), recorded(&takes[2], 1.0, 2.0)];
    let short = CutShort { takes: Vec::new(), midi: vec![recorded(&takes[3], 1.0, until)] };
    add_loop_recordings(&mut song.s, Vec::new(), plays, short).unwrap();
    let tempo = song.s.project().props.tempo.clone();
    let lanes: Vec<bool> = song.track().lanes.iter().map(|l| l.items[0].mute).collect();
    assert_eq!(lanes, [true, false, true]);
    let heard: Vec<u8> = song.track().played_midi(None, &tempo).notes.iter().map(|n| n.note.pitch).collect();
    assert_eq!(heard, [64], "the last pass played to the end");
}
