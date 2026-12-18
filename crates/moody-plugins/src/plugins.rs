//! The plug-ins of a running Moody, held on its main thread (the window's, or a test's): the
//! scan, a handle for every plug-in the engine runs, and the factories that make instances
//! for the engine and for renders. It needs no window.
//!
//! Where a plug-in's settings live: while its slot runs, in the running instance. The slot's
//! `state` in the document is a copy, written by `store_states` before the project is saved
//! and before every action (so that a duplicate or a copy carries it), and read when an
//! instance is made. Undo never changes a plug-in's settings: a tweak is not an undo step,
//! and a document an undo brings back with older state gets the running state again at the
//! next `store_states`. A slot that leaves the plan (removed) keeps the state its instance had
//! when it went, so an undo finds it as it was.
//!
//! Plug-ins load in the background of the window. When the engine asks for a slot's instance
//! and there is none, a load starts (`PluginLoad`: the library on a worker thread, then one
//! main-thread phase per `tick`, never two loads in one frame) and the slot passes the sound
//! through meanwhile; once made and its settings restored, the instance goes to the engine
//! at the next `tick`, which compiles again, so that it is activated in a frame of its own
//! and its latency compensated. The settings a slot loads with stay the document's until
//! then: a save while it loads writes nothing over them.
//!
//! Where plug-ins are hosted is set once (`set_hosting`): in this process, or each in a
//! helper process of its own (`remote/`). A helper's load restores the settings itself. A
//! render's instances are made where the project's are, each in a helper of its own when
//! those are (`render.rs`).
//!
//! Or a render runs the instances that play, lent to it (`Loan`), so that a plug-in that
//! holds much is not in memory twice: each `tick` asks the engine for them (it leaves them out
//! of its plans and hands each over once the audio thread is out of it, with how it is laid
//! out), has a helper's waited for as a render waits and its audio thread leave the device's
//! workgroup, and once the render gives them back, gives them back to the engine. They are
//! not told they render offline, which would activate them again: they render as they play,
//! latency and all. One render's loan is served at a time: a second waits for the first to be
//! over.
//!
//! A helper can die without Moody dying, and then its plug-in is loaded again by itself: the
//! user is told once, the slot is silent (the dead instance stays in the plan) and shows as
//! loading while a new helper loads the plug-in with the last settings Moody has, and when it
//! has, the engine is made to let go of the dead instance and takes the new one as it takes
//! any loaded one; an editor that was open opens again where it was. So that a death loses
//! little, the state of a plug-in in a helper is copied here whenever its settings changed
//! (`written`), a moment after the last change and without waiting for the answer. One that
//! dies `DEATHS` times within `DEATH_WINDOW` stays stopped, silent and shown as missing,
//! until its slot is made again. A helper that lives but gives nothing is not killed: its
//! plug-in is reported as not responding, and the report taken back when it answers again; a
//! load that takes longer than `HelperConfig::load_stall` is reported likewise.
//!
//! The audio thread of a helper works for the block of the device that plays, and is to be in
//! that device's workgroup, or macOS runs it slower than the device's own thread. Each `tick`
//! asks the engine which workgroup that is (none on the simulated device, and while nothing
//! plays) and hands it to every helper when it is another than before, and to each helper
//! that arrives. With `MOODY_HOST_LOG` set, what the blocks cost through each helper is
//! printed about once a second (`host_log`).
//!
//! Editors open from here too (`open_editor`), on this thread, with their timers fired from
//! `tick`. An editor closes before its instance goes, whatever the reason; one whose slot
//! gets a new instance opens again on it. Where each slot's editor window was is kept for
//! the session.
//!
//! The editor of a plug-in in a helper is a window of the helper's, at the level of Moody's
//! own, which does not hide by itself. It is on the screen while "ours is in front": Moody is the
//! active app (the window says so each frame, `set_app_active`) or a helper is (the user is
//! in its editor). Once neither has been for a moment (`Front`), every helper is told to take
//! its editor off the screen, and to put it back when one is again.

use crate::scan::{Scan, ScanConfig, ScanReport, load_cache};
use crate::window::{CYCLE, CYCLE_BACK};
use crate::{
    HelperConfig, Hosting, LoadStep, ParamChange, ParamInfo, Patience, Place, PluginFx, PluginHandle, PluginInfo, PluginLoad,
    Progress, Waker,
};
use moody_core::{InstalledPlugin, Session};
use moody_dsp::fx::{BUILTINS, Fx};
use moody_engine::render::Watch;
use moody_engine::{
    Engine, FxFactory, KernelCache, Layout, Lend, Media, Quality, Rack, Workgroup, compile_in, make_builtin, make_builtin_slot,
    render,
};
use moody_model::{FxId, FxKind, FxSlot, PluginFormat, Project, base64};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The shortest wait between frames that editors' timers ask for: a frame of the whole
/// window is not free, and on macOS editors keep their own animations going themselves.
const EDITOR_FRAME: Duration = Duration::from_millis(30);

/// How long neither Moody nor a helper may be the active app before the helpers' editors go
/// off the screen: a hand-over from one of them to another passes through neither.
const AWAY_GRACE: Duration = Duration::from_millis(150);

/// Whether Moody or one of its helpers is the active app, and whether the helpers' editors
/// have been sent off the screen for neither being it.
#[derive(Debug)]
struct Front {
    /// As the window last said. Until it says, Moody is taken to be: tests and tools have
    /// no window to say so.
    moody_active: bool,
    /// Since when neither is active.
    since: Option<Instant>,
    /// The editors are off the screen.
    away: bool,
}

impl Front {
    fn new() -> Front {
        Front { moody_active: true, since: None, away: false }
    }

    /// Takes in whether one of ours is the active app at `now`. What the helpers are to be
    /// told, when it changed: true for off the screen.
    fn step(&mut self, now: Instant, ours: bool) -> Option<bool> {
        if ours {
            self.since = None;
            return std::mem::take(&mut self.away).then_some(false);
        }
        let since = *self.since.get_or_insert(now);
        (!self.away && now.duration_since(since) >= AWAY_GRACE).then(|| {
            self.away = true;
            true
        })
    }

    /// How long until the editors are due to go, while that is still to come.
    fn due(&self, now: Instant) -> Option<Duration> {
        let since = self.since.filter(|_| !self.away)?;
        Some((since + AWAY_GRACE).saturating_duration_since(now))
    }
}

/// How long the settings of a plug-in in a helper must have been left alone before Moody asks
/// for a copy of its state, and how long it waits at most while they keep changing: a knob
/// being turned asks once it rests, an automated one every couple of seconds.
const COPY_QUIET: Duration = Duration::from_millis(300);
const COPY_AT_MOST: Duration = Duration::from_secs(2);
/// How long after settings the history gave a plug-in what it reports is taken as its
/// answer to them, not as the user's change.
const LOAD_QUIET: Duration = Duration::from_millis(500);

/// How often a plug-in's helper may die within `DEATH_WINDOW` before it is no longer loaded
/// again by itself: twice it is, the third time it stays stopped.
const DEATHS: usize = 3;
const DEATH_WINDOW: Duration = Duration::from_secs(60);

/// With this set in the environment, Moody prints what the blocks through each helper cost,
/// about once a second (`Plugins::host_log`).
pub const HOST_LOG_ENV: &str = "MOODY_HOST_LOG";

/// Something that can go in a chain: one of Moody's own, or a scanned plug-in.
#[derive(Clone, Debug, PartialEq)]
pub struct Effect {
    /// What `fx.add` takes as its `kind`.
    pub key: String,
    pub name: String,
    pub vendor: String,
    /// How it is hosted; none for a built-in. The same plug-in is often installed in two.
    pub format: Option<PluginFormat>,
    /// What the scan found out about it; none for a built-in.
    pub plugin: Option<PluginInfo>,
}

/// See the module's comment.
pub struct Plugins {
    inner: Rc<RefCell<Inner>>,
    config: ScanConfig,
    scan: Option<Scan>,
    /// Whether the user asked for the scan that runs, so its end is worth a word.
    asked: bool,
    /// What `fx.add` offers, as last worked out from a scan.
    installed: Vec<InstalledPlugin>,
    /// The slots whose missing plug-in the user has been told about.
    told: HashSet<FxId>,
    /// Presses of Space that editors did not use, since `take_editor_space`.
    space: u32,
    /// The slots whose editor's bypass switch was pressed, once a press, since
    /// `take_editor_bypasses`.
    bypassed: Vec<FxId>,
    /// The slots whose editor's bar chose what takes their place, and what, since
    /// `take_editor_replaces`.
    replaced: Vec<(FxId, String)>,
    /// Keys with ⌘ that editors in helpers did not use, since `take_editor_keys`.
    keys: Vec<String>,
    /// Presses of ⌘` (⇧⌘` backwards) in the editors of plug-ins in helpers, since
    /// `take_editor_cycles`: the slot and whether backwards.
    cycles: Vec<(FxId, bool)>,
    /// When what the helpers' blocks cost was last printed, while that is asked for.
    logged: Option<Instant>,
    /// The callback's load as `host_log` last read it, to tell what was added since.
    load_logged: moody_engine::Load,
}

