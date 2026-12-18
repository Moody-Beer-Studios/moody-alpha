//! Anticipative processing (ARCHITECTURE §7, stage 4): the tracks that nothing live reaches
//! are rendered ahead of the device, into a ring each, by a second processor (the renderer)
//! on a thread of its own; the device's processor (the consumer) plays them from the rings
//! and runs only what must answer at once: what is heard, armed or played live, and every
//! bus. A callback then holds only the live part, so a small buffer has room for a big song.
//!
//! - A ring holds a track's signal after its fx and before its sends and fader: sends,
//!   fader, pan, mute and meters are applied live, after the ring.
//! - The renderer cuts its blocks as the device's processor does (the device's buffer, the
//!   loop's end, the route's turns), so what it renders is the live mix to the bit. Each
//!   block it renders is a record: the transport's place, its length and where its frames
//!   are. The consumer plays a record only where its own block has the same place and
//!   length; otherwise, or where none is there yet, the track is silent for the block and
//!   that is a miss (`Engine::load`).
//! - A start, a seek and a change of loop, route or leg begin an epoch: the consumer tells
//!   the renderer where its transport stands (a `Snap`), and what was rendered before is
//!   passed over. A start or a seek waits for the first of it, a moment at most.
//! - Each fx has one owner at a time. A track goes from the renderer to the consumer at a
//!   block boundary (it is armed, its editor opens, it is played from the window): the
//!   renderer lets go after the last record it renders of it, and the consumer runs it from
//!   the next. A track goes the other way only with a new session, at a start.
//!
//! - A stop is the renderer's to make, where it has got to: the fx it ran ahead hold nothing
//!   after it, so they ring out from what was heard, the rings with the rest, until the
//!   consumer finds the mix quiet. The consumer plays on to there, the horizon at most.
//!
//! Nothing here allocates, locks or waits on the device's thread; the renderer's block is
//! held to the same rules, since a plug-in may be on it.

use crate::plan::Plan;
use crate::processor::{Cmd, Control, Processor};
use moody_model::TrackId;
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};
use std::sync::{Arc, Mutex, Weak};
use std::thread::JoinHandle;
use std::time::Duration;

/// How long a start or a seek waits for the renderer's first blocks, at most: past it, the
/// transport goes and the rendered tracks are missed until they come.
pub(crate) const WAIT_SECS: f64 = 0.05;

/// The horizon a device's engine renders ahead by, unless `MOODY_ANTICIPATE_MS` or the
/// settings say ("Render ahead"). The simulated device's is 0: its tests hear edits at once.
pub const DEFAULT_MS: u32 = 200;

/// What a stop does to the tracks rendered ahead (Settings, Audio: "When playback stops").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StopMode {
    /// The transport stops at once, as it does without anticipation; what the rings play
    /// fades out with the items, and the tails of the fx rendered ahead are cut. The fx
    /// that run live ring out as ever.
    #[default]
    Instant,
    /// The renderer makes the stop where it has got to, so that every fx rings out from
    /// what was heard: the stop is heard up to the horizon late.
    RingOut,
}

/// Who holds a track's fx in a session.
pub(crate) const AHEAD: u8 = 0;
/// The consumer, or the window, wants it live: the renderer still holds it.
pub(crate) const WANT: u8 = 1;
/// The renderer let go of it at frame `live_at` of the rings: the consumer runs it from there.
pub(crate) const RELEASED: u8 = 2;
/// The consumer holds it.
pub(crate) const LIVE: u8 = 3;

/// A track's part of a block, as the processor that mixes it sees it.
pub(crate) const MODE_LIVE: u8 = 0;
/// Consumer: played from the ring.
pub(crate) const MODE_RING: u8 = 1;
/// Renderer: rendered into the ring.
pub(crate) const MODE_RENDER: u8 = 2;
/// Consumer: from the ring up to where the renderer let go of it, live after.
pub(crate) const MODE_SPLIT: u8 = 4;
/// Renderer: not its own.
pub(crate) const MODE_SKIP: u8 = 3;
/// A track that has no ring in the session.
pub(crate) const NO_SLOT: u32 = u32::MAX;

