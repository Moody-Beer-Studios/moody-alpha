//! Warp markers and stretch (D-10): the actions the Stretch tool, the menus and the palette
//! run. A marker is added where the audio is (nothing changes until it moves), moved to
//! take the audio under it along while its neighbours stay, and removed; an item is
//! stretched whole by its edges or to a ratio. Edits pin the item's edges first, so they
//! act as markers: the audio at an edge stays at the edge.
//!
//! An item set to varispeed plays the same map as a tape would: the pitch follows the
//! speed. It is a property of the item, kept when its markers go.
//!
//! Every action names its item by id (or works on the selection), so edit groups run it
//! on each counterpart with the same times: their maps stay alike to the sample.

use crate::Error;
use crate::actions::{ActionDef, TIMELINE, edit};
use crate::args::{Args, Param};
use crate::session::{Session, Txn};
use moody_model::{
    Item, ItemId, MARKER_GAP, Op, STRETCH_RANGE,
    StretchMode::{self, *},
    Warp, WarpMarker,
};

/// The other names of the warp actions (see `ActionDef::also`).
pub(crate) const ALSO: &[(&str, &str)] = &[
    ("item.add_warp_marker", "stretch marker, warp point, anchor, elastic audio, flex"),
    ("item.move_warp_marker", "drag stretch marker, warp, time stretch, elastic audio, flex, tighten"),
    ("item.remove_warp_marker", "delete stretch marker, unwarp point"),
    ("item.clear_warp", "remove stretch, unwarp, reset warp, original timing"),
    ("item.set_stretch", "time stretch, stretch ratio, slow down, speed up, tempo, length, elastic audio"),
    ("item.stretch_to", "time stretch edge, stretch tool, elastic audio, fit"),
    ("item.adjust_rate", "item rate, playback rate, tape speed, repitch, semitone, resample, faster, slower"),
    ("item.toggle_varispeed", "tape speed, pitch follows speed, repitch, resample, chipmunk, slow down, half speed"),
    ("item.stretch_as_general", "stretch mode, stretch algorithm, default, drums, band, mix"),
    ("item.stretch_as_voice", "stretch mode, stretch algorithm, vocal, singing, speech, solo, monophonic, bass"),
    ("item.stretch_as_chords", "stretch mode, stretch algorithm, polyphonic, pad, piano, strum, sustained, phase vocoder"),
    ("item.adjust_pitch", "pitch shift, transpose, semitone, cent, detune, key, higher, lower, keep length, preserve length"),
    ("item.set_pitch", "pitch shift, transpose, semitones, reset pitch, key, keep length"),
];

/// The furthest an item is transposed, semitones either way: its grains then read four
/// times as fast, or a quarter.
pub const TRANSPOSE_TOP: f64 = 24.0;

