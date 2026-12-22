//! A VST3 plug-in that Moody's host is tested against, written on the `vst3` crate's bindings.
//! It mirrors `moody-test-clap` as far as VST3 has the same things.
//!
//! Its classes (ids in `cid`, as 32 hex digits `4D6F6F6479546573745653540000000n`):
//! - 1 `Test Gain`: a stereo gain whose component is its own controller. A latency it reports,
//!   changed through a parameter (the controller asks for a restart, the processor takes the
//!   new one at its next activation), a tail, a read-only output peak the processor reports
//!   back, counters of activations and of calls made on the wrong thread, a parameter that
//!   asks for a restart, one that makes the controller edit the gain as an editor would
//!   (`performEdit`), and one the controller alone keeps (`Zoom`, a list, in the unit
//!   `Display/Size`). The component's state holds the gain and latency; the controller's the
//!   zoom;
//!   It takes mono buses as well as stereo ones (`setBusArrangements`), as many effects do;
//! - 2 `Test Mono Gain`: the same with mono buses, refusing stereo;
//! - 3 `Test Synth`: an instrument (`Instrument|Synth`) with an event input and no audio input:
//!   a voice per note, a cosine at its pitch from the note-on's sample offset at a quarter of
//!   its velocity, ended at the note-off's. `moody_test_vst3_synth` says how many notes it
//!   was given and the process context it was last given (tempo, quarter notes, bar start,
//!   playing);
//! - 4 `Test Split Gain`: the gain with a controller of its own (class 5), connected to its
//!   component through `IConnectionPoint`: they greet each other with messages the host makes,
//!   and the controller's `Connected` says it heard back.
//!
//! A bundle whose file name contains `editor` holds two more, single-component gains with an
//! editor (`IPlugView` on an `NSView`, macOS only; see `gui.rs`):
//! - 6 `Test Editor`: a view of a known size and colour, resizable within limits, which asks
//!   the host for a size when its `Editor request` parameter says so;
//! - 7 `Test Broken Editor`: one whose view cannot be attached.
//!
//! It is strict about the host where that is cheap to tell: a bus, arrangement or parameter
//! asked for by an index that is not there, a call on the wrong thread, processing while not
//! active or not told to process, setting up while active, events for a bus that does not
//! exist, out of order or past the block, a block longer than the setup allowed. Each is
//! counted per kind for the whole library and read through `moody_test_vst3_misbehaviour`.
//!
//! Setting `MOODY_TEST_VST3` to `crash` or `hang`, or naming the bundle so that its file name
//! contains `crash` or `hang`, makes the module's entry kill the process or never return. One
//! whose name contains `no-instances` kills it when asked for an instance: a scan must make
//! none. One whose name contains `slow` takes `SLOW_MS` over its entry and over making each
//! instance, as big plug-ins take long to load; one whose name contains `heavy` takes as long
//! over saving its state. One whose name contains `sampler` loads its "samples" after its
//! state is set, as Kontakt does: `SAMPLES_MB` of memory filled on a thread over about
//! `SAMPLES_MS`, its gains silent until then.

#![allow(non_snake_case)]

use std::cell::RefCell;
use std::ffi::{CStr, c_char, c_void};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::thread::ThreadId;

use vst3::Steinberg::Vst::*;
use vst3::Steinberg::*;
use vst3::{Class, ComPtr, ComRef, ComWrapper, Interface, uid};

#[cfg(target_os = "macos")]
mod gui;

/// Frames of delay the gains add until their latency is set.
pub const LATENCY: u32 = 64;
/// Frames they say they keep sounding.
pub const TAIL: u32 = 2400;
/// The most latency there can be, which is also its step count.
pub const MAX_LATENCY: u32 = 1 << 16;
/// The step count of the counters, so that a counter's value is its count.
pub const COUNT: i32 = 1_000_000;
/// The zoom's choices.
pub const ZOOMS: [&str; 4] = ["Small", "Medium", "Large", "Huge"];

pub const PARAM_GAIN: u32 = 0;
pub const PARAM_PEAK: u32 = 1;
pub const PARAM_THREAD_ERRORS: u32 = 2;
pub const PARAM_LATENCY: u32 = 3;
pub const PARAM_ACTIVATIONS: u32 = 4;
pub const PARAM_RESTART: u32 = 5;
pub const PARAM_POKE: u32 = 6;
pub const PARAM_ZOOM: u32 = 7;
pub const PARAM_CONNECTED: u32 = 8;
/// The editors' own: what to ask of the host, and calls to the view off the main thread.
pub const PARAM_GUI_REQUEST: u32 = 9;
pub const PARAM_GUI_THREAD_ERRORS: u32 = 10;
const PARAMS: u32 = 9;
const EDITOR_PARAMS: u32 = 11;

/// The units: the root, `Display` in it, `Size` in that.
const UNIT_DISPLAY: UnitID = 1;
const UNIT_SIZE: UnitID = 2;

const COMPONENT_MAGIC: &[u8; 4] = b"MTV1";
const CONTROLLER_MAGIC: &[u8; 4] = b"MTVC";

pub const fn cid(n: u32) -> TUID {
    uid(0x4D6F6F64, 0x79546573, 0x74565354, n)
}

const GAIN: TUID = cid(1);
const MONO: TUID = cid(2);
const SYNTH: TUID = cid(3);
const SPLIT: TUID = cid(4);
const SPLIT_CONTROLLER: TUID = cid(5);
const EDITOR: TUID = cid(6);
const EDITOR_BROKEN: TUID = cid(7);

/// A class the factory offers: id, name, category, sub-categories.
struct ClassDesc(TUID, &'static str, &'static str, &'static str);

const AUDIO: &str = "Audio Module Class";
const CONTROLLER: &str = "Component Controller Class";

static CLASSES: [ClassDesc; 7] = [
    ClassDesc(GAIN, "Test Gain", AUDIO, "Fx|Tools"),
    ClassDesc(MONO, "Test Mono Gain", AUDIO, "Fx|Tools|Mono"),
    ClassDesc(SYNTH, "Test Synth", AUDIO, "Instrument|Synth"),
    ClassDesc(SPLIT, "Test Split Gain", AUDIO, "Fx|Tools"),
    ClassDesc(SPLIT_CONTROLLER, "Test Split Gain", CONTROLLER, ""),
    ClassDesc(EDITOR, "Test Editor", AUDIO, "Fx"),
    ClassDesc(EDITOR_BROKEN, "Test Broken Editor", AUDIO, "Fx"),
];

/// Whether this copy of the library offers the plug-ins with editors.
static EDITORS: AtomicBool = AtomicBool::new(false);
/// Whether making an instance kills the process: for a scan, which must make none.
static NO_INSTANCES: AtomicBool = AtomicBool::new(false);

/// How long a `slow` bundle takes over its entry and over making an instance.
pub const SLOW_MS: u64 = 300;
static SLOW: AtomicBool = AtomicBool::new(false);

fn dawdle() {
    if SLOW.load(Ordering::Relaxed) {
        std::thread::sleep(std::time::Duration::from_millis(SLOW_MS));
    }
}

/// A bundle whose name has `heavy` in it takes `SLOW_MS` over saving its component's state,
/// as plug-ins with much to save do.
static HEAVY: AtomicBool = AtomicBool::new(false);

/// What a `sampler` bundle loads after its state is set, and over how long.
pub const SAMPLES_MB: usize = 96;
pub const SAMPLES_MS: u64 = 400;
static SAMPLER: AtomicBool = AtomicBool::new(false);

/// An instance's "samples": filled in the background, a megabyte at a time, so that its
/// process's memory grows as a sampler's does.
#[derive(Default)]
struct Samples {
    loaded: AtomicBool,
    /// Which load is the one that counts: a state set again starts another.
    load: AtomicU32,
    memory: Mutex<Vec<Vec<u8>>>,
}

impl Samples {
    /// Loads them (again) in the background, on initialising and on each state set.
    fn load(samples: &std::sync::Arc<Samples>) {
        if !SAMPLER.load(Ordering::Relaxed) {
            return;
        }
        let this = samples.load.fetch_add(1, Ordering::AcqRel) + 1;
        samples.loaded.store(false, Ordering::Release);
        let samples = samples.clone();
        std::thread::spawn(move || {
            samples.memory.lock().unwrap_or_else(|e| e.into_inner()).clear();
            let step = std::time::Duration::from_millis(SAMPLES_MS / SAMPLES_MB as u64);
            for _ in 0..SAMPLES_MB {
                if samples.load.load(Ordering::Acquire) != this {
                    return;
                }
                // Written to, so that the pages count as the process's.
                let mb = vec![1u8; 1 << 20];
                samples.memory.lock().unwrap_or_else(|e| e.into_inner()).push(mb);
                std::thread::sleep(step);
            }
            if samples.load.load(Ordering::Acquire) == this {
                samples.loaded.store(true, Ordering::Release);
            }
        });
    }
}

fn offered() -> &'static [ClassDesc] {
    if EDITORS.load(Ordering::Relaxed) { &CLASSES } else { &CLASSES[..5] }
}

