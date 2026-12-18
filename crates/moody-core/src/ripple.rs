//! Range operations (D-5) and rearranging sections (D-6). The time range always works across
//! all tracks of the project (DESIGN §8): cut, copy, paste-insert, delete time, insert
//! silence and duplicate. Every one is a splice: at a place, a stretch of time is taken out
//! and another put in, and everything after moves by the difference. Items on every lane,
//! lanes, automation of the tracks and the master, sections and markers,
//! tempo points, signatures and the bars of click regions all ripple together, in one undo
//! step. Moving a section is a cut of its time and a paste-insert of it elsewhere.
//!
//! Items are cut at the edges with `Item::split_at`, as a split is: no fade at the cut, the
//! engine's anti-click ramp only. Click regions are cut by their own rules in `cut_item`.
//! A MIDI item is cut as audio is, a window: a note belongs to the piece it starts in.

use crate::Error;
use crate::actions::{ActionDef, TIMELINE, edit};
use crate::args::Param;
use crate::session::{Session, Txn};
use moody_model::ripple::TempoSlice;
use moody_model::{
    AutoId, AutoOwner, AutoPoint, Content, Item, ItemId, Lane, LaneId, MIN_ITEM_LEN, Op, Section, SectionId, Track, TrackId,
};
use std::collections::{BTreeMap, BTreeSet};

/// Times closer than this are the same place.
const NEAR: f64 = 1e-9;

/// A stretch of the song as `range.copy` and `range.cut` keep it, to be put in elsewhere
/// with `range.paste`: everything over it on every track, cut at its edges, with times
/// from its start. Tracks are known by their ids: pasting puts each track's part on the
/// same track, and the part of a track that has since gone is left out.
#[derive(Clone, Debug, PartialEq)]
pub struct RangeClip {
    /// How long it is, seconds.
    pub len: f64,
    /// Its tempo points and bars.
    pub tempo: TempoSlice,
    /// The sections wholly inside it and the markers in it.
    pub sections: Vec<Section>,
    pub tracks: Vec<TrackClip>,
    /// The curves of the master's lanes over it.
    pub master: Vec<(AutoId, Vec<AutoPoint>)>,
}

/// One track's part of a `RangeClip`.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackClip {
    pub track: TrackId,
    /// What it was called, to say so when it is gone.
    pub name: String,
    /// Its lanes, each with the items over the stretch.
    pub lanes: Vec<Lane>,
    /// The curves of its automation lanes over the stretch.
    pub automation: Vec<(AutoId, Vec<AutoPoint>)>,
}

impl RangeClip {
    /// The same stretch of time with nothing in it: what inserting silence puts in.
    pub fn silent(&self) -> RangeClip {
        RangeClip { len: self.len, tempo: self.tempo.clone(), sections: Vec::new(), tracks: Vec::new(), master: Vec::new() }
    }
}

