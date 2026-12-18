//! Capture (R-7): the last minutes of each armed track's input, kept whether or not the
//! transport runs or anything is recorded, and handed out as takes by `Engine::capture`.
//!
//! The audio thread does nothing for it: the recorder's worker, which already takes every
//! input buffer off the callback's ring, copies each armed track's channels into a ring of
//! its own, made when the track is armed (or the input opens), and notes where the
//! transport was for each stretch of it. So nothing is allocated or locked on the audio
//! thread, and the memory is plain: `bytes` per armed track.
//!
//! Where a frame belongs is worked out as a recording's is (`recorder`): the frame captured
//! at time T was played to what the output played at T − round trip. The stretch held is
//! cut into runs: the transport playing on without a jump (a loop's wrap, a seek, a start
//! or a stop ends one), standing still at one place, or being recorded (left out: it is a
//! take already). A gap in the input (lost, reopened) ends a run too.

use crate::recorder::Sync;
use moody_model::{Input, TrackId};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// An armed track's input to keep: channels `input`, counted from 1 as a track's input is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaptureSpec {
    pub track: TrackId,
    pub input: Input,
}

/// How long the rings are unless told otherwise: R-7's "at least five minutes".
pub const CAPTURE_SECS: f64 = 300.0;

/// The shortest stretch a capture hands out. Shorter ones are the moments between a stop
/// and a start, a seek and the next, a recording's end and the transport's.
pub const MIN_PIECE_SECS: f64 = 0.5;

/// A playing run whose position strays further than this from where the last buffer said
/// it would be has jumped: a seek, or a loop going round.
const JUMP_SECS: f64 = 0.005;

/// While stopped, a playhead that moves less than this has not been moved: the window's
/// takes its place from the transport's as it stops.
const STAND_SECS: f64 = 0.05;

/// A sync older than this says nothing about now: the output was not running.
const STALE_NS: f64 = 0.25e9;

/// How many buffers' estimates of a playing run's start are taken, as a recording does.
const ESTIMATES: usize = 64;

/// The memory a ring of `secs` takes for `channels` at `rate`, in bytes.
pub fn capture_bytes(secs: f64, rate: u32, channels: u16) -> u64 {
    frames(secs, rate) * channels as u64 * std::mem::size_of::<f32>() as u64
}

fn frames(secs: f64, rate: u32) -> u64 {
    (secs.max(0.0) * rate as f64).ceil() as u64
}

/// A file written by `Engine::capture`: one stretch of one track's input.
#[derive(Clone, Debug, PartialEq)]
pub struct Captured {
    pub track: TrackId,
    pub path: PathBuf,
    pub rate: u32,
    pub channels: u16,
    pub frames: u64,
    /// The transport position of the first frame: where it was played, or, played while
    /// the transport stood still, where the playhead stood.
    pub start: f64,
    /// Whether the transport was playing while it was played.
    pub playing: bool,
}

/// One stretch of one track's input, as the worker hands it out.
pub(crate) struct Piece {
    pub track: TrackId,
    pub rate: u32,
    pub channels: u16,
    /// Where the first frame belongs; `None` when the transport was never heard of (no
    /// output ran), to be read as where the playhead is now.
    pub start: Option<f64>,
    pub playing: bool,
    /// Interleaved.
    pub samples: Vec<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Playing,
    Stopped,
    Recorded,
}

/// A stretch of input from `frame` until the next run's first.
struct Run {
    frame: u64,
    kind: Kind,
    /// Playing: the position of `frame`. Stopped: where the playhead stood.
    pos: Option<f64>,
    estimates: Vec<f64>,
}

/// One armed track's ring.
struct Ring {
    spec: CaptureSpec,
    /// The first input channel, from 0, and how many.
    first: usize,
    count: usize,
    /// The first frame (of the worker's count) it holds.
    since: u64,
    data: Vec<f32>,
}

/// The worker's side: the rings and the runs.
pub(crate) struct Capture {
    secs: f64,
    specs: Vec<CaptureSpec>,
    round_trip: Option<f64>,
    /// The format the rings are made for; 0 before an input has opened.
    rate: u32,
    channels: u16,
    /// Frames in each ring.
    size: u64,
    /// Input frames taken in since the rings were made: the clock runs and rings go by.
    frames: u64,
    /// Everything before it has been captured already.
    taken: u64,
    rings: Vec<Ring>,
    runs: VecDeque<Run>,
    /// The last frame placed, its kind and position, to see whether the next follows on.
    last: Option<(u64, Kind, Option<f64>)>,
    /// Seconds a capture would hand out now, of the track that holds most, as f64 bits.
    held: Arc<AtomicU64>,
    /// Where the window's playhead is: what is played while stopped lands there. Without
    /// one, where the transport stands.
    pub playhead: Option<f64>,
}

