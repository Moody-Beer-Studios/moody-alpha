//! Primitive edits. Every change to a project is one of these, and applying one returns
//! the edit that undoes it. Actions are built from them; they are also what the crash
//! journal will record, which is why they serialise.

use crate::automation::check_automation;
use crate::mix::{check_chain, check_gain, check_output, check_sends};
use crate::{
    AutoOwner, Automation, Content, Error, Item, ItemId, Lane, LaneId, Project, ProjectProps, Source, SourceId, Track, TrackId,
    TrackProps, TrackSlot,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    SetRecordRate(Option<u32>),
    AddSource(Source),
    /// Fails while an item still uses the source.
    RemoveSource(SourceId),
    /// Replaces the source with the same id: where its file is, after a relink or a
    /// collect (S-7, S-8). Its items stay as they are.
    SetSource(Source),
    /// Replaces the settings of the timeline: tempo, sections, arrangements, master, sets,
    /// groups, keys.
    SetProject {
        props: ProjectProps,
    },
    /// Inserts a track with everything in it.
    InsertTrack {
        slot: TrackSlot,
        track: Track,
    },
    /// Removes a track with its items and children.
    RemoveTrack(TrackId),
    SetTrack {
        id: TrackId,
        props: TrackProps,
    },
    InsertItem {
        lane: LaneId,
        item: Item,
    },
    RemoveItem(ItemId),
    /// Replaces the item with the same id, in place.
    SetItem(Item),
    /// Inserts a lane with its items at `index` among the lanes of its track.
    InsertLane {
        track: TrackId,
        index: usize,
        lane: Lane,
    },
    /// Removes a lane with its items. Fails for the last lane of a track.
    RemoveLane(LaneId),
    SetLane {
        id: LaneId,
        name: String,
    },
    /// Moves a lane among the lanes of its track.
    MoveLane {
        id: LaneId,
        index: usize,
    },
    /// Replaces the automation of a track or of the master: its mode and lanes (X-7).
    SetAutomation {
        owner: AutoOwner,
        automation: Automation,
    },
}