struct Inner {
    report: ScanReport,
    live: HashMap<FxId, Live>,
    /// Handles whose slot has a newer instance, kept until their audio half is gone.
    dying: Vec<PluginHandle>,
    /// The state (base64) a slot's instance had when it went.
    kept: HashMap<FxId, String>,
    /// Time passed without the clock passing it: a test's window time, for when a change of
    /// settings has settled (`pass_time`).
    ahead: Duration,
    /// Why a slot's plug-in could not be made. Not tried again until the next scan.
    missing: HashMap<FxId, String>,
    /// The document revision `store_states` last brought up to date.
    stored_at: Option<u64>,
    waker: Option<Waker>,
    /// Where each slot's editor window was last.
    places: HashMap<FxId, Place>,
    /// Slots whose editor was open when they got a new instance, and its title.
    reopen: Vec<(FxId, String)>,
    /// Plug-ins being loaded, in the order the engine asked for them.
    jobs: Vec<Job>,
    /// Loads asked for since none was under way, and how many of them are over.
    asked: usize,
    loaded: usize,
    /// Calls of `tick`, which tell a load made ready in this frame from one of an earlier.
    ticks: u64,
    /// Loads stand still (`pause_loads`).
    paused: bool,
    /// Where the plug-ins made from now on are hosted.
    hosting: Hosting,
    /// Whether the editors of plug-ins in helpers are in front.
    front: Front,
    /// When the helper of each slot's plug-in died, lately.
    deaths: HashMap<FxId, Vec<Instant>>,
    /// The workgroup the helpers' audio threads were last given, and the number it was given
    /// under: one more for every other workgroup, and never 0.
    workgroup: Option<Workgroup>,
    workgroup_serial: u32,
    /// The workgroup to give them instead of the engine's device's: for tests, which have no
    /// device with one.
    workgroup_instead: Option<Option<Workgroup>>,
    /// Renders' loans of the instances that play, the one served first.
    loans: Vec<Rc<RefCell<Loan>>>,
    /// How long a render's own instance in a helper must hold its memory still before it
    /// renders (`RenderPlugins::SETTLE`).
    settle: Duration,
}

/// The instances that play, lent to a render (see the module's comment): between `Plugins`,
/// which asks the engine for them and gives them back, and the render, which runs them.
#[derive(Default)]
pub(crate) struct Loan {
    /// Asked for, and not lent yet.
    pub asked: Vec<FxId>,
    /// Lent, for the render to take, laid out as they play.
    pub lent: Vec<(FxId, Box<dyn Fx>, Layout)>,
    /// Lent and not back yet.
    out: Vec<FxId>,
    /// Those the engine has no instance of: the render makes its own.
    pub absent: Vec<FxId>,
    /// What tells the render that one in a helper left a gap.
    pub watches: Vec<Watch>,
    /// Back from the render, for the engine.
    pub back: Vec<(FxId, Box<dyn Fx>)>,
    /// The render is over, or gone: what is asked is no longer, and what is lent goes back.
    pub over: bool,
}

/// A plug-in being loaded for a slot.
struct Job {
    id: FxId,
    /// What it loads: a slot that holds another plug-in by now starts again.
    kind: FxKind,
    name: String,
    /// The settings it starts with (base64): what the document holds for it meanwhile.
    state: Option<String>,
    /// Its load restores them itself (one in a helper).
    restores: bool,
    /// It takes the place of an instance whose helper died, which the engine still holds.
    reload: bool,
    /// The user has been told that its helper takes long and does not answer.
    told_stalled: bool,
    stage: Stage,
}

enum Stage {
    /// Being made, a phase a frame.
    Loading(PluginLoad),
    /// Made; its settings are restored in the next frame.
    Restore(PluginHandle),
    /// For the engine to take, from the `tick` after the one it became ready in.
    Ready(PluginHandle, u64),
}

impl Job {
    /// Whether it has a phase to run on this thread now.
    fn due(&mut self) -> bool {
        match &mut self.stage {
            Stage::Loading(load) => load.due(),
            Stage::Restore(_) => true,
            Stage::Ready(..) => false,
        }
    }

    /// Whether its main-thread phases have begun.
    fn under_way(&self) -> bool {
        match &self.stage {
            Stage::Loading(load) => load.started(),
            Stage::Restore(_) | Stage::Ready(..) => true,
        }
    }

    fn ready(&self) -> bool {
        matches!(self.stage, Stage::Ready(..))
    }

    /// Ready since a `tick` before `now`.
    fn ready_before(&self, now: u64) -> bool {
        matches!(self.stage, Stage::Ready(_, at) if at < now)
    }
}

/// A running plug-in.
struct Live {
    handle: PluginHandle,
    /// The parameters a user can change: a change to one is a change of settings.
    settable: HashSet<u32>,
    /// Its settings changed since its state was last taken.
    dirty: bool,
    /// Its state as last taken or read (base64): what the document should hold.
    written: Option<String>,
    /// It asked for a restart, which the engine has not finished yet.
    restarting: bool,
    /// Set from here (`set_param`) since the last `tick`, and which parameters.
    set: bool,
    set_params: BTreeSet<u32>,
    /// The user has been told that it stopped (`PluginHandle::failure`).
    told_failed: bool,
    /// The user has been told that it does not respond (`PluginHandle::stalled`).
    stalled: bool,
    /// Its state is copied here as its settings change: one in a helper.
    copied: bool,
    /// Its settings changed since a copy of its state was last asked for: when first, and
    /// when last.
    copy_due: Option<(Instant, Instant)>,
    /// The title its editor was open with at the last `tick`.
    editor: Option<String>,
    /// A change of its settings by the user that is not a step of the history yet.
    burst: Option<Burst>,
    /// Changes it reports before then follow settings the history gave it, and are no step.
    quiet_until: Option<Instant>,
    /// The settings it started with when the document had none, which undoing its first
    /// change gives back. Not for the document, which a plug-in left as it came keeps out of.
    first: Option<String>,
    /// `first` is asked of its helper, and is what the helper's next state is.
    first_asked: bool,
    /// A change that has settled in a plug-in in a helper, which saves the state that ends
    /// it in its own time: the step is made when that has come.
    settling: Option<Burst>,
    /// The state asked of the helper is the one that ends `settling`.
    settle_asked: bool,
}

/// A change of a plug-in's settings in the making: it becomes a step of the history once
/// no control is held and the settings have been still for `COPY_QUIET`.
struct Burst {
    /// The settings the document had for it when the change began.
    before: Option<String>,
    /// When it last changed.
    last: Instant,
    /// The parameters changed, for the step's title.
    params: BTreeSet<u32>,
    /// The parameters whose control is held (a gesture begun and not ended).
    held: BTreeSet<u32>,
}

/// The parameters of plug-ins that automation lanes write, which change without the user.
fn automated(project: &Project) -> HashSet<(FxId, u32)> {
    let tracks = project.tracks_flat();
    let automations = tracks.iter().map(|(t, _)| &t.automation).chain([&project.props.master.automation]);
    automations
        .flat_map(|a| a.lanes.iter())
        .filter_map(|lane| match lane.target {
            moody_model::AutoTarget::Param { fx, ref param } => Some((fx, param.parse().ok()?)),
            _ => None,
        })
        .collect()
}

/// The step a settled change of `handle`'s settings makes: its title, and the settings
/// it began from.
fn step_of(handle: &PluginHandle, burst: Burst) -> (String, Option<String>) {
    let name = handle.info().name.clone();
    let params = handle.params();
    let named = |p: &u32| params.iter().find(|i| i.id == *p).map(|i| i.name.clone());
    let title = match burst.params.iter().collect::<Vec<_>>()[..] {
        [p] => named(p).map_or(format!("{name} settings"), |param| format!("{name}: {param}")),
        _ => format!("{name} settings"),
    };
    (title, burst.before)
}

fn settable(handle: &PluginHandle) -> HashSet<u32> {
    handle.params().iter().filter(|p| !p.read_only).map(|p| p.id).collect()
}

impl Inner {
    /// The instance for `slot`, when it has loaded; else its load starts, and the slot passes
    /// the sound through until it is ready. It loads with the newest settings there are: a
    /// running instance's (when the engine makes one again, at a new rate), else those of the
    /// one that went, else the document's.
    fn make(&mut self, slot: &FxSlot) -> Option<Box<dyn Fx>> {
        let FxKind::Plugin { format, id, name, state: stored } = &slot.kind else {
            return make_builtin_slot(slot);
        };
        if self.missing.contains_key(&slot.id) {
            return None;
        }
        if let Some(n) = self.jobs.iter().position(|j| j.id == slot.id) {
            if !self.jobs[n].kind.same_processor(&slot.kind) {
                // What it loads, and the settings it loads with, are another plug-in's.
                self.give_up(n, false);
            } else if self.jobs[n].ready_before(self.ticks) {
                return self.take(n);
            } else {
                return None;
            }
        }
        let info = match self.report.get(*format, id) {
            Some(info) if info.is_effect() => info.clone(),
            Some(info) => {
                let why = info.not_an_effect.clone().unwrap_or_default();
                return self.miss(slot.id, format!("“{name}” cannot be used as an effect: {why}"));
            }
            None => return self.miss(slot.id, format!("“{name}” ({id}) is not installed; its slot passes the sound through")),
        };
        let state = match self.live.remove(&slot.id) {
            Some(mut old) => {
                if let Some(title) = old.handle.editor_title().map(str::to_owned) {
                    self.places.extend(old.handle.editor_place().map(|p| (slot.id, p)));
                    old.handle.close_editor();
                    self.reopen.push((slot.id, title));
                }
                let state = old.handle.save_state().ok().map(|b| base64::encode(&b)).or(old.written);
                self.dying.push(old.handle);
                // Newer than the document's, maybe: the next `store_states` writes it.
                self.stored_at = None;
                state
            }
            None => self.kept.remove(&slot.id).or_else(|| stored.clone()),
        };
        self.start(slot, &info, state, false);
        None
    }

