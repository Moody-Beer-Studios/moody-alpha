//! What Moody's audio thread and a helper's share: one block in POSIX shared memory. It
//! holds what a call of `Fx` carries (the audio in place, the parameter values and resets
//! since the last, the notes, the transport) and two words the sides wake each other on.
//!
//! The words are futexes (`os_sync_wait_on_address`, macOS 14.4): a wait is on the memory
//! itself, so it crosses the processes and takes a time limit, and neither waiting nor
//! waking allocates or locks. They are looked up when first needed rather than linked, so
//! that Moody still starts on a system without them.
//!
//! The sides take turns with all but the words: Moody has the block until it asks (counts
//! `req` up), the helper until it has done (sets `done` to what was asked).

use std::cell::UnsafeCell;
use std::ffi::{CString, c_int, c_void};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

use moody_dsp::midi::{MidiEvent, Transport};

/// The most frames one ask carries; a longer block goes in pieces.
pub const MAX_FRAMES: usize = 8192;
/// Parameter values and resets one ask carries; `PARAM_ROOM` of them may be values, so
/// that a reset always finds room.
pub const MAX_OPS: usize = 1024;
pub const PARAM_ROOM: usize = 1000;
/// As much MIDI as a block takes in process.
pub const MAX_NOTES: usize = moody_dsp::midi::MOST_EVENTS;

/// What an ask is for.
pub const STEREO: u32 = 0;
pub const MONO: u32 = 1;
pub const IDLE: u32 = 2;

/// Something to do before the block is played, in the order it was called for.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Op {
    pub kind: u32,
    pub id: u32,
    pub value: f64,
}

pub const OP_PARAM: u32 = 0;
pub const OP_RESET: u32 = 1;

/// A `MidiEvent`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Note {
    pub frame: u32,
    pub bytes: [u8; 3],
    _pad: u8,
}

impl Note {
    pub fn new(frame: u32, bytes: [u8; 3]) -> Note {
        Note { frame, bytes, _pad: 0 }
    }

    pub fn event(&self) -> MidiEvent {
        MidiEvent { frame: self.frame, bytes: self.bytes }
    }
}

/// A `Transport`, laid out for both sides.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Place {
    playing: u32,
    looping: u32,
    bar: u32,
    beats: u32,
    beat_note: u32,
    _pad: u32,
    bpm: f64,
    beat: f64,
    secs: f64,
    bar_beat: f64,
    loop_start: f64,
    loop_end: f64,
}

impl From<&Transport> for Place {
    fn from(t: &Transport) -> Place {
        let (loop_start, loop_end) = t.looping.unwrap_or_default();
        Place {
            playing: t.playing as u32,
            looping: t.looping.is_some() as u32,
            bar: t.bar,
            beats: t.signature.0,
            beat_note: t.signature.1,
            _pad: 0,
            bpm: t.bpm,
            beat: t.beat,
            secs: t.secs,
            bar_beat: t.bar_beat,
            loop_start,
            loop_end,
        }
    }
}

impl From<&Place> for Transport {
    fn from(p: &Place) -> Transport {
        Transport {
            playing: p.playing != 0,
            bpm: p.bpm,
            beat: p.beat,
            secs: p.secs,
            bar_beat: p.bar_beat,
            bar: p.bar,
            signature: (p.beats, p.beat_note),
            looping: (p.looping != 0).then_some((p.loop_start, p.loop_end)),
            key: None,
        }
    }
}

/// All of the block but its words: an ask, and in the same place what came of it.
#[repr(C)]
pub struct Body {
    pub kind: u32,
    pub frames: u32,
    pub ops: u32,
    pub notes: u32,
    /// `Fx::notes` was called for this block, with however many.
    pub notes_given: u32,
    /// `Fx::transport` was called since the last ask.
    pub place_given: u32,
    /// From the helper: it played the ask. Not when its audio half was busy on its main
    /// thread or gone; Moody then counts the block as missed and sends what it carried again.
    pub played: u32,
    pub place: Place,
    /// From the helper: the plug-in's tail now, seconds as bits.
    pub tail: u64,
    /// From the helper: when its audio thread had the ask and when it was done with it, on
    /// `now`'s clock. What lies between is the plug-in's own work.
    pub seen_at: u64,
    pub done_at: u64,
    pub op: [Op; MAX_OPS],
    pub note: [Note; MAX_NOTES],
    /// The audio, played in place; a mono ask has only `l`.
    pub l: [f32; MAX_FRAMES],
    pub r: [f32; MAX_FRAMES],
}

