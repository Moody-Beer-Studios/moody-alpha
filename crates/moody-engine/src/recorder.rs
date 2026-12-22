//! Recording. The input callback pushes samples into a ring; a worker thread writes them
//! to WAV files and works out where on the timeline they belong (ARCHITECTURE §7).
//!
//! Placement uses the buffers' timestamps, not arrival times. The output callback reports
//! "the buffer stamped S starts at transport position P". A sound in that buffer comes back
//! in the input buffer stamped S + round trip, so the first frame of an input buffer stamped
//! T belongs at the position the output had at T − round trip. The round trip is the two
//! device latencies (`device.rs`) unless a measured one is given. On macOS a stamp is when
//! the device plays or took the buffer, so neither depends on the buffer size.

use crate::Error;
use crate::capture::{Capture, CaptureSpec, Piece};
use crate::monitor::MonitorOut;
use std::collections::VecDeque;
use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

/// Sent by the output callback: the buffer handed over at `at_ns` starts at transport
/// position `pos`. `latency_ns` is the output device's own latency, without the buffer.
#[derive(Clone, Copy, Debug)]
pub struct Sync {
    pub at_ns: u64,
    pub latency_ns: u64,
    pub pos: f64,
    pub playing: bool,
    /// The loop went round to `pos` here: where the transport had got to.
    pub looped: Option<f64>,
}

/// One input buffer, as the worker hears of it.
struct Chunk {
    at_ns: u64,
    latency_ns: u64,
    frames: u32,
    /// Frames that were thrown away before this buffer because the ring was full.
    lost: u32,
}

/// The input callback's end: where captured audio goes in.
pub struct Feed {
    samples: rtrb::Producer<f32>,
    chunks: rtrb::Producer<Chunk>,
    channels: usize,
    lost: u32,
    peak: Arc<AtomicU32>,
    /// One per input channel.
    peaks: Arc<[AtomicU32]>,
    /// Where the output hears the input from, when it is monitored (R-8).
    monitor: Option<MonitorOut>,
}

impl Feed {
    /// Hands over one input buffer, taken by the device at `at_ns`. `latency_ns` is the
    /// input device's own latency, without the buffer. Real-time safe.
    pub fn push(&mut self, interleaved: &[f32], at_ns: u64, latency_ns: u64) {
        let frames = interleaved.len() / self.channels;
        let samples = &interleaved[..frames * self.channels];
        if let Some(monitor) = &mut self.monitor {
            monitor.push(samples);
        }
        if self.samples.slots() < samples.len() || self.chunks.is_full() {
            self.lost = self.lost.saturating_add(frames as u32);
            return;
        }
        let mut peak = 0.0f32;
        for s in samples {
            peak = peak.max(s.abs());
            let _ = self.samples.push(*s);
        }
        let _ = self.chunks.push(Chunk { at_ns, latency_ns, frames: frames as u32, lost: std::mem::take(&mut self.lost) });
        raise(&self.peak, peak);
        for (c, slot) in self.peaks.iter().enumerate() {
            raise(slot, samples.iter().skip(c).step_by(self.channels).fold(0.0f32, |m, s| m.max(s.abs())));
        }
    }
}

impl Feed {
    /// Hands every buffer to the output as well, to be monitored.
    pub(crate) fn tap(&mut self, monitor: MonitorOut) {
        self.monitor = Some(monitor);
    }
}

fn raise(slot: &AtomicU32, peak: f32) {
    if peak > f32::from_bits(slot.load(Relaxed)) {
        slot.store(peak.to_bits(), Relaxed);
    }
}

/// Peaks per second in a live take's waveform: the finest level of the waveform overviews
/// (`moody_analysis::Peaks`), so a take being recorded is drawn as it will be once done.
pub const LIVE_BINS_PER_SECOND: f64 = 1000.0;

/// What a recording in progress has written to one of its files so far, for drawing it as
/// it grows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiveTake {
    /// Which recording this is; it changes when another one starts, so the caller knows to
    /// drop the bins it has.
    pub recording: u64,
    /// The transport position of the first frame, once it is known.
    pub start: Option<f64>,
    /// Where the loop went round so far, as `Take::passes`.
    pub passes: Vec<(u64, f64)>,
    pub rate: u32,
    /// Frames written so far.
    pub frames: u64,
    /// The index of the first bin in `channels`, as asked for.
    pub first: usize,
    /// Per channel of the take, (min, max) of each bin from `first` on. Bin i covers frames
    /// ⌊i·rate/LIVE_BINS_PER_SECOND⌋ up to the next bin's first, and always includes 0,
    /// as `Peaks` does. Only whole bins are listed.
    pub channels: Vec<Vec<(f32, f32)>>,
}

