//! Drums that follow a track (16b, `#follow`): a MIDI item on a drum track whose notes are
//! made from another track's hits and a point per section on a pad, few hits to many
//! across, light to hard up.
//!
//! The notes are made by a rule, not chosen at random: the same settings give the same
//! notes, and the choices the source leaves open come from the part's take number. Every
//! transaction makes each part again (`fit`), so a part follows its source's edits in the
//! same undo step; a part whose notes were changed by hand stops following first.

use crate::Error;
use crate::actions::{ActionDef, Context, edit};
use crate::args::{Args, Param};
use crate::session::{Session, Txn};
use moody_analysis::Analysis;
use moody_model::{
    Clip, Content, Fills, Follow, FxSlot, Item, ItemId, MidiIn, Note, Op, PPQ, PadPoint, Project, SectionId, SourceId, TempoMap,
    Track, TrackId, region_at,
};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// General MIDI's drums, which the built-in drum map names.
pub mod gm {
    pub const KICK: u8 = 36;
    pub const SIDE_STICK: u8 = 37;
    pub const SNARE: u8 = 38;
    pub const CLOSED_HAT: u8 = 42;
    pub const OPEN_HAT: u8 = 46;
    pub const HIGH_TOM: u8 = 50;
    pub const MID_TOM: u8 = 47;
    pub const LOW_TOM: u8 = 45;
    pub const CRASH: u8 = 49;
    pub const RIDE: u8 = 51;
}

/// Steps a quarter note: the rule thinks in sixteenths.
const STEPS_PER_BEAT: f64 = 4.0;
/// How late a swung off-step is played, beats: a sixteenth swung to 58 %.
const SWING: f64 = 0.04;
/// How long each hit is, ticks: a sixteenth. A drum hears only its start.
const HIT_LEN: i64 = PPQ / 4;

/// A bar the rule makes, with where it lies in its section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    /// Its first beat, in quarter notes from the song's start.
    pub beat: f64,
    /// Sixteenths in it: 16 in 4/4, 14 in 7/8.
    pub steps: usize,
    /// Which of the part's stretches of a section it is in, counted from 0, so that two
    /// sections with the same point still play their own grooves.
    pub section: usize,
    /// Bars since its section began in the part.
    pub nth: usize,
    /// Whether it is its section's last in the part.
    pub last: bool,
    pub point: PadPoint,
}

/// A hit the rule made: where, which drum, how hard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub beat: f64,
    pub pitch: u8,
    pub vel: u8,
}

/// The same numbers every time from the same seed (as the mock's `rng`).
struct Dice(u32);

impl Dice {
    fn roll(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0 as f64 / 4_294_967_296.0
    }
}

fn vel(v: f64) -> u8 {
    v.round().clamp(1.0, 127.0) as u8
}

