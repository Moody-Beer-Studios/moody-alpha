//! Moody's side of a helper: the process and the talk with it (`Remote`), the load that
//! never waits for it (`RemoteLoad`), and the two halves of the plug-in it hosts
//! (`RemoteBackend` on the main thread, `RemoteFx` on the audio thread).
//!
//! The editor is the helper's window. Moody's side keeps what the window asks of it every
//! frame (whether there is one, whether it is open, where), is told what happens to it, and
//! asks for the rest; before it asks for an editor it yields being the active app to the
//! helper, which a background app needs to bring its window up with the keyboard.
//!
//! Three threads serve each helper: one reads what it tells, one writes what Moody asks,
//! one waits for its process to end. The main thread takes in what was told whenever it looks (`Remote::pump`), which
//! `tick` does every frame; what the window reads is answered from what was taken in.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed, Ordering::SeqCst};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use moody_dsp::fx::Fx;
use moody_dsp::midi::{MidiEvent, Transport};
use moody_model::base64;

use super::shm::{
    Block, Futex, IDLE, MAX_FRAMES, MAX_NOTES, MAX_OPS, MONO, Note, OP_PARAM, OP_RESET, Op, PARAM_ROOM, Place, Region, STEREO,
    now,
};
use super::wire::{Ask, Bits, Loaded, News, PROTOCOL, Reply, Request, Tell};
use super::{BlockCosts, EditorLook, EditorTry, HelperConfig, Patience, ports};
use crate::editor;
use crate::handle::{AudioHalf, Backend, PluginFx};
use crate::host::Waker;
use crate::plugin::{ParamChange, Tick};
use crate::{ParamInfo, PluginError, PluginInfo};
use moody_engine::Workgroup;
use moody_engine::render::Watch;

/// How long a call that must have its answer waits for it (setting the plug-in up, its
/// state): as long as a plug-in may honestly take, and no longer, so that a helper that
/// hangs does not hold the window for good.
const CALL: Duration = Duration::from_secs(30);
/// How long the window waits for a value's text it has not asked for before. A helper
/// answers in well under a millisecond; one that does not is no longer waited for at all
/// until it answers again.
const TEXT: Duration = Duration::from_millis(100);
const FROM_TEXT: Duration = Duration::from_secs(1);
/// How long closing an editor waits for the helper to have done it.
const CLOSE: Duration = Duration::from_secs(5);
/// The texts kept at most.
const TEXTS: usize = 4096;
/// How long a helper told to quit has before it is killed.
const REAP: Duration = Duration::from_secs(5);
/// How long a helper that is gone has to be heard out.
const LAST_WORDS: Duration = Duration::from_millis(200);
/// How long the audio thread looks for the helper's answer without sleeping, at most, and
/// never for more than a quarter of its patience: a helper that is quick has answered by
/// then, and waking up from a sleep costs more than the look.
const SPIN_NS: u64 = 200_000;
/// How much of that look keeps the core: after it, the thread gives way between looks. Mixing
/// on several threads, every core can be one of ours looking for an answer, and the helper
/// that is to give it then waits for a core until a look ends (a steady 200 µs a hop on an
/// M1 with three workers, 6 µs with none).
const HOLD_NS: u64 = 20_000;
/// The longest the audio thread sleeps before it looks whether the helper is gone: with a
/// long patience a dead helper is still found at once.
const SLICE_NS: u64 = 2_000_000;
/// How often an idle audio thread calls on the helper when it has nothing to hand on: often
/// enough for what the plug-in asks for itself (a flush after a change in its editor) and
/// for its tail, and not on every buffer of a stopped transport, which woke every helper a
/// few hundred times a second for nothing.
const IDLE_EVERY_NS: u64 = 50_000_000;

/// What the halves and the threads share without a lock.
struct Shared {
    /// The helper is gone: its process ended, or it was given up on.
    gone: AtomicBool,
    /// Its process has ended and been waited for, or never started.
    reaped: AtomicBool,
    pid: AtomicU32,
    /// How its process ended.
    ended: Mutex<Option<String>>,
    waker: Mutex<Option<Waker>>,
    latency: AtomicUsize,
    /// Seconds as bits.
    tail: AtomicU64,
    patience: Patience,
    /// It plays, and is lent to a render: the audio thread waits `HelperConfig::RENDER` for
    /// a block, as a render's own instance's does, not `patience`.
    rendering: AtomicBool,
    /// When the audio thread last asked the helper for a block, on the block's clock.
    asked_at: AtomicU64,
    /// How long a helper that lives may give nothing before it counts as not responding.
    stall: Duration,
    /// When the write to its stdin that is under way began (`shm::now`); 0 while none is.
    writing_since: AtomicU64,
    /// What the blocks cost since they were last read (`BlockCosts`): how many, and the sum
    /// and the most of the plug-in's work and of the hop, in nanoseconds. Stored by the
    /// audio thread after every block.
    blocks: AtomicU64,
    idles: AtomicU64,
    work: AtomicU64,
    work_most: AtomicU64,
    hop: AtomicU64,
    hop_most: AtomicU64,
    /// Blocks with audio that the helper did not give back, since it started: it was late,
    /// or gone. A render with one has a gap (`Backend::watch`).
    missed: AtomicU64,
}

impl Shared {
    fn gone(&self) -> bool {
        self.gone.load(SeqCst)
    }

    /// The helper's process is over, and `why`.
    fn end(&self, why: String) {
        self.ended.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(why);
        self.gone.store(true, SeqCst);
        self.wake();
    }

    fn wake(&self) {
        let waker = self.waker.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(wake) = waker {
            wake();
        }
    }

    fn kill(&self) {
        let pid = self.pid.load(SeqCst);
        if pid != 0 && !self.reaped.load(SeqCst) {
            // SAFETY: a process this one started and has not waited for yet.
            unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
        }
    }
}

/// Helpers that ended by a signal other than a kill, since this process started.
static CRASHED: AtomicU64 = AtomicU64::new(0);

/// How many helpers of this process ended by a signal other than a kill (which is what Moody
/// does to one that does not quit, and tests to try one's death): a helper that crashed by
/// itself, in its plug-in or in its own leaving. For tests of how a helper ends.
pub fn crashed() -> u64 {
    CRASHED.load(SeqCst)
}

/// What the listening thread hands the main thread.
enum Up {
    /// Where asks go to the helper's stdin, once the process runs and has been asked to load.
    Started(Sender<Vec<u8>>),
    Told(Tell),
}