/// The live takes as the worker leaves them for the window.
#[derive(Default)]
struct Live {
    recording: u64,
    start: Option<f64>,
    passes: Vec<(u64, f64)>,
    rate: u32,
    frames: u64,
    /// Per take, per channel, every whole bin.
    takes: Vec<Vec<Vec<(f32, f32)>>>,
}

/// Bins the worker is filling, before they are handed to `Live`.
struct Binner {
    per_bin: f64,
    /// Bins finished.
    done: usize,
    /// The first frame of the next bin.
    edge: u64,
    /// The bin being filled, for every channel of every take, in order.
    open: Vec<(f32, f32)>,
    /// Finished bins not yet handed over, laid out as `open` is, bin after bin.
    ready: Vec<(f32, f32)>,
}

impl Binner {
    fn new(rate: u32, channels: usize) -> Self {
        let per_bin = rate as f64 / LIVE_BINS_PER_SECOND;
        Self { per_bin, done: 0, edge: per_bin as u64, open: vec![(0.0, 0.0); channels], ready: Vec::new() }
    }

    /// Takes frame number `at` in; `values` gives its sample for each slot of `open`.
    fn frame(&mut self, at: u64, values: impl Iterator<Item = f32>) {
        while at >= self.edge {
            self.ready.extend_from_slice(&self.open);
            self.open.fill((0.0, 0.0));
            self.done += 1;
            self.edge = ((self.done + 1) as f64 * self.per_bin) as u64;
        }
        for (slot, v) in self.open.iter_mut().zip(values) {
            *slot = (slot.0.min(v), slot.1.max(v));
        }
    }
}

/// A file to record: `count` input channels starting at `first` (counted from 0).
#[derive(Clone, Debug, PartialEq)]
pub struct TakeSpec {
    pub path: PathBuf,
    pub first: u16,
    pub count: u16,
}

/// A finished recording.
#[derive(Clone, Debug, PartialEq)]
pub struct Take {
    pub path: PathBuf,
    pub rate: u32,
    pub channels: u16,
    pub frames: u64,
    /// The transport position of the first frame, when the transport ran while recording.
    pub start: Option<f64>,
    /// Where a loop went round while recording (R-6): from this frame of the file on, the
    /// transport was at this position again. Each begins a pass; empty without a loop.
    pub passes: Vec<(u64, f64)>,
    /// The round trip that was compensated for, seconds.
    pub round_trip: f64,
    /// Frames replaced by silence because the disk could not keep up.
    pub lost: u64,
    /// The highest level in the file, linear: what the input gave, as the meter showed it.
    pub peak: f32,
}

enum Msg {
    Open {
        samples: rtrb::Consumer<f32>,
        chunks: rtrb::Consumer<Chunk>,
        rate: u32,
        channels: u16,
    },
    Close,
    Start {
        takes: Vec<TakeSpec>,
        round_trip: Option<f64>,
    },
    Stop(mpsc::Sender<Vec<Result<Take, Error>>>),
    /// Answered once everything that had arrived has been taken in.
    Pump(mpsc::Sender<()>),
    /// Keep this much of these tracks' input for capture (R-7).
    Capture {
        secs: f64,
        specs: Vec<CaptureSpec>,
        round_trip: Option<f64>,
    },
    /// Hand out what capture holds.
    TakeCapture(mpsc::Sender<Vec<Piece>>),
    /// Where the window's playhead is.
    Playhead(f64),
}

struct Line {
    samples: rtrb::Consumer<f32>,
    chunks: rtrb::Consumer<Chunk>,
    rate: u32,
    channels: u16,
}

struct Writing {
    spec: TakeSpec,
    /// Whether the input has the channels asked for.
    fits: bool,
    writer: Result<hound::WavWriter<BufWriter<File>>, Error>,
    peak: f32,
}

impl Writing {
    fn write(&mut self, samples: impl Iterator<Item = f32>) {
        let Ok(writer) = &mut self.writer else { return };
        for s in samples {
            self.peak = self.peak.max(s.abs());
            if let Err(e) = writer.write_sample(s) {
                self.writer = Err(Error(format!("{}: {e}", self.spec.path.display())));
                return;
            }
        }
    }
}

