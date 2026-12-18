//! MIDI ports, recording and capture (I-1, R-1, R-7), on the main thread.
//!
//! The ports' events go on one ring to the audio thread (`midi::LiveIn`), which plays them
//! through armed instruments and passes each on with the transport position its player
//! heard (`midi::Heard`). Here those are taken in (`pump`, from `Engine::tick` and each
//! simulated step) and kept: for the recording in progress, from its start, and for
//! capture, the last `capture_secs` of each armed track's MIDI.
//!
//! Real ports go through `midir` (CoreMIDI, ALSA, WinMM), every input port opened when MIDI
//! is wanted and listed again once a second; an event is stamped with the time it came
//! in, on the clock the audio device stamps its buffers with (the host clock on macOS,
//! `device::shared_ns` elsewhere). The simulated ports (`SimMidi`) stand for a keyboard and an
//! output; tests play them with timed messages on the simulated device's clock.

use crate::midi::{Heard, LiveIn, RawMidi};
use crate::midi_out::{Inbox, OutThread, SentMidi, port_key};
use moody_model::{Control, ControlKind, MidiIn, Note, TRACKPAD_PORT, TrackId};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

/// The MIDI ports there are, by name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MidiPorts {
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
}

/// The simulated ports' names.
pub const SIM_INPUT: &str = "Simulated Keys";
pub const SIM_OUTPUT: &str = "Simulated MIDI Out";

/// Room on the ring to the audio thread.
const RING: usize = 4096;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The simulated ports, shared with the simulated device, which hands each message to the
/// audio thread's ring once its clock has passed the message's frame.
#[derive(Default)]
pub(crate) struct SimMidi {
    /// (frame, port, message), in order.
    queue: Mutex<Vec<(u64, u16, [u8; 3])>>,
    ring: Mutex<Option<rtrb::Producer<RawMidi>>>,
    /// The device's clock, frames.
    clock: AtomicU64,
    /// What the audio thread sends to the ports, and what reached the simulated output.
    out: Mutex<Option<Inbox>>,
    sent: Mutex<Vec<SentMidi>>,
}

impl SimMidi {
    /// After a buffer: what the audio thread sent to the simulated output port is kept,
    /// with its time; what went to a port that is not there is lost, as on a real system.
    pub(crate) fn take_out(&self) {
        let mut out = lock(&self.out);
        let Some(out) = out.as_mut() else { return };
        let ours = port_key(SIM_OUTPUT);
        let mut sent = lock(&self.sent);
        while let Ok(m) = out.pop() {
            if m.port == ours {
                sent.push(SentMidi { at_ns: m.at_ns, bytes: m.bytes });
            }
        }
    }

    /// At the start of a buffer at `clock`: what came in before it goes to the ring.
    pub(crate) fn release(&self, clock: u64, ns: impl Fn(u64) -> u64) {
        self.clock.store(clock, Relaxed);
        let mut queue = lock(&self.queue);
        let due = queue.partition_point(|(frame, ..)| *frame < clock);
        if due == 0 {
            return;
        }
        let mut ring = lock(&self.ring);
        for (frame, port, bytes) in queue.drain(..due) {
            if let Some(ring) = ring.as_mut() {
                let _ = ring.push(RawMidi { at_ns: ns(frame), port, bytes });
            }
        }
    }

    /// Where the device's clock is now, which `play` counts from.
    pub(crate) fn at(&self, clock: u64) {
        self.clock.store(clock, Relaxed);
    }

    fn play(&self, after_frames: u64, port: u16, bytes: [u8; 3]) {
        let frame = self.clock.load(Relaxed) + after_frames;
        let mut queue = lock(&self.queue);
        let at = queue.partition_point(|(f, ..)| *f <= frame);
        queue.insert(at, (frame, port, bytes));
    }
}

/// An open real input: its connections, one a port.
struct Real {
    /// Kept for as long as the ports are to be heard: dropping one closes it.
    _connections: Vec<midir::MidiInputConnection<()>>,
    names: Vec<String>,
}