impl Op {
    /// Applies the edit and returns its inverse. On error the project is unchanged.
    pub fn apply(self, project: &mut Project) -> Result<Op, Error> {
        match self {
            Op::SetRecordRate(rate) => {
                if rate == Some(0) {
                    return Err(Error::Invalid("the record rate cannot be 0".into()));
                }
                Ok(Op::SetRecordRate(std::mem::replace(&mut project.record_rate, rate)))
            }
            Op::AddSource(source) => {
                if project.source(source.id).is_some() {
                    return Err(Error::Invalid(format!("source {} already exists", source.id)));
                }
                if source.rate == 0 || source.channels == 0 {
                    return Err(Error::Invalid("a source needs a sample rate and at least one channel".into()));
                }
                let id = source.id;
                project.sources.push(source);
                Ok(Op::RemoveSource(id))
            }
            Op::RemoveSource(id) => {
                let index = project.sources.iter().position(|s| s.id == id).ok_or(Error::missing("source", id))?;
                if project.all_tracks().into_iter().flat_map(Track::items).any(|i| i.source() == Some(id)) {
                    return Err(Error::Invalid(format!("source {id} is still used by an item")));
                }
                // Sources are only ever appended, so undoing a removal from the middle would
                // reorder them. Only the last one can go; that is all undo needs.
                if index + 1 != project.sources.len() {
                    return Err(Error::Invalid("only the most recently added source can be removed".into()));
                }
                Ok(Op::AddSource(project.sources.remove(index)))
            }
            Op::SetSource(source) => {
                if source.rate == 0 || source.channels == 0 {
                    return Err(Error::Invalid("a source needs a sample rate and at least one channel".into()));
                }
                let id = source.id;
                let old = project.sources.iter_mut().find(|s| s.id == id).ok_or(Error::missing("source", id))?;
                Ok(Op::SetSource(std::mem::replace(old, source)))
            }
            Op::SetProject { mut props } => {
                crate::section::tidy(&mut props.sections)?;
                check_gain(props.master.gain_db, "master gain")?;
                check_chain(&props.master.fx)?;
                check_output(props.master.output)?;
                check_automation(&props.master.automation)?;
                crate::arrangement::check(&props.arrangements)?;
                crate::visibility::check(&props.sets)?;
                crate::groups::check(&props.groups)?;
                Ok(Op::SetProject { props: std::mem::replace(&mut project.props, props) })
            }
            Op::InsertTrack { slot, track } => {
                if project.track(track.id).is_some() {
                    return Err(Error::Invalid(format!("track {} already exists", track.id)));
                }
                if track.lanes.is_empty() {
                    return Err(Error::Invalid("a track needs at least one lane".into()));
                }
                check_mix(&track)?;
                let id = track.id;
                let mut ids = Vec::new();
                collect_ids(&track, &mut ids);
                let siblings = project.siblings_mut(slot.parent)?;
                if slot.index > siblings.len() {
                    return Err(Error::Invalid(format!("no position {} among {} tracks", slot.index, siblings.len())));
                }
                siblings.insert(slot.index, track);
                // The tracks were not there before, so any loop through them is new.
                let looped = ids.iter().any(|t| project.loops_through(*t));
                if looped {
                    Op::RemoveTrack(id).apply(project)?;
                    return Err(Error::Invalid(LOOP.into()));
                }
                Ok(Op::RemoveTrack(id))
            }
            Op::RemoveTrack(id) => {
                let slot = project.slot_of(id).ok_or(Error::missing("track", id))?;
                let track = project.siblings_mut(slot.parent)?.remove(slot.index);
                Ok(Op::InsertTrack { slot, track })
            }
            Op::SetTrack { id, props } => {
                if !props.gain_db.is_finite() && props.gain_db != f64::NEG_INFINITY {
                    return Err(Error::Invalid("the track gain is not a number".into()));
                }
                if !(-1.0..=1.0).contains(&props.pan) {
                    return Err(Error::Invalid("pan must be between -1 and 1".into()));
                }
                check_chain(&props.fx)?;
                check_sends(id, &props.sends)?;
                check_output(props.output)?;
                // A document that already loops through the track can still be edited.
                let looped = project.loops_through(id);
                let old = std::mem::replace(&mut project.track_mut(id)?.props, props);
                if !looped && project.loops_through(id) {
                    project.track_mut(id)?.props = old;
                    return Err(Error::Invalid(LOOP.into()));
                }
                Ok(Op::SetTrack { id, props: old })
            }
            Op::InsertItem { lane, item } => {
                check_item(project, &item)?;
                if project.item(item.id).is_some() {
                    return Err(Error::Invalid(format!("item {} already exists", item.id)));
                }
                let id = item.id;
                let lane = project.lane_mut(lane)?;
                lane.items.push(item);
                sort(&mut lane.items);
                Ok(Op::RemoveItem(id))
            }
            Op::RemoveItem(id) => {
                let lane = project.item(id).ok_or(Error::missing("item", id))?.lane.id;
                let items = &mut project.lane_mut(lane)?.items;
                let index = items.iter().position(|i| i.id == id).expect("the item was just found in this lane");
                Ok(Op::InsertItem { lane, item: items.remove(index) })
            }
            Op::SetItem(item) => {
                check_item(project, &item)?;
                let lane = project.item(item.id).ok_or(Error::missing("item", item.id))?.lane.id;
                let items = &mut project.lane_mut(lane)?.items;
                let slot = items.iter_mut().find(|i| i.id == item.id).expect("the item was just found in this lane");
                let old = std::mem::replace(slot, item);
                sort(items);
                Ok(Op::SetItem(old))
            }
            Op::InsertLane { track, index, mut lane } => {
                if project.lane(lane.id).is_some() {
                    return Err(Error::Invalid(format!("lane {} already exists", lane.id)));
                }
                for (n, item) in lane.items.iter().enumerate() {
                    check_item(project, item)?;
                    if project.item(item.id).is_some() || lane.items[..n].iter().any(|i| i.id == item.id) {
                        return Err(Error::Invalid(format!("item {} already exists", item.id)));
                    }
                }
                let lanes = &mut project.track_mut(track)?.lanes;
                if index > lanes.len() {
                    return Err(Error::Invalid(format!("a lane goes at a position from 0 to {}", lanes.len())));
                }
                let id = lane.id;
                sort(&mut lane.items);
                lanes.insert(index, lane);
                Ok(Op::RemoveLane(id))
            }
            Op::RemoveLane(id) => {
                let track = project.lane(id).ok_or(Error::missing("lane", id))?.0;
                let (track, index) = (track.id, track.lanes.iter().position(|l| l.id == id).expect("the lane was just found"));
                let found = project.track_mut(track)?;
                if found.lanes.len() == 1 {
                    return Err(Error::Invalid("a track needs at least one lane".into()));
                }
                Ok(Op::InsertLane { track, index, lane: found.lanes.remove(index) })
            }
            Op::SetLane { id, name } => {
                let lane = project.lane_mut(id)?;
                Ok(Op::SetLane { id, name: std::mem::replace(&mut lane.name, name) })
            }
            Op::MoveLane { id, index } => {
                let track = project.lane(id).ok_or(Error::missing("lane", id))?.0.id;
                let lanes = &mut project.track_mut(track)?.lanes;
                let from = lanes.iter().position(|l| l.id == id).expect("the lane was just found");
                if index >= lanes.len() {
                    return Err(Error::Invalid(format!("a lane moves to a position from 0 to {}", lanes.len() - 1)));
                }
                let lane = lanes.remove(from);
                lanes.insert(index, lane);
                Ok(Op::MoveLane { id, index: from })
            }
            Op::SetAutomation { owner, automation } => {
                check_automation(&automation)?;
                let slot = match owner {
                    AutoOwner::Track(id) => &mut project.track_mut(id)?.automation,
                    AutoOwner::Master => &mut project.props.master.automation,
                };
                Ok(Op::SetAutomation { owner, automation: std::mem::replace(slot, automation) })
            }
        }
    }
}

