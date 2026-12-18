//! The sung notes of an audio item as actions (16a, "What a note carries", "Cuts"): their
//! values set, shifted, their formants moved, put back as sung and corrected, their ends adjusted, the notes cut,
//! joined and the cut between two moved, a note's edge stretched in time and notes moved in
//! pitch and time together, each one undo
//! step. A note is named by a time on the timeline inside it, and its edit is kept by the
//! source second in its middle (`moody_model::PitchEdits`), so it stays on the note when the
//! item moves. The notes are the item's (`moody_analysis::item_notes`): those found, cut and
//! joined as the item keeps.
//!
//! The notes are those the frontend found (`Session::set_pitch`); until they are, the
//! actions refuse. Pitch edits are the item's alone: an edit group does not share them, as
//! it does not share its gain line (`groups::FREE`).

use crate::Error;
use crate::actions::{ActionDef, TIMELINE, edit};
use crate::args::{Args, Param};
use crate::session::{Session, Txn};
use moody_analysis::tune::{CUT_REACH, Shape, corrected, item_notes, split_point, touching};
use moody_analysis::{Note, SHORTEST, Sung};
use moody_model::{End, Item, ItemId, Key, MARKER_GAP, NoteValues, Op, PitchEdits, key_at_bar};
use std::sync::Arc;

/// The other names of the pitch actions (see `ActionDef::also`).
pub(crate) const ALSO: &[(&str, &str)] = &[
    ("pitch.set_notes", "vibrato, drift, scoop, pitch transition, note values, melodyne, variaudio"),
    ("pitch.shift_notes", "transpose a sung note, move pitch, pitch shift, melodyne, variaudio"),
    (
        "pitch.shift_formants",
        "formant, formant shift, throat, voice character, gender, bigger voice, smaller voice, melodyne, variaudio",
    ),
    ("pitch.as_sung", "reset pitch, undo tuning, original pitch"),
    ("pitch.correct", "auto-tune, autotune, tune vocals, pitch correction, quantize pitch, in tune, melodyne, variaudio"),
    ("pitch.split_note", "cut a sung note, separate notes, note separation, split tool, melodyne, variaudio"),
    ("pitch.join_notes", "glue sung notes, merge notes, remove note separation, glue tool, melodyne, variaudio"),
    ("pitch.move_cut", "move note separation, note boundary, drag the cut between notes, melodyne, variaudio"),
    ("pitch.adjust_ends", "pitch transition, scoop, fall, note start, note end, ends handles, smooth, exaggerate, melodyne"),
    ("pitch.stretch_note", "time stretch a sung note, lengthen note, shorten note, warp note, elastic audio, melodyne"),
    ("pitch.move_notes", "move a sung note in time, drag a note, timing, nudge, warp notes, elastic audio, melodyne, variaudio"),
];

/// Correct names at most this many semitones in the status line.
const NAMED_MOST: usize = 8;

const ITEM: Param = Param::text("item", "An audio item's id; empty is the selected audio item", Some(""));
const NOTES: Param = Param::text(
    "notes",
    "Which sung notes, each by a time on the timeline inside it, seconds, by commas; empty is every note of the item",
    Some(""),
);

