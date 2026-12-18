//! Arrangements (O-3): named, ordered lists of the project's sections, a section as often
//! as wanted. The timeline as it lies is always there and is no arrangement; these are
//! other orders to play, render or apply it in (DESIGN §15).

use crate::{ArrangementId, Error, Section, SectionId};
use serde::{Deserialize, Serialize};

/// Entries that follow each other on the timeline this closely play through with no jump.
const NEAR: f64 = 1e-6;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Arrangement {
    pub id: ArrangementId,
    pub name: String,
    /// The sections played, in order, by id so that renaming or moving one changes
    /// nothing here. An entry whose section is gone, or has become a marker, is passed
    /// over where the arrangement is used.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<Entry>,
}

/// An entry of an arrangement: a section, played `times` times before the next entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub section: SectionId,
    /// At least 1.
    pub times: u32,
}

/// The most an entry repeats: a count typed wrong does not make an hour of song.
pub const MAX_REPEATS: u32 = 99;

impl Entry {
    pub fn once(section: SectionId) -> Self {
        Entry { section, times: 1 }
    }
}

/// An entry is written as its section's id, or with its count when it repeats.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum EntryText {
    Once(SectionId),
    Times { section: SectionId, times: u32 },
}

impl Serialize for Entry {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self.times {
            1 => EntryText::Once(self.section).serialize(s),
            times => EntryText::Times { section: self.section, times }.serialize(s),
        }
    }
}

impl<'de> Deserialize<'de> for Entry {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match EntryText::deserialize(d)? {
            EntryText::Once(section) => Entry::once(section),
            EntryText::Times { section, times } => Entry { section, times: times.clamp(1, MAX_REPEATS) },
        })
    }
}

/// A stretch of the timeline an arrangement plays in one go: one entry, or several that
/// follow each other on the timeline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leg {
    pub start: f64,
    pub end: f64,
    /// The first of the sections it plays, counted from 0 among all played (`played`).
    pub entry: usize,
}

impl Arrangement {
    /// An arrangement that plays `sections` once each, in that order.
    pub fn new(name: impl Into<String>, sections: Vec<SectionId>) -> Self {
        Self { id: ArrangementId::new(), name: name.into(), entries: sections.into_iter().map(Entry::once).collect() }
    }

    /// What plays, section by section: each entry whose section is a region of
    /// `sections`, as often as it repeats.
    pub fn played<'a>(&self, sections: &'a [Section]) -> Vec<&'a Section> {
        let mut out = Vec::new();
        for e in &self.entries {
            if let Some(s) = sections.iter().find(|s| s.id == e.section && !s.is_marker()) {
                out.extend(std::iter::repeat_n(s, e.times as usize));
            }
        }
        out
    }

    /// The entry that the `n`th section played (`played`) belongs to.
    pub fn entry_of(&self, sections: &[Section], n: usize) -> Option<usize> {
        let mut before = 0;
        for (index, e) in self.entries.iter().enumerate() {
            if sections.iter().any(|s| s.id == e.section && !s.is_marker()) {
                before += e.times as usize;
                if n < before {
                    return Some(index);
                }
            }
        }
        None
    }

    /// What it plays, as stretches of the timeline in order: at the end of one the
    /// playhead jumps to the start of the next. Two entries that follow each other on the
    /// timeline are one stretch.
    pub fn legs(&self, sections: &[Section]) -> Vec<Leg> {
        let mut legs: Vec<Leg> = Vec::new();
        for (entry, s) in self.played(sections).into_iter().enumerate() {
            match legs.last_mut() {
                Some(last) if (last.end - s.start).abs() <= NEAR => last.end = s.end(),
                _ => legs.push(Leg { start: s.start, end: s.end(), entry }),
            }
        }
        legs
    }

    /// How long it plays, seconds.
    pub fn secs(&self, sections: &[Section]) -> f64 {
        self.played(sections).iter().map(|s| s.len).sum()
    }
}

