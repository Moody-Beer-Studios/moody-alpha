//! Lanes and choosing among takes (SPEC R-5, C-1 to C-8; DESIGN §7). There is no comp: a
//! choice cuts items and mutes or unmutes them, and a recording lands the same way. The
//! operations are the model's (`moody_model::takes`); here they become actions, each one
//! undo step made of the primitive edits that take the track's lanes from what they were
//! to what the operation left (`Txn::set_lanes`).

use crate::Error;
use crate::actions::{ActionDef, GLOBAL, TIMELINE, always, edit, has_tracks};
use crate::args::{Args, Param};
use crate::session::{Placed, Session, Txn};
use moody_model::takes::Reach;
use moody_model::{Fade, FadeShape, Item, ItemId, Lane, LaneId, Op, SourceId, Track, TrackId};
use std::collections::HashMap;

/// The longest a crossfade at a cut can be made, seconds.
const MAX_FADE: f64 = 10.0;

pub(crate) fn actions() -> Vec<ActionDef> {
    const LANE: &[Param] = &[Param::text("lane", "A lane's id", None)];
    const ACTIVATE: &[Param] = &[
        Param::text("lane", "The lane that is to play", None),
        Param::num("start", "Where the stretch starts, seconds", None),
        Param::num("end", "Where the stretch ends, seconds; after the start", None),
    ];
    const CHOOSE: &[Param] = &[Param::text("item", "An item's id", None)];
    const CUT: &[Param] = &[
        Param::text("left", "The playing piece that ends at the cut", None),
        Param::text("right", "The playing piece that begins at the cut", None),
        Param::num("to", "Where the cut goes, seconds", None),
    ];
    const FADE: &[Param] = &[
        Param::text("left", "The playing piece that ends at the cut", None),
        Param::text("right", "The playing piece that begins at the cut", None),
        Param::num("seconds", "Crossfade length; 0 makes it a hard cut", None),
    ];
    const MOVE_ITEM: &[Param] = &[
        Param::text("item", "An item's id", None),
        Param::text(
            "lane",
            "The lane it goes to, of any track; \"new\" a new lane at the bottom, \"free\" the first lane free where it lands",
            None,
        ),
        Param::num("seconds", "Distance in seconds; negative is earlier", Some(0.0)),
        Param::text("track", "With \"new\" or \"free\": the track that has the lane; empty is the item's own", Some("")),
    ];
    const RENAME: &[Param] = &[Param::text("lane", "A lane's id", None), Param::text("name", "The new name", None)];
    const MOVE: &[Param] = &[Param::text("lane", "A lane's id", None), Param::num("by", "Places to move; negative is up", None)];
    vec![
        edit("lanes.activate", "Play lane over a stretch", TIMELINE, ACTIVATE, always, activate),
        edit("lanes.choose", "Play this take", TIMELINE, CHOOSE, always, choose),
        edit("lanes.move_cut", "Move cut", TIMELINE, CUT, always, move_cut),
        edit("lanes.set_cut_fade", "Set crossfade at cut", TIMELINE, FADE, always, set_cut_fade),
        edit("lanes.clean_up", "Clean up lanes", TIMELINE, &[], has_tracks, clean_up),
        edit("lane.move_item", "Move item to lane", TIMELINE, MOVE_ITEM, always, |t, a| move_item(t, a, false)),
        edit("lane.copy_item", "Copy item to lane", TIMELINE, MOVE_ITEM, always, |t, a| move_item(t, a, true)),
        edit("lane.rename", "Rename lane", TIMELINE, RENAME, always, |t, a| {
            let name = a.text("name").trim().to_string();
            if name.is_empty() {
                return Err(Error::Refused("a lane needs a name".into()));
            }
            let (_, lane) = lane_arg(t, a)?;
            if name == lane.name {
                return Ok(());
            }
            t.apply(Op::SetLane { id: lane.id, name })
        }),
        edit("lane.move", "Move lane", TIMELINE, MOVE, always, move_lane),
        edit("lane.audition", "Hear lane alone", TIMELINE, LANE, always, |t, a| {
            let (_, lane) = lane_arg(t, a)?;
            t.view.audition = if t.view.audition == Some(lane.id) { None } else { Some(lane.id) };
            Ok(())
        }),
        edit("lanes.toggle", "Show or hide lanes", GLOBAL, &[], has_tracks, |t, _| {
            let tracks: Vec<TrackId> = t.view.selection.tracks.iter().copied().filter(|id| with_takes(t, *id)).collect();
            if tracks.is_empty() {
                return Err(Error::Refused("the selected tracks have one lane each".into()));
            }
            show(t, &tracks);
            Ok(())
        }),
        edit("track.toggle_open", "Open or close tracks", GLOBAL, &[], always, toggle_open),
        edit("lanes.toggle_all", "Show or hide all lanes", GLOBAL, &[], any_takes, |t, _| {
            let tracks: Vec<TrackId> =
                t.project().tracks_flat().iter().map(|(track, _)| track.id).filter(|id| with_takes(t, *id)).collect();
            show(t, &tracks);
            Ok(())
        }),
    ]
}

