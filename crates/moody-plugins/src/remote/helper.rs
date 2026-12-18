//! The helper process: it holds one plug-in, hosted as Moody hosts one in its own process
//! (`PluginHandle` on its main thread, `PluginFx` on an audio thread of its own), obeys what
//! Moody asks down its stdin and plays the blocks Moody puts in the shared memory.
//!
//! Its main thread is the process's first, which runs AppKit's events: plug-ins count on
//! the main run loop for their timers and their own queued work, and the editor's window
//! lives on it. An ask is taken up from that loop as it arrives, so that Moody waits for an
//! answer no longer than the plug-in takes over it.
//!
//! The helper is an accessory app: no Dock icon, no menu bar. A click in its editor makes it
//! the active app, which it tells Moody, as it does when it stops being that.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::fs::File;
use std::io::{BufRead, Write};
use std::os::fd::FromRawFd;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use moody_dsp::fx::Fx;
use moody_dsp::midi::{MidiEvent, Transport};
use moody_model::base64;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSEventMask};
use objc2_foundation::{NSDate, NSDefaultRunLoopMode};

use super::ports::{self, Membership};
use super::shm::now;
use super::shm::{Block, Body, Futex, IDLE, MAX_FRAMES, MAX_NOTES, MAX_OPS, MONO, Note, OP_PARAM, OP_RESET, Region, STEREO};
use super::wire::{Ask, Bits, Change, Loaded, News, PROTOCOL, Reply, Request, Tell};
use super::{EditorTry, panel};
use crate::editor::Place;
use crate::plugin::ParamChange;
use crate::{PluginFx, PluginHandle};
use moody_engine::Workgroup;

/// How often every parameter's value is read, to tell Moody of those that moved by
/// themselves (a meter, a value another parameter drags along): about once a frame of the
/// window, and never more than a twentieth of the main thread's time.
const POLL: Duration = Duration::from_millis(33);
/// How long a value Moody set may take to reach the plug-in (it goes through its audio
/// thread) before Moody is told what the plug-in holds instead, and how often it is looked
/// for meanwhile.
const SETTLE: Duration = Duration::from_millis(250);
const SETTLING: Duration = Duration::from_millis(2);
/// How long a helper told to quit has to let go of its plug-in before it ends regardless.
const QUIT_GRACE: Duration = Duration::from_secs(3);

const NOTHING: &str = "it holds no plug-in";

/// The main dispatch queue: what the main run loop runs between events.
#[repr(C)]
struct Queue {
    _opaque: [u8; 0],
}

unsafe extern "C" {
    static _dispatch_main_q: Queue;
    fn dispatch_async_f(queue: *const Queue, context: *mut c_void, work: extern "C" fn(*mut c_void));
}

/// Where Moody is told: a copy of what was stdout. Apart from the helper, so that a ping is
/// answered while the helper is in the middle of a call (see `turn`).
static OUT: Mutex<Option<File>> = Mutex::new(None);

/// Pings that wait for the main run loop to come round.
static PINGS: Mutex<Vec<u64>> = Mutex::new(Vec::new());

fn say(tell: &Tell) {
    if let Ok(line) = serde_json::to_string(tell)
        && let Some(out) = OUT.lock().unwrap_or_else(|e| e.into_inner()).as_mut()
    {
        let _ = writeln!(out, "{line}");
    }
}

/// Answers the pings that came: the main run loop turns.
fn answer_pings() {
    let pings = std::mem::take(&mut *PINGS.lock().unwrap_or_else(|e| e.into_inner()));
    for re in pings {
        say(&Tell::Answer { re, reply: Ok(Reply::Pong) });
    }
}

thread_local! {
    /// The helper, on its main thread. Borrowed while it obeys or ticks: what the run loop
    /// brings up meanwhile (a plug-in may run it inside a call) waits for the next turn.
    static HELPER: RefCell<Option<Helper>> = const { RefCell::new(None) };
}

fn with_helper<R>(f: impl FnOnce(&mut Helper) -> R) -> Option<R> {
    HELPER.with(|h| h.try_borrow_mut().ok()?.as_mut().map(f))
}

