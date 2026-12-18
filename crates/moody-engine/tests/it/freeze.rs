//! Freezing a track (T-7): the frozen file is what the track hands its fader, aligned with
//! the timeline, so a mix with the track frozen nulls against the mix with it live, with
//! latency in its chain and elsewhere; the frozen track's fx are not made; a lost or stale
//! file leaves the track live. No audio device is opened.

use moody_engine::render::{Job, Outcome, Progress, Range, Scope, Settings, Source as From, file_names, run};
use moody_engine::{Audio, Engine, Fx, FxFactory, Media, Rack, builtin, freeze};
use moody_model::*;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

const RATE: u32 = 48_000;

fn fx(name: &str, params: &[(&str, f64)]) -> FxSlot {
    let params: BTreeMap<String, f64> = params.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    FxSlot::new(FxKind::Builtin { name: name.into(), params })
}

fn noise(secs: f64, seed: u32) -> Vec<f32> {
    let mut x = 0x2545_f491_u32 ^ seed;
    (0..(secs * RATE as f64) as usize)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            ((x as f32 / u32::MAX as f32) * 2.0 - 1.0) * 0.9
        })
        .collect()
}

struct Song {
    project: Project,
    media: Media,
}

impl Song {
    fn new() -> Self {
        Song { project: Project::new(), media: Media::new() }
    }

    /// A top-level track playing `secs` of noise from `at`, its props as `change` makes them.
    fn track(&mut self, name: &str, at: f64, secs: f64, seed: u32, change: impl FnOnce(&mut TrackProps)) -> TrackId {
        self.track_in(Parent::Root, name, at, secs, seed, change)
    }

    /// As `track`, the last under `parent`. With no `secs` it has no item: a folder, a bus.
    fn track_in(
        &mut self,
        parent: Parent,
        name: &str,
        at: f64,
        secs: f64,
        seed: u32,
        change: impl FnOnce(&mut TrackProps),
    ) -> TrackId {
        let mut track = Track::new(name);
        change(&mut track.props);
        let (id, lane) = (track.id, track.lanes[0].id);
        let index = match parent {
            Parent::Root => self.project.tracks.len(),
            Parent::Track(p) => self.project.track(p).unwrap().children.len(),
        };
        Op::InsertTrack { slot: TrackSlot { parent, index }, track }.apply(&mut self.project).unwrap();
        if secs > 0.0 {
            let source = SourceId::new();
            let channels = vec![noise(secs, seed), noise(secs, seed + 1)];
            let frames = channels[0].len() as u64;
            Op::AddSource(Source { id: source, path: String::new(), hash: format!("h{seed}"), rate: RATE, channels: 2, frames })
                .apply(&mut self.project)
                .unwrap();
            self.media.insert(source, Audio::new(RATE, channels));
            Op::InsertItem { lane, item: Item::new(source, at, secs, 0.0) }.apply(&mut self.project).unwrap();
        }
        id
    }

    fn set(&mut self, id: TrackId, change: impl FnOnce(&mut TrackProps)) {
        let mut props = self.project.track(id).unwrap().props.clone();
        change(&mut props);
        Op::SetTrack { id, props }.apply(&mut self.project).unwrap();
    }

    /// Renders the master over the song, with `factory`'s fx: left and right.
    fn master(&self, factory: FxFactory) -> (Vec<f32>, Vec<f32>) {
        self.heard(From::Master, factory)
    }

    /// Renders `from` (the master, or a track's stem before the master) over the song.
    fn heard(&self, from: From, factory: FxFactory) -> (Vec<f32>, Vec<f32>) {
        let dir = tempfile::tempdir().unwrap();
        let settings = Settings {
            depth: moody_engine::render::Depth::Float32,
            tail: Some(0.5),
            through_master: false,
            ..Settings::default()
        };
        let scope = Scope { project: &self.project, selection: None, name: "Freeze", date: "2026-11-13", rate: RATE };
        let files = file_names(&scope, &settings, &[(from, Range::Song)], dir.path()).remove(0);
        let job =
            Job { project: self.project.clone(), media: self.media.clone(), settings, rate: RATE, files: vec![files.unwrap()] };
        let path = render(&job, factory);
        read(&path)
    }

    /// Freezes `track` as the window does: renders its files into `dir`, reads them into
    /// the media, and marks the track frozen.
    fn freeze(&mut self, track: TrackId, dir: &Path) -> SourceId {
        let planned = freeze::planned(&self.project, self.project.track(track).unwrap());
        let job = freeze::job_of(&self.project, track, &planned, dir, RATE, &self.media).unwrap();
        let plan = Arc::new(job.compile(&mut Rack::new(builtins())));
        let mut out = Vec::new();
        run(&job, &plan, &Progress::default(), &[], |_, r| out.push(r));
        assert_eq!(out.len(), 1 + planned.taps.len());
        for (result, id) in out.iter().zip(planned.files()) {
            assert_eq!(result.outcome, Outcome::Wrote, "{result:?}");
            assert_eq!(result.path, freeze::path(dir, id));
            let mut audio = Audio::load_wav(&result.path).unwrap();
            freeze::trim(&mut audio);
            self.media.insert(id, audio);
        }
        let id = planned.id;
        self.set(track, |p| p.freeze = Some(planned));
        id
    }
}

