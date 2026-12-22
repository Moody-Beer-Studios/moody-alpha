//! Running a job: a thread of its own goes through the files with a processor of its own,
//! at a lower priority than the audio and the window, a pass of the graph for the master
//! and the stems of a range together (see `run`), each file written on a thread of its own. It works from a snapshot
//! (the job holds its own copy of the project and the audio), so edits made meanwhile do
//! not change it, and it never touches the engine that plays. A file is written under a
//! hidden name and given its own only when it is whole; cancelled or failed, it is removed.
//! What the graph plays is checked after every block (`Watch`): a file with a gap in its
//! sound fails instead of being written.

use super::encode::{self, Spec};
use super::{FileKind, Planned, Settings, Source, TAIL_CAP};
use crate::media::Media;
use crate::plan::{KernelCache, Plan, compile_dry, compile_in};
use crate::pool::{Pool, Threads};
use crate::processor::{MAX_BLOCK, Processor, Tap};
use crate::rack::Rack;
use moody_dsp::resample::Quality;
use moody_model::{Op, Project, TrackId};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;

/// The block the graph is run in, as the offline render of the engine runs it: a render of
/// the master is then the same, sample for sample.
const BLOCK: usize = 512;
const _: () = assert!(BLOCK <= MAX_BLOCK);

/// Silent blocks each pass runs through its fx before its first (`Processor::warm`).
/// A fresh EZdrummer 3 was a block late after 1 and on time after 4.
const WARM: usize = 4;

/// Asked on the render's thread after every block the graph played: why what it played is
/// not what it should have been, when it is not. A plug-in in a helper that gave no block
/// back has left a gap (`moody-plugins`); the file being written fails with the reason, and
/// those after it too, since the gap is in the instance's state from then on.
pub type Watch = Arc<dyn Fn() -> Option<String> + Send + Sync>;

/// What a render works from and what it writes.
#[derive(Clone)]
pub struct Job {
    pub project: Project,
    pub media: Media,
    pub settings: Settings,
    /// The rate the graph runs at and the files have.
    pub rate: u32,
    pub files: Vec<Planned>,
}

impl Job {
    /// The graph the job runs: at its rate, with the long resampler (E-5), fx made by
    /// `rack` (Moody's own, and the instances a render made of the plug-ins). Never the
    /// input, a recording's mutes or an audition.
    pub fn compile(&self, rack: &mut Rack) -> Plan {
        let mut kernels = KernelCache::default();
        let project = self.heard();
        let mut plan = compile_in(&project, &self.media, self.rate as f64, Quality::Offline, &mut kernels, rack);
        let dry = self.dry_tracks();
        if !dry.is_empty() {
            // The same instances: the passes run one after another, never both at once.
            let rate = self.rate as f64;
            plan.dry = Some(Arc::new(compile_dry(&project, &self.media, rate, Quality::Offline, &mut kernels, rack, &dry)));
        }
        plan
    }

    /// The tracks a job without the stems' fx runs dry: each stem's and every track under
    /// it. None when the stems keep their fx.
    fn dry_tracks(&self) -> Vec<TrackId> {
        if self.settings.stem_fx {
            return Vec::new();
        }
        let flat = self.project.tracks_flat();
        let mut out = Vec::new();
        for file in self.files.iter().filter(|f| !f.is_midi()) {
            let Source::Track(id) = file.source else { continue };
            let Some(at) = flat.iter().position(|(t, _)| t.id == id) else { continue };
            let depth = flat[at].1;
            let under = flat[at + 1..].iter().take_while(|(_, d)| *d > depth).map(|(t, _)| t.id);
            for id in std::iter::once(id).chain(under) {
                if !out.contains(&id) {
                    out.push(id);
                }
            }
        }
        out
    }

