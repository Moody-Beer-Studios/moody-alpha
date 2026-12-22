//! Edit groups (D-7): every edit to an item of a grouped track is made the same, to the
//! sample, on the items lined up with it on the other tracks of the group, so the mics of a
//! drum kit keep their phase.
//!
//! A group is the tracks inside a folder that is edited as one (`track.toggle_edit_as_one`)
//! or one made by hand (`group.toggle`); `Project::edit_groups` answers for both, so all
//! here is the same for either. The tracks of a folder's group are also armed together.
//!
//! How it is done, once for every action rather than in each one:
//!
//! - Every action is declared here (`LOCKS`) as free, or locked by how it finds what it
//!   works on: the selection (`Selection`: `Txn::selected_items` and its kin then also hand
//!   out the counterparts), the selected tracks (`Tracks`), or ids in its arguments (`Args`:
//!   the action runs once per track of the group, with the ids turned into those of the
//!   counterparts, all found before the first run). A unit test fails while an action of the
//!   registry is not declared, so a new one has to say.
//! - Afterwards `Snapshot::check` compares what the edit did on each track of the group:
//!   items that lined up still line up, with the same fades, mute, direction, timebase and
//!   the same change of offset; a piece made from one has its counterparts. Anything
//!   else refuses the whole edit, naming the track, so an
//!   edit is never made on some tracks of a group and not on others (a trim stopped by the
//!   end of one track's file, say).
//! - Snapping is the window's, done once on the item under the pointer; actions get a
//!   distance or a place and give all the same.
//!
//! A counterpart is an item on another track of the group, on the lane at the same place
//! (the first lane, the second, …), that starts and ends within `NEAR` of it. A track with nothing
//! there takes no part. A track with something there that does not line up refuses the edit:
//! cutting it to fit would split what was not split (P2), and leaving it would break phase.

use crate::Error;
use crate::actions::{ActionDef, GLOBAL, edit, has_tracks};
use crate::args::{Args, Param};
use crate::session::{Selection, Session, Txn, View};
use moody_model::{EditGroup, Fade, Item, ItemId, Lane, LaneId, Op, Project, StretchMode, Timebase, Track, TrackId};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

/// Within this two edges are the same: far under a sample at any rate (5 µs at 192 kHz).
pub const NEAR: f64 = 1e-6;

/// What a refusal tells the user to do, with the key that does it as the frontend shows it
/// (`Session::set_keys`), where there is one.
pub(crate) fn suspend(keys: &HashMap<String, String>) -> String {
    match keys.get("group.toggle_suspended") {
        Some(key) => format!("suspend edit groups ({key}) to edit one track alone"),
        None => "suspend edit groups to edit one track alone".into(),
    }
}

/// How an action finds what it works on, for locking it to its edit group.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Lock {
    /// Not an edit of items, or one each item keeps to itself (its gain, name, colour).
    Free,
    /// Works on the selected items; their counterparts are worked on too.
    Selection,
    /// Works on the selected tracks; the tracks of their groups are worked on too.
    Tracks,
    /// Names what it works on in these arguments (ids of items, lanes, tracks).
    Args(&'static [&'static str]),
}

use Lock::{Args as Ids, Free, Selection as Sel, Tracks};

/// Every action and how it is locked. Free unless an item's place, length, content, fades
/// or take structure could come apart from its counterparts'. Gain, names and transient
/// sensitivity are each item's own: mics are balanced by their levels.
const LOCKS: &[(&str, Lock)] = &[
    ("item.split_at_cursor", Sel),
    ("item.split_at_range", Sel),
    ("item.split_at", Sel),
    ("item.split_at_transients", Sel),
    ("item.remove_silence", Sel),
    ("track.remove_silence", Tracks),
    ("item.delete", Sel),
    ("item.move_by", Sel),
    ("item.duplicate", Sel),
    ("item.duplicate_to", Sel),
    ("item.glue", Sel),
    ("item.trim_start_to_cursor", Sel),
    ("item.trim_end_to_cursor", Sel),
    ("item.trim_by", Sel),
    ("item.slip_by", Sel),
    ("item.set_fade_in", Sel),
    ("item.set_fade_out", Sel),
    ("item.toggle_mute", Sel),
    ("item.toggle_reverse", Sel),
    ("item.toggle_varispeed", Sel),
    ("item.stretch_as_general", Sel),
    ("item.stretch_as_voice", Sel),
    ("item.stretch_as_chords", Sel),
    ("item.set_timebase", Sel),
    ("item.crossfade", Sel),
    ("crossfade.set_length", Sel),
    ("crossfade.set_shape", Sel),
    ("crossfade.set", Ids(&["earlier"])),
    ("lanes.activate", Ids(&["lane"])),
    ("lanes.choose", Ids(&["item"])),
    ("lanes.move_cut", Ids(&["left", "right"])),
    ("lanes.set_cut_fade", Ids(&["left", "right"])),
    ("lanes.clean_up", Tracks),
    ("lane.move_item", Ids(&["item", "lane", "track"])),
    ("lane.copy_item", Ids(&["item", "lane", "track"])),
    ("lane.move", Ids(&["lane"])),
    ("item.add_warp_marker", Ids(&["item"])),
    ("item.move_warp_marker", Ids(&["item"])),
    ("item.remove_warp_marker", Ids(&["item"])),
    ("item.clear_warp", Sel),
    ("item.set_stretch", Sel),
    ("item.adjust_rate", Sel),
    ("item.adjust_pitch", Sel),
    ("item.set_pitch", Sel),
    ("item.stretch_to", Ids(&["item"])),
    ("item.quantize_transients", Sel),
    ("item.align_to_track", Sel),
];

