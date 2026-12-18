//! MIDI in the engine (I-1): what a plan gives each track's instrument, and the audio
//! thread's side of it.
//!
//! A track's instrument is the first fx of its chain that takes notes (`Fx::takes_notes`),
//! not bypassed. The plan holds the track's notes and controller events as heard (each
//! MIDI piece that plays, cut by the piece, its velocities scaled by the item's gain), in
//! seconds and in order; the processor hands each block's share to the instrument with
//! the frame it falls on, sample-accurately, as the chain runs (`Fx::notes`).
//!
//! No note is left hanging: the processor keeps which notes it started on each instrument
//! (by its instance, so across plan swaps) and ends them at frame 0 of the next block it
//! runs after a start, stop, seek or loop, after a swap that changed what the track plays
//! (an edit, a mute), and at the end of a render's range. The notes are kept with the
//! instance (`Held`), so that a track rendered ahead and taken live ends what the renderer
//! started: on its own at a stop, and at once when taken while the transport stands (an
//! editor opened after a stop). A start in the middle of the
//! song chases the controllers: the last value of every controller, the pitch bend, the
//! pressure and the program (with its bank) before the start are sent at frame 0. Notes
//! are not chased: one that began before the start is not heard (DESIGN §10 leaves it
//! open; a sustained pad is the case that would want it).
//!
//! Live input: the MIDI ports' events come in on a ring (`LiveIn`) and an armed track
//! that takes MIDI plays what it hears through its instrument, at frame 0 of the next
//! block ("thru"), whatever the monitoring setting: without it an instrument cannot be
//! played at all, and a synth is silent until it is played, so it cannot feed back as a
//! microphone does. Every event also goes out (`Heard`) with the transport position its
//! player heard when playing it, for recording and capture.

use crate::midi_out::{Inbox, OutMsg, Outbox};
use crate::plan::{Held, PlanFx};
use moody_dsp::midi::{MidiEvent, Transport};
use moody_model::{ControlKind, LaneId, MidiIn, TempoMap, Track};
use std::sync::Arc;

/// A message the plan plays at `secs` on the transport.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlanEvent {
    pub secs: f64,
    pub bytes: [u8; 3],
}

/// What a track's instrument, or the hardware port it plays to, gets from the plan.
pub(crate) struct PlanMidi {
    /// The instrument's place in the track's chain as the plan has it, when its MIDI goes
    /// there.
    pub instrument: Option<usize>,
    /// The hardware port its MIDI goes to instead (I-5): every message on its channel.
    pub port: Option<PlanPort>,
    pub events: Vec<PlanEvent>,
    /// Of `events`, so that a swap can tell whether what the track plays changed.
    pub hash: u64,
    /// What it hears of the live input, while armed.
    pub thru: Option<MidiIn>,
    /// `track_key` of its track: whom a note sounded from the window is for.
    pub track: u64,
    /// `track_key` of the track whose Modular's MIDI out it plays, a block late.
    pub from: Option<u64>,
}

/// What tells a track apart on the audio thread.
pub(crate) fn track_key(track: moody_model::TrackId) -> u64 {
    crate::midi_out::port_key(&track.to_string())
}

/// A track's hardware output as the audio thread knows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PlanPort {
    /// `midi_out::port_key` of its name.
    pub port: u64,
    /// What tells its sounding notes apart: the port and the track, with the top bit set,
    /// which no instance's address has.
    pub key: usize,
    /// 0–15: what it plays thru goes there too.
    pub channel: u8,
}

/// Messages at the same time: note-offs first, so that a note played again is played
/// again; then a bank and its program, so that a pedal loads its preset before a
/// controller picks its snapshot; then the other controllers, so that a note hears the
/// controller set with it; then notes.
fn rank(bytes: [u8; 3]) -> u8 {
    match (bytes[0] & 0xf0, bytes[1]) {
        (0x80, _) => 0,
        (0xb0, 0 | 32) => 1,
        (0xc0, _) => 2,
        (0x90, _) => 4,
        _ => 3,
    }
}