    /// The tracks whose sound reaches a file of the job, when that is not all of them: a
    /// job of stems alone, before the master, needs the stems, the tracks under them and
    /// those that send to them, however far back (the passes leave the rest idle, see
    /// `Processor::start_render_stems`), so the plug-ins of the others need not be made.
    /// `None`: every track.
    pub fn tracks_needed(&self) -> Option<Vec<TrackId>> {
        let audio = self.files.iter().filter(|f| !f.is_midi());
        let mut todo = Vec::new();
        for file in audio {
            match file.source {
                Source::Track(id) if !self.settings.through_master => todo.push(id),
                _ => return None,
            }
        }
        let flat = self.project.tracks_flat();
        let mut needed: Vec<TrackId> = Vec::new();
        while let Some(id) = todo.pop() {
            if needed.contains(&id) {
                continue;
            }
            needed.push(id);
            if let Some(at) = flat.iter().position(|(t, _)| t.id == id) {
                let depth = flat[at].1;
                let under = flat[at + 1..].iter().take_while(|(_, d)| *d > depth);
                todo.extend(under.map(|(t, _)| t.id));
            }
            let senders = flat.iter().filter(|(t, _)| t.props.sends.iter().any(|s| s.to == id));
            todo.extend(senders.map(|(t, _)| t.id));
        }
        Some(needed)
    }

    /// The project as the job hears it. A job of nothing but click tracks (the "Click"
    /// preset, M-6) hears them whether they are muted or another track is soloed: the
    /// click is switched off in the room far more often than it is meant to be left out
    /// of its own file. Anything else hears mute and solo as they are.
    fn heard(&self) -> std::borrow::Cow<'_, Project> {
        let clicks: Vec<TrackId> = self
            .files
            .iter()
            .map(|f| match f.source {
                Source::Track(id) if self.project.track(id).is_some_and(|t| t.is_click()) => Some(id),
                _ => None,
            })
            .collect::<Option<_>>()
            .unwrap_or_default();
        if clicks.is_empty() {
            return std::borrow::Cow::Borrowed(&self.project);
        }
        let mut project = self.project.clone();
        let ids: Vec<TrackId> = project.all_tracks().iter().map(|t| t.id).collect();
        for id in ids {
            let Some(mut props) = project.track(id).map(|t| t.props.clone()) else { continue };
            props.solo = false;
            props.mute &= !clicks.contains(&id);
            // Only mute and solo change, so this cannot fail.
            let _ = Op::SetTrack { id, props }.apply(&mut project);
        }
        std::borrow::Cow::Owned(project)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Wrote,
    Failed(String),
    Cancelled,
}

/// How loud a written file is, as BS.1770 measures it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    /// Gated integrated loudness, LUFS; very low (−∞ in effect) for silence.
    pub integrated: f64,
    /// The highest true peak, dBTP.
    pub true_peak: f64,
}

/// How many columns a file's waveform has (`Wave`), whatever its length.
pub const COLUMNS: usize = 300;

/// A file's waveform as the window draws it: the highest sample of each of `COLUMNS` equal
/// stretches of it (a mono file's one channel, a stereo file's louder), gathered as it is
/// written. A column at 1 or over holds a sample at or over full scale: it clipped.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wave {
    pub columns: Vec<f32>,
    /// How long the file is, seconds.
    pub secs: f64,
    /// How much of it is written, from 0 to 1: the columns past it are still to come.
    pub reached: f64,
}

/// A stretch of a file that clipped, seconds from its start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clip {
    pub from: f64,
    pub to: f64,
}

impl Wave {
    fn new(secs: f64) -> Wave {
        Wave { columns: vec![0.0; COLUMNS], secs, reached: 0.0 }
    }

    /// The stretches that clipped: runs of columns at full scale or over.
    pub fn clips(&self) -> Vec<Clip> {
        let mut out: Vec<Clip> = Vec::new();
        let at = |c: usize| c as f64 * self.secs / self.columns.len().max(1) as f64;
        let mut run: Option<usize> = None;
        for (c, &peak) in self.columns.iter().chain([&0.0]).enumerate() {
            match (peak >= 1.0, run) {
                (true, None) => run = Some(c),
                (false, Some(first)) => {
                    out.push(Clip { from: at(first), to: at(c) });
                    run = None;
                }
                _ => {}
            }
        }
        out
    }

    /// The waveform after a gain of `db`.
    fn scaled(&self, db: f64) -> Wave {
        let g = moody_dsp::db_to_gain(db);
        Wave { columns: self.columns.iter().map(|c| c * g).collect(), ..*self }
    }
}

/// How a file of a job ended.
#[derive(Clone, Debug, PartialEq)]
pub struct FileResult {
    /// Its name, and where it is: where it was planned, or the next free name when another
    /// file took that one while it was rendered.
    pub name: String,
    pub path: PathBuf,
    pub outcome: Outcome,
    /// How loud it is, once written.
    pub reading: Option<Reading>,
    /// Its waveform, once written.
    pub wave: Option<Wave>,
    /// The gain normalizing gave it, dB.
    pub gain: Option<f64>,
}

