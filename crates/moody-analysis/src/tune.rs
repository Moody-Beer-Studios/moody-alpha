//! The pitch tools (16a): what is changed of each sung note (`moody_model::NoteValues`)
//! turned into the curve the shifter plays (`moody_dsp::pitch::psola`), and Correct's rule.
//!
//! A note's sung pitch is taken apart into its centre, the slow line it wanders along and
//! what wavers about that line (vibrato, jitter), with an end region at each side: from the
//! note's start until the pitch first comes within `SETTLED_CENTS` of its line, at most
//! `END_FOUND_MOST`, and likewise backwards from its end. The line is the 150 ms mean the
//! notes' centres are found with (`notes::SLOW_SPAN`), taken twice and only over what lies
//! between the ends, and held flat across them, so that a scoop does not drag it along.
//! Each value then scales its part, and the curve is what moves the sung pitch onto the
//! pitch heard. A note as sung moves nothing: the curve is exactly 0 there, and the shifter
//! plays those stretches to the bit.

use crate::analysis::Analysis;
use crate::notes::{Note, SHORTEST, SLOW_SPAN, half, midi_of, note_over, notes};
use crate::onsets::mix;
use crate::pitch::Pitch;
use moody_dsp::pitch::{Voiced, marks};
use moody_model::{Key, NoteValues, PitchEdits};
use std::f64::consts::FRAC_PI_2;
use std::ops::Range;
use std::sync::Arc;

/// The pitch has settled onto its line once it comes this close, cents.
pub const SETTLED_CENTS: f64 = 20.0;
/// An end of a note, as sung, is at most this long, seconds.
pub const END_FOUND_MOST: f64 = 0.15;
/// Where a note's end meets its body at different values (In 0% beside a vibrato kept),
/// the step there is taken out and glides away over this long, seconds: never a step.
pub const END_EASE: f64 = 0.03;
/// Between two notes sung legato the pitch takes at least this long to move, seconds, at
/// any value: never a step, so no click is heard.
pub const LEGATO: f64 = 0.02;
/// Correct sends a note whose centre is this close to a semitone, cents, to it, in the key
/// or not; further from both, the key decides.
pub const CLEAR_CENTS: f64 = 30.0;
/// A cut made by a click lands on the quietest point this close to it, seconds.
pub const SPLIT_REACH: f64 = 0.02;
/// A cut named by a time is the one this close to it, seconds.
pub const CUT_REACH: f64 = 0.005;
/// A join the item keeps takes the finding's cut this close to where it was, seconds: a
/// finding that improved may have moved it a frame or two.
const JOIN_REACH: f64 = 0.01;

/// A source's pitch and the notes found in it: what the curve is made from. The notes are
/// found as the Pitch view finds them, with the onsets when the analysis is there.
#[derive(Clone, Debug, PartialEq)]
pub struct Sung {
    pub pitch: Arc<Pitch>,
    pub notes: Vec<Note>,
}

impl Sung {
    pub fn new(pitch: Arc<Pitch>, analysis: Option<&Analysis>) -> Self {
        let notes = notes(&pitch, analysis);
        Self { pitch, notes }
    }

    /// The note sung at source second `s`.
    pub fn note_at(&self, s: f64) -> Option<&Note> {
        let i = self.notes.partition_point(|n| n.to <= s);
        self.notes.get(i).filter(|n| n.from <= s)
    }

    /// The pitch marks of the source the pitch was found in (its channels, mixed as they
    /// were for finding it): what the shifter cuts its grains at.
    pub fn marks(&self, channels: &[impl AsRef<[f32]>]) -> Vec<Voiced> {
        marks(&mix(channels), &self.pitch.track)
    }
}

/// The notes of an item playing `sung` with `edits`: those found, joined where the item
/// took a finding's cut out and cut where the user cut them, in order. A piece cut or
/// joined is found again from the pitch (its centre, level and vibrato), so a note that was
/// two sung pitches puts each piece on its own row; a note as found is as found. A cut that
/// lands on no note, or would leave a piece under `SHORTEST`, cuts nothing.
pub fn item_notes(sung: &Sung, edits: &PitchEdits) -> Vec<Note> {
    if !edits.is_recut() {
        return sung.notes.clone();
    }
    let pitch = &sung.pitch;
    let hop = pitch.hop_secs();
    let frame = |s: f64| (s / hop).round().max(0.0) as usize;
    // Each note as frames, and the note found when it is as found.
    let mut spans: Vec<(Range<usize>, Option<&Note>)> =
        sung.notes.iter().map(|n| (frame(n.from)..frame(n.to), Some(n))).collect();
    for at in &edits.joins {
        let nearest = (1..spans.len())
            .filter(|i| spans[i - 1].0.end == spans[*i].0.start)
            .map(|i| (i, (pitch.time(spans[i].0.start) - at).abs()))
            .filter(|(_, d)| *d <= JOIN_REACH)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, _)) = nearest {
            let (next, _) = spans.remove(i);
            spans[i - 1] = (spans[i - 1].0.start..next.end, None);
        }
    }
    let shortest = ((SHORTEST / hop).round() as usize).max(1);
    for at in &edits.cuts {
        let c = frame(*at);
        if let Some(i) = spans.iter().position(|(r, _)| r.start + shortest <= c && c + shortest <= r.end) {
            let whole = spans[i].0.clone();
            spans[i] = (whole.start..c, None);
            spans.insert(i + 1, (c..whole.end, None));
        }
    }
    spans.into_iter().map(|(frames, found)| found.cloned().unwrap_or_else(|| note_over(pitch, frames))).collect()
}

