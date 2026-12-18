//! Tracks: adding, naming, moving into and out of folders, mixing, arming.

use super::*;

/// The top of a track's fader, decibels.
const TRACK_GAIN_TOP: f64 = 12.0;

pub(super) fn actions() -> Vec<ActionDef> {
    vec![
        edit("track.add", "Add track", GLOBAL, TRACK_NAME, always, add_track),
        edit("track.delete", "Delete tracks", GLOBAL, &[], has_tracks, |t, _| {
            for id in t.view.selection.tracks.clone() {
                // A selected child goes with its selected parent.
                if t.project().track(id).is_some() {
                    t.apply(Op::RemoveTrack(id))?;
                }
            }
            // A send to a track that is gone goes with it; undo brings both back.
            let tracks: Vec<Track> = t.project().tracks_flat().into_iter().map(|(track, _)| track.clone()).collect();
            for track in tracks {
                let sends: Vec<_> = track.props.sends.iter().filter(|s| t.project().track(s.to).is_some()).cloned().collect();
                // A Drum machine's pad whose own track is gone plays in its kit again.
                let mut fx = track.props.fx.clone();
                for pad in fx.iter_mut().flat_map(|f| f.pads.iter_mut()) {
                    pad.out = pad.out.filter(|id| t.project().track(*id).is_some());
                }
                if sends != track.props.sends || fx != track.props.fx {
                    t.apply(Op::SetTrack { id: track.id, props: TrackProps { sends, fx, ..track.props } })?;
                }
            }
            // So do they from the visibility sets.
            crate::visibility::forget_gone(t)
        }),
        edit("track.rename", "Rename tracks", GLOBAL, NAME, has_tracks, |t, a| {
            let name = a.text("name").trim().to_string();
            if name.is_empty() {
                return Err(Error::Refused("a track needs a name".into()));
            }
            each_track(t, |props| props.name = name.clone())
        }),
        edit("track.set_colour", "Set track colour", GLOBAL, COLOUR, has_tracks, |t, a| {
            let colour = match a.text("colour").trim() {
                "none" => None,
                text => Some(parse_colour(text).ok_or_else(|| Error::Refused(format!("not a colour: \"{text}\"")))?),
            };
            each_track(t, |props| props.colour = colour)
        }),
        edit("track.duplicate", "Duplicate tracks", GLOBAL, &[], has_tracks, |t, _| duplicate_tracks(t, true)),
        edit("track.duplicate_empty", "Duplicate track without content", GLOBAL, &[], has_tracks, |t, _| {
            duplicate_tracks(t, false)
        }),
        edit("track.move", "Move tracks", GLOBAL, PLACES, has_tracks, move_tracks),
        edit("track.move_into", "Move tracks into a folder", GLOBAL, PARENT, has_tracks, |t, a| move_to(t, a.text("parent"), -1)),
        edit("track.move_out", "Move tracks out of their folder", GLOBAL, &[], has_tracks, move_out),
        edit("track.move_to", "Move tracks to a place", GLOBAL, MOVE_TO, has_tracks, |t, a| {
            move_to(t, a.text("parent"), a.num("index").round() as i64)
        }),
        edit("track.toggle_folded", "Fold or unfold a folder", GLOBAL, TRACK_OPT, always, toggle_folded),
        edit("track.set_gain", "Set track gain", GLOBAL, DB, has_tracks, |t, a| {
            let db = a.num("db");
            each_track(t, |props| props.gain_db = db)
        }),
        edit("track.adjust_gain", "Adjust track gain", GLOBAL, DB, has_tracks, |t, a| {
            let db = a.num("db");
            // No further up than a fader goes; one already above stays where it was.
            each_track(t, |props| props.gain_db = (props.gain_db + db).min(TRACK_GAIN_TOP.max(props.gain_db)))
        }),
        edit("track.set_pan", "Set track pan", GLOBAL, PAN, has_tracks, |t, a| {
            let pan = a.num("pan").clamp(-1.0, 1.0);
            each_track(t, |props| props.pan = pan)
        }),
        edit("track.toggle_mute", "Mute or unmute tracks", GLOBAL, &[], has_tracks, |t, _| toggle_tracks(t, |p| &mut p.mute)),
        edit("track.toggle_solo", "Solo or unsolo tracks", GLOBAL, &[], has_tracks, |t, _| toggle_tracks(t, |p| &mut p.solo)),
        edit("track.set_mute", "Mute or unmute tracks", GLOBAL, SET_SWITCH, always, |t, a| {
            let tracks = named_tracks(t, a)?;
            let on = a.flag("on");
            each_of(t, &tracks, |p| p.mute = on)
        }),
        edit("track.set_solo", "Solo or unsolo tracks", GLOBAL, SET_SWITCH, always, |t, a| {
            let tracks = named_tracks(t, a)?;
            let on = a.flag("on");
            each_of(t, &tracks, |p| p.solo = on)
        }),
        edit("track.set_arm", "Arm or disarm tracks", GLOBAL, SET_SWITCH, always, |t, a| {
            let tracks = named_tracks(t, a)?;
            let records = |id: &TrackId| t.project().track(*id).is_some_and(|track| !track.is_click() && !track.props.no_input);
            let tracks: Vec<TrackId> = tracks.into_iter().filter(records).collect();
            let tracks = crate::groups::armed_with(t, tracks);
            let on = a.flag("on");
            each_of(t, &tracks, |p| arm(p, on))
        }),
        edit("track.set_monitor", "Monitor tracks' input or stop", GLOBAL, SET_SWITCH, always, |t, a| {
            let tracks = monitoring_tracks(t, named_tracks(t, a)?)?;
            let on = a.flag("on");
            each_of(t, &tracks, |p| p.monitor = on)
        }),
        edit("track.solo_alone", "Solo tracks alone", GLOBAL, TRACK_OPT, always, |t, a| {
            let alone = match a.text("track").trim() {
                "" => t.view.selection.tracks.iter().copied().collect(),
                text => vec![parse_track(t, text)?],
            };
            let all: Vec<TrackId> = t.project().tracks_flat().iter().map(|(track, _)| track.id).collect();
            each_of(t, &all, |p| p.solo = false)?;
            each_of(t, &alone, |p| p.solo = true)
        }),
        edit(
            "track.unmute_all",
            "Unmute all tracks",
            GLOBAL,
            &[],
            |s| any_track(s, |t| t.props.mute),
            |t, _| {
                let all: Vec<TrackId> = t.project().tracks_flat().iter().map(|(track, _)| track.id).collect();
                each_of(t, &all, |p| p.mute = false)
            },
        ),
        edit(
            "track.unsolo_all",
            "Unsolo all tracks",
            GLOBAL,
            &[],
            |s| any_track(s, |t| t.props.solo),
            |t, _| {
                let all: Vec<TrackId> = t.project().tracks_flat().iter().map(|(track, _)| track.id).collect();
                each_of(t, &all, |p| p.solo = false)
            },
        ),
        edit("track.set_input", "Set the input tracks record from", GLOBAL, INPUT, has_tracks, |t, a| {
            let (first, count) = (a.num("first"), a.num("count"));
            if first < 1.0 || count < 1.0 || first + count > 1024.0 || first.fract() != 0.0 || count.fract() != 0.0 {
                return Err(Error::Refused("inputs are counted in whole numbers from 1".into()));
            }
            let input = Input { first: first as u16, count: count as u16 };
            let tracks = recording_tracks(t)?;
            each_of(t, &tracks, |props| (props.input, props.no_input) = (Some(input), false))
        }),
        edit("track.set_no_input", "Give tracks no input", GLOBAL, &[], has_tracks, |t, _| {
            let tracks = recording_tracks(t)?;
            // With no input there is nothing to arm or to hear.
            each_of(t, &tracks, |props| {
                props.no_input = true;
                arm(props, false);
            })
        }),
        edit("track.toggle_arm", "Arm or disarm tracks", GLOBAL, ARM, always, |t, a| {
            // A named track alone, selected or not: its button does not select it.
            let tracks = match a.text("track") {
                "" => arming_tracks(t)?,
                text => {
                    let id = text.parse::<TrackId>().map_err(|_| Error::Refused(format!("not a track id: \"{text}\"")))?;
                    match t.project().track(id) {
                        Some(track) if track.is_click() => {
                            return Err(Error::Refused(format!(
                                "“{}” is a click track: it has nothing to record",
                                track.props.name
                            )));
                        }
                        Some(track) if track.props.no_input => return Err(no_input(track)),
                        Some(_) => vec![id],
                        None => return Err(Error::Refused(format!("there is no track {id} here"))),
                    }
                }
            };
            let all_on = tracks.iter().filter_map(|id| t.project().track(*id)).all(|track| track.props.armed);
            let tracks = crate::groups::armed_with(t, tracks);
            each_of(t, &tracks, |props| arm(props, !all_on))
        }),
        edit("track.toggle_monitor", "Monitor tracks' input or stop", GLOBAL, ARM, always, |t, a| {
            let named = match a.text("track") {
                "" => t.view.selection.tracks.iter().copied().collect(),
                text => vec![parse_track(t, text)?],
            };
            let tracks = monitoring_tracks(t, named)?;
            let all_on = tracks.iter().filter_map(|id| t.project().track(*id)).all(|track| track.props.monitor);
            each_of(t, &tracks, |props| props.monitor = !all_on)
        }),
    ]
}