impl FileResult {
    /// A file that was not written.
    pub fn not_written(name: String, path: PathBuf, outcome: Outcome) -> FileResult {
        FileResult { name, path, outcome, reading: None, wave: None, gain: None }
    }
}

/// How far a job is, read from any thread.
#[derive(Default)]
pub struct Progress {
    frames: AtomicU64,
    total: AtomicU64,
    file: AtomicUsize,
    cancel: AtomicBool,
    /// The rate the frames are at, and when the first pass began: for `speed`.
    rate: AtomicU64,
    began: std::sync::OnceLock<std::time::Instant>,
    ended: std::sync::OnceLock<std::time::Instant>,
    /// Each file's waveform so far, by its place in the job, as the pass writes it.
    waves: std::sync::Mutex<Vec<Option<Wave>>>,
    /// Bringing the files of a pass to the normalize target.
    normalizing: AtomicBool,
}

impl Progress {
    /// From 0 to 1, by frames over all files.
    pub fn fraction(&self) -> f64 {
        let total = self.total.load(Relaxed);
        if total == 0 { 0.0 } else { (self.frames.load(Relaxed) as f64 / total as f64).min(1.0) }
    }

    /// The file being rendered, counted from 0.
    pub fn file(&self) -> usize {
        self.file.load(Relaxed)
    }

    /// How many seconds of sound it renders in a second, once it has begun: the frames
    /// written to every file count, so a pass of a master and three stems counts four times.
    pub fn speed(&self) -> Option<f64> {
        let began = self.began.get()?;
        let secs = self.elapsed().unwrap_or_else(|| began.elapsed()).as_secs_f64();
        let rate = self.rate.load(Relaxed);
        (secs > 0.0 && rate > 0).then(|| self.frames.load(Relaxed) as f64 / rate as f64 / secs)
    }

    /// Seconds since the first pass began, until the last file ended.
    pub fn elapsed(&self) -> Option<std::time::Duration> {
        let began = self.began.get()?;
        Some(self.ended.get().map_or_else(|| began.elapsed(), |e| e.duration_since(*began)))
    }

    /// The waveform of the file at `n` as far as it is written; none before its pass.
    pub fn wave(&self, n: usize) -> Option<Wave> {
        self.waves.lock().ok()?.get(n).cloned().flatten()
    }

    /// Whether it is bringing files to the normalize target.
    pub fn normalizing(&self) -> bool {
        self.normalizing.load(Relaxed)
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Relaxed);
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Relaxed)
    }
}

/// The longest tail of the plan's fx, at most `TAIL_CAP`. Only the thread that runs the
/// plan may ask.
fn fx_tail(plan: &Plan) -> f64 {
    // SAFETY: called on the thread that runs the plan, before it runs it.
    let tail = plan.fx().filter(|fx| !fx.bypass).map(|fx| unsafe { fx.cell.get() }.tail()).fold(0.0, f64::max);
    if tail.is_finite() { tail.clamp(0.0, TAIL_CAP) } else { TAIL_CAP }
}

/// Where a file is written while it is not whole: hidden, beside where it goes.
fn partial(path: &Path) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!(".{name}.part"))
}

