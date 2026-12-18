//! Track presets (DESIGN §6): a set-up kept under a name, put on a new track or on the
//! selected ones. The presets are the frontend's to read and write (they are the user's
//! files); the session is told which there are and makes tracks of them.

use crate::Error;
use crate::actions::{ActionDef, GLOBAL, always, edit, has_tracks, new_track_slot};
use crate::args::{Args, Param};
use crate::session::Txn;
use moody_model::{AutoTarget, Op, Track, TrackId, TrackPreset};

pub(crate) fn actions() -> Vec<ActionDef> {
    const PRESET: Param = Param::text("preset", "A track preset, by its name", None);
    const ADD: &[Param] = &[PRESET, Param::text("name", "The new track's name; empty is the preset's", Some(""))];
    const APPLY: &[Param] = &[PRESET, Param::text("track", "A track's id; empty is the selected tracks", Some(""))];
    vec![
        edit("track.add_from_preset", "Add track from preset", GLOBAL, ADD, always, add_from_preset),
        edit("track.apply_preset", "Apply track preset", GLOBAL, APPLY, has_tracks, apply_preset),
    ]
}

pub(crate) const ALSO: &[(&str, &str)] = &[
    ("track.add_from_preset", "new track, track template, channel strip, load preset, fx chain"),
    ("track.apply_preset", "load track preset, track template, channel strip, fx chain, replace set-up"),
];

fn preset<'a>(t: &'a Txn, name: &str) -> Result<&'a TrackPreset, Error> {
    let name = name.trim();
    match t.track_presets.iter().find(|p| p.name == name) {
        Some(preset) => Ok(preset),
        None if t.track_presets.is_empty() => {
            Err(Error::Refused("there are no track presets yet: save a track's set-up as one first".into()))
        }
        None => Err(Error::Refused(format!("there is no track preset called \"{name}\""))),
    }
}

/// Adds a track with the preset's set-up below the last selected one, or at the bottom,
/// and selects it.
fn add_from_preset(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let preset = preset(t, a.text("preset"))?.clone();
    let name = match a.text("name").trim() {
        "" => preset.track.clone(),
        name => name.to_string(),
    };
    let slot = new_track_slot(t);
    let track = Track::new(name);
    let id = track.id;
    t.view.selection.tracks = [id].into();
    t.apply(Op::InsertTrack { slot, track })?;
    put(t, &preset, id)
}

/// Puts the preset's set-up on the selected tracks, or the one named, in place of theirs.
fn apply_preset(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let preset = preset(t, a.text("preset"))?.clone();
    let tracks: Vec<TrackId> = match a.text("track").trim() {
        "" => t
            .project()
            .tracks_flat()
            .iter()
            .map(|(track, _)| track.id)
            .filter(|id| t.view.selection.tracks.contains(id))
            .collect(),
        text => {
            let id: TrackId = text.parse().map_err(|_| Error::Refused(format!("not a track id: \"{text}\"")))?;
            vec![id]
        }
    };
    if tracks.is_empty() {
        return Err(Error::Refused("select a track to put the preset on, or name one".into()));
    }
    for id in tracks {
        put(t, &preset, id)?;
    }
    Ok(())
}

/// The preset on track `id`: the lanes of the fx and sends it had go with them, and a send
/// of the preset's to a track that is not here is said.
fn put(t: &mut Txn, preset: &TrackPreset, id: TrackId) -> Result<(), Error> {
    let Some(track) = t.project().track(id) else { return Err(Error::Refused(format!("there is no track {id} here"))) };
    let old = track.props.clone();
    let applied = preset.apply(id, &old, t.project());
    t.apply(Op::SetTrack { id, props: applied.props })?;
    let fx: Vec<_> = old.fx.iter().map(|s| s.id).collect();
    let sends: Vec<_> = old.sends.iter().map(|s| s.id).collect();
    crate::automation::drop_targets(t, |target| match target {
        AutoTarget::Send { send } => sends.contains(send),
        target => target.fx().is_some_and(|f| fx.contains(&f)),
    })?;
    let said: Vec<String> = applied
        .lost_sends
        .iter()
        .map(|lost| match lost.here {
            true => format!("no send to “{}”: its signal would come back to the track", lost.to),
            false => format!("no send to “{}”: no track has that name", lost.to),
        })
        .collect();
    if !said.is_empty() {
        t.view.note = Some(said.join("; "));
    }
    Ok(())
}
