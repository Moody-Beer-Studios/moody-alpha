//! A plug-in hosted in a helper process (`moody-host`) instead of Moody's own, behind the
//! same `Backend` and `AudioHalf` as one hosted here: what loading it holds up, and what its
//! crash takes down, is the helper. One helper for every instance. macOS only so far (the
//! wait on shared memory is macOS 14.4's); elsewhere, and on an older system, a plug-in asked
//! for in a helper is hosted in process.
//!
//! Two channels cross the processes:
//!
//! - **The control channel** (`wire.rs`): lines of JSON, asks down the helper's stdin and
//!   what it tells up its stdout. Everything the main-thread half does goes here, and of the
//!   audio half what is called off the audio thread (`prepare`, `set_channels`), which waits
//!   for its answer. What the window reads every frame (the parameters, their values and
//!   texts, the latency, what `tick` reports) is kept on Moody's side and brought up to date
//!   by what the helper tells, so that reading it never waits.
//! - **The block** (`shm.rs`): shared memory that carries one call of the audio half at a
//!   time, there and back, with two words to wake each other on. The audio thread asks,
//!   waits no longer than its patience, and plays silence when the helper was not done by
//!   then; it does not ask again until the helper has caught up, and plays silence at once
//!   meanwhile, as it does once the helper is gone.
//!
//! The helper (`helper.rs`) hosts the plug-in with this crate's own in-process hosting, on
//! its main thread and an audio thread of its own. `client.rs` is Moody's side.
//!
//! The editor is a window of the helper's, made by the hosting code the helper already uses
//! (`PluginHandle::open_editor`, `window/mac.rs`) and dressed there for an app that is hardly
//! ever the active one. Clicking it makes the helper the active app; the helper tells Moody
//! when it becomes or stops being active, and `Plugins` has every helper take its editor off
//! the screen once neither Moody nor any helper has been active for a moment. Space and the
//! ⌘-keys the plug-in does not use come back as news, for Moody to act on.
//!
//! A helper that dies is told from one that hangs: the first is seen at once (its process
//! ended) and `Plugins` loads its plug-in again in a new helper, with the copy of its state
//! that Moody keeps (asked for without waiting, `Backend::fetch_state`); the second lives,
//! but gives no block it was asked for or leaves its main run loop unturned (`Ping`) for
//! `HelperConfig::stall`, and is only reported (`Backend::stalled`), never killed.
//!
//! The helper's audio thread works for the block of Moody's audio device, and macOS runs it
//! as fast as the device's own thread only once it has joined the device's workgroup. The
//! engine reads that workgroup, `Plugins` hands it to every helper and again when the device
//! changes, and the helper's audio thread joins it between blocks (`ports.rs`).
//!
//! A render, a freeze or a flatten makes its own instances in helpers of their own, which
//! it waits for at every block (`HelperConfig::RENDER`) and whose audio threads work at no
//! deadline; a block one does not give back fails the file instead of leaving a gap in it
//! (`Backend::watch`, `moody_engine::render::Watch`).

#[cfg(target_os = "macos")]
pub(crate) mod client;
#[cfg(target_os = "macos")]
mod helper;
#[cfg(target_os = "macos")]
mod panel;
#[cfg(target_os = "macos")]
mod ports;
#[cfg(target_os = "macos")]
mod shm;
#[cfg(target_os = "macos")]
mod wire;

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// What a binary is passed to serve as a helper that hosts a plug-in.
pub const SERVE_HOST: &str = "--moody-host";

/// What says where plug-ins are hosted when the app starts: `process` for Moody's own
/// process (to measure against, or to have a plug-in under a debugger with Moody).
pub const HOST_ENV: &str = "MOODY_PLUGIN_HOST";

/// Where the plug-ins of a project are hosted.
#[derive(Debug, Clone, Default)]
pub enum Hosting {
    /// In Moody's own process: where a `Plugins` that is not told hosts, as in the tests.
    #[default]
    InProcess,
    /// Each in a helper process of its own, where the system can; else in process.
    Helper(HelperConfig),
}

impl Hosting {
    /// Where the app hosts: in helpers, unless the environment asks for its own process
    /// (`MOODY_PLUGIN_HOST=process`). For a binary that calls `serve_host_if_asked`.
    pub fn from_env() -> Hosting {
        Self::asked(std::env::var(HOST_ENV).ok().as_deref())
    }

    /// What a value of `MOODY_PLUGIN_HOST` asks for: `process` for this process; anything
    /// else, or none, for helpers, as `HelperConfig::itself` has them.
    pub fn asked(value: Option<&str>) -> Hosting {
        match value {
            Some("process") => Hosting::InProcess,
            _ => Hosting::Helper(HelperConfig::itself()),
        }
    }
}

