//! The pitch edits of an audio item (16a): what is changed of each sung note, which the
//! pitch tools (`moody_analysis::tune`) turn into the curve the shifter plays.
//!
//! Notes are found, not owned: the item keeps the edits, each by a second of its *source*
//! inside the note it was made on, and a note found there takes it. If the finding improves,
//! the notes are found again and the edits land on them by time; a note with no edit, and an
//! edit that lands on no note, is as sung. As the gain line, a split leaves every edit on both
//! halves and each plays what is inside it.
//!
//! The item also keeps where its notes are cut otherwise than they were found: the user's
//! cuts, and the finding's cuts the user took out (a join), each by the source second of
//! the cut. The notes of the item are those found, joined and cut so
//! (`moody_analysis::tune::item_notes`).

use serde::{Deserialize, Serialize};

/// The most a note is shifted each way, semitones.
pub const SHIFT_RANGE: f64 = 24.0;
/// The most a note's formants are moved each way, semitones.
pub const FORMANT_RANGE: f64 = 12.0;
/// The longest an end of a note is made to take, seconds.
pub const END_LONGEST: f64 = 0.3;
/// The most a vibrato, or how far an end strays, is scaled: twice as sung.
pub const SCALE_MOST: f64 = 2.0;

/// An end of a note (16a, "The start and end of a note"): how far the pitch strays there,
/// as a share of how far it strayed as sung, and how long it takes to settle, seconds;
/// none is as long as it took as sung.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct End {
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub amount: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub len: Option<f64>,
}

impl End {
    pub const AS_SUNG: End = End { amount: 1.0, len: None };
}

impl Default for End {
    fn default() -> Self {
        End::AS_SUNG
    }
}

/// What is changed of one note; `AS_SUNG` changes nothing. Shares are 1.0 for 100%.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct NoteValues {
    /// Moves the whole note, line and all, semitones (to the cent).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub shift: f64,
    /// Pulls the note's centre onto the semitone it is shifted to (the row it is drawn on),
    /// 0 to 1: 1 puts a flat note in tune.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub centre: f64,
    /// Scales the wavering about the note's slow line, 0 to 2.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub vibrato: f64,
    /// Scales the slow line's wander about the centre, 0 to 1.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub drift: f64,
    /// The start (a scoop up into it, a fall from the note before) and the end.
    #[serde(rename = "in", default, skip_serializing_if = "End::is_as_sung")]
    pub into: End,
    #[serde(default, skip_serializing_if = "End::is_as_sung")]
    pub out: End,
    /// Moves the formants and not the pitch, semitones (to the cent): up a smaller voice.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub formant: f64,
}

impl End {
    fn is_as_sung(&self) -> bool {
        *self == End::AS_SUNG
    }

    fn clamped(self) -> End {
        End {
            amount: share(self.amount, SCALE_MOST, 1.0),
            len: self.len.filter(|l| !l.is_nan()).map(|l| l.clamp(0.0, END_LONGEST)),
        }
    }

    fn is_valid(&self) -> bool {
        (0.0..=SCALE_MOST).contains(&self.amount) && self.len.is_none_or(|l| (0.0..=END_LONGEST).contains(&l))
    }
}

impl NoteValues {
    pub const AS_SUNG: NoteValues =
        NoteValues { shift: 0.0, centre: 0.0, vibrato: 1.0, drift: 1.0, into: End::AS_SUNG, out: End::AS_SUNG, formant: 0.0 };

    pub fn is_as_sung(&self) -> bool {
        *self == NoteValues::AS_SUNG
    }

    /// Held to their ranges; what is not a number is as sung.
    pub fn clamped(self) -> NoteValues {
        let shift = if self.shift.is_nan() { 0.0 } else { self.shift.clamp(-SHIFT_RANGE, SHIFT_RANGE) };
        NoteValues {
            shift,
            centre: share(self.centre, 1.0, 0.0),
            vibrato: share(self.vibrato, SCALE_MOST, 1.0),
            drift: share(self.drift, 1.0, 1.0),
            into: self.into.clamped(),
            out: self.out.clamped(),
            formant: if self.formant.is_nan() { 0.0 } else { self.formant.clamp(-FORMANT_RANGE, FORMANT_RANGE) },
        }
    }

