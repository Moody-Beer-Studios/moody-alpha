//! Standard MIDI Files (I-7, N-6): the bytes of a `.mid` and what Moody makes of them.
//!
//! Two layers. `Smf` is the file as it is: chunks of events at ticks, read and written
//! byte for byte. `Song` is what Moody puts in one and takes out: a conductor (title, tempo,
//! signatures, markers) and tracks of notes and controller events in the model's own
//! ticks (`PPQ`), so that an export is lossless and an import rescales once.
//!
//! What is written, and why:
//! - Format 1 always, one track exported too: the conductor is track 0 and each track a
//!   chunk of its own, so a reader finds the tempo in the same place whatever was exported.
//! - 960 ticks to the quarter, the model's own.
//! - No running status: every channel message has its status byte. It costs a few bytes
//!   and every reader takes it; the reader here takes running status from other programs.
//! - Note-offs are note-off messages (0x80) with the note's release velocity, never
//!   note-ons of velocity 0.
//! - At one tick: note-offs first (a note struck again is struck again), then a program
//!   change (its bank select the controller pair before it), then the other controller
//!   events (a patch or controller changed at a note's tick precedes it), then note-ons. This is the order playback sends
//!   them in (`moody-engine`'s plan).
//! - Nothing that changes from run to run: no date, no tool's name, so the window and
//!   `moody render` write the same bytes (N-8).

use crate::midi::{Clip, Control, ControlKind, Note, PPQ};

/// One event of a track chunk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A channel message: its status and one or two data bytes.
    Channel(Vec<u8>),
    /// A meta event: its type and data.
    Meta(u8, Vec<u8>),
    /// A system exclusive message, `F0` or `F7`, with its data as the file has it.
    Sysex(u8, Vec<u8>),
}

/// The meta events Moody writes and reads.
pub mod meta {
    pub const TEXT: u8 = 0x01;
    pub const TRACK_NAME: u8 = 0x03;
    pub const MARKER: u8 = 0x06;
    pub const END_OF_TRACK: u8 = 0x2f;
    pub const TEMPO: u8 = 0x51;
    pub const TIME_SIGNATURE: u8 = 0x58;
}

/// A file as it is: its format, its ticks to the quarter note and its track chunks, each
/// a list of events at absolute ticks, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Smf {
    pub format: u16,
    pub ppq: u16,
    pub tracks: Vec<Vec<(u64, Event)>>,
}

/// A number as a variable-length quantity: 7 bits a byte, most significant first, the top
/// bit set on all but the last. At most 0x0FFF_FFFF, as the format allows.
pub fn vlq(mut n: u32, out: &mut Vec<u8>) {
    n = n.min(0x0fff_ffff);
    let mut bytes = [0u8; 4];
    let mut len = 0;
    loop {
        bytes[len] = (n & 0x7f) as u8;
        len += 1;
        n >>= 7;
        if n == 0 {
            break;
        }
    }
    for k in (0..len).rev() {
        out.push(bytes[k] | if k > 0 { 0x80 } else { 0 });
    }
}