/// A turn of the main run loop, asked for by `wake_main`. Pings are answered whether or not
/// the helper can take its turn: while a plug-in runs the loop inside one of its calls (a
/// dialog of its own) the helper is busy, and alive.
extern "C" fn turn(_: *mut c_void) {
    answer_pings();
    with_helper(Helper::turn);
}

/// Has the main thread take a turn soon, from any thread.
fn wake_main() {
    // SAFETY: the main queue lives as long as the process; `turn` takes no context.
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, std::ptr::null_mut(), turn) };
}

/// Runs the helper: never returns. The process ends when Moody says quit or its stdin
/// closes, which it does when Moody is gone, however it went.
pub fn serve() -> ! {
    // What a plug-in prints must not be read as an answer: answers go on a copy of stdout,
    // and stdout itself becomes stderr.
    // SAFETY: file descriptors of this process, before anything else uses them.
    let out = unsafe {
        let fd = libc::dup(1);
        libc::dup2(2, 1);
        File::from_raw_fd(fd)
    };
    let (tx, asks) = mpsc::channel();
    if let Err(e) = std::thread::Builder::new().name("moody-host-asks".into()).spawn(move || read_asks(tx)) {
        eprintln!("moody-host: no thread to listen on: {e}");
        std::process::exit(2);
    }
    let Some(mtm) = MainThreadMarker::new() else {
        eprintln!("moody-host: not started on the process's main thread");
        std::process::exit(2);
    };
    let app = NSApplication::sharedApplication(mtm);
    // No Dock icon and no menu bar of its own.
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    app.finishLaunching();
    crate::window::be_a_helper();
    *OUT.lock().unwrap_or_else(|e| e.into_inner()) = Some(out);
    HELPER.with(|h| *h.borrow_mut() = Some(Helper::new(asks)));
    loop {
        objc2::rc::autoreleasepool(|_| {
            let wait = with_helper(|h| h.until_next()).unwrap_or(POLL);
            let until = NSDate::dateWithTimeIntervalSinceNow(wait.as_secs_f64());
            // SAFETY: the run loop mode is AppKit's own constant.
            let mode = unsafe { NSDefaultRunLoopMode };
            while let Some(event) = app.nextEventMatchingMask_untilDate_inMode_dequeue(NSEventMask::Any, Some(&until), mode, true)
            {
                app.sendEvent(&event);
                // A click that made this the active app is told at once.
                with_helper(|h| h.active_news(app.isActive()));
            }
            with_helper(|h| h.active_news(app.isActive()));
            answer_pings();
            with_helper(Helper::turn);
        });
    }
}

/// Reads Moody's asks, a line each, and hands them to the main thread.
fn read_asks(tx: Sender<Request>) {
    let mut quitting = false;
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        match serde_json::from_str::<Request>(&line) {
            Ok(request) => {
                quitting |= matches!(request.ask, Ask::Quit);
                if matches!(request.ask, Ask::Ping) {
                    PINGS.lock().unwrap_or_else(|e| e.into_inner()).push(request.id);
                } else if tx.send(request).is_err() {
                    break;
                }
                wake_main();
            }
            Err(e) => eprintln!("moody-host: an ask that cannot be read: {e}"),
        }
    }
    // Moody is gone, or waits for nothing more: so is the reason to be here. One told to
    // quit gets a moment to let go of its plug-in, should the plug-in hang over that.
    if quitting {
        std::thread::sleep(QUIT_GRACE);
    }
    end()
}

/// Ends the process without unloading anything: some plug-ins crash in their teardown.
fn end() -> ! {
    // SAFETY: ends the process.
    unsafe { libc::_exit(0) }
}

/// The plug-in's audio half and the thread that plays through it.
struct Audio {
    region: Arc<Region>,
    futex: Futex,
    /// The audio thread has it for a block at a time; the main thread to prepare it, lay it
    /// out and drop it, as the formats want. Moody asks for neither while the other runs.
    fx: Arc<Mutex<Option<PluginFx>>>,
    /// The time of the largest block, seconds as bits, for the thread's real-time policy.
    period: Arc<AtomicU64>,
    /// The workgroup the audio thread is to be in.
    wanted: Arc<Wanted>,
    thread: Option<JoinHandle<()>>,
}