    pub fn is_valid(&self) -> bool {
        (-SHIFT_RANGE..=SHIFT_RANGE).contains(&self.shift)
            && (0.0..=1.0).contains(&self.centre)
            && (0.0..=SCALE_MOST).contains(&self.vibrato)
            && (0.0..=1.0).contains(&self.drift)
            && self.into.is_valid()
            && self.out.is_valid()
            && (-FORMANT_RANGE..=FORMANT_RANGE).contains(&self.formant)
    }
}

impl Default for NoteValues {
    fn default() -> Self {
        NoteValues::AS_SUNG
    }
}

/// The values of the note found around `at`, a second of the source.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct NoteEdit {
    pub at: f64,
    #[serde(flatten)]
    pub values: NoteValues,
}

/// An item's pitch edits, in order of `at`, none of them as sung, and its cuts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PitchEdits {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<NoteEdit>,
    /// Where the user cut a note, source seconds, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cuts: Vec<f64>,
    /// Where the finding cut two notes that the user joined, source seconds, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub joins: Vec<f64>,
}

impl PitchEdits {
    pub fn is_empty(&self) -> bool {
        self.notes.is_empty() && self.cuts.is_empty() && self.joins.is_empty()
    }

    /// Whether any note is cut or joined otherwise than found.
    pub fn is_recut(&self) -> bool {
        !(self.cuts.is_empty() && self.joins.is_empty())
    }

    /// With a cut of the user's at source second `at`.
    pub fn with_cut(&self, at: f64) -> PitchEdits {
        let mut out = self.clone();
        let i = out.cuts.partition_point(|c| *c < at);
        out.cuts.insert(i, at);
        out
    }

    /// With the finding's cut at source second `at` taken out.
    pub fn with_join(&self, at: f64) -> PitchEdits {
        let mut out = self.clone();
        let i = out.joins.partition_point(|c| *c < at);
        out.joins.insert(i, at);
        out
    }

    /// The edit of the note over source seconds `from..to`: the first inside it.
    pub fn edit_in(&self, from: f64, to: f64) -> Option<&NoteEdit> {
        let first = self.notes.partition_point(|e| e.at < from);
        self.notes.get(first).filter(|e| e.at < to)
    }

    /// The values of the note over `from..to`: as sung when it has no edit.
    pub fn values_in(&self, from: f64, to: f64) -> NoteValues {
        self.edit_in(from, to).map_or(NoteValues::AS_SUNG, |e| e.values)
    }

    /// With the note over `from..to` set to `values` (held to their ranges): one edit in
    /// its middle, or none when as sung.
    pub fn with(&self, from: f64, to: f64, values: NoteValues) -> PitchEdits {
        let mut notes: Vec<NoteEdit> = self.notes.iter().filter(|e| !(from..to).contains(&e.at)).copied().collect();
        let values = values.clamped();
        if !values.is_as_sung() {
            notes.push(NoteEdit { at: 0.5 * (from + to), values });
            notes.sort_by(|a, b| a.at.total_cmp(&b.at));
        }
        PitchEdits { notes, ..self.clone() }
    }

    /// The edits of two pieces glued into one at source second `seam`: each piece's own on
    /// its side of it, values and cuts alike. `self` plays the source before the seam when
    /// `before` (reversed, the piece first on the timeline plays the later part).
    pub fn joined(&self, other: &PitchEdits, seam: f64, before: bool) -> PitchEdits {
        let (low, high) = if before { (self, other) } else { (other, self) };
        let mut notes: Vec<NoteEdit> = low.notes.iter().filter(|e| e.at < seam).copied().collect();
        notes.extend(high.notes.iter().filter(|e| e.at >= seam).copied());
        let sides = |of: fn(&PitchEdits) -> &Vec<f64>| -> Vec<f64> {
            of(low).iter().filter(|c| **c < seam).chain(of(high).iter().filter(|c| **c >= seam)).copied().collect()
        };
        PitchEdits { notes, cuts: sides(|e| &e.cuts), joins: sides(|e| &e.joins) }
    }

    /// Whether every edit is at a finite second, in order, in range, and changes something,
    /// and the cuts are finite seconds in order.
    pub fn is_valid(&self) -> bool {
        let in_order = |x: &[f64]| x.iter().all(|c| c.is_finite()) && x.windows(2).all(|w| w[0] <= w[1]);
        self.notes.iter().all(|e| e.at.is_finite() && e.values.is_valid() && !e.values.is_as_sung())
            && self.notes.windows(2).all(|w| w[0].at <= w[1].at)
            && in_order(&self.cuts)
            && in_order(&self.joins)
    }
}

