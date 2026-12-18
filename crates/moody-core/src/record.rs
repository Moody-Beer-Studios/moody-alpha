//! Putting finished recordings into the document.

use crate::Error;
use crate::attacks::Waiting;
use crate::retakes::Matching;
use crate::session::Session;
use moody_model::{Clip, Control, Item, ItemId, MIN_ITEM_LEN, Note, Op, Source, TempoMap, TrackId};

/// A file that was recorded for a track.
#[derive(Clone, Debug, PartialEq)]
pub struct Recorded {
    pub track: TrackId,
    /// The file, not yet among the project's sources.
    pub source: Source,
    /// Where on the timeline the first frame of the file belongs.
    pub file_start: f64,
    /// The punch-in point: where the item begins.
    pub from: f64,
    /// Where the item ends: the punch-out point, or where the transport was stopped.
    /// Whatever the file holds past it stays behind the right edge.
    pub until: f64,
}

/// The MIDI that was recorded (or captured) for a track: its notes (on, off, the note) and
/// events in seconds on the timeline, shown as an item from `from` to `until`. What was
/// played before or after stays in the item, hidden behind its edges (R-4).
#[derive(Clone, Debug, PartialEq)]
pub struct RecordedMidi {
    pub track: TrackId,
    pub notes: Vec<(f64, f64, Note)>,
    pub controls: Vec<(f64, Control)>,
    pub from: f64,
    pub until: f64,
}

/// Where a recording starts the transport and where it punches in and out (R-2, R-3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Punch {
    /// Where the transport starts, and so where capture begins.
    pub start: f64,
    /// Where the take begins.
    pub from: f64,
    /// Where the take ends by itself; `None` records until stopped.
    pub to: Option<f64>,
}

/// What a recording is doing at a transport position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Before the punch-in point: capturing, but the take has not begun.
    PreRoll,
    Recording,
    /// At or past the punch-out point.
    PunchedOut,
}

impl Punch {
    /// The plan for `R` pressed at `cursor`. With a `range` the take is the range;
    /// otherwise it begins at the cursor. Starting from a stopped transport it runs in
    /// `pre_roll_bars` bars early (by the tempo map, never before the song start); when
    /// the transport is `playing` already there is none, and recording drops in at once:
    /// at the cursor, or at the range start if that is still ahead. A range the cursor
    /// has passed is ignored then.
    pub fn plan(tempo: &TempoMap, cursor: f64, range: Option<(f64, f64)>, pre_roll_bars: f64, playing: bool) -> Self {
        let cursor = cursor.max(0.0);
        if playing {
            return match range.filter(|(_, end)| cursor < *end) {
                Some((start, end)) => Self { start: cursor, from: start.max(cursor), to: Some(end) },
                None => Self { start: cursor, from: cursor, to: None },
            };
        }
        let (from, to) = match range {
            Some((start, end)) => (start.max(0.0), Some(end)),
            None => (cursor, None),
        };
        let beat = tempo.beat_at(from);
        let bar_beats = tempo.signature_at_bar(tempo.bar_at(beat).0).bar_beats();
        let start = tempo.secs_at((beat - pre_roll_bars.max(0.0) * bar_beats).max(0.0)).clamp(0.0, from);
        Self { start, from, to }
    }

    pub fn phase(&self, pos: f64) -> Phase {
        if pos < self.from {
            Phase::PreRoll
        } else if self.to.is_some_and(|to| pos >= to) {
            Phase::PunchedOut
        } else {
            Phase::Recording
        }
    }

    /// Where the take ends when the transport is stopped at `pos`.
    pub fn end_at(&self, pos: f64) -> f64 {
        self.to.map_or(pos, |to| pos.min(to))
    }
}

/// Where an item for a take goes: `start` and `len` on the timeline, `offset` into the file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub start: f64,
    pub len: f64,
    pub offset: f64,
}

