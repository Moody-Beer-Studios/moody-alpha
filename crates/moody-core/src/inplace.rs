//! Putting items rendered in place (D-12) into the document: the rendered files of a
//! track are items marked `rendered`, so that they play after the track's fx, and each
//! lands as a recording does (R-5): on the first lane free where it lies, playing from
//! its start to the end of its tail. What they were rendered from is cut at their ends and
//! muted, and so kept: choosing it again (or undo) brings it back. The render itself runs
//! in the background (`moody_engine::inplace`); this is the one undo step at its end.

use crate::Error;
use crate::session::{Session, View};
use moody_model::{Item, ItemId, Op, Project, Source, TrackId};

/// One rendered file for a track: where it goes and what it is called.
#[derive(Clone, Debug, PartialEq)]
pub struct Rendered {
    pub track: TrackId,
    /// The file, not yet among the project's sources.
    pub source: Source,
    /// Where the item starts: where the file's first frame belongs.
    pub start: f64,
    /// How long the item is: the run and the tail that is heard of it.
    pub len: f64,
    pub name: String,
}

/// Why the items of `track` cannot be rendered in place while its edit group is at work, if
/// they cannot. A render is one track's: through its own fx, with a tail as long as they
/// ring. Its items on that track alone would set the group's lanes apart, so that every
/// later choice of take there is refused; rendering every track of the group would
/// not line up either, each tail being its own length. Suspended (`group.toggle_suspended`), one track is
/// edited alone, as any edit then is.
pub fn in_place_refusal(session: &Session, track: TrackId) -> Option<String> {
    refusal(session.project(), session.view(), session.key("group.toggle_suspended"), track)
}

/// `key` suspends edit groups, as the user sees it.
fn refusal(project: &Project, view: &View, key: Option<&str>, track: TrackId) -> Option<String> {
    let groups = crate::groups::active(project, view);
    groups.iter().find(|g| g.tracks.contains(&track))?;
    let name = |id: TrackId| project.track(id).map_or_else(String::new, |t| t.props.name.clone());
    let (_, group) = project.edit_group_of(track)?;
    let key = key.map(|key| format!(" ({key})")).unwrap_or_default();
    Some(format!(
        "“{}” is in the edit group “{}”, whose takes would come apart: suspend edit groups{key} to render it in place alone",
        name(track),
        group.name
    ))
}

/// Adds rendered files as items, each landing as a recording does, as one undo step named
/// `title`, and selects the new items. Refused for a track whose edit group is at work
/// (`in_place_refusal`), as groups may have been resumed while it rendered.
pub fn add_rendered(session: &mut Session, title: &str, rendered: Vec<Rendered>) -> Result<Vec<ItemId>, Error> {
    session.edit(title, |t| {
        let mut tracks: Vec<TrackId> = Vec::new();
        for r in &rendered {
            if !tracks.contains(&r.track) && t.project().track(r.track).is_some() {
                if let Some(why) = refusal(t.project(), t.view, t.keys.get("group.toggle_suspended").map(String::as_str), r.track)
                {
                    return Err(Error::Refused(why));
                }
                tracks.push(r.track);
            }
        }
        let mut added = Vec::new();
        for track in tracks {
            for r in rendered.iter().filter(|r| r.track == track) {
                let mut item = Item::new(r.source.id, r.start, r.len, 0.0);
                (item.rendered, item.name) = (true, Some(r.name.clone()));
                t.apply(Op::AddSource(r.source.clone()))?;
                added.push(item.id);
                crate::takes::land(t, track, item)?;
            }
        }
        if added.is_empty() {
            return Err(Error::Refused("the tracks rendered are gone".into()));
        }
        t.view.selection.items = added.iter().copied().collect();
        Ok(added)
    })
}
