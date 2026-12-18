//! Templates (`#templates` on the design page): a project kept to start others from. A
//! template has three parts, chosen apart when it is saved and when a song starts from it:
//! the set-up (tracks, fx, routing), always there; the song (tempo, signature, key,
//! sections, arrangements, the click's regions); and the items. What is here works on
//! whole projects; the window copies folders and recordings around it.

use crate::Error;
use crate::session::Txn;
use moody_model::{
    AutoTarget, Content, Item, Lane, Op, Parent, Project, ProjectProps, Source, SourceId, TempoMap, Track, TrackId, TrackSlot,
};
use std::collections::{HashMap, HashSet};

/// Whether `project` has a song of its own: a tempo or signature other than a new
/// project's, sections, keys or arrangements.
pub fn has_song(project: &Project) -> bool {
    let p = &project.props;
    p.tempo != TempoMap::default() || !p.sections.is_empty() || !p.keys.is_empty() || !p.arrangements.is_empty()
}

/// What the song of `project` is, in a few words: "120 bpm · 4/4 · Intro, Verse, Chorus".
pub fn song_summary(project: &Project) -> String {
    let p = &project.props;
    let tempo = p.tempo.bpm_at(0.0);
    let sig = p.tempo.signature_at_bar(0);
    let mut parts = vec![format!("{} bpm", (tempo * 100.0).round() / 100.0), format!("{}/{}", sig.beats_per_bar, sig.beat_unit)];
    if !p.sections.is_empty() {
        let names: Vec<&str> = p.sections.iter().map(|s| s.name.as_str()).collect();
        parts.push(match names.len() {
            0..=4 => names.join(", "),
            n => format!("{n} sections"),
        });
    }
    parts.join(" · ")
}

/// How many tracks with no tracks inside them `project` has: what a template's count says.
pub fn track_count(project: &Project) -> usize {
    project.all_tracks().into_iter().filter(|t| t.children.is_empty()).count()
}

/// How many items `project` has, the click's regions left out (they are the song's).
pub fn item_count(project: &Project) -> usize {
    let items = project.all_tracks().into_iter().flat_map(|t| t.items().collect::<Vec<_>>());
    items.filter(|i| !matches!(i.content, Content::Click(_))).count()
}

/// Takes the song out: tempo, signature, key, sections and arrangements as a new project
/// has them. A click track keeps one region, from the start to where its last one ended,
/// with the first one's pattern, so it stays a click track.
pub fn drop_song(project: &mut Project) {
    let fresh = Project::new().props;
    let p = &mut project.props;
    (p.tempo, p.sections, p.arrangements, p.keys) = (fresh.tempo, fresh.sections, fresh.arrangements, fresh.keys);
    each_mut(&mut project.tracks, &mut |track| {
        if !track.is_click() {
            return;
        }
        let end = track.items().map(Item::end).fold(0.0, f64::max);
        let Some(Content::Click(pattern)) = track.items().next().map(|i| i.content.clone()) else { return };
        let mut lane = track.lanes.first().cloned().unwrap_or_else(|| Lane::new("Lane 1"));
        lane.items = vec![Item::click(pattern, 0.0, end.max(1.0))];
        track.lanes = vec![lane];
    });
}

/// Takes the items out: every lane but the first of each track goes, and the first is
/// emptied. The click's regions stay: they are the song's. Frozen tracks play live again,
/// and the sources no item uses go.
pub fn drop_items(project: &mut Project) {
    each_mut(&mut project.tracks, &mut |track| {
        track.props.freeze = None;
        let clicks: Vec<Item> = track.items().filter(|i| matches!(i.content, Content::Click(_))).cloned().collect();
        let mut lane = track.lanes.first().cloned().unwrap_or_else(|| Lane::new("Lane 1"));
        lane.items = clicks;
        track.lanes = vec![lane];
    });
    drop_unused_sources(project);
}

/// Takes out the sources that no item plays.
pub fn drop_unused_sources(project: &mut Project) {
    let used: HashSet<SourceId> = sources_used(&project.tracks);
    project.sources.retain(|s| used.contains(&s.id));
}