/// One recording in progress.
struct Job {
    takes: Vec<Writing>,
    rate: u32,
    channels: u16,
    frames: u64,
    lost: u64,
    unflushed: u64,
    round_trip: Option<f64>,
    used_round_trip: f64,
    /// What each of the first buffers says the position of frame 0 is.
    estimates: Vec<f64>,
    /// When the first buffer was taken, on the device's clock.
    began_ns: Option<u64>,
    /// The loop's wraps whose place in the file is not yet reached, and those that are.
    wraps: VecDeque<Sync>,
    passes: Vec<(u64, f64)>,
    /// When the first wrap left the output: no buffer after it says where frame 0 is.
    wrapped_ns: Option<u64>,
    bins: Binner,
    live: Arc<Mutex<Live>>,
}

impl Job {
    fn new(takes: Vec<TakeSpec>, round_trip: Option<f64>, line: Option<&Line>, live: Arc<Mutex<Live>>) -> Self {
        let (rate, channels) = line.map_or((0, 0), |l| (l.rate, l.channels));
        let takes: Vec<Writing> = takes
            .into_iter()
            .map(|spec| {
                let writer = if line.is_none() {
                    Err(Error("there is no audio input".into()))
                } else if spec.count == 0 || spec.first + spec.count > channels {
                    Err(Error(format!("the input has {channels} channels; there is no channel {}", spec.first + spec.count)))
                } else {
                    let wav = hound::WavSpec {
                        channels: spec.count,
                        sample_rate: rate,
                        bits_per_sample: 32,
                        sample_format: hound::SampleFormat::Float,
                    };
                    hound::WavWriter::create(&spec.path, wav).map_err(|e| Error(format!("{}: {e}", spec.path.display())))
                };
                Writing { fits: writer.is_ok(), spec, writer, peak: 0.0 }
            })
            .collect();
        let width = |t: &Writing| if t.fits { t.spec.count as usize } else { 0 };
        {
            let mut live = lock(&live);
            *live = Live {
                recording: live.recording + 1,
                start: None,
                passes: Vec::new(),
                rate,
                frames: 0,
                takes: takes.iter().map(|t| vec![Vec::new(); width(t)]).collect(),
            };
        }
        let bins = Binner::new(rate, takes.iter().map(width).sum());
        Self {
            takes,
            rate,
            channels,
            frames: 0,
            lost: 0,
            unflushed: 0,
            round_trip,
            used_round_trip: round_trip.unwrap_or(0.0),
            estimates: Vec::new(),
            began_ns: None,
            wraps: VecDeque::new(),
            passes: Vec::new(),
            wrapped_ns: None,
            bins,
            live,
        }
    }

    /// The loop went round: kept until the input that heard it comes in.
    fn looped(&mut self, sync: Sync) {
        self.wrapped_ns.get_or_insert(sync.at_ns);
        self.wraps.push_back(sync);
    }

    /// Places the wraps that were heard up to the end of `chunk`. A pass is as many
    /// frames as the output played of it, so every pass after the first is placed to the
    /// frame; the first by where frame 0 is taken to be.
    fn place_wraps(&mut self, chunk: &Chunk) {
        let began = *self.began_ns.get_or_insert(chunk.at_ns) as f64;
        let rate = self.rate as f64;
        let end = chunk.at_ns as f64 + chunk.frames as f64 * 1e9 / rate;
        while let Some(wrap) = self.wraps.front().copied() {
            let heard = wrap.at_ns as f64 + self.round_trip.unwrap_or((wrap.latency_ns + chunk.latency_ns) as f64 / 1e9) * 1e9;
            if heard >= end {
                break;
            }
            self.wraps.pop_front();
            // One that was played before the recording began is none of its passes.
            let Some(reached) = wrap.looped.filter(|_| heard >= began) else { continue };
            let by_clock = self.frames as f64 + (heard - chunk.at_ns as f64) * rate / 1e9;
            let frame = match (self.passes.last(), self.start()) {
                (Some((frame, pos)), _) => *frame as f64 + (reached - pos) * rate,
                (None, Some(start)) => (reached - start) * rate,
                (None, None) => by_clock,
            };
            self.passes.push((frame.round().max(0.0) as u64, wrap.pos));
        }
    }

    /// Where frame 0 belongs: the median of the estimates.
    fn start(&self) -> Option<f64> {
        let mut sorted = self.estimates.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        sorted.get(sorted.len() / 2).copied()
    }

