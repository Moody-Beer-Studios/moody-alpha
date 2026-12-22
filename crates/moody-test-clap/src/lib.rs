//! A CLAP plug-in that Moody's host is tested against, written on `clap-sys` alone.
//!
//! It holds three plug-ins:
//! - `moody.test.gain`: stereo gain with a latency, a tail, state, and read-only parameters
//!   that report back to the host (the output peak, how often the host called it on the
//!   wrong thread, how often it was activated). Setting its latency, or its restart
//!   parameter, makes it ask the host for a restart; the new latency holds from the next
//!   activation, as CLAP has it;
//!   It offers mono ports as well (`clap.audio-ports-config`: `Stereo` and `Mono`);
//! - `moody.test.mono`: the same with mono ports;
//! - `moody.test.synth`: an instrument with a note input (CLAP notes and MIDI) and no audio
//!   input: a voice per note, a cosine at the note's pitch from the note-on's frame at a
//!   quarter of its velocity, ended at the note-off's. Read-only parameters say how many
//!   notes it was given, the last controller (`SYNTH_CC`: number × 1000 + value), and the
//!   transport it was told (tempo, beat, playing);
//! - `moody.test.many`: the stereo gain with over a hundred more parameters, grouped in
//!   modules, among them a stepped one, an enum and a read-only one, for the mixer's panel.
//!
//! A bundle whose file name contains `editor` holds three more, gains with editors
//! (`clap.gui`, macOS only; see `gui.rs`) and three more parameters (timer ticks, calls
//! made off the main thread, and a request the editor makes of the host at its next timer):
//! - `moody.test.editor`: an embedded, resizable editor;
//! - `moody.test.editor-broken`: one whose `create` fails;
//! - `moody.test.editor-floating`: one that only floats.
//!
//! They are strict about the host, as real plug-ins are (one logged "host misbehaving:
//! Host called clap_plugin_note_ports.info() with an index out of bounds"): what CLAP
//! forbids is counted per kind (`Bad`) for the whole library and read through
//! `moody_test_clap_misbehaviour`, so that a test can ask for none. The gains have the
//! note ports extension with no port, as effects do.
//!
//! Setting `MOODY_TEST_CLAP` to `crash` or `hang`, or naming the bundle so that its file name
//! contains `crash` or `hang`, makes loading the bundle kill the process or never return. The
//! bundle name is what tests use, as it needs no change to the environment. One whose name
//! contains `slow` takes `SLOW_MS` over its entry's `init` and over creating each plug-in, as
//! big plug-ins take long to load; one whose name contains `heavy` takes as long over saving
//! its state.

#![allow(non_upper_case_globals)]

use std::ffi::{CStr, c_char, c_void};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use clap_sys::entry::clap_plugin_entry;
use clap_sys::events::*;
#[cfg(target_os = "macos")]
mod gui;

use clap_sys::ext::audio_ports::*;
use clap_sys::ext::audio_ports_config::*;
#[cfg(target_os = "macos")]
use clap_sys::ext::gui::{CLAP_EXT_GUI, clap_host_gui};
use clap_sys::ext::latency::*;
use clap_sys::ext::note_ports::*;
use clap_sys::ext::params::*;
use clap_sys::ext::render::*;
use clap_sys::ext::state::*;
use clap_sys::ext::tail::*;
use clap_sys::ext::thread_check::*;
#[cfg(target_os = "macos")]
use clap_sys::ext::timer_support::{CLAP_EXT_TIMER_SUPPORT, clap_host_timer_support};
use clap_sys::factory::plugin_factory::*;
use clap_sys::host::clap_host;
use clap_sys::id::{CLAP_INVALID_ID, clap_id};
use clap_sys::plugin::*;
use clap_sys::process::*;
use clap_sys::stream::*;
use clap_sys::version::CLAP_VERSION;

/// Frames of delay the gain plug-ins add until their latency is set.
pub const LATENCY: usize = 64;
/// Frames the gain plug-ins say they keep sounding.
pub const TAIL: u32 = 2400;

pub const PARAM_GAIN: u32 = 0;
pub const PARAM_PEAK: u32 = 1;
pub const PARAM_THREAD_ERRORS: u32 = 2;
pub const PARAM_LATENCY: u32 = 3;
pub const PARAM_ACTIVATIONS: u32 = 4;
pub const PARAM_RESTART: u32 = 5;
const PARAMS_COUNT: u32 = 6;
/// The ids of the many plug-in's own parameters start here.
pub const EXTRA_BASE: u32 = 100;
/// Bands of three parameters each (frequency, gain, Q), then the four of `Dynamics`.
const BANDS: u32 = 36;
const EXTRA_COUNT: u32 = BANDS * 3 + 4;
/// The id of `Dynamics/Mode`, an enum of `MODES`, and of the read-only `Dynamics/Reduction`.
pub const PARAM_MODE: u32 = EXTRA_BASE + BANDS * 3 + 1;
pub const PARAM_REDUCTION: u32 = EXTRA_BASE + BANDS * 3 + 3;
const MODES: [&str; 3] = ["Clean", "Warm", "Hot"];
/// The editors' own: how often their timer fired, how many of their calls came off the main
/// thread, and what to ask the host at the next timer (`gui::request`).
pub const PARAM_TICKS: u32 = 6;
pub const PARAM_GUI_THREAD_ERRORS: u32 = 7;
pub const PARAM_GUI_REQUEST: u32 = 8;
const EDITOR_PARAMS_COUNT: u32 = 9;
/// The synth's read-only parameters.
pub const SYNTH_NOTES: u32 = 0;
pub const SYNTH_CC: u32 = 1;
pub const SYNTH_TEMPO: u32 = 2;
pub const SYNTH_BEAT: u32 = 3;
pub const SYNTH_PLAYING: u32 = 4;
const SYNTH_PARAMS: [&str; 5] = ["Notes", "Last controller", "Tempo", "Beat", "Playing"];
/// The most latency it can be set to.
const MAX_LATENCY: u32 = 1 << 16;

const STATE_MAGIC: &[u8; 4] = b"MTC1";

struct Strings<const N: usize>([*const c_char; N]);
// SAFETY: the pointers are to static string literals, never written.
unsafe impl<const N: usize> Sync for Strings<N> {}

static GAIN_FEATURES: Strings<4> = Strings([c"audio-effect".as_ptr(), c"utility".as_ptr(), c"stereo".as_ptr(), std::ptr::null()]);
static MONO_FEATURES: Strings<4> = Strings([c"audio-effect".as_ptr(), c"utility".as_ptr(), c"mono".as_ptr(), std::ptr::null()]);
static SYNTH_FEATURES: Strings<3> = Strings([c"instrument".as_ptr(), c"synthesizer".as_ptr(), std::ptr::null()]);

