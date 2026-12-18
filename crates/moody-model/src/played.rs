//! What a track plays of its MIDI (C-7): the one definition of it, which the engine's
//! plan, the window's track row and the export all read (`Track::played_midi`).
//!
//! The pieces are those of `Track::played`: the unmuted MIDI items of all lanes as if on
//! one row. Where none of them is cut and no two from different lanes meet, every item
//! plays as it stands alone: a note belongs to the item it starts in and is cut at its end
//! (`Midi::heard`).
//!
//! Two pieces that carry on from each other (the halves of a split: they touch, hold the
//! same notes counted from the same place, at one level) are one for what is heard,
//! whatever lanes they are on: a note held from one into the other sounds on, and nothing
//! is picked up, dropped or chased between them. Audio there is bit-exact; so is this.
//!
//! A cut is where one playing piece ends and another, that does not carry on, begins. It
//! is where notes differ from audio, which crossfades there:
//! - a note of the outgoing piece that still sounds ends at the cut;
//! - where the two items overlap, the cut is in the middle of the overlap;
//! - a cut has a **pickup window** before it: from where the incoming item starts, when
//!   the two overlap, and 20 ms at least between lanes. A note of the incoming take that
//!   starts within it is played, from the cut (a downbeat played a little early is not
//!   lost to a cut on the grid), and a note of the outgoing piece that starts within it
//!   is not played (it would be a blip before the same downbeat). For those 20 ms the
//!   incoming take is read behind its item's edge: a choice or a recording made that
//!   edge, on the grid, and what was played is still in the clip. Further back, and
//!   between two items of one lane, what an item hides stays hidden;
//! - controllers, pitch bend, pressure and the program are chased into the incoming
//!   take's own state wherever the lane that plays changes: what the incoming take last
//!   set before the cut is sent there; what it never set goes back to rest when it is one
//!   of those MIDI's "reset all controllers" resets (bend, pressure, modulation,
//!   expression, the pedals), and is left alone otherwise (volume, pan, a filter, the
//!   program: nothing says what they should be);
//! - a sustain or sostenuto pedal that is down on both sides is lifted and pressed again
//!   at the cut, so that the outgoing take's notes end there rather than ring on under the
//!   incoming take's pedal.
//!
//! Where there are cuts everything is played on the project's ticks (`PPQ` to the quarter,
//! counted from beat 0), each event on the tick nearest to it: at most half a tick from
//! where its own item has it (a quarter of a millisecond at 120 bpm).

use crate::lanes::{Rowed, row};
use crate::{Control, ControlKind, ItemId, LaneId, Note, PPQ, TempoMap, Track};
use std::collections::BTreeMap;

/// A note as it is played.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayedNote {
    /// When it starts and ends, seconds.
    pub on: f64,
    pub off: f64,
    /// As its item has it: `vel` is what was written, `at` and `len` are in the item's ticks.
    pub note: Note,
    /// The velocity it is played with: the item's gain worked in.
    pub vel: u8,
    pub item: ItemId,
    pub lane: LaneId,
    /// Its place among `Played::pieces`.
    pub piece: usize,
    /// Where it starts in its take, seconds: before `on` when a cut picked it up.
    pub from: f64,
    /// Whether a cut or the end of its item ended it before its own end.
    pub cut: bool,
}

/// A controller event as it is played.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayedControl {
    pub at: f64,
    pub control: Control,
    pub item: ItemId,
    pub piece: usize,
    /// Sent by the chase at a cut (or at the start of a range), not by the item.
    pub chased: bool,
}

/// A stretch of one item that plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayedPiece {
    pub item: ItemId,
    pub lane: LaneId,
    pub start: f64,
    pub end: f64,
    /// The item's own gain.
    pub gain_db: f64,
}

/// What a track plays of its MIDI: notes by start, controller events by time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Played {
    pub notes: Vec<PlayedNote>,
    pub controls: Vec<PlayedControl>,
    pub pieces: Vec<PlayedPiece>,
}

/// The velocity `vel` is played with at `gain_db`: scaled, 1 to 127.
pub fn velocity(vel: u8, gain_db: f64) -> u8 {
    let gain = if gain_db == f64::NEG_INFINITY { 0.0 } else { 10f64.powf(gain_db / 20.0) as f32 };
    ((vel as f32 * gain).round() as i32).clamp(1, 127) as u8
}