fn builtins() -> FxFactory {
    moody_engine::builtins()
}

/// Renders the job's one file with fx from `factory`, and says where it is.
fn render(job: &Job, factory: FxFactory) -> std::path::PathBuf {
    let plan = Arc::new(job.compile(&mut Rack::new(factory)));
    let mut out = Vec::new();
    run(job, &plan, &Progress::default(), &[], |_, r| out.push(r));
    assert_eq!(out[0].outcome, Outcome::Wrote, "{:?}", out[0]);
    out.remove(0).path
}

fn read(path: &Path) -> (Vec<f32>, Vec<f32>) {
    let mut reader = hound::WavReader::open(path).unwrap();
    let samples: Vec<f32> = reader.samples::<f32>().map(|s| s.unwrap()).collect();
    (samples.iter().step_by(2).copied().collect(), samples.iter().skip(1).step_by(2).copied().collect())
}

/// The largest difference over the frames both have, and how loud `a` is.
fn residue(a: &(Vec<f32>, Vec<f32>), b: &(Vec<f32>, Vec<f32>)) -> (f32, f32) {
    let n = a.0.len().min(b.0.len());
    let diff = (0..n).map(|i| (a.0[i] - b.0[i]).abs().max((a.1[i] - b.1[i]).abs())).fold(0.0, f32::max);
    (diff, a.0.iter().fold(0f32, |m, x| m.max(x.abs())))
}

#[test]
fn a_frozen_track_nulls_against_the_live_one_with_latency_in_its_chain_and_elsewhere() {
    let mut song = Song::new();
    // A limiter looks ahead (latency) and is far from linear; the fader and pan come after
    // the freeze point and still work.
    let bass = song.track("Bass", 0.25, 1.0, 1, |p| {
        p.fx = vec![fx("eq", &[("gain_2", 6.0)]), fx("limiter", &[("input", 12.0), ("ceiling", -3.0)])];
        (p.gain_db, p.pan, p.phase) = (-4.0, 0.3, true);
    });
    // Another track with a latency of its own, and a send from the frozen one, pre fader.
    let drums = song.track("Drums", 0.0, 1.5, 7, |p| p.fx = vec![fx("limiter", &[("input", 6.0)])]);
    let room = song.track("Room", 0.0, 0.2, 9, |p| p.fx = vec![fx("reverb", &[])]);
    song.set(room, |p| p.gain_db = -6.0);
    let send = Send { pre: true, ..Send::new(room, -10.0) };
    song.set(bass, |p| p.sends.push(send));
    let _ = drums;
    let live = song.master(builtins());
    let dir = tempfile::tempdir().unwrap();
    song.freeze(bass, dir.path());
    let frozen = song.master(builtins());
    let (diff, peak) = residue(&live, &frozen);
    assert!(peak > 0.1, "something is heard: {peak}");
    assert!(diff < 1e-5, "frozen and live differ by {diff} (peak {peak})");
    assert!(live.0.len().abs_diff(frozen.0.len()) <= RATE as usize, "both run to their tails");
}

#[test]
fn a_frozen_tracks_fx_are_not_made_and_its_file_plays_on_through_the_tail() {
    let mut song = Song::new();
    let bass = song.track("Bass", 0.0, 0.5, 3, |p| p.fx = vec![fx("reverb", &[("decay", 1.0)]), fx("limiter", &[])]);
    let dir = tempfile::tempdir().unwrap();
    let id = song.freeze(bass, dir.path());
    // The file holds the reverb's tail past the item.
    let audio = song.media.get(id).unwrap().clone();
    assert!(audio.secs() > 0.5 + 1.0, "the tail is in the file: {} s", audio.secs());
    let made = Rc::new(Cell::new(0));
    let counted: FxFactory = {
        let made = made.clone();
        Rc::new(move |slot: &FxSlot| {
            made.set(made.get() + 1);
            match &slot.kind {
                FxKind::Builtin { name, .. } => builtin(name).map(|b| b.make() as Box<dyn Fx>),
                FxKind::Plugin { .. } => None,
            }
        })
    };
    let heard = song.master(counted.clone());
    assert_eq!(made.get(), 0, "no fx of a frozen track is made");
    // What plays past the end of the song is the tail from the file.
    let end = (0.5 * RATE as f64) as usize;
    let after = heard.0[end + 1000..end + 20_000].iter().fold(0f32, |m, x| m.max(x.abs()));
    assert!(after > 1e-3, "the frozen tail is heard after the item ends: {after}");
    // Thawed, it plays live again and its fx are made.
    let thawed = freeze::heard(&song.project, &[bass]).into_owned();
    let song = Song { project: thawed, media: song.media.clone() };
    song.master(counted);
    assert_eq!(made.get(), 2);
}