/// Where the consumer's transport stands as an epoch begins, for the renderer to begin
/// there too: as `Processor` has it after the start, the seek or now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Snap {
    pub epoch: u64,
    pub anchor: f64,
    pub frames: u64,
    pub started: f64,
    pub rising: Option<f64>,
    pub jumped: bool,
    pub leg: Option<usize>,
    /// The fx start afresh, as at a start or a seek.
    pub reset: bool,
    /// Frames left of the device's buffer the epoch begins in: the renderer's first buffer.
    pub left: usize,
}

const SNAP_FIELDS: usize = 9;

impl Snap {
    fn encode(&self) -> [u64; SNAP_FIELDS] {
        [
            self.epoch,
            self.anchor.to_bits(),
            self.frames,
            self.started.to_bits(),
            self.rising.map_or(u64::MAX, f64::to_bits),
            self.jumped as u64,
            self.leg.map_or(u64::MAX, |l| l as u64),
            self.reset as u64,
            self.left as u64,
        ]
    }

    fn decode(f: [u64; SNAP_FIELDS]) -> Snap {
        Snap {
            epoch: f[0],
            anchor: f64::from_bits(f[1]),
            frames: f[2],
            started: f64::from_bits(f[3]),
            rising: (f[4] != u64::MAX).then(|| f64::from_bits(f[4])),
            jumped: f[5] != 0,
            leg: (f[6] != u64::MAX).then_some(f[6] as usize),
            reset: f[7] != 0,
            left: f[8] as usize,
        }
    }
}

/// A block the renderer rendered: of which epoch, at what offset in it (frames since the
/// epoch began), its length, the transport's place at its first frame, and where in the
/// ring its frames are.
#[derive(Default)]
struct Record {
    epoch: AtomicU64,
    offset: AtomicU64,
    n: AtomicU64,
    pos: AtomicU64,
    frame: AtomicU64,
}

/// What the consumer finds in the ring for a block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Got {
    /// The block's frames, from this frame of the rings.
    Hit { frame: u64 },
    /// Not rendered yet.
    Empty,
    /// Rendered for another transport: the renderer must begin again where the consumer is.
    Wrong,
}

/// What a stepped device has its consumer call when the ring is empty: the renderer, on the
/// same thread, so that a test hears what a renderer always on time would give.
pub(crate) type Hook = Box<dyn Fn() + Send + Sync>;

/// The rings of one run of the transport, from a start on, and who holds which track.
pub struct Session {
    /// The tracks with a ring, by id, and their ring.
    by_id: Vec<(TrackId, u32)>,
    /// Frames each ring holds, and how far ahead the renderer goes at most.
    cap: usize,
    horizon: usize,
    /// Left then right of every ring: `cap` frames each.
    data: Box<[UnsafeCell<f32>]>,
    records: Box<[Record]>,
    /// Renderer: records and frames written, and the epoch it renders and where it began.
    made: AtomicU64,
    written: AtomicU64,
    begun_epoch: AtomicU64,
    begun_frame: AtomicU64,
    /// Consumer: records and frames played or passed over.
    taken: AtomicU64,
    taken_frames: AtomicU64,
    /// The device's buffer, frames, as last seen.
    block: AtomicU64,
    states: Box<[AtomicU8]>,
    live_at: Box<[AtomicU64]>,
    /// The last `Snap`, behind a sequence number that is odd while it is written.
    snap_seq: AtomicU64,
    snap: [AtomicU64; SNAP_FIELDS],
    /// The consumer has taken the session: the renderer may touch its tracks from now on.
    handed: AtomicBool,
    /// The renderer has let go of the session: it touches none of its tracks again.
    released: AtomicBool,
    misses: AtomicU64,
    /// Nanoseconds the renderer spent rendering.
    busy: AtomicU64,
    /// Tests: the renderer renders nothing, as one that never gets the processor would.
    starve: AtomicBool,
    hook: Option<Hook>,
    /// A stop: the epoch the consumer asks the renderer to stop in, the epoch and offset at
    /// which the renderer stopped (the epoch written last), and the epoch whose ringing out
    /// the consumer has done with.
    stop_asked: AtomicU64,
    stop_epoch: AtomicU64,
    stop_at: AtomicU64,
    rung: AtomicU64,
}