/// What a controller event sets, the bank of a program aside.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Slot {
    Cc(u8),
    Bend,
    Pressure,
    Program,
}

fn slot(kind: ControlKind) -> Slot {
    match kind {
        ControlKind::Cc(n) => Slot::Cc(n),
        ControlKind::PitchBend => Slot::Bend,
        ControlKind::Pressure => Slot::Pressure,
        ControlKind::Program { .. } => Slot::Program,
    }
}

/// Where a controller rests, for those MIDI's "reset all controllers" puts back.
fn rest(slot: Slot) -> Option<(ControlKind, u16)> {
    match slot {
        Slot::Cc(1) => Some((ControlKind::Cc(1), 0)),
        Slot::Cc(11) => Some((ControlKind::Cc(11), 127)),
        Slot::Cc(n @ 64..=69) => Some((ControlKind::Cc(n), 0)),
        Slot::Bend => Some((ControlKind::PitchBend, 8192)),
        Slot::Pressure => Some((ControlKind::Pressure, 0)),
        _ => None,
    }
}

/// The pedals that hold notes: sustain and sostenuto.
fn holds(slot: Slot) -> bool {
    matches!(slot, Slot::Cc(64) | Slot::Cc(66))
}

type State = BTreeMap<(u8, Slot), (ControlKind, u16)>;

/// A tick far beyond any song, for a time that is infinite.
const FAR: i64 = i64::MAX / 4;

/// The project's tick nearest to `secs`.
fn tick_of(tempo: &TempoMap, secs: f64) -> i64 {
    if secs == f64::INFINITY {
        FAR
    } else if secs == f64::NEG_INFINITY {
        -FAR
    } else {
        (tempo.beat_at(secs) * PPQ as f64).round() as i64
    }
}

fn secs_of(tempo: &TempoMap, tick: i64) -> f64 {
    tempo.secs_at(tick as f64 / PPQ as f64)
}

/// A piece while it is worked out, in the project's ticks.
struct Raw {
    item: ItemId,
    lane: LaneId,
    start: i64,
    end: i64,
    gain_db: f64,
    notes: Vec<RawNote>,
    controls: Vec<(i64, Control)>,
    /// What the item set last before the piece begins.
    before: State,
    /// It begins at a cut: the controllers are chased into it, whatever lane it is on.
    cut_in: bool,
    /// It carries on from the piece before it: nothing is cut or chased there.
    carried: bool,
}

struct RawNote {
    on: i64,
    off: i64,
    /// Where it ends in its own item, were nothing cut.
    end: i64,
    note: Note,
    from: f64,
    cut: bool,
    picked: bool,
}

impl Track {
    /// What the track plays of its MIDI, as the engine plays it: the unmuted items of all
    /// its lanes as if on one row; with `audition` one of its lanes, all of that lane
    /// instead. See the module for what happens at a cut.
    pub fn played_midi(&self, audition: Option<LaneId>, tempo: &TempoMap) -> Played {
        let mut pieces: Vec<Rowed> = row(self.sounding(audition)).into_iter().filter(|r| r.item.is_midi()).collect();
        // Two pieces that carry on are one for what is heard: no pickup, no chase, and a
        // note held from one into the other is not ended.
        for n in 1..pieces.len() {
            let (a, b) = (&pieces[n - 1].item, &pieces[n].item);
            if a.gain_db == b.gain_db && crate::takes::carries_on(a, b, tempo) {
                (pieces[n - 1].drop, pieces[n].pick, pieces[n].carried) = (None, None, true);
            }
        }
        let whole = |r: &Rowed| self.items().any(|i| i.id == r.item.id && i.start == r.item.start && i.len == r.item.len);
        match pieces.iter().all(|r| r.pick.is_none() && r.drop.is_none() && !r.carried && whole(r)) {
            true => alone(&pieces, tempo),
            false => self.cut(&pieces, tempo),
        }
    }