/// Starts the helper and reads what it tells, on a thread of its own: starting a process
/// takes milliseconds, and its first ask may carry a state too big for the pipe to take
/// before the helper reads.
fn listen(program: PathBuf, args: Vec<OsString>, load: String, name: String, tx: Sender<Up>, shared: Arc<Shared>) {
    let child = Command::new(&program).args(&args).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(e) => {
            shared.reaped.store(true, SeqCst);
            return shared.end(format!("its helper {} could not start: {e}", program.display()));
        }
    };
    shared.pid.store(child.id(), SeqCst);
    let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
    let waiting = {
        let shared = shared.clone();
        std::thread::Builder::new().name("moody-host-wait".into()).spawn(move || {
            let status = child.wait();
            // Killed is what Moody and the tests do to a helper; anything else that ends one
            // by a signal is a crash of its own.
            use std::os::unix::process::ExitStatusExt;
            if status.as_ref().is_ok_and(|s| s.signal().is_some_and(|signal| signal != libc::SIGKILL)) {
                CRASHED.fetch_add(1, SeqCst);
                log::warn!(
                    "the helper of “{name}” crashed: {}",
                    status.as_ref().map_or_else(|e| e.to_string(), |s| s.to_string())
                );
            }
            shared.reaped.store(true, SeqCst);
            shared.end(status.map_or("its helper could not be waited for".into(), describe_exit));
        })
    };
    if waiting.is_err() {
        shared.kill();
        return shared.end("no thread to wait for its helper on".into());
    }
    let (Some(stdin), Some(stdout)) = (stdin, stdout) else { return };
    let (asks, queue) = mpsc::channel();
    let _ = asks.send(load.into_bytes());
    let writing = std::thread::Builder::new().name("moody-host-write".into()).spawn({
        let shared = shared.clone();
        move || write(stdin, queue, shared)
    });
    if writing.is_err() {
        shared.kill();
        return shared.end("no thread to write to its helper on".into());
    }
    if tx.send(Up::Started(asks)).is_err() {
        // The load was given up: once it is written the stdin closes, and the helper ends.
        return;
    }
    for line in BufReader::new(stdout).lines() {
        let Ok(line) = line else { break };
        match serde_json::from_str::<Tell>(&line) {
            Ok(tell) => {
                // Values that moved are read when the window next draws, as in process: a
                // meter in a plug-in must not keep the window from sleeping.
                let quiet = matches!(tell, Tell::News(News::Values { .. }));
                if tx.send(Up::Told(tell)).is_err() {
                    break;
                }
                if !quiet {
                    shared.wake();
                }
            }
            Err(e) => log::warn!("a plug-in's helper said what cannot be read: {e}"),
        }
    }
}

/// Writes what Moody asks down the helper's stdin, in order, on a thread of its own: a
/// helper that stops reading must not hold the window, and a state may be megabytes.
fn write(mut stdin: ChildStdin, queue: Receiver<Vec<u8>>, shared: Arc<Shared>) {
    for bytes in queue {
        shared.writing_since.store(now().max(1), SeqCst);
        let written = stdin.write_all(&bytes);
        shared.writing_since.store(0, SeqCst);
        if let Err(e) = written {
            // A helper that ended closed its end: how it ended says more than the pipe does.
            let until = Instant::now() + LAST_WORDS;
            while !shared.reaped.load(SeqCst) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
            shared.end(format!("Moody could not write to its helper: {e}"));
            shared.kill();
            return;
        }
    }
    // Every sender has let go: the stdin closes here, and a helper that is still there ends.
}

fn describe_exit(status: ExitStatus) -> String {
    use std::os::unix::process::ExitStatusExt;
    if let Some(signal) = status.signal() {
        let name = match signal {
            4 => " (SIGILL)",
            6 => " (SIGABRT)",
            9 => " (SIGKILL)",
            10 => " (SIGBUS)",
            11 => " (SIGSEGV)",
            _ => "",
        };
        return format!("its helper process crashed: signal {signal}{name}");
    }
    match status.code() {
        Some(code) => format!("its helper process ended with code {code}"),
        None => "its helper process ended".into(),
    }
}

/// Why a call has no answer.
enum Fault {
    /// The helper said why not.
    Said(String),
    /// It did not answer in time.
    Silent,
    Gone(String),
}

impl Fault {
    fn text(self) -> String {
        match self {
            Fault::Said(why) | Fault::Gone(why) => why,
            Fault::Silent => "its helper did not answer".into(),
        }
    }
}

/// The talk with a helper and what Moody knows of its plug-in, on the main thread. Both
/// halves hold it; the audio half only off the audio thread (to be prepared, laid out and
/// dropped). When the last half lets go the helper is told to quit.
struct Remote {
    rx: Receiver<Up>,
    /// To the writing thread; none until the helper runs.
    stdin: Option<Sender<Vec<u8>>>,
    shared: Arc<Shared>,
    /// The last ask's number.
    next: u64,
    answers: Vec<(u64, Result<Reply, String>)>,
    /// Asks whose answer nobody waits for (any more).
    dropped: HashSet<u64>,
    params: Vec<ParamInfo>,
    values: HashMap<u32, f64>,
    /// The ask that last set each value from here, until the helper has told what came of
    /// it: what it read before that ask is older than what is held here.
    set_at: HashMap<u32, u64>,
    /// The plug-in's text for a value (as bits) of a parameter.
    texts: HashMap<(u32, u64), Option<String>>,
    texts_asked: HashSet<(u32, u64)>,
    /// A text was not answered in time: none is waited for until one is.
    slow: bool,
    channels: Option<u32>,
    misbehaviour: u32,
    /// What the helper told since the last `tick`.
    tick: Tick,
    /// The plug-in asked for a restart and has not been prepared since.
    restart: bool,
    /// Why Moody gave up on the helper, when it did.
    given_up: Option<String>,
    /// Whether the plug-in has an editor as far as is known, whether it is open and shown,
    /// and where its window is.
    has_editor: bool,
    editor_open: bool,
    editor_place: Option<editor::Place>,
    /// The helper is the active app: the user is in its editor.
    active: bool,
    /// The ping that has no answer yet, and when it went; when the last one went.
    ping: Option<(u64, Instant)>,
    pinged: Instant,
    /// The ask for a copy of the state that has no answer yet, and the copy once it came.
    state_ask: Option<u64>,
    state_got: Option<Vec<u8>>,
}

