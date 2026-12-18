//! The mix path, rendered offline: folders as buses, polarity, fx, sends, solo through
//! sends and plug-in delay compensation. No audio device is opened.

use moody_engine::{Audio, sim};
use moody_engine::{Drive, Engine, Fx, FxFactory, KernelCache, Media, Quality, Rack, builtin, compile_in, render};
use moody_model::*;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

const RATE: u32 = 48_000;

/// Delays its input by a whole number of frames, and says so.
struct Late {
    line: Vec<[f32; 2]>,
    at: usize,
}

impl Fx for Late {
    fn prepare(&mut self, _: f64, _: usize) {}
    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        if self.line.is_empty() {
            return;
        }
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            let [a, b] = std::mem::replace(&mut self.line[self.at], [*x, *y]);
            (*x, *y) = (a, b);
            self.at = (self.at + 1) % self.line.len();
        }
    }
    fn latency(&self) -> usize {
        self.line.len()
    }
    fn reset(&mut self) {
        self.line.fill([0.0; 2]);
    }
    fn set_param(&mut self, _: u32, _: f64) {}
}

/// Holds the signal to ±1: not linear, so it shows whether it ran on a sum.
struct Clip;

impl Fx for Clip {
    fn prepare(&mut self, _: f64, _: usize) {}
    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        l.iter_mut().chain(r.iter_mut()).for_each(|x| *x = x.clamp(-1.0, 1.0));
    }
    fn reset(&mut self) {}
    fn set_param(&mut self, _: u32, _: f64) {}
}

/// Ignores its input and plays the frames it has run, times its one parameter: its
/// output says whether it was reset or made again.
struct Counter {
    count: u32,
    scale: f32,
}

impl Fx for Counter {
    fn prepare(&mut self, _: f64, _: usize) {}
    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            *x = self.count as f32 * self.scale;
            *y = *x;
            self.count += 1;
        }
    }
    fn reset(&mut self) {
        self.count = 0;
    }
    fn set_param(&mut self, id: u32, value: f64) {
        if id == 0 {
            self.scale = value as f32;
        }
    }
}

/// The built-ins and the test processors above.
fn factory() -> FxFactory {
    Rc::new(|slot: &FxSlot| {
        let FxKind::Builtin { name, params } = &slot.kind else { return None };
        let fx: Box<dyn Fx> = match name.as_str() {
            "test.late" => Box::new(Late { line: vec![[0.0; 2]; params["frames"] as usize], at: 0 }),
            "test.clip" => Box::new(Clip),
            "test.counter" => Box::new(Counter { count: 0, scale: 1.0 }),
            _ => return builtin(name).map(|b| b.make()),
        };
        Some(fx)
    })
}

fn fx(name: &str, params: &[(&str, f64)]) -> FxSlot {
    let params: BTreeMap<String, f64> = params.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    FxSlot::new(FxKind::Builtin { name: name.into(), params })
}

/// A second of something that never repeats, so that anything out of line shows.
fn noise() -> Vec<f32> {
    let mut x = 0x2545_f491_u32;
    (0..RATE)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x as f32 / u32::MAX as f32) * 2.0 - 1.0
        })
        .collect()
}

struct Mix {
    project: Project,
    media: Media,
    kernels: KernelCache,
    noise: SourceId,
    dc: SourceId,
    /// Left 1, right 0.
    left: SourceId,
}

impl Mix {
    fn new() -> Self {
        let mut mix = Self {
            project: Project::new(),
            media: Media::new(),
            kernels: KernelCache::default(),
            noise: SourceId::new(),
            dc: SourceId::new(),
            left: SourceId::new(),
        };
        let one = vec![1.0; RATE as usize];
        mix.source(mix.noise, vec![noise()]);
        mix.source(mix.dc, vec![one.clone()]);
        mix.source(mix.left, vec![one, vec![0.0; RATE as usize]]);
        mix
    }

    fn source(&mut self, id: SourceId, channels: Vec<Vec<f32>>) {
        let (frames, count) = (channels[0].len() as u64, channels.len() as u16);
        let source = Source { id, path: String::new(), hash: String::new(), rate: RATE, channels: count, frames };
        Op::AddSource(source).apply(&mut self.project).unwrap();
        self.media.insert(id, Audio::new(RATE, channels));
    }