/// A share held to `0..=most`; not a number is `otherwise`.
fn share(x: f64, most: f64, otherwise: f64) -> f64 {
    if x.is_nan() { otherwise } else { x.clamp(0.0, most) }
}

fn one() -> f64 {
    1.0
}

fn is_one(x: &f64) -> bool {
    *x == 1.0
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_takes_one_edit_in_its_middle_and_as_sung_takes_it_away() {
        let up = NoteValues { shift: 2.0, ..NoteValues::AS_SUNG };
        let edits = PitchEdits::default().with(1.0, 2.0, up).with(3.0, 4.0, up);
        assert_eq!(edits.notes.iter().map(|e| e.at).collect::<Vec<_>>(), [1.5, 3.5]);
        assert_eq!(edits.values_in(1.0, 2.0), up);
        assert_eq!(edits.values_in(2.0, 3.0), NoteValues::AS_SUNG);
        // Set again, the note keeps one edit; as sung, none.
        let again = edits.with(1.0, 2.0, NoteValues { shift: -1.0, ..up });
        assert_eq!((again.notes.len(), again.values_in(1.0, 2.0).shift), (2, -1.0));
        assert_eq!(again.with(1.0, 2.0, NoteValues::AS_SUNG).notes.len(), 1);
        assert!(again.is_valid());
    }

    #[test]
    fn values_are_held_to_their_ranges() {
        let wild = NoteValues {
            shift: 40.0,
            centre: 3.0,
            vibrato: f64::NAN,
            drift: -1.0,
            into: End { amount: 5.0, len: Some(2.0) },
            out: End { amount: 0.5, len: Some(-1.0) },
            formant: -20.0,
        };
        let held = wild.clamped();
        assert_eq!((held.shift, held.centre, held.vibrato, held.drift, held.formant), (24.0, 1.0, 1.0, 0.0, -12.0));
        assert_eq!((held.into, held.out), (End { amount: 2.0, len: Some(0.3) }, End { amount: 0.5, len: Some(0.0) }));
        assert!(held.is_valid() && !wild.is_valid());
    }

    #[test]
    fn glued_pieces_keep_their_own_edits_on_their_side_of_the_seam() {
        let up = NoteValues { shift: 2.0, ..NoteValues::AS_SUNG };
        let left = PitchEdits::default().with(1.0, 2.0, up);
        let right = PitchEdits::default().with(1.0, 2.0, up).with(5.0, 6.0, NoteValues { centre: 1.0, ..up });
        let whole = left.joined(&right, 3.0, true);
        assert_eq!(whole.notes.iter().map(|e| e.at).collect::<Vec<_>>(), [1.5, 5.5]);
        // Reversed, the piece first on the timeline plays what is after the seam.
        assert_eq!(left.joined(&right, 3.0, false).notes, right.notes[..1]);
    }

    #[test]
    fn glued_pieces_keep_their_own_cuts_on_their_side_of_the_seam() {
        let left = PitchEdits::default().with_cut(1.0).with_cut(4.0).with_join(2.0);
        let right = PitchEdits::default().with_cut(1.0).with_join(5.0).with_cut(3.5);
        let whole = left.joined(&right, 3.0, true);
        assert_eq!((whole.cuts, whole.joins), (vec![1.0, 3.5], vec![2.0, 5.0]));
        assert!(!PitchEdits::default().with_cut(1.0).is_empty());
    }

    #[test]
    fn cuts_are_written_only_when_there_are_some() {
        let edits = PitchEdits::default().with_cut(1.25).with_join(2.5);
        let text = serde_json::to_string(&edits).unwrap();
        assert_eq!(text, r#"{"cuts":[1.25],"joins":[2.5]}"#);
        assert_eq!(serde_json::from_str::<PitchEdits>(&text).unwrap(), edits);
        assert!(edits.is_valid() && edits.is_recut());
    }

    #[test]
    fn edits_as_sung_are_not_written() {
        let edits = PitchEdits::default().with(
            1.0,
            2.0,
            NoteValues { shift: 2.0, into: End { amount: 0.0, len: None }, ..NoteValues::AS_SUNG },
        );
        let text = serde_json::to_string(&edits).unwrap();
        assert_eq!(text, r#"{"notes":[{"at":1.5,"shift":2.0,"in":{"amount":0.0}}]}"#);
        assert_eq!(serde_json::from_str::<PitchEdits>(&text).unwrap(), edits);
    }
}