impl Remote {
    /// Takes in what the helper told since.
    fn pump(&mut self) {
        while let Ok(up) = self.rx.try_recv() {
            self.take(up);
        }
    }

    fn take(&mut self, up: Up) {
        match up {
            Up::Started(stdin) => self.stdin = Some(stdin),
            Up::Told(Tell::Answer { re, reply }) => {
                if self.ping.is_some_and(|(ping, _)| ping == re) {
                    self.ping = None;
                    return;
                }
                if self.state_ask == Some(re) {
                    self.state_ask = None;
                    if let Ok(Reply::State(state)) = reply {
                        self.state_got = base64::decode(&state).ok();
                    }
                    return;
                }
                if let Ok(Reply::Text { id, value, text }) = &reply {
                    let key = (*id, value.0.to_bits());
                    if self.texts.len() >= TEXTS {
                        self.texts.clear();
                    }
                    self.texts.insert(key, text.clone());
                    self.texts_asked.remove(&key);
                    self.slow = false;
                }
                if !self.dropped.remove(&re) {
                    self.answers.push((re, reply));
                }
            }
            Up::Told(Tell::News(news)) => self.absorb(news),
        }
    }

    fn absorb(&mut self, news: News) {
        match news {
            News::Params { after, params, values } => {
                self.params = params;
                let held = std::mem::take(&mut self.values);
                for (id, value) in values {
                    let newer = self.set_at.get(&id).is_some_and(|at| *at > after);
                    self.values.insert(id, held.get(&id).copied().filter(|_| newer).unwrap_or(value.0));
                }
                self.set_at.retain(|_, at| *at > after);
                // What a value reads as may have changed with them.
                self.texts.clear();
            }
            News::Values { after, values } => {
                for (id, value) in values {
                    if self.set_at.get(&id).is_some_and(|at| *at > after) {
                        continue;
                    }
                    self.set_at.remove(&id);
                    self.values.insert(id, value.0);
                }
            }
            News::Editor { open, place } => (self.editor_open, self.editor_place) = (open, place),
            News::Active(active) => self.active = active,
            News::Tick {
                restart,
                latency_changed,
                params_changed,
                state_dirty,
                changes,
                misbehaviour,
                editor_closed,
                space,
                bypass,
                keys,
                replace,
            } => {
                if editor_closed {
                    (self.editor_open, self.editor_place) = (false, None);
                }
                self.tick.editor_closed |= editor_closed;
                self.tick.space += space;
                self.tick.bypass += bypass;
                if replace.is_some() {
                    self.tick.replace = replace;
                }
                self.tick.keys.extend(keys);
                self.restart |= restart;
                self.tick.latency_changed |= latency_changed;
                self.tick.params_changed |= params_changed;
                self.tick.state_dirty |= state_dirty;
                self.misbehaviour = misbehaviour;
                for change in changes {
                    let change = ParamChange::from(change);
                    if let ParamChange::Value { id, value } = change {
                        self.values.insert(id, value);
                    }
                    self.tick.param_changes.push(change);
                }
            }
        }
    }

    /// Asks without waiting. None when the helper cannot be told any more.
    fn send(&mut self, ask: Ask) -> Option<u64> {
        if self.stdin.is_none() {
            self.pump();
        }
        let stdin = self.stdin.as_ref()?;
        let mut line = serde_json::to_string(&Request { id: self.next + 1, ask }).ok()?;
        line.push('\n');
        stdin.send(line.into_bytes()).ok()?;
        self.next += 1;
        Some(self.next)
    }

    /// Asks and waits for the answer, `patience` at most.
    fn call(&mut self, ask: Ask, patience: Duration) -> Result<Reply, Fault> {
        match self.send(ask) {
            Some(id) => self.wait(id, patience),
            None => Err(Fault::Gone(self.why_gone())),
        }
    }

    fn answer(&mut self, id: u64) -> Option<Result<Reply, Fault>> {
        let at = self.answers.iter().position(|a| a.0 == id)?;
        Some(self.answers.swap_remove(at).1.map_err(Fault::Said))
    }

    fn wait(&mut self, id: u64, patience: Duration) -> Result<Reply, Fault> {
        let until = Instant::now() + patience;
        loop {
            if let Some(answer) = self.answer(id) {
                return answer;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                self.dropped.insert(id);
                return Err(Fault::Silent);
            }
            match self.rx.recv_timeout(left.min(Duration::from_millis(10))) {
                Ok(up) => self.take(up),
                Err(RecvTimeoutError::Timeout) if !self.shared.gone() => {}
                Err(_) => {
                    // What it said before it went is all there by now.
                    self.pump();
                    return self.answer(id).unwrap_or_else(|| Err(Fault::Gone(self.why_gone())));
                }
            }
        }
    }

    fn why_gone(&self) -> String {
        let ended = self.shared.ended.lock().unwrap_or_else(|e| e.into_inner()).clone();
        self.given_up.clone().or(ended).unwrap_or_else(|| "its helper process is gone".into())
    }

    /// Whether a ping has gone without an answer for as long as counts as not responding.
    fn unanswered(&self) -> bool {
        self.ping.is_some_and(|(_, since)| since.elapsed() >= self.shared.stall)
    }

    /// Gives up on a helper that no longer does what it must: it is killed, and its plug-in
    /// is silent from here on.
    fn give_up(&mut self, why: String) {
        if !self.shared.gone() {
            self.given_up = Some(why);
            self.shared.gone.store(true, SeqCst);
        }
        self.shared.kill();
    }
}

impl Drop for Remote {
    /// The helper is told to quit, and killed if it has not by a while later. A helper
    /// that was never told (its process is still starting) ends when its stdin closes,
    /// which the writing thread does once it has written what was asked before.
    fn drop(&mut self) {
        let _ = self.send(Ask::Quit);
        self.stdin = None;
        let shared = self.shared.clone();
        if shared.reaped.load(SeqCst) {
            return;
        }
        let reaper = std::thread::Builder::new().name("moody-host-reap".into()).spawn({
            let shared = shared.clone();
            move || {
                let until = Instant::now() + REAP;
                while !shared.reaped.load(SeqCst) && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(20));
                }
                shared.kill();
            }
        });
        if reaper.is_err() {
            shared.kill();
        }
    }
}