/// The rule (16b, "How the hits are made"): the hits of `bars`, each with its source's hits
/// as strengths 0 to 1 a step (`heard[n]` is bar `n`'s, as long as its steps; empty with
/// no source).
pub fn make(follow: &Follow, bars: &[Bar], heard: &[Vec<f32>]) -> Vec<Hit> {
    let mut out = Vec::new();
    let pieces = follow.pieces;
    let tight = if follow.source.is_some() { follow.tight.clamp(0.0, 1.0) } else { 0.0 };
    for (n, bar) in bars.iter().enumerate() {
        let steps = bar.steps;
        let src = |s: usize| heard.get(n).and_then(|h| h.get(s)).copied().unwrap_or(0.0) as f64;
        let (x, y) = (bar.point.x, bar.point.y);
        // A section's groove repeats every two bars: the dice are the same for each pair.
        let seed =
            follow.take.wrapping_mul(997).wrapping_add(bar.section as u32 * 101).wrapping_add((bar.nth % 2) as u32 * 7) + 1;
        let mut dice = Dice(seed);
        let fill = match follow.fills {
            Fills::None => 0,
            Fills::Ends if !bar.last => 0,
            Fills::EveryFour if !bar.last && bar.nth % 4 != 3 => 0,
            _ if x < 0.3 => 4,
            _ if x < 0.65 => 8,
            _ => 12,
        }
        .min(steps.saturating_sub(4));
        let f0 = steps - fill;
        let mut add = |s: usize, pitch: u8, v: f64| {
            let late = if follow.swing && s % 2 == 1 { SWING } else { 0.0 };
            out.push(Hit { beat: bar.beat + s as f64 / STEPS_PER_BEAT + late, pitch, vel: vel(v) });
        };
        for s in 0..steps {
            let (on4, on2, in_fill) = (s % 4 == 0, s % 2 == 0, s >= f0);
            let (r1, r2, r3) = (dice.roll(), dice.roll(), dice.roll());
            let back = s % 8 == 4; // two and four
            // The kick: the one always, the three unless the source says otherwise, and where
            // the source hits as closely as Follow says, the off-steps as the point goes right.
            let mut kick = match s {
                0 => 1.0,
                8 => (1.0 - tight) * 0.9 + tight * src(8).max(0.5),
                _ => {
                    let reach = if on4 {
                        1.0
                    } else if on2 {
                        0.45 + 0.6 * x
                    } else {
                        0.15 + 0.75 * x
                    };
                    let own = if r1 < x * if on2 { 0.3 } else { 0.1 } { 0.8 } else { 0.0 };
                    tight * src(s) * reach + (1.0 - tight) * own
                }
            };
            if back && x < 0.7 || in_fill && s != f0 {
                kick = 0.0;
            }
            if kick > 0.45 {
                add(s, gm::KICK, 72.0 + 40.0 * y + 10.0 * src(s) * tight);
            }
            // The snare on the backbeat, a side stick when light; ghosts as it gets busy.
            if !in_fill && back {
                add(s, if y < 0.3 { gm::SIDE_STICK } else { gm::SNARE }, 78.0 + 42.0 * y);
            } else if !in_fill && !on4 && x > 0.35 && r2 < (x - 0.35) * 0.55 && (s % 4 == 3 || x > 0.7 && s % 4 == 1) {
                add(s, gm::SNARE, 26.0 + 14.0 * y);
            }
            // Hats in quarters, eighths or sixteenths; the ride when hard.
            let every = if x < 0.22 {
                4
            } else if x < 0.62 {
                2
            } else {
                1
            };
            if !in_fill && s % every == 0 {
                let open = s + 2 == steps && x > 0.45 && y > 0.4 && y <= 0.72 && (src(s) > 0.0 || r3 < 0.4);
                let pitch = if y > 0.72 {
                    gm::RIDE
                } else if open {
                    gm::OPEN_HAT
                } else {
                    gm::CLOSED_HAT
                };
                let base = if on4 {
                    92.0
                } else if on2 {
                    70.0
                } else {
                    52.0
                };
                add(s, pitch, base * (0.6 + 0.4 * y) + 14.0 * src(s) * tight);
            }
            // A crash at a section's start.
            if s == 0 && bar.nth == 0 {
                add(0, gm::CRASH, 90.0 + 30.0 * y);
            }
            // The fill: down the toms (or the snare without them), every step when busy.
            let dense = x >= 0.5;
            if in_fill && (dense || on2) {
                let stride = if dense { 1 } else { 2 };
                let (k, of) = ((s - f0) / stride, (fill / stride).max(1));
                let pitch = match pieces.toms {
                    true => [gm::SNARE, gm::HIGH_TOM, gm::MID_TOM, gm::LOW_TOM][(k * 4 / of).min(3)],
                    false => gm::SNARE,
                };
                add(s, pitch, 80.0 + 35.0 * y - if k % 2 == 1 { 8.0 } else { 0.0 });
            }
        }
    }
    out.retain(|h| plays(follow, h.pitch));
    out
}

/// Whether the part plays this drum.
fn plays(follow: &Follow, pitch: u8) -> bool {
    let p = follow.pieces;
    match pitch {
        gm::KICK => p.kick,
        gm::SNARE | gm::SIDE_STICK => p.snare,
        gm::CLOSED_HAT | gm::OPEN_HAT => p.hats,
        gm::HIGH_TOM | gm::MID_TOM | gm::LOW_TOM => p.toms,
        _ => p.cymbals,
    }
}