/// One armed track's MIDI as capture keeps it.
struct Held {
    track: TrackId,
    input: MidiIn,
    events: VecDeque<Heard>,
}

/// A recording's MIDI for one track, as it came.
struct Taking {
    track: TrackId,
    input: MidiIn,
    events: Vec<Heard>,
}

/// What a track's MIDI recording, or a stretch of capture, brought: its notes (on, off and
/// the note) and controller events, in seconds on the timeline.
#[derive(Clone, Debug, PartialEq)]
pub struct MidiTake {
    pub track: TrackId,
    pub notes: Vec<(f64, f64, Note)>,
    pub controls: Vec<(f64, Control)>,
    /// For a capture: where its first and last messages are, and whether the transport
    /// played; for a recording, where the recording began and ended.
    pub from: f64,
    pub until: f64,
    pub playing: bool,
    /// For a recording round a loop (R-6): which pass of it this is, from 0, and where the
    /// transport had got to when the loop went round and ended it; `None` for the pass
    /// that was stopped, and without a loop.
    pub pass: usize,
    pub ended: Option<f64>,
}

/// A controller moved, or a note struck or let go, on a port: what plays the values tied
/// to MIDI (a pedal board's), and what a learn ties.
#[derive(Clone, Debug, PartialEq)]
pub struct ControlIn {
    pub port: String,
    /// 0 to 15.
    pub ch: u8,
    pub bytes: [u8; 3],
}

/// A note struck for step input: when (nanoseconds on the device's clock), its channel
/// from 0, its pitch and its velocity; `pad` when the trackpad struck it, whose chord ends
/// when every finger has lifted rather than after a while.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepNote {
    pub at_ns: u64,
    pub ch: u8,
    pub pitch: u8,
    pub vel: u8,
    pub pad: bool,
}

/// Where the trackpad's messages go: the ring of the real ports, or the simulated ones'
/// queue, at its place among the ports.
enum PadSink {
    Real(Arc<Mutex<rtrb::Producer<RawMidi>>>, u16),
    Sim(Arc<SimMidi>, u16),
}

/// Now, on the clock the ports' messages are stamped with.
fn pad_now_ns() -> u64 {
    #[cfg(target_os = "macos")]
    return crate::midi_out::host_ns().unwrap_or(0);
    #[cfg(not(target_os = "macos"))]
    crate::device::shared_ns()
}

/// The trackpad as an input port (`#trackpad`): what plays it hands its notes here, from any
/// thread. Nothing goes anywhere until the ports are open.
#[derive(Clone, Default)]
pub struct TrackpadIn {
    sink: Arc<Mutex<Option<PadSink>>>,
}

impl TrackpadIn {
    /// Sends a message on the trackpad's port now. Whether the port is open.
    pub fn send(&self, bytes: [u8; 3]) -> bool {
        match &*lock(&self.sink) {
            Some(PadSink::Real(ring, port)) => {
                let at_ns = pad_now_ns();
                lock(ring).push(RawMidi { at_ns, port: *port, bytes }).is_ok()
            }
            Some(PadSink::Sim(sim, port)) => {
                sim.play(0, *port, bytes);
                true
            }
            None => false,
        }
    }
}

pub(crate) struct MidiIo {
    pub(crate) sim: Option<Arc<SimMidi>>,
    real: Option<Real>,
    pub(crate) ports: MidiPorts,
    wanted: bool,
    heard: Option<rtrb::Consumer<Heard>>,
    /// The port names the audio thread was given, in its order.
    open: Vec<String>,
    recording: Option<Vec<Taking>>,
    capture_secs: f64,
    held: Vec<Held>,
    /// While the Editor's step input is on: what it hears, and the notes struck since it
    /// last asked.
    step: Option<(MidiIn, Vec<StepNote>)>,
    /// The track the trackpad plays (`#trackpad`), which hears its port beside its own
    /// input, and where the port's messages go.
    pad: Option<TrackId>,
    pad_in: TrackpadIn,
    /// Where the window's playhead stands, which MIDI played while stopped lands at, and a
    /// count of its moves while stopped (each begins another stretch).
    playhead: f64,
    moves: u64,
    /// The run and playhead move of the last message, and where a standing stretch began.
    last: Option<(u64, u64)>,
    stand: Option<(u64, f64)>,
    /// The ring of what goes to the ports, until the thread that sends it is started.
    out_ring: Option<Inbox>,
    out_thread: Option<OutThread>,
    /// The output ports the project's tracks play to, and the outputs there were when they
    /// were last opened.
    outputs_wanted: Vec<String>,
    outputs_seen: Vec<String>,
    /// While values are tied to MIDI or one is being learnt: the controllers and notes heard
    /// since last asked.
    controls: Option<Vec<ControlIn>>,
}