impl Smf {
    /// The file's bytes. A track that does not end with an end-of-track gets one at its last
    /// event's tick.
    pub fn write(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"MThd");
        out.extend_from_slice(&6u32.to_be_bytes());
        out.extend_from_slice(&self.format.to_be_bytes());
        out.extend_from_slice(&(self.tracks.len() as u16).to_be_bytes());
        out.extend_from_slice(&self.ppq.to_be_bytes());
        for track in &self.tracks {
            let mut body = Vec::new();
            let mut last = 0u64;
            for (tick, event) in track {
                let tick = (*tick).max(last);
                vlq((tick - last) as u32, &mut body);
                last = tick;
                match event {
                    Event::Channel(bytes) => body.extend_from_slice(bytes),
                    Event::Meta(kind, data) => {
                        body.extend_from_slice(&[0xff, *kind]);
                        vlq(data.len() as u32, &mut body);
                        body.extend_from_slice(data);
                    }
                    Event::Sysex(status, data) => {
                        body.push(*status);
                        vlq(data.len() as u32, &mut body);
                        body.extend_from_slice(data);
                    }
                }
            }
            if !matches!(track.last(), Some((_, Event::Meta(meta::END_OF_TRACK, _)))) {
                body.extend_from_slice(&[0x00, 0xff, meta::END_OF_TRACK, 0x00]);
            }
            out.extend_from_slice(b"MTrk");
            out.extend_from_slice(&(body.len() as u32).to_be_bytes());
            out.extend_from_slice(&body);
        }
        out
    }

    /// Reads a file: format 0, 1 (or 2, read as 1), running status, chunks of other types
    /// skipped. A division in SMPTE frames is refused: there are no beats to count by.
    pub fn read(bytes: &[u8]) -> Result<Smf, String> {
        let mut at = 0usize;
        let chunk = |at: &mut usize| -> Result<Option<Chunk<'_>>, String> {
            if *at >= bytes.len() {
                return Ok(None);
            }
            if *at + 8 > bytes.len() {
                return Err("the file ends inside a chunk's header".into());
            }
            let kind: [u8; 4] = bytes[*at..*at + 4].try_into().expect("four bytes");
            let len = u32::from_be_bytes(bytes[*at + 4..*at + 8].try_into().expect("four bytes")) as usize;
            let start = *at + 8;
            // A last chunk cut short is read as far as it goes, as other readers do.
            let end = start.saturating_add(len).min(bytes.len());
            *at = end;
            Ok(Some((kind, &bytes[start..end])))
        };
        let Some((kind, head)) = chunk(&mut at)? else { return Err("the file is empty".into()) };
        if &kind != b"MThd" || head.len() < 6 {
            return Err("not a MIDI file (it does not begin with MThd)".into());
        }
        let format = u16::from_be_bytes([head[0], head[1]]);
        let division = u16::from_be_bytes([head[4], head[5]]);
        if division & 0x8000 != 0 {
            return Err("the file counts time in SMPTE frames, not beats: it cannot be placed on the song's beats".into());
        }
        if division == 0 {
            return Err("the file has no ticks to the beat".into());
        }
        let mut tracks = Vec::new();
        while let Some((kind, body)) = chunk(&mut at)? {
            if &kind == b"MTrk" {
                tracks.push(read_track(body)?);
            }
        }
        Ok(Smf { format, ppq: division, tracks })
    }
}

/// A chunk's type and body.
type Chunk<'a> = ([u8; 4], &'a [u8]);

fn read_vlq(body: &[u8], at: &mut usize) -> Result<u32, String> {
    let mut n = 0u32;
    for _ in 0..4 {
        let byte = *body.get(*at).ok_or("a track ends inside a number")?;
        *at += 1;
        n = (n << 7) | (byte & 0x7f) as u32;
        if byte & 0x80 == 0 {
            return Ok(n);
        }
    }
    Err("a number in a track is longer than four bytes".into())
}

fn read_track(body: &[u8]) -> Result<Vec<(u64, Event)>, String> {
    let mut out = Vec::new();
    let (mut at, mut tick, mut running) = (0usize, 0u64, None::<u8>);
    let take = |at: &mut usize, n: usize| -> Result<Vec<u8>, String> {
        let end = at.checked_add(n).filter(|e| *e <= body.len()).ok_or("a track ends inside an event")?;
        let data = body[*at..end].to_vec();
        *at = end;
        Ok(data)
    };
    while at < body.len() {
        tick += read_vlq(body, &mut at)? as u64;
        let first = *body.get(at).ok_or("a track ends after a time")?;
        let event = match first {
            0xff => {
                at += 1;
                let kind = *body.get(at).ok_or("a track ends inside a meta event")?;
                at += 1;
                let len = read_vlq(body, &mut at)? as usize;
                let data = take(&mut at, len)?;
                let end = kind == meta::END_OF_TRACK;
                out.push((tick, Event::Meta(kind, data)));
                if end {
                    break;
                }
                continue;
            }
            0xf0 | 0xf7 => {
                at += 1;
                running = None;
                let len = read_vlq(body, &mut at)? as usize;
                Event::Sysex(first, take(&mut at, len)?)
            }
            _ => {
                let status = if first & 0x80 != 0 {
                    at += 1;
                    first
                } else {
                    running.ok_or("a track has data with no status before it")?
                };
                if status >= 0xf0 {
                    return Err(format!("a track has a system message ({status:#04x}) a file cannot hold"));
                }
                running = Some(status);
                let len = if matches!(status & 0xf0, 0xc0 | 0xd0) { 1 } else { 2 };
                let mut bytes = vec![status];
                bytes.extend(take(&mut at, len)?);
                Event::Channel(bytes)
            }
        };
        out.push((tick, event));
    }
    Ok(out)
}

/// What a MIDI file holds in the model's terms, every tick in `PPQ` from the file's start.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    /// The sequence's name: the first track's name.
    pub title: String,
    /// Tempo changes: tick and quarter notes per minute.
    pub tempo: Vec<(i64, f64)>,
    /// Time signatures: tick, beats in the bar, the beat's note value.
    pub signatures: Vec<(i64, u32, u32)>,
    /// Markers (sections are marked at their start by their name).
    pub markers: Vec<(i64, String)>,
    pub tracks: Vec<Part>,
    /// Where the tracks end: every chunk's end-of-track is here, or at the last event of
    /// any when that is later, so that a range keeps its length.
    pub len: i64,
}

