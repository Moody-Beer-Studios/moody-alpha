//! Channel formats (E-8): mono and stereo tracks, what each makes of the other's sources,
//! their fx and pan, and switching between them without losing an fx. Rendered offline or
//! on the simulated device; no audio device is opened.

use moody_engine::render::{Channels, Depth, Job, Outcome, Progress, Range, Scope, Settings, Source as From, file_names, run};
use moody_engine::{Audio, Drive, Engine, Fx, FxFactory, KernelCache, Media, Quality, Rack, builtin, compile_in, render};
use moody_model::*;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

// Any allocation inside `Processor::process` aborts the test run (B-5): the mono path
const RATE: u32 = 48_000;

/// Doubles a channel it runs alone, and triples a stereo pair: what it gives says how it
/// was run. It offers a mono layout, as some plug-ins do.
struct Either {
    mono: bool,
}

impl Fx for Either {
    fn prepare(&mut self, _: f64, _: usize) {}
    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        l.iter_mut().chain(r.iter_mut()).for_each(|x| *x *= if self.mono { 2.0 } else { 3.0 });
    }
    fn process_mono(&mut self, x: &mut [f32], spare: &mut [f32]) {
        if !self.mono {
            panic!("a stereo layout gets its mono signal through `process`, not here");
        }
        let _ = spare;
        x.iter_mut().for_each(|x| *x *= 2.0);
    }
    fn set_channels(&mut self, channels: usize) -> bool {
        self.mono = channels == 1;
        true
    }
    fn reset(&mut self) {}
    fn set_param(&mut self, _: u32, _: f64) {}
}

/// Puts its input on the left and the inverse on the right: on a mono track the two
/// cancel, as summing a pair a processor gives does.
struct Spread;

impl Fx for Spread {
    fn prepare(&mut self, _: f64, _: usize) {}
    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            let m = 0.5 * (*x + *y);
            (*x, *y) = (m, -m);
        }
    }
    fn reset(&mut self) {}
    fn set_param(&mut self, _: u32, _: f64) {}
}

/// The built-ins and the test processors above, counting the instances it makes.
fn factory(made: Rc<Cell<u32>>) -> FxFactory {
    Rc::new(move |slot: &FxSlot| {
        let FxKind::Builtin { name, .. } = &slot.kind else { return None };
        made.set(made.get() + 1);
        let fx: Box<dyn Fx> = match name.as_str() {
            "test.either" => Box::new(Either { mono: false }),
            "test.spread" => Box::new(Spread),
            _ => return builtin(name).map(|b| b.make()),
        };
        Some(fx)
    })
}

fn fx(name: &str, params: &[(&str, f64)]) -> FxSlot {
    let params: BTreeMap<String, f64> = params.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    FxSlot::new(FxKind::Builtin { name: name.into(), params })
}

/// A second of something that never repeats.
fn noise(seed: u32) -> Vec<f32> {
    let mut x = seed;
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
    /// One channel of noise.
    noise: SourceId,
    /// Two channels of different noise.
    pair: SourceId,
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
            pair: SourceId::new(),
            left: SourceId::new(),
        };
        mix.source(mix.noise, vec![noise(0x2545_f491)]);
        mix.source(mix.pair, vec![noise(7), noise(0x9e37_79b9)]);
        mix.source(mix.left, vec![vec![1.0; RATE as usize], vec![0.0; RATE as usize]]);
        mix
    }

    fn source(&mut self, id: SourceId, channels: Vec<Vec<f32>>) {
        let (frames, count) = (channels[0].len() as u64, channels.len() as u16);
        let source = Source { id, path: String::new(), hash: String::new(), rate: RATE, channels: count, frames };
        Op::AddSource(source).apply(&mut self.project).unwrap();
        self.media.insert(id, Audio::new(RATE, channels));
    }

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

    fn render(&mut self) -> (Vec<f32>, Vec<f32>) {
        let mut rack = Rack::new(factory(Rc::default()));
        let plan = compile_in(&self.project, &self.media, RATE as f64, Quality::Offline, &mut self.kernels, &mut rack);
        let out = render(Arc::new(plan), 0.0, 1.0);
        (out.iter().step_by(2).copied().collect(), out.iter().skip(1).step_by(2).copied().collect())
    }

    fn level(&mut self) -> (f32, f32) {
        let (l, r) = self.render();
        (l[RATE as usize / 2], r[RATE as usize / 2])
    }
}

fn super_noise() -> Vec<f32> {
    noise(0x2545_f491)
}

fn near(got: (f32, f32), want: (f32, f32)) {
    assert!((got.0 - want.0).abs() < 1e-6 && (got.1 - want.1).abs() < 1e-6, "got {got:?}, expected {want:?}");
}