impl MidiIo {
    pub(crate) fn new(sim: Option<Arc<SimMidi>>) -> Self {
        Self {
            out_ring: None,
            out_thread: None,
            outputs_wanted: Vec::new(),
            outputs_seen: Vec::new(),
            sim,
            real: None,
            ports: MidiPorts::default(),
            wanted: false,
            heard: None,
            open: Vec::new(),
            recording: None,
            capture_secs: crate::CAPTURE_SECS,
            held: Vec::new(),
            step: None,
            pad: None,
            pad_in: TrackpadIn::default(),
            playhead: 0.0,
            moves: 0,
            last: None,
            stand: None,
            controls: None,
        }
    }

    /// Starts or stops keeping the controllers and notes heard, for `take_controls`.
    pub(crate) fn set_controls(&mut self, on: bool) {
        if on != self.controls.is_some() {
            self.controls = on.then(Vec::new);
        }
    }

    /// The controllers and notes heard since the last call, oldest first.
    pub(crate) fn take_controls(&mut self) -> Vec<ControlIn> {
        self.pump();
        self.controls.as_mut().map(std::mem::take).unwrap_or_default()
    }

    pub(crate) fn set_heard(&mut self, heard: Option<rtrb::Consumer<Heard>>) {
        self.heard = heard;
    }

    /// Where what the audio thread sends to the ports comes out: the simulated output
    /// takes it at once; for real ports it waits for the thread that sends it.
    pub(crate) fn set_out(&mut self, ring: Option<Inbox>) {
        match &self.sim {
            Some(sim) => *lock(&sim.out) = ring,
            None => self.out_ring = ring,
        }
    }

    /// The output ports the project's tracks play to (I-5): real ones are opened on the
    /// thread that sends to them, started the first time one is wanted, and opened again
    /// when the system's outputs change (one plugged in again is another endpoint).
    pub(crate) fn want_outputs(&mut self, names: Vec<String>) {
        if names == self.outputs_wanted {
            return;
        }
        self.outputs_wanted = names;
        self.open_outputs();
    }

    fn open_outputs(&mut self) {
        if self.sim.is_some() || self.outputs_wanted.is_empty() && self.out_thread.is_none() {
            return;
        }
        if self.out_thread.is_none() {
            let Some(ring) = self.out_ring.take() else { return };
            self.out_thread = OutThread::spawn(ring);
        }
        self.ports = self.list();
        self.outputs_seen = self.ports.outputs.clone();
        if let Some(thread) = &self.out_thread {
            thread.open(self.outputs_wanted.clone());
        }
    }

    /// What reached the simulated output port since the last call, with when it was to
    /// leave on the simulated device's clock.
    pub(crate) fn sent(&self) -> Vec<SentMidi> {
        self.sim.as_ref().map(|s| std::mem::take(&mut *lock(&s.sent))).unwrap_or_default()
    }

    /// The ports there are now: the simulated ones, or the system's.
    fn list(&self) -> MidiPorts {
        if self.sim.is_some() {
            return MidiPorts { inputs: vec![SIM_INPUT.into()], outputs: vec![SIM_OUTPUT.into()] };
        }
        let inputs = midir::MidiInput::new("Moody").map(|m| m.ports().iter().filter_map(|p| m.port_name(p).ok()).collect());
        let outputs = midir::MidiOutput::new("Moody").map(|m| m.ports().iter().filter_map(|p| m.port_name(p).ok()).collect());
        MidiPorts { inputs: inputs.unwrap_or_default(), outputs: outputs.unwrap_or_default() }
    }