/// A track of a song: its name and what it plays.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    pub name: String,
    pub clip: Clip,
}

/// The messages a controller event is sent as: a program with a bank is its bank select
/// (MSB, LSB) and then the program change.
pub fn control_messages(c: &Control) -> Vec<Vec<u8>> {
    let ch = c.ch & 15;
    let v = c.value;
    match c.kind {
        ControlKind::Cc(n) => vec![vec![0xb0 | ch, n & 127, v.min(127) as u8]],
        ControlKind::PitchBend => vec![vec![0xe0 | ch, (v & 127) as u8, ((v >> 7) & 127) as u8]],
        ControlKind::Pressure => vec![vec![0xd0 | ch, v.min(127) as u8]],
        ControlKind::Program { bank: None } => vec![vec![0xc0 | ch, v.min(127) as u8]],
        ControlKind::Program { bank: Some(b) } => vec![
            vec![0xb0 | ch, 0, ((b >> 7) & 127) as u8],
            vec![0xb0 | ch, 32, (b & 127) as u8],
            vec![0xc0 | ch, v.min(127) as u8],
        ],
    }
}

fn text(kind: u8, s: &str) -> Event {
    Event::Meta(kind, s.as_bytes().to_vec())
}

/// Ticks as the file counts them: none before its start.
fn at(tick: i64) -> u64 {
    tick.max(0) as u64
}

impl Song {
    /// The file: format 1 at `PPQ`, the conductor first.
    pub fn to_smf(&self) -> Smf {
        let mut conductor: Vec<(u64, u8, Event)> = vec![(0, 0, text(meta::TRACK_NAME, &self.title))];
        for &(tick, beats, unit) in &self.signatures {
            let unit = unit.max(1).next_power_of_two();
            conductor.push((
                at(tick),
                1,
                Event::Meta(meta::TIME_SIGNATURE, vec![beats.min(255) as u8, unit.trailing_zeros() as u8, 24, 8]),
            ));
        }
        for &(tick, bpm) in &self.tempo {
            let us = (60_000_000.0 / bpm.max(1e-3)).round().clamp(1.0, 0xff_ffff as f64) as u32;
            conductor.push((at(tick), 2, Event::Meta(meta::TEMPO, us.to_be_bytes()[1..].to_vec())));
        }
        for (tick, name) in &self.markers {
            conductor.push((at(*tick), 3, text(meta::MARKER, name)));
        }
        let mut tracks = vec![conductor];
        for part in &self.tracks {
            let mut events: Vec<(u64, u8, Event)> = vec![(0, 0, text(meta::TRACK_NAME, &part.name))];
            // A muted note is not played, so it is not in the file.
            for n in part.clip.notes.iter().filter(|n| !n.mute) {
                let ch = n.ch & 15;
                events.push((at(n.end()), 1, Event::Channel(vec![0x80 | ch, n.pitch & 127, n.off_vel & 127])));
                events.push((at(n.at), 4, Event::Channel(vec![0x90 | ch, n.pitch & 127, n.vel.clamp(1, 127)])));
            }
            for c in &part.clip.controls {
                // A program (with its bank) before the other controllers of its tick, as
                // playback sends it: a pedal loads its preset, then takes its snapshot.
                let rank = if matches!(c.kind, ControlKind::Program { .. }) { 2 } else { 3 };
                events.extend(control_messages(c).into_iter().map(|m| (at(c.at), rank, Event::Channel(m))));
            }
            tracks.push(events);
        }
        // Every chunk ends at once: at the song's length, or its last event past it.
        let last = tracks.iter().flatten().map(|e| e.0).max().unwrap_or(0).max(at(self.len));
        let tracks = tracks
            .into_iter()
            .map(|mut events| {
                // Stable: what is at one tick and of one rank stays in the order it was put in.
                events.sort_by_key(|e| (e.0, e.1));
                let mut out: Vec<(u64, Event)> = events.into_iter().map(|(t, _, e)| (t, e)).collect();
                out.push((last, Event::Meta(meta::END_OF_TRACK, Vec::new())));
                out
            })
            .collect();
        Smf { format: 1, ppq: PPQ as u16, tracks }
    }

    /// The bytes of the `.mid`.
    pub fn to_bytes(&self) -> Vec<u8> {
        self.to_smf().write()
    }