pub(crate) fn actions() -> Vec<ActionDef> {
    const SECTION: &[Param] = &[Param::text("id", "A section's id; empty is the one under the cursor", Some(""))];
    const MOVE_TO: &[Param] = &[
        Param::text("id", "A section's id; empty is the one under the cursor", Some("")),
        Param::num("to", "Where its time goes, seconds: usually the start or end of another section", None),
        Param::flag("copy", "Put a copy there and leave the section where it is", Some(false)),
    ];
    vec![
        edit("range.cut", "Cut time", TIMELINE, &[], has_range, |t, _| {
            let (a, b) = range(t)?;
            let clip = take(t, a, b);
            splice(t, a, b - a, None)?;
            after_removal(t, a, b);
            *t.clipboard = Some(clip);
            *t.note_clip = None;
            *t.control_clip = None;
            Ok(())
        }),
        edit("range.copy", "Copy time", TIMELINE, &[], has_range, |t, _| {
            let (a, b) = range(t)?;
            *t.clipboard = Some(take(t, a, b));
            *t.note_clip = None;
            *t.control_clip = None;
            Ok(())
        }),
        edit("range.paste", "Paste time", TIMELINE, &[], has_clip, |t, _| {
            let clip = t.clipboard.clone().ok_or_else(|| Error::Refused("there is no time copied to paste".into()))?;
            let at = t.view.cursor;
            splice(t, at, 0.0, Some(&clip))?;
            t.view.range = Some((at, at + clip.len));
            Ok(())
        }),
        edit("range.delete_time", "Delete time", TIMELINE, &[], has_range, |t, _| {
            let (a, b) = range(t)?;
            splice(t, a, b - a, None)?;
            after_removal(t, a, b);
            Ok(())
        }),
        edit("range.insert_silence", "Insert silence", TIMELINE, &[], has_range, |t, _| {
            let (a, b) = range(t)?;
            let clip = take(t, a, b).silent();
            splice(t, a, 0.0, Some(&clip))?;
            if t.view.cursor > a + NEAR {
                t.view.cursor += b - a;
            }
            Ok(())
        }),
        edit("range.duplicate", "Duplicate time", TIMELINE, &[], has_range, |t, _| {
            let (a, b) = range(t)?;
            let clip = take(t, a, b);
            splice(t, b, 0.0, Some(&clip))?;
            if t.view.cursor > b + NEAR {
                t.view.cursor += b - a;
            }
            t.view.range = Some((b, b + (b - a)));
            Ok(())
        }),
        edit("section.move_to", "Move section with its time", TIMELINE, MOVE_TO, has_regions, |t, a| {
            let section = region(t, a.text("id"))?;
            // A region it is in that the time lands inside keeps it: it only moves about in
            // there. On an edge it goes outside, or it could never be dragged out.
            let to = a.num("to");
            let hold: Vec<SectionId> =
                holders(t, &section).iter().filter(|s| to > s.start + NEAR && to < s.end() - NEAR).map(|s| s.id).collect();
            move_section(t, &section, to, a.flag("copy"), &hold)
        }),
        edit("section.move_earlier", "Move section before the one before it", TIMELINE, SECTION, has_regions, |t, a| {
            let section = region(t, a.text("id"))?;
            let (before, hold) = neighbour(t, &section, false)?;
            move_section(t, &section, before.start, false, &hold)
        }),
        edit("section.move_later", "Move section after the one after it", TIMELINE, SECTION, has_regions, |t, a| {
            let section = region(t, a.text("id"))?;
            let (after, hold) = neighbour(t, &section, true)?;
            move_section(t, &section, after.end(), false, &hold)
        }),
        edit("section.duplicate", "Duplicate section with its time", TIMELINE, SECTION, has_regions, |t, a| {
            let section = region(t, a.text("id"))?;
            // The copy stays in the regions the section is in.
            let hold: Vec<SectionId> = holders(t, &section).iter().map(|s| s.id).collect();
            move_section(t, &section, section.end(), true, &hold)
        }),
        edit("section.delete_time", "Delete section with its time", TIMELINE, SECTION, has_regions, |t, a| {
            let section = region(t, a.text("id"))?;
            splice(t, section.start, section.len, None)?;
            after_removal(t, section.start, section.end());
            Ok(())
        }),
    ]
}

/// The other names of these actions, for the palette.
pub(crate) const ALSO: &[(&str, &str)] = &[
    ("range.cut", "cut range, remove time, ripple delete, close gap, cut bars"),
    ("range.copy", "copy range, copy bars, copy time selection"),
    ("range.paste", "paste insert, insert time, paste bars, open gap"),
    ("range.delete_time", "remove time, ripple delete, delete bars, close gap"),
    ("range.insert_silence", "insert time, insert bars, open gap, add bars, empty bars"),
    ("range.duplicate", "repeat range, repeat bars, loop again, copy after"),
    ("section.move_to", "rearrange, arrange, drag section, song structure, reorder"),
    ("section.move_earlier", "rearrange, swap sections, song structure, reorder, earlier"),
    ("section.move_later", "rearrange, swap sections, song structure, reorder, later"),
    ("section.duplicate", "repeat section, copy section, double chorus, arrange"),
    ("section.delete_time", "remove section and bars, cut section, shorten song, ripple delete"),
];

fn has_range(s: &Session) -> bool {
    s.view().range.is_some()
}

fn has_clip(s: &Session) -> bool {
    s.clipboard().is_some()
}

fn has_regions(s: &Session) -> bool {
    s.project().props.sections.iter().any(|s| !s.is_marker())
}

fn range(t: &Txn) -> Result<(f64, f64), Error> {
    match t.view.range {
        Some((a, b)) if b - a > NEAR => Ok((a, b)),
        _ => Err(Error::Refused("there is no time range".into())),
    }
}