/// The other names of the group actions (see `ActionDef::also`).
pub(crate) const ALSO: &[(&str, &str)] = &[
    ("group.toggle", "edit group, link tracks, group tracks, ungroup, drums, multitrack, phase lock"),
    ("group.remove_tracks", "ungroup, unlink, leave group, edit group"),
    ("group.rename", "name edit group, label group"),
    ("group.toggle_suspended", "suspend group, resume group, edit alone, unlink for now, bypass group, groups off"),
    (
        "track.toggle_edit_as_one",
        "edit group, folder group, link tracks, group recorded tracks, drums, multitrack, phase lock, arm together, dry and wet",
    ),
];

/// The rows a move of the selection may go: none while it reaches into an edit group,
/// whose items move in time only, so they stay on their tracks beside each other.
pub(crate) fn in_time_only(t: &Txn, rows: i64) -> i64 {
    if t.reach.is_some() { 0 } else { rows }
}

pub(crate) fn lock_of(id: &str) -> Lock {
    LOCKS.iter().find(|(name, _)| *name == id).map_or(Free, |(_, lock)| *lock)
}

pub(crate) fn actions() -> Vec<ActionDef> {
    const RENAME: &[Param] =
        &[Param::text("group", "An edit group: its name or its id", None), Param::text("name", "The new name", None)];
    vec![
        edit("group.toggle", "Group or ungroup tracks for editing", GLOBAL, &[], has_tracks, toggle),
        edit("group.remove_tracks", "Take tracks out of their edit group", GLOBAL, &[], in_group, |t, _| {
            let selected: Vec<TrackId> = t.view.selection.tracks.iter().copied().collect();
            edit_groups(t, |groups| take_out(groups, &selected))
        }),
        edit("group.rename", "Rename an edit group", GLOBAL, RENAME, has_groups_by_hand, rename),
        edit("group.toggle_suspended", "Suspend or resume edit groups", GLOBAL, &[], has_groups, |t, _| {
            t.view.groups_suspended = !t.view.groups_suspended;
            Ok(())
        }),
        edit("track.toggle_edit_as_one", "Edit a folder's tracks as one or each alone", GLOBAL, &[], has_folder, edit_as_one),
    ]
}

/// The free and locked actions that are not declared, for the test that keeps `LOCKS`
/// complete: every action that is not here is free, and must say so in `FREE`.
#[cfg(test)]
const FREE: &[&str] = &[
    // Slices of one item to a new track of their own: the group's other items are not sliced.
    "item.slice_to_pads",
    // An empty item for the Draw tool, on the one track it is drawn on.
    "item.add_midi",
    "item.set_gain",
    "item.set_gains",
    "item.adjust_gain",
    // The gain line is the item's alone, as its gain is (16a).
    "item.add_gain_point",
    "item.move_gain_point",
    "item.remove_gain_point",
    "item.clear_gain_line",
    "item.set_gain_line",
    "item.raise_gain_over",
    "item.reset_gain_over",
    "item.mute_gain_over",
    // So are the pitch edits of its sung notes: a shift of one mic is not shared (16a).
    "pitch.set_notes",
    "pitch.shift_notes",
    "pitch.shift_formants",
    "pitch.as_sung",
    "pitch.correct",
    "pitch.adjust_ends",
    "pitch.split_note",
    "pitch.join_notes",
    "pitch.move_cut",
    // A note's stretch and move are made from that item's own notes, which a counterpart
    // need not have.
    "pitch.stretch_note",
    "pitch.move_notes",
    "item.even_out_levels",
    "item.even_out_words",
    "item.rename",
    "item.set_transient_sensitivity",
    "lane.rename",
    "lane.audition",
    // Showing and hiding lanes changes nothing in the document.
    "lanes.toggle",
    "lanes.toggle_all",
    "track.toggle_open",
];

fn has_groups(s: &Session) -> bool {
    has_groups_by_hand(s) || s.project().all_tracks().iter().any(|t| t.props.edit_as_one && !t.children.is_empty())
}

fn has_groups_by_hand(s: &Session) -> bool {
    !s.project().props.groups.is_empty()
}

fn has_folder(s: &Session) -> bool {
    s.view().selection.tracks.iter().any(|id| s.project().track(*id).is_some_and(|t| !t.children.is_empty()))
}

fn in_group(s: &Session) -> bool {
    let groups = &s.project().props.groups;
    s.view().selection.tracks.iter().any(|t| groups.iter().any(|g| g.tracks.contains(t)))
}