    /// Adds a track under `parent` or at the top, playing `source` for a second.
    fn track(&mut self, parent: Option<TrackId>, source: Option<SourceId>, change: impl FnOnce(&mut TrackProps)) -> TrackId {
        let mut track = Track::new("Track");
        change(&mut track.props);
        let (id, lane) = (track.id, track.lanes[0].id);
        let project = &self.project;
        let (parent, index) = match parent {
            Some(p) => (Parent::Track(p), self.project.track(p).unwrap().children.len()),
            None => (Parent::Root, project.tracks.len()),
        };
        Op::InsertTrack { slot: TrackSlot { parent, index }, track }.apply(&mut self.project).unwrap();
        if let Some(source) = source {
            Op::InsertItem { lane, item: Item::new(source, 0.0, 1.0, 0.0) }.apply(&mut self.project).unwrap();
        }
        id
    }

    fn set(&mut self, id: TrackId, change: impl FnOnce(&mut TrackProps)) {
        let mut props = self.project.track(id).unwrap().props.clone();
        change(&mut props);
        Op::SetTrack { id, props }.apply(&mut self.project).unwrap();
    }

    fn send(&mut self, from: TrackId, to: TrackId, db: f64, pre: bool) -> SendId {
        let send = Send { pre, ..Send::new(to, db) };
        let id = send.id;
        self.set(from, |p| p.sends.push(send));
        id
    }

    fn plan(&mut self) -> Arc<moody_engine::Plan> {
        let mut rack = Rack::new(factory());
        Arc::new(compile_in(&self.project, &self.media, RATE as f64, Quality::Offline, &mut self.kernels, &mut rack))
    }

    /// The second rendered, split into left and right.
    fn render(&mut self) -> (Vec<f32>, Vec<f32>) {
        let out = render(self.plan(), 0.0, 1.0);
        (out.iter().step_by(2).copied().collect(), out.iter().skip(1).step_by(2).copied().collect())
    }

    /// Left and right in the middle of the second.
    fn level(&mut self) -> (f32, f32) {
        let (l, r) = self.render();
        (l[RATE as usize / 2], r[RATE as usize / 2])
    }
}

fn db(db: f64) -> f32 {
    10f64.powf(db / 20.0) as f32
}

fn near(got: (f32, f32), want: (f32, f32)) {
    assert!((got.0 - want.0).abs() < 1e-4 && (got.1 - want.1).abs() < 1e-4, "got {got:?}, expected {want:?}");
}

/// The loudest sample of either side.
fn loudest((l, r): &(Vec<f32>, Vec<f32>)) -> f32 {
    l.iter().chain(r).fold(0.0f32, |m, x| m.max(x.abs()))
}

#[test]
fn a_folder_runs_its_fx_and_fader_on_the_sum_of_its_children() {
    let mut mix = Mix::new();
    let folder = mix.track(None, None, |p| {
        p.gain_db = -6.0;
        p.fx = vec![fx("test.clip", &[])];
    });
    for _ in 0..2 {
        mix.track(Some(folder), Some(mix.dc), |p| p.gain_db = 20.0 * 0.8f64.log10());
    }
    // 0.8 and 0.8 make 1.6, held to 1 on the folder, then 6 dB down. Each child alone
    // would have passed the clip untouched.
    near(mix.level(), (db(-6.0), db(-6.0)));
}

#[test]
fn inverting_the_polarity_of_a_copy_nulls_it() {
    let mut mix = Mix::new();
    mix.track(None, Some(mix.noise), |_| {});
    let copy = mix.track(None, Some(mix.noise), |_| {});
    assert!(loudest(&mix.render()) > 1.0, "in phase they add");
    mix.set(copy, |p| p.phase = true);
    assert_eq!(loudest(&mix.render()), 0.0);
}

#[test]
fn sends_before_and_after_the_fader_arrive_at_their_level_and_mute_silences_them() {
    let mut mix = Mix::new();
    // The source's own way out is closed, so that only its sends are heard: the first,
    // before the fader, comes out on the left; the second, after it, on the right.
    let closed = mix.track(None, None, |p| p.gain_db = f64::NEG_INFINITY);
    let source = mix.track(Some(closed), Some(mix.dc), |p| p.gain_db = -6.0);
    let left = mix.track(None, None, |p| p.pan = -1.0);
    let right = mix.track(None, None, |p| p.pan = 1.0);
    let pre = mix.send(source, left, -6.0, true);
    mix.send(source, right, -6.0, false);
    near(mix.level(), (db(-6.0), db(-12.0)));
    // A pan is after the pre-fader tap and before the post-fader one.
    mix.set(source, |p| p.pan = -1.0);
    near(mix.level(), (db(-6.0), 0.0));
    mix.set(source, |p| p.pan = 0.0);
    // A muted track sends nothing, before the fader or after.
    mix.set(source, |p| p.mute = true);
    near(mix.level(), (0.0, 0.0));
    mix.set(source, |p| p.mute = false);
    mix.set(source, |p| p.sends.iter_mut().filter(|s| s.id == pre).for_each(|s| s.mute = true));
    near(mix.level(), (0.0, db(-12.0)));
}