fn copy8(text: &str, buf: &mut [c_char]) {
    let n = text.len().min(buf.len() - 1);
    for (d, s) in buf.iter_mut().zip(&text.as_bytes()[..n]) {
        *d = *s as c_char;
    }
    buf[n] = 0;
}

fn copy16(text: &str, buf: &mut [u16]) {
    let mut n = 0;
    let room = buf.len() - 1;
    for (d, s) in buf[..room].iter_mut().zip(text.encode_utf16()) {
        *d = s;
        n += 1;
    }
    buf[n] = 0;
}

// ---- the module ------------------------------------------------------------------------

/// The file this library was loaded from: its name says what to do.
fn library_name() -> String {
    #[cfg(unix)]
    {
        #[repr(C)]
        struct DlInfo {
            fname: *const c_char,
            fbase: *mut c_void,
            sname: *const c_char,
            saddr: *mut c_void,
        }
        unsafe extern "C" {
            fn dladdr(addr: *const c_void, info: *mut DlInfo) -> i32;
        }
        let mut info =
            DlInfo { fname: std::ptr::null(), fbase: std::ptr::null_mut(), sname: std::ptr::null(), saddr: std::ptr::null_mut() };
        // SAFETY: dladdr of a static of this library, into a struct it fills.
        if unsafe { dladdr(&EDITORS as *const _ as *const c_void, &mut info) } != 0 && !info.fname.is_null() {
            // SAFETY: dladdr's file name is nul-terminated.
            let path = unsafe { CStr::from_ptr(info.fname) }.to_string_lossy().into_owned();
            return std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        }
    }
    #[cfg(windows)]
    {
        unsafe extern "system" {
            fn GetModuleHandleExW(flags: u32, name: *const u16, module: *mut *mut c_void) -> i32;
            fn GetModuleFileNameW(module: *mut c_void, name: *mut u16, size: u32) -> u32;
        }
        // The module that holds an address, its count of loads left as it is.
        const FROM_ADDRESS: u32 = 0x4;
        const UNCHANGED_REFCOUNT: u32 = 0x2;
        let mut module = std::ptr::null_mut();
        let mut buf = [0u16; 1024];
        // SAFETY: the module of a static of this library, and its file name into a buffer
        // of the length given.
        let n = unsafe {
            if GetModuleHandleExW(FROM_ADDRESS | UNCHANGED_REFCOUNT, &EDITORS as *const _ as *const u16, &mut module) == 0 {
                return String::new();
            }
            GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) as usize
        };
        let path = String::from_utf16_lossy(&buf[..n.min(buf.len())]);
        return std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    }
    #[allow(unreachable_code)]
    String::new()
}