/// `track.toggle_open`: the tracks of the selected items, else the selected tracks, opened
/// or closed: a folder folds or unfolds, a track with takes shows or hides its lanes. When
/// none of them does either, every track's lanes, as `lanes.toggle_all`.
fn toggle_open(t: &mut Txn, _: &Args) -> Result<(), Error> {
    let project = t.project();
    let mut tracks: Vec<TrackId> = Vec::new();
    for (track, _) in project.tracks_flat() {
        if track.items().any(|i| t.view.selection.items.contains(&i.id)) {
            tracks.push(track.id);
        }
    }
    if tracks.is_empty() {
        tracks = t.view.selection.tracks.iter().copied().collect();
    }
    let folders: Vec<TrackId> =
        tracks.iter().copied().filter(|id| t.project().track(*id).is_some_and(|track| !track.children.is_empty())).collect();
    let mut takes: Vec<TrackId> = tracks.iter().copied().filter(|id| with_takes(t, *id)).collect();
    // Nothing selected that opens: every track's lanes, as the key did before it knew more.
    if folders.is_empty() && takes.is_empty() {
        takes = t.project().tracks_flat().iter().map(|(track, _)| track.id).filter(|id| with_takes(t, *id)).collect();
        if takes.is_empty() {
            return Err(Error::Refused("nothing selected is a folder or has takes, and no track has takes".into()));
        }
    }
    for id in folders {
        if !t.view.folded.remove(&id) {
            t.view.folded.insert(id);
        }
    }
    if !takes.is_empty() {
        show(t, &takes);
    }
    Ok(())
}

fn with_takes(t: &Txn, id: TrackId) -> bool {
    t.project().track(id).is_some_and(Track::has_takes)
}

/// Shows the lanes of `tracks`, or hides them when they are all shown already.
fn show(t: &mut Txn, tracks: &[TrackId]) {
    let shown = &mut t.view.takes_shown;
    if tracks.iter().all(|id| shown.contains(id)) {
        shown.retain(|id| !tracks.contains(id));
    } else {
        shown.extend(tracks);
    }
}

/// The lane named by the `lane` argument, with the track it is on.
fn lane_arg(t: &Txn, args: &Args) -> Result<(Track, Lane), Error> {
    let text = args.text("lane");
    let id: LaneId = text.parse().map_err(|_| Error::Refused(format!("\"{text}\" is not a lane id")))?;
    let (track, lane) = t.project().lane(id).ok_or_else(|| Error::Refused(format!("there is no lane {id}")))?;
    Ok((track.clone(), lane.clone()))
}

fn track_arg(t: &Txn, args: &Args) -> Result<Track, Error> {
    let text = args.text("track");
    let id: TrackId = text.parse().map_err(|_| Error::Refused(format!("\"{text}\" is not a track id")))?;
    t.project().track(id).cloned().ok_or_else(|| Error::Refused(format!("there is no track {id}")))
}

/// The item named by the argument `name`, with the id of its track.
fn item_arg(t: &Txn, args: &Args, name: &str) -> Result<(TrackId, Item), Error> {
    let text = args.text(name);
    let id: ItemId = text.parse().map_err(|_| Error::Refused(format!("\"{text}\" is not an item id")))?;
    let found = t.project().item(id).ok_or_else(|| Error::Refused(format!("there is no item {id}")))?;
    Ok((found.track.id, found.item.clone()))
}