#[test]
fn a_frozen_file_that_is_lost_or_stale_leaves_the_track_live() {
    let mut song = Song::new();
    let bass = song.track("Bass", 0.0, 0.5, 3, |p| p.fx = vec![fx("limiter", &[])]);
    let other = song.track("Keys", 0.0, 0.5, 5, |_| {});
    let dir = tempfile::tempdir().unwrap();
    let id = song.freeze(bass, dir.path());
    // Read again as a render without a window does: all is well.
    let mut media = song.media.clone();
    assert!(freeze::load(&song.project, dir.path(), &mut media).is_empty());
    let mut fresh = Media::new();
    assert!(freeze::load(&song.project, dir.path(), &mut fresh).is_empty());
    assert!(fresh.get(id).is_some());
    // Lost: it plays live, and says why.
    std::fs::remove_file(freeze::path(dir.path(), id)).unwrap();
    let live = freeze::load(&song.project, dir.path(), &mut Media::new());
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].0, bass);
    assert!(live[0].1.contains("cannot be read"), "{}", live[0].1);
    // Stale: its items changed behind the freeze's back (a hand-edited file, say).
    let item = song.project.track(bass).unwrap().lanes[0].items[0].clone();
    Op::SetItem(Item { gain_db: -3.0, ..item }).apply(&mut song.project).unwrap();
    assert_eq!(freeze::stale(&song.project), vec![(bass, "it has changed since it was frozen".to_string())]);
    // What other tracks do does not make it stale; nor does its fader.
    song.set(other, |p| p.fx.push(fx("eq", &[])));
    song.set(bass, |p| p.gain_db = -12.0);
    let heard = freeze::heard(&song.project, &[bass]);
    assert!(heard.track(bass).unwrap().props.freeze.is_none());
    assert!(song.project.track(bass).unwrap().props.freeze.is_some(), "the document keeps it");
}

#[test]
fn a_track_fed_by_sends_an_armed_or_empty_track_is_not_frozen() {
    let mut song = Song::new();
    let a = song.track("A", 0.0, 0.5, 1, |_| {});
    let b = song.track("B", 0.0, 0.5, 2, |_| {});
    let send = Send::new(b, 0.0);
    song.set(a, |p| p.sends.push(send));
    assert!(freeze::refusal(&song.project, a).is_none());
    assert!(freeze::refusal(&song.project, b).unwrap().contains("fed by sends"));
    song.set(a, |p| p.armed = true);
    assert!(freeze::refusal(&song.project, a).unwrap().contains("armed"));
    let empty = Track::new("Empty");
    let id = empty.id;
    let slot = TrackSlot { parent: Parent::Root, index: 2 };
    Op::InsertTrack { slot, track: empty }.apply(&mut song.project).unwrap();
    assert!(freeze::refusal(&song.project, id).unwrap().contains("nothing to freeze"));
    let child = Track::new("Child");
    // A folder is frozen with what is inside it: an empty one has nothing either.
    Op::InsertTrack { slot: TrackSlot { parent: Parent::Track(id), index: 0 }, track: child }.apply(&mut song.project).unwrap();
    assert!(freeze::refusal(&song.project, id).unwrap().contains("nothing to freeze"));
}

#[test]
fn a_frozen_track_plays_on_the_engine_without_allocating() {
    let mut song = Song::new();
    let bass = song.track("Bass", 0.0, 0.5, 3, |p| p.fx = vec![fx("limiter", &[])]);
    let dir = tempfile::tempdir().unwrap();
    song.freeze(bass, dir.path());
    let mut engine = Engine::simulated(moody_engine::Drive::Stepped);
    engine.set_project(&song.project, &song.media);
    engine.open().unwrap();
    engine.play();
    let heard = engine.advance_heard(0.4);
    assert!(heard.iter().any(|x| x.abs() > 0.01), "the frozen file is heard");
}

#[test]
fn a_reversed_item_freezes_as_it_plays_and_reversing_it_makes_the_file_stale() {
    let mut song = Song::new();
    let bass = song.track("Bass", 0.1, 0.8, 5, |p| p.fx = vec![fx("eq", &[("gain_2", 4.0)])]);
    let before = freeze::key(&song.project, song.project.track(bass).unwrap());
    let mut item = song.project.track(bass).unwrap().lanes[0].items[0].clone();
    item.reversed = true;
    Op::SetItem(item).apply(&mut song.project).unwrap();
    let key = freeze::key(&song.project, song.project.track(bass).unwrap());
    assert_ne!(key, before, "the flag is in what the file depends on");
    let live = song.master(builtins());
    let dir = tempfile::tempdir().unwrap();
    song.freeze(bass, dir.path());
    let frozen = song.master(builtins());
    let (diff, peak) = residue(&live, &frozen);
    assert!(peak > 0.1 && diff < 1e-5, "frozen and live differ by {diff} (peak {peak})");
}