pub(crate) fn actions() -> Vec<ActionDef> {
    const AT: &[Param] =
        &[Param::text("item", "The item's id", None), Param::num("at", "Where on the timeline, seconds: inside the item", None)];
    const MOVE: &[Param] = &[
        Param::text("item", "The item's id", None),
        Param::num("from", "Where on the timeline the marker is, seconds; one is added there when there is none", None),
        Param::num("to", "Where it goes, seconds: between its neighbours", None),
    ];
    const RATIO: &[Param] =
        &[Param::num("ratio", "How long the item is heard against its source: 2 is twice as long, 1 as recorded", None)];
    const RATE: &[Param] =
        &[Param::num("semitones", "Faster and higher by so many semitones, as tape; negative is slower and lower", None)];
    const PITCH: &[Param] =
        &[Param::num("semitones", "Higher by so many semitones, its length kept; negative is lower, 0.01 a cent", None)];
    const SET_PITCH: &[Param] =
        &[Param::num("semitones", "How many semitones higher it plays than recorded, its length kept: 0 as recorded", None)];
    const EDGES: &[Param] = &[
        Param::text("item", "The item's id", None),
        Param::num("start", "Its new start on the timeline, seconds", None),
        Param::num("end", "Its new end on the timeline, seconds", None),
    ];
    vec![
        edit("item.add_warp_marker", "Add warp marker", TIMELINE, AT, always, |t, a| {
            let item = audio_item(t, a)?;
            let x = frame(&item, a.num("at"))?;
            let (lo, hi) = edges(&item);
            if x <= lo + MARKER_GAP || x >= hi - MARKER_GAP {
                return Err(Error::Refused("a warp marker goes inside the item, not on its edge".into()));
            }
            if item.warp.nearest(x, MARKER_GAP).is_some() {
                return Err(Error::Refused("there is a warp marker there already".into()));
            }
            set_warp(t, item.clone(), item.warp.pinned(lo, hi).with_marker(x))
        }),
        edit("item.move_warp_marker", "Move warp marker", TIMELINE, MOVE, always, |t, a| {
            let item = audio_item(t, a)?;
            let (from, to) = (frame(&item, a.num("from"))?, frame(&item, a.num("to"))?);
            let (lo, hi) = edges(&item);
            // Where there is none, one is added there first: a drag in the body of an item.
            let mut warp = item.warp.pinned(lo, hi);
            if warp.nearest(from, MARKER_GAP).is_none() && from > lo + MARKER_GAP && from < hi - MARKER_GAP {
                warp = warp.with_marker(from);
            }
            let i = warp.nearest(from, MARKER_GAP).ok_or_else(|| Error::Refused("there is no warp marker there".into()))?;
            if i == 0 || i == warp.markers().len() - 1 {
                return Err(Error::Refused("the item's edges stay where they are: stretch it by its edge instead".into()));
            }
            warp.0[i].at = clamp_between(&warp, i, to);
            set_warp(t, item, warp)
        }),
        edit("item.remove_warp_marker", "Remove warp marker", TIMELINE, AT, always, |t, a| {
            let item = audio_item(t, a)?;
            let x = frame(&item, a.num("at"))?;
            let warp = item.warp.without(x).ok_or_else(|| Error::Refused("there is no warp marker there".into()))?;
            if !warp.is_valid() {
                return Err(Error::Refused("without that marker the audio around it would be stretched too far".into()));
            }
            set_warp(t, item, warp)
        }),
        edit("item.clear_warp", "Clear warp", TIMELINE, &[], has_warped, |t, _| {
            let items: Vec<Item> = t.selected_items().into_iter().map(|p| p.item).filter(|i| !i.warp.is_empty()).collect();
            if items.is_empty() {
                return Err(Error::Refused("none of the selected items is warped".into()));
            }
            for item in items {
                t.apply(Op::SetItem(unwarped(item)))?;
            }
            Ok(())
        }),
        edit("item.set_stretch", "Set stretch ratio", TIMELINE, RATIO, has_items, |t, a| {
            let ratio = a.num("ratio");
            let (slow, fast) = (1.0 / STRETCH_RANGE.1, 1.0 / STRETCH_RANGE.0);
            if !(slow..=fast).contains(&ratio) {
                return Err(Error::Refused(format!("a stretch ratio is from {slow} to {fast}")));
            }
            let items: Vec<Item> = t.selected_items().into_iter().map(|p| p.item).filter(|i| i.source().is_some()).collect();
            if items.is_empty() {
                return Err(Error::Refused("only audio items are stretched".into()));
            }
            for item in items {
                let factor = ratio / stretch_of(&item);
                let end = item.start + item.len * factor;
                t.apply(Op::SetItem(stretched(&item, item.start, end)?))?;
            }
            Ok(())
        }),
        edit("item.toggle_varispeed", "Varispeed", TIMELINE, &[], has_items, |t, _| {
            let items: Vec<Item> = t.selected_items().into_iter().map(|p| p.item).filter(|i| i.source().is_some()).collect();
            if items.is_empty() {
                return Err(Error::Refused("only audio items play at a speed".into()));
            }
            let on = !items.iter().all(|i| i.varispeed);
            // On, the pitch follows the speed: a transpose of its own goes.
            for item in items.into_iter().filter(|i| i.varispeed != on) {
                let transpose = if on { 0.0 } else { item.transpose };
                t.apply(Op::SetItem(Item { varispeed: on, transpose, ..item }))?;
            }
            Ok(())
        }),
        edit(
            "item.stretch_as_general",
            "Stretch as any sound",
            TIMELINE,
            &[],
            |s| not_yet(s, General),
            |t, _| stretch_as(t, General),
        ),
        edit("item.stretch_as_voice", "Stretch as a voice", TIMELINE, &[], |s| not_yet(s, Voice), |t, _| stretch_as(t, Voice)),
        edit(
            "item.stretch_as_chords",
            "Stretch as held chords",
            TIMELINE,
            &[],
            |s| not_yet(s, Chords),
            |t, _| stretch_as(t, Chords),
        ),
        edit("item.adjust_rate", "Change item speed and pitch", TIMELINE, RATE, has_items, |t, a| {
            // Faster by a semitone is shorter by 2^(1/12), as tape is: the pitch follows.
            let factor = 2f64.powf(-a.num("semitones") / 12.0);
            let items: Vec<Item> = t.selected_items().into_iter().map(|p| p.item).filter(|i| i.source().is_some()).collect();
            if items.is_empty() {
                return Err(Error::Refused("only audio items play at a speed".into()));
            }
            for item in items {
                let changed = stretched(&item, item.start, item.start + item.len * factor)?;
                t.apply(Op::SetItem(Item { varispeed: true, transpose: 0.0, ..changed }))?;
            }
            Ok(())
        }),
        edit("item.adjust_pitch", "Change item pitch", TIMELINE, PITCH, has_items, |t, a| {
            let by = a.num("semitones");
            transpose(t, |now| now + by)
        }),
        edit("item.set_pitch", "Set item pitch", TIMELINE, SET_PITCH, has_items, |t, a| {
            let to = a.num("semitones");
            transpose(t, |_| to)
        }),
        edit("item.stretch_to", "Stretch item to", TIMELINE, EDGES, always, |t, a| {
            let item = audio_item(t, a)?;
            let (start, end) = (a.num("start"), a.num("end"));
            t.apply(Op::SetItem(stretched(&item, start, end)?))?;
            Ok(())
        }),
    ]
}

