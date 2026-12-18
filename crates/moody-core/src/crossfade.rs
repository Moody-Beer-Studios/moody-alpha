//! Crossfades (SPEC D-3). A crossfade is not an object in the document: it is the overlap
//! of two items that play, in which the engine fades the earlier item out and the later
//! one in (`Track::played`). These actions edit overlaps on a lane; `settle` keeps an
//! overlap made by a trim to a length worth having, and `settle_move` lands an item that
//! was moved over something that plays.

use crate::Error;
use crate::actions::{ActionDef, TIMELINE, always, edit, source_secs};
use crate::args::{Args, Param};
use crate::session::{Session, Txn};
use crate::takes::fade_shape;
use moody_model::{Content, Crossfade, FadeShape, Item, ItemId, LaneId, MIN_ITEM_LEN, OVERLAP_MIN, Op};

/// The longest overlap that a move or trim makes on its own, seconds: the setting
/// `crossfade_max`, which the window passes in, has this default.
pub const CROSSFADE_MAX: f64 = 0.05;

/// Items further apart than this are not "near" for `item.crossfade`, seconds.
const NEAR_GAP: f64 = 1.0;

/// Taken by every action that can make an overlap. Negative leaves overlaps as they are.
pub(crate) const MAX_PARAM: Param = Param::num(
    "crossfade_max",
    "The longest overlap the edit may leave on its own, seconds; the item underneath is cut back to it. Negative leaves overlaps alone",
    Some(CROSSFADE_MAX),
);

pub(crate) fn actions() -> Vec<ActionDef> {
    const LENGTH: &[Param] = &[Param::num("seconds", "Crossfade length; 0 takes the crossfade out", None)];
    const SHAPE: &[Param] = &[Param::text("shape", "\"equal_power\", \"linear\" or \"logarithmic\"", None)];
    const SET: &[Param] = &[
        Param::text("earlier", "The item that fades out", None),
        Param::num("start", "Where the crossfade begins: the start of the later item, seconds", None),
        Param::num("end", "Where the crossfade ends: the end of the earlier item, seconds", None),
    ];
    const MAKE: &[Param] = &[MAX_PARAM];
    vec![
        edit("crossfade.set_length", "Set crossfade length", TIMELINE, LENGTH, has_items, |t, a| {
            let len = a.num("seconds");
            if !len.is_finite() || len < 0.0 {
                return Err(Error::Refused("a crossfade has a length of 0 or more".into()));
            }
            let pairs = selected_pairs(t);
            if pairs.is_empty() {
                return Err(Error::Refused("select two items that overlap".into()));
            }
            for x in &pairs {
                let centre = (x.start + x.end) * 0.5;
                set_region(t, x, centre - len * 0.5, centre + len * 0.5)?;
            }
            Ok(())
        }),
        edit("crossfade.set_shape", "Set crossfade shape", TIMELINE, SHAPE, has_items, |t, a| {
            let shape = fade_shape(a.text("shape"))?.ok_or_else(|| Error::Refused("a crossfade needs a shape".into()))?;
            let pairs = selected_pairs(t);
            if pairs.is_empty() {
                return Err(Error::Refused("select two items that overlap".into()));
            }
            for x in pairs {
                let (mut earlier, mut later) = (item(t, x.earlier), item(t, x.later));
                earlier.fade_out.shape = shape;
                later.fade_in.shape = shape;
                t.apply(Op::SetItem(earlier))?;
                t.apply(Op::SetItem(later))?;
            }
            Ok(())
        }),
        edit("crossfade.set", "Move crossfade", TIMELINE, SET, always, |t, a| {
            let text = a.text("earlier");
            let earlier: ItemId = text.parse().map_err(|_| Error::Refused(format!("\"{text}\" is not an item id")))?;
            let found = t.project().item(earlier).ok_or_else(|| Error::Refused("there is no such item".into()))?;
            let x = found.lane.crossfades().into_iter().find(|x| x.earlier == earlier);
            let x = x.ok_or_else(|| Error::Refused("that item has no crossfade after it".into()))?;
            set_region(t, &x, a.num("start"), a.num("end"))
        }),
        edit("item.crossfade", "Crossfade selected items", TIMELINE, MAKE, has_two, make),
    ]
}

fn has_items(s: &Session) -> bool {
    !s.view().selection.items.is_empty()
}

fn has_two(s: &Session) -> bool {
    s.view().selection.items.len() >= 2
}

fn item(t: &Txn, id: ItemId) -> Item {
    t.project().item(id).expect("a crossfade names items that exist").item.clone()
}