/// How plug-ins are hosted in helpers.
#[derive(Debug, Clone)]
pub struct HelperConfig {
    /// The program that hosts one plug-in, and what it is given; see `default_host_helper`.
    pub program: PathBuf,
    pub args: Vec<OsString>,
    /// How long the audio thread waits for a helper's block.
    pub patience: Patience,
    /// How long a helper that lives may give no block it was asked for, or leave its main
    /// run loop unturned, before its plug-in is reported as not responding. It is not killed
    /// for it: a plug-in may be busy, and the report is taken back when it answers again.
    pub stall: Duration,
    /// How long a helper may take to load its plug-in before the load is reported as not
    /// answering; it is waited for all the same. Long: while it loads, a helper cannot be
    /// told from one that hangs, and an instrument with gigabytes of samples to read back
    /// takes minutes.
    pub load_stall: Duration,
}

impl HelperConfig {
    /// Five seconds without a block or an answer is no hiccup any more, and short enough to
    /// be told while the user still wonders.
    pub const STALL: Duration = Duration::from_secs(5);
    /// Three minutes: longer than any plug-in was seen to load, shorter than giving up hope.
    pub const LOAD_STALL: Duration = Duration::from_secs(180);
    /// How long a render waits for a block from a helper: offline a plug-in may take its
    /// time, but a block it is a minute at is one it will not give.
    pub const RENDER: Duration = Duration::from_secs(60);

    /// `moody-host` beside the running binary, with the patience the engine's device asks
    /// for: for tests and tools, which cannot be their own helpers.
    pub fn new() -> HelperConfig {
        Self::with(default_host_helper(), Vec::new())
    }

    /// The running binary as its own helper, for one that calls `serve_host_if_asked`, as the
    /// app does. Not a `moody-host` beside it: one left there by an earlier build would host
    /// with older code than asks it.
    pub fn itself() -> HelperConfig {
        match std::env::current_exe() {
            Ok(exe) => Self::with(exe, vec![SERVE_HOST.into()]),
            Err(_) => Self::new(),
        }
    }

    fn with(program: PathBuf, args: Vec<OsString>) -> HelperConfig {
        HelperConfig { program, args, patience: Patience::of_device(), stall: Self::STALL, load_stall: Self::LOAD_STALL }
    }
}

/// What process `pid` takes of the machine's memory, in bytes, as Activity Monitor counts it
/// (its footprint: the pages it wrote, compressed or not; not the files it maps). None when
/// it cannot be read: the process is gone, or this is not macOS.
pub(crate) fn footprint(pid: u32) -> Option<u64> {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: plain data, which the call fills.
        let mut info: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
        let buffer = &mut info as *mut libc::rusage_info_v4 as *mut libc::rusage_info_t;
        // SAFETY: a buffer of the flavour asked for.
        let ok = unsafe { libc::proc_pid_rusage(pid as i32, libc::RUSAGE_INFO_V4, buffer) } == 0;
        ok.then_some(info.ri_phys_footprint)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = pid;
        None
    }
}

impl Default for HelperConfig {
    fn default() -> Self {
        Self::new()
    }
}

/// How long the audio thread waits for a helper to play a block before it plays silence
/// instead. `Fx::process` is given no deadline, so this is where one comes from. Shared by
/// every plug-in hosted with the configuration that holds it, and may change while they
/// play.
#[derive(Debug, Clone)]
pub struct Patience {
    ns: Arc<AtomicU64>,
    of_device: bool,
}

impl Patience {
    /// On the simulated device, which has no deadline to miss and may be stepped faster or
    /// slower than the clock: long enough that only a helper that hangs runs out of it.
    pub const SIMULATED: Duration = Duration::from_secs(10);
    /// On a device whose block is not known yet.
    pub const UNKNOWN: Duration = Duration::from_millis(10);
    /// The share of a real device's block that is waited for: a helper that takes all of a
    /// block has missed it anyway, and what is left lets the block that goes without it
    /// still be in time.
    pub const OF_A_BLOCK: f64 = 0.75;

    /// Always `wait`: for tests, and for tools with no device.
    pub fn fixed(wait: Duration) -> Patience {
        Patience { ns: Arc::new(AtomicU64::new(wait.as_nanos() as u64)), of_device: false }
    }

    /// What the engine's device asks for, which `Plugins::tick` keeps it at: `OF_A_BLOCK`
    /// of a real device's block, `SIMULATED` on the simulated one.
    pub fn of_device() -> Patience {
        Patience { ns: Arc::new(AtomicU64::new(Self::UNKNOWN.as_nanos() as u64)), of_device: true }
    }

    /// Whether it follows the engine's device.
    pub fn follows_device(&self) -> bool {
        self.of_device
    }

    pub fn get(&self) -> Duration {
        Duration::from_nanos(self.ns())
    }