/// A plug-in being loaded in a helper. Nothing here waits: the helper is started and asked
/// from a thread of its own, and `due` says when it has answered.
pub(crate) struct RemoteLoad {
    remote: Option<Remote>,
    region: Option<Region>,
    futex: Futex,
    name: String,
    /// Why it could not even be started.
    failed: Option<String>,
    started: Instant,
}

impl RemoteLoad {
    /// Starts a helper for the plug-in, which it loads and gives `state`. None on a system
    /// where plug-ins cannot be hosted in helpers.
    pub fn start(info: &PluginInfo, waker: Option<Waker>, helper: &HelperConfig, state: Option<&[u8]>) -> Option<RemoteLoad> {
        let futex = Futex::find()?;
        let failed = |why: String| RemoteLoad {
            remote: None,
            region: None,
            futex,
            name: info.name.clone(),
            failed: Some(why),
            started: Instant::now(),
        };
        let region = match Region::create() {
            Ok(region) => region,
            Err(e) => return Some(failed(format!("no shared memory for its helper: {e}"))),
        };
        let load = Ask::Load {
            protocol: PROTOCOL,
            format: info.format,
            bundle: info.bundle.clone(),
            id: info.id.clone(),
            state: state.map(base64::encode),
            shm: region.name().to_owned(),
            block: size_of::<Block>(),
        };
        let Ok(mut load) = serde_json::to_string(&Request { id: 1, ask: load }) else {
            return Some(failed("its bundle's path cannot be told to a helper".into()));
        };
        load.push('\n');
        let shared = Arc::new(Shared {
            gone: AtomicBool::new(false),
            reaped: AtomicBool::new(false),
            pid: AtomicU32::new(0),
            ended: Mutex::new(None),
            waker: Mutex::new(waker),
            latency: AtomicUsize::new(0),
            tail: AtomicU64::new(0f64.to_bits()),
            patience: helper.patience.clone(),
            rendering: AtomicBool::new(false),
            asked_at: AtomicU64::new(0),
            stall: helper.stall,
            writing_since: AtomicU64::new(0),
            blocks: AtomicU64::new(0),
            idles: AtomicU64::new(0),
            work: AtomicU64::new(0),
            work_most: AtomicU64::new(0),
            hop: AtomicU64::new(0),
            hop_most: AtomicU64::new(0),
            missed: AtomicU64::new(0),
        });
        let (tx, rx) = mpsc::channel();
        let (program, args, name) = (helper.program.clone(), helper.args.clone(), info.name.clone());
        let listening = std::thread::Builder::new().name("moody-host-told".into()).spawn({
            let shared = shared.clone();
            move || listen(program, args, load, name, tx, shared)
        });
        if let Err(e) = listening {
            return Some(failed(format!("no thread to hear its helper on: {e}")));
        }
        let remote = Remote {
            rx,
            stdin: None,
            shared,
            next: 1,
            answers: Vec::new(),
            dropped: HashSet::new(),
            params: Vec::new(),
            values: HashMap::new(),
            set_at: HashMap::new(),
            texts: HashMap::new(),
            texts_asked: HashSet::new(),
            slow: false,
            channels: None,
            misbehaviour: 0,
            tick: Tick::default(),
            restart: false,
            given_up: None,
            has_editor: false,
            editor_open: false,
            editor_place: None,
            active: false,
            ping: None,
            pinged: Instant::now(),
            state_ask: None,
            state_got: None,
        };
        let (name, started) = (info.name.clone(), Instant::now());
        Some(RemoteLoad { remote: Some(remote), region: Some(region), futex, name, failed: None, started })
    }

    /// How long the helper has been at it.
    pub fn waited(&self) -> Duration {
        self.started.elapsed()
    }

    /// Whether the helper has answered, or will not.
    pub fn due(&mut self) -> bool {
        let Some(remote) = &mut self.remote else { return true };
        remote.pump();
        !remote.answers.is_empty() || remote.shared.gone()
    }

    /// The plug-in, once `due`.
    pub fn finish(&mut self) -> Result<Box<dyn Backend>, PluginError> {
        if let Some(why) = self.failed.take() {
            return Err(PluginError(why));
        }
        let (Some(mut remote), Some(mut region)) = (self.remote.take(), self.region.take()) else {
            return Err(PluginError("its load is over".into()));
        };
        // The answer is there, or the helper is gone, and what it said before it went is
        // there as soon as its pipe is read out.
        let loaded = match remote.wait(1, LAST_WORDS) {
            Ok(Reply::Loaded(loaded)) => *loaded,
            Ok(_) => return Err(PluginError("its helper answered something else".into())),
            Err(fault) => return Err(PluginError(fault.text())),
        };
        // Both sides have the block now.
        region.unlink();
        let Loaded { info, params, values, channels, latency, state_error, misbehaviour, has_editor } = loaded;
        if let Some(e) = state_error {
            log::warn!("“{}” starts with its own settings: {e}", self.name);
        }
        remote.params = params;
        remote.values = values.into_iter().map(|(id, v)| (id, v.0)).collect();
        remote.channels = channels;
        remote.misbehaviour = misbehaviour;
        remote.has_editor = has_editor;
        let shared = remote.shared.clone();
        shared.latency.store(latency, Relaxed);
        let (remote, region, alive) = (Arc::new(Mutex::new(remote)), Arc::new(region), Arc::new(()));
        let fx = RemoteFx {
            remote: remote.clone(),
            shared: shared.clone(),
            region: region.clone(),
            futex: self.futex,
            _alive: alive.clone(),
            seq: 0,
            active: false,
            takes_notes: false,
            max_block: 1,
            ops: Vec::with_capacity(MAX_OPS),
            pending: Vec::with_capacity(MAX_NOTES),
            from: 0,
            notes_given: false,
            late: Vec::with_capacity(MAX_NOTES),
            place: None,
            idled: 0,
        };
        let group = 0;
        Ok(Box::new(RemoteBackend { info, remote, shared, region, fx: Some(fx), alive, title: None, away: false, group }))
    }
}

/// The main-thread half of a plug-in in a helper.
pub(crate) struct RemoteBackend {
    info: PluginInfo,
    remote: Arc<Mutex<Remote>>,
    shared: Arc<Shared>,
    /// Only its two words are read here: whether the helper has done what it was asked.
    region: Arc<Region>,
    /// The audio half until it is taken.
    fx: Option<RemoteFx>,
    /// The audio half holds the other one.
    alive: Arc<()>,
    /// The title its editor was last opened with, while it is open.
    title: Option<String>,
    /// Whether the helper was last told to keep its editor off the screen.
    away: bool,
    /// The number of the workgroup its helper's audio thread was last told to join; 0 for
    /// none.
    group: u32,
}