fn db(db: f64) -> f32 {
    10f64.powf(db / 20.0) as f32
}

#[test]
fn a_stereo_source_on_a_mono_track_is_summed_and_halved_and_the_pan_places_it() {
    let mut mix = Mix::new();
    let track = mix.track(None, Some(mix.left), |p| p.format = ChannelFormat::Mono);
    near(mix.level(), (0.5, 0.5));
    // The pan law is the stereo track's: unity at the centre, a side only lowers the other.
    mix.set(track, |p| p.pan = -1.0);
    near(mix.level(), (0.5, 0.0));
    mix.set(track, |p| p.pan = 0.5);
    near(mix.level(), (0.25, 0.5));
    mix.set(track, |p| p.gain_db = -6.0);
    near(mix.level(), (0.25 * db(-6.0), 0.5 * db(-6.0)));
}

#[test]
fn a_stereo_track_plays_as_before_with_the_balance_law_unchanged() {
    let mut mix = Mix::new();
    // A pair keeps its sides; the pan only lowers the far one; a mono source is on both.
    let track = mix.track(None, Some(mix.left), |p| {
        p.pan = 0.5;
        p.gain_db = -6.0;
    });
    near(mix.level(), (0.5 * db(-6.0), 0.0));
    mix.set(track, |p| p.pan = -0.25);
    near(mix.level(), (db(-6.0), 0.0));
    let (l, r) = mix.render();
    assert_eq!(r[100], 0.0, "the right of the source is silent and stays so");
    assert_eq!(l[100], db(-6.0));
    mix.set(track, |p| p.pan = 0.25);
    let noise = mix.track(None, Some(mix.noise), |p| p.pan = 0.25);
    mix.set(track, |p| p.mute = true);
    let (l, r) = mix.render();
    let want = super_noise();
    let _ = noise;
    // Past the ramps an item's edges get.
    let middle = 1000..RATE as usize - 1000;
    assert!(middle.clone().all(|i| l[i] == 0.75 * want[i]), "a mono source is on both sides, the far one lowered");
    assert!(middle.clone().all(|i| r[i] == want[i]));
}

