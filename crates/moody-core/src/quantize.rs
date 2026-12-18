//! Quantize transients (D-9): each hit of the selected items is moved toward the nearest
//! line of a grid (with the song's tempo and signatures) or the nearest hit of a reference
//! track, by a strength, never farther than a maximum shift (a hit farther from its target
//! stays where it is). It is done with warp markers at the hits (D-10), so the audio
//! between two hits stretches a little and nothing is cut: DESIGN §8 says quantize "warps".
//!
//! In an edit group the timing is decided once for the group: the hits are those of all
//! the items lined up with each other (a hit heard on several mics counts once, at the
//! earliest, which is the closest mic), and the same map goes on every one of them, to
//! the sample, so the mics stay in phase.

use crate::Error;
use crate::actions::{ActionDef, TIMELINE, edit};
use crate::args::{Args, Param};
use crate::session::{Placed, Session, Txn};
use crate::transients;
use crate::warp::clamp_between;
use moody_analysis::Analysis;
use moody_model::{Item, ItemId, MARKER_GAP, Op, SourceId, TempoMap, TrackId, Warp, WarpMarker};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// Hits of the items of one group closer than this are one hit, seconds.
pub const SAME_HIT: f64 = 0.010;

/// The other names of the action (see `ActionDef::also`).
pub(crate) const ALSO: &[(&str, &str)] =
    &[("item.quantize_transients", "quantise, tighten, beat detective, groove, timing, snap hits to grid, drum editing")];

pub(crate) fn actions() -> Vec<ActionDef> {
    const PARAMS: &[Param] = &[
        Param::num("strength", "How far each hit goes toward its target, 0 to 100 %; the default is 100", Some(100.0)),
        Param::num("max_shift", "Hits farther than this from their target stay, milliseconds; the default is 50", Some(50.0)),
        Param::num("grid", "The note value of the grid: 4 quarters, 8 eighths, 16 sixteenths (the default)", Some(16.0)),
        Param::text("reference", "A track whose hits are the targets instead of the grid: its name or id", Some(""))
            .labelled("Guide track"),
    ];
    vec![edit("item.quantize_transients", "Quantize transients", TIMELINE, PARAMS, has_items, quantize)]
}

fn has_items(s: &Session) -> bool {
    !s.view().selection.items.is_empty()
}

/// Where each hit goes: the hits, and what they are moved toward.
pub enum Target<'a> {
    /// The lines `beats` apart of each bar of `tempo`.
    Grid { tempo: &'a TempoMap, beats: f64 },
    /// The nearest of these times.
    Hits(&'a [f64]),
}

impl Target<'_> {
    /// What `t` is moved toward.
    pub fn of(&self, t: f64) -> Option<f64> {
        match self {
            Target::Grid { tempo, beats } => {
                let (bar, within) = tempo.bar_at(tempo.beat_at(t));
                let len = tempo.signature_at_bar(bar).bar_beats();
                let beat = tempo.beat_of_bar(bar) + ((within / beats).round() * beats).min(len);
                Some(tempo.secs_at(beat))
            }
            Target::Hits(hits) => hits.iter().copied().min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs())),
        }
    }
}

/// Where each of `hits` goes (in order, as `(from, to)`): toward its target by `strength`
/// (0 to 1), or where it is (`to == from`) when the target is farther than `max_shift`
/// seconds: such a hit is held there by a marker, so that the stretch around the hits
/// that move does not move it either.
pub fn moves(hits: &[f64], target: &Target, strength: f64, max_shift: f64) -> Vec<(f64, f64)> {
    hits.iter()
        .map(|&h| match target.of(h).map(|g| g - h) {
            Some(d) if d.abs() <= max_shift => (h, h + strength * d),
            _ => (h, h),
        })
        .collect()
}

/// The hits of several items heard together as one list: in order, those within
/// `SAME_HIT` of an earlier one left out.
pub fn merged(mut hits: Vec<f64>) -> Vec<f64> {
    hits.sort_by(f64::total_cmp);
    let mut out: Vec<f64> = Vec::with_capacity(hits.len());
    for h in hits {
        if out.last().is_none_or(|last| h - last > SAME_HIT) {
            out.push(h);
        }
    }
    out
}

/// `item`'s warp with the hit heard at each `from` moved to `to` (times on the timeline):
/// a marker there, added where there is none. The edges stay; a move that would stretch
/// too far is held at what is allowed.
pub fn warped(item: &Item, moves: &[(f64, f64)]) -> Warp {
    let offset = item.offset().unwrap_or(0.0);
    let (lo, hi) = (offset, offset + item.len);
    let base = item.warp.pinned(lo, hi);
    let mut warp = base.clone();
    for &(from, to) in moves {
        let (Some(x), Some(y)) = (item.frame_at(from), item.frame_at(to)) else { continue };
        if x <= lo + MARKER_GAP || x >= hi - MARKER_GAP {
            continue;
        }
        // What is heard there now, wherever earlier moves put their markers.
        let y = y.clamp(lo + MARKER_GAP, hi - MARKER_GAP);
        match base.nearest(x, MARKER_GAP) {
            Some(i) => warp.0[i].at = y,
            None => warp.0.push(WarpMarker { at: y, src: base.source(x) }),
        }
    }
    // In the order of the source, each held between its neighbours where a move would
    // stretch too far or pass one.
    warp.0.sort_by(|a, b| a.src.total_cmp(&b.src));
    for i in 1..warp.0.len().saturating_sub(1) {
        let at = warp.0[i].at;
        warp.0[i].at = clamp_between(&warp, i, at);
    }
    warp
}