// SAFETY: the rings are written by the renderer alone, in frames the consumer has given back
// (`room`), and read by the consumer once a record says they are written (`made`, released
// after the frames); every other field is atomic.
unsafe impl Sync for Session {}

impl Session {
    /// Rings for `tracks`, `horizon` frames ahead at most. Off the audio threads.
    pub(crate) fn new(tracks: &[TrackId], horizon: usize, hook: Option<Hook>) -> Session {
        let horizon = horizon.max(1);
        // Room past the horizon for a device's buffer that is longer.
        let cap = horizon + 4 * crate::processor::MAX_BLOCK;
        let mut by_id: Vec<(TrackId, u32)> = tracks.iter().enumerate().map(|(k, id)| (*id, k as u32)).collect();
        by_id.sort_unstable();
        Session {
            by_id,
            cap,
            horizon,
            data: (0..tracks.len() * 2 * cap).map(|_| UnsafeCell::new(0.0)).collect(),
            records: (0..cap).map(|_| Record::default()).collect(),
            made: AtomicU64::new(0),
            written: AtomicU64::new(0),
            begun_epoch: AtomicU64::new(0),
            begun_frame: AtomicU64::new(0),
            taken: AtomicU64::new(0),
            taken_frames: AtomicU64::new(0),
            block: AtomicU64::new(0),
            states: tracks.iter().map(|_| AtomicU8::new(AHEAD)).collect(),
            live_at: tracks.iter().map(|_| AtomicU64::new(0)).collect(),
            snap_seq: AtomicU64::new(0),
            snap: std::array::from_fn(|_| AtomicU64::new(0)),
            handed: AtomicBool::new(false),
            released: AtomicBool::new(false),
            misses: AtomicU64::new(0),
            busy: AtomicU64::new(0),
            starve: AtomicBool::new(false),
            hook,
            stop_asked: AtomicU64::new(0),
            stop_epoch: AtomicU64::new(0),
            stop_at: AtomicU64::new(0),
            rung: AtomicU64::new(0),
        }
    }

    /// The ring of track `id`, if it has one.
    pub(crate) fn slot(&self, id: TrackId) -> Option<u32> {
        self.by_id.binary_search_by(|(t, _)| t.cmp(&id)).ok().map(|i| self.by_id[i].1)
    }

    pub(crate) fn state(&self, slot: u32) -> u8 {
        self.states[slot as usize].load(Acquire)
    }

    /// Whether the renderer holds the track's fx.
    pub(crate) fn rendered(&self, slot: u32) -> bool {
        matches!(self.state(slot), AHEAD | WANT)
    }

    /// Asks for the track to be live: the renderer lets go of it at its next block.
    pub(crate) fn want(&self, slot: u32) {
        let _ = self.states[slot as usize].compare_exchange(AHEAD, WANT, Release, Relaxed);
    }

    /// The frame of the rings from which the consumer runs a released track.
    pub(crate) fn live_at(&self, slot: u32) -> u64 {
        self.live_at[slot as usize].load(Relaxed)
    }

    /// Consumer: it runs the released track now.
    pub(crate) fn set_live(&self, slot: u32) {
        self.states[slot as usize].store(LIVE, Relaxed);
    }

    /// Renderer, between blocks: lets go of every track wanted live, after the last frame
    /// it wrote.
    pub(crate) fn release_wanted(&self) {
        let at = self.written.load(Relaxed);
        for (state, live_at) in self.states.iter().zip(self.live_at.iter()) {
            if state.load(Acquire) == WANT {
                live_at.store(at, Relaxed);
                state.store(RELEASED, Release);
            }
        }
    }

    pub(crate) fn hand(&self) {
        self.handed.store(true, Release);
    }

    pub(crate) fn handed(&self) -> bool {
        self.handed.load(Acquire)
    }

    pub(crate) fn release(&self) {
        self.released.store(true, Release);
    }