#[test]
fn a_document_from_before_channel_formats_reads_as_stereo_and_writes_back_unchanged() {
    let mut mix = Mix::new();
    mix.track(None, Some(mix.noise), |p| p.pan = 0.3);
    let text = serde_json::to_string(&mix.project).unwrap();
    let props = serde_json::to_value(&mix.project.tracks[0].props).unwrap();
    assert!(props.get("format").is_none(), "stereo is not written");
    let back: Project = serde_json::from_str(&text).unwrap();
    assert_eq!(back.tracks[0].props.format, ChannelFormat::Stereo);
    assert_eq!(serde_json::to_string(&back).unwrap(), text);
    let mono = mix.project.tracks[0].id;
    mix.set(mono, |p| p.format = ChannelFormat::Mono);
    let text = serde_json::to_string(&mix.project).unwrap();
    assert!(text.contains(r#""format":"mono""#), "{text}");
}

#[test]
fn a_mono_source_sounds_exactly_the_same_on_a_mono_and_a_stereo_track() {
    let chain =
        || vec![fx("eq", &[("gain_2", 6.0)]), fx("compressor", &[("threshold", -20.0)]), fx("utility", &[("gain", -3.0)])];
    let mut stereo = Mix::new();
    stereo.track(None, Some(stereo.noise), |p| {
        p.fx = chain();
        p.pan = 0.3;
        p.gain_db = -2.0;
    });
    let mut mono = Mix::new();
    mono.track(None, Some(mono.noise), |p| {
        p.fx = chain();
        p.pan = 0.3;
        p.gain_db = -2.0;
        p.format = ChannelFormat::Mono;
    });
    let (a, b) = (stereo.render(), mono.render());
    assert!(a.0.iter().any(|x| x.abs() > 0.1));
    assert_eq!(a, b, "a symmetric chain gives a mono signal's sides back as one");
}

#[test]
fn an_fx_on_a_mono_track_hears_one_channel_and_what_it_spreads_is_summed_back() {
    let mut mix = Mix::new();
    let track = mix.track(None, Some(mix.pair), |p| p.fx = vec![fx("test.spread", &[])]);
    let (l, r) = mix.render();
    assert!(l.iter().zip(&r).all(|(a, b)| *a == -*b) && l.iter().any(|x| x.abs() > 0.1), "stereo: spread");
    mix.set(track, |p| p.format = ChannelFormat::Mono);
    let (l, r) = mix.render();
    assert!(l.iter().chain(&r).all(|x| *x == 0.0), "mono: the sides it made cancel");
}

#[test]
fn a_mono_folder_sums_its_stereo_children_and_a_mono_child_is_panned_into_a_stereo_folder() {
    let mut mix = Mix::new();
    let folder = mix.track(None, None, |p| p.format = ChannelFormat::Mono);
    mix.track(Some(folder), Some(mix.left), |p| p.pan = -1.0);
    // The child gives (1, 0); the folder sums that to 0.5 on both sides.
    near(mix.level(), (0.5, 0.5));
    let mut mix = Mix::new();
    let folder = mix.track(None, None, |_| {});
    mix.track(Some(folder), Some(mix.left), |p| {
        p.format = ChannelFormat::Mono;
        p.pan = -1.0;
    });
    near(mix.level(), (0.5, 0.0));
}

#[test]
fn polarity_on_a_mono_track_inverts_the_one_channel() {
    let mut mix = Mix::new();
    mix.track(None, Some(mix.left), |p| {
        p.format = ChannelFormat::Mono;
        p.phase = true;
    });
    near(mix.level(), (-0.5, -0.5));
}

/// An engine on the simulated device, stepped, playing `mix` with the factory counting
/// what it makes.
fn engine(mix: &Mix, made: Rc<Cell<u32>>) -> Engine {
    let mut engine = Engine::simulated(Drive::Stepped);
    engine.set_fx_factory(factory(made));
    engine.set_project(&mix.project, &mix.media);
    engine.open().unwrap();
    engine.play();
    engine
}

/// The left of the last frame heard over `secs`.
fn last_left(engine: &mut Engine, secs: f64) -> f32 {
    let heard = engine.advance_heard(secs);
    heard[heard.len() - 2]
}

#[test]
fn switching_to_mono_lays_out_again_the_same_instance_of_an_fx_that_offers_mono() {
    let mut mix = Mix::new();
    let track = mix.track(None, Some(mix.left), |p| p.fx = vec![fx("test.either", &[])]);
    let made = Rc::new(Cell::new(0));
    let mut engine = engine(&mix, made.clone());
    assert_eq!(last_left(&mut engine, 0.05), 3.0, "stereo layout");
    mix.set(track, |p| p.format = ChannelFormat::Mono);
    engine.set_project(&mix.project, &mix.media);
    // Held out of the plan until the audio thread lets go of it, then laid out for one
    // channel at the next tick: never made again.
    for _ in 0..3 {
        engine.tick();
        engine.advance(0.01);
    }
    assert_eq!(last_left(&mut engine, 0.05), 2.0 * 0.5, "mono layout, on the halved sum");
    mix.set(track, |p| p.format = ChannelFormat::Stereo);
    engine.set_project(&mix.project, &mix.media);
    for _ in 0..3 {
        engine.tick();
        engine.advance(0.01);
    }
    assert_eq!(last_left(&mut engine, 0.05), 3.0);
    assert_eq!(made.get(), 1, "the one instance throughout");
}

#[test]
fn switching_format_keeps_a_built_in_running_without_a_gap() {
    let mut mix = Mix::new();
    let meter = fx("loudness", &[]);
    let id = meter.id;
    let track = mix.track(None, Some(mix.noise), |p| p.fx = vec![fx("utility", &[("gain", -6.0)]), meter]);
    let made = Rc::new(Cell::new(0));
    let mut engine = engine(&mix, made.clone());
    engine.advance(0.1);
    let readout = engine.fx_readout(id).unwrap();
    mix.set(track, |p| p.format = ChannelFormat::Mono);
    engine.set_project(&mix.project, &mix.media);
    // A built-in is a stereo pair on any track: nothing to lay out, nothing held.
    let heard = engine.advance_heard(0.05);
    assert!(heard.iter().all(|x| x.abs() <= db(-6.0)), "the utility ran in every frame");
    assert!(heard.iter().any(|x| x.abs() > 0.4));
    assert!(Arc::ptr_eq(&readout, &engine.fx_readout(id).unwrap()));
    assert_eq!(made.get(), 2, "made once each");
    // Undo puts it back as it was, with the same instances.
    mix.set(track, |p| p.format = ChannelFormat::Stereo);
    engine.set_project(&mix.project, &mix.media);
    engine.tick();
    engine.advance(0.05);
    assert_eq!(made.get(), 2);
}

/// FNV-1a over the bits of every sample: the same only for the same render.
fn fingerprint(out: &(Vec<f32>, Vec<f32>)) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for x in out.0.iter().chain(&out.1) {
        for byte in x.to_bits().to_le_bytes() {
            hash = (hash ^ byte as u64).wrapping_mul(0x100_0000_01b3);
        }
    }
    hash
}

/// What `a_project_with_no_format_set_renders_bit_for_bit_as_before` rendered on the
/// commit before channel formats (bcd8d98), worked out there by this same test. Per platform:
/// `sin`, `exp` and the rest come from the system's libm, which differs in the last bits.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const BEFORE: u64 = 14_313_763_345_347_006_199;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const BEFORE: u64 = 15_375_494_002_872_959_609;
#[cfg(not(any(all(target_os = "macos", target_arch = "aarch64"), all(target_os = "linux", target_arch = "x86_64"))))]
const BEFORE: u64 = 0;

#[test]
#[cfg_attr(
    not(any(all(target_os = "macos", target_arch = "aarch64"), all(target_os = "linux", target_arch = "x86_64"))),
    ignore = "no render of bcd8d98 recorded for this platform"
)]
fn a_project_with_no_format_set_renders_bit_for_bit_as_before() {
    let mut mix = Mix::new();
    let folder = mix.track(None, None, |p| {
        p.fx = vec![fx("eq", &[("gain_2", 4.0)])];
        p.gain_db = -1.5;
    });
    mix.track(Some(folder), Some(mix.noise), |p| {
        p.pan = 0.3;
        p.fx = vec![fx("compressor", &[("threshold", -18.0)])];
    });
    let pair = mix.track(Some(folder), Some(mix.pair), |p| {
        p.pan = -0.6;
        p.gain_db = -4.0;
    });
    let back = mix.track(None, None, |p| p.fx = vec![fx("reverb", &[])]);
    mix.set(pair, |p| p.sends.push(Send { pre: true, ..Send::new(back, -9.0) }));
    mix.track(None, Some(mix.left), |p| {
        p.pan = 0.8;
        p.phase = true;
    });
    let mut props = mix.project.props.clone();
    props.master.fx = vec![fx("limiter", &[("ceiling", -1.0)])];
    Op::SetProject { props }.apply(&mut mix.project).unwrap();
    let out = mix.render();
    assert!(out.0.iter().any(|x| x.abs() > 0.1));
    assert_eq!(fingerprint(&out), BEFORE);
}