/// Why an edit that would feed a signal back into itself is refused.
const LOOP: &str = "that would route the track's signal back into itself";

/// The fx chains and sends of a track and of its children are well formed.
fn check_mix(track: &Track) -> Result<(), Error> {
    check_gain(track.props.gain_db, "track gain")?;
    check_automation(&track.automation)?;
    check_chain(&track.props.fx)?;
    check_sends(track.id, &track.props.sends)?;
    check_output(track.props.output)?;
    track.children.iter().try_for_each(check_mix)
}

fn collect_ids(track: &Track, out: &mut Vec<TrackId>) {
    out.push(track.id);
    track.children.iter().for_each(|child| collect_ids(child, out));
}

fn sort(items: &mut [Item]) {
    items.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.id.cmp(&b.id)));
}

fn check_item(project: &Project, item: &Item) -> Result<(), Error> {
    // A MIDI item may start before its clip's origin: its offset is negative then.
    let offset = item.source().and(item.offset()).unwrap_or(0.0);
    let numbers = [item.start, item.len, offset, item.fade_in.len, item.fade_out.len];
    let midi = item.midi().map_or(0.0, |m| m.offset);
    if numbers.iter().any(|n| !n.is_finite() || *n < 0.0) || item.len <= 0.0 || !midi.is_finite() {
        return Err(Error::Invalid(format!("item {} has a time that is negative or not a number", item.id)));
    }
    if item.gain_db.is_nan() || item.gain_db == f64::INFINITY {
        return Err(Error::Invalid(format!("item {} has a gain that is not a number", item.id)));
    }
    if item.sensitivity.is_some_and(|s| !(0.0..=1.0).contains(&s)) {
        return Err(Error::Invalid(format!("item {} has a transient sensitivity outside 0 to 1", item.id)));
    }
    if !item.warp.is_valid() {
        return Err(Error::Invalid(format!("the warp markers of item {} do not rise, or stretch it too far", item.id)));
    }
    if !item.gain_line.is_valid() {
        return Err(Error::Invalid(format!("the gain line of item {} is out of order or out of range", item.id)));
    }
    if !item.pitch.is_valid() {
        return Err(Error::Invalid(format!("the pitch edits of item {} are out of order or out of range", item.id)));
    }
    if !(item.warp.is_empty() && item.gain_line.is_empty() && item.pitch.is_empty()) && item.source().is_none() {
        return Err(Error::Invalid(format!("item {} has warp markers, a gain line or pitch edits but no audio", item.id)));
    }
    if item.fade_in.len + item.fade_out.len > item.len + 1e-9 {
        return Err(Error::Invalid(format!("the fades of item {} are longer than the item", item.id)));
    }
    match &item.content {
        Content::Audio { source, .. } if project.source(*source).is_none() => return Err(Error::missing("source", source)),
        Content::Click(pattern) => {
            if let Some(why) = pattern.problem() {
                return Err(Error::Invalid(why));
            }
        }
        Content::Audio { .. } | Content::Midi(_) => {}
    }
    Ok(())
}
