//! A take fitted to its attacks (R-10). A punch-in on the grid rarely falls where the
//! note played there begins: the player is a little early, and the attack is cut off, or
//! a little late, and there is a dip before it. Once the take's file has been analysed,
//! each seam of the take (where it begins and ends playing) moves to just before the
//! attack nearest to it, on either side of the seam, so that one take hands over to the
//! other between notes. The take keeps its punch-in as its anchor, so that a snapped
//! move still puts the punch-in on the grid: only a slip or an unsnapped move changes
//! its timing.

use crate::Error;
use crate::session::{Session, Txn};
use crate::takes::on_track;
use crate::transients::sensitivity;
use moody_analysis::{Analysis, threshold};
use moody_model::{Item, ItemId, MIN_ITEM_LEN, Op, SourceId, TempoMap, TrackId};
use std::collections::HashMap;
use std::sync::Arc;

/// How long before its attack a seam goes: the attack is found where it has risen a
/// tenth of the way, so a little earlier keeps the whole of it.
pub const BEFORE_ATTACK: f64 = 0.005;
/// The furthest a seam moves, seconds; less at a quick tempo (`reach`).
pub const MOST: f64 = 0.08;

/// A take that waits for its file to be analysed to be fitted to its attacks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Waiting {
    pub track: TrackId,
    pub item: ItemId,
    pub source: SourceId,
    /// Its edges as it landed: a take changed since is left alone.
    pub start: f64,
    pub end: f64,
}

/// How far from a punch point an attack is taken for the note played there: half a
/// sixteenth at the tempo there, so that the notes before and after a sixteenth are not,
/// and at most `MOST`.
pub fn reach(tempo: &TempoMap, at: f64) -> f64 {
    let sixteenth = 15.0 / tempo.bpm_at(tempo.beat_at(at.max(0.0)));
    (sixteenth / 2.0).min(MOST)
}

/// The attack of `item` nearest to `at` and within `reach` of it, seconds on the timeline,
/// whether it plays there or lies behind an edge; `analysis` is its source's. None for an
/// item played backwards or through warp markers, whose attacks are not where its file
/// has them.
pub fn attack_near(analysis: &Analysis, item: &Item, at: f64, reach: f64) -> Option<f64> {
    let offset = item.offset()?;
    if item.reversed || !item.warp.is_empty() {
        return None;
    }
    // The second of the file played at `t`, and back.
    let origin = item.start - offset;
    let rate = analysis.rate as f64;
    let frame = |t: f64| ((t - origin) * rate).max(0.0).round() as u64;
    let hits = analysis.onsets_in(frame(at - reach), frame(at + reach) + 1, threshold(sensitivity(item)));
    hits.map(|o| origin + o.frame as f64 / rate)
        .filter(|t| (t - at).abs() <= reach)
        .min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()))
}

/// Where a seam at `at` between the items in `sides` goes: just before the earliest of the
/// attacks nearest it in each. None when there is no attack within reach, or none analysed.
/// For a take, the sides are what plays up to the seam and what plays from it; for a split,
/// every item cut there, so that pieces cut together stay cut together.
pub(crate) fn seam<'a>(
    analysis: &HashMap<SourceId, Arc<Analysis>>,
    tempo: &TempoMap,
    sides: impl IntoIterator<Item = &'a Item>,
    at: f64,
) -> Option<f64> {
    let reach = reach(tempo, at);
    let near = |item: &Item| attack_near(analysis.get(&item.source()?)?, item, at, reach);
    let first = sides.into_iter().filter_map(near).min_by(f64::total_cmp)?;
    Some(first - BEFORE_ATTACK)
}