/// The crossfades whose two items are both selected.
fn selected_pairs(t: &Txn) -> Vec<Crossfade> {
    let mut lanes: Vec<LaneId> = Vec::new();
    let selected = t.selected_items();
    for p in &selected {
        if !lanes.contains(&p.lane) {
            lanes.push(p.lane);
        }
    }
    // With the counterparts in an edit group (`groups.rs`).
    let chosen: std::collections::BTreeSet<ItemId> = selected.iter().map(|p| p.item.id).collect();
    let mut out = Vec::new();
    for lane in lanes {
        let Some((_, lane)) = t.project().lane(lane) else { continue };
        out.extend(lane.crossfades().into_iter().filter(|x| chosen.contains(&x.earlier) && chosen.contains(&x.later)));
    }
    // And where two selected pieces that play on different lanes of a track overlap: the
    // crossfade at a cut (DESIGN §7).
    let mut tracks: Vec<moody_model::TrackId> = selected.iter().map(|p| p.track).collect();
    tracks.dedup();
    for track in tracks.iter().filter_map(|id| t.project().track(*id)) {
        let both = |c: &moody_model::Cut| c.fade > OVERLAP_MIN && chosen.contains(&c.left) && chosen.contains(&c.right);
        for cut in track.cuts().into_iter().filter(both) {
            if !out.iter().any(|x| x.earlier == cut.left && x.later == cut.right) {
                let (start, end) = (cut.at - cut.fade / 2.0, cut.at + cut.fade / 2.0);
                out.push(Crossfade { earlier: cut.left, later: cut.right, start, end });
            }
        }
    }
    out
}

/// Trims the later item's start to `start` and the earlier item's end to `end`, as far as
/// their sources allow: the audio stays where it is and the crossfade moves or changes
/// length. Fades beyond what is left of an item are shortened.
pub(crate) fn set_region(t: &mut Txn, x: &Crossfade, start: f64, end: f64) -> Result<(), Error> {
    if !(start.is_finite() && end.is_finite()) {
        return Err(Error::Refused("a crossfade runs between two times".into()));
    }
    let (earlier, later) = (item(t, x.earlier), item(t, x.later));
    let earlier_new = earlier.trimmed(source_secs(t, &earlier), earlier.start, end);
    let later_new = later.trimmed(source_secs(t, &later), start, later.end());
    for new in [earlier_new, later_new] {
        t.apply(Op::SetItem(new))?;
    }
    Ok(())
}

/// Extends two selected items that touch, or lie near one another, towards each other to
/// a crossfade of `crossfade_max` centred between them, as far as their sources reach.
fn make(t: &mut Txn, args: &Args) -> Result<(), Error> {
    let max = args.num("crossfade_max");
    if max <= OVERLAP_MIN {
        return Err(Error::Refused("the crossfade length is 0".into()));
    }
    let selected = t.selected_items();
    let mut lanes: Vec<LaneId> = Vec::new();
    for p in &selected {
        if !lanes.contains(&p.lane) {
            lanes.push(p.lane);
        }
    }
    let mut made = 0;
    for lane in lanes {
        let mut items: Vec<Item> = selected.iter().filter(|p| p.lane == lane).map(|p| p.item.clone()).collect();
        items.retain(|i| matches!(i.content, Content::Audio { .. }));
        items.sort_by(|a, b| a.start.total_cmp(&b.start));
        for pair in items.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            let gap = b.start - a.end();
            if gap > NEAR_GAP || b.end() <= a.end() + OVERLAP_MIN {
                continue;
            }
            let centre = a.end() + gap * 0.5;
            let (a_src, b_src) = (source_secs(t, a), source_secs(t, b));
            // Each side reaches as far as its source allows; if one falls short the
            // other goes further, so that the overlap is as long as it can be.
            let mut end = a.trimmed(a_src, a.start, centre + max * 0.5).end();
            let mut start = b.trimmed(b_src, centre - max * 0.5, b.end()).start;
            if end - start < max - OVERLAP_MIN {
                start = b.trimmed(b_src, end - max, b.end()).start;
                end = a.trimmed(a_src, a.start, start + max).end();
            }
            if end - start <= OVERLAP_MIN {
                continue;
            }
            t.apply(Op::SetItem(a.trimmed(a_src, a.start, end)))?;
            t.apply(Op::SetItem(b.trimmed(b_src, start, b.end())))?;
            equal_power(t, a.id, b.id)?;
            made += 1;
        }
    }
    match made {
        0 => Err(Error::Refused("select two audio items on one lane that touch or are near each other".into())),
        _ => Ok(()),
    }
}

/// Makes the crossfade of `earlier` and `later` equal-power: a crossfade made by an edit
/// is, whatever shape the fades of the two items had before they met.
pub(crate) fn equal_power(t: &mut Txn, earlier: ItemId, later: ItemId) -> Result<(), Error> {
    for (id, out) in [(earlier, true), (later, false)] {
        let Some(found) = t.project().item(id) else { continue };
        let mut item = found.item.clone();
        let fade = if out { &mut item.fade_out } else { &mut item.fade_in };
        if fade.shape != FadeShape::EqualPower {
            fade.shape = FadeShape::EqualPower;
            t.apply(Op::SetItem(item))?;
        }
    }
    Ok(())
}