/// The regions of the project, by start.
fn regions(t: &Txn) -> Vec<Section> {
    t.project().props.sections.iter().filter(|s| !s.is_marker()).cloned().collect()
}

/// The region with the given id, or under the cursor (the innermost of several).
fn region(t: &Txn, id: &str) -> Result<Section, Error> {
    let sections = &t.project().props.sections;
    let found = if id.is_empty() {
        moody_model::region_at(sections, t.view.cursor)
    } else {
        let id: SectionId = id.parse().map_err(|_| Error::Refused(format!("\"{id}\" is not a section id")))?;
        sections.iter().find(|s| s.id == id)
    };
    match found {
        Some(s) if s.is_marker() => Err(Error::Refused("a marker has no time to move; drag it instead".into())),
        Some(s) => Ok(s.clone()),
        None => Err(Error::Refused("there is no section under the cursor".into())),
    }
}

/// Whether `a` is all inside `b`.
fn within(a: &Section, b: &Section) -> bool {
    a.start >= b.start - NEAR && a.end() <= b.end() + NEAR
}

/// The regions `section` is inside: those that hold all of it and more.
fn holders(t: &Txn, section: &Section) -> Vec<Section> {
    regions(t).into_iter().filter(|s| s.id != section.id && within(section, s) && !within(s, section)).collect()
}

/// The region `section` changes places with when it moves earlier (or later), and the
/// regions that hold both and go on holding them. Regions may overlap, so the neighbour is
/// the nearest one beside it inside the same regions: a section changes places within what
/// it is part of. Where it or the neighbour lies half over another region there is no
/// order to swap in, and that is refused rather than guessed.
fn neighbour(t: &Txn, section: &Section, later: bool) -> Result<(Section, Vec<SectionId>), Error> {
    let regions = regions(t);
    let apart = |a: &Section, b: &Section| a.end() <= b.start + NEAR || b.end() <= a.start + NEAR;
    let astride = |a: &Section| regions.iter().find(|b| b.id != a.id && !apart(a, b) && !within(a, b) && !within(b, a));
    let refuse = |a: &Section, b: &Section| {
        Err(Error::Refused(format!("“{}” overlaps “{}”: drag it to where it should go instead", a.name, b.name)))
    };
    if let Some(other) = astride(section) {
        return refuse(section, other);
    }
    let holders_of = holders(t, section);
    let hold: Vec<SectionId> = holders_of.iter().map(|s| s.id).collect();
    let beside = regions.iter().filter(|s| {
        let side = if later { s.start >= section.end() - NEAR } else { s.end() <= section.start + NEAR };
        s.id != section.id && side && holders(t, s).iter().map(|h| h.id).eq(hold.iter().copied())
    });
    // The nearest, and of those that end (or start) together the one that holds the others.
    let found = match later {
        true => beside.min_by(|a, b| a.start.total_cmp(&b.start).then(b.len.total_cmp(&a.len))),
        false => beside.max_by(|a, b| a.end().total_cmp(&b.end()).then(a.len.total_cmp(&b.len))),
    };
    let place = if later { "last" } else { "first" };
    match (found, holders_of.iter().min_by(|a, b| a.len.total_cmp(&b.len))) {
        (Some(found), _) => match astride(found) {
            Some(other) => refuse(found, other),
            None => Ok((found.clone(), hold)),
        },
        (None, Some(inner)) => Err(Error::Refused(format!("“{}” is the {place} section in “{}”", section.name, inner.name))),
        (None, None) => Err(Error::Refused(format!("“{}” is the {place} section", section.name))),
    }
}

/// Where a time is after the stretch from `at`, `cut` long, was replaced by `len`.
fn map_time(t: f64, at: f64, cut: f64, len: f64) -> f64 {
    if t <= at + NEAR {
        t
    } else if t >= at + cut - NEAR {
        t - cut + len
    } else {
        at
    }
}

/// The playhead and the range after the time from `a` to `b` went: the range with it.
fn after_removal(t: &mut Txn, a: f64, b: f64) {
    t.view.cursor = map_time(t.view.cursor, a, b - a, 0.0);
    t.view.range = None;
}