    pub(crate) fn released(&self) -> bool {
        self.released.load(Acquire)
    }

    pub(crate) fn miss(&self) {
        self.misses.fetch_add(1, Relaxed);
    }

    pub(crate) fn misses(&self) -> u64 {
        self.misses.load(Relaxed)
    }

    pub(crate) fn spend(&self, ns: u64) {
        self.busy.fetch_add(ns, Relaxed);
    }

    pub(crate) fn starve(&self, starve: bool) {
        self.starve.store(starve, Relaxed);
    }

    pub(crate) fn starved(&self) -> bool {
        self.starve.load(Relaxed)
    }

    /// Consumer, on a stepped device: has the renderer render now.
    pub(crate) fn call_hook(&self) -> bool {
        match &self.hook {
            Some(hook) if !self.starved() => {
                hook();
                true
            }
            _ => false,
        }
    }

    /// Consumer: asks the renderer to stop where it has got to in `epoch`. What it rendered
    /// before is played, and the stop is heard where the renderer made it: the fx that it
    /// ran ahead hold nothing of what came after, so they ring out as they would live.
    pub(crate) fn ask_stop(&self, epoch: u64) {
        self.stop_asked.store(epoch, Release);
    }

    pub(crate) fn stop_asked(&self) -> u64 {
        self.stop_asked.load(Acquire)
    }

    /// Renderer: it stopped `offset` frames into `epoch`.
    pub(crate) fn stopped(&self, epoch: u64, offset: u64) {
        self.stop_at.store(offset, Relaxed);
        self.stop_epoch.store(epoch, Release);
    }

    /// Consumer: where the renderer stopped in `epoch`, once it has.
    pub(crate) fn stop_at(&self, epoch: u64) -> Option<u64> {
        (self.stop_epoch.load(Acquire) == epoch).then(|| self.stop_at.load(Relaxed))
    }

    /// Consumer: the ringing out after the stop in `epoch` is over.
    pub(crate) fn ring_over(&self, epoch: u64) {
        self.rung.store(epoch, Release);
    }

    pub(crate) fn rung(&self, epoch: u64) -> bool {
        self.rung.load(Acquire) == epoch
    }

    pub(crate) fn horizon(&self) -> usize {
        self.horizon
    }

    pub(crate) fn set_block(&self, frames: usize) {
        self.block.store(frames as u64, Relaxed);
    }

    pub(crate) fn block(&self) -> usize {
        self.block.load(Relaxed) as usize
    }

    /// Consumer: publishes where the renderer is to begin.
    pub(crate) fn put_snap(&self, snap: &Snap) {
        let seq = self.snap_seq.load(Relaxed);
        self.snap_seq.store(seq + 1, Relaxed);
        std::sync::atomic::fence(Release);
        for (slot, v) in self.snap.iter().zip(snap.encode()) {
            slot.store(v, Relaxed);
        }
        self.snap_seq.store(seq + 2, Release);
    }

    /// Renderer: the last `Snap`, unless it is being written.
    pub(crate) fn snap(&self) -> Option<Snap> {
        let before = self.snap_seq.load(Acquire);
        if before % 2 == 1 || before == 0 {
            return None;
        }
        let fields = std::array::from_fn(|i| self.snap[i].load(Relaxed));
        std::sync::atomic::fence(Acquire);
        (self.snap_seq.load(Relaxed) == before).then(|| Snap::decode(fields))
    }

    /// Renderer: it renders `epoch` from the next frame on.
    pub(crate) fn begin(&self, epoch: u64) {
        self.begun_frame.store(self.written.load(Relaxed), Relaxed);
        self.begun_epoch.store(epoch, Release);
    }

    /// Whether the renderer has `frames` of `epoch` ready, or as much as it may render.
    pub(crate) fn ready(&self, epoch: u64, frames: usize) -> bool {
        if self.begun_epoch.load(Acquire) != epoch {
            return false;
        }
        let made = self.written.load(Acquire) - self.begun_frame.load(Relaxed);
        made >= frames.min(self.horizon / 2).max(1) as u64
    }