    /// The input ports to open: those listed and Moody's own, the trackpad played as pads
    /// and a Piano's face played. It is not listed: only the Trackpad view and a Piano's
    /// face play it, each to its own track.
    fn to_open(&self, listed: &[String]) -> Vec<String> {
        let mut names = listed.to_vec();
        names.push(TRACKPAD_PORT.into());
        names
    }

    /// Opens every input port, or again those there are now; the audio thread gets them.
    /// Whether the ports it hears changed (and `live` is to be sent).
    pub(crate) fn open(&mut self) -> Option<Box<LiveIn>> {
        self.wanted = true;
        self.ports = self.list();
        let wanted = self.to_open(&self.ports.inputs);
        if wanted == self.open && (self.real.is_some() || self.sim.as_ref().is_some_and(|s| lock(&s.ring).is_some())) {
            return None;
        }
        let (producer, consumer) = rtrb::RingBuffer::new(RING);
        self.open = wanted;
        match &self.sim {
            Some(sim) => {
                *lock(&sim.ring) = Some(producer);
                let at = self.open.iter().position(|p| p == TRACKPAD_PORT);
                *lock(&self.pad_in.sink) = at.map(|at| PadSink::Sim(sim.clone(), at as u16));
            }
            None => {
                let (real, pad) = connect(&self.open, producer);
                *lock(&self.pad_in.sink) = pad;
                self.real = Some(real);
            }
        }
        if let Some(real) = &self.real {
            self.open = real.names.clone();
        }
        Some(Box::new(LiveIn { events: consumer, ports: self.open.clone() }))
    }

    /// Lists the ports again (about once a second while MIDI is wanted, for real ones) and
    /// opens what came or went; what the audio thread should hear then.
    pub(crate) fn refresh(&mut self) -> Option<Box<LiveIn>> {
        if !self.wanted() || self.sim.is_some() {
            return None;
        }
        let now = self.list();
        if !self.outputs_wanted.is_empty() && now.outputs != self.outputs_seen {
            self.open_outputs();
        }
        if !self.wanted {
            self.ports.outputs = now.outputs;
            return None;
        }
        if self.to_open(&now.inputs) == self.open {
            self.ports = now;
            return None;
        }
        self.real = None;
        self.open()
    }

    /// Whether the ports are to be listed again now and then: an input is open, or an
    /// output wanted.
    pub(crate) fn wanted(&self) -> bool {
        self.wanted || !self.outputs_wanted.is_empty()
    }

    /// Plays `bytes` on the simulated input port `port`, `after` frames of the device's
    /// clock from now.
    pub(crate) fn sim_play(&self, port: &str, after: u64, bytes: [u8; 3]) -> bool {
        let (Some(sim), Some(index)) = (&self.sim, self.open.iter().position(|p| p == port)) else { return false };
        sim.play(after, index as u16, bytes);
        true
    }

    pub(crate) fn set_playhead(&mut self, secs: f64) {
        if (secs - self.playhead).abs() > 1e-9 {
            self.playhead = secs;
            self.moves += 1;
        }
    }

