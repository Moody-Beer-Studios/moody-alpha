//! MIDI content (I-1): the notes and controller events of an item, in ticks of a beat, so
//! that they follow the tempo map (DESIGN §9: "MIDI is always musical").
//!
//! An item stays a window in seconds onto its content, as an audio item is onto its file.
//! `Midi::offset` is in seconds too, measured back from the item's start to the clip's
//! *origin*, the place of its tick 0: so every cut that keeps an audio item's sound where
//! it was (a split, a trim, a choice of take, a range operation) keeps the notes where they
//! were without knowing the tempo. Under a changing tempo the clip's ticks are counted
//! from the beat of the origin. The core rebases a MIDI item after each edit so that its
//! origin is its start again (`Midi::rebased`), and the tempo actions move origin and end
//! to their beats; so a move by seconds, which keeps the offset, keeps the notes on their
//! beats relative to the item.
//!
//! A note belongs to the item it starts in: one starting before the item's start is not
//! heard, and one running past its end is cut there. Notes outside the window are kept
//! (hidden), so a trim outwards brings them back and a split glued again is whole.

use crate::TempoMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::Arc;

/// Ticks per quarter note: whole ticks are exact, compare and sort, and divide by 2, 3
/// and 5, so straight, triplet and quintuplet grids land on them. At 120 bpm a tick is
/// about half a millisecond, below what a MIDI cable resolves.
pub const PPQ: i64 = 960;

/// The note-off velocity of a note that did not say (MIDI's own default).
pub const OFF_VELOCITY: u8 = 64;

/// A note: from `at` for `len` ticks (at least 1), counted from the clip's origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Note {
    pub at: i64,
    pub len: i64,
    /// 0–127, 60 is middle C.
    pub pitch: u8,
    /// 1–127.
    pub vel: u8,
    /// 0–15.
    pub ch: u8,
    /// The release velocity, 0–127.
    pub off_vel: u8,
    /// Not played, and kept: drawn dimmed in the editors, where it is edited as any note.
    pub mute: bool,
}

impl Note {
    pub fn new(at: i64, len: i64, pitch: u8, vel: u8) -> Self {
        Self { at, len: len.max(1), pitch: pitch.min(127), vel: vel.clamp(1, 127), ch: 0, off_vel: OFF_VELOCITY, mute: false }
    }

    pub fn end(&self) -> i64 {
        self.at + self.len
    }

    /// The order notes are kept in: by start, then pitch, channel and length.
    fn key(&self) -> (i64, u8, u8, i64, u8, u8, bool) {
        (self.at, self.pitch, self.ch, self.len, self.vel, self.off_vel, self.mute)
    }
}

/// What a controller event sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ControlKind {
    /// A control change by its number, 0–127; the value is 0–127.
    Cc(u8),
    /// The value is 0–16383, 8192 the centre.
    PitchBend,
    /// Channel pressure (aftertouch); the value is 0–127.
    Pressure,
    /// A program change, the value 0–127, with the bank selected before it (MSB × 128 +
    /// LSB) when it says one.
    Program { bank: Option<u16> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Control {
    pub at: i64,
    pub ch: u8,
    pub kind: ControlKind,
    pub value: u16,
}

impl Control {
    /// The largest value this kind takes.
    pub fn max(kind: ControlKind) -> u16 {
        match kind {
            ControlKind::PitchBend => 16383,
            _ => 127,
        }
    }
}

/// Notes and controller events, each kept sorted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Clip {
    pub notes: Vec<Note>,
    pub controls: Vec<Control>,
}

impl Clip {
    pub fn new(mut notes: Vec<Note>, mut controls: Vec<Control>) -> Self {
        notes.sort_by_key(Note::key);
        controls.sort_by_key(|c| (c.at, c.ch, c.kind, c.value));
        Self { notes, controls }
    }

    pub fn is_empty(&self) -> bool {
        self.notes.is_empty() && self.controls.is_empty()
    }

