//! What an instrument is given besides audio: MIDI messages placed within a block, and
//! where the transport is, which hosted plug-ins also hand on (tempo-synced delays).

/// A MIDI message of up to three bytes (`bytes[0]` the status), `frame` frames into the
/// block it is given with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MidiEvent {
    pub frame: u32,
    pub bytes: [u8; 3],
}

impl MidiEvent {
    pub fn note_on(frame: u32, ch: u8, pitch: u8, vel: u8) -> Self {
        Self { frame, bytes: [0x90 | (ch & 15), pitch & 127, vel & 127] }
    }

    pub fn note_off(frame: u32, ch: u8, pitch: u8, vel: u8) -> Self {
        Self { frame, bytes: [0x80 | (ch & 15), pitch & 127, vel & 127] }
    }

    pub fn channel(&self) -> u8 {
        self.bytes[0] & 15
    }

    /// A note-on with a velocity (a note-on of velocity 0 is a note-off, as MIDI has it).
    pub fn is_note_on(&self) -> bool {
        self.bytes[0] & 0xf0 == 0x90 && self.bytes[2] > 0
    }

    pub fn is_note_off(&self) -> bool {
        self.bytes[0] & 0xf0 == 0x80 || (self.bytes[0] & 0xf0 == 0x90 && self.bytes[2] == 0)
    }
}

/// The most MIDI messages one block carries to an instrument: the engine's 8192 from the
/// song, the keys and the chase, and the ends of the 16 notes the window may be sounding.
/// Every host of an instrument keeps room for this many.
pub const MOST_EVENTS: usize = 8192 + 16;

/// Puts as many of `events` into `into` as `room` allows. When they do not all fit the
/// note-offs go first, and of the rest the earliest: a lost note-on is a missed note, a
/// lost note-off one that hangs. Allocates nothing when `into` has the room.
pub fn keep_ends(events: &[MidiEvent], room: usize, into: &mut Vec<MidiEvent>) {
    if events.len() <= room {
        into.extend_from_slice(events);
        return;
    }
    let offs = events.iter().filter(|e| e.is_note_off()).count();
    let (mut offs_room, mut rest_room) = (offs.min(room), room.saturating_sub(offs));
    for e in events {
        let room = if e.is_note_off() { &mut offs_room } else { &mut rest_room };
        if *room > 0 {
            *room -= 1;
            into.push(*e);
        }
    }
}

/// The transport at the start of a block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transport {
    pub playing: bool,
    /// Quarter notes per minute here.
    pub bpm: f64,
    /// Quarter notes from the start of the song.
    pub beat: f64,
    pub secs: f64,
    /// The quarter note the bar here starts on, and the bar, counted from 0.
    pub bar_beat: f64,
    pub bar: u32,
    /// The signature: beats in a bar and the note that is one.
    pub signature: (u32, u32),
    /// The loop, in quarter notes, while one is on.
    pub looping: Option<(f64, f64)>,
    /// The song's key here: its root (0 is C) and the pitch classes above the root in it, a
    /// bit each (bit 0 the root). None where the song has no key.
    pub key: Option<(u8, u16)>,
}

impl Default for Transport {
    fn default() -> Self {
        Self {
            playing: false,
            bpm: 120.0,
            beat: 0.0,
            secs: 0.0,
            bar_beat: 0.0,
            bar: 0,
            signature: (4, 4),
            looping: None,
            key: None,
        }
    }
}

#[cfg(test)]
mod keep_ends_tests {
    use super::*;

    #[test]
    fn what_does_not_fit_loses_note_ons_and_controllers_before_any_note_off() {
        let events = [
            MidiEvent::note_on(0, 0, 60, 100),
            MidiEvent { frame: 1, bytes: [0xb0, 1, 64] },
            MidiEvent::note_on(2, 0, 62, 100),
            MidiEvent::note_off(3, 0, 60, 0),
            MidiEvent::note_on(4, 0, 64, 0),
        ];
        let mut into = Vec::new();
        keep_ends(&events, 3, &mut into);
        assert_eq!(into, [events[0], events[3], events[4]], "both ends, and the earliest of the rest, in order");
        into.clear();
        keep_ends(&events, 1, &mut into);
        assert_eq!(into, [events[3]]);
        into.clear();
        keep_ends(&events, 9, &mut into);
        assert_eq!(into, events);
    }
}