/// Arms or disarms a track by hand. Disarmed, it stops monitoring too: armed again, it
/// does not play its input before that is asked for.
fn arm(props: &mut TrackProps, on: bool) {
    props.armed = on;
    props.monitor &= on;
}

/// Those of `tracks` whose input can be monitored: the armed ones. A click track has no
/// input and one that is not armed hears none: they are passed over, and refused when
/// they are all there is.
fn monitoring_tracks(t: &Txn, tracks: Vec<TrackId>) -> Result<Vec<TrackId>, Error> {
    let named: Vec<&Track> = tracks.iter().filter_map(|id| t.project().track(*id)).collect();
    let armed: Vec<TrackId> = named.iter().filter(|track| track.props.armed && !track.is_click()).map(|track| track.id).collect();
    match named.first() {
        _ if !armed.is_empty() => Ok(armed),
        Some(track) if track.is_click() => {
            Err(Error::Refused(format!("“{}” is a click track: it has no input to monitor", track.props.name)))
        }
        Some(track) => Err(Error::Refused(format!("“{}” is not armed: arm it to monitor its input", track.props.name))),
        None => Err(Error::Refused("select a track, or name one".into())),
    }
}

/// What `track.set_mute` and its kind take: the state, and the tracks it goes to.
const SET_SWITCH: &[Param] = &[
    Param::flag("on", "On or off", None),
    Param::text("tracks", "Track ids separated by spaces; empty is the selected tracks", Some("")),
];