/// Moves (or with `copy` copies) the time of `section` to `to`: cut there and pasted in at
/// `to`, or where `to` is once the cut has closed up. Inside the section itself it stays.
/// The regions in `hold` take the time in rather than be pushed along or cut in two by it.
fn move_section(t: &mut Txn, section: &Section, to: f64, copy: bool, hold: &[SectionId]) -> Result<(), Error> {
    let (start, end, len) = (section.start, section.end(), section.len);
    if !to.is_finite() || to < 0.0 {
        return Err(Error::Refused("a section goes to a time from 0".into()));
    }
    let clip = take(t, start, end);
    if copy {
        splice_holding(t, to, 0.0, Some(&clip), hold)?;
        t.view.cursor = map_time(t.view.cursor, to, 0.0, len);
        return Ok(());
    }
    if to > start - NEAR && to < end + NEAR {
        return Ok(());
    }
    let cursor = t.view.cursor;
    // What is in the section goes with it, comments on its bars too: one carry, where its
    // two splices would leave them at the place it was cut from.
    let carrying = std::mem::replace(&mut t.carrying, true);
    let result = splice(t, start, len, None);
    let to = map_time(to, start, len, 0.0);
    let result = result.and_then(|()| splice_holding(t, to, 0.0, Some(&clip), hold));
    t.carrying = carrying;
    result?;
    if !carrying {
        t.time.moves.push(crate::session::TimeMove::Carry { start, len, to });
    }
    // A playhead in the section goes with it; elsewhere it keeps to what it was over.
    t.view.cursor = match cursor >= start - NEAR && cursor < end {
        true => to + (cursor - start),
        false => map_time(map_time(cursor, start, len, 0.0), to, 0.0, len),
    };
    t.view.range = t.view.range.and_then(|(a, b)| {
        let (a, b) = (map_time(map_time(a, start, len, 0.0), to, 0.0, len), map_time(map_time(b, start, len, 0.0), to, 0.0, len));
        (b - a > NEAR).then_some((a, b))
    });
    Ok(())
}

/// What lies from `a` to `b`, as a clip.
pub fn take(t: &Txn, a: f64, b: f64) -> RangeClip {
    let project = t.project();
    let tempo = &project.props.tempo;
    let slice = tempo.slice(tempo.beat_at(a), tempo.beat_at(b));
    let inside = |s: &Section| match s.is_marker() {
        true => s.start >= a - NEAR && s.start < b - NEAR,
        false => s.start >= a - NEAR && s.end() <= b + NEAR,
    };
    let sections =
        project.props.sections.iter().filter(|s| inside(s)).map(|s| Section { start: (s.start - a).max(0.0), ..s.clone() });
    let mut tracks = Vec::new();
    for (track, _) in project.tracks_flat() {
        let lanes: Vec<Lane> = track
            .lanes
            .iter()
            .map(|lane| Lane { items: lane.items.iter().filter_map(|i| piece(i, a, b)).collect(), ..lane.clone() })
            .collect();
        let automation = track.automation.lanes.iter().map(|l| (l.id, l.slice(a, b))).collect();
        tracks.push(TrackClip { track: track.id, name: track.props.name.clone(), lanes, automation });
    }
    let master = project.props.master.automation.lanes.iter().map(|l| (l.id, l.slice(a, b))).collect();
    RangeClip { len: b - a, tempo: slice, sections: sections.collect(), tracks, master }
}

/// The part of `item` from `a` to `b`, with times from `a`; it keeps the item's id.
fn piece(item: &Item, a: f64, b: f64) -> Option<Item> {
    let mut out = window(item, a, b)?;
    out.start -= a;
    Some(out)
}

/// `item` from `lo` to `hi` and no further, as a split would leave it: no fade where it was
/// cut. None when less than an item is left.
fn window(item: &Item, lo: f64, hi: f64) -> Option<Item> {
    let (start, end) = (item.start.max(lo), item.end().min(hi));
    if end - start < MIN_ITEM_LEN {
        return None;
    }
    let mut out = item.clone();
    // As a split cuts it: a reversed item's stretch is cut from the other end.
    out.cut_source(item, start, end);
    if start > item.start + NEAR {
        out.fade_in.len = 0.0;
    }
    if end < item.end() - NEAR {
        out.fade_out.len = 0.0;
    }
    out.start = start;
    out.len = end - start;
    out.fit_fades();
    Some(out)
}

/// Bars of a click region renumbered by `map`; those not in it are gone.
fn renumber(item: &mut Item, map: &BTreeMap<u32, u32>) {
    if let Content::Click(pattern) = &mut item.content {
        let bars = std::mem::take(&mut pattern.bars);
        pattern.bars =
            bars.into_iter().filter_map(|b| map.get(&b.bar).map(|bar| moody_model::BarClick { bar: *bar, ..b })).collect();
        pattern.bars.sort_by_key(|b| b.bar);
    }
}