/// Gives the finished file at `from` the name `to`, or when a file has taken it meanwhile
/// the next free one after `base` ("Bass 3.wav"): never over another file. A hard link
/// takes a name only if it is free; a disk without hard links (FAT, exFAT, some shares)
/// gets a rename to a name that was free a moment before.
fn settle(from: &Path, to: &Path, base: &str) -> std::io::Result<PathBuf> {
    let ext = to.extension().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut path = to.to_path_buf();
    let mut k = 1;
    let mut links = true;
    loop {
        let taken = if links {
            match std::fs::hard_link(from, &path) {
                Ok(()) => {
                    std::fs::remove_file(from)?;
                    return Ok(path);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => true,
                Err(_) if !path.exists() => {
                    links = false;
                    continue;
                }
                Err(e) => return Err(e),
            }
        } else if path.exists() {
            true
        } else {
            std::fs::rename(from, &path)?;
            return Ok(path);
        };
        if taken {
            k += 1;
            path = to.with_file_name(format!("{base} {k}.{ext}"));
        }
    }
}

/// Renders every file of `job` from `plan` (which `Job::compile` made and nothing else
/// runs), telling `report` how each ended. The master and the stems that do not go through
/// the master are rendered together, a pass of the graph for each range; a stem through the
/// master has a pass of its own, as the master's fx hear it alone. Stops at a cancel; the
/// files after it end as cancelled. A pass fails from the block that `watch` finds wrong
/// on, and the files after it too.
pub fn run(job: &Job, plan: &Arc<Plan>, progress: &Progress, watch: &[Watch], report: impl FnMut(usize, FileResult)) {
    run_on(job, plan, Threads::default(), progress, watch, report)
}

/// As `run`, its tracks mixed on `threads` threads: the calling one and workers made for the
/// render, which take its priority. A render has no deadline, so every block is shared out
/// however little it holds, and its files are the same to the bit whatever the count.
pub fn run_on(
    job: &Job,
    plan: &Arc<Plan>,
    threads: Threads,
    progress: &Progress,
    watch: &[Watch],
    mut report: impl FnMut(usize, FileResult),
) {
    let spoiled = || watch.iter().find_map(|w| w());
    let rate = job.rate as f64;
    let tail = job.settings.tail.unwrap_or_else(|| fx_tail(plan)).max(0.0);
    let lengths: Vec<usize> = job.files.iter().map(|f| ((f.to - f.from + tail) * rate).round().max(0.0) as usize).collect();
    progress.total.store(lengths.iter().sum::<usize>() as u64, Relaxed);
    progress.rate.store(job.rate as u64, Relaxed);
    let _ = progress.began.set(std::time::Instant::now());
    if let Ok(mut waves) = progress.waves.lock() {
        *waves = vec![None; job.files.len()];
    }
    let (mut wet, _control) = Processor::new(plan.clone());
    // Stems without their fx run from a plan of their own, in which those are bypassed.
    let mut dry = plan.dry.as_ref().map(|dry| Processor::new(dry.clone()));
    let pool = Pool::new(threads);
    if let Some(pool) = &pool {
        pool.set_parallel_from(std::time::Duration::ZERO);
    }
    wet.set_pool(pool.as_ref().map(Pool::workers));
    if let Some((dry, _)) = &mut dry {
        dry.set_pool(pool.as_ref().map(Pool::workers));
    }
    let spec = Spec {
        format: job.settings.format,
        depth: job.settings.depth_for_format(),
        channels: job.settings.channels,
        rate: job.rate,
        dither: job.settings.dithers(),
        seed: 0,
        bitrate: job.settings.bitrate,
    };
    let through = job.settings.through_master;
    // Normalized files are written as float first, then brought to the target from there.
    let normalizing = job.settings.normalize != super::Normalize::Off;
    let float_spec = Spec { format: super::Format::Wav, depth: super::Depth::Float32, dither: false, ..spec };
    let mut done = vec![false; job.files.len()];
    for (n, file) in job.files.iter().enumerate() {
        if std::mem::replace(&mut done[n], true) {
            continue;
        }
        progress.file.store(n, Relaxed);
        let result = |outcome| FileResult::not_written(file.name.clone(), file.path.clone(), outcome);
        if progress.cancelled() {
            report(n, result(Outcome::Cancelled));
            continue;
        }
        if let Some(why) = spoiled().filter(|_| !matches!(file.kind, FileKind::Midi { .. })) {
            report(n, result(Outcome::Failed(why)));
            continue;
        }
        if let FileKind::Midi { title } = &file.kind {
            report(n, write_midi(job, file, title));
            continue;
        }
        let Some(out) = output(plan, file.source) else {
            report(n, result(Outcome::Failed("the track is gone".into())));
            continue;
        };
        // What shares this pass: the files after it of the same range that hear the mix.
        let mut pass =
            Pass { from: file.from, to: file.to, route: &file.route, tap: Tap::MASTER, stems: Vec::new(), files: Vec::new() };
        match out {
            Some(track) if through => {
                pass.tap = Tap { track: Some(track), master: true };
                pass.files.push(n);
            }
            _ => {
                let joins = |f: &Planned| {
                    let range = f.from.to_bits() == file.from.to_bits() && f.to.to_bits() == file.to.to_bits();
                    // A stem without its fx cannot share a pass with the master, which hears them.
                    let alike = job.settings.stem_fx || output(plan, f.source).map(|o| o.is_none()) == Some(out.is_none());
                    let mix = alike
                        && match output(plan, f.source) {
                            Some(None) => true,
                            Some(Some(_)) => !through,
                            None => false,
                        };
                    range && f.route == file.route && mix && !matches!(f.kind, FileKind::Midi { .. })
                };
                let shared: Vec<usize> = (n + 1..job.files.len()).filter(|&m| !done[m] && joins(&job.files[m])).collect();
                // The master's fx run only for a pass that writes the master.
                pass.tap.master = false;
                for m in std::iter::once(n).chain(shared) {
                    done[m] = true;
                    match output(plan, job.files[m].source).flatten() {
                        None => pass.tap.master = true,
                        Some(track) if !pass.stems.contains(&track) => pass.stems.push(track),
                        Some(_) => {}
                    }
                    pass.files.push(m);
                }
            }
        }
        // A pass of stems without their fx runs the dry plan, whose latencies are its own.
        let dry_pass = plan.dry.is_some() && out.is_some();
        let plan = match &plan.dry {
            Some(dry) if dry_pass => dry,
            _ => plan,
        };
        // Each file's own: where its sound is, and how much of the pass comes before it.
        let mut members = Vec::new();
        for &m in &pass.files {
            let file = &job.files[m];
            if let Some(folder) = file.path.parent()
                && let Err(e) = std::fs::create_dir_all(folder)
            {
                let outcome = Outcome::Failed(format!("{}: {e}", folder.display()));
                report(m, FileResult::not_written(file.name.clone(), file.path.clone(), outcome));
                continue;
            }
            let (sound, latency) = match output(plan, file.source).flatten() {
                Some(track) if through => (Sound::Mix, plan.tracks[track].out_latency + plan.master_latency),
                Some(track) => {
                    (Sound::Stem(pass.stems.iter().position(|s| *s == track).unwrap_or(0)), plan.tracks[track].out_latency)
                }
                None => (Sound::Mix, plan.latency),
            };
            members.push(Member {
                n: m,
                sound,
                skip: latency,
                part: if normalizing { float_part(&file.path) } else { partial(&file.path) },
                spec: if normalizing { float_spec } else { Spec { seed: file.seed(), ..spec } },
            });
        }
        let len = lengths[n];
        let processor = match dry.as_mut().filter(|_| dry_pass) {
            Some(dry) => &mut dry.0,
            None => &mut wet,
        };
        processor.start_render_stems(pass.from, pass.to, pass.tap, &pass.stems);
        processor.start_route(pass.route);
        processor.warm(WARM, BLOCK);
        let mut ended = render_pass(processor, &members, len, job.rate, progress, &spoiled);
        // Normalized: each file's gain, or one for the pass, then the file made from its float.
        let mut gains = vec![None; ended.len()];
        if normalizing {
            let target = job.settings.normalize;
            let each: Vec<Option<f64>> = ended.iter().map(|(_, o)| o.as_ref().ok().and_then(|r| target.gain(*r))).collect();
            let shared = each.iter().flatten().copied().reduce(f64::min);
            gains = if job.settings.normalize_each { each } else { each.iter().map(|g| g.and(shared)).collect() };
            progress.normalizing.store(true, Relaxed);
            for ((m, outcome), gain) in ended.iter_mut().zip(&gains) {
                let file = &job.files[*m];
                if outcome.is_ok() {
                    let spec = Spec { seed: file.seed(), ..spec };
                    *outcome = rescale(&float_part(&file.path), &partial(&file.path), spec, gain.unwrap_or(0.0), progress);
                }
                let _ = std::fs::remove_file(float_part(&file.path));
            }
            progress.normalizing.store(false, Relaxed);
        }
        for ((m, outcome), gain) in ended.into_iter().zip(gains) {
            let file = &job.files[m];
            let part = partial(&file.path);
            let outcome = match outcome {
                Ok(reading) => match settle(&part, &file.path, &file.base) {
                    Ok(path) => {
                        let name = path.file_name().map_or_else(|| file.name.clone(), |n| n.to_string_lossy().into_owned());
                        let wave = progress.wave(m).map(|w| w.scaled(gain.unwrap_or(0.0)));
                        if let (Some(wave), Ok(mut waves)) = (&wave, progress.waves.lock()) {
                            waves[m] = Some(wave.clone());
                        }
                        report(m, FileResult { name, path, outcome: Outcome::Wrote, reading: Some(reading), wave, gain });
                        continue;
                    }
                    Err(e) => Outcome::Failed(format!("{}: {e}", file.path.display())),
                },
                Err(outcome) => outcome,
            };
            let _ = std::fs::remove_file(&part);
            report(m, FileResult::not_written(file.name.clone(), file.path.clone(), outcome));
        }
    }
    let _ = progress.ended.set(std::time::Instant::now());
}

/// Where a normalized file is rendered to as float, beside where it goes, hidden.
fn float_part(path: &Path) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!(".{name}.float.part"))
}