/// Lets the helper's app become the active one when it next asks to: a background app may
/// not take that by itself. Only on the thread AppKit runs on, with Moody's window there;
/// elsewhere (tests, tools) there is nothing to yield.
fn yield_activation(pid: u32) {
    let Some(mtm) = objc2::MainThreadMarker::new() else { return };
    // SAFETY: a class method that takes a process id and gives the app of it, or nil.
    let helper: Option<objc2::rc::Retained<objc2_app_kit::NSRunningApplication>> = unsafe {
        objc2::msg_send![objc2::class!(NSRunningApplication), runningApplicationWithProcessIdentifier: pid as libc::pid_t]
    };
    if let Some(helper) = helper {
        objc2_app_kit::NSApplication::sharedApplication(mtm).yieldActivationToApplication(&helper);
    }
}

impl RemoteBackend {
    /// The talk with the helper, with what it told since taken in.
    fn remote(&self) -> MutexGuard<'_, Remote> {
        let mut remote = self.remote.lock().unwrap_or_else(|e| e.into_inner());
        remote.pump();
        remote
    }

    /// How long the write to its stdin under way has taken, while one is.
    fn writing_for(&self) -> Option<Duration> {
        let since = self.shared.writing_since.load(SeqCst);
        (since != 0).then(|| Duration::from_nanos(now().saturating_sub(since)))
    }
}

impl Backend for RemoteBackend {
    fn info(&self) -> &PluginInfo {
        &self.info
    }

    fn take_fx(&mut self) -> Option<PluginFx> {
        self.fx.take().map(PluginFx::new)
    }

    fn params(&self) -> Vec<ParamInfo> {
        self.remote().params.clone()
    }

    fn param_value(&self, id: u32) -> Option<f64> {
        self.remote().values.get(&id).copied()
    }

    /// From what was asked before; a value not asked for yet waits for the helper, briefly.
    fn param_text(&self, id: u32, value: f64) -> Option<String> {
        let mut remote = self.remote();
        let key = (id, value.to_bits());
        if let Some(text) = remote.texts.get(&key) {
            return text.clone();
        }
        if remote.texts_asked.contains(&key) {
            return None;
        }
        let ask = remote.send(Ask::ParamText { id, value: Bits(value) })?;
        remote.texts_asked.insert(key);
        if remote.slow {
            remote.dropped.insert(ask);
            return None;
        }
        match remote.wait(ask, TEXT) {
            Ok(Reply::Text { text, .. }) => text,
            Ok(_) | Err(Fault::Said(_) | Fault::Gone(_)) => None,
            Err(Fault::Silent) => {
                remote.slow = true;
                None
            }
        }
    }

    fn param_from_text(&self, id: u32, text: &str) -> Option<f64> {
        match self.remote().call(Ask::ParamFromText { id, text: text.to_owned() }, FROM_TEXT) {
            Ok(Reply::Value(value)) => value.map(|v| v.0),
            _ => None,
        }
    }

    /// Told to the helper, which tells what came of it; held here as set meanwhile, so
    /// that a control does not jump back to where it was.
    fn set_param(&mut self, id: u32, value: f64) {
        let mut remote = self.remote();
        if let Some(ask) = remote.send(Ask::SetParam { id, value: Bits(value) }) {
            remote.values.insert(id, value);
            remote.set_at.insert(id, ask);
        }
    }

    /// Waited for, but not of a helper that is known not to respond, and of none for longer
    /// than it takes to count as that: what waits for a state (a save, an action) has the
    /// copy Moody keeps to fall back on, and is not to stand still for one that may never
    /// come.
    fn save_state(&self) -> Result<Vec<u8>, PluginError> {
        if let Some(why) = self.stalled() {
            return Err(PluginError(why));
        }
        let mut remote = self.remote();
        let patience = remote.shared.stall.clamp(Duration::from_secs(1), CALL);
        match remote.call(Ask::SaveState, patience) {
            Ok(Reply::State(state)) => {
                let state = base64::decode(&state).map_err(|e| PluginError(e.to_string()))?;
                // A copy asked for before this one is older: its answer is not taken, and
                // this one is its answer instead, so that whoever asked is not left waiting.
                let asked = remote.state_ask.take();
                if let Some(ask) = asked {
                    remote.dropped.insert(ask);
                }
                remote.state_got = (asked.is_some() || remote.state_got.is_some()).then(|| state.clone());
                Ok(state)
            }
            Ok(_) => Err(PluginError("its helper answered something else".into())),
            Err(fault) => Err(PluginError(fault.text())),
        }
    }

    fn load_state(&mut self, bytes: &[u8]) -> Result<(), PluginError> {
        match self.remote().call(Ask::LoadState { state: base64::encode(bytes) }, CALL) {
            Ok(_) => Ok(()),
            Err(fault) => Err(PluginError(fault.text())),
        }
    }

    fn latency(&self) -> usize {
        self.shared.latency.load(Relaxed)
    }

    fn channels(&self) -> Option<u32> {
        self.remote().channels
    }

    fn set_offline(&mut self) -> bool {
        matches!(self.remote().call(Ask::SetOffline, CALL), Ok(Reply::Flag(true)))
    }

    fn set_rendering(&self, rendering: bool) {
        self.shared.rendering.store(rendering, SeqCst);
    }

    fn tick(&mut self) -> Tick {
        let mut remote = self.remote();
        let mut tick = std::mem::take(&mut remote.tick);
        // As in process: it stays asked for until the audio half is prepared again.
        tick.restart = remote.restart;
        // Whether the helper's main run loop still turns is asked now and then, while the
        // window comes round anyway: a helper that hangs says nothing by itself.
        let every = (remote.shared.stall / 2).min(Duration::from_secs(1));
        if remote.ping.is_none() && remote.pinged.elapsed() >= every && !remote.shared.gone() {
            remote.pinged = Instant::now();
            remote.ping = remote.send(Ask::Ping).map(|ask| (ask, remote.pinged));
        }
        // An editor whose helper died went with it.
        if remote.shared.gone() && (remote.editor_open || self.title.is_some()) {
            (remote.editor_open, remote.editor_place, remote.active) = (false, None, false);
            tick.editor_closed = true;
        }
        drop(remote);
        if tick.editor_closed {
            self.title = None;
        }
        tick
    }