#[test]
fn a_document_that_loops_anyway_plays_without_the_send_that_closes_the_loop() {
    let mut mix = Mix::new();
    let a = mix.track(None, Some(mix.dc), |_| {});
    let b = mix.track(None, None, |_| {});
    mix.send(a, b, 0.0, false);
    // Written by hand, past the check that would refuse it.
    let project = &mut mix.project;
    let back = Send::new(a, 0.0);
    project.tracks[1].props.sends.push(back);
    near(mix.level(), (2.0, 2.0));
}

#[test]
fn utility_sets_gain_width_mono_and_polarity() {
    let mut mix = Mix::new();
    let track = mix.track(None, Some(mix.left), |_| {});
    let mut with = |params: &[(&str, f64)]| {
        mix.set(track, |p| p.fx = vec![fx("utility", params)]);
        mix.level()
    };
    near(with(&[]), (1.0, 0.0));
    near(with(&[("mono", 1.0)]), (0.5, 0.5));
    near(with(&[("width", 0.0)]), (0.5, 0.5));
    near(with(&[("width", 200.0)]), (1.5, -0.5));
    near(with(&[("gain", -6.0)]), (db(-6.0), 0.0));
    near(with(&[("phase_left", 1.0)]), (-1.0, 0.0));
    near(with(&[("phase_left", 1.0), ("mono", 1.0)]), (-0.5, -0.5));
}

#[test]
fn a_latent_fx_still_nulls_against_an_inverted_copy_and_the_render_starts_on_time() {
    let mut mix = Mix::new();
    mix.track(None, Some(mix.noise), |p| p.fx = vec![fx("test.late", &[("frames", 100.0)])]);
    mix.track(None, Some(mix.noise), |p| p.phase = true);
    assert_eq!(mix.plan().latency, 100);
    assert_eq!(loudest(&mix.render()), 0.0);
    // Bypassed, it adds no latency and there is nothing to make up.
    let late = mix.project.tracks[0].id;
    mix.set(late, |p| p.fx[0].bypass = true);
    assert_eq!(mix.plan().latency, 0);
    assert_eq!(loudest(&mix.render()), 0.0);
}

#[test]
fn a_bypassed_chain_plays_the_track_dry_adds_no_latency_and_keeps_each_fxs_own_switch() {
    let mut mix = Mix::new();
    let chain = vec![fx("test.late", &[("frames", 100.0)]), fx("utility", &[("gain", -12.0)])];
    let wet = mix.track(None, Some(mix.noise), |p| p.fx = chain);
    // Its inverted copy, dry: the two null only when the chain is out, and on time.
    mix.track(None, Some(mix.noise), |p| p.phase = true);
    assert_eq!(mix.plan().latency, 100);
    assert!(loudest(&mix.render()) > 0.1, "through its chain it is 12 dB down: nothing nulls");
    mix.set(wet, |p| p.fx_bypass = true);
    assert_eq!(mix.plan().latency, 0, "nothing to make up");
    assert_eq!(loudest(&mix.render()), 0.0);
    assert!(mix.project.track(wet).unwrap().props.fx.iter().all(|slot| !slot.bypass), "no fx's own switch moved");
    // Back on, an fx bypassed by its own switch is still out.
    mix.set(wet, |p| (p.fx_bypass, p.fx[1].bypass) = (false, true));
    assert_eq!(mix.plan().latency, 100);
    assert_eq!(loudest(&mix.render()), 0.0, "the delay alone is made up for");
}

#[test]
fn delay_compensation_lines_up_children_inside_a_folder_and_the_folder_with_the_rest() {
    let mut mix = Mix::new();
    let folder = mix.track(None, None, |p| p.fx = vec![fx("test.late", &[("frames", 50.0)])]);
    mix.track(Some(folder), Some(mix.noise), |p| p.fx = vec![fx("test.late", &[("frames", 100.0)])]);
    // Two children that null each other only if they are lined up in the folder.
    mix.track(Some(folder), Some(mix.noise), |_| {});
    mix.track(Some(folder), Some(mix.noise), |p| {
        p.phase = true;
        p.fx = vec![fx("test.late", &[("frames", 30.0)])];
    });
    mix.track(None, Some(mix.noise), |p| p.phase = true);
    assert_eq!(mix.plan().latency, 150);
    assert_eq!(loudest(&mix.render()), 0.0);
}

