//! Trackpad notes (the design page's `trackpad-notes`): how a MIDI track's notes are laid on
//! the trackpad's pads, kept with the track. Every pad plays the key in force, so there is no
//! wrong note: a strip of the scale, two octaves of it, rows a fourth apart, or the key's
//! chords over their bass notes. What a held or moving finger does is kept here too.

use crate::Key;
use serde::{Deserialize, Serialize};

/// How the trackpad is cut for notes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteLayout {
    /// One row: the scale from the root to the root an octave up.
    #[default]
    Strip,
    /// The scale on the near row, an octave up on the far one.
    Octaves,
    /// 6 × 4, each row a fourth (in the scale) above the one nearer you.
    Fourths,
    /// A column per step of the scale: its bass note, its triad, its seventh.
    Chords,
}

impl NoteLayout {
    pub const ALL: [NoteLayout; 4] = [NoteLayout::Strip, NoteLayout::Octaves, NoteLayout::Fourths, NoteLayout::Chords];

    /// As `trackpad.layout` names it.
    pub fn key(self) -> &'static str {
        match self {
            NoteLayout::Strip => "strip",
            NoteLayout::Octaves => "octaves",
            NoteLayout::Fourths => "fourths",
            NoteLayout::Chords => "chords",
        }
    }

    pub fn from_key(key: &str) -> Option<NoteLayout> {
        NoteLayout::ALL.into_iter().find(|l| l.key().eq_ignore_ascii_case(key.trim()))
    }

    pub fn name(self) -> &'static str {
        match self {
            NoteLayout::Strip => "Strip",
            NoteLayout::Octaves => "2 octaves",
            NoteLayout::Fourths => "Fourths",
            NoteLayout::Chords => "Chords",
        }
    }

    /// Columns and rows for a scale of `n` notes.
    pub fn grid(self, n: usize) -> (usize, usize) {
        match self {
            NoteLayout::Strip => (n + 1, 1),
            NoteLayout::Octaves => (n, 2),
            NoteLayout::Fourths => (6, 4),
            NoteLayout::Chords => (n, 3),
        }
    }

    /// Whether a finger slid along a row plays the next pad: single notes only.
    pub fn slides(self) -> bool {
        self != NoteLayout::Chords
    }
}

/// What a finger held down does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Held {
    /// Holds its notes until it lifts, as a key does.
    #[default]
    Sustain,
    /// Plays them again on every step of the grid.
    Repeat,
    /// Plays a chord's notes one by one, up, a step each.
    Arpeggio,
}

impl Held {
    pub const ALL: [Held; 3] = [Held::Sustain, Held::Repeat, Held::Arpeggio];

    pub fn key(self) -> &'static str {
        match self {
            Held::Sustain => "sustain",
            Held::Repeat => "repeat",
            Held::Arpeggio => "arpeggio",
        }
    }

    pub fn from_key(key: &str) -> Option<Held> {
        Held::ALL.into_iter().find(|h| h.key().eq_ignore_ascii_case(key.trim()))
    }

    pub fn name(self) -> &'static str {
        match self {
            Held::Sustain => "Sustains",
            Held::Repeat => "Repeats",
            Held::Arpeggio => "Arpeggiates",
        }
    }
}

/// What a held finger moved up sends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Moves {
    Off,
    /// CC 1.
    #[default]
    ModWheel,
    /// CC 74.
    Brightness,
    /// Pitch bend, up.
    Bend,
}

impl Moves {
    pub const ALL: [Moves; 4] = [Moves::Off, Moves::ModWheel, Moves::Brightness, Moves::Bend];

    pub fn key(self) -> &'static str {
        match self {
            Moves::Off => "off",
            Moves::ModWheel => "mod_wheel",
            Moves::Brightness => "brightness",
            Moves::Bend => "bend",
        }
    }

    pub fn from_key(key: &str) -> Option<Moves> {
        Moves::ALL.into_iter().find(|m| m.key().eq_ignore_ascii_case(key.trim()))
    }

    pub fn name(self) -> &'static str {
        match self {
            Moves::Off => "Off",
            Moves::ModWheel => "Mod wheel",
            Moves::Brightness => "Bright",
            Moves::Bend => "Bend",
        }
    }
}

/// A track's notes on the trackpad.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotePads {
    #[serde(default)]
    pub layout: NoteLayout,
    /// The octave of the lowest pad's root, as C4 is middle C (a chord's bass is one lower).
    pub octave: i8,
    #[serde(default)]
    pub held: Held,
    #[serde(default)]
    pub moves: Moves,
}

/// The octaves the lowest pad can be in.
pub const OCTAVES: std::ops::RangeInclusive<i8> = 0..=7;

impl NotePads {
    /// What a track called `name` starts with: a bass low, anything else around middle C.
    pub fn for_track(name: &str) -> NotePads {
        let octave = if name.to_lowercase().contains("bass") { 2 } else { 4 };
        NotePads { layout: NoteLayout::Strip, octave, held: Held::Sustain, moves: Moves::ModWheel }
    }

    /// Columns and rows in `key`.
    pub fn grid(&self, key: Key) -> (usize, usize) {
        self.layout.grid(key.scale.steps().len())
    }

    /// The pitch of step `d` of the scale above the lowest pad's root (negative goes down),
    /// when it is a MIDI note.
    fn pitch(&self, key: Key, d: i32) -> Option<u8> {
        let steps = key.scale.steps();
        let n = steps.len() as i32;
        let (octave, step) = (d.div_euclid(n), d.rem_euclid(n));
        let p = 12 * (self.octave as i32 + 1) + key.root as i32 + 12 * octave + steps[step as usize] as i32;
        u8::try_from(p).ok().filter(|p| *p <= 127)
    }