/// A stem of `track` over the song with `channels`, written as 32-bit float and read back:
/// the channels of the file.
fn stem(mix: &Mix, track: TrackId, channels: Channels) -> Vec<Vec<f32>> {
    let dir = tempfile::tempdir().unwrap();
    let settings = Settings { depth: Depth::Float32, tail: Some(0.0), channels, ..Settings::default() };
    let scope = Scope { project: &mix.project, selection: None, name: "Song", date: "2026-11-13", rate: RATE };
    let files = file_names(&scope, &settings, &[(From::Track(track), Range::Song)], dir.path());
    let job = Job {
        project: mix.project.clone(),
        media: mix.media.clone(),
        settings: settings.clone(),
        rate: RATE,
        files: files.into_iter().map(|f| f.unwrap()).collect(),
    };
    let plan = Arc::new(job.compile(&mut Rack::new(factory(Rc::default()))));
    let mut results = Vec::new();
    run(&job, &plan, &Progress::default(), &[], |_, r| results.push(r));
    assert_eq!(results[0].outcome, Outcome::Wrote);
    let mut reader = hound::WavReader::open(&results[0].path).unwrap();
    let count = reader.spec().channels as usize;
    let samples: Vec<f32> = reader.samples::<f32>().map(|s| s.unwrap()).collect();
    (0..count).map(|c| samples.iter().skip(c).step_by(count).copied().collect()).collect()
}

#[test]
fn a_mono_tracks_stem_is_taken_after_its_pan_and_a_mono_file_of_it_centred_is_its_one_channel() {
    let mut mix = Mix::new();
    let track = mix.track(None, Some(mix.pair), |p| {
        p.format = ChannelFormat::Mono;
        p.pan = -0.5;
    });
    let [pair_l, pair_r] = [noise(7), noise(0x9e37_79b9)];
    let middle = 1000..RATE as usize - 1000;
    // As heard in the mix: placed by its pan, so the stems still add up to the master.
    let files = stem(&mix, track, Channels::Stereo);
    assert_eq!(files.len(), 2);
    for i in middle.clone() {
        let m = 0.5 * (pair_l[i] + pair_r[i]);
        assert_eq!(files[0][i], m);
        assert_eq!(files[1][i], 0.5 * m);
    }
    // Centred and rendered mono, the file is the track's one channel exactly.
    mix.set(track, |p| p.pan = 0.0);
    let files = stem(&mix, track, Channels::Mono);
    assert_eq!(files.len(), 1);
    assert!(middle.clone().all(|i| files[0][i] == 0.5 * (pair_l[i] + pair_r[i])));
}