    /// Puts the notes and events back in order after they were changed.
    pub fn sort(&mut self) {
        self.notes.sort_by_key(Note::key);
        self.controls.sort_by_key(|c| (c.at, c.ch, c.kind, c.value));
    }

    /// The clip with everything `by` ticks later.
    pub fn shifted(&self, by: i64) -> Clip {
        if by == 0 {
            return self.clone();
        }
        Clip {
            notes: self.notes.iter().map(|n| Note { at: n.at + by, ..*n }).collect(),
            controls: self.controls.iter().map(|c| Control { at: c.at + by, ..*c }).collect(),
        }
    }

    /// Notes and events placed in seconds (as recorded: on, off, and the note's pitch,
    /// velocities and channel), counted in ticks from `origin` on the timeline.
    pub fn from_secs(notes: &[(f64, f64, Note)], controls: &[(f64, Control)], origin: f64, tempo: &TempoMap) -> Clip {
        let zero = tempo.beat_at(origin);
        let tick = |secs: f64| ((tempo.beat_at(secs) - zero) * PPQ as f64).round() as i64;
        let notes = notes.iter().map(|(on, off, n)| {
            let at = tick(*on);
            Note { at, len: (tick(*off) - at).max(1), ..*n }
        });
        let controls = controls.iter().map(|(at, c)| Control { at: tick(*at), ..*c });
        Clip::new(notes.collect(), controls.collect())
    }

    /// The chords among `notes` (#strum): notes that start before the first of them ends, two at
    /// least, each lowest pitch first.
    pub fn chords(&self, notes: impl IntoIterator<Item = usize>) -> Vec<Vec<usize>> {
        let mut by: Vec<usize> = notes.into_iter().filter(|n| *n < self.notes.len()).collect();
        by.sort_by_key(|n| (self.notes[*n].at, self.notes[*n].pitch));
        by.dedup();
        let mut chords: Vec<Vec<usize>> = Vec::new();
        for n in by {
            match chords.last_mut() {
                Some(chord) if self.notes[n].at < self.notes[chord[0]].end() => chord.push(n),
                _ => chords.push(vec![n]),
            }
        }
        chords.retain(|c| c.len() > 1);
        chords.iter_mut().for_each(|c| c.sort_by_key(|n| self.notes[*n].pitch));
        chords
    }

    /// A chord's strum, ticks: its earliest start (its earliest end with `ends`), and how long
    /// from the first to the last, + when they climb with the pitch, − when they fall.
    pub fn strum(&self, chord: &[usize], ends: bool) -> (i64, i64) {
        let edge = |n: &usize| if ends { self.notes[*n].end() } else { self.notes[*n].at };
        let from = chord.iter().map(edge).min().unwrap_or(0);
        let wide = chord.iter().map(edge).max().unwrap_or(0) - from;
        let (low, high) = (chord.first().map_or(0, edge), chord.last().map_or(0, edge));
        (from, (high - low).signum() * wide)
    }

    /// The lowest and highest pitch, if there are notes.
    pub fn pitch_range(&self) -> Option<(u8, u8)> {
        let lo = self.notes.iter().map(|n| n.pitch).min()?;
        let hi = self.notes.iter().map(|n| n.pitch).max()?;
        Some((lo, hi))
    }
}

/// An item's MIDI: its clip, and where the clip's origin lies before the item's start.
#[derive(Clone, Debug, PartialEq)]
pub struct Midi {
    /// Seconds from the clip's origin to the item's start (negative when the origin is
    /// after the start), as an audio item's offset into its file.
    pub offset: f64,
    /// Shared by copies until one is changed, which then gets a clip of its own: each
    /// item owns its notes.
    pub clip: Arc<Clip>,
}

/// Ticks closer than this are the same place: far under a tick, over rounding.
const NEAR_TICKS: f64 = 1e-6;

impl Midi {
    pub fn new(clip: Clip) -> Self {
        Self { offset: 0.0, clip: Arc::new(clip) }
    }

    /// The beat of the clip's origin, for an item that starts at `start` seconds.
    pub fn origin_beat(&self, start: f64, tempo: &TempoMap) -> f64 {
        tempo.beat_at(start - self.offset)
    }