/// Transposes the selected audio items to `to` of what each is at now, their length kept.
/// A varispeed item is played with its pitch kept from then on, so the pitch its speed gave
/// it, where the speed is one throughout, is where it starts from.
fn transpose(t: &mut Txn, to: impl Fn(f64) -> f64) -> Result<(), Error> {
    let items: Vec<Item> = t.selected_items().into_iter().map(|p| p.item).filter(|i| i.source().is_some()).collect();
    if items.is_empty() {
        return Err(Error::Refused("only audio items are transposed".into()));
    }
    for item in items {
        let now = match (item.varispeed, one_speed(&item.warp)) {
            (true, Some(speed)) => 12.0 * speed.log2(),
            (true, None) => 0.0,
            (false, _) => item.transpose,
        };
        let semitones = to(now);
        if !semitones.is_finite() || semitones.abs() > TRANSPOSE_TOP + 1e-9 {
            return Err(Error::Refused(format!("an item is transposed by at most {TRANSPOSE_TOP} semitones either way")));
        }
        // Whole cents, so that steps up and down come back to where they began.
        let semitones = (semitones * 100.0).round() / 100.0;
        if semitones != item.transpose || item.varispeed {
            t.apply(Op::SetItem(Item { transpose: semitones, varispeed: false, ..item }))?;
        }
    }
    Ok(())
}

/// The speed a map plays its source at throughout, when it has one.
fn one_speed(warp: &Warp) -> Option<f64> {
    let m = warp.markers();
    let speed = |i: usize| (m[i + 1].src - m[i].src) / (m[i + 1].at - m[i].at);
    match m.len() {
        0 | 1 => Some(1.0),
        n => (1..n - 1).all(|i| (speed(i) - speed(0)).abs() < 1e-9).then(|| speed(0)),
    }
}

fn always(_: &Session) -> bool {
    true
}

/// Whether an audio item of the selection is not stretched as `mode` yet.
fn not_yet(s: &Session, mode: StretchMode) -> bool {
    let other = |i: &Item| i.source().is_some() && i.stretch_mode != mode;
    s.view().selection.items.iter().any(|id| s.project().item(*id).is_some_and(|f| other(f.item)))
}

/// Each audio item of the selection stretched as `mode`, now or once it is stretched.
fn stretch_as(t: &mut Txn, mode: StretchMode) -> Result<(), Error> {
    for item in t.selected_items().into_iter().map(|p| p.item).filter(|i| i.source().is_some() && i.stretch_mode != mode) {
        t.apply(Op::SetItem(Item { stretch_mode: mode, ..item }))?;
    }
    Ok(())
}

fn has_items(s: &Session) -> bool {
    !s.view().selection.items.is_empty()
}

fn has_warped(s: &Session) -> bool {
    let selected = &s.view().selection.items;
    !selected.is_empty() && selected.iter().any(|id| s.project().item(*id).is_some_and(|f| !f.item.warp.is_empty()))
}

/// The audio item the arguments name.
fn audio_item(t: &Txn, a: &Args) -> Result<Item, Error> {
    let text = a.text("item");
    let id: ItemId = text.parse().map_err(|_| Error::Refused(format!("\"{text}\" is not an item id")))?;
    let found = t.project().item(id).ok_or_else(|| Error::Refused("there is no such item".into()))?;
    match found.item.source() {
        Some(_) => Ok(found.item.clone()),
        None => Err(Error::Refused("only audio items have warp markers".into())),
    }
}