pub(crate) fn actions() -> Vec<ActionDef> {
    const SET: &[Param] = &[
        ITEM,
        NOTES,
        Param::num("shift", "Semitones the whole note moves, -24 to 24, to the cent; absent keeps it", Some(f64::NAN)),
        Param::num(
            "centre",
            "How far its centre is pulled onto the semitone it is shifted to, percent; absent keeps it",
            Some(f64::NAN),
        ),
        Param::num("vibrato", "Its vibrato, percent of as sung, 0 to 200; absent keeps it", Some(f64::NAN)),
        Param::num("drift", "The slow wander of its centre, percent of as sung, 0 to 100; absent keeps it", Some(f64::NAN)),
        Param::num("in_amount", "How far its start strays, percent of as sung, 0 to 200; absent keeps it", Some(f64::NAN)),
        Param::num("in_length", "How long its start takes, ms, 0 to 300; negative is as sung; absent keeps it", Some(f64::NAN)),
        Param::num("out_amount", "How far its end strays, percent of as sung, 0 to 200; absent keeps it", Some(f64::NAN)),
        Param::num("out_length", "How long its end takes, ms, 0 to 300; negative is as sung; absent keeps it", Some(f64::NAN)),
        Param::num(
            "formant",
            "Semitones its formants move and not its pitch, -12 to 12, to the cent (up a smaller voice); absent keeps it",
            Some(f64::NAN),
        ),
    ];
    const FORMANTS: &[Param] =
        &[Param::num("by", "Semitones the formants move, every note's by as much; up a smaller voice", None), ITEM, NOTES];
    const SHIFT: &[Param] = &[Param::num("by", "Semitones; negative is lower, 0.05 five cents", None), ITEM, NOTES];
    const WHICH: &[Param] = &[ITEM, NOTES];
    const CORRECT: &[Param] = &[
        ITEM,
        NOTES,
        Param::num("strength", "How far onto the semitone, percent: 100, 75 or 50 as the head's buttons", Some(100.0)),
    ];
    const SPLIT: &[Param] = &[
        ITEM,
        Param::num("at", "Where on the timeline to cut the note, seconds: it lands on the quietest point within 20 ms", None),
    ];
    const JOIN: &[Param] = &[ITEM, Param::num("at", "A time on the timeline inside the first of the two notes, seconds", None)];
    const MOVE_CUT: &[Param] = &[
        ITEM,
        Param::num("at", "Where on the timeline the cut between two touching notes is, seconds, within 5 ms", None),
        Param::num("to", "Where it goes, seconds: each note beside it keeps 40 ms at least", None),
    ];
    const ENDS: &[Param] = &[
        ITEM,
        NOTES,
        Param::text("end", "Which end of each note: in, out or both", Some("both")),
        Param::num("amount_by", "Percent points added to how far the end strays (0 to 200 in all)", Some(0.0)),
        Param::num("length_by", "Milliseconds added to how long the end takes, from the time found (0 to 300 in all)", Some(0.0)),
    ];
    const STRETCH: &[Param] = &[
        ITEM,
        Param::num("at", "A time on the timeline inside the note, seconds", None),
        Param::text("edge", "Which edge of the note moves: start or end", None),
        Param::num("to", "Where on the timeline that edge goes, seconds", None),
    ];
    const MOVE: &[Param] = &[
        ITEM,
        NOTES,
        Param::num("by", "Semitones up, to the cent; negative is lower", Some(0.0)),
        Param::num("later", "Seconds later on the timeline; negative is earlier", Some(0.0)),
    ];
    vec![
        edit("pitch.set_notes", "Set the values of sung notes", TIMELINE, SET, always, |t, a| {
            let set = |was: f64, given: f64, scale: f64| if given.is_nan() { was } else { given * scale };
            let end = |was: End, amount: f64, length: f64| End {
                amount: set(was.amount, amount, 0.01),
                len: if length.is_nan() { was.len } else { (length >= 0.0).then_some(length * 0.001) },
            };
            change(t, a, |_, v| NoteValues {
                shift: set(v.shift, a.num("shift"), 1.0),
                centre: set(v.centre, a.num("centre"), 0.01),
                vibrato: set(v.vibrato, a.num("vibrato"), 0.01),
                drift: set(v.drift, a.num("drift"), 0.01),
                into: end(v.into, a.num("in_amount"), a.num("in_length")),
                out: end(v.out, a.num("out_amount"), a.num("out_length")),
                formant: set(v.formant, a.num("formant"), 1.0),
            })
        }),
        edit("pitch.shift_notes", "Shift sung notes", TIMELINE, SHIFT, always, |t, a| {
            let by = a.num("by");
            if !by.is_finite() {
                return Err(refused("a shift is a number of semitones"));
            }
            change(t, a, |_, v| NoteValues { shift: v.shift + by, ..v })
        }),
        edit("pitch.shift_formants", "Move the formants of sung notes", TIMELINE, FORMANTS, always, |t, a| {
            let by = a.num("by");
            if !by.is_finite() {
                return Err(refused("the formants move by a number of semitones"));
            }
            change(t, a, |_, v| NoteValues { formant: v.formant + by, ..v })
        }),
        edit("pitch.as_sung", "Put sung notes back as sung", TIMELINE, WHICH, always, |t, a| {
            change(t, a, |_, _| NoteValues::AS_SUNG)
        }),
        edit("pitch.correct", "Correct sung notes", TIMELINE, CORRECT, always, correct),
        edit("pitch.adjust_ends", "Adjust the ends of sung notes", TIMELINE, ENDS, always, adjust_ends),
        edit("pitch.split_note", "Split a sung note", TIMELINE, SPLIT, always, split_note),
        edit("pitch.join_notes", "Join sung notes", TIMELINE, JOIN, always, join_notes),
        edit("pitch.move_cut", "Move the cut between sung notes", TIMELINE, MOVE_CUT, always, move_cut),
        edit("pitch.stretch_note", "Stretch a sung note", TIMELINE, STRETCH, always, stretch_note),
        edit("pitch.move_notes", "Move sung notes", TIMELINE, MOVE, always, move_notes),
    ]
}