    /// Takes in what the audio thread passed on.
    pub(crate) fn pump(&mut self) {
        let Some(heard) = &mut self.heard else { return };
        while let Ok(e) = heard.pop() {
            // The end of a pass of the loop, as where it ended: kept by every track that
            // is recorded, whose passes are counted by it, and for capture by every track
            // that played in the pass.
            if e.bytes == crate::midi::PASS_END {
                let in_pass = |last: Option<&Heard>| last.is_some_and(|l| l.run == e.run && l.playing);
                for take in self.recording.iter_mut().flatten() {
                    take.events.push(e);
                }
                for held in self.held.iter_mut().filter(|h| in_pass(h.events.back())) {
                    held.events.push_back(e);
                }
                continue;
            }
            let port = self.open.get(e.port as usize).map_or("", String::as_str);
            let ch = e.bytes[0] & 15;
            if let Some(controls) = &mut self.controls
                && matches!(e.bytes[0] & 0xf0, 0x80 | 0x90 | 0xb0)
                && controls.len() < 1024
            {
                controls.push(ControlIn { port: port.to_string(), ch, bytes: e.bytes });
            }
            // Played while stopped: at the playhead, a stretch from the first message.
            let key = (e.run, self.moves);
            let e = if e.playing {
                e
            } else {
                if self.last.is_none_or(|k| k != key) || self.stand.is_none() {
                    self.stand = Some((e.at_ns, self.playhead));
                }
                let (first, at) = self.stand.expect("set above");
                Heard { pos: at + (e.at_ns.saturating_sub(first)) as f64 / 1e9, ..e }
            };
            self.last = Some(key);
            let (pad, pad_track) = (port == TRACKPAD_PORT, self.pad);
            let hears = |track: TrackId, input: &MidiIn| input.hears(port, ch) || pad && pad_track == Some(track);
            if let Some((input, struck)) = &mut self.step
                && (input.hears(port, ch) || pad && pad_track.is_some())
                && e.bytes[0] & 0xf0 == 0x90
                && e.bytes[2] > 0
            {
                struck.push(StepNote { at_ns: e.at_ns, ch, pitch: e.bytes[1], vel: e.bytes[2], pad });
            }
            let mut taken: Vec<TrackId> = Vec::new();
            if let Some(takes) = &mut self.recording {
                for take in takes.iter_mut().filter(|t| hears(t.track, &t.input)) {
                    take.events.push(e);
                    taken.push(take.track);
                }
            }
            for held in self.held.iter_mut().filter(|h| hears(h.track, &h.input) && !taken.contains(&h.track)) {
                held.events.push_back(e);
                let oldest = e.at_ns.saturating_sub((self.capture_secs * 1e9) as u64);
                while held.events.front().is_some_and(|f| f.at_ns < oldest) {
                    held.events.pop_front();
                }
            }
        }
    }

    /// Keeps the last `secs` of these tracks' MIDI from now; a track no longer listed lets
    /// go of what it held.
    pub(crate) fn set_capture(&mut self, secs: f64, tracks: Vec<(TrackId, MidiIn)>) {
        if secs != self.capture_secs {
            self.held.clear();
            self.capture_secs = secs;
        }
        self.held.retain(|h| tracks.iter().any(|(t, i)| *t == h.track && *i == h.input));
        for (track, input) in tracks {
            if !self.held.iter().any(|h| h.track == track) {
                self.held.push(Held { track, input, events: VecDeque::new() });
            }
        }
    }

    /// Seconds of MIDI capture holds, of the track holding most: from its first message
    /// to its last.
    pub(crate) fn capture_held(&self) -> f64 {
        let span = |h: &Held| match (h.events.front(), h.events.back()) {
            (Some(a), Some(b)) => (b.at_ns - a.at_ns) as f64 / 1e9,
            _ => 0.0,
        };
        self.held.iter().map(span).fold(0.0, f64::max)
    }

    /// Hands out what capture holds, a take per stretch and track, oldest first, and
    /// forgets it. A stretch is a run of the transport, or a stand at one place.
    pub(crate) fn capture(&mut self) -> Vec<MidiTake> {
        let mut out = Vec::new();
        for held in &mut self.held {
            let events: Vec<Heard> = held.events.drain(..).collect();
            let mut start = 0;
            for i in 1..=events.len() {
                let split = i == events.len() || events[i].run != events[i - 1].run || events[i].playing != events[i - 1].playing;
                if split {
                    let run = &events[start..i];
                    if run.iter().any(|e| e.bytes[0] & 0xf0 == 0x90 || (0xb0..0xf0).contains(&(e.bytes[0] & 0xf0))) {
                        let (from, until) = (run[0].pos, run[run.len() - 1].pos);
                        out.push((run[0].at_ns, take(held.track, run, from, until, run[0].playing)));
                    }
                    start = i;
                }
            }
        }
        // By when they were played, not where: of a loop's passes the last one played is
        // the last take, which lands last and so plays.
        out.sort_by_key(|(at_ns, _)| *at_ns);
        out.into_iter().map(|(_, take)| take).collect()
    }