/// A track as the splice leaves it, before it is written.
struct Spliced {
    lanes: Vec<Lane>,
    /// Lanes of the clip that the track no longer has: put in at the bottom.
    new_lanes: Vec<Lane>,
    automation: moody_model::Automation,
}

/// The bars of the song before and after, as the splice of the tempo map gives them.
struct Bars {
    old: BTreeMap<u32, u32>,
    clip: BTreeMap<u32, u32>,
}

/// Takes out the `cut` seconds from `at` and puts in `clip` there, on every track of the
/// project and in its tempo map, sections and master.
pub fn splice(t: &mut Txn, at: f64, cut: f64, clip: Option<&RangeClip>) -> Result<(), Error> {
    splice_holding(t, at, cut, clip, &[])
}

/// Puts new time in at `at`: the first `beats` of `tempo`, a map of its own counted from its
/// start, with its tempo changes and bars and nothing in them. Everything from `at` on moves
/// later as under `range.insert_silence`; after the stretch the song's own tempo goes on.
/// A stretch that is not whole bars ends in a bar of its own length, as any splice leaves
/// it. Says how long the stretch is, seconds.
pub fn insert_time(t: &mut Txn, at: f64, tempo: &moody_model::TempoMap, beats: f64) -> Result<f64, Error> {
    let at = at.max(0.0);
    let clip = RangeClip {
        len: tempo.secs_at(beats),
        tempo: tempo.slice(0.0, beats),
        sections: Vec::new(),
        tracks: Vec::new(),
        master: Vec::new(),
    };
    splice(t, at, 0.0, Some(&clip))?;
    // The playhead on the place stays there: at the start of what was put in.
    t.view.cursor = map_time(t.view.cursor, at, 0.0, clip.len);
    t.view.range = t.view.range.map(|(a, b)| (map_time(a, at, 0.0, clip.len), map_time(b, at, 0.0, clip.len)));
    Ok(clip.len)
}

