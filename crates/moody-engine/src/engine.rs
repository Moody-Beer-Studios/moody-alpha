//! The engine as the app sees it: give it the project, tell it to play, and call `tick`
//! regularly. It opens the devices chosen (`Choice`), or the system's defaults, and when
//! the device or its rate changes it rebuilds for the new rate with the transport where it
//! was (E-2). Real devices are handled on a thread of their own (`devices`), so nothing
//! here waits on one: an open is asked for, and `tick` reports how it went. Or it runs on
//! the simulated devices (`sim`), which never touch a real one and answer at once.

use crate::Error;
use crate::ahead::Anticipation;
use crate::auto::Touches;
use crate::capture::{CAPTURE_SECS, CaptureSpec, Captured};
use crate::device::{Load, Stats};
use crate::devices::{Choice, DeviceInfo, DeviceList, DeviceThread, Done, Job, MakeFeed, pick};
use crate::media::Media;
use crate::monitor::{self, Monitor};
use crate::plan::Room;
use crate::plan::{KernelCache, Meters, Plan, RecordMute, compile_metered};
use crate::pool::{Pool, Threads};
use crate::processor::{Cmd, Control, Listen, Processor, Scratch};
use crate::rack::{FxFactory, Lend, Rack};
use crate::recorder::{LiveTake, Recorder, Take, TakeSpec};
use crate::sim::{self, Drive, SimDevice, SimSpec};
use moody_dsp::fx::Fx;
use moody_dsp::resample::Quality;
use moody_model::{FxId, FxSlot, LaneId, Project, TrackId};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// What the audio thread spent between two readings (`Engine::take_costs`), in seconds:
/// on each track of the project, in the order of the track tree, and on the master's fx,
/// against the seconds of sound it mixed. A share over 1 is more than real time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Costs {
    pub tracks: Vec<(TrackId, f64)>,
    pub master: f64,
    pub mixed: f64,
}

/// Something `tick` noticed.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A real device is being opened, off the window's thread; `Opened` or `Failed` follows.
    Opening,
    /// A stream is running on this device.
    Opened { device: String, rate: u32, channels: u16 },
    /// The device or its rate changed, or the stream died; the engine is reopening. The
    /// transport has been paused where the audio stopped, and stays paused once a device
    /// is back: nothing plays by itself on a reconnect (E-7).
    Changed,
    /// Opening failed; the engine keeps trying once a second.
    Failed(String),
    /// The input device went away; a recording in progress has stopped getting audio. The
    /// engine tries to open an input again once a second until `close_input`.
    InputLost,
    /// An input that was lost, or could not be opened, is open again.
    InputOpened { device: String, rate: u32, channels: u16 },
    /// A real input could not be opened; the engine keeps trying once a second.
    InputFailed(String),
    /// The audio callback panicked and has played silence since; said once.
    Broken,
}

/// What the device thread has said and is doing, for real devices.
struct Real {
    thread: DeviceThread,
    list: Option<DeviceList>,
    /// Lists asked for and not yet come.
    lists_asked: usize,
    /// An open, or an input, waiting for a list to choose from.
    open_waiting: bool,
    input_waiting: bool,
    /// The output being started, by the number of its start; answers to older ones are
    /// stale.
    starting: Option<String>,
    start: u64,
    input_pending: bool,
    input_start: u64,
    input_lost: Option<Arc<AtomicBool>>,
    /// The rate of the plan the processor holds on the thread, once it has gone there.
    rate: Option<f64>,
    /// A list has shown the device in use gone, or another one to use in its place.
    changed: bool,
    /// The document changed while the output was being started: the plan it starts with
    /// is older, and the new one is compiled once it runs.
    behind: bool,
}

impl Real {
    fn ask_list(&mut self) {
        if self.lists_asked == 0 {
            self.lists_asked += 1;
            self.thread.send(Job::List);
        }
    }
}

struct Doc {
    project: Project,
    media: Media,
}