#[repr(C)]
pub struct Block {
    /// The ask Moody is at: one more for every one.
    pub req: AtomicU32,
    /// The ask the helper has done.
    pub done: AtomicU32,
    /// Whether each side sleeps on its word, so that the other makes the call to wake it
    /// only when it must.
    pub helper_parked: AtomicU32,
    pub host_parked: AtomicU32,
    /// The helper's audio thread is to end.
    pub quit: AtomicU32,
    /// The workgroup the helper's audio thread is in: the number Moody gave it with it, 0
    /// while it is in none.
    pub workgroup: AtomicU32,
    body: UnsafeCell<Body>,
}

impl Block {
    /// The block's body.
    ///
    /// # Safety
    /// Only the side whose turn it is calls it (see the module's comment), and holds no
    /// other reference to the body.
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn body(&self) -> &mut Body {
        // SAFETY: as the caller says.
        unsafe { &mut *self.body.get() }
    }
}

/// A mapping of the block: made by Moody, opened by its name in the helper.
pub struct Region {
    ptr: *mut Block,
    name: String,
    /// The name is still there to be taken away.
    named: bool,
}

// SAFETY: the mapping lives as long as the region; what is in it is atomics, and a body the
// two sides take turns with.
unsafe impl Send for Region {}
// SAFETY: as for Send.
unsafe impl Sync for Region {}

