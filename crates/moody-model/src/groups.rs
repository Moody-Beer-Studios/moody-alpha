//! Edit groups (D-7): tracks whose items are edited as one, sample-locked, so that the mics
//! of one performance (a drum kit's) never drift apart. A group is the tracks inside a
//! folder that says so (`TrackProps::edit_as_one`), or a set of tracks made by hand and
//! kept with the project (`EditGroup`); what "edited as one" means is moody-core's
//! (`groups.rs`).

use crate::{Error, GroupId, Project, Track, TrackId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EditGroup {
    pub id: GroupId,
    pub name: String,
    /// Its tracks, by id so that a rename or a move keeps them, in no particular order. A
    /// track that has been deleted is passed over where the group is used.
    pub tracks: Vec<TrackId>,
}

impl EditGroup {
    pub fn new(name: impl Into<String>, tracks: Vec<TrackId>) -> Self {
        Self { id: GroupId::new(), name: name.into(), tracks }
    }
}

/// An edit group as it is worked with, a folder's or one made by hand: two or more tracks
/// that exist, in the order of the track list.
#[derive(Clone, Debug, PartialEq)]
pub struct Grouped {
    /// The folder's name, or the name the group was given.
    pub name: String,
    /// The folder whose tracks they are; none for a group made by hand.
    pub folder: Option<TrackId>,
    pub tracks: Vec<TrackId>,
}

impl Project {
    /// The edit groups: those made by hand, then those of the folders edited as one. A
    /// track is in the group of the nearest folder above it that is edited as one, so such
    /// a folder inside another is a group of its own and a track is in one group at most.
    /// The folder comes before the hand: a track inside such a folder is in its group,
    /// whatever group made by hand still lists it.
    pub fn edit_groups(&self) -> Vec<Grouped> {
        fn walk(tracks: &[Track], above: Option<usize>, folders: &mut Vec<Grouped>) {
            for track in tracks {
                if let Some(n) = above {
                    folders[n].tracks.push(track.id);
                }
                let inside = match track.props.edit_as_one && !track.children.is_empty() {
                    true => {
                        folders.push(Grouped { name: track.props.name.clone(), folder: Some(track.id), tracks: Vec::new() });
                        Some(folders.len() - 1)
                    }
                    false => above,
                };
                walk(&track.children, inside, folders);
            }
        }
        let mut folders = Vec::new();
        walk(&self.tracks, None, &mut folders);
        let order: Vec<TrackId> = self.all_tracks().into_iter().map(|t| t.id).collect();
        let taken = |id: &TrackId| folders.iter().any(|f| f.tracks.contains(id));
        let by_hand = self.props.groups.iter().map(|g| Grouped {
            name: g.name.clone(),
            folder: None,
            tracks: order.iter().copied().filter(|id| g.tracks.contains(id) && !taken(id)).collect(),
        });
        let mut groups: Vec<Grouped> = by_hand.collect();
        groups.extend(folders);
        groups.retain(|g| g.tracks.len() >= 2);
        groups
    }

    /// The edit group `track` is in, and which of `edit_groups` it is.
    pub fn edit_group_of(&self, track: TrackId) -> Option<(usize, Grouped)> {
        self.edit_groups().into_iter().enumerate().find(|(_, g)| g.tracks.contains(&track))
    }

    /// The folder edited as one that `track` is inside: the nearest above it.
    pub fn edited_as_one_in(&self, track: TrackId) -> Option<&Track> {
        fn search<'a>(tracks: &'a [Track], above: Option<&'a Track>, id: TrackId) -> Option<Option<&'a Track>> {
            tracks.iter().find_map(|t| {
                if t.id == id {
                    return Some(above);
                }
                search(&t.children, if t.props.edit_as_one { Some(t) } else { above }, id)
            })
        }
        search(&self.tracks, None, track).flatten()
    }
}

/// Says why the groups cannot be kept: a name that is empty or used twice, an id used
/// twice, a track in two groups.
pub(crate) fn check(groups: &[EditGroup]) -> Result<(), Error> {
    for (n, group) in groups.iter().enumerate() {
        if group.name.trim().is_empty() {
            return Err(Error::Invalid("an edit group needs a name".into()));
        }
        let earlier = &groups[..n];
        if earlier.iter().any(|g| g.name.eq_ignore_ascii_case(&group.name)) {
            return Err(Error::Invalid(format!("there is already an edit group named \"{}\"", group.name)));
        }
        if earlier.iter().any(|g| g.id == group.id) {
            return Err(Error::Invalid(format!("edit group {} is there twice", group.id)));
        }
        for (m, track) in group.tracks.iter().enumerate() {
            if group.tracks[..m].contains(track) || earlier.iter().any(|g| g.tracks.contains(track)) {
                return Err(Error::Invalid(format!("track {track} is in an edit group twice")));
            }
        }
    }
    Ok(())
}