/// The project's groups as they are worked with (`Project::edit_groups`). None while groups
/// are suspended.
pub(crate) fn active(project: &Project, view: &View) -> Vec<Group> {
    if view.groups_suspended {
        return Vec::new();
    }
    project.edit_groups()
}

pub(crate) use moody_model::Grouped as Group;

fn group_of(groups: &[Group], track: TrackId) -> Option<&Group> {
    groups.iter().find(|g| g.tracks.contains(&track))
}

/// What is on another track of the group where something is.
enum Found<T> {
    /// It lines up.
    Same(T),
    /// Nothing is there: the track takes no part.
    Nothing,
    /// Something is there that does not line up.
    Mismatch,
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= NEAR
}

/// The item on `track`'s lane at `lane` (counted from 0) lined up with `item`.
fn counterpart<'a>(track: &'a Track, lane: usize, item: &Item) -> Found<&'a Item> {
    let Some(lane) = track.lanes.get(lane) else {
        return if track.items().any(|i| overlaps(i.start, i.end(), item.start, item.end())) && lane > 0 {
            Found::Mismatch
        } else {
            Found::Nothing
        };
    };
    if let Some(found) = likest(lane.items.iter().filter(|i| same(i.start, item.start) && same(i.len, item.len)), item) {
        return Found::Same(found);
    }
    match lane.items.iter().any(|i| overlaps(i.start, i.end(), item.start, item.end())) {
        true => Found::Mismatch,
        false => Found::Nothing,
    }
}

/// Of items in the same place (a copy dropped onto its original), the one most like
/// `item`: heard the same, then playing the same stretch of its file.
fn likest<'a>(items: impl Iterator<Item = &'a Item>, item: &Item) -> Option<&'a Item> {
    let alike = |i: &Item| (same_heard(i, item), i.offset().zip(item.offset()).is_some_and(|(a, b)| same(a, b)));
    items.max_by_key(|i| alike(i))
}

fn overlaps(a0: f64, a1: f64, b0: f64, b1: f64) -> bool {
    a1.min(b1) - a0.max(b0) > NEAR
}

fn place_of(track: &Track, lane: LaneId) -> usize {
    track.lanes.iter().position(|l| l.id == lane).unwrap_or(0)
}

fn name(project: &Project, track: TrackId) -> String {
    project.track(track).map_or_else(String::new, |t| t.props.name.clone())
}

fn mismatch(project: &Project, member: TrackId, of: TrackId, suspend: &str) -> Error {
    Error::Refused(format!(
        "“{}” has an item here that does not line up with the one on “{}” (same edit group): {suspend}",
        name(project, member),
        name(project, of)
    ))
}

/// What a selection reaches through the groups: the counterparts of its items, and for
/// each counterpart item the selected one it stands beside.
#[derive(Clone, Debug, Default)]
pub struct Reach {
    pub(crate) items: BTreeSet<ItemId>,
    pub(crate) leader: HashMap<ItemId, ItemId>,
}

/// The counterparts of `selection` on the other tracks of its groups. With `strict`, a
/// track where something does not line up refuses, saying `suspend`; otherwise it is passed
/// over.
fn reach(project: &Project, groups: &[Group], selection: &Selection, strict: bool, suspend: &str) -> Result<Reach, Error> {
    let mut reach = Reach::default();
    let tracks = project.tracks_flat();
    let track = |id: TrackId| tracks.iter().find(|(t, _)| t.id == id).map(|(t, _)| *t);
    for (own, _) in &tracks {
        let Some(group) = group_of(groups, own.id) else { continue };
        let others = group.tracks.iter().filter(|id| **id != own.id).filter_map(|id| track(*id));
        let items: Vec<(usize, &Item)> = own
            .lanes
            .iter()
            .enumerate()
            .flat_map(|(n, l)| l.items.iter().map(move |i| (n, i)))
            .filter(|(_, i)| selection.items.contains(&i.id))
            .collect();
        if items.is_empty() {
            continue;
        }
        for other in others {
            for (lane, item) in &items {
                match counterpart(other, *lane, item) {
                    Found::Same(found) => {
                        if !selection.items.contains(&found.id) {
                            reach.items.insert(found.id);
                            reach.leader.entry(found.id).or_insert(item.id);
                        }
                    }
                    Found::Nothing => {}
                    Found::Mismatch if strict => return Err(mismatch(project, other.id, own.id, suspend)),
                    Found::Mismatch => {}
                }
            }
        }
    }
    Ok(reach)
}

impl Session {
    /// The selection as the window shows it: with the counterparts of the selected items
    /// on the other tracks of their edit groups, which a locked edit works on too.
    pub fn group_selection(&self) -> Selection {
        let mut selection = self.view().selection.clone();
        let groups = active(self.project(), self.view());
        if groups.is_empty() {
            return selection;
        }
        if let Ok(reach) = reach(self.project(), &groups, &selection, false, "") {
            selection.items.extend(reach.items);
        }
        selection
    }