/// The messages of a controller event: a program with a bank selects it first.
fn control_bytes(c: &moody_model::Control) -> ([[u8; 3]; 3], usize) {
    let ch = c.ch & 15;
    let v = c.value;
    match c.kind {
        ControlKind::Cc(n) => ([[0xb0 | ch, n & 127, v.min(127) as u8], [0; 3], [0; 3]], 1),
        ControlKind::PitchBend => ([[0xe0 | ch, (v & 127) as u8, ((v >> 7) & 127) as u8], [0; 3], [0; 3]], 1),
        ControlKind::Pressure => ([[0xd0 | ch, v.min(127) as u8, 0], [0; 3], [0; 3]], 1),
        ControlKind::Program { bank: None } => ([[0xc0 | ch, v.min(127) as u8, 0], [0; 3], [0; 3]], 1),
        ControlKind::Program { bank: Some(b) } => {
            ([[0xb0 | ch, 0, ((b >> 7) & 127) as u8], [0xb0 | ch, 32, (b & 127) as u8], [0xc0 | ch, v.min(127) as u8, 0]], 3)
        }
    }
}

/// What `track` gives its instrument, if its chain has one, or the hardware port it plays
/// to (whose instrument then hears none): its MIDI pieces and controller lanes when
/// `heard` (not muted away, not frozen), and the live input while armed.
#[allow(clippy::too_many_arguments)]
pub(crate) fn plan(
    track: &Track,
    fx: &[PlanFx],
    heard: bool,
    audition: Option<LaneId>,
    mutes: &[crate::plan::RecordMute],
    tempo: &TempoMap,
) -> Option<PlanMidi> {
    let out = track.props.midi_out.as_ref().filter(|_| track.props.freeze.is_none());
    let port = out.map(|o| {
        let port = crate::midi_out::port_key(&o.port);
        let track = crate::midi_out::port_key(&track.id.to_string());
        PlanPort { port, key: (port ^ track.rotate_left(17)) as usize | 1 << (usize::BITS - 1), channel: o.channel & 15 }
    });
    let instrument = match port {
        Some(_) => None,
        None => Some(fx.iter().position(|f| f.notes && !f.bypass)?),
    };
    let mut events = Vec::new();
    if heard {
        // What plays is the model's to say (`Track::played_midi`): the pieces across the
        // lanes, cut and chased where they meet, velocities scaled.
        let played = match mutes.iter().find(|m| m.track == track.id) {
            Some(m) => track.played_midi_silent(audition, m.from, m.until, tempo),
            None => track.played_midi(audition, tempo),
        };
        for n in &played.notes {
            let (ch, pitch) = (n.note.ch & 15, n.note.pitch);
            events.push(PlanEvent { secs: n.on, bytes: [0x90 | ch, pitch, n.vel] });
            events.push(PlanEvent { secs: n.off, bytes: [0x80 | ch, pitch, n.note.off_vel] });
        }
        for c in &played.controls {
            let (bytes, count) = control_bytes(&c.control);
            events.extend(bytes[..count].iter().map(|b| PlanEvent { secs: c.at, bytes: *b }));
        }
    }
    if heard {
        crate::midi_lanes::events(&track.automation, &mut events);
    }
    if let Some(out) = out {
        // A port and a channel: every message on that channel.
        for e in &mut events {
            e.bytes[0] = (e.bytes[0] & 0xf0) | (out.channel & 15);
        }
    }
    events.sort_by(|a, b| a.secs.total_cmp(&b.secs).then(rank(a.bytes).cmp(&rank(b.bytes))));
    // FNV-1a over the notes it plays: a change of controllers alone (a lane drawn while
    // playing) leaves the notes that sound alone.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for e in events.iter().filter(|e| matches!(e.bytes[0] & 0xf0, 0x80 | 0x90)) {
        for byte in e.secs.to_bits().to_le_bytes().into_iter().chain(e.bytes) {
            hash = (hash ^ byte as u64).wrapping_mul(0x100_0000_01b3);
        }
    }
    let thru = track.props.midi_in.clone().filter(|_| track.props.armed && track.props.freeze.is_none());
    let from = track.props.midi_in.as_ref().and_then(|m| m.track).map(track_key);
    Some(PlanMidi { instrument, port, events, hash, thru, track: track_key(track.id), from })
}