const fn descriptor(id: &'static CStr, name: &'static CStr, features: *const *const c_char) -> clap_plugin_descriptor {
    clap_plugin_descriptor {
        clap_version: CLAP_VERSION,
        id: id.as_ptr(),
        name: name.as_ptr(),
        vendor: c"Moody".as_ptr(),
        url: c"".as_ptr(),
        manual_url: c"".as_ptr(),
        support_url: c"".as_ptr(),
        version: c"1.0.0".as_ptr(),
        description: c"A plug-in for Moody's tests".as_ptr(),
        features,
    }
}

static DESCRIPTORS: [clap_plugin_descriptor; 7] = [
    descriptor(c"moody.test.gain", c"Test Gain", GAIN_FEATURES.0.as_ptr()),
    descriptor(c"moody.test.mono", c"Test Mono Gain", MONO_FEATURES.0.as_ptr()),
    descriptor(c"moody.test.synth", c"Test Synth", SYNTH_FEATURES.0.as_ptr()),
    descriptor(c"moody.test.many", c"Test Many", GAIN_FEATURES.0.as_ptr()),
    descriptor(c"moody.test.editor", c"Test Editor", GAIN_FEATURES.0.as_ptr()),
    descriptor(c"moody.test.editor-broken", c"Test Broken Editor", GAIN_FEATURES.0.as_ptr()),
    descriptor(c"moody.test.editor-floating", c"Test Floating Editor", GAIN_FEATURES.0.as_ptr()),
];

/// What a host may not do, as this plug-in can tell.
#[derive(Clone, Copy)]
enum Bad {
    /// A port, configuration or parameter asked for by an index that is not there.
    Index,
    /// A call on the wrong thread, as the host's own thread check has it.
    Thread,
    /// A call in the wrong state: processing while not active or not started, activating
    /// twice, destroying or reconfiguring while active.
    State,
    /// Events out of order in a block.
    Order,
    /// An event at or past the block's frame count.
    Time,
    /// A parameter id that does not exist, or a value for one that is read-only.
    Param,
    /// A note or MIDI event for a plug-in without note ports, or for a port it has not.
    Notes,
    /// A block longer than `activate` allowed, or buffers that do not fit the ports.
    Buffers,
}

const BAD_NAMES: [&str; 8] = [
    "an index out of bounds",
    "a call on the wrong thread",
    "a call in the wrong state",
    "events out of order",
    "an event past the end of its block",
    "a parameter that does not exist or is read-only",
    "a note event for a port that does not exist",
    "a block or buffers that do not fit",
];

static BAD: [AtomicU32; 8] = [const { AtomicU32::new(0) }; 8];

/// Counts a misbehaviour of the host. Nothing is allocated: it may be the audio thread.
fn bad(kind: Bad) {
    BAD[kind as usize].fetch_add(1, Ordering::Relaxed);
}

/// What the host did to the plug-ins of this library that CLAP forbids, a line per kind
/// with how often ("an index out of bounds ×1"), written to `buf` as far as it fits; the
/// length of all of it. Nothing when it behaved.
///
/// # Safety
/// `buf` must be writable for `len` bytes, or null with `len` 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn moody_test_clap_misbehaviour(buf: *mut u8, len: usize) -> usize {
    let mut text = String::new();
    for (name, count) in BAD_NAMES.iter().zip(&BAD) {
        let count = count.load(Ordering::Relaxed);
        if count > 0 {
            text.push_str(&format!("{name} ×{count}\n"));
        }
    }
    let n = text.len().min(len);
    if n > 0 {
        // SAFETY: the caller's buffer holds `len` bytes.
        unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), buf, n) };
    }
    text.len()
}

/// Whether this copy of the library offers the plug-ins with editors.
static EDITORS: AtomicBool = AtomicBool::new(false);

/// How long a `slow` bundle takes over its entry and over creating a plug-in.
pub const SLOW_MS: u64 = 300;
static SLOW: AtomicBool = AtomicBool::new(false);

fn dawdle() {
    if SLOW.load(Ordering::Relaxed) {
        std::thread::sleep(std::time::Duration::from_millis(SLOW_MS));
    }
}

/// A bundle whose name has `heavy` in it takes `SLOW_MS` over saving its state, as plug-ins
/// with much to save do.
static HEAVY: AtomicBool = AtomicBool::new(false);

/// How many of `DESCRIPTORS` a bundle without editors offers: all but the last three.
const WITHOUT_EDITORS: usize = 4;

fn offered() -> usize {
    if EDITORS.load(Ordering::Relaxed) { DESCRIPTORS.len() } else { WITHOUT_EDITORS }
}

/// A parameter of the many plug-in: name, module, flags, min, max, default.
fn extra(index: u32) -> Option<(String, String, u32, f64, f64, f64)> {
    const AUTO: u32 = CLAP_PARAM_IS_AUTOMATABLE;
    let band = index / 3;
    Some(match index {
        _ if band < BANDS => {
            let module = format!("EQ/Band {}", band + 1);
            match index % 3 {
                0 => ("Frequency".into(), module, AUTO, 20.0, 20_000.0, 1000.0),
                1 => ("Gain".into(), module, AUTO, -18.0, 18.0, 0.0),
                _ => ("Q".into(), module, AUTO, 0.1, 10.0, 0.7),
            }
        }
        _ => {
            let module = "Dynamics".to_string();
            match index - BANDS * 3 {
                0 => ("Threshold".into(), module, AUTO, -60.0, 0.0, -12.0),
                1 => ("Mode".into(), module, AUTO | CLAP_PARAM_IS_STEPPED | CLAP_PARAM_IS_ENUM, 0.0, 2.0, 0.0),
                2 => ("Oversampling".into(), module, AUTO | CLAP_PARAM_IS_STEPPED, 1.0, 8.0, 2.0),
                3 => ("Reduction".into(), module, CLAP_PARAM_IS_READONLY, 0.0, 24.0, 0.0),
                _ => return None,
            }
        }
    })
}

/// The many plug-in's text for a value of one of its own parameters.
fn extra_text(index: u32, value: f64) -> String {
    if index < BANDS * 3 {
        return match index % 3 {
            0 => format!("{value:.0} Hz"),
            1 => format!("{value:+.1} dB"),
            _ => format!("{value:.2}"),
        };
    }
    match index - BANDS * 3 {
        0 | 3 => format!("{value:.1} dB"),
        1 => MODES[(value.round() as usize).min(MODES.len() - 1)].to_string(),
        _ => format!("{}×", value.round()),
    }
}

#[unsafe(no_mangle)]
pub static clap_entry: clap_plugin_entry = clap_plugin_entry {
    clap_version: CLAP_VERSION,
    init: Some(entry_init),
    deinit: Some(entry_deinit),
    get_factory: Some(entry_get_factory),
};

static FACTORY: clap_plugin_factory = clap_plugin_factory {
    get_plugin_count: Some(factory_count),
    get_plugin_descriptor: Some(factory_descriptor),
    create_plugin: Some(factory_create),
};