/// Whether note `b` starts where `a` ends: a cut lies between them, the finding's or the user's.
pub fn touching(a: &Note, b: &Note) -> bool {
    (b.from - a.to).abs() < 1e-6
}

/// Where a click at source second `at` cuts `note`: the frame within `SPLIT_REACH` of it
/// where the sound is quietest (of those the nearest), leaving each piece `SHORTEST` at
/// least. None when no such frame is.
pub fn split_point(pitch: &Pitch, note: &Note, at: f64) -> Option<f64> {
    let hop = pitch.hop_secs();
    let frame = |s: f64| (s / hop).round().max(0.0) as usize;
    let shortest = ((SHORTEST / hop).round() as usize).max(1);
    let (a, b) = (frame(note.from) + shortest, frame(note.to).saturating_sub(shortest));
    let lo = frame(at - SPLIT_REACH).max(a);
    let hi = frame(at + SPLIT_REACH).min(b).min(pitch.level_db.len().checked_sub(1)?);
    let level = |i: usize| pitch.level_db[i];
    (lo..=hi)
        .min_by(|x, y| level(*x).total_cmp(&level(*y)).then((pitch.time(*x) - at).abs().total_cmp(&(pitch.time(*y) - at).abs())))
        .map(|i| pitch.time(i))
}

/// A note's sung pitch taken apart.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// Its frames of the track.
    pub frames: Range<usize>,
    /// Its centre, MIDI with cents (`Note::centre`).
    pub centre: f64,
    /// The pitch sung at each frame and its slow line there, MIDI with cents.
    pub midi: Vec<f64>,
    pub line: Vec<f64>,
    /// How many frames its start and its end take to settle onto the line, as sung: 0
    /// when it starts (ends) on pitch.
    pub into: usize,
    pub out: usize,
    hop: f64,
}

impl Shape {
    pub fn new(pitch: &Pitch, note: &Note) -> Shape {
        let hop = pitch.hop_secs();
        let len = pitch.track.len();
        let a = ((note.from / hop).round() as usize).min(len);
        let b = ((note.to / hop).round() as usize).clamp(a, len);
        let midi: Vec<f64> = (a..b).map(|i| pitch.track.hz(i).map_or(note.centre, midi_of)).collect();
        let n = midi.len();
        let most = (END_FOUND_MOST / hop).round() as usize;
        let c = note.centre;
        // The ends guessed against the centre, then the line found between them and the
        // ends found again against it.
        let (i0, o0) = (settle(&midi, |_| c, most, false), settle(&midi, |_| c, most, true));
        let body = if i0 + o0 < n { i0..n - o0 } else { 0..n };
        let h = half(SLOW_SPAN, hop);
        let slow = if body.is_empty() { Vec::new() } else { smooth(&smooth(&midi[body.clone()], h), h) };
        let line: Vec<f64> = (0..n).map(|i| slow[i.clamp(body.start, body.end - 1) - body.start]).collect();
        let (into, out) = (settle(&midi, |i| line[i], most, false), settle(&midi, |i| line[i], most, true));
        let (into, out) = if into + out < n { (into, out) } else { (0, 0) };
        Shape { frames: a..b, centre: c, midi, line, into, out, hop }
    }

    /// How long its start and its end take to settle, as sung, seconds.
    pub fn in_secs(&self) -> f64 {
        self.into as f64 * self.hop
    }

    pub fn out_secs(&self) -> f64 {
        self.out as f64 * self.hop
    }