#[test]
fn delay_compensation_lines_up_what_comes_through_a_send() {
    let mut mix = Mix::new();
    let closed = mix.track(None, None, |p| p.gain_db = f64::NEG_INFINITY);
    let late = mix.track(Some(closed), Some(mix.noise), |p| p.fx = vec![fx("test.late", &[("frames", 20.0)])]);
    let plain = mix.track(Some(closed), Some(mix.noise), |_| {});
    let ret = mix.track(None, None, |p| p.fx = vec![fx("test.late", &[("frames", 64.0)])]);
    // Both reach the return at once, the plain one delayed on its send to meet the other.
    mix.send(late, ret, 0.0, true);
    mix.send(plain, ret, 0.0, false);
    mix.track(None, Some(mix.noise), |p| p.phase = true);
    mix.track(None, Some(mix.noise), |p| p.phase = true);
    assert_eq!(mix.plan().latency, 84);
    assert_eq!(loudest(&mix.render()), 0.0);
}

#[test]
fn the_master_fx_and_fader_apply_to_the_sum() {
    let mut mix = Mix::new();
    mix.track(None, Some(mix.dc), |_| {});
    mix.track(None, Some(mix.dc), |_| {});
    let mut props = mix.project.props.clone();
    props.master = Master {
        gain_db: -6.0,
        fx: vec![fx("test.clip", &[]), fx("test.late", &[("frames", 10.0)])],
        output: None,
        automation: Automation::default(),
    };
    Op::SetProject { props }.apply(&mut mix.project).unwrap();
    assert_eq!(mix.plan().latency, 10);
    // 1 and 1 make 2, held to 1, then 6 dB down.
    near(mix.level(), (db(-6.0), db(-6.0)));
}

#[test]
fn a_track_that_receives_from_a_soloed_track_is_heard_and_one_that_does_not_is_not() {
    let mut mix = Mix::new();
    let voice = mix.track(None, Some(mix.dc), |p| {
        p.solo = true;
        p.pan = -1.0;
    });
    let other = mix.track(None, Some(mix.dc), |_| {});
    // A return inside a folder: the folder passes what is heard below it.
    let folder = mix.track(None, None, |_| {});
    let ret = mix.track(Some(folder), Some(mix.dc), |p| p.pan = 1.0);
    mix.send(voice, ret, -6.0, true);
    // The return hears the voice, and its own item, as it is fed by what is heard.
    near(mix.level(), (1.0, 1.0 + db(-6.0)));
    // Mute still silences a return; a solo would win.
    mix.set(ret, |p| p.mute = true);
    near(mix.level(), (1.0, 0.0));
    mix.set(ret, |p| p.mute = false);
    // Soloing something else leaves the voice and the return silent.
    mix.set(voice, |p| p.solo = false);
    mix.set(other, |p| p.solo = true);
    near(mix.level(), (1.0, 1.0));
}

#[test]
fn an_fx_keeps_its_state_across_edits_and_hears_a_new_setting_without_a_reset() {
    let mut mix = Mix::new();
    let track = mix.track(None, None, |p| p.fx = vec![fx("test.counter", &[("scale", 1e-5)])]);
    let mut engine = Engine::simulated(Drive::Stepped);
    engine.set_fx_factory(factory());
    engine.set_project(&mix.project, &mix.media);
    engine.open().unwrap();
    engine.play();
    let frames = sim::RATE as usize / 10;
    let first = engine.advance_heard(0.1);
    let at = |heard: &[f32], i: usize| heard[2 * i];
    assert_eq!(at(&first, 0), 0.0);
    assert_eq!(at(&first, frames - 1), (frames - 1) as f32 * 1e-5f32);
    // An edit elsewhere swaps the plan; the instance carries on counting.
    mix.track(None, None, |_| {});
    engine.set_project(&mix.project, &mix.media);
    let second = engine.advance_heard(0.1);
    assert_eq!(at(&second, 0), frames as f32 * 1e-5f32, "not reset, not made again");
    // A new setting reaches the running instance.
    mix.set(track, |p| p.fx[0].kind = fx("test.counter", &[("scale", 2e-5)]).kind);
    engine.set_project(&mix.project, &mix.media);
    let third = engine.advance_heard(0.1);
    assert_eq!(at(&third, 0), (2 * frames) as f32 * 2e-5f32);
    // A seek starts it over.
    engine.seek(0.0);
    let fourth = engine.advance_heard(0.1);
    assert_eq!(at(&fourth, 0), 0.0);
}

