//! Rendering items in place (D-12): right after it, the song plays as it did before, sample
//! for sample within rounding, with reverbs (tails), compressors (state), reversed items,
//! automated fx and mono tracks; the rendered take carries the tail and plays after the
//! fx, so they do not act on it twice. Done as the window does it: the runs rendered with
//! the render job of `inplace`, read back, grown when a tail rings over more, and put in
//! as one undo step by `moody_core::add_rendered`. No audio device is opened.

use moody_core::{Rendered, Session, add_rendered};
use moody_engine::inplace::{self, Run};
use moody_engine::render::{Job, Outcome, Progress, Range, Scope, Settings, Source as From, file_names, run};
use moody_engine::{Audio, Media, Rack, freeze};
use moody_model::*;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

const RATE: u32 = 48_000;

fn fx(name: &str, params: &[(&str, f64)]) -> FxSlot {
    let params: BTreeMap<String, f64> = params.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    FxSlot::new(FxKind::Builtin { name: name.into(), params })
}

/// Noise that never repeats, with an envelope that comes and goes, so that a compressor
/// works and anything out of line shows.
fn noise(secs: f64, seed: u32) -> Vec<f32> {
    let mut x = 0x2545_f491_u32 ^ seed;
    let n = (secs * RATE as f64) as usize;
    (0..n)
        .map(|i| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            let swell = 0.2 + 0.8 * (i as f32 / RATE as f32 * 7.0).sin().abs();
            ((x as f32 / u32::MAX as f32) * 2.0 - 1.0) * 0.8 * swell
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

    /// A top-level track as `change` makes it, with an item of noise for each `(at, secs)`.
    fn track(&mut self, name: &str, items: &[(f64, f64)], change: impl FnOnce(&mut Track)) -> (TrackId, Vec<ItemId>) {
        let mut track = Track::new(name);
        change(&mut track);
        let (id, lane) = (track.id, track.lanes[0].id);
        let project = &self.project;
        let slot = TrackSlot { parent: Parent::Root, index: project.tracks.len() };
        Op::InsertTrack { slot, track }.apply(&mut self.project).unwrap();
        let mut ids = Vec::new();
        for (n, &(at, secs)) in items.iter().enumerate() {
            let source = SourceId::new();
            let seed = self.project.sources.len() as u32 * 7 + n as u32;
            let channels = vec![noise(secs, seed), noise(secs, seed + 1)];
            let frames = channels[0].len() as u64;
            let hash = format!("h{seed}");
            Op::AddSource(Source { id: source, path: String::new(), hash, rate: RATE, channels: 2, frames })
                .apply(&mut self.project)
                .unwrap();
            self.media.insert(source, Audio::new(RATE, channels));
            let item = Item::new(source, at, secs, 0.0);
            ids.push(item.id);
            Op::InsertItem { lane, item }.apply(&mut self.project).unwrap();
        }
        (id, ids)
    }

    /// The master over the song and `tail` seconds after it, left and right.
    fn master(&self, tail: f64) -> (Vec<f32>, Vec<f32>) {
        self.out(From::Master, tail)
    }

    /// What `from` (the master or a stem) gives over the song and `tail` seconds after it.
    fn out(&self, from: From, tail: f64) -> (Vec<f32>, Vec<f32>) {
        let dir = tempfile::tempdir().unwrap();
        let settings = Settings { depth: moody_engine::render::Depth::Float32, tail: Some(tail), ..Settings::default() };
        let scope = Scope { project: &self.project, selection: None, name: "Song", date: "2026-11-14", rate: RATE };
        let files = file_names(&scope, &settings, &[(from, Range::Song)], dir.path()).remove(0);
        let job =
            Job { project: self.project.clone(), media: self.media.clone(), settings, rate: RATE, files: vec![files.unwrap()] };
        let paths = render(&job);
        let audio = Audio::load_wav(&paths[0]).unwrap();
        (audio.channels[0].to_vec(), audio.channels[1].to_vec())
    }

    /// Renders `items` of `track` in place as the window does, into `dir`; returns the runs
    /// it rendered and how many times it rendered.
    fn render_in_place(&mut self, track: TrackId, items: &[ItemId], dir: &Path) -> (Vec<Run>, usize) {
        let t = self.project.track(track).unwrap().clone();
        let spans: Vec<(f64, f64)> =
            t.lanes.iter().flat_map(|l| &l.items).filter(|i| items.contains(&i.id)).map(|i| (i.start, i.end())).collect();
        let mut runs = inplace::runs(&t, &spans);
        let mut passes = 0;
        loop {
            passes += 1;
            let paths: Vec<_> = (0..runs.len()).map(|n| dir.join(format!("{passes} {n}.wav"))).collect();
            let job = inplace::job(&self.project, track, &runs, &paths, RATE, &self.media).unwrap();
            let written = render(&job);
            let audio: Vec<Audio> = written.iter().map(|p| Audio::load_wav(p).unwrap()).collect();
            let lens: Vec<f64> = runs.iter().zip(&audio).map(|(r, a)| inplace::heard_len(a, *r)).collect();
            if let Some(more) = inplace::grow(&t, &runs, &lens) {
                runs = more;
                continue;
            }
            let mut rendered = Vec::new();
            for ((run, audio), len) in runs.iter().zip(audio).zip(lens) {
                let id = SourceId::new();
                let frames = audio.channels[0].len() as u64;
                let source = Source { id, path: String::new(), hash: format!("r{id}"), rate: RATE, channels: 2, frames };
                self.media.insert(id, audio);
                rendered.push(Rendered { track, source, start: run.from, len, name: "Rendered".into() });
            }
            let mut session = Session::new(self.project.clone());
            add_rendered(&mut session, "Render in place", rendered).unwrap();
            self.project = session.project().clone();
            return (runs, passes);
        }
    }
}

/// Renders the job's files with the built-ins, and says where they are.
fn render(job: &Job) -> Vec<std::path::PathBuf> {
    let plan = Arc::new(job.compile(&mut Rack::new(moody_engine::builtins())));
    let mut out = Vec::new();
    run(job, &plan, &Progress::default(), &[], |_, r| out.push(r));
    out.into_iter()
        .map(|r| {
            assert_eq!(r.outcome, Outcome::Wrote, "{r:?}");
            r.path
        })
        .collect()
}

/// The largest difference over the frames both have, and how loud `a` is.
fn residue(a: &(Vec<f32>, Vec<f32>), b: &(Vec<f32>, Vec<f32>)) -> (f32, f32) {
    let n = a.0.len().min(b.0.len());
    let diff = (0..n).map(|i| (a.0[i] - b.0[i]).abs().max((a.1[i] - b.1[i]).abs())).fold(0.0, f32::max);
    (diff, a.0.iter().fold(0f32, |m, x| m.max(x.abs())))
}

/// Renders `items` of `track` of `song` in place and checks that the song sounds as before,
/// over the song and `tail` seconds after. Returns the rendered items.
fn same_after(song: &mut Song, track: TrackId, items: &[ItemId], tail: f64) -> Vec<Item> {
    let before = song.master(tail);
    let dir = tempfile::tempdir().unwrap();
    song.render_in_place(track, items, dir.path());
    let after = song.master(tail);
    let (diff, peak) = residue(&before, &after);
    assert!(peak > 0.01, "something is heard: {peak}");
    assert!(diff < 2e-6, "before and after differ by {diff} (peak {peak})");
    let t = song.project.track(track).unwrap();
    t.lanes.iter().flat_map(|l| &l.items).filter(|i| i.rendered).cloned().collect()
}

#[test]
fn a_reverb_rings_on_in_the_rendered_take_and_the_song_sounds_as_before() {
    let mut song = Song::new();
    let (vox, items) = song.track("Vox", &[(0.5, 1.0)], |t| t.props.fx = vec![fx("reverb", &[("decay", 1.5)])]);
    song.track("Drums", &[(0.0, 3.0)], |_| {});
    let rendered = same_after(&mut song, vox, &items, 4.0);
    assert_eq!(rendered.len(), 1);
    let r = &rendered[0];
    assert!((r.start - 0.5).abs() < 1e-9);
    assert!(r.len > 1.0 + 0.5, "the tail is in the take: {} s", r.len);
    assert!(r.len <= 1.0 + 10.0 + 1e-6, "at most ten seconds of tail");
    // The original where it was, muted; the render on a lane of its own, playing.
    let t = song.project.track(vox).unwrap();
    assert_eq!(t.lanes.len(), 2);
    assert!(t.lanes[0].items[0].id == items[0] && t.lanes[0].items[0].mute, "the original is kept");
    assert_eq!(t.lanes[1].items[0].id, r.id);
    let heard: Vec<_> = t.played(None).into_iter().map(|p| p.item.id).collect();
    assert_eq!(heard, vec![r.id], "the rendered item plays alone");
}

#[test]
fn a_compressor_and_a_second_item_later_play_as_before() {
    let mut song = Song::new();
    let chain = vec![
        fx("compressor", &[("threshold", -24.0), ("ratio", 8.0)]),
        fx("eq", &[("gain_2", 4.0)]),
        fx("reverb", &[("decay", 0.4)]),
    ];
    let (bass, items) = song.track("Bass", &[(0.25, 0.8), (4.0, 0.6)], |t| {
        t.props.fx = chain;
        (t.props.gain_db, t.props.pan, t.props.phase) = (-3.0, 0.4, true);
    });
    let rendered = same_after(&mut song, bass, &items[..1], 2.0);
    assert_eq!(rendered.len(), 1);
    // The second item still plays where it was, through the fx.
    let t = song.project.track(bass).unwrap();
    assert_eq!(t.lanes[0].items.iter().filter(|i| !i.mute).map(|i| i.id).collect::<Vec<_>>(), vec![items[1]]);
}

#[test]
fn a_reversed_item_through_a_reverb_plays_as_before() {
    let mut song = Song::new();
    let (pad, items) = song.track("Pad", &[(0.3, 0.7)], |t| t.props.fx = vec![fx("reverb", &[("decay", 1.0)])]);
    let mut item = song.project.track(pad).unwrap().lanes[0].items[0].clone();
    item.reversed = true;
    Op::SetItem(item).apply(&mut song.project).unwrap();
    let rendered = same_after(&mut song, pad, &items, 3.0);
    assert!(!rendered[0].reversed, "the render holds the reversed sound, played forwards");
}

#[test]
fn an_automated_fx_parameter_plays_as_before() {
    let mut song = Song::new();
    let utility = FxSlot::new(FxKind::builtin("utility"));
    let target = AutoTarget::Param { fx: utility.id, param: "gain".into() };
    let (keys, items) = song.track("Keys", &[(0.0, 2.0)], |t| {
        t.props.fx = vec![utility.clone(), fx("reverb", &[("decay", 0.6)])];
        let mut lane = AutoLane::new(target, "Utility · Gain", Law::Linear, -60.0, 24.0);
        lane.points = vec![AutoPoint::new(0.0, -12.0), AutoPoint::new(0.8, -12.0), AutoPoint::new(1.2, 6.0)];
        t.automation.lanes.push(lane);
    });
    same_after(&mut song, keys, &items, 3.0);
}

#[test]
fn a_mono_track_plays_as_before() {
    let mut song = Song::new();
    let (gtr, items) = song.track("Guitar", &[(0.2, 1.0)], |t| {
        t.props.format = ChannelFormat::Mono;
        t.props.pan = -0.5;
        t.props.fx = vec![fx("compressor", &[("threshold", -20.0)]), fx("reverb", &[("decay", 0.8)])];
    });
    same_after(&mut song, gtr, &items, 3.0);
}

#[test]
fn a_tail_that_rings_over_the_next_item_takes_it_in() {
    let mut song = Song::new();
    let (vox, items) =
        song.track("Vox", &[(0.0, 0.5), (0.8, 0.5), (8.0, 0.5)], |t| t.props.fx = vec![fx("reverb", &[("decay", 1.5)])]);
    let before = song.master(3.0);
    let dir = tempfile::tempdir().unwrap();
    let (runs, passes) = song.render_in_place(vox, &items[..1], dir.path());
    assert_eq!(passes, 2, "rendered again with the item its tail rang over");
    assert_eq!(runs.len(), 1);
    assert!(runs[0].from == 0.0 && (runs[0].to - 1.3).abs() < 1e-9, "{runs:?}");
    let (diff, _) = residue(&before, &song.master(3.0));
    assert!(diff < 2e-6, "before and after differ by {diff}");
    let t = song.project.track(vox).unwrap();
    let playing: Vec<_> = t.lanes[0].items.iter().filter(|i| !i.mute).map(|i| i.id).collect();
    assert_eq!(playing, vec![items[2]], "the far one stays");
}

#[test]
fn rendering_again_does_not_put_the_fx_on_twice() {
    let mut song = Song::new();
    let (vox, items) = song.track("Vox", &[(0.5, 1.0)], |t| t.props.fx = vec![fx("reverb", &[("decay", 0.5)])]);
    let rendered = same_after(&mut song, vox, &items, 3.0);
    let before = song.master(3.0);
    let dir = tempfile::tempdir().unwrap();
    song.render_in_place(vox, &[rendered[0].id], dir.path());
    let (diff, _) = residue(&before, &song.master(3.0));
    assert!(diff < 2e-6, "a rendered take rendered again is the same: {diff}");
}

#[test]
fn a_frozen_track_or_a_click_track_is_refused_in_words() {
    let mut song = Song::new();
    let (bass, _) = song.track("Bass", &[(0.0, 1.0)], |t| t.props.freeze = Some(Freeze::new(SourceId::new(), "")));
    let why = inplace::refusal(&song.project, bass).unwrap();
    assert!(why.contains("“Bass” is frozen"), "{why}");
    let (click, _) = song.track("Click", &[], |t| {
        let lane = &mut t.lanes[0];
        lane.items.push(Item::click(ClickPattern::default(), 0.0, 4.0));
    });
    let why = inplace::refusal(&song.project, click).unwrap();
    assert!(why.contains("click track"), "{why}");
}

#[test]
fn a_rendered_item_moved_to_another_track_still_plays_after_its_fx_not_through_them() {
    let mut song = Song::new();
    let (vox, items) = song.track("Vox", &[(0.5, 1.0)], |t| t.props.fx = vec![fx("reverb", &[("decay", 0.8)])]);
    // A track whose fx would all but silence what went through them.
    let (other, _) = song.track("Other", &[], |t| t.props.fx = vec![fx("utility", &[("gain", -60.0)])]);
    let rendered = same_after(&mut song, vox, &items, 3.0);
    let lane = song.project.track(other).unwrap().lanes[0].id;
    let item = rendered[0].clone();
    Op::RemoveItem(item.id).apply(&mut song.project).unwrap();
    Op::InsertItem { lane, item }.apply(&mut song.project).unwrap();
    let moved = song.master(3.0);
    let mut props = song.project.track(other).unwrap().props.clone();
    props.fx.clear();
    Op::SetTrack { id: other, props }.apply(&mut song.project).unwrap();
    let (diff, peak) = residue(&moved, &song.master(3.0));
    assert!(peak > 0.01, "it is heard on the other track at its level: {peak}");
    assert!(diff < 1e-6, "the other track's fx do not act on it: {diff}");
}

#[test]
fn a_track_holding_a_rendered_item_freezes_and_renders_as_a_stem_as_it_plays() {
    let mut song = Song::new();
    let (vox, items) = song.track("Vox", &[(0.5, 1.0), (4.0, 1.0)], |t| {
        t.props.fx = vec![fx("compressor", &[("threshold", -20.0)]), fx("reverb", &[("decay", 0.8)])]
    });
    song.track("Drums", &[(0.0, 3.0)], |_| {});
    let stem = song.out(From::Track(vox), 3.0);
    let rendered = same_after(&mut song, vox, &items[..1], 3.0);
    let (diff, _) = residue(&stem, &song.out(From::Track(vox), 3.0));
    assert!(diff < 2e-6, "the stem is the same after: {diff}");
    // Frozen, the rendered item goes into the file after the fx, as it plays live.
    let live = song.master(3.0);
    let dir = tempfile::tempdir().unwrap();
    let id = SourceId::new();
    let job = freeze::job(&song.project, vox, id, dir.path(), RATE, &song.media).unwrap();
    let mut audio = Audio::load_wav(&render(&job)[0]).unwrap();
    freeze::trim(&mut audio);
    song.media.insert(id, audio);
    let key = freeze::key(&song.project, song.project.track(vox).unwrap());
    let mut props = song.project.track(vox).unwrap().props.clone();
    props.freeze = Some(Freeze::new(id, key.clone()));
    Op::SetTrack { id: vox, props }.apply(&mut song.project).unwrap();
    let (diff, peak) = residue(&live, &song.master(3.0));
    assert!(peak > 0.01 && diff < 2e-6, "frozen, it plays as it did live: {diff} (peak {peak})");
    // The frozen file depends on the flag: an item that plays through the fx is another file.
    let mut track = song.project.track(vox).unwrap().clone();
    for item in track.lanes.iter_mut().flat_map(|l| &mut l.items).filter(|i| i.id == rendered[0].id) {
        item.rendered = false;
    }
    assert_ne!(freeze::key(&song.project, &track), key);
}
