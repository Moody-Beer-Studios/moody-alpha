//! A simulated device pair, so that playback, meters and recording can be tried and
//! tested without hardware. It goes through the same code as a real device: the output
//! stamps and processes buffers, and the input pushes into the recorder's feed, both on
//! one virtual clock. It runs only when stepped by hand (`Drive::Stepped`, for tests) or
//! on a thread that keeps up with the wall clock (`Drive::RealTime`, for the app), or on a
//! thread that stands in for a real device's IO thread (`Drive::Device`, to measure with).
//!
//! The input plays a known signal (`signal`), and both sides have a fixed latency, so a
//! recording has something to compensate for.
//!
//! It can stand for several devices (`SimSpec`): one of each number of outputs, one that
//! fails to open, one that is unplugged while in use, so that choosing a device can be
//! tried without hardware. Their outputs all run at `RATE` on the one clock; an input may
//! run at a rate of its own (`SimSpec::input_at`), as a USB interface beside the built-in
//! speakers does.

use crate::device::Stats;
use crate::processor::Processor;
use crate::recorder::Feed;
use crate::workgroup::Workgroup;
use assert_no_alloc::assert_no_alloc;
use std::f64::consts::TAU;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const NAME: &str = "Simulated";
pub const RATE: u32 = 48_000;
/// The buffer size unless the engine is asked for another.
pub const BUFFER: usize = 256;
pub const OUTPUTS: u16 = 2;
pub const INPUTS: u16 = 2;
/// The output's own latency, without the buffer: 7 ms, a whole number of frames.
pub const OUTPUT_LATENCY_NS: u64 = 7_000_000;
/// The input's own latency, without the buffer: 5 ms, a whole number of frames.
pub const INPUT_LATENCY_NS: u64 = 5_000_000;
const INPUT_LATENCY_FRAMES: i64 = (INPUT_LATENCY_NS * RATE as u64 / 1_000_000_000) as i64;

/// The peak of each input channel's plucks: −6 and −18 dBFS.
pub const LEVELS: [f32; 2] = [0.501_187_2, 0.125_892_54];
pub const PLUCK_HZ: f64 = 220.0;
/// A pluck starts every `PLUCK_EVERY` seconds and dies away over `PLUCK_LEN`.
pub const PLUCK_EVERY: f64 = 0.5;
pub const PLUCK_LEN: f64 = 0.4;

/// A simulated device as it is listed: its name, how many outputs and inputs it has, and
/// whether it opens.
#[derive(Clone, Debug, PartialEq)]
pub struct SimSpec {
    pub name: String,
    pub outputs: u16,
    pub inputs: u16,
    pub opens: bool,
    /// The rate its input runs at: `RATE` unless `input_at` says otherwise.
    pub input_rate: u32,
    /// How far its input's stamps are behind the output's, in nanoseconds.
    pub input_behind_ns: u64,
}

impl SimSpec {
    pub fn new(name: &str, outputs: u16, inputs: u16) -> Self {
        Self { name: name.into(), outputs, inputs, opens: true, input_rate: RATE, input_behind_ns: 0 }
    }

    /// With its input at `rate`, while the output stays at `RATE`.
    pub fn input_at(self, rate: u32) -> Self {
        Self { input_rate: rate.max(1), ..self }
    }

    /// With its input stamped on a clock of its own, `secs` behind the output's, as ALSA's
    /// streams each count from their own start.
    pub fn input_clock_behind(self, secs: f64) -> Self {
        Self { input_behind_ns: (secs.max(0.0) * 1e9) as u64, ..self }
    }

    /// A device that is listed but fails whenever it is opened.
    pub fn broken(name: &str, outputs: u16, inputs: u16) -> Self {
        Self { opens: false, ..Self::new(name, outputs, inputs) }
    }

    /// What the device list says of it, for outputs or inputs.
    pub(crate) fn info(&self, outputs: bool, default: bool) -> crate::devices::DeviceInfo {
        crate::devices::DeviceInfo {
            name: self.name.clone(),
            channels: if outputs { self.outputs } else { self.inputs },
            rates: vec![if outputs { RATE } else { self.input_rate }],
            rate: if outputs { RATE } else { self.input_rate },
            buffers: Some((16, 4096)),
            default,
        }
    }
}

