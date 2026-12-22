//! Which tracks are shown (T-8, T-10). `View::hidden` says which tracks are hidden now,
//! view state like folding: no undo step, kept per user with the view. A visibility set is
//! a named snapshot of it saved in the document, so it travels with the project and its
//! edits are undo steps. Recalling a set replaces `hidden`; hiding or showing a track
//! afterwards is a change on top of it, which `set_status` says. Hidden tracks keep
//! playing: the engine compiles the document, which has no view in it.

use crate::Error;
use crate::actions::{ActionDef, GLOBAL, always, edit, has_tracks};
use crate::args::{Args, Param};
use crate::session::{Session, Txn, View};
use moody_model::{Op, Project, SetId, Track, TrackId, VisibilitySet};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn actions() -> Vec<ActionDef> {
    const SET: &[Param] = &[Param::text("set", "A visibility set: its name, its id or its place counted from 1", None)];
    const RENAME: &[Param] = &[
        Param::text("set", "A visibility set: its name, its id or its place counted from 1", None),
        Param::text("name", "The new name", None),
    ];
    const SAVE: &[Param] = &[Param::text("name", "Name; empty names it after the selected tracks", Some(""))];
    const SHOW: &[Param] = &[Param::text("track", "A hidden track's id, or master or monitor", None)];
    const TOGGLE: &[Param] = &[
        Param::text("track", "A track's id, or master or monitor for its row under the tracks", None),
        Param::flag("only", "Show only that track, what is in it and the folders above it", Some(false)),
    ];
    vec![
        edit("track.hide", "Hide tracks", GLOBAL, &[], has_tracks, |t, _| {
            let selected: Vec<TrackId> = t.view.selection.tracks.iter().copied().collect();
            t.view.hidden.extend(selected);
            Ok(())
        }),
        edit("track.show", "Show a hidden track", GLOBAL, SHOW, any_hidden, |t, a| {
            if let Some((name, hidden)) = end_arg(t, a) {
                if !std::mem::take(hidden) {
                    return Err(Error::Refused(format!("the {name} is not hidden")));
                }
                return Ok(());
            }
            show_track(t, track_arg(t, a)?)
        }),
        // The track list's eye: one track by its id, whatever is selected.
        edit("track.toggle_hidden", "Hide or show a track", GLOBAL, TOGGLE, always, |t, a| {
            if let Some((_, hidden)) = end_arg(t, a) {
                *hidden = !*hidden;
                return Ok(());
            }
            let id = track_arg(t, a)?;
            if a.flag("only") {
                let shown = from_selection(t.project(), &[id].into());
                t.view.hidden = hidden_for(t.project(), &shown);
                t.view.set = None;
            } else if out_of_sight(t.project(), &t.view.hidden).contains(&id) {
                show_track(t, id)?;
            } else {
                t.view.hidden.insert(id);
            }
            Ok(())
        }),
        edit("track.show_only", "Show only the selected tracks", GLOBAL, &[], has_tracks, |t, _| {
            let shown = from_selection(t.project(), &t.view.selection.tracks);
            t.view.hidden = hidden_for(t.project(), &shown);
            t.view.set = None;
            Ok(())
        }),
        edit("track.show_all", "Show all tracks", GLOBAL, &[], any_hidden, |t, _| {
            t.view.hidden.clear();
            (t.view.master_hidden, t.view.monitor_hidden) = (false, false);
            t.view.set = None;
            Ok(())
        }),
        edit("set.save", "Save a visibility set of the selected tracks", GLOBAL, SAVE, has_tracks, save_set),
        edit("set.recall", "Show a visibility set", GLOBAL, SET, has_sets, |t, a| {
            let set = set_arg(t, a.text("set"))?;
            recall(t, &set);
            Ok(())
        }),
        edit("set.update", "Update a visibility set to the tracks shown", GLOBAL, SET, has_sets, |t, a| {
            let set = set_arg(t, a.text("set"))?;
            let out = out_of_sight(t.project(), &t.view.hidden);
            let shown = t.project().tracks_flat().into_iter().map(|(tr, _)| tr.id).filter(|id| !out.contains(id)).collect();
            edit_sets(t, |sets| sets.iter_mut().filter(|s| s.id == set.id).for_each(|s| s.shown.clone_from(&shown)))?;
            t.view.set = Some(set.id);
            Ok(())
        }),
        edit("set.rename", "Rename a visibility set", GLOBAL, RENAME, has_sets, |t, a| {
            let set = set_arg(t, a.text("set"))?;
            let name = a.text("name").trim().to_string();
            edit_sets(t, |sets| sets.iter_mut().filter(|s| s.id == set.id).for_each(|s| s.name.clone_from(&name)))
        }),
        edit("set.delete", "Delete a visibility set", GLOBAL, SET, has_sets, |t, a| {
            let set = set_arg(t, a.text("set"))?;
            edit_sets(t, |sets| sets.retain(|s| s.id != set.id))?;
            if t.view.set == Some(set.id) {
                t.view.set = None;
            }
            Ok(())
        }),
    ]
}