/// Where a file whose first frame is at `file_start` and that holds `secs` of audio is
/// shown as an item between `from` and `until`. The audio outside stays in the file, behind
/// the edges. `None` when nothing of the file lies in between, as when the transport was
/// stopped before the punch-in point.
pub fn placement(file_start: f64, secs: f64, from: f64, until: f64) -> Option<Placement> {
    let start = from.max(file_start).max(0.0);
    let end = until.min(file_start + secs);
    (end - start >= MIN_ITEM_LEN).then_some(Placement { start, len: end - start, offset: start - file_start })
}

/// A pass of a recording round a loop (R-6), as a stretch of the recording's one file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pass {
    /// Where on the timeline the first frame of the file would be, were the whole file
    /// played as this pass is: what `Recorded::file_start` wants.
    pub file_start: f64,
    /// Where the pass begins and ends on the timeline.
    pub from: f64,
    pub until: f64,
    /// The loop went round at its end; the pass that was stopped is not complete.
    pub complete: bool,
}

/// The passes of a recording that ran round a loop. Its file runs on through every pass:
/// frame 0 belongs at `file_start`, and from each frame of `wraps` on the transport was
/// at that position again (`Take::passes` of the engine). The take began at `from` and
/// was stopped at `until`; the loop ends at `loop_end`, which the transport passes by
/// less than a frame before it goes round. Without wraps it is one pass, complete.
pub fn passes(file_start: f64, rate: u32, wraps: &[(u64, f64)], from: f64, until: f64, loop_end: f64) -> Vec<Pass> {
    let secs = |frame: u64| frame as f64 / rate.max(1) as f64;
    let mut out = Vec::with_capacity(wraps.len() + 1);
    let (mut start, mut begins) = (file_start, from);
    for (frame, pos) in wraps {
        // As far as the transport got before it went round.
        out.push(Pass { file_start: start, from: begins, until: (start + secs(*frame)).min(loop_end), complete: true });
        (start, begins) = (pos - secs(*frame), *pos);
    }
    out.push(Pass { file_start: start, from: begins, until, complete: wraps.is_empty() });
    out
}

/// Adds the takes of one recording as sources and items, as one undo step, and selects
/// the new items. An item runs from the punch-in to the punch-out or stop; what the file
/// holds outside that stays behind its edges and can be dragged out (R-4). Each lands on
/// the first lane of its track that is free there and plays; what played there is cut at
/// its ends and muted (R-5, `Track::land`).
pub fn add_recordings(session: &mut Session, takes: Vec<Recorded>) -> Result<Vec<ItemId>, Error> {
    add(session, "Record", takes, Vec::new(), None)
}

/// What a recording round a loop left of the pass that was stopped (R-6): takes that are
/// kept, each on a lane free where it lies, but do not play: the last complete pass does.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CutShort {
    pub takes: Vec<Recorded>,
    pub midi: Vec<RecordedMidi>,
}

/// Adds a recording round a loop (R-6) as one undo step: the complete passes in the order
/// played, each landing as a recording does, so that each gets a lane and the last one
/// plays; then the pass that was cut short by stopping, muted. Passes of one file share
/// its source.
pub fn add_loop_recordings(
    session: &mut Session,
    takes: Vec<Recorded>,
    midi: Vec<RecordedMidi>,
    short: CutShort,
) -> Result<Vec<ItemId>, Error> {
    add(session, "Record", takes, midi, Some(short))
}

/// As `add_recordings`, with the MIDI recorded on tracks that take MIDI: items of
/// it as of the audio, in the same step, landing as the audio does.
pub fn add_recordings_with_midi(
    session: &mut Session,
    takes: Vec<Recorded>,
    midi: Vec<RecordedMidi>,
) -> Result<Vec<ItemId>, Error> {
    add(session, "Record", takes, midi, None)
}

/// As `add_captures`, with the MIDI capture handed out.
pub fn add_captures_with_midi(
    session: &mut Session,
    takes: Vec<Recorded>,
    midi: Vec<RecordedMidi>,
) -> Result<Vec<ItemId>, Error> {
    add(session, "Capture", takes, midi, None)
}