    /// The track the trackpad plays, which hears its port while it does.
    pub(crate) fn set_pad(&mut self, track: Option<TrackId>) {
        self.pump();
        self.pad = track;
    }

    pub(crate) fn trackpad_in(&self) -> TrackpadIn {
        self.pad_in.clone()
    }

    /// Starts or stops keeping the notes struck on `input`, for step input.
    pub(crate) fn set_step(&mut self, input: Option<MidiIn>) {
        self.pump();
        match (input, &mut self.step) {
            (Some(input), Some((was, _))) => *was = input,
            (input, step) => *step = input.map(|i| (i, Vec::new())),
        }
    }

    /// The notes struck for step input since the last call, oldest first.
    pub(crate) fn step_notes(&mut self) -> Vec<StepNote> {
        self.pump();
        self.step.as_mut().map(|(_, struck)| std::mem::take(struck)).unwrap_or_default()
    }

    /// Starts keeping what these tracks hear, from now.
    pub(crate) fn record(&mut self, tracks: Vec<(TrackId, MidiIn)>) {
        self.recording = Some(tracks.into_iter().map(|(track, input)| Taking { track, input, events: Vec::new() }).collect());
    }

    pub(crate) fn recording(&self) -> bool {
        self.recording.is_some()
    }

    /// While recording, the track the trackpad's port plays keeps what it plays, if it is not
    /// being recorded already: by that port alone, as its input that names a track hears
    /// no port.
    pub(crate) fn keep_pad(&mut self) {
        let (Some(track), Some(takes)) = (self.pad, &mut self.recording) else { return };
        if !takes.iter().any(|t| t.track == track) {
            let input = MidiIn { track: Some(track), ..MidiIn::default() };
            takes.push(Taking { track, input, events: Vec::new() });
        }
    }

    /// What the recording has heard so far, a take per track of the pass being played,
    /// from `from`: the notes still held end at `until`. The recording goes on.
    pub(crate) fn live(&mut self, from: f64, until: f64) -> Vec<MidiTake> {
        self.pump();
        let Some(takes) = &self.recording else { return Vec::new() };
        let pass = |t: &Taking| {
            let last = t.events.iter().rposition(|e| e.bytes == crate::midi::PASS_END).map_or(0, |i| i + 1);
            take(t.track, &t.events[last..], from, until, true)
        };
        takes.iter().map(pass).collect()
    }

    /// Ends the recording: each track's notes and events, the notes still held ended at
    /// `until`, between `from` and `until`. Round a loop (R-6) a track has a take for each
    /// pass, in order: a note held across the loop point ends with its pass.
    pub(crate) fn finish(&mut self, from: f64, until: f64) -> Vec<MidiTake> {
        self.pump();
        let takes = self.recording.take().unwrap_or_default();
        let mut out = Vec::new();
        for t in takes {
            let passes: Vec<&[Heard]> = t.events.split(|e| e.bytes == crate::midi::PASS_END).collect();
            let ends: Vec<f64> = t.events.iter().filter(|e| e.bytes == crate::midi::PASS_END).map(|e| e.pos).collect();
            for (pass, events) in passes.into_iter().enumerate() {
                let ended = ends.get(pass).copied();
                let made = take(t.track, events, from, ended.unwrap_or(until), true);
                out.push(MidiTake { pass, ended, ..made });
            }
        }
        out
    }
}