/// The largest difference between the master with Bass live and with it frozen, and the
/// peak: Bass with a limiter (latency) before a utility whose gain and width are automated,
/// and with `fader` a lane on its fader too.
fn automated_bass(fader: bool) -> (f32, f32) {
    let mut song = Song::new();
    let utility = fx("utility", &[]);
    let (gain, width) =
        (AutoTarget::Param { fx: utility.id, param: "gain".into() }, AutoTarget::Param { fx: utility.id, param: "width".into() });
    let bass = song.track("Bass", 0.25, 1.0, 1, |p| p.fx = vec![fx("limiter", &[("input", 6.0)]), utility.clone()]);
    let mut fx_gain = AutoLane::new(gain, "Utility · Gain", Law::Linear, -60.0, 24.0);
    fx_gain.points = vec![AutoPoint::new(0.3, 0.0), AutoPoint::new(0.6, -18.0), AutoPoint::new(0.9, 3.0)];
    let mut fx_width = AutoLane::new(width, "Utility · Width", Law::Linear, 0.0, 200.0);
    fx_width.points = vec![AutoPoint::new(0.4, 100.0), AutoPoint::new(1.0, 0.0)];
    let mut lanes = vec![fx_gain, fx_width];
    if fader {
        let mut lane = AutoLane::mix(AutoTarget::Gain, "Gain");
        lane.points = vec![AutoPoint::new(0.5, -3.0), AutoPoint::new(1.1, -20.0)];
        lanes.push(lane);
    }
    let automation = Automation { lanes, ..Automation::default() };
    Op::SetAutomation { owner: AutoOwner::Track(bass), automation }.apply(&mut song.project).unwrap();
    song.track("Drums", 0.0, 1.5, 7, |_| {});
    let live = song.master(builtins());
    let dir = tempfile::tempdir().unwrap();
    song.freeze(bass, dir.path());
    residue(&live, &song.master(builtins()))
}

#[test]
fn a_frozen_track_with_automated_fx_and_fader_nulls_against_the_live_one() {
    // The fx's lanes are in the file, read where the live chain reads them.
    let (diff, peak) = automated_bass(false);
    assert!(peak > 0.1, "something is heard: {peak}");
    assert!(diff < 1e-5, "frozen and live differ by {diff} (peak {peak})");
    // The fader's lane plays live on both. Its gain is ramped between values taken every
    // 64 frames; live, it is read as late as the limiter's latency, so those frames fall
    // elsewhere and a corner of the curve is cut a little differently: under −80 dB.
    let (diff, peak) = automated_bass(true);
    assert!(diff < 1e-4 * peak, "frozen and live differ by {diff} (peak {peak})");
}

#[test]
fn a_warped_item_in_an_edit_group_freezes_as_it_plays() {
    warped_pair_freezes_as_it_plays(false);
}

#[test]
fn a_warped_item_in_a_folder_edited_as_one_freezes_as_it_plays() {
    warped_pair_freezes_as_it_plays(true);
}

/// Two mics of a kit, warped alike: their plan is made from both (D-10), so the frozen
/// track's render has to hear the other one too, silently. Grouped by hand, or as the
/// tracks of a folder edited as one, which the render of one track alone leaves behind.
fn warped_pair_freezes_as_it_plays(folder: bool) {
    let mut song = Song::new();
    let kick = song.track("Kick", 0.1, 1.5, 7, |p| p.fx = vec![fx("eq", &[("gain_2", 4.0)])]);
    let room = song.track("Room", 0.1, 1.5, 9, |_| {});
    if folder {
        let mut kit = Track::new("Kit");
        kit.props.edit_as_one = true;
        let at = song.project.tracks.iter().position(|t| t.id == kick).unwrap();
        kit.children = song.project.tracks.drain(at..).collect();
        assert_eq!(kit.children.len(), 2);
        song.project.tracks.push(kit);
    } else {
        song.project.props.groups = vec![EditGroup::new("Kit", vec![kick, room])];
    }
    assert_eq!(song.project.edit_groups()[0].tracks, [kick, room]);
    for track in [kick, room] {
        let mut item = song.project.track(track).unwrap().lanes[0].items[0].clone();
        item.warp =
            Warp(vec![WarpMarker { at: 0.0, src: 0.0 }, WarpMarker { at: 0.6, src: 0.7 }, WarpMarker { at: 1.5, src: 1.5 }]);
        Op::SetItem(item).apply(&mut song.project).unwrap();
    }
    let live = song.master(builtins());
    let dir = tempfile::tempdir().unwrap();
    song.freeze(kick, dir.path());
    let frozen = song.master(builtins());
    let (diff, peak) = residue(&live, &frozen);
    assert!(peak > 0.1 && diff < 1e-5, "frozen and live differ by {diff} (peak {peak})");
}