/// Writes `to` with `spec` from the float WAV at `from`, `db` louder: the second step of a
/// normalized file. No plug-in runs; only the gain, the dither and the encoder.
fn rescale(from: &Path, to: &Path, spec: Spec, db: f64, progress: &Progress) -> Result<Reading, Outcome> {
    let failed = |e: &dyn std::fmt::Display| Outcome::Failed(format!("{}: {e}", from.display()));
    let mut reader = hound::WavReader::open(from).map_err(|e| failed(&e))?;
    let channels = reader.spec().channels as usize;
    let gain = moody_dsp::db_to_gain(db);
    let mut samples = reader.samples::<f32>();
    let mut feed = |l: &mut [f32], r: &mut [f32]| -> Option<usize> {
        if progress.cancelled() {
            return None;
        }
        let mut n = 0;
        while n < l.len() {
            let Some(Ok(a)) = samples.next() else { break };
            let b = if channels > 1 { samples.next().and_then(Result::ok).unwrap_or(a) } else { a };
            (l[n], r[n]) = (a * gain, b * gain);
            n += 1;
        }
        Some(n)
    };
    match encode::write(to, spec, &mut feed) {
        Ok(Some(reading)) => Ok(reading),
        Ok(None) => Err(Outcome::Cancelled),
        Err(why) => Err(Outcome::Failed(why)),
    }
}