/// The notes and events of `events`, a note-on paired with the next note-off of its key
/// (one still held ends at `until`; an off whose on came before is passed over).
fn take(track: TrackId, events: &[Heard], from: f64, until: f64, playing: bool) -> MidiTake {
    let mut notes = Vec::new();
    let mut controls = Vec::new();
    let mut open: Vec<(u8, u8, f64, u8)> = Vec::new();
    let mut bank: [Option<(u8, u8)>; 16] = [None; 16];
    for e in events {
        let [status, a, b] = e.bytes;
        let ch = status & 15;
        match status & 0xf0 {
            0x90 if b > 0 => open.push((ch, a, e.pos, b)),
            0x80 | 0x90 => {
                if let Some(i) = open.iter().position(|o| o.0 == ch && o.1 == a) {
                    let (_, pitch, on, vel) = open.remove(i);
                    let off_vel = if status & 0xf0 == 0x80 { b } else { moody_model::midi::OFF_VELOCITY };
                    notes.push((on, e.pos.max(on), Note { ch, off_vel, ..Note::new(0, 1, pitch, vel) }));
                }
            }
            0xb0 if a == 0 || a == 32 => {
                let (msb, lsb) = bank[ch as usize].unwrap_or((0, 0));
                bank[ch as usize] = Some(if a == 0 { (b, lsb) } else { (msb, b) });
            }
            0xb0 => controls.push((e.pos, Control { at: 0, ch, kind: ControlKind::Cc(a), value: b as u16 })),
            0xe0 => {
                controls.push((e.pos, Control { at: 0, ch, kind: ControlKind::PitchBend, value: a as u16 | (b as u16) << 7 }))
            }
            0xd0 => controls.push((e.pos, Control { at: 0, ch, kind: ControlKind::Pressure, value: a as u16 })),
            0xc0 => {
                let bank = bank[ch as usize].map(|(m, l)| m as u16 * 128 + l as u16);
                controls.push((e.pos, Control { at: 0, ch, kind: ControlKind::Program { bank }, value: a as u16 }));
            }
            _ => {}
        }
    }
    let end = until.max(from);
    for (ch, pitch, on, vel) in open {
        notes.push((on, end.max(on), Note { ch, ..Note::new(0, 1, pitch, vel) }));
    }
    notes.sort_by(|a, b| a.0.total_cmp(&b.0));
    MidiTake { track, notes, controls, from, until, playing, pass: 0, ended: None }
}

/// Connects every input port named, each message pushed on the ring with the time it came;
/// the trackpad's port is Moody's own, pushed on the same ring by what plays it.
fn connect(names: &[String], producer: rtrb::Producer<RawMidi>) -> (Real, Option<PadSink>) {
    let producer = Arc::new(Mutex::new(producer));
    let mut connections = Vec::new();
    let mut open = Vec::new();
    let mut pad = None;
    for name in names {
        if name == TRACKPAD_PORT {
            pad = Some(PadSink::Real(producer.clone(), open.len() as u16));
            open.push(name.clone());
            continue;
        }
        let Ok(input) = midir::MidiInput::new("Moody") else { continue };
        let Some(port) = input.ports().into_iter().find(|p| input.port_name(p).ok().as_deref() == Some(name)) else { continue };
        let index = open.len() as u16;
        let ring = producer.clone();
        let callback = move |stamp_us: u64, message: &[u8], _: &mut ()| {
            // System messages (clock, sysex) are not played.
            let (Some(&status), true) = (message.first(), message.len() <= 3) else { return };
            if !(0x80..0xf0).contains(&status) {
                return;
            }
            let mut bytes = [0u8; 3];
            bytes[..message.len()].copy_from_slice(message);
            #[cfg(target_os = "macos")]
            let at_ns = stamp_us.saturating_mul(1000);
            #[cfg(not(target_os = "macos"))]
            let at_ns = {
                let _ = stamp_us;
                crate::device::shared_ns()
            };
            let _ = lock(&ring).push(RawMidi { at_ns, port: index, bytes });
        };
        if let Ok(connection) = input.connect(&port, "Moody", callback, ()) {
            connections.push(connection);
            open.push(name.clone());
        }
    }
    (Real { _connections: connections, names: open }, pad)
}
