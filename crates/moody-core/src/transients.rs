//! Transients (D-8): the onsets the frontend found in an item's file, where the item
//! plays them, at the item's sensitivity. The onsets are found once per file, in the
//! background, with their strengths; the sensitivity only chooses among them, so changing
//! it is instant. Quantize (D-9) and edit groups (D-7) start from `of_item`.

use crate::Error;
use crate::actions::{ActionDef, TIMELINE, always, edit};
use crate::args::Param;
use crate::session::{Placed, Session, Txn};
use moody_analysis::{Analysis, DEFAULT_SENSITIVITY, threshold};
use moody_model::{Item, ItemId, LaneId, Op, SourceId, TrackId};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

/// The sensitivity `item` shows its transients at, 0 to 1.
pub fn sensitivity(item: &Item) -> f64 {
    item.sensitivity.unwrap_or(DEFAULT_SENSITIVITY)
}

/// Where `item` plays the onsets of its file that pass its sensitivity, seconds on the
/// timeline, in order; `analysis` is its source's. A reversed item has none: its hits play
/// backwards, and what was an attack is a cut-off.
pub fn of_item(analysis: &Analysis, item: &Item) -> Vec<f64> {
    of_item_at(analysis, item, sensitivity(item))
}

/// As `of_item`, at `sensitivity` instead of the item's own.
pub fn of_item_at(analysis: &Analysis, item: &Item, sensitivity: f64) -> Vec<f64> {
    let (Some(offset), false) = (item.offset(), item.reversed) else { return Vec::new() };
    let rate = analysis.rate as f64;
    // The stretch of source it plays, through its warp (D-10).
    let (first, last) = (item.warp.source(offset), item.warp.source(offset + item.len));
    let (from, to) = ((first * rate).ceil().max(0.0) as u64, (last * rate).ceil().max(0.0) as u64);
    analysis.onsets_in(from, to, threshold(sensitivity)).filter_map(|o| item.time_of_source(o.frame as f64 / rate)).collect()
}

/// As `of_item`, with how clearly each stands out, 0 (barely, at the weakest kept) to 1 (a hit
/// out of silence and louder): what a part that follows the item hears (16b).
pub fn hits_of_item(analysis: &Analysis, item: &Item) -> Vec<(f64, f32)> {
    let (Some(offset), false) = (item.offset(), item.reversed) else { return Vec::new() };
    let rate = analysis.rate as f64;
    let (first, last) = (item.warp.source(offset), item.warp.source(offset + item.len));
    let (from, to) = ((first * rate).ceil().max(0.0) as u64, (last * rate).ceil().max(0.0) as u64);
    let clear = threshold(0.0) / moody_analysis::WEAKEST;
    analysis
        .onsets_in(from, to, threshold(sensitivity(item)))
        .filter_map(|o| {
            let how = ((o.strength / moody_analysis::WEAKEST).max(1.0).ln() / clear.ln()).clamp(0.0, 1.0);
            item.time_of_source(o.frame as f64 / rate).map(|at| (at, how))
        })
        .collect()
}

/// The transients of `item` with what has been analysed; none while its file is not.
fn find(analysis: &HashMap<SourceId, Arc<Analysis>>, item: &Item) -> Vec<f64> {
    item.source().and_then(|s| analysis.get(&s)).map_or_else(Vec::new, |a| of_item(a, item))
}

impl Session {
    /// The transients of `item` at its sensitivity, seconds on the timeline; `None` while
    /// its file has not been analysed (or it is not audio).
    pub fn transients(&self, item: &Item) -> Option<Vec<f64>> {
        let analysis = self.analysis(item.source()?)?;
        Some(of_item(analysis, item))
    }
}

pub(crate) fn actions() -> Vec<ActionDef> {
    const PERCENT: &[Param] =
        &[Param::num("percent", "0 shows only the clearest hits, 100 every one found; the default is 60", None)];
    vec![
        edit("transients.toggle", "Show or hide transients", TIMELINE, &[], always, |t, _| {
            t.view.transients_shown = !t.view.transients_shown;
            Ok(())
        }),
        edit("item.set_transient_sensitivity", "Set transient sensitivity", TIMELINE, PERCENT, has_items, |t, a| {
            let percent = a.num("percent");
            if !(0.0..=100.0).contains(&percent) {
                return Err(Error::Refused("a sensitivity is from 0 to 100 %".into()));
            }
            for p in t.selected_items() {
                let item = Item { sensitivity: Some(percent / 100.0), ..p.item.clone() };
                if item != p.item {
                    t.apply(Op::SetItem(item))?;
                }
            }
            Ok(())
        }),
        edit("item.split_at_transients", "Split items at transients", TIMELINE, &[], has_items, split_at_transients),
        ActionDef {
            id: "cursor.next_transient",
            title: "Move cursor to next transient",
            also: "",
            contexts: TIMELINE,
            params: &[],
            enabled: |s| stop(s, true).is_some(),
            run: crate::actions::Run::Edit(|t, _| {
                let (cursor, items) = (t.view.cursor, targets(t));
                t.view.cursor = stop_in(t.analysis, &items, cursor, true).ok_or(Error::Disabled("cursor.next_transient"))?;
                Ok(())
            }),
        },
        ActionDef {
            id: "cursor.previous_transient",
            title: "Move cursor to previous transient",
            also: "",
            contexts: TIMELINE,
            params: &[],
            enabled: |s| stop(s, false).is_some(),
            run: crate::actions::Run::Edit(|t, _| {
                let (cursor, items) = (t.view.cursor, targets(t));
                t.view.cursor = stop_in(t.analysis, &items, cursor, false).ok_or(Error::Disabled("cursor.previous_transient"))?;
                Ok(())
            }),
        },
    ]
}