fn sources_used(tracks: &[Track]) -> HashSet<SourceId> {
    let mut used = HashSet::new();
    walk(tracks, &mut |t| {
        for item in t.items() {
            if let Content::Audio { source, .. } = item.content {
                used.insert(source);
            }
        }
    });
    used
}

/// Keeps the tracks in `keep` and takes the others out. A track that goes takes nothing
/// with it: those inside it that are kept take its place, one level up (at the top they
/// play to the master). Sends to a track that went go, with their automation; visibility
/// sets and edit groups forget it. Returns the names of the sends that went.
pub fn keep_tracks(project: &mut Project, keep: &HashSet<TrackId>) -> Vec<String> {
    let tracks = std::mem::take(&mut project.tracks);
    project.tracks = prune(tracks, keep);
    let mut left = HashSet::new();
    walk(&project.tracks, &mut |t| _ = left.insert(t.id));
    project.props.sets.iter_mut().for_each(|set| set.shown.retain(|id| left.contains(id)));
    project.props.groups.iter_mut().for_each(|group| group.tracks.retain(|id| left.contains(id)));
    let mut lost = Vec::new();
    each_mut(&mut project.tracks, &mut |track| {
        let gone: Vec<_> = track.props.sends.iter().filter(|s| !left.contains(&s.to)).map(|s| s.id).collect();
        if gone.is_empty() {
            return;
        }
        lost.push(track.props.name.clone());
        track.props.sends.retain(|s| !gone.contains(&s.id));
        track.automation.lanes.retain(|lane| !matches!(&lane.target, AutoTarget::Send { send } if gone.contains(send)));
    });
    drop_unused_sources(project);
    lost
}

fn prune(tracks: Vec<Track>, keep: &HashSet<TrackId>) -> Vec<Track> {
    let mut out = Vec::new();
    for mut track in tracks {
        let children = prune(std::mem::take(&mut track.children), keep);
        if keep.contains(&track.id) {
            track.children = children;
            out.push(track);
        } else {
            // Lifted to the top, a track may play to outputs of its own; inside a folder it
            // plays to the folder.
            out.extend(children);
        }
    }
    out
}

/// What importing said: the sends that found no track and were left out, by the name of
/// the track they came from and the one they went to.
#[derive(Debug, Default, PartialEq)]
pub struct Imported {
    pub tracks: Vec<TrackId>,
    pub lost_sends: Vec<(String, String)>,
}

/// Brings the tracks of `from` in `keep` into the project, after the last selected track
/// (inside its folder) or at the end, with new ids all through, and selects them; a track
/// not kept takes nothing with it, as in `keep_tracks`. The caller takes out the items
/// when they are not wanted, and has the sources' files where this project finds them. A
/// source whose sound this project already has (the same hash) is that one. A send to a
/// track that comes along goes to it; to another, to the first track here of that name,
/// else it is left out. With `song`, the song of `from` takes the place of this one's.
pub fn import(t: &mut Txn, from: &Project, keep: &HashSet<TrackId>, song: bool) -> Result<Imported, Error> {
    let names: HashMap<TrackId, String> = from.all_tracks().into_iter().map(|t| (t.id, t.props.name.clone())).collect();
    let mut from = from.clone();
    from.tracks = prune(std::mem::take(&mut from.tracks), keep);
    drop_unused_sources(&mut from);
    let from = &from;
    // The sources: one already here by its sound is used as it is.
    let mut source_ids: HashMap<SourceId, SourceId> = HashMap::new();
    for source in &from.sources {
        match t.project().sources.iter().find(|s| s.hash == source.hash || s.id == source.id) {
            Some(here) if here.hash == source.hash => _ = source_ids.insert(source.id, here.id),
            Some(_) => {
                let fresh = Source { id: SourceId::new(), ..source.clone() };
                source_ids.insert(source.id, fresh.id);
                t.apply(Op::AddSource(fresh))?;
            }
            None => {
                source_ids.insert(source.id, source.id);
                t.apply(Op::AddSource(source.clone()))?;
            }
        }
    }
    // New ids, and where every old one went.
    let mut ids = HashMap::new();
    let mut copies: Vec<Track> = from.tracks.iter().map(|track| fresh(track, &mut ids)).collect();
    let here: Vec<(String, TrackId)> = t.project().all_tracks().into_iter().map(|t| (t.props.name.clone(), t.id)).collect();
    let mut lost_sends = Vec::new();
    each_mut(&mut copies, &mut |track| {
        let mut gone = Vec::new();
        for send in &mut track.props.sends {
            let name = names.get(&send.to).cloned().unwrap_or_default();
            match ids.get(&send.to).or_else(|| here.iter().find(|(n, _)| *n == name).map(|(_, id)| id)) {
                Some(to) => send.to = *to,
                None => {
                    gone.push(send.id);
                    lost_sends.push((track.props.name.clone(), name));
                }
            }
        }
        track.props.sends.retain(|s| !gone.contains(&s.id));
        track.automation.lanes.retain(|lane| !matches!(&lane.target, AutoTarget::Send { send } if gone.contains(send)));
        for lane in &mut track.lanes {
            for item in &mut lane.items {
                if let Content::Audio { source, .. } = &mut item.content {
                    *source = source_ids.get(source).copied().unwrap_or(*source);
                }
            }
        }
    });
    let slot = slot_below_selection(t);
    let mut added = Vec::new();
    for (n, track) in copies.into_iter().enumerate() {
        added.push(track.id);
        t.apply(Op::InsertTrack { slot: TrackSlot { index: slot.index + n, ..slot }, track })?;
    }
    if song {
        let props = ProjectProps {
            tempo: from.props.tempo.clone(),
            sections: from.props.sections.clone(),
            arrangements: from.props.arrangements.clone(),
            keys: from.props.keys.clone(),
            ..t.project().props.clone()
        };
        t.apply(Op::SetProject { props })?;
    }
    if !added.is_empty() {
        t.view.selection.tracks = added.iter().copied().collect();
        t.view.selection.items.clear();
    }
    Ok(Imported { tracks: added, lost_sends })
}