    /// Renderer: whether a buffer of `frames` fits in the rings, no further than the horizon
    /// (or than one buffer, where the buffer is longer) ahead of the consumer. An epoch just
    /// begun has the room past the horizon while the consumer still plays the one before.
    pub(crate) fn room(&self, frames: usize) -> bool {
        let (written, taken) = (self.written.load(Relaxed), self.taken_frames.load(Acquire));
        let ahead = written - taken.max(self.begun_frame.load(Relaxed));
        let most = self.horizon.max(frames) as u64;
        ahead + frames as u64 <= most && written - taken + frames as u64 <= self.cap as u64
    }

    /// Renderer: where the next block's frames go.
    pub(crate) fn next_frame(&self) -> u64 {
        self.written.load(Relaxed)
    }

    /// Renderer, after a block's tracks wrote their frames at `next_frame`: says what they are.
    pub(crate) fn publish(&self, epoch: u64, offset: u64, n: usize, pos: f64) {
        let (made, frame) = (self.made.load(Relaxed), self.written.load(Relaxed));
        let r = &self.records[(made % self.cap as u64) as usize];
        r.epoch.store(epoch, Relaxed);
        r.offset.store(offset, Relaxed);
        r.n.store(n as u64, Relaxed);
        r.pos.store(pos.to_bits(), Relaxed);
        r.frame.store(frame, Relaxed);
        self.written.store(frame + n as u64, Release);
        self.made.store(made + 1, Release);
    }

    /// Consumer: the frames for a block of `n` at `pos`, `offset` frames into `epoch`, at
    /// `rate`: where the records that hold them say the transport was there too. They need
    /// not be cut where the block is: a device may hand over a shorter buffer now and then.
    /// What came before, or belongs to an epoch before, is passed over and given back. A
    /// `pos` that is not a number takes them wherever the transport was (a stop ringing out,
    /// which a seek does not cut).
    pub(crate) fn take(&self, epoch: u64, offset: u64, n: usize, pos: f64, rate: f64) -> Got {
        let made = self.made.load(Acquire);
        let record = |t: u64| {
            let r = &self.records[(t % self.cap as u64) as usize];
            let (e, at, len) = (r.epoch.load(Relaxed), r.offset.load(Relaxed), r.n.load(Relaxed));
            (e, at, len, f64::from_bits(r.pos.load(Relaxed)), r.frame.load(Relaxed))
        };
        let mut t = self.taken.load(Relaxed);
        while t < made {
            let (e, at, len, _, frame) = record(t);
            if e > epoch || e == epoch && at + len > offset {
                break;
            }
            self.taken_frames.fetch_max(frame + len, Release);
            t += 1;
        }
        self.taken.store(t, Relaxed);
        let (e, at, _, _, frame) = if t < made { record(t) } else { return Got::Empty };
        if e > epoch {
            return Got::Empty;
        }
        if at > offset {
            return Got::Wrong;
        }
        let (end, mut k) = (offset + n as u64, t);
        let mut covered = offset;
        while covered < end {
            if k >= made {
                return Got::Empty;
            }
            let (e, at, len, at_pos, _) = record(k);
            let from = covered.max(at);
            let theirs = at_pos + (from - at) as f64 / rate;
            let ours = pos + (from - offset) as f64 / rate;
            if e != epoch || at > covered || (theirs - ours).abs() > 1e-7 {
                return Got::Wrong;
            }
            covered = at + len;
            k += 1;
        }
        Got::Hit { frame: frame + (offset - at) }
    }

    /// Consumer: the block from `frame` is played, and its frames given back.
    pub(crate) fn taken(&self, frame: u64, n: usize) {
        self.taken_frames.fetch_max(frame + n as u64, Release);
    }

    /// The first frame of the rings not yet given back.
    pub(crate) fn taken_frames(&self) -> u64 {
        self.taken_frames.load(Relaxed)
    }

    /// The first `l.len()` frames of ring `slot` from `frame`.
    fn span(&self, slot: u32, frame: u64, n: usize) -> [(usize, usize); 2] {
        let base = slot as usize * 2 * self.cap;
        let at = (frame % self.cap as u64) as usize;
        let first = n.min(self.cap - at);
        [(base + at, first), (base, n - first)]
    }