fn has_items(s: &Session) -> bool {
    !s.view().selection.items.is_empty()
}

/// Cuts each selected item at its transients; every piece stays selected, so the hits can
/// be moved on from there. Takes back nothing while a file is still being analysed.
fn split_at_transients(t: &mut Txn, _: &crate::Args) -> Result<(), Error> {
    let items = t.selected_items();
    let waiting = items.iter().filter(|p| p.item.source().is_some_and(|s| !t.analysis.contains_key(&s))).count();
    if waiting > 0 {
        return Err(Error::Refused(format!("the transients of {waiting} of the items are still being found")));
    }
    let mut cut = false;
    // The items that play, with where each was cut.
    let mut cuts: Vec<(TrackId, Item, Vec<f64>)> = Vec::new();
    for p in &items {
        // A counterpart in an edit group is cut where the item it stands beside is, so the
        // mics stay together (D-7).
        let leader = t.leader(p.item.id);
        let by = items.iter().find(|q| q.item.id == leader).map_or(&p.item, |q| &q.item);
        let mut rest = p.item.clone();
        let mut at_times = Vec::new();
        for at in find(t.analysis, by) {
            if !rest.can_split_at(at) {
                continue;
            }
            let (left, right) = rest.split_at(at);
            t.view.selection.items.insert(right.id);
            t.apply(Op::SetItem(left))?;
            t.apply(Op::InsertItem { lane: p.lane, item: right.clone() })?;
            rest = right;
            cut = true;
            at_times.push(at);
        }
        if !p.item.mute {
            cuts.push((p.track, p.item.clone(), at_times));
        }
    }
    // A piece lying wholly inside an item that plays is heard instead of it (C-5): cut
    // where the item was, it goes on playing, as after a split (`actions::split`).
    // Otherwise the item's later pieces, starting inside it, would be heard instead.
    const NEAR: f64 = 1e-6;
    for (track, outer, at_times) in cuts {
        for at in at_times {
            let Some(found) = t.project().track(track) else { continue };
            let inside = |i: &Item| !i.mute && i.start > outer.start + NEAR && i.end() < outer.end() - NEAR;
            let over = |i: &Item| inside(i) && i.source().is_some() && i.can_split_at(at);
            let pieces: Vec<(LaneId, Item)> =
                found.lanes.iter().flat_map(|l| l.items.iter().filter(|i| over(i)).map(|i| (l.id, i.clone()))).collect();
            for (lane, piece) in pieces {
                let (left, right) = piece.split_at(at);
                if t.view.selection.items.contains(&left.id) {
                    t.view.selection.items.insert(right.id);
                }
                t.apply(Op::SetItem(left))?;
                t.apply(Op::InsertItem { lane, item: right })?;
            }
        }
    }
    match cut {
        true => Ok(()),
        false => Err(Error::Refused("the selected items have no transients to split at".into())),
    }
}

/// What the cursor steps through: the selected items, or else the items of the selected
/// tracks, or else every item, of the tracks shown; of those only the ones that play (C-5:
/// a take that is not heard only when selected).
fn targets_of(items: Vec<Placed>, selected: &BTreeSet<ItemId>, tracks: &[TrackId], shown: &[TrackId]) -> Vec<Item> {
    let chosen: Vec<&Placed> = items.iter().filter(|p| selected.contains(&p.item.id)).collect();
    if !chosen.is_empty() {
        return chosen.into_iter().map(|p| p.item.clone()).collect();
    }
    let on_main = items.iter().filter(|p| shown.contains(&p.track) && !p.item.mute);
    let of_tracks: Vec<Item> = on_main.clone().filter(|p| tracks.contains(&p.track)).map(|p| p.item.clone()).collect();
    if !of_tracks.is_empty() {
        return of_tracks;
    }
    on_main.map(|p| p.item.clone()).collect()
}

fn targets(t: &Txn) -> Vec<Item> {
    // Hidden tracks' items are not stepped to: nothing selected is hidden, so only these.
    let mains: Vec<_> = t.view.shown_tracks(t.project()).iter().map(|(track, _)| track.id).collect();
    let tracks: Vec<TrackId> = t.view.selection.tracks.iter().copied().collect();
    targets_of(t.items(), &t.view.selection.items, &tracks, &mains)
}

/// The nearest transient of `items` after (`forward`) or before `from`.
fn stop_in(analysis: &HashMap<SourceId, Arc<Analysis>>, items: &[Item], from: f64, forward: bool) -> Option<f64> {
    const NEAR: f64 = 1e-6;
    let all = items.iter().flat_map(|item| find(analysis, item));
    match forward {
        true => all.filter(|t| *t > from + NEAR).min_by(f64::total_cmp),
        false => all.filter(|t| *t < from - NEAR).max_by(f64::total_cmp),
    }
}

fn stop(s: &Session, forward: bool) -> Option<f64> {
    // As `targets`, read from the session.
    let view = s.view();
    let project = s.project();
    let tracks_flat = project.tracks_flat();
    let mains: Vec<_> = view.shown_tracks(project).iter().map(|(track, _)| track.id).collect();
    let items: Vec<Placed> = tracks_flat
        .iter()
        .flat_map(|(track, _)| track.lanes.iter().map(move |l| (track.id, l)))
        .flat_map(|(track, l)| l.items.iter().map(move |i| Placed { track, lane: l.id, item: i.clone() }))
        .collect();
    let tracks: Vec<TrackId> = view.selection.tracks.iter().copied().collect();
    let items = targets_of(items, &view.selection.items, &tracks, &mains);
    stop_in(s.analyses(), &items, view.cursor, forward)
}