    /// Where `item.split_at` at `at` would cut with `items` selected: their counterparts
    /// in edit groups are cut too, and unless `exact` the cut goes just before the attack of
    /// a note near it in any of them (D-17). None when none of them can be cut there.
    pub fn split_lands(&self, items: &BTreeSet<ItemId>, at: f64, exact: bool) -> Option<f64> {
        let mut selection = Selection { items: items.clone(), ..Selection::default() };
        let groups = active(self.project(), self.view());
        if !groups.is_empty()
            && let Ok(reach) = reach(self.project(), &groups, &selection, false, "")
        {
            selection.items.extend(reach.items);
        }
        let project = self.project();
        let targets: Vec<&Item> = selection
            .items
            .iter()
            .filter_map(|id| project.item(*id))
            .map(|found| found.item)
            .filter(|i| i.can_split_at(at))
            .collect();
        match (targets.is_empty(), exact) {
            (true, _) => None,
            (false, true) => Some(at),
            (false, false) => Some(crate::actions::split_lands(self.analyses(), &project.props.tempo, &targets, at)),
        }
    }

    /// The edit group `track` is in, a folder's or one made by hand, and which of the
    /// project's it is.
    pub fn group_of(&self, track: TrackId) -> Option<(Group, usize)> {
        self.project().edit_group_of(track).map(|(n, group)| (group, n))
    }
}

/// Runs the action `def` as its lock says: on its own when no edit group is concerned,
/// else on the group, checked afterwards.
pub(crate) fn run(
    t: &mut Txn,
    def: &ActionDef,
    f: fn(&mut Txn, &Args) -> Result<(), Error>,
    raw: &Value,
    args: &Args,
) -> Result<(), Error> {
    let groups = active(t.project(), t.view);
    if groups.is_empty() {
        return f(t, args);
    }
    let suspend = suspend(t.keys);
    match lock_of(def.id) {
        Free => f(t, args),
        Sel => {
            let reach = reach(t.project(), &groups, &t.view.selection, true, &suspend)?;
            if reach.items.is_empty() {
                return f(t, args);
            }
            let before = Snapshot::of(t.project(), &groups);
            t.reach = Some(reach);
            let result = f(t, args);
            t.reach = None;
            result?;
            if raw.get("tracks").and_then(Value::as_f64).is_some_and(|rows| rows.round() != 0.0) {
                t.view.note = Some(format!("an edit group moves in time only, on its own tracks: {suspend}"));
            }
            before.check(t.project(), &suspend)?;
            before.say_hidden(t);
            Ok(())
        }
        Tracks => {
            let own = t.view.selection.tracks.clone();
            let reached: Vec<TrackId> =
                own.iter().filter_map(|id| group_of(&groups, *id)).flat_map(|g| g.tracks.iter().copied()).collect();
            if reached.iter().all(|id| own.contains(id)) {
                return f(t, args);
            }
            let before = Snapshot::of(t.project(), &groups);
            t.view.selection.tracks.extend(reached);
            let result = f(t, args);
            t.view.selection.tracks = own;
            result?;
            before.check(t.project(), &suspend)?;
            before.say_hidden(t);
            Ok(())
        }
        Ids(names) => {
            let runs = mapped(t.project(), &groups, raw, names, &suspend)?;
            if runs.len() <= 1 {
                return f(t, args);
            }
            let before = Snapshot::of(t.project(), &groups);
            for (n, raw) in runs.into_iter().enumerate() {
                let args = Args::parse(def.params, &raw).map_err(|why| Error::Args { action: def.id, why })?;
                match f(t, &args) {
                    // Refused on a counterpart (a warp marker on the notes of a trigger
                    // beside its mics): say which track, since it is not the one edited.
                    Err(Error::Refused(why)) if n > 0 => {
                        let track = home_of(t.project(), &raw, names).map_or_else(String::new, |id| name(t.project(), id));
                        return Err(Error::Refused(format!("“{track}”, in the same edit group: {why}; {suspend}")));
                    }
                    other => other?,
                }
            }
            before.check(t.project(), &suspend)?;
            before.say_hidden(t);
            Ok(())
        }
    }
}

/// The track of the first thing `raw` names in `names` (an item, a lane, a track).
fn home_of(project: &Project, raw: &Value, names: &[&str]) -> Option<TrackId> {
    names.iter().find_map(|name| {
        let id = raw.get(name).and_then(Value::as_str)?;
        let item = id.parse::<ItemId>().ok().and_then(|id| project.item(id)).map(|f| f.track.id);
        let lane = || id.parse::<LaneId>().ok().and_then(|id| project.lane(id)).map(|(t, _)| t.id);
        let track = || id.parse::<TrackId>().ok().filter(|id| project.track(*id).is_some());
        item.or_else(lane).or_else(track)
    })
}