    /// The pitch heard at each frame with `values`, MIDI with cents.
    pub fn heard(&self, v: &NoteValues) -> Vec<f64> {
        let (n, c) = (self.midi.len(), self.centre);
        if n == 0 {
            return Vec::new();
        }
        let shift = heard_centre(c, v) - c;
        // The ends' new lengths, frames: never more than the note holds.
        let out_len = v.out.len.map_or(self.out as f64, |l| l / self.hop).min(n as f64);
        let in_len = v.into.len.map_or(self.into as f64, |l| l / self.hop).min(n as f64 - out_len);
        // Where each end region now stops (starts), and the body between: an end spread
        // past where it was sung settles holds the body's vibrato off until it is done, or
        // the two would waver at once.
        let in_to = if self.into > 0 { (0..n).find(|i| *i as f64 >= in_len).unwrap_or(n) } else { 0 };
        let out_from = if self.out > 0 { (0..n).find(|i| ((n - 1 - i) as f64) < out_len).unwrap_or(n) } else { n };
        let body = self.into.max(in_to)..(n - self.out).min(out_from);
        // What strayed from the line at (fractional) frame `j`.
        let stray = |j: f64| {
            let j = j.clamp(0.0, (n - 1) as f64);
            let (k, f) = (j.floor() as usize, j - j.floor());
            let at = |k: usize| self.midi[k] - self.line[k];
            if f == 0.0 { at(k) } else { at(k) + f * (at((k + 1).min(n - 1)) - at(k)) }
        };
        let mut heard: Vec<f64> = (0..n)
            .map(|i| {
                let mut p = c + shift + v.drift * (self.line[i] - c);
                if body.contains(&i) {
                    p += v.vibrato * (self.midi[i] - self.line[i]);
                }
                // An end's stray squeezed or spread over its new length.
                let t = i as f64;
                if self.into > 0 && t < in_len {
                    p += v.into.amount * stray(t * self.into as f64 / in_len);
                }
                let k = (n - 1 - i) as f64;
                if self.out > 0 && k < out_len {
                    p += v.out.amount * stray((n - 1) as f64 - k * self.out as f64 / out_len);
                }
                p
            })
            .collect();
        // The seams: where the start's end region stops and where the body's vibrato starts,
        // and their like at the end. A step there beyond what was sung is glided away from
        // the seam into the body, so the ends keep their shape. As sung, or only shifted,
        // nothing steps and nothing changes.
        let ease = ((END_EASE / self.hop).round() as usize).max(1);
        let fade = |m: usize| 0.5 * (1.0 + (std::f64::consts::PI * m as f64 / ease as f64).cos());
        let step = |h: &[f64], k: usize| (h[k] - h[k - 1]) - (self.midi[k] - self.midi[k - 1]);
        let (starts, ends) = (vec![in_to, body.start], vec![out_from, body.end]);
        let seams = |mut at: Vec<usize>| {
            at.retain(|k| (1..n).contains(k) && !body.is_empty());
            at.sort_unstable();
            at.dedup();
            at
        };
        let raw = heard.clone();
        for k in seams(starts) {
            let j = step(&raw, k);
            for m in 0..ease.min(n - k) {
                heard[k + m] -= j * fade(m);
            }
        }
        for k in seams(ends) {
            let j = step(&raw, k);
            for m in 0..ease.min(k) {
                heard[k - 1 - m] += j * fade(m);
            }
        }
        heard
    }
}

/// The centre a note sung at `centre` is heard at with `values`: shifted, then pulled by
/// Centre onto the semitone it was shifted nearest to.
pub fn heard_centre(centre: f64, v: &NoteValues) -> f64 {
    let shifted = centre + v.shift;
    shifted + v.centre * (shifted.round() - shifted)
}

/// How many frames from an end of `midi` (its start, or with `back` its end) it takes to
/// come within `SETTLED_CENTS` of `line`: `most` when it does not by then.
fn settle(midi: &[f64], line: impl Fn(usize) -> f64, most: usize, back: bool) -> usize {
    let n = midi.len();
    let near = SETTLED_CENTS / 100.0;
    (0..n.min(most + 1))
        .find(|k| {
            let i = if back { n - 1 - k } else { *k };
            (midi[i] - line(i)).abs() < near
        })
        .unwrap_or(most.min(n))
}

/// The mean of `x` over `half` frames each side, the window kept inside `x` (moved in at
/// the ends, not shrunk, so that an end follows the frames inside it rather than itself).
fn smooth(x: &[f64], half: usize) -> Vec<f64> {
    let n = x.len();
    let width = (2 * half + 1).min(n);
    let mut sums = Vec::with_capacity(n + 1);
    sums.push(0.0);
    for v in x {
        sums.push(sums.last().unwrap() + v);
    }
    (0..n)
        .map(|i| {
            let a = i.saturating_sub(half).min(n - width);
            (sums[a + width] - sums[a]) / width as f64
        })
        .collect()
}