    /// As `played_midi`, with nothing played from `from` to `until` (to the end when
    /// `None`): the track is being recorded over. A note that sounds at `from` ends there,
    /// and what the controllers were set to meanwhile is sent at `until`.
    pub fn played_midi_silent(&self, audition: Option<LaneId>, from: f64, until: Option<f64>, tempo: &TempoMap) -> Played {
        let mut played = self.played_midi(audition, tempo);
        let end = until.unwrap_or(f64::INFINITY);
        played.notes.retain(|n| n.on < from || n.on >= end);
        for note in played.notes.iter_mut().filter(|n| n.on < from && n.off > from) {
            (note.off, note.cut) = (from, true);
        }
        let mut last: BTreeMap<(u8, Slot), PlayedControl> = BTreeMap::new();
        played.controls.retain(|c| {
            let silent = c.at >= from && c.at < end;
            if silent {
                last.insert((c.control.ch, slot(c.control.kind)), *c);
            }
            !silent
        });
        if until.is_some() {
            let at = played.controls.partition_point(|c| c.at < end);
            let chased = last.into_values().map(|c| PlayedControl { at: end, chased: true, ..c });
            played.controls.splice(at..at, chased);
        }
        played
    }

    /// What the pieces play where some are cut (see the module).
    fn cut(&self, pieces: &[Rowed], tempo: &TempoMap) -> Played {
        let tick = |secs: f64| tick_of(tempo, secs);
        let mut raws: Vec<Raw> = Vec::new();
        for piece in pieces {
            // The piece has the item's clip and offset; the item says where it begins.
            let Some(item) = self.items().find(|i| i.id == piece.item.id) else { continue };
            let Some(midi) = item.midi() else { continue };
            let is = tick(item.start);
            let (start, end) = (tick(piece.item.start), tick(piece.item.end()));
            if end <= start {
                continue;
            }
            let pick_from = piece.pick.map_or(start, |from| tick(from).min(start));
            let drop_from = piece.drop.map_or(end, |from| tick(from).clamp(start, end));
            let window_ticks = (start - pick_from).max(1);
            // A cut made the piece's edge: the take is read behind it.
            let (from, to) = midi.window(item.start, item.end(), tempo);
            let window = (from - (is - pick_from).max(0) as f64, to);
            let cut_in = piece.pick.is_some() || start > is;
            let origin = midi.origin_beat(item.start, tempo);
            let global = |t: i64| ((origin * PPQ as f64) + t as f64).round() as i64;
            let mut notes: Vec<RawNote> = Vec::new();
            for note in midi.clip.notes.iter().filter(|n| !n.mute && crate::Midi::starts_in(n.at, window)) {
                let (at, own_end) = (global(note.at), global(note.end()));
                // Where the item itself begins there is no window: only rounding.
                let at = if cut_in { at } else { at.max(start) };
                if at >= drop_from || at < pick_from {
                    continue;
                }
                let picked = at < start;
                let on = at.max(start);
                let mut off = own_end.min(end);
                if off <= on {
                    // Picked up after it ended: it keeps its length, the window's at most.
                    off = (on + note.len.min(window_ticks).max(1)).min(end);
                }
                if off > on {
                    let from = tempo.secs_at(origin + note.at as f64 / PPQ as f64);
                    notes.push(RawNote { on, off, end: own_end, note: *note, from, cut: own_end > end, picked });
                }
            }
            tidy_picked(&mut notes);
            let mut before = State::new();
            let mut controls = Vec::new();
            // What the take set before a cut from another lane counts, however long before.
            let chased = |at: i64| piece.pick.is_some() || crate::Midi::starts_in(at, window);
            for c in midi.clip.controls.iter().filter(|c| (c.at as f64) < to - 1e-6 && chased(c.at)) {
                let at = global(c.at);
                let at = if cut_in { at } else { at.max(start) };
                if at < start {
                    before.insert((c.ch, slot(c.kind)), (c.kind, c.value));
                } else if at < end {
                    controls.push((at, *c));
                }
            }
            let cut_in = piece.pick.is_some();
            raws.push(Raw {
                item: item.id,
                lane: piece.lane,
                start,
                end,
                gain_db: item.gain_db,
                notes,
                controls,
                before,
                cut_in,
                carried: piece.carried,
            });
        }
        raws.sort_by_key(|r| r.start);
        // A note held into a piece that carries on is heard on, to its own end or the
        // end of the last piece that carries on.
        let mut first = 0;
        if let Some(raw) = raws.first_mut() {
            raw.carried = false;
        }
        for n in 1..raws.len() {
            raws[n].carried &= raws[n - 1].end == raws[n].start;
            if !raws[n].carried {
                first = n;
                continue;
            }
            let (start, end) = (raws[n].start, raws[n].end);
            for note in raws[first..n].iter_mut().flat_map(|r| r.notes.iter_mut()).filter(|x| x.off == start && x.end > start) {
                (note.off, note.cut) = (note.end.min(end), note.end > end);
            }
        }
        self.chase(&mut raws);
        let mut out = Played::default();
        for (piece, raw) in raws.into_iter().enumerate() {
            let (item, lane) = (raw.item, raw.lane);
            out.pieces.push(PlayedPiece {
                item,
                lane,
                start: secs_of(tempo, raw.start),
                end: secs_of(tempo, raw.end),
                gain_db: raw.gain_db,
            });
            out.notes.extend(raw.notes.into_iter().map(|n| PlayedNote {
                on: secs_of(tempo, n.on),
                off: secs_of(tempo, n.off),
                note: n.note,
                vel: velocity(n.note.vel, raw.gain_db),
                item,
                lane,
                piece,
                from: n.from,
                cut: n.cut,
            }));
            out.controls.extend(raw.controls.into_iter().map(|(at, control)| {
                let chased = control.at == CHASED;
                let control = Control { at: if chased { 0 } else { control.at }, ..control };
                PlayedControl { at: secs_of(tempo, at), control, item, piece, chased }
            }));
        }
        // The order a clip keeps them in, so that a flattened item plays them in the same.
        out.notes.sort_by(|a, b| {
            let (key, rest) = (|n: &PlayedNote| (n.note.pitch, n.note.ch), |n: &PlayedNote| (n.note.vel, n.note.off_vel));
            a.on.total_cmp(&b.on).then(key(a).cmp(&key(b))).then(a.off.total_cmp(&b.off)).then(rest(a).cmp(&rest(b)))
        });
        out.controls.sort_by(|a, b| {
            let key = |c: &PlayedControl| (c.control.ch, c.control.kind, c.control.value);
            a.at.total_cmp(&b.at).then(key(a).cmp(&key(b)))
        });
        out
    }