/// The arguments of an action that names its targets in `names`, once for each track of
/// the group of what they name, the ids turned into those of each track's counterparts:
/// the track named first, then the others in order. Only the first when no group is
/// concerned.
fn mapped(project: &Project, groups: &[Group], raw: &Value, names: &[&str], suspend: &str) -> Result<Vec<Value>, Error> {
    let text = |name: &str| raw.get(name).and_then(Value::as_str).unwrap_or("");
    // What is named, and on which track.
    enum Named<'a> {
        Item(usize, &'a Item),
        Lane(usize),
        Track,
    }
    let mut named: Vec<(&str, TrackId, Named)> = Vec::new();
    for name in names {
        let id = text(name);
        if let Ok(id) = id.parse::<ItemId>()
            && let Some(found) = project.item(id)
        {
            named.push((name, found.track.id, Named::Item(place_of(found.track, found.lane.id), found.item)));
        } else if let Ok(id) = id.parse::<LaneId>()
            && let Some((track, lane)) = project.lane(id)
        {
            named.push((name, track.id, Named::Lane(place_of(track, lane.id))));
        } else if let Ok(id) = id.parse::<TrackId>()
            && project.track(id).is_some()
        {
            named.push((name, id, Named::Track));
        }
    }
    let Some(&(_, home, _)) = named.first() else { return Ok(vec![raw.clone()]) };
    let Some(group) = group_of(groups, home) else { return Ok(vec![raw.clone()]) };
    // A take that goes to another track leaves its group behind.
    if let Some((_, away, _)) = named.iter().find(|(_, track, _)| *track != home) {
        return Err(Error::Refused(format!(
            "a take of an edit group stays on its track: {suspend} and move it to “{}”",
            name(project, *away)
        )));
    }
    let mut runs = vec![raw.clone()];
    'members: for member in group.tracks.iter().filter(|id| **id != home) {
        let track = project.track(*member).expect("a group's tracks exist");
        let mut args = raw.clone();
        for (name, _, what) in &named {
            let id = match what {
                Named::Item(lane, item) => match counterpart(track, *lane, item) {
                    Found::Same(found) => found.id.to_string(),
                    Found::Nothing => continue 'members,
                    Found::Mismatch => return Err(mismatch(project, *member, home, suspend)),
                },
                Named::Lane(lane) => match track.lanes.get(*lane) {
                    Some(found) => found.id.to_string(),
                    // A track with no takes takes no part in what is done to takes.
                    None if track.lanes.len() == 1 => continue 'members,
                    None => {
                        return Err(Error::Refused(format!(
                            "“{}” has other takes than “{}”, its edit group: {suspend}",
                            track.props.name,
                            self::name(project, home)
                        )));
                    }
                },
                // A track named is named for its takes.
                Named::Track if track.lanes.len() == 1 => continue 'members,
                Named::Track => member.to_string(),
            };
            args[*name] = Value::String(id);
        }
        runs.push(args);
    }
    Ok(runs)
}

/// The tracks of the groups as they were before an edit, to check it by.
struct Snapshot {
    groups: Vec<Group>,
    tracks: HashMap<TrackId, Held>,
}

/// What of a track an edit group keeps lined up.
struct Held {
    name: String,
    lanes: Vec<Lane>,
}

impl Held {
    fn of(track: &Track) -> Held {
        Held { name: track.props.name.clone(), lanes: track.lanes.clone() }
    }
}

/// Items on the tracks of a group that line up: one per track at most.
type Tuple<'a> = Vec<(TrackId, usize, &'a Item)>;

fn tuples<'a>(group: &Group, tracks: &'a HashMap<TrackId, Held>) -> Vec<Tuple<'a>> {
    let mut out: Vec<Tuple> = Vec::new();
    for id in &group.tracks {
        let Some(held) = tracks.get(id) else { continue };
        for (n, lane) in held.lanes.iter().enumerate() {
            for item in &lane.items {
                let fits = |t: &Tuple| {
                    let (_, l, first) = t[0];
                    l == n && same(first.start, item.start) && same(first.len, item.len) && t.iter().all(|(o, _, _)| o != id)
                };
                // As `counterpart` picks among items in one place.
                let firsts = out.iter().filter(|t| fits(t)).map(|t| t[0].2);
                let pick = likest(firsts, item).map(|first| first.id);
                match out.iter_mut().find(|t| Some(t[0].2.id) == pick) {
                    Some(tuple) => tuple.push((*id, n, item)),
                    None => out.push(vec![(*id, n, item)]),
                }
            }
        }
    }
    out.retain(|t| t.len() >= 2);
    out
}

/// What an item's counterparts must share, besides its place: what is heard of it.
fn heard(item: &Item) -> (Fade, Fade, bool, bool, bool, StretchMode, Timebase) {
    (item.fade_in, item.fade_out, item.mute, item.reversed, item.varispeed, item.stretch_mode, item.timebase)
}

impl Snapshot {
    /// Says how many hidden tracks the edit changed through their groups, as a time edit
    /// does: phase comes before sight, so they were edited, and the user should know.
    fn say_hidden(&self, t: &mut Txn) {
        let project = t.project();
        let hidden = t.view.hidden_tracks(project);
        let changed =
            hidden.iter().filter(|track| self.tracks.get(&track.id).is_some_and(|was| was.lanes != track.lanes)).count();
        let said = match changed {
            0 => return,
            1 => "1 hidden track changed too".to_string(),
            n => format!("{n} hidden tracks changed too"),
        };
        t.view.note = Some(match t.view.note.take() {
            Some(note) if !note.is_empty() => format!("{note}; {said}"),
            _ => said,
        });
    }

