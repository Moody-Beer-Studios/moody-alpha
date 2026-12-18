//! The notes of a sung line, found from its pitch: what the Editor's Pitch view draws, a
//! note on the row of its centre, and between them what sounds with no pitch.
//!
//! A voiced stretch is a note until something cuts it: an onset inside it (a consonant
//! the detector sang through, a new attack on the same pitch), or a step of the pitch away
//! from the note so far that is held. A vibrato swings about the note and never far
//! enough from its centre to cut it.

use crate::analysis::Analysis;
use crate::onsets::{DEFAULT_SENSITIVITY, threshold};
use crate::pitch::Pitch;
use std::ops::Range;

/// A step of the pitch away from the note so far cuts it when it is more than this far,
/// cents, from the note's centre (a vibrato of ±35 cents never is)
const STEP_CENTS: f64 = 70.0;
/// and stays at least that far, on the same side, for this long, seconds.
const STEP_HOLD: f64 = 0.06;
/// The note so far is the median of this much of it, seconds, before the frame looked at,
/// so that a slow drift is followed.
const CENTRE_SPAN: f64 = 0.3;
/// An onset cuts a voiced stretch only where the sound dips before it (a consonant, a new
/// attack): the quietest frame of this long before it, seconds, is
const DIP_SPAN: f64 = 0.05;
/// this far under the loudest of as long after it (and of twice as long before), dB. A vibrato moves the harmonics
/// through the formants and lights an onset every cycle, but its level hardly moves.
const DIP_DB: f32 = 6.0;
/// A part cut off at the start or end of a voiced stretch (or of the part of one between
/// onsets) that is shorter than this, seconds (an end as `tune` finds it),
const GLIDE_LONGEST: f64 = 0.15;
/// and whose middle pitch lies at least this share of the way from its outer end to the
/// note beside it, is a glide into or off that note, and part of it.
const GLIDE_SHARE: f64 = 0.2;
/// No note is shorter, seconds: a cut that would leave less is not made, and a voiced
/// stretch shorter than this is no note (it counts as unpitched).
pub const SHORTEST: f64 = 0.04;
/// A vibrato is looked for only in a note this long, seconds: a cycle and a half at 5 Hz.
const VIBRATO_SHORTEST: f64 = 0.3;
/// The slow line the vibrato swings about: the mean of this much of the pitch, seconds.
pub(crate) const SLOW_SPAN: f64 = 0.15;
/// The pitch is first smoothed over this long, seconds, against the jitter of single frames.
const JITTER_SPAN: f64 = 0.012;
/// The pitch crosses its slow line when it goes from this far under it, cents, to this
/// far over it, or back: a steady tone's jitter does not.
const CROSSING_CENTS: f64 = 3.0;
/// A vibrato swings at least this far either way, cents: less is a wavering voice.
const VIBRATO_LEAST_CENTS: f64 = 12.0;
/// and as often as this, Hz (a singer's is 4.5 to 7, a trill's more),
const VIBRATO_HZ: Range<f64> = 3.0..10.0;
/// and evenly: its half cycles differ from their mean by at most this share of it, on average.
const VIBRATO_EVEN: f64 = 0.35;
/// A frame without a pitch sounds when it is louder than this, dB (a full-scale sine reads −3),
const SOUND_DB: f32 = -55.0;
/// and no more than this under the file's loudest frame.
const SOUND_UNDER_LOUDEST: f32 = 40.0;
/// No unpitched stretch is shorter, seconds.
const UNPITCHED_SHORTEST: f64 = 0.02;

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    /// Where it is, seconds of the source file.
    pub from: f64,
    pub to: f64,
    /// Its centre: the median of the pitches sung in it, as a MIDI pitch with cents (60.0
    /// is C4, 57.23 is A3 23 cents sharp).
    pub centre: f64,
    /// Its loudest frame, dB.
    pub level_db: f32,
    pub vibrato: Option<Vibrato>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vibrato {
    /// How far it swings either way, cents.
    pub cents: f64,
    /// How often, Hz.
    pub hz: f64,
}