fn enter() -> bool {
    let from_env = std::env::var("MOODY_TEST_VST3").unwrap_or_default();
    let name = library_name();
    if from_env == "crash" || name.contains("crash") {
        die();
    }
    if from_env == "hang" || name.contains("hang") {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }
    EDITORS.store(name.contains("editor"), Ordering::Relaxed);
    NO_INSTANCES.store(name.contains("no-instances"), Ordering::Relaxed);
    SLOW.store(name.contains("slow"), Ordering::Relaxed);
    HEAVY.store(name.contains("heavy"), Ordering::Relaxed);
    SAMPLER.store(name.contains("sampler"), Ordering::Relaxed);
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

#[cfg(target_os = "macos")]
#[unsafe(no_mangle)]
extern "system" fn bundleEntry(_: *mut c_void) -> bool {
    enter()
}

/// How many times an instance of this library was set up to process offline (`kOffline`).
static OFFLINE: AtomicU32 = AtomicU32::new(0);

/// What a host may not do, as this plug-in can tell (see `moody-test-clap`'s `Bad`).
#[derive(Clone, Copy)]
enum Bad {
    Index,
    Thread,
    State,
    Order,
    Time,
    Param,
    Notes,
    Buffers,
}

const BAD_NAMES: [&str; 8] = [
    "an index out of bounds",
    "a call on the wrong thread",
    "a call in the wrong state",
    "events out of order",
    "an event past the end of its block",
    "a parameter that does not exist",
    "an event for a bus that does not exist",
    "a block or buffers that do not fit",
];

static BAD: [AtomicU32; 8] = [const { AtomicU32::new(0) }; 8];

/// Counts a misbehaviour of the host unless `ok`. Nothing is allocated.
fn must(ok: bool, kind: Bad) {
    if !ok {
        BAD[kind as usize].fetch_add(1, Ordering::Relaxed);
    }
}

/// What the host did to the plug-ins of this library that VST3 forbids, a line per kind
/// with how often, written to `buf` as far as it fits; the length of all of it.
///
/// # Safety
/// `buf` must be writable for `len` bytes, or null with `len` 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn moody_test_vst3_misbehaviour(buf: *mut u8, len: usize) -> usize {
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

/// What the synth says (`moody_test_vst3_synth`), as f64 bits.
static SAID: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
pub const SYNTH_NOTES: u32 = 0;
pub const SYNTH_TEMPO: u32 = 1;
pub const SYNTH_BEAT: u32 = 2;
pub const SYNTH_BAR: u32 = 3;
pub const SYNTH_PLAYING: u32 = 4;

/// What the synths of this library were last given: `SYNTH_NOTES` and the others.
#[unsafe(no_mangle)]
pub extern "C" fn moody_test_vst3_synth(what: u32) -> f64 {
    SAID.get(what as usize).map_or(f64::NAN, load)
}

#[unsafe(no_mangle)]
pub extern "C" fn moody_test_vst3_offline() -> u32 {
    OFFLINE.load(Ordering::Relaxed)
}

#[unsafe(no_mangle)]
extern "system" fn bundleExit() -> bool {
    true
}

#[cfg(target_os = "linux")]
#[unsafe(no_mangle)]
extern "system" fn ModuleEntry(_: *mut c_void) -> bool {
    enter()
}

#[cfg(target_os = "linux")]
#[unsafe(no_mangle)]
extern "system" fn ModuleExit() -> bool {
    true
}

#[cfg(windows)]
#[unsafe(no_mangle)]
extern "system" fn InitDll() -> bool {
    enter()
}

#[cfg(windows)]
#[unsafe(no_mangle)]
extern "system" fn ExitDll() -> bool {
    true
}

#[unsafe(no_mangle)]
extern "system" fn GetPluginFactory() -> *mut IPluginFactory {
    ComWrapper::new(Factory).to_com_ptr::<IPluginFactory>().map_or(std::ptr::null_mut(), |f| f.into_raw())
}

struct Factory;

impl Class for Factory {
    type Interfaces = (IPluginFactory3,);
}

impl IPluginFactoryTrait for Factory {
    unsafe fn getFactoryInfo(&self, info: *mut PFactoryInfo) -> tresult {
        // SAFETY: the host passes an info to fill.
        let info = unsafe { &mut *info };
        copy8("Moody", &mut info.vendor);
        copy8("", &mut info.url);
        copy8("", &mut info.email);
        info.flags = PFactoryInfo_::FactoryFlags_::kUnicode as int32;
        kResultOk
    }

    unsafe fn countClasses(&self) -> int32 {
        offered().len() as int32
    }

    unsafe fn getClassInfo(&self, index: int32, info: *mut PClassInfo) -> tresult {
        let Some(class) = offered().get(index as usize) else { return kInvalidArgument };
        // SAFETY: the host passes an info to fill.
        let info = unsafe { &mut *info };
        info.cid = class.0;
        info.cardinality = PClassInfo_::ClassCardinality_::kManyInstances as int32;
        copy8(class.2, &mut info.category);
        copy8(class.1, &mut info.name);
        kResultOk
    }

    unsafe fn createInstance(&self, cid: FIDString, iid: FIDString, obj: *mut *mut c_void) -> tresult {
        // SAFETY: the host passes a 16-byte class id.
        let cid = unsafe { *(cid as *const TUID) };
        if !offered().iter().any(|c| c.0 == cid) {
            return kInvalidArgument;
        }
        if NO_INSTANCES.load(Ordering::Relaxed) {
            die();
        }
        dawdle();
        let kind = match cid {
            MONO => Kind::Gain { channels: 1 },
            SYNTH => Kind::Synth,
            _ => Kind::Gain { channels: 2 },
        };
        let gui = match cid {
            EDITOR => GuiKind::Editor,
            EDITOR_BROKEN => GuiKind::Broken,
            _ => GuiKind::None,
        };
        let unknown = match cid {
            SPLIT => ComWrapper::new(Plugin::<PROCESSOR>::new(kind, gui)).to_com_ptr::<FUnknown>(),
            SPLIT_CONTROLLER => ComWrapper::new(Plugin::<CONTROLLER_ONLY>::new(kind, gui)).to_com_ptr::<FUnknown>(),
            _ => ComWrapper::new(Plugin::<SINGLE>::new(kind, gui)).to_com_ptr::<FUnknown>(),
        };
        let Some(unknown) = unknown else { return kNoInterface };
        let ptr = unknown.as_ptr();
        // SAFETY: queryInterface of the object just made, as the host asked.
        unsafe { ((*(*ptr).vtbl).queryInterface)(ptr, iid as *const TUID, obj) }
    }
}

impl IPluginFactory2Trait for Factory {
    unsafe fn getClassInfo2(&self, index: int32, info: *mut PClassInfo2) -> tresult {
        let Some(class) = offered().get(index as usize) else { return kInvalidArgument };
        // SAFETY: the host passes an info to fill.
        let info = unsafe { &mut *info };
        info.cid = class.0;
        info.cardinality = PClassInfo_::ClassCardinality_::kManyInstances as int32;
        copy8(class.2, &mut info.category);
        copy8(class.1, &mut info.name);
        info.classFlags = 0;
        copy8(class.3, &mut info.subCategories);
        copy8("Moody", &mut info.vendor);
        copy8("1.0.0", &mut info.version);
        copy8("VST 3.7", &mut info.sdkVersion);
        kResultOk
    }
}

impl IPluginFactory3Trait for Factory {
    unsafe fn getClassInfoUnicode(&self, index: int32, info: *mut PClassInfoW) -> tresult {
        let Some(class) = offered().get(index as usize) else { return kInvalidArgument };
        // SAFETY: the host passes an info to fill.
        let info = unsafe { &mut *info };
        info.cid = class.0;
        info.cardinality = PClassInfo_::ClassCardinality_::kManyInstances as int32;
        copy8(class.2, &mut info.category);
        copy16(class.1, &mut info.name);
        info.classFlags = 0;
        copy8(class.3, &mut info.subCategories);
        copy16("Moody", &mut info.vendor);
        copy16("1.0.0", &mut info.version);
        copy16("VST 3.7", &mut info.sdkVersion);
        kResultOk
    }

    unsafe fn setHostContext(&self, _: *mut FUnknown) -> tresult {
        kResultOk
    }
}

// ---- the plug-in -----------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Gain { channels: usize },
    Synth,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum GuiKind {
    None,
    Editor,
    Broken,
}

/// What an object is: a component that is its own controller, or one half of a split pair.
const SINGLE: u8 = 0;
const PROCESSOR: u8 = 1;
const CONTROLLER_ONLY: u8 = 2;

/// The processor's side.
struct Proc {
    /// Plain, 0…4.
    gain: AtomicU64,
    peak: AtomicU64,
    latency: AtomicU32,
    next_latency: AtomicU32,
    activations: AtomicU32,
    /// Delay lines and where in them; set up on activation.
    delay: Mutex<(Vec<Vec<f32>>, usize)>,
    /// What was last reported of the counters, for a controller of its own.
    told: Mutex<(u32, u32)>,
    /// A `sampler`'s; silent until they are loaded.
    samples: std::sync::Arc<Samples>,
}

/// The controller's side.
struct Ctrl {
    /// Normalised, by id.
    values: [AtomicU64; EDITOR_PARAMS as usize],
    handler: RefCell<Option<ComPtr<IComponentHandler>>>,
    connected: AtomicBool,
    #[cfg(target_os = "macos")]
    view: RefCell<Option<ComWrapper<gui::View>>>,
}

thread_local! {
    /// Its address tells threads apart, and is never 0.
    static TAG: u8 = const { 0 };
}

/// Which thread this is.
fn thread_tag() -> usize {
    TAG.with(|t| t as *const u8 as usize)
}

pub(crate) struct Plugin<const ROLE: u8> {
    kind: Kind,
    /// A stereo gain arranged for mono buses.
    mono: AtomicBool,
    pub(crate) gui: GuiKind,
    /// The thread that made it: the UI thread.
    main: ThreadId,
    /// The thread that is inside `process` (`thread_tag`), 0 while none is.
    in_process: AtomicUsize,
    /// Between `setActive(true)` and `setActive(false)`, and `setProcessing` likewise.
    active: AtomicBool,
    processing: AtomicBool,
    /// The longest block the setup allowed.
    max_block: AtomicU32,
    /// Calls made where VST3 does not allow them.
    thread_errors: AtomicU32,
    pub(crate) gui_thread_errors: std::sync::Arc<AtomicU32>,
    host: RefCell<Option<ComPtr<IHostApplication>>>,
    peer: RefCell<Option<ComPtr<IConnectionPoint>>>,
    proc: Proc,
    ctrl: Ctrl,
    /// The synth's voices (channel, pitch, phase, level) and rate.
    voices: Mutex<Vec<(i16, i16, f64, f32)>>,
    rate: AtomicU64,
}

impl Class for Plugin<SINGLE> {
    type Interfaces = (IComponent, IAudioProcessor, IEditController, IUnitInfo);
}

impl Class for Plugin<PROCESSOR> {
    type Interfaces = (IComponent, IAudioProcessor, IConnectionPoint);
}

impl Class for Plugin<CONTROLLER_ONLY> {
    type Interfaces = (IEditController, IUnitInfo, IConnectionPoint);
}

fn bits(v: f64) -> AtomicU64 {
    AtomicU64::new(v.to_bits())
}

fn load(a: &AtomicU64) -> f64 {
    f64::from_bits(a.load(Ordering::Relaxed))
}

fn store(a: &AtomicU64, v: f64) {
    a.store(v.to_bits(), Ordering::Relaxed)
}

/// A parameter: title, units, step count, default (normalised), flags, unit.
fn param(id: u32) -> Option<(&'static str, &'static str, i32, f64, i32, UnitID)> {
    use ParameterInfo_::ParameterFlags_::*;
    let (auto, ro, hidden, list) = (kCanAutomate, kIsReadOnly, kIsHidden, kIsList);
    Some(match id {
        PARAM_GAIN => ("Gain", "", 0, 0.25, auto, kRootUnitId),
        PARAM_PEAK => ("Peak", "", 0, 0.0, ro, kRootUnitId),
        PARAM_THREAD_ERRORS => ("Thread errors", "", COUNT, 0.0, ro | hidden, kRootUnitId),
        PARAM_LATENCY => ("Latency", "smp", MAX_LATENCY as i32, LATENCY as f64 / MAX_LATENCY as f64, 0, kRootUnitId),
        PARAM_ACTIVATIONS => ("Activations", "", COUNT, 0.0, ro | hidden, kRootUnitId),
        PARAM_RESTART => ("Restart", "", 1, 0.0, hidden, kRootUnitId),
        PARAM_POKE => ("Poke", "", 0, 0.0, hidden, kRootUnitId),
        PARAM_ZOOM => ("Zoom", "", ZOOMS.len() as i32 - 1, 1.0 / 3.0, list, UNIT_SIZE),
        PARAM_CONNECTED => ("Connected", "", 1, 0.0, ro | hidden, kRootUnitId),
        PARAM_GUI_REQUEST => ("Editor request", "", 5, 0.0, hidden, kRootUnitId),
        PARAM_GUI_THREAD_ERRORS => ("Editor thread errors", "", COUNT, 0.0, ro | hidden, kRootUnitId),
        _ => return None,
    })
}

impl<const ROLE: u8> Plugin<ROLE> {
    fn new(kind: Kind, gui: GuiKind) -> Self {
        let values = std::array::from_fn(|id| bits(param(id as u32).map_or(0.0, |p| p.3)));
        Plugin {
            kind,
            mono: AtomicBool::new(false),
            gui,
            main: std::thread::current().id(),
            in_process: AtomicUsize::new(0),
            active: AtomicBool::new(false),
            processing: AtomicBool::new(false),
            max_block: AtomicU32::new(u32::MAX),
            thread_errors: AtomicU32::new(0),
            gui_thread_errors: std::sync::Arc::new(AtomicU32::new(0)),
            host: RefCell::new(None),
            peer: RefCell::new(None),
            proc: Proc {
                gain: bits(1.0),
                peak: bits(0.0),
                latency: AtomicU32::new(LATENCY),
                next_latency: AtomicU32::new(LATENCY),
                activations: AtomicU32::new(0),
                delay: Mutex::new((Vec::new(), 0)),
                told: Mutex::new((0, 0)),
                samples: Default::default(),
            },
            ctrl: Ctrl {
                values,
                handler: RefCell::new(None),
                connected: AtomicBool::new(false),
                #[cfg(target_os = "macos")]
                view: RefCell::new(None),
            },
            voices: Mutex::new(Vec::with_capacity(128)),
            rate: bits(48_000.0),
        }
    }

    /// A call VST3 makes on the UI thread, never from inside `process`. While another thread
    /// processes it is as it should be: a host's window reads values as its audio plays.
    fn main_only(&self) {
        if std::thread::current().id() != self.main || self.in_process.load(Ordering::Relaxed) == thread_tag() {
            self.thread_errors.fetch_add(1, Ordering::Relaxed);
            must(false, Bad::Thread);
        }
    }

    fn params(&self) -> u32 {
        if self.gui == GuiKind::None { PARAMS } else { EDITOR_PARAMS }
    }

    fn has(&self, id: u32) -> bool {
        id < self.params() && self.kind != Kind::Synth
    }

    fn channels(&self) -> usize {
        match self.kind {
            Kind::Gain { .. } if self.mono.load(Ordering::Relaxed) => 1,
            Kind::Gain { channels } => channels,
            Kind::Synth => 2,
        }
    }

    fn arrangement(&self) -> SpeakerArrangement {
        if self.channels() == 1 { SpeakerArr::kMono } else { SpeakerArr::kStereo }
    }

    /// The controller's normalised value, from the processor itself when they are one.
    fn value(&self, id: u32) -> f64 {
        let own = |id: u32| load(&self.ctrl.values[id as usize]);
        match id {
            PARAM_PEAK if ROLE == SINGLE => load(&self.proc.peak) / 4.0,
            PARAM_THREAD_ERRORS if ROLE == SINGLE => self.thread_errors.load(Ordering::Relaxed) as f64 / COUNT as f64,
            PARAM_THREAD_ERRORS => own(id) + self.thread_errors.load(Ordering::Relaxed) as f64 / COUNT as f64,
            PARAM_ACTIVATIONS if ROLE == SINGLE => self.proc.activations.load(Ordering::Relaxed) as f64 / COUNT as f64,
            PARAM_CONNECTED => self.ctrl.connected.load(Ordering::Relaxed) as u8 as f64,
            PARAM_GUI_THREAD_ERRORS => self.gui_thread_errors.load(Ordering::Relaxed) as f64 / COUNT as f64,
            _ => own(id),
        }
    }

    fn text(&self, id: u32, n: f64) -> Option<String> {
        let (_, _, steps, ..) = param(id)?;
        Some(match id {
            PARAM_GAIN | PARAM_PEAK => format!("{:.2}", n * 4.0),
            PARAM_POKE => format!("{n:.2}"),
            PARAM_ZOOM => ZOOMS[((n * 3.0).round() as usize).min(3)].to_string(),
            _ => format!("{}", (n * steps as f64).round()),
        })
    }

    fn handler(&self) -> Option<ComPtr<IComponentHandler>> {
        self.ctrl.handler.borrow().clone()
    }

    fn message(&self, id: &CStr, fill: impl FnOnce(&ComPtr<IAttributeList>)) -> Option<ComPtr<IMessage>> {
        let host = self.host.borrow().clone()?;
        let mut obj = std::ptr::null_mut();
        let iid = IMessage::IID.as_ptr() as *mut TUID;
        // SAFETY: the host makes a message for us; we own what it returns.
        let message = unsafe {
            if host.createInstance(iid, iid, &mut obj) != kResultOk {
                return None;
            }
            ComPtr::from_raw(obj as *mut IMessage)?
        };
        // SAFETY: a message the host made, its attributes lent for as long as it lives.
        unsafe {
            message.setMessageID(id.as_ptr());
            let attributes = ComRef::from_raw(message.getAttributes())?.to_com_ptr();
            fill(&attributes);
        }
        Some(message)
    }

    fn send(&self, message: Option<ComPtr<IMessage>>) {
        let (Some(message), Some(peer)) = (message, self.peer.borrow().clone()) else { return };
        // SAFETY: the peer is connected and the message ours for the call.
        unsafe { peer.notify(message.as_ptr()) };
    }

    // ---- the processor's work, on whichever thread VST3 allows ------------------------

    fn apply(&self, changes: *mut IParameterChanges) {
        // SAFETY: the host's list is valid for the call; its queues for as long as it is.
        unsafe {
            let Some(changes) = ComRef::from_raw(changes) else { return };
            for i in 0..changes.getParameterCount() {
                let Some(queue) = ComRef::from_raw(changes.getParameterData(i)) else { continue };
                let (mut offset, mut value) = (0, 0.0);
                if queue.getPoint(queue.getPointCount() - 1, &mut offset, &mut value) != kResultOk {
                    continue;
                }
                must(self.kind != Kind::Synth && self.has(queue.getParameterId()), Bad::Param);
                match queue.getParameterId() {
                    PARAM_GAIN => store(&self.proc.gain, value.clamp(0.0, 1.0) * 4.0),
                    PARAM_LATENCY => {
                        let frames = (value.clamp(0.0, 1.0) * MAX_LATENCY as f64).round() as u32;
                        self.proc.next_latency.store(frames, Ordering::Relaxed);
                    }
                    _ => {}
                }
            }
        }
    }

    fn report(&self, changes: *mut IParameterChanges, id: u32, value: f64) {
        // SAFETY: the host's list is valid for the call.
        unsafe {
            let Some(changes) = ComRef::from_raw(changes) else { return };
            let mut index = 0;
            if let Some(queue) = ComRef::from_raw(changes.addParameterData(&id, &mut index)) {
                queue.addPoint(0, value, &mut index);
            }
        }
    }

    /// The synth's block: its voices, started and ended on the events' sample offsets.
    ///
    /// # Safety
    /// `data` and `outs` are the host's, valid for the call, `frames` long.
    unsafe fn synth(&self, data: &ProcessData, outs: &[*mut f32], frames: usize) {
        use ProcessContext_::StatesAndFlags_::*;
        // SAFETY: as the caller says.
        unsafe {
            if let Some(c) = data.processContext.as_ref() {
                store(&SAID[SYNTH_TEMPO as usize], if (c.state as i64) & (kTempoValid as i64) != 0 { c.tempo } else { f64::NAN });
                store(&SAID[SYNTH_BEAT as usize], c.projectTimeMusic);
                store(&SAID[SYNTH_BAR as usize], c.barPositionMusic);
                store(&SAID[SYNTH_PLAYING as usize], if (c.state as i64) & (kPlaying as i64) != 0 { 1.0 } else { 0.0 });
            }
            let events = ComRef::from_raw(data.inputEvents);
            let count = events.as_ref().map_or(0, |e| e.getEventCount());
            let mut voices = self.voices.lock().unwrap_or_else(|e| e.into_inner());
            let rate = load(&self.rate);
            // As a strict plug-in looks at them: in order, inside the block, on its one bus.
            let mut last = 0;
            for n in 0..count {
                let mut e: Event = std::mem::zeroed();
                let Some(list) = &events else { break };
                if list.getEvent(n, &mut e) == kResultOk {
                    must(e.sampleOffset >= last, Bad::Order);
                    last = last.max(e.sampleOffset);
                    must(e.sampleOffset >= 0 && (e.sampleOffset as usize) < frames.max(1), Bad::Time);
                    must(e.busIndex == 0, Bad::Notes);
                }
            }
            let mut next = 0;
            for i in 0..frames {
                while next < count {
                    let mut e: Event = std::mem::zeroed();
                    let Some(list) = &events else { break };
                    if list.getEvent(next, &mut e) != kResultOk || e.sampleOffset as usize > i {
                        break;
                    }
                    next += 1;
                    match e.r#type as i64 {
                        t if t == Event_::EventTypes_::kNoteOnEvent as i64 => {
                            let n = e.__field0.noteOn;
                            store(&SAID[SYNTH_NOTES as usize], load(&SAID[SYNTH_NOTES as usize]) + 1.0);
                            if voices.len() < voices.capacity() {
                                voices.push((n.channel, n.pitch, 0.0, n.velocity * 0.25));
                            }
                        }
                        t if t == Event_::EventTypes_::kNoteOffEvent as i64 => {
                            let n = e.__field0.noteOff;
                            voices.retain(|v| !(v.0 == n.channel && v.1 == n.pitch));
                        }
                        _ => {}
                    }
                }
                let mut x = 0.0f32;
                for v in voices.iter_mut() {
                    x += v.3 * v.2.cos() as f32;
                    v.2 += std::f64::consts::TAU * 440.0 * 2f64.powf((v.1 as f64 - 69.0) / 12.0) / rate;
                }
                for c in outs {
                    *c.add(i) = x;
                }
            }
        }
    }

    fn run(&self, data: &ProcessData) {
        self.apply(data.inputParameterChanges);
        let frames = data.numSamples.max(0) as usize;
        must(data.numSamples >= 0 && data.numSamples as u32 <= self.max_block.load(Ordering::Relaxed), Bad::Buffers);
        if let Kind::Gain { .. } = self.kind {
            // SAFETY: the host's event list, when it gives one, is valid for the call.
            let events = unsafe { ComRef::from_raw(data.inputEvents) }.map_or(0, |e| unsafe { e.getEventCount() });
            must(events == 0, Bad::Notes);
            must(frames == 0 || (data.numInputs == 1 && data.numOutputs == 1), Bad::Buffers);
        } else {
            must(frames == 0 || (data.numInputs == 0 && data.numOutputs == 1), Bad::Buffers);
        }
        let out_changes = data.outputParameterChanges;
        if frames == 0 || data.numOutputs < 1 {
            return;
        }
        // SAFETY: the host's buses have the channels and frames it says.
        unsafe {
            let output = &*data.outputs;
            let outs = std::slice::from_raw_parts(output.__field0.channelBuffers32, output.numChannels.max(0) as usize);
            let Kind::Gain { .. } = self.kind else {
                self.synth(data, outs, frames);
                return;
            };
            if data.numInputs < 1 {
                return;
            }
            let input = &*data.inputs;
            let ins = std::slice::from_raw_parts(input.__field0.channelBuffers32, input.numChannels.max(0) as usize);
            let channels = self.channels();
            let loading = SAMPLER.load(Ordering::Relaxed) && !self.proc.samples.loaded.load(Ordering::Acquire);
            let gain = if loading { 0.0 } else { load(&self.proc.gain) as f32 };
            let mut peak = 0f32;
            let mut delay = self.proc.delay.lock().unwrap_or_else(|e| e.into_inner());
            let (lines, pos) = &mut *delay;
            let start = *pos;
            for c in 0..channels.min(ins.len()).min(outs.len()) {
                let src = std::slice::from_raw_parts(ins[c], frames);
                let dst = std::slice::from_raw_parts_mut(outs[c], frames);
                let Some(line) = lines.get_mut(c) else { continue };
                let mut p = start;
                for (s, d) in src.iter().zip(dst.iter_mut()) {
                    let x = *s;
                    if line.is_empty() {
                        *d = x * gain;
                    } else {
                        *d = line[p] * gain;
                        line[p] = x;
                        p = (p + 1) % line.len();
                    }
                    peak = peak.max(d.abs());
                }
                *pos = p;
            }
            drop(delay);
            let peak = peak as f64;
            if (peak - load(&self.proc.peak)).abs() > 1e-9 {
                store(&self.proc.peak, peak);
                self.report(out_changes, PARAM_PEAK, peak / 4.0);
            }
        }
        // A controller of its own hears of the counters from here.
        if ROLE == PROCESSOR {
            let now = (self.thread_errors.load(Ordering::Relaxed), self.proc.activations.load(Ordering::Relaxed));
            let mut told = self.proc.told.lock().unwrap_or_else(|e| e.into_inner());
            if *told != now {
                self.report(out_changes, PARAM_THREAD_ERRORS, now.0 as f64 / COUNT as f64);
                self.report(out_changes, PARAM_ACTIVATIONS, now.1 as f64 / COUNT as f64);
                *told = now;
            }
        }
    }

    fn read_state(stream: *mut IBStream, len: usize) -> Option<Vec<u8>> {
        // SAFETY: the host's stream, valid for the call.
        let stream = unsafe { ComRef::from_raw(stream) }?;
        let mut bytes = vec![0u8; len];
        let mut done = 0;
        while done < len {
            let mut n = 0;
            // SAFETY: the host's stream, read into our buffer of the length given.
            let ok = unsafe { stream.read(bytes[done..].as_mut_ptr() as *mut c_void, (len - done) as i32, &mut n) } == kResultOk;
            if !ok || n <= 0 {
                return None;
            }
            done += n as usize;
        }
        Some(bytes)
    }

    fn write_state(stream: *mut IBStream, mut bytes: Vec<u8>) -> tresult {
        // SAFETY: the host's stream, written from our buffer of the length given.
        let Some(stream) = (unsafe { ComRef::from_raw(stream) }) else { return kInvalidArgument };
        let mut n = 0;
        // SAFETY: as above.
        let ok = unsafe { stream.write(bytes.as_mut_ptr() as *mut c_void, bytes.len() as i32, &mut n) } == kResultOk;
        if ok && n as usize == bytes.len() { kResultOk } else { kResultFalse }
    }

    /// Takes the component's state into the controller's values.
    fn take_component_state(&self, bytes: &[u8]) {
        let gain = f64::from_le_bytes(bytes[4..12].try_into().unwrap());
        let latency = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
        store(&self.ctrl.values[PARAM_GAIN as usize], gain / 4.0);
        store(&self.ctrl.values[PARAM_LATENCY as usize], latency as f64 / MAX_LATENCY as f64);
    }
}