/// How the simulated device is run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drive {
    /// Only when `Engine::advance` is called, on the caller's thread.
    Stepped,
    /// On a thread of its own, as fast as the wall clock goes.
    RealTime,
    /// As `RealTime`, but the thread behaves as a real device's IO thread does: woken for
    /// each buffer when it is due, a real-time thread, and in a workgroup of its own that the
    /// engine hands on as a device's (macOS). So that `moody bench` measures what a device
    /// would, plug-in helpers and the pool's workers included.
    Device,
}

/// What input `channel` captured at frame `frame` of the virtual clock (frame 0 is when
/// the clock started; before that there is silence).
pub fn signal(channel: usize, frame: i64) -> f32 {
    signal_at(channel, frame as f64)
}

/// As `signal`, between frames: what an input at another rate samples.
pub fn signal_at(channel: usize, frame: f64) -> f32 {
    let Some(level) = LEVELS.get(channel) else { return 0.0 };
    if frame < 0.0 {
        return 0.0;
    }
    let t = (frame / RATE as f64) % PLUCK_EVERY;
    if t >= PLUCK_LEN {
        return 0.0;
    }
    let decay = (1.0 - t / PLUCK_LEN).powi(3);
    (level * (decay * (TAU * PLUCK_HZ * t).sin()) as f32).clamp(-1.0, 1.0)
}

/// The virtual clock in nanoseconds at a frame.
fn ns(frame: u64) -> u64 {
    (frame as u128 * 1_000_000_000 / RATE as u128) as u64
}

/// The two callbacks and what they own.
struct Core {
    processor: Option<Processor>,
    feed: Option<Feed>,
    /// Frames since the clock started.
    clock: u64,
    buffer: usize,
    out: Vec<f32>,
    input: Vec<f32>,
    /// The channels of the output and of the input open now.
    outputs: usize,
    inputs: usize,
    /// The rate of the input open now; the output's is `RATE`.
    input_rate: u32,
    /// How far the input's stamps are behind the output's.
    input_behind_ns: u64,
    stats: Arc<Stats>,
    /// Unplugged: no more callbacks until the device is started again.
    gone: Arc<AtomicBool>,
    /// The input alone unplugged: the output runs on, the input gives nothing.
    input_gone: Arc<AtomicBool>,
    /// The simulated MIDI ports, played on this clock.
    midi: Arc<crate::midi_io::SimMidi>,
}

impl Core {
    fn new(stats: Arc<Stats>, gone: Arc<AtomicBool>, input_gone: Arc<AtomicBool>, midi: Arc<crate::midi_io::SimMidi>) -> Self {
        let (out, input) = (Vec::new(), Vec::new());
        let (outputs, inputs) = (OUTPUTS as usize, INPUTS as usize);
        let mut core = Self {
            processor: None,
            feed: None,
            clock: 0,
            buffer: 0,
            out,
            input,
            outputs,
            inputs,
            input_rate: RATE,
            input_behind_ns: 0,
            stats,
            gone,
            input_gone,
            midi,
        };
        core.resize(BUFFER);
        core
    }

    /// One buffer of `frames` on both sides, the output first, as a device whose two
    /// callbacks come at the same moment.
    /// Returns whether the device made the callbacks.
    fn step(&mut self, frames: usize) -> bool {
        if self.gone.load(Relaxed) {
            return false;
        }
        let Some(processor) = &mut self.processor else { return false };
        // What was played on the MIDI ports before this buffer comes in now.
        // An input on a clock of its own: the output's (and MIDI's) runs ahead of it.
        let behind = self.input_behind_ns;
        self.midi.release(self.clock, |frame| ns(frame) + behind);
        let at = ns(self.clock);
        let started = Instant::now();
        processor.stamp(at + behind, OUTPUT_LATENCY_NS);
        processor.process(&mut self.out[..frames * self.outputs], self.outputs);
        self.stats.count(frames as u64, started.elapsed().as_nanos() as u64);
        self.midi.take_out();
        if let Some(feed) = self.feed.as_mut().filter(|_| !self.input_gone.load(Relaxed)) {
            // The input's own frames that fall in this buffer, counted at its rate since
            // the clock started; the first was captured one input latency before it is
            // handed over.
            let rate = self.input_rate as u64;
            let own = |clock: u64| (clock as u128 * rate as u128 / RATE as u128) as u64;
            let (first, end) = (own(self.clock), own(self.clock + frames as u64));
            let input = &mut self.input[..(end - first) as usize * self.inputs];
            let inputs = self.inputs;
            assert_no_alloc(|| {
                for (i, frame) in input.chunks_exact_mut(inputs).enumerate() {
                    let at = (first + i as u64) as f64 * RATE as f64 / rate as f64 - INPUT_LATENCY_FRAMES as f64;
                    for (c, s) in frame.iter_mut().enumerate() {
                        *s = signal_at(c, at);
                    }
                }
                feed.push(input, at, INPUT_LATENCY_NS);
            });
        }
        self.clock += frames as u64;
        self.midi.at(self.clock);
        true
    }