/// The workgroup the audio thread is to be in, which it joins and leaves itself, between
/// blocks: the number Moody gave with it (0 for none), and the workgroup.
#[derive(Default)]
struct Wanted {
    serial: AtomicU32,
    group: Mutex<Option<Workgroup>>,
}

struct Helper {
    asks: Receiver<Request>,
    handle: Option<PluginHandle>,
    audio: Option<Audio>,
    /// The parameters there are, and the value Moody was last told of each (as bits).
    ids: Vec<u32>,
    told: HashMap<u32, u64>,
    /// Values Moody set that the plug-in may not hold yet (as bits), and since when.
    settling: Vec<(u32, u64, Instant)>,
    /// The last ask obeyed.
    obeyed: u64,
    poll_due: Instant,
    restart_told: bool,
    misbehaviour: u32,
    /// Asked to render offline: its audio thread then works at no deadline.
    offline: bool,
    /// Whether the editor is open and where, as Moody was last told.
    editor_told: (bool, Option<Place>),
    /// Whether this is the active app, as Moody was last told, and as a test has it pretend.
    active_told: bool,
    pretend_active: Option<bool>,
    /// Where Moody sends workgroups for the audio thread to join.
    port: Option<ports::Port>,
}

impl Helper {
    fn new(asks: Receiver<Request>) -> Helper {
        Helper {
            asks,
            handle: None,
            audio: None,
            ids: Vec::new(),
            told: HashMap::new(),
            settling: Vec::new(),
            obeyed: 0,
            poll_due: Instant::now(),
            restart_told: false,
            misbehaviour: 0,
            offline: false,
            editor_told: (false, None),
            active_told: false,
            pretend_active: None,
            port: ports::listen(),
        }
    }

    /// Has the audio thread join `group` under `serial`, or leave what it is in.
    fn follow(&mut self, group: Option<Workgroup>, serial: u32) {
        let Some(audio) = &self.audio else { return };
        *audio.wanted.group.lock().unwrap_or_else(|e| e.into_inner()) = group;
        audio.wanted.serial.store(serial, SeqCst);
        // Now, not when it next looks.
        audio.futex.wake(&audio.region.req);
    }

    /// Tells Moody when this became the active app or stopped being it.
    fn active_news(&mut self, active: bool) {
        let active = self.pretend_active.unwrap_or(active);
        if active != self.active_told {
            self.active_told = active;
            self.tell(&Tell::News(News::Active(active)));
        }
    }

    /// Tells Moody when the editor opened, closed, hid, showed or moved by itself.
    fn editor_news(&mut self) {
        let Some(handle) = &self.handle else { return };
        let now = (handle.editor_is_open(), handle.editor_place());
        if now != self.editor_told {
            self.editor_told = now;
            self.tell(&Tell::News(News::Editor { open: now.0, place: now.1 }));
        }
    }

    fn tell(&mut self, tell: &Tell) {
        say(tell);
    }

    /// How long the run loop may run before the next turn is due.
    fn until_next(&self) -> Duration {
        let now = Instant::now();
        let mut wait = self.poll_due.saturating_duration_since(now);
        if !self.settling.is_empty() {
            wait = wait.min(SETTLING);
        }
        if let Some(timer) = self.handle.as_ref().and_then(|h| h.next_timer()) {
            wait = wait.min(timer.saturating_duration_since(now));
        }
        wait.clamp(Duration::from_millis(1), POLL)
    }

    /// Obeys what was asked since the last turn, then meets what the plug-in asked for.
    fn turn(&mut self) {
        while let Ok(Request { id, ask }) = self.asks.try_recv() {
            let unanswered = matches!(
                ask,
                Ask::SetParam { .. }
                    | Ask::DropFx
                    | Ask::EditorsAway(_)
                    | Ask::EditorBar(_)
                    | Ask::JoinWorkgroup { .. }
                    | Ask::LeaveWorkgroup
                    | Ask::Quit
            );
            let answered = !unanswered;
            let reply = self.obey(ask);
            self.obeyed = id;
            if answered {
                self.tell(&Tell::Answer { re: id, reply });
            } else if let Err(e) = reply {
                eprintln!("moody-host: {e}");
            }
        }
        self.tick();
    }

