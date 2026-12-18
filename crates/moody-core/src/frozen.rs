//! What an edit may not do to a frozen track (T-7): change what its frozen file holds, its
//! items, lanes, comps, polarity and fx, or arm it, so that nothing is lost or goes stale
//! by accident. The lanes of its fx are in the file too (X-7). Every transaction is checked here once, as comps are fitted: an action that
//! would do it is refused as a whole, saying which track and how to go on. Its fader, pan,
//! mute, solo, sends, name and colour stay free, and so does removing it.
//!
//! A frozen folder holds all that is inside it: of a track in it nothing that is heard may
//! change, its fader, pan, mute and solo too (a solo inside cannot be honoured: the tracks
//! beside it are in the same file), nor may a track come into the folder, leave it or go.
//! Free are the folder's own fader, pan, mute, solo and sends, as a frozen track's, and of
//! a send that leaves the folder its level, its mute and its lane, which play after the
//! files. No send may be turned to a track inside: nothing there hears it.

use crate::Error;
use moody_model::{
    AutoLane, AutoMode, AutoOwner, AutoTarget, Automation, ItemId, LaneId, Op, Parent, Project, Send, SendId, Track, TrackId,
    TrackProps,
};
use std::collections::{HashMap, HashSet};

/// A send as a frozen folder's files hold it: its id, where it goes, whether it is taken
/// before the fader and, unless it leaves the folder, its level (as bits) and mute.
type HeldSend = (SendId, TrackId, bool, Option<(u64, bool)>);

/// A track inside a frozen folder as a transaction began.
struct Inside {
    props: TrackProps,
    automation: Automation,
    /// The folder whose files it is in.
    folder: String,
    /// Its sends that leave the folder.
    leaving: Vec<SendId>,
}

/// The frozen tracks of a project as a transaction began, and what is theirs.
pub(crate) struct Frozen {
    tracks: HashMap<TrackId, TrackProps>,
    inside: HashMap<TrackId, Inside>,
    lanes: HashMap<LaneId, TrackId>,
    items: HashMap<ItemId, TrackId>,
    automation: HashMap<TrackId, Automation>,
    /// The sends there were, with where each went: one that is new to a track inside is refused.
    sends: HashSet<(SendId, TrackId)>,
}

impl Frozen {
    /// None when no track is frozen, which is the usual case and costs nothing more.
    pub(crate) fn of(project: &Project) -> Option<Frozen> {
        let all = project.all_tracks();
        if all.iter().all(|t| t.props.freeze.is_none()) {
            return None;
        }
        let mut out = Frozen {
            tracks: HashMap::new(),
            inside: HashMap::new(),
            lanes: HashMap::new(),
            items: HashMap::new(),
            automation: HashMap::new(),
            sends: HashSet::new(),
        };
        fn walk(tracks: &[Track], above: Option<(&Track, &HashSet<TrackId>)>, out: &mut Frozen) {
            for track in tracks {
                let own = |out: &mut Frozen| {
                    for lane in &track.lanes {
                        out.lanes.insert(lane.id, track.id);
                        out.items.extend(lane.items.iter().map(|i| (i.id, track.id)));
                    }
                };
                if let Some((folder, ids)) = above {
                    let leaving = track.props.sends.iter().filter(|s| !ids.contains(&s.to)).map(|s| s.id).collect();
                    let (props, automation, folder) = (track.props.clone(), track.automation.clone(), folder.props.name.clone());
                    out.inside.insert(track.id, Inside { props, automation, folder, leaving });
                    own(out);
                    walk(&track.children, above, out);
                } else if track.props.freeze.is_some() {
                    out.tracks.insert(track.id, track.props.clone());
                    out.automation.insert(track.id, track.automation.clone());
                    own(out);
                    let mut ids = HashSet::from([track.id]);
                    fn below(tracks: &[Track], ids: &mut HashSet<TrackId>) {
                        for t in tracks {
                            ids.insert(t.id);
                            below(&t.children, ids);
                        }
                    }
                    below(&track.children, &mut ids);
                    walk(&track.children, Some((track, &ids)), out);
                } else {
                    walk(&track.children, None, out);
                }
            }
        }
        walk(&project.tracks, None, &mut out);
        out.sends = all.iter().flat_map(|t| t.props.sends.iter().map(|s| (s.id, s.to))).collect();
        Some(out)
    }

