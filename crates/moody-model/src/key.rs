//! The keys of a project: a root and a scale from a bar on, until the next change
//! (the Key lane). The piano roll shows which rows and notes are in the key and which are
//! not.

use serde::{Deserialize, Serialize};

const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
const FLATS: [&str; 12] = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"];

/// A scale: which semitones above the root are in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scale {
    Major,
    Minor,
    Dorian,
    Phrygian,
    Lydian,
    Mixolydian,
    Locrian,
    HarmonicMinor,
    MelodicMinor,
    MajorPentatonic,
    MinorPentatonic,
    Blues,
}

impl Scale {
    pub const ALL: [Scale; 12] = [
        Scale::Major,
        Scale::Minor,
        Scale::Dorian,
        Scale::Phrygian,
        Scale::Lydian,
        Scale::Mixolydian,
        Scale::Locrian,
        Scale::HarmonicMinor,
        Scale::MelodicMinor,
        Scale::MajorPentatonic,
        Scale::MinorPentatonic,
        Scale::Blues,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Scale::Major => "Major",
            Scale::Minor => "Minor",
            Scale::Dorian => "Dorian",
            Scale::Phrygian => "Phrygian",
            Scale::Lydian => "Lydian",
            Scale::Mixolydian => "Mixolydian",
            Scale::Locrian => "Locrian",
            Scale::HarmonicMinor => "Harmonic minor",
            Scale::MelodicMinor => "Melodic minor",
            Scale::MajorPentatonic => "Major pentatonic",
            Scale::MinorPentatonic => "Minor pentatonic",
            Scale::Blues => "Blues",
        }
    }

    /// The semitones above the root that are in it.
    pub fn steps(self) -> &'static [u8] {
        match self {
            Scale::Major => &[0, 2, 4, 5, 7, 9, 11],
            Scale::Minor => &[0, 2, 3, 5, 7, 8, 10],
            Scale::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Scale::Phrygian => &[0, 1, 3, 5, 7, 8, 10],
            Scale::Lydian => &[0, 2, 4, 6, 7, 9, 11],
            Scale::Mixolydian => &[0, 2, 4, 5, 7, 9, 10],
            Scale::Locrian => &[0, 1, 3, 5, 6, 8, 10],
            Scale::HarmonicMinor => &[0, 2, 3, 5, 7, 8, 11],
            Scale::MelodicMinor => &[0, 2, 3, 5, 7, 9, 11],
            Scale::MajorPentatonic => &[0, 2, 4, 7, 9],
            Scale::MinorPentatonic => &[0, 3, 5, 7, 10],
            Scale::Blues => &[0, 3, 5, 6, 7, 10],
        }
    }

    /// The scale `text` names, however it is cased or spaced: "minor", "Harmonic Minor",
    /// "ionian" and "aeolian" too.
    pub fn parse(text: &str) -> Option<Scale> {
        let plain: String = text.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
        match plain.as_str() {
            "ionian" => return Some(Scale::Major),
            "aeolian" | "naturalminor" => return Some(Scale::Minor),
            _ => {}
        }
        Scale::ALL.into_iter().find(|s| s.name().replace(' ', "").to_lowercase() == plain)
    }
}

/// A root (0 is C, 11 is B) and a scale on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    pub root: u8,
    pub scale: Scale,
}

impl Key {
    pub fn new(root: u8, scale: Scale) -> Key {
        Key { root: root % 12, scale }
    }

    /// The root `text` names: "A", "F#", "Bb".
    pub fn parse_root(text: &str) -> Option<u8> {
        let text = text.trim();
        let at = |names: &[&str; 12]| names.iter().position(|n| n.eq_ignore_ascii_case(text));
        at(&NAMES).or_else(|| at(&FLATS)).map(|n| n as u8)
    }

    pub fn root_name(root: u8) -> &'static str {
        NAMES[(root % 12) as usize]
    }

    /// The key `text` names: a root and then a scale, "A minor", "F# harmonic minor"; a
    /// root alone has `scale`.
    pub fn parse(text: &str, scale: Scale) -> Option<Key> {
        let text = text.trim();
        let (root, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
        let scale = if rest.trim().is_empty() { scale } else { Scale::parse(rest)? };
        Some(Key::new(Key::parse_root(root)?, scale))
    }

    /// "A Minor".
    pub fn name(&self) -> String {
        format!("{} {}", Key::root_name(self.root), self.scale.name())
    }

    /// Whether `pitch` is one of its notes, in any octave.
    pub fn has(&self, pitch: u8) -> bool {
        self.scale.steps().contains(&((pitch + 12 - self.root % 12) % 12))
    }

    /// Whether `pitch` is its root, in any octave.
    pub fn is_root(&self, pitch: u8) -> bool {
        pitch % 12 == self.root % 12
    }
}

/// A change of key: `key` from the start of `bar` (counted from 0) until the next change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyChange {
    pub bar: u32,
    #[serde(flatten)]
    pub key: Key,
}

/// The key in force at `bar`: that of the last change at or before it. None before the
/// first change. `changes` are by bar.
pub fn key_at_bar(changes: &[KeyChange], bar: u32) -> Option<KeyChange> {
    changes.iter().rev().find(|c| c.bar <= bar).copied()
}

/// Sets the key from `bar` on, in place of a change already there.
pub fn set_key(changes: &mut Vec<KeyChange>, bar: u32, key: Key) {
    changes.retain(|c| c.bar != bar);
    changes.push(KeyChange { bar, key });
    changes.sort_by_key(|c| c.bar);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_minor_has_the_white_keys_and_a_for_its_root() {
        let key = Key::new(9, Scale::Minor);
        let inside: Vec<u8> = (60..72).filter(|p| key.has(*p)).collect();
        assert_eq!(inside, [60, 62, 64, 65, 67, 69, 71]);
        assert!(key.is_root(57) && !key.is_root(60));
        assert_eq!(key.name(), "A Minor");
    }

    #[test]
    fn roots_and_scales_are_read_from_their_names() {
        assert_eq!(
            (Key::parse_root("a"), Key::parse_root("F#"), Key::parse_root("Bb"), Key::parse_root("H")),
            (Some(9), Some(6), Some(10), None)
        );
        assert_eq!(Scale::parse("harmonic minor"), Some(Scale::HarmonicMinor));
        assert_eq!(Scale::parse("Aeolian"), Some(Scale::Minor));
        assert_eq!(Scale::parse("jazz"), None);
        assert_eq!(Key::parse("f# harmonic minor", Scale::Major).map(|k| k.name()).as_deref(), Some("F# Harmonic minor"));
        assert_eq!(Key::parse("Bb", Scale::Dorian).map(|k| k.name()).as_deref(), Some("A# Dorian"));
        assert_eq!(Key::parse("A jazz", Scale::Major), None);
    }

    #[test]
    fn a_key_holds_from_its_bar_until_the_next_change() {
        let mut changes = Vec::new();
        set_key(&mut changes, 4, Key::new(9, Scale::Lydian));
        set_key(&mut changes, 0, Key::new(9, Scale::Minor));
        set_key(&mut changes, 4, Key::new(4, Scale::Major));
        let at = |bar| key_at_bar(&changes, bar).map(|c| c.key.name());
        assert_eq!(
            (at(0).as_deref(), at(3).as_deref(), at(4).as_deref(), at(90).as_deref()),
            (Some("A Minor"), Some("A Minor"), Some("E Major"), Some("E Major"))
        );
        assert_eq!(key_at_bar(&changes[1..], 2), None, "none before the first");
    }
}