/// The transport as a plug-in is told it at `secs`.
pub(crate) fn transport(
    tempo: &TempoMap,
    keys: &[moody_model::KeyChange],
    secs: f64,
    playing: bool,
    looping: Option<(f64, f64)>,
) -> Transport {
    let beat = tempo.beat_at(secs);
    let (bar, within) = tempo.bar_at(beat);
    let sig = tempo.signature_at_bar(bar);
    Transport {
        playing,
        bpm: tempo.bpm_at(beat),
        beat,
        secs,
        bar_beat: beat - within,
        bar,
        signature: (sig.beats_per_bar, sig.beat_unit),
        looping: looping.map(|(a, b)| (tempo.beat_at(a), tempo.beat_at(b))),
        key: moody_model::key_at_bar(keys, bar).map(|c| (c.key.root, c.key.scale.steps().iter().fold(0, |m, s| m | 1 << s))),
    }
}

/// A message from a MIDI input port, taken at `at_ns` on the clock the audio device
/// stamps its buffers with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawMidi {
    pub at_ns: u64,
    /// The port's place in `LiveIn::ports`.
    pub port: u16,
    pub bytes: [u8; 3],
}

/// The live input as the audio thread holds it: the ring the ports fill, and their names.
pub struct LiveIn {
    pub(crate) events: rtrb::Consumer<RawMidi>,
    pub(crate) ports: Vec<String>,
}

/// A message as the audio thread passed it on: where the transport was for whoever
/// played it (the position they heard, the output latency taken off), whether it was
/// playing, and which run of the transport it was in (a start, a stop, a seek or a loop
/// going round begins another).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    pub at_ns: u64,
    pub pos: f64,
    pub playing: bool,
    pub run: u64,
    pub port: u16,
    pub bytes: [u8; 3],
}

/// Not a message of any port: the end of a pass of the loop, with where it ended (`Heard`).
pub(crate) const PASS_END: [u8; 3] = [0xff, 0, 0];

/// The notes an instrument, or a track's hardware port, has sounding: those the plan
/// started and those played live.
struct Sounding {
    /// `Arc::as_ptr` of the instance's cell, or `PlanPort::key`.
    key: usize,
    /// For a port: its `port_key`; else 0.
    port: u64,
    played: [u128; 16],
    live: [u128; 16],
    flush_played: bool,
    flush_live: bool,
    /// A port no longer in the plan: its notes are ended at the next block, then it goes.
    gone: bool,
}

/// A note sounded from the window (one clicked or moved in the Editor): on at the next
/// block its track is mixed, off `left` frames on. It is neither recorded nor captured.
struct Tried {
    track: u64,
    ch: u8,
    pitch: u8,
    vel: u8,
    left: u32,
    on: bool,
}

/// Notes sounded from the window at a time, at most.
const TRIED: usize = 16;
/// Instruments whose notes are followed; more are played but not followed.
const MOST: usize = 128;
/// Messages to an instrument in one block, at most, besides the ends of tried notes.
const EVENTS: usize = 8192;
// What a host of an instrument keeps room for.
const _: () = assert!(EVENTS + TRIED == moody_dsp::midi::MOST_EVENTS);
/// Live messages taken in one callback, at most.
const LIVE: usize = 1024;
/// The chase's slots per channel: 128 controllers, pitch bend, pressure, program.
const CHASE: usize = 131;

/// The audio thread's MIDI: made off it, never allocating on it.
pub(crate) struct MidiRt {
    input: Option<Box<LiveIn>>,
    heard: rtrb::Producer<Heard>,
    live: Vec<(u16, [u8; 3])>,
    sounding: Vec<Sounding>,
    tried: Vec<Tried>,
    buf: Vec<MidiEvent>,
    chase: Box<[u16; 16 * CHASE]>,
    /// A start, stop, seek or loop since the last block was mixed.
    jump: bool,
    run: u64,
    /// To the hardware ports (`midi_out.rs`).
    out: Outbox,
    /// For the block being mixed: now, and when its first frame is heard, on the device's
    /// clock. None offline and before a device stamps a buffer: nothing goes to a port.
    clock: Option<(u64, u64)>,
    /// `track_key` of the track the trackpad plays (`#trackpad`), 0 for none: it plays the
    /// trackpad's port through its instrument whether or not it is armed.
    pad: u64,
    /// What the tracks' Modulars sent out of them in the last block, by `track_key`.
    sent: Vec<(u64, MidiEvent)>,
}

/// A port's message at the time it is to leave.
fn send(out: &mut Outbox, at_ns: u64, port: u64, bytes: [u8; 3]) {
    out.push(OutMsg { at_ns, port, bytes });
}