impl<const ROLE: u8> IPluginBaseTrait for Plugin<ROLE> {
    unsafe fn initialize(&self, context: *mut FUnknown) -> tresult {
        self.main_only();
        // SAFETY: the host's context is valid for the call; we keep what it is cast to.
        if let Some(context) = unsafe { ComRef::from_raw(context) } {
            *self.host.borrow_mut() = context.cast::<IHostApplication>();
        }
        Samples::load(&self.proc.samples);
        kResultOk
    }

    unsafe fn terminate(&self) -> tresult {
        self.main_only();
        self.host.borrow_mut().take();
        self.ctrl.handler.borrow_mut().take();
        kResultOk
    }
}

impl<const ROLE: u8> IComponentTrait for Plugin<ROLE> {
    unsafe fn getControllerClassId(&self, class_id: *mut TUID) -> tresult {
        if ROLE != PROCESSOR {
            return kNotImplemented;
        }
        // SAFETY: the host passes somewhere to write.
        unsafe { *class_id = SPLIT_CONTROLLER };
        kResultOk
    }

    unsafe fn setIoMode(&self, _: IoMode) -> tresult {
        kNotImplemented
    }

    unsafe fn getBusCount(&self, media: MediaType, dir: BusDirection) -> int32 {
        match (media as MediaTypes, dir as BusDirections, self.kind) {
            (MediaTypes_::kAudio, BusDirections_::kInput, Kind::Synth) => 0,
            (MediaTypes_::kAudio, _, _) => 1,
            (MediaTypes_::kEvent, BusDirections_::kInput, Kind::Synth) => 1,
            _ => 0,
        }
    }