pub struct Engine {
    /// The system's devices, through their thread; `None` on the simulated devices, which
    /// must not touch them.
    real: Option<Real>,
    sim: Option<SimDevice>,
    control: Control,
    /// The processor while no stream is running; otherwise the stream has it. With real
    /// devices it goes to their thread at the first open and stays there.
    parked: Option<Processor>,
    /// The output that runs: its device, rate and channels.
    out: Option<(String, u32, u16)>,
    /// The workgroup the running output's IO thread is in, where the system has them.
    workgroup: Option<crate::Workgroup>,
    /// The channels the plans are compiled for: the output's that runs, or ran last.
    channels: Option<u16>,
    stats: Arc<Stats>,
    doc: Option<Doc>,
    /// The lane that is heard alone, if one is.
    audition: Option<LaneId>,
    /// Tracks being recorded over, silent there; never part of the document.
    record_mute: Vec<RecordMute>,
    /// Tracks that hear the input (R-8); never part of the document or a render.
    monitors: Vec<Monitor>,
    kernels: KernelCache,
    meters: Meters,
    /// The values the window holds automation lanes at while a control is moved (X-7).
    touches: Touches,
    /// The fx instances and delay lines the plans share, so that an edit resets none.
    rack: Rack,
    /// What the audio thread has buffers for.
    room: Room,
    /// The threads that mix with the device's, and how many there are to be.
    pool: Option<Pool>,
    threads: Threads,
    stop_mode: crate::ahead::StopMode,
    /// The horizon it started with: `MOODY_ANTICIPATE_MS`, or the device's default.
    own_anticipate: u32,
    choice: Choice,
    /// The chosen output and input that failed to open, passed over until the choice
    /// changes or they go away and come back.
    refused: Option<String>,
    refused_input: Option<String>,
    /// Why the output, and the input, are not the ones chosen, while they are not.
    fallback: Option<String>,
    input_fallback: Option<String>,
    /// The monitor section (X-8).
    listen: Listen,
    last_poll: Instant,
    /// `Event::Broken` has been said.
    told_broken: bool,
    retry_at: Option<Instant>,
    /// Whether a stream is wanted: set by `open`, cleared by `close`.
    wanted: bool,
    /// The recording worker, started when an input is first opened.
    recorder: Option<Arc<Recorder>>,
    /// The real input that is open: its device, rate and channels.
    input: Option<(String, u32, u16)>,
    /// Whether an input is wanted: set by `open_input`, cleared by `close_input`. While
    /// it is wanted and not open, `tick` tries again once a second.
    input_wanted: bool,
    input_retry_at: Option<Instant>,
    recording: bool,
    round_trip: Option<f64>,
    /// How long, and which tracks' input, capture keeps (R-7).
    capture: (f64, Vec<CaptureSpec>),
    /// Where the window's playhead is, last sent.
    playhead: Option<f64>,
    /// The MIDI ports, recording and capture (`midi_io.rs`).
    midi: crate::midi_io::MidiIo,
    midi_polled: Instant,
    /// Has what plays next of the mapped sources in memory (`reader.rs`).
    reader: crate::reader::Reader,
    /// The tracks rendered ahead of the device (`ahead.rs`), and what the renderer has
    /// buffers for.
    ahead: Anticipation,
    ahead_room: Room,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine {
    /// An engine with no device open yet. Commands sent now take effect once `open` succeeds.
    /// The devices are listed at once, on their thread.
    pub fn new() -> Self {
        Self::on(DeviceThread::spawn().ok())
    }

    fn on(thread: Option<DeviceThread>) -> Self {
        let real = thread.map(|thread| Real {
            thread,
            list: None,
            lists_asked: 0,
            open_waiting: false,
            input_waiting: false,
            starting: None,
            start: 0,
            input_pending: false,
            input_start: 0,
            input_lost: None,
            rate: None,
            changed: false,
            behind: false,
        });
        let mut engine = Self::with(real, None);
        if let Some(real) = &mut engine.real {
            real.ask_list();
        }
        engine
    }

    /// An engine on the simulated device pair (`sim`) instead of the system's. `open` and
    /// `open_input` start it as they would a real one; no real device is ever opened.
    pub fn simulated(drive: Drive) -> Self {
        let stats = Arc::new(Stats::default());
        let mut engine = Self::with(None, Some(SimDevice::new(drive, stats.clone())));
        engine.stats = stats;
        engine
    }

    /// As `simulated`, standing for these devices, the first the system's default.
    pub fn simulated_with(drive: Drive, devices: Vec<SimSpec>) -> Self {
        let mut engine = Self::simulated(drive);
        if let Some(sim) = &mut engine.sim {
            sim.specs = devices;
        }
        engine
    }

    fn with(real: Option<Real>, sim: Option<SimDevice>) -> Self {
        let (mut processor, mut control) = Processor::new(Arc::new(Plan::empty(48_000.0)));
        // What a device plays starts and stops without a click; a render stays exact.
        processor.soften();
        let threads = Threads::default();
        let pool = Pool::new(threads);
        processor.set_pool(pool.as_ref().map(Pool::workers));
        let mut midi = crate::midi_io::MidiIo::new(sim.as_ref().map(|s| s.midi.clone()));
        midi.set_heard(control.heard.take());
        midi.set_out(control.midi_out.take());
        // A device stepped by hand has no clock for a thread to keep ahead of.
        let by_hand = sim.as_ref().is_some_and(|s| s.drive() == Drive::Stepped);
        let reader = crate::reader::Reader::new(control.shared.clone(), by_hand);
        processor.consume();
        // Off on the simulated device unless asked for: its tests hear edits at once.
        let ms = Anticipation::from_env(if sim.is_some() { 0 } else { crate::ahead::DEFAULT_MS });
        let mut ahead = Anticipation::new(ms);
        if ms > 0 {
            ahead.start(Arc::new(Plan::empty(48_000.0)), by_hand, threads);
        }
        Self {
            real,
            sim,
            control,
            parked: Some(processor),
            out: None,
            workgroup: None,
            channels: None,
            stats: Arc::new(Stats::default()),
            doc: None,
            audition: None,
            record_mute: Vec::new(),
            monitors: Vec::new(),
            kernels: KernelCache::default(),
            meters: Meters::default(),
            touches: Touches::default(),
            rack: Rack::default(),
            room: Room::default(),
            pool,
            threads,
            stop_mode: Default::default(),
            own_anticipate: ms,
            choice: Choice::default(),
            refused: None,
            refused_input: None,
            fallback: None,
            input_fallback: None,
            listen: Listen::default(),
            last_poll: Instant::now(),
            told_broken: false,
            retry_at: None,
            wanted: false,
            recorder: None,
            input: None,
            input_wanted: false,
            input_retry_at: None,
            recording: false,
            round_trip: None,
            capture: (CAPTURE_SECS, Vec::new()),
            playhead: None,
            midi,
            midi_polled: Instant::now(),
            reader,
            ahead,
            ahead_room: Room::default(),
        }
    }

    fn compile(&mut self, rate: f64) -> Arc<Plan> {
        let plan = self.compile_plan(rate);
        let ahead = plan.tracks.iter().zip(&plan.graph.ahead).filter(|(_, a)| **a);
        self.ahead.eligible = ahead.map(|(t, _)| t.id).collect();
        self.hand_renderer(&plan);
        // What the plan reads is in memory before it plays: while it plays, a moment's
        // wait here is better than the audio thread waiting for the disk (B-5).
        self.reader.set_spans(crate::reader::spans(&plan));
        self.reader.read(None, self.control.shared.playing());
        plan
    }

    fn compile_plan(&mut self, rate: f64) -> Arc<Plan> {
        if let Some(doc) = &self.doc {
            self.kernels.let_go_of_gone(&doc.project);
        }
        Arc::new(match &self.doc {
            Some(doc) => compile_metered(
                &doc.project,
                &doc.media,
                rate,
                Quality::Realtime,
                &mut self.kernels,
                self.audition,
                &self.record_mute,
                &self.monitors,
                &mut self.meters,
                &mut self.touches,
                &mut self.rack,
                self.channels,
                &[],
            ),
            None => Plan::empty(rate),
        })
    }

    /// Hands `plan` to the renderer, with room for it first, before the device's processor
    /// has it: what the renderer lets go of, the plans it saw have tuned.
    fn hand_renderer(&mut self, plan: &Arc<Plan>) {
        if !self.ahead.on() {
            return;
        }
        if !self.ahead_room.fits(plan.room()) {
            let room = self.ahead_room.grown(plan.room());
            if self.ahead.send(Cmd::Scratch(Box::new(Scratch::new(room)))) {
                self.ahead_room = room;
            }
        }
        self.ahead.send(Cmd::Plan(plan.clone()));
        self.ahead.pump();
    }

    /// How far ahead of the device the tracks that nothing live reaches are rendered,
    /// milliseconds; 0 when they are not (`ahead.rs`).
    pub fn anticipate(&self) -> u32 {
        if self.ahead.on() { self.ahead.ms } else { 0 }
    }

    /// The horizon it started with, `MOODY_ANTICIPATE_MS` or the default for its device: 0
    /// on the simulated device, `RENDER_AHEAD_MS` on a real one.
    pub fn own_anticipate(&self) -> u32 {
        self.own_anticipate
    }

    /// Renders ahead by `ms` from the next start on; 0 plays every track live.
    pub fn set_anticipate(&mut self, ms: u32) {
        match ms {
            0 => {
                if self.ahead.on() {
                    self.control.send(Cmd::Ahead(None));
                    self.ahead.end();
                }
            }
            ms => {
                self.ahead.ms = ms;
                if !self.ahead.on() {
                    self.ahead_room = Room::default();
                    self.ahead.start(Arc::new(Plan::empty(48_000.0)), self.stepped(), self.threads);
                    self.recompile();
                }
            }
        }
        self.ahead.ms = ms;
    }

    /// What a stop does to the tracks rendered ahead.
    pub fn stop_mode(&self) -> crate::ahead::StopMode {
        self.stop_mode
    }

    /// Stops at once from now on, the tails of the fx rendered ahead cut, or lets them ring
    /// out from where the renderer has got to, the stop heard up to the horizon late.
    pub fn set_stop_mode(&mut self, mode: crate::ahead::StopMode) {
        self.stop_mode = mode;
        match self.parked.as_mut() {
            Some(processor) => processor.set_stop_mode(mode),
            None => _ = self.control.send(Cmd::StopMode(mode)),
        }
    }

    /// The tracks whose fx's editors are open: they answer at once, so they are live (a
    /// track rendered ahead goes live within the horizon) and stay so at the next start.
    pub fn set_live_tracks(&mut self, tracks: Vec<TrackId>) {
        self.ahead.set_live(tracks);
    }

    /// Tests: the renderer gets no time from now on, or gets it again.
    #[doc(hidden)]
    pub fn starve_ahead(&mut self, starve: bool) {
        self.ahead.set_starve(starve);
    }

    /// Compiles for the running stream, if there is one, and hands the plan over, with
    /// room for its buses first when the audio thread has too little. Whether it compiled.
    fn recompile(&mut self) -> bool {
        let Some(rate) = self.rate() else {
            // A project opened while the device starts would otherwise never be heard:
            // the stream would play the plan it was started with until the next edit.
            if let Some(real) = self.real.as_mut().filter(|r| r.starting.is_some()) {
                real.behind = true;
            }
            return false;
        };
        let plan = self.compile(rate as f64);
        if !self.room.fits(plan.room()) {
            let room = self.room.grown(plan.room());
            if self.control.send(Cmd::Scratch(Box::new(Scratch::new(room)))) {
                self.room = room;
            }
        }
        self.control.send(Cmd::Plan(plan));
        true
    }

    /// The threads that mix, the device's own among them (`MOODY_AUDIO_THREADS`, or as many
    /// as the machine has fast cores).
    pub fn threads(&self) -> Threads {
        self.threads
    }

    /// Mixes with `threads` from now on. One is every track on the device's thread, as
    /// before there were more.
    pub fn set_threads(&mut self, threads: Threads) {
        let threads = Threads { count: threads.count.max(1), ..threads };
        if threads.count != self.threads.count {
            let pool = Pool::new(threads);
            if let Some(pool) = &pool {
                pool.set_device(self.device_workgroup(), self.period());
            }
            let workers = pool.as_ref().map(Pool::workers);
            match self.parked.as_mut() {
                Some(processor) => processor.set_pool(workers),
                None => _ = self.control.send(Cmd::Pool(workers)),
            }
            // The old workers end once out of the block they may be in.
            self.pool = pool;
        } else if let Some(pool) = &self.pool {
            pool.set_parallel_from(threads.parallel_from);
        }
        self.threads = threads;
    }

    /// How many tracks the threads besides the device's have mixed so far.
    pub fn tracks_helped(&self) -> u64 {
        self.pool.as_ref().map_or(0, Pool::helped)
    }

    /// How long a buffer of the running device lasts, or 0 when none runs.
    fn period(&self) -> f64 {
        let rate = self.out.as_ref().map_or(0, |o| o.1);
        match rate {
            0 => 0.0,
            rate => self.choice.buffer.map_or(512.0, |b| b as f64) / rate as f64,
        }
    }

    /// Makes fx with `factory` from now on (the built-ins are the default). Every
    /// instance is made again.
    pub fn set_fx_factory(&mut self, factory: FxFactory) {
        self.rack.set_factory(factory);
        self.recompile();
    }

    /// Plans the stretch of a warped item on a thread of its own from now on, so that a
    /// compile never waits for one: until its plan is in, an item plays the one it had, or
    /// nothing, and `tick` compiles again once it is. For the window; a render, and a test
    /// that hears a warped item at once, plan where they compile.
    pub fn plan_in_background(&mut self) {
        self.kernels.plan_in_background();
    }

    /// Whether a stretch is being planned (`plan_in_background`): `tick` should be called
    /// again soon, to play it.
    pub fn planning(&self) -> bool {
        self.kernels.planning()
    }

    /// Compiles again, as `set_project` does: for fx that could not be made before and
    /// may be now (a plug-in a scan has just found, or one that has loaded). Whether it
    /// compiled, which it does while a stream runs: then every fx of the plan was asked for.
    pub fn rebuild(&mut self) -> bool {
        self.recompile()
    }

    /// Lets go of the instance of `id`, so that the next compile (`rebuild`) asks the factory
    /// for a new one, as it does for a slot that is new: for a plug-in whose instance is no
    /// longer what it was (the helper process that hosted it died, and another has it
    /// loaded). The old instance plays on in the plan that holds it until the new plan is
    /// in, and is dropped off the audio thread like any other.
    pub fn forget_fx(&mut self, id: FxId) {
        self.rack.forget(id);
    }

    /// Prepares the instance of `id` again, for a plug-in that asked to be restarted or
    /// whose latency changed. The audio thread must not be inside it meanwhile, so it is
    /// first left out of the plan (its slot passes its input through) and prepared only
    /// once the audio thread has given back every plan that held it; then it goes back
    /// in with the latency it reports now. Call it until it returns true: each call
    /// takes what the audio thread gave back.
    pub fn restart_fx(&mut self, id: FxId) -> bool {
        self.control.collect_garbage();
        self.ahead.pump();
        self.ahead.collect_garbage();
        let held = self.rack.holding(id);
        if self.rack.restart(id) {
            if held {
                self.install();
            }
            return true;
        }
        if held {
            return false;
        }
        self.install();
        // With no stream running, the plan that held it is already gone.
        self.restart_fx(id)
    }

    /// Lends the instance of `id` to a render (`Rack::lend`): it leaves the plan (its slot
    /// passes its input through) and is handed over once the audio thread has given back
    /// every plan that held it. Call it until it gives `Lent` or `Absent`: each call takes what
    /// the audio thread gave back. Nothing plays it until `return_fx`.
    pub fn lend_fx(&mut self, id: FxId) -> Lend {
        self.control.collect_garbage();
        self.ahead.pump();
        self.ahead.collect_garbage();
        let asked = self.rack.lending_of(id);
        match self.rack.lend(id) {
            Lend::Waiting if !asked => {
                self.install();
                // With no stream running, the plan that held it is already gone.
                self.rack.lend(id)
            }
            lend => lend,
        }
    }

    /// Takes back what `lend_fx` lent, prepared again at the engine's rate, or with `None`
    /// lets go of a lend not handed over yet; it plays again from the plan compiled now.
    /// False when its slot has gone or has another instance by now: `fx` is dropped here.
    pub fn return_fx(&mut self, id: FxId, fx: Option<Box<dyn Fx>>) -> bool {
        let back = self.rack.give_back(id, fx);
        self.install();
        back
    }

    /// Whether an instance is lent to a render, or waits to be: nothing should play then,
    /// as its slot would be heard without it.
    pub fn lending(&self) -> bool {
        self.rack.lending()
    }

    /// Compiles and puts the plan where it plays: sent to the running stream, or into
    /// the parked processor at its rate when the rack has made fx for that rate (on the
    /// device thread, when the processor is there).
    fn install(&mut self) {
        if self.rate().is_some() {
            self.recompile();
            return;
        }
        let parked = self.parked.as_ref().map(Processor::rate).or(self.real.as_ref().and_then(|r| r.rate));
        let Some(rate) = parked.filter(|r| self.doc.is_some() && self.rack.rate() == *r) else {
            return;
        };
        let plan = self.compile(rate);
        match (&mut self.parked, &self.real) {
            (Some(processor), _) => processor.reconfigure(plan),
            (None, Some(real)) => real.thread.send(Job::Reconfigure(plan)),
            (None, None) => {}
        }
    }

    /// Opens the output chosen (the default when none is, or when it is not there or
    /// fails to open) and starts the stream. A real device opens on its thread: this
    /// answers `Opening`, and `tick` says how it went.
    pub fn open(&mut self) -> Result<Event, Error> {
        self.shut(false);
        self.wanted = true;
        if self.sim.is_some() {
            return self.open_sim();
        }
        let Some(real) = &mut self.real else { return Err(Error("there is no audio host".into())) };
        let Some(list) = &real.list else {
            real.open_waiting = true;
            real.ask_list();
            return Ok(Event::Opening);
        };
        let (info, why) = pick(&list.outputs, self.choice.output.as_deref(), self.refused.as_deref())
            .map(|(info, why)| (info.clone(), why))
            .ok_or_else(|| Error("there is no output device".into()))?;
        let rate = rate_for(&info, self.choice.rate)?;
        self.fallback = why;
        self.channels = Some(info.channels);
        let plan = self.compile(rate as f64);
        self.room = self.room.max(plan.room());
        let Some(real) = &mut self.real else { unreachable!("checked above") };
        real.start += 1;
        real.starting = Some(info.name.clone());
        real.behind = false;
        real.rate = Some(rate as f64);
        let processor = self.parked.take();
        let (buffer, stats) = (self.choice.buffer, self.stats.clone());
        real.thread.send(Job::Start { name: info.name, rate, buffer, plan, processor, stats, start: real.start });
        Ok(Event::Opening)
    }

    fn open_sim(&mut self) -> Result<Event, Error> {
        let Some(sim) = &self.sim else { return Err(Error("there is no simulated device".into())) };
        if !sim.plugged().0 {
            return Err(Error("the simulated device is unplugged".into()));
        }
        if let Some(rate) = self.choice.rate.filter(|r| *r != sim::RATE) {
            return Err(Error(format!("the simulated device offers only {} Hz, not {rate}", sim::RATE)));
        }
        let list = sim.list();
        let wanted = self.choice.output.clone();
        let mut avoid = self.refused.clone();
        let (spec, why) = loop {
            let (info, why) = pick(&list.outputs, wanted.as_deref(), avoid.as_deref())
                .ok_or_else(|| Error("there is no output device".into()))?;
            let spec = sim.specs.iter().find(|s| s.name == info.name).cloned().expect("a listed device has its spec");
            if spec.opens {
                break (spec, why);
            }
            // A chosen device that fails gives way to the default, once.
            if avoid.as_deref() == Some(spec.name.as_str()) || wanted.as_deref() != Some(spec.name.as_str()) {
                return Err(Error(format!("{} could not be opened", spec.name)));
            }
            avoid = Some(spec.name.clone());
        };
        self.refused = avoid;
        self.fallback = why;
        self.channels = Some(spec.outputs);
        let plan = self.compile(sim::RATE as f64);
        let Some(mut processor) = self.parked.take() else {
            return Err(Error("the processor did not come back from the audio thread".into()));
        };
        processor.reconfigure(plan);
        processor.prime();
        self.room = processor.room();
        self.stats.reset();
        let buffer = self.choice.buffer.map_or(sim::BUFFER, |b| b as usize);
        let out = (spec.name.clone(), sim::RATE, spec.outputs);
        if let Some(sim) = &mut self.sim {
            sim.start(processor, buffer, spec);
            // One that stands in for a device has a workgroup to hand on as a device's.
            self.workgroup = sim.workgroup();
        }
        self.out = Some(out.clone());
        if let Some(pool) = self.pool.as_ref().filter(|_| self.like_a_device()) {
            pool.set_device(self.device_workgroup(), self.period());
        }
        self.retry_at = None;
        Ok(Event::Opened { device: out.0, rate: out.1, channels: out.2 })
    }

    /// Whether an output stream is running.
    fn running(&self) -> bool {
        match &self.sim {
            Some(sim) => sim.running(),
            None => self.out.is_some(),
        }
    }

    /// Whether a real output is being opened, or waits for the list to open from.
    pub fn opening(&self) -> bool {
        self.real.as_ref().is_some_and(|r| r.starting.is_some() || r.open_waiting)
    }

    /// The simulated device, stepped by hand: runs `secs` of output and input on this
    /// thread, rounded to whole frames, and waits until the recorder has taken in what the
    /// input gave. Does nothing on a real device, on a simulated one that runs in real
    /// time, or while the output is closed.
    pub fn advance(&mut self, secs: f64) {
        self.step(secs, None);
    }

    /// As `advance`, and returns what the output played meanwhile: interleaved stereo at
    /// the simulated rate, nothing for the stretches it was unplugged or closed.
    pub fn advance_heard(&mut self, secs: f64) -> Vec<f32> {
        let mut heard = Vec::new();
        self.step(secs, Some(&mut heard));
        heard
    }

    /// As `advance_heard`, with every output of the device, interleaved (`channels`).
    pub fn advance_heard_all(&mut self, secs: f64) -> Vec<f32> {
        let mut heard = Vec::new();
        self.step_all(secs, Some(&mut heard), true);
        heard
    }

    fn step(&mut self, secs: f64, heard: Option<&mut Vec<f32>>) {
        self.step_all(secs, heard, false);
    }

    fn step_all(&mut self, secs: f64, mut heard: Option<&mut Vec<f32>>, all: bool) {
        let Some(sim) = self.sim.as_mut().filter(|s| s.drive() == Drive::Stepped) else { return };
        let mut left = (secs.max(0.0) * sim::RATE as f64).round() as u64;
        // The recorder's rings hold two seconds; empty them well before that.
        let slice = sim::RATE as u64 / 4;
        while left > 0 {
            let n = left.min(slice);
            self.reader.pump();
            sim.advance(n, heard.as_deref_mut(), all);
            left -= n;
            self.midi.pump();
            if let Some(recorder) = &self.recorder {
                recorder.pump();
            }
        }
    }

    /// Pulls the plug on the simulated device, as a device error would on a real one:
    /// `tick` then reports the input lost and the output changed, and keeps failing to
    /// open them until `sim_plug` (E-7).
    pub fn sim_unplug(&mut self) {
        if let Some(sim) = &mut self.sim {
            sim.unplug(true, true);
        }
    }

    /// Pulls the plug on the simulated input alone; the output plays on.
    pub fn sim_unplug_input(&mut self) {
        if let Some(sim) = &mut self.sim {
            sim.unplug(false, true);
        }
    }

    /// Plugs the simulated device back in: `tick` opens what is wanted again.
    pub fn sim_plug(&mut self) {
        if let Some(sim) = &mut self.sim {
            sim.plug();
        }
    }

    /// Takes the simulated device `name` away, as a cable pulled: `tick` then reports what
    /// was in use on it lost, and opens the default in its place.
    pub fn sim_remove(&mut self, name: &str) -> bool {
        self.sim.as_mut().is_some_and(|sim| sim.remove(name))
    }

    /// Counts a dropout on the simulated device, which has none of its own: for what the
    /// window says of them.
    pub fn sim_xrun(&mut self) {
        if self.sim.is_some() {
            self.stats.xrun();
        }
    }

    /// Makes the simulated devices these, the first the system's default.
    pub fn sim_set_devices(&mut self, devices: Vec<SimSpec>) {
        if let Some(sim) = &mut self.sim {
            sim.specs = devices;
        }
    }

    /// Plugs in a simulated device, or brings one back.
    pub fn sim_add(&mut self, device: SimSpec) {
        if let Some(sim) = &mut self.sim {
            sim.add(device);
        }
    }

    /// Whether the simulated device is unplugged, wholly or its input.
    pub fn sim_unplugged(&self) -> bool {
        self.sim.as_ref().is_some_and(|s| s.plugged() != (true, true))
    }

    /// Whether the engine runs on the simulated device.
    pub fn simulating(&self) -> bool {
        self.sim.is_some()
    }

    /// Whether the device runs only when `advance` is called: then a command sent now
    /// has taken effect by the next `advance`, and no older position can still arrive.
    pub fn stepped(&self) -> bool {
        self.sim.as_ref().is_some_and(|s| s.drive() == Drive::Stepped)
    }

    /// Stops the stream. The transport keeps its position.
    pub fn close(&mut self) {
        self.wanted = false;
        self.retry_at = None;
        if let Some(real) = &mut self.real {
            real.open_waiting = false;
        }
        self.shut(false);
    }

    /// Stops the output; with `halt` the transport too, where the audio stopped (E-7).
    fn shut(&mut self, halt: bool) {
        self.out = None;
        self.workgroup = None;
        if let Some(pool) = &self.pool {
            pool.set_device(None, 0.0);
        }
        if let Some(sim) = self.sim.as_mut().filter(|s| s.running()) {
            self.parked = sim.stop();
        }
        if let Some(processor) = self.parked.as_mut().filter(|_| halt) {
            processor.halt();
        }
        if let Some(real) = &mut self.real {
            real.starting = None;
            // Answers to a start before this one are stale.
            real.start += 1;
            if real.rate.is_some() {
                real.thread.send(Job::Stop { halt });
            }
        }
    }

    /// Whether an output is wanted but none is running: it was lost, or could not be
    /// opened, and the engine is waiting for one (E-7).
    pub fn output_missing(&self) -> bool {
        self.wanted && !self.running() && !self.opening()
    }

    /// Whether an input is wanted but none is open: it was lost, or could not be opened,
    /// and the engine is waiting for one.
    pub fn input_missing(&self) -> bool {
        let pending = self.real.as_ref().is_some_and(|r| r.input_pending || r.input_waiting);
        self.input_wanted && self.input().is_none() && !pending
    }

    /// The devices there are, as last listed. Real devices are listed on their thread,
    /// once a second while one is wanted; `refresh_devices` asks now.
    pub fn devices(&self) -> Option<DeviceList> {
        match &self.sim {
            Some(sim) => Some(sim.list()),
            None => self.real.as_ref().and_then(|r| r.list.clone()),
        }
    }

    pub fn refresh_devices(&mut self) {
        if let Some(real) = &mut self.real {
            real.ask_list();
        }
    }

    /// The devices, rate and buffer size chosen.
    pub fn choice(&self) -> &Choice {
        &self.choice
    }

    /// Makes `choice` what is opened, reopening what it changes: the output (and the
    /// transport plays on, on the new device) and the input. Refused while recording.
    /// What opening the output said, when it was reopened.
    pub fn choose(&mut self, choice: Choice) -> Result<Option<Event>, Error> {
        if self.recording {
            return Err(Error("stop recording before changing the audio devices".into()));
        }
        if choice == self.choice {
            return Ok(None);
        }
        let old = std::mem::replace(&mut self.choice, choice);
        let new = &self.choice;
        if old.output != new.output {
            self.refused = None;
        }
        if old.input != new.input {
            self.refused_input = None;
        }
        let output = old.output != new.output || old.rate != new.rate || old.buffer != new.buffer;
        if old.input != self.choice.input && self.input_wanted {
            self.drop_input();
            if let Err(e) = self.open_input() {
                self.input_retry_at = Some(Instant::now() + self.retry_delay());
                if !output || !self.wanted {
                    return Err(e);
                }
            }
        }
        match output && self.wanted {
            true => self.open().map(Some),
            false => Ok(None),
        }
    }

    /// Why the output, or the input, is not the device chosen, while it is not.
    pub fn fallback(&self) -> Option<&str> {
        self.fallback.as_deref().or(self.input_fallback.as_deref())
    }

    /// How many outputs the running device has.
    pub fn channels(&self) -> Option<u16> {
        self.out.as_ref().map(|o| o.2)
    }

    /// The monitor section (X-8): applied to the master's outputs as they play, never to
    /// a render.
    pub fn set_listen(&mut self, listen: Listen) {
        if listen != self.listen && self.control.send(Cmd::Listen(listen)) {
            self.listen = listen;
        }
    }

    /// How long to wait before trying a device again: a second, or not at all on a stepped
    /// simulated device, whose tests tick far faster than the wall clock.
    fn retry_delay(&self) -> Duration {
        if self.stepped() { Duration::ZERO } else { Duration::from_secs(1) }
    }

    fn input_lost(&self) -> bool {
        let real = self.real.as_ref().and_then(|r| r.input_lost.as_ref()).is_some_and(|lost| lost.load(Relaxed));
        real || self.sim.as_ref().is_some_and(SimDevice::input_lost)
    }

    /// Takes in what the device thread has answered.
    fn hear_devices(&mut self, events: &mut Vec<Event>) {
        loop {
            let Some(done) = self.real.as_ref().and_then(|r| r.thread.take()) else { return };
            let Some(real) = &mut self.real else { return };
            match done {
                Done::List(list) => {
                    real.lists_asked = real.lists_asked.saturating_sub(1);
                    // A device that failed and has gone may be tried again when it is back.
                    let listed = |name: &Option<String>, devices: &[DeviceInfo]| {
                        name.as_ref().is_some_and(|n| devices.iter().any(|d| &d.name == n))
                    };
                    if !listed(&self.refused, &list.outputs) {
                        self.refused = None;
                    }
                    if !listed(&self.refused_input, &list.inputs) {
                        self.refused_input = None;
                    }
                    if let Some((name, rate, _)) = &self.out {
                        let target = pick(&list.outputs, self.choice.output.as_deref(), self.refused.as_deref());
                        real.changed |= target
                            .is_none_or(|(info, _)| info.name != *name || (self.choice.rate.is_none() && info.rate != *rate));
                    }
                    real.list = Some(list);
                    if std::mem::take(&mut real.open_waiting) {
                        match self.open() {
                            Ok(Event::Opening) => {}
                            Ok(event) => events.push(event),
                            Err(e) => {
                                self.retry_at = Some(Instant::now() + self.retry_delay());
                                events.push(Event::Failed(e.to_string()));
                            }
                        }
                    }
                    if self.real.as_mut().is_some_and(|r| std::mem::take(&mut r.input_waiting))
                        && let Err(e) = self.open_input()
                    {
                        self.input_retry_at = Some(Instant::now() + self.retry_delay());
                        events.push(Event::InputFailed(e.to_string()));
                    }
                }
                Done::Started(start, _) if start != real.start => {}
                Done::Started(_, Ok((device, rate, channels, workgroup))) => {
                    real.starting = None;
                    real.changed = false;
                    self.out = Some((device.clone(), rate, channels));
                    if let Some(pool) = &self.pool {
                        let frames = self.choice.buffer.map_or(512.0, |b| b as f64);
                        pool.set_device(workgroup.clone(), frames / rate.max(1) as f64);
                    }
                    self.workgroup = workgroup;
                    self.retry_at = None;
                    // The plan was made for the channels listed, and for the document as it was
                    // when the start was asked for.
                    let behind = std::mem::take(&mut real.behind);
                    if self.channels != Some(channels) || behind {
                        self.channels = Some(channels);
                        self.recompile();
                    }
                    events.push(Event::Opened { device, rate, channels });
                }
                Done::Started(_, Err(e)) => {
                    let tried = real.starting.take();
                    events.push(Event::Failed(e.to_string()));
                    // A chosen device that fails gives way to the default.
                    if tried.is_some() && tried == self.choice.output && self.refused != tried {
                        self.refused = tried;
                        match self.open() {
                            Ok(Event::Opening) => {}
                            Ok(event) => events.push(event),
                            Err(e) => events.push(Event::Failed(e.to_string())),
                        }
                    }
                    if !self.running() && !self.opening() {
                        self.retry_at = Some(Instant::now() + self.retry_delay());
                    }
                }
                Done::Input(start, _) if start != real.input_start => {}
                Done::Input(_, Ok(opened)) => {
                    real.input_pending = false;
                    real.input_lost = Some(opened.lost);
                    self.input = Some((opened.name.clone(), opened.rate, opened.channels));
                    self.control.send(Cmd::Monitor(Some(opened.monitor)));
                    events.push(Event::InputOpened { device: opened.name, rate: opened.rate, channels: opened.channels });
                }
                Done::Input(_, Err(e)) => {
                    real.input_pending = false;
                    if let Some(recorder) = &self.recorder {
                        recorder.close();
                    }
                    events.push(Event::InputFailed(e.to_string()));
                    let tried = self.input_fallback.is_none().then(|| self.choice.input.clone()).flatten();
                    if tried.is_some() && self.refused_input != tried {
                        self.refused_input = tried;
                        if self.open_input().is_ok() {
                            continue;
                        }
                    }
                    self.input_retry_at = Some(Instant::now() + self.retry_delay());
                }
                Done::Garbage(plan) => drop(plan),
            }
        }
    }

    /// Housekeeping: call it a few times a second or more. Frees what the audio thread
    /// has retired and follows device changes.
    pub fn tick(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        self.control.collect_garbage();
        self.ahead.pump();
        self.ahead.collect_garbage();
        if self.kernels.take_planned() {
            self.recompile();
        }
        self.midi.pump();
        if self.midi.wanted() && self.midi_polled.elapsed() >= Duration::from_secs(1) {
            self.midi_polled = Instant::now();
            if let Some(live) = self.midi.refresh() {
                self.control.send(Cmd::MidiIn(Some(live)));
            }
        }
        // Fx held to be laid out for a track's new channel format (E-8).
        for id in self.rack.relayouts() {
            self.restart_fx(id);
        }
        self.hear_devices(&mut events);
        if let Some(real) = self.real.as_mut().filter(|_| self.wanted || self.input_wanted)
            && self.last_poll.elapsed() >= Duration::from_secs(1)
        {
            self.last_poll = Instant::now();
            real.ask_list();
        }
        if self.failed() && !std::mem::replace(&mut self.told_broken, true) {
            events.push(Event::Broken);
        }
        if self.input_lost() {
            self.drop_input();
            self.input_retry_at = Some(Instant::now() + self.retry_delay());
            events.push(Event::InputLost);
        }
        if let Some(at) = self.retry_at {
            if Instant::now() >= at {
                self.retry_at = None;
                self.loosen_rate();
                match &mut self.real {
                    // The list is asked for afresh, so as not to open from an old one.
                    Some(real) => {
                        real.open_waiting = true;
                        real.ask_list();
                    }
                    None => match self.open() {
                        Ok(event) => events.push(event),
                        Err(e) => {
                            self.retry_at = Some(Instant::now() + self.retry_delay());
                            events.push(Event::Failed(e.to_string()));
                        }
                    },
                }
            }
        } else if self.running() && (self.stats.lost() || self.device_changed()) {
            // Paused where the audio stopped: a device coming back must not start playing.
            self.shut(true);
            self.retry_at = Some(Instant::now());
            events.push(Event::Changed);
        } else if !self.running() && self.wanted && !self.opening() {
            // An open that failed: keep trying.
            self.retry_at = Some(Instant::now() + self.retry_delay());
        }
        if self.input_missing() {
            match self.input_retry_at {
                Some(at) if Instant::now() >= at => {
                    self.input_retry_at = Some(Instant::now() + self.retry_delay());
                    if self.open_input().is_ok()
                        && let Some((device, rate, channels)) = self.input()
                    {
                        events.push(Event::InputOpened { device: device.into(), rate, channels });
                    }
                }
                Some(_) => {}
                None => self.input_retry_at = Some(Instant::now() + self.retry_delay()),
            }
        }
        events
    }

    /// Whether another device should play than the one that does: the system's default
    /// changed, the device or its rate did, or the device chosen is back after it fell back.
    fn device_changed(&mut self) -> bool {
        if let Some(real) = &mut self.real {
            return std::mem::take(&mut real.changed);
        }
        let (Some(sim), Some((name, ..))) = (&self.sim, &self.out) else { return false };
        let list = sim.list();
        pick(&list.outputs, self.choice.output.as_deref(), self.refused.as_deref()).is_none_or(|(info, _)| info.name != *name)
    }

    /// A rate chosen that the device to open does not offer gives way to the device's own.
    fn loosen_rate(&mut self) {
        let Some(rate) = self.choice.rate else { return };
        let Some(list) = self.devices() else { return };
        if let Some((info, _)) = pick(&list.outputs, self.choice.output.as_deref(), self.refused.as_deref())
            && !info.rates.contains(&rate)
        {
            self.choice.rate = None;
        }
    }

    /// Makes this state of the project what plays. Call it after every change to the
    /// document; playback continues across the swap.
    pub fn set_project(&mut self, project: &Project, media: &Media) {
        // The hardware ports its tracks play to are opened before the plan plays to them.
        let mut outputs: Vec<String> = Vec::new();
        for track in project.tracks_flat() {
            if let Some(out) = track.0.props.midi_out.as_ref().filter(|o| !outputs.contains(&o.port)) {
                outputs.push(out.port.clone());
            }
        }
        self.midi.want_outputs(outputs);
        self.doc = Some(Doc { project: project.clone(), media: media.clone() });
        self.recompile();
    }

    /// Runs `slots` after the monitor section, on the master's outputs only (X-8): this
    /// machine's chain, never the document's, never in a render. Their instances live in
    /// the engine's rack, so `fx_readout` reads them by their ids.
    pub fn set_monitor_fx(&mut self, slots: Vec<FxSlot>) {
        if slots == self.rack.listen {
            return;
        }
        self.rack.listen = slots;
        self.recompile();
    }

    /// Lets these tracks hear the input (R-8); an empty list ends it. Only the plan
    /// changes, never the document, and a render never hears it.
    pub fn set_monitors(&mut self, monitors: Vec<Monitor>) {
        if monitors == self.monitors {
            return;
        }
        self.monitors = monitors;
        self.recompile();
    }

    /// Silences each track from `from` to `until` (to the end when `None`) while it is
    /// recorded over; an empty list ends it. Only the plan changes, never the document.
    pub fn set_record_mute(&mut self, mutes: Vec<RecordMute>) {
        if mutes == self.record_mute {
            return;
        }
        self.record_mute = mutes;
        self.recompile();
    }

    /// Plays only the lane `audition` on its track, whole, until it is given `None` (C-6).
    pub fn set_audition(&mut self, audition: Option<LaneId>) {
        self.audition = audition;
        self.recompile();
    }

    /// Asks the device for a sample rate, or with `None` for whatever it is set to.
    /// If the device refuses, the engine reopens at the device's own rate.
    pub fn set_rate(&mut self, rate: Option<u32>) -> Result<Event, Error> {
        self.choice.rate = rate;
        self.open().or_else(|e| {
            self.choice.rate = None;
            self.open().and(Err(e))
        })
    }

    /// Asks for a device buffer size in frames, or with `None` for the device's own.
    pub fn set_buffer(&mut self, frames: Option<u32>) -> Result<Event, Error> {
        self.choice.buffer = frames;
        self.open()
    }

    /// Starts the transport, once what plays first is in memory (or after a moment).
    pub fn play(&mut self) {
        self.reader.read(None, true);
        // A start makes the session the renderer renders until the next: the tracks it
        // may render now, which the device's processor hands over before it starts.
        if let Some(rate) = self.rate().filter(|_| self.ahead.on() && !self.playing()) {
            let session = self.ahead.session(rate as f64);
            if session.is_some() || self.ahead.session.is_some() {
                self.ahead.send(Cmd::Ahead(session.clone()));
                self.ahead.pump();
                self.ahead.set_session(session.clone());
                self.control.send(Cmd::Ahead(session));
            }
        }
        self.control.send(Cmd::Play);
    }

    pub fn stop(&mut self) {
        self.control.send(Cmd::Stop);
    }

    /// Moves the transport, once what plays there is in memory (or after a moment).
    pub fn seek(&mut self, secs: f64) {
        self.reader.read(Some(secs), true);
        self.control.send(Cmd::Seek(secs));
    }

    pub fn set_loop(&mut self, range: Option<(f64, f64)>) {
        self.reader.set_loop(range.map(|r| r.0));
        self.ahead.send(Cmd::Loop(range));
        self.control.send(Cmd::Loop(range));
    }

    /// Plays these stretches of the song one after another and stops after the last (an
    /// arrangement's `legs`, O-4), or with `None` the song as it lies. The transport is in
    /// the stretch that holds it, the nearest from the one it was in; while it is in none
    /// it plays straight on. A loop comes before the route.
    pub fn set_route(&mut self, legs: Option<Vec<(f64, f64)>>) {
        self.reader.set_legs(legs.iter().flatten().map(|l| l.0).collect());
        self.ahead.send(Cmd::Route(legs.clone().map(|legs| Box::new(crate::processor::Route(legs)))));
        self.control.send(Cmd::Route(legs.map(|legs| Box::new(crate::processor::Route(legs)))));
    }

    /// The stretch of the route the transport was in at the last audio callback, counted
    /// from 0; none without a route, or while it is in none of them.
    pub fn leg(&self) -> Option<usize> {
        self.control.shared.leg()
    }

    /// Says the transport is in the `leg`th stretch of the route, where the stretches
    /// that hold it are more than one (a route changed while it plays).
    pub fn set_leg(&mut self, leg: usize) {
        self.control.send(Cmd::Leg(leg));
    }

    /// Moves the transport to `secs` in the `leg`th stretch of the route.
    pub fn seek_leg(&mut self, leg: usize, secs: f64) {
        self.reader.read(Some(secs), true);
        self.control.send(Cmd::SeekLeg(secs, leg));
    }

    /// Where the song was heard to be at the last audio callback, seconds: the transport,
    /// less what the fx delay the mix by while it plays (`Processor::heard`).
    pub fn pos(&self) -> f64 {
        self.control.shared.pos()
    }

    pub fn playing(&self) -> bool {
        self.control.shared.playing()
    }

    /// Whether the audio callback panicked; the output has been silent since.
    pub fn failed(&self) -> bool {
        self.control.shared.failed()
    }

    /// Left and right output peak since the last call: the master's meter.
    pub fn take_peak(&self) -> [f32; 2] {
        self.control.shared.take_peak()
    }

    /// Holds the automation lane `lane` at `value` while a control of it is moved in touch
    /// or latch (X-7), or with `None` lets it play its points again. Heard at once, without
    /// a compile; a lane the plan does not play yet is held once it does.
    pub fn touch(&mut self, lane: moody_model::AutoId, value: Option<f64>) {
        self.touches.set(lane, value);
    }

    /// Lets go of every lane held with `touch`.
    pub fn release_touches(&mut self) {
        self.touches.release_all();
    }

    /// Each track's left and right peak since the last call, after its fx, fader, pan and
    /// mute, for every track of the project in the order of the track tree. A folder
    /// is a bus: it gives the level of its sum. A track that plays nothing gives 0, as
    /// does everything while the transport is stopped, but for the input of a track that
    /// monitors it. The master's level is `take_peak`.
    pub fn take_track_peaks(&self) -> Vec<(TrackId, [f32; 2])> {
        self.meters.take()
    }

    /// What each track cost the audio thread since the last call (`Costs`).
    pub fn take_costs(&self) -> Costs {
        let (mixed, master) = self.control.shared.take_mixed(self.rate().unwrap_or(48_000) as f64);
        Costs { tracks: self.meters.take_busy(), master, mixed }
    }

    /// What the running instance of the fx `id` measures for the window (a gain
    /// reduction, a spectrum, a loudness): None for one with nothing to show, a plug-in, or
    /// one not running. The same while the instance lives, across edits.
    pub fn fx_readout(&self, id: FxId) -> Option<std::sync::Arc<moody_dsp::fx::Readout>> {
        self.rack.readout(id)
    }

    /// What node `node` of the pedal board `id` measures, while it runs.
    pub fn fx_node_readout(&self, id: FxId, node: u32) -> Option<std::sync::Arc<moody_dsp::fx::Readout>> {
        self.rack.node_readout(id, node)
    }

    /// The rate of the running stream.
    pub fn rate(&self) -> Option<u32> {
        self.out.as_ref().filter(|_| self.running()).map(|o| o.1)
    }

    pub fn device(&self) -> Option<&str> {
        self.out.as_ref().filter(|_| self.running()).map(|o| o.0.as_str())
    }

    /// The workgroup of the device that plays, while a real one does (macOS): the one its
    /// IO thread, which runs the audio callback, is in. A thread of another process that
    /// works for the same block (a helper that hosts a plug-in) is to join it. None on the
    /// simulated device, and while nothing plays; another once another device plays or the
    /// stream was opened again.
    pub fn workgroup(&self) -> Option<&crate::Workgroup> {
        self.workgroup.as_ref().filter(|_| self.like_a_device() && self.running())
    }

    /// Whether the device behaves as a real one for its threads: a real one, or the simulated
    /// one standing in for it (`Drive::Device`).
    fn like_a_device(&self) -> bool {
        self.sim.as_ref().is_none_or(|s| s.drive() == Drive::Device)
    }

    fn device_workgroup(&self) -> Option<crate::Workgroup> {
        self.workgroup.clone().filter(|_| self.like_a_device())
    }

    /// How hard the audio callback is working, since the stream started.
    pub fn load(&self) -> Load {
        Load {
            late_reads: self.reader.late(),
            misses: self.ahead.misses(),
            ahead: self.ahead.busy(),
            ..self.stats.load(self.rate().unwrap_or(0))
        }
    }

    /// How far past the playhead the mapped sources the plan plays are in memory,
    /// seconds; none while it plays none.
    pub fn read_ahead(&self) -> Option<f64> {
        self.reader.ahead(self.pos())
    }

    /// Opens the input chosen (the default when none is, or when it is not there or fails
    /// to open), so that it can be recorded. Opening it for the first time is when the
    /// system asks the user for access to the microphone. A real one opens on the device
    /// thread, and `tick` says how it went. While it is wanted and cannot be opened, or is
    /// lost, `tick` keeps trying.
    pub fn open_input(&mut self) -> Result<(), Error> {
        self.input_wanted = true;
        if self.input().is_some() || self.real.as_ref().is_some_and(|r| r.input_pending) {
            return Ok(());
        }
        if self.recorder.is_none() {
            self.recorder = self.control.syncs.take().map(|syncs| Arc::new(Recorder::spawn(syncs)));
            self.send_capture();
        }
        let recorder = self.recorder.clone().ok_or_else(|| Error("the recorder could not be started".into()))?;
        // The recorder's feed, tapped so that the output can monitor the input.
        let make: MakeFeed = Box::new(move |rate, channels| {
            let mut feed = recorder.open(rate, channels);
            let (out, input) = monitor::ring(rate, channels);
            feed.tap(out);
            (feed, Box::new(input))
        });
        let wanted = self.choice.input.clone();
        if let Some(sim) = &mut self.sim {
            if !sim.plugged().1 {
                return Err(Error("the simulated input is unplugged".into()));
            }
            let list = sim.list();
            let mut avoid = self.refused_input.clone();
            let (spec, why) = loop {
                let (info, why) = pick(&list.inputs, wanted.as_deref(), avoid.as_deref())
                    .ok_or_else(|| Error("there is no input device".into()))?;
                let spec = sim.specs.iter().find(|s| s.name == info.name).cloned().expect("a listed device has its spec");
                if spec.opens {
                    break (spec, why);
                }
                if avoid.as_deref() == Some(spec.name.as_str()) || wanted.as_deref() != Some(spec.name.as_str()) {
                    return Err(Error(format!("{} could not be opened", spec.name)));
                }
                avoid = Some(spec.name.clone());
            };
            self.refused_input = avoid;
            self.input_fallback = why;
            let (feed, monitor) = make(spec.input_rate, spec.inputs);
            sim.set_feed(Some(feed), Some(spec));
            self.control.send(Cmd::Monitor(Some(monitor)));
            return Ok(());
        }
        let Some(real) = &mut self.real else { return Err(Error("there is no audio host".into())) };
        let Some(list) = &real.list else {
            real.input_waiting = true;
            real.ask_list();
            return Ok(());
        };
        let (name, why) = pick(&list.inputs, wanted.as_deref(), self.refused_input.as_deref())
            .map(|(info, why)| (info.name.clone(), why))
            .ok_or_else(|| Error("there is no input device".into()))?;
        self.input_fallback = why;
        real.input_start += 1;
        real.input_pending = true;
        real.thread.send(Job::OpenInput { name, make, start: real.input_start });
        Ok(())
    }

    /// Closes the input, and stops waiting for one.
    pub fn close_input(&mut self) {
        self.input_wanted = false;
        self.drop_input();
    }

    fn drop_input(&mut self) {
        let sim_open = self.sim.as_ref().is_some_and(|s| s.input_open);
        if let Some(sim) = self.sim.as_mut().filter(|_| sim_open) {
            sim.set_feed(None, None);
        }
        let mut real_open = false;
        if let Some(real) = &mut self.real {
            real_open = self.input.take().is_some() || real.input_pending;
            real.input_pending = false;
            real.input_waiting = false;
            real.input_lost = None;
            // Answers to an open before this one are stale.
            real.input_start += 1;
            if real_open {
                real.thread.send(Job::CloseInput);
            }
        }
        if real_open || sim_open {
            self.control.send(Cmd::Monitor(None));
            if let Some(recorder) = &self.recorder {
                recorder.close();
            }
        }
    }

    /// The open input: its name, rate and channel count.
    pub fn input(&self) -> Option<(&str, u32, u16)> {
        if let Some(sim) = &self.sim {
            let spec = sim.input_on.as_ref().filter(|_| sim.input_open)?;
            return Some((spec.name.as_str(), spec.input_rate, spec.inputs));
        }
        self.input.as_ref().map(|(name, rate, channels)| (name.as_str(), *rate, *channels))
    }

    /// How many channels there are to record from: those of the open input, or of the
    /// input that would be opened. Asking opens nothing and waits on nothing.
    pub fn input_channels(&self) -> Option<u16> {
        if let Some((_, _, channels)) = self.input() {
            return Some(channels);
        }
        let list = self.devices()?;
        pick(&list.inputs, self.choice.input.as_deref(), self.refused_input.as_deref()).map(|(info, _)| info.channels)
    }

    /// The input peak over all channels since the last call.
    pub fn take_input_peak(&self) -> f32 {
        self.recorder.as_ref().map_or(0.0, |r| r.take_peak())
    }

    /// The peak of each channel of the open input since the last call, counted from 0
    /// (a track's `Input { first, count }` counts from 1). Empty before an input is opened.
    pub fn take_input_peaks(&self) -> Vec<f32> {
        self.recorder.as_ref().map(|r| r.take_peaks()).unwrap_or_default()
    }

    /// The round trip to compensate for when placing recordings, in seconds: a measured
    /// one, or `None` for what the devices report.
    pub fn set_round_trip(&mut self, secs: Option<f64>) {
        if secs != self.round_trip {
            self.round_trip = secs;
            self.send_capture();
        }
    }

    /// Keeps the last `secs` of the input of these tracks (the armed ones), whether or not
    /// anything plays or records, for `capture` (R-7). Each track's ring is made when it is
    /// first listed (or the input opens), off the audio thread: `capture_bytes` of memory.
    /// A track no longer listed lets go of what it held; another length starts afresh.
    pub fn set_capture(&mut self, secs: f64, specs: Vec<CaptureSpec>) {
        let capture = (secs, specs);
        if capture != self.capture {
            self.capture = capture;
            self.send_capture();
        }
    }

    /// Where the window's playhead is. The transport does not follow it while stopped (a
    /// seek would reset every fx), but what is played while stopped is captured there.
    pub fn set_playhead(&mut self, secs: f64) {
        self.midi.set_playhead(secs);
        if self.playhead != Some(secs) {
            self.playhead = Some(secs);
            if let Some(recorder) = &self.recorder {
                recorder.set_playhead(secs);
                if self.stepped() {
                    // From the next buffer stepped, as `send_capture`: the worker takes in
                    // what was pushed before a message first, however late it wakes.
                    recorder.pump();
                }
            }
        }
    }

    fn send_capture(&self) {
        if let Some(recorder) = &self.recorder {
            if let Some(secs) = self.playhead {
                recorder.set_playhead(secs);
            }
            recorder.set_capture(self.capture.0, self.capture.1.clone(), self.round_trip);
            if self.stepped() {
                // Armed from the next buffer stepped, not whenever the worker wakes.
                recorder.pump();
            }
        }
    }

    /// Seconds of input a capture would hand out now, of the track that holds most.
    pub fn capture_held(&self) -> f64 {
        self.recorder.as_ref().map_or(0.0, |r| r.capture_held())
    }

    /// Writes what the armed tracks played and capture still holds to files, one per
    /// stretch and track, oldest first, at the paths `path` gives as each is written. A
    /// stretch is the transport playing on without a jump, placed where it was heard as a
    /// recording is, or standing still, placed at the playhead where it stood; what was
    /// recorded is left out. Nothing is handed out twice.
    pub fn capture(&mut self, mut path: impl FnMut(TrackId) -> PathBuf) -> Vec<Result<Captured, Error>> {
        let Some(recorder) = &self.recorder else { return Vec::new() };
        let now = self.pos();
        let write = |piece: crate::capture::Piece, path: PathBuf| {
            let fail = |e: hound::Error| Error(format!("{}: {e}", path.display()));
            let spec = hound::WavSpec {
                channels: piece.channels,
                sample_rate: piece.rate,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            };
            let mut writer = hound::WavWriter::create(&path, spec).map_err(fail)?;
            for s in &piece.samples {
                writer.write_sample(*s).map_err(fail)?;
            }
            writer.finalize().map_err(fail)?;
            Ok(Captured {
                track: piece.track,
                rate: piece.rate,
                channels: piece.channels,
                frames: (piece.samples.len() / piece.channels.max(1) as usize) as u64,
                start: piece.start.unwrap_or(now),
                playing: piece.playing,
                path,
            })
        };
        recorder
            .take_capture()
            .into_iter()
            .map(|piece| {
                let to = path(piece.track);
                write(piece, to)
            })
            .collect()
    }

    /// Starts writing the input to these files, from now. The transport is not touched.
    pub fn record(&mut self, takes: Vec<TakeSpec>) -> Result<(), Error> {
        self.open_input()?;
        let recorder = self.recorder.as_ref().ok_or_else(|| Error("the recorder could not be started".into()))?;
        recorder.start(takes, self.round_trip);
        if self.stepped() {
            // Recording begins with the next buffer stepped, not whenever the worker wakes.
            recorder.pump();
        }
        self.recording = true;
        Ok(())
    }

    /// What the recording in progress has written so far, one entry per take in the order
    /// given to `record`, to draw the takes as they grow; empty when nothing is recorded.
    /// Bins before `from` are left out: pass how many the caller already has (and 0 when
    /// `LiveTake::recording` changed).
    pub fn live_takes(&self, from: usize) -> Vec<LiveTake> {
        self.recorder.as_ref().map(|r| r.live(from)).unwrap_or_default()
    }

    pub fn recording(&self) -> bool {
        self.recording
    }

    /// Ends the recording and returns its files, in the order they were asked for.
    pub fn finish(&mut self) -> Vec<Result<Take, Error>> {
        if !std::mem::take(&mut self.recording) {
            return Vec::new();
        }
        self.recorder.as_ref().map(|r| r.stop()).unwrap_or_default()
    }
}

/// MIDI (I-1): ports, recording and capture; the audio thread plays what comes in through
/// armed instruments (`midi.rs`).
impl Engine {
    /// Opens every MIDI input port (the simulated ones on the simulated devices), and
    /// keeps them open, listed again once a second, until the engine goes. Real ports are
    /// opened only here.
    pub fn open_midi(&mut self) {
        if let Some(live) = self.midi.open() {
            self.control.send(Cmd::MidiIn(Some(live)));
        }
    }