fn always(_: &Session) -> bool {
    true
}

fn refused(why: &str) -> Error {
    Error::Refused(why.into())
}

/// A note named for `change`: the item, what is sung in its source, and the note.
struct Named<'a> {
    item: &'a Item,
    sung: &'a Sung,
    note: &'a Note,
}

/// Sets the values of the notes the arguments name to what `f` makes of each one's.
fn change(t: &mut Txn, a: &Args, mut f: impl FnMut(Named, NoteValues) -> NoteValues) -> Result<(), Error> {
    let (item, sung, notes, named) = target(t, a)?;
    let mut edits = item.pitch.clone();
    for note in named.iter().map(|n| &notes[*n]) {
        let v = f(Named { item: &item, sung: &sung, note }, edits.values_in(note.from, note.to));
        edits = edits.with(note.from, note.to, v);
    }
    set(t, item, edits)
}

/// `item` with `edits`, refused when they change nothing.
fn set(t: &mut Txn, item: Item, edits: PitchEdits) -> Result<(), Error> {
    if edits == item.pitch {
        return Err(refused("the notes are like that already"));
    }
    t.apply(Op::SetItem(Item { pitch: edits, ..item }))?;
    Ok(())
}

/// Correct (16a, "Head buttons"), saying in the status line how many notes it sent where
/// and how many of them the key decided: `Corrected 3 notes at 100%: G3 A3 C4 · 1 by the key`.
fn correct(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let strength = a.num("strength");
    if !(strength > 0.0 && strength <= 100.0) {
        return Err(refused("a strength is a percentage, more than 0 and at most 100"));
    }
    let keys = t.project().props.keys.clone();
    let tempo = t.project().props.tempo.clone();
    let mut sent: Vec<(f64, bool)> = Vec::new();
    change(t, a, |Named { item, note, .. }, v| {
        // The key in force where the note is heard; none without a key lane.
        let at = item.time_of_source(0.5 * (note.from + note.to)).unwrap_or(item.start);
        let key: Option<Key> = key_at_bar(&keys, tempo.bar_at_secs(at).floor().max(0.0) as u32).map(|c| c.key);
        let (v, by_key) = corrected(note.centre, v, key, strength / 100.0);
        sent.push(((note.centre + v.shift).round(), by_key));
        v
    })?;
    let n = sent.len();
    let mut names: Vec<String> = sent.iter().take(NAMED_MOST).map(|(p, _)| pitch_name(*p)).collect();
    if n > NAMED_MOST {
        names.push("…".into());
    }
    let mut said = format!("Corrected {n} note{} at {strength:.0}%: {}", if n == 1 { "" } else { "s" }, names.join(" "));
    match sent.iter().filter(|(_, k)| *k).count() {
        0 => {}
        k => said += &format!(" · {k} by the key"),
    }
    t.view.note = Some(said);
    Ok(())
}