/// The tracks named by `tracks`, or the selected ones when it is empty.
fn named_tracks(t: &Txn, a: &Args) -> Result<Vec<TrackId>, Error> {
    match a.text("tracks").trim() {
        "" => Ok(t.view.selection.tracks.iter().copied().collect()),
        text => text.split_whitespace().map(|id| parse_track(t, id)).collect(),
    }
}

fn parse_track(t: &Txn, text: &str) -> Result<TrackId, Error> {
    let id = text.parse::<TrackId>().map_err(|_| Error::Refused(format!("not a track id: \"{text}\"")))?;
    t.project().track(id).map(|_| id).ok_or_else(|| Error::Refused(format!("there is no track {id} here")))
}

/// Whether any track of the project, in a folder or not, has `on`.
fn any_track(s: &Session, on: fn(&Track) -> bool) -> bool {
    s.project().tracks_flat().iter().any(|(track, _)| on(track))
}

pub(crate) fn each_track(t: &mut Txn, change: impl Fn(&mut TrackProps)) -> Result<(), Error> {
    let tracks: Vec<TrackId> = t.view.selection.tracks.iter().copied().collect();
    each_of(t, &tracks, change)
}

/// The selected tracks that can record. A click track has nothing to record: it is passed
/// over, and refused when it is all there is.
/// Selects the track under the lowest selected one, or over the highest: of the tracks
/// shown, and it stops at the last and the first. With none selected, the first or the last.
/// The next or previous shown track selected: alone, or with `add` beside those selected.
pub(super) fn step_track(t: &mut Txn, down: bool, add: bool) -> Result<(), Error> {
    let shown: Vec<TrackId> = t.view.visible_tracks(t.project()).iter().map(|(track, _)| track.id).collect();
    let Some(last) = shown.len().checked_sub(1) else { return Ok(()) };
    let mut selected = shown.iter().enumerate().filter(|(_, id)| t.view.selection.tracks.contains(id)).map(|(n, _)| n);
    let to = match down {
        true => selected.next_back().map_or(0, |n| (n + 1).min(last)),
        false => selected.next().map_or(last, |n| n.saturating_sub(1)),
    };
    match add {
        true => _ = t.view.selection.tracks.insert(shown[to]),
        false => t.view.selection.tracks = [shown[to]].into(),
    }
    Ok(())
}