impl MidiRt {
    pub(crate) fn new() -> (Self, rtrb::Consumer<Heard>, Inbox) {
        let (heard, taken) = rtrb::RingBuffer::new(8192);
        let (out, sent) = crate::midi_out::ring();
        let rt = Self {
            input: None,
            heard,
            live: Vec::with_capacity(LIVE),
            sounding: Vec::with_capacity(MOST),
            tried: Vec::with_capacity(TRIED),
            // Room past `EVENTS` for the ends of the notes tried from the window, which are
            // never dropped: a lost note-off would hang.
            buf: Vec::with_capacity(EVENTS + TRIED),
            chase: Box::new([u16::MAX; 16 * CHASE]),
            jump: true,
            run: 0,
            out,
            clock: None,
            pad: 0,
            sent: Vec::with_capacity(LIVE),
        };
        (rt, taken, sent)
    }

    /// Where the block about to be mixed is heard: `now` is the device's time for this
    /// buffer, `heard` when its first frame reaches the listener. None offline.
    pub(crate) fn set_clock(&mut self, clock: Option<(u64, u64)>) {
        self.clock = clock;
    }

    /// Ends the notes of ports no longer in the plan, and, when `all` (the transport stands
    /// and nothing is mixed), every note a port has sounding. Never allocates.
    pub(crate) fn end_ports(&mut self, all: bool) {
        // When the listener hears the block: the sound before it still plays out.
        let Some((_, heard)) = self.clock else { return };
        let Self { sounding, buf, out, .. } = self;
        for s in sounding.iter_mut().filter(|s| s.port != 0 && (s.gone || all)) {
            buf.clear();
            offs(buf, &mut s.played, 0);
            offs(buf, &mut s.live, 0);
            for e in buf.iter() {
                send(out, heard, s.port, e.bytes);
            }
            s.flush_played = false;
            s.flush_live = false;
        }
        sounding.retain(|s| !s.gone);
    }

    /// Sounds a note on `track`'s instrument for `frames`, from the next block; the note
    /// the window sounded there before ends then, so that a run of them never piles up.
    pub(crate) fn try_note(&mut self, track: u64, bytes: [u8; 3], frames: u32) {
        for t in self.tried.iter_mut().filter(|t| t.track == track) {
            t.left = 0;
        }
        if self.tried.len() < TRIED {
            self.tried.push(Tried {
                track,
                ch: bytes[0] & 15,
                pitch: bytes[1] & 127,
                vel: bytes[2].clamp(1, 127),
                left: frames,
                on: false,
            });
        }
    }

    /// The instrument `key` was taken over from the renderer while the transport stands:
    /// the notes the renderer left sounding on it end at the next block it runs.
    pub(crate) fn end_played(&mut self, key: usize) {
        if let Some(s) = self.sounding.iter_mut().find(|s| s.key == key) {
            s.flush_played = true;
        } else if self.sounding.len() < MOST {
            self.sounding.push(Sounding {
                key,
                port: 0,
                played: [0; 16],
                live: [0; 16],
                flush_played: true,
                flush_live: false,
                gone: false,
            });
        }
    }

    /// The track the trackpad plays, by `track_key`; 0 for none.
    pub(crate) fn set_pad(&mut self, track: u64) {
        self.pad = track;
    }

    /// The transport jumped or started or stopped: what the plan started ends.
    pub(crate) fn jumped(&mut self) {
        self.jump = true;
        self.run += 1;
    }

    /// A loop went round at `end`, at `at_ns` on the device's clock: what the plan started
    /// ends, and whoever records or captures is told where the pass ended, so that a note
    /// held across the loop point ends with its pass (C-7).
    pub(crate) fn looped(&mut self, end: f64, at_ns: u64) {
        let _ = self.heard.push(Heard { at_ns, pos: end, playing: true, run: self.run, port: u16::MAX, bytes: PASS_END });
        self.jumped();
    }

    /// Puts in another live input, handing back the one it had.
    pub(crate) fn set_input(&mut self, input: Option<Box<LiveIn>>) -> Option<Box<LiveIn>> {
        for s in &mut self.sounding {
            s.flush_live = true;
        }
        std::mem::replace(&mut self.input, input)
    }