    /// What a file holds, rescaled to `PPQ`: each chunk with notes or controller events is
    /// a part (format 0's one chunk is one part with all its channels); the tempo,
    /// signatures and markers come from whichever chunk has them. A note-on of velocity 0
    /// is a note-off; a note still held at the end of its chunk ends there; a bank select
    /// pair just before a program change at its tick is the program's bank. Poly
    /// aftertouch and system exclusive messages are left out: the model has no place for
    /// them.
    pub fn from_smf(smf: &Smf) -> Song {
        let scale = |tick: u64| ((tick as f64) * PPQ as f64 / smf.ppq as f64).round() as i64;
        let mut song = Song::default();
        for (n, track) in smf.tracks.iter().enumerate() {
            let mut name = None;
            let mut notes: Vec<Note> = Vec::new();
            let mut controls: Vec<Control> = Vec::new();
            // Held notes by channel and pitch, the first struck ending first.
            let mut held: Vec<(u8, u8, i64, u8)> = Vec::new();
            let mut end = 0;
            for (tick, event) in track {
                let t = scale(*tick);
                end = end.max(t);
                match event {
                    Event::Meta(meta::TRACK_NAME, data) if name.is_none() => {
                        name = Some(String::from_utf8_lossy(data).into_owned())
                    }
                    Event::Meta(meta::TEMPO, data) if data.len() == 3 => {
                        let us = u32::from_be_bytes([0, data[0], data[1], data[2]]).max(1);
                        song.tempo.push((t, 60_000_000.0 / us as f64));
                    }
                    Event::Meta(meta::TIME_SIGNATURE, data) if data.len() >= 2 => {
                        song.signatures.push((t, data[0].max(1) as u32, 1u32 << data[1].min(6)));
                    }
                    Event::Meta(meta::MARKER, data) => song.markers.push((t, String::from_utf8_lossy(data).into_owned())),
                    Event::Channel(bytes) => {
                        let (status, ch) = (bytes[0] & 0xf0, bytes[0] & 15);
                        let d1 = bytes.get(1).copied().unwrap_or(0) & 127;
                        let d2 = bytes.get(2).copied().unwrap_or(0) & 127;
                        match status {
                            0x90 if d2 > 0 => held.push((ch, d1, t, d2)),
                            0x80 | 0x90 => {
                                if let Some(k) = held.iter().position(|h| h.0 == ch && h.1 == d1) {
                                    let (_, pitch, on, vel) = held.remove(k);
                                    let off_vel = if status == 0x80 { d2 } else { crate::midi::OFF_VELOCITY };
                                    notes.push(Note { at: on, len: (t - on).max(1), pitch, vel, ch, off_vel, mute: false });
                                }
                            }
                            0xb0 => controls.push(Control { at: t, ch, kind: ControlKind::Cc(d1), value: d2 as u16 }),
                            0xc0 => {
                                let same = |c: &Control, n: u8| c.at == t && c.ch == ch && c.kind == ControlKind::Cc(n);
                                let k = controls.len();
                                let bank = (k >= 2 && same(&controls[k - 2], 0) && same(&controls[k - 1], 32))
                                    .then(|| controls[k - 2].value * 128 + controls[k - 1].value);
                                if bank.is_some() {
                                    controls.truncate(k - 2);
                                }
                                controls.push(Control { at: t, ch, kind: ControlKind::Program { bank }, value: d1 as u16 });
                            }
                            0xd0 => controls.push(Control { at: t, ch, kind: ControlKind::Pressure, value: d1 as u16 }),
                            0xe0 => controls.push(Control {
                                at: t,
                                ch,
                                kind: ControlKind::PitchBend,
                                value: d1 as u16 | (d2 as u16) << 7,
                            }),
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            for (ch, pitch, on, vel) in held {
                notes.push(Note {
                    at: on,
                    len: (end - on).max(1),
                    pitch,
                    vel,
                    ch,
                    off_vel: crate::midi::OFF_VELOCITY,
                    mute: false,
                });
            }
            song.len = song.len.max(end);
            let first = n == 0;
            if notes.is_empty() && controls.is_empty() {
                if first {
                    song.title = name.unwrap_or_default();
                }
                continue;
            }
            if first && smf.format == 0 {
                song.title = name.clone().unwrap_or_default();
            }
            song.tracks.push(Part { name: name.unwrap_or_default(), clip: Clip::new(notes, controls) });
        }
        song.tempo.sort_by_key(|t| t.0);
        song.signatures.sort_by_key(|s| s.0);
        song.markers.sort_by_key(|m| m.0);
        song
    }

    /// Reads a `.mid`.
    pub fn from_bytes(bytes: &[u8]) -> Result<Song, String> {
        Smf::read(bytes).map(|smf| Song::from_smf(&smf))
    }
}