/// A MIDI pitch named as a key is: 60 is C4.
fn pitch_name(pitch: f64) -> String {
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    let p = pitch.round().clamp(0.0, 127.0) as i32;
    format!("{}{}", NAMES[(p % 12) as usize], p / 12 - 1)
}

/// What the ends' handles drag: amounts and lengths added to, every note's by as much.
fn adjust_ends(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (into, out) = match a.text("end").trim() {
        "in" => (true, false),
        "out" => (false, true),
        "both" => (true, true),
        other => return Err(Error::Refused(format!("\"{other}\" is no end of a note: in, out or both"))),
    };
    let (amount_by, length_by) = (a.num("amount_by"), a.num("length_by"));
    if !(amount_by.is_finite() && length_by.is_finite()) {
        return Err(refused("an end is adjusted by a number of percent points and of milliseconds"));
    }
    change(t, a, |Named { sung, note, .. }, v| {
        let shape = Shape::new(&sung.pitch, note);
        // A length as sung is the time found; held to its range by `PitchEdits::with`.
        let end = |e: End, found: f64| End {
            amount: e.amount + amount_by * 0.01,
            len: if length_by == 0.0 { e.len } else { Some(e.len.unwrap_or(found) + length_by * 0.001) },
        };
        NoteValues {
            into: if into { end(v.into, shape.in_secs()) } else { v.into },
            out: if out { end(v.out, shape.out_secs()) } else { v.out },
            ..v
        }
    })
}

/// Cuts the note at `at` where the sound is quietest within 20 ms; each piece keeps the
/// note's values and finds its own centre.
fn split_note(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (item, sung) = item_of(t, a)?;
    let notes = item_notes(&sung, &item.pitch);
    let at = a.num("at");
    let n = note_at(&item, &notes, at)?;
    let note = &notes[n];
    let s = item.source_at(at).unwrap_or(note.from);
    let Some(cut) = split_point(&sung.pitch, note, s) else {
        let shortest = SHORTEST * 1000.0;
        return Err(Error::Refused(format!("a piece of a note is {shortest:.0} ms at least: cut further from its ends")));
    };
    let v = item.pitch.values_in(note.from, note.to);
    let edits = with_cut(&item.pitch, &sung, cut).with(note.from, cut, v).with(cut, note.to, v);
    if item_notes(&sung, &edits).len() != notes.len() + 1 {
        return Err(refused("the note cannot be cut there"));
    }
    set(t, item, edits)
}

/// Joins the note at `at` with the next one, which touches it; the joined note takes the
/// first one's values.
fn join_notes(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (item, sung) = item_of(t, a)?;
    let notes = item_notes(&sung, &item.pitch);
    let n = note_at(&item, &notes, a.num("at"))?;
    let (first, Some(next)) = (&notes[n], notes.get(n + 1)) else {
        return Err(refused("it is the last note: there is no next one to join it with"));
    };
    if !touching(first, next) {
        return Err(refused("the next note does not touch this one: only notes with a cut between them are joined"));
    }
    let v = item.pitch.values_in(first.from, first.to);
    let edits = without_cut(&item.pitch, &sung, first.to).with(first.from, next.to, v);
    if item_notes(&sung, &edits).len() + 1 != notes.len() {
        return Err(refused("the notes cannot be joined there"));
    }
    set(t, item, edits)
}

