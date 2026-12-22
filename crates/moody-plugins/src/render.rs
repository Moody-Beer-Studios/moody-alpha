//! A render with the project's plug-ins in it, run from the window or the command line
//! without holding either up.
//!
//! A render runs the instances that play, lent to it (`Instances::Playing`, see `Loan`): no
//! plug-in is made twice, so a render takes no more memory than playback, and nothing plays
//! while it runs. They run as they play: laid out as they are, in real time, not activated
//! again, so a plug-in whose latency is not what it said when it was activated is heard as in
//! playback. A slot with no instance that plays (one still loading, say) gets its own.
//!
//! Or it makes its own instance of every plug-in it needs (`Instances::Own`), with the
//! settings the running one has when it starts, so that playback and the instances it runs
//! are never touched. They are made as the engine's are (`PluginLoad`: the library on a
//! worker, then one phase on this thread a step) and told they render offline. One in a
//! helper is waited for until its helper's memory holds still (`Settle`): a sampler goes on
//! loading its samples after its state is set, and drops the hits it renders before then.
//!
//! Either way they are activated on this thread when the graph is compiled. Then the graph
//! runs on the render's thread; when it is done the instances come back here, on the thread
//! that made them, as both formats ask: its own to be dropped, the lent ones to be given back.
//!
//! Where the project's plug-ins are hosted in helpers, so are a render's: each instance in
//! a helper of its own, which the render waits for at every block however long it takes
//! (up to `HelperConfig::RENDER`), its audio thread working at no deadline. One that gives
//! a block nothing back, late or gone, fails the file being written and those after it
//! (`Watch`): a render never has a gap. A cancel ends the helpers at once, so that one that
//! hangs does not hold it up.