    unsafe fn getBusInfo(&self, media: MediaType, dir: BusDirection, index: int32, bus: *mut BusInfo) -> tresult {
        // SAFETY: our own method, which reads nothing the host passes.
        if index != 0 || index >= unsafe { self.getBusCount(media, dir) } {
            must(false, Bad::Index);
            return kInvalidArgument;
        }
        // SAFETY: the host passes an info to fill.
        let bus = unsafe { &mut *bus };
        bus.mediaType = media;
        bus.direction = dir;
        bus.channelCount = if media as MediaTypes == MediaTypes_::kEvent { 16 } else { self.channels() as i32 };
        copy16(if dir as BusDirections == BusDirections_::kInput { "In" } else { "Out" }, &mut bus.name);
        bus.busType = BusTypes_::kMain as BusType;
        bus.flags = BusInfo_::BusFlags_::kDefaultActive as uint32;
        kResultOk
    }

    unsafe fn getRoutingInfo(&self, _: *mut RoutingInfo, _: *mut RoutingInfo) -> tresult {
        kNotImplemented
    }

    unsafe fn activateBus(&self, media: MediaType, dir: BusDirection, index: int32, _: TBool) -> tresult {
        self.main_only();
        // SAFETY: our own method, which reads nothing the host passes.
        if index < 0 || index >= unsafe { self.getBusCount(media, dir) } {
            must(false, Bad::Index);
            return kInvalidArgument;
        }
        kResultOk
    }