/// The transients of what `track` plays (C-5), at the items' sensitivities: the pieces of
/// all its lanes that are heard, not the takes muted under them.
pub(crate) fn track_hits(t: &Txn, track: TrackId) -> Result<Vec<f64>, Error> {
    let track = t.project().track(track).ok_or_else(|| Error::Refused("the reference track is gone".into()))?;
    let mut hits = Vec::new();
    for piece in track.played(None) {
        let item = &piece.item;
        let Some(source) = item.source() else { continue };
        let analysis = t.analysis.get(&source).ok_or_else(|| waiting(1))?;
        hits.extend(transients::of_item(analysis, item));
    }
    Ok(merged(hits))
}

fn waiting(n: usize) -> Error {
    Error::Refused(format!("the transients of {n} of the items are still being found"))
}

/// The track `reference` names, by id or by name.
pub(crate) fn named_track(t: &Txn, reference: &str) -> Result<TrackId, Error> {
    let tracks = t.project().tracks_flat();
    let found = tracks
        .iter()
        .find(|(track, _)| track.id.to_string() == reference)
        .or_else(|| tracks.iter().find(|(track, _)| track.props.name.eq_ignore_ascii_case(reference.trim())));
    found.map(|(track, _)| track.id).ok_or_else(|| Error::Refused(format!("there is no track named “{reference}”")))
}

/// The selected items, as the units that are timed together: each item with the
/// counterparts that stand beside it in its edit group, keyed by the selected one.
pub(crate) fn units(t: &Txn, items: Vec<Placed>) -> BTreeMap<ItemId, Vec<Placed>> {
    let mut units: BTreeMap<ItemId, Vec<Placed>> = BTreeMap::new();
    for p in items {
        units.entry(t.leader(p.item.id)).or_default().push(p);
    }
    units
}

/// The hits of all the members of a unit, merged.
pub(crate) fn unit_hits(analysis: &HashMap<SourceId, Arc<Analysis>>, unit: &[Placed]) -> Result<Vec<f64>, Error> {
    let mut hits = Vec::new();
    for p in unit {
        let Some(source) = p.item.source() else { continue };
        let a = analysis.get(&source).ok_or_else(|| waiting(1))?;
        hits.extend(transients::of_item(a, &p.item));
    }
    Ok(merged(hits))
}

/// Puts `warp`, made for `lead`, on every member of `unit`: moved by the difference of
/// their offsets, so each plays its own file through the same timing.
pub(crate) fn apply_to_unit(t: &mut Txn, lead: &Item, unit: &[Placed], warp: &Warp) -> Result<(), Error> {
    let offset = lead.offset().unwrap_or(0.0);
    for p in unit {
        let shift = p.item.offset().unwrap_or(0.0) - offset;
        let mut item = p.item.clone();
        item.warp = if warp.plain() == Some(0.0) && warp.markers().len() <= 2 { Warp::default() } else { warp.shifted(shift) };
        if item != p.item {
            t.apply(Op::SetItem(item))?;
        }
    }
    Ok(())
}

fn quantize(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let strength = a.num("strength");
    let max_shift = a.num("max_shift") / 1000.0;
    let grid = a.num("grid");
    if !(0.0..=100.0).contains(&strength) {
        return Err(Error::Refused("a strength is from 0 to 100 %".into()));
    }
    if max_shift.is_nan() || max_shift <= 0.0 || !(1.0..=128.0).contains(&grid) {
        return Err(Error::Refused("the maximum shift is a time and the grid a note value from 1 to 128".into()));
    }
    let items: Vec<Placed> = t.selected_items().into_iter().filter(|p| p.item.source().is_some() && !p.item.reversed).collect();
    if items.is_empty() {
        return Err(Error::Refused("quantize works on audio items that are not reversed".into()));
    }
    let waiting_for = items.iter().filter(|p| p.item.source().is_some_and(|s| !t.analysis.contains_key(&s))).count();
    if waiting_for > 0 {
        return Err(waiting(waiting_for));
    }
    let reference = a.text("reference").trim().to_string();
    let reference_hits = match reference.is_empty() {
        true => None,
        false => Some(track_hits(t, named_track(t, &reference)?)?),
    };
    let tempo = t.project().props.tempo.clone();
    let target = match &reference_hits {
        Some(hits) => Target::Hits(hits),
        None => Target::Grid { tempo: &tempo, beats: 4.0 / grid },
    };
    let mut moved = 0;
    for (lead, unit) in units(t, items) {
        let Some(lead) = unit.iter().find(|p| p.item.id == lead).or(unit.first()).map(|p| p.item.clone()) else { continue };
        let hits = unit_hits(t.analysis, &unit)?;
        let moves = moves(&hits, &target, strength / 100.0, max_shift);
        let moving = moves.iter().filter(|(from, to)| (to - from).abs() > 1e-7).count();
        moved += moving;
        if moving == 0 {
            continue;
        }
        let warp = warped(&lead, &moves);
        apply_to_unit(t, &lead, &unit, &warp)?;
    }
    match moved {
        0 => Err(Error::Refused("no hit of the selected items is near enough to its target to move".into())),
        _ => Ok(()),
    }
}