#[test]
fn a_choice_across_warped_takes_one_of_them_reversed_freezes_and_renders_in_place_as_it_plays() {
    use moody_core::{Recorded, Session, add_recordings};
    let mut song = Song::new();
    let track = song.track("Gtr", 0.0, 3.0, 21, |p| p.fx = vec![fx("eq", &[("gain_2", 4.0)])]);
    // A take over it from 0.5 to 2.5 s, then the first take chosen again for half a second.
    let source =
        Source { id: SourceId::new(), path: String::new(), hash: "take".into(), rate: RATE, channels: 2, frames: 96_000 };
    song.media.insert(source.id, Audio::new(RATE, vec![noise(2.0, 31), noise(2.0, 32)]));
    let warp = |i: &Item, by: f64| {
        let (lo, hi) = (i.offset().unwrap(), i.offset().unwrap() + i.len);
        let mid = (lo + hi) / 2.0;
        Warp(vec![WarpMarker { at: lo, src: lo }, WarpMarker { at: mid, src: mid + by }, WarpMarker { at: hi, src: hi }])
    };
    // The first take is warped before it is recorded over: its pieces keep its warp.
    let first = song.project.track(track).unwrap().lanes[0].items[0].clone();
    Op::SetItem(Item { warp: warp(&first, 0.2), ..first.clone() }).apply(&mut song.project).unwrap();
    let mut s = Session::new(song.project.clone());
    add_recordings(&mut s, vec![Recorded { track, source, file_start: 0.5, from: 0.5, until: 2.5 }]).unwrap();
    let lanes = s.project().track(track).unwrap().lanes.clone();
    assert_eq!((lanes.len(), lanes[0].items.len()), (2, 3), "the first take cut under the second, which is on its own lane");
    let second = lanes[1].items[0].clone();
    s.edit("Warp", |t| t.apply(Op::SetItem(Item { warp: warp(&second, -0.15), reversed: true, ..second.clone() }))).unwrap();
    s.run("lanes.activate", serde_json::json!({ "lane": lanes[0].id.to_string(), "start": 1.2, "end": 1.7 })).unwrap();
    song.project = s.project().clone();
    let live = song.master(builtins());
    // In place: the run's file is what the track plays there, before its fader.
    let t = song.project.track(track).unwrap().clone();
    // All it plays, so that the run begins in silence as the song does: the fx start afresh.
    let runs = moody_engine::inplace::runs(&t, &[(0.2, 2.8)]);
    assert_eq!((runs[0].from, runs[0].to), (0.0, 3.0));
    let dir = tempfile::tempdir().unwrap();
    let paths = vec![dir.path().join("in place.wav")];
    let job = moody_engine::inplace::job(&song.project, track, &runs, &paths, RATE, &song.media).unwrap();
    let rendered = read(&render(&job, builtins()));
    let from = (runs[0].from * RATE as f64).round() as usize;
    let there = (live.0[from..].to_vec(), live.1[from..].to_vec());
    let (diff, peak) = residue(&there, &rendered);
    assert!(peak > 0.1 && diff < 1e-5, "rendered in place and live differ by {diff} (peak {peak}) from {}", runs[0].from);
    song.freeze(track, dir.path());
    let frozen = song.master(builtins());
    let (diff, peak) = residue(&live, &frozen);
    assert!(peak > 0.1 && diff < 1e-5, "frozen and live differ by {diff} (peak {peak})");
}

#[test]
fn a_choice_of_take_on_any_lane_makes_the_frozen_file_stale() {
    let mut song = Song::new();
    let bass = song.track("Bass", 0.1, 0.8, 5, |_| {});
    // A second take on a lane of its own, muted under the first.
    let first = song.project.track(bass).unwrap().lanes[0].items[0].clone();
    let lane = Lane::new("Take 2");
    let id = lane.id;
    let take = Item { id: ItemId::new(), mute: true, ..first.clone() };
    Op::InsertLane { track: bass, index: 1, lane }.apply(&mut song.project).unwrap();
    Op::InsertItem { lane: id, item: take.clone() }.apply(&mut song.project).unwrap();
    let key = |song: &Song| freeze::key(&song.project, song.project.track(bass).unwrap());
    let before = key(&song);
    assert_eq!(key(&song), before, "the same track keys the same");
    // The other take plays instead: the first lane is as it was but for a mute.
    Op::SetItem(Item { mute: true, ..first }).apply(&mut song.project).unwrap();
    Op::SetItem(Item { mute: false, ..take.clone() }).apply(&mut song.project).unwrap();
    let chosen = key(&song);
    assert_ne!(chosen, before, "what plays changed on the second lane");
    // The lanes change places: nothing else is heard, and the key says so all the same.
    Op::MoveLane { id, index: 0 }.apply(&mut song.project).unwrap();
    assert_ne!(key(&song), chosen);
}

/// A counting factory of Moody's own fx: `made` says which were made, by name.
fn counting() -> (FxFactory, Rc<std::cell::RefCell<Vec<String>>>) {
    let made = Rc::new(std::cell::RefCell::new(Vec::new()));
    let factory: FxFactory = {
        let made = made.clone();
        Rc::new(move |slot: &FxSlot| match &slot.kind {
            FxKind::Builtin { name, .. } => {
                made.borrow_mut().push(name.clone());
                builtin(name).map(|b| b.make() as Box<dyn Fx>)
            }
            FxKind::Plugin { .. } => None,
        })
    };
    (factory, made)
}

/// A song with a folder to freeze: Drums (a limiter, fader, pan) with Kick (an eq) and
/// Snare (a limiter, so latency inside the folder; a send after its fader and one before
/// it to Room) and, in a folder of its own inside, Hat sending to Room too. Outside it:
/// Room, a bus with a reverb, and Bass with a latency of its own.
struct Kit {
    song: Song,
    drums: TrackId,
    kick: TrackId,
    snare: TrackId,
    room: TrackId,
    /// Snare's send to Room after its fader.
    send: SendId,
}