    unsafe fn setActive(&self, state: TBool) -> tresult {
        self.main_only();
        let was = self.active.swap(state != 0, Ordering::Relaxed);
        must(was != (state != 0), Bad::State);
        must(state != 0 || !self.processing.load(Ordering::Relaxed), Bad::State);
        if state != 0 {
            self.proc.activations.fetch_add(1, Ordering::Relaxed);
            let latency = self.proc.next_latency.load(Ordering::Relaxed);
            self.proc.latency.store(latency, Ordering::Relaxed);
            *self.proc.delay.lock().unwrap_or_else(|e| e.into_inner()) = (vec![vec![0.0; latency as usize]; self.channels()], 0);
        }
        kResultOk
    }

    unsafe fn setState(&self, state: *mut IBStream) -> tresult {
        self.main_only();
        match Self::read_state(state, 16) {
            Some(bytes) if &bytes[..4] == COMPONENT_MAGIC => {
                store(&self.proc.gain, f64::from_le_bytes(bytes[4..12].try_into().unwrap()));
                self.proc.next_latency.store(u32::from_le_bytes(bytes[12..16].try_into().unwrap()), Ordering::Relaxed);
                if ROLE == SINGLE {
                    self.take_component_state(&bytes);
                }
                Samples::load(&self.proc.samples);
                kResultOk
            }
            _ => kResultFalse,
        }
    }

    unsafe fn getState(&self, state: *mut IBStream) -> tresult {
        self.main_only();
        if HEAVY.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(SLOW_MS));
        }
        let mut bytes = COMPONENT_MAGIC.to_vec();
        bytes.extend_from_slice(&load(&self.proc.gain).to_le_bytes());
        bytes.extend_from_slice(&self.proc.next_latency.load(Ordering::Relaxed).to_le_bytes());
        Self::write_state(state, bytes)
    }
}