/// The shift a source is played with: semitones at each frame of its pitch track.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Curve {
    hop: f64,
    values: Vec<f64>,
}

impl Curve {
    /// The shift at source second `secs`, between frames as a line; 0 outside.
    pub fn at(&self, secs: f64) -> f64 {
        if self.values.is_empty() || secs.is_nan() || secs < 0.0 {
            return 0.0;
        }
        let x = secs / self.hop;
        let i = x.floor() as usize;
        let (a, b) = (self.values.get(i).copied().unwrap_or(0.0), self.values.get(i + 1).copied().unwrap_or(0.0));
        if a == b { a } else { a + (x - i as f64) * (b - a) }
    }

    /// Whether it shifts nothing anywhere.
    pub fn is_flat(&self) -> bool {
        self.values.iter().all(|v| *v == 0.0)
    }

    /// Seconds between its frames, and their shifts.
    pub fn hop(&self) -> f64 {
        self.hop
    }

    pub fn values(&self) -> &[f64] {
        &self.values
    }
}

/// The curve that plays `sung` with `edits`: each edited note of the item (`item_notes`) moved from its sung pitch to
/// the pitch heard (`Shape::heard`), and between two notes sung legato, where either is
/// edited, the shift eased from one to the other over `LEGATO` at least.
pub fn curve(sung: &Sung, edits: &PitchEdits) -> Curve {
    let pitch = &sung.pitch;
    let hop = pitch.hop_secs();
    let mut values = vec![0.0; pitch.track.len()];
    let notes = item_notes(sung, edits);
    let mut spans: Vec<(Range<usize>, bool)> = Vec::with_capacity(notes.len());
    for note in &notes {
        let v = edits.values_in(note.from, note.to);
        let shape = Shape::new(pitch, note);
        let edited = !v.is_as_sung();
        if edited {
            for (k, heard) in shape.heard(&v).into_iter().enumerate() {
                values[shape.frames.start + k] = heard - shape.midi[k];
            }
        }
        spans.push((shape.frames, edited));
    }
    ease_joins(&mut values, &spans, hop);
    Curve { hop, values }
}

/// The curve that moves the formants of `sung` with `edits`: each note of the item at its
/// formant all through it, and between two notes sung legato, where either is moved, eased
/// from one to the other as the shift's curve is.
pub fn formant_curve(sung: &Sung, edits: &PitchEdits) -> Curve {
    let pitch = &sung.pitch;
    let hop = pitch.hop_secs();
    let mut values = vec![0.0; pitch.track.len()];
    let notes = item_notes(sung, edits);
    let mut spans: Vec<(Range<usize>, bool)> = Vec::with_capacity(notes.len());
    for note in &notes {
        let formant = edits.values_in(note.from, note.to).formant;
        let frames = Shape::new(pitch, note).frames;
        values[frames.clone()].fill(formant);
        spans.push((frames, formant != 0.0));
    }
    ease_joins(&mut values, &spans, hop);
    Curve { hop, values }
}

/// Between two touching spans of `values`, either `edited`, each side's own value held past
/// the join and eased from the one to the other over `LEGATO` at least.
fn ease_joins(values: &mut [f64], spans: &[(Range<usize>, bool)], hop: f64) {
    let h = ((0.5 * LEGATO / hop).ceil() as usize).max(1);
    for pair in spans.windows(2) {
        let ((a, edited_a), (b, edited_b)) = (&pair[0], &pair[1]);
        if a.end != b.start || a.is_empty() || b.is_empty() || !(edited_a | edited_b) {
            continue;
        }
        let j = b.start;
        let (lo, hi) = (j.saturating_sub(h).max(a.start), (j + h).min(b.end));
        let (before, after) = (values[j - 1], values[j]);
        let width = (hi - lo) as f64;
        for (k, value) in values[lo..hi].iter_mut().enumerate() {
            // Each side's own shift, held past the join, eased from the one to the other.
            let r = (((k as f64 + 0.5) / width) * FRAC_PI_2).sin().powi(2);
            let (left, right) = if lo + k < j { (*value, after) } else { (before, *value) };
            *value = (1.0 - r) * left + r * right;
        }
    }
}

/// Where Correct sends a note whose centre (as shifted) is `centre`, MIDI with cents: the
/// semitone, and whether the key decided it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Correction {
    pub semitone: f64,
    pub by_key: bool,
}