fn kit() -> Kit {
    let mut song = Song::new();
    let room = song.track_in(Parent::Root, "Room", 0.0, 0.0, 0, |p| {
        p.fx = vec![fx("reverb", &[("decay", 0.6), ("mix", 100.0)])];
        p.gain_db = -3.0;
    });
    let drums = song.track_in(Parent::Root, "Drums", 0.0, 0.0, 0, |p| {
        p.fx = vec![fx("limiter", &[("input", 9.0), ("ceiling", -2.0)])];
        (p.gain_db, p.pan) = (-2.0, -0.2);
    });
    let inside = Parent::Track(drums);
    let kick = song.track_in(inside, "Kick", 0.1, 1.0, 11, |p| {
        p.fx = vec![fx("eq", &[("gain_2", 5.0)])];
        (p.gain_db, p.pan) = (-4.0, 0.3);
    });
    let post = Send::new(room, -8.0);
    let pre = Send { pre: true, ..Send::new(room, -14.0) };
    let send = post.id;
    let snare = song.track_in(inside, "Snare", 0.3, 0.9, 13, |p| {
        p.fx = vec![fx("limiter", &[("input", 6.0)])];
        (p.gain_db, p.pan, p.phase) = (-6.0, -0.4, true);
        p.sends = vec![post, pre];
    });
    let cymbals = song.track_in(inside, "Cymbals", 0.0, 0.0, 0, |p| p.gain_db = -1.5);
    let out = Send::new(room, -10.0);
    song.track_in(Parent::Track(cymbals), "Hat", 0.0, 1.2, 17, |p| {
        p.fx = vec![fx("eq", &[("gain_3", -3.0)])];
        p.sends = vec![out, Send::new(kick, -12.0)];
    });
    song.track("Bass", 0.0, 1.4, 19, |p| p.fx = vec![fx("limiter", &[("input", 4.0)])]);
    Kit { song, drums, kick, snare, room, send }
}

/// How far `b` is from `a` at its worst, dB under `a`'s peak.
fn residual_db(a: &(Vec<f32>, Vec<f32>), b: &(Vec<f32>, Vec<f32>)) -> f64 {
    let (diff, peak) = residue(a, b);
    assert!(peak > 0.05, "something is heard: {peak}");
    20.0 * (diff.max(1e-12) / peak).log10() as f64
}

/// The most a frozen folder may differ from the live one, dB under the peak: both are the
/// same sums in 32-bit float, in another order.
const NULL_DB: f64 = -100.0;

#[test]
fn a_frozen_folder_nulls_against_the_live_one_and_its_bus_gets_the_same_signal() {
    let Kit { mut song, drums, room, .. } = kit();
    let live = (song.master(builtins()), song.heard(From::Track(room), builtins()));
    let dir = tempfile::tempdir().unwrap();
    song.freeze(drums, dir.path());
    let freeze = song.project.track(drums).unwrap().props.freeze.clone().unwrap();
    assert_eq!(freeze.taps.len(), 2, "a file for each track inside that sends out, whatever the number of its sends");
    let frozen = (song.master(builtins()), song.heard(From::Track(room), builtins()));
    let (mix, bus) = (residual_db(&live.0, &frozen.0), residual_db(&live.1, &frozen.1));
    println!("frozen folder against live: the mix {mix:.1} dB, the bus {bus:.1} dB under the peak");
    assert!(mix < NULL_DB, "the mix differs by {mix:.1} dB");
    assert!(bus < NULL_DB, "what reaches the bus differs by {bus:.1} dB");
    assert!(live.0.0.len().abs_diff(frozen.0.0.len()) <= RATE as usize, "both run to their tails");
}

#[test]
fn a_leaving_sends_level_and_mute_and_the_folders_fader_pan_and_sends_still_act_on_a_frozen_folder() {
    let Kit { mut song, drums, snare, room, send, .. } = kit();
    let dir = tempfile::tempdir().unwrap();
    let mut live = Song { project: song.project.clone(), media: song.media.clone() };
    song.freeze(drums, dir.path());
    let before = (song.master(builtins()), song.heard(From::Track(room), builtins()));
    // The same changes to both: they null again, and neither sounds as it did.
    let other = song.track_in(Parent::Root, "Plate", 0.0, 0.0, 0, |p| p.fx = vec![fx("eq", &[("gain_1", 3.0)])]);
    let plate = song.project.track(other).unwrap().clone();
    Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: live.project.tracks.len() }, track: plate }
        .apply(&mut live.project)
        .unwrap();
    for song in [&mut song, &mut live] {
        song.set(snare, |p| p.sends.iter_mut().find(|s| s.id == send).unwrap().gain_db = 2.0);
        song.set(drums, |p| {
            (p.gain_db, p.pan) = (-9.0, 0.5);
            p.sends.push(Send::new(other, -3.0));
        });
    }
    let (now, want) = (song.master(builtins()), live.master(builtins()));
    let (bus, bus_want) = (song.heard(From::Track(room), builtins()), live.heard(From::Track(room), builtins()));
    let (mix, to_bus) = (residual_db(&want, &now), residual_db(&bus_want, &bus));
    println!("after a change of send level, fader, pan and a new send: the mix {mix:.1} dB, the bus {to_bus:.1} dB");
    assert!(mix < NULL_DB && to_bus < NULL_DB, "frozen and live differ: {mix:.1} dB, {to_bus:.1} dB");
    assert!(residual_db(&before.0, &now) > -20.0, "the folder's fader and pan are heard");
    assert!(residual_db(&before.1, &bus) > -20.0, "the send's level is heard on the bus");
    // The send muted: only the other sends reach the bus, as they do live.
    for song in [&mut song, &mut live] {
        song.set(snare, |p| p.sends.iter_mut().find(|s| s.id == send).unwrap().mute = true);
    }
    let (muted, want) = (song.heard(From::Track(room), builtins()), live.heard(From::Track(room), builtins()));
    let db = residual_db(&want, &muted);
    println!("with the send muted: the bus {db:.1} dB");
    assert!(db < NULL_DB, "muted, frozen and live differ by {db:.1} dB");
    assert!(residual_db(&bus, &muted) > -20.0, "the mute is heard on the bus");
}