unsafe extern "C" fn entry_init(path: *const c_char) -> bool {
    let from_env = std::env::var("MOODY_TEST_CLAP").unwrap_or_default();
    // SAFETY: the host passes a nul-terminated path.
    let path = if path.is_null() { String::new() } else { unsafe { CStr::from_ptr(path) }.to_string_lossy().into_owned() };
    let name = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if from_env == "crash" || name.contains("crash") {
        die();
    }
    if from_env == "hang" || name.contains("hang") {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }
    EDITORS.store(name.contains("editor"), Ordering::Relaxed);
    SLOW.store(name.contains("slow"), Ordering::Relaxed);
    HEAVY.store(name.contains("heavy"), Ordering::Relaxed);
    dawdle();
    true
}

/// Ends the process the way a crash does, but by SIGKILL: an abort or a segfault would make
/// macOS write a crash report outside the test's temporary directories.
fn die() -> ! {
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn getpid() -> i32;
            fn kill(pid: i32, sig: i32) -> i32;
        }
        // SAFETY: plain libc calls on our own process.
        unsafe {
            kill(getpid(), 9);
        }
    }
    std::process::abort()
}

unsafe extern "C" fn entry_deinit() {}

unsafe extern "C" fn entry_get_factory(id: *const c_char) -> *const c_void {
    // SAFETY: the host passes a nul-terminated id.
    if unsafe { CStr::from_ptr(id) } == CLAP_PLUGIN_FACTORY_ID { &FACTORY as *const _ as *const c_void } else { std::ptr::null() }
}

unsafe extern "C" fn factory_count(_: *const clap_plugin_factory) -> u32 {
    offered() as u32
}

unsafe extern "C" fn factory_descriptor(_: *const clap_plugin_factory, index: u32) -> *const clap_plugin_descriptor {
    DESCRIPTORS[..offered()].get(index as usize).map_or(std::ptr::null(), |d| d as *const _)
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Gain { channels: usize },
    Synth,
}

/// What editor a plug-in has.
#[derive(Clone, Copy, PartialEq)]
enum GuiKind {
    None,
    Embedded,
    Broken,
    Floating,
}

struct Plugin {
    clap: clap_plugin,
    host: *const clap_host,
    thread_check: *const clap_host_thread_check,
    host_latency: *const clap_host_latency,
    #[cfg(target_os = "macos")]
    host_gui: *const clap_host_gui,
    #[cfg(target_os = "macos")]
    host_timers: *const clap_host_timer_support,
    kind: Kind,
    /// Its place in `DESCRIPTORS`.
    desc_index: usize,
    /// Between `activate` and `deactivate`.
    active: bool,
    /// Between `start_processing` and `stop_processing`.
    processing: bool,
    /// The longest block `activate` allowed.
    max_frames: u32,
    gui: GuiKind,
    #[cfg(target_os = "macos")]
    editor: gui::Editor,
    ticks: AtomicU32,
    gui_thread_errors: AtomicU32,
    gui_request: AtomicU32,
    /// Shared between threads: the host reads it on the main thread while the audio thread sets it.
    gain: AtomicU64,
    peak: AtomicU64,
    thread_errors: AtomicU32,
    /// The latency reported, fixed while active, and the one set for the next activation.
    latency: AtomicU32,
    next_latency: AtomicU32,
    activations: AtomicU32,
    /// The many plug-in's own parameters, by index from `EXTRA_BASE`; empty for the others.
    extra: Vec<AtomicU64>,
    delay: Vec<Vec<f32>>,
    pos: usize,
    /// The synth's: its voices (channel, key, phase, level), its rate, and what it says.
    voices: Vec<(i16, i16, f64, f32)>,
    rate: f64,
    synth: [AtomicU64; 5],
}

unsafe extern "C" fn factory_create(
    _: *const clap_plugin_factory,
    host: *const clap_host,
    id: *const c_char,
) -> *const clap_plugin {
    dawdle();
    // SAFETY: the host passes a nul-terminated id.
    let id = unsafe { CStr::from_ptr(id) };
    // SAFETY: the descriptors' ids are C string literals.
    let Some(index) = DESCRIPTORS[..offered()].iter().position(|d| unsafe { CStr::from_ptr(d.id) } == id) else {
        return std::ptr::null();
    };
    let kind = match index {
        1 => Kind::Gain { channels: 1 },
        2 => Kind::Synth,
        _ => Kind::Gain { channels: 2 },
    };
    let gui = match index {
        4 => GuiKind::Embedded,
        5 => GuiKind::Broken,
        6 => GuiKind::Floating,
        _ => GuiKind::None,
    };
    let extras = if index == 3 { EXTRA_COUNT } else { 0 };
    let extra = (0..extras).map(|i| AtomicU64::new(extra(i).map_or(0.0, |e| e.5).to_bits())).collect();
    let plugin = Box::new(Plugin {
        clap: clap_plugin {
            desc: &DESCRIPTORS[index],
            plugin_data: std::ptr::null_mut(),
            init: Some(plugin_init),
            destroy: Some(plugin_destroy),
            activate: Some(plugin_activate),
            deactivate: Some(plugin_deactivate),
            start_processing: Some(plugin_start),
            stop_processing: Some(plugin_stop),
            reset: Some(plugin_reset),
            process: Some(plugin_process),
            get_extension: Some(plugin_extension),
            on_main_thread: Some(plugin_on_main_thread),
        },
        host,
        thread_check: std::ptr::null(),
        host_latency: std::ptr::null(),
        #[cfg(target_os = "macos")]
        host_gui: std::ptr::null(),
        #[cfg(target_os = "macos")]
        host_timers: std::ptr::null(),
        kind,
        desc_index: index,
        active: false,
        gui,
        #[cfg(target_os = "macos")]
        editor: gui::Editor::default(),
        ticks: AtomicU32::new(0),
        gui_thread_errors: AtomicU32::new(0),
        gui_request: AtomicU32::new(0),
        gain: AtomicU64::new(1f64.to_bits()),
        peak: AtomicU64::new(0f64.to_bits()),
        thread_errors: AtomicU32::new(0),
        latency: AtomicU32::new(LATENCY as u32),
        next_latency: AtomicU32::new(LATENCY as u32),
        activations: AtomicU32::new(0),
        extra,
        delay: Vec::new(),
        pos: 0,
        voices: Vec::with_capacity(128),
        rate: 48_000.0,
        synth: Default::default(),
        processing: false,
        max_frames: 0,
    });
    let plugin = Box::into_raw(plugin);
    INSTANCES.fetch_add(1, Ordering::Relaxed);
    // SAFETY: just allocated; plugin_data lets every callback find the box again.
    unsafe {
        (*plugin).clap.plugin_data = plugin as *mut c_void;
        &(*plugin).clap
    }
}

/// The plug-in behind a `clap_plugin` pointer.
///
/// # Safety
/// `p` must come from `factory_create` and not be destroyed.
unsafe fn this<'a>(p: *const clap_plugin) -> &'a mut Plugin {
    // SAFETY: as the caller says.
    unsafe { &mut *((*p).plugin_data as *mut Plugin) }
}