    fn of(project: &Project, groups: &[Group]) -> Snapshot {
        let tracks =
            groups.iter().flat_map(|g| &g.tracks).filter_map(|id| project.track(*id)).map(|t| (t.id, Held::of(t))).collect();
        Snapshot { groups: groups.to_vec(), tracks }
    }

    /// Refuses the edit when it was not made the same on every track of a group, saying
    /// `suspend`.
    fn check(&self, project: &Project, suspend: &str) -> Result<(), Error> {
        let now: HashMap<TrackId, Held> =
            self.tracks.keys().filter_map(|id| project.track(*id)).map(|t| (t.id, Held::of(t))).collect();
        let refuse = |track: TrackId| {
            let name = self.tracks.get(&track).map_or("", |h| h.name.as_str());
            Err(Error::Refused(format!(
                "the edit cannot be made the same on “{name}” as on the rest of its edit group, so it was not made: {suspend}"
            )))
        };
        for group in &self.groups {
            // Where each item of the group is now.
            let mut found: HashMap<ItemId, (TrackId, usize, &Item)> = HashMap::new();
            for id in &group.tracks {
                let Some(held) = now.get(id) else { continue };
                for (n, lane) in held.lanes.iter().enumerate() {
                    found.extend(lane.items.iter().map(|i| (i.id, (*id, n, i))));
                }
            }
            let tuples = tuples(group, &self.tracks);
            for tuple in &tuples {
                let after: Vec<Option<&(TrackId, usize, &Item)>> =
                    tuple.iter().map(|(track, _, item)| found.get(&item.id).filter(|f| f.0 == *track)).collect();
                if after.iter().all(Option::is_none) {
                    continue;
                }
                if let Some(n) = after.iter().position(Option::is_none) {
                    return refuse(tuple[n].0);
                }
                let after: Vec<_> = after.into_iter().flatten().collect();
                let (_, lane, first) = after[0];
                let (_, _, was) = tuple[0];
                let heard_alike = tuple.iter().all(|(_, _, i)| heard(i) == heard(was));
                let warped_alike = tuple.iter().all(|(_, _, i)| same_warp(i, was));
                for (k, (track, l, item)) in after.iter().enumerate() {
                    let before = tuple[k].2;
                    // A click item has no file to slip: what it plays never shifts.
                    let shift = |i: &Item, b: &Item| i.offset().zip(b.offset()).map_or(0.0, |(a, b)| a - b);
                    let moved_alike = same(shift(item, before), shift(first, was));
                    if l != lane
                        || !same(item.start, first.start)
                        || !same(item.len, first.len)
                        || !moved_alike
                        || (heard_alike && !same_heard(item, first))
                        || (warped_alike && !same_warp(item, first))
                    {
                        return refuse(*track);
                    }
                }
            }
            // A piece made from an item (a split, a copy) has the counterparts it had.
            let ids: BTreeSet<ItemId> =
                self.tracks.values().flat_map(|h| h.lanes.iter().flat_map(|l| l.items.iter().map(|i| i.id))).collect();
            let fresh: Vec<&(TrackId, usize, &Item)> = found.values().filter(|(_, _, i)| !ids.contains(&i.id)).collect();
            for (track, lane, item) in &fresh {
                let Some(from) = self.tracks.get(track).and_then(|h| made_from(h, item)) else { continue };
                let Some(tuple) = tuples.iter().find(|t| t.iter().any(|(_, _, i)| i.id == from)) else { continue };
                let heard_alike = tuple.iter().all(|(_, _, i)| heard(i) == heard(tuple[0].2));
                for (other, _, _) in tuple.iter().filter(|(o, _, _)| o != track) {
                    let lined = fresh.iter().any(|(o, l, i)| {
                        o == other
                            && l == lane
                            && same(i.start, item.start)
                            && same(i.len, item.len)
                            && (!heard_alike || same_heard(i, item))
                    });
                    // Notes do not crossfade, so a MIDI item may be one where the audio
                    // beside it is a piece for each take: it lines up by reaching over
                    // them.
                    let covered = !item.is_midi()
                        && fresh.iter().any(|(o, l, i)| {
                            o == other && l == lane && i.is_midi() && i.start <= item.start + NEAR && i.end() >= item.end() - NEAR
                        });
                    if !lined && !covered {
                        return refuse(*other);
                    }
                }
            }
        }
        Ok(())
    }
}

fn same_heard(a: &Item, b: &Item) -> bool {
    let fade = |x: &Fade, y: &Fade| same(x.len, y.len) && x.shape == y.shape && same(x.bend, y.bend);
    // A MIDI item has no fades, is never reversed and always musical: beside audio (a
    // trigger track grouped with its mics) only what both have is compared.
    if a.is_midi() != b.is_midi() {
        return a.mute == b.mute;
    }
    fade(&a.fade_in, &b.fade_in)
        && fade(&a.fade_out, &b.fade_out)
        && a.mute == b.mute
        && a.reversed == b.reversed
        && a.varispeed == b.varispeed
        && a.stretch_mode == b.stretch_mode
        && a.timebase == b.timebase
}