    fn handle(&mut self) -> Result<&mut PluginHandle, String> {
        self.handle.as_mut().ok_or_else(|| NOTHING.to_owned())
    }

    /// Calls `f` with the audio half, which the audio thread has let go of.
    fn with_fx<R>(&mut self, f: impl FnOnce(&mut PluginFx) -> R) -> Result<R, String> {
        let audio = self.audio.as_ref().ok_or(NOTHING)?;
        let mut fx = audio.fx.lock().unwrap_or_else(|e| e.into_inner());
        fx.as_mut().map(f).ok_or_else(|| "its audio half is gone".to_owned())
    }

    fn obey(&mut self, ask: Ask) -> Result<Reply, String> {
        match ask {
            Ask::Load { protocol, format, bundle, id, state, shm, block } => {
                if protocol != PROTOCOL || block != size_of::<Block>() {
                    return Err("its helper is of another build of Moody".into());
                }
                if self.handle.is_some() {
                    return Err("its helper holds a plug-in already".into());
                }
                let futex = Futex::find().ok_or("this system cannot wait on shared memory (macOS 14.4 brought that)")?;
                let region = Region::open(&shm).map_err(|e| format!("the shared block {shm} could not be opened: {e}"))?;
                let mut handle = crate::load::load_now(format, &bundle, &id).map_err(|e| e.0)?;
                let restore = |s: String| base64::decode(&s).map_err(|e| e.to_string());
                let state_error = state.and_then(|s| restore(s).and_then(|b| handle.load_state(&b).map_err(|e| e.0)).err());
                let fx = handle.take_fx().ok_or("it has no audio half")?;
                // What the plug-in asks of its host is met at the next turn.
                handle.set_waker(Some(Arc::new(wake_main)));
                let (region, fx) = (Arc::new(region), Arc::new(Mutex::new(Some(fx))));
                let (period, wanted) = (Arc::new(AtomicU64::new(0)), Arc::new(Wanted::default()));
                let thread = {
                    let (region, fx, period, wanted) = (region.clone(), fx.clone(), period.clone(), wanted.clone());
                    std::thread::Builder::new()
                        .name("moody-host-audio".into())
                        .spawn(move || play(&region, futex, &fx, &period, &wanted))
                        .map_err(|e| format!("no thread to play on: {e}"))?
                };
                self.audio = Some(Audio { region, futex, fx, period, wanted, thread: Some(thread) });
                let params = handle.params();
                let values = self.read_all(&handle, params.iter().map(|p| p.id).collect());
                let loaded = Loaded {
                    info: handle.info().clone(),
                    params,
                    values,
                    channels: handle.channels(),
                    latency: handle.latency(),
                    state_error,
                    misbehaviour: handle.host_misbehaviour(),
                    has_editor: handle.has_editor(),
                };
                self.misbehaviour = loaded.misbehaviour;
                self.handle = Some(handle);
                Ok(Reply::Loaded(Box::new(loaded)))
            }
            Ask::Prepare { rate, max_block } => {
                let (active, latency, tail, takes_notes) = self.with_fx(|fx| {
                    fx.prepare(rate.0, max_block);
                    (fx.is_active(), fx.latency(), fx.tail(), fx.takes_notes())
                })?;
                if let Some(audio) = &self.audio {
                    // Offline there is no deadline: the thread works as a render's does.
                    let period = if self.offline { f64::INFINITY } else { max_block as f64 / rate.0 };
                    audio.period.store(period.to_bits(), SeqCst);
                }
                // A restart it asks for from here on is news again.
                self.restart_told = false;
                // What preparing changed is told before the answer.
                self.poll(true);
                let channels = self.handle()?.channels();
                Ok(Reply::Prepared { active, latency, tail: Bits(tail), channels, takes_notes })
            }
            Ask::SetChannels { channels } => {
                let (fits, active) = self.with_fx(|fx| (fx.set_channels(channels), fx.is_active()))?;
                Ok(Reply::Channels { fits, active, channels: self.handle()?.channels() })
            }
            Ask::SetParam { id, value } => {
                self.handle()?.set_param(id, value.0);
                self.settling.retain(|s| s.0 != id);
                self.settling.push((id, value.0.to_bits(), Instant::now()));
                Ok(Reply::Done)
            }
            Ask::ParamText { id, value } => Ok(Reply::Text { id, value, text: self.handle()?.param_text(id, value.0) }),
            Ask::ParamFromText { id, text } => Ok(Reply::Value(self.handle()?.param_from_text(id, &text).map(Bits))),
            Ask::SaveState => Ok(Reply::State(base64::encode(&self.handle()?.save_state().map_err(|e| e.0)?))),
            Ask::LoadState { state } => {
                let bytes = base64::decode(&state).map_err(|e| e.to_string())?;
                self.handle()?.load_state(&bytes).map_err(|e| e.0)?;
                self.poll(true);
                Ok(Reply::Done)
            }
            Ask::SetOffline => {
                self.offline = true;
                Ok(Reply::Flag(self.handle()?.set_offline()))
            }
            Ask::DropFx => {
                // Dropped here, on the plug-in's main thread, which deactivates it.
                let fx = self.audio.as_ref().and_then(|a| a.fx.lock().unwrap_or_else(|e| e.into_inner()).take());
                drop(fx);
                Ok(Reply::Done)
            }
            Ask::OpenEditor { title, place, bar, off_screen } => {
                crate::keep_editors_off_screen(off_screen);
                let handle = self.handle()?;
                handle.set_editor_bar(&bar);
                let error = handle.open_editor(&title, place).err().map(|e| e.0);
                // Only one that would not open is asked again whether it has one at all.
                let has = error.is_none() || handle.has_editor();
                let (open, place) = (handle.editor_is_open(), handle.editor_place());
                self.editor_told = (open, place);
                Ok(Reply::Editor { has, open, place, error })
            }
            Ask::CloseEditor => {
                self.handle()?.close_editor();
                self.editor_told = (false, None);
                Ok(Reply::Done)
            }
            Ask::EditorBar(bar) => {
                self.handle()?.set_editor_bar(&bar);
                Ok(Reply::Done)
            }
            Ask::EditorsAway(away) => {
                panel::set_away(self.handle()?, away);
                Ok(Reply::Done)
            }
            Ask::LookAtEditor { picture, colour } => {
                Ok(Reply::Looked(panel::look(self.handle()?, picture, colour).map(Box::new)))
            }
            Ask::TryEditor(what) => {
                if let EditorTry::Active(active) = what {
                    self.pretend_active = Some(active);
                    self.active_news(active);
                }
                Ok(Reply::Tried(panel::try_it(self.handle()?, &what)))
            }
            Ask::Said { library, symbol } => {
                // SAFETY: for tests, which name a function of this signature in a library the
                // plug-in already has loaded.
                let said = unsafe {
                    let library = libloading::Library::new(&library).map_err(|e| e.to_string())?;
                    let said: libloading::Symbol<unsafe extern "C" fn(*mut u8, usize) -> usize> =
                        library.get(symbol.as_bytes()).map_err(|e| e.to_string())?;
                    let mut buf = vec![0u8; said(std::ptr::null_mut(), 0)];
                    said(buf.as_mut_ptr(), buf.len());
                    String::from_utf8_lossy(&buf).into_owned()
                };
                Ok(Reply::Said(said))
            }
            Ask::JoinWorkgroup { serial } => {
                // The port was sent before the ask was: it is there, or it never will be.
                let group = self.port.and_then(|port| ports::take(port, 200));
                self.follow(group, serial);
                Ok(Reply::Done)
            }
            Ask::LeaveWorkgroup => {
                self.follow(None, 0);
                Ok(Reply::Done)
            }
            // Answered by the run loop itself: see `turn`.
            Ask::Ping => Ok(Reply::Pong),
            Ask::Quit => self.quit(),
        }
    }

