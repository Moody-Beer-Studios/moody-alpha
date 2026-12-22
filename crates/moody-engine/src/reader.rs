//! The reader: has in memory what the plan plays next, so that the audio thread never
//! waits for the disk (SPEC B-5). A source is a file mapped into memory (`media.rs`), and a
//! page of it not in memory yet would be read by whoever touches it first: this thread
//! touches, ahead of the playhead, every page the items playing in the next seconds read.
//!
//! After a seek, a start or a change of the plan the engine asks for the new place and
//! waits a moment (`WAIT`) before the transport goes there, so that it is in memory first
//! and a start never feels late. Where the playhead is found outside what was read, the
//! reader was too slow: that is counted (`late`), and shown beside the xruns.
//!
//! Random reads (a warp's grains, varispeed, tuning) are followed as the processor makes
//! them: the same maps, asked at steps along the stretch ahead.

use crate::media::Audio;
use crate::plan::{Plan, PlanContent, PlanSpeed};
use crate::processor::Shared;
use crate::warp::{PlanWarp, Stretched};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How far ahead of the playhead the sources are kept in memory, seconds.
pub(crate) const AHEAD: f64 = 2.0;
/// And how far behind it: the mix is heard later than it is read by what the fx delay it.
const BEHIND: f64 = 0.5;
/// The playhead this close to the end of what was read is past it: the tracks read ahead
/// of what is heard.
const SLACK: f64 = 0.25;
/// How often the reader looks where the playhead is.
const PASS: Duration = Duration::from_millis(100);
/// The longest a seek, a start or a new plan waits for its place to be read.
const WAIT: Duration = Duration::from_millis(50);
/// Source seconds read around a place: the resampler's reach and a grain's.
const PAD: f64 = 0.1;
/// The step at which a warped or varispeed item's map is asked, seconds.
const STEP: f64 = 0.005;

/// What one audio item of the plan reads of a mapped source.
pub(crate) struct Span {
    start: f64,
    end: f64,
    audio: Arc<Audio>,
    offset: f64,
    reversed: bool,
    warp: Option<PlanWarp>,
    speed: Option<PlanSpeed>,
}

impl Span {
    /// The frames of its source the item reads while the song goes from `t0` to `t1`.
    fn frames(&self, t0: f64, t1: f64) -> Option<(usize, usize)> {
        let (t0, t1) = (t0.max(self.start), t1.min(self.end));
        if t0 >= t1 {
            return None;
        }
        let rate = self.audio.rate as f64;
        // The source frame of the item's unwarped frame at `t`, as the processor counts it.
        let p = |t: f64| if self.reversed { (self.offset + self.end - t) * rate } else { (t - self.start + self.offset) * rate };
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        let mut see = |frame: f64| (lo, hi) = (lo.min(frame), hi.max(frame));
        match (&self.warp, &self.speed) {
            (Some(warp), _) => {
                // A stretch made ahead is in memory, and reads its source no more.
                let Stretched::Grains(grains) = &warp.sound else { return None };
                let mut hint = 0;
                let steps = ((t1 - t0) / STEP).ceil() as usize;
                for i in 0..=steps {
                    let p = p((t0 + i as f64 * STEP).min(t1));
                    if let Some(read) = grains.at(warp.x(p, rate), &mut hint) {
                        see(warp.frame(p, read.a, rate));
                        see(warp.frame(p, read.b, rate));
                    }
                }
            }
            (None, Some(speed)) => {
                let mut hint = 0;
                let steps = ((t1 - t0) / STEP).ceil() as usize;
                for i in 0..=steps {
                    see(speed.at(p((t0 + i as f64 * STEP).min(t1)) / rate, &mut hint).0 * rate);
                }
            }
            (None, None) => {
                see(p(t0));
                see(p(t1));
            }
        }
        let frames = self.audio.frames();
        let frame = |f: f64| (f.max(0.0) as usize).min(frames);
        (lo <= hi).then(|| (frame(lo - PAD * rate), frame(hi + PAD * rate))).filter(|(a, b)| a < b)
    }

    fn fetch(&self, t0: f64, t1: f64) {
        if let Some((a, b)) = self.frames(t0, t1) {
            self.audio.channels.iter().for_each(|c| c.fetch(a..b));
        }
    }
}