/// Where a file's sound comes from in the plan: `Some(None)` the mix, `Some(Some(index))` a
/// track by its place; none when the track is gone.
fn output(plan: &Plan, source: Source) -> Option<Option<usize>> {
    match source {
        Source::Master => Some(None),
        Source::Track(id) => plan.tracks.iter().position(|t| t.id == id).map(Some),
    }
}

/// One pass of the graph over a range, and the files it writes.
struct Pass<'a> {
    from: f64,
    to: f64,
    /// The stretches it plays one after another, when it is an arrangement's.
    route: &'a [(f64, f64)],
    tap: Tap,
    /// The tracks whose stems are kept beside the mix.
    stems: Vec<usize>,
    files: Vec<usize>,
}

/// What a file of a pass is written from.
#[derive(Clone, Copy)]
enum Sound {
    /// What the processor gives: the master, or the tapped track through the master.
    Mix,
    /// The stem kept at this place.
    Stem(usize),
}

struct Member {
    n: usize,
    sound: Sound,
    /// Frames of the pass before the file starts: the latency of its way out.
    skip: usize,
    /// Where it is written until it is whole.
    part: PathBuf,
    spec: Spec,
}

/// What goes to a file's writer: frames, or the end.
enum Piece {
    Frames(Vec<f32>, Vec<f32>),
    End,
}