    /// The helper fires its plug-in's timers itself.
    fn next_timer(&self) -> Option<Instant> {
        None
    }

    fn set_waker(&self, waker: Option<Waker>) {
        *self.shared.waker.lock().unwrap_or_else(|e| e.into_inner()) = waker;
    }

    fn audio_alive(&self) -> bool {
        self.fx.is_none() && Arc::strong_count(&self.alive) > 1
    }

    fn host_misbehaviour(&self) -> u32 {
        self.remote().misbehaviour
    }

    /// As the helper last said: when it loaded, and when an editor would not open.
    fn has_editor(&self) -> bool {
        let remote = self.remote();
        remote.has_editor && !remote.shared.gone()
    }

    fn editor_is_open(&self) -> bool {
        let remote = self.remote();
        remote.editor_open && !remote.shared.gone()
    }

    /// In a window of the helper's, which the helper brings to the front; waited for, as
    /// in process, and for as long. Moody yields being the active app to the helper first,
    /// so that the editor takes the keyboard where the system lets it.
    fn open_editor(&mut self, title: &str, place: Option<editor::Place>, bar: &editor::EditorBar) -> Result<(), PluginError> {
        if let Some(why) = self.stalled() {
            return Err(PluginError(format!("“{}” is not responding: {why}", self.info.name)));
        }
        let off_screen = crate::window::off_screen();
        if !off_screen {
            yield_activation(self.shared.pid.load(SeqCst));
        }
        let mut remote = self.remote();
        match remote.call(Ask::OpenEditor { title: title.to_owned(), place, bar: bar.clone(), off_screen }, CALL) {
            Ok(Reply::Editor { has, open, place, error }) => {
                (remote.has_editor, remote.editor_open, remote.editor_place) = (has, open, place);
                drop(remote);
                match error {
                    Some(e) => Err(PluginError(e)),
                    None => {
                        self.title = Some(title.to_owned());
                        Ok(())
                    }
                }
            }
            Ok(_) => Err(PluginError("its helper answered something else".into())),
            Err(fault) => Err(PluginError(fault.text())),
        }
    }

    /// Told only while its editor is open: the next to open is told with `OpenEditor`.
    fn set_editor_bar(&mut self, bar: &editor::EditorBar) {
        let mut remote = self.remote();
        if remote.editor_open && !remote.shared.gone() {
            let _ = remote.send(Ask::EditorBar(bar.clone()));
        }
    }

    /// Waited for, so that the editor is gone when this returns, as in process: its window
    /// must never outlive the plug-in. Nothing is asked of a helper whose editor never opened.
    fn close_editor(&mut self) {
        let titled = self.title.take().is_some();
        let mut remote = self.remote();
        if !titled && !remote.editor_open {
            return;
        }
        let _ = remote.call(Ask::CloseEditor, CLOSE);
        (remote.editor_open, remote.editor_place) = (false, None);
    }

    fn editor_place(&self) -> Option<editor::Place> {
        let remote = self.remote();
        remote.editor_place.filter(|_| !remote.shared.gone())
    }

    fn editor_title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// The window is the helper's: see `editor_look`.
    fn editor_window(&self) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
        None
    }

    /// Alive, and for `stall` it has not read what was written to it, its main run loop has
    /// not turned, or its audio thread has not done the block it was asked for.
    fn stalled(&self) -> Option<String> {
        let remote = self.remote();
        if remote.shared.gone() {
            return None;
        }
        if self.writing_for().is_some_and(|writing| writing >= self.shared.stall) {
            return Some("its helper stopped reading what Moody asks".into());
        }
        if remote.unanswered() {
            return Some("its helper does not answer".into());
        }
        let behind = self.region.req.load(SeqCst) != self.region.done.load(SeqCst);
        let since = now().saturating_sub(self.shared.asked_at.load(Relaxed));
        (behind && since >= self.shared.stall.as_nanos() as u64).then(|| "its helper plays nothing".into())
    }

    fn stall_due(&self) -> Option<Duration> {
        let remote = self.remote();
        if remote.shared.gone() {
            return None;
        }
        let stall = remote.shared.stall;
        let ping = remote.ping.map(|(_, since)| (since + stall).saturating_duration_since(Instant::now()));
        let write = self.writing_for().map(|writing| stall.saturating_sub(writing));
        [ping, write].into_iter().flatten().filter(|left| !left.is_zero()).min()
    }

    /// Asked for and not waited for: `fetched_state` has it once the helper answered.
    fn fetch_state(&mut self) -> bool {
        let mut remote = self.remote();
        if remote.state_ask.is_some() || remote.shared.gone() {
            return false;
        }
        remote.state_ask = remote.send(Ask::SaveState);
        remote.state_ask.is_some()
    }

    fn fetched_state(&mut self) -> Option<Vec<u8>> {
        self.remote().state_got.take()
    }

    /// Sends the workgroup to the helper, whose audio thread joins it between blocks, or
    /// has it leave the one it is in.
    fn join_workgroup(&mut self, group: Option<&Workgroup>, serial: u32) {
        let pid = self.shared.pid.load(SeqCst);
        let sent = group.is_some_and(|group| ports::give(pid, group));
        self.group = if sent { serial } else { 0 };
        let ask = if sent { Ask::JoinWorkgroup { serial } } else { Ask::LeaveWorkgroup };
        let _ = self.remote().send(ask);
    }

    fn in_workgroup(&self) -> bool {
        self.group != 0 && self.workgroup_joined() == self.group
    }

    fn workgroup_joined(&self) -> u32 {
        if self.shared.gone() { 0 } else { self.region.workgroup.load(SeqCst) }
    }

    fn block_costs(&self) -> Option<BlockCosts> {
        let shared = &self.shared;
        let (blocks, idles) = (shared.blocks.swap(0, Relaxed), shared.idles.swap(0, Relaxed));
        let ns = |sum: &AtomicU64| Duration::from_nanos(sum.swap(0, Relaxed));
        let (work, work_worst, hop, hop_worst) = (ns(&shared.work), ns(&shared.work_most), ns(&shared.hop), ns(&shared.hop_most));
        let mean = |sum: Duration| sum.checked_div(blocks as u32).unwrap_or_default();
        Some(BlockCosts { blocks, idles, work: mean(work), work_worst, hop: mean(hop), hop_worst })
    }

    fn helper_active(&self) -> bool {
        let remote = self.remote();
        remote.active && !remote.shared.gone()
    }

    fn editors_away(&mut self, away: bool) {
        if std::mem::replace(&mut self.away, away) != away {
            let _ = self.remote().send(Ask::EditorsAway(away));
        }
    }

    fn editor_look(&self, picture: bool, colour: Option<(f64, f64, f64)>) -> Option<EditorLook> {
        match self.remote().call(Ask::LookAtEditor { picture, colour }, CALL) {
            Ok(Reply::Looked(look)) => look.map(|look| *look),
            _ => None,
        }
    }

    fn editor_try(&self, what: EditorTry) -> Option<(f64, f64)> {
        match self.remote().call(Ask::TryEditor(what), CALL) {
            Ok(Reply::Tried(answer)) => answer,
            _ => None,
        }
    }

    fn failure(&self) -> Option<String> {
        self.shared.gone().then(|| self.remote().why_gone())
    }

    fn helper_pid(&self) -> Option<u32> {
        Some(self.shared.pid.load(SeqCst)).filter(|pid| *pid != 0)
    }

    fn watch(&self) -> Option<Watch> {
        let (shared, name) = (self.shared.clone(), self.info.name.clone());
        // An instance that played before it was lent may have missed blocks then.
        let before = shared.missed.load(Relaxed);
        Some(Arc::new(move || {
            if shared.missed.load(Relaxed) == before {
                return None;
            }
            let ended = shared.ended.lock().unwrap_or_else(|e| e.into_inner()).clone();
            Some(match ended {
                Some(why) => format!("“{name}” stopped while it rendered: {why}"),
                None if shared.gone() => format!("“{name}” stopped while it rendered"),
                None => format!("“{name}” gave no sound for {} s while it rendered", HelperConfig::RENDER.as_secs()),
            })
        }))
    }

    fn kill_helper(&self) {
        self.shared.kill();
    }

    fn said(&self, library: &Path, symbol: &str) -> Option<String> {
        match self.remote().call(Ask::Said { library: library.to_owned(), symbol: symbol.to_owned() }, CALL) {
            Ok(Reply::Said(said)) => Some(said),
            _ => None,
        }
    }
}