impl<const ROLE: u8> IAudioProcessorTrait for Plugin<ROLE> {
    unsafe fn setBusArrangements(
        &self,
        inputs: *mut SpeakerArrangement,
        num_ins: int32,
        outputs: *mut SpeakerArrangement,
        num_outs: int32,
    ) -> tresult {
        self.main_only();
        must(!self.active.load(Ordering::Relaxed), Bad::State);
        let want_ins = if self.kind == Kind::Synth { 0 } else { 1 };
        if num_ins != want_ins || num_outs != 1 {
            return kResultFalse;
        }
        // A stereo gain takes mono too.
        // SAFETY: the host passes arrays of the lengths it says.
        let out = unsafe { *outputs };
        if self.kind == (Kind::Gain { channels: 2 }) && (out == SpeakerArr::kMono || out == SpeakerArr::kStereo) {
            self.mono.store(out == SpeakerArr::kMono, Ordering::Relaxed);
        }
        // SAFETY: as above.
        let ok = unsafe { (num_ins == 0 || *inputs == self.arrangement()) && *outputs == self.arrangement() };
        if ok { kResultTrue } else { kResultFalse }
    }

    unsafe fn getBusArrangement(&self, dir: BusDirection, index: int32, arr: *mut SpeakerArrangement) -> tresult {
        // SAFETY: our own method, which reads nothing the host passes.
        if index != 0 || unsafe { self.getBusCount(MediaTypes_::kAudio as MediaType, dir) } == 0 {
            must(false, Bad::Index);
            return kInvalidArgument;
        }
        // SAFETY: the host passes somewhere to write.
        unsafe { *arr = self.arrangement() };
        kResultOk
    }

    unsafe fn canProcessSampleSize(&self, size: int32) -> tresult {
        if size == SymbolicSampleSizes_::kSample32 as int32 { kResultTrue } else { kResultFalse }
    }

    unsafe fn getLatencySamples(&self) -> uint32 {
        self.main_only();
        if self.kind == Kind::Synth { 0 } else { self.proc.latency.load(Ordering::Relaxed) }
    }

    unsafe fn setupProcessing(&self, setup: *mut ProcessSetup) -> tresult {
        self.main_only();
        must(!self.active.load(Ordering::Relaxed), Bad::State);
        // SAFETY: the host passes a setup for the call.
        if let Some(setup) = unsafe { setup.as_ref() } {
            must(setup.maxSamplesPerBlock > 0 && setup.sampleRate > 0.0, Bad::Buffers);
            self.max_block.store(setup.maxSamplesPerBlock.max(0) as u32, Ordering::Relaxed);
        }
        // SAFETY: as above.
        if unsafe { setup.as_ref() }.is_some_and(|s| s.processMode as i64 == ProcessModes_::kOffline as i64) {
            OFFLINE.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: as above.
        if let Some(setup) = unsafe { setup.as_ref() } {
            store(&self.rate, setup.sampleRate);
        }
        kResultOk
    }

    /// Stopping clears the delay, as hosts use it to reset.
    unsafe fn setProcessing(&self, state: TBool) -> tresult {
        must(self.active.load(Ordering::Relaxed), Bad::State);
        self.processing.store(state != 0, Ordering::Relaxed);
        if state == 0 {
            let mut delay = self.proc.delay.lock().unwrap_or_else(|e| e.into_inner());
            delay.0.iter_mut().for_each(|l| l.fill(0.0));
        }
        kResultOk
    }

    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        if self.in_process.swap(thread_tag(), Ordering::Relaxed) != 0 {
            self.thread_errors.fetch_add(1, Ordering::Relaxed);
            must(false, Bad::Thread);
        }
        must(self.active.load(Ordering::Relaxed) && self.processing.load(Ordering::Relaxed), Bad::State);
        // SAFETY: the host's process data is valid for the call.
        self.run(unsafe { &*data });
        self.in_process.store(0, Ordering::Relaxed);
        kResultOk
    }

    unsafe fn getTailSamples(&self) -> uint32 {
        TAIL
    }
}

impl<const ROLE: u8> IEditControllerTrait for Plugin<ROLE> {
    unsafe fn setComponentState(&self, state: *mut IBStream) -> tresult {
        self.main_only();
        match Self::read_state(state, 16) {
            Some(bytes) if &bytes[..4] == COMPONENT_MAGIC => {
                self.take_component_state(&bytes);
                kResultOk
            }
            _ => kResultFalse,
        }
    }

    unsafe fn setState(&self, state: *mut IBStream) -> tresult {
        self.main_only();
        match Self::read_state(state, 12) {
            Some(bytes) if &bytes[..4] == CONTROLLER_MAGIC => {
                store(&self.ctrl.values[PARAM_ZOOM as usize], f64::from_le_bytes(bytes[4..12].try_into().unwrap()));
                kResultOk
            }
            _ => kResultFalse,
        }
    }

    unsafe fn getState(&self, state: *mut IBStream) -> tresult {
        self.main_only();
        let mut bytes = CONTROLLER_MAGIC.to_vec();
        bytes.extend_from_slice(&load(&self.ctrl.values[PARAM_ZOOM as usize]).to_le_bytes());
        Self::write_state(state, bytes)
    }

    unsafe fn getParameterCount(&self) -> int32 {
        self.main_only();
        if self.kind == Kind::Synth { 0 } else { self.params() as int32 }
    }

    unsafe fn getParameterInfo(&self, index: int32, info: *mut ParameterInfo) -> tresult {
        self.main_only();
        let id = index as u32;
        let (Some((title, units, steps, default, flags, unit)), true) = (param(id), self.has(id)) else {
            must(false, Bad::Index);
            return kInvalidArgument;
        };
        // SAFETY: the host passes an info to fill.
        let info = unsafe { &mut *info };
        info.id = id;
        copy16(title, &mut info.title);
        copy16(title, &mut info.shortTitle);
        copy16(units, &mut info.units);
        info.stepCount = steps;
        info.defaultNormalizedValue = default;
        info.unitId = unit;
        info.flags = flags;
        kResultOk
    }

    unsafe fn getParamStringByValue(&self, id: ParamID, value: ParamValue, string: *mut String128) -> tresult {
        self.main_only();
        match self.text(id, value).filter(|_| self.has(id)) {
            Some(text) => {
                // SAFETY: the host passes a String128.
                copy16(&text, unsafe { &mut *string });
                kResultOk
            }
            None => kInvalidArgument,
        }
    }

    unsafe fn getParamValueByString(&self, id: ParamID, string: *mut TChar, value: *mut ParamValue) -> tresult {
        self.main_only();
        let mut text = Vec::new();
        // SAFETY: the host passes a nul-terminated string and somewhere to write.
        unsafe {
            let mut p = string as *const u16;
            while *p != 0 {
                text.push(*p);
                p = p.add(1);
            }
            match String::from_utf16_lossy(&text).trim().parse::<f64>() {
                Ok(v) if id == PARAM_GAIN => {
                    *value = (v / 4.0).clamp(0.0, 1.0);
                    kResultOk
                }
                _ => kResultFalse,
            }
        }
    }

    unsafe fn normalizedParamToPlain(&self, id: ParamID, value: ParamValue) -> ParamValue {
        match param(id) {
            Some(_) if id == PARAM_GAIN || id == PARAM_PEAK => value * 4.0,
            Some((_, _, steps, ..)) if steps > 0 => (value * steps as f64).round(),
            _ => value,
        }
    }