/// Moves the cut between two touching notes; both are found again, each keeping its values.
fn move_cut(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (item, sung) = item_of(t, a)?;
    let notes = item_notes(&sung, &item.pitch);
    let (at, to) = (a.num("at"), a.num("to"));
    if !(at.is_finite() && to.is_finite()) {
        return Err(refused("a time is a number of seconds"));
    }
    let heard = |s: f64| item.time_of_source(s).map_or(f64::INFINITY, |t| (t - at).abs());
    let Some(i) = (1..notes.len())
        .filter(|i| touching(&notes[i - 1], &notes[*i]) && heard(notes[*i].from) <= CUT_REACH)
        .min_by(|x, y| heard(notes[*x].from).total_cmp(&heard(notes[*y].from)))
    else {
        return Err(Error::Refused(format!("there is no cut between two notes at {at:.3} s")));
    };
    let (left, right) = (&notes[i - 1], &notes[i]);
    if !(item.start..=item.end()).contains(&to) {
        return Err(refused("a cut stays inside the item"));
    }
    let hop = sung.pitch.hop_secs();
    let s = (item.source_at(to).unwrap_or(right.from) / hop).round() * hop;
    let shortest = (SHORTEST / hop).round() * hop - 1e-9;
    if s - left.from < shortest || right.to - s < shortest {
        let shortest = SHORTEST * 1000.0;
        return Err(Error::Refused(format!("each note beside a cut keeps {shortest:.0} ms at least")));
    }
    let (v1, v2) = (item.pitch.values_in(left.from, left.to), item.pitch.values_in(right.from, right.to));
    let edits = with_cut(&without_cut(&item.pitch, &sung, right.from), &sung, s);
    let edits = edits.with(left.from, s, v1).with(s, right.to, v2);
    let now = item_notes(&sung, &edits);
    if now.len() != notes.len() || !now.iter().any(|n| (n.from - s).abs() < 0.5 * hop) {
        return Err(refused("the cut cannot go there"));
    }
    set(t, item, edits)
}

/// The Stretch tool on a note: its `edge` moved to `to` and the sound stretched to it, by
/// warp markers at the note's start and end and at the neighbour's near end on that side
/// (its far end when the neighbour touches the note, so that it gives way), so that nothing
/// beyond them moves.
fn stretch_note(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (item, sung) = item_of(t, a)?;
    if item.reversed {
        return Err(refused("a note is stretched on an item that is not reversed"));
    }
    let notes = item_notes(&sung, &item.pitch);
    let n = note_at(&item, &notes, a.num("at"))?;
    let note = &notes[n];
    let to = a.num("to");
    if !to.is_finite() {
        return Err(refused("a time is a number of seconds"));
    }
    let end = match a.text("edge").trim() {
        "end" => true,
        "start" => false,
        other => return Err(Error::Refused(format!("\"{other}\" is no edge of a note: start or end"))),
    };
    let (lo, hi) = crate::warp::edges(&item);
    let warp = item.warp.pinned(lo, hi);
    let x = |s: f64| warp.position(s);
    // The source seconds of the edge that moves, the one that stays and the neighbour's.
    let (moving, other, beyond) = if end {
        let next = notes.get(n + 1).map(|b| if touching(note, b) { b.to } else { b.from });
        (note.to, note.from, next.map_or(hi, &x))
    } else {
        let before = n.checked_sub(1).map(|p| &notes[p]).map(|p| if touching(p, note) { p.from } else { p.to });
        (note.from, note.to, before.map_or(lo, &x))
    };
    let (xm, xo, xb) = (x(moving), x(other).clamp(lo, hi), beyond.clamp(lo, hi));
    if !(lo + MARKER_GAP..=hi - MARKER_GAP).contains(&xm) {
        return Err(refused("that edge of the note is at the item's edge or outside it: stretch the item instead"));
    }
    let goal = item.frame_at(to).unwrap_or(xm);
    // Measured away from the note's other edge: past the neighbour, or past that edge.
    let away = |x: f64| if end { x - xo } else { xo - x };
    if away(goal) >= away(xb) - MARKER_GAP {
        return Err(refused("a note's edge goes no further than the note beside it"));
    }
    if away(goal) <= MARKER_GAP {
        return Err(refused("a note's edge stays on its side of the note"));
    }
    let mut w = warp.with_marker(xo).with_marker(xb).with_marker(xm);
    let i = w.nearest(xm, MARKER_GAP).expect("a marker was made there");
    let m = w.markers();
    if i == 0 || i + 1 == m.len() || goal <= m[i - 1].at + MARKER_GAP || goal >= m[i + 1].at - MARKER_GAP {
        return Err(refused("a note's edge goes no further than the warp markers beside it"));
    }
    w.0[i].at = goal;
    crate::warp::set_warp(t, item, w)
}