/// After a move or a copy: an item of `moved` that plays and now lies over something else
/// that plays, by more than it did before (`before` is where the item was on its track,
/// or none), lands there as a recording does (DESIGN §7): up to `max` the overlap is a
/// crossfade, equal-power; beyond it the item goes to the first lane free there when its
/// own is not, and what it covers is cut at its ends and muted, not trimmed away. The
/// items moved together leave each other alone. A negative `max` leaves everything as it
/// is. All inside the caller's transaction, so that it is one undo step.
pub(crate) fn settle_move(t: &mut Txn, moved: &[(ItemId, Option<(f64, f64)>)], max: f64) -> Result<(), Error> {
    if max < 0.0 {
        return Ok(());
    }
    let ids: Vec<ItemId> = moved.iter().map(|(id, _)| *id).collect();
    let plays = |i: &Item| !i.mute && !matches!(i.content, Content::Click(_));
    for (id, before) in moved {
        let Some(found) = t.project().item(*id) else { continue };
        let (track, item) = (found.track.id, found.item.clone());
        if !plays(&item) {
            continue;
        }
        let grew = |other: &Item| {
            let over = item.end().min(other.end()) - item.start.max(other.start);
            let was = before.map_or(0.0, |(s, e)| (e.min(other.end()) - s.max(other.start)).max(0.0));
            over > OVERLAP_MIN && over > was + OVERLAP_MIN
        };
        let met: Vec<ItemId> =
            found.track.items().filter(|o| !ids.contains(&o.id) && plays(o) && grew(o)).map(|o| o.id).collect();
        if met.is_empty() {
            continue;
        }
        crate::takes::on_track(t, track, max, |track, reach| track.land_again(*id, &ids, reach))?;
        // What it still overlaps of those is a crossfade this edit made.
        let Some(now) = t.project().item(*id).map(|found| found.item.clone()) else { continue };
        for other in met {
            let Some(other) = t.project().item(other).map(|found| found.item.clone()) else { continue };
            let both_audio = now.source().is_some() && other.source().is_some();
            if !plays(&other) || !both_audio || now.end().min(other.end()) - now.start.max(other.start) <= OVERLAP_MIN {
                continue;
            }
            let (first, second) = if now.start > other.start { (other.id, now.id) } else { (now.id, other.id) };
            equal_power(t, first, second)?;
        }
    }
    Ok(())
}

/// After a trim: where the items in `moved` now overlap a neighbour on their
/// lane by more than `max`, and by more than they did before (`before` is where the item
/// was on the same lane, or none), the neighbour is cut back so that the overlap is `max`.
/// The item that was trimmed wins, which is rule 2 of DESIGN §8: an edge dragged over
/// another item is a crossfade of a usable length, not of the whole overlap. An item
/// lying wholly over or under another is left as it is, with nothing cut: the overlap is
/// not an edge. All inside the caller's transaction, so that it is one undo step.
pub(crate) fn settle(t: &mut Txn, moved: &[(ItemId, Option<(f64, f64)>)], max: f64) -> Result<(), Error> {
    if max < 0.0 {
        return Ok(());
    }
    let ids: Vec<ItemId> = moved.iter().map(|(id, _)| *id).collect();
    for (id, before) in moved {
        let Some(found) = t.project().item(*id) else { continue };
        let item = found.item.clone();
        if !matches!(item.content, Content::Audio { .. }) {
            continue;
        }
        let others: Vec<Item> = found
            .lane
            .items
            .iter()
            .filter(|o| !ids.contains(&o.id) && matches!(o.content, Content::Audio { .. }))
            .cloned()
            .collect();
        for other in others {
            let over = item.end().min(other.end()) - item.start.max(other.start);
            let was = before.map_or(0.0, |(s, e)| (e.min(other.end()) - s.max(other.start)).max(0.0));
            let covers = |a: &Item, b: &Item| a.start <= b.start + OVERLAP_MIN && a.end() >= b.end() - OVERLAP_MIN;
            if over <= OVERLAP_MIN || over <= was + OVERLAP_MIN || covers(&item, &other) || covers(&other, &item) {
                continue;
            }
            let later = item.start > other.start;
            if over > max + OVERLAP_MIN {
                let src = source_secs(t, &other);
                let cut = match later {
                    true => other.trimmed(src, other.start, item.start + max),
                    false => other.trimmed(src, item.end() - max, other.end()),
                };
                if cut.len >= MIN_ITEM_LEN && cut != other {
                    t.apply(Op::SetItem(cut))?;
                }
            }
            let (first, second) = if later { (other.id, item.id) } else { (item.id, other.id) };
            equal_power(t, first, second)?;
        }
    }
    Ok(())
}
