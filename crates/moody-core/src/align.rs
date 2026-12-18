//! Align timing to a track (O-7, DESIGN §16): a deterministic transient match, needing no
//! model. The selected items are moved by the one offset that lines up the most of their
//! hits with those of a reference track (a DI with its mic, a late overdub with the
//! guide), then, unless told not to, each hit still off its partner by no more than a
//! maximum is pulled onto it with a warp marker, as quantize does toward a reference track.
//! One undo step; in an edit group the members move and warp as one.

use crate::Error;
use crate::actions::{ActionDef, TIMELINE, edit};
use crate::args::{Args, Param};
use crate::quantize::{Target, apply_to_unit, moves, named_track, track_hits, unit_hits, units, warped};
use crate::session::{Placed, Session, Txn};
use moody_model::{Item, Op};

/// Two hits closer than this, seconds, are the same hit heard twice.
pub const MATCH: f64 = 0.003;

/// The other names of the action (see `ActionDef::also`).
pub(crate) const ALSO: &[(&str, &str)] = &[(
    "item.align_to_track",
    "align timing, sync, line up, phase align, match timing, tighten to guide, auto align, di, overdub",
)];

pub(crate) fn actions() -> Vec<ActionDef> {
    const PARAMS: &[Param] = &[
        Param::text("reference", "The track whose timing the items follow, such as the drums: its name or id", None)
            .labelled("Guide track"),
        Param::num(
            "search",
            "First the items move as a whole to where most of their hits meet the guide's: \
             this far earlier or later at most, in ms",
            Some(500.0),
        )
        .labelled("Move up to"),
        Param::flag(
            "local",
            "Then each hit that is still a little off is pulled onto the guide's with a warp marker, \
             stretching the audio slightly. With no, the items are only moved",
            Some(true),
        )
        .labelled("Pull each hit"),
        Param::num(
            "max_shift",
            "A hit farther than this from the guide's, in ms, is left where it is, so a note the guide does not \
             play is not pulled onto one it does",
            Some(20.0),
        )
        .labelled("Pull at most"),
    ];
    vec![edit("item.align_to_track", "Align timing to track", TIMELINE, PARAMS, has_items, align)]
}

fn has_items(s: &Session) -> bool {
    !s.view().selection.items.is_empty()
}

/// The nearest of the sorted `refs` to `t`.
fn nearest(refs: &[f64], t: f64) -> Option<f64> {
    let i = refs.partition_point(|r| *r < t);
    [i.checked_sub(1), Some(i)]
        .into_iter()
        .flatten()
        .filter_map(|i| refs.get(i).copied())
        .min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()))
}

/// The offset (seconds, to add to `hits`) that lines up the most of `hits` with `refs`
/// (both sorted), within `search` either way: the one most hits agree on within `MATCH`
/// (fewest misses, then the smallest error, then the smallest move), refined to the
/// median of what is left between the pairs. None when no hit has a partner.
pub fn offset(hits: &[f64], refs: &[f64], search: f64) -> Option<f64> {
    let score = |d: f64| {
        let errors: Vec<f64> =
            hits.iter().filter_map(|h| nearest(refs, h + d).map(|r| r - (h + d))).filter(|e| e.abs() <= MATCH).collect();
        (errors.len(), errors.iter().map(|e| e.abs()).sum::<f64>(), errors)
    };
    let mut best: Option<(usize, f64, f64, Vec<f64>)> = None;
    for h in hits {
        for r in refs.iter().filter(|r| (*r - h).abs() <= search) {
            let d = r - h;
            let (n, err, errors) = score(d);
            let better = match &best {
                None => true,
                Some((bn, berr, bd, _)) => (n, -err, -d.abs()) > (*bn, -*berr, -bd.abs()),
            };
            if better {
                best = Some((n, err, d, errors));
            }
        }
    }
    let (n, _, d, mut errors) = best?;
    if n == 0 {
        return None;
    }
    errors.sort_by(f64::total_cmp);
    Some(d + errors[errors.len() / 2])
}

fn align(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (search, max_shift) = (a.num("search") / 1000.0, a.num("max_shift") / 1000.0);
    if search.is_nan() || search <= 0.0 || max_shift.is_nan() || max_shift < 0.0 {
        return Err(Error::Refused("the search and the maximum shift are times in milliseconds".into()));
    }
    let reference = named_track(t, a.text("reference").trim())?;
    let items: Vec<Placed> = t.selected_items().into_iter().filter(|p| p.item.source().is_some() && !p.item.reversed).collect();
    if items.is_empty() {
        return Err(Error::Refused("aligning works on audio items that are not reversed".into()));
    }
    if items.iter().any(|p| p.track == reference) {
        return Err(Error::Refused("an item is not aligned to its own track: choose another as the reference".into()));
    }
    let refs = track_hits(t, reference)?;
    let name = t.project().track(reference).map(|r| r.props.name.clone()).unwrap_or_default();
    for (lead, unit) in units(t, items) {
        let Some(lead) = unit.iter().find(|p| p.item.id == lead).or(unit.first()).map(|p| p.item.clone()) else { continue };
        let hits = unit_hits(t.analysis, &unit)?;
        if hits.is_empty() {
            return Err(Error::Refused("the selected items have no hits to line up".into()));
        }
        let d = offset(&hits, &refs, search)
            .ok_or_else(|| Error::Refused(format!("nothing in “{name}” lines up with the selected items")))?;
        if lead.start + d < 0.0 {
            return Err(Error::Refused("lining it up would move the item before the start of the song".into()));
        }
        let moved: Vec<Placed> =
            unit.iter().map(|p| Placed { item: Item { start: p.item.start + d, ..p.item.clone() }, ..p.clone() }).collect();
        let lead_moved = Item { start: lead.start + d, ..lead.clone() };
        let pulls = match a.flag("local") && max_shift > 0.0 {
            true => {
                let shifted: Vec<f64> = hits.iter().map(|h| h + d).collect();
                moves(&shifted, &Target::Hits(&refs), 1.0, max_shift)
            }
            false => Vec::new(),
        };
        // The move first, as one edit per member, then the markers on what was moved.
        for p in &moved {
            t.apply(Op::SetItem(p.item.clone()))?;
        }
        if pulls.iter().any(|(from, to)| (to - from).abs() > 1e-7) {
            let warp = warped(&lead_moved, &pulls);
            apply_to_unit(t, &lead_moved, &moved, &warp)?;
        }
    }
    Ok(())
}