/// The audio half of a plug-in in a helper. Every call of `Fx` on the audio thread is kept
/// here until the next block is asked for and crosses with it, in the order it was made;
/// nothing on that thread allocates, locks or waits past its patience.
pub(crate) struct RemoteFx {
    /// Only off the audio thread.
    remote: Arc<Mutex<Remote>>,
    shared: Arc<Shared>,
    region: Arc<Region>,
    futex: Futex,
    _alive: Arc<()>,
    /// The last ask. The helper is behind while its `done` is not this.
    seq: u32,
    active: bool,
    takes_notes: bool,
    max_block: usize,
    /// Parameter values and resets since the last ask.
    ops: Vec<Op>,
    /// The MIDI for the next `process`, frames counted from `from`.
    pending: Vec<MidiEvent>,
    from: u32,
    notes_given: bool,
    /// The MIDI of blocks that were not asked for (the helper was behind): given at the
    /// start of the next that is, so that a note's end is never lost.
    late: Vec<MidiEvent>,
    /// The transport, when it was told since the last ask.
    place: Option<Place>,
    /// When the helper was last asked to idle (`shm::now`).
    idled: u64,
}

impl RemoteFx {
    /// One call across: what waits, then a block of `kind` played in place (`r` is none for
    /// a mono block; an idle one has no audio). Whether the helper did it in time; when
    /// not, the audio is as it was.
    fn ask(&mut self, kind: u32, l: &mut [f32], r: Option<&mut [f32]>, at: usize) -> bool {
        let frames = l.len();
        let block: &Block = &self.region;
        let (from, to) = (self.from as usize + at, self.from as usize + at + frames);
        let mine = self.pending.iter().filter(|e| (from..to).contains(&(e.frame as usize)));
        if self.shared.gone() || block.done.load(SeqCst) != self.seq {
            // Gone, or still at a block it was too late with: not asked.
            let room = self.late.capacity() - self.late.len();
            self.late.extend(mine.take(room).map(|e| MidiEvent { frame: 0, bytes: e.bytes }));
            self.missed(kind);
            return false;
        }
        // SAFETY: the helper has done all it was asked: the body is Moody's until it asks.
        let body = unsafe { block.body() };
        body.kind = kind;
        body.frames = frames as u32;
        body.ops = self.ops.len() as u32;
        body.op[..self.ops.len()].copy_from_slice(&self.ops);
        self.ops.clear();
        let mut notes = 0;
        if kind != IDLE {
            let late = self.late.iter().map(|e| Note::new(0, e.bytes));
            let now = mine.map(|e| Note::new((e.frame as usize - from) as u32, e.bytes));
            for (slot, note) in body.note.iter_mut().zip(late.chain(now)) {
                *slot = note;
                notes += 1;
            }
            self.late.clear();
            body.l[..frames].copy_from_slice(l);
            if let Some(r) = r.as_deref() {
                body.r[..frames].copy_from_slice(r);
            }
        }
        body.notes = notes;
        body.notes_given = (kind != IDLE && (self.notes_given || notes > 0)) as u32;
        body.place_given = self.place.is_some() as u32;
        if let Some(place) = self.place.take() {
            body.place = place;
        }
        let before = self.seq;
        self.seq = self.seq.wrapping_add(1);
        let asked = now();
        self.shared.asked_at.store(asked, Relaxed);
        let patience = match self.shared.rendering.load(Relaxed) {
            true => HelperConfig::RENDER.as_nanos() as u64,
            false => self.shared.patience.ns(),
        };
        let deadline = asked.saturating_add(patience);
        self.futex.post(&block.req, self.seq, &block.helper_parked);
        // A quick helper has answered before a sleep would be over: looked for first. An
        // idle block has no audio waiting for it, so it sleeps at once.
        let spin = if kind == IDLE { asked } else { asked + SPIN_NS.min(patience / 4) };
        let hold = asked + HOLD_NS;
        while block.done.load(SeqCst) == before {
            let t = now();
            if t >= spin {
                break;
            }
            if t < hold {
                std::hint::spin_loop();
            } else {
                std::thread::yield_now();
            }
        }
        while block.done.load(SeqCst) == before {
            let t = now();
            if t >= deadline || self.shared.gone() {
                self.missed(kind);
                return false;
            }
            self.futex.sleep(&block.done, before, &block.host_parked, (deadline - t).min(SLICE_NS));
        }
        let heard = now();
        // SAFETY: the helper said it is done: the body is Moody's again.
        let body = unsafe { block.body() };
        if body.played == 0 {
            // Its audio half was busy: what this ask carried goes with the next, as for a
            // block it was not asked for. Both were emptied above, and have the room.
            self.ops.extend_from_slice(&body.op[..(body.ops as usize).min(MAX_OPS)]);
            let notes = body.note[..(body.notes as usize).min(MAX_NOTES)].iter();
            self.late.extend(notes.map(|n| MidiEvent { frame: 0, ..n.event() }));
            if body.place_given != 0 && self.place.is_none() {
                self.place = Some(body.place);
            }
            self.missed(kind);
            return false;
        }
        if kind != IDLE {
            // What it cost, for whoever asks (`BlockCosts`): a few stores.
            let work = body.done_at.saturating_sub(body.seen_at);
            let hop = heard.saturating_sub(asked).saturating_sub(work);
            let shared = &self.shared;
            shared.blocks.fetch_add(1, Relaxed);
            shared.work.fetch_add(work, Relaxed);
            shared.work_most.fetch_max(work, Relaxed);
            shared.hop.fetch_add(hop, Relaxed);
            shared.hop_most.fetch_max(hop, Relaxed);
        }
        if kind != IDLE {
            l.copy_from_slice(&body.l[..frames]);
            if let Some(r) = r {
                r.copy_from_slice(&body.r[..frames]);
            }
        }
        self.shared.tail.store(body.tail, Relaxed);
        true
    }