impl Plugin {
    fn gain(&self) -> f64 {
        f64::from_bits(self.gain.load(Ordering::Relaxed))
    }

    fn check(&self, main: bool) {
        if self.thread_check.is_null() {
            return;
        }
        // SAFETY: the host's extension stays valid for the plug-in's life.
        let ok = unsafe {
            let tc = &*self.thread_check;
            if main { tc.is_main_thread.unwrap()(self.host) } else { tc.is_audio_thread.unwrap()(self.host) }
        };
        if !ok {
            self.thread_errors.fetch_add(1, Ordering::Relaxed);
            bad(Bad::Thread);
        }
    }

    /// Counts `kind` unless `ok`.
    fn must(&self, ok: bool, kind: Bad) {
        if !ok {
            bad(kind);
        }
    }

    /// Whether a value may be sent for parameter `id`: it exists and is not read-only.
    fn settable(&self, id: u32) -> bool {
        match self.kind {
            Kind::Synth => false,
            Kind::Gain { .. } => match id {
                PARAM_GAIN | PARAM_LATENCY | PARAM_RESTART => true,
                PARAM_GUI_REQUEST => self.gui != GuiKind::None,
                id => {
                    let index = id.wrapping_sub(EXTRA_BASE);
                    (index as usize) < self.extra.len()
                        && extra(index).is_some_and(|(_, _, flags, ..)| flags & CLAP_PARAM_IS_READONLY == 0)
                }
            },
        }
    }

    /// Looks at the events of a block of `frames` (a flush has none: `None`) as a strict
    /// plug-in would: in order, inside the block, for parameters and ports that exist.
    ///
    /// # Safety
    /// `events` is the host's list, valid for the call, or null.
    unsafe fn inspect(&self, events: *const clap_input_events, frames: Option<u32>) {
        if events.is_null() {
            return;
        }
        // SAFETY: the host's event list is valid for this call.
        unsafe {
            let list = &*events;
            let mut last = 0;
            for i in 0..list.size.unwrap()(events) {
                let e = &*list.get.unwrap()(events, i);
                self.must(e.time >= last, Bad::Order);
                last = last.max(e.time);
                // An empty block's events are at its frame 0.
                self.must(frames.is_none_or(|n| e.time < n.max(1)), Bad::Time);
                if e.space_id != CLAP_CORE_EVENT_SPACE_ID {
                    continue;
                }
                let port = match e.type_ {
                    CLAP_EVENT_PARAM_VALUE => {
                        let value = &*(e as *const clap_event_header as *const clap_event_param_value);
                        self.must(self.settable(value.param_id), Bad::Param);
                        continue;
                    }
                    CLAP_EVENT_NOTE_ON | CLAP_EVENT_NOTE_OFF | CLAP_EVENT_NOTE_CHOKE => {
                        (*(e as *const clap_event_header as *const clap_event_note)).port_index
                    }
                    CLAP_EVENT_MIDI => (*(e as *const clap_event_header as *const clap_event_midi)).port_index as i16,
                    _ => continue,
                };
                self.must(self.kind == Kind::Synth && port == 0, Bad::Notes);
            }
        }
    }

    fn apply(&self, event: *const clap_event_header) {
        // SAFETY: the host gives valid events; the type says which struct it is.
        unsafe {
            if (*event).space_id == CLAP_CORE_EVENT_SPACE_ID && (*event).type_ == CLAP_EVENT_PARAM_VALUE {
                let event = &*(event as *const clap_event_param_value);
                match event.param_id {
                    PARAM_GAIN => self.gain.store(event.value.clamp(0.0, 4.0).to_bits(), Ordering::Relaxed),
                    PARAM_LATENCY => {
                        let frames = event.value.clamp(0.0, MAX_LATENCY as f64) as u32;
                        if self.next_latency.swap(frames, Ordering::Relaxed) != frames {
                            self.request_restart();
                        }
                    }
                    PARAM_RESTART => self.request_restart(),
                    PARAM_GUI_REQUEST => self.gui_request.store(event.value as u32, Ordering::Relaxed),
                    id => {
                        let index = id.wrapping_sub(EXTRA_BASE);
                        if let (Some(slot), Some((_, _, flags, min, max, _))) = (self.extra.get(index as usize), extra(index))
                            && flags & CLAP_PARAM_IS_READONLY == 0
                        {
                            let value = event.value.clamp(min, max);
                            let value = if flags & CLAP_PARAM_IS_STEPPED != 0 { value.round() } else { value };
                            slot.store(value.to_bits(), Ordering::Relaxed);
                        }
                    }
                }
            }
        }
    }

    /// Callable from any thread.
    fn request_restart(&self) {
        // SAFETY: the host outlives the plug-in.
        unsafe { (*self.host).request_restart.unwrap()(self.host) }
    }

    fn apply_all(&self, events: *const clap_input_events) {
        if events.is_null() {
            return;
        }
        // SAFETY: the host's event list is valid for this call.
        unsafe {
            let list = &*events;
            for i in 0..list.size.unwrap()(events) {
                self.apply(list.get.unwrap()(events, i));
            }
        }
    }
}

unsafe extern "C" fn plugin_init(p: *const clap_plugin) -> bool {
    // SAFETY: called by the host on a live plug-in; the host's get_extension is valid.
    unsafe {
        let plugin = this(p);
        let host = &*plugin.host;
        plugin.thread_check = host.get_extension.unwrap()(plugin.host, CLAP_EXT_THREAD_CHECK.as_ptr()) as *const _;
        plugin.host_latency = host.get_extension.unwrap()(plugin.host, CLAP_EXT_LATENCY.as_ptr()) as *const _;
        #[cfg(target_os = "macos")]
        if plugin.gui != GuiKind::None {
            plugin.host_gui = host.get_extension.unwrap()(plugin.host, CLAP_EXT_GUI.as_ptr()) as *const _;
            plugin.host_timers = host.get_extension.unwrap()(plugin.host, CLAP_EXT_TIMER_SUPPORT.as_ptr()) as *const _;
        }
        plugin.check(true);
    }
    true
}

unsafe extern "C" fn plugin_destroy(p: *const clap_plugin) {
    // SAFETY: called by the host on a live plug-in.
    let plugin = unsafe { this(p) };
    plugin.check(true);
    plugin.must(!plugin.active, Bad::State);
    // SAFETY: the box made in factory_create, dropped once.
    unsafe { drop(Box::from_raw((*p).plugin_data as *mut Plugin)) }
    INSTANCES.fetch_sub(1, Ordering::Relaxed);
}

/// How many instances of this library there are now: made and not yet destroyed.
static INSTANCES: AtomicU32 = AtomicU32::new(0);

#[unsafe(no_mangle)]
pub extern "C" fn moody_test_clap_instances() -> u32 {
    INSTANCES.load(Ordering::Relaxed)
}