    fn set_feed(&mut self, feed: Option<Feed>, inputs: usize, rate: u32, behind_ns: u64) {
        self.input_behind_ns = behind_ns;
        if (inputs, rate) != (self.inputs, self.input_rate) {
            self.inputs = inputs;
            self.input_rate = rate;
            self.resize(self.buffer);
        }
        self.feed = feed;
    }

    fn resize(&mut self, buffer: usize) {
        self.buffer = buffer.max(1);
        self.out = vec![0.0; self.buffer * self.outputs];
        let most = self.buffer * self.input_rate as usize / RATE as usize + 2;
        self.input = vec![0.0; most * self.inputs];
    }
}

enum ToThread {
    /// The feed, with the channels, the rate and the clock of its input.
    Feed(Option<Feed>, usize, u32, u64),
    Stop,
}

enum State {
    Here(Box<Core>),
    Away {
        tx: mpsc::Sender<ToThread>,
        thread: JoinHandle<Box<Core>>,
    },
    /// Only while changing between the two.
    Moving,
}

/// Keeps up with the wall clock in whole buffers until told to stop, then hands the
/// callbacks back. As a device (`as_device`: its workgroup, if the system has them), it
/// becomes a real-time thread in that workgroup and wakes for each buffer as it falls due.
fn run(core: Box<Core>, inbox: mpsc::Receiver<ToThread>, as_device: Option<Option<Workgroup>>) -> Box<Core> {
    let period = core.buffer as f64 / RATE as f64;
    if as_device.is_some() {
        crate::workgroup::realtime(period);
    }
    let group = as_device.clone().flatten();
    let membership = group.clone().and_then(crate::workgroup::join);
    let cycles = group.filter(|_| membership.is_some());
    let core = keep_up(core, &inbox, as_device.is_some(), cycles.as_ref());
    if let Some(membership) = membership {
        crate::workgroup::leave(membership);
    }
    core
}