/// Moves the notes named `by` semitones and `later` seconds, as one undo step (16a, the
/// Select tool's drag). In time the sound is stretched: the notes are taken in runs of
/// neighbours, each run's edges (and the markers inside it) carried by as much, and the
/// neighbours' near ends held, or their far ends where they touch, so the notes beside give
/// way and nothing outside them moves.
fn move_notes(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (by, later) = (a.num("by"), a.num("later"));
    if !(by.is_finite() && later.is_finite()) {
        return Err(refused("notes move by a number of semitones and of seconds"));
    }
    let (item, _, notes, named) = target(t, a)?;
    let mut edits = item.pitch.clone();
    if by != 0.0 {
        for note in named.iter().map(|n| &notes[*n]) {
            let v = edits.values_in(note.from, note.to);
            edits = edits.with(note.from, note.to, NoteValues { shift: v.shift + by, ..v });
        }
    }
    if later == 0.0 {
        return set(t, item, edits);
    }
    if item.reversed {
        return Err(refused("notes are moved in time on an item that is not reversed"));
    }
    let (lo, hi) = crate::warp::edges(&item);
    let warp = item.warp.pinned(lo, hi);
    let x = |s: f64| warp.position(s);
    let mut order = named.clone();
    order.sort_unstable();
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for n in order {
        match runs.last_mut() {
            Some((_, last)) if *last + 1 == n => *last = n,
            _ => runs.push((n, n)),
        }
    }
    let (mut moving, mut held) = (Vec::new(), Vec::new());
    for &(first, last) in &runs {
        let (a, z) = (x(notes[first].from), x(notes[last].to));
        if a < lo + MARKER_GAP || z > hi - MARKER_GAP {
            return Err(refused("a note at the item's edge moves with the item: move the item instead"));
        }
        moving.push((a, z));
        if let Some(p) = first.checked_sub(1).map(|p| &notes[p]) {
            held.push(x(if touching(p, &notes[first]) { p.from } else { p.to }));
        }
        if let Some(next) = notes.get(last + 1) {
            held.push(x(if touching(&notes[last], next) { next.to } else { next.from }));
        }
    }
    // A marker already within the gap of a run's edge stands for it.
    let carried = |m: f64| moving.iter().any(|(a, z)| m > a - MARKER_GAP && m < z + MARKER_GAP);
    let mut w = warp.clone();
    for &(a, z) in &moving {
        w = w.with_marker(a).with_marker(z);
    }
    for h in held.into_iter().map(|h| h.clamp(lo, hi)).filter(|h| !carried(*h)) {
        w = w.with_marker(h);
    }
    for m in w.0.iter_mut().filter(|m| carried(m.at)) {
        m.at += later;
    }
    if w.markers().windows(2).any(|p| p[1].at - p[0].at < MARKER_GAP) {
        return Err(refused("a note goes no further than the notes beside it"));
    }
    crate::warp::set_warp(t, Item { pitch: edits, ..item }, w)
}

