//! Rendering to files: the master and stems, ranges and tails, rates, bit depths and dither,
//! the formats read back, names, presets, cancel, and that a render repeats byte for byte
//! and leaves playback alone. No audio device is opened.

use moody_engine::render::{
    Channels, Depth, FileResult, Format, Instances, Job, MidiFiles, Normalize, Outcome, Place, Preset, Progress, Range,
    RangeSpec, Running, Scope, Settings, Source as From, SourceSpec, Watch, file_names, presets_in, run, run_on,
};
use moody_engine::{
    Audio, Drive, Engine, Fx, FxFactory, KernelCache, Media, Quality, Rack, Threads, builtin, compile_in, render,
};
use moody_model::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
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

/// Holds the signal to ±0.9: not linear, so it shows whether it ran on a sum.
struct Clip;

impl Fx for Clip {
    fn prepare(&mut self, _: f64, _: usize) {}
    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        l.iter_mut().chain(r.iter_mut()).for_each(|x| *x = x.clamp(-0.9, 0.9));
    }
    fn reset(&mut self) {}
    fn set_param(&mut self, _: u32, _: f64) {}
}

/// An echo 50 ms later at half the level, which says it rings on for 80 ms: no latency, a
/// tail.
struct Echo {
    line: Vec<[f32; 2]>,
    at: usize,
}

const ECHO: usize = RATE as usize / 20;

impl Fx for Echo {
    fn prepare(&mut self, _: f64, _: usize) {}
    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            let [a, b] = std::mem::replace(&mut self.line[self.at], [*x, *y]);
            (*x, *y) = (*x + 0.5 * a, *y + 0.5 * b);
            self.at = (self.at + 1) % self.line.len();
        }
    }
    fn tail(&self) -> f64 {
        0.08
    }
    fn reset(&mut self) {
        self.line.fill([0.0; 2]);
    }
    fn set_param(&mut self, _: u32, _: f64) {}
}

/// Silent for its first `cold` blocks, whatever it hears, as a hosted instrument just made
/// drops (EZdrummer 3); then passes what it hears. A reset does not make it cold again.
struct Cold {
    cold: usize,
}

impl Fx for Cold {
    fn prepare(&mut self, _: f64, _: usize) {}
    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        if self.cold > 0 {
            self.cold -= 1;
            l.fill(0.0);
            r.fill(0.0);
        }
    }
    fn reset(&mut self) {}
    fn set_param(&mut self, _: u32, _: f64) {}
}

/// Counts the blocks it is given in `COUNTED`, and passes them on.
struct Count;

static COUNTED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

impl Fx for Count {
    fn prepare(&mut self, _: f64, _: usize) {}
    fn process(&mut self, _: &mut [f32], _: &mut [f32]) {
        COUNTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    fn reset(&mut self) {}
    fn set_param(&mut self, _: u32, _: f64) {}
}

fn factory() -> FxFactory {
    Rc::new(|slot: &FxSlot| {
        let FxKind::Builtin { name, params } = &slot.kind else { return None };
        let fx: Box<dyn Fx> = match name.as_str() {
            "test.cold" => Box::new(Cold { cold: params["blocks"] as usize }),
            "test.late" => Box::new(Late { line: vec![[0.0; 2]; params["frames"] as usize], at: 0 }),
            "test.clip" => Box::new(Clip),
            "test.echo" => Box::new(Echo { line: vec![[0.0; 2]; ECHO], at: 0 }),
            "test.count" => Box::new(Count),
            _ => return builtin(name).map(|b| b.make()),
        };
        Some(fx)
    })
}

fn fx(name: &str, params: &[(&str, f64)]) -> FxSlot {
    let params: BTreeMap<String, f64> = params.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    FxSlot::new(FxKind::Builtin { name: name.into(), params })
}

/// Seconds of something that never repeats.
pub(crate) fn noise(secs: f64, seed: u32) -> Vec<f32> {
    let mut x = 0x2545_f491_u32 ^ seed;
    (0..(secs * RATE as f64) as usize)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            ((x as f32 / u32::MAX as f32) * 2.0 - 1.0) * 0.5
        })
        .collect()
}

fn sine(secs: f64, rate: u32, hz: f64, amp: f64) -> Vec<f32> {
    (0..(secs * rate as f64) as usize)
        .map(|i| (amp * (std::f64::consts::TAU * hz * i as f64 / rate as f64).sin()) as f32)
        .collect()
}

pub(crate) struct Song {
    project: Project,
    media: Media,
}

impl Song {
    pub(crate) fn new() -> Self {
        Song { project: Project::new(), media: Media::new() }
    }

    pub(crate) fn source(&mut self, rate: u32, channels: Vec<Vec<f32>>) -> SourceId {
        let id = SourceId::new();
        let (frames, count) = (channels[0].len() as u64, channels.len() as u16);
        let source = Source { id, path: String::new(), hash: String::new(), rate, channels: count, frames };
        Op::AddSource(source).apply(&mut self.project).unwrap();
        self.media.insert(id, Audio::new(rate, channels));
        id
    }

    /// A track under `parent` or at the top, playing `source` from 0 for `len` seconds.
    pub(crate) fn track(
        &mut self,
        name: &str,
        parent: Option<TrackId>,
        source: Option<(SourceId, f64)>,
        change: impl FnOnce(&mut TrackProps),
    ) -> TrackId {
        let mut track = Track::new(name);
        change(&mut track.props);
        let (id, lane) = (track.id, track.lanes[0].id);
        let project = &self.project;
        let (parent, index) = match parent {
            Some(p) => (Parent::Track(p), self.project.track(p).unwrap().children.len()),
            None => (Parent::Root, project.tracks.len()),
        };
        Op::InsertTrack { slot: TrackSlot { parent, index }, track }.apply(&mut self.project).unwrap();
        if let Some((source, len)) = source {
            Op::InsertItem { lane, item: Item::new(source, 0.0, len, 0.0) }.apply(&mut self.project).unwrap();
        }
        id
    }

    fn set(&mut self, id: TrackId, change: impl FnOnce(&mut TrackProps)) {
        let mut props = self.project.track(id).unwrap().props.clone();
        change(&mut props);
        Op::SetTrack { id, props }.apply(&mut self.project).unwrap();
    }

    fn send(&mut self, from: TrackId, to: TrackId, db: f64, pre: bool) {
        let send = Send { pre, ..Send::new(to, db) };
        self.set(from, |p| p.sends.push(send));
    }

    fn master(&mut self, change: impl FnOnce(&mut Master)) {
        change(&mut self.project.props.master);
    }

    fn section(&mut self, name: &str, start: f64, len: f64) -> SectionId {
        let section = Section::new(name, start, len);
        let id = section.id;
        self.project.props.sections.push(section);
        id
    }

    fn scope<'a>(&'a self, selection: Option<(f64, f64)>) -> Scope<'a> {
        Scope { project: &self.project, selection, name: "Night Bus", date: "2026-11-13", rate: RATE }
    }

    /// A job of `cells` with `settings`, into `folder`.
    pub(crate) fn job(&self, settings: &Settings, cells: &[(From, Range)], folder: &Path, selection: Option<(f64, f64)>) -> Job {
        let scope = self.scope(selection);
        let files = file_names(&scope, settings, cells, folder).into_iter().map(|f| f.unwrap()).collect();
        Job {
            project: self.project.clone(),
            media: self.media.clone(),
            settings: settings.clone(),
            rate: scope.rate_of(settings),
            files,
        }
    }

    /// Renders the job here, with the test fx, and says how each file ended.
    pub(crate) fn render(&self, job: &Job) -> Vec<FileResult> {
        let plan = Arc::new(job.compile(&mut Rack::new(factory())));
        let mut out = Vec::new();
        run(job, &plan, &Progress::default(), &[], |_, r| out.push(r));
        out
    }

    /// As `render`, its tracks mixed on `threads` threads.
    pub(crate) fn render_on(&self, job: &Job, threads: usize) -> Vec<FileResult> {
        let plan = Arc::new(job.compile(&mut Rack::new(factory())));
        let mut out = Vec::new();
        let threads = Threads { count: threads, ..Threads::ONE };
        run_on(job, &plan, threads, &Progress::default(), &[], |_, r| out.push(r));
        out
    }

    /// Renders one file and reads it back: left and right (the same for mono).
    fn file(&self, settings: &Settings, cell: (From, Range), selection: Option<(f64, f64)>) -> (Vec<f32>, Vec<f32>) {
        let dir = tempfile::tempdir().unwrap();
        let job = self.job(settings, &[cell], dir.path(), selection);
        let results = self.render(&job);
        assert_eq!(results[0].outcome, Outcome::Wrote, "{:?}", results[0]);
        let (l, r, rate) = read(&results[0].path);
        assert_eq!(rate, job.rate);
        (l, r)
    }
}