use crate::plugins::Loan;
use crate::{HelperConfig, LoadStep, PluginHandle, PluginInfo, PluginLoad, Plugins, ScanConfig};
use moody_core::{Journal, Store};
use moody_dsp::fx::Fx;
use moody_engine::render::{
    Channels, Depth, FileResult, Format, Instances, Job, MidiFiles, Outcome, Place, Preset, RangeSpec, Running, Scope,
    SourceSpec, Watch, Wave, global_presets_dir, output_dir, prepare, presets_in, project_presets_dir, project_rate, today,
};
use moody_engine::{FxFactory, Layout, Media, Rack, make_builtin_slot};
use moody_model::{FxId, FxKind, FxSlot, Project, TrackId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// A plug-in being made for a render.
struct Load {
    id: FxId,
    name: String,
    state: Option<Vec<u8>>,
    stage: Stage,
}

enum Stage {
    /// Asked to be lent; made here after all if the engine has none.
    Lending(Box<PluginInfo>, Option<HelperConfig>),
    Loading(PluginLoad),
    Restore(PluginHandle),
    /// Made, and waited for until it has done loading in the background.
    Settling(PluginHandle, Settle),
}

/// When a plug-in made for a render has done loading. A sampler goes on loading its samples
/// in the background once its state is set (Kontakt 8, EZdrummer 3), and drops hits it
/// renders before then. Neither format says when it is done (VST3's `IProgress` is not used
/// by either), but its helper's memory does: it grows while samples come in and holds still
/// once they are in. With Kontakt, a render begun before its helper's memory held still had
/// wrong hits; one begun after was the same to −137 dB as one begun seconds later.
struct Settle {
    pid: u32,
    /// How long the memory must hold still.
    quiet: Duration,
    /// The footprint it holds at, and since when.
    at: u64,
    since: Instant,
    began: Instant,
    next: Instant,
}

#[derive(Debug, PartialEq)]
enum Settled {
    No,
    Yes,
    /// Still loading after `Settle::LIMIT`: rendered all the same.
    Late,
}

impl Settle {
    /// A change under this is drift, not loading.
    const STILL: u64 = 2 << 20;
    /// How often the memory is read.
    const EVERY: Duration = Duration::from_millis(25);
    /// Longer than any plug-in was seen to load its samples; a render does not wait for ever.
    const LIMIT: Duration = Duration::from_secs(60);

    fn new(pid: u32, quiet: Duration, now: Instant) -> Settle {
        Settle { pid, quiet, at: 0, since: now, began: now, next: now }
    }

    fn due(&self, now: Instant) -> bool {
        now >= self.next
    }

    /// Takes in what its memory is `now`: whether it has done loading. A helper whose memory
    /// cannot be read is gone, and waited for no more (its watch fails the file).
    fn heard(&mut self, footprint: Option<u64>, now: Instant) -> Settled {
        let Some(footprint) = footprint else { return Settled::Yes };
        self.next = now + Self::EVERY;
        if footprint.abs_diff(self.at) >= Self::STILL {
            (self.at, self.since) = (footprint, now);
        }
        match now - self.since >= self.quiet {
            true => Settled::Yes,
            false if now - self.began >= Self::LIMIT => Settled::Late,
            false => Settled::No,
        }
    }
}

/// The instances of the plug-ins of a project that a render runs: lent, or made for it. Not
/// `Send`: this thread is their main thread.
pub struct RenderPlugins {
    loads: Vec<Load>,
    /// Shared with the factory, which hands them to the graph: one the graph does not ask
    /// for stays here (a lent one goes back from here).
    made: Rc<RefCell<HashMap<FxId, Box<dyn Fx>>>>,
    /// The instances that play, lent to it: given back once it is done.
    loan: Option<Rc<RefCell<Loan>>>,
    /// Those taken from the loan, which go back to it.
    lent: Vec<FxId>,
    /// How those are laid out, for the render's rack.
    laid: Vec<(FxId, Layout)>,
    /// The main-thread halves, kept until the render is over.
    handles: Vec<PluginHandle>,
    /// Plug-ins that are not in the render, with why: their slots pass the sound.
    missing: Vec<String>,
    total: usize,
    /// Of the instances in helpers: what tells the render that one left a gap.
    watches: Vec<Watch>,
    /// How long a made one's helper must hold its memory still (`Settle`).
    settle: Duration,
}

impl Plugins {
    /// Starts getting a render an instance of every plug-in that `project` runs (not the
    /// bypassed ones): lent by the engine where one plays and `instances` says so, else its
    /// own, with the settings the playing one has now.
    pub fn render_plugins(&self, project: &Project, instances: Instances, only: Option<&[TrackId]>) -> RenderPlugins {
        let report = self.report();
        let states = self.render_states();
        let helper = self.render_helper();
        let mut out = RenderPlugins::none();
        out.settle = self.render_settle();
        let tracks = project.tracks_flat();
        // A frozen track plays its file: its plug-ins are not made, nor those of the tracks
        // inside a frozen folder.
        // Nor are those of a track no file hears (`Job::tracks_needed`), nor the master's then.
        let heard = |id: TrackId| only.is_none_or(|ids| ids.contains(&id));
        let live = |t: &moody_model::Track| t.props.freeze.is_none() && project.frozen_above(t.id).is_none();
        let tracks = tracks.iter().filter(|(t, _)| live(t) && heard(t.id));
        let master = only.is_none().then_some(&project.props.master.fx);
        let chains = tracks.map(|(t, _)| &t.props.fx).chain(master);
        let mut seen = Vec::new();
        let mut lend = Vec::new();
        for slot in chains.flatten().filter(|s| !s.bypass) {
            let FxKind::Plugin { format, id, name, .. } = &slot.kind else { continue };
            if seen.contains(&slot.id) {
                continue;
            }
            seen.push(slot.id);
            match report.get(*format, id) {
                Some(info) if info.is_effect() => {
                    let state = states.get(&slot.id).cloned().or_else(|| slot.kind.plugin_state().and_then(Result::ok));
                    let stage = Stage::Lending(Box::new(info.clone()), helper.clone());
                    let mut load = Load { id: slot.id, name: name.clone(), state, stage };
                    if instances == Instances::Playing && self.lendable(slot.id) {
                        lend.push(slot.id);
                    } else {
                        load.make();
                    }
                    out.loads.push(load);
                }
                Some(_) => out.missing.push(format!("“{name}” cannot be used as an effect; rendered dry")),
                None => out.missing.push(format!("“{name}” is not installed; rendered dry")),
            }
        }
        out.total = out.loads.len();
        if !lend.is_empty() {
            out.loan = Some(self.lend(lend));
        }
        out
    }
}

impl Load {
    /// Starts making its own instance, where the project's are made.
    fn make(&mut self) {
        let Stage::Lending(info, helper) = &self.stage else { return };
        let load = match helper {
            Some(helper) => PluginLoad::start_hosted(info, None, helper, self.state.as_deref()),
            None => PluginLoad::start(info, None),
        };
        // A helper restores the settings as it loads.
        if load.restores_state() {
            self.state = None;
        }
        self.stage = Stage::Loading(load);
    }
}

impl RenderPlugins {
    /// How long a render's own instance in a helper holds its memory still before the render
    /// starts, unless `Plugins::set_render_settle` says otherwise. Kontakt 8's grew at every
    /// reading, 50 ms apart, from its state being set until its kit was in.
    pub const SETTLE: Duration = Duration::from_millis(250);

    /// For a render that makes no plug-in.
    fn none() -> RenderPlugins {
        RenderPlugins {
            loads: Vec::new(),
            made: Rc::default(),
            loan: None,
            lent: Vec::new(),
            laid: Vec::new(),
            handles: Vec::new(),
            missing: Vec::new(),
            total: 0,
            watches: Vec::new(),
            settle: Duration::ZERO,
        }
    }

    /// Whether every instance is made (or has failed).
    pub fn is_ready(&self) -> bool {
        self.loads.is_empty()
    }

    /// How many are made, of how many.
    pub fn count(&self) -> (usize, usize) {
        (self.total - self.loads.len(), self.total)
    }

    /// The plug-ins that are not in the render, with why.
    pub fn missing(&self) -> &[String] {
        &self.missing
    }

    /// Whether it waits for the playing instances to be lent.
    pub fn borrowing(&self) -> bool {
        self.loads.iter().any(|l| matches!(l.stage, Stage::Lending(..)))
    }

    /// Takes what has been lent since, and makes its own of those the engine has none of.
    fn take_lent(&mut self) {
        let Some(loan) = &self.loan else { return };
        let loan = &mut *loan.borrow_mut();
        for (id, fx, layout) in loan.lent.drain(..) {
            self.loads.retain(|l| l.id != id);
            self.made.borrow_mut().insert(id, fx);
            self.lent.push(id);
            self.laid.push((id, layout));
        }
        for id in loan.absent.drain(..) {
            self.loads.iter_mut().filter(|l| l.id == id).for_each(Load::make);
        }
    }

    /// Runs one phase of one load on this thread, if one has a phase to run; nothing while
    /// the libraries open on their workers or their helpers settle. Whether it ran one. Takes
    /// what has been lent.
    pub fn step(&mut self) -> bool {
        self.take_lent();
        let now = Instant::now();
        let Some(n) = self.loads.iter_mut().position(|l| match &mut l.stage {
            Stage::Lending(..) => false,
            Stage::Loading(load) => load.due(),
            Stage::Restore(_) => true,
            Stage::Settling(_, settle) => settle.due(now),
        }) else {
            return false;
        };
        let mut load = self.loads.remove(n);
        let name = load.name.clone();
        let handle = match load.stage {
            Stage::Lending(..) => unreachable!("not due"),
            Stage::Loading(mut building) => match building.step() {
                Ok(LoadStep::Waiting | LoadStep::Stepped) => {
                    load.stage = Stage::Loading(building);
                    self.loads.insert(n, load);
                    return true;
                }
                Ok(LoadStep::Done(handle)) => match handle.info().not_an_effect.clone() {
                    Some(why) => {
                        self.missing.push(format!("“{name}” cannot be used as an effect: {why}; rendered dry"));
                        return true;
                    }
                    None if load.state.is_some() => {
                        load.stage = Stage::Restore(handle);
                        self.loads.insert(n, load);
                        return true;
                    }
                    None => handle,
                },
                Err(e) => {
                    self.missing.push(format!("“{name}” could not be loaded: {e}; rendered dry"));
                    return true;
                }
            },
            Stage::Restore(mut handle) => {
                if let Some(Err(e)) = load.state.as_deref().map(|s| handle.load_state(s)) {
                    eprintln!("“{name}” renders with its own settings: {e}");
                }
                handle
            }
            Stage::Settling(mut handle, mut settle) => {
                handle.tick();
                match settle.heard(crate::remote::footprint(settle.pid), now) {
                    Settled::No => {
                        load.stage = Stage::Settling(handle, settle);
                        self.loads.insert(n, load);
                        return false;
                    }
                    Settled::Late => eprintln!("“{name}” was still loading after {:?}: it renders all the same", Settle::LIMIT),
                    Settled::Yes => {}
                }
                return self.ready(load.id, handle);
            }
        };
        match handle.helper_pid() {
            Some(pid) if !self.settle.is_zero() => {
                load.stage = Stage::Settling(handle, Settle::new(pid, self.settle, now));
                self.loads.insert(n, load);
                true
            }
            _ => self.ready(load.id, handle),
        }
    }

    /// Takes in an instance that is ready to render.
    fn ready(&mut self, id: FxId, mut handle: PluginHandle) -> bool {
        handle.set_offline();
        if let Some(fx) = handle.take_fx() {
            self.made.borrow_mut().insert(id, fx.boxed());
        }
        self.watches.extend(handle.watch());
        self.handles.push(handle);
        true
    }

    /// What the render's thread checks its blocks with.
    pub fn watches(&self) -> Vec<Watch> {
        let lent = self.loan.iter().flat_map(|loan| loan.borrow().watches.clone());
        self.watches.iter().cloned().chain(lent).collect()
    }

    /// Gives back what was lent: from `rack` once the render is over (no plan holds them
    /// then), and any not handed to a graph yet. `Plugins::tick` gives them to the engine.
    fn give_back(&mut self, mut rack: Option<&mut Rack>) {
        let Some(loan) = &self.loan else { return };
        let loan = &mut *loan.borrow_mut();
        for id in self.lent.drain(..) {
            let fx = self.made.borrow_mut().remove(&id).or_else(|| rack.as_mut().and_then(|rack| rack.take(id)));
            loan.back.extend(fx.map(|fx| (id, fx)));
        }
        loan.over = true;
    }

    /// The helper processes of the instances made so far, for tests.
    pub fn helper_pids(&self) -> Vec<u32> {
        self.handles.iter().filter_map(PluginHandle::helper_pid).collect()
    }

    /// Takes in what the helpers told while the graph runs, so that it does not pile up.
    fn tick(&mut self) {
        for handle in self.handles.iter_mut().filter(|h| h.helper_pid().is_some()) {
            handle.tick();
        }
    }

    /// Ends the helpers at once: a render that is cancelled does not wait for one that hangs.
    fn kill_helpers(&self) {
        self.handles.iter().for_each(PluginHandle::kill_helper);
    }

    /// Makes every instance, waiting for the workers: for the command line and tests. Not
    /// for one that borrows, which only `Plugins::tick` serves.
    pub fn wait(&mut self) {
        while !self.is_ready() {
            if !self.step() {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    /// A rack for the render's graph: Moody's own fx, and the instances made or lent here,
    /// each once, the lent ones laid out as they play.
    pub fn rack(&mut self) -> Rack {
        let mut rack = Rack::new(self.factory());
        for (id, layout) in self.laid.drain(..) {
            rack.laid_out(id, layout);
        }
        rack
    }

    /// What a render's graph is compiled with: Moody's own fx, and the instances made here,
    /// each once.
    pub fn factory(&mut self) -> FxFactory {
        let made = self.made.clone();
        Rc::new(move |slot| match &slot.kind {
            FxKind::Builtin { .. } => make_builtin_slot(slot),
            FxKind::Plugin { .. } => made.borrow_mut().remove(&slot.id),
        })
    }
}

impl Drop for RenderPlugins {
    /// What was lent goes back, whatever became of the render: none is lost by a task let
    /// go of early.
    fn drop(&mut self) {
        self.give_back(None);
    }
}

enum Task {
    /// Making the plug-ins' instances.
    Preparing(Box<Job>, RenderPlugins),
    /// The graph runs on its thread; the plug-ins' handles wait here, and the rack its
    /// instances are in, for the lent ones to be taken back from.
    Running(Running, RenderPlugins, Box<Rack>),
    Done,
}

/// The end of a graph: the graph first, then the lent instances back, then the rest, all
/// here.
fn finish(running: Running, mut made: RenderPlugins, mut rack: Box<Rack>) {
    drop(running);
    made.give_back(Some(&mut rack));
    drop(rack);
    drop(made);
}

/// A job from start to end: its plug-ins made, its graph compiled, its files rendered on a
/// thread of its own, the results gathered. `tick` it on the thread that started it.
pub struct RenderTask {
    task: Task,
    names: Vec<(String, std::path::PathBuf)>,
    results: Vec<Option<FileResult>>,
    /// A missing plug-in fails the job instead of leaving its slot dry.
    strict: bool,
    /// The plug-ins that are not in the render, with why.
    missing: Vec<String>,
    /// How fast it renders (`Progress::speed`) and for how long it has, as last seen.
    speed: Option<(f64, Duration)>,
}

impl RenderTask {
    pub fn start(plugins: &Plugins, job: Job, strict: bool) -> RenderTask {
        // A job of nothing but `.mid` files runs no graph: no plug-in is made for it.
        let made = match job.files.iter().all(|f| f.is_midi()) {
            true => RenderPlugins::none(),
            false => plugins.render_plugins(&job.project, job.settings.plugins, job.tracks_needed().as_deref()),
        };
        let names = job.files.iter().map(|f| (f.name.clone(), f.path.clone())).collect();
        let results = vec![None; job.files.len()];
        RenderTask { task: Task::Preparing(Box::new(job), made), names, results, strict, missing: Vec::new(), speed: None }
    }

    /// Moves it on: a phase of a plug-in's load when `may_load` (the window gives it frames
    /// in which its own loads have none), the graph compiled and started once they are made,
    /// then the files as they end. Never waits.
    pub fn tick(&mut self, may_load: bool) {
        match std::mem::replace(&mut self.task, Task::Done) {
            Task::Preparing(job, mut made) => {
                made.take_lent();
                if !made.is_ready() {
                    if may_load {
                        made.step();
                    }
                    self.task = Task::Preparing(job, made);
                    return;
                }
                self.missing = made.missing().to_vec();
                if self.strict && !made.missing().is_empty() {
                    let why = made.missing().join("; ");
                    self.end_all(Outcome::Failed(why));
                    return;
                }
                let mut rack = made.rack();
                let plan = job.compile(&mut rack);
                let watches = made.watches();
                self.task = Task::Running(Running::spawn(*job, plan, watches), made, Box::new(rack));
            }
            Task::Running(mut running, mut made, rack) => {
                made.tick();
                let progress = running.progress();
                if let (Some(speed), Some(elapsed)) = (progress.speed(), progress.elapsed()) {
                    self.speed = Some((speed, elapsed));
                }
                for (n, result) in running.poll() {
                    self.results[n] = Some(result);
                }
                if running.is_finished() {
                    for (n, result) in running.wait() {
                        self.results[n] = Some(result);
                    }
                    finish(running, made, rack);
                } else {
                    self.task = Task::Running(running, made, rack);
                }
            }
            Task::Done => {}
        }
    }

    /// Ticks until it is done, sleeping between: for the command line and tests.
    pub fn wait(&mut self) {
        while !self.is_done() {
            self.tick(true);
            if !self.is_done() {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }

    fn end_all(&mut self, outcome: Outcome) {
        for (n, (name, path)) in self.names.iter().enumerate() {
            if self.results[n].is_none() {
                self.results[n] = Some(FileResult::not_written(name.clone(), path.clone(), outcome.clone()));
            }
        }
        self.task = Task::Done;
    }

    /// Stops it: the file being written is removed, those not started are not.
    pub fn cancel(&mut self) {
        match &self.task {
            Task::Preparing(..) => self.end_all(Outcome::Cancelled),
            Task::Running(running, made, _) => {
                running.cancel();
                made.kill_helpers();
            }
            Task::Done => {}
        }
    }

    /// The helper processes of its plug-ins' instances, once made: for tests.
    pub fn helper_pids(&self) -> Vec<u32> {
        match &self.task {
            Task::Preparing(_, made) | Task::Running(_, made, _) => made.helper_pids(),
            Task::Done => Vec::new(),
        }
    }

    pub fn is_done(&self) -> bool {
        matches!(self.task, Task::Done)
    }

    /// Whether it waits for the instances that play to be lent to it: while playback stops, or
    /// another render that borrows them is done.
    pub fn borrowing(&self) -> bool {
        matches!(&self.task, Task::Preparing(_, made) if made.borrowing())
    }

    /// Whether it runs, or is to run, instances lent by the engine: nothing should play then.
    pub fn borrows(&self) -> bool {
        match &self.task {
            Task::Preparing(_, made) | Task::Running(_, made, _) => made.loan.is_some(),
            Task::Done => false,
        }
    }

    /// Whether its plug-ins are still being made, and how many are, of how many.
    pub fn preparing(&self) -> Option<(usize, usize)> {
        match &self.task {
            Task::Preparing(_, made) => Some(made.count()),
            _ => None,
        }
    }

    /// Seconds of sound rendered in a second, over every file, and how long it has run: as
    /// last seen by `tick`, and kept once it is done.
    pub fn speed(&self) -> Option<(f64, Duration)> {
        self.speed
    }

    /// The plug-ins that are not in the render, with why.
    pub fn missing(&self) -> &[String] {
        match &self.task {
            Task::Preparing(_, made) => made.missing(),
            _ => &self.missing,
        }
    }

    /// From 0 to 1.
    pub fn fraction(&self) -> f64 {
        match &self.task {
            Task::Preparing(..) => 0.0,
            Task::Running(running, ..) => running.progress().fraction(),
            Task::Done => 1.0,
        }
    }

    /// The file being rendered, counted from 0, while it renders.
    pub fn file(&self) -> Option<usize> {
        match &self.task {
            Task::Running(running, ..) => Some(running.progress().file()),
            _ => None,
        }
    }

    /// The files of the job, by name, and where they go.
    pub fn files(&self) -> &[(String, std::path::PathBuf)] {
        &self.names
    }

    /// How each file ended, for those that have.
    pub fn results(&self) -> &[Option<FileResult>] {
        &self.results
    }

    /// The waveform of file `n` (by its place in the job) as far as it is written: the one
    /// it was written with once it ended, none before its pass began.
    pub fn wave(&self, n: usize) -> Option<Wave> {
        if let Some(Some(result)) = self.results.get(n) {
            return result.wave.clone();
        }
        match &self.task {
            Task::Running(running, ..) => running.progress().wave(n),
            _ => None,
        }
    }

    /// Whether the files of the pass that ended are being brought to the normalize target.
    pub fn normalizing(&self) -> bool {
        matches!(&self.task, Task::Running(running, ..) if running.progress().normalizing())
    }
}

impl Drop for RenderTask {
    /// One let go of while it renders gives back what it was lent, once its graph is over.
    fn drop(&mut self) {
        if let Task::Running(running, made, rack) = std::mem::replace(&mut self.task, Task::Done) {
            finish(running, made, rack);
        }
    }
}

/// What `moody render` is asked: a project, a preset, and what the command line says over
/// the preset. Everything `moody render` does after reading its arguments is `headless`, so
/// that a test can hold it to what the window writes (N-8).
#[derive(Clone, Debug, Default)]
pub struct Headless {
    /// The project's folder or its document.
    pub project: PathBuf,
    /// A preset of the project's, the global ones or the built-in ones; none is "Master".
    pub preset: Option<String>,
    /// In place of the preset's sources (and its single cells), when not empty.
    pub sources: Vec<SourceSpec>,
    /// In place of the preset's ranges (and its single cells), when not empty.
    pub ranges: Vec<RangeSpec>,
    pub format: Option<Format>,
    pub bits: Option<Depth>,
    /// An MP3's bitrate, kbps.
    pub bitrate: Option<u32>,
    /// `Some(None)`: the project's rate.
    pub rate: Option<Option<u32>>,
    pub dither: Option<bool>,
    /// `Some(None)`: from the fx.
    pub tail: Option<Option<f64>>,
    pub through_master: bool,
    /// Whether stems keep their fx, over the preset's.
    pub stem_fx: Option<bool>,
    /// How the files are normalized, over the preset's.
    pub normalize: Option<moody_engine::render::Normalize>,
    /// Whether each file is normalized on its own, not the stems as a set, over the preset's.
    pub normalize_each: Option<bool>,
    pub mono: bool,
    /// Whether MIDI tracks write a `.mid` too, or alone (N-6), over the preset's.
    pub midi: Option<MidiFiles>,
    pub pattern: Option<String>,
    /// Where the files go, in place of the settings' folder.
    pub out: Option<PathBuf>,
    /// A missing plug-in or audio file fails the render instead of rendering dry or silent.
    pub strict: bool,
    pub plugin_dirs: Vec<PathBuf>,
    /// The plug-in scan's cache.
    pub cache_dir: PathBuf,
    /// Moody's config folder, where the global presets are.
    pub config_dir: PathBuf,
    /// Where the plug-ins are made: `moody render` makes them as the app does
    /// (`Hosting::from_env`).
    pub hosting: crate::Hosting,
    /// How long each plug-in holds its memory still before the render starts; none is
    /// `RenderPlugins::SETTLE`.
    pub settle: Option<Duration>,
}

/// Renders as `moody render` does, with no window and no audio device: the project as the
/// window would open it (what a crash journal holds goes in, in memory only), the preset
/// and the overrides, its audio, frozen files and plug-ins, every file in turn. `say` hears
/// what a person at a terminal should: the plan, progress, missing plug-ins. Returns how
/// each file ended (the cells that could not even start first), or why it could not start.
pub fn headless(ask: &Headless, say: &mut dyn FnMut(&str)) -> Result<Vec<FileResult>, String> {
    let (store, mut project) = Store::open(&ask.project).map_err(|e| e.to_string())?;
    // As the window opens it: what a crash left in the journal, or what a running Moody
    // has changed and not saved yet, is in the journal. It is only read here.
    match Journal::recover(&store, &mut project) {
        Ok(0) => {}
        Ok(n) => say(&format!("with {n} change{} from the journal, not saved yet", plural(n))),
        Err(e) => say(&format!("the journal cannot be read ({e}): rendering the saved document")),
    }

    // The preset, then what the command line says over it.
    let dirs = [(global_presets_dir(&ask.config_dir), Place::Global), (project_presets_dir(store.dir()), Place::Project)];
    let (presets, problems) = presets_in(&dirs.iter().map(|(d, p)| (d.as_path(), *p)).collect::<Vec<_>>());
    let mut preset = match &ask.preset {
        Some(name) => {
            let found = presets.into_iter().find(|p| p.name.eq_ignore_ascii_case(name.trim()));
            found.ok_or_else(|| {
                let more = problems.iter().map(|p| format!("\n  {p}")).collect::<String>();
                format!("there is no preset \"{name}\"{more}")
            })?
        }
        None => {
            let mut master = Preset::builtins().remove(0);
            master.name = "the command line".into();
            master
        }
    };
    if !ask.sources.is_empty() {
        preset.sources = ask.sources.clone();
        preset.cells.clear();
    }
    if !ask.ranges.is_empty() {
        preset.ranges = ask.ranges.clone();
        preset.cells.clear();
    }
    let settings = &mut preset.settings;
    if let Some(format) = ask.format {
        settings.format = format;
    }
    if let Some(bits) = ask.bits {
        settings.depth = bits;
    }
    if let Some(bitrate) = ask.bitrate {
        settings.bitrate = bitrate;
    }
    if !settings.format.holds(settings.depth) {
        return Err(format!("{} cannot hold {}", settings.format.title(), settings.depth.title()));
    }
    if let Some(rate) = ask.rate {
        settings.rate = rate;
    }
    if ask.dither.is_some() {
        settings.dither = ask.dither;
    }
    if let Some(tail) = ask.tail {
        settings.tail = tail;
    }
    settings.through_master |= ask.through_master;
    if let Some(on) = ask.stem_fx {
        settings.stem_fx = on;
    }
    if let Some(normalize) = ask.normalize {
        settings.normalize = normalize;
    }
    if let Some(each) = ask.normalize_each {
        settings.normalize_each = each;
    }
    if ask.mono {
        settings.channels = Channels::Mono;
    }
    if let Some(pattern) = &ask.pattern {
        settings.pattern = pattern.clone();
    }
    if let Some(midi) = ask.midi {
        settings.midi = midi;
    }
    let folder = ask.out.clone().unwrap_or_else(|| output_dir(settings, store.dir()));

    // The audio, as the window reads it.
    let mut media = Media::new();
    let audio = moody_engine::AudioCache::new(&ask.cache_dir);
    for source in &project.sources {
        match audio.open(&store.resolve(&source.path), &source.hash, moody_engine::own_source(&source.path)) {
            Ok(audio) => media.insert(source.id, audio),
            Err(e) if ask.strict => return Err(e.to_string()),
            Err(e) => say(&format!("{e}: it renders as silence")),
        }
    }
    // Frozen tracks play their files; one whose file is lost or stale plays live.
    let live = moody_engine::freeze::load(&project, &store.freeze_dir(), &mut media);
    for (track, why) in &live {
        let name = project.track(*track).map(|t| t.props.name.clone()).unwrap_or_default();
        say(&format!("“{name}” is frozen, but {why}: it renders live"));
    }
    let live: Vec<_> = live.into_iter().map(|(t, _)| t).collect();
    let heard = moody_engine::freeze::heard(&project, &live).into_owned();

    let name = store.name();
    let date = today();
    let scope = Scope { project: &heard, selection: None, name: &name, date: &date, rate: project_rate(&heard) };
    let cells = preset.cells_in(&scope)?;
    let (job, refused) = prepare(&scope, preset.settings.clone(), &cells, &folder, heard.clone(), media);
    for file in job.files.iter().filter(|f| f.note.is_some()) {
        say(&format!("{}: {}", file.name, file.note.as_deref().unwrap_or_default()));
    }
    let mut results = Vec::new();
    for ((source, range), why) in refused {
        let what =
            format!("{} over {}", scope.source_name(source).unwrap_or_default(), scope.range_name(range).unwrap_or_default());
        say(&format!("not rendered: {what}: {why}"));
        results.push(FileResult::not_written(what, PathBuf::new(), Outcome::Failed(why)));
    }

    // The plug-ins, from the scan's cache; scanned again first when it lacks one the
    // project uses.
    let plugin_dirs = if ask.plugin_dirs.is_empty() { crate::default_dirs() } else { ask.plugin_dirs.clone() };
    let mut plugins = Plugins::new(ScanConfig::new(plugin_dirs, ask.cache_dir.clone()));
    plugins.set_hosting(ask.hosting.clone());
    if let Some(settle) = ask.settle {
        plugins.set_render_settle(settle);
    }
    // A frozen track plays its file: its plug-ins are not needed.
    let tracks = heard.tracks_flat();
    let live = tracks.iter().filter(|(t, _)| t.props.freeze.is_none());
    let slots: Vec<FxSlot> = live.flat_map(|(t, _)| t.props.fx.clone()).chain(heard.props.master.fx.clone()).collect();
    let unknown = slots.iter().filter(|slot| !slot.bypass).any(|slot| match &slot.kind {
        FxKind::Plugin { .. } => plugins.why_missing(slot).is_some(),
        FxKind::Builtin { .. } => false,
    });
    if unknown {
        say("scanning plug-ins…");
        plugins.wait_for_scan();
    }

    let s = &job.settings;
    let count = job.files.len();
    say(&format!(
        "rendering {count} file{} with {}: {} {} at {} Hz into {}",
        plural(count),
        preset.name,
        match s.format {
            Format::Mp3 => format!("{} kbps", s.bitrate),
            _ => s.depth_for_format().title().to_string(),
        },
        s.format.title(),
        job.rate,
        folder.display()
    ));
    let mut task = RenderTask::start(&plugins, job, ask.strict);
    let (mut told, mut said) = (0, 0);
    loop {
        task.tick(true);
        for why in &task.missing()[told..] {
            say(why);
        }
        told = task.missing().len();
        if task.is_done() {
            break;
        }
        let percent = (task.fraction() * 100.0) as usize / 10 * 10;
        if percent > said {
            say(&format!("{percent}%"));
            said = percent;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    if let Some((speed, elapsed)) = task.speed() {
        say(&format!("rendered in {:.1} s: {speed:.1}× real time", elapsed.as_secs_f64()));
    }
    results.extend(task.results().iter().flatten().cloned());
    Ok(results)
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_helper_has_settled_once_its_memory_has_held_still_for_the_quiet_time_and_not_while_it_grows() {
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);
        let mut settle = Settle::new(1, Duration::from_millis(250), t0);
        // Loading: 20 MB every 25 ms for half a second.
        for (n, ms) in (0..=500).step_by(25).enumerate() {
            assert_eq!(settle.heard(Some((100 + n as u64 * 20) << 20), at(ms)), Settled::No, "at {ms} ms");
        }
        // Done at 500 ms; a drift of a megabyte is no loading.
        let held = (100 + 20 * 20) << 20;
        assert_eq!(settle.heard(Some(held + (1 << 20)), at(700)), Settled::No);
        assert_eq!(settle.heard(Some(held), at(749)), Settled::No);
        assert_eq!(settle.heard(Some(held), at(750)), Settled::Yes);
        assert!(!settle.due(at(760)) && settle.due(at(775)), "read every 25 ms");
    }

    #[test]
    fn a_helper_that_goes_on_growing_is_waited_for_no_longer_than_the_limit_and_one_that_is_gone_not_at_all() {
        let t0 = Instant::now();
        let mut settle = Settle::new(1, Duration::from_millis(250), t0);
        let mut footprint = 0u64;
        let mut now = t0;
        while now - t0 < Settle::LIMIT {
            footprint += 4 << 20;
            assert_eq!(settle.heard(Some(footprint), now), Settled::No);
            now += Duration::from_millis(100);
        }
        assert_eq!(settle.heard(Some(footprint + (4 << 20)), now), Settled::Late);
        assert_eq!(Settle::new(1, Duration::from_secs(1), t0).heard(None, t0), Settled::Yes);
    }
}