unsafe extern "C" fn plugin_activate(p: *const clap_plugin, rate: f64, min: u32, max: u32) -> bool {
    // SAFETY: called by the host on a live plug-in.
    let plugin = unsafe { this(p) };
    plugin.rate = rate;
    plugin.check(true);
    plugin.must(!plugin.active, Bad::State);
    plugin.must(rate > 0.0 && min >= 1 && min <= max, Bad::Buffers);
    plugin.active = true;
    plugin.max_frames = max;
    plugin.activations.fetch_add(1, Ordering::Relaxed);
    let latency = plugin.next_latency.load(Ordering::Relaxed);
    if plugin.latency.swap(latency, Ordering::Relaxed) != latency && !plugin.host_latency.is_null() {
        // SAFETY: the host's extension is valid for the plug-in's life; `changed` is
        // allowed while activating.
        unsafe { (*plugin.host_latency).changed.unwrap()(plugin.host) }
    }
    if let Kind::Gain { channels } = plugin.kind {
        plugin.delay = vec![vec![0.0; latency as usize]; channels];
        plugin.pos = 0;
    }
    true
}

unsafe extern "C" fn plugin_deactivate(p: *const clap_plugin) {
    // SAFETY: called by the host on a live plug-in.
    let plugin = unsafe { this(p) };
    plugin.check(true);
    plugin.must(plugin.active && !plugin.processing, Bad::State);
    plugin.active = false;
}

unsafe extern "C" fn plugin_start(p: *const clap_plugin) -> bool {
    // SAFETY: called by the host on a live plug-in.
    let plugin = unsafe { this(p) };
    plugin.check(false);
    plugin.must(plugin.active && !plugin.processing, Bad::State);
    plugin.processing = true;
    true
}

unsafe extern "C" fn plugin_stop(p: *const clap_plugin) {
    // SAFETY: called by the host on a live plug-in.
    let plugin = unsafe { this(p) };
    plugin.check(false);
    plugin.must(plugin.active && plugin.processing, Bad::State);
    plugin.processing = false;
}

unsafe extern "C" fn plugin_reset(p: *const clap_plugin) {
    // SAFETY: called by the host on a live plug-in.
    let plugin = unsafe { this(p) };
    plugin.check(false);
    plugin.must(plugin.active, Bad::State);
    for line in &mut plugin.delay {
        line.fill(0.0);
    }
}

unsafe extern "C" fn plugin_process(p: *const clap_plugin, process: *const clap_process) -> clap_process_status {
    // SAFETY: the host's process struct and its buffers are valid for this call, with the
    // channel counts our ports declared.
    unsafe {
        let plugin = this(p);
        plugin.check(false);
        let process = &*process;
        plugin.must(plugin.active && plugin.processing, Bad::State);
        plugin.must(process.frames_count <= plugin.max_frames, Bad::Buffers);
        let (ins, outs) = match plugin.kind {
            Kind::Gain { .. } => (1, 1),
            Kind::Synth => (0, 1),
        };
        let fits = process.audio_inputs_count == ins
            && process.audio_outputs_count == outs
            && !process.audio_outputs.is_null()
            && (ins == 0 || !process.audio_inputs.is_null());
        plugin.must(fits, Bad::Buffers);
        plugin.inspect(process.in_events, Some(process.frames_count));
        if !fits {
            return CLAP_PROCESS_ERROR;
        }
        plugin.apply_all(process.in_events);
        let frames = process.frames_count as usize;
        let Kind::Gain { channels } = plugin.kind else {
            synth(plugin, process, frames);
            return CLAP_PROCESS_CONTINUE;
        };
        let gain = plugin.gain() as f32;
        let input = &*process.audio_inputs;
        let output = &*process.audio_outputs;
        plugin.must(input.channel_count as usize == channels && output.channel_count as usize == channels, Bad::Buffers);
        let mut peak = 0f32;
        let start = plugin.pos;
        for c in 0..channels {
            let src = std::slice::from_raw_parts(*input.data32.add(c), frames);
            let dst = std::slice::from_raw_parts_mut(*output.data32.add(c), frames);
            let line = &mut plugin.delay[c];
            let mut pos = start;
            for (s, d) in src.iter().zip(dst.iter_mut()) {
                let x = *s;
                if line.is_empty() {
                    *d = x * gain;
                } else {
                    *d = line[pos] * gain;
                    line[pos] = x;
                    pos = (pos + 1) % line.len();
                }
                peak = peak.max(d.abs());
            }
            plugin.pos = pos;
        }
        let peak = peak as f64;
        // The many plug-in's read-only reduction moves by itself, with the sound.
        if let Some(reduction) = plugin.extra.get((PARAM_REDUCTION - EXTRA_BASE) as usize) {
            reduction.store((peak * 12.0).min(24.0).to_bits(), Ordering::Relaxed);
        }
        if (peak - f64::from_bits(plugin.peak.load(Ordering::Relaxed))).abs() > 1e-9 && !process.out_events.is_null() {
            plugin.peak.store(peak.to_bits(), Ordering::Relaxed);
            let event = clap_event_param_value {
                header: clap_event_header {
                    size: size_of::<clap_event_param_value>() as u32,
                    time: 0,
                    space_id: CLAP_CORE_EVENT_SPACE_ID,
                    type_: CLAP_EVENT_PARAM_VALUE,
                    flags: 0,
                },
                param_id: PARAM_PEAK,
                cookie: std::ptr::null_mut(),
                note_id: -1,
                port_index: -1,
                channel: -1,
                key: -1,
                value: peak,
            };
            let out = &*process.out_events;
            out.try_push.unwrap()(process.out_events, &event.header);
        }
        CLAP_PROCESS_CONTINUE
    }
}