    /// Starts loading the plug-in of `slot` with `state`, where plug-ins are hosted now.
    fn start(&mut self, slot: &FxSlot, info: &PluginInfo, state: Option<String>, reload: bool) {
        let load = match &self.hosting {
            Hosting::InProcess => PluginLoad::start(info, self.waker.clone()),
            Hosting::Helper(helper) => {
                // A state that is not base64 is kept in the document as it is, as in process.
                let bytes = state.as_deref().and_then(|s| base64::decode(s).ok());
                PluginLoad::start_hosted(info, self.waker.clone(), helper, bytes.as_deref())
            }
        };
        if !reload {
            // Made again, its slot starts with a clean record.
            self.deaths.remove(&slot.id);
        }
        let restores = load.restores_state();
        let (id, kind, name) = (slot.id, slot.kind.clone(), slot.kind.name().to_owned());
        self.jobs.push(Job { id, kind, name, state, restores, reload, told_stalled: false, stage: Stage::Loading(load) });
        self.asked += 1;
    }

    /// Loads the plug-in of `slot` again after its helper died, with the last settings Moody
    /// has of it. The dead instance stays where it is, silent, until the new one is ready;
    /// its editor opens again on the new one.
    fn reload(&mut self, slot: &FxSlot, info: &PluginInfo) {
        let Some(old) = self.live.remove(&slot.id) else { return };
        self.reopen.extend(old.editor.map(|title| (slot.id, title)));
        self.dying.push(old.handle);
        // What is loaded with may be newer than the document's: the next `store_states`
        // writes it.
        self.stored_at = None;
        self.start(slot, info, old.written, true);
    }

    /// The instance of a load that is ready, running from now on.
    fn take(&mut self, n: usize) -> Option<Box<dyn Fx>> {
        let job = self.jobs.remove(n);
        self.settle();
        let Stage::Ready(mut handle, _) = job.stage else { unreachable!("taken when ready") };
        let fx = handle.take_fx()?;
        handle.set_waker(self.waker.clone());
        // One that arrives while Moody is in the background keeps its editor off the screen.
        handle.editors_away(self.front.away);
        // And its audio thread joins the workgroup of the device that plays.
        if let Some(group) = &self.workgroup {
            handle.join_workgroup(Some(group), self.workgroup_serial);
        }
        let settable = settable(&handle);
        let copied = handle.helper_pid().is_some();
        // A plug-in new to the project starts from settings of its own, which the history
        // needs before the user changes them: read now from one in this process, asked of a
        // helper, which takes its time over it without holding up a frame.
        let (first, first_asked) = match &job.state {
            Some(_) => (None, false),
            None if copied => (None, handle.fetch_state()),
            None => (handle.save_state().ok().map(|b| base64::encode(&b)), false),
        };
        let live = Live {
            copied,
            handle,
            settable,
            dirty: false,
            written: job.state,
            restarting: false,
            set: false,
            set_params: BTreeSet::new(),
            told_failed: false,
            stalled: false,
            copy_due: None,
            editor: None,
            burst: None,
            quiet_until: None,
            first,
            first_asked,
            settling: None,
            settle_asked: false,
        };
        self.live.insert(job.id, live);
        Some(fx.boxed())
    }

    /// Runs the next phase of load `n`, if it has one to run now.
    fn step(&mut self, n: usize) {
        let mut job = self.jobs.remove(n);
        let name = job.name.clone();
        job.stage = match job.stage {
            Stage::Loading(mut load) => match load.step() {
                Ok(LoadStep::Waiting | LoadStep::Stepped) => Stage::Loading(load),
                // What a scan could not tell without loading it (a VST3 plug-in's buses) may
                // say it is no effect after all.
                Ok(LoadStep::Done(handle)) => match handle.info().not_an_effect.clone() {
                    Some(why) => return self.fail(job.id, job.state, format!("“{name}” cannot be used as an effect: {why}")),
                    None if job.state.is_some() && !job.restores => Stage::Restore(handle),
                    None => self.made_ready(handle),
                },
                Err(e) => return self.fail(job.id, job.state, format!("“{name}” could not be loaded: {e}")),
            },
            Stage::Restore(mut handle) => {
                let bytes = job.state.as_deref().map(base64::decode);
                // A state it cannot read is kept in the document as it is, for a version of
                // the plug-in that can.
                if let Some(Err(e)) =
                    bytes.map(|b| b.map_err(|e| e.to_string()).and_then(|b| handle.load_state(&b).map_err(|e| e.0)))
                {
                    eprintln!("“{name}” starts with its own settings: {e}");
                }
                self.made_ready(handle)
            }
            ready @ Stage::Ready(..) => ready,
        };
        self.jobs.insert(n, job);
    }

    fn made_ready(&mut self, handle: PluginHandle) -> Stage {
        self.loaded += 1;
        Stage::Ready(handle, self.ticks)
    }

    /// A load that failed leaves its slot missing, with why.
    fn fail(&mut self, id: FxId, state: Option<String>, why: String) {
        self.loaded += 1;
        self.missing.insert(id, why);
        if let Some(state) = state {
            self.kept.insert(id, state);
        }
        self.settle();
    }

    /// Gives up load `n`; its settings are kept for the slot when `keep`.
    fn give_up(&mut self, n: usize, keep: bool) {
        let job = self.jobs.remove(n);
        if !job.ready() {
            self.loaded += 1;
        }
        if let Some(state) = job.state.filter(|_| keep) {
            self.kept.insert(job.id, state);
        }
        self.settle();
    }

    /// Once no load is under way, the count starts again.
    fn settle(&mut self) {
        if self.jobs.is_empty() {
            (self.asked, self.loaded) = (0, 0);
        }
    }

    /// The load to give this frame's phase to: one under way first, so that a plug-in is
    /// finished before the next is started, then one on a selected track, then the first
    /// asked for.
    fn next(&mut self, selected: &HashSet<FxId>) -> Option<usize> {
        let due: Vec<usize> = (0..self.jobs.len()).filter(|&n| self.jobs[n].due()).collect();
        due.into_iter().min_by_key(|&n| (!self.jobs[n].under_way(), !selected.contains(&self.jobs[n].id), n))
    }

    fn miss(&mut self, id: FxId, why: String) -> Option<Box<dyn Fx>> {
        self.missing.insert(id, why);
        None
    }

    /// A new number to tell a helper's audio thread to join or leave a workgroup under.
    fn workgroup_news(&mut self) -> u32 {
        self.workgroup_serial = self.workgroup_serial.wrapping_add(1).max(1);
        self.workgroup_serial
    }
}

/// Gives back to the engine what the renders are done with, lets go of what those that are
/// over still ask for, and asks the engine for what the first loan wants. `inner` is never
/// borrowed across a call to the engine: one that compiles asks the factory for the slots it
/// has no instance of, and the factory borrows it (MOODY-3).
fn serve_loans(inner: &RefCell<Inner>, engine: &mut Engine) {
    let mut loans = std::mem::take(&mut inner.borrow_mut().loans);
    loans.retain(|loan| {
        let loan = &mut *loan.borrow_mut();
        for (id, fx) in std::mem::take(&mut loan.back) {
            loan.out.retain(|out| *out != id);
            give_back(inner, engine, id, fx);
        }
        if !loan.over {
            return true;
        }
        for (id, fx, _) in std::mem::take(&mut loan.lent) {
            loan.out.retain(|out| *out != id);
            give_back(inner, engine, id, fx);
        }
        for id in std::mem::take(&mut loan.asked) {
            engine.return_fx(id, None);
        }
        // One the render lost: the engine lets go of it, and its slot is made again.
        for id in std::mem::take(&mut loan.out) {
            engine.forget_fx(id);
            engine.rebuild();
        }
        false
    });
    if let Some(loan) = loans.first() {
        let loan = &mut *loan.borrow_mut();
        for id in std::mem::take(&mut loan.asked) {
            match engine.lend_fx(id) {
                Lend::Lent(fx, layout) => {
                    let lent = {
                        let inner = &mut *inner.borrow_mut();
                        match inner.live.get_mut(&id).filter(|l| l.handle.failure().is_none()) {
                            Some(live) => {
                                // Not told it renders offline: that activates it again, and
                                // it renders as it plays.
                                live.handle.set_rendering(true);
                                loan.watches.extend(live.handle.watch());
                                if live.handle.helper_pid().is_some() {
                                    let news = inner.workgroup_news();
                                    let live = inner.live.get_mut(&id).expect("just found");
                                    live.handle.join_workgroup(None, news);
                                }
                                true
                            }
                            None => false,
                        }
                    };
                    if lent {
                        loan.out.push(id);
                        loan.lent.push((id, fx, layout));
                    } else {
                        // Its helper is gone: the render makes its own.
                        engine.return_fx(id, Some(fx));
                        loan.absent.push(id);
                    }
                }
                Lend::Absent => loan.absent.push(id),
                Lend::Waiting => loan.asked.push(id),
            }
        }
    }
    // Loans asked for meanwhile go after these.
    let inner = &mut *inner.borrow_mut();
    loans.append(&mut inner.loans);
    inner.loans = loans;
}