/// Below the last selected track, among its siblings; with none, at the end.
fn slot_below_selection(t: &Txn) -> TrackSlot {
    let flat = t.project().tracks_flat();
    let below = flat.iter().rev().map(|(track, _)| track.id).find(|id| t.view.selection.tracks.contains(id));
    match below.and_then(|id| t.project().slot_of(id)) {
        Some(slot) => TrackSlot { index: slot.index + 1, ..slot },
        None => TrackSlot { parent: Parent::Root, index: t.project().tracks.len() },
    }
}

/// A copy of `track` with new ids all through (its fx, sends, lanes, items, automation
/// and the tracks inside), the old track ids mapped to the new in `ids`.
fn fresh(track: &Track, ids: &mut HashMap<TrackId, TrackId>) -> Track {
    let mut copy = track.clone();
    copy.id = TrackId::new();
    ids.insert(track.id, copy.id);
    let fx: HashMap<_, _> =
        copy.props.fx.iter_mut().map(|slot| (std::mem::replace(&mut slot.id, moody_model::FxId::new()), slot.id)).collect();
    let sends: HashMap<_, _> =
        copy.props.sends.iter_mut().map(|send| (std::mem::replace(&mut send.id, moody_model::SendId::new()), send.id)).collect();
    for lane in &mut copy.automation.lanes {
        lane.id = moody_model::AutoId::new();
        match &mut lane.target {
            AutoTarget::Param { fx: id, .. } => *id = fx.get(id).copied().unwrap_or(*id),
            AutoTarget::Send { send } => *send = sends.get(send).copied().unwrap_or(*send),
            _ => {}
        }
    }
    for lane in &mut copy.lanes {
        lane.id = moody_model::LaneId::new();
        for item in &mut lane.items {
            item.id = moody_model::ItemId::new();
        }
    }
    copy.children = track.children.iter().map(|child| fresh(child, ids)).collect();
    copy
}

fn walk<'a>(tracks: &'a [Track], visit: &mut impl FnMut(&'a Track)) {
    for t in tracks {
        visit(t);
        walk(&t.children, visit);
    }
}

/// Visits every track, each before those inside it.
fn each_mut(tracks: &mut [Track], visit: &mut impl FnMut(&mut Track)) {
    for t in tracks {
        visit(t);
        each_mut(&mut t.children, visit);
    }
}