    /// Takes in what the ports sent since the last callback and passes it on with the
    /// positions it was heard at: `pos` is the transport at this buffer's start, which the
    /// device handed over at `stamp`'s time (with its output latency).
    pub(crate) fn take_input(&mut self, stamp: Option<(u64, u64)>, pos: f64, playing: bool) {
        self.live.clear();
        let Some(input) = &mut self.input else { return };
        while let Ok(raw) = input.events.pop() {
            if self.live.len() < LIVE {
                self.live.push((raw.port, raw.bytes));
            }
            // A time more than a second off this buffer's is of another clock: taken as now.
            let heard_at = match (playing, stamp) {
                (true, Some((at_ns, latency_ns))) if (raw.at_ns as f64 - at_ns as f64).abs() < 1e9 => {
                    pos + (raw.at_ns as f64 - latency_ns as f64 - at_ns as f64) / 1e9
                }
                _ => pos,
            };
            let _ = self.heard.push(Heard {
                at_ns: raw.at_ns,
                pos: heard_at,
                playing,
                run: self.run,
                port: raw.port,
                bytes: raw.bytes,
            });
        }
    }

    /// After the first block of a callback: the live messages are given once.
    pub(crate) fn live_given(&mut self) {
        self.live.clear();
    }

    /// Whether the jump flag is up, lowering it: once per mixed block, before the tracks.
    /// Forgets what the Modulars sent: the block that played it is over.
    pub(crate) fn clear_sent(&mut self) {
        self.sent.clear();
    }

    /// Keeps what the track `track`'s fx sent in this block, for the tracks that hear it in
    /// the next. Never allocates.
    pub(crate) fn send_out(&mut self, track: u64, events: &[MidiEvent]) {
        for e in events {
            if self.sent.len() < self.sent.capacity() {
                self.sent.push((track, *e));
            }
        }
    }

    pub(crate) fn begin_block(&mut self) -> bool {
        std::mem::take(&mut self.jump)
    }

    /// A plan was swapped in for `old`: an instrument whose track plays something else
    /// now ends the notes the plan started; one that no longer hears the input ends those
    /// played live; one no longer in the plan is forgotten.
    pub(crate) fn swapped(&mut self, old: &crate::plan::Plan, new: &crate::plan::Plan) {
        fn find(plan: &crate::plan::Plan, key: usize) -> Option<&PlanMidi> {
            plan.tracks.iter().find_map(|t| {
                let midi = t.midi.as_ref()?;
                (sounding_key(t, midi)? == key).then_some(midi)
            })
        }
        for s in &mut self.sounding {
            let (before, after) = (find(old, s.key), find(new, s.key));
            match (before, after) {
                // A port is still there: what it has sounding is ended first.
                (_, None) if s.port != 0 => s.gone = true,
                (_, None) => s.key = 0,
                (Some(b), Some(a)) => {
                    s.flush_played |= a.hash != b.hash || s.gone;
                    s.flush_live |= a.thru.is_none();
                    s.gone = false;
                }
                (None, Some(a)) => {
                    s.flush_played |= s.gone;
                    s.flush_live |= a.thru.is_none();
                    s.gone = false;
                }
            }
        }
        self.sounding.retain(|s| s.key != 0);
        // A track that is gone, or has nothing to play through, takes its notes with it.
        self.tried.retain(|t| new.tracks.iter().any(|track| track.midi.as_ref().is_some_and(|m| m.track == t.track)));
    }