/// The MIDI pitch of a frequency, with cents: 69.0 is A440.
pub fn midi_of(hz: f64) -> f64 {
    69.0 + 12.0 * (hz / 440.0).log2()
}

/// The notes of a sung line, in order, not overlapping: cut at every unvoiced gap, at an
/// onset inside a voiced stretch (those at least as strong as the default sensitivity's,
/// where the sound dips before them), and where the pitch steps by more than 70 cents and
/// stays there for 60 ms. `analysis` may be absent (no cuts at onsets then).
pub fn notes(pitch: &Pitch, analysis: Option<&Analysis>) -> Vec<Note> {
    let track = &pitch.track;
    let hop = pitch.hop_secs();
    let frames = |secs: f64| ((secs / hop).round() as usize).max(1);
    let shortest = frames(SHORTEST);
    let onsets: Vec<usize> = analysis
        .filter(|a| a.rate > 0)
        .map(|a| {
            a.onsets_in(0, u64::MAX, threshold(DEFAULT_SENSITIVITY))
                .map(|o| (o.frame as f64 / a.rate as f64 / hop).round() as usize)
                .collect()
        })
        .unwrap_or_default();
    let mut out = Vec::new();
    for run in long_runs(pitch) {
        let midi: Vec<f64> = run.clone().map(|i| midi_of(track.hz(i).unwrap_or(1.0))).collect();
        // At the onsets inside that the sound dips before, each leaving a note on either side.
        let mut cuts = vec![0];
        for at in onsets.iter().filter(|at| run.contains(at) && dips(pitch, run.clone(), **at)).map(|at| at - run.start) {
            if at >= cuts.last().unwrap() + shortest && at + shortest <= midi.len() {
                cuts.push(at);
            }
        }
        cuts.push(midi.len());
        for piece in cuts.windows(2) {
            let slice = &midi[piece[0]..piece[1]];
            let parts = glides_kept(slice, steps(slice, shortest, frames(STEP_HOLD), frames(CENTRE_SPAN)), frames(GLIDE_LONGEST));
            for part in parts {
                let (a, b) = (run.start + piece[0] + part.start, run.start + piece[0] + part.end);
                out.push(note(pitch, &midi[a - run.start..b - run.start], a..b));
            }
        }
    }
    out
}

/// Whether the sound dips before frame `at` of the voiced stretch `run`: its quietest
/// frame in the `DIP_SPAN` before is `DIP_DB` under the loudest of the `DIP_SPAN` after,
/// and under the loudest of twice that before it (or a note's own start would be a dip).
fn dips(pitch: &Pitch, run: Range<usize>, at: usize) -> bool {
    let span = ((DIP_SPAN / pitch.hop_secs()).round() as usize).max(1);
    let level = &pitch.level_db;
    let loudest = |r: Range<usize>| level[r].iter().fold(f32::NEG_INFINITY, |m, l| m.max(*l));
    let Some(quiet) = (at.saturating_sub(span).max(run.start)..=at).min_by(|a, b| level[*a].total_cmp(&level[*b])) else {
        return false;
    };
    let floor = level[quiet] + DIP_DB;
    floor <= loudest(at..(at + span).min(run.end)) && floor <= loudest(quiet.saturating_sub(2 * span).max(run.start)..quiet)
}

/// The voiced stretches long enough to be notes.
fn long_runs(pitch: &Pitch) -> impl Iterator<Item = Range<usize>> {
    let shortest = ((SHORTEST / pitch.hop_secs()).round() as usize).max(1);
    pitch.track.voiced().into_iter().filter(move |run| run.len() >= shortest)
}