    /// Renderer: writes a block of track `slot` at `frame`.
    ///
    /// # Safety
    /// The frames are the renderer's (`room`), and one thread writes the slot.
    pub(crate) unsafe fn write(&self, slot: u32, frame: u64, l: &[f32], r: &[f32]) {
        let data = self.data.as_ptr() as *mut f32;
        let mut done = 0;
        for (at, len) in self.span(slot, frame, l.len()) {
            // SAFETY: as the caller says; `span` stays in the ring.
            unsafe {
                std::ptr::copy_nonoverlapping(l[done..].as_ptr(), data.add(at), len);
                std::ptr::copy_nonoverlapping(r[done..].as_ptr(), data.add(at + self.cap), len);
            }
            done += len;
        }
    }

    /// Consumer: reads a block of track `slot` at `frame`.
    ///
    /// # Safety
    /// A record says the frames are written, and they are not yet given back.
    pub(crate) unsafe fn read(&self, slot: u32, frame: u64, l: &mut [f32], r: &mut [f32]) {
        let data = self.data.as_ptr() as *const f32;
        let mut done = 0;
        for (at, len) in self.span(slot, frame, l.len()) {
            // SAFETY: as the caller says.
            unsafe {
                std::ptr::copy_nonoverlapping(data.add(at), l[done..].as_mut_ptr(), len);
                std::ptr::copy_nonoverlapping(data.add(at + self.cap), r[done..].as_mut_ptr(), len);
            }
            done += len;
        }
    }
}

/// The engine's side of anticipation: the horizon, the renderer and the session last made.
pub(crate) struct Anticipation {
    pub ms: u32,
    renderer: Option<Arc<Mutex<Processor>>>,
    control: Option<Control>,
    thread: Option<(JoinHandle<()>, Arc<AtomicBool>)>,
    /// The threads that help the renderer with a block, as the device's own pool helps it.
    pool: Option<crate::pool::Pool>,
    pub session: Option<Arc<Session>>,
    /// The tracks the last plan could render ahead, and those the window keeps live.
    pub eligible: Vec<TrackId>,
    live: Vec<TrackId>,
    pad: Option<TrackId>,
    /// Misses, and seconds spent rendering, of the sessions before the current one.
    misses: u64,
    busy_ns: u64,
    starve: bool,
}

impl Anticipation {
    pub(crate) fn new(ms: u32) -> Self {
        Self {
            ms,
            renderer: None,
            control: None,
            thread: None,
            pool: None,
            session: None,
            eligible: Vec::new(),
            live: Vec::new(),
            pad: None,
            misses: 0,
            busy_ns: 0,
            starve: false,
        }
    }