/// `edits` with a cut at source second `s`: the finding's cut put back if it was taken out
/// there, or a cut of the user's.
fn with_cut(edits: &PitchEdits, sung: &Sung, s: f64) -> PitchEdits {
    let near = 0.5 * sung.pitch.hop_secs();
    match edits.joins.iter().position(|j| (j - s).abs() < near) {
        Some(i) => {
            let mut out = edits.clone();
            out.joins.remove(i);
            out
        }
        None => edits.with_cut(s),
    }
}

/// `edits` without the cut at source second `s`: the user's taken away, or the finding's
/// taken out.
fn without_cut(edits: &PitchEdits, sung: &Sung, s: f64) -> PitchEdits {
    let near = 0.5 * sung.pitch.hop_secs();
    match edits.cuts.iter().position(|c| (c - s).abs() < near) {
        Some(i) => {
            let mut out = edits.clone();
            out.cuts.remove(i);
            out
        }
        None => edits.with_join(s),
    }
}

/// The note of `notes` sung at `at` on the timeline, inside `item`.
fn note_at(item: &Item, notes: &[Note], at: f64) -> Result<usize, Error> {
    if !(at.is_finite() && (item.start..=item.end()).contains(&at)) {
        return Err(Error::Refused(format!("{at} is not a time inside the item, in seconds")));
    }
    let s = item.source_at(at).unwrap_or(0.0);
    notes.iter().position(|n| n.from <= s && s < n.to).ok_or_else(|| Error::Refused(format!("no note is sung at {at:.3} s")))
}

/// The audio item the arguments name and what is sung in its source.
fn item_of(t: &Txn, a: &Args) -> Result<(Item, Arc<Sung>), Error> {
    let item = match a.text("item").trim() {
        "" => {
            let audio: Vec<Item> = t.selected_items().into_iter().map(|p| p.item).filter(|i| i.source().is_some()).collect();
            match &audio[..] {
                [one] => one.clone(),
                [] => return Err(refused("select an audio item, or name one")),
                _ => return Err(refused("more than one audio item is selected: name the item")),
            }
        }
        text => {
            let id: ItemId = text.parse().map_err(|_| Error::Refused(format!("\"{text}\" is not an item id")))?;
            t.project().item(id).ok_or_else(|| refused("there is no such item"))?.item.clone()
        }
    };
    let Some(source) = item.source() else { return Err(refused("only audio items have sung notes")) };
    let Some(sung) = t.sung.get(&source).cloned() else {
        return Err(refused("the notes of this item are not found yet: show it in the Editor's Pitch view"));
    };
    Ok((item, sung))
}

/// The audio item the arguments name, what is sung in its source, the item's notes, and
/// those named, by their index among them.
type Target = (Item, Arc<Sung>, Vec<Note>, Vec<usize>);

fn target(t: &Txn, a: &Args) -> Result<Target, Error> {
    let (item, sung) = item_of(t, a)?;
    let notes = item_notes(&sung, &item.pitch);
    let named: Vec<usize> = match a.text("notes").trim() {
        "" => {
            let ends = [item.start, item.end()].map(|at| item.source_at(at).unwrap_or(0.0));
            let (from, to) = (ends[0].min(ends[1]), ends[0].max(ends[1]));
            (0..notes.len()).filter(|n| notes[*n].to > from && notes[*n].from < to).collect()
        }
        text => {
            let mut out = Vec::new();
            for word in text.split(',').map(str::trim) {
                let Some(at) = word.parse::<f64>().ok().filter(|t| t.is_finite()) else {
                    return Err(Error::Refused(format!("\"{word}\" is not a time inside the item, in seconds")));
                };
                let n = note_at(&item, &notes, at)?;
                if !out.contains(&n) {
                    out.push(n);
                }
            }
            out
        }
    };
    if named.is_empty() {
        return Err(refused("no note is sung in the item"));
    }
    Ok((item, sung, notes, named))
}