    /// On the simulated devices: what reached the simulated MIDI output port since the
    /// last call, each message with the time it was to leave, nanoseconds on the device's
    /// clock (where frame `f` is `f × 10⁹ / sim::RATE`).
    pub fn sent_midi(&mut self) -> Vec<crate::midi_out::SentMidi> {
        self.midi.sent()
    }

    /// Sounds a note on `track`'s instrument (or the port it plays to) for `secs`, as one
    /// clicked in the Editor is heard: it is not recorded, and the note sounded there
    /// before it ends as this one begins. Nothing without a device.
    pub fn try_note(&mut self, track: TrackId, ch: u8, pitch: u8, vel: u8, secs: f64) {
        let Some(rate) = self.rate() else { return };
        let frames = (secs.clamp(0.02, 10.0) * rate as f64) as u32;
        // Played from the window: the track answers live from here on.
        self.ahead.want(track);
        self.control.send(Cmd::Try { track: crate::midi::track_key(track), bytes: [0x90 | (ch & 15), pitch & 127, vel], frames });
    }

    /// Sounds one click, as its pitch is dragged in the click's bars: on the mix's outputs,
    /// whatever the click track's fx and way out, and heard though it is muted (`C`).
    /// Semitones from the sound's own pitch, None as an accent or a beat has it. Nothing
    /// without a device.
    pub fn try_click(&mut self, sound: moody_model::ClickSound, pitch: Option<i8>, level: f64, gain_db: f64) {
        let Some(rate) = self.rate() else { return };
        let voice = crate::click::Voice { sound, accent: level >= 1.0, pitch };
        let gain = level as f32 * moody_dsp::db_to_gain(gain_db);
        let samples = crate::click::synth(voice, rate as f64).iter().map(|x| x * gain).collect();
        self.control.send(Cmd::TryClick(Arc::new(samples)));
    }

