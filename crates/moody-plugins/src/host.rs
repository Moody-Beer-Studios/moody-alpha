//! The host side of CLAP that a plug-in calls back into: identity, the host extensions plug-ins
//! commonly demand, and the flags their requests set for the main thread to act on in `tick`.

use std::cell::{Cell, RefCell};
use std::ffi::{CStr, c_char, c_void};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use clap_sys::ext::audio_ports::*;
use clap_sys::ext::gui::*;
use clap_sys::ext::latency::*;
use clap_sys::ext::log::*;
use clap_sys::ext::params::*;
use clap_sys::ext::state::*;
use clap_sys::ext::tail::*;
use clap_sys::ext::thread_check::*;
use clap_sys::ext::timer_support::*;
use clap_sys::host::clap_host;
use clap_sys::version::CLAP_VERSION;

thread_local! {
    /// Set while this thread runs a plug-in's audio-thread call.
    static IN_AUDIO: Cell<bool> = const { Cell::new(false) };
    /// Its address tells threads apart without allocating, which `thread::current()` may do on
    /// a thread std did not start (the audio device's).
    static TAG: u8 = const { 0 };
}

/// Which thread this is, without allocating.
pub(crate) fn thread_tag() -> usize {
    TAG.with(|t| t as *const u8 as usize)
}

/// Whether this thread is running a plug-in's audio-thread call now.
pub(crate) fn in_audio() -> bool {
    IN_AUDIO.with(|a| a.get())
}

/// Runs `f` as the audio thread, as CLAP calls it: `is_audio_thread` answers yes inside.
pub(crate) fn as_audio<R>(f: impl FnOnce() -> R) -> R {
    let was = IN_AUDIO.with(|a| a.replace(true));
    let r = f();
    IN_AUDIO.with(|a| a.set(was));
    r
}

/// What a plug-in asked of the host; read and cleared on the main thread.
#[derive(Default)]
pub(crate) struct Requests {
    pub restart: AtomicBool,
    pub callback: AtomicBool,
    pub flush: AtomicBool,
    pub latency_changed: AtomicBool,
    pub tail_changed: AtomicBool,
    pub params_rescan: AtomicU32,
    pub state_dirty: AtomicBool,
    /// Messages the plug-in logged as the host misbehaving, a hint for debugging Moody.
    pub host_misbehaving: AtomicU32,
    /// What it asked of its editor window. CLAP lets these come from any thread.
    pub gui: Mutex<GuiAsks>,
    /// An editor is open, so a resize it asks for can be met.
    pub editor_open: AtomicBool,
}

/// What a plug-in asked of its editor window since the last `tick`.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct GuiAsks {
    pub hints_changed: bool,
    pub resize: Option<(u32, u32)>,
    pub show: bool,
    pub hide: bool,
    /// Its floating window was closed or its editor lost; whether it says it destroyed it.
    pub closed: Option<bool>,
}

/// Wakes the window, which sleeps while nothing happens in it, so that what a plug-in or
/// its editor asked for is met at once rather than at the next idle frame.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// A timer a plug-in registered (`clap.timer-support`), fired from `tick`.
pub(crate) struct Timer {
    pub id: u32,
    pub period: Duration,
    pub due: Instant,
}

impl Requests {
    pub fn take(flag: &AtomicBool) -> bool {
        flag.swap(false, Ordering::AcqRel)
    }
}

/// The `clap_host` a plug-in holds, boxed so its address is stable for the plug-in's life.
#[repr(C)]
pub(crate) struct Host {
    pub clap: clap_host,
    pub requests: Requests,
    /// Main thread only: CLAP registers timers there.
    pub timers: RefCell<Vec<Timer>>,
    next_timer: Cell<u32>,
    waker: Mutex<Option<Waker>>,
    main_thread: usize,
    name: String,
}