    /// What each pad plays in `key`, counted along the nearest row first: one note, or a
    /// chord low to high; none where it would be outside MIDI's notes.
    pub fn pads(&self, key: Key) -> Vec<Vec<u8>> {
        let n = key.scale.steps().len() as i32;
        let (cols, rows) = self.grid(key);
        let mut out = Vec::with_capacity(cols * rows);
        for row in 0..rows as i32 {
            for col in 0..cols as i32 {
                let steps: Vec<i32> = match self.layout {
                    NoteLayout::Strip => vec![col],
                    NoteLayout::Octaves => vec![col + row * n],
                    // A fourth is three steps of a seven-note scale, two of a smaller one.
                    NoteLayout::Fourths => vec![col + row * if n >= 7 { 3 } else { 2 }],
                    NoteLayout::Chords if row == 0 => vec![col - n],
                    NoteLayout::Chords => [0, 2, 4, 6][..if row == 1 { 3 } else { 4 }].iter().map(|k| col + k).collect(),
                };
                let ps: Option<Vec<u8>> = steps.into_iter().map(|d| self.pitch(key, d)).collect();
                out.push(ps.unwrap_or_default());
            }
        }
        out
    }

    /// Whether pad `pad` is the key's root (or a chord on it).
    pub fn is_root(&self, key: Key, pad: usize) -> bool {
        let pads = self.pads(key);
        let (cols, _) = self.grid(key);
        match self.layout {
            NoteLayout::Chords => pad.is_multiple_of(cols),
            _ => pads.get(pad).and_then(|p| p.first()).is_some_and(|p| key.is_root(*p)),
        }
    }
}

/// A note's name with its octave, as C4 is middle C: "F#3".
pub fn note_name(pitch: u8) -> String {
    format!("{}{}", Key::root_name(pitch % 12), pitch as i32 / 12 - 1)
}

/// A chord's name from its notes low to high (root first): "Em", "F#dim", "Cmaj7".
pub fn chord_name(notes: &[u8]) -> String {
    let Some(&root) = notes.first() else { return String::new() };
    let up = |k: usize| notes.get(k).map(|p| (*p as i32 - root as i32).rem_euclid(12));
    let quality = match (up(1), up(2)) {
        (Some(4), Some(7)) => "",
        (Some(3), Some(7)) => "m",
        (Some(3), Some(6)) => "dim",
        (Some(4), Some(8)) => "+",
        (Some(_), Some(_)) => "sus",
        _ => "",
    };
    let name = Key::root_name(root % 12);
    let Some(seventh) = up(3) else { return format!("{name}{quality}") };
    let suffix = match (quality, seventh) {
        ("", 11) => "maj7",
        ("", _) => "7",
        ("m", 11) => "m(maj7)",
        ("m", _) => "m7",
        ("dim", 9) => "dim7",
        ("dim", _) => "ø7",
        ("+", _) => "+maj7",
        (_, _) => "7sus",
    };
    format!("{name}{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Scale;

    fn e_minor() -> Key {
        Key::new(4, Scale::Minor)
    }

    #[test]
    fn a_strip_is_the_scale_from_the_root_to_the_root_an_octave_up() {
        let pads = NotePads { octave: 2, ..NotePads::for_track("Keys") };
        let names: Vec<String> = pads.pads(e_minor()).iter().map(|p| note_name(p[0])).collect();
        assert_eq!(names, ["E2", "F#2", "G2", "A2", "B2", "C3", "D3", "E3"]);
        assert!(pads.is_root(e_minor(), 0) && pads.is_root(e_minor(), 7) && !pads.is_root(e_minor(), 3));
    }

    #[test]
    fn fourths_rows_are_three_steps_apart_and_two_in_a_pentatonic() {
        let pads = NotePads { layout: NoteLayout::Fourths, octave: 3, ..NotePads::for_track("") };
        let p = pads.pads(Key::new(0, Scale::Major));
        assert_eq!(p.len(), 24);
        assert_eq!((p[0][0], p[6][0], p[12][0]), (48, 53, 59), "C3, F3, B3");
        let p = pads.pads(Key::new(9, Scale::MinorPentatonic));
        assert_eq!(p[6][0] - p[0][0], 5, "a fourth");
    }

    #[test]
    fn chords_are_the_key_s_own_over_their_bass_an_octave_down() {
        let pads = NotePads { layout: NoteLayout::Chords, octave: 3, ..NotePads::for_track("") };
        let p = pads.pads(e_minor());
        assert_eq!(pads.grid(e_minor()), (7, 3));
        assert_eq!(p[0], [40], "E2 under the chords");
        let triads: Vec<String> = p[7..14].iter().map(|c| chord_name(c)).collect();
        assert_eq!(triads, ["Em", "F#dim", "G", "Am", "Bm", "C", "D"]);
        let sevenths: Vec<String> = p[14..21].iter().map(|c| chord_name(c)).collect();
        assert_eq!(sevenths, ["Em7", "F#ø7", "Gmaj7", "Am7", "Bm7", "Cmaj7", "D7"]);
    }

    #[test]
    fn a_pad_beyond_midi_s_notes_plays_nothing() {
        let pads = NotePads { layout: NoteLayout::Octaves, octave: 9, ..NotePads::for_track("") };
        assert!(pads.pads(e_minor()).iter().any(|p| p.is_empty()));
    }

    #[test]
    fn a_bass_starts_two_octaves_lower() {
        assert_eq!(NotePads::for_track("Synth Bass").octave, 2);
        assert_eq!(NotePads::for_track("Pad").octave, 4);
    }
}