/// The hits a track plays from `start` to `end`, seconds, with how strong each is (0 to 1):
/// its items that play, audio by their transients (once analysed), MIDI by their notes.
pub fn heard_hits(
    project: &Project,
    analysis: &HashMap<SourceId, Arc<Analysis>>,
    track: TrackId,
    start: f64,
    end: f64,
) -> Vec<(f64, f32)> {
    let Some(track) = project.track(track) else { return Vec::new() };
    let tempo = &project.props.tempo;
    let mut out = Vec::new();
    for item in track.lanes.iter().flat_map(|l| l.items.iter()).filter(|i| !i.mute && i.start < end && i.end() > start) {
        match &item.content {
            Content::Midi(midi) => {
                out.extend(midi.heard(item.start, item.end(), tempo).into_iter().map(|(on, _, n)| (on, n.vel as f32 / 127.0)))
            }
            Content::Audio { source, .. } => {
                if let Some(a) = analysis.get(source) {
                    out.extend(crate::transients::hits_of_item(a, item));
                }
            }
            Content::Click(_) => {}
        }
    }
    out.retain(|(at, _)| *at >= start - 1e-6 && *at < end);
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// The bars from `start` to `end`, seconds, each with its section and point.
pub fn bars(project: &Project, follow: &Follow, start: f64, end: f64) -> Vec<(Bar, Option<SectionId>)> {
    let tempo = &project.props.tempo;
    let mut out: Vec<(Bar, Option<SectionId>)> = Vec::new();
    let mut order: Vec<Option<SectionId>> = Vec::new();
    let mut bar = (tempo.bar_at_secs(start) + 1e-6).floor().max(0.0) as u32;
    while tempo.bar_start_secs(bar) < end - 1e-6 {
        let at = tempo.bar_start_secs(bar).max(start);
        let section = region_at(&project.props.sections, at).map(|s| s.id);
        let same = out.last().is_some_and(|(_, s)| *s == section);
        if !same {
            if let Some(last) = out.last_mut() {
                last.0.last = true;
            }
            order.push(section);
        }
        let nth = if same { out.last().map_or(0, |(b, _)| b.nth + 1) } else { 0 };
        let sig = tempo.signature_at_bar(bar);
        let steps = ((sig.bar_beats() * STEPS_PER_BEAT).round() as usize).max(1);
        let index = order.len() - 1;
        out.push((
            Bar { beat: tempo.beat_of_bar(bar), steps, section: index, nth, last: false, point: follow.point_of(section) },
            section,
        ));
        bar += 1;
    }
    if let Some(last) = out.last_mut() {
        last.0.last = true;
    }
    out
}

/// The source's hits laid on `bars`, as strengths a step.
fn lay(tempo: &TempoMap, bars: &[Bar], hits: &[(f64, f32)]) -> Vec<Vec<f32>> {
    let mut out: Vec<Vec<f32>> = bars.iter().map(|b| vec![0.0; b.steps]).collect();
    for (at, how) in hits {
        let beat = tempo.beat_at(*at);
        // The bar it lies in, or the next when it is nearer that bar's first step.
        let Some(n) = bars.iter().rposition(|b| b.beat <= beat + 0.5 / STEPS_PER_BEAT) else { continue };
        let step = ((beat - bars[n].beat) * STEPS_PER_BEAT).round().max(0.0) as usize;
        let (n, step) = if step >= bars[n].steps { (n + 1, 0) } else { (n, step) };
        if let Some(cell) = out.get_mut(n).and_then(|b| b.get_mut(step)) {
            *cell = cell.max(*how);
        }
    }
    out
}

/// The notes `item` should hold as it follows (none when it does not), counted from its start.
pub fn notes_of(project: &Project, analysis: &HashMap<SourceId, Arc<Analysis>>, item: &Item) -> Option<Clip> {
    let follow = item.follow.as_ref()?;
    let (start, end) = (item.start, item.end());
    let tempo = &project.props.tempo;
    let bars: Vec<Bar> = bars(project, follow, start, end).into_iter().map(|(b, _)| b).collect();
    let hits = follow.source.map(|s| heard_hits(project, analysis, s, start, end)).unwrap_or_default();
    let heard = lay(tempo, &bars, &hits);
    let zero = tempo.beat_at(start);
    let window = (tempo.beat_at(end) - zero) * PPQ as f64;
    let notes = make(follow, &bars, &heard)
        .into_iter()
        .map(|h| {
            let pitch = follow.kit.get(&h.pitch).copied().unwrap_or(h.pitch);
            Note::new(((h.beat - zero) * PPQ as f64).round() as i64, HIT_LEN, pitch, h.vel)
        })
        .filter(|n| n.at >= 0 && (n.at as f64) < window - 1e-6)
        .map(|n| Note { ch: 9, ..n })
        .collect();
    Some(Clip::new(notes, Vec::new()))
}

/// Whether `a` and `b` hold the same notes where they play.
fn same_notes(a: &Item, b: &Item) -> bool {
    match (a.midi(), b.midi()) {
        (Some(a), Some(b)) => a.clip.notes == b.clip.notes && a.offset == b.offset,
        _ => true,
    }
}

/// Keeps every part to its rule after an action, in the same step: a part whose notes the
/// action changed by hand stops following (16b: "it becomes plain notes"), and every part
/// that follows is made again from its recipe and its source as they are now. `before` is
/// the parts as they were when the transaction began.
pub(crate) fn fit(t: &mut Txn, before: &[Item]) -> Result<(), Error> {
    for was in before {
        let Some(now) = t.project().item(was.id).map(|p| p.item.clone()) else { continue };
        let kept = now.follow.is_some() && now.follow == was.follow && now.start == was.start && now.len == was.len;
        if kept && !same_notes(&now, was) {
            t.apply(Op::SetItem(Item { follow: None, ..now }))?;
        }
    }
    let parts: Vec<Item> = t
        .project()
        .all_tracks()
        .into_iter()
        .flat_map(|track| track.lanes.iter().flat_map(|l| l.items.iter()))
        .filter(|i| i.follow.is_some() && i.is_midi())
        .cloned()
        .collect();
    for part in parts {
        let Some(clip) = notes_of(t.project(), t.analysis, &part) else { continue };
        let Some(midi) = part.midi() else { continue };
        if midi.offset != 0.0 || midi.clip.notes != clip.notes || !midi.clip.controls.is_empty() {
            let content = Content::Midi(moody_model::Midi::new(clip));
            t.apply(Op::SetItem(Item { content, ..part }))?;
        }
    }
    Ok(())
}

/// The parts that follow, as they are: what `fit` compares with.
pub(crate) fn parts(project: &Project) -> Vec<Item> {
    project
        .all_tracks()
        .into_iter()
        .flat_map(|t| t.lanes.iter().flat_map(|l| l.items.iter()))
        .filter(|i| i.follow.is_some())
        .cloned()
        .collect()
}

impl Session {
    /// Makes the parts again whose sources were analysed since: as a step of its own, as a
    /// take is fitted to its attacks. Not while a drag is previewed.
    pub(crate) fn follow_waiting(&mut self) {
        if !self.follow_stale || self.previewing() {
            return;
        }
        self.follow_stale = false;
        if parts(self.project()).is_empty() {
            return;
        }
        let _ = self.edit("Follow the new take", |_| Ok(()));
    }
}

// ---------- the actions ----------

const CONTEXTS: &[Context] = &[Context::Timeline, Context::MidiEditor];

pub(crate) const ALSO: &[(&str, &str)] = &[
    ("follow.new", "drums, drummer, groove, beat, generate, follow, pattern"),
    ("follow.another_take", "variation, again, reroll"),
    ("follow.keep_notes", "freeze, bake, stop following"),
];

const NEW: &[Param] = &[
    Param::text("track", "The track to follow, by id; empty is the selected track or the selected items' track", Some("")),
    Param::text("to", "The drum track it goes on, by id; new for a new one; empty is the first drum track free there", Some("")),
    Param::text(
        "kit",
        "Where the drum track's map puts each piece, as gm:key pairs (36:36, 38:40); empty is General MIDI",
        Some(""),
    ),
];
const POINT: &[Param] = &[
    Param::text("section", "The section, by id; empty is the part's point outside every section", Some("")),
    Param::num("x", "Few hits (0) to many (1)", None),
    Param::num("y", "Light (0) to hard (1)", None),
];
const SHIFT: &[Param] =
    &[Param::num("dx", "How far towards many hits, -1 to 1", None), Param::num("dy", "How far towards hard, -1 to 1", None)];
const SOURCE: &[Param] = &[Param::text("track", "The track to follow, by id; empty follows nothing", None)];
const PERCENT: &[Param] = &[Param::num("percent", "How closely, 0 to 100; the default is 70", None)];
const PIECE: &[Param] =
    &[Param::text("piece", "kick, snare, hats, toms or cymbals", None), Param::flag("on", "Played, or left out", None)];
const FILLS: &[Param] = &[Param::text("fills", "ends (of sections), four (every 4 bars) or none", None)];
const SWUNG: &[Param] = &[Param::flag("on", "Off-steps played late", None)];

pub(crate) fn actions() -> Vec<ActionDef> {
    vec![
        edit("follow.new", "New drums that follow", CONTEXTS, NEW, can_start, new_part),
        edit("follow.set_point", "Set a section's point", CONTEXTS, POINT, has_part, |t, a| {
            let section = section_arg(t, a)?;
            let point = PadPoint::clamped(a.num("x"), a.num("y"));
            change(t, |f| match section {
                Some(id) => _ = f.points.insert(id, point),
                None => f.point = point,
            })
        }),
        edit("follow.shift_points", "Move every section's point", CONTEXTS, SHIFT, has_part, |t, a| {
            let (dx, dy) = (a.num("dx"), a.num("dy"));
            let ids = spanned(t)?;
            change(t, |f| {
                for id in &ids {
                    let p = f.point_of(*id);
                    let moved = PadPoint::clamped(p.x + dx, p.y + dy);
                    match id {
                        Some(id) => _ = f.points.insert(*id, moved),
                        None => f.point = moved,
                    }
                }
            })
        }),
        edit("follow.set_source", "Follow another track", CONTEXTS, SOURCE, has_part, set_source),
        edit("follow.set_tightness", "Follow more or less closely", CONTEXTS, PERCENT, has_part, |t, a| {
            let p = a.num("percent");
            if !(0.0..=100.0).contains(&p) {
                return Err(Error::Refused("how closely is from 0 to 100 %".into()));
            }
            change(t, |f| f.tight = p / 100.0)
        }),
        edit("follow.set_piece", "Play or leave out a drum", CONTEXTS, PIECE, has_part, |t, a| {
            let on = a.flag("on");
            let piece = a.text("piece").trim().to_lowercase();
            if !["kick", "snare", "hats", "toms", "cymbals"].contains(&piece.as_str()) {
                return Err(Error::Refused(format!("\"{piece}\" is not kick, snare, hats, toms or cymbals")));
            }
            change(t, |f| match piece.as_str() {
                "kick" => f.pieces.kick = on,
                "snare" => f.pieces.snare = on,
                "hats" => f.pieces.hats = on,
                "toms" => f.pieces.toms = on,
                _ => f.pieces.cymbals = on,
            })
        }),
        edit("follow.set_fills", "Set where fills go", CONTEXTS, FILLS, has_part, |t, a| {
            let fills = match a.text("fills").trim() {
                "ends" => Fills::Ends,
                "four" => Fills::EveryFour,
                "none" => Fills::None,
                other => return Err(Error::Refused(format!("\"{other}\" is not ends, four or none"))),
            };
            change(t, |f| f.fills = fills)
        }),
        edit("follow.set_swing", "Swing or straighten the drums", CONTEXTS, SWUNG, has_part, |t, a| {
            let on = a.flag("on");
            change(t, |f| f.swing = on)
        }),
        edit("follow.another_take", "Another take of the drums", CONTEXTS, &[], has_part, |t, _| {
            change(t, |f| f.take = f.take.wrapping_add(1).max(1))
        }),
        edit("follow.keep_notes", "Keep the drums as notes", CONTEXTS, &[], has_part, |t, _| {
            let item = part_of(t)?;
            t.apply(Op::SetItem(Item { follow: None, ..item }))
        }),
    ]
}

/// The selected part that follows: the first selected item that does.
pub(crate) fn selected_part(project: &Project, selected: &std::collections::BTreeSet<ItemId>) -> Option<ItemId> {
    selected.iter().copied().find(|id| project.item(*id).is_some_and(|p| p.item.follow.is_some()))
}

fn has_part(s: &Session) -> bool {
    selected_part(s.project(), &s.view().selection.items).is_some()
}

fn can_start(s: &Session) -> bool {
    !s.view().selection.tracks.is_empty() || !s.view().selection.items.is_empty()
}

fn part_of(t: &Txn) -> Result<Item, Error> {
    selected_part(t.project(), &t.view.selection.items)
        .and_then(|id| t.project().item(id))
        .map(|p| p.item.clone())
        .ok_or_else(|| Error::Refused("select a drum part that follows a track".into()))
}

/// Changes the selected part's recipe; `fit` makes its notes again.
fn change(t: &mut Txn, f: impl FnOnce(&mut Follow)) -> Result<(), Error> {
    let item = part_of(t)?;
    let mut follow = item.follow.clone().expect("a part follows");
    f(&mut follow);
    if Some(&follow) != item.follow.as_ref() {
        t.apply(Op::SetItem(Item { follow: Some(follow), ..item }))?;
    }
    Ok(())
}

/// The sections the selected part spans, in its order (none: outside every section).
fn spanned(t: &Txn) -> Result<Vec<Option<SectionId>>, Error> {
    let item = part_of(t)?;
    let follow = item.follow.as_ref().expect("a part follows");
    let mut out = Vec::new();
    for (_, s) in bars(t.project(), follow, item.start, item.end()) {
        if !out.contains(&s) {
            out.push(s);
        }
    }
    Ok(out)
}

fn section_arg(t: &Txn, a: &Args) -> Result<Option<SectionId>, Error> {
    match a.text("section").trim() {
        "" => Ok(None),
        text => t
            .project()
            .props
            .sections
            .iter()
            .find(|s| s.id.to_string() == text)
            .map(|s| Some(s.id))
            .ok_or_else(|| Error::Refused(format!("there is no section \"{text}\""))),
    }
}

fn track_arg(project: &Project, text: &str) -> Option<TrackId> {
    project.tracks_flat().into_iter().map(|(t, _)| t.id).find(|id| id.to_string() == text)
}

/// The name a part has while its name is its own: "Follows Bass".
fn name_for(project: &Project, source: Option<TrackId>) -> String {
    match source.and_then(|s| project.track(s)) {
        Some(track) => format!("Follows {}", track.props.name),
        None => "Drums".into(),
    }
}

fn set_source(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let text = a.text("track").trim().to_string();
    let source = match text.as_str() {
        "" => None,
        text => Some(track_arg(t.project(), text).ok_or_else(|| Error::Refused(format!("there is no track \"{text}\"")))?),
    };
    let item = part_of(t)?;
    let own = t.project().item(item.id).map(|p| p.track.id);
    if source.is_some() && source == own {
        return Err(Error::Refused("a part cannot follow its own track".into()));
    }
    let was = item.follow.as_ref().and_then(|f| f.source);
    // A name Moody gave follows the source; one given by hand stays.
    let named = item.name.as_deref().is_none_or(|n| n == name_for(t.project(), was));
    let name = if named { Some(name_for(t.project(), source)) } else { item.name.clone() };
    let mut follow = item.follow.clone().expect("a part follows");
    follow.source = source;
    t.apply(Op::SetItem(Item { follow: Some(follow), name, ..item }))
}

/// Where a part starts on the pad for each section: quiet sections low and left, loud and
/// busy ones high and right, by the source's hits a bar and their strength.
fn first_points(project: &Project, follow: &Follow, start: f64, end: f64, hits: &[(f64, f32)]) -> BTreeMap<SectionId, PadPoint> {
    let tempo = &project.props.tempo;
    let bars = bars(project, follow, start, end);
    let mut by: BTreeMap<SectionId, (usize, usize, f32)> = BTreeMap::new(); // bars, hits, strength summed
    for (n, (bar, section)) in bars.iter().enumerate() {
        let Some(id) = section else { continue };
        let from = tempo.secs_at(bar.beat);
        let to = bars.get(n + 1).map_or(end, |(b, _)| tempo.secs_at(b.beat));
        let entry = by.entry(*id).or_default();
        entry.0 += 1;
        for (_, how) in hits.iter().filter(|(at, _)| *at >= from && *at < to) {
            entry.1 += 1;
            entry.2 += how;
        }
    }
    by.into_iter()
        .map(|(id, (bars, hits, sum))| {
            let per_bar = hits as f64 / bars.max(1) as f64;
            let mean = if hits > 0 { sum as f64 / hits as f64 } else { 0.3 };
            (id, PadPoint::clamped((0.1 + (per_bar - 2.0) / 12.0).clamp(0.15, 0.85), (mean * 1.1 - 0.05).clamp(0.2, 0.85)))
        })
        .collect()
}

/// `follow.new`: a part that follows the selected track (or the selected items' track) over
/// its items, on the first drum track free there, or else on a new one.
/// Where `follow.new` would put a part: the track it follows, the stretch, and the first
/// drum track free there (none: a new track). `track` is as the action's argument.
pub fn place(project: &Project, view: &crate::View, track: &str) -> Result<(TrackId, f64, f64, Option<TrackId>), Error> {
    let source = match track.trim() {
        "" => view
            .selection
            .items
            .iter()
            .find_map(|id| project.item(*id).map(|p| p.track.id))
            .or_else(|| view.selection.tracks.iter().copied().find(|id| project.track(*id).is_some())),
        text => track_arg(project, text),
    }
    .ok_or_else(|| Error::Refused("select the track for the drums to follow".into()))?;
    let track = project.track(source).expect("found above");
    let playing: Vec<&Item> = track.lanes.iter().flat_map(|l| l.items.iter()).filter(|i| !i.mute).collect();
    let tempo = &project.props.tempo;
    let (start, end) = match view.range {
        Some((a, b)) if b > a => (a, b),
        _ => {
            let first = playing.iter().map(|i| i.start).min_by(f64::total_cmp);
            let last = playing.iter().map(|i| i.end()).max_by(f64::total_cmp);
            let (Some(first), Some(last)) = (first, last) else {
                return Err(Error::Refused(format!("{} has nothing to follow", track.props.name)));
            };
            let from = tempo.bar_start_secs((tempo.bar_at_secs(first) + 1e-6).floor().max(0.0) as u32);
            let to = tempo.bar_start_secs((tempo.bar_at_secs(last) - 1e-6).ceil().max(1.0) as u32);
            (from, to.max(from + moody_model::MIN_ITEM_LEN))
        }
    };
    // A drum track with nothing there.
    let free = |tr: &Track| {
        tr.id != source
            && tr.props.drum_map.is_some()
            && tr.lanes.iter().flat_map(|l| l.items.iter()).all(|i| i.end() <= start + 1e-6 || i.start >= end - 1e-6)
    };
    let found = project.tracks_flat().into_iter().map(|(tr, _)| tr).find(|tr| free(tr)).map(|tr| tr.id);
    Ok((source, start, end, found))
}

/// The kit argument read: `gm:key` pairs by commas.
fn kit_arg(text: &str) -> Result<BTreeMap<u8, u8>, Error> {
    let bad = || Error::Refused(format!("“{text}” is not a kit: gm:key pairs by commas, as 36:36, 38:40"));
    text.split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (gm, key) = p.split_once(':').ok_or_else(bad)?;
            Ok((gm.trim().parse().map_err(|_| bad())?, key.trim().parse().map_err(|_| bad())?))
        })
        .filter(|r: &Result<(u8, u8), Error>| r.as_ref().map_or(true, |(gm, key)| gm != key && *key < 128))
        .collect()
}

