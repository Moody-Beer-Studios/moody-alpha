//! A take matched to the level of what it replaced (R-11). A retake is sung a little
//! nearer the microphone, or further, than the take it replaces, and jumps out or sinks
//! between the pieces of it that still play. Once its file and theirs are analysed, the
//! take's gain moves so that it is heard as loud as what played over the same stretch
//! before it landed, or, where nothing did, as what plays right beside it; as an undo step
//! of its own, after the one that fits it to its attacks. Measured as `levels` measures,
//! gated, so the pauses between phrases do not count. A gap of more than `MOST` is no
//! slip of the singer but another part or another input, and is left.

use crate::Error;
use crate::levels::loudness;
use crate::session::{Session, Txn};
use moody_analysis::Analysis;
use moody_model::{Fade, Item, ItemId, Op, Project, SourceId, TrackId};
use std::collections::HashMap;
use std::sync::Arc;

/// The widest gap matched, dB.
pub const MOST: f64 = 12.0;
/// A gap smaller than this is not worth a step, dB.
pub const LEAST: f64 = 0.5;
/// How far from the take what plays beside it may end or begin, seconds.
pub const BESIDE: f64 = 1.0;
/// How much of what plays beside it is measured: the seconds nearest the take.
pub const NEAREST: f64 = 5.0;

/// A take that waits for its file, and those of what it is matched against, to be analysed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Matching {
    pub track: TrackId,
    pub item: ItemId,
    /// Its gain as it landed: a take whose gain was set since is left alone.
    pub gain_db: f64,
    /// What played over its stretch before it landed, cut to that stretch.
    pub under: Vec<Item>,
    /// What played right beside it, cut to the seconds nearest it.
    pub beside: Vec<Item>,
}

impl Matching {
    /// What `item` on `track` is matched against, taken from the track before the take
    /// lands from `from` to `until`.
    pub fn before(project: &Project, track: TrackId, item: &Item) -> Option<Self> {
        let (from, until) = (item.start, item.end());
        let secs = |i: &Item| project.sources.iter().find(|s| Some(s.id) == i.source()).map_or(0.0, |s| s.secs());
        // A piece cut out of an item, measured without the fades at its edges.
        let cut = |i: &Item, a: f64, b: f64| {
            let piece = i.trimmed(secs(i), a, b);
            Item { fade_in: Fade { len: 0.0, ..piece.fade_in }, fade_out: Fade { len: 0.0, ..piece.fade_out }, ..piece }
        };
        let playing: Vec<&Item> = project.track(track)?.items().filter(|i| !i.mute && i.source().is_some()).collect();
        let under = playing
            .iter()
            .filter(|i| i.start < until && i.end() > from)
            .map(|i| cut(i, i.start.max(from), i.end().min(until)))
            .collect();
        let before = playing
            .iter()
            .filter(|i| i.end() <= from && i.end() >= from - BESIDE)
            .map(|i| cut(i, i.start.max(i.end() - NEAREST), i.end()));
        let after = playing
            .iter()
            .filter(|i| i.start >= until && i.start <= until + BESIDE)
            .map(|i| cut(i, i.start, i.end().min(i.start + NEAREST)));
        let beside = before.chain(after).collect();
        Some(Self { track, item: item.id, gain_db: item.gain_db, under, beside })
    }

    fn sources(&self) -> impl Iterator<Item = SourceId> + '_ {
        self.under.iter().chain(&self.beside).filter_map(Item::source)
    }
}

/// How loud `item` is heard, gain included, LUFS; None while it is not analysed, or silent.
fn heard(analysis: &HashMap<SourceId, Arc<Analysis>>, item: &Item) -> Option<f64> {
    let level = loudness(analysis.get(&item.source()?)?, item);
    level.is_finite().then_some(level + item.gain_db)
}

/// How loud `items` are heard together: their power, weighed by their lengths. None when
/// none has sound.
fn together(analysis: &HashMap<SourceId, Arc<Analysis>>, items: &[Item]) -> Option<f64> {
    let (power, secs) = items
        .iter()
        .filter_map(|i| Some((10f64.powf(heard(analysis, i)? / 10.0) * i.len, i.len)))
        .fold((0.0, 0.0), |(p, s), (ip, is)| (p + ip, s + is));
    (secs > 0.0).then(|| 10.0 * (power / secs).log10())
}

/// The take's gain that matches it to what it replaced, or else to what plays beside it;
/// None when there is nothing to match or the gap is too small or too wide.
pub fn matched_gain(analysis: &HashMap<SourceId, Arc<Analysis>>, take: &Item, under: &[Item], beside: &[Item]) -> Option<f64> {
    let level = heard(analysis, take)?;
    let target = together(analysis, under).or_else(|| together(analysis, beside))?;
    let by = target - level;
    (LEAST..=MOST).contains(&by.abs()).then_some(take.gain_db + by)
}

/// Matches the take of `m` to the level of what it replaced, inside the caller's
/// transaction. Returns whether its gain moved.
fn level(t: &mut Txn, m: &Matching) -> Result<bool, Error> {
    let Some(take) = t.project().track(m.track).and_then(|track| track.items().find(|i| i.id == m.item)).cloned() else {
        return Ok(false);
    };
    if take.mute || (take.gain_db - m.gain_db).abs() > 1e-9 {
        return Ok(false);
    }
    let Some(gain_db) = matched_gain(t.analysis, &take, &m.under, &m.beside) else { return Ok(false) };
    t.apply(Op::SetItem(Item { gain_db, ..take }))?;
    Ok(true)
}

impl Session {
    /// Matches the takes whose files, and those they are matched against, have been
    /// analysed, as one step of their own, once they have been fitted to their attacks.
    pub(crate) fn match_waiting(&mut self) {
        if self.matching.is_empty() || self.previewing() {
            return;
        }
        let ready: Vec<Matching> = self
            .matching
            .iter()
            .filter(|m| !self.waiting.iter().any(|w| w.item == m.item))
            .filter(|m| self.project().item(m.item).and_then(|f| f.item.source()).is_none_or(|s| self.analysis(s).is_some()))
            .filter(|m| m.sources().all(|s| self.analysis(s).is_some()))
            .cloned()
            .collect();
        if ready.is_empty() {
            return;
        }
        self.matching.retain(|m| !ready.contains(m));
        let _ = self.edit("Match take's level", |t| {
            let mut moved = false;
            for m in &ready {
                moved |= level(t, m)?;
            }
            match moved {
                true => Ok(()),
                false => Err(Error::Refused("the take is as loud as what it replaced".into())),
            }
        });
    }
}