impl Capture {
    pub fn new(held: Arc<AtomicU64>) -> Self {
        Self {
            secs: CAPTURE_SECS,
            specs: Vec::new(),
            round_trip: None,
            rate: 0,
            channels: 0,
            size: 0,
            frames: 0,
            taken: 0,
            rings: Vec::new(),
            runs: VecDeque::new(),
            last: None,
            held,
            playhead: None,
        }
    }

    /// Keeps `secs` of the input of these tracks from now on; a track no longer listed
    /// lets go of what it held, and a new length starts every ring afresh.
    pub fn set(&mut self, secs: f64, specs: Vec<CaptureSpec>, round_trip: Option<f64>) {
        self.round_trip = round_trip;
        if secs != self.secs {
            self.secs = secs;
            self.rings.clear();
            self.size = frames(secs, self.rate);
        }
        self.specs = specs;
        self.fit();
    }

    /// Makes a ring for every track that has none, and drops those of tracks that went.
    fn fit(&mut self) {
        let specs = &self.specs;
        self.rings.retain(|r| specs.contains(&r.spec));
        if self.rate == 0 || self.size == 0 {
            return;
        }
        for spec in &self.specs {
            let (first, count) = (spec.input.first.saturating_sub(1) as usize, spec.input.count as usize);
            if self.rings.iter().any(|r| r.spec == *spec) || count == 0 || first + count > self.channels as usize {
                continue;
            }
            // Zeroed memory comes from the system untouched, so the pages are only taken
            // as the ring fills.
            let data = vec![0.0; self.size as usize * count];
            self.rings.push(Ring { spec: *spec, first, count, since: self.frames, data });
        }
        if self.rings.is_empty() {
            self.runs.clear();
            self.last = None;
        }
        self.publish();
    }

    /// An input of this format is connected. Another rate or width than before starts
    /// every ring afresh; the same one carries on after a gap.
    pub fn open(&mut self, rate: u32, channels: u16) {
        if (rate, channels) != (self.rate, self.channels) {
            self.rate = rate;
            self.channels = channels;
            self.size = frames(self.secs, rate);
            self.rings.clear();
            self.runs.clear();
        }
        self.last = None;
        self.fit();
    }

    /// The input went: what comes after it starts a run of its own.
    pub fn close(&mut self) {
        self.last = None;
    }

    /// Takes in one input buffer: `lost` frames of silence (the callback's ring was full)
    /// and then `samples`, interleaved, handed over at `at_ns` by an input `latency_ns`
    /// late. `recording` says whether a recording is writing it.
    pub fn take(&mut self, lost: u32, samples: &[f32], at_ns: u64, latency_ns: u64, syncs: &VecDeque<Sync>, recording: bool) {
        let channels = self.channels.max(1) as usize;
        let count = samples.len() / channels;
        if self.rings.is_empty() || self.size == 0 {
            self.frames += lost as u64 + count as u64;
            self.last = None;
            return;
        }
        let size = self.size;
        for ring in &mut self.rings {
            for g in self.frames..self.frames + lost as u64 {
                let at = (g % size) as usize * ring.count;
                ring.data[at..at + ring.count].fill(0.0);
            }
        }
        self.frames += lost as u64;
        let first = self.frames;
        for ring in &mut self.rings {
            for (i, frame) in samples.chunks_exact(channels).enumerate() {
                let at = ((first + i as u64) % size) as usize * ring.count;
                ring.data[at..at + ring.count].copy_from_slice(&frame[ring.first..ring.first + ring.count]);
            }
        }
        self.frames += count as u64;
        self.place(first, count as u64, at_ns, latency_ns, syncs, recording);
        let oldest = self.oldest();
        while self.runs.len() > 1 && self.runs[1].frame <= oldest {
            self.runs.pop_front();
        }
        self.publish();
    }

    /// The first frame a capture can still hand out.
    fn oldest(&self) -> u64 {
        self.frames.saturating_sub(self.size).max(self.taken)
    }