fn any_hidden(s: &Session) -> bool {
    let view = s.view();
    view.hidden_ends() > 0 || !out_of_sight(s.project(), &view.hidden).is_empty()
}

fn has_sets(s: &Session) -> bool {
    !s.project().props.sets.is_empty()
}

/// The parent of every track of `project` inside a folder.
fn parents(project: &Project) -> BTreeMap<TrackId, TrackId> {
    let mut out = BTreeMap::new();
    for (track, _) in project.tracks_flat() {
        out.extend(track.children.iter().map(|c| (c.id, track.id)));
    }
    out
}

/// The folders above `id`, nearest first.
fn ancestors(parents: &BTreeMap<TrackId, TrackId>, id: TrackId) -> Vec<TrackId> {
    std::iter::successors(parents.get(&id).copied(), |p| parents.get(p).copied()).collect()
}

/// Every track of `project` out of sight with `hidden` hidden: those it names and
/// everything inside them.
fn out_of_sight(project: &Project, hidden: &BTreeSet<TrackId>) -> BTreeSet<TrackId> {
    fn walk(tracks: &[Track], under: bool, hidden: &BTreeSet<TrackId>, out: &mut BTreeSet<TrackId>) {
        for t in tracks {
            let gone = under || hidden.contains(&t.id);
            if gone {
                out.insert(t.id);
            }
            walk(&t.children, gone, hidden, out);
        }
    }
    let mut out = BTreeSet::new();
    if !hidden.is_empty() {
        walk(&project.tracks, false, hidden, &mut out);
    }
    out
}

/// What `hidden` must be to show `shown` and the folders above them, and nothing else:
/// the outermost of the tracks that go.
fn hidden_for(project: &Project, shown: &[TrackId]) -> BTreeSet<TrackId> {
    let parents = parents(project);
    let mut keep: BTreeSet<TrackId> = BTreeSet::new();
    for id in shown {
        keep.insert(*id);
        keep.extend(ancestors(&parents, *id));
    }
    fn walk(tracks: &[Track], keep: &BTreeSet<TrackId>, out: &mut BTreeSet<TrackId>) {
        for t in tracks {
            match keep.contains(&t.id) {
                true => walk(&t.children, keep, out),
                false => {
                    out.insert(t.id);
                }
            }
        }
    }
    let mut out = BTreeSet::new();
    walk(&project.tracks, &keep, &mut out);
    out
}

/// The tracks a set made from `selected` shows, in display order: the selected tracks,
/// what is inside them, and the folders above them.
fn from_selection(project: &Project, selected: &BTreeSet<TrackId>) -> Vec<TrackId> {
    let parents = parents(project);
    let above: BTreeSet<TrackId> = selected.iter().flat_map(|id| ancestors(&parents, *id)).collect();
    let flat = project.tracks_flat().into_iter().map(|(t, _)| t.id);
    flat.filter(|id| selected.contains(id) || above.contains(id) || ancestors(&parents, *id).iter().any(|a| selected.contains(a)))
        .collect()
}