    /// The messages for `midi`'s instrument (the instance `key`, which holds `held`) in a block of `n` frames
    /// whose first is at `t0` on the transport (its content read as late as the track's
    /// shift), the plan's events when `playing`; none past `until`, where what sounds ends.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn feed(
        &mut self,
        midi: &PlanMidi,
        key: usize,
        held: &Held,
        t0: f64,
        n: usize,
        rate: f64,
        playing: bool,
        until: f64,
        jumped: bool,
    ) -> &[MidiEvent] {
        self.gather(midi, key, Some(held), None, t0, n, rate, playing, until, jumped);
        &self.buf
    }

    /// As `feed`, for a track whose MIDI goes to the hardware port `port`: each message
    /// goes on the ring to the port at the time the listener hears its frame, thru at once.
    /// Nothing offline.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn feed_port(
        &mut self,
        midi: &PlanMidi,
        port: PlanPort,
        t0: f64,
        n: usize,
        rate: f64,
        playing: bool,
        jumped: bool,
    ) {
        let Some((now, heard)) = self.clock else { return };
        let thru = self.gather(midi, port.key, None, Some(port), t0, n, rate, playing, f64::INFINITY, jumped);
        let Self { buf, out, .. } = self;
        for (i, e) in buf.iter().enumerate() {
            let at = if thru.contains(&i) { now } else { heard + (e.frame as f64 * 1e9 / rate).round() as u64 };
            send(out, at, port.port, e.bytes);
        }
    }

    /// Fills `buf` with what `key` (an instrument, which holds `held`, or `port`) gets in
    /// the block; where the live messages are in it.
    #[allow(clippy::too_many_arguments)]
    fn gather(
        &mut self,
        midi: &PlanMidi,
        key: usize,
        held: Option<&Held>,
        to: Option<PlanPort>,
        t0: f64,
        n: usize,
        rate: f64,
        playing: bool,
        until: f64,
        jumped: bool,
    ) -> std::ops::Range<usize> {
        let pad = self.pad != 0 && self.pad == midi.track;
        let Self { buf, live, input, chase, sounding, tried, sent, .. } = self;
        buf.clear();
        let ports = input.as_ref().map(|i| i.ports.as_slice()).unwrap_or(&[]);
        let port = to.map_or(0, |p| p.port);
        let blank =
            || Sounding { key, port, played: [0; 16], live: [0; 16], flush_played: false, flush_live: false, gone: false };
        if !sounding.iter().any(|s| s.key == key) && sounding.len() < MOST {
            sounding.push(blank());
        }
        let mut untracked = blank();
        let s = match sounding.iter_mut().find(|s| s.key == key) {
            Some(s) => s,
            None => &mut untracked,
        };
        // An instrument's notes are its own: another processor may have started them.
        if let Some(held) = held {
            s.played = held.get();
        }
        if jumped || s.flush_played {
            offs(buf, &mut s.played, 0);
            s.flush_played = false;
        }
        if s.flush_live || midi.thru.is_none() && !pad {
            offs(buf, &mut s.live, 0);
            s.flush_live = false;
        }
        let v = |secs: f64| ((secs - t0) * rate - 1e-6).ceil();
        let first = midi.events.partition_point(|e| v(e.secs) < 0.0);
        if jumped && playing {
            chase_into(buf, chase, &midi.events[..first]);
        }
        let thru_from = buf.len();
        if midi.thru.is_some() || pad {
            for (port, bytes) in live.iter() {
                let name = ports.get(*port as usize).map_or("", String::as_str);
                let heard =
                    midi.thru.as_ref().is_some_and(|t| t.hears(name, bytes[0] & 15)) || pad && name == moody_model::TRACKPAD_PORT;
                if heard && buf.len() < EVENTS {
                    // To a port: on its channel.
                    let status = to.map_or(bytes[0], |p| (bytes[0] & 0xf0) | p.channel);
                    let e = MidiEvent { frame: 0, bytes: [status, bytes[1], bytes[2]] };
                    mark(&mut s.live, e);
                    buf.push(e);
                }
            }
        }
        let thru = thru_from..buf.len();
        // What the window sounds, at the block's start: the ends first, so that a pitch
        // sounded again is played again.
        // Every other push stops at `EVENTS`, so these fit in the room kept past it.
        for t in tried.iter().filter(|t| t.track == midi.track && t.on && t.left == 0) {
            buf.push(MidiEvent::note_off(0, to.map_or(t.ch, |p| p.channel), t.pitch, 0));
        }
        tried.retain(|t| t.track != midi.track || t.left > 0);
        for t in tried.iter_mut().filter(|t| t.track == midi.track) {
            if !t.on && buf.len() < EVENTS {
                buf.push(MidiEvent { frame: 0, bytes: [0x90 | to.map_or(t.ch, |p| p.channel), t.pitch, t.vel] });
                t.on = true;
            }
            t.left = t.left.saturating_sub(n as u32);
        }
        if playing {
            let end = v(until);
            for e in &midi.events[first..] {
                let at = v(e.secs);
                if at >= n as f64 || at >= end {
                    break;
                }
                if buf.len() < EVENTS {
                    let e = MidiEvent { frame: at as u32, bytes: e.bytes };
                    mark(&mut s.played, e);
                    buf.push(e);
                }
            }
            // A render's range ends here: so does every note it began.
            if (0.0..n as f64).contains(&end) {
                offs(buf, &mut s.played, end as u32);
            }
        }
        // Another track's Modular, on the frames it sent them: in order among the rest, after
        // what is at the block's start. Its notes end as the window's do, at a stop or a jump.
        if let Some(from) = midi.from {
            for (_, e) in sent.iter().filter(|(k, _)| *k == from) {
                if buf.len() >= EVENTS {
                    break;
                }
                let e = MidiEvent { frame: e.frame.min(n.saturating_sub(1) as u32), ..*e };
                let at = buf.partition_point(|b| b.frame <= e.frame);
                mark(&mut s.played, e);
                buf.insert(at, e);
            }
        }
        if let Some(held) = held {
            held.set(&s.played);
        }
        thru
    }
}