    /// Notes where the `count` frames from `first` were played, by the transport syncs
    /// around the time they were played: frame j of the buffer was played to what the
    /// output played at `at_ns` − round trip + j / rate.
    fn place(&mut self, first: u64, count: u64, at_ns: u64, latency_ns: u64, syncs: &VecDeque<Sync>, recording: bool) {
        let rate = self.rate as f64;
        let round_trip = match self.round_trip {
            Some(secs) => secs * 1e9,
            None => (syncs.back().map_or(0, |s| s.latency_ns) + latency_ns) as f64,
        };
        let t0 = at_ns as f64 - round_trip;
        // The frame of this buffer from which a sync governs, to the nearest: the clocks'
        // nanoseconds are rounded, and must not leave a frame on the wrong side of a jump.
        let from = |s: &Sync| ((s.at_ns as f64 - t0) * rate / 1e9).round();
        let mut next = syncs.partition_point(|s| from(s) <= 0.0);
        let mut j = 0;
        while j < count {
            while syncs.get(next).is_some_and(|s| from(s) <= j as f64) {
                next += 1;
            }
            let t = t0 + j as f64 * 1e9 / rate;
            let (kind, pos) = match next.checked_sub(1).and_then(|k| syncs.get(k)) {
                None => (Kind::Stopped, None),
                Some(s) if t - s.at_ns as f64 > STALE_NS => (Kind::Stopped, Some(s.pos)),
                Some(s) if s.playing => (Kind::Playing, Some(s.pos + (t - s.at_ns as f64) / 1e9)),
                Some(s) => (Kind::Stopped, self.playhead.or(Some(s.pos))),
            };
            self.mark(first + j, if recording { Kind::Recorded } else { kind }, pos);
            // The frames up to the next sync are governed by this one.
            j = syncs.get(next).map_or(count, |s| (from(s) as u64).min(count));
        }
    }

    fn mark(&mut self, frame: u64, kind: Kind, pos: Option<f64>) {
        let rate = self.rate as f64;
        let follows = match self.last {
            Some((f, k, p)) if k == kind => match (kind, p, pos) {
                (Kind::Playing, Some(p), Some(pos)) => (p + (frame - f) as f64 / rate - pos).abs() < JUMP_SECS,
                (Kind::Stopped, Some(p), Some(pos)) => (p - pos).abs() < STAND_SECS,
                (Kind::Stopped, None, None) => true,
                (Kind::Recorded, ..) => true,
                _ => false,
            },
            _ => false,
        };
        if !follows {
            self.runs.push_back(Run { frame, kind, pos, estimates: Vec::new() });
        } else if let (Kind::Stopped, Some(run)) = (kind, self.runs.back_mut()) {
            // The playhead settles as the transport stops: the stretch goes where it stood last.
            run.pos = pos;
        }
        if let (Kind::Playing, Some(pos), Some(run)) = (kind, pos, self.runs.back_mut())
            && run.estimates.len() < ESTIMATES
        {
            run.estimates.push(pos - (frame - run.frame) as f64 / rate);
            let mut sorted = run.estimates.clone();
            sorted.sort_by(|a, b| a.total_cmp(b));
            run.pos = sorted.get(sorted.len() / 2).copied();
        }
        self.last = Some((frame, kind, pos));
    }

    /// The stretches a capture hands out of `ring`: (run, first frame, end).
    fn stretches<'a>(&'a self, ring: &'a Ring) -> impl Iterator<Item = (&'a Run, u64, u64)> + 'a {
        let least = frames(MIN_PIECE_SECS, self.rate).max(1);
        let oldest = self.oldest().max(ring.since);
        self.runs.iter().enumerate().filter_map(move |(k, run)| {
            let end = self.runs.get(k + 1).map_or(self.frames, |r| r.frame);
            let from = run.frame.max(oldest);
            (run.kind != Kind::Recorded && end >= from + least).then_some((run, from, end))
        })
    }

    /// Tells the window how much a capture would hand out.
    fn publish(&self) {
        let most = self.rings.iter().map(|r| self.stretches(r).map(|(_, from, end)| end - from).sum::<u64>()).max();
        let secs = most.map_or(0.0, |f| f as f64 / self.rate.max(1) as f64);
        self.held.store(secs.to_bits(), Relaxed);
    }

    /// Hands out every stretch held and not yet handed out, oldest first, and each track's
    /// in the order the tracks were given; they are not handed out again.
    pub fn capture(&mut self) -> Vec<Piece> {
        let rate = self.rate as f64;
        let mut stretches: Vec<(u64, usize, Piece)> = Vec::new();
        for (n, ring) in self.rings.iter().enumerate() {
            for (run, from, end) in self.stretches(ring) {
                let start = match run.kind {
                    Kind::Playing => run.pos.map(|p| p + (from - run.frame) as f64 / rate),
                    _ => run.pos,
                };
                let mut samples = Vec::with_capacity((end - from) as usize * ring.count);
                let mut g = from;
                while g < end {
                    let at = g % self.size;
                    let len = (self.size - at).min(end - g);
                    samples.extend_from_slice(&ring.data[at as usize * ring.count..(at + len) as usize * ring.count]);
                    g += len;
                }
                let piece = Piece {
                    track: ring.spec.track,
                    rate: self.rate,
                    channels: ring.count as u16,
                    start,
                    playing: run.kind == Kind::Playing,
                    samples,
                };
                stretches.push((from, n, piece));
            }
        }
        stretches.sort_by_key(|(from, n, _)| (*from, *n));
        self.taken = self.frames;
        self.publish();
        stretches.into_iter().map(|(.., piece)| piece).collect()
    }
}