/// Adds what a capture handed out (R-7) as `add_recordings` adds a recording, as one undo
/// step named "Capture": in the order given, so that where stretches overlap on a track
/// each later one lands over the one before and the last one played is what plays.
pub fn add_captures(session: &mut Session, takes: Vec<Recorded>) -> Result<Vec<ItemId>, Error> {
    add(session, "Capture", takes, Vec::new(), None)
}

fn add(
    session: &mut Session,
    title: &str,
    takes: Vec<Recorded>,
    midi: Vec<RecordedMidi>,
    short: Option<CutShort>,
) -> Result<Vec<ItemId>, Error> {
    // A recording's takes are fitted to their attacks (R-10) and matched to the level of
    // what they replaced (R-11) once analysed; not a loop's passes, nor a capture, which
    // has no punch points.
    let fits = title == "Record";
    // A first recording with the click off has the grid fitted to it (R-12); not a loop's.
    let free = fits && short.is_none() && crate::free::plays_free(session.project());
    let added = session.edit(title, |t| {
        let mut added = Vec::new();
        let mut taken: Vec<(TrackId, ItemId, moody_model::SourceId)> = Vec::new();
        let mut matching: Vec<Matching> = Vec::new();
        let tempo = t.project().props.tempo.clone();
        // MIDI first as items of its own, then audio, each the same way.
        let midi_item = |m: RecordedMidi| {
            let (start, end) = (m.from.max(0.0), m.until);
            (end - start >= MIN_ITEM_LEN).then(|| {
                let clip = Clip::from_secs(&m.notes, &m.controls, start, &tempo);
                (m.track, None, Item::new_midi(clip, start, end - start))
            })
        };
        let audio_item = |take: Recorded| {
            let Placement { start, len, offset } = placement(take.file_start, take.source.secs(), take.from, take.until)?;
            Some((take.track, Some(take.source.clone()), Item::new(take.source.id, start, len, offset)))
        };
        let plays = midi.into_iter().filter_map(midi_item).chain(takes.into_iter().filter_map(audio_item)).map(|i| (i, true));
        let short = short.unwrap_or_default();
        let beneath = short.midi.into_iter().filter_map(midi_item).chain(short.takes.into_iter().filter_map(audio_item));
        let all: Vec<_> = plays.chain(beneath.map(|i| (i, false))).collect();
        for ((track_id, source, item), plays) in all {
            if t.project().track(track_id).is_none() {
                continue;
            }
            added.push(item.id);
            // The passes of a loop are stretches of one file.
            if let Some(source) = source.filter(|s| t.project().source(s.id).is_none()) {
                t.apply(Op::AddSource(source))?;
            }
            if plays {
                if let Some(source) = item.source() {
                    taken.push((track_id, item.id, source));
                    matching.extend(Matching::before(t.project(), track_id, &item));
                }
                crate::takes::land(t, track_id, item)?;
            } else {
                // Kept, under what plays: nothing is cut for it.
                let lane = crate::takes::free_lane(t, track_id, item.start, item.end())?;
                t.apply(Op::InsertItem { lane, item: Item { mute: true, ..item } })?;
            }
        }
        if added.is_empty() {
            return Err(Error::Refused("nothing was recorded".into()));
        }
        t.view.selection.items = added.iter().copied().collect();
        // One take on a track: round a loop there are several, and none is fitted.
        let one = |track: TrackId| taken.iter().filter(|(t, ..)| *t == track).count() == 1;
        let waiting: Vec<Waiting> = taken
            .iter()
            .filter(|(track, ..)| fits && one(*track))
            .filter_map(|(track, item, source)| {
                let found = t.project().item(*item)?.item;
                Some(Waiting { track: *track, item: *item, source: *source, start: found.start, end: found.end() })
            })
            .collect();
        matching.retain(|m| fits && one(m.track));
        Ok((added, waiting, matching))
    })?;
    let (added, waiting, matching) = added;
    if free {
        let takes: Vec<_> = waiting.iter().map(|w| (w.track, w.item, w.source)).collect();
        if !takes.is_empty() {
            session.free = Some(crate::free::Waiting { takes });
        }
    }
    session.waiting.extend(waiting);
    session.matching.extend(matching);
    session.settle_takes();
    Ok(added)
}
