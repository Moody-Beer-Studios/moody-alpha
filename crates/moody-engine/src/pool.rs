//! Audio threads that help the device's own with a block (ARCHITECTURE §7): workers that
//! take tracks whose feeders are done off a ready list, so that independent tracks run side
//! by side. Between blocks a worker spins a little, then sleeps until the next one.
//!
//! The pool knows nothing of tracks: a block is a `Task` that each thread runs until there
//! is nothing left to take. The thread that hands it out runs it too, waits until all of it
//! is done, and until every worker has let go of it, so that a task may borrow what lives
//! only for the block.

use crate::processor::Lane;
use crate::workgroup::Workgroup;
use assert_no_alloc::assert_no_alloc;
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{JoinHandle, Thread};
use std::time::{Duration, Instant};

/// How long a worker that finished a block keeps looking for the next before it sleeps:
/// waking one costs a few tens of microseconds, which a block of a small buffer has not to
/// spare, but spinning through a whole buffer would keep a core busy for nothing.
const SPIN: Duration = Duration::from_micros(30);
/// How long the thread that handed out a block spins for the rest of it before it gives way
/// between looks.
const HOLD: Duration = Duration::from_micros(20);

/// A block's work, run by every thread that takes part until there is nothing left to take.
/// How many pieces of it the thread did.
pub(crate) trait Task: Sync {
    fn run(&self, lane: &mut Lane) -> usize;
}

/// How many threads mix, the device's own among them, and how much work a block must have
/// had for them to be woken: below it, the device's thread mixes alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Threads {
    pub count: usize,
    pub parallel_from: Duration,
}