    /// Adds `samples` (interleaved input, or silence when `None`) to the live waveforms.
    fn bin(&mut self, frames: u64, samples: Option<&[f32]>) {
        let channels = self.channels as usize;
        let Self { takes, bins, .. } = self;
        for j in 0..frames {
            let frame = samples.map(|s| &s[j as usize * channels..(j as usize + 1) * channels]);
            let values = takes.iter().filter(|t| t.fits).flat_map(|t| {
                let (first, count) = (t.spec.first as usize, t.spec.count as usize);
                (first..first + count).map(move |c| frame.map_or(0.0, |f| f[c]))
            });
            bins.frame(self.frames + j, values);
        }
    }

    /// Hands the finished bins and the placement to the window.
    fn publish(&mut self, new_estimate: bool) {
        let start = if new_estimate { Some(self.start()) } else { None };
        let mut live = lock(&self.live);
        if let Some(start) = start {
            live.start = start;
        }
        if live.passes.len() != self.passes.len() {
            live.passes.clone_from(&self.passes);
        }
        live.frames = self.frames;
        let width = self.bins.open.len();
        if width > 0 {
            for bin in self.bins.ready.chunks_exact(width) {
                let mut values = bin.iter();
                for channel in live.takes.iter_mut().flatten() {
                    channel.extend(values.next());
                }
            }
        }
        self.bins.ready.clear();
    }

    fn write(&mut self, chunk: &Chunk, samples: &[f32], syncs: &VecDeque<Sync>) {
        if chunk.lost > 0 {
            // Keep later audio in its place.
            for take in &mut self.takes {
                let n = chunk.lost as usize * take.spec.count as usize;
                take.write(std::iter::repeat_n(0.0, n));
            }
            self.bin(chunk.lost as u64, None);
            self.frames += chunk.lost as u64;
            self.lost += chunk.lost as u64;
        }
        self.place_wraps(chunk);
        let estimates = self.estimates.len();
        if self.estimates.len() < 512 && self.passes.is_empty() {
            let at = chunk.at_ns as f64;
            let target = |s: &Sync| at - self.round_trip.unwrap_or((s.latency_ns + chunk.latency_ns) as f64 / 1e9) * 1e9;
            let far = |s: &Sync| (s.at_ns as f64 - target(s)).abs();
            let before_wrap = |s: &&Sync| self.wrapped_ns.is_none_or(|w| s.at_ns < w);
            let nearest = syncs.iter().filter(|s| s.playing).filter(before_wrap).min_by(|a, b| far(a).total_cmp(&far(b)));
            if let Some(s) = nearest.filter(|s| far(s) < 1e8) {
                self.used_round_trip = (at - target(s)) / 1e9;
                self.estimates.push(s.pos + (target(s) - s.at_ns as f64) / 1e9 - self.frames as f64 / self.rate as f64);
            }
        }
        let channels = self.channels as usize;
        for take in &mut self.takes {
            let (first, count) = (take.spec.first as usize, take.spec.count as usize);
            take.write(samples.chunks_exact(channels).flat_map(|frame| frame[first..first + count].iter().copied()));
        }
        self.bin(chunk.frames as u64, Some(samples));
        self.frames += chunk.frames as u64;
        self.publish(self.estimates.len() != estimates || !self.passes.is_empty());
        self.unflushed += chunk.frames as u64;
        // Bring the headers up to date about once a second, so a crash loses no more.
        if self.unflushed >= self.rate as u64 {
            self.unflushed = 0;
            for take in &mut self.takes {
                if let Ok(writer) = &mut take.writer
                    && let Err(e) = writer.flush()
                {
                    take.writer = Err(Error(format!("{}: {e}", take.spec.path.display())));
                }
            }
        }
    }

    fn finish(self) -> Vec<Result<Take, Error>> {
        let start = self.start();
        let mut live = lock(&self.live);
        *live = Live { recording: live.recording, ..Live::default() };
        drop(live);
        let (rate, frames, lost, round_trip) = (self.rate, self.frames, self.lost, self.used_round_trip);
        let passes = self.passes;
        let done = |take: Writing| {
            let Writing { spec, writer, peak, .. } = take;
            writer?.finalize().map_err(|e| Error(format!("{}: {e}", spec.path.display())))?;
            Ok(Take {
                path: spec.path,
                rate,
                channels: spec.count,
                frames,
                start,
                passes: passes.clone(),
                round_trip,
                lost,
                peak,
            })
        };
        self.takes.into_iter().map(done).collect()
    }
}