/// The item's edges in its unwarped frame.
pub(crate) fn edges(item: &Item) -> (f64, f64) {
    let offset = item.offset().unwrap_or(0.0);
    (offset, offset + item.len)
}

/// Where `t` on the timeline is in the item's unwarped frame.
fn frame(item: &Item, t: f64) -> Result<f64, Error> {
    if !t.is_finite() {
        return Err(Error::Refused("a time is a number of seconds".into()));
    }
    item.frame_at(t).ok_or_else(|| Error::Refused("only audio items have warp markers".into()))
}

/// `to` (the frame) for marker `i`, kept between its neighbours so that neither piece
/// beside it plays faster or slower than `STRETCH_RANGE` allows.
pub(crate) fn clamp_between(warp: &Warp, i: usize, to: f64) -> f64 {
    let m = warp.markers();
    let (l, me, r) = (m[i - 1], m[i], m[i + 1]);
    let (slow, fast) = STRETCH_RANGE;
    let lo = (l.at + (me.src - l.src) / fast).max(r.at - (r.src - me.src) / slow);
    let hi = (l.at + (me.src - l.src) / slow).min(r.at - (r.src - me.src) / fast);
    to.clamp(lo, hi.max(lo))
}

/// `item` with `warp`, or with none when it plays as recorded; refused if it stretches
/// too far.
pub(crate) fn set_warp(t: &mut Txn, item: Item, warp: Warp) -> Result<(), Error> {
    if !warp.is_valid() {
        return Err(Error::Refused("that would stretch the audio too far: a quarter to four times its speed".into()));
    }
    let warp = tidy(&item, warp);
    t.apply(Op::SetItem(Item { warp, ..item }))?;
    Ok(())
}

/// `warp` for `item`, or none when it has no marker inside the item and plays as recorded:
/// a marker that changes nothing yet is kept, as it is there to be moved.
fn tidy(item: &Item, warp: Warp) -> Warp {
    let (lo, hi) = edges(item);
    let inside = warp.markers().iter().any(|m| m.at > lo + MARKER_GAP * 0.5 && m.at < hi - MARKER_GAP * 0.5);
    if !inside && warp.plain() == Some(0.0) { Warp::default() } else { warp }
}

/// How long `item` is heard against the stretch of source it plays: 1 unwarped.
pub fn stretch_of(item: &Item) -> f64 {
    let (lo, hi) = edges(item);
    let source = item.warp.source(hi) - item.warp.source(lo);
    if source > 0.0 { item.len / source } else { 1.0 }
}

/// `item` playing the same stretch of its source from `start` to `end`: the whole map
/// scaled, with its pitch kept.
pub fn stretched(item: &Item, start: f64, end: f64) -> Result<Item, Error> {
    if !(start.is_finite() && end.is_finite()) || end - start < moody_model::MIN_ITEM_LEN || start < 0.0 {
        return Err(Error::Refused("an item needs a length, from time zero on".into()));
    }
    let (lo, hi) = edges(item);
    let factor = (end - start) / item.len;
    let warp = item.warp.pinned(lo, hi).scaled(lo, factor);
    if !warp.is_valid() {
        return Err(Error::Refused("that would stretch the audio too far: a quarter to four times its speed".into()));
    }
    let mut out = item.clone();
    out.warp = tidy(item, warp);
    out.start = start;
    out.len = end - start;
    out.fade_in.len *= factor;
    out.fade_out.len *= factor;
    out.fit_fades();
    Ok(out)
}

/// `item` with no warp, its start playing what it plays now.
fn unwarped(item: Item) -> Item {
    let (lo, hi) = edges(&item);
    let mut out = item.clone();
    let at = if item.reversed { item.warp.source(hi) - item.len } else { item.warp.source(lo) };
    if let moody_model::Content::Audio { offset, .. } = &mut out.content {
        *offset = at.max(0.0);
    }
    out.warp = Warp::default();
    out
}

/// The markers of `item` inside it (not the pins at its edges), as times on the timeline
/// with the source second each plays: what the window draws.
pub fn markers(item: &Item) -> Vec<(f64, WarpMarker)> {
    let (lo, hi) = edges(item);
    item.warp
        .markers()
        .iter()
        .filter(|m| m.at > lo + MARKER_GAP * 0.5 && m.at < hi - MARKER_GAP * 0.5)
        .filter_map(|m| item.time_of_frame(m.at).map(|t| (t, *m)))
        .collect()
}