    /// Where tick `tick` (fractional) is on the timeline, seconds.
    pub fn secs_of(&self, start: f64, tick: f64, tempo: &TempoMap) -> f64 {
        tempo.secs_at(self.origin_beat(start, tempo) + tick / PPQ as f64)
    }

    /// The tick (fractional) at `secs` on the timeline.
    pub fn tick_at(&self, start: f64, secs: f64, tempo: &TempoMap) -> f64 {
        (tempo.beat_at(secs) - self.origin_beat(start, tempo)) * PPQ as f64
    }

    /// The ticks an item from `start` to `end` seconds shows, from and to.
    pub fn window(&self, start: f64, end: f64, tempo: &TempoMap) -> (f64, f64) {
        (self.tick_at(start, start, tempo), self.tick_at(start, end, tempo))
    }

    /// Whether a note starting at `tick` is heard in the window `(from, to)`.
    pub fn starts_in(tick: i64, (from, to): (f64, f64)) -> bool {
        tick as f64 >= from - NEAR_TICKS && (tick as f64) < to - NEAR_TICKS
    }

    /// The notes heard in an item from `start` to `end` seconds, with the times their
    /// note-on and note-off are heard, seconds: those that start inside it and are not
    /// muted, ended at its end at the latest.
    pub fn heard(&self, start: f64, end: f64, tempo: &TempoMap) -> Vec<(f64, f64, Note)> {
        let window = self.window(start, end, tempo);
        let origin = self.origin_beat(start, tempo);
        let at = |tick: i64| tempo.secs_at(origin + tick as f64 / PPQ as f64);
        let heard = self.clip.notes.iter().filter(|n| !n.mute && Self::starts_in(n.at, window));
        heard.map(|n| (at(n.at), at(n.end()).min(end), *n)).collect()
    }

    /// The controller events heard in the item, with their times, seconds.
    pub fn heard_controls(&self, start: f64, end: f64, tempo: &TempoMap) -> Vec<(f64, Control)> {
        let window = self.window(start, end, tempo);
        let origin = self.origin_beat(start, tempo);
        let at = |tick: i64| tempo.secs_at(origin + tick as f64 / PPQ as f64);
        self.clip.controls.iter().filter(|c| Self::starts_in(c.at, window)).map(|c| (at(c.at), *c)).collect()
    }

    /// The same content counted from the item's start: the clip moved by the ticks between
    /// its origin and the start, whole ticks, with what is left of a tick kept in the
    /// offset. Nothing is heard differently; the notes stay on their beats if the item is
    /// moved afterwards.
    pub fn rebased(&self, start: f64, tempo: &TempoMap) -> Midi {
        let ticks = (tempo.beat_at(start) - self.origin_beat(start, tempo)) * PPQ as f64;
        let whole = ticks.round();
        // The origin goes to the start's beat less the part of a tick that does not move.
        let rest = tempo.secs_at(tempo.beat_at(start) - (ticks - whole) / PPQ as f64);
        Midi { offset: start - rest, clip: Arc::new(self.clip.shifted(-(whole as i64))) }
    }

    /// Whether the origin is within half a tick of the start: nothing to rebase.
    pub fn based(&self, start: f64, tempo: &TempoMap) -> bool {
        self.offset == 0.0 || (self.tick_at(start, start, tempo)).abs() <= 0.5 + NEAR_TICKS
    }

    /// The clip to change, made this item's own first if a copy shares it.
    pub fn clip_mut(&mut self) -> &mut Clip {
        Arc::make_mut(&mut self.clip)
    }
}

impl Serialize for Midi {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        Stored {
            offset: self.offset,
            notes: self.clip.notes.iter().map(note_text).collect(),
            controls: self.clip.controls.iter().map(control_text).collect(),
        }
        .serialize(s)
    }
}