fn recall(t: &mut Txn, set: &VisibilitySet) {
    t.view.hidden = hidden_for(t.project(), &set.shown);
    t.view.set = Some(set.id);
}

/// The master or the monitor when an argument names one: its name, and whether it is hidden.
fn end_arg<'a>(t: &'a mut Txn, args: &Args) -> Option<(&'static str, &'a mut bool)> {
    match args.text("track").trim() {
        "master" => Some(("master", &mut t.view.master_hidden)),
        "monitor" => Some(("monitor", &mut t.view.monitor_hidden)),
        _ => None,
    }
}

/// The track an argument names, by its id.
fn track_arg(t: &Txn, args: &Args) -> Result<TrackId, Error> {
    let text = args.text("track").trim();
    let id: TrackId = text.parse().map_err(|_| Error::Refused(format!("not a track id: \"{text}\"")))?;
    match t.project().track(id) {
        Some(_) => Ok(id),
        None => Err(Error::Refused(format!("there is no track {id}"))),
    }
}

/// Shows one track that is out of sight, and the folders above it, leaving their other
/// tracks hidden.
fn show_track(t: &mut Txn, id: TrackId) -> Result<(), Error> {
    let project = t.project();
    let track = project.tracks_flat().into_iter().map(|(tr, _)| tr).find(|tr| tr.id == id);
    let track = track.ok_or_else(|| Error::Refused(format!("there is no track {id}")))?;
    if !out_of_sight(project, &t.view.hidden).contains(&id) {
        return Err(Error::Refused(format!("“{}” is not hidden", track.props.name)));
    }
    let parents = parents(project);
    let mut path = ancestors(&parents, id);
    path.reverse();
    path.push(id);
    let folders: Vec<(TrackId, Vec<TrackId>)> = path
        .iter()
        .filter_map(|p| project.tracks_flat().into_iter().find(|(tr, _)| tr.id == *p))
        .map(|(tr, _)| (tr.id, tr.children.iter().map(|c| c.id).collect()))
        .collect();
    for (n, (folder, children)) in folders.iter().enumerate() {
        if t.view.hidden.remove(folder) && n + 1 < path.len() {
            // A folder brought back for the track keeps the rest of what it holds hidden.
            t.view.hidden.extend(children.iter().filter(|c| **c != path[n + 1]));
        }
    }
    Ok(())
}

/// The set an argument names: by id, by name, or by its place counted from 1.
fn set_arg(t: &Txn, text: &str) -> Result<VisibilitySet, Error> {
    let text = text.trim();
    let sets = &t.project().props.sets;
    let by_id = text.parse::<SetId>().ok().and_then(|id| sets.iter().find(|s| s.id == id));
    let by_name = || sets.iter().find(|s| s.name.eq_ignore_ascii_case(text));
    let by_place = || text.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).and_then(|n| sets.get(n));
    let found = by_id.or_else(by_name).or_else(by_place);
    found.cloned().ok_or_else(|| Error::Refused(format!("there is no visibility set \"{text}\"")))
}

fn edit_sets(t: &mut Txn, change: impl FnOnce(&mut Vec<VisibilitySet>)) -> Result<(), Error> {
    let project = t.project();
    let mut props = project.props.clone();
    change(&mut props.sets);
    if props != project.props {
        t.apply(Op::SetProject { props })?;
    }
    Ok(())
}