/// A file as written: left, right (the left again for mono), rate.
/// An MP3 decoded as a gapless player decodes it: the Info frame, the encoder's delay and
/// the decoder's (529) left out at the start, the padding at the end, as its LAME tag says.
fn read_mp3(path: &Path) -> (Vec<f32>, usize, u32) {
    let bytes = std::fs::read(path).unwrap();
    let mut decoder = rusty_mp3::Mp3Decoder::new();
    decoder.push(&bytes);
    decoder.flush();
    let (mut samples, mut channels, mut rate, mut frames) = (Vec::new(), 1, 0, 0);
    while let Ok(frame) = decoder.next_frame() {
        (channels, rate) = (frame.channels as usize, frame.sample_rate);
        samples.extend_from_slice(&frame.samples);
        frames += 1;
    }
    let info = bytes.windows(4).position(|w| w == b"Info").expect("an Info tag in the first frame");
    let count = u32::from_be_bytes(bytes[info + 8..info + 12].try_into().unwrap());
    assert_eq!(count as usize, frames - 1, "the tag counts the frames after it");
    // The LAME extension follows the counts, the table of contents and the quality.
    let lame = info + 120;
    assert_eq!(&bytes[lame..lame + 4], b"LAME");
    let (b0, b1, b2) = (bytes[lame + 21] as usize, bytes[lame + 22] as usize, bytes[lame + 23] as usize);
    let (delay, padding) = ((b0 << 4) | (b1 >> 4), ((b1 & 15) << 8) | b2);
    let start = (1152 + delay + 529) * channels;
    let end = samples.len() - (padding - 529) * channels;
    (samples[start..end].to_vec(), channels, rate)
}

pub(crate) fn read(path: &Path) -> (Vec<f32>, Vec<f32>, u32) {
    let (samples, channels, rate) = match path.extension().and_then(|e| e.to_str()) {
        Some("mp3") => read_mp3(path),
        Some("flac") => {
            let mut reader = claxon::FlacReader::open(path).unwrap();
            let info = reader.streaminfo();
            let scale = 1.0 / (1u64 << (info.bits_per_sample - 1)) as f32;
            let samples: Vec<f32> = reader.samples().map(|s| s.unwrap() as f32 * scale).collect();
            assert_eq!(info.samples, Some(samples.len() as u64 / info.channels as u64), "the header says how long it is");
            (samples, info.channels as usize, info.sample_rate)
        }
        _ => {
            let mut reader = hound::WavReader::open(path).unwrap();
            let spec = reader.spec();
            let samples = match spec.sample_format {
                hound::SampleFormat::Float => reader.samples::<f32>().map(|s| s.unwrap()).collect(),
                hound::SampleFormat::Int => {
                    let scale = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f32;
                    reader.samples::<i32>().map(|s| s.unwrap() as f32 * scale).collect()
                }
            };
            (samples, spec.channels as usize, spec.sample_rate)
        }
    };
    let l: Vec<f32> = samples.iter().step_by(channels).copied().collect();
    let r: Vec<f32> = samples.iter().skip(channels - 1).step_by(channels).copied().collect();
    (l, r, rate)
}

fn float(tail: f64) -> Settings {
    Settings { depth: Depth::Float32, tail: Some(tail), ..Settings::default() }
}

/// Folders, sends before and after faders, a return inside a folder, plug-in style latency,
/// a clip on a folder (not linear), pan, the utility, and fx on the master.
fn mixed() -> (Song, Vec<TrackId>) {
    let mut song = Song::new();
    let (a, b, c) = (
        song.source(RATE, vec![noise(1.0, 1)]),
        song.source(RATE, vec![noise(1.0, 2)]),
        song.source(RATE, vec![noise(1.0, 3), noise(1.0, 4)]),
    );
    let drums = song.track("Drums", None, None, |p| p.fx = vec![fx("test.clip", &[]), fx("utility", &[("gain", -3.0)])]);
    let kick = song.track("Kick", Some(drums), Some((a, 1.0)), |p| p.gain_db = 3.0);
    let room = song.track("Room", Some(drums), None, |p| p.fx = vec![fx("test.late", &[("frames", 300.0)])]);
    song.send(kick, room, -6.0, true);
    let bass = song.track("Bass", None, Some((b, 1.0)), |p| {
        p.pan = -0.4;
        p.fx = vec![fx("test.late", &[("frames", 100.0)])];
    });
    let keys = song.track("Keys", None, Some((c, 1.0)), |p| p.phase = true);
    let verb = song.track("Verb", None, None, |p| p.fx = vec![fx("utility", &[("width", 50.0)])]);
    song.send(bass, verb, -3.0, false);
    song.send(keys, verb, -9.0, true);
    song.master(|m| {
        m.gain_db = -2.0;
        m.fx = vec![fx("test.clip", &[]), fx("test.late", &[("frames", 64.0)])];
    });
    (song, vec![drums, bass, keys, verb])
}

#[test]
fn a_render_of_the_master_is_the_offline_render_of_the_same_range() {
    let (song, _) = mixed();
    let (l, r) = song.file(&float(0.0), (From::Master, Range::Selection), Some((0.2, 0.9)));
    let plan = compile_in(
        &song.project,
        &song.media,
        RATE as f64,
        Quality::Offline,
        &mut KernelCache::default(),
        &mut Rack::new(factory()),
    );
    let want = render(Arc::new(plan), 0.2, 0.9);
    assert_eq!(l.len(), want.len() / 2);
    let same = l
        .iter()
        .zip(r.iter())
        .zip(want.chunks(2))
        .all(|((a, b), w)| a.to_bits() == w[0].to_bits() && b.to_bits() == w[1].to_bits());
    assert!(same, "sample for sample");
}

#[test]
fn stems_of_the_top_level_tracks_before_the_master_add_up_to_the_master_bus() {
    let (song, top) = mixed();
    let mut sum = (vec![0.0f32; RATE as usize], vec![0.0f32; RATE as usize]);
    for track in &top {
        let (l, r) = song.file(&float(0.0), (From::Track(*track), Range::Song), None);
        assert_eq!(l.len(), RATE as usize);
        for i in 0..l.len() {
            sum.0[i] += l[i];
            sum.1[i] += r[i];
        }
    }
    // The master bus: the master as it would be without its fx and fader.
    let mut bus = Song { project: song.project.clone(), media: song.media.clone() };
    bus.master(|m| *m = Master::default());
    let (l, r) = bus.file(&float(0.0), (From::Master, Range::Song), None);
    let worst = l.iter().chain(&r).zip(sum.0.iter().chain(&sum.1)).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(worst < 1e-5, "off by {worst}");
    assert!(l.iter().any(|x| x.abs() > 0.1), "there is something to add up");

    // Through the master: its clip, latency and fader on that stem alone.
    let through = Settings { through_master: true, ..float(0.0) };
    let (stem, _) = song.file(&float(0.0), (From::Track(top[1]), Range::Song), None);
    let (mastered, _) = song.file(&through, (From::Track(top[1]), Range::Song), None);
    let gain = 10f32.powf(-2.0 / 20.0);
    assert!(stem.iter().zip(&mastered).all(|(s, m)| (s.clamp(-0.9, 0.9) * gain - m).abs() < 1e-6), "aligned, clipped and faded");
}

#[test]
fn a_stem_of_a_track_in_a_folder_is_its_own_output_and_holds_what_it_sends_inside_the_stem() {
    let mut song = Song::new();
    let dc = song.source(RATE, vec![vec![1.0; RATE as usize]]);
    let folder = song.track("Folder", None, None, |p| p.gain_db = -6.0);
    let inner = song.track("Inner", Some(folder), Some((dc, 1.0)), |p| p.gain_db = -6.0);
    let ret = song.track("Return", Some(folder), None, |_| {});
    let outer = song.track("Outer", None, None, |_| {});
    song.send(inner, ret, 0.0, false);
    song.send(inner, outer, 0.0, false);
    let mid = RATE as usize / 2;
    let half = 10f32.powf(-6.0 / 20.0);
    // The track alone: its fader, not the folder's; neither of its sends.
    let (l, _) = song.file(&float(0.0), (From::Track(inner), Range::Song), None);
    assert!((l[mid] - half).abs() < 1e-6, "{}", l[mid]);
    // The folder: the track and the return inside it, through the folder's fader; not the
    // send that leaves the folder.
    let (l, _) = song.file(&float(0.0), (From::Track(folder), Range::Song), None);
    assert!((l[mid] - 2.0 * half * half).abs() < 1e-6, "{}", l[mid]);
    // The return outside it holds what is sent to it.
    let (l, _) = song.file(&float(0.0), (From::Track(outer), Range::Song), None);
    assert!((l[mid] - half).abs() < 1e-6, "{}", l[mid]);
}

#[test]
fn a_section_and_the_selection_are_cut_exactly_and_the_tail_rings_on_with_items_silent() {
    let mut song = Song::new();
    let dc = song.source(RATE, vec![vec![0.5; 2 * RATE as usize]]);
    let track =
        song.track("Echoed", None, Some((dc, 2.0)), |p| p.fx = vec![fx("test.late", &[("frames", 256.0)]), fx("test.echo", &[])]);
    let verse = song.section("Verse", 0.25, 0.5);
    let cut = RATE as usize / 2;
    let tail = (0.1 * RATE as f64) as usize;
    for (range, selection) in [(Range::Section(verse), None), (Range::Selection, Some((0.25, 0.75)))] {
        let (l, _) = song.file(&float(0.1), (From::Track(track), range), selection);
        assert_eq!(l.len(), cut + tail, "the range and the tail, to the frame");
        // The graph starts afresh at the range: the echo comes in 50 ms into it.
        assert!((l[0] - 0.5).abs() < 1e-6, "{}", l[0]);
        assert!((l[ECHO - 1] - 0.5).abs() < 1e-6);
        assert!((l[ECHO] - 0.75).abs() < 1e-6, "{}", l[ECHO]);
        assert!((l[cut - 1] - 0.75).abs() < 1e-6);
        // After the end only the echo is heard, for its 50 ms, then nothing.
        assert!((l[cut] - 0.25).abs() < 1e-6, "{}", l[cut]);
        assert!((l[cut + ECHO - 1] - 0.25).abs() < 1e-6);
        assert!(l[cut + ECHO..].iter().all(|x| *x == 0.0));
    }
    // Without a tail given, the longest fx tail is taken: 80 ms.
    let (l, _) = song.file(&Settings { tail: None, ..float(0.0) }, (From::Master, Range::Section(verse)), None);
    assert_eq!(l.len(), cut + (0.08 * RATE as f64).round() as usize);
}