/// An instance back from a render: waited for as the device allows again, back in the
/// device's workgroup, and back in the engine's plans.
fn give_back(inner: &RefCell<Inner>, engine: &mut Engine, id: FxId, fx: Box<dyn Fx>) {
    if let Some(live) = inner.borrow_mut().live.get_mut(&id) {
        live.handle.set_rendering(false);
    }
    if !engine.return_fx(id, Some(fx)) {
        return;
    }
    let inner = &mut *inner.borrow_mut();
    if inner.live.get(&id).is_some_and(|l| l.handle.helper_pid().is_some()) {
        let (news, group) = (inner.workgroup_news(), inner.workgroup.clone());
        let live = inner.live.get_mut(&id).expect("just found");
        live.handle.join_workgroup(group.as_ref(), news);
    }
}

/// What the user is told of a plug-in whose helper process is gone and that is not loaded
/// again.
fn stopped(name: &str, why: &str) -> String {
    format!("“{name}” stopped: {why}; its slot is silent until it is added again")
}

/// What the user is told of a plug-in whose helper lives and gives nothing.
fn not_responding(name: &str, why: &str) -> String {
    format!("“{name}” is not responding: {why}")
}

/// What the user is told of a plug-in that a helper has been loading for very long.
fn slow_to_load(name: &str) -> String {
    format!("“{name}” is taking very long to load and its helper does not answer; still waiting for it")
}

/// The slot `id` of the project, on a track or on the master.
fn slot_of(project: &Project, id: FxId) -> Option<FxSlot> {
    let tracks = project.tracks_flat();
    let chains = tracks.iter().map(|(t, _)| &t.props.fx).chain([&project.props.master.fx]);
    chains.flatten().find_map(|slot| match slot.id == id {
        true => Some(slot.clone()),
        // A pedal board's node runs as a slot of its own.
        false => slot.board.as_ref()?.nodes.iter().find(|n| slot.id.of_node(n.id) == id).map(|n| slot.node_slot(n)),
    })
}

/// How long the audio thread waits for a helper's block on the engine's device: most of a
/// block's time on a real one (the largest block it has asked for), and on the simulated one,
/// which keeps no time, as long as it takes.
fn device_patience(engine: &Engine) -> Duration {
    if engine.simulating() {
        return Patience::SIMULATED;
    }
    match (engine.rate(), engine.load().buffer) {
        (Some(rate), frames) if frames > 0 => Duration::from_secs_f64(Patience::OF_A_BLOCK * frames as f64 / rate as f64),
        _ => Patience::UNKNOWN,
    }
}

/// Every plug-in slot of the project and the state it holds.
fn stored_states(project: &Project) -> HashMap<FxId, Option<&String>> {
    let mut out = HashMap::new();
    let tracks = project.tracks_flat();
    let chains = tracks.iter().map(|(t, _)| &t.props.fx).chain([&project.props.master.fx]);
    for slot in chains.flatten() {
        out.extend(slot.plugins().into_iter().map(|(id, state)| (id, state.as_ref())));
    }
    out
}

impl Plugins {
    /// What the last scan found, at once from the cache, while a new scan starts in the
    /// background.
    pub fn new(config: ScanConfig) -> Plugins {
        let report = load_cache(&config.cache_dir).unwrap_or_default();
        let inner = Inner {
            report,
            live: HashMap::new(),
            dying: Vec::new(),
            kept: HashMap::new(),
            ahead: Duration::ZERO,
            missing: HashMap::new(),
            stored_at: None,
            waker: None,
            places: HashMap::new(),
            reopen: Vec::new(),
            jobs: Vec::new(),
            asked: 0,
            loaded: 0,
            ticks: 0,
            paused: false,
            hosting: Hosting::InProcess,
            front: Front::new(),
            deaths: HashMap::new(),
            workgroup: None,
            workgroup_serial: 0,
            workgroup_instead: None,
            loans: Vec::new(),
            settle: crate::RenderPlugins::SETTLE,
        };
        let mut plugins = Plugins {
            inner: Rc::new(RefCell::new(inner)),
            scan: Some(Scan::start(config.clone())),
            config,
            asked: false,
            installed: Vec::new(),
            told: HashSet::new(),
            space: 0,
            bypassed: Vec::new(),
            replaced: Vec::new(),
            keys: Vec::new(),
            cycles: Vec::new(),
            logged: std::env::var_os(HOST_LOG_ENV).map(|_| Instant::now()),
            load_logged: moody_engine::Load::default(),
        };
        plugins.installed = plugins.list_installed();
        plugins
    }

    /// Where the plug-ins made from now on are hosted: in this process (as it is until this
    /// is called, and stays in tests) or each in a helper process of its own. Those that run
    /// stay where they are. The app sets it once, as it starts, from `Hosting::from_env`,
    /// which says helpers.
    pub fn set_hosting(&mut self, hosting: Hosting) {
        self.inner.borrow_mut().hosting = hosting;
    }

    /// How long a render's own instance in a helper must hold its memory still, once loaded,
    /// before the render starts: for renders started from now on. Zero starts at once.
    pub fn set_render_settle(&mut self, settle: Duration) {
        self.inner.borrow_mut().settle = settle;
    }

    pub(crate) fn render_settle(&self) -> Duration {
        self.inner.borrow().settle
    }

    /// Scans again, opening the bundles that failed last time too.
    pub fn rescan(&mut self) {
        let mut config = self.config.clone();
        config.retry_bad = true;
        self.scan = Some(Scan::start(config));
        self.asked = true;
    }

    /// How far the scan has got, while one runs.
    pub fn scanning(&mut self) -> Option<Progress> {
        self.scan.as_mut().map(|s| s.poll().clone())
    }

    /// Whether a scan runs, or has finished and `tick` has not taken it in yet: what is
    /// offered may still grow.
    pub fn is_scanning(&self) -> bool {
        self.scan.is_some()
    }