/// Saves the selected tracks, what is in them and the folders above them as a set, and
/// shows it.
fn save_set(t: &mut Txn, args: &Args) -> Result<(), Error> {
    let project = t.project();
    let selected = &t.view.selection.tracks;
    let shown = from_selection(project, selected);
    let name = match args.text("name").trim() {
        "" => {
            // After the selected tracks that are not inside another selected one.
            let parents = parents(project);
            let flat = project.tracks_flat();
            let tops: Vec<&str> = flat
                .iter()
                .filter(|(tr, _)| selected.contains(&tr.id) && !ancestors(&parents, tr.id).iter().any(|a| selected.contains(a)))
                .map(|(tr, _)| tr.props.name.as_str())
                .collect();
            let base = match tops.len() {
                0..=3 => tops.join(" + "),
                n => format!("{} + {} + {} more", tops[0], tops[1], n - 2),
            };
            let taken = |name: &str| project.props.sets.iter().any(|s| s.name.eq_ignore_ascii_case(name));
            (1..).map(|n| if n == 1 { base.clone() } else { format!("{base} {n}") }).find(|name| !taken(name)).unwrap_or(base)
        }
        name => name.to_string(),
    };
    let set = VisibilitySet::new(name, shown);
    let made = set.clone();
    edit_sets(t, |sets| sets.push(made))?;
    recall(t, &set);
    Ok(())
}

/// Takes the tracks that are gone out of the sets: what deleting tracks leaves.
pub(crate) fn forget_gone(t: &mut Txn) -> Result<(), Error> {
    let project = t.project();
    let exists = |id: &TrackId| project.track(*id).is_some();
    let stale = t.project().props.sets.iter().any(|s| !s.shown.iter().all(exists));
    if !stale {
        return Ok(());
    }
    let keep: BTreeSet<TrackId> = t.project().tracks_flat().into_iter().map(|(tr, _)| tr.id).collect();
    edit_sets(t, |sets| sets.iter_mut().for_each(|s| s.shown.retain(|id| keep.contains(id))))
}

/// Takes what is out of sight out of the selection: tracks, and the items and notes
/// on them. An action on the selection never works on what cannot be seen.
pub(crate) fn deselect_hidden(project: &Project, view: &mut View) {
    if view.hidden.is_empty() {
        return;
    }
    let out = out_of_sight(project, &view.hidden);
    if out.is_empty() {
        return;
    }
    let selection = &mut view.selection;
    selection.tracks.retain(|id| !out.contains(id));
    let gone = project.tracks_flat().into_iter().map(|(t, _)| t).filter(|t| out.contains(&t.id));
    for track in gone {
        for item in track.items() {
            selection.items.remove(&item.id);
            // Its notes too: the Editor would go on editing an item of a hidden track.
            selection.notes.retain(|(id, _)| *id != item.id);
            selection.controls.retain(|(id, _)| *id != item.id);
        }
    }
}

impl View {
    /// The tracks of `project` out of sight because they, or a folder above them, are
    /// hidden, in display order: what the foot of the track list counts. Folding is not hiding.
    pub fn hidden_tracks<'a>(&self, project: &'a Project) -> Vec<&'a Track> {
        let out = out_of_sight(project, &self.hidden);
        project.tracks_flat().into_iter().map(|(t, _)| t).filter(|t| out.contains(&t.id)).collect()
    }

    /// How many of the master's and the monitor's rows are hidden, which the foot counts too.
    pub fn hidden_ends(&self) -> usize {
        usize::from(self.master_hidden) + usize::from(self.monitor_hidden)
    }

    /// The tracks the mixer shows, with their depth: all but the hidden ones. A folded
    /// folder's tracks stay, since the mix still needs their faders.
    pub fn shown_tracks<'a>(&self, project: &'a Project) -> Vec<(&'a Track, usize)> {
        let out = out_of_sight(project, &self.hidden);
        project.tracks_flat().into_iter().filter(|(t, _)| !out.contains(&t.id)).collect()
    }

    /// The set last recalled, while it is there, and whether what is shown is still what it
    /// shows: false once a track has been hidden or shown on top of it, or one added.
    pub fn set_status<'a>(&self, project: &'a Project) -> Option<(&'a VisibilitySet, bool)> {
        let set = project.props.sets.iter().find(|s| Some(s.id) == self.set)?;
        let same = out_of_sight(project, &self.hidden) == out_of_sight(project, &hidden_for(project, &set.shown));
        Some((set, same))
    }
}