    pub fn set(&self, wait: Duration) {
        self.ns.store(wait.as_nanos() as u64, Ordering::Relaxed);
    }

    /// Without allocating: the audio thread asks before every block.
    pub(crate) fn ns(&self) -> u64 {
        self.ns.load(Ordering::Relaxed)
    }
}

/// How many helper processes of this one ended by a signal other than a kill, since it
/// started: helpers that crashed by themselves. None where plug-ins have no helpers.
pub fn helpers_crashed() -> u64 {
    #[cfg(target_os = "macos")]
    return client::crashed();
    #[cfg(not(target_os = "macos"))]
    0
}

/// `moody-host` beside the running binary, where cargo and the app bundle both put it, or
/// one folder up from a test binary in `deps`.
pub fn default_host_helper() -> PathBuf {
    crate::scan::beside("moody-host")
}

/// Call first thing in `main`, on the main thread: when the process was started to host a
/// plug-in (`moody --moody-host`), does that and never returns. So the app is its own helper
/// (`HelperConfig::itself`).
pub fn serve_host_if_asked() {
    if std::env::args_os().nth(1).is_some_and(|a| a == SERVE_HOST) {
        host_and_exit();
    }
}

/// Hosts one plug-in for the Moody that started this process, until that Moody says quit or
/// is gone: what a helper process does. On the process's main thread.
pub fn host_and_exit() -> ! {
    #[cfg(target_os = "macos")]
    helper::serve();
    #[cfg(not(target_os = "macos"))]
    {
        eprintln!("moody-host: plug-ins are hosted in helpers on macOS only so far");
        std::process::exit(2)
    }
}

/// What the editor of a plug-in in a helper is like, for tests and for looking at it: its
/// window is not one of this process's (`PluginHandle::editor_look`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditorLook {
    pub title: String,
    /// The size of the window's content, in points.
    pub content: (f64, f64),
    /// Its top-left corner, as `Place` has it.
    pub place: (f64, f64),
    /// The sizes of the views in the window's content view: the plug-in's.
    pub views: Vec<(f64, f64)>,
    pub resizable: bool,
    /// Whether the window is on the screen: never while editors are kept off it.
    pub visible: bool,
    /// Whether Moody has it off the screen because neither it nor a helper is active.
    pub away: bool,
    /// Whether the window does not hide by itself when its app is not the active one, may
    /// show over a full-screen window, and comes to the Space in use: a helper's dress.
    pub stays: bool,
    /// Whether the window floats above other windows, as Moody's own do not.
    pub floats: bool,
    pub over_full_screen: bool,
    pub follows_space: bool,
    /// The picture's size in pixels, and its colours at the top left, the middle and the
    /// bottom right, as its own colour space has them.
    pub pixels: (usize, usize),
    pub colours: [(f64, f64, f64); 3],
    /// The colour asked about, as the picture's colour space has it.
    pub wanted: Option<(f64, f64, f64)>,
    /// What the host bar over it shows: the track, and whether the switch says it works.
    pub bar: (String, bool),
    /// The picture as a PNG in base64; empty unless asked for. See `png`.
    pub picture: String,
}

impl EditorLook {
    /// The picture of the window's content as a PNG file's bytes, when it was asked for.
    pub fn png(&self) -> Option<Vec<u8>> {
        moody_model::base64::decode(&self.picture).ok().filter(|png| !png.is_empty())
    }
}

/// What a user's hands would do to the editor's window of a plug-in in a helper, for tests
/// (`PluginHandle::editor_try`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum EditorTry {
    /// The window's close button.
    Close,
    /// A press on the bypass switch of the host bar, where the pointer would be.
    Bypass,
    /// The window's frame dragged towards this size: answered with the content size the
    /// window lets it have.
    WouldResize(f64, f64),
    /// The window's content resized to this.
    Resize(f64, f64),
    /// The window dragged so that its top-left corner is here.
    MoveTo(f64, f64),
    /// A key pressed in the plug-in's view; with `command`, a key equivalent given to the
    /// window as AppKit gives one.
    Key { text: String, command: bool, shift: bool, repeat: bool },
    /// The helper's app made the active one, or not: what a click in its editor, or in
    /// another app's window, does. Only what the helper says of itself changes.
    Active(bool),
}

/// What the blocks of a plug-in in a helper cost since this was last asked: the plug-in's own
/// work as the helper's audio thread timed it, and the hop, which is the rest of what
/// Moody's audio thread waited (waking the helper's thread, and hearing back).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockCosts {
    pub blocks: u64,
    /// The idle blocks of a stopped transport it was asked for, which have no audio.
    pub idles: u64,
    /// The mean and the longest of the plug-in's work for a block.
    pub work: Duration,
    pub work_worst: Duration,
    /// The mean and the longest of the hop.
    pub hop: Duration,
    pub hop_worst: Duration,
}
