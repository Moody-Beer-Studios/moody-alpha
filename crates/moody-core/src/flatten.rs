//! Flatten (C-5; DESIGN §7): one item of what the selected pieces of a track played, in
//! their place; they go, with the muted pieces under the new item. Audio is rendered to a
//! file of its own first (`moody_engine::flatten`, in the background), so this is in two
//! halves: what is to be flattened (`flatten_plan`), and the one undo step at the end
//! (`flatten`), which also makes the MIDI item, of the notes and controller events heard.
//! Each track is flattened on its own, and the tracks of an edit group alike.
//!
//! Nothing is displaced: where something else plays among the pieces, the new item would
//! silence it or be cut by it, and the flatten is refused.

use crate::Error;
use crate::session::Session;
use moody_model::{Clip, Flat, Item, ItemId, Note, Op, Source, SourceId, Track, TrackId};
use std::collections::BTreeSet;

/// The audio of one track that a flatten makes one item of.
#[derive(Clone, Debug, PartialEq)]
pub struct Flatten {
    pub track: TrackId,
    /// What plays, and where the item goes.
    pub flat: Flat,
    /// What the item is called: after the first piece, else the track.
    pub name: String,
}

/// The rendered file of a `Flatten`, not yet among the project's sources.
#[derive(Clone, Debug, PartialEq)]
pub struct Flattened {
    pub flatten: Flatten,
    pub source: Source,
    /// Where in the file the item starts, seconds: the file begins on a frame of the
    /// timeline, at or before the item.
    pub offset: f64,
}

/// What `flatten_plan` found: the items it is about (the selection, with its counterparts
/// in edit groups) and the audio to render, a track at a time; none when it is all MIDI.
#[derive(Clone, Debug, PartialEq)]
pub struct FlattenPlan {
    pub items: BTreeSet<ItemId>,
    pub audio: Vec<Flatten>,
}

/// What a flatten of `items` does to `track`: its audio and its MIDI, where they play.
fn flats(track: &Track, items: &BTreeSet<ItemId>) -> Result<(Option<Flat>, Option<Flat>), Error> {
    let ids: Vec<ItemId> = track.items().filter(|i| items.contains(&i.id)).map(|i| i.id).collect();
    if ids.is_empty() {
        return Ok((None, None));
    }
    let (audio, midi) = (track.flat(&ids, false), track.flat(&ids, true));
    let name = &track.props.name;
    if (audio.is_some() || midi.is_some()) && track.props.freeze.is_some() {
        return Err(Error::Refused(format!("“{name}” is frozen: unfreeze it to flatten its items")));
    }
    // Tried on a copy: the item that stands in here is never kept.
    let stand_in = |midi: bool, flat: &Flat| match midi {
        true => Item::new_midi(Clip::default(), flat.start, flat.end - flat.start),
        false => Item::new(SourceId::new(), flat.start, flat.end - flat.start, 0.0),
    };
    for (midi, flat) in [(false, &audio), (true, &midi)] {
        if let Some(flat) = flat
            && !track.clone().put_flat(flat, stand_in(midi, flat))
        {
            return Err(Error::Refused(format!(
                "something else plays among the selected pieces of “{name}”: select it too, or flatten less"
            )));
        }
    }
    Ok((audio, midi))
}

/// What a flatten of the selection is to do, or why it cannot be done. Nothing changes.
pub fn flatten_plan(session: &Session) -> Result<FlattenPlan, Error> {
    let items = session.group_selection().items;
    let mut audio = Vec::new();
    let mut any = false;
    for (track, _) in session.project().tracks_flat() {
        let (flat, midi) = flats(track, &items)?;
        any |= flat.is_some() || midi.is_some();
        if let Some(flat) = flat {
            let first = flat.pieces.first().and_then(|i| i.name.clone());
            audio.push(Flatten { track: track.id, name: first.unwrap_or_else(|| track.props.name.clone()), flat });
        }
    }
    if !any {
        let none = items.is_empty();
        let why =
            if none { "select the pieces to flatten" } else { "nothing of the selection plays: there is nothing to flatten" };
        return Err(Error::Refused(why.into()));
    }
    Ok(FlattenPlan { items, audio })
}

/// The one undo step of a flatten: for every track of `plan`, the new items in place of
/// the pieces, which are selected. `audio` holds the rendered file of each `Flatten` of
/// the plan. Refused, with nothing changed, when a track no longer plays what was
/// rendered.
pub fn flatten(session: &mut Session, plan: &FlattenPlan, audio: Vec<Flattened>) -> Result<Vec<ItemId>, Error> {
    session.edit("Flatten items", |t| {
        let tracks: Vec<Track> = t.project().tracks_flat().into_iter().map(|(track, _)| track.clone()).collect();
        let tempo = t.project().props.tempo.clone();
        let mut made = Vec::new();
        for track in tracks {
            let (flat, midi) = flats(&track, &plan.items)?;
            let name = &track.props.name;
            let changed = || Error::Refused(format!("“{name}” changed while its items were flattened: nothing was changed"));
            let rendered = audio.iter().find(|f| f.flatten.track == track.id);
            if plan.audio.iter().find(|f| f.track == track.id).map(|f| &f.flat) != flat.as_ref()
                || rendered.map(|f| &f.flatten.flat) != flat.as_ref()
            {
                return Err(changed());
            }
            let mut copy = track.clone();
            if let (Some(flat), Some(file)) = (&flat, rendered) {
                let mut item = Item::new(file.source.id, flat.start, flat.end - flat.start, file.offset);
                item.name = Some(file.flatten.name.clone());
                made.push(item.id);
                t.apply(Op::AddSource(file.source.clone()))?;
                if !copy.put_flat(flat, item) {
                    return Err(changed());
                }
            }
            if let Some(flat) = &midi {
                let ids: Vec<ItemId> = flat.pieces.iter().map(|i| i.id).collect();
                let played = track.played_midi(None, &tempo);
                // The velocities as they were played: the pieces' levels are in them.
                let notes: Vec<(f64, f64, Note)> = played
                    .notes
                    .iter()
                    .filter(|n| ids.contains(&n.item))
                    .map(|n| (n.on, n.off, Note { vel: n.vel, ..n.note }))
                    .collect();
                let controls: Vec<_> =
                    played.controls.iter().filter(|c| ids.contains(&c.item)).map(|c| (c.at, c.control)).collect();
                let clip = Clip::from_secs(&notes, &controls, flat.start, &tempo);
                let mut item = Item::new_midi(clip, flat.start, flat.end - flat.start);
                item.name = flat.pieces.first().and_then(|i| i.name.clone());
                made.push(item.id);
                if !copy.put_flat(flat, item) {
                    return Err(changed());
                }
            }
            t.set_lanes(track.id, copy.lanes)?;
        }
        if made.is_empty() {
            return Err(Error::Refused("nothing of the selection plays: there is nothing to flatten".into()));
        }
        if t.view.audition.is_some_and(|lane| t.project().lane(lane).is_none()) {
            t.view.audition = None;
        }
        t.view.selection.items = made.iter().copied().collect();
        Ok(made)
    })
}