/// The synth's block: its voices, started and ended by the events on their frames.
///
/// # Safety
/// `process` is the host's, valid for the call, with a stereo output.
unsafe fn synth(plugin: &mut Plugin, process: &clap_process, frames: usize) {
    // SAFETY: as the caller says.
    unsafe {
        if let Some(t) = process.transport.as_ref() {
            let beats = t.song_pos_beats as f64 / clap_sys::fixedpoint::CLAP_BEATTIME_FACTOR as f64;
            plugin.synth[SYNTH_TEMPO as usize].store(t.tempo.to_bits(), Ordering::Relaxed);
            plugin.synth[SYNTH_BEAT as usize].store(beats.to_bits(), Ordering::Relaxed);
            let playing = if t.flags & CLAP_TRANSPORT_IS_PLAYING != 0 { 1.0f64 } else { 0.0 };
            plugin.synth[SYNTH_PLAYING as usize].store(playing.to_bits(), Ordering::Relaxed);
        }
        let out = &*process.audio_outputs;
        let (l, r) =
            (std::slice::from_raw_parts_mut(*out.data32, frames), std::slice::from_raw_parts_mut(*out.data32.add(1), frames));
        let events = process.in_events;
        let count = if events.is_null() { 0 } else { (*events).size.unwrap()(events) };
        let mut next = 0;
        for i in 0..frames {
            while next < count {
                let e = (*events).get.unwrap()(events, next);
                if (*e).time as usize > i {
                    break;
                }
                next += 1;
                if (*e).space_id != CLAP_CORE_EVENT_SPACE_ID {
                    continue;
                }
                let (on, ch, key, vel) = match (*e).type_ {
                    CLAP_EVENT_NOTE_ON | CLAP_EVENT_NOTE_OFF => {
                        let n = &*(e as *const clap_event_note);
                        ((*e).type_ == CLAP_EVENT_NOTE_ON, n.channel, n.key, n.velocity as f32)
                    }
                    CLAP_EVENT_MIDI => {
                        let m = &*(e as *const clap_event_midi);
                        match m.data[0] & 0xf0 {
                            0x90 if m.data[2] > 0 => (true, (m.data[0] & 15) as i16, m.data[1] as i16, m.data[2] as f32 / 127.0),
                            0x80 | 0x90 => (false, (m.data[0] & 15) as i16, m.data[1] as i16, 0.0),
                            0xb0 => {
                                let cc = m.data[1] as f64 * 1000.0 + m.data[2] as f64;
                                plugin.synth[SYNTH_CC as usize].store(cc.to_bits(), Ordering::Relaxed);
                                continue;
                            }
                            _ => continue,
                        }
                    }
                    _ => continue,
                };
                if on {
                    let notes = &plugin.synth[SYNTH_NOTES as usize];
                    notes.store((f64::from_bits(notes.load(Ordering::Relaxed)) + 1.0).to_bits(), Ordering::Relaxed);
                    if plugin.voices.len() < plugin.voices.capacity() {
                        plugin.voices.push((ch, key, 0.0, vel * 0.25));
                    }
                } else {
                    plugin.voices.retain(|v| !(v.0 == ch && v.1 == key));
                }
            }
            let mut x = 0.0f32;
            for v in &mut plugin.voices {
                x += v.3 * v.2.cos() as f32;
                v.2 += std::f64::consts::TAU * 440.0 * 2f64.powf((v.1 as f64 - 69.0) / 12.0) / plugin.rate;
            }
            l[i] = x;
            r[i] = x;
        }
    }
}

static SYNTH_PARAMS_EXT: clap_plugin_params = clap_plugin_params {
    count: Some(synth_count),
    get_info: Some(synth_info),
    get_value: Some(synth_value),
    value_to_text: Some(params_to_text_synth),
    text_to_value: None,
    flush: None,
};

unsafe extern "C" fn synth_count(_: *const clap_plugin) -> u32 {
    SYNTH_PARAMS.len() as u32
}

unsafe extern "C" fn synth_info(_: *const clap_plugin, index: u32, info: *mut clap_param_info) -> bool {
    let Some(name) = SYNTH_PARAMS.get(index as usize) else {
        bad(Bad::Index);
        return false;
    };
    // SAFETY: the host passes a writable info struct.
    let info = unsafe { &mut *info };
    info.id = index;
    info.flags = CLAP_PARAM_IS_READONLY;
    info.cookie = std::ptr::null_mut();
    copy_str(&mut info.name, name);
    copy_str(&mut info.module, "");
    (info.min_value, info.max_value, info.default_value) = (0.0, 1e9, 0.0);
    true
}

unsafe extern "C" fn synth_value(p: *const clap_plugin, id: u32, out: *mut f64) -> bool {
    // SAFETY: the host passes a live plug-in and a writable value.
    let Some(value) = (unsafe { this(p) }).synth.get(id as usize) else {
        bad(Bad::Param);
        return false;
    };
    // SAFETY: as above.
    unsafe { *out = f64::from_bits(value.load(Ordering::Relaxed)) };
    true
}

unsafe extern "C" fn params_to_text_synth(_: *const clap_plugin, id: u32, value: f64, out: *mut c_char, capacity: u32) -> bool {
    if id as usize >= SYNTH_PARAMS.len() || capacity == 0 {
        bad(Bad::Param);
        return false;
    }
    // SAFETY: the host gives a buffer of `capacity` bytes.
    copy_str(unsafe { std::slice::from_raw_parts_mut(out, capacity as usize) }, &format!("{value}"));
    true
}

unsafe extern "C" fn plugin_on_main_thread(p: *const clap_plugin) {
    // SAFETY: called by the host on a live plug-in.
    unsafe { this(p) }.check(true);
}

static PARAMS: clap_plugin_params = clap_plugin_params {
    count: Some(params_count),
    get_info: Some(params_info),
    get_value: Some(params_value),
    value_to_text: Some(params_to_text),
    text_to_value: Some(params_from_text),
    flush: Some(params_flush),
};
static STATE: clap_plugin_state = clap_plugin_state { save: Some(state_save), load: Some(state_load) };
static LATENCY_EXT: clap_plugin_latency = clap_plugin_latency { get: Some(latency_get) };
static TAIL_EXT: clap_plugin_tail = clap_plugin_tail { get: Some(tail_get) };
static RENDER_EXT: clap_plugin_render =
    clap_plugin_render { has_hard_realtime_requirement: Some(render_hard_realtime), set: Some(render_set) };

/// How many instances of this library were told to render offline (`clap.render`).
static OFFLINE: AtomicU32 = AtomicU32::new(0);

#[unsafe(no_mangle)]
pub extern "C" fn moody_test_clap_offline() -> u32 {
    OFFLINE.load(Ordering::Relaxed)
}

unsafe extern "C" fn render_hard_realtime(_: *const clap_plugin) -> bool {
    false
}

unsafe extern "C" fn render_set(_: *const clap_plugin, mode: clap_plugin_render_mode) -> bool {
    if mode == CLAP_RENDER_OFFLINE {
        OFFLINE.fetch_add(1, Ordering::Relaxed);
    }
    true
}
static AUDIO_PORTS: clap_plugin_audio_ports = clap_plugin_audio_ports { count: Some(ports_count), get: Some(ports_get) };
static PORTS_CONFIG: clap_plugin_audio_ports_config =
    clap_plugin_audio_ports_config { count: Some(configs_count), get: Some(configs_get), select: Some(configs_select) };

/// Whether a plug-in offers the `Stereo` and `Mono` configurations: the stereo gains do.
fn configurable(plugin: &Plugin) -> bool {
    plugin.kind != Kind::Synth && plugin.desc_index != 1
}

unsafe extern "C" fn configs_count(p: *const clap_plugin) -> u32 {
    // SAFETY: called by the host on a live plug-in.
    let plugin = unsafe { this(p) };
    plugin.check(true);
    if configurable(plugin) { 2 } else { 0 }
}