/// Runs the graph over `len` frames past the latest of the files' starts, each file written
/// on a thread of its own as it comes. How each ended: how loud it is, or why it was not
/// written; the file is under its hidden name.
fn render_pass(
    processor: &mut Processor,
    members: &[Member],
    len: usize,
    rate: u32,
    progress: &Progress,
    spoiled: &dyn Fn() -> Option<String>,
) -> Vec<(usize, Result<Reading, Outcome>)> {
    let total = members.iter().map(|m| m.skip).max().unwrap_or(0) + len;
    if let Ok(mut waves) = progress.waves.lock() {
        for member in members {
            if let Some(w) = waves.get_mut(member.n) {
                *w = Some(Wave::new(len as f64 / rate as f64));
            }
        }
    }
    std::thread::scope(|scope| {
        let mut writers = Vec::new();
        for member in members {
            // A few blocks ahead at most: an encoder that falls behind holds the pass up.
            let (tx, rx) = std::sync::mpsc::sync_channel::<Piece>(16);
            let writer = scope.spawn(move || {
                let (mut have, mut at, mut ended) = ((Vec::new(), Vec::new()), 0, false);
                let mut feed = |l: &mut [f32], r: &mut [f32]| -> Option<usize> {
                    let mut done = 0;
                    while done < l.len() && !ended {
                        if at == have.0.len() {
                            match rx.recv() {
                                Ok(Piece::Frames(a, b)) => (have, at) = ((a, b), 0),
                                Ok(Piece::End) => ended = true,
                                Err(_) => return None,
                            }
                            continue;
                        }
                        let k = (have.0.len() - at).min(l.len() - done);
                        l[done..done + k].copy_from_slice(&have.0[at..at + k]);
                        r[done..done + k].copy_from_slice(&have.1[at..at + k]);
                        (at, done) = (at + k, done + k);
                    }
                    Some(done)
                };
                encode::write(&member.part, member.spec, &mut feed)
            });
            writers.push((tx, writer));
        }
        let (mut bl, mut br) = ([0.0f32; BLOCK], [0.0f32; BLOCK]);
        let mut stopped = None;
        let mut at = 0;
        while at < total {
            if progress.cancelled() {
                stopped = Some(Outcome::Cancelled);
                break;
            }
            // A block ends where an arrangement jumps, so that the jump is on the frame.
            let n = processor.until_turn(BLOCK);
            processor.render_block(&mut bl[..n], &mut br[..n]);
            if let Some(why) = spoiled() {
                // A cancel wins: it ends the helpers, which leaves a gap too.
                stopped = Some(if progress.cancelled() { Outcome::Cancelled } else { Outcome::Failed(why) });
                break;
            }
            for (member, (tx, _)) in members.iter().zip(&writers) {
                // The part of this block that is the file's.
                let (from, to) = (at.max(member.skip), (at + n).min(member.skip + len));
                if from >= to {
                    continue;
                }
                let (l, r) = match member.sound {
                    Sound::Mix => (&bl[..n], &br[..n]),
                    Sound::Stem(k) => processor.stem(k, n),
                };
                let (l, r) = (l[from - at..to - at].to_vec(), r[from - at..to - at].to_vec());
                gather(progress, member, len, from - member.skip, &l, &r);
                // A writer that stopped has said why; the others go on.
                if tx.send(Piece::Frames(l, r)).is_ok() {
                    progress.frames.fetch_add((to - from) as u64, Relaxed);
                }
            }
            at += n;
        }
        let mut ended = Vec::new();
        for (member, (tx, writer)) in members.iter().zip(writers) {
            if stopped.is_none() {
                let _ = tx.send(Piece::End);
            }
            drop(tx);
            let written = writer.join().unwrap_or_else(|_| Err("its writer failed".into()));
            // A cancel or a gap wins over what the writer made of being cut short.
            let outcome = match (written, &stopped) {
                (_, Some(outcome)) => Err(outcome.clone()),
                (Ok(Some(reading)), None) => Ok(reading),
                (Ok(None), None) => Err(Outcome::Cancelled),
                (Err(why), None) => Err(Outcome::Failed(why)),
            };
            ended.push((member.n, outcome));
        }
        ended
    })
}
/// Adds frames `l` and `r` of a member, the first at `at` in its file of `len`, to its
/// waveform: a column holds the highest of its frames.
fn gather(progress: &Progress, member: &Member, len: usize, at: usize, l: &[f32], r: &[f32]) {
    let Ok(mut waves) = progress.waves.lock() else { return };
    let Some(Some(wave)) = waves.get_mut(member.n) else { return };
    let mono = member.spec.channels == super::Channels::Mono;
    let mut i = 0;
    while i < l.len() {
        let column = ((at + i) * COLUMNS / len.max(1)).min(COLUMNS - 1);
        // The frames of this column within the slice.
        let next = (((column + 1) * len).div_ceil(COLUMNS)).saturating_sub(at).clamp(i + 1, l.len());
        let peak = l[i..next].iter().zip(&r[i..next]).fold(0.0f32, |m, (a, b)| match mono {
            true => m.max((0.5 * (a + b)).abs()),
            false => m.max(a.abs()).max(b.abs()),
        });
        wave.columns[column] = wave.columns[column].max(peak);
        i = next;
    }
    wave.reached = ((at + l.len()) as f64 / len.max(1) as f64).min(1.0);
}