    /// Chases the controllers into each piece that begins at a cut or on another lane than
    /// the one before it played (see the module): the events are put among the piece's own, at
    /// its start, marked by `CHASED` as their tick.
    fn chase(&self, raws: &mut [Raw]) {
        let mut state = State::new();
        let mut lane: Option<LaneId> = None;
        // Every event of the pieces so far, to bring the state up to where a piece begins.
        let mut pending: Vec<(i64, Control)> = Vec::new();
        for raw in raws.iter_mut() {
            pending.sort_by_key(|(at, c)| (*at, c.ch, c.kind, c.value));
            let due = pending.partition_point(|(at, _)| *at < raw.start);
            for (_, c) in pending.drain(..due) {
                state.insert((c.ch, slot(c.kind)), (c.kind, c.value));
            }
            if (lane != Some(raw.lane) || raw.cut_in) && !raw.carried {
                let own = |key: &(u8, Slot)| raw.controls.iter().any(|(at, c)| *at == raw.start && (c.ch, slot(c.kind)) == *key);
                let mut sent: Vec<Control> = Vec::new();
                let mut send = |key: (u8, Slot), (kind, value): (ControlKind, u16)| {
                    sent.push(Control { at: CHASED, ch: key.0, kind, value });
                };
                for (key, now) in state.clone() {
                    let wanted = raw.before.get(&key).copied().or(rest(key.1)).unwrap_or(now);
                    if wanted != now {
                        if !own(&key) {
                            send(key, wanted);
                        }
                        state.insert(key, wanted);
                    } else if holds(key.1) && now.1 >= 64 && lane.is_some() {
                        // Down on both sides: lifted and pressed again, so what rang ends.
                        send(key, (now.0, 0));
                        send(key, now);
                    }
                }
                for (key, wanted) in &raw.before {
                    if !state.contains_key(key) && rest(key.1) != Some(*wanted) {
                        if !own(key) {
                            send(*key, *wanted);
                        }
                        state.insert(*key, *wanted);
                    }
                }
                raw.controls.extend(sent.into_iter().map(|c| (raw.start, c)));
            }
            lane = Some(raw.lane);
            pending.extend(raw.controls.iter().filter(|(_, c)| c.at != CHASED).copied());
        }
    }
}