unsafe extern "C" fn configs_get(p: *const clap_plugin, index: u32, config: *mut clap_audio_ports_config) -> bool {
    // SAFETY: called by the host on a live plug-in with a writable config.
    let (plugin, config) = unsafe { (this(p), &mut *config) };
    plugin.check(true);
    if index > 1 || !configurable(plugin) {
        bad(Bad::Index);
        return false;
    }
    let channels = 2 - index;
    config.id = index;
    copy_str(&mut config.name, if index == 0 { "Stereo" } else { "Mono" });
    config.input_port_count = 1;
    config.output_port_count = 1;
    config.has_main_input = true;
    config.main_input_channel_count = channels;
    config.main_input_port_type = if channels == 1 { CLAP_PORT_MONO.as_ptr() } else { CLAP_PORT_STEREO.as_ptr() };
    config.has_main_output = true;
    config.main_output_channel_count = channels;
    config.main_output_port_type = config.main_input_port_type;
    true
}

/// On the main thread while deactivated, as CLAP has it; refused otherwise.
unsafe extern "C" fn configs_select(p: *const clap_plugin, id: clap_id) -> bool {
    // SAFETY: called by the host on a live plug-in.
    let plugin = unsafe { this(p) };
    plugin.check(true);
    plugin.must(!plugin.active, Bad::State);
    plugin.must(id <= 1 && configurable(plugin), Bad::Index);
    if id > 1 || !configurable(plugin) || plugin.active {
        return false;
    }
    plugin.kind = Kind::Gain { channels: 2 - id as usize };
    true
}
static NOTE_PORTS: clap_plugin_note_ports = clap_plugin_note_ports { count: Some(notes_count), get: Some(notes_get) };

unsafe extern "C" fn plugin_extension(p: *const clap_plugin, id: *const c_char) -> *const c_void {
    // SAFETY: the host passes a nul-terminated id for a live plug-in.
    let (id, kind, gui) = unsafe { (CStr::from_ptr(id), this(p).kind, this(p).gui) };
    let gain = kind != Kind::Synth;
    #[cfg(target_os = "macos")]
    if gui != GuiKind::None {
        if id == CLAP_EXT_GUI {
            return &gui::GUI as *const _ as _;
        } else if id == CLAP_EXT_TIMER_SUPPORT {
            return &gui::TIMER as *const _ as _;
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = gui;
    let ext: *const c_void = if id == CLAP_EXT_AUDIO_PORTS {
        &AUDIO_PORTS as *const _ as _
    } else if id == CLAP_EXT_AUDIO_PORTS_CONFIG && gain {
        &PORTS_CONFIG as *const _ as _
    } else if id == CLAP_EXT_NOTE_PORTS {
        &NOTE_PORTS as *const _ as _
    } else if id == CLAP_EXT_PARAMS && gain {
        &PARAMS as *const _ as _
    } else if id == CLAP_EXT_PARAMS {
        &SYNTH_PARAMS_EXT as *const _ as _
    } else if id == CLAP_EXT_STATE && gain {
        &STATE as *const _ as _
    } else if id == CLAP_EXT_LATENCY && gain {
        &LATENCY_EXT as *const _ as _
    } else if id == CLAP_EXT_TAIL && gain {
        &TAIL_EXT as *const _ as _
    } else if id == CLAP_EXT_RENDER && gain {
        &RENDER_EXT as *const _ as _
    } else {
        std::ptr::null()
    };
    ext
}

unsafe extern "C" fn params_count(p: *const clap_plugin) -> u32 {
    // SAFETY: called by the host on a live plug-in.
    count(unsafe { this(p) })
}

/// How many parameters of its own a plug-in has, before the many plug-in's extra ones.
fn own_count(plugin: &Plugin) -> u32 {
    if plugin.gui == GuiKind::None { PARAMS_COUNT } else { EDITOR_PARAMS_COUNT }
}

fn count(plugin: &Plugin) -> u32 {
    own_count(plugin) + plugin.extra.len() as u32
}

/// Whether `id` names one of the plug-in's parameters.
fn has_param(plugin: &Plugin, id: u32) -> bool {
    id < own_count(plugin) || (id.wrapping_sub(EXTRA_BASE) as usize) < plugin.extra.len()
}

fn copy_str(dst: &mut [c_char], s: &str) {
    let n = s.len().min(dst.len() - 1);
    for (d, b) in dst.iter_mut().zip(&s.as_bytes()[..n]) {
        *d = *b as c_char;
    }
    dst[n] = 0;
}

unsafe extern "C" fn params_info(p: *const clap_plugin, index: u32, info: *mut clap_param_info) -> bool {
    // SAFETY: the host passes a live plug-in and a writable info struct.
    let (plugin, info) = unsafe { (this(p), &mut *info) };
    plugin.check(true);
    if index >= count(plugin) {
        bad(Bad::Index);
        return false;
    }
    let own = own_count(plugin);
    let hidden = CLAP_PARAM_IS_READONLY | CLAP_PARAM_IS_STEPPED | CLAP_PARAM_IS_HIDDEN;
    let (name, module, flags, min, max, default) = match index {
        _ if index >= own => match extra(index - own) {
            Some(found) => found,
            None => return false,
        },
        0 => ("Gain".into(), String::new(), CLAP_PARAM_IS_AUTOMATABLE, 0.0, 4.0, 1.0),
        1 => ("Peak".into(), String::new(), CLAP_PARAM_IS_READONLY, 0.0, 4.0, 0.0),
        2 => ("Thread errors".into(), String::new(), hidden, 0.0, 1e9, 0.0),
        3 => ("Latency".into(), String::new(), CLAP_PARAM_IS_STEPPED, 0.0, MAX_LATENCY as f64, LATENCY as f64),
        4 => ("Activations".into(), String::new(), hidden, 0.0, 1e9, 0.0),
        5 => ("Restart".into(), String::new(), CLAP_PARAM_IS_STEPPED | CLAP_PARAM_IS_HIDDEN, 0.0, 1.0, 0.0),
        6 => ("Timer ticks".into(), String::new(), hidden, 0.0, 1e9, 0.0),
        7 => ("Editor thread errors".into(), String::new(), hidden, 0.0, 1e9, 0.0),
        8 => ("Editor request".into(), String::new(), CLAP_PARAM_IS_STEPPED | CLAP_PARAM_IS_HIDDEN, 0.0, 5.0, 0.0),
        _ => return false,
    };
    info.id = if index < own { index } else { EXTRA_BASE + index - own };
    info.flags = flags;
    info.cookie = std::ptr::null_mut();
    copy_str(&mut info.name, &name);
    copy_str(&mut info.module, &module);
    info.min_value = min;
    info.max_value = max;
    info.default_value = default;
    true
}

unsafe extern "C" fn params_value(p: *const clap_plugin, id: u32, out: *mut f64) -> bool {
    // SAFETY: the host passes a live plug-in and a writable value.
    unsafe {
        let plugin = this(p);
        plugin.check(true);
        if !has_param(plugin, id) {
            bad(Bad::Param);
            return false;
        }
        *out = match id {
            PARAM_GAIN => plugin.gain(),
            PARAM_PEAK => f64::from_bits(plugin.peak.load(Ordering::Relaxed)),
            PARAM_THREAD_ERRORS => plugin.thread_errors.load(Ordering::Relaxed) as f64,
            PARAM_LATENCY => plugin.next_latency.load(Ordering::Relaxed) as f64,
            PARAM_ACTIVATIONS => plugin.activations.load(Ordering::Relaxed) as f64,
            PARAM_RESTART | PARAM_GUI_REQUEST => 0.0,
            PARAM_TICKS => plugin.ticks.load(Ordering::Relaxed) as f64,
            PARAM_GUI_THREAD_ERRORS => plugin.gui_thread_errors.load(Ordering::Relaxed) as f64,
            id => match plugin.extra.get(id.wrapping_sub(EXTRA_BASE) as usize) {
                Some(value) => f64::from_bits(value.load(Ordering::Relaxed)),
                None => return false,
            },
        };
    }
    true
}

unsafe extern "C" fn params_to_text(p: *const clap_plugin, id: u32, value: f64, out: *mut c_char, capacity: u32) -> bool {
    let index = id.wrapping_sub(EXTRA_BASE);
    // SAFETY: called by the host on a live plug-in.
    if !has_param(unsafe { this(p) }, id) || capacity == 0 {
        bad(Bad::Param);
        return false;
    }
    let text = if id < EXTRA_BASE { format!("{value:.2}") } else { extra_text(index, value) };
    // SAFETY: the host gives a buffer of `capacity` bytes.
    copy_str(unsafe { std::slice::from_raw_parts_mut(out, capacity as usize) }, &text);
    true
}

unsafe extern "C" fn params_from_text(p: *const clap_plugin, id: u32, text: *const c_char, out: *mut f64) -> bool {
    // SAFETY: called by the host on a live plug-in.
    let plugin = unsafe { this(p) };
    plugin.must(has_param(plugin, id), Bad::Param);
    // SAFETY: the host passes a nul-terminated text and a writable value.
    let text = unsafe { CStr::from_ptr(text) }.to_string_lossy();
    match text.trim().parse::<f64>() {
        Ok(v) if id == PARAM_GAIN => {
            // SAFETY: as above.
            unsafe { *out = v };
            true
        }
        _ => false,
    }
}

unsafe extern "C" fn params_flush(p: *const clap_plugin, input: *const clap_input_events, _: *const clap_output_events) {
    // SAFETY: called by the host on a live plug-in, with a list valid for the call.
    unsafe {
        let plugin = this(p);
        // On the audio thread while active, else on the main thread.
        plugin.check(!plugin.active);
        plugin.must(!plugin.processing || plugin.active, Bad::State);
        plugin.inspect(input, None);
        plugin.apply_all(input);
    }
}

unsafe extern "C" fn state_save(p: *const clap_plugin, stream: *const clap_ostream) -> bool {
    // SAFETY: the host passes a live plug-in and a valid stream.
    unsafe {
        let plugin = this(p);
        plugin.check(true);
        if HEAVY.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(SLOW_MS));
        }
        let mut bytes = STATE_MAGIC.to_vec();
        bytes.extend_from_slice(&plugin.gain().to_le_bytes());
        let mut done = 0;
        while done < bytes.len() {
            let n = (*stream).write.unwrap()(stream, bytes[done..].as_ptr() as *const c_void, (bytes.len() - done) as u64);
            if n <= 0 {
                return false;
            }
            done += n as usize;
        }
    }
    true
}