    /// Lets go of the plug-in as a host should (its audio thread ended, then deactivated and
    /// destroyed on this thread) and ends the process.
    fn quit(&mut self) -> ! {
        if let Some(mut audio) = self.audio.take() {
            audio.region.quit.store(1, SeqCst);
            audio.futex.wake(&audio.region.req);
            if let Some(thread) = audio.thread.take() {
                let _ = thread.join();
            }
            let fx = audio.fx.lock().unwrap_or_else(|e| e.into_inner()).take();
            drop(fx);
        }
        self.handle = None;
        end()
    }

    /// Every value of `ids`, which are the parameters from now on, as Moody is told them.
    fn read_all(&mut self, handle: &PluginHandle, ids: Vec<u32>) -> Vec<(u32, Bits)> {
        let values: Vec<(u32, Bits)> = ids.iter().filter_map(|id| Some((*id, Bits(handle.param_value(*id)?)))).collect();
        self.told = values.iter().map(|(id, v)| (*id, v.0.to_bits())).collect();
        self.ids = ids;
        values
    }

    /// Handles what the plug-in asked for since the last turn, and tells Moody what came
    /// of it.
    fn tick(&mut self) {
        let Some(mut handle) = self.handle.take() else { return };
        let tick = handle.tick();
        if tick.params_changed {
            let params = handle.params();
            let values = self.read_all(&handle, params.iter().map(|p| p.id).collect());
            self.tell(&Tell::News(News::Params { after: self.obeyed, params, values }));
        }
        let misbehaviour = handle.host_misbehaviour();
        let restart = tick.restart && !self.restart_told;
        self.restart_told = tick.restart;
        let news = restart || tick.latency_changed || tick.params_changed || tick.state_dirty || !tick.param_changes.is_empty();
        let editor = tick.editor_closed || tick.space > 0 || tick.bypass > 0 || !tick.keys.is_empty() || tick.replace.is_some();
        if news || editor || misbehaviour != self.misbehaviour {
            self.misbehaviour = misbehaviour;
            for change in &tick.param_changes {
                if let ParamChange::Value { id, value } = change {
                    self.told.insert(*id, value.to_bits());
                }
            }
            self.tell(&Tell::News(News::Tick {
                restart,
                latency_changed: tick.latency_changed,
                params_changed: tick.params_changed,
                state_dirty: tick.state_dirty,
                changes: tick.param_changes.into_iter().map(Change::from).collect(),
                misbehaviour,
                editor_closed: tick.editor_closed,
                space: tick.space,
                bypass: tick.bypass,
                keys: tick.keys,
                replace: tick.replace,
            }));
        }
        self.handle = Some(handle);
        self.editor_news();
        self.poll(false);
    }