/// Fits the take of `waiting` to its attacks, inside the caller's transaction. Returns
/// whether anything moved.
pub(crate) fn fit(t: &mut Txn, waiting: &Waiting) -> Result<bool, Error> {
    const NEAR: f64 = 1e-6;
    let tempo = t.project().props.tempo.clone();
    let max = t.view.crossfade_max;
    let Some(track) = t.project().track(waiting.track) else { return Ok(false) };
    let Some(take) = track.items().find(|i| i.id == waiting.item).cloned() else { return Ok(false) };
    if take.mute || (take.start - waiting.start).abs() > NEAR || (take.end() - waiting.end).abs() > NEAR {
        return Ok(false);
    }
    let cuts = track.cuts();
    let find = |id: ItemId| track.items().find(|i| i.id == id).cloned();
    let left = cuts.iter().find(|c| c.right == take.id).and_then(|c| find(c.left));
    let right = cuts.iter().find(|c| c.left == take.id).and_then(|c| find(c.right));
    // Where what plays beside the take without meeting it begins and ends: an edge moved
    // out stops there.
    let others: Vec<(f64, f64)> = track.items().filter(|i| !i.mute && i.id != take.id).map(|i| (i.start, i.end())).collect();
    let floor = others.iter().map(|(_, end)| *end).filter(|end| *end <= take.start + NEAR).fold(0.0, f64::max);
    let ceiling =
        others.iter().map(|(start, _)| *start).filter(|start| *start >= take.end() - NEAR).fold(f64::INFINITY, f64::min);
    let begin = seam(t.analysis, &tempo, [left.as_ref(), Some(&take)].into_iter().flatten(), take.start)
        .filter(|to| (to - take.start).abs() > NEAR);
    let finish = seam(t.analysis, &tempo, [Some(&take), right.as_ref()].into_iter().flatten(), take.end())
        .filter(|to| (to - take.end()).abs() > NEAR);
    if begin.is_none() && finish.is_none() {
        return Ok(false);
    }
    // The punch-in stays where it was on the timeline, as the take's anchor, while its
    // start moves.
    t.apply(Op::SetItem(Item { anchor: Some(0.0), ..take.clone() }))?;
    let secs = t.project().sources.iter().find(|s| Some(s.id) == take.source()).map_or(0.0, |s| s.secs());
    if let Some(to) = begin {
        let to = to.min(take.end() - MIN_ITEM_LEN);
        match &left {
            Some(left) => on_track(t, waiting.track, max, |track, reach| track.move_cut(left.id, take.id, to, reach))?,
            None => trim(t, take.id, secs, Some(to.max(floor)), None)?,
        }
    }
    if let Some(to) = finish {
        match &right {
            Some(right) => on_track(t, waiting.track, max, |track, reach| track.move_cut(take.id, right.id, to, reach))?,
            None => trim(t, take.id, secs, None, Some(to.min(ceiling)))?,
        }
    }
    // An anchor where the take starts says nothing.
    if let Some(item) = t.project().item(take.id).map(|i| i.item.clone())
        && item.anchor.is_some_and(|a| a.abs() < NEAR)
    {
        t.apply(Op::SetItem(Item { anchor: None, ..item }))?;
    }
    Ok(true)
}

/// Moves the edges of item `id`, whose source is `secs` long, as far as it reaches.
fn trim(t: &mut Txn, id: ItemId, secs: f64, start: Option<f64>, end: Option<f64>) -> Result<(), Error> {
    let Some(item) = t.project().item(id).map(|i| i.item.clone()) else { return Ok(()) };
    let trimmed = item.trimmed(secs, start.unwrap_or(item.start), end.unwrap_or(item.end()));
    t.apply(Op::SetItem(trimmed))
}

impl Session {
    /// Settles the takes whose files have been analysed since they landed: fits them to
    /// their attacks (R-10), then matches their levels (R-11), then fits the grid to a first take played free
    /// (R-12), each as a step of its own.
    /// Not while a drag is previewed, which an edit would end: the frontend calls this
    /// again each frame.
    pub fn settle_takes(&mut self) {
        self.fit_waiting();
        self.match_waiting();
        // After both, so that the grid is fitted to the take as it plays (R-12).
        self.fit_free();
        // Last, so that a part follows the take as it plays now (16b).
        self.follow_waiting();
    }

    /// Fits the takes whose files have been analysed since they landed, as one step of
    /// their own: undone, a take has its punch points back.
    fn fit_waiting(&mut self) {
        if self.waiting.is_empty() || self.previewing() {
            return;
        }
        let ready: Vec<Waiting> = self.waiting.iter().filter(|w| self.analysis(w.source).is_some()).copied().collect();
        if ready.is_empty() {
            return;
        }
        self.waiting.retain(|w| !ready.contains(w));
        let _ = self.edit("Fit take to its attacks", |t| {
            let mut moved = false;
            for w in &ready {
                moved |= fit(t, w)?;
            }
            match moved {
                true => Ok(()),
                false => Err(Error::Refused("no attack near the punch points".into())),
            }
        });
    }
}