unsafe extern "C" fn state_load(p: *const clap_plugin, stream: *const clap_istream) -> bool {
    // SAFETY: the host passes a live plug-in and a valid stream.
    unsafe {
        let plugin = this(p);
        plugin.check(true);
        let mut bytes = [0u8; 12];
        let mut done = 0;
        while done < bytes.len() {
            let n = (*stream).read.unwrap()(stream, bytes[done..].as_mut_ptr() as *mut c_void, (bytes.len() - done) as u64);
            if n <= 0 {
                return false;
            }
            done += n as usize;
        }
        if &bytes[..4] != STATE_MAGIC {
            return false;
        }
        let gain = f64::from_le_bytes(bytes[4..].try_into().unwrap());
        plugin.gain.store(gain.to_bits(), Ordering::Relaxed);
    }
    true
}

unsafe extern "C" fn latency_get(p: *const clap_plugin) -> u32 {
    // SAFETY: called by the host on a live plug-in.
    let plugin = unsafe { this(p) };
    plugin.check(true);
    plugin.latency.load(Ordering::Relaxed)
}

unsafe extern "C" fn tail_get(_: *const clap_plugin) -> u32 {
    TAIL
}

unsafe extern "C" fn ports_count(p: *const clap_plugin, is_input: bool) -> u32 {
    // SAFETY: called by the host on a live plug-in.
    match unsafe { this(p) }.kind {
        Kind::Synth if is_input => 0,
        _ => 1,
    }
}

unsafe extern "C" fn ports_get(p: *const clap_plugin, index: u32, is_input: bool, info: *mut clap_audio_port_info) -> bool {
    // SAFETY: called by the host on a live plug-in with a writable info struct.
    let (kind, info) = unsafe { (this(p).kind, &mut *info) };
    if index != 0 || (kind == Kind::Synth && is_input) {
        bad(Bad::Index);
        return false;
    }
    let channels = match kind {
        Kind::Gain { channels } => channels as u32,
        Kind::Synth => 2,
    };
    info.id = 0;
    copy_str(&mut info.name, if is_input { "In" } else { "Out" });
    info.flags = CLAP_AUDIO_PORT_IS_MAIN;
    info.channel_count = channels;
    info.port_type = if channels == 1 { CLAP_PORT_MONO.as_ptr() } else { CLAP_PORT_STEREO.as_ptr() };
    info.in_place_pair = CLAP_INVALID_ID;
    true
}

/// The synth has one note input; the gains have the extension and no port, as effects do.
unsafe extern "C" fn notes_count(p: *const clap_plugin, is_input: bool) -> u32 {
    // SAFETY: called by the host on a live plug-in.
    let plugin = unsafe { this(p) };
    plugin.check(true);
    (is_input && plugin.kind == Kind::Synth) as u32
}

unsafe extern "C" fn notes_get(p: *const clap_plugin, index: u32, is_input: bool, info: *mut clap_note_port_info) -> bool {
    // SAFETY: called by the host on a live plug-in.
    let plugin = unsafe { this(p) };
    plugin.check(true);
    if index != 0 || !is_input || plugin.kind != Kind::Synth {
        // What a real plug-in logs as "host misbehaving".
        bad(Bad::Index);
        return false;
    }
    // SAFETY: the host passes a writable info struct.
    let info = unsafe { &mut *info };
    info.id = 0;
    info.supported_dialects = CLAP_NOTE_DIALECT_CLAP | CLAP_NOTE_DIALECT_MIDI;
    info.preferred_dialect = CLAP_NOTE_DIALECT_CLAP;
    copy_str(&mut info.name, "Notes");
    true
}