/// Correct's rule (16a, "Head buttons"): within `CLEAR_CENTS` of a semitone, to it, in the
/// key or not (a sung chromatic note is meant); between two, to the one in `key` (the key
/// in force at the note); when both or neither are, or there is no key, the nearer.
pub fn correction(centre: f64, key: Option<Key>) -> Correction {
    let near = centre.round();
    if (centre - near).abs() <= CLEAR_CENTS / 100.0 {
        return Correction { semitone: near, by_key: false };
    }
    let (low, high) = (centre.floor(), centre.floor() + 1.0);
    if let Some(key) = key {
        let has = |p: f64| key.has(p.clamp(0.0, 127.0) as u8);
        match (has(low), has(high)) {
            (true, false) => return Correction { semitone: low, by_key: true },
            (false, true) => return Correction { semitone: high, by_key: true },
            _ => {}
        }
    }
    Correction { semitone: near, by_key: false }
}

/// `values` of a note with `centre` (as found) corrected at `strength` (0 to 1): its centre
/// set to the strength and its shift moved by whole semitones so that it is shifted to the
/// semitone the rule gives. With whether the key decided.
pub fn corrected(centre: f64, values: NoteValues, key: Option<Key>, strength: f64) -> (NoteValues, bool) {
    let shifted = centre + values.shift;
    let to = correction(shifted, key);
    let shift = values.shift + (to.semitone - shifted.round());
    (NoteValues { shift, centre: strength, ..values }.clamped(), to.by_key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use moody_dsp::pitch::Track;
    use moody_model::{End, Scale};

    const RATE: f64 = 48_000.0;
    const HOP: usize = 192;
    const SECS: f64 = HOP as f64 / RATE;

    fn hz(midi: f64) -> f64 {
        440.0 * 2f64.powf((midi - 69.0) / 12.0)
    }

    /// A track of the pitch `midi` gives at each second, `None` unvoiced, and the notes found in it.
    fn sung(secs: f64, midi: impl Fn(f64) -> Option<f64>) -> Sung {
        let n = (secs / SECS) as usize;
        let hz: Vec<f32> = (0..n).map(|i| midi(i as f64 * SECS).map_or(0.0, |m| hz(m) as f32)).collect();
        let confidence = hz.iter().map(|h| if *h > 0.0 { 1.0 } else { 0.0 }).collect();
        let level_db = vec![-10.0; n];
        Sung::new(Arc::new(Pitch { track: Track::new(RATE, HOP, hz, confidence), level_db }), None)
    }

    fn vibrato(t: f64) -> f64 {
        0.35 * (std::f64::consts::TAU * 5.5 * t).sin()
    }

    /// A note from 0.1 to 1.1 s at `midi`, after and before silence.
    fn one(midi: impl Fn(f64) -> f64) -> Sung {
        sung(1.2, |t| (0.1..1.1).contains(&t).then(|| midi(t)))
    }

    fn edit(s: &Sung, n: usize, v: NoteValues) -> PitchEdits {
        PitchEdits::default().with(s.notes[n].from, s.notes[n].to, v)
    }

    /// The pitch heard: as sung, moved by the curve.
    fn heard(s: &Sung, c: &Curve) -> Vec<Option<f64>> {
        (0..s.pitch.track.len()).map(|i| s.pitch.track.hz(i).map(|h| midi_of(h) + c.values()[i])).collect()
    }

    #[test]
    fn notes_as_sung_shift_nothing_at_all() {
        let s = one(|t| 60.0 + vibrato(t));
        let c = curve(&s, &PitchEdits::default());
        assert!(c.is_flat());
        // An edit that lands on no note changes nothing either.
        let away = PitchEdits::default().with(1.15, 1.2, NoteValues { shift: 3.0, ..NoteValues::AS_SUNG });
        assert!(curve(&s, &away).is_flat());
    }

    #[test]
    fn shift_moves_the_whole_note_and_centre_pulls_it_onto_its_semitone() {
        let s = one(|t| 59.7 + vibrato(t));
        assert_eq!(s.notes.len(), 1);
        let up = curve(&s, &edit(&s, 0, NoteValues { shift: 2.0, ..NoteValues::AS_SUNG }));
        let (a, b) = (s.notes[0].from, s.notes[0].to);
        for t in [a + 0.01, 0.5, b - 0.01] {
            assert!((up.at(t) - 2.0).abs() < 1e-9, "{t}: {}", up.at(t));
        }
        assert_eq!(up.at(0.05), 0.0, "nothing outside the note");
        // 30 cents flat, shifted 2 and pulled all the way: +2.3 everywhere, the vibrato kept.
        let tuned = curve(&s, &edit(&s, 0, NoteValues { shift: 2.0, centre: 1.0, ..NoteValues::AS_SUNG }));
        let centre = s.notes[0].centre;
        assert!((tuned.at(0.5) - (62.0 - centre)).abs() < 1e-9 && (centre - 59.7).abs() < 0.02, "{centre}");
        // Half way.
        let half = curve(&s, &edit(&s, 0, NoteValues { centre: 0.5, ..NoteValues::AS_SUNG }));
        assert!((half.at(0.5) - 0.5 * (60.0 - centre)).abs() < 1e-9);
    }

    #[test]
    fn vibrato_and_drift_scale_their_parts_and_leave_the_centre() {
        // A vibrato over a slow wander of 20 cents up and back down.
        let wander = |t: f64| 0.2 * (std::f64::consts::PI * (t - 0.1)).sin();
        let s = one(|t| 57.0 + wander(t) + vibrato(t));
        let swing = |c: &Curve, from: f64, to: f64| {
            let h = heard(&s, c);
            let part: Vec<f64> = (0..h.len()).filter(|i| (from..to).contains(&(*i as f64 * SECS))).filter_map(|i| h[i]).collect();
            part.iter().fold(f64::MIN, |m, p| m.max(*p)) - part.iter().fold(f64::MAX, |m, p| m.min(*p))
        };
        let still = curve(&s, &edit(&s, 0, NoteValues { vibrato: 0.0, ..NoteValues::AS_SUNG }));
        // The wander is left: 20 cents up and down, little else over a cycle of the vibrato.
        assert!(swing(&still, 0.5, 0.7) < 0.06, "{}", swing(&still, 0.5, 0.7));
        let flat = curve(&s, &edit(&s, 0, NoteValues { vibrato: 0.0, drift: 0.0, ..NoteValues::AS_SUNG }));
        assert!(swing(&flat, 0.3, 0.9) < 0.03, "held level: {}", swing(&flat, 0.3, 0.9));
        let wide = curve(&s, &edit(&s, 0, NoteValues { vibrato: 2.0, drift: 0.0, ..NoteValues::AS_SUNG }));
        let w = swing(&wide, 0.3, 0.9);
        assert!((w - 1.4).abs() < 0.12, "twice ±35 cents: {w}");
    }

    #[test]
    fn an_end_is_scaled_in_how_far_it_strays_and_squeezed_or_spread_in_time() {
        // A scoop from 2 semitones under, rising over 100 ms (settled at 90 ms).
        let scoop = |t: f64| -2.0 * (1.0 - ((t - 0.1) / 0.1).min(1.0));
        let s = one(|t| 62.0 + scoop(t));
        let shape = Shape::new(&s.pitch, &s.notes[0]);
        assert!((shape.in_secs() - 0.09).abs() < 0.01, "the start takes {} s", shape.in_secs());
        assert_eq!(shape.out, 0, "it ends on pitch");
        let from = s.notes[0].from;
        // When it first comes within 20 cents of 62, seconds after the start.
        let settled = |c: &Curve| {
            let h = heard(&s, c);
            (0..h.len()).find(|i| *i as f64 * SECS >= from && h[*i].is_some_and(|p| (p - 62.0).abs() < 0.2)).unwrap() as f64
                * SECS
                - from
        };
        let as_sung = settled(&curve(&s, &PitchEdits::default()));
        let none = curve(&s, &edit(&s, 0, NoteValues { into: End { amount: 0.0, len: None }, ..NoteValues::AS_SUNG }));
        assert_eq!(settled(&none), 0.0, "In 0% starts on pitch");
        let long = curve(&s, &edit(&s, 0, NoteValues { into: End { amount: 1.0, len: Some(0.3) }, ..NoteValues::AS_SUNG }));
        let ratio = settled(&long) / as_sung;
        assert!((ratio - 3.33).abs() < 0.2, "300 ms over {as_sung} s: {ratio}");
        // Twice as deep: from 4 semitones under.
        let deep = curve(&s, &edit(&s, 0, NoteValues { into: End { amount: 2.0, len: None }, ..NoteValues::AS_SUNG }));
        assert!((heard(&s, &deep)[(from / SECS).round() as usize].unwrap() - 58.0).abs() < 0.1);
    }

    #[test]
    fn an_end_set_apart_from_the_vibrato_glides_into_it_and_never_steps() {
        // A scoop from 2 semitones under over 200 ms and a fall of 2 over the last 200 ms,
        // a vibrato of ±35 cents all through: one note, as a join makes it.
        let bend = |t: f64| -2.0 * (1.0 - ((t - 0.1) / 0.2).min(1.0)) - 2.0 * ((t - 0.9) / 0.2).max(0.0);
        let s = one(|t| 62.0 + bend(t) + vibrato(t));
        let voiced = s.pitch.track.voiced()[0].clone();
        let note = note_over(&s.pitch, voiced);
        let shape = Shape::new(&s.pitch, &note);
        assert!(shape.into > 10 && shape.out > 10, "{} {}", shape.into, shape.out);
        let end = |amount: f64, len: Option<f64>| End { amount, len };
        for (what, v) in [
            ("As sung", NoteValues::AS_SUNG),
            ("In 0%", NoteValues { into: end(0.0, None), ..NoteValues::AS_SUNG }),
            ("In 300 ms", NoteValues { into: end(1.0, Some(0.3)), ..NoteValues::AS_SUNG }),
            ("In 0% over 300 ms", NoteValues { into: end(0.0, Some(0.3)), ..NoteValues::AS_SUNG }),
            ("In 40 ms", NoteValues { into: end(1.0, Some(0.04)), ..NoteValues::AS_SUNG }),
            ("Out 0%", NoteValues { out: end(0.0, None), ..NoteValues::AS_SUNG }),
            ("Out 300 ms", NoteValues { out: end(1.0, Some(0.3)), ..NoteValues::AS_SUNG }),
        ] {
            let h = shape.heard(&v);
            // As sung it moves 9 cents a frame at most (5 the vibrato, 4 a bend); a seam
            // stepped up to 20 more. Squeezed into 40 ms the scoop itself moves 40 a frame.
            let limit = if what == "In 40 ms" { 0.45 } else { 0.1 };
            let most = h.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f64::max);
            assert!(most < limit, "{what}: a step of {:.0} cents in a frame", most * 100.0);
        }
        // As sung, and only shifted, it is the sung pitch to the bit.
        let up = shape.heard(&NoteValues { shift: 2.0, ..NoteValues::AS_SUNG });
        assert!(up.iter().zip(&shape.midi).all(|(h, m)| h - m == 2.0 || (h - m - 2.0).abs() < 1e-12));
    }

    #[test]
    fn between_two_notes_sung_legato_the_pitch_never_steps() {
        // C4 then, gliding in 30 ms with no gap, D4: two notes of one voiced stretch.
        let s = sung(1.2, |t| (0.1..1.1).contains(&t).then(|| 60.0 + 2.0 * ((t - 0.6) / 0.03).clamp(0.0, 1.0)));
        assert_eq!(s.notes.len(), 2);
        let v = NoteValues { shift: 3.0, into: End { amount: 0.0, len: Some(0.0) }, ..NoteValues::AS_SUNG };
        let c = curve(&s, &edit(&s, 1, v));
        let h: Vec<f64> = heard(&s, &c).into_iter().flatten().collect();
        // From 60 to 65 over 20 ms and more: no frame (4 ms) moves a third of the way.
        let most = h.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f64::max);
        assert!(most < 5.0 / 3.0, "a step of {most} semitones in a frame");
        assert!((h[h.len() - 10] - 65.0).abs() < 1e-5);
    }

    /// A G3 from 0.1 s that steps up to A3 for its last 0.25 s, to 1.1 s.
    fn stepping() -> Sung {
        sung(1.2, |t| (0.1..1.1).contains(&t).then_some(if t < 0.852 { 55.0 } else { 57.0 }))
    }

    #[test]
    fn a_note_s_formants_are_moved_all_through_it_and_eased_into_a_legato_neighbour() {
        let s = sung(1.2, |t| (0.1..1.1).contains(&t).then(|| 60.0 + 2.0 * ((t - 0.6) / 0.03).clamp(0.0, 1.0)));
        assert_eq!(s.notes.len(), 2);
        let v = NoteValues { formant: 3.0, ..NoteValues::AS_SUNG };
        let edits = edit(&s, 1, v);
        assert!(curve(&s, &edits).is_flat(), "the pitch is not moved");
        let f = formant_curve(&s, &edits);
        let second = &s.notes[1];
        assert_eq!((f.at(0.3), f.at(0.5 * (second.from + second.to)), f.at(1.15)), (0.0, 3.0, 0.0));
        // Across the join, no frame (4 ms) moves a third of the way; at the voice's ends
        // nothing is heard to step.
        let inside = (0.2 / f.hop()) as usize..(1.0 / f.hop()) as usize;
        let most = f.values()[inside].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f64::max);
        assert!(most < 1.0, "a step of {most} semitones in a frame");
    }

    #[test]
    fn a_cut_at_a_step_puts_each_piece_on_its_own_row() {
        let found = stepping();
        assert_eq!(found.notes.len(), 2, "the finding cuts at the step");
        // As though the finding had not: one note, its centre somewhere between.
        let whole = note_over(&found.pitch, 25..275);
        let one = Sung { pitch: found.pitch.clone(), notes: vec![whole.clone()] };
        assert_eq!(item_notes(&one, &PitchEdits::default()), one.notes);
        let cut = item_notes(&one, &PitchEdits::default().with_cut(0.852));
        assert_eq!(cut.len(), 2);
        assert!((cut[0].centre - 55.0).abs() < 0.1 && (cut[1].centre - 57.0).abs() < 0.1, "{cut:?}");
        assert_eq!((cut[0].from, cut[0].to, cut[1].to), (whole.from, 0.852, whole.to));
        // A cut too near an end, or off the notes, cuts nothing.
        for at in [0.12, 1.09, 1.15] {
            assert_eq!(item_notes(&one, &PitchEdits::default().with_cut(at)).len(), 1, "{at}");
        }
    }

    #[test]
    fn a_join_takes_the_findings_cut_out_and_a_cut_there_puts_it_back() {
        let s = stepping();
        let seam = s.notes[0].to;
        let joined = item_notes(&s, &PitchEdits::default().with_join(seam));
        assert_eq!(joined.len(), 1);
        assert_eq!((joined[0].from, joined[0].to), (s.notes[0].from, s.notes[1].to));
        // Found again where the finding moved its cut a frame: the join still lands on it.
        assert_eq!(item_notes(&s, &PitchEdits::default().with_join(seam + 0.004)).len(), 1);
        assert_eq!(item_notes(&s, &PitchEdits::default().with_join(seam + 0.05)), s.notes, "no cut there");
        let again = item_notes(&s, &PitchEdits::default().with_join(seam).with_cut(seam));
        assert_eq!(again, s.notes, "pieces found again are found as the finding finds them");
    }

    #[test]
    fn a_split_lands_on_the_quietest_point_within_20_ms() {
        let s = one(|_| 57.0);
        let mut pitch = (*s.pitch).clone();
        let frame = |t: f64| (t / SECS).round() as usize;
        // A dip 12 ms after the click, and a deeper one 40 ms after.
        pitch.level_db[frame(0.512)] = -30.0;
        pitch.level_db[frame(0.54)] = -40.0;
        let note = &s.notes[0];
        assert_eq!(split_point(&pitch, note, 0.5), Some(pitch.time(frame(0.512))));
        // Where it is level, at the click itself.
        assert_eq!(split_point(&pitch, note, 0.8), Some(0.8));
        // No piece under 40 ms: held off the start, or none within reach.
        assert_eq!(split_point(&pitch, note, note.from + 0.03), Some(note.from + 0.04));
        assert_eq!(split_point(&pitch, note, note.from + 0.01), None);
        let short = Note { to: note.from + 0.07, ..note.clone() };
        assert_eq!(split_point(&pitch, &short, note.from + 0.035), None);
    }

    #[test]
    fn the_curve_plays_the_items_notes_as_cut() {
        let s = stepping();
        let whole = note_over(&s.pitch, 25..275);
        let one = Sung { pitch: s.pitch.clone(), notes: vec![whole] };
        let up = NoteValues { shift: 2.0, ..NoteValues::AS_SUNG };
        let edits = PitchEdits::default().with_cut(0.852).with(0.852, 1.1, up);
        let c = curve(&one, &edits);
        assert_eq!((c.at(0.5), c.at(1.0)), (0.0, 2.0), "the second piece alone");
    }

    #[test]
    fn correct_sends_a_clear_note_to_its_semitone_and_lets_the_key_decide_the_rest() {
        let c_major = Some(Key::new(0, Scale::Major));
        // 20 cents from C4, sharp or flat: to it, in the key or not.
        assert_eq!(correction(60.2, c_major), Correction { semitone: 60.0, by_key: false });
        assert_eq!(correction(60.8, c_major).semitone, 61.0, "a sung C#4 is meant");
        // 45 and 55 cents sharp of A3, A#3 out of the key: to A3, by the key.
        assert_eq!(correction(57.45, c_major), Correction { semitone: 57.0, by_key: true });
        assert_eq!(correction(57.55, c_major), Correction { semitone: 57.0, by_key: true });
        // Without a key, or between two in it (E and F), the nearer.
        assert_eq!(correction(57.55, None).semitone, 58.0);
        assert_eq!(correction(64.45, c_major), Correction { semitone: 64.0, by_key: false });
        // The values: centre at the strength, the shift moved so it is shifted to A3.
        let (v, by_key) = corrected(57.55, NoteValues::AS_SUNG, c_major, 1.0);
        assert_eq!((v.shift, v.centre, by_key), (-1.0, 1.0, true));
        let shifted = 57.55 + v.shift;
        assert!((shifted + v.centre * (shifted.round() - shifted) - 57.0).abs() < 1e-9);
    }
}