/// What tells an instrument's notes apart across plans: its instance.
pub(crate) fn instrument_key(track: &crate::plan::PlanTrack, midi: &PlanMidi) -> Option<usize> {
    track.fx.get(midi.instrument?).map(|f| Arc::as_ptr(&f.cell) as *const () as usize)
}

/// What tells the notes a track sounds apart across plans: its instrument, or its port.
fn sounding_key(track: &crate::plan::PlanTrack, midi: &PlanMidi) -> Option<usize> {
    midi.port.map(|p| p.key).or_else(|| instrument_key(track, midi))
}

/// Notes as sounding or not, by their messages.
fn mark(bits: &mut [u128; 16], e: MidiEvent) {
    let (ch, pitch) = (e.channel() as usize, e.bytes[1] & 127);
    if e.is_note_on() {
        bits[ch] |= 1 << pitch;
    } else if e.is_note_off() {
        bits[ch] &= !(1u128 << pitch);
    }
}

/// Note-offs at `frame` for every note of `bits`, which are then none.
fn offs(buf: &mut Vec<MidiEvent>, bits: &mut [u128; 16], frame: u32) {
    for (ch, set) in bits.iter_mut().enumerate() {
        let mut left = *set;
        while left != 0 && buf.len() < EVENTS {
            let pitch = left.trailing_zeros() as u8;
            left &= left - 1;
            buf.push(MidiEvent::note_off(frame, ch as u8, pitch, 0));
        }
        *set = 0;
    }
}

/// The order the chase sends a channel's slots in: the bank and the program first, so that
/// a pedal is on its preset before its other controllers (a snapshot) are set; then the
/// other controllers, the bend and the pressure.
const CHASE_ORDER: [usize; CHASE] = {
    let mut order = [0usize; CHASE];
    (order[0], order[1], order[2]) = (0, 32, 130);
    let (mut i, mut slot) = (3, 0);
    while slot < 130 {
        if slot != 0 && slot != 32 {
            order[i] = slot;
            i += 1;
        }
        slot += 1;
    }
    order
};

/// The last value of every controller, the bend, the pressure and the program in
/// `before`, at frame 0, in `CHASE_ORDER`.
fn chase_into(buf: &mut Vec<MidiEvent>, chase: &mut [u16; 16 * CHASE], before: &[PlanEvent]) {
    chase.fill(u16::MAX);
    for e in before {
        let ch = (e.bytes[0] & 15) as usize;
        let slot = match e.bytes[0] & 0xf0 {
            0xb0 => e.bytes[1] as usize & 127,
            0xe0 => 128,
            0xd0 => 129,
            0xc0 => 130,
            _ => continue,
        };
        let value = if slot == 128 {
            e.bytes[1] as u16 | (e.bytes[2] as u16) << 7
        } else {
            e.bytes[if slot < 128 { 2 } else { 1 }] as u16
        };
        chase[ch * CHASE + slot] = value;
    }
    for ch in 0..16u8 {
        for slot in CHASE_ORDER {
            let value = chase[ch as usize * CHASE + slot];
            if value == u16::MAX || buf.len() >= EVENTS {
                continue;
            }
            let bytes = match slot {
                0..=127 => [0xb0 | ch, slot as u8, value as u8],
                128 => [0xe0 | ch, (value & 127) as u8, (value >> 7) as u8],
                129 => [0xd0 | ch, value as u8, 0],
                _ => [0xc0 | ch, value as u8, 0],
            };
            buf.push(MidiEvent { frame: 0, bytes });
        }
    }
}