/// Whether two items play their sources through the same warp map (D-10), each in its own
/// frame: the same markers, moved by the difference of their offsets.
fn same_warp(a: &Item, b: &Item) -> bool {
    let (Some(oa), Some(ob)) = (a.offset(), b.offset()) else { return a.warp == b.warp };
    let (ma, mb) = (a.warp.shifted(-oa), b.warp.shifted(-ob));
    ma.markers().len() == mb.markers().len()
        && ma.markers().iter().zip(mb.markers()).all(|(x, y)| same(x.at, y.at) && same(x.src, y.src))
}

/// The item of `held` that `item`, new, was made from: one of the same source whose stretch
/// of it overlaps.
fn made_from(held: &Held, item: &Item) -> Option<ItemId> {
    let (source, offset) = (item.source()?, item.offset()?);
    let items = held.lanes.iter().flat_map(|l| &l.items);
    let from = items.filter(|i| i.source() == Some(source)).find(|i| {
        let o = i.offset().unwrap_or(0.0);
        overlaps(o, o + i.len, offset, offset + item.len)
    });
    from.map(|i| i.id)
}

/// Makes or dissolves a group of the selected tracks, a folder standing for itself and
/// everything in it (DESIGN §8). All of them in one group: they leave it (the group goes
/// when fewer than two are left). Some in one group: the rest join it. None in a group:
/// they make a new one, named after the folder when one was selected alone.
fn toggle(t: &mut Txn, _: &Args) -> Result<(), Error> {
    let project = t.project();
    let selected = &t.view.selection.tracks;
    let mut tracks: Vec<TrackId> = Vec::new();
    for (track, _) in project.tracks_flat() {
        if selected.contains(&track.id) {
            let mut inside = Vec::new();
            walk(track, &mut inside);
            tracks.extend(inside.into_iter().filter(|id| !tracks.contains(id)).collect::<Vec<_>>());
        }
    }
    // A folder's group is the folder's to end: by hand it would be taken apart unseen.
    if let Some((id, folder)) = tracks.iter().find_map(|id| Some((*id, project.edited_as_one_in(*id)?))) {
        return Err(Error::Refused(format!(
            "“{}” is edited as one with the tracks of its folder “{}”: turn that off on the folder to group it by hand",
            name(project, id),
            folder.props.name
        )));
    }
    let groups = &project.props.groups;
    let of = |id: &TrackId| groups.iter().position(|g| g.tracks.contains(id));
    let touched: BTreeSet<usize> = tracks.iter().filter_map(of).collect();
    match touched.len() {
        0 => {
            if tracks.len() < 2 {
                return Err(Error::Refused("an edit group needs two tracks or more: select them, or a folder".into()));
            }
            let folder =
                (selected.len() == 1).then(|| project.tracks_flat().into_iter().find(|(tr, _)| selected.contains(&tr.id)));
            let folder = folder.flatten().filter(|(tr, _)| !tr.children.is_empty()).map(|(tr, _)| tr.props.name.clone());
            let group = EditGroup::new(free_name(groups, folder), tracks);
            edit_groups(t, |groups| groups.push(group))
        }
        1 => {
            let n = *touched.first().expect("one");
            if tracks.iter().all(|id| of(id) == Some(n)) {
                edit_groups(t, |groups| take_out(groups, &tracks))
            } else {
                let joining: Vec<TrackId> = tracks.iter().copied().filter(|id| of(id).is_none()).collect();
                edit_groups(t, |groups| groups[n].tracks.extend(joining))
            }
        }
        _ => {
            let names: Vec<String> = touched.iter().map(|n| format!("“{}”", groups[*n].name)).collect();
            Err(Error::Refused(format!(
                "the selected tracks are in the edit groups {}: take them out of one first",
                names.join(" and ")
            )))
        }
    }
}

/// `wanted` when no group has it, else the first of "Group 1", "Group 2"… that is free.
fn free_name(groups: &[EditGroup], wanted: Option<String>) -> String {
    let taken = |name: &str| groups.iter().any(|g| g.name.eq_ignore_ascii_case(name));
    match wanted.filter(|n| !taken(n)) {
        Some(name) => name,
        None => (1..).map(|n| format!("Group {n}")).find(|n| !taken(n)).expect("a free name"),
    }
}

/// Turns editing as one on or off for the selected folders: on for all unless all are on
/// already. A selected track with nothing inside is passed over.
fn edit_as_one(t: &mut Txn, _: &Args) -> Result<(), Error> {
    let project = t.project();
    let selected = t.view.selection.tracks.iter().filter_map(|id| project.track(*id));
    let folders: Vec<&Track> = selected.filter(|t| !t.children.is_empty()).collect();
    let on = !folders.iter().all(|f| f.props.edit_as_one);
    let changes: Vec<Op> = folders
        .iter()
        .filter(|f| f.props.edit_as_one != on)
        .map(|f| Op::SetTrack { id: f.id, props: moody_model::TrackProps { edit_as_one: on, ..f.props.clone() } })
        .collect();
    changes.into_iter().try_for_each(|op| t.apply(op))
}