    /// The MIDI ports there are, as last listed: none before `open_midi`.
    pub fn midi_ports(&self) -> &crate::midi_io::MidiPorts {
        &self.midi.ports
    }

    /// Plays `bytes` on the simulated MIDI input `port`, `after` seconds of the simulated
    /// device's clock from now. Whether there is such a port.
    pub fn sim_midi(&mut self, port: &str, after: f64, bytes: [u8; 3]) -> bool {
        let frames = (after.max(0.0) * sim::RATE as f64).round() as u64;
        self.midi.sim_play(port, frames, bytes)
    }

    /// Keeps the last `secs` of these tracks' MIDI (the armed ones that take MIDI), for
    /// `capture_midi`. A track no longer listed lets go of what it held.
    pub fn set_midi_capture(&mut self, secs: f64, tracks: Vec<(TrackId, moody_model::MidiIn)>) {
        self.midi.set_capture(secs, tracks);
    }

    /// Seconds of MIDI a capture would hand out now.
    pub fn midi_capture_held(&self) -> f64 {
        self.midi.capture_held()
    }

    /// What capture holds of MIDI, a take per stretch and track, oldest first; nothing is
    /// handed out twice, and what was recorded with `record_midi` is left out.
    pub fn capture_midi(&mut self) -> Vec<crate::midi_io::MidiTake> {
        self.midi.pump();
        self.midi.capture()
    }