    /// Waits for the scan that runs, for tests and tools; the next `tick` takes in what it
    /// found.
    pub fn wait_for_scan(&mut self) {
        while self.scan.as_mut().is_some_and(|s| !s.poll().finished) {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    fn finish(&mut self, report: ScanReport) {
        let mut inner = self.inner.borrow_mut();
        inner.report = report;
        inner.missing.clear();
        drop(inner);
        self.installed = self.list_installed();
    }

    fn list_installed(&self) -> Vec<InstalledPlugin> {
        let inner = self.inner.borrow();
        let mut seen = HashSet::new();
        let effects = inner.report.plugins().filter(|p| p.is_effect() && seen.insert((p.format, p.id.clone())));
        effects
            .map(|p| InstalledPlugin {
                format: p.format,
                id: p.id.clone(),
                name: p.name.clone(),
                vendor: p.vendor.clone(),
                instrument: p.is_instrument(),
                drums: p.is_drums(),
            })
            .collect()
    }

    /// The effects that can go in a chain: Moody's own, then the plug-ins by name.
    /// Instruments are `instruments`.
    pub fn effects(&self) -> Vec<Effect> {
        let own = BUILTINS.iter().map(|b| Effect {
            key: b.name.into(),
            name: b.title.into(),
            vendor: "Moody".into(),
            format: None,
            plugin: None,
        });
        own.chain(self.installed_of(false)).collect()
    }

    /// The instrument plug-ins, by name: what an instrument track is made with (M5).
    pub fn instruments(&self) -> Vec<Effect> {
        self.installed_of(true)
    }

    fn installed_of(&self, instruments: bool) -> Vec<Effect> {
        let inner = self.inner.borrow();
        let mut plugins: Vec<Effect> = self
            .installed
            .iter()
            .filter(|p| p.instrument == instruments)
            .map(|p| Effect {
                key: FxKind::plugin(p.format, &p.id, "").key(),
                name: p.name.clone(),
                vendor: p.vendor.clone(),
                plugin: inner.report.get(p.format, &p.id).cloned(),
                format: Some(p.format),
            })
            .collect();
        plugins.sort_by_key(|e| (e.name.to_lowercase(), e.vendor.to_lowercase(), e.format.map(PluginFormat::prefix)));
        plugins
    }

    /// What the engine makes fx with: Moody's own, and the plug-ins, whose handles stay
    /// here. Give it to `Engine::set_fx_factory`.
    pub fn factory(&self) -> FxFactory {
        let inner = Rc::downgrade(&self.inner);
        Rc::new(move |slot: &FxSlot| match &slot.kind {
            FxKind::Builtin { .. } => make_builtin_slot(slot),
            FxKind::Plugin { .. } => inner.upgrade()?.borrow_mut().make(slot),
        })
    }

    /// The settings every plug-in has now, for a render's own instances: a running one's,
    /// else those of one that went or is loading, by slot. Slots not here have the document's.
    pub(crate) fn render_states(&self) -> HashMap<FxId, Vec<u8>> {
        let inner = self.inner.borrow();
        let mut states: HashMap<FxId, Vec<u8>> = HashMap::new();
        for (id, live) in &inner.live {
            // Of one whose helper is gone or gives nothing, the copy kept here.
            let kept = || live.written.as_deref().and_then(|s| base64::decode(s).ok());
            states.extend(live.handle.save_state().ok().or_else(kept).map(|s| (*id, s)));
        }
        let loading = inner.jobs.iter().filter_map(|j| Some((&j.id, j.state.as_ref()?)));
        for (id, state) in inner.kept.iter().chain(loading) {
            states.extend(base64::decode(state).ok().map(|s| (*id, s)));
        }
        states
    }

    /// Whether the slot `id` has an instance that plays and can be lent to a render.
    pub(crate) fn lendable(&self, id: FxId) -> bool {
        self.inner.borrow().live.get(&id).is_some_and(|live| live.handle.failure().is_none())
    }

    /// Asks for the instances that play in `ids` for a render, served from the next `tick`.
    pub(crate) fn lend(&self, ids: Vec<FxId>) -> Rc<RefCell<Loan>> {
        let loan = Rc::new(RefCell::new(Loan { asked: ids, ..Loan::default() }));
        self.inner.borrow_mut().loans.push(loan.clone());
        loan
    }

    /// Where a render makes its instances: in helpers, as the project's plug-ins are, but
    /// waited for at every block (`HelperConfig::RENDER`); none for this process.
    pub(crate) fn render_helper(&self) -> Option<HelperConfig> {
        match &self.inner.borrow().hosting {
            Hosting::Helper(helper) => Some(HelperConfig { patience: Patience::fixed(HelperConfig::RENDER), ..helper.clone() }),
            Hosting::InProcess => None,
        }
    }

    /// What the last scan found, for a render to make its instances from.
    pub(crate) fn report(&self) -> ScanReport {
        self.inner.borrow().report.clone()
    }

    /// A factory for a render: a fresh instance of every plug-in, with the settings the
    /// running one has now, so that the render owes nothing to what played before and the
    /// running instances are not touched. Its instances are made, activated and dropped on
    /// this thread, which the factory not being `Send` holds it to. It waits for each
    /// plug-in to load: `RenderPlugins` is the way that does not.
    pub fn render_factory(&self) -> FxFactory {
        let report = self.report();
        let states = self.render_states();
        Rc::new(move |slot: &FxSlot| {
            let FxKind::Plugin { format, id, .. } = &slot.kind else { return make_builtin_slot(slot) };
            let mut handle = PluginHandle::open(report.get(*format, id).filter(|i| i.is_effect())?).ok()?;
            if !handle.info().is_effect() {
                return None;
            }
            let state = states.get(&slot.id).cloned().or_else(|| slot.kind.plugin_state().and_then(Result::ok));
            if let Some(state) = state {
                let _ = handle.load_state(&state);
            }
            handle.set_offline();
            handle.take_fx().map(PluginFx::boxed)
        })
    }

    /// Renders `project` from `from` to `to` seconds offline, plug-ins included (see
    /// `render_factory`): interleaved stereo at `rate`. Waits for the plug-ins that are being
    /// loaded first, so that none is left out: not for the window's thread while it draws.
    pub fn render(&self, project: &Project, media: &Media, rate: f64, from: f64, to: f64) -> Vec<f32> {
        self.wait_for_loads();
        let mut rack = Rack::new(self.render_factory());
        let mut kernels = KernelCache::default();
        let plan = compile_in(project, media, rate, Quality::Offline, &mut kernels, &mut rack);
        render(Arc::new(plan), from, to)
    }

    /// Call every frame, after `Engine::tick`. Takes in a finished scan (and has the engine
    /// try again the plug-ins it could not make), tells `session` what can be added and
    /// that the project changed when a plug-in's settings did, restarts the plug-ins that
    /// ask for it, and lets go of those whose slots are gone. Returns what the user should
    /// be told. Fires the timers of the plug-ins and meets what their editors asked for.
    /// Moves the loads on: one phase of one plug-in, or a loaded one into the engine.
    pub fn tick(&mut self, session: &mut Session, engine: &mut Engine) -> Vec<String> {
        self.inner.borrow_mut().ticks += 1;
        let mut messages = Vec::new();
        let mut rebuild = false;
        if let Some(report) = self.scan.as_mut().and_then(|s| s.report().cloned()) {
            self.scan = None;
            if std::mem::take(&mut self.asked) {
                let bad = report.bad().count();
                let effects = report.plugins().filter(|p| p.is_effect()).count();
                let s = |n: usize| if n == 1 { "" } else { "s" };
                messages.push(match bad {
                    0 => format!("Found {effects} plug-in effect{}", s(effects)),
                    _ => format!("Found {effects} plug-in effect{}; {bad} bundle{} could not be loaded", s(effects), s(bad)),
                });
            }
            self.finish(report);
            rebuild = true;
        }
        if session.installed() != self.installed.as_slice() {
            session.set_installed(self.installed.clone());
        }
        let mut restarts = Vec::new();
        let mut touched = false;
        {
            let inner = &mut *self.inner.borrow_mut();
            // The audio thread waits for a helper as long as the device that plays allows.
            if let Hosting::Helper(helper) = &inner.hosting
                && helper.patience.follows_device()
            {
                helper.patience.set(device_patience(engine));
            }
            // And its audio thread is in the workgroup of the device that plays, whichever
            // that is now.
            if matches!(inner.hosting, Hosting::Helper(_)) {
                let group = match &inner.workgroup_instead {
                    Some(instead) => instead.clone(),
                    None => engine.workgroup().cloned(),
                };
                let same = match (&group, &inner.workgroup) {
                    (Some(a), Some(b)) => a.same(b),
                    (a, b) => a.is_none() && b.is_none(),
                };
                if !same {
                    inner.workgroup_serial = inner.workgroup_serial.wrapping_add(1).max(1);
                    inner.workgroup = group;
                    for live in inner.live.values_mut() {
                        live.handle.join_workgroup(inner.workgroup.as_ref(), inner.workgroup_serial);
                    }
                }
            }
            let now = Instant::now();
            // Settings the history gave a slot (undo, redo) go into its running plug-in.
            for (fx, state) in session.take_loads() {
                let Some(state) = state else { continue };
                if let Some(live) = inner.live.get_mut(&fx) {
                    if let Ok(bytes) = base64::decode(&state)
                        && let Err(e) = live.handle.load_state(&bytes)
                    {
                        messages.push(format!("“{}” could not take its earlier settings: {}", live.handle.info().name, e.0));
                        continue;
                    }
                    live.written = Some(state);
                    (live.dirty, live.burst, live.settling, live.copy_due) = (false, None, None, None);
                    live.quiet_until = Some(now + inner.ahead + LOAD_QUIET);
                } else if let Some(job) = inner.jobs.iter_mut().find(|j| j.id == fx) {
                    job.state = Some(state);
                } else {
                    inner.kept.insert(fx, state);
                }
            }
            // When a change of settings has settled goes by this clock, which a test moves on.
            let clock = now + inner.ahead;
            let automated = automated(session.project());
            let previewing = session.previewing();
            let mut settled = Vec::new();
            let mut died = Vec::new();
            for (id, live) in inner.live.iter_mut() {
                let tick = live.handle.tick();
                for key in tick.keys {
                    match key.as_str() {
                        CYCLE => self.cycles.push((*id, false)),
                        CYCLE_BACK => self.cycles.push((*id, true)),
                        _ => self.keys.push(key),
                    }
                }
                if !live.told_failed
                    && let Some(why) = live.handle.failure()
                {
                    live.told_failed = true;
                    died.push((*id, why));
                } else if live.editor.as_deref() != live.handle.editor_title() {
                    // Kept for a helper that dies: its editor is then opened again.
                    live.editor = live.handle.editor_title().map(str::to_owned);
                }
                // Alive and giving nothing: said once, and taken back once it answers.
                let stalled = live.handle.stalled();
                if stalled.is_some() != live.stalled {
                    live.stalled = stalled.is_some();
                    let name = &live.handle.info().name;
                    messages.push(match stalled {
                        Some(why) => not_responding(name, &why),
                        None => format!("“{name}” is responding again"),
                    });
                }
                self.space += tick.space;
                self.bypassed.extend(std::iter::repeat_n(*id, tick.bypass as usize));
                if let Some(kind) = tick.replace {
                    self.replaced.push((*id, kind));
                }
                if let Some(place) = live.handle.editor_place() {
                    inner.places.insert(*id, place);
                }
                if tick.params_changed {
                    live.settable = settable(&live.handle);
                }
                live.restarting |= tick.restart;
                if live.restarting {
                    restarts.push(*id);
                }
                let set =
                    tick.param_changes.iter().any(|c| matches!(c, ParamChange::Value { id, .. } if live.settable.contains(id)));
                let ours = live.set;
                // A change the user made (in its window, or with Moody's controls) begins or
                // goes on with a step of the history; what automation writes does not.
                let quiet = live.quiet_until.is_some_and(|until| clock < until);
                let by_user = tick.param_changes.iter().any(|c| match c {
                    ParamChange::Value { id: p, .. } => live.settable.contains(p) && !automated.contains(&(*id, *p)),
                    ParamChange::Begin { .. } | ParamChange::End { .. } => true,
                });
                if !quiet && (by_user || ours || tick.state_dirty) {
                    // A change that comes while the last one's state is on its way goes on
                    // with it: they are one step.
                    if live.burst.is_none() {
                        live.burst = live.settling.take();
                        live.settle_asked = false;
                    }
                    let burst = live.burst.get_or_insert_with(|| Burst {
                        before: slot_of(session.project(), *id)
                            .and_then(|s| match &s.kind {
                                FxKind::Plugin { state, .. } => state.clone(),
                                FxKind::Builtin { .. } => None,
                            })
                            .or_else(|| live.written.clone())
                            .or_else(|| live.first.clone()),
                        last: clock,
                        params: BTreeSet::new(),
                        held: BTreeSet::new(),
                    });
                    burst.last = clock;
                    burst.params.extend(std::mem::take(&mut live.set_params));
                    for change in &tick.param_changes {
                        match change {
                            ParamChange::Value { id: p, .. } if live.settable.contains(p) => {
                                burst.params.insert(*p);
                            }
                            ParamChange::Begin { id: p } => {
                                burst.held.insert(*p);
                            }
                            ParamChange::End { id: p } => {
                                burst.held.remove(p);
                            }
                            ParamChange::Value { .. } => {}
                        }
                    }
                }
                if let Some(burst) = &live.burst
                    && burst.held.is_empty()
                    && clock.duration_since(burst.last) >= COPY_QUIET
                    && !previewing
                {
                    let burst = live.burst.take().expect("just seen");
                    if live.copied {
                        (live.settling, live.settle_asked) = (Some(burst), false);
                    } else if let Ok(bytes) = live.handle.save_state() {
                        let after = base64::encode(&bytes);
                        let (title, before) = step_of(&live.handle, burst);
                        live.written = Some(after.clone());
                        live.dirty = false;
                        settled.push((*id, title, before, after));
                    }
                }
                if tick.state_dirty || set || std::mem::take(&mut live.set) {
                    live.dirty = true;
                    touched = true;
                    if live.copied {
                        live.copy_due = Some((live.copy_due.map_or(now, |due| due.0), now));
                    }
                }
                // The copy of its state that a death would leave Moody with: asked for a
                // moment after its settings were last changed, and taken when it has come.
                if let Some(state) = live.handle.fetched_state() {
                    let state = base64::encode(&state);
                    if std::mem::take(&mut live.first_asked) {
                        live.first = Some(state);
                    } else {
                        if std::mem::take(&mut live.settle_asked)
                            && let Some(burst) = live.settling.take()
                        {
                            let (title, before) = step_of(&live.handle, burst);
                            settled.push((*id, title, before, state.clone()));
                        }
                        live.written = Some(state);
                        inner.stored_at = None;
                    }
                }
                // The state that ends a settled change is asked for once no other is out.
                if live.settling.is_some() && !live.settle_asked && live.handle.fetch_state() {
                    live.settle_asked = true;
                    live.copy_due = None;
                }
                if let Some((first, last)) = live.copy_due
                    && (now.duration_since(last) >= COPY_QUIET || now.duration_since(first) >= COPY_AT_MOST)
                    && live.handle.fetch_state()
                {
                    live.copy_due = None;
                }
            }
            // A change that has settled is a step of the history.
            for (id, title, before, after) in settled {
                session.record_settings(id, &title, before, Some(after));
                inner.stored_at = None;
            }
            // A plug-in whose helper died is loaded again in a new one, unless it keeps dying.
            for (id, why) in died {
                let name = inner.live.get(&id).map(|l| l.handle.info().name.clone()).unwrap_or_default();
                let deaths = inner.deaths.entry(id).or_default();
                deaths.retain(|at| now.duration_since(*at) < DEATH_WINDOW);
                deaths.push(now);
                let often = deaths.len() >= DEATHS;
                let slot = slot_of(session.project(), id).filter(|_| !often && matches!(inner.hosting, Hosting::Helper(_)));
                let info = slot.as_ref().and_then(|slot| match &slot.kind {
                    FxKind::Plugin { format, id, .. } => inner.report.get(*format, id).cloned(),
                    FxKind::Builtin { .. } => None,
                });
                match (slot, info) {
                    (Some(slot), Some(info)) => {
                        messages.push(format!("“{name}” stopped: {why}; it is being loaded again"));
                        inner.reload(&slot, &info);
                    }
                    _ if often => messages.push(format!(
                        "“{name}” stopped {DEATHS} times within a minute and is not loaded again: {why}; its slot is silent until \
                         it is added again"
                    )),
                    _ => messages.push(stopped(&name, &why)),
                }
            }
            // A load that a helper has been at for very long is said to be, and waited for.
            if let Hosting::Helper(helper) = &inner.hosting {
                let limit = helper.load_stall;
                for job in inner.jobs.iter_mut().filter(|job| !job.told_stalled) {
                    if let Stage::Loading(load) = &job.stage
                        && load.waited().is_some_and(|waited| waited >= limit)
                    {
                        job.told_stalled = true;
                        messages.push(slow_to_load(&job.name));
                    }
                }
            }
            // The editors of plug-ins in helpers go off the screen once neither Moody nor a
            // helper has been the active app for a moment, and come back with either.
            let ours = inner.front.moody_active || inner.live.values().any(|l| l.handle.helper_active());
            if let Some(away) = inner.front.step(Instant::now(), ours) {
                for live in inner.live.values_mut() {
                    live.handle.editors_away(away);
                }
            }
            // An instance whose audio half is gone has left every plan: its slot is gone,
            // or not played. What it held is kept for when it comes back.
            let gone: Vec<FxId> = inner.live.iter().filter(|(_, l)| !l.handle.audio_alive()).map(|(id, _)| *id).collect();
            for id in gone {
                // Made again, its slot starts with a clean record.
                inner.deaths.remove(&id);
                let live = inner.live.remove(&id).expect("just found");
                if let Some(state) = live.handle.save_state().ok().map(|b| base64::encode(&b)).or(live.written) {
                    inner.kept.insert(id, state);
                }
            }
            inner.dying.retain(PluginHandle::audio_alive);
            for (id, title) in std::mem::take(&mut inner.reopen) {
                let place = inner.places.get(&id).copied();
                match inner.live.get_mut(&id) {
                    Some(live) => messages.extend(live.handle.open_editor(&title, place).err().map(|e| e.0)),
                    // Its new instance is still loading.
                    None if inner.jobs.iter().any(|j| j.id == id) => inner.reopen.push((id, title)),
                    None => {}
                }
            }
            if self.scan.is_none() {
                for (id, why) in &inner.missing {
                    if self.told.insert(*id) {
                        messages.push(why.clone());
                    }
                }
            }
        }
        if touched {
            session.touch();
        }
        for id in restarts {
            if engine.restart_fx(id)
                && let Some(live) = self.inner.borrow_mut().live.get_mut(&id)
            {
                live.restarting = false;
            }
        }
        if rebuild {
            engine.rebuild();
        }
        serve_loans(&self.inner, engine);
        self.load(session, engine);
        if self.logged.is_some_and(|at| at.elapsed() >= Duration::from_secs(1)) {
            self.logged = Some(Instant::now());
            for line in self.host_log(engine) {
                eprintln!("{line}");
            }
        }
        messages
    }

    /// What `MOODY_HOST_LOG` prints about once a second, a line each: how hard the audio
    /// callback worked since the last call (its worst is since the stream started), and for
    /// every plug-in in a helper whether its helper's audio thread is in the device's
    /// workgroup and what its blocks cost since the last call: the plug-in's own work as the
    /// helper timed it, and the hop. The callback's line is the same wherever plug-ins are
    /// hosted, so two runs over the same stretch can be set side by side.
    pub fn host_log(&mut self, engine: &Engine) -> Vec<String> {
        let us = |d: Duration| d.as_secs_f64() * 1e6;
        let load = engine.load();
        // A stream opened again counts from nothing.
        let before = std::mem::replace(&mut self.load_logged, load);
        let before = if before.callbacks <= load.callbacks { before } else { moody_engine::Load::default() };
        let (blocks, busy, played) = (load.callbacks - before.callbacks, load.busy - before.busy, load.played - before.played);
        let device = engine.device().map_or("no device".to_owned(), |name| format!("“{name}”"));
        let mut lines = vec![format!(
            "moody-host: callback on {device}: {blocks} blocks, {:.1}% of the time and {:.0} µs a block, worst {:.0} µs since the \
             stream started, blocks of {} frames at {} Hz, {} dropouts",
            if played > 0.0 { busy / played * 100.0 } else { 0.0 },
            if blocks > 0 { busy / blocks as f64 * 1e6 } else { 0.0 },
            load.worst * 1e6,
            load.buffer,
            engine.rate().unwrap_or(0),
            load.xruns
        )];
        let inner = self.inner.borrow();
        let mut helpers: Vec<String> = inner
            .live
            .values()
            .filter_map(|live| {
                let (pid, costs) = (live.handle.helper_pid()?, live.handle.block_costs()?);
                let group = if live.handle.in_workgroup() { "in the device's workgroup" } else { "in no workgroup" };
                Some(format!(
                    "moody-host: “{}” (helper {pid}, {group}): {} blocks, work {:.0} µs mean and {:.0} µs worst, hop {:.0} µs mean and \
                     {:.0} µs worst",
                    live.handle.info().name,
                    costs.blocks,
                    us(costs.work),
                    us(costs.work_worst),
                    us(costs.hop),
                    us(costs.hop_worst)
                ))
            })
            .collect();
        helpers.sort();
        lines.extend(helpers);
        lines
    }

    /// Gives the helpers' audio threads this workgroup (or none) instead of the one of the
    /// engine's device, from the next `tick` on: for tests, whose simulated device has none.
    pub fn use_workgroup(&mut self, group: Option<Workgroup>) {
        self.inner.borrow_mut().workgroup_instead = Some(group);
    }

    /// Whether the audio thread of the helper that hosts the plug-in in slot `fx` is in the
    /// workgroup the helpers were last given: it joins a moment after it was told.
    pub fn in_workgroup(&self, fx: FxId) -> bool {
        self.with_handle(fx, |h| h.in_workgroup()).unwrap_or(false)
    }

    /// One frame's worth of loading: loads whose slot left the project are given up; a
    /// plug-in made ready in an earlier frame goes to the engine, which activates it as it
    /// compiles (one that compile did not ask for is not played, and goes); else one phase of
    /// one load runs.
    fn load(&mut self, session: &Session, engine: &mut Engine) {
        let now = {
            let inner = &mut *self.inner.borrow_mut();
            if inner.jobs.is_empty() {
                return;
            }
            let present = stored_states(session.project());
            while let Some(n) = inner.jobs.iter().position(|j| !present.contains_key(&j.id)) {
                inner.give_up(n, true);
            }
            if inner.paused {
                return;
            }
            inner.ticks
        };
        let waiting = self.inner.borrow().jobs.iter().any(|j| j.ready_before(now));
        // One that takes the place of an instance whose helper died: the engine lets go of
        // the dead one, so that this compile asks for its slot's instance anew.
        for job in self.inner.borrow().jobs.iter().filter(|j| j.reload && j.ready_before(now)) {
            engine.forget_fx(job.id);
        }
        if waiting && engine.rebuild() {
            let inner = &mut *self.inner.borrow_mut();
            while let Some(n) = inner.jobs.iter().position(|j| j.ready_before(now)) {
                inner.give_up(n, true);
            }
            return;
        }
        let project = session.project();
        let tracks = session.view().selection.tracks.iter().filter_map(|t| project.track(*t));
        let selected: HashSet<FxId> = tracks
            .flat_map(|t| t.props.fx.iter().flat_map(|s| s.plugins().into_iter().map(|(id, _)| id).chain([s.id])))
            .collect();
        let inner = &mut *self.inner.borrow_mut();
        if let Some(n) = inner.next(&selected) {
            inner.step(n);
        }
    }

    /// Waits until every plug-in being loaded is ready, running what is left of their loads
    /// on this thread: for renders, tests and tools. The engine takes them at the next
    /// `tick`.
    pub fn wait_for_loads(&self) {
        let inner = &mut *self.inner.borrow_mut();
        while let Some(n) = inner.jobs.iter().position(|j| !j.ready()) {
            if inner.jobs[n].due() {
                inner.step(n);
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    /// Holds the loads where they are, or lets them go on: for tests that look at a slot
    /// while it loads. `wait_for_loads` still finishes them.
    pub fn pause_loads(&self, paused: bool) {
        self.inner.borrow_mut().paused = paused;
    }

    /// Whether the plug-in of slot `fx` is being loaded: its slot passes the sound through
    /// until it is ready.
    pub fn is_loading(&self, fx: FxId) -> bool {
        self.inner.borrow().jobs.iter().any(|j| j.id == fx)
    }

    /// While plug-ins are being loaded: which of how many is under way, counted since none
    /// was.
    pub fn loading(&self) -> Option<(usize, usize)> {
        let inner = self.inner.borrow();
        let busy = inner.jobs.iter().any(|j| !j.ready());
        busy.then(|| ((inner.loaded + 1).min(inner.asked), inner.asked))
    }

    /// The plug-ins of the load under way, in the order they were asked for: each slot, its
    /// plug-in's name and whether it is ready.
    pub fn loading_list(&self) -> Vec<(FxId, String, bool)> {
        self.inner.borrow().jobs.iter().map(|j| (j.id, j.name.clone(), j.ready())).collect()
    }

    /// Whether a load has something to do on this thread at the next `tick`, rather than wait
    /// for its worker: the window should come round again at once.
    pub fn load_due(&self) -> bool {
        let inner = &mut *self.inner.borrow_mut();
        if inner.paused {
            return false;
        }
        let now = inner.ticks + 1;
        inner.jobs.iter_mut().any(|j| j.ready_before(now) || j.due())
    }

    /// Writes the state of every plug-in whose settings the document does not have yet
    /// into its slot (`Session::store_fx_state`). Call it before saving, and before an
    /// action runs, so that what it copies is current. Not during a drag.
    pub fn store_states(&mut self, session: &mut Session) {
        if session.previewing() {
            return;
        }
        let inner = &mut *self.inner.borrow_mut();
        // A change still settling ends here, a step before the action or the save that
        // comes now; one whose control is held goes on.
        let mut settled = Vec::new();
        for (id, live) in inner.live.iter_mut() {
            let ready = live.burst.as_ref().is_some_and(|b| b.held.is_empty());
            let Some(burst) = (if ready { live.burst.take() } else { live.settling.take() }) else { continue };
            live.settle_asked = false;
            if let Ok(bytes) = live.handle.save_state() {
                let after = base64::encode(&bytes);
                let (title, before) = step_of(&live.handle, burst);
                live.written = Some(after.clone());
                live.dirty = false;
                settled.push((*id, title, before, after));
            }
        }
        for (id, title, before, after) in settled {
            session.record_settings(id, &title, before, Some(after));
            inner.stored_at = None;
        }
        if !inner.live.values().any(|l| l.dirty) && inner.stored_at == Some(session.revision()) {
            return;
        }
        for live in inner.live.values_mut().filter(|l| l.dirty) {
            if let Ok(bytes) = live.handle.save_state() {
                live.written = Some(base64::encode(&bytes));
            }
            live.dirty = false;
        }
        let stored = stored_states(session.project());
        let live = inner.live.iter().filter_map(|(id, l)| Some((*id, l.written.as_ref()?)));
        // A slot whose plug-in is loading has the settings it loads with; none, the
        // document's stay.
        let loading = inner.jobs.iter().filter_map(|j| Some((j.id, j.state.as_ref()?)));
        let writes: Vec<(FxId, String)> = live
            .chain(loading)
            .chain(inner.kept.iter().map(|(id, s)| (*id, s)))
            .filter(|(id, state)| stored.get(id).is_some_and(|now| *now != Some(*state)))
            .map(|(id, state)| (id, state.clone()))
            .collect();
        for (id, state) in writes {
            session.store_fx_state(id, Some(state));
        }
        inner.stored_at = Some(session.revision());
    }

    /// Why the plug-in of `slot` does not run, if it cannot: not installed, not an effect,
    /// failed to load, the helper process it ran in is gone for good, or its helper lives and
    /// does not respond (which may pass). `None` for one that runs or can, for one that is
    /// loading (also again, after its helper died), and for a built-in Moody has.
    pub fn why_missing(&self, slot: &FxSlot) -> Option<String> {
        let (format, id, name) = match &slot.kind {
            FxKind::Builtin { name, .. } => {
                return make_builtin(&slot.kind).is_none().then(|| format!("this Moody has no built-in “{name}”"));
            }
            FxKind::Plugin { format, id, name, .. } => (*format, id, name),
        };
        let inner = self.inner.borrow();
        if let Some(live) = inner.live.get(&slot.id) {
            // One whose helper is gone for good is there, and silent; one whose helper gives
            // nothing may yet answer.
            let stopped = live.handle.failure().map(|why| stopped(name, &why));
            return stopped.or_else(|| live.handle.stalled().map(|why| not_responding(name, &why)));
        }
        if let Some(job) = inner.jobs.iter().find(|j| j.id == slot.id) {
            return job.told_stalled.then(|| slow_to_load(name));
        }
        if let Some(why) = inner.missing.get(&slot.id) {
            return Some(why.clone());
        }
        match inner.report.get(format, id) {
            Some(info) => info.not_an_effect.as_ref().map(|why| format!("“{name}” cannot be used as an effect: {why}")),
            None if self.scan.is_some() => Some(format!("“{name}” has not been found yet; the plug-ins are being scanned")),
            None => Some(format!("“{name}” ({id}) is not installed")),
        }
    }

    pub fn is_missing(&self, slot: &FxSlot) -> bool {
        self.why_missing(slot).is_some()
    }

    /// Whether an instance of the plug-in in slot `fx` is running.
    pub fn is_running(&self, fx: FxId) -> bool {
        self.inner.borrow().live.contains_key(&fx)
    }

    /// The parameters of the plug-in in slot `fx`, as it describes them; empty when it does
    /// not run.
    pub fn params(&self, fx: FxId) -> Vec<ParamInfo> {
        self.with_handle(fx, |h| h.params()).unwrap_or_default()
    }

    /// The value a parameter has now.
    pub fn param_value(&self, fx: FxId, param: u32) -> Option<f64> {
        self.with_handle(fx, |h| h.param_value(param)).flatten()
    }

    /// The plug-in's own text for a value of a parameter, such as "-6.0 dB".
    pub fn param_text(&self, fx: FxId, param: u32, value: f64) -> Option<String> {
        self.with_handle(fx, |h| h.param_text(param, value)).flatten()
    }

    /// Moves the clock that says when a change of settings has settled on by `secs`, as a
    /// test's window time passes without the time passing.
    pub fn pass_time(&mut self, secs: f64) {
        self.inner.borrow_mut().ahead += Duration::from_secs_f64(secs.max(0.0));
    }

    /// Sets a parameter of the plug-in in slot `fx`, as a strip's control does: it is
    /// heard with the next block and the project has changed. Once the plug-in's settings
    /// have been still a moment, the change is a step of the history (`tick`).
    pub fn set_param(&mut self, fx: FxId, param: u32, value: f64) -> bool {
        let mut inner = self.inner.borrow_mut();
        let Some(live) = inner.live.get_mut(&fx) else { return false };
        live.handle.set_param(param, value);
        live.set = true;
        live.set_params.insert(param);
        true
    }

    /// What wakes the window when a plug-in or its editor asks for something, as the window
    /// sleeps while nothing happens in it.
    pub fn set_waker(&mut self, waker: Waker) {
        let inner = &mut *self.inner.borrow_mut();
        for live in inner.live.values() {
            live.handle.set_waker(Some(waker.clone()));
        }
        inner.waker = Some(waker);
    }

    pub fn has_waker(&self) -> bool {
        self.inner.borrow().waker.is_some()
    }

    /// Whether the plug-in in slot `fx` runs and has an editor to open.
    pub fn has_editor(&self, fx: FxId) -> bool {
        self.with_handle(fx, |h| h.has_editor()).unwrap_or(false)
    }

    /// Opens the editor of the plug-in in slot `fx` in a window titled `title`, where that
    /// slot's was last this session; one already open comes to the front. False when the
    /// plug-in does not run or has no editor; an error says why one that should have opened
    /// did not, or that it is still loading.
    pub fn open_editor(&mut self, fx: FxId, title: &str) -> Result<bool, String> {
        if let Some(job) = self.inner.borrow().jobs.iter().find(|j| j.id == fx) {
            return Err(format!("“{}” is still loading", job.name));
        }
        let place = self.inner.borrow().places.get(&fx).copied();
        let opened = self.with_handle(fx, |h| h.has_editor().then(|| h.open_editor(title, place)));
        match opened.flatten() {
            Some(Ok(())) => Ok(true),
            Some(Err(e)) => Err(e.0),
            None => Ok(false),
        }
    }

    /// Closes the editor of the plug-in in slot `fx`; where its window was is where it opens
    /// next, also when it was moved since the last `tick`.
    pub fn close_editor(&mut self, fx: FxId) {
        let inner = &mut *self.inner.borrow_mut();
        if let Some(live) = inner.live.get_mut(&fx) {
            inner.places.extend(live.handle.editor_place().map(|place| (fx, place)));
            live.handle.close_editor();
        }
    }

    pub fn close_editors(&mut self) {
        let inner = &mut *self.inner.borrow_mut();
        for (id, live) in inner.live.iter_mut() {
            inner.places.extend(live.handle.editor_place().map(|place| (*id, place)));
            live.handle.close_editor();
        }
    }

    pub fn editor_is_open(&self, fx: FxId) -> bool {
        self.with_handle(fx, |h| h.editor_is_open()).unwrap_or(false)
    }

    /// The slots whose editor is open, and where each window is, for keeping over a restart.
    pub fn open_editors(&self) -> Vec<(FxId, Option<Place>)> {
        let inner = self.inner.borrow();
        let open = inner.live.iter().filter(|(_, l)| l.handle.editor_is_open());
        let mut list: Vec<_> = open.map(|(id, l)| (*id, l.handle.editor_place())).collect();
        list.sort_by_key(|(id, _)| *id);
        list
    }

    /// Where the editor of slot `fx` opens next: where it was when the project was last open.
    pub fn set_editor_place(&mut self, fx: FxId, place: Place) {
        self.inner.borrow_mut().places.insert(fx, place);
    }

    pub fn editors_open(&self) -> usize {
        self.inner.borrow().live.values().filter(|l| l.handle.editor_is_open()).count()
    }

    /// How soon the window should run `tick` again by itself: for the timers of open editors,
    /// to send the editors of helpers off the screen once Moody has been in the background
    /// for a moment, to ask a helper for a copy of its plug-in's state once its settings
    /// have rested, and to see that a helper has left something unanswered for too long.
    /// None while nothing of the kind is due. What plug-ins and editors ask for wakes the
    /// window by itself.
    pub fn editor_wake(&self) -> Option<Duration> {
        let inner = self.inner.borrow();
        let now = Instant::now();
        let open = || inner.live.values().filter(|l| l.handle.editor_is_open());
        // Only a helper's editor is sent away: one of this process hides by itself.
        let away = inner.front.due(now).filter(|_| open().any(|l| l.handle.helper_pid().is_some()));
        let timers = open().filter_map(|l| l.handle.next_timer()).min();
        let timers = timers.map(|due| due.saturating_duration_since(now).max(EDITOR_FRAME));
        // A copy of a state that is due once its plug-in's settings have rested, and a helper
        // that has left something unanswered and would count as not responding.
        let copies = inner.live.values().filter_map(|l| {
            let (first, last) = l.copy_due?;
            Some((last + COPY_QUIET).min(first + COPY_AT_MOST).saturating_duration_since(now))
        });
        let stalls = inner.live.values().filter_map(|l| l.handle.stall_due());
        [timers, away].into_iter().flatten().chain(copies).chain(stalls).min()
    }

    /// The settings Moody holds of the plug-in in slot `fx` now (base64), without asking it:
    /// what a save would write and a reload would start with, should its helper be gone. Of
    /// one in a helper, the copy taken a moment after its settings last changed; of one that
    /// is loading, what it loads with.
    pub fn state_kept(&self, fx: FxId) -> Option<String> {
        let inner = self.inner.borrow();
        let live = inner.live.get(&fx).and_then(|l| l.written.clone());
        let loading = || inner.jobs.iter().find(|j| j.id == fx).and_then(|j| j.state.clone());
        live.or_else(loading).or_else(|| inner.kept.get(&fx).cloned())
    }

    /// Whether Moody is the active app, which the window says each frame, before `tick`.
    /// While it is not, and no helper is either, the editors of plug-ins in helpers are taken
    /// off the screen after a moment; in-process editors hide by themselves.
    pub fn set_app_active(&mut self, active: bool) {
        self.inner.borrow_mut().front.moody_active = active;
    }

    /// Whether Moody or the helper of one of its plug-ins is the active app, as last told:
    /// someone is at the window, or at an editor whose meters and playhead are Moody's.
    pub fn ours_active(&self) -> bool {
        let inner = self.inner.borrow();
        inner.front.moody_active || inner.live.values().any(|l| l.handle.helper_active())
    }

    /// Whether the editors of plug-ins in helpers have been sent off the screen, as neither
    /// Moody nor a helper is the active app.
    pub fn editors_away(&self) -> bool {
        self.inner.borrow().front.away
    }

    /// Keys pressed with ⌘ in the editors of plug-ins in helpers that the plug-ins did not
    /// use, since the last call, as the keymap writes them (`cmd+s`): they are Moody's, which
    /// has the menu bar and the shortcuts a helper has not.
    pub fn take_editor_keys(&mut self) -> Vec<String> {
        std::mem::take(&mut self.keys)
    }

    /// Presses of ⌘` in the editors of plug-ins in helpers since the last call: the slot
    /// whose editor had the keyboard and whether ⇧ was held. The window goes on to the next
    /// of its own windows and the editors, as AppKit would among one app's windows: the
    /// helpers' are other apps', which AppKit never goes to.
    pub fn take_editor_cycles(&mut self) -> Vec<(FxId, bool)> {
        std::mem::take(&mut self.cycles)
    }

    /// The slots whose editor is open in a helper's window rather than one of Moody's own.
    #[cfg(target_os = "macos")]
    pub fn editors_in_helpers(&self) -> Vec<FxId> {
        let inner = self.inner.borrow();
        let open = inner.live.iter().filter(|(_, l)| l.handle.editor_is_open() && l.handle.editor_window().is_none());
        let mut list: Vec<FxId> = open.map(|(id, _)| *id).collect();
        list.sort();
        list
    }

    /// Presses of Space in editor windows that the plug-ins did not use, since the last call:
    /// they are the transport's.
    pub fn take_editor_space(&mut self) -> u32 {
        std::mem::take(&mut self.space)
    }

    /// The slots whose editor's bypass switch was pressed since the last call, once for each
    /// press: the window bypasses them, or has them work again, as one undo step each.
    pub fn take_editor_bypasses(&mut self) -> Vec<FxId> {
        std::mem::take(&mut self.bypassed)
    }

    /// The slots whose editor's bar chose what takes their place since the last call, and
    /// the kind chosen: the window replaces them, as one undo step each.
    pub fn take_editor_replaces(&mut self) -> Vec<(FxId, String)> {
        std::mem::take(&mut self.replaced)
    }

    /// What the host bar over the editor of slot `fx` shows: kept for one yet to open, told
    /// to one open when it changed.
    pub fn set_editor_bar(&mut self, fx: FxId, bar: &crate::EditorBar) {
        self.with_handle(fx, |h| h.set_editor_bar(bar));
    }

    /// The handle of the plug-in in slot `fx`, for what this does not wrap. `f` must not
    /// compile the engine: the factory needs what is lent here.
    pub fn with_handle<R>(&self, fx: FxId, f: impl FnOnce(&mut PluginHandle) -> R) -> Option<R> {
        self.inner.borrow_mut().live.get_mut(&fx).map(|live| f(&mut live.handle))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editors_go_once_neither_moody_nor_a_helper_has_been_active_for_a_moment_and_come_back_with_either() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut front = Front::new();
        assert_eq!(front.step(at(0), true), None);
        assert_eq!(front.due(at(0)), None);
        // Another app comes to the front: not at once.
        assert_eq!(front.step(at(10), false), None);
        assert_eq!(front.due(at(60)), Some(Duration::from_millis(100)), "the window is to come round then");
        assert_eq!(front.step(at(100), false), None);
        assert_eq!(front.step(at(160), false), Some(true), "after the grace");
        assert_eq!(front.due(at(170)), None);
        assert_eq!(front.step(at(5000), false), None, "told once");
        // Back in Moody, or in a helper's editor.
        assert_eq!(front.step(at(5010), true), Some(false));
        assert_eq!(front.step(at(5020), true), None);
        // A hand-over from Moody to a helper passes through neither, briefly.
        assert_eq!(front.step(at(6000), false), None);
        assert_eq!(front.step(at(6100), true), None);
        assert_eq!(front.step(at(6200), false), None, "the grace starts anew");
        assert_eq!(front.step(at(6349), false), None);
        assert_eq!(front.step(at(6350), false), Some(true));
    }
}