impl Host {
    /// A host whose main thread is the calling thread.
    pub fn new(plugin_name: &str) -> Box<Host> {
        let mut host = Box::new(Host {
            clap: clap_host {
                clap_version: CLAP_VERSION,
                host_data: std::ptr::null_mut(),
                name: c"Moody".as_ptr(),
                vendor: c"Moody".as_ptr(),
                url: c"".as_ptr(),
                version: c"0.1.0".as_ptr(),
                get_extension: Some(get_extension),
                request_restart: Some(request_restart),
                request_process: Some(request_process),
                request_callback: Some(request_callback),
            },
            requests: Requests::default(),
            timers: RefCell::new(Vec::new()),
            next_timer: Cell::new(0),
            waker: Mutex::new(None),
            main_thread: thread_tag(),
            name: plugin_name.to_owned(),
        });
        host.clap.host_data = &*host as *const Host as *mut c_void;
        host
    }

    pub fn is_main_thread(&self) -> bool {
        thread_tag() == self.main_thread && !IN_AUDIO.with(|a| a.get())
    }

    pub fn set_waker(&self, waker: Option<Waker>) {
        *self.waker.lock().unwrap_or_else(|e| e.into_inner()) = waker;
    }

    pub fn waker(&self) -> Option<Waker> {
        self.waker.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Never from the audio thread, which must not take a lock: what it asks waits for the
    /// next frame.
    pub fn wake(&self) {
        if !IN_AUDIO.with(|a| a.get())
            && let Some(wake) = self.waker()
        {
            wake();
        }
    }

    fn ask_gui(&self, f: impl FnOnce(&mut GuiAsks)) {
        f(&mut self.requests.gui.lock().unwrap_or_else(|e| e.into_inner()));
        self.wake();
    }

    /// When the soonest timer is due.
    pub fn next_timer(&self) -> Option<Instant> {
        self.timers.try_borrow().ok()?.iter().map(|t| t.due).min()
    }

    /// The timers due now, moved on by their period. A timer that fell behind is not
    /// caught up: it fires once.
    pub fn due_timers(&self, now: Instant) -> Vec<u32> {
        let Ok(mut timers) = self.timers.try_borrow_mut() else { return Vec::new() };
        timers
            .iter_mut()
            .filter(|t| t.due <= now)
            .map(|t| {
                t.due = now + t.period;
                t.id
            })
            .collect()
    }

    pub fn has_timer(&self, id: u32) -> bool {
        self.timers.try_borrow().is_ok_and(|t| t.iter().any(|t| t.id == id))
    }
}

/// The host behind a `clap_host` pointer.
///
/// # Safety
/// `host` must be the `clap` field of a live `Host`, which is what every plug-in made by this
/// crate is given.
unsafe fn host<'a>(host: *const clap_host) -> &'a Host {
    // SAFETY: as the caller says.
    unsafe { &*((*host).host_data as *const Host) }
}

static THREAD_CHECK: clap_host_thread_check =
    clap_host_thread_check { is_main_thread: Some(is_main_thread), is_audio_thread: Some(is_audio_thread) };
static LOG: clap_host_log = clap_host_log { log: Some(log) };
static PARAMS: clap_host_params =
    clap_host_params { rescan: Some(params_rescan), clear: Some(params_clear), request_flush: Some(params_request_flush) };
static STATE: clap_host_state = clap_host_state { mark_dirty: Some(state_mark_dirty) };
static LATENCY: clap_host_latency = clap_host_latency { changed: Some(latency_changed) };
static TAIL: clap_host_tail = clap_host_tail { changed: Some(tail_changed) };
static AUDIO_PORTS: clap_host_audio_ports =
    clap_host_audio_ports { is_rescan_flag_supported: Some(ports_flag_supported), rescan: Some(ports_rescan) };
static GUI: clap_host_gui = clap_host_gui {
    resize_hints_changed: Some(gui_hints_changed),
    request_resize: Some(gui_request_resize),
    request_show: Some(gui_request_show),
    request_hide: Some(gui_request_hide),
    closed: Some(gui_closed),
};
static TIMERS: clap_host_timer_support =
    clap_host_timer_support { register_timer: Some(register_timer), unregister_timer: Some(unregister_timer) };

unsafe extern "C" fn get_extension(_: *const clap_host, id: *const c_char) -> *const c_void {
    if id.is_null() {
        return std::ptr::null();
    }
    // SAFETY: the plug-in passes a nul-terminated id.
    let id = unsafe { CStr::from_ptr(id) };
    let ext: *const c_void = if id == CLAP_EXT_THREAD_CHECK {
        &THREAD_CHECK as *const _ as _
    } else if id == CLAP_EXT_LOG {
        &LOG as *const _ as _
    } else if id == CLAP_EXT_PARAMS {
        &PARAMS as *const _ as _
    } else if id == CLAP_EXT_STATE {
        &STATE as *const _ as _
    } else if id == CLAP_EXT_LATENCY {
        &LATENCY as *const _ as _
    } else if id == CLAP_EXT_TAIL {
        &TAIL as *const _ as _
    } else if id == CLAP_EXT_AUDIO_PORTS {
        &AUDIO_PORTS as *const _ as _
    } else if id == CLAP_EXT_GUI {
        &GUI as *const _ as _
    } else if id == CLAP_EXT_TIMER_SUPPORT {
        &TIMERS as *const _ as _
    } else {
        std::ptr::null()
    };
    ext
}

unsafe extern "C" fn request_restart(h: *const clap_host) {
    // SAFETY: see `host`.
    unsafe { host(h) }.requests.restart.store(true, Ordering::Release);
}

/// Moody processes every block anyway, so a plug-in that slept needs no waking.
unsafe extern "C" fn request_process(_: *const clap_host) {}

unsafe extern "C" fn request_callback(h: *const clap_host) {
    // SAFETY: see `host`.
    unsafe { host(h) }.requests.callback.store(true, Ordering::Release);
}

unsafe extern "C" fn is_main_thread(h: *const clap_host) -> bool {
    // SAFETY: see `host`.
    unsafe { host(h) }.is_main_thread()
}

unsafe extern "C" fn is_audio_thread(_: *const clap_host) -> bool {
    IN_AUDIO.with(|a| a.get())
}

unsafe extern "C" fn log(h: *const clap_host, severity: clap_log_severity, msg: *const c_char) {
    // SAFETY: see `host`.
    let host = unsafe { host(h) };
    if severity == CLAP_LOG_HOST_MISBEHAVING {
        host.requests.host_misbehaving.fetch_add(1, Ordering::Relaxed);
    }
    // Printing allocates, so on the audio thread the message is dropped; debug and info are
    // dropped everywhere as plug-ins can be chatty.
    if severity < CLAP_LOG_WARNING || IN_AUDIO.with(|a| a.get()) || msg.is_null() {
        return;
    }
    // SAFETY: the plug-in passes a nul-terminated message.
    let msg = unsafe { CStr::from_ptr(msg) }.to_string_lossy();
    let kind = match severity {
        CLAP_LOG_WARNING => "warning",
        CLAP_LOG_ERROR => "error",
        CLAP_LOG_FATAL => "fatal",
        CLAP_LOG_HOST_MISBEHAVING => "host misbehaving",
        _ => "plug-in misbehaving",
    };
    eprintln!("[{}] {kind}: {msg}", host.name);
}

unsafe extern "C" fn params_rescan(h: *const clap_host, flags: clap_param_rescan_flags) {
    // SAFETY: see `host`.
    unsafe { host(h) }.requests.params_rescan.fetch_or(flags.max(1), Ordering::AcqRel);
}

/// Moody keeps no automation or modulation that refers to plug-in parameters yet.
unsafe extern "C" fn params_clear(_: *const clap_host, _: u32, _: clap_param_clear_flags) {}

unsafe extern "C" fn params_request_flush(h: *const clap_host) {
    // SAFETY: see `host`.
    unsafe { host(h) }.requests.flush.store(true, Ordering::Release);
}

unsafe extern "C" fn state_mark_dirty(h: *const clap_host) {
    // SAFETY: see `host`.
    unsafe { host(h) }.requests.state_dirty.store(true, Ordering::Release);
}

unsafe extern "C" fn latency_changed(h: *const clap_host) {
    // SAFETY: see `host`.
    unsafe { host(h) }.requests.latency_changed.store(true, Ordering::Release);
}

unsafe extern "C" fn tail_changed(h: *const clap_host) {
    // SAFETY: see `host`.
    unsafe { host(h) }.requests.tail_changed.store(true, Ordering::Release);
}

unsafe extern "C" fn ports_flag_supported(_: *const clap_host, _: u32) -> bool {
    true
}

/// Any change to the ports is met by re-reading them on the next activation.
unsafe extern "C" fn ports_rescan(h: *const clap_host, _: u32) {
    // SAFETY: see `host`.
    unsafe { host(h) }.requests.restart.store(true, Ordering::Release);
}

unsafe extern "C" fn gui_hints_changed(h: *const clap_host) {
    // SAFETY: see `host`.
    unsafe { host(h) }.ask_gui(|a| a.hints_changed = true);
}

/// Met in the next `tick`, which CLAP allows: true says it will be.
unsafe extern "C" fn gui_request_resize(h: *const clap_host, width: u32, height: u32) -> bool {
    // SAFETY: see `host`.
    let host = unsafe { host(h) };
    if !host.requests.editor_open.load(Ordering::Acquire) || width == 0 || height == 0 {
        return false;
    }
    host.ask_gui(|a| a.resize = Some((width, height)));
    true
}

unsafe extern "C" fn gui_request_show(h: *const clap_host) -> bool {
    // SAFETY: see `host`.
    let host = unsafe { host(h) };
    let open = host.requests.editor_open.load(Ordering::Acquire);
    if open {
        host.ask_gui(|a| (a.show, a.hide) = (true, false));
    }
    open
}

unsafe extern "C" fn gui_request_hide(h: *const clap_host) -> bool {
    // SAFETY: see `host`.
    let host = unsafe { host(h) };
    let open = host.requests.editor_open.load(Ordering::Acquire);
    if open {
        host.ask_gui(|a| (a.show, a.hide) = (false, true));
    }
    open
}

unsafe extern "C" fn gui_closed(h: *const clap_host, was_destroyed: bool) {
    // SAFETY: see `host`.
    unsafe { host(h) }.ask_gui(|a| a.closed = Some(was_destroyed));
}

/// The shortest period a timer gets: a plug-in asking for 0 ms would otherwise fire every
/// frame for nothing.
const MIN_PERIOD: Duration = Duration::from_millis(1);

unsafe extern "C" fn register_timer(h: *const clap_host, period_ms: u32, timer_id: *mut u32) -> bool {
    // SAFETY: see `host`.
    let host = unsafe { host(h) };
    if !host.is_main_thread() || timer_id.is_null() {
        return false;
    }
    let Ok(mut timers) = host.timers.try_borrow_mut() else { return false };
    let id = host.next_timer.get();
    host.next_timer.set(id.wrapping_add(1));
    let period = Duration::from_millis(period_ms.into()).max(MIN_PERIOD);
    timers.push(Timer { id, period, due: Instant::now() + period });
    // SAFETY: the plug-in passes somewhere to write the id.
    unsafe { *timer_id = id };
    drop(timers);
    host.wake();
    true
}

unsafe extern "C" fn unregister_timer(h: *const clap_host, timer_id: u32) -> bool {
    // SAFETY: see `host`.
    let host = unsafe { host(h) };
    if !host.is_main_thread() {
        return false;
    }
    let Ok(mut timers) = host.timers.try_borrow_mut() else { return false };
    let before = timers.len();
    timers.retain(|t| t.id != timer_id);
    timers.len() != before
}