/// Runs one of the model's operations on the track `track` and makes what it did the
/// transaction's: the edits that take the lanes from what they were to what it left.
/// `max` is the longest overlap that is a crossfade's (the setting `crossfade_max`).
pub(crate) fn on_track<R>(t: &mut Txn, track: TrackId, max: f64, f: impl FnOnce(&mut Track, &Reach) -> R) -> Result<R, Error> {
    let project = t.project();
    let mut copy = project.track(track).ok_or_else(|| Error::Refused(format!("there is no track {track}")))?.clone();
    let secs: HashMap<SourceId, f64> = project.sources.iter().map(|s| (s.id, s.secs())).collect();
    let tempo = project.props.tempo.clone();
    let look = |item: &Item| item.source().and_then(|id| secs.get(&id)).copied().unwrap_or(0.0);
    let out = f(&mut copy, &Reach { secs: &look, tempo: &tempo, overhang: max.max(0.0) });
    t.set_lanes(track, copy.lanes)?;
    Ok(out)
}

/// Puts a new item on `track` as a recording lands (R-5): on the first lane free where it
/// lies, playing; what played there is cut at its ends and muted. An overlap of at most
/// `crossfade_max` with a neighbour is left: a crossfade. For what is not an action of the
/// session's own (a file dropped on a track), inside the caller's transaction.
pub fn land(t: &mut Txn, track: TrackId, item: Item) -> Result<(), Error> {
    let max = t.view.crossfade_max;
    on_track(t, track, max, |track, reach| _ = track.land(item, reach))
}

/// The swipe (C-2): from `start` to `end` the track plays `lane`, wherever the lane has
/// something. What played there is cut and muted, every lane is cut at the stretch's
/// ends, and cuts that say nothing heal (C-8).
fn activate(t: &mut Txn, args: &Args) -> Result<(), Error> {
    let (track, lane) = lane_arg(t, args)?;
    let (start, end) = (args.num("start").max(0.0), args.num("end"));
    if !(end - start).is_finite() || end <= start {
        return Err(Error::Refused("a stretch runs from a time to a later one".into()));
    }
    let max = t.view.crossfade_max;
    on_track(t, track.id, max, |track, reach| _ = track.activate(lane.id, start, end, true, true, reach))
}

/// The click (C-2): the piece plays over its own length, and nothing on its lane is cut.
/// On a piece that plays already it is glued to the pieces beside it that play and carry
/// on.
fn choose(t: &mut Txn, args: &Args) -> Result<(), Error> {
    let (track, item) = item_arg(t, args, "item")?;
    let max = t.view.crossfade_max;
    on_track(t, track, max, |track, reach| match item.mute {
        true => track.choose(item.id, reach),
        false => _ = track.glue_around(item.id, reach),
    })
}

/// The two playing pieces of a cut, which are on one track and meet.
fn cut_arg(t: &Txn, args: &Args) -> Result<(TrackId, ItemId, ItemId), Error> {
    let ((track, left), (other, right)) = (item_arg(t, args, "left")?, item_arg(t, args, "right")?);
    let found = t.project().track(track).expect("the item is on it");
    if track != other || !found.cuts().iter().any(|c| c.left == left.id && c.right == right.id) {
        return Err(Error::Refused("those two pieces do not meet at a cut".into()));
    }
    Ok((track, left.id, right.id))
}

/// Moves a cut (C-3): both pieces are trimmed, as far as both recordings reach, and the
/// muted pieces cut at the same place follow. No audio moves.
fn move_cut(t: &mut Txn, args: &Args) -> Result<(), Error> {
    let (track, left, right) = cut_arg(t, args)?;
    let to = args.num("to");
    if !to.is_finite() {
        return Err(Error::Refused("a cut goes to a time".into()));
    }
    let max = t.view.crossfade_max;
    on_track(t, track, max, |track, reach| track.move_cut(left, right, to, reach))
}

/// The crossfade at a cut (C-4): both pieces reach half its length past the cut.
fn set_cut_fade(t: &mut Txn, args: &Args) -> Result<(), Error> {
    let (track, left, right) = cut_arg(t, args)?;
    let len = args.num("seconds");
    if !(0.0..=MAX_FADE).contains(&len) {
        return Err(Error::Refused(format!("a crossfade is from 0 to {MAX_FADE} seconds long")));
    }
    let max = t.view.crossfade_max;
    on_track(t, track, max, |track, reach| track.set_cut_fade(left, right, len, reach))
}