/// `splice`, with the regions in `hold` growing by what is put in, also at their edges.
fn splice_holding(t: &mut Txn, at: f64, cut: f64, clip: Option<&RangeClip>, hold: &[SectionId]) -> Result<(), Error> {
    let at = at.max(0.0);
    let cut = cut.max(0.0);
    let len = clip.map_or(0.0, |c| c.len);
    if cut <= NEAR && len <= NEAR {
        return Ok(());
    }
    // The comments on bars go along with the time (`session::comments`).
    if t.time.tempo.is_none() {
        t.time.tempo = Some(t.project().props.tempo.clone());
    }
    if !t.carrying {
        t.time.moves.push(crate::session::TimeMove::Splice { at, cut, len });
    }
    let project = t.project().clone();
    let tempo = &project.props.tempo;
    let (beat_at, beat_end) = (tempo.beat_at(at), tempo.beat_at(at + cut));
    let spliced =
        tempo.spliced(beat_at, beat_end - beat_at, clip.map(|c| &c.tempo)).map_err(|e| Error::Refused(e.to_string()))?;
    let bars = Bars { old: spliced.bars.clone(), clip: spliced.slice_bars.clone() };
    let mut notes = Vec::new();
    for (bar, n, unit) in &spliced.odd {
        notes.push(format!("bar {} is {n}/{unit} now, so that the bars after it keep their beats", bar + 1));
    }
    if spliced.off_grid {
        notes.push("the bars after the edit are off their lines: it was not a whole number of beats".into());
    }

    // Every track first, so that a frozen one is refused before anything changes.
    let mut taken: BTreeSet<ItemId> = t.project().all_tracks().iter().flat_map(|t| t.items().map(|i| i.id)).collect();
    let mut lane_ids: BTreeSet<LaneId> = t.project().all_tracks().iter().flat_map(|t| t.lanes.iter().map(|l| l.id)).collect();
    let mut changed = Vec::new();
    let mut frozen = Vec::new();
    // Hidden tracks change too, out of sight, so they are counted to say so.
    let hidden: BTreeSet<TrackId> = t.view.hidden_tracks(&project).iter().map(|t| t.id).collect();
    let mut hidden_changed = 0;
    for (track, _) in project.tracks_flat() {
        let part = clip.and_then(|c| c.tracks.iter().find(|p| p.track == track.id));
        let new = splice_track(track, at, cut, len, part, clip.is_some(), &bars, &mut taken, &mut lane_ids);
        let same_fx = |a: &moody_model::Automation, b: &moody_model::Automation| {
            let fx = |x: &moody_model::Automation| x.lanes.iter().filter(|l| l.target.in_chain()).cloned().collect::<Vec<_>>();
            fx(a) == fx(b)
        };
        let content = new.lanes != track.lanes || !new.new_lanes.is_empty() || !same_fx(&new.automation, &track.automation);
        if track.props.freeze.is_some() && content {
            frozen.push(track.props.name.clone());
        }
        if hidden.contains(&track.id) && (content || new.automation != track.automation) {
            hidden_changed += 1;
        }
        changed.push((track.id, new));
    }
    if !frozen.is_empty() {
        let names: Vec<String> = frozen.iter().map(|n| format!("“{n}”")).collect();
        let (list, verb, them) = match names.len() {
            1 => (names[0].clone(), "is", "it"),
            n => (format!("{} and {}", names[..n - 1].join(", "), names[n - 1]), "are", "them"),
        };
        return Err(Error::Refused(format!("{list} {verb} frozen: unfreeze {them} to change the time of the song")));
    }
    if let Some(clip) = clip {
        let gone: Vec<&str> =
            clip.tracks.iter().filter(|p| changed.iter().all(|(id, _)| *id != p.track)).map(|p| p.name.as_str()).collect();
        let had = |p: &&str| clip.tracks.iter().any(|c| c.name == *p && c.lanes.iter().any(|l| !l.items.is_empty()));
        let gone: Vec<&str> = gone.into_iter().filter(had).collect();
        match gone.len() {
            0 => {}
            1 => notes.push(format!("“{}” is gone, so what was copied of it was left out", gone[0])),
            n => notes.push(format!("{n} tracks that were copied are gone, so what was copied of them was left out")),
        }
    }

    // The timeline's settings: tempo, sections, the master's lanes.
    let mut props = project.props.clone();
    props.tempo = spliced.tempo;
    props.sections = splice_sections(&project.props.sections, at, cut, len, clip, hold);
    // A key change goes with its time: one in what is cut goes, later ones move along and
    // land on the bar line nearest where they come out.
    let mut keys: Vec<moody_model::KeyChange> = Vec::new();
    for change in &project.props.keys {
        let was = project.props.tempo.bar_start_secs(change.bar);
        let now = match () {
            _ if was < at - NEAR => was,
            _ if was >= at + cut - NEAR => was + len - cut,
            _ => continue,
        };
        let bar = props.tempo.bar_at_secs(now.max(0.0)).round() as u32;
        if keys.iter().all(|k| k.bar != bar) {
            keys.push(moody_model::KeyChange { bar, key: change.key });
        }
    }
    props.keys = keys;
    for lane in &mut props.master.automation.lanes {
        let part = clip.and_then(|c| c.master.iter().find(|(id, _)| *id == lane.id)).map(|(_, p)| p.as_slice());
        lane.points = lane.spliced(at, cut, len, part);
    }
    if props != project.props {
        t.apply(Op::SetProject { props })?;
    }
    for (track_id, new) in changed {
        write_track(t, track_id, new)?;
    }
    match hidden_changed {
        0 => {}
        1 => notes.push("1 hidden track changed too".into()),
        n => notes.push(format!("{n} hidden tracks changed too")),
    }
    // A section moved is two splices: what the first said stays, and is not said twice.
    let mut said: Vec<String> = t.view.note.take().map(|n| n.split("; ").map(String::from).collect()).unwrap_or_default();
    for note in notes {
        if !said.contains(&note) {
            said.push(note);
        }
    }
    if !said.is_empty() {
        t.view.note = Some(said.join("; "));
    }
    Ok(())
}