impl Default for Threads {
    /// `MOODY_AUDIO_THREADS`, or as many as the machine has fast cores.
    fn default() -> Self {
        let count = std::env::var("MOODY_AUDIO_THREADS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or_else(fast_cores);
        Threads { count: count.max(1), parallel_from: Duration::from_micros(100) }
    }
}

impl Threads {
    /// One thread: every track on the device's, as before there was a pool.
    pub const ONE: Threads = Threads { count: 1, parallel_from: Duration::ZERO };
}

/// The machine's performance cores (Apple silicon's efficiency cores would be the slow part
/// of every block), or all its cores where it does not say.
fn fast_cores() -> usize {
    #[cfg(target_os = "macos")]
    {
        let mut n: libc::c_int = 0;
        let mut size = size_of::<libc::c_int>();
        // SAFETY: the name is a C string and the result an int of the size said.
        let ok = unsafe {
            libc::sysctlbyname(
                c"hw.perflevel0.physicalcpu".as_ptr(),
                &mut n as *mut _ as *mut libc::c_void,
                &mut size,
                std::ptr::null_mut(),
                0,
            )
        } == 0;
        if ok && n > 0 {
            return n as usize;
        }
    }
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// What the workers and the thread that hands out blocks share.
pub struct Workers {
    /// Counted up for every block handed out.
    block: AtomicU64,
    /// No block is being handed out: what `task` points at may be gone.
    closed: AtomicBool,
    /// Workers that may be looking at `task`.
    inside: AtomicUsize,
    /// The block's work. Written only while `closed` and nobody is `inside`.
    task: UnsafeCell<Option<*const (dyn Task + 'static)>>,
    /// The workers, to wake, and whether each sleeps.
    threads: OnceLock<Box<[Thread]>>,
    sleeping: Box<[AtomicBool]>,
    /// How many workers take part, and the work below which none is woken, in nanoseconds.
    active: AtomicUsize,
    parallel_from: AtomicU64,
    quit: AtomicBool,
    /// The device's workgroup and its buffer's length, for the workers to join and keep time
    /// with, counted up at each change.
    device: Mutex<(Option<Workgroup>, f64)>,
    device_changed: AtomicU64,
    /// Pieces of work the workers did, for whoever wants to know they help.
    helped: AtomicU64,
}

// SAFETY: `task` is written by the one thread that hands out blocks while no worker can be
// reading it (see `run`), and read by workers only while a block is open.
unsafe impl Sync for Workers {}
// SAFETY: as for Sync; the task pointer is only followed by a worker while its block is open.
unsafe impl Send for Workers {}

impl Workers {
    /// Whether a block whose tracks took `work_ns` last time is worth waking the workers for.
    pub(crate) fn worth(&self, work_ns: u64) -> bool {
        self.active.load(SeqCst) > 0 && work_ns >= self.parallel_from.load(SeqCst)
    }

    /// Runs `task` on the calling thread and on the workers, and comes back once all of it is
    /// done and no worker holds it any longer. `done` says whether all of it is done (the
    /// task's threads may still be finishing what they took). Real-time safe.
    pub(crate) fn run(&self, task: &dyn Task, lane: &mut Lane, done: impl Fn() -> bool) {
        // SAFETY: the last block was closed and nobody was inside it (the end of this
        // function), so no worker reads `task` until `closed` is false again. The pointer is
        // only followed while this call lasts.
        unsafe {
            let task = std::mem::transmute::<*const (dyn Task + '_), *const (dyn Task + 'static)>(task);
            *self.task.get() = Some(task);
        }
        self.closed.store(false, SeqCst);
        self.block.fetch_add(1, SeqCst);
        let active = self.active.load(SeqCst);
        if let Some(threads) = self.threads.get() {
            for (thread, sleeping) in threads.iter().zip(&self.sleeping).take(active) {
                if sleeping.load(SeqCst) {
                    thread.unpark();
                }
            }
        }
        let _ = task.run(lane);
        // Gives way after a moment: what the workers wait on may be a plug-in's helper, which
        // needs a core that this thread would otherwise hold.
        let hold = Instant::now() + HOLD;
        while !done() {
            if Instant::now() < hold {
                std::hint::spin_loop();
            } else {
                std::thread::yield_now();
            }
        }
        self.closed.store(true, SeqCst);
        while self.inside.load(SeqCst) != 0 {
            std::hint::spin_loop();
        }
    }

    fn work(&self, index: usize, lane: &mut Lane) {
        let mut seen = self.block.load(SeqCst);
        let mut changed = 0;
        let mut membership = None;
        let mut spin_until = Instant::now();
        loop {
            if self.quit.load(SeqCst) {
                break;
            }
            let device = self.device_changed.load(SeqCst);
            if device != changed {
                changed = device;
                let (group, period) = self.device.lock().map(|d| (d.0.clone(), d.1)).unwrap_or((None, 0.0));
                if let Some(old) = membership.take() {
                    crate::workgroup::leave(old);
                }
                if period > 0.0 {
                    crate::workgroup::realtime(period);
                }
                membership = group.and_then(crate::workgroup::join);
            }
            let block = self.block.load(SeqCst);
            if block != seen {
                seen = block;
                if index >= self.active.load(SeqCst) {
                    continue;
                }
                self.inside.fetch_add(1, SeqCst);
                if !self.closed.load(SeqCst) {
                    // SAFETY: open, so `task` is the block's and lives until this thread is
                    // no longer inside.
                    if let Some(task) = unsafe { *self.task.get() } {
                        // SAFETY: as above: the block is open, so the task lives.
                        let did = assert_no_alloc(|| unsafe { (*task).run(lane) });
                        self.helped.fetch_add(did as u64, SeqCst);
                    }
                }
                self.inside.fetch_sub(1, SeqCst);
                spin_until = Instant::now() + SPIN;
                continue;
            }
            if Instant::now() < spin_until {
                for _ in 0..64 {
                    std::hint::spin_loop();
                }
                continue;
            }
            self.sleeping[index].store(true, SeqCst);
            if self.block.load(SeqCst) == seen && !self.quit.load(SeqCst) && self.device_changed.load(SeqCst) == changed {
                std::thread::park();
            }
            self.sleeping[index].store(false, SeqCst);
        }
        if let Some(old) = membership.take() {
            crate::workgroup::leave(old);
        }
    }

    fn wake_all(&self) {
        for thread in self.threads.get().into_iter().flatten() {
            thread.unpark();
        }
    }
}

/// The workers of an engine. Dropping it ends them, once each is out of the block it is in.
pub struct Pool {
    workers: Arc<Workers>,
    handles: Vec<JoinHandle<()>>,
}

impl Pool {
    /// Workers for `threads`: one fewer than its count, the device's own thread being the
    /// last. None for one thread.
    pub fn new(threads: Threads) -> Option<Pool> {
        let n = threads.count.saturating_sub(1);
        if n == 0 {
            return None;
        }
        let workers = Arc::new(Workers {
            block: AtomicU64::new(0),
            closed: AtomicBool::new(true),
            inside: AtomicUsize::new(0),
            task: UnsafeCell::new(None),
            threads: OnceLock::new(),
            sleeping: (0..n).map(|_| AtomicBool::new(false)).collect(),
            active: AtomicUsize::new(n),
            parallel_from: AtomicU64::new(threads.parallel_from.as_nanos() as u64),
            quit: AtomicBool::new(false),
            device: Mutex::new((None, 0.0)),
            device_changed: AtomicU64::new(0),
            helped: AtomicU64::new(0),
        });
        let mut handles = Vec::with_capacity(n);
        for index in 0..n {
            let workers = workers.clone();
            let spawned = std::thread::Builder::new().name(format!("moody-audio-{}", index + 1)).spawn(move || {
                let mut lane = Lane::new();
                workers.work(index, &mut lane);
            });
            match spawned {
                Ok(handle) => handles.push(handle),
                Err(_) => break,
            }
        }
        // A worker that could not be made is never woken.
        workers.active.store(handles.len(), SeqCst);
        let _ = workers.threads.set(handles.iter().map(|h| h.thread().clone()).collect());
        Some(Pool { workers, handles })
    }

    pub(crate) fn workers(&self) -> Arc<Workers> {
        self.workers.clone()
    }

    /// The threads it mixes with, the device's own among them.
    pub fn threads(&self) -> usize {
        self.handles.len() + 1
    }

    /// How many pieces of work (tracks) the workers have done, the device's thread not counted.
    pub fn helped(&self) -> u64 {
        self.workers.helped.load(SeqCst)
    }

    pub fn set_parallel_from(&self, from: Duration) {
        self.workers.parallel_from.store(from.as_nanos() as u64, SeqCst);
    }

    /// The device the blocks are for: the workers join its workgroup and keep time with its
    /// buffer of `period` seconds, or leave it when there is none.
    pub fn set_device(&self, group: Option<Workgroup>, period: f64) {
        if let Ok(mut device) = self.workers.device.lock() {
            *device = (group, period);
        }
        self.workers.device_changed.fetch_add(1, SeqCst);
        self.workers.wake_all();
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.workers.quit.store(true, SeqCst);
        self.workers.wake_all();
        for handle in self.handles.drain(..) {
            let _ = handle.join();
        }
    }
}