/// The reads of `plan` that go to mapped files: sound held in memory needs no reader.
pub(crate) fn spans(plan: &Plan) -> Vec<Span> {
    let items = plan.tracks.iter().flat_map(|t| t.items.iter().map(|i| (i, 0.0)).chain(t.post.iter().map(|i| (i, t.post_shift))));
    items
        .filter_map(|(item, late)| match &item.content {
            PlanContent::Audio { audio, offset, reversed, warp, speed, .. } if audio.mapped() => Some(Span {
                // What is read late is read from an item that much later.
                start: item.start + late,
                end: item.end + late,
                audio: audio.clone(),
                offset: *offset,
                reversed: *reversed,
                warp: warp.clone(),
                speed: speed.clone(),
            }),
            _ => None,
        })
        .collect()
}

#[derive(Default)]
struct Inbox {
    spans: Arc<Vec<Span>>,
    /// Where the transport may jump to on its own: a loop's start, the stretches of a route.
    starts: Vec<f64>,
    /// A place asked for, kept until the transport is seen there or a while has passed.
    want: Option<(f64, Instant)>,
    /// Passes asked for, and done.
    asked: u64,
    served: u64,
    /// When the pass last asked for was, if the one who asked waits for it.
    waiting: Option<Instant>,
    /// The stretches of the song the last pass read.
    read: Vec<(f64, f64)>,
    quit: bool,
}

struct State {
    shared: Arc<Shared>,
    inbox: Mutex<Inbox>,
    wake: Condvar,
    done: Condvar,
    late: AtomicU32,
}

impl State {
    fn inbox(&self) -> MutexGuard<'_, Inbox> {
        self.inbox.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// One pass: counts the playhead outside what the last pass read, then reads what
    /// lies ahead of it, of the place asked for and of every place it may jump to.
    fn pass(&self) {
        let (playing, pos) = (self.shared.playing(), self.shared.pos());
        let (spans, mut places, serial, waiting) = {
            let mut inbox = self.inbox();
            let inside = |(a, b): &(f64, f64)| *a <= pos && pos <= *b - SLACK;
            if playing && !inbox.spans.is_empty() && !inbox.read.iter().any(inside) {
                self.late.fetch_add(1, Relaxed);
            }
            // The transport is where it was asked to be, or never went.
            if inbox.want.is_some_and(|(at, when)| (at - BEHIND <= pos && pos <= at + AHEAD) || when.elapsed().as_secs() >= 2) {
                inbox.want = None;
            }
            let places: Vec<f64> = inbox.want.map(|(at, _)| at).into_iter().chain(inbox.starts.iter().copied()).collect();
            (inbox.spans.clone(), places, inbox.asked, inbox.waiting.take())
        };
        // The place asked for first: someone may be waiting for it.
        places.push(pos);
        let read: Vec<(f64, f64)> = places.iter().map(|at| (at - BEHIND, at + AHEAD)).collect();
        for (from, to) in &read {
            spans.iter().for_each(|s| s.fetch(*from, *to));
        }
        // Whoever asked went on without it: the transport read what was not there yet.
        if waiting.is_some_and(|since| since.elapsed() > WAIT) && self.shared.playing() && !spans.is_empty() {
            self.late.fetch_add(1, Relaxed);
        }
        let mut inbox = self.inbox();
        inbox.read = read;
        inbox.served = inbox.served.max(serial);
        self.done.notify_all();
    }

    fn run(&self) {
        loop {
            {
                let mut inbox = self.inbox();
                while !inbox.quit && inbox.asked == inbox.served {
                    // With nothing mapped there is nothing to read until a plan has some.
                    let idle = inbox.spans.is_empty();
                    let wait = if idle { Duration::from_secs(3600) } else { PASS };
                    let (guard, timeout) = self.wake.wait_timeout(inbox, wait).unwrap_or_else(|e| e.into_inner());
                    inbox = guard;
                    if timeout.timed_out() && !idle {
                        break;
                    }
                }
                if inbox.quit {
                    return;
                }
            }
            self.pass();
        }
    }
}

/// The engine's end of the reader. Its thread starts with the first plan that reads a
/// mapped file; `by_hand` has none, and reads on the thread that asks (the simulated
/// device stepped by hand, whose time is not the clock's).
pub(crate) struct Reader {
    state: Arc<State>,
    by_hand: bool,
    running: bool,
    /// A loop's start and a route's stretches, which make `Inbox::starts`.
    jumps: (Option<f64>, Vec<f64>),
}

impl Reader {
    pub fn new(shared: Arc<Shared>, by_hand: bool) -> Self {
        let state =
            State { shared, inbox: Mutex::default(), wake: Condvar::new(), done: Condvar::new(), late: AtomicU32::new(0) };
        Self { state: Arc::new(state), by_hand, running: false, jumps: (None, Vec::new()) }
    }