struct Worker {
    syncs: rtrb::Consumer<Sync>,
    recent: VecDeque<Sync>,
    line: Option<Line>,
    job: Option<Job>,
    scratch: Vec<f32>,
    live: Arc<Mutex<Live>>,
    capture: Capture,
}

/// A poisoned lock only means a panic elsewhere; the data is still good to draw.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Worker {
    /// Moves everything that has arrived out of the rings.
    fn pump(&mut self) {
        while let Ok(sync) = self.syncs.pop() {
            if let Some(job) = self.job.as_mut().filter(|_| sync.looped.is_some()) {
                job.looped(sync);
            }
            if self.recent.len() == 512 {
                self.recent.pop_front();
            }
            self.recent.push_back(sync);
        }
        let Some(line) = &mut self.line else { return };
        while let Ok(chunk) = line.chunks.pop() {
            self.scratch.clear();
            // The samples of a buffer are pushed before its chunk, so they are all there.
            if let Ok(read) = line.samples.read_chunk(chunk.frames as usize * line.channels as usize) {
                let (a, b) = read.as_slices();
                self.scratch.extend_from_slice(a);
                self.scratch.extend_from_slice(b);
                read.commit_all();
            }
            // A recording does not carry on across a change of input format.
            let job = self.job.as_mut().filter(|j| j.rate == line.rate && j.channels == line.channels);
            let recording = job.is_some();
            if let Some(job) = job {
                job.write(&chunk, &self.scratch, &self.recent);
            }
            self.capture.take(chunk.lost, &self.scratch, chunk.at_ns, chunk.latency_ns, &self.recent, recording);
        }
    }

    fn run(mut self, ctl: mpsc::Receiver<Msg>) {
        loop {
            // With no input open there is nothing to poll for.
            let msg = if self.line.is_some() {
                match ctl.recv_timeout(Duration::from_millis(5)) {
                    Ok(msg) => Some(msg),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            } else {
                match ctl.recv() {
                    Ok(msg) => Some(msg),
                    Err(_) => break,
                }
            };
            self.pump();
            match msg {
                Some(Msg::Open { samples, chunks, rate, channels }) => {
                    self.capture.open(rate, channels);
                    self.line = Some(Line { samples, chunks, rate, channels })
                }
                Some(Msg::Close) => {
                    self.capture.close();
                    self.line = None
                }
                Some(Msg::Capture { secs, specs, round_trip }) => self.capture.set(secs, specs, round_trip),
                Some(Msg::Playhead(secs)) => self.capture.playhead = Some(secs),
                Some(Msg::TakeCapture(reply)) => {
                    let _ = reply.send(self.capture.capture());
                }
                Some(Msg::Start { takes, round_trip }) => {
                    self.job = Some(Job::new(takes, round_trip, self.line.as_ref(), self.live.clone()))
                }
                Some(Msg::Stop(reply)) => {
                    let _ = reply.send(self.job.take().map(Job::finish).unwrap_or_default());
                }
                Some(Msg::Pump(reply)) => {
                    let _ = reply.send(());
                }
                None => {}
            }
        }
        // The app is going away: leave whole files behind.
        if let Some(job) = self.job.take() {
            job.finish();
        }
    }
}

/// The handle to the worker thread.
pub struct Recorder {
    ctl: mpsc::Sender<Msg>,
    peak: Arc<AtomicU32>,
    /// The per-channel peaks of the input opened last.
    peaks: Mutex<Arc<[AtomicU32]>>,
    live: Arc<Mutex<Live>>,
    /// Seconds capture holds, as f64 bits.
    held: Arc<AtomicU64>,
}

impl Recorder {
    /// Starts the worker. `syncs` is the processor's report of where the transport is
    /// (`Control::syncs`).
    pub fn spawn(syncs: rtrb::Consumer<Sync>) -> Self {
        let (ctl, inbox) = mpsc::channel();
        let live = Arc::new(Mutex::new(Live::default()));
        let held = Arc::new(AtomicU64::new(0));
        let capture = Capture::new(held.clone());
        let worker =
            Worker { syncs, recent: VecDeque::new(), line: None, job: None, scratch: Vec::new(), live: live.clone(), capture };
        std::thread::spawn(move || worker.run(inbox));
        Self { ctl, peak: Arc::new(AtomicU32::new(0)), peaks: Mutex::new(Arc::new([])), live, held }
    }