pub(super) fn recording_tracks(t: &Txn) -> Result<Vec<TrackId>, Error> {
    let selected: Vec<&Track> = t.view.selection.tracks.iter().filter_map(|id| t.project().track(*id)).collect();
    let tracks: Vec<TrackId> = selected.iter().filter(|track| !track.is_click()).map(|track| track.id).collect();
    match selected.iter().find(|track| track.is_click()) {
        Some(click) if tracks.is_empty() => {
            Err(Error::Refused(format!("“{}” is a click track: it has nothing to record", click.props.name)))
        }
        _ => Ok(tracks),
    }
}

/// What arming a track that was given no input is refused with.
fn no_input(track: &Track) -> Error {
    Error::Refused(format!("“{}” has no input: give it one to record on it", track.props.name))
}

/// The selected tracks that can be armed: those that can record and have an input. One
/// with no input is passed over, and refused when there is nothing else.
fn arming_tracks(t: &Txn) -> Result<Vec<TrackId>, Error> {
    let tracks = recording_tracks(t)?;
    let (without, with): (Vec<&Track>, Vec<&Track>) =
        tracks.iter().filter_map(|id| t.project().track(*id)).partition(|track| track.props.no_input);
    match without.first() {
        Some(track) if with.is_empty() => Err(no_input(track)),
        _ => Ok(with.into_iter().map(|track| track.id).collect()),
    }
}

pub(super) fn each_of(t: &mut Txn, tracks: &[TrackId], change: impl Fn(&mut TrackProps)) -> Result<(), Error> {
    for &id in tracks {
        let Some(track) = t.project().track(id) else { continue };
        let mut props = track.props.clone();
        change(&mut props);
        if props != track.props {
            t.apply(Op::SetTrack { id, props })?;
        }
    }
    Ok(())
}

/// Turns a switch on for all selected tracks, or off when it is already on for all.
pub(crate) fn toggle_tracks(t: &mut Txn, field: fn(&mut TrackProps) -> &mut bool) -> Result<(), Error> {
    let selected = t.view.selection.tracks.clone();
    let all_on = selected.iter().filter_map(|id| t.project().track(*id)).all(|track| *field(&mut track.props.clone()));
    each_track(t, |props| *field(props) = !all_on)
}

/// Where a new track goes: below the last selected one, or at the bottom.
pub(crate) fn new_track_slot(t: &Txn) -> TrackSlot {
    let flat = t.project().tracks_flat();
    let below = flat.iter().rev().map(|(track, _)| track.id).find(|id| t.view.selection.tracks.contains(id));
    match below.and_then(|id| t.project().slot_of(id)) {
        Some(slot) => TrackSlot { index: slot.index + 1, ..slot },
        None => TrackSlot { parent: Parent::Root, index: t.project().tracks.len() },
    }
}

/// Adds a track below the last selected one, or at the bottom, and selects it.
pub(super) fn add_track(t: &mut Txn, args: &Args) -> Result<(), Error> {
    let flat = t.project().tracks_flat();
    let name = match args.text("name").trim() {
        "" => format!("Track {}", flat.len() + 1),
        name => name.to_string(),
    };
    let slot = new_track_slot(t);
    let track = Track::new(name);
    t.view.selection.tracks = [track.id].into();
    t.apply(Op::InsertTrack { slot, track })
}

/// `#rrggbb`.
pub(super) fn parse_colour(text: &str) -> Option<Colour> {
    let hex = text.strip_prefix('#').filter(|h| h.len() == 6 && h.is_ascii())?;
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some(Colour(byte(0)?, byte(2)?, byte(4)?))
}