    /// How often the playhead was found outside what had been read: each a stretch the
    /// audio thread may have waited for the disk.
    pub fn late(&self) -> u32 {
        self.state.late.load(Relaxed)
    }

    /// How far past `pos` the song has been read without a gap, seconds; none while
    /// nothing the plan plays is a mapped file.
    pub fn ahead(&self, pos: f64) -> Option<f64> {
        let inbox = self.state.inbox();
        if inbox.spans.is_empty() {
            return None;
        }
        Some(inbox.read.iter().filter(|(a, b)| *a <= pos && pos <= *b).map(|(_, b)| b - pos).fold(0.0, f64::max))
    }

    /// What the plan reads from now on. Read at once, where the playhead is.
    pub fn set_spans(&mut self, spans: Vec<Span>) {
        if spans.is_empty() && self.state.inbox().spans.is_empty() {
            return;
        }
        if !self.by_hand && !self.running {
            let state = self.state.clone();
            self.running = std::thread::Builder::new().name("moody-reader".into()).spawn(move || state.run()).is_ok();
        }
        self.state.inbox().spans = Arc::new(spans);
    }

    pub fn set_loop(&mut self, start: Option<f64>) {
        self.jumps.0 = start;
        self.set_starts();
    }

    pub fn set_legs(&mut self, starts: Vec<f64>) {
        self.jumps.1 = starts;
        self.set_starts();
    }

    fn set_starts(&mut self) {
        let starts = self.jumps.0.into_iter().chain(self.jumps.1.iter().copied()).collect();
        self.state.inbox().starts = starts;
        self.read(None, false);
    }

    /// Reads now: ahead of the playhead, and of `at` when the transport is about to go
    /// there. With `wait`, returns once that is in memory, or after `WAIT` at the latest.
    pub fn read(&mut self, at: Option<f64>, wait: bool) {
        let mut inbox = self.state.inbox();
        if inbox.spans.is_empty() {
            return;
        }
        let now = Instant::now();
        if let Some(at) = at {
            inbox.want = Some((at, now));
        }
        inbox.asked += 1;
        if self.by_hand || !self.running {
            drop(inbox);
            self.state.pass();
            return;
        }
        let serial = inbox.asked;
        if wait {
            inbox.waiting = Some(now);
        }
        self.state.wake.notify_one();
        while wait && inbox.served < serial {
            let left = WAIT.saturating_sub(now.elapsed());
            if left.is_zero() {
                break;
            }
            inbox = self.state.done.wait_timeout(inbox, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    /// A pass on this thread, for a device stepped by hand.
    pub fn pump(&mut self) {
        if self.by_hand && !self.state.inbox().spans.is_empty() {
            self.state.pass();
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        // Not joined: it may be waiting for the disk.
        self.state.inbox().quit = true;
        self.state.wake.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::processor::{Cmd, Processor};

    #[test]
    fn a_playhead_past_what_was_read_is_counted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("take.wav");
        crate::save_wav(&path, 48_000, &vec![0.25; 2 * 48_000 * 10]).unwrap();
        let audio = Arc::new(crate::AudioCache::new(&dir.path().join("cache")).open(&path, "", true).unwrap());
        assert!(audio.mapped());
        let span = Span { start: 0.0, end: 10.0, audio, offset: 0.0, reversed: false, warp: None, speed: None };
        assert_eq!(span.frames(1.0, 2.0), Some(((0.9 * 48_000.0) as usize, (2.1 * 48_000.0) as usize)));
        assert_eq!(span.frames(11.0, 12.0), None);

        let (mut processor, mut control) = Processor::new(Arc::new(Plan::empty(48_000.0)));
        let mut reader = Reader::new(control.shared.clone(), true);
        reader.set_spans(vec![span]);
        control.send(Cmd::Play);
        let mut play = |secs: f64| {
            let mut block = vec![0.0f32; 2 * 480];
            (0..(secs * 100.0) as usize).for_each(|_| processor.process(&mut block, 2));
        };
        // Read for every second played: never late.
        for _ in 0..3 {
            reader.pump();
            play(1.0);
        }
        assert_eq!(reader.late(), 0);
        reader.pump();
        assert!(reader.ahead(control.shared.pos()).is_some_and(|s| s > 1.9));
        // Three seconds without a pass: the playhead is past the two that were read.
        play(3.0);
        reader.pump();
        assert_eq!(reader.late(), 1);
        // A place asked for is read before the transport is there, and is not late.
        reader.read(Some(8.0), true);
        control.send(Cmd::Seek(8.0));
        play(0.5);
        reader.pump();
        assert_eq!(reader.late(), 1);
    }
}