/// One track after the splice. `taken` and `lane_ids` are the ids in use, which new items
/// and lanes keep clear of.
#[allow(clippy::too_many_arguments)]
fn splice_track(
    track: &Track,
    at: f64,
    cut: f64,
    len: f64,
    part: Option<&TrackClip>,
    pasting: bool,
    bars: &Bars,
    taken: &mut BTreeSet<ItemId>,
    lane_ids: &mut BTreeSet<LaneId>,
) -> Spliced {
    // The lanes of the clip that the track still has.
    let mut kept: BTreeSet<LaneId> = BTreeSet::new();
    let fresh = |id: ItemId, taken: &mut BTreeSet<ItemId>| {
        let id = if taken.contains(&id) { ItemId::new() } else { id };
        taken.insert(id);
        id
    };
    let put_items = |lane: Option<&Lane>, taken: &mut BTreeSet<ItemId>| -> Vec<Item> {
        let Some(lane) = lane else { return Vec::new() };
        lane.items
            .iter()
            .map(|i| {
                let mut item = i.clone();
                item.id = fresh(i.id, taken);
                item.start += at;
                renumber(&mut item, &bars.clip);
                item
            })
            .collect()
    };
    let mut lanes = Vec::with_capacity(track.lanes.len());
    for lane in &track.lanes {
        let from_clip = part.and_then(|p| p.lanes.iter().find(|l| l.id == lane.id));
        if let Some(c) = from_clip {
            kept.insert(c.id);
        }
        // A click region over the place stretches over a gap that nothing is put in.
        let stretch = cut <= NEAR && from_clip.is_none_or(|l| l.items.is_empty());
        let mut items = Vec::with_capacity(lane.items.len());
        for item in &lane.items {
            items.extend(cut_item(item, at, cut, len, stretch, bars, taken));
        }
        if pasting {
            items.extend(put_items(from_clip, taken));
        }
        items.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.id.cmp(&b.id)));
        lanes.push(Lane { items: join_clicks(items), ..lane.clone() });
    }
    // Lanes of the clip that the track no longer has come back at the bottom.
    let mut new_lanes = Vec::new();
    for c in part.map_or(&[][..], |p| &p.lanes[..]) {
        if kept.contains(&c.id) || c.items.is_empty() {
            continue;
        }
        let id = if lane_ids.contains(&c.id) { LaneId::new() } else { c.id };
        lane_ids.insert(id);
        let mut items = put_items(Some(c), taken);
        items.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.id.cmp(&b.id)));
        new_lanes.push(Lane { id, items, ..c.clone() });
    }

    let mut automation = track.automation.clone();
    for lane in &mut automation.lanes {
        let curve = part.and_then(|p| p.automation.iter().find(|(id, _)| *id == lane.id)).map(|(_, c)| c.as_slice());
        lane.points = lane.spliced(at, cut, len, curve);
    }
    Spliced { lanes, new_lanes, automation }
}

/// What becomes of `item` when the `cut` seconds from `at` are replaced by `len`: as it was,
/// moved, cut back, or in two around the edit, or gone. A click region over a gap that
/// nothing is put in (`stretch`) grows over it, and one a cut goes through only shrinks:
/// its clicks are the song's.
fn cut_item(item: &Item, at: f64, cut: f64, len: f64, stretch: bool, bars: &Bars, taken: &mut BTreeSet<ItemId>) -> Vec<Item> {
    let end = at + cut;
    let mut out: Vec<Item> = Vec::new();
    if item.end() <= at + NEAR {
        out.push(item.clone());
    } else if item.start >= end - NEAR {
        let mut moved = item.clone();
        moved.start += len - cut;
        out.push(moved);
    } else {
        let click = matches!(item.content, Content::Click(_));
        let over = item.start < at - NEAR && item.end() > end + NEAR;
        if click && over && (cut > NEAR || stretch) {
            let mut whole = item.clone();
            whole.len += len - cut;
            out.push(whole);
        } else {
            out.extend(window(item, f64::NEG_INFINITY, at));
            if let Some(mut right) = window(item, end, f64::INFINITY) {
                // The piece before keeps the id; with none before, this one does.
                right.id = if out.is_empty() { item.id } else { ItemId::new() };
                taken.insert(right.id);
                right.start += len - cut;
                out.push(right);
            }
        }
    }
    for piece in &mut out {
        renumber(piece, &bars.old);
    }
    out
}