/// The pieces, each a whole item, as each plays alone.
fn alone(pieces: &[Rowed], tempo: &TempoMap) -> Played {
    let mut out = Played::default();
    for row in pieces {
        let (item, lane) = (&row.item, row.lane);
        let Some(midi) = item.midi() else { continue };
        let piece = out.pieces.len();
        out.pieces.push(PlayedPiece { item: item.id, lane, start: item.start, end: item.end(), gain_db: item.gain_db });
        for (on, off, note) in midi.heard(item.start, item.end(), tempo) {
            let cut = (note.end() as f64) > midi.tick_at(item.start, item.end(), tempo) + 1e-6;
            let vel = velocity(note.vel, item.gain_db);
            out.notes.push(PlayedNote { on, off, note, vel, item: item.id, lane, piece, from: on, cut });
        }
        for (at, control) in midi.heard_controls(item.start, item.end(), tempo) {
            out.controls.push(PlayedControl { at, control, item: item.id, piece, chased: false });
        }
    }
    out.notes.sort_by(|a, b| a.on.total_cmp(&b.on));
    out.controls.sort_by(|a, b| a.at.total_cmp(&b.at));
    out
}

/// The tick of an event the chase made, which no item has.
const CHASED: i64 = i64::MIN;

/// Notes a cut picked up all start on it: of those on one key the last one played
/// is kept, and it ends where the next note on its key starts.
fn tidy_picked(notes: &mut Vec<RawNote>) {
    if !notes.iter().any(|n| n.picked) {
        return;
    }
    notes.sort_by_key(|n| (n.on, n.note.at));
    let key = |n: &RawNote| (n.note.ch, n.note.pitch);
    let mut keep = vec![true; notes.len()];
    for i in 0..notes.len() {
        if !notes[i].picked {
            continue;
        }
        if let Some(next) = (i + 1..notes.len()).find(|j| key(&notes[*j]) == key(&notes[i])) {
            if notes[next].on <= notes[i].on {
                keep[i] = false;
            } else if notes[next].on < notes[i].off {
                notes[i].off = notes[next].on;
            }
        }
    }
    let mut kept = keep.into_iter();
    notes.retain(|_| kept.next().unwrap_or(true));
}

impl Played {
    pub fn is_empty(&self) -> bool {
        self.notes.is_empty() && self.controls.is_empty()
    }

    /// What is played from `from` to `to`, as a start at `from` plays it: the notes that
    /// start in the range, ended at `to` at the latest (one that began before is not
    /// heard), and the controller events in it, after the last value each controller had
    /// before `from`, sent at `from`.
    pub fn range(&self, from: f64, to: f64) -> Played {
        let mut out = Played { pieces: self.pieces.clone(), ..Default::default() };
        for note in self.notes.iter().filter(|n| n.on >= from && n.on < to) {
            out.notes.push(PlayedNote { off: note.off.min(to), cut: note.cut || note.off > to, ..*note });
        }
        let mut last: BTreeMap<(u8, Slot), PlayedControl> = BTreeMap::new();
        for c in self.controls.iter().filter(|c| c.at < from) {
            last.insert((c.control.ch, slot(c.control.kind)), *c);
        }
        out.controls.extend(last.into_values().map(|c| PlayedControl { at: from, chased: true, ..c }));
        out.controls.extend(self.controls.iter().filter(|c| c.at >= from && c.at < to).copied());
        out
    }

    /// The notes (on, off, the note with the velocity it is played at) and controller
    /// events in seconds, as `Clip::from_secs` takes them.
    #[allow(clippy::type_complexity)]
    pub fn in_secs(&self) -> (Vec<(f64, f64, Note)>, Vec<(f64, Control)>) {
        let notes = self.notes.iter().map(|n| (n.on, n.off, Note { vel: n.vel, ..n.note })).collect();
        (notes, self.controls.iter().map(|c| (c.at, c.control)).collect())
    }
}