/// Where `midi` (a voiced stretch, or the part of one between onsets) is cut by steps: a
/// frame more than `STEP_CENTS` from the median of the `span` frames before it (of the
/// note so far) that stays so, on that side, for `hold` frames. The cut is put on the
/// first frame of the step nearer the new pitch than the old. No part is shorter than
/// `shortest` frames.
fn steps(midi: &[f64], shortest: usize, hold: usize, span: usize) -> Vec<Range<usize>> {
    let step = STEP_CENTS / 100.0;
    let mut parts = Vec::new();
    let mut start = 0;
    let mut i = shortest;
    while i + hold <= midi.len() {
        let centre = median(&midi[i.saturating_sub(span).max(start)..i]);
        let side = (midi[i] - centre).signum();
        let held = midi[i..i + hold].iter().all(|m| (m - centre) * side > step);
        if !held {
            i += 1;
            continue;
        }
        let new = median(&midi[i..i + hold]);
        let cut = (i.saturating_sub(hold).max(start + shortest)..(i + hold).min(midi.len() + 1 - shortest))
            .find(|j| (midi[*j] - new).abs() < (midi[*j] - centre).abs())
            .unwrap_or(i);
        parts.push(start..cut);
        start = cut;
        i = cut + shortest;
    }
    parts.push(start..midi.len());
    parts
}

/// `parts` of `midi` with a glide at either end put back into the note beside it: a first
/// part shorter than `longest` frames that moves on its way to the next part's pitch (a
/// scoop up into the note), or a last part that moves away from the one before (a fall off
/// it). Those are a note's ends, which In and Out shape, not notes. A part that moves is
/// told from one held at a step by where its middle pitch lies: well on the way from its
/// outer end to the note beside it, where a held one's lies at its outer end.
fn glides_kept(midi: &[f64], mut parts: Vec<Range<usize>>, longest: usize) -> Vec<Range<usize>> {
    let glide = |part: &Range<usize>, far: f64, other: &Range<usize>| {
        let (to, middle) = (median(&midi[other.clone()]), median(&midi[part.clone()]));
        part.len() < longest && (middle - far) * (to - far).signum() >= GLIDE_SHARE * (to - far).abs()
    };
    if parts.len() >= 2 && glide(&parts[0], midi[parts[0].start], &parts[1]) {
        let first = parts.remove(0);
        parts[0].start = first.start;
    }
    let n = parts.len();
    if n >= 2 && glide(&parts[n - 1], midi[parts[n - 1].end - 1], &parts[n - 2]) {
        let last = parts.pop().unwrap();
        parts[n - 2].end = last.end;
    }
    parts
}

/// The note of frames `frames` of `pitch`, found as `notes` finds one: a piece of a note
/// cut or two joined, whose centre, level and vibrato are its own.
pub(crate) fn note_over(pitch: &Pitch, frames: Range<usize>) -> Note {
    let midi: Vec<f64> = frames.clone().map(|i| midi_of(pitch.track.hz(i).unwrap_or(1.0))).collect();
    note(pitch, &midi, frames)
}

/// The note of frames `frames`, whose MIDI pitches are `midi`.
fn note(pitch: &Pitch, midi: &[f64], frames: Range<usize>) -> Note {
    let hop = pitch.hop_secs();
    let level_db = pitch.level_db[frames.clone()].iter().fold(f32::NEG_INFINITY, |m, l| m.max(*l));
    let long = midi.len() as f64 * hop >= VIBRATO_SHORTEST;
    Note {
        from: pitch.time(frames.start),
        to: pitch.time(frames.end),
        // Evened out over a vibrato's cycle first: of a note with a cycle and a half of
        // one, the plain median is where the extra half cycle lies.
        centre: median(&mean(midi, half(SLOW_SPAN, hop))),
        level_db,
        vibrato: if long { vibrato(midi, hop) } else { None },
    }
}