/// The selected tracks that no selected track contains: a child goes with its parent.
pub(super) fn top_selected(t: &Txn) -> Vec<TrackId> {
    let selected = &t.view.selection.tracks;
    let inside_selected = |id: TrackId| {
        let mut at = t.project().slot_of(id);
        while let Some(TrackSlot { parent: Parent::Track(up), .. }) = at {
            if selected.contains(&up) {
                return true;
            }
            at = t.project().slot_of(up);
        }
        false
    };
    let order = t.project().tracks_flat();
    order.into_iter().map(|(track, _)| track.id).filter(|id| selected.contains(id) && !inside_selected(*id)).collect()
}

/// A copy of `track` with new ids all through; `content` keeps the items.
pub(super) fn copy_track(track: &Track, content: bool) -> Track {
    let mut copy = track.clone();
    copy.id = TrackId::new();
    // Each fx gets an instance of its own.
    for slot in &mut copy.props.fx {
        slot.id = moody_model::FxId::new();
    }
    for send in &mut copy.props.sends {
        send.id = moody_model::SendId::new();
    }
    // Its lanes move its own fx and sends.
    for lane in &mut copy.automation.lanes {
        lane.id = moody_model::AutoId::new();
        match &mut lane.target {
            moody_model::AutoTarget::Param { fx, .. } => {
                let at = track.props.fx.iter().position(|s| s.id == *fx);
                if let Some(at) = at {
                    *fx = copy.props.fx[at].id;
                }
            }
            moody_model::AutoTarget::Send { send } => {
                let at = track.props.sends.iter().position(|s| s.id == *send);
                if let Some(at) = at {
                    *send = copy.props.sends[at].id;
                }
            }
            _ => {}
        }
        if !content {
            lane.points.clear();
        }
    }
    for lane in &mut copy.lanes {
        lane.id = moody_model::LaneId::new();
        if !content {
            lane.items.clear();
        }
        for item in &mut lane.items {
            item.id = ItemId::new();
        }
    }
    copy.children = track.children.iter().map(|child| copy_track(child, content)).collect();
    copy
}

/// Puts a copy of each selected track directly below it and selects the copies. Without
/// `content` the copies keep the settings, the lanes and the children, but no items, and
/// are not armed: they would otherwise record the same input twice.
pub(super) fn duplicate_tracks(t: &mut Txn, content: bool) -> Result<(), Error> {
    let mut copies = Vec::new();
    for id in top_selected(t) {
        let (Some(track), Some(slot)) = (t.project().track(id), t.project().slot_of(id)) else { continue };
        let mut copy = copy_track(track, content);
        if !content {
            arm(&mut copy.props, false);
        }
        copies.push(copy.id);
        t.apply(Op::InsertTrack { slot: TrackSlot { index: slot.index + 1, ..slot }, track: copy })?;
    }
    t.view.selection.tracks = copies.into_iter().collect();
    t.view.selection.items.clear();
    Ok(())
}

/// Moves the selected tracks `by` places among their siblings, each group of siblings as
/// one block: it stops when the outermost track reaches the first or last place.
pub(super) fn move_tracks(t: &mut Txn, args: &Args) -> Result<(), Error> {
    let by = args.num("by").round() as i64;
    let mut groups: Vec<(Parent, Vec<(usize, TrackId)>)> = Vec::new();
    for id in t.view.selection.tracks.clone() {
        let Some(slot) = t.project().slot_of(id) else { continue };
        match groups.iter_mut().find(|(parent, _)| *parent == slot.parent) {
            Some((_, moving)) => moving.push((slot.index, id)),
            None => groups.push((slot.parent, vec![(slot.index, id)])),
        }
    }
    for (parent, mut moving) in groups {
        moving.sort_by_key(|(index, _)| *index);
        let count = match parent {
            Parent::Root => t.project().tracks.len(),
            Parent::Track(id) => t.project().track(id).map_or(0, |track| track.children.len()),
        } as i64;
        let first = moving[0].0 as i64;
        let last = moving[moving.len() - 1].0 as i64;
        let by = by.clamp(-first, count - 1 - last);
        if by == 0 {
            continue;
        }
        // Take them all out, then put each back at its new place, top down: the places
        // are final because everything above them is already in.
        // A track is read when its turn comes: an earlier group may have changed a child.
        let mut taken = Vec::new();
        for (index, id) in moving.iter().rev() {
            taken.push((*index, t.project().track(*id).expect("selected tracks exist").clone()));
            t.apply(Op::RemoveTrack(*id))?;
        }
        for (index, track) in taken.into_iter().rev() {
            t.apply(Op::InsertTrack { slot: TrackSlot { parent, index: (index as i64 + by) as usize }, track })?;
        }
    }
    Ok(())
}