    /// Tells Moody the values that are no longer what it was last told: those it set, as
    /// soon as the plug-in holds them, and all of them when a poll is due or `now`.
    fn poll(&mut self, now: bool) {
        let Some(handle) = &self.handle else { return };
        let mut news = Vec::new();
        let started = Instant::now();
        let told = &mut self.told;
        // A value on its way through the audio thread reads as an older one until it has
        // arrived: telling that would have Moody show the control jump back. One the plug-in
        // never comes to hold as it was set (rounded, refused) is told once it is late.
        self.settling.retain(|(id, set, since)| {
            let late = started.duration_since(*since) > SETTLE;
            match handle.param_value(*id) {
                Some(value) if late || value.to_bits() == *set => {
                    told.insert(*id, value.to_bits());
                    news.push((*id, Bits(value)));
                    false
                }
                Some(_) => true,
                None => false,
            }
        });
        if now || started >= self.poll_due {
            for id in self.ids.iter().filter(|id| !self.settling.iter().any(|s| s.0 == **id)) {
                if let Some(value) = handle.param_value(*id)
                    && told.insert(*id, value.to_bits()) != Some(value.to_bits())
                {
                    news.push((*id, Bits(value)));
                }
            }
            let cost = started.elapsed();
            self.poll_due = Instant::now() + POLL.max(cost * 20);
        }
        if !news.is_empty() {
            self.tell(&Tell::News(News::Values { after: self.obeyed, values: news }));
        }
    }
}