/// The vibrato of a note's pitches, `hop` seconds apart: the swing of the pitch about its
/// slow line. Its rate is told by where the pitch crosses that line; how far it swings by
/// the pitch itself from each crest to the next trough, which the slow line (that a slow
/// vibrato bends) does not take from.
fn vibrato(midi: &[f64], hop: f64) -> Option<Vibrato> {
    let smooth = mean(midi, half(JITTER_SPAN, hop));
    let slow = mean(&smooth, half(SLOW_SPAN, hop));
    let threshold = CROSSING_CENTS / 100.0;
    // The frames where the pitch has crossed its slow line, and to which side.
    let mut crossings: Vec<usize> = Vec::new();
    let mut side = 0.0;
    for (i, (s, l)) in smooth.iter().zip(&slow).enumerate() {
        let d = s - l;
        if d.abs() > threshold && d.signum() != side {
            if side != 0.0 {
                crossings.push(i);
            }
            side = d.signum();
        }
    }
    if crossings.len() < 3 {
        return None;
    }
    // Each half cycle's extreme, and its length.
    let extremes: Vec<f64> = crossings
        .windows(2)
        .map(|w| {
            let part = &smooth[w[0]..w[1]];
            let rising = smooth[w[0]] > slow[w[0]];
            part.iter()
                .copied()
                .fold(if rising { f64::NEG_INFINITY } else { f64::INFINITY }, |m, v| if rising { m.max(v) } else { m.min(v) })
        })
        .collect();
    let halves: Vec<f64> = crossings.windows(2).map(|w| (w[1] - w[0]) as f64 * hop).collect();
    let mut swings: Vec<f64> = extremes.windows(2).map(|w| (w[1] - w[0]).abs() * 50.0).collect();
    if swings.is_empty() {
        return None;
    }
    swings.sort_by(f64::total_cmp);
    let cents = swings[swings.len() / 2];
    let mean_half = halves.iter().sum::<f64>() / halves.len() as f64;
    let uneven = halves.iter().map(|h| (h - mean_half).abs()).sum::<f64>() / halves.len() as f64 / mean_half;
    let hz = 0.5 / mean_half;
    (cents >= VIBRATO_LEAST_CENTS && VIBRATO_HZ.contains(&hz) && uneven <= VIBRATO_EVEN).then_some(Vibrato { cents, hz })
}

/// The stretches with sound and no pitch (breaths, consonants), seconds, at least 20 ms each.
pub fn unpitched(pitch: &Pitch) -> Vec<(f64, f64)> {
    let loudest = pitch.level_db.iter().fold(f32::NEG_INFINITY, |m, l| m.max(*l));
    let floor = SOUND_DB.max(loudest - SOUND_UNDER_LOUDEST);
    let len = pitch.level_db.len();
    let mut pitched = vec![false; len];
    for run in long_runs(pitch) {
        pitched[run.start.min(len)..run.end.min(len)].fill(true);
    }
    let shortest = UNPITCHED_SHORTEST / pitch.hop_secs();
    let mut out = Vec::new();
    let mut from = None;
    for i in 0..=pitched.len() {
        let sounds = i < pitched.len() && !pitched[i] && pitch.level_db[i] > floor;
        match (from, sounds) {
            (None, true) => from = Some(i),
            (Some(a), false) => {
                if (i - a) as f64 >= shortest - 1e-9 {
                    out.push((pitch.time(a), pitch.time(i)));
                }
                from = None;
            }
            _ => {}
        }
    }
    out
}

/// The share of `from..to` (source seconds) that notes cover, 0 to 1.
pub fn sung_share(notes: &[Note], from: f64, to: f64) -> f64 {
    if to <= from {
        return 0.0;
    }
    let covered: f64 = notes.iter().map(|n| (n.to.min(to) - n.from.max(from)).max(0.0)).sum();
    (covered / (to - from)).clamp(0.0, 1.0)
}

/// Frames each side of a span of `secs`, frames `hop` seconds apart.
pub(crate) fn half(secs: f64, hop: f64) -> usize {
    ((secs / hop / 2.0).round() as usize).max(1)
}

/// The mean of `x` over `half` frames each side of each frame, kept centred: near an end
/// the window shrinks on both sides.
pub(crate) fn mean(x: &[f64], half: usize) -> Vec<f64> {
    (0..x.len())
        .map(|i| {
            let half = half.min(i).min(x.len() - 1 - i);
            x[i - half..=i + half].iter().sum::<f64>() / (2 * half + 1) as f64
        })
        .collect()
}

fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len();
    if n == 0 {
        0.0
    } else if n % 2 == 1 {
        sorted[n / 2]
    } else {
        0.5 * (sorted[n / 2 - 1] + sorted[n / 2])
    }
}