/// Deletes what does not play on the selected tracks and moves what plays up to as few
/// lanes as it fits on (C-5).
fn clean_up(t: &mut Txn, _: &Args) -> Result<(), Error> {
    let tracks: Vec<TrackId> = t.view.selection.tracks.iter().copied().filter(|id| t.project().track(*id).is_some()).collect();
    let untidy = |id: &TrackId| t.project().track(*id).is_some_and(|track| track.has_takes() || track.items().any(|i| i.mute));
    if !tracks.iter().any(untidy) {
        return Err(Error::Refused("the selected tracks have nothing to clean up".into()));
    }
    for track in tracks {
        on_track(t, track, 0.0, |track, _| track.clean_up())?;
        if t.view.audition.is_some_and(|lane| t.project().lane(lane).is_none()) {
            t.view.audition = None;
        }
    }
    Ok(())
}

/// A fade shape by name; `None` for an empty name.
pub(crate) fn fade_shape(name: &str) -> Result<Option<FadeShape>, Error> {
    match name {
        "" => Ok(None),
        other => FadeShape::from_name(other).map(Some).ok_or_else(|| {
            let names: Vec<String> = FadeShape::ALL.iter().map(|s| format!("\"{}\"", s.name())).collect();
            Error::Refused(format!("a fade is one of {}, not \"{other}\"", names.join(", ")))
        }),
    }
}

/// The `bend` argument of a fade action, clamped to -1 to 1; `None` when it is absent.
/// Absence is the default of NaN, which a given argument can never be (they are finite).
pub(crate) fn fade_bend(args: &Args) -> Option<f64> {
    let bend = args.num("bend");
    (!bend.is_nan()).then(|| bend.clamp(-1.0, 1.0))
}

/// `fade` made `len` long. It keeps its shape and bend unless `shape` names one or `bend`
/// gives one; a fade that had no length takes the default shape of item fades and no
/// bend, which is how new ones come by it while crossfades stay equal-power and what
/// files stored is left alone.
pub(crate) fn fade_of(fade: Fade, len: f64, shape: Option<FadeShape>, bend: Option<f64>) -> Fade {
    let had = fade.len > 0.0;
    let (kept, bent) = if had { (fade.shape, fade.bend) } else { (FadeShape::ITEM, 0.0) };
    Fade { len, shape: shape.unwrap_or(kept), bend: bend.unwrap_or(bent) }
}

/// The lane an item goes to by the `lane` argument, and the track that has it. `"new"`
/// makes a lane at the bottom of the `track` argument's track, or of `own` when there is
/// none; `"free"` is the first lane of that track with nothing between `start` and `end`,
/// where the item will lie, and a new one if none is: where a recording lands (R-5).
fn target_lane(t: &mut Txn, args: &Args, own: TrackId, (start, end): (f64, f64)) -> Result<(TrackId, LaneId), Error> {
    let lane = args.text("lane");
    if lane == "new" || lane == "free" {
        let track = match args.text("track") {
            "" => own,
            _ => track_arg(t, args)?.id,
        };
        return Ok((track, if lane == "new" { new_lane(t, track)? } else { free_lane(t, track, start, end)? }));
    }
    let to: LaneId = lane.parse().map_err(|_| Error::Refused(format!("\"{lane}\" is not a lane id")))?;
    let (track, _) = t.project().lane(to).ok_or_else(|| Error::Refused(format!("there is no lane {to}")))?;
    Ok((track.id, to))
}