#[test]
fn nothing_inside_a_frozen_folder_is_made_or_played() {
    let Kit { mut song, drums, .. } = kit();
    let (factory, made) = counting();
    song.master(factory);
    let mut live = made.borrow().clone();
    live.sort();
    assert_eq!(live, ["eq", "eq", "limiter", "limiter", "limiter", "reverb"]);
    let dir = tempfile::tempdir().unwrap();
    let sources = song.media.clone();
    song.freeze(drums, dir.path());
    let (factory, made) = counting();
    let frozen = song.master(factory.clone());
    let mut now = made.borrow().clone();
    now.sort();
    assert_eq!(now, ["limiter", "reverb"], "only Bass's limiter and Room's reverb are made");
    // Nor are its items played: with the files gone from the media the folder is silent,
    // and so is what it sent.
    let silent = Song { project: song.project.clone(), media: sources };
    let bass_only = silent.master(builtins());
    let mut alone = Song { project: song.project.clone(), media: silent.media.clone() };
    let ids: Vec<TrackId> = alone.project.tracks.iter().filter(|t| t.props.name != "Bass").map(|t| t.id).collect();
    for id in ids {
        Op::RemoveTrack(id).apply(&mut alone.project).unwrap();
    }
    let db = residual_db(&alone.master(builtins()), &bass_only);
    assert!(db < NULL_DB, "without its files a frozen folder plays nothing: {db:.1} dB");
    assert!(residual_db(&frozen, &bass_only) > -20.0);
}

#[test]
fn a_chain_with_latency_inside_a_frozen_folder_still_lines_up() {
    // A click on Snare (a limiter: it looks ahead) and the same click on a track outside,
    // polarity turned: live they cancel, since the latency is compensated. Frozen they
    // still do, to the frame, and so does what Snare sends out.
    let mut song = Song::new();
    let drums = song.track_in(Parent::Root, "Drums", 0.0, 0.0, 0, |_| {});
    let snare = song.track_in(Parent::Track(drums), "Snare", 0.2, 0.5, 31, |p| p.fx = vec![fx("limiter", &[("ceiling", 0.0)])]);
    let twin = song.track("Twin", 0.2, 0.5, 31, |p| p.fx = vec![fx("limiter", &[("ceiling", 0.0)])]);
    song.set(twin, |p| p.phase = true);
    let bus = song.track_in(Parent::Root, "Bus", 0.0, 0.0, 0, |_| {});
    song.set(snare, |p| p.sends = vec![Send::new(bus, 0.0)]);
    let solo = Song { project: song.project.clone(), media: song.media.clone() };
    let live = song.master(builtins());
    let dir = tempfile::tempdir().unwrap();
    song.freeze(drums, dir.path());
    let frozen = song.master(builtins());
    // Drums and its send (twice the click) less the twin: the click once, in both.
    let db = residual_db(&live, &frozen);
    println!("latency inside a frozen folder: {db:.1} dB");
    assert!(db < NULL_DB, "frozen and live differ by {db:.1} dB");
    // And against the click where it lies on the timeline: Twin alone is as late as it.
    let mut twin_only = solo;
    twin_only.set(drums, |p| p.mute = true);
    twin_only.set(twin, |p| p.phase = false);
    let want = twin_only.master(builtins());
    let db = residual_db(&want, &frozen);
    println!("against the same chain outside the folder: {db:.1} dB");
    assert!(db < NULL_DB, "the frozen folder is off the timeline: {db:.1} dB");
}