/// Writes a `.mid` of `file` (N-6): what its source's MIDI tracks play over its range, as a
/// render's files are written, under a hidden name first.
fn write_midi(job: &Job, file: &Planned, title: &str) -> FileResult {
    let failed = |why: String| FileResult::not_written(file.name.clone(), file.path.clone(), Outcome::Failed(why));
    let project = &job.project;
    let tracks = super::midifile::tracks_of(project, file.source);
    if tracks.is_empty() {
        return failed("no MIDI to write".into());
    }
    let song = match file.route.is_empty() {
        true => super::midifile::song(project, &tracks, title, file.from, file.to),
        false => super::midifile::song_of_route(project, &tracks, title, &file.route),
    };
    let bytes = song.to_bytes();
    if let Some(folder) = file.path.parent()
        && let Err(e) = std::fs::create_dir_all(folder)
    {
        return failed(format!("{}: {e}", folder.display()));
    }
    let part = partial(&file.path);
    let settled = std::fs::write(&part, &bytes).and_then(|()| settle(&part, &file.path, &file.base));
    match settled {
        Ok(path) => {
            let name = path.file_name().map_or_else(|| file.name.clone(), |n| n.to_string_lossy().into_owned());
            FileResult { name, path, outcome: Outcome::Wrote, reading: None, wave: None, gain: None }
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            failed(format!("{}: {e}", file.path.display()))
        }
    }
}

/// A job running on a thread of its own.
pub struct Running {
    progress: Arc<Progress>,
    results: Receiver<(usize, FileResult)>,
    thread: Option<JoinHandle<()>>,
    /// Kept here so that the plan, and with it any plug-in instance in it, goes on the
    /// thread that made it, once the render has let go of it.
    plan: Option<Arc<Plan>>,
}

impl Running {
    /// Starts rendering `job` from `plan` on a thread of its own, its blocks checked with
    /// `watch` (see `Watch`).
    pub fn spawn(job: Job, plan: Plan, watch: Vec<Watch>) -> Running {
        let plan = Arc::new(plan);
        let progress = Arc::new(Progress::default());
        let (tx, results) = channel();
        let thread = {
            let (plan, progress) = (plan.clone(), progress.clone());
            std::thread::Builder::new().name("moody-render".into()).spawn(move || {
                lower_priority();
                run(&job, &plan, &progress, &watch, |n, result| {
                    let _ = tx.send((n, result));
                });
            })
        };
        let thread = match thread {
            Ok(thread) => Some(thread),
            Err(e) => {
                eprintln!("moody: no thread to render on: {e}");
                None
            }
        };
        Running { progress, results, thread, plan: Some(plan) }
    }

    pub fn progress(&self) -> &Progress {
        &self.progress
    }

    pub fn cancel(&self) {
        self.progress.cancel();
    }

    /// The files that ended since the last call, by their place in the job.
    pub fn poll(&mut self) -> Vec<(usize, FileResult)> {
        self.results.try_iter().collect()
    }

    /// Whether the thread is done: every file has ended, and `poll` has the last of them.
    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(|t| t.is_finished())
    }

    /// Waits for the thread, then lets go of the plan here.
    pub fn wait(&mut self) -> Vec<(usize, FileResult)> {
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        self.plan = None;
        self.poll()
    }
}

impl Drop for Running {
    /// A job let go of before it is done stops, and its plan goes here.
    fn drop(&mut self) {
        self.cancel();
        self.wait();
    }
}

/// Below the window and far below the audio, whose thread the system runs in real time;
/// but not in the background: someone waits for a render. On Apple silicon the utility
/// class keeps a thread to the efficiency cores, at a fraction of a performance core's
/// speed, and the render's workers and helpers with it (`render_class`).
fn lower_priority() {
    #[cfg(target_os = "macos")]
    // SAFETY: sets the class of the calling thread only.
    unsafe {
        libc::pthread_set_qos_class_self_np(render_class(), 0);
    }
}

/// The class a render's threads run in: user-initiated, or utility when
/// `MOODY_RENDER_QOS=utility` (to compare).
#[cfg(target_os = "macos")]
pub fn render_class() -> libc::qos_class_t {
    match std::env::var("MOODY_RENDER_QOS").as_deref() {
        Ok("utility") => libc::qos_class_t::QOS_CLASS_UTILITY,
        _ => libc::qos_class_t::QOS_CLASS_USER_INITIATED,
    }
}