/// Says why the arrangements cannot be kept: a name that is empty or used twice, an id
/// used twice, an entry that plays no times or too many. Entries are not checked: a section may go and come back within one edit,
/// and whoever edits takes the entries of those that are gone out after it.
pub(crate) fn check(arrangements: &[Arrangement]) -> Result<(), Error> {
    for (n, a) in arrangements.iter().enumerate() {
        if a.name.trim().is_empty() {
            return Err(Error::Invalid("an arrangement needs a name".into()));
        }
        let earlier = &arrangements[..n];
        if earlier.iter().any(|e| e.name.eq_ignore_ascii_case(&a.name)) {
            return Err(Error::Invalid(format!("there is already an arrangement named \"{}\"", a.name)));
        }
        if earlier.iter().any(|e| e.id == a.id) {
            return Err(Error::Invalid(format!("arrangement {} is there twice", a.id)));
        }
        if a.entries.iter().any(|e| !(1..=MAX_REPEATS).contains(&e.times)) {
            return Err(Error::Invalid(format!("an entry plays from 1 to {MAX_REPEATS} times")));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song() -> Vec<Section> {
        vec![
            Section::new("Intro", 0.0, 4.0),
            Section::new("Verse", 4.0, 8.0),
            Section::new("Chorus", 12.0, 8.0),
            Section::new("Mark", 5.0, 0.0),
        ]
    }

    #[test]
    fn entries_that_follow_each_other_on_the_timeline_are_one_leg() {
        let s = song();
        let a = Arrangement::new("Live", vec![s[0].id, s[1].id, s[2].id, s[2].id, s[1].id, s[2].id]);
        let legs: Vec<(f64, f64, usize)> = a.legs(&s).iter().map(|l| (l.start, l.end, l.entry)).collect();
        assert_eq!(legs, [(0.0, 20.0, 0), (12.0, 20.0, 3), (4.0, 20.0, 4)]);
        assert_eq!(a.secs(&s), 4.0 + 8.0 + 8.0 + 8.0 + 8.0 + 8.0);
    }

    #[test]
    fn an_entry_of_a_marker_or_of_a_section_that_is_gone_is_passed_over() {
        let s = song();
        let a = Arrangement::new("Live", vec![s[2].id, s[3].id, SectionId::new(), s[0].id]);
        let names: Vec<&str> = a.played(&s).iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Chorus", "Intro"]);
        assert_eq!(a.legs(&s).len(), 2);
    }

    #[test]
    fn an_entry_that_repeats_plays_its_section_again_with_a_jump_back_to_its_start() {
        let s = song();
        let mut a = Arrangement::new("Live", vec![s[1].id, s[2].id]);
        a.entries[1].times = 3;
        let names: Vec<&str> = a.played(&s).iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Verse", "Chorus", "Chorus", "Chorus"]);
        let legs: Vec<(f64, f64, usize)> = a.legs(&s).iter().map(|l| (l.start, l.end, l.entry)).collect();
        assert_eq!(legs, [(4.0, 20.0, 0), (12.0, 20.0, 2), (12.0, 20.0, 3)]);
        assert_eq!(
            (a.entry_of(&s, 0), a.entry_of(&s, 1), a.entry_of(&s, 3), a.entry_of(&s, 4)),
            (Some(0), Some(1), Some(1), None)
        );
        // Written as an id alone when it plays once, and read back either way.
        let text = serde_json::to_string(&a).unwrap();
        assert!(text.contains(&format!("\"{}\",{{\"section\"", s[1].id)) && text.contains("\"times\":3"), "{text}");
        assert_eq!(serde_json::from_str::<Arrangement>(&text).unwrap(), a);
        a.entries[1].times = 0;
        assert!(check(&[a]).is_err());
    }

    #[test]
    fn names_and_ids_are_used_once() {
        let a = Arrangement::new("Live", vec![]);
        assert!(check(&[a.clone(), Arrangement::new("live", vec![])]).is_err());
        assert!(check(&[a.clone(), a.clone()]).is_err());
        assert!(check(&[a.clone(), Arrangement::new(" ", vec![])]).is_err());
        assert!(check(&[a, Arrangement::new("Short", vec![])]).is_ok());
    }
}