impl<'de> Deserialize<'de> for Midi {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let stored = Stored::deserialize(d)?;
        let notes = stored.notes.iter().map(|t| parse_note(t)).collect::<Result<Vec<_>, _>>();
        let controls = stored.controls.iter().map(|t| parse_control(t)).collect::<Result<Vec<_>, _>>();
        let (notes, controls) = (notes.map_err(serde::de::Error::custom)?, controls.map_err(serde::de::Error::custom)?);
        Ok(Midi { offset: stored.offset, clip: Arc::new(Clip::new(notes, controls)) })
    }
}

/// As stored: a note or an event is one line of text, so that a long part stays readable
/// and a change to one note is a change to one line.
#[derive(Serialize, Deserialize)]
struct Stored {
    #[serde(default, skip_serializing_if = "is_zero")]
    offset: f64,
    /// `"<at> <len> <pitch> <velocity>"` in ticks, then ` ch<n>` (1–16) unless on the first
    /// channel, ` off<v>` unless the release velocity is 64 and ` muted` when it is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    notes: Vec<String>,
    /// `"<at> cc<n> <v>"`, `"<at> bend <v>"`, `"<at> pressure <v>"` or `"<at> program <v>"`
    /// (with ` bank <b>`), then ` ch<n>` unless on the first channel.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    controls: Vec<String>,
}

fn is_zero(n: &f64) -> bool {
    *n == 0.0
}

fn note_text(n: &Note) -> String {
    let mut text = format!("{} {} {} {}", n.at, n.len, n.pitch, n.vel);
    if n.ch != 0 {
        text.push_str(&format!(" ch{}", n.ch + 1));
    }
    if n.off_vel != OFF_VELOCITY {
        text.push_str(&format!(" off{}", n.off_vel));
    }
    if n.mute {
        text.push_str(" muted");
    }
    text
}

fn control_text(c: &Control) -> String {
    let mut text = match c.kind {
        ControlKind::Cc(n) => format!("{} cc{n} {}", c.at, c.value),
        ControlKind::PitchBend => format!("{} bend {}", c.at, c.value),
        ControlKind::Pressure => format!("{} pressure {}", c.at, c.value),
        ControlKind::Program { bank: None } => format!("{} program {}", c.at, c.value),
        ControlKind::Program { bank: Some(b) } => format!("{} program {} bank {b}", c.at, c.value),
    };
    if c.ch != 0 {
        text.push_str(&format!(" ch{}", c.ch + 1));
    }
    text
}

fn number<T: std::str::FromStr>(word: Option<&str>, what: &str, text: &str) -> Result<T, String> {
    word.and_then(|w| w.parse().ok()).ok_or_else(|| format!("not a note or event: \"{text}\" ({what})"))
}

/// A trailing `ch<n>`, `off<v>`, `muted`: the channel (0-based), the release velocity and
/// whether it is muted.
fn tail<'a>(words: impl Iterator<Item = &'a str>, text: &str, notes: bool) -> Result<(u8, u8, bool), String> {
    let (mut ch, mut off, mut mute) = (0u8, OFF_VELOCITY, false);
    for word in words {
        if let Some(n) = word.strip_prefix("ch") {
            let n: u8 = number(Some(n), "channel", text)?;
            if !(1..=16).contains(&n) {
                return Err(format!("not a note or event: \"{text}\" (channels are 1 to 16)"));
            }
            ch = n - 1;
        } else if let Some(v) = word.strip_prefix("off").filter(|_| notes) {
            off = number::<u8>(Some(v), "release velocity", text)?.min(127);
        } else if word == "muted" && notes {
            mute = true;
        } else {
            return Err(format!("not a note or event: \"{text}\" (\"{word}\")"));
        }
    }
    Ok((ch, off, mute))
}

fn parse_note(text: &str) -> Result<Note, String> {
    let mut words = text.split_whitespace();
    let at = number(words.next(), "start", text)?;
    let len: i64 = number(words.next(), "length", text)?;
    let pitch: u8 = number(words.next(), "pitch", text)?;
    let vel: u8 = number(words.next(), "velocity", text)?;
    if len < 1 || pitch > 127 || !(1..=127).contains(&vel) {
        return Err(format!("not a note: \"{text}\""));
    }
    let (ch, off_vel, mute) = tail(words, text, true)?;
    Ok(Note { at, len, pitch, vel, ch, off_vel, mute })
}