#[test]
fn every_built_in_renders_in_a_chain() {
    // The Drum machine and the Sampler play notes only: the listening pack hears them.
    for b in moody_engine::BUILTINS.iter().filter(|b| !matches!(b.name, "drums" | "sampler" | "piano")) {
        let mut mix = Mix::new();
        // Noise has no pitch for the synth to play: its dry sound shows it passes.
        let params: &[(&str, f64)] = if b.name == "synth" { &[("dry", 100.0)] } else { &[] };
        mix.track(None, Some(mix.noise), |p| p.fx = vec![fx(b.name, params)]);
        let out = mix.render();
        assert!(out.0.iter().chain(&out.1).all(|x| x.is_finite()), "{}", b.name);
        assert!(loudest(&out) > 0.1, "{} plays nothing", b.name);
    }
}

#[test]
fn the_limiters_look_ahead_is_compensated_so_it_nulls_against_an_inverted_copy() {
    let mut mix = Mix::new();
    // Under its ceiling the limiter is a delay alone; the copy is delayed to meet it.
    let quiet = || fx("utility", &[("gain", -12.0)]);
    mix.track(None, Some(mix.noise), |p| p.fx = vec![quiet(), fx("limiter", &[("ceiling", 0.0)])]);
    mix.track(None, Some(mix.noise), |p| {
        p.phase = true;
        p.fx = vec![quiet()];
    });
    assert_eq!(mix.plan().latency, (RATE as f64 * 0.0015).round() as usize);
    assert_eq!(loudest(&mix.render()), 0.0);
}

#[test]
fn a_built_ins_readout_and_state_last_across_an_edit_while_playing() {
    use moody_dsp::fx::loudness::{INTEGRATED as integrated, measured};
    let mut mix = Mix::new();
    let meter = fx("loudness", &[]);
    let id = meter.id;
    let track = mix.track(None, Some(mix.noise), |p| p.fx = vec![fx("utility", &[]), meter]);
    let mut engine = Engine::simulated(Drive::Stepped);
    engine.set_project(&mix.project, &mix.media);
    engine.open().unwrap();
    let readout = engine.fx_readout(id).expect("the loudness meter has a readout");
    engine.play();
    engine.advance(0.6);
    assert!(measured(readout.get(integrated)), "{}", readout.get(integrated));
    // An edit of the other fx swaps the plan in; the meter is the same and carries on.
    mix.set(track, |p| {
        let FxKind::Builtin { params, .. } = &mut p.fx[0].kind else { unreachable!() };
        params.insert("gain".into(), -3.0);
    });
    engine.set_project(&mix.project, &mix.media);
    assert!(Arc::ptr_eq(&readout, &engine.fx_readout(id).unwrap()));
    assert!(measured(readout.get(integrated)), "not started again");
    engine.advance(0.2);
    assert!(measured(readout.get(integrated)));
    // One with nothing to show has no readout.
    let utility = mix.project.track(track).unwrap().props.fx[0].id;
    assert!(engine.fx_readout(utility).is_none());
}

#[test]
fn a_slice_on_a_pad_plays_its_stretch_of_the_file_only() {
    let path = std::env::temp_dir().join(format!("moody-engine-slice-{}.wav", std::process::id()));
    let samples: Vec<f32> = (0..48_000).flat_map(|i| [i as f32 / 48_000.0; 2]).collect();
    moody_engine::save_wav(&path, 48_000, &samples).unwrap();
    let file = path.to_string_lossy().into_owned();
    let pad = Pad {
        key: 36,
        name: "Slice 1".into(),
        sound: Some(PadSound::Slice { file, from: 12_000, to: 18_000 }),
        choke: 0,
        out: None,
    };
    let specs = moody_engine::pad_specs(&[pad]);
    let moody_dsp::fx::drums::Sound::Sample { channels, rate } = &specs[0].sound else { panic!("no sample") };
    assert_eq!((channels[0].len(), *rate), (6_000, 48_000.0));
    assert!((channels[0][0] - 0.25).abs() < 1e-3, "it starts a quarter in: {}", channels[0][0]);
}