/// Moves one item to another lane, of its track or another, and by `seconds` in time; or,
/// with `copy`, puts a copy of it there, which is selected. It stays what it was: a
/// piece that plays, plays where it lands, and what played there is cut at its ends and
/// muted, as under a recording; a muted piece changes nothing that is heard. A lane it
/// leaves empty goes. `"new"` as the lane puts it on a lane of its own, added below the
/// others.
///
/// When the item is one of several selected, those of its track go with it as one block
/// (DESIGN §7): as far in time, and each as many lanes below or above the lane it goes to
/// as it was below or above its own, on new lanes where the track has too few below, and
/// on the first lane free where it lies when there are too few above.
fn move_item(t: &mut Txn, args: &Args, copy: bool) -> Result<(), Error> {
    let (track, item) = item_arg(t, args, "item")?;
    let from = t.project().item(item.id).expect("it was just found").lane.id;
    let chosen = &t.view.selection.items;
    let along = |p: &Placed| p.track == track && p.item.id != item.id && chosen.contains(&p.item.id);
    let with: Vec<Placed> = match chosen.contains(&item.id) {
        true => t.items().into_iter().filter(along).collect(),
        false => Vec::new(),
    };
    let earliest = with.iter().map(|p| p.item.start).fold(item.start, f64::min);
    let by = args.num("seconds").max(-earliest);
    if !by.is_finite() {
        return Err(Error::Refused("a move is a number of seconds".into()));
    }
    let (target, to) = target_lane(t, args, track, (item.start + by, item.end() + by))?;
    if !copy && to == from && by == 0.0 {
        return Ok(());
    }
    // Where each goes: the item first, so that the lanes the others need come under its own.
    let index = |t: &Txn, track: TrackId, lane: LaneId| {
        t.project().track(track).and_then(|found| found.lanes.iter().position(|l| l.id == lane)).unwrap_or(0) as i64
    };
    let (own, base) = (index(t, track, from), index(t, target, to));
    let mut going = vec![(item.clone(), from, Some(to))];
    for p in with {
        let place = base + index(t, track, p.lane) - own;
        while t.project().track(target).is_some_and(|found| found.lanes.len() as i64 <= place) {
            new_lane(t, target)?;
        }
        let lanes = &t.project().track(target).expect("its lanes were just counted").lanes;
        going.push((p.item, p.lane, (place >= 0).then(|| lanes[place as usize].id)));
    }
    // Those with no lane above to go to find room once the others lie where they go.
    going.sort_by_key(|(_, _, to)| to.is_none());
    if copy {
        t.view.selection.items.clear();
    }
    let mut landed = Vec::new();
    for (item, from, to) in going {
        let mut moved = Item { start: item.start + by, ..item.clone() };
        let to = match to {
            Some(lane) => lane,
            None => {
                if !copy {
                    t.apply(Op::RemoveItem(item.id))?;
                }
                let lane = free_lane(t, target, moved.start, moved.end())?;
                if !copy {
                    t.apply(Op::InsertItem { lane: from, item: item.clone() })?;
                }
                lane
            }
        };
        if copy {
            moved.id = ItemId::new();
            t.view.selection.items.insert(moved.id);
            t.apply(Op::InsertItem { lane: to, item: moved.clone() })?;
        } else if to == from {
            t.apply(Op::SetItem(moved.clone()))?;
        } else {
            t.apply(Op::RemoveItem(item.id))?;
            t.apply(Op::InsertItem { lane: to, item: moved.clone() })?;
        }
        landed.push((moved.id, moved.mute));
    }
    // What went together leaves each other alone.
    let ids: Vec<ItemId> = landed.iter().map(|(id, _)| *id).collect();
    let max = t.view.crossfade_max;
    for (id, _) in landed.iter().filter(|(_, mute)| !mute) {
        on_track(t, target, max, |track, reach| track.play_here(*id, &ids, reach))?;
    }
    Ok(())
}

fn move_lane(t: &mut Txn, args: &Args) -> Result<(), Error> {
    let (track, lane) = lane_arg(t, args)?;
    let from = track.lanes.iter().position(|l| l.id == lane.id).expect("the lane is on its track");
    let to = (from as i64 + args.num("by").round() as i64).clamp(0, track.lanes.len() as i64 - 1) as usize;
    if to == from {
        return Ok(());
    }
    t.apply(Op::MoveLane { id: lane.id, index: to })
}

/// The first lane of `track` with nothing between `a` and `b`, or a new one at the bottom.
pub(crate) fn free_lane(t: &mut Txn, track: TrackId, a: f64, b: f64) -> Result<LaneId, Error> {
    const NEAR: f64 = 1e-6;
    let found = t.project().track(track).ok_or_else(|| Error::Refused(format!("there is no track {track}")))?;
    let free = |l: &&Lane| !l.items.iter().any(|i| i.start < b - NEAR && i.end() > a + NEAR);
    match found.lanes.iter().find(free) {
        Some(lane) => Ok(lane.id),
        None => new_lane(t, track),
    }
}

/// A new, empty lane at the bottom of `track`, named after its place.
fn new_lane(t: &mut Txn, track: TrackId) -> Result<LaneId, Error> {
    let found = t.project().track(track).ok_or_else(|| Error::Refused(format!("there is no track {track}")))?;
    let mut n = found.lanes.len() + 1;
    while found.lanes.iter().any(|l| l.name == format!("Take {n}")) {
        n += 1;
    }
    let lane = Lane { colour: Some(found.free_colour()), ..Lane::new(format!("Take {n}")) };
    let id = lane.id;
    t.apply(Op::InsertLane { track, index: found.lanes.len(), lane })?;
    Ok(id)
}

/// Whether the session has a track with more than one lane.
fn any_takes(s: &Session) -> bool {
    s.project().tracks_flat().iter().any(|(t, _)| t.has_takes())
}