fn parse_control(text: &str) -> Result<Control, String> {
    let mut words = text.split_whitespace().peekable();
    let at = number(words.next(), "time", text)?;
    let kind = match words.next() {
        Some("bend") => ControlKind::PitchBend,
        Some("pressure") => ControlKind::Pressure,
        Some("program") => ControlKind::Program { bank: None },
        Some(cc) if cc.starts_with("cc") => ControlKind::Cc(number::<u8>(Some(&cc[2..]), "controller", text)?.min(127)),
        _ => return Err(format!("not an event: \"{text}\"")),
    };
    let value: u16 = number(words.next(), "value", text)?;
    let kind = match (kind, words.peek()) {
        (ControlKind::Program { .. }, Some(&"bank")) => {
            words.next();
            ControlKind::Program { bank: Some(number(words.next(), "bank", text)?) }
        }
        (kind, _) => kind,
    };
    if value > Control::max(kind) {
        return Err(format!("not an event: \"{text}\" (the value is too large)"));
    }
    let (ch, _, _) = tail(words, text, false)?;
    Ok(Control { at, ch, kind, value })
}

/// The trackpad played as drum pads (`#trackpad`): an input port of Moody's own. Every port
/// does not take it in: only a track that names it, and the track the Editor plays it on.
pub const TRACKPAD_PORT: &str = "Trackpad";

/// A track's MIDI input (I-1, R-1): the port it hears, or every port, and the channel, or
/// every channel. A track that has one records MIDI rather than audio, and plays what
/// comes in through its instrument (`TrackProps::midi_in`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MidiIn {
    /// The port by its name, as the system lists it; none is every port.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
    /// 0–15; none is every channel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<u8>,
    /// Another track whose Modular sends MIDI out (`Board::sends_midi`): it hears that
    /// instead of any port.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<crate::TrackId>,
}

/// How `track.set_midi_input` names another track as a port: `track:<id>`.
pub const TRACK_PORT_PREFIX: &str = "track:";

impl MidiIn {
    /// Whether an event from `port` on channel `ch` is heard.
    pub fn hears(&self, port: &str, ch: u8) -> bool {
        if self.track.is_some() {
            return false;
        }
        let every = port != TRACKPAD_PORT;
        self.port.as_deref().map_or(every, |p| p == port) && self.channel.is_none_or(|c| c == ch)
    }

    /// As the header and menus say it: "All MIDI", "Keys", "Keys · ch 2".
    pub fn label(&self) -> String {
        if self.track.is_some() {
            return "From a track".into();
        }
        match (&self.port, self.channel) {
            (None, None) => "All MIDI".into(),
            (None, Some(c)) => format!("MIDI ch {}", c + 1),
            (Some(p), None) => p.clone(),
            (Some(p), Some(c)) => format!("{p} · ch {}", c + 1),
        }
    }
}

/// The value a program lane keeps for a program (0–127) and its bank: the program alone
/// when no bank is selected, else `(bank + 1) × 128 + program`, so that one number holds
/// both and a lane steps through them.
pub fn program_value(bank: Option<u16>, program: u8) -> f64 {
    match bank {
        None => (program & 127) as f64,
        Some(b) => ((b.min(16383) as u32 + 1) * 128 + (program & 127) as u32) as f64,
    }
}

/// The bank (when selected) and program of a program lane's value.
pub fn program_of(value: f64) -> (Option<u16>, u8) {
    let v = value.round().max(0.0) as u32;
    match v < 128 {
        true => (None, v as u8),
        false => (Some(((v / 128 - 1).min(16383)) as u16), (v % 128) as u8),
    }
}

/// Where a track's MIDI goes in place of its instrument: a hardware port and channel (I-5).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MidiOut {
    pub port: String,
    /// 0–15.
    pub channel: u8,
}