    fn played(&mut self) {
        self.pending.clear();
        self.notes_given = false;
    }

    fn missed(&self, kind: u32) {
        if kind != IDLE {
            self.shared.missed.fetch_add(1, Relaxed);
        }
    }
}

impl Fx for RemoteFx {
    /// On the helper's main thread, as the formats want, and waited for here.
    fn prepare(&mut self, rate: f64, max_block: usize) {
        let max_block = max_block.clamp(1, MAX_FRAMES);
        let mut remote = self.remote.lock().unwrap_or_else(|e| e.into_inner());
        remote.pump();
        self.active = false;
        match remote.call(Ask::Prepare { rate: Bits(rate), max_block }, CALL) {
            Ok(Reply::Prepared { active, latency, tail, channels, takes_notes }) => {
                self.active = active;
                self.takes_notes = takes_notes;
                self.shared.latency.store(latency, Relaxed);
                self.shared.tail.store(tail.0.to_bits(), Relaxed);
                remote.channels = channels;
                remote.restart = false;
            }
            // Whether it is set up is not known: better silent than half there.
            Err(Fault::Silent) => remote.give_up(format!("its helper did not set it up within {} s", CALL.as_secs())),
            Ok(_) | Err(Fault::Said(_) | Fault::Gone(_)) => {}
        }
        self.max_block = max_block;
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        if l.len() != r.len() {
            return;
        }
        if !self.active && !self.shared.gone() {
            return;
        }
        let block = self.max_block;
        for (n, (l, r)) in l.chunks_mut(block).zip(r.chunks_mut(block)).enumerate() {
            if !self.ask(STEREO, l, Some(r), n * block) {
                l.fill(0.0);
                r.fill(0.0);
            }
        }
        self.played();
    }

    /// One channel, which the helper's audio half lays out as it would in process.
    fn process_mono(&mut self, x: &mut [f32], _: &mut [f32]) {
        if !self.active && !self.shared.gone() {
            return;
        }
        let block = self.max_block;
        for (n, x) in x.chunks_mut(block).enumerate() {
            if !self.ask(MONO, x, None, n * block) {
                x.fill(0.0);
            }
        }
        self.played();
    }

    fn latency(&self) -> usize {
        self.shared.latency.load(Relaxed)
    }

    fn tail(&self) -> f64 {
        f64::from_bits(self.shared.tail.load(Relaxed))
    }

    /// With the next block, after the values set before it.
    fn reset(&mut self) {
        if self.ops.len() < MAX_OPS {
            self.ops.push(Op { kind: OP_RESET, id: 0, value: 0.0 });
        }
    }

    fn set_param(&mut self, id: u32, value: f64) {
        if self.ops.len() < PARAM_ROOM {
            self.ops.push(Op { kind: OP_PARAM, id, value });
        }
    }

    /// A call across with no audio: what was set from the window reaches the plug-in
    /// through its audio thread, here as in process.
    fn idle(&mut self) {
        if !self.active {
            return;
        }
        let at = now();
        if self.ops.is_empty() && self.place.is_none() && at.saturating_sub(self.idled) < IDLE_EVERY_NS {
            return;
        }
        self.idled = at;
        self.shared.idles.fetch_add(1, Relaxed);
        self.ask(IDLE, &mut [], None, 0);
    }

    fn set_channels(&mut self, channels: usize) -> bool {
        let mut remote = self.remote.lock().unwrap_or_else(|e| e.into_inner());
        remote.pump();
        match remote.call(Ask::SetChannels { channels }, CALL) {
            Ok(Reply::Channels { fits, active, channels }) => {
                self.active = active;
                remote.channels = channels;
                fits
            }
            Err(Fault::Silent) => {
                remote.give_up(format!("its helper did not lay it out within {} s", CALL.as_secs()));
                false
            }
            Ok(_) | Err(Fault::Said(_) | Fault::Gone(_)) => false,
        }
    }

    fn takes_notes(&self) -> bool {
        self.takes_notes
    }

    fn notes(&mut self, events: &[MidiEvent], from: u32) {
        self.pending.clear();
        moody_dsp::midi::keep_ends(events, self.pending.capacity(), &mut self.pending);
        self.from = from;
        self.notes_given = true;
    }

    fn transport(&mut self, transport: &Transport) {
        self.place = Some(Place::from(transport));
    }
}

impl AudioHalf for RemoteFx {
    fn is_active(&self) -> bool {
        self.active
    }
}

impl Drop for RemoteFx {
    /// Off the audio thread: the helper deactivates the plug-in, on its main thread.
    fn drop(&mut self) {
        let _ = self.remote.lock().unwrap_or_else(|e| e.into_inner()).send(Ask::DropFx);
    }
}