    /// `MOODY_ANTICIPATE_MS`, or `default`.
    pub(crate) fn from_env(default: u32) -> u32 {
        std::env::var("MOODY_ANTICIPATE_MS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(default)
    }

    pub(crate) fn on(&self) -> bool {
        self.renderer.is_some()
    }

    /// Makes the renderer, with `plan`; on a thread of its own, helped by `threads`, unless
    /// `stepped`, when it runs in the callback that finds its rings empty.
    pub(crate) fn start(&mut self, plan: Arc<Plan>, stepped: bool, threads: crate::pool::Threads) {
        if self.renderer.is_some() {
            return;
        }
        let (mut processor, control) = Processor::renderer(plan);
        if !stepped {
            self.pool = crate::pool::Pool::new(threads);
            processor.set_pool(self.pool.as_ref().map(crate::pool::Pool::workers));
        }
        let renderer = Arc::new(Mutex::new(processor));
        if !stepped {
            let stop = Arc::new(AtomicBool::new(false));
            let (r, s) = (renderer.clone(), stop.clone());
            let thread = std::thread::Builder::new()
                .name("moody-ahead".into())
                .spawn(move || {
                    while !s.load(Relaxed) {
                        let did = r.lock().map(|mut p| p.pump()).unwrap_or(false);
                        if !did {
                            std::thread::park_timeout(Duration::from_millis(1));
                        }
                    }
                })
                .ok();
            self.thread = thread.map(|t| (t, stop));
        }
        self.renderer = Some(renderer);
        self.control = Some(control);
    }

    /// Ends the renderer. The consumer must have let go of the session first, or be told to.
    pub(crate) fn end(&mut self) {
        if let Some((thread, stop)) = self.thread.take() {
            stop.store(true, Relaxed);
            thread.thread().unpark();
            let _ = thread.join();
        }
        if let Some(session) = self.session.take() {
            self.misses += session.misses();
            self.busy_ns += session.busy.load(Relaxed);
            // Nothing renders it any more.
            session.release();
        }
        self.renderer = None;
        self.control = None;
        self.pool = None;
    }

    /// Sends the renderer `cmd`. False when there is none, or its queue is full.
    pub(crate) fn send(&mut self, cmd: Cmd) -> bool {
        self.control.as_mut().is_some_and(|c| c.send(cmd))
    }

    /// Main thread, stepped device: the renderer takes in what was sent and renders.
    pub(crate) fn pump(&self) {
        if self.thread.is_none()
            && let Some(r) = &self.renderer
            && let Ok(mut r) = r.lock()
        {
            r.pump();
        }
    }

    pub(crate) fn collect_garbage(&mut self) {
        if let Some(c) = &mut self.control {
            c.collect_garbage();
        }
    }

    /// A new session for a start: the eligible tracks but those the window keeps live.
    /// None when there are none to render.
    pub(crate) fn session(&mut self, rate: f64) -> Option<Arc<Session>> {
        let renderer = self.renderer.as_ref()?;
        let tracks: Vec<TrackId> =
            self.eligible.iter().copied().filter(|t| !self.live.contains(t) && self.pad != Some(*t)).collect();
        if tracks.is_empty() {
            return None;
        }
        let horizon = (self.ms as f64 * rate / 1000.0).round() as usize;
        let hook: Option<Hook> = self.thread.is_none().then(|| {
            let weak: Weak<Mutex<Processor>> = Arc::downgrade(renderer);
            Box::new(move || {
                if let Some(r) = weak.upgrade()
                    && let Ok(mut r) = r.try_lock()
                {
                    r.pump_inline();
                }
            }) as Hook
        });
        let session = Arc::new(Session::new(&tracks, horizon, hook));
        session.starve(self.starve);
        Some(session)
    }

    /// Makes `next` the session, counting the misses of the one before.
    pub(crate) fn set_session(&mut self, next: Option<Arc<Session>>) {
        if let Some(old) = std::mem::replace(&mut self.session, next) {
            self.misses += old.misses();
            self.busy_ns += old.busy.load(Relaxed);
        }
    }

    pub(crate) fn misses(&self) -> u64 {
        self.misses + self.session.as_ref().map_or(0, |s| s.misses())
    }

    /// Seconds the renderer has spent rendering.
    pub(crate) fn busy(&self) -> f64 {
        (self.busy_ns + self.session.as_ref().map_or(0, |s| s.busy.load(Relaxed))) as f64 / 1e9
    }

    /// The tracks the window keeps live (their editors are open): live at once where they
    /// are rendered, and left out of the sessions to come.
    pub(crate) fn set_live(&mut self, tracks: Vec<TrackId>) {
        if tracks == self.live {
            return;
        }
        for t in &tracks {
            self.want(*t);
        }
        self.live = tracks;
    }

    pub(crate) fn set_pad(&mut self, track: Option<TrackId>) {
        if let Some(t) = track {
            self.want(t);
        }
        self.pad = track;
    }

    /// Asks for `track` live, if the session renders it.
    pub(crate) fn want(&self, track: TrackId) {
        if let Some(s) = &self.session
            && let Some(slot) = s.slot(track)
        {
            s.want(slot);
        }
    }

    pub(crate) fn set_starve(&mut self, starve: bool) {
        self.starve = starve;
        if let Some(s) = &self.session {
            s.starve(starve);
        }
    }
}

impl Drop for Anticipation {
    fn drop(&mut self) {
        self.end();
    }
}