/// Click regions side by side with the same pattern, as a splice can leave them, as one.
fn join_clicks(items: Vec<Item>) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::with_capacity(items.len());
    for item in items {
        if let Some(last) = out.last_mut()
            && (item.start - last.end()).abs() <= 1e-6
            && last.gain_db == item.gain_db
            && last.mute == item.mute
            && last.fade_out.len == 0.0
            && item.fade_in.len == 0.0
            && let (Content::Click(a), Content::Click(b)) = (&mut last.content, &item.content)
            && a.same_but_bars(b)
        {
            let theirs: Vec<_> = b.bars.iter().filter(|x| a.bars.iter().all(|y| y.bar != x.bar)).cloned().collect();
            a.bars.extend(theirs);
            a.bars.sort_by_key(|x| x.bar);
            last.len = item.end() - last.start;
            last.fade_out = item.fade_out;
            continue;
        }
        out.push(item);
    }
    out
}

/// The sections after the splice. Markers from the start of a cut up to its end go. A
/// region the edit is inside grows by what is put in, or, when the clip brings regions of
/// its own, is cut in two around them. The regions in `hold` grow instead, also when the
/// edit is at their start or end: they hold what is put in. Every region is spliced on its
/// own, so it does not matter that they may overlap.
fn splice_sections(
    sections: &[Section],
    at: f64,
    cut: f64,
    len: f64,
    clip: Option<&RangeClip>,
    hold: &[SectionId],
) -> Vec<Section> {
    let end = at + cut;
    let by = len - cut;
    let brings_regions = clip.is_some_and(|c| c.sections.iter().any(|s| !s.is_marker()));
    let mut out = Vec::with_capacity(sections.len());
    for s in sections {
        if s.is_marker() {
            // A marker on the start of the range is part of it, as `take` has it.
            if s.start < at - NEAR {
                out.push(s.clone());
            } else if s.start >= end - NEAR {
                out.push(Section { start: s.start + by, ..s.clone() });
            }
            continue;
        }
        let (start, stop) = (s.start, s.end());
        if hold.contains(&s.id) && start <= at + NEAR && stop >= end - NEAR {
            out.push(Section { len: s.len + by, ..s.clone() });
        } else if stop <= at + NEAR {
            out.push(s.clone());
        } else if start >= end - NEAR {
            out.push(Section { start: start + by, ..s.clone() });
        } else if start >= at - NEAR && stop <= end + NEAR {
            // Wholly in what is cut.
        } else if start < at - NEAR && stop > end + NEAR {
            if brings_regions {
                out.push(Section { len: at - start, ..s.clone() });
                out.push(Section { id: SectionId::new(), start: at + len, len: stop - end, ..s.clone() });
            } else {
                out.push(Section { len: s.len + by, ..s.clone() });
            }
        } else if start < at - NEAR {
            out.push(Section { len: at - start, ..s.clone() });
        } else {
            out.push(Section { start: at + len, len: stop - end, ..s.clone() });
        }
    }
    out.retain(|s| s.is_marker() || s.len > 1e-6);
    if let Some(clip) = clip {
        for s in &clip.sections {
            let id = if out.iter().any(|o| o.id == s.id) { SectionId::new() } else { s.id };
            out.push(Section { id, start: s.start + at, ..s.clone() });
        }
    }
    out.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.id.cmp(&b.id)));
    out
}

/// Writes a spliced track as edits: items, new lanes, automation.
fn write_track(t: &mut Txn, id: TrackId, new: Spliced) -> Result<(), Error> {
    let track = t.project().track(id).expect("the track was just spliced").clone();
    let mut sets = Vec::new();
    let mut inserts = Vec::new();
    for (old, lane) in track.lanes.iter().zip(&new.lanes) {
        let now: BTreeMap<ItemId, &Item> = lane.items.iter().map(|i| (i.id, i)).collect();
        for item in &old.items {
            if !now.contains_key(&item.id) {
                t.apply(Op::RemoveItem(item.id))?;
            }
        }
        for item in &lane.items {
            match old.items.iter().find(|o| o.id == item.id) {
                Some(was) if was != item => sets.push(Op::SetItem(item.clone())),
                Some(_) => {}
                None => inserts.push(Op::InsertItem { lane: lane.id, item: item.clone() }),
            }
        }
    }
    for op in sets.into_iter().chain(inserts) {
        t.apply(op)?;
    }
    for lane in new.new_lanes {
        let index = t.project().track(id).map_or(1, |t| t.lanes.len());
        t.apply(Op::InsertLane { track: id, index, lane })?;
    }
    if new.automation != track.automation {
        t.apply(Op::SetAutomation { owner: AutoOwner::Track(id), automation: new.automation })?;
    }
    Ok(())
}