    unsafe fn plainParamToNormalized(&self, id: ParamID, plain: ParamValue) -> ParamValue {
        match param(id) {
            Some(_) if id == PARAM_GAIN || id == PARAM_PEAK => plain / 4.0,
            Some((_, _, steps, ..)) if steps > 0 => plain / steps as f64,
            _ => plain,
        }
    }

    unsafe fn getParamNormalized(&self, id: ParamID) -> ParamValue {
        self.main_only();
        if self.has(id) { self.value(id) } else { 0.0 }
    }

    unsafe fn setParamNormalized(&self, id: ParamID, value: ParamValue) -> tresult {
        self.main_only();
        if !self.has(id) {
            return kInvalidArgument;
        }
        let old = load(&self.ctrl.values[id as usize]);
        store(&self.ctrl.values[id as usize], value);
        let handler = self.handler();
        // SAFETY: the host's handler, on the UI thread where it takes these calls.
        unsafe {
            match id {
                PARAM_LATENCY if old != value => {
                    if let Some(h) = handler {
                        h.restartComponent(RestartFlags_::kLatencyChanged as int32);
                    }
                }
                PARAM_RESTART if value > 0.0 => {
                    store(&self.ctrl.values[id as usize], 0.0);
                    if let Some(h) = handler {
                        h.restartComponent(RestartFlags_::kReloadComponent as int32);
                    }
                }
                // As an editor does when a knob turns.
                PARAM_POKE if value > 0.0 => {
                    store(&self.ctrl.values[id as usize], 0.0);
                    store(&self.ctrl.values[PARAM_GAIN as usize], value);
                    if let Some(h) = handler {
                        h.beginEdit(PARAM_GAIN);
                        h.performEdit(PARAM_GAIN, value);
                        h.endEdit(PARAM_GAIN);
                    }
                }
                #[cfg(target_os = "macos")]
                PARAM_GUI_REQUEST if value > 0.0 => {
                    store(&self.ctrl.values[id as usize], 0.0);
                    gui::request(self, (value * 5.0).round() as u32);
                }
                _ => {}
            }
        }
        kResultOk
    }

    unsafe fn setComponentHandler(&self, handler: *mut IComponentHandler) -> tresult {
        self.main_only();
        // SAFETY: the host's handler, kept with a reference of our own.
        *self.ctrl.handler.borrow_mut() = unsafe { ComRef::from_raw(handler) }.map(|h| h.to_com_ptr());
        kResultOk
    }

    unsafe fn createView(&self, name: FIDString) -> *mut IPlugView {
        self.main_only();
        // SAFETY: the host passes a nul-terminated name.
        if name.is_null() || unsafe { CStr::from_ptr(name) } != c"editor" {
            return std::ptr::null_mut();
        }
        #[cfg(target_os = "macos")]
        if self.gui != GuiKind::None {
            return gui::create_view(self);
        }
        std::ptr::null_mut()
    }
}

impl<const ROLE: u8> IUnitInfoTrait for Plugin<ROLE> {
    unsafe fn getUnitCount(&self) -> int32 {
        3
    }

    unsafe fn getUnitInfo(&self, index: int32, info: *mut UnitInfo) -> tresult {
        let (id, parent, name) = match index {
            0 => (kRootUnitId, kNoParentUnitId, "Root"),
            1 => (UNIT_DISPLAY, kRootUnitId, "Display"),
            2 => (UNIT_SIZE, UNIT_DISPLAY, "Size"),
            _ => return kInvalidArgument,
        };
        // SAFETY: the host passes an info to fill.
        let info = unsafe { &mut *info };
        info.id = id;
        info.parentUnitId = parent;
        copy16(name, &mut info.name);
        info.programListId = kNoProgramListId;
        kResultOk
    }

    unsafe fn getProgramListCount(&self) -> int32 {
        0
    }

    unsafe fn getProgramListInfo(&self, _: int32, _: *mut ProgramListInfo) -> tresult {
        kInvalidArgument
    }

    unsafe fn getProgramName(&self, _: ProgramListID, _: int32, _: *mut String128) -> tresult {
        kInvalidArgument
    }

    unsafe fn getProgramInfo(&self, _: ProgramListID, _: int32, _: vst3::Steinberg::Vst::CString, _: *mut String128) -> tresult {
        kInvalidArgument
    }

    unsafe fn hasProgramPitchNames(&self, _: ProgramListID, _: int32) -> tresult {
        kResultFalse
    }

    unsafe fn getProgramPitchName(&self, _: ProgramListID, _: int32, _: int16, _: *mut String128) -> tresult {
        kResultFalse
    }

    unsafe fn getSelectedUnit(&self) -> UnitID {
        kRootUnitId
    }

    unsafe fn selectUnit(&self, _: UnitID) -> tresult {
        kResultOk
    }

    unsafe fn getUnitByBus(&self, _: MediaType, _: BusDirection, _: int32, _: int32, _: *mut UnitID) -> tresult {
        kResultFalse
    }

    unsafe fn setUnitProgramData(&self, _: int32, _: int32, _: *mut IBStream) -> tresult {
        kResultFalse
    }
}

impl<const ROLE: u8> IConnectionPointTrait for Plugin<ROLE> {
    /// The controller greets the component, which answers.
    unsafe fn connect(&self, other: *mut IConnectionPoint) -> tresult {
        self.main_only();
        // SAFETY: the host's other side, kept with a reference of our own until disconnect.
        *self.peer.borrow_mut() = unsafe { ComRef::from_raw(other) }.map(|o| o.to_com_ptr());
        if ROLE == CONTROLLER_ONLY {
            // SAFETY: the message's own attribute list.
            self.send(self.message(c"moody.ping", |a| unsafe {
                a.setInt(c"n".as_ptr(), 7);
            }));
        }
        kResultOk
    }

    unsafe fn disconnect(&self, _: *mut IConnectionPoint) -> tresult {
        self.main_only();
        self.peer.borrow_mut().take();
        kResultOk
    }

    unsafe fn notify(&self, message: *mut IMessage) -> tresult {
        self.main_only();
        // SAFETY: the sender's message, valid for the call.
        unsafe {
            let Some(message) = ComRef::from_raw(message) else { return kInvalidArgument };
            let id = CStr::from_ptr(message.getMessageID()).to_owned();
            let Some(attributes) = ComRef::from_raw(message.getAttributes()) else { return kResultFalse };
            if id.as_c_str() == c"moody.ping" {
                let mut n = 0;
                if attributes.getInt(c"n".as_ptr(), &mut n) == kResultOk && n == 7 {
                    self.send(self.message(c"moody.pong", |a| {
                        let hello = b"hello";
                        a.setBinary(c"hello".as_ptr(), hello.as_ptr() as *const c_void, hello.len() as u32);
                        let mut text = [0u16; 8];
                        copy16("moody", &mut text);
                        a.setString(c"who".as_ptr(), text.as_ptr());
                    }));
                }
            } else if id.as_c_str() == c"moody.pong" {
                let (mut data, mut size) = (std::ptr::null(), 0u32);
                let mut who = [0u16; 16];
                let hello = attributes.getBinary(c"hello".as_ptr(), &mut data, &mut size) == kResultOk
                    && std::slice::from_raw_parts(data as *const u8, size as usize) == b"hello";
                let named = attributes.getString(c"who".as_ptr(), who.as_mut_ptr(), 32) == kResultOk
                    && String::from_utf16_lossy(&who[..5]) == "moody";
                self.ctrl.connected.store(hello && named, Ordering::Relaxed);
            }
        }
        kResultOk
    }
}