    /// Starts keeping the notes struck on `input` for the Editor's step input, or stops.
    pub fn set_step_midi(&mut self, input: Option<moody_model::MidiIn>) {
        self.midi.set_step(input);
    }

    /// The track the trackpad plays while Fingers play is on (the Editor's), or `None`:
    /// that track hears the Trackpad port armed or not, and step input hears it too.
    pub fn set_trackpad(&mut self, track: Option<TrackId>) {
        self.midi.set_pad(track);
        self.ahead.set_pad(track);
        if track.is_some() {
            self.open_midi();
        }
        self.control.send(Cmd::Trackpad(track.map_or(0, crate::midi::track_key)));
    }

    /// While recording: the track Moody's own port plays (`set_trackpad`) keeps what it
    /// plays from now on, armed or not, as a Piano's face is recorded (design page `#piano`).
    pub fn keep_trackpad(&mut self) {
        self.midi.pump();
        self.midi.keep_pad();
    }

    /// Where the trackpad's hits go in: the Trackpad port.
    pub fn trackpad_in(&self) -> crate::midi_io::TrackpadIn {
        self.midi.trackpad_in()
    }

    /// Keeps the controllers and notes that come in, for `controls`, while `on`: while
    /// values are tied to MIDI or one is being learnt. Opens the MIDI ports.
    pub fn listen_controls(&mut self, on: bool) {
        if on {
            self.open_midi();
        }
        self.midi.set_controls(on);
    }