/// Whether `id` is `of` or lies inside it.
pub(super) fn within(t: &Txn, id: TrackId, of: TrackId) -> bool {
    let mut at = Some(id);
    while let Some(id) = at {
        if id == of {
            return true;
        }
        at = match t.project().slot_of(id) {
            Some(TrackSlot { parent: Parent::Track(up), .. }) => Some(up),
            _ => None,
        };
    }
    false
}

/// Takes the selected tracks (a child goes with its parent) out and puts them under
/// `parent` (empty is the top level), in display order, starting at `index` among the
/// tracks that stay; negative is after them all. A track cannot go into itself or into
/// anything inside it.
pub(super) fn move_to(t: &mut Txn, parent: &str, index: i64) -> Result<(), Error> {
    let moving = top_selected(t);
    let parent = match parent.trim() {
        "" => Parent::Root,
        text => {
            let id: TrackId = text.parse().map_err(|_| Error::Refused(format!("not a track id: \"{text}\"")))?;
            if t.project().track(id).is_none() {
                return Err(Error::Refused(format!("there is no track {id}")));
            }
            if moving.iter().any(|m| within(t, id, *m)) {
                return Err(Error::Refused("a track cannot go into itself".into()));
            }
            Parent::Track(id)
        }
    };
    let mut taken = Vec::new();
    for id in moving.iter().rev() {
        taken.push(t.project().track(*id).expect("selected tracks exist").clone());
        t.apply(Op::RemoveTrack(*id))?;
    }
    let count = match parent {
        Parent::Root => t.project().tracks.len(),
        Parent::Track(id) => t.project().track(id).map_or(0, |track| track.children.len()),
    };
    let first = if index < 0 { count } else { (index as usize).min(count) };
    for (n, track) in taken.into_iter().rev().enumerate() {
        t.apply(Op::InsertTrack { slot: TrackSlot { parent, index: first + n }, track })?;
    }
    Ok(())
}

/// Moves each selected track out of its folder, to the place directly after the folder.
pub(super) fn move_out(t: &mut Txn, _: &Args) -> Result<(), Error> {
    let mut placed: Vec<(TrackId, usize)> = Vec::new();
    for id in top_selected(t) {
        let Some(TrackSlot { parent: Parent::Track(folder), .. }) = t.project().slot_of(id) else { continue };
        let track = t.project().track(id).expect("selected tracks exist").clone();
        t.apply(Op::RemoveTrack(id))?;
        let slot = t.project().slot_of(folder).expect("a folder outlives its child's removal");
        let n = match placed.iter().position(|(f, _)| *f == folder) {
            Some(n) => n,
            None => {
                placed.push((folder, 0));
                placed.len() - 1
            }
        };
        t.apply(Op::InsertTrack { slot: TrackSlot { index: slot.index + 1 + placed[n].1, ..slot }, track })?;
        placed[n].1 += 1;
    }
    Ok(())
}

/// Folds an open folder and opens a folded one: the given track, or each selected one.
pub(super) fn toggle_folded(t: &mut Txn, args: &Args) -> Result<(), Error> {
    let ids = match args.text("track").trim() {
        "" => t.view.selection.tracks.iter().copied().collect(),
        text => vec![text.parse::<TrackId>().map_err(|_| Error::Refused(format!("not a track id: \"{text}\"")))?],
    };
    for id in ids {
        if t.project().track(id).is_some_and(|track| !track.children.is_empty()) && !t.view.folded.remove(&id) {
            t.view.folded.insert(id);
        }
    }
    Ok(())
}