/// The helper's audio thread: sleeps until Moody asks for a block, plays it in place, says
/// it is done.
fn play(region: &Region, futex: Futex, fx: &Mutex<Option<PluginFx>>, period: &AtomicU64, wanted: &Wanted) {
    let mut spare = vec![0.0f32; MAX_FRAMES];
    let mut notes: Vec<MidiEvent> = Vec::with_capacity(MAX_NOTES);
    let mut policy = 0;
    let mut seen = region.req.load(SeqCst);
    // The workgroup this thread is in, and the number it came with.
    let mut member: (u32, Option<Membership>) = (0, None);
    loop {
        let req = loop {
            // Between blocks: a thread joins and leaves a workgroup itself, and must have
            // left the one it is in before it joins another, or ends.
            let want = wanted.serial.load(SeqCst);
            let quit = region.quit.load(SeqCst) != 0;
            let change = want != member.0 || (quit && member.1.is_some());
            // The main thread sets the group: it is never waited for, and tried again next turn.
            let group = match (change, quit) {
                (false, _) => None,
                (true, true) => Some(None),
                (true, false) => untaken(&wanted.group).map(|group| group.clone()),
            };
            if let Some(group) = group {
                if let Some(old) = member.1.take() {
                    old.leave();
                }
                member = (want, group.and_then(Membership::join));
                region.workgroup.store(if member.1.is_some() { want } else { 0 }, SeqCst);
            }
            let req = region.req.load(SeqCst);
            if req != seen {
                break req;
            }
            if quit {
                return;
            }
            // In slices, so that a quit is seen whatever becomes of its wake.
            futex.sleep(&region.req, seen, &region.helper_parked, 100_000_000);
        };
        let wanted = period.load(SeqCst);
        if wanted != policy {
            policy = wanted;
            match f64::from_bits(wanted) {
                secs if secs.is_finite() => _ = super::shm::realtime(secs),
                _ => super::shm::background(),
            }
        }
        let seen_at = now();
        // SAFETY: Moody leaves the body alone from asking until it is told it is done.
        let body = unsafe { region.body() };
        // Held by the main thread while it prepares, lays out or drops the audio half: the
        // block is then not played rather than waited for.
        {
            let mut fx = untaken(fx);
            let fx = fx.as_mut().and_then(|fx| fx.as_mut());
            body.played = fx.is_some() as u32;
            if let Some(fx) = fx {
                run(fx, body, &mut spare, &mut notes);
            }
        }
        (body.seen_at, body.done_at) = (seen_at, now());
        seen = req;
        futex.post(&region.done, req, &region.host_parked);
    }
}

/// The lock when it is free (whatever panicked while holding it), none while it is held.
fn untaken<T>(lock: &Mutex<T>) -> Option<MutexGuard<'_, T>> {
    match lock.try_lock() {
        Ok(guard) => Some(guard),
        Err(TryLockError::Poisoned(e)) => Some(e.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

/// One ask: the calls Moody's audio thread made of the audio half since the last, in their
/// order, then the block.
fn run(fx: &mut PluginFx, body: &mut Body, spare: &mut [f32], notes: &mut Vec<MidiEvent>) {
    for op in &body.op[..(body.ops as usize).min(MAX_OPS)] {
        match op.kind {
            OP_PARAM => fx.set_param(op.id, op.value),
            OP_RESET => fx.reset(),
            _ => {}
        }
    }
    if body.place_given != 0 {
        fx.transport(&Transport::from(&body.place));
    }
    let frames = (body.frames as usize).min(MAX_FRAMES);
    if body.kind == IDLE {
        fx.idle();
    } else {
        if body.notes_given != 0 {
            notes.clear();
            notes.extend(body.note[..(body.notes as usize).min(MAX_NOTES)].iter().map(Note::event));
            fx.notes(notes, 0);
        }
        match body.kind {
            STEREO => fx.process(&mut body.l[..frames], &mut body.r[..frames]),
            MONO => fx.process_mono(&mut body.l[..frames], &mut spare[..frames]),
            _ => {}
        }
    }
    body.tail = fx.tail().to_bits();
}