    /// The controllers and notes heard since the last call, oldest first.
    pub fn controls(&mut self) -> Vec<crate::midi_io::ControlIn> {
        self.midi.take_controls()
    }

    /// The notes struck for step input since the last call, oldest first.
    pub fn step_notes(&mut self) -> Vec<crate::midi_io::StepNote> {
        self.midi.step_notes()
    }

    /// Starts keeping what these tracks hear of MIDI, from now: their recording.
    pub fn record_midi(&mut self, tracks: Vec<(TrackId, moody_model::MidiIn)>) {
        self.midi.pump();
        self.midi.record(tracks);
    }

    pub fn recording_midi(&self) -> bool {
        self.midi.recording()
    }

    /// What the MIDI recording has heard so far, a take per track of the pass being
    /// played, placed as `finish_midi` places them; notes still held end at `until`.
    pub fn live_midi(&mut self, from: f64, until: f64) -> Vec<crate::midi_io::MidiTake> {
        self.midi.live(from, until)
    }

    /// Ends the MIDI recording: each track's notes and events in seconds on the timeline,
    /// placed where their players heard the song (the output latency taken off), notes
    /// still held ended at `until`.
    pub fn finish_midi(&mut self, from: f64, until: f64) -> Vec<crate::midi_io::MidiTake> {
        self.midi.finish(from, until)
    }
}

/// The rate to open `device` at: the one chosen, which it must offer, or its own.
fn rate_for(device: &DeviceInfo, chosen: Option<u32>) -> Result<u32, Error> {
    match chosen {
        Some(rate) if !device.rates.contains(&rate) => Err(Error(format!("{} does not offer {rate} Hz", device.name))),
        Some(rate) => Ok(rate),
        None => Ok(device.rate),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::Audio;
    use moody_model::{Item, Op, Parent, Source, SourceId, Track, TrackSlot};
    use std::sync::mpsc;

    /// A project of one track that plays a steady 0.5 from the start, with its audio.
    fn steady() -> (Project, Media) {
        let (mut project, mut media) = (Project::new(), Media::new());
        let id = SourceId::new();
        let frames = 48_000 * 4;
        let source = Source { id, path: String::new(), hash: String::new(), rate: 48_000, channels: 1, frames };
        Op::AddSource(source).apply(&mut project).unwrap();
        media.insert(id, Audio::new(48_000, vec![vec![0.5; frames as usize]]));
        let track = Track::new("Track");
        let lane = track.lanes[0].id;
        Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 0 }, track }.apply(&mut project).unwrap();
        Op::InsertItem { lane, item: Item::new(id, 0.0, 4.0, 0.0) }.apply(&mut project).unwrap();
        (project, media)
    }