/// `follow.new`: a part that follows the selected track (or the selected items' track) over
/// its items, on the drum track asked for, else the first drum track free there, else a new one.
fn new_part(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (source, start, end, found) = place(t.project(), t.view, a.text("track"))?;
    let project = t.project();
    let kit = kit_arg(a.text("kit"))?;
    let mut follow = Follow::new(Some(source));
    let hits = heard_hits(project, t.analysis, source, start, end);
    follow.points = first_points(project, &follow, start, end, &hits);
    follow.kit = kit;
    let asked = match a.text("to").trim() {
        "" => found.map(Some),
        "new" => Some(None),
        text => {
            let id = track_arg(project, text).ok_or_else(|| Error::Refused(format!("there is no track {text}")))?;
            if id == source {
                return Err(Error::Refused("the drums cannot go on the track they follow".into()));
            }
            Some(Some(id))
        }
    };
    let target = match asked.flatten() {
        Some(id) => {
            // A track without a map is given General MIDI's, so its Drum grid names the pieces.
            if project.track(id).is_some_and(|tr| tr.props.drum_map.is_none()) {
                let mut props = project.track(id).expect("found above").props.clone();
                props.drum_map = Some(crate::midi::GENERAL_MIDI.to_string());
                t.apply(Op::SetTrack { id, props })?;
            }
            id
        }
        None => {
            let fx = t
                .installed
                .iter()
                .find(|p| p.instrument && p.drums)
                .map(|p| moody_model::FxKind::plugin(p.format, p.id.clone(), p.name.clone()));
            let mut new = Track::new("Drums");
            new.props.midi_in = Some(MidiIn::default());
            new.props.drum_map = Some(crate::midi::GENERAL_MIDI.to_string());
            new.props.fx = fx.into_iter().map(FxSlot::new).collect();
            let slot = match t.project().slot_of(source) {
                Some(slot) => moody_model::TrackSlot { index: slot.index + 1, ..slot },
                None => crate::actions::new_track_slot(t),
            };
            let id = new.id;
            t.apply(Op::InsertTrack { slot, track: new })?;
            id
        }
    };
    let mut item = Item::new_midi(Clip::default(), start, end - start);
    item.name = Some(name_for(t.project(), Some(source)));
    item.follow = Some(follow);
    t.view.selection.items = [item.id].into();
    t.view.selection.notes.clear();
    t.view.selection.tracks = [target].into();
    crate::takes::land(t, target, item)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bars4(n: usize, point: PadPoint) -> Vec<Bar> {
        (0..n).map(|i| Bar { beat: i as f64 * 4.0, steps: 16, section: 0, nth: i, last: i + 1 == n, point }).collect()
    }

    fn count(hits: &[Hit], pitch: u8, bar: usize) -> usize {
        hits.iter().filter(|h| h.pitch == pitch && (h.beat / 4.0).floor() as usize == bar).count()
    }

    #[test]
    fn hats_come_in_quarters_eighths_or_sixteenths_with_the_point_across() {
        let f = Follow { fills: Fills::None, ..Follow::new(None) };
        for (x, n) in [(0.1, 4), (0.4, 8), (0.9, 16)] {
            let hits = make(&f, &bars4(2, PadPoint { x, y: 0.5 }), &[]);
            assert_eq!(count(&hits, gm::CLOSED_HAT, 0) + count(&hits, gm::OPEN_HAT, 0), n, "at x {x}");
        }
    }

    #[test]
    fn at_full_follow_every_source_hit_on_a_beat_has_a_kick() {
        let f = Follow { tight: 1.0, fills: Fills::None, ..Follow::new(Some(TrackId::new())) };
        let mut heard = vec![0.0; 16];
        for s in [0, 4, 12] {
            heard[s] = 0.9;
        }
        let hits = make(&f, &bars4(1, PadPoint { x: 0.8, y: 0.5 }), &[heard]);
        for s in [0, 4, 12] {
            assert!(hits.iter().any(|h| h.pitch == gm::KICK && h.beat == s as f64 / 4.0), "no kick on step {s}");
        }
    }

    #[test]
    fn without_a_source_the_kicks_are_the_same_whatever_is_heard() {
        let f = Follow { fills: Fills::None, ..Follow::new(None) };
        let b = bars4(2, PadPoint { x: 0.6, y: 0.5 });
        let kicks = |h: Vec<Hit>| h.into_iter().filter(|h| h.pitch == gm::KICK).collect::<Vec<_>>();
        assert_eq!(kicks(make(&f, &b, &[])), kicks(make(&f, &b, &[vec![1.0; 16], vec![1.0; 16]])));
    }

    #[test]
    fn light_plays_a_side_stick_and_hard_the_ride() {
        let f = Follow { fills: Fills::None, ..Follow::new(None) };
        let light = make(&f, &bars4(1, PadPoint { x: 0.4, y: 0.1 }), &[]);
        assert!(light.iter().any(|h| h.pitch == gm::SIDE_STICK) && !light.iter().any(|h| h.pitch == gm::SNARE));
        let hard = make(&f, &bars4(1, PadPoint { x: 0.4, y: 0.9 }), &[]);
        assert!(hard.iter().any(|h| h.pitch == gm::RIDE) && !hard.iter().any(|h| h.pitch == gm::CLOSED_HAT));
    }

    #[test]
    fn the_same_settings_give_the_same_hits_and_another_take_changes_only_off_the_beat() {
        let f = Follow { fills: Fills::None, ..Follow::new(None) };
        let b = bars4(4, PadPoint { x: 0.85, y: 0.5 });
        assert_eq!(make(&f, &b, &[]), make(&f, &b, &[]));
        let on_beat = |h: Vec<Hit>| h.into_iter().filter(|h| h.beat.fract() == 0.0 && h.pitch != gm::KICK).collect::<Vec<_>>();
        let other = Follow { take: 2, ..f.clone() };
        assert_eq!(on_beat(make(&f, &b, &[])), on_beat(make(&other, &b, &[])));
        assert_ne!(make(&f, &b, &[]), make(&other, &b, &[]));
    }

    #[test]
    fn a_fill_ends_the_section_and_a_crash_starts_it() {
        let f = Follow::new(None);
        let hits = make(&f, &bars4(4, PadPoint { x: 0.8, y: 0.6 }), &[]);
        assert!(hits.iter().any(|h| h.pitch == gm::CRASH && h.beat == 0.0));
        assert_eq!(hits.iter().filter(|h| h.pitch == gm::CRASH).count(), 1);
        assert!(count(&hits, gm::LOW_TOM, 3) > 0 && count(&hits, gm::HIGH_TOM, 0) == 0);
    }

    #[test]
    fn a_bar_of_seven_eighths_has_no_hit_past_its_fourteenth_step() {
        let f = Follow::new(None);
        let b = vec![Bar { beat: 0.0, steps: 14, section: 0, nth: 0, last: true, point: PadPoint { x: 0.9, y: 0.5 } }];
        assert!(make(&f, &b, &[]).iter().all(|h| h.beat < 3.5));
    }

    #[test]
    fn a_piece_left_out_is_not_played() {
        let f = Follow { pieces: moody_model::Pieces { hats: false, ..Default::default() }, ..Follow::new(None) };
        let hits = make(&f, &bars4(2, PadPoint::MIDDLE), &[]);
        assert!(!hits.iter().any(|h| [gm::CLOSED_HAT, gm::OPEN_HAT].contains(&h.pitch)));
    }
}