    /// Refuses `ops` when one of them changes a frozen track, or a track inside a frozen
    /// folder, where it may not.
    pub(crate) fn check(&self, ops: &[Op]) -> Result<(), Error> {
        let held = |id: &TrackId| (self.tracks.contains_key(id) || self.inside.contains_key(id)).then_some(*id);
        let touched = ops.iter().find_map(|op| match op {
            Op::SetTrack { id, props } => {
                let own = self.tracks.get(id).filter(|was| props.freeze.is_some() && changes(was, props)).map(|_| *id);
                let inside = self.inside.get(id).filter(|was| was.changed(props)).map(|_| *id);
                // A send that is new, or turned, to a track inside a frozen folder.
                let fresh = props.sends.iter().filter(|s| !self.sends.contains(&(s.id, s.to)));
                own.or(inside).or_else(|| fresh.map(|s| s.to).find(|to| self.inside.contains_key(to)))
            }
            Op::InsertItem { lane, .. } | Op::RemoveLane(lane) | Op::SetLane { id: lane, .. } | Op::MoveLane { id: lane, .. } => {
                self.lanes.get(lane).copied()
            }
            Op::RemoveItem(item) => self.items.get(item).copied(),
            Op::SetItem(item) => self.items.get(&item.id).copied(),
            Op::InsertLane { track, .. } => held(track),
            // A track that comes into a frozen folder, or leaves it, changes its file.
            Op::InsertTrack { slot, .. } => match slot.parent {
                Parent::Track(parent) => held(&parent),
                Parent::Root => None,
            },
            Op::RemoveTrack(id) => self.inside.contains_key(id).then_some(*id),
            // The lanes of its fx and its controller lanes are in the file; those of its
            // fader, pan, mute and sends play after it and stay free.
            Op::SetAutomation { owner: AutoOwner::Track(id), automation } => {
                let own = self.automation.get(id).filter(|was| fx_lanes(was) != fx_lanes(automation)).map(|_| *id);
                own.or_else(|| {
                    self.inside.get(id).filter(|was| was.held_lanes(&was.automation) != was.held_lanes(automation)).map(|_| *id)
                })
            }
            _ => None,
        });
        match touched {
            Some(id) => Err(Error::Refused(match self.inside.get(&id) {
                Some(inside) => format!("“{}” is frozen with “{}”: unfreeze it there", inside.props.name, inside.folder),
                None => format!("“{}” is frozen: unfreeze it to change it", self.tracks.get(&id).map_or("", |p| p.name.as_str())),
            })),
            None => Ok(()),
        }
    }
}

impl Inside {
    /// Whether `now` changes what the folder's files hold of the track, or arms it.
    fn changed(&self, now: &TrackProps) -> bool {
        let was = &self.props;
        let mix = |p: &TrackProps| (p.gain_db, p.pan, p.mute, p.solo, p.freeze.clone());
        changes(was, now) || mix(was) != mix(now) || self.held_sends(was) != self.held_sends(now)
    }

    /// Its sends as the files hold them: of one that leaves the folder, that it is there,
    /// where it is taken and where it goes; its level and mute play after the files.
    fn held_sends(&self, props: &TrackProps) -> Vec<HeldSend> {
        let free = |s: &Send| self.leaving.contains(&s.id);
        props.sends.iter().map(|s| (s.id, s.to, s.pre, (!free(s)).then_some((s.gain_db.to_bits(), s.mute)))).collect()
    }

    /// Its automation as the files hold it: every lane but those of the sends that leave
    /// the folder, and its mode when there are any.
    fn held_lanes<'a>(&self, automation: &'a Automation) -> (Option<AutoMode>, Vec<&'a AutoLane>) {
        let free = |l: &AutoLane| matches!(&l.target, AutoTarget::Send { send } if self.leaving.contains(send));
        let lanes: Vec<&AutoLane> = automation.lanes.iter().filter(|l| !free(l)).collect();
        ((!lanes.is_empty()).then_some(automation.mode), lanes)
    }
}

/// What of a track's automation its frozen file holds: the lanes of its fx and of what its
/// instrument is sent (I-4), and its mode when it has any.
fn fx_lanes(automation: &Automation) -> (Option<AutoMode>, Vec<&AutoLane>) {
    let lanes: Vec<&AutoLane> = automation.lanes.iter().filter(|l| l.target.in_chain()).collect();
    ((!lanes.is_empty()).then_some(automation.mode), lanes)
}

/// Whether `now` changes what the file of a track frozen with `was` holds, or arms it.
fn changes(was: &TrackProps, now: &TrackProps) -> bool {
    // Sent to a port, its MIDI would be heard there and in the file.
    was.fx != now.fx
        || was.fx_bypass != now.fx_bypass
        || was.phase != now.phase
        || was.format != now.format
        || (now.armed && !was.armed)
        || (now.midi_out.is_some() && was.midi_out != now.midi_out)
}