    /// Connects an input of this format; the feed goes to its callback. Replaces the
    /// input that was connected before.
    pub fn open(&self, rate: u32, channels: u16) -> Feed {
        let channels = channels.max(1);
        // Two seconds of room: the worker empties it every few milliseconds.
        let (sample_tx, samples) = rtrb::RingBuffer::new(rate as usize * channels as usize * 2);
        let (chunk_tx, chunks) = rtrb::RingBuffer::new(4096);
        let _ = self.ctl.send(Msg::Open { samples, chunks, rate, channels });
        let peaks: Arc<[AtomicU32]> = (0..channels).map(|_| AtomicU32::new(0)).collect();
        *lock(&self.peaks) = peaks.clone();
        Feed {
            samples: sample_tx,
            chunks: chunk_tx,
            channels: channels as usize,
            lost: 0,
            peak: self.peak.clone(),
            peaks,
            monitor: None,
        }
    }

    pub fn close(&self) {
        let _ = self.ctl.send(Msg::Close);
    }

    /// Starts writing the input to these files. `round_trip` overrides the latency the
    /// devices report, in seconds.
    pub fn start(&self, takes: Vec<TakeSpec>, round_trip: Option<f64>) {
        let _ = self.ctl.send(Msg::Start { takes, round_trip });
    }

    /// Ends the recording and returns its files, in the order they were asked for.
    pub fn stop(&self) -> Vec<Result<Take, Error>> {
        let (reply, done) = mpsc::channel();
        let _ = self.ctl.send(Msg::Stop(reply));
        done.recv_timeout(Duration::from_secs(5)).unwrap_or_default()
    }

    /// Keeps the last `secs` of these tracks' input from now on, for `take_capture`; the
    /// rings are made on the worker, never on the audio thread. `round_trip` places it as
    /// `start` places a recording.
    pub fn set_capture(&self, secs: f64, specs: Vec<CaptureSpec>, round_trip: Option<f64>) {
        let _ = self.ctl.send(Msg::Capture { secs, specs, round_trip });
    }

    /// Where the window's playhead is: what is played while the transport is stopped is
    /// captured there rather than where the transport stands.
    pub fn set_playhead(&self, secs: f64) {
        let _ = self.ctl.send(Msg::Playhead(secs));
    }

    /// Hands out what capture holds and has not handed out before.
    pub(crate) fn take_capture(&self) -> Vec<Piece> {
        let (reply, done) = mpsc::channel();
        let _ = self.ctl.send(Msg::TakeCapture(reply));
        done.recv_timeout(Duration::from_secs(5)).unwrap_or_default()
    }

    /// Seconds a capture would hand out now, of the track holding most.
    pub fn capture_held(&self) -> f64 {
        f64::from_bits(self.held.load(Relaxed))
    }

    /// The input peak over all channels since the last call.
    pub fn take_peak(&self) -> f32 {
        f32::from_bits(self.peak.swap(0, Relaxed))
    }

    /// The peak of each input channel since the last call, counted from 0.
    pub fn take_peaks(&self) -> Vec<f32> {
        lock(&self.peaks).iter().map(|p| f32::from_bits(p.swap(0, Relaxed))).collect()
    }

    /// Waits until the worker has taken in everything pushed so far and the messages sent
    /// before, so that a caller stepping a device by hand sees the result.
    pub fn pump(&self) {
        let (reply, done) = mpsc::channel();
        if self.ctl.send(Msg::Pump(reply)).is_ok() {
            let _ = done.recv_timeout(Duration::from_secs(5));
        }
    }

    /// What the recording in progress has written so far, one entry per take in the order
    /// they were asked for; empty when nothing is being recorded. Bins before `from` are
    /// left out, so a caller that keeps what it was given only copies what is new.
    pub fn live(&self, from: usize) -> Vec<LiveTake> {
        let live = lock(&self.live);
        let take = |channels: &Vec<Vec<(f32, f32)>>| LiveTake {
            recording: live.recording,
            start: live.start,
            passes: live.passes.clone(),
            rate: live.rate,
            frames: live.frames,
            first: from,
            channels: channels.iter().map(|c| c.get(from..).unwrap_or_default().to_vec()).collect(),
        };
        live.takes.iter().map(take).collect()
    }
}