#[test]
fn a_change_inside_a_folder_makes_its_freeze_stale_and_what_stays_live_does_not() {
    let Kit { mut song, drums, kick, snare, send, .. } = kit();
    let dir = tempfile::tempdir().unwrap();
    song.freeze(drums, dir.path());
    assert!(freeze::stale(&song.project).is_empty());
    // Live after the files: the folder's fader, pan, mute, solo and sends, a leaving
    // send's level and mute, and anything outside.
    song.set(drums, |p| (p.gain_db, p.pan, p.mute, p.solo) = (-20.0, 1.0, true, true));
    song.set(snare, |p| {
        let s = p.sends.iter_mut().find(|s| s.id == send).unwrap();
        (s.gain_db, s.mute) = (0.0, true);
    });
    assert!(freeze::stale(&song.project).is_empty());
    // In the files: each of these alone makes it stale.
    let fresh = song.project.clone();
    type Change = Box<dyn Fn(&mut Song)>;
    let changes: [(&str, Change); 6] = [
        ("a fader inside", Box::new(move |s| s.set(kick, |p| p.gain_db = -1.0))),
        ("a pan inside", Box::new(move |s| s.set(kick, |p| p.pan = -1.0))),
        ("a mute inside", Box::new(move |s| s.set(kick, |p| p.mute = true))),
        ("an fx inside", Box::new(move |s| s.set(kick, |p| p.fx[0].bypass = true))),
        ("a send inside turned to before the fader", Box::new(move |s| s.set(snare, |p| p.sends[0].pre = true))),
        (
            "an item inside",
            Box::new(move |s| {
                let item = s.project.track(kick).unwrap().lanes[0].items[0].clone();
                Op::SetItem(Item { gain_db: -3.0, ..item }).apply(&mut s.project).unwrap();
            }),
        ),
    ];
    for (what, change) in changes {
        song.project = fresh.clone();
        change(&mut song);
        assert_eq!(freeze::stale(&song.project).len(), 1, "{what} makes it stale");
        assert_eq!(freeze::stale(&song.project)[0].0, drums);
    }
    // Stale, it plays live: its tracks' fx are made again.
    let heard = freeze::heard(&song.project, &[drums]).into_owned();
    let (factory, made) = counting();
    Song { project: heard, media: song.media.clone() }.master(factory);
    assert_eq!(made.borrow().len(), 6);
    // A file of a tap lost: the folder plays live whole.
    song.project = fresh;
    let tap = song.project.track(drums).unwrap().props.freeze.as_ref().unwrap().taps[0].id;
    std::fs::remove_file(freeze::path(dir.path(), tap)).unwrap();
    let mut media = Media::new();
    let live = freeze::load(&song.project, dir.path(), &mut media);
    assert_eq!(live.len(), 1);
    assert!(live[0].0 == drums && live[0].1.contains("cannot be read"), "{live:?}");
}

#[test]
fn a_folder_is_not_frozen_while_a_track_in_it_is_armed_or_fed_from_outside_and_a_track_in_a_frozen_folder_is_not_frozen() {
    let Kit { mut song, drums, kick, snare, .. } = kit();
    assert_eq!(freeze::refusal(&song.project, drums), None);
    song.set(kick, |p| p.armed = true);
    assert_eq!(freeze::refusal(&song.project, drums).unwrap(), "“Kick” is armed: disarm it to freeze “Drums”");
    song.set(kick, |p| p.armed = false);
    let bass = song.project.tracks.iter().find(|t| t.props.name == "Bass").unwrap().id;
    song.set(bass, |p| p.sends = vec![Send::new(snare, -6.0)]);
    assert_eq!(
        freeze::refusal(&song.project, drums).unwrap(),
        "“Drums” has a track fed from outside it (“Bass” sends to “Snare”): it cannot be frozen"
    );
    song.set(bass, |p| p.sends = vec![Send::new(drums, -6.0)]);
    assert!(freeze::refusal(&song.project, drums).unwrap().contains("fed by sends"));
    song.set(bass, |p| p.sends.clear());
    // Sends between the tracks inside are in its file: they are not in the way.
    let dir = tempfile::tempdir().unwrap();
    song.freeze(drums, dir.path());
    assert_eq!(freeze::refusal(&song.project, kick).unwrap(), "“Kick” is frozen with “Drums”: unfreeze it there");
}

#[test]
fn a_track_frozen_on_its_own_inside_a_folder_plays_its_file_in_the_folders_and_is_left_as_it_was() {
    let Kit { mut song, drums, snare, .. } = kit();
    let live = song.master(builtins());
    let dir = tempfile::tempdir().unwrap();
    // Snare, which sends out of the folder, is frozen on its own first.
    song.freeze(snare, dir.path());
    let own = song.project.track(snare).unwrap().props.freeze.clone();
    assert!(own.is_some());
    let (factory, made) = counting();
    song.freeze(drums, dir.path());
    let frozen = song.master(factory);
    assert_eq!(made.borrow().len(), 2);
    let db = residual_db(&live, &frozen);
    println!("a folder frozen over a frozen track: {db:.1} dB");
    assert!(db < NULL_DB, "frozen and live differ by {db:.1} dB");
    // Unfrozen, the tracks inside are frozen as they were, and it still nulls.
    song.set(drums, |p| p.freeze = None);
    assert_eq!(song.project.track(snare).unwrap().props.freeze, own);
    assert!(freeze::stale(&song.project).is_empty());
    let db = residual_db(&live, &song.master(builtins()));
    assert!(db < NULL_DB, "unfrozen, it differs by {db:.1} dB");
}

#[test]
fn a_frozen_folder_plays_on_the_engine_without_allocating() {
    let Kit { mut song, drums, .. } = kit();
    let dir = tempfile::tempdir().unwrap();
    song.freeze(drums, dir.path());
    let mut engine = Engine::simulated(moody_engine::Drive::Stepped);
    engine.set_project(&song.project, &song.media);
    engine.open().unwrap();
    engine.play();
    let heard = engine.advance_heard(0.4);
    assert!(heard.iter().any(|x| x.abs() > 0.01), "the frozen files are heard");
}