/// Hz of the sine in `x` at `rate`, from its rising zero crossings, and its RMS.
fn pitch_and_level(x: &[f32], rate: u32) -> (f64, f64) {
    let crossings: Vec<f64> = (1..x.len())
        .filter(|&i| x[i - 1] < 0.0 && x[i] >= 0.0)
        .map(|i| i as f64 - 1.0 + x[i - 1] as f64 / (x[i - 1] - x[i]) as f64)
        .collect();
    let periods = (crossings[crossings.len() - 1] - crossings[0]) / (crossings.len() - 1) as f64;
    let rms = (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt();
    (rate as f64 / periods, rms)
}

#[test]
fn a_sine_stays_the_same_sine_at_another_rate() {
    let mut song = Song::new();
    let tone = song.source(RATE, vec![sine(1.0, RATE, 997.0, 0.5)]);
    song.track("Tone", None, Some((tone, 1.0)), |_| {});
    for rate in [44_100, 48_000, 88_200, 96_000] {
        let settings = Settings { rate: Some(rate), ..float(0.0) };
        let (l, _) = song.file(&settings, (From::Master, Range::Song), None);
        assert_eq!(l.len(), rate as usize, "a second at {rate}");
        // The middle, clear of the item's edges.
        let (hz, rms) = pitch_and_level(&l[rate as usize / 10..rate as usize * 9 / 10], rate);
        assert!((hz - 997.0).abs() < 0.01, "{hz} Hz at {rate}");
        let db = 20.0 * (rms / (0.5 / 2f64.sqrt())).log10();
        assert!(db.abs() < 0.01, "{db} dB at {rate}");
    }
}

/// The level of `hz` in `x`, as a sine's amplitude.
fn goertzel(x: &[f32], rate: u32, hz: f64) -> f64 {
    let w = std::f64::consts::TAU * hz / rate as f64;
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    for v in x {
        let s = *v as f64 + 2.0 * w.cos() * s1 - s2;
        (s2, s1) = (s1, s);
    }
    (s1 * s1 + s2 * s2 - 2.0 * w.cos() * s1 * s2).sqrt() * 2.0 / x.len() as f64
}

#[test]
fn sixteen_bit_dither_turns_truncation_distortion_into_steady_noise_and_repeats() {
    let mut song = Song::new();
    let lsb = 1.0 / 32768.0;
    // A sine of a step and a half: cut to 16 bits plainly it is a staircase, rich in odd
    // harmonics.
    let hz = 750.0;
    let quiet = sine(1.0, RATE, hz, 1.5 * lsb);
    let tone = song.source(RATE, vec![quiet.clone()]);
    song.track("Quiet", None, Some((tone, 1.0)), |_| {});
    let sixteen = Settings { depth: Depth::Int16, tail: Some(0.0), ..Settings::default() };
    assert!(sixteen.dithers(), "on by default for 16-bit");
    let plain = Settings { dither: Some(false), ..sixteen.clone() };
    let middle = |x: &[f32]| x[4800..43200].to_vec();
    let (dithered, _) = song.file(&sixteen, (From::Master, Range::Song), None);
    let (truncated, _) = song.file(&plain, (From::Master, Range::Song), None);
    let (d, t, q) = (middle(&dithered), middle(&truncated), middle(&quiet));
    // The tone itself comes through either way.
    assert!((goertzel(&d, RATE, hz) / (1.5 * lsb) - 1.0).abs() < 0.1);
    // Its third harmonic is strong when cut plainly, and lost in the noise when dithered.
    let third = |x: &[f32]| goertzel(x, RATE, 3.0 * hz) / lsb;
    assert!(third(&t) > 0.1, "{}", third(&t));
    assert!(third(&d) < 0.03, "{}", third(&d));
    // What is left is noise of about half a step (TPDF: 1/6 + 1/12 of a step squared).
    let error: Vec<f64> = d.iter().zip(&q).map(|(a, b)| (*a - *b) as f64 / lsb).collect();
    let rms = (error.iter().map(|e| e * e).sum::<f64>() / error.len() as f64).sqrt();
    assert!((rms - 0.5).abs() < 0.05, "{rms} steps");
    // The same each time.
    let (again, _) = song.file(&sixteen, (From::Master, Range::Song), None);
    assert_eq!(dithered, again);
}

#[test]
fn every_format_reads_back_with_its_rate_channels_and_length() {
    let mut song = Song::new();
    let (l, r) = (sine(0.5, RATE, 440.0, 0.5), sine(0.5, RATE, 660.0, 0.25));
    let tone = song.source(RATE, vec![l.clone(), r.clone()]);
    song.track("Tone", None, Some((tone, 0.5)), |_| {});
    let middle = 2400..21600;
    for format in Format::ALL {
        for &depth in format.depths() {
            for channels in [Channels::Stereo, Channels::Mono] {
                for rate in [44_100, 48_000] {
                    let settings = Settings {
                        format,
                        depth,
                        channels,
                        rate: Some(rate),
                        dither: Some(false),
                        tail: Some(0.25),
                        ..Settings::default()
                    };
                    let dir = tempfile::tempdir().unwrap();
                    let job = song.job(&settings, &[(From::Master, Range::Song)], dir.path(), None);
                    let results = song.render(&job);
                    let path = &results[0].path;
                    assert_eq!(path.extension().unwrap(), format.name());
                    let (got_l, got_r, got_rate) = read(path);
                    let what = format!("{format:?} {depth:?} {channels:?} {rate}");
                    assert_eq!(got_rate, rate, "{what}");
                    assert_eq!(got_l.len(), (0.75 * rate as f64) as usize, "{what}");
                    if rate == RATE {
                        let step = 2.0 / (1u64 << depth.bits().min(24)) as f32;
                        let (want_l, want_r): (Vec<f32>, Vec<f32>) = match channels {
                            Channels::Stereo => (l.clone(), r.clone()),
                            Channels::Mono => (l.iter().zip(&r).map(|(a, b)| 0.5 * (a + b)).collect(), vec![]),
                        };
                        for i in middle.clone() {
                            assert!((got_l[i] - want_l[i]).abs() <= step, "{what} at {i}");
                            if channels == Channels::Stereo {
                                assert!((got_r[i] - want_r[i]).abs() <= step, "{what} at {i}");
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn an_mp3_decodes_to_its_length_with_its_pitch_and_level_at_every_bitrate() {
    let mut song = Song::new();
    let (l, r) = (sine(1.0, RATE, 997.0, 0.5), sine(1.0, RATE, 1499.0, 0.25));
    let tone = song.source(RATE, vec![l, r]);
    song.track("Tone", None, Some((tone, 1.0)), |_| {});
    for bitrate in moody_engine::render::BITRATES {
        for rate in [44_100, 48_000] {
            for channels in [Channels::Stereo, Channels::Mono] {
                let settings = Settings {
                    format: Format::Mp3,
                    bitrate,
                    rate: Some(rate),
                    channels,
                    tail: Some(0.25),
                    ..Settings::default()
                };
                let what = format!("{bitrate} kbps {rate} {channels:?}");
                let dir = tempfile::tempdir().unwrap();
                let results = song.render(&song.job(&settings, &[(From::Master, Range::Song)], dir.path(), None));
                assert_eq!(results[0].outcome, Outcome::Wrote, "{what}");
                let (got_l, got_r, got_rate) = read(&results[0].path);
                assert_eq!(got_rate, rate, "{what}");
                assert_eq!(got_l.len(), (1.25 * rate as f64) as usize, "{what}: to the sample");
                let middle = rate as usize / 10..rate as usize * 9 / 10;
                let (hz, rms) = pitch_and_level(&got_l[middle.clone()], rate);
                let want = match channels {
                    Channels::Stereo => 0.5,
                    // Halved and added: the 997 Hz sine at half its level, with the other.
                    Channels::Mono => 0.25,
                };
                let level = goertzel(&got_l[middle.clone()], rate, 997.0);
                assert!((20.0 * (level / want).log10()).abs() < 0.5, "{what}: 997 Hz at {level}");
                if channels == Channels::Stereo {
                    assert!((hz - 997.0).abs() < 0.05, "{what}: {hz} Hz");
                    assert!((20.0 * (rms / (0.5 / 2f64.sqrt())).log10()).abs() < 0.5, "{what}: rms {rms}");
                    let right = goertzel(&got_r[middle], rate, 1499.0);
                    assert!((20.0 * (right / 0.25).log10()).abs() < 0.5, "{what}: 1499 Hz at {right}");
                }
                // The reading is of the file as it decodes: as the mix's, within what encoding moves.
                let reading = results[0].reading.unwrap();
                let wav = Settings { format: Format::Wav, depth: Depth::Float32, ..settings.clone() };
                let mix = song.render(&song.job(&wav, &[(From::Master, Range::Song)], dir.path(), None))[0].reading.unwrap();
                assert!((reading.true_peak - mix.true_peak).abs() < 0.5, "{what}: {reading:?} against {mix:?}");
                assert!((reading.integrated - mix.integrated).abs() < 0.05, "{what}: {reading:?} against {mix:?}");
            }
        }
    }
}

#[test]
fn an_mp3_holds_no_rate_above_48k_and_names_its_bitrate() {
    let mut song = Song::new();
    let tone = song.source(RATE, vec![sine(0.5, RATE, 440.0, 0.5)]);
    song.track("Tone", None, Some((tone, 0.5)), |_| {});
    for (asked, written) in [(Some(96_000), 48_000), (Some(88_200), 44_100), (Some(44_100), 44_100), (None, 48_000)] {
        let settings = Settings {
            format: Format::Mp3,
            rate: asked,
            tail: Some(0.0),
            pattern: "{rate} {bits} {format}".into(),
            ..Settings::default()
        };
        let dir = tempfile::tempdir().unwrap();
        let job = song.job(&settings, &[(From::Master, Range::Song)], dir.path(), None);
        assert_eq!(job.rate, written, "{asked:?}");
        let name = format!("{}k 320k mp3.mp3", written as f64 / 1000.0);
        assert_eq!(job.files[0].name, name);
        let results = song.render(&job);
        assert_eq!(read(&results[0].path).2, written);
    }
    // Dither and depth mean nothing to it.
    let settings = Settings { format: Format::Mp3, depth: Depth::Int16, dither: Some(true), ..Settings::default() };
    assert!(!settings.dithers());
    assert!(Format::Mp3.holds(Depth::Float32) && !Format::Flac.holds(Depth::Float32));
}

#[test]
fn names_come_from_the_pattern_and_a_taken_name_gets_a_number() {
    let mut song = Song::new();
    let dc = song.source(RATE, vec![vec![0.5; RATE as usize]]);
    let bass = song.track("Bass/DI", None, Some((dc, 1.0)), |_| {});
    let twin = song.track("bass/di", None, Some((dc, 1.0)), |_| {});
    let verse = song.section("Verse", 0.0, 0.5);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("Night Bus - Master - Song.wav"), b"mine").unwrap();
    let settings = Settings { pattern: "{project} - {source} - {range}".into(), ..float(0.0) };
    let cells = [
        (From::Master, Range::Song),
        (From::Track(bass), Range::Section(verse)),
        (From::Track(twin), Range::Section(verse)),
        (From::Master, Range::Selection),
    ];
    let planned = file_names(&song.scope(None), &settings, &cells, dir.path());
    let names: Vec<Result<String, String>> =
        planned.iter().map(|p| p.as_ref().map(|p| p.name.clone()).map_err(|e| e.1.clone())).collect();
    assert_eq!(
        names,
        vec![
            Ok("Night Bus - Master - Song 2.wav".into()),
            Ok("Night Bus - Bass-DI - Verse.wav".into()),
            Ok("Night Bus - bass-di - Verse 2.wav".into()),
            Err("there is no time selection".into()),
        ]
    );
    let tokens = Settings {
        pattern: "{n} {date} {rate} {bits} {format} {nope}".into(),
        format: Format::Flac,
        depth: Depth::Int16,
        rate: Some(44_100),
        ..Settings::default()
    };
    let planned = file_names(&song.scope(None), &tokens, &cells[..1], dir.path());
    assert_eq!(planned[0].as_ref().unwrap().name, "01 2026-11-13 44.1k 16 flac {nope}.flac");

    // What is written is what the names said, and the file that was there is untouched.
    let job = song.job(&settings, &cells[..3], dir.path(), None);
    let results = song.render(&job);
    for (result, file) in results.iter().zip(&job.files) {
        assert_eq!(result.outcome, Outcome::Wrote);
        assert_eq!(result.path, file.path);
    }
    assert_eq!(std::fs::read(dir.path().join("Night Bus - Master - Song.wav")).unwrap(), b"mine");
    // A file that turns up under the name while it renders pushes it on to the next.
    let again = song.job(&settings, &cells[..1], dir.path(), None);
    assert_eq!(again.files[0].name, "Night Bus - Master - Song 3.wav");
    std::fs::write(&again.files[0].path, b"in the way").unwrap();
    let results = song.render(&again);
    assert_eq!(results[0].path, dir.path().join("Night Bus - Master - Song 4.wav"));
    assert_eq!(results[0].name, "Night Bus - Master - Song 4.wav", "it says the name it has");
    assert_eq!(std::fs::read(&again.files[0].path).unwrap(), b"in the way");
}

#[test]
fn a_preset_survives_its_file_and_a_project_preset_shadows_a_global_one() {
    let preset = Preset {
        name: "Stems for Ann".into(),
        place: Place::Global,
        settings: Settings {
            format: Format::Flac,
            depth: Depth::Int16,
            rate: Some(44_100),
            dither: Some(false),
            tail: Some(2.5),
            through_master: true,
            channels: Channels::Mono,
            pattern: "{source} \"{range}\"".into(),
            folder: "/tmp/out".into(),
            midi: MidiFiles::Also,
            plugins: Instances::Own,
            bitrate: 192,
            stem_fx: false,
            normalize: Normalize::Peak(-0.3),
            normalize_each: true,
        },
        sources: vec![SourceSpec::AllStems, SourceSpec::track("Lead Vox")],
        ranges: vec![RangeSpec::Song, RangeSpec::Sections],
        cells: vec![(SourceSpec::Master, RangeSpec::section("Bridge")), (SourceSpec::Click, RangeSpec::Selection)],
    };
    let global = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let path = preset.save(global.path()).unwrap();
    assert_eq!(path, global.path().join("Stems for Ann.toml"));
    assert_eq!(Preset::load(&path, Place::Global).unwrap(), preset);
    // Defaults stay out of the file but the ones that matter.
    let minimal = Preset { name: "Plain".into(), place: Place::Project, ..Preset::builtins().remove(0) };
    minimal.save(project.path()).unwrap();
    std::fs::write(project.path().join("Stems for Ann.toml"), "sources = [\"master\"]\nranges = [\"song\"]\n").unwrap();
    std::fs::write(project.path().join("Broken.toml"), "sources = [\"everything\"]\nranges = [\"song\"]\n").unwrap();
    let (presets, problems) = presets_in(&[(global.path(), Place::Global), (project.path(), Place::Project)]);
    let names: Vec<(&str, Place)> = presets.iter().map(|p| (p.name.as_str(), p.place)).collect();
    assert_eq!(
        names,
        vec![
            ("Master", Place::Builtin),
            ("Stems", Place::Builtin),
            ("Click", Place::Builtin),
            ("Stems for Ann", Place::Project),
            ("Plain", Place::Project)
        ]
    );
    assert_eq!(presets[3].settings, Settings::default());
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains("not a source: \"everything\""), "{}", problems[0]);
    let mp3 =
        Preset::parse("x", Place::Global, "format = \"mp3\"\nbitrate = 192\nbits = 32\nsources=[\"master\"]\nranges=[\"song\"]");
    let mp3 = mp3.expect("an MP3 takes any bits, which it ignores");
    assert_eq!((mp3.settings.format, mp3.settings.bitrate), (Format::Mp3, 192));
    assert_eq!(Preset::load(&mp3.save(global.path()).unwrap(), Place::Global).unwrap().settings, mp3.settings);
    for bad in [
        "format = \"ogg\"\nsources=[\"master\"]\nranges=[\"song\"]",
        "format = \"mp3\"\nbitrate = 300\nsources=[\"master\"]\nranges=[\"song\"]",
        "bits = 32\nformat=\"flac\"\nsources=[\"master\"]\nranges=[\"song\"]",
        "colour = 1",
        "sources = [\"master\"]",
    ] {
        assert!(Preset::parse("x", Place::Global, bad).is_err(), "{bad}");
    }
}

#[test]
fn a_preset_names_its_files_by_what_they_are_in_any_project() {
    let mut song = Song::new();
    let dc = song.source(RATE, vec![vec![0.5; RATE as usize]]);
    let drums = song.track("Drums", None, None, |_| {});
    let kick = song.track("Kick", Some(drums), Some((dc, 1.0)), |_| {});
    let bass = song.track("Bass", None, Some((dc, 1.0)), |_| {});
    let click = song.track("Click", None, None, |_| {});
    let lane = song.project.track(click).unwrap().lanes[0].id;
    Op::InsertItem { lane, item: Item::click(ClickPattern::default(), 0.0, 1.0) }.apply(&mut song.project).unwrap();
    let (intro, verse) = (song.section("Intro", 0.0, 0.25), song.section("Verse", 0.25, 0.5));
    song.project.props.sections.push(Section::new("Marker", 0.6, 0.0));
    let mut stems = Preset::builtins().remove(1);
    let scope = song.scope(None);
    assert_eq!(
        stems.cells_in(&scope).unwrap(),
        vec![(From::Track(drums), Range::Song), (From::Track(bass), Range::Song), (From::Track(click), Range::Song)]
    );
    stems.sources = vec![SourceSpec::track("kick"), SourceSpec::Click];
    stems.ranges = vec![RangeSpec::Sections];
    stems.cells = vec![(SourceSpec::Master, RangeSpec::Song), (SourceSpec::track("Kick"), RangeSpec::section("verse"))];
    let want = vec![
        (From::Track(kick), Range::Section(intro)),
        (From::Track(kick), Range::Section(verse)),
        (From::Track(click), Range::Section(intro)),
        (From::Track(click), Range::Section(verse)),
        (From::Master, Range::Song),
    ];
    assert_eq!(stems.cells_in(&scope).unwrap(), want);
    stems.sources = vec![SourceSpec::track("Tuba")];
    assert_eq!(stems.cells_in(&scope).unwrap_err(), "there is no track \"Tuba\"");
}

#[test]
fn the_click_preset_renders_the_click_with_its_bars_even_when_the_click_is_muted() {
    let mut song = Song::new();
    let dc = song.source(RATE, vec![vec![0.5; RATE as usize * 4]]);
    let bass = song.track("Bass", None, Some((dc, 4.0)), |p| p.solo = true);
    let click = song.track("Click", None, None, |p| p.mute = true);
    let lane = song.project.track(click).unwrap().lanes[0].id;
    let mut pattern = ClickPattern::default();
    // The second bar (2 s to 4 s at 120 bpm) is silent.
    pattern.set_bar(1, Some(BarClick { bar: 1, subdivision: 1, levels: vec![0.0; 4], ..BarClick::default() }));
    Op::InsertItem { lane, item: Item::click(pattern, 0.0, 4.0) }.apply(&mut song.project).unwrap();
    let preset = Preset::builtins().into_iter().find(|p| p.name == "Click").unwrap();
    let cells = preset.cells_in(&song.scope(None)).unwrap();
    assert_eq!(cells, [(From::Track(click), Range::Song)]);
    assert_eq!((preset.settings.channels, preset.settings.tail), (Channels::Mono, Some(0.0)));

    let dir = tempfile::tempdir().unwrap();
    let job = song.job(&preset.settings, &cells, dir.path(), None);
    let results = song.render(&job);
    let (l, _, _) = read(&results[0].path);
    let peak = |from: f64, to: f64| {
        l[(from * RATE as f64) as usize..(to * RATE as f64) as usize].iter().fold(0f32, |m, x| m.max(x.abs()))
    };
    assert_eq!(l.len(), 4 * RATE as usize, "the song, with no tail");
    for beat in [0.0, 0.5, 1.0, 1.5] {
        assert!(peak(beat, beat + 0.01) > 0.1, "the click at {beat} s is heard though it is muted");
    }
    assert_eq!(peak(1.6, 4.0), 0.0, "nothing of the bass, and the silent bar is silent");

    // With the master in the job the mix is heard as it is: the click stays muted.
    let cells = [(From::Track(click), Range::Song), (From::Master, Range::Song)];
    let job = song.job(&preset.settings, &cells, dir.path(), None);
    let results = song.render(&job);
    let (l, _, _) = read(&results[0].path);
    assert_eq!(l.iter().fold(0f32, |m, x| m.max(x.abs())), 0.0);
    let _ = bass;
}

/// A long song, so that a render of it takes a while.
fn long_song(secs: f64) -> Song {
    let mut song = Song::new();
    let dc = song.source(RATE, vec![vec![0.25; RATE as usize]]);
    for i in 0..8 {
        let track = song.track("Loop", None, None, |p| p.fx = vec![fx("utility", &[("gain", -1.0)])]);
        let lane = song.project.track(track).unwrap().lanes[0].id;
        for k in 0..secs as usize {
            Op::InsertItem { lane, item: Item::new(dc, k as f64 + i as f64 * 0.01, 1.0, 0.0) }.apply(&mut song.project).unwrap();
        }
    }
    song
}

#[test]
fn a_cancelled_render_leaves_no_partial_file_and_says_which_files_it_did_not_write() {
    let song = long_song(600.0);
    let dir = tempfile::tempdir().unwrap();
    let settings = Settings { format: Format::Flac, ..float(0.0) };
    let job = song.job(&settings, &[(From::Master, Range::Song), (From::Master, Range::Song)], dir.path(), None);
    let plan = job.compile(&mut Rack::new(factory()));
    let mut running = Running::spawn(job, plan, Vec::new());
    // Somewhere in the first file: ten minutes of eight tracks take a while.
    while running.progress().fraction() == 0.0 {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    running.cancel();
    let results = running.wait();
    assert_eq!(results.len(), 2);
    for (_, result) in &results {
        match result.outcome {
            Outcome::Cancelled => assert!(!result.path.exists()),
            Outcome::Wrote => assert!(result.path.exists()),
            Outcome::Failed(ref why) => panic!("{why}"),
        }
    }
    assert_eq!(results[1].1.outcome, Outcome::Cancelled, "the second never started");
    let left: Vec<PathBuf> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().path()).collect();
    assert!(left.iter().all(|p| !p.to_string_lossy().ends_with(".part")), "{left:?}");

    // Cancelled before it starts, nothing is written.
    let job = song.job(&float(0.0), &[(From::Master, Range::Song)], dir.path(), None);
    let progress = Progress::default();
    progress.cancel();
    let plan = Arc::new(job.compile(&mut Rack::new(factory())));
    let mut outcomes = Vec::new();
    run(&job, &plan, &progress, &[], |_, r| outcomes.push(r.outcome));
    assert_eq!(outcomes, vec![Outcome::Cancelled]);
    assert!(!job.files[0].path.exists());
}

#[test]
fn a_file_whose_sound_the_watch_finds_wrong_partway_fails_and_so_do_those_after_it() {
    // As a plug-in in a helper that gave a block nothing back: a gap is never written.
    let song = long_song(4.0);
    let dir = tempfile::tempdir().unwrap();
    let cells = [(From::Master, Range::Song), (From::Master, Range::Song), (From::Track(song.project.tracks[0].id), Range::Song)];
    let job = song.job(&float(0.0), &cells, dir.path(), None);
    let plan = Arc::new(job.compile(&mut Rack::new(factory())));
    // Wrong from the 200th block on: some way into the first file, which is 375 blocks.
    let blocks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let watch: Watch = Arc::new({
        let blocks = blocks.clone();
        move || (blocks.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= 200).then(|| "“Verb” stopped".to_owned())
    });
    let mut results = Vec::new();
    run(&job, &plan, &Progress::default(), &[watch], |_, r| results.push(r));
    assert_eq!(results.len(), 3);
    for result in &results {
        assert_eq!(result.outcome, Outcome::Failed("“Verb” stopped".into()), "{result:?}");
        assert!(!result.path.exists());
    }
    assert!(blocks.load(std::sync::atomic::Ordering::Relaxed) > 200, "the first file got some way");
    let left: Vec<PathBuf> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().path()).collect();
    assert!(left.is_empty(), "{left:?}");
    // A cancel that comes with a gap is a cancel.
    let progress = Progress::default();
    let mut outcomes = Vec::new();
    run(&job, &plan, &progress, &[Arc::new(|| None), Arc::new(|| Some("gone".into()))], |_, r| {
        outcomes.push(r.outcome);
        progress.cancel();
    });
    assert_eq!(outcomes[0], Outcome::Failed("gone".into()), "found before a block was written");
    assert!(outcomes[1..].iter().all(|o| *o == Outcome::Cancelled), "{outcomes:?}");
    // Nor is a gap that a cancel made (it ends the helpers) a failure.
    let progress = Arc::new(Progress::default());
    let watch: Watch = Arc::new({
        let (progress, blocks) = (progress.clone(), std::sync::atomic::AtomicUsize::new(0));
        move || {
            (blocks.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= 100).then(|| {
                progress.cancel();
                "killed".to_owned()
            })
        }
    });
    let mut outcomes = Vec::new();
    run(&job, &plan, &progress, &[watch], |_, r| outcomes.push(r.outcome));
    assert!(outcomes.iter().all(|o| *o == Outcome::Cancelled), "{outcomes:?}");
}

#[test]
fn the_same_render_twice_writes_the_same_bytes() {
    let (song, top) = mixed();
    for settings in [
        Settings { format: Format::Flac, depth: Depth::Int16, ..Settings::default() },
        Settings { format: Format::Wav, depth: Depth::Int16, rate: Some(44_100), ..Settings::default() },
        Settings { format: Format::Wav, depth: Depth::Float32, through_master: true, ..Settings::default() },
        Settings { format: Format::Mp3, bitrate: 192, ..Settings::default() },
    ] {
        let cells = [(From::Master, Range::Song), (From::Track(top[0]), Range::Song)];
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        song.render(&song.job(&settings, &cells, a.path(), None));
        song.render(&song.job(&settings, &cells, b.path(), None));
        for name in ["Night Bus - Master - Song", "Night Bus - Drums - Song"] {
            let file = format!("{name}.{}", settings.format.name());
            let (x, y) = (std::fs::read(a.path().join(&file)).unwrap(), std::fs::read(b.path().join(&file)).unwrap());
            assert!(x.len() > 1000);
            assert!(x == y, "{file} with {settings:?}");
        }
    }
}

#[test]
fn a_render_on_four_threads_writes_the_same_files_as_on_one() {
    let (song, top) = mixed();
    for through_master in [false, true] {
        let settings = Settings { format: Format::Wav, depth: Depth::Float32, through_master, ..Settings::default() };
        let mut cells = vec![(From::Master, Range::Song)];
        cells.extend(top.iter().map(|t| (From::Track(*t), Range::Song)));
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let one = song.render_on(&song.job(&settings, &cells, a.path(), None), 1);
        let four = song.render_on(&song.job(&settings, &cells, b.path(), None), 4);
        assert_eq!(one.len(), cells.len());
        for (x, y) in one.iter().zip(&four) {
            assert_eq!((&x.outcome, &y.outcome), (&Outcome::Wrote, &Outcome::Wrote));
            let (x, y) = (std::fs::read(&x.path).unwrap(), std::fs::read(&y.path).unwrap());
            assert!(x.len() > 1000);
            assert!(x == y, "{:?} through the master: {through_master}", x.len());
        }
    }
}

#[test]
fn rendering_while_the_engine_plays_leaves_what_it_plays_unchanged() {
    let (song, _) = mixed();
    let play = |during: Option<&Song>| {
        let mut engine = Engine::simulated(Drive::Stepped);
        engine.set_fx_factory(factory());
        engine.open().unwrap();
        engine.set_project(&song.project, &song.media);
        engine.tick();
        engine.play();
        let mut heard = engine.advance_heard(0.3);
        let dir = tempfile::tempdir().unwrap();
        let running = during.map(|s| {
            let job = s.job(&float(1.0), &[(From::Master, Range::Song)], dir.path(), None);
            let plan = job.compile(&mut Rack::new(factory()));
            Running::spawn(job, plan, Vec::new())
        });
        heard.extend(engine.advance_heard(0.4));
        if let Some(mut running) = running {
            let results = running.wait();
            assert_eq!(results[0].1.outcome, Outcome::Wrote);
        }
        heard.extend(engine.advance_heard(0.3));
        heard
    };
    let alone = play(None);
    assert!(alone.iter().any(|x| x.abs() > 0.1));
    assert_eq!(play(Some(&song)), alone);
}

#[test]
fn a_track_with_outputs_of_its_own_is_not_in_the_master_render_but_has_its_stem() {
    // T-5: stems and the master are the buses, not the device's outputs. A click on 3–4
    // for the drummer is not in the mix, and renders as a stem like any track.
    let (mut song, top) = mixed();
    let click = song.source(RATE, vec![noise(1.0, 9)]);
    let alone = song.track("Click", None, Some((click, 1.0)), |p| p.output = Some(Output::pair(3)));
    let (with, _) = song.file(&float(0.0), (From::Master, Range::Song), None);
    let (without, _) = mixed().0.file(&float(0.0), (From::Master, Range::Song), None);
    assert!(with.iter().zip(&without).all(|(a, b)| a.to_bits() == b.to_bits()), "the master is as without it");
    let (stem, _) = song.file(&float(0.0), (From::Track(alone), Range::Song), None);
    let source = &song.media.get(click).unwrap().channels[0];
    // Delayed up to the master's output, as it plays beside it; the render drops that.
    // (The first and last 2 ms are the item's anti-click ramps.)
    let inside = 96..RATE as usize - 96;
    let worst = stem[inside.clone()].iter().zip(&source[inside]).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(worst < 1e-6, "its stem is the track, aligned: off by {worst}");
    assert_eq!(top.len(), 4);
}

#[test]
fn each_file_says_how_loud_it_is_and_a_mono_file_reads_as_one_channel() {
    let mut song = Song::new();
    let tone = song.source(RATE, vec![sine(3.0, RATE, 1000.0, 0.5)]);
    song.track("Tone", None, Some((tone, 3.0)), |_| {});
    let dir = tempfile::tempdir().unwrap();
    let reading = |channels| {
        let settings = Settings { channels, ..float(0.0) };
        let results = song.render(&song.job(&settings, &[(From::Master, Range::Song)], dir.path(), None));
        results[0].reading.expect("a written file is measured")
    };
    let (stereo, mono) = (reading(Channels::Stereo), reading(Channels::Mono));
    // The same tone in both channels counts twice: 3 LU louder than it alone.
    assert!((stereo.integrated - mono.integrated - 3.01).abs() < 0.05, "{stereo:?} {mono:?}");
    assert!((stereo.true_peak - mono.true_peak).abs() < 0.01);
    assert!(stereo.integrated > -20.0 && stereo.true_peak < 0.0, "{stereo:?}");
    // Silence reads as nothing at all.
    let quiet = song.render(&song.job(&float(0.0), &[(From::Master, Range::Selection)], dir.path(), Some((3.5, 4.0))));
    assert_eq!(quiet[0].reading.unwrap().integrated, f64::NEG_INFINITY);
}

#[test]
fn a_project_renders_at_the_rate_it_records_at_or_that_most_of_its_files_have() {
    let mut song = Song::new();
    assert_eq!(render::project_rate(&song.project), 48_000, "with no files, 48 kHz");
    song.source(44_100, vec![vec![0.0; 10]]);
    song.source(44_100, vec![vec![0.0; 10]]);
    song.source(96_000, vec![vec![0.0; 10]]);
    assert_eq!(render::project_rate(&song.project), 44_100);
    song.project.record_rate = Some(48_000);
    assert_eq!(render::project_rate(&song.project), 48_000, "the rate it records at comes first");
}

#[test]
fn a_project_preset_finds_a_renamed_track_and_section_by_id_and_any_other_project_by_name() {
    let mut song = Song::new();
    let dc = song.source(RATE, vec![vec![0.5; RATE as usize]]);
    let bass = song.track("Bass", None, Some((dc, 1.0)), |_| {});
    let verse = song.section("Verse", 0.0, 0.5);
    let text = format!("cells = [[\"track:Bass#{bass}\", \"section:Verse#{verse}\"]]\n");
    let preset = Preset::parse("Mine", Place::Project, &text).unwrap();
    assert_eq!(preset.cells[0], (SourceSpec::Track("Bass".into(), Some(bass)), RangeSpec::Section("Verse".into(), Some(verse))));
    assert!(preset.to_toml().contains(text.trim_end()), "{}", preset.to_toml());
    song.set(bass, |p| p.name = "Low end".into());
    song.project.props.sections[0].name = "Intro".into();
    assert_eq!(preset.cells_in(&song.scope(None)).unwrap(), vec![(From::Track(bass), Range::Section(verse))]);
    // In another project, the names.
    let mut other = Song::new();
    let dc = other.source(RATE, vec![vec![0.5; RATE as usize]]);
    let theirs = other.track("bass", None, Some((dc, 1.0)), |_| {});
    let section = other.section("verse", 0.0, 0.5);
    assert_eq!(preset.cells_in(&other.scope(None)).unwrap(), vec![(From::Track(theirs), Range::Section(section))]);
    // A name with a # in it that is no id stays a name.
    assert_eq!(SourceSpec::parse("track:Take #2").unwrap(), SourceSpec::track("Take #2"));
}

/// The largest difference between a render of `source` over a section from 0.3 s and the
/// render of the song from there, from `after` frames into it on. Bass has an fx (100 frames
/// of latency) and a utility, and lanes on its fader and pan; the master has a fader lane;
/// the utility's gain follows `param`'s points.
fn section_against_song(param: &[(f64, f64)], master: bool, after: usize) -> f32 {
    let mut song = Song::new();
    let src = song.source(RATE, vec![noise(1.0, 5), noise(1.0, 6)]);
    let utility = fx("utility", &[]);
    let target = AutoTarget::Param { fx: utility.id, param: "gain".into() };
    let bass =
        song.track("Bass", None, Some((src, 1.0)), |p| p.fx = vec![fx("test.late", &[("frames", 100.0)]), utility.clone()]);
    let lane = |target: AutoTarget, points: &[(f64, f64)]| {
        let mut lane = match &target {
            AutoTarget::Param { .. } => AutoLane::new(target, "Utility · Gain", Law::Linear, -60.0, 24.0),
            _ => AutoLane::mix(target, "Lane"),
        };
        lane.points = points.iter().map(|(t, v)| AutoPoint::new(*t, *v)).collect();
        lane
    };
    let lanes = vec![
        lane(AutoTarget::Gain, &[(0.1, 0.0), (0.9, -24.0)]),
        lane(AutoTarget::Pan, &[(0.0, -1.0), (1.0, 1.0)]),
        lane(target, param),
    ];
    Op::SetAutomation { owner: AutoOwner::Track(bass), automation: Automation { lanes, ..Automation::default() } }
        .apply(&mut song.project)
        .unwrap();
    let curve = lane(AutoTarget::Gain, &[(0.0, -6.0), (1.0, 0.0)]);
    song.master(|m| m.automation.lanes.push(curve));
    let verse = song.section("Verse", 0.3, 0.4);
    let skip = (0.3 * RATE as f64).round() as usize;
    let source = if master { From::Master } else { From::Track(bass) };
    let (whole, _) = song.file(&float(0.0), (source, Range::Song), None);
    let (part, _) = song.file(&float(0.0), (source, Range::Section(verse)), None);
    (after..part.len()).map(|n| (part[n] - whole[skip + n]).abs()).fold(0.0, f32::max)
}

#[test]
fn a_section_starting_inside_automation_curves_is_the_songs_render_from_there() {
    // The track's latency is filled from silence at a fresh start: compared after it.
    for master in [false, true] {
        // Faders and pan are ramped from the curve itself; a parameter held by its lane
        // starts there and does not glide from the value the fx has in the document.
        let worst = section_against_song(&[(0.0, -20.0)], master, 100);
        assert!(worst < 1e-5, "master {master}: off by {worst}");
        // A built-in follows a moving parameter with its 20 ms glide, a little behind the
        // curve, which a fresh start is not yet: the same within 0.2 s.
        let worst = section_against_song(&[(0.0, 6.0), (1.0, -30.0)], master, RATE as usize / 5);
        assert!(worst < 1e-5, "master {master}: off by {worst}");
    }
}

#[test]
fn the_master_and_every_stem_of_a_range_from_one_pass_are_what_each_is_rendered_alone() {
    // One pass of the graph for all of them: each stem kept beside the mix as it was heard,
    // with its latency taken off on its own.
    let (song, _) = mixed();
    let mut cells = vec![(From::Master, Range::Song)];
    cells.extend(song.project.tracks_flat().iter().map(|(t, _)| (From::Track(t.id), Range::Song)));
    for settings in [float(0.5), Settings { format: Format::Flac, depth: Depth::Int16, ..float(0.0) }] {
        let (together, alone) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let results = song.render(&song.job(&settings, &cells, together.path(), None));
        assert_eq!(results.len(), cells.len());
        for (cell, result) in cells.iter().zip(&results) {
            assert_eq!(result.outcome, Outcome::Wrote, "{result:?}");
            let own = song.render(&song.job(&settings, &[*cell], alone.path(), None)).remove(0);
            let (x, y) = (std::fs::read(&result.path).unwrap(), std::fs::read(&own.path).unwrap());
            assert!(x.len() > 1000 && x == y, "{} with {settings:?}", result.name);
        }
    }
}

#[test]
fn stems_rendered_without_the_master_leave_out_the_fx_of_tracks_that_feed_none_of_them() {
    // The Sketch tracks' stems: the drums' fx have nothing to do with them and do not run.
    // With the master in the same pass, everything runs.
    use std::sync::atomic::Ordering::Relaxed;
    let mut song = Song::new();
    let source = song.source(RATE, vec![noise(1.0, 7)]);
    let verb = song.track("Verb", None, None, |p| p.fx = vec![fx("utility", &[("width", 50.0)])]);
    let sketch = song.track("Sketch", None, Some((source, 1.0)), |_| {});
    song.send(sketch, verb, -6.0, false);
    let drums = song.track("Drums", None, Some((source, 1.0)), |p| p.fx = vec![fx("test.count", &[])]);
    song.track("Kick", Some(drums), Some((source, 1.0)), |p| p.fx = vec![fx("test.count", &[])]);
    let dir = tempfile::tempdir().unwrap();
    let stems = [(From::Track(sketch), Range::Song), (From::Track(verb), Range::Song)];
    // Nor are their plug-ins made: the job says which tracks it hears.
    let job = song.job(&float(0.2), &stems, dir.path(), None);
    let mut needed = job.tracks_needed().unwrap();
    needed.sort();
    let mut want = vec![sketch, verb];
    want.sort();
    assert_eq!(needed, want);
    COUNTED.store(0, Relaxed);
    let results = song.render(&job);
    assert!(results.iter().all(|r| r.outcome == Outcome::Wrote), "{results:?}");
    assert_eq!(COUNTED.load(Relaxed), 0, "the drums ran for stems they do not reach");
    let (l, _, _) = read(&results[1].path);
    assert!(l.iter().any(|x| x.abs() > 0.01), "the return hears the Sketch's send");
    let with_master = [(From::Master, Range::Song), (From::Track(sketch), Range::Song)];
    let job = song.job(&float(0.2), &with_master, dir.path(), None);
    assert_eq!(job.tracks_needed(), None);
    let results = song.render(&job);
    assert!(results.iter().all(|r| r.outcome == Outcome::Wrote), "{results:?}");
    assert!(COUNTED.load(Relaxed) > 0, "the master hears the drums");
}

#[test]
fn a_plug_in_that_drops_its_first_blocks_is_heard_from_a_renders_first_frame() {
    // Each pass runs a few silent blocks through its fx before it starts, as a playing
    // instance has had: one that is deaf at first is warm by the first frame of the file.
    let mut song = Song::new();
    let hit = song.source(RATE, vec![noise(1.0, 5)]);
    let cold = |p: &mut TrackProps| p.fx = vec![fx("test.cold", &[("blocks", 2.0)])];
    let stereo = song.track("Stereo", None, Some((hit, 1.0)), cold);
    let mono = song.track("Mono", None, Some((hit, 1.0)), |p| {
        cold(p);
        p.format = ChannelFormat::Mono;
    });
    for track in [stereo, mono] {
        let (l, _) = song.file(&float(0.0), (From::Track(track), Range::Song), None);
        let peak = l[..64].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.1, "{:?} is heard from its first frames: {peak}", song.project.track(track).unwrap().props.name);
    }
}

/// A track whose every sample holds its own time in seconds, for 2 s.
fn clocked(song: &mut Song, change: impl FnOnce(&mut TrackProps)) -> TrackId {
    let ramp = (0..RATE as usize * 2).map(|i| i as f32 / RATE as f32).collect();
    let source = song.source(RATE, vec![ramp]);
    song.track("Clock", None, Some((source, 2.0)), change)
}

#[test]
fn an_arrangement_is_rendered_as_it_plays_its_sections_one_after_another_on_the_frame() {
    let mut song = Song::new();
    let track = clocked(&mut song, |_| {});
    let (a, b, c) = (song.section("A", 0.25, 0.25), song.section("B", 1.0, 0.25), song.section("C", 0.5, 0.25));
    // A and C follow each other on the timeline: no jump between them.
    let live = Arrangement::new("Live", vec![b, a, c, b]);
    let range = Range::Arrangement(live.id);
    song.project.props.arrangements.push(live);
    assert!(song.scope(None).ranges().contains(&range), "an arrangement is a range, after the sections");
    assert_eq!(song.scope(None).range_name(range).as_deref(), Some("Live"));

    let quarter = RATE as usize / 4;
    let tail = (0.1 * RATE as f64) as usize;
    for from in [From::Master, From::Track(track)] {
        let (l, _) = song.file(&float(0.1), (from, range), None);
        assert_eq!(l.len(), 4 * quarter + tail, "as long as it plays, and the tail");
        // What plays where, but for the 1.5 ms either side of a jump, where it fades.
        let edge = 80;
        let stretches = [(0, quarter, 1.0), (quarter, 3 * quarter, 0.25), (3 * quarter, 4 * quarter, 1.0)];
        for (start, end, plays) in stretches {
            for (i, x) in l.iter().enumerate().take(end - edge).skip(start + edge) {
                let expected = plays + (i - start) as f32 / RATE as f32;
                assert!((x - expected).abs() < 1e-5, "frame {i}: expected {expected}, got {x}");
            }
            assert!(l[end - 1] < 0.1, "it fades out to the jump: {}", l[end - 1]);
        }
        assert!(l[4 * quarter..].iter().all(|x| *x == 0.0), "nothing of what lies after the last section is in the tail");
    }
    // The whole song beside it in one job is as it was: each range its own pass.
    let dir = tempfile::tempdir().unwrap();
    let job = song.job(&float(0.0), &[(From::Master, range), (From::Master, Range::Song)], dir.path(), None);
    assert_eq!((job.files[0].route.len(), job.files[1].route.len()), (3, 0));
    assert_eq!(job.files[0].name, "Night Bus - Master - Live.wav");
    assert!(song.render(&job).iter().all(|r| r.outcome == Outcome::Wrote));
}

#[test]
fn what_the_fx_hold_rings_on_over_a_jump_of_a_rendered_arrangement() {
    // Half a second of 0.5, echoed 50 ms later at half the level; then nothing.
    let mut song = Song::new();
    let dc = song.source(RATE, vec![vec![0.5; RATE as usize / 2]]);
    song.track("Echoed", None, Some((dc, 0.5)), |p| p.fx = vec![fx("test.echo", &[])]);
    let (sound, silence) = (song.section("Sound", 0.25, 0.25), song.section("Silence", 1.0, 0.25));
    let live = Arrangement::new("Live", vec![sound, silence]);
    let range = Range::Arrangement(live.id);
    song.project.props.arrangements.push(live);
    let (l, _) = song.file(&float(0.0), (From::Master, range), None);
    let jump = RATE as usize / 4;
    assert!((l[jump - 200] - 0.75).abs() < 1e-6, "the sound and its echo: {}", l[jump - 200]);
    // In the silence the echo of what was played before the jump is heard for its 50 ms.
    assert!((l[jump + 100] - 0.25).abs() < 1e-6, "{}", l[jump + 100]);
    assert!((l[jump + ECHO - 200] - 0.25).abs() < 1e-6);
    assert!(l[jump + ECHO + 10..].iter().all(|x| *x == 0.0));
}

#[test]
fn a_preset_names_arrangements_and_an_empty_or_missing_one_is_refused() {
    let mut song = Song::new();
    clocked(&mut song, |_| {});
    let a = song.section("A", 0.25, 0.25);
    let (live, empty) = (Arrangement::new("Live", vec![a, a]), Arrangement::new("Empty", vec![]));
    let (live_id, empty_id) = (live.id, empty.id);
    song.project.props.arrangements = vec![live, empty];
    let scope = song.scope(None);
    for text in ["arrangement:live", "arrangements", &format!("arrangement:Renamed#{live_id}")] {
        let spec = RangeSpec::parse(text).unwrap();
        assert_eq!(spec.resolve(&scope).unwrap()[0], Range::Arrangement(live_id), "{text}");
        assert_eq!(RangeSpec::parse(&spec.text()).unwrap(), spec);
    }
    assert_eq!(RangeSpec::parse("arrangement:Tour").unwrap().resolve(&scope).unwrap_err(), "there is no arrangement \"Tour\"");
    assert_eq!(scope.span(Range::Arrangement(live_id)), Ok((0.25, 0.75)));
    assert_eq!(scope.span(Range::Arrangement(empty_id)).unwrap_err(), "the arrangement has no sections");
    assert_eq!(scope.span(Range::Arrangement(ArrangementId::new())).unwrap_err(), "the arrangement is gone");
}

/// How much faster a render of many tracks is on four threads. `--ignored --nocapture`.
#[test]
#[ignore]
fn timing() {
    let mut song = Song::new();
    let source = song.source(RATE, vec![noise(20.0, 1), noise(20.0, 2)]);
    for k in 0..48 {
        song.track("Track", None, Some((source, 10.0)), |p| {
            p.gain_db = -20.0 - (k % 5) as f64;
            p.fx = vec![fx("eq", &[]), fx("compressor", &[]), fx("reverb", &[("decay", 0.3)])];
        });
    }
    let settings = float(0.0);
    for threads in [1, 2, 4] {
        let dir = tempfile::tempdir().unwrap();
        let job = song.job(&settings, &[(From::Master, Range::Song)], dir.path(), None);
        let started = std::time::Instant::now();
        let results = song.render_on(&job, threads);
        assert_eq!(results[0].outcome, Outcome::Wrote);
        println!("{threads} threads: {:.2} s", started.elapsed().as_secs_f64());
    }
}

/// The loudness and true peak of a file as Moody measures it.
fn measured(path: &Path) -> (f64, f64) {
    let (l, r, rate) = read(path);
    let mut meter = moody_dsp::loudness::Loudness::new(rate as f64);
    meter.add(&l, &r);
    (meter.integrated(), meter.true_peak())
}

#[test]
fn a_stem_without_its_fx_is_its_track_with_the_chain_bypassed_and_the_master_keeps_them() {
    let (song, tracks) = mixed();
    let bass = tracks[1];
    let dir = tempfile::tempdir().unwrap();
    let dry = Settings { stem_fx: false, ..float(0.2) };
    let cells = [(From::Master, Range::Song), (From::Track(bass), Range::Song)];
    let results = song.render(&song.job(&dry, &cells, dir.path(), None));
    assert!(results.iter().all(|r| r.outcome == Outcome::Wrote), "{results:?}");
    // The same stem with its chain bypassed by hand, and the master as ever.
    let mut by_hand = Song { project: song.project.clone(), media: song.media.clone() };
    by_hand.set(bass, |p| p.fx.iter_mut().for_each(|f| f.bypass = true));
    let other = tempfile::tempdir().unwrap();
    let bypassed = by_hand.render(&by_hand.job(&float(0.2), &cells[1..], other.path(), None)).remove(0);
    let wet = song.render(&song.job(&float(0.2), &cells[..1], other.path(), None)).remove(0);
    assert_eq!(read(&results[1].path).0, read(&bypassed.path).0, "the stem is its track without its fx");
    assert_eq!(read(&results[0].path).0, read(&wet.path).0, "the master hears every fx");
}

#[test]
fn normalizing_brings_a_file_to_its_peak_or_loudness_and_stems_as_a_set_keep_adding_up() {
    let (song, tracks) = mixed();
    let cells: Vec<_> = tracks[1..3].iter().map(|t| (From::Track(*t), Range::Song)).collect();
    // Each file to a peak: every file's true peak lands on the target.
    let dir = tempfile::tempdir().unwrap();
    let each = Settings { normalize: Normalize::Peak(-1.0), normalize_each: true, ..float(0.2) };
    for result in song.render(&song.job(&each, &cells, dir.path(), None)) {
        assert_eq!(result.outcome, Outcome::Wrote);
        let (_, peak) = measured(&result.path);
        assert!((peak + 1.0).abs() < 0.05, "{} at {peak} dBTP", result.name);
        assert!((result.reading.unwrap().true_peak + 1.0).abs() < 0.05);
        assert!(result.gain.is_some());
    }
    // As a set: one gain, the loudest meeting the target; the stems keep their balance.
    let plain_dir = tempfile::tempdir().unwrap();
    let plain = song.render(&song.job(&float(0.2), &cells, plain_dir.path(), None));
    let set = Settings { normalize: Normalize::Peak(-1.0), ..float(0.2) };
    let dir = tempfile::tempdir().unwrap();
    let results = song.render(&song.job(&set, &cells, dir.path(), None));
    let gains: Vec<f64> = results.iter().map(|r| r.gain.unwrap()).collect();
    assert_eq!(gains[0], gains[1], "one gain for the set");
    let peaks: Vec<f64> = results.iter().map(|r| r.reading.unwrap().true_peak).collect();
    assert!((peaks.iter().cloned().fold(f64::MIN, f64::max) + 1.0).abs() < 0.05, "{peaks:?}");
    for (a, b) in plain.iter().zip(&results) {
        let g = moody_dsp::db_to_gain(gains[0]);
        let (x, y) = (read(&a.path).0, read(&b.path).0);
        let worst = x.iter().zip(&y).map(|(x, y)| (x * g - y).abs()).fold(0.0f32, f32::max);
        assert!(worst < 1e-5, "{} is the plain stem times the gain ({worst})", b.name);
    }
    // Loudness, 24-bit: on the target, unless the peak would pass −1 dBTP.
    let loud = Settings { normalize: Normalize::Loudness(-20.0), normalize_each: true, depth: Depth::Int24, ..float(0.2) };
    let dir = tempfile::tempdir().unwrap();
    for result in song.render(&song.job(&loud, &cells, dir.path(), None)) {
        let (lufs, peak) = measured(&result.path);
        assert!((lufs + 20.0).abs() < 0.1 || (peak + 1.0).abs() < 0.05, "{} at {lufs} LUFS, {peak} dBTP", result.name);
        assert!(peak < -0.95);
    }
    assert!(std::fs::read_dir(dir.path()).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with('.')));
}

#[test]
fn a_written_file_has_its_waveform_and_says_where_it_clipped() {
    let mut song = Song::new();
    let quiet = song.source(RATE, vec![sine(2.0, RATE, 220.0, 0.25)]);
    let mut hot = sine(2.0, RATE, 220.0, 0.25);
    // Over full scale for a tenth of a second, a second in.
    hot[RATE as usize..RATE as usize * 11 / 10].iter_mut().for_each(|x| *x *= 6.0);
    let hot = song.source(RATE, vec![hot]);
    let a = song.track("Quiet", None, Some((quiet, 2.0)), |_| {});
    let b = song.track("Hot", None, Some((hot, 2.0)), |_| {});
    let cells = [(From::Track(a), Range::Song), (From::Track(b), Range::Song)];
    let dir = tempfile::tempdir().unwrap();
    let results = song.render(&song.job(&Settings { tail: Some(0.0), ..Settings::default() }, &cells, dir.path(), None));
    let (quiet, hot) = (results[0].wave.clone().unwrap(), results[1].wave.clone().unwrap());
    assert_eq!(quiet.columns.len(), moody_engine::render::COLUMNS);
    assert!((quiet.secs - 2.0).abs() < 0.01);
    assert!(quiet.clips().is_empty());
    assert!(quiet.columns.iter().all(|c| (0.1..0.3).contains(c)), "{:?}", &quiet.columns[..4]);
    let clips = hot.clips();
    assert_eq!(clips.len(), 1, "{clips:?}");
    assert!((clips[0].from - 1.0).abs() < 0.02 && (clips[0].to - 1.1).abs() < 0.02, "{clips:?}");
    // Normalized to a peak, nothing clips any more.
    let norm = Settings { tail: Some(0.0), normalize: Normalize::Peak(-1.0), normalize_each: true, ..Settings::default() };
    let results = song.render(&song.job(&norm, &cells[1..], tempfile::tempdir().unwrap().path(), None));
    assert!(results[0].wave.as_ref().unwrap().clips().is_empty());
}

#[test]
fn a_preset_keeps_stem_fx_and_normalize() {
    let mut preset = Preset::builtins().remove(1);
    preset.settings.stem_fx = false;
    preset.settings.normalize = Normalize::Loudness(-16.0);
    preset.settings.normalize_each = true;
    let back = Preset::parse("Stems", Place::Project, &preset.to_toml()).unwrap();
    assert_eq!(back.settings, preset.settings);
    assert_eq!(Normalize::parse("peak"), Some(Normalize::Peak(-1.0)));
    assert_eq!(Normalize::parse("lufs:-23"), Some(Normalize::Loudness(-23.0)));
    assert_eq!(Normalize::parse("loud"), None);
    assert!(Preset::parse("x", Place::Project, "sources = [\"master\"]\nranges = [\"song\"]\nnormalize = \"loud\"").is_err());
}