/// The tracks armed or disarmed with `tracks`: the tracks of their folders' groups too, so
/// that what is edited as one is recorded as one (the dry input beside the processed one).
/// Not a folder among them, which is their bus, nor a click track: neither has anything of
/// its own to record there. Each alone while groups are suspended.
pub(crate) fn armed_with(t: &Txn, tracks: Vec<TrackId>) -> Vec<TrackId> {
    armed_in(t.project(), t.view, tracks)
}

pub(crate) fn armed_in(project: &Project, view: &View, tracks: Vec<TrackId>) -> Vec<TrackId> {
    let groups = active(project, view);
    let mut all = tracks.clone();
    for group in groups.iter().filter(|g| g.folder.is_some() && g.tracks.iter().any(|id| tracks.contains(id))) {
        // Nor one that was given no input.
        let records =
            |id: &&TrackId| project.track(**id).is_some_and(|t| t.children.is_empty() && !t.is_click() && !t.props.no_input);
        all.extend(group.tracks.iter().filter(records).filter(|id| !tracks.contains(id)));
    }
    all
}

/// A track inside a folder edited as one is in the folder's group alone: a group made by
/// hand lets it go, in the same step as what brought the two together (the folder turned
/// on, a track moved into it), and the line says so, naming both.
pub(crate) fn let_go(t: &mut Txn) -> Result<(), Error> {
    let project = t.project();
    if project.props.groups.is_empty() {
        return Ok(());
    }
    let mut said: Vec<String> = Vec::new();
    let mut gone: Vec<TrackId> = Vec::new();
    for group in &project.props.groups {
        for id in &group.tracks {
            let Some(folder) = project.edited_as_one_in(*id) else { continue };
            gone.push(*id);
            said.push(format!(
                "“{}” left the edit group “{}”: it is edited as one with the tracks of its folder “{}”",
                name(project, *id),
                group.name,
                folder.props.name
            ));
        }
    }
    if gone.is_empty() {
        return Ok(());
    }
    edit_groups(t, |groups| take_out(groups, &gone))?;
    let said = said.join("; ");
    t.view.note = Some(match t.view.note.take() {
        Some(note) if !note.is_empty() => format!("{note}; {said}"),
        _ => said,
    });
    Ok(())
}

fn walk(track: &Track, out: &mut Vec<TrackId>) {
    out.push(track.id);
    for child in &track.children {
        walk(child, out);
    }
}

/// Takes `tracks` out of their groups; a group left with fewer than two goes.
fn take_out(groups: &mut Vec<EditGroup>, tracks: &[TrackId]) {
    for group in groups.iter_mut() {
        group.tracks.retain(|id| !tracks.contains(id));
    }
    groups.retain(|g| g.tracks.len() >= 2);
}

fn rename(t: &mut Txn, args: &Args) -> Result<(), Error> {
    let (which, name) = (args.text("group").trim().to_string(), args.text("name").trim().to_string());
    let groups = &t.project().props.groups;
    let n = groups
        .iter()
        .position(|g| g.name.eq_ignore_ascii_case(&which) || g.id.to_string() == which)
        .ok_or_else(|| Error::Refused(format!("there is no edit group “{which}”")))?;
    edit_groups(t, |groups| groups[n].name = name)
}

fn edit_groups(t: &mut Txn, change: impl FnOnce(&mut Vec<EditGroup>)) -> Result<(), Error> {
    let project = t.project();
    let mut props = project.props.clone();
    change(&mut props.groups);
    if props == project.props {
        return Ok(());
    }
    t.apply(Op::SetProject { props })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_says_whether_its_edits_are_locked_to_the_group() {
        let free_by_kind = |id: &str| {
            ["cursor.", "range.", "select.", "tempo.", "section.", "marker.", "track.", "click.", "automation.", "set.", "fx."]
                .iter()
                // Notes are an item's content, each item its own (a layered synth's parts differ).
                .chain(&[
                    "send.",
                    "master.",
                    "transients.",
                    "group.",
                    "edit.",
                    "transport.",
                    "view.",
                    "note.",
                    // An item's own controller events, as its notes.
                    "control.",
                    "key.",
                    "project.",
                    // Arrangements are orders of sections: the range operations, across every track.
                    "arrangement.",
                    // Comments are not edits: a line of their own file, never on a counterpart.
                    "comment.",
                    // A drum part's recipe is its own, as its notes are (16b).
                    "follow.",
                    // A pedal board is an fx: its graph is the board's own.
                    "board.",
                    // A drum machine's pads are its own, as a board's graph is.
                    "drums.",
                ])
                .any(|prefix| id.starts_with(prefix))
        };
        let undeclared: Vec<&str> = crate::actions::standard()
            .iter()
            .map(|a| a.id)
            .filter(|id| !free_by_kind(id) && !FREE.contains(id) && !LOCKS.iter().any(|(name, _)| name == id))
            .collect();
        assert!(undeclared.is_empty(), "say how these are locked to an edit group (groups.rs, LOCKS or FREE): {undeclared:?}");
        assert!(LOCKS.iter().all(|(id, _)| crate::actions::standard().iter().any(|a| a.id == *id)));
    }
}