impl Region {
    /// A new block, all zeroes, under a name of its own.
    pub fn create() -> std::io::Result<Region> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        // macOS takes names of up to 31 bytes.
        let name = format!("/moody-{}-{}", std::process::id(), COUNT.fetch_add(1, SeqCst));
        Self::map(&name, true)
    }

    pub fn open(name: &str) -> std::io::Result<Region> {
        Self::map(name, false)
    }

    fn map(name: &str, create: bool) -> std::io::Result<Region> {
        let error = std::io::Error::last_os_error;
        let c = CString::new(name).map_err(|_| std::io::Error::other("a name with a nul byte"))?;
        let size = size_of::<Block>();
        // SAFETY: plain POSIX shared memory; a new object is all zeroes, which is a valid
        // `Block`, and one opened by name is checked for its size.
        unsafe {
            let flags = if create { libc::O_CREAT | libc::O_EXCL | libc::O_RDWR } else { libc::O_RDWR };
            let fd = libc::shm_open(c.as_ptr(), flags, 0o600 as libc::c_uint);
            if fd < 0 {
                return Err(error());
            }
            let sized = if create {
                libc::ftruncate(fd, size as libc::off_t) == 0
            } else {
                let mut stat: libc::stat = std::mem::zeroed();
                libc::fstat(fd, &mut stat) == 0 && stat.st_size as usize >= size
            };
            if !sized {
                let e = if create { error() } else { std::io::Error::other("the block is smaller than this build's") };
                libc::close(fd);
                if create {
                    libc::shm_unlink(c.as_ptr());
                }
                return Err(e);
            }
            let ptr = libc::mmap(std::ptr::null_mut(), size, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd, 0);
            let e = error();
            libc::close(fd);
            if ptr == libc::MAP_FAILED {
                if create {
                    libc::shm_unlink(c.as_ptr());
                }
                return Err(e);
            }
            // Its pages are in memory for good before an audio thread first touches them.
            libc::mlock(ptr, size);
            Ok(Region { ptr: ptr as *mut Block, name: name.to_owned(), named: create })
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Takes the name away, once both sides have the block: the memory lives on while
    /// either has it mapped, and goes with them however they end.
    pub fn unlink(&mut self) {
        if std::mem::take(&mut self.named)
            && let Ok(c) = CString::new(self.name.as_str())
        {
            // SAFETY: a name this process made.
            unsafe { libc::shm_unlink(c.as_ptr()) };
        }
    }
}

impl std::ops::Deref for Region {
    type Target = Block;

    fn deref(&self) -> &Block {
        // SAFETY: mapped for the region's life.
        unsafe { &*self.ptr }
    }
}

impl Drop for Region {
    fn drop(&mut self) {
        self.unlink();
        // SAFETY: the mapping made in `map`.
        unsafe { libc::munmap(self.ptr as *mut c_void, size_of::<Block>()) };
    }
}

unsafe extern "C" {
    fn clock_gettime_nsec_np(clock: libc::clockid_t) -> u64;
}

/// Nanoseconds on a clock that both processes read the same, without a system call.
pub fn now() -> u64 {
    // SAFETY: no arguments to get wrong.
    unsafe { clock_gettime_nsec_np(libc::CLOCK_UPTIME_RAW) }
}

type Wait = unsafe extern "C" fn(*mut c_void, u64, usize, u32, u32, u64) -> c_int;
type Wake = unsafe extern "C" fn(*mut c_void, usize, u32) -> c_int;

/// The system's wait and wake on a word of shared memory.
#[derive(Clone, Copy)]
pub struct Futex {
    wait: Wait,
    wake: Wake,
}

impl Futex {
    /// None on a system that has none (before macOS 14.4): there plug-ins are hosted in
    /// process.
    pub fn find() -> Option<Futex> {
        static FOUND: OnceLock<Option<Futex>> = OnceLock::new();
        *FOUND.get_or_init(|| {
            // SAFETY: looking up two functions of the system's by their names; when they are
            // there they have these signatures (`os/os_sync_wait_on_address.h`).
            unsafe {
                let wait = libc::dlsym(libc::RTLD_DEFAULT, c"os_sync_wait_on_address_with_timeout".as_ptr());
                let wake = libc::dlsym(libc::RTLD_DEFAULT, c"os_sync_wake_by_address_any".as_ptr());
                (!wait.is_null() && !wake.is_null()).then(|| Futex {
                    wait: std::mem::transmute::<*mut c_void, Wait>(wait),
                    wake: std::mem::transmute::<*mut c_void, Wake>(wake),
                })
            }
        })
    }

    /// Sets `word` and wakes the other side if it sleeps on it.
    pub fn post(&self, word: &AtomicU32, value: u32, other_parked: &AtomicU32) {
        word.store(value, SeqCst);
        if other_parked.load(SeqCst) != 0 {
            // SAFETY: the word is in the shared mapping.
            unsafe { (self.wake)(word.as_ptr() as *mut c_void, 4, libc::OS_SYNC_WAKE_BY_ADDRESS_SHARED) };
        }
    }

    /// Wakes the side that sleeps on `word`, which has not changed: for it to look at
    /// something else.
    pub fn wake(&self, word: &AtomicU32) {
        // SAFETY: the word is in the shared mapping.
        unsafe { (self.wake)(word.as_ptr() as *mut c_void, 4, libc::OS_SYNC_WAKE_BY_ADDRESS_SHARED) };
    }

    /// Sleeps while `word` is `old`, for `ns` at most. It may come back early for nothing:
    /// the caller looks at the word again.
    pub fn sleep(&self, word: &AtomicU32, old: u32, parked: &AtomicU32, ns: u64) {
        parked.store(1, SeqCst);
        if word.load(SeqCst) == old {
            // SAFETY: the word is in the shared mapping; a wake, the time running out and a
            // return for nothing all lead the caller back to its check.
            unsafe {
                (self.wait)(
                    word.as_ptr() as *mut c_void,
                    old as u64,
                    4,
                    libc::OS_SYNC_WAIT_ON_ADDRESS_SHARED,
                    libc::OS_CLOCK_MACH_ABSOLUTE_TIME,
                    ns.max(1),
                );
            }
        }
        parked.store(0, SeqCst);
    }
}

/// Gives this thread the class a render's thread has (`moody_engine::render::render_class`):
/// for a plug-in that renders offline, at no deadline and behind the audio and the window.
pub fn background() {
    // SAFETY: sets the class of the calling thread only.
    unsafe {
        libc::pthread_set_qos_class_self_np(moody_engine::render::render_class(), 0);
    }
}

/// Makes this thread a real-time one, as an audio device's thread is: it works every
/// `period_secs` and must be done within that.
pub fn realtime(period_secs: f64) -> bool {
    // libc points at the `mach2` crate for this; two numbers are not worth a crate.
    #[allow(deprecated)]
    let (numer, denom) = {
        let mut timebase = libc::mach_timebase_info { numer: 0, denom: 0 };
        // SAFETY: fills the struct.
        unsafe { libc::mach_timebase_info(&mut timebase) };
        (timebase.numer.max(1) as f64, timebase.denom.max(1) as f64)
    };
    let ticks = |secs: f64| (secs * 1e9 * denom / numer) as u32;
    let mut policy = libc::thread_time_constraint_policy {
        period: ticks(period_secs),
        computation: ticks(period_secs * 0.5),
        constraint: ticks(period_secs),
        preemptible: 1,
    };
    // SAFETY: the policy struct is the one this flavour takes, with its count.
    unsafe {
        libc::thread_policy_set(
            libc::pthread_mach_thread_np(libc::pthread_self()),
            libc::THREAD_TIME_CONSTRAINT_POLICY as libc::thread_policy_flavor_t,
            &mut policy as *mut _ as libc::thread_policy_t,
            libc::THREAD_TIME_CONSTRAINT_POLICY_COUNT,
        ) == 0
    }
}