/// `cycles`: the workgroup whose cycles this thread begins and ends with each buffer.
fn keep_up(mut core: Box<Core>, inbox: &mpsc::Receiver<ToThread>, as_device: bool, cycles: Option<&Workgroup>) -> Box<Core> {
    let began = Instant::now();
    let base = core.clock;
    loop {
        loop {
            match inbox.try_recv() {
                // Made off the audio thread, as a real device's buffers are.
                Ok(ToThread::Feed(feed, inputs, rate, behind)) => core.set_feed(feed, inputs, rate, behind),
                Ok(ToThread::Stop) | Err(mpsc::TryRecvError::Disconnected) => return core,
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        let due = base + (began.elapsed().as_secs_f64() * RATE as f64) as u64;
        // More than a second behind (the machine slept): drop it, as a device would.
        if due > core.clock + RATE as u64 {
            core.clock = due - core.buffer as u64;
        }
        while core.clock + core.buffer as u64 <= due {
            if let Some(group) = cycles {
                crate::workgroup::cycle_start(group, core.buffer as f64 / RATE as f64);
            }
            core.step(core.buffer);
            if let Some(group) = cycles {
                crate::workgroup::cycle_end(group);
            }
        }
        if as_device {
            // Until the next buffer is due, as a device's thread is woken.
            let next = (core.clock + core.buffer as u64 - base) as f64 / RATE as f64;
            let wait = next - began.elapsed().as_secs_f64();
            if wait > 0.0 {
                std::thread::sleep(Duration::from_secs_f64(wait));
            }
        } else {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

/// The simulated device pair as the engine holds it.
pub(crate) struct SimDevice {
    drive: Drive,
    state: State,
    stats: Arc<Stats>,
    gone: Arc<AtomicBool>,
    input_gone: Arc<AtomicBool>,
    input_lost: Arc<AtomicBool>,
    /// Unplugged until plugged back in: opening fails meanwhile.
    output_out: bool,
    input_out: bool,
    /// The input is open (its feed is with the callbacks).
    pub input_open: bool,
    running: bool,
    /// The devices it stands for; the first is the system's default.
    pub specs: Vec<SimSpec>,
    /// The device whose output runs, and whose input is open.
    pub output_on: Option<SimSpec>,
    pub input_on: Option<SimSpec>,
    /// The simulated MIDI ports, on the device's clock.
    pub(crate) midi: Arc<crate::midi_io::SimMidi>,
    /// Its own workgroup, while it runs as a device (`Drive::Device`, macOS).
    workgroup: Option<Workgroup>,
}

impl SimDevice {
    pub fn new(drive: Drive, stats: Arc<Stats>) -> Self {
        let gone = Arc::new(AtomicBool::new(false));
        let input_gone = Arc::new(AtomicBool::new(false));
        let midi = Arc::new(crate::midi_io::SimMidi::default());
        let core = Core::new(stats.clone(), gone.clone(), input_gone.clone(), midi.clone());
        Self {
            drive,
            state: State::Here(Box::new(core)),
            stats,
            gone,
            input_gone,
            output_out: false,
            input_out: false,
            input_lost: Arc::new(AtomicBool::new(false)),
            input_open: false,
            running: false,
            specs: vec![SimSpec::new(NAME, OUTPUTS, INPUTS)],
            output_on: None,
            input_on: None,
            midi,
            workgroup: (drive == Drive::Device).then(|| Workgroup::without_device("Moody simulated device")).flatten(),
        }
    }

    /// The workgroup its thread is in while it runs as a device (`Drive::Device`, macOS).
    pub fn workgroup(&self) -> Option<Workgroup> {
        self.workgroup.clone().filter(|_| self.running)
    }

    /// What the devices list, outputs and inputs.
    pub fn list(&self) -> crate::devices::DeviceList {
        let outputs = self.specs.iter().filter(|s| s.outputs > 0);
        let inputs = self.specs.iter().filter(|s| s.inputs > 0);
        crate::devices::DeviceList {
            outputs: outputs.enumerate().map(|(n, s)| s.info(true, n == 0)).collect(),
            inputs: inputs.enumerate().map(|(n, s)| s.info(false, n == 0)).collect(),
        }
    }

    /// Takes the device `name` away, as a cable pulled: if it is in use, its streams are
    /// lost (E-7). Whether there was one.
    pub fn remove(&mut self, name: &str) -> bool {
        let before = self.specs.len();
        self.specs.retain(|s| s.name != name);
        let on = |spec: &Option<SimSpec>| spec.as_ref().is_some_and(|s| s.name == name);
        if on(&self.output_on) {
            self.gone.store(true, Relaxed);
            self.stats.lose();
        }
        if on(&self.input_on) || on(&self.output_on) {
            self.input_gone.store(true, Relaxed);
            self.input_lost.store(true, Relaxed);
        }
        self.specs.len() != before
    }

    /// Lists a device, as one plugged in.
    pub fn add(&mut self, spec: SimSpec) {
        self.specs.retain(|s| s.name != spec.name);
        self.specs.push(spec);
    }

    pub fn drive(&self) -> Drive {
        self.drive
    }

    pub fn running(&self) -> bool {
        self.running
    }

    /// Starts the output of `spec` with this processor and buffer size.
    pub fn start(&mut self, processor: Processor, buffer: usize, spec: SimSpec) {
        self.stop();
        self.gone.store(false, Relaxed);
        let State::Here(mut core) = std::mem::replace(&mut self.state, State::Moving) else { unreachable!() };
        core.processor = Some(processor);
        let outputs = spec.outputs.max(1) as usize;
        if core.buffer != buffer.max(1) || core.outputs != outputs {
            core.outputs = outputs;
            core.resize(buffer);
        }
        self.output_on = Some(spec);
        self.state = match self.drive {
            Drive::Stepped => State::Here(core),
            Drive::RealTime | Drive::Device => {
                let (tx, inbox) = mpsc::channel();
                let as_device = (self.drive == Drive::Device).then(|| self.workgroup.clone());
                let thread = std::thread::Builder::new().name("moody-sim".into()).spawn(move || run(core, inbox, as_device));
                match thread {
                    Ok(thread) => State::Away { tx, thread },
                    Err(e) => panic!("cannot start the simulated device: {e}"),
                }
            }
        };
        self.running = true;
    }

    /// Stops the output and hands its processor back. The input stays open.
    pub fn stop(&mut self) -> Option<Processor> {
        self.running = false;
        self.output_on = None;
        if let State::Away { .. } = self.state {
            let State::Away { tx, thread } = std::mem::replace(&mut self.state, State::Moving) else { unreachable!() };
            let _ = tx.send(ToThread::Stop);
            // A thread that panicked took its callbacks with it; start from nothing.
            let fresh = || Box::new(Core::new(self.stats.clone(), self.gone.clone(), self.input_gone.clone(), self.midi.clone()));
            let core = thread.join().unwrap_or_else(|_| fresh());
            self.state = State::Here(core);
        }
        match &mut self.state {
            State::Here(core) => core.processor.take(),
            _ => None,
        }
    }

    /// Connects the recorder's feed to the input callback of `spec`, or disconnects it.
    pub fn set_feed(&mut self, feed: Option<Feed>, spec: Option<SimSpec>) {
        self.input_open = feed.is_some();
        if self.input_open {
            self.input_lost.store(false, Relaxed);
            self.input_gone.store(false, Relaxed);
        }
        let inputs = spec.as_ref().map_or(INPUTS, |s| s.inputs.max(1)) as usize;
        let rate = spec.as_ref().map_or(RATE, |s| s.input_rate);
        let behind = spec.as_ref().map_or(0, |s| s.input_behind_ns);
        self.input_on = spec;
        match &mut self.state {
            State::Here(core) => core.set_feed(feed, inputs, rate, behind),
            State::Away { tx, .. } => {
                let _ = tx.send(ToThread::Feed(feed, inputs, rate, behind));
            }
            State::Moving => {}
        }
    }

    pub fn input_lost(&self) -> bool {
        self.input_open && self.input_lost.load(Relaxed)
    }

    /// Runs `frames` of output and input on this thread, in buffers of the set size, and
    /// adds what the output played to `heard` when given: interleaved stereo (the first two
    /// outputs), or every output when `all`. Does nothing unless the device is stepped and
    /// its output started.
    pub fn advance(&mut self, frames: u64, mut heard: Option<&mut Vec<f32>>, all: bool) {
        let State::Here(core) = &mut self.state else { return };
        let mut left = frames;
        while left > 0 {
            let n = left.min(core.buffer as u64);
            if core.step(n as usize)
                && let Some(heard) = heard.as_deref_mut()
            {
                let played = &core.out[..n as usize * core.outputs];
                if all {
                    heard.extend_from_slice(played);
                } else {
                    for frame in played.chunks_exact(core.outputs) {
                        heard.extend_from_slice(&[frame[0], frame.get(1).copied().unwrap_or(frame[0])]);
                    }
                }
            }
            left -= n;
        }
    }

    /// Pulls the plug of the output (which takes the input with it: they share a clock),
    /// or of the input alone, as a device error would: the streams report themselves lost
    /// and their callbacks stop. They stay away until `plug`.
    pub fn unplug(&mut self, output: bool, input: bool) {
        if output {
            self.output_out = true;
            self.gone.store(true, Relaxed);
            self.stats.lose();
        }
        if output || input {
            self.input_out = true;
            self.input_gone.store(true, Relaxed);
            self.input_lost.store(true, Relaxed);
        }
    }

    /// Plugs both back in: they can be opened again.
    pub fn plug(&mut self) {
        self.output_out = false;
        self.input_out = false;
        self.input_gone.store(false, Relaxed);
    }

    /// Whether the output, and the input, can be opened.
    pub fn plugged(&self) -> (bool, bool) {
        (!self.output_out, !self.input_out)
    }
}

impl Drop for SimDevice {
    fn drop(&mut self) {
        self.stop();
    }
}