    fn start_job(jobs: &mpsc::Receiver<Job>) -> (Processor, u64) {
        loop {
            match jobs.try_recv().expect("the output is started") {
                Job::Start { plan, processor, start, .. } => {
                    let mut processor = processor.expect("the processor goes along the first time");
                    drop(processor.replace_plan(plan));
                    processor.prime();
                    return (processor, start);
                }
                _ => continue,
            }
        }
    }

    #[test]
    fn a_project_set_while_the_device_starts_is_what_plays_once_it_runs() {
        let (thread, jobs, done) = DeviceThread::fake();
        let mut engine = Engine::on(Some(thread));
        let speakers =
            DeviceInfo { name: "Speakers".into(), channels: 2, rates: vec![48_000], rate: 48_000, buffers: None, default: true };
        // As the app starts: it asks for the output before the devices are listed.
        assert!(matches!(engine.open(), Ok(Event::Opening)));
        done.send(Done::List(DeviceList { outputs: vec![speakers], inputs: vec![] })).unwrap();
        engine.tick();
        let (mut processor, start) = start_job(&jobs);
        // The project (or its audio, read later) comes while the device thread is starting it.
        let (project, media) = steady();
        engine.set_project(&project, &media);
        done.send(Done::Started(start, Ok(("Speakers".into(), 48_000, 2, None)))).unwrap();
        engine.tick();
        engine.play();
        let mut out = vec![0.0f32; 4_800 * 2];
        for block in out.chunks_mut(480 * 2) {
            processor.process(block, 2);
            // As a device paces its callbacks: the renderer has its thread meanwhile.
            std::thread::sleep(Duration::from_millis(10));
        }
        let loudest = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(loudest > 0.1, "the output is silent until the next edit (loudest {loudest})");
    }
}
