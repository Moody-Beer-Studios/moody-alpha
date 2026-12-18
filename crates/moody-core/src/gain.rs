//! The gain line of an audio item (16a): its points added, moved, removed and cleared. A
//! point is named by where it is heard on the timeline and kept by the source second
//! played there (`moody_model::GainLine`), so it stays on its words when the item moves.
//!
//! The line is the item's alone: an edit group does not share it, as it does not share an
//! item's gain (`groups::FREE`).

use crate::Error;
use crate::actions::{ActionDef, TIMELINE, edit};
use crate::args::{Args, Param};
use crate::session::{Session, Txn};
use moody_model::{AutoPoint, GAIN_LINE_RANGE, GAIN_POINT_GAP, GainLine, Item, ItemId, Op};

/// The other names of the gain line's actions (see `ActionDef::also`).
pub(crate) const ALSO: &[(&str, &str)] = &[
    ("item.add_gain_point", "clip gain, volume envelope, gain envelope, level point, rubber band"),
    ("item.move_gain_point", "clip gain, volume envelope, drag level, duck, dip, raise"),
    ("item.remove_gain_point", "delete level point, clip gain, volume envelope"),
    ("item.clear_gain_line", "reset clip gain, flatten volume envelope, remove gain line"),
    ("item.set_gain_line", "clip gain, volume envelope, draw gain line"),
    ("item.raise_gain_over", "clip gain, lower, louder, quieter, duck a word, boost a word"),
    ("item.reset_gain_over", "clip gain, 0 dB, flatten"),
    ("item.mute_gain_over", "silence a breath, remove a click, clip gain, mute a word"),
];

/// How long the gain line takes to reach a stretch raised or put back, source seconds: the
/// fader's glide, which the listening pack hears as clean.
pub const RAMP: f64 = 0.01;
/// How long it takes to reach a stretch muted: the Mute tool's, short enough to take a
/// click out between two sounds (16a).
pub const MUTE_RAMP: f64 = 0.005;

pub(crate) fn actions() -> Vec<ActionDef> {
    const ADD: &[Param] = &[
        Param::text("item", "The item's id", None),
        Param::num("at", "Where on the timeline, seconds: inside the item", None),
        Param::num("db", "The level it sets, dB: -150 is silence, 12 the most", None),
    ];
    const MOVE: &[Param] = &[
        Param::text("item", "The item's id", None),
        Param::num("from", "Where on the timeline the point is, seconds", None),
        Param::num("to", "Where it goes, seconds: inside the item, between its neighbours", None),
        Param::num("db", "The level it sets, dB: -150 is silence, 12 the most", None),
    ];
    const OVER: &[Param] = &[
        Param::text("item", "The item's id", None),
        Param::num("from", "Where the stretch starts on the timeline, seconds", None),
        Param::num("to", "Where it ends, seconds", None),
    ];
    const RAISE: &[Param] = &[
        Param::text("item", "The item's id", None),
        Param::num("from", "Where the stretch starts on the timeline, seconds", None),
        Param::num("to", "Where it ends, seconds", None),
        Param::num("db", "How much louder, dB: negative is quieter", None),
    ];
    const SET: &[Param] = &[
        Param::text("item", "The item's id", None),
        Param::text(
            "points",
            "The line's points as second of the source:dB, or :dB:bend, separated by commas (\"1.2:-6, 1.5:0\"); empty for none",
            None,
        ),
    ];
    const AT: &[Param] =
        &[Param::text("item", "The item's id", None), Param::num("at", "Where on the timeline the point is, seconds", None)];
    vec![
        edit("item.add_gain_point", "Add gain point", TIMELINE, ADD, always, |t, a| {
            let item = audio_item(t, a)?;
            let s = source_inside(&item, a.num("at"))?;
            let line = item.gain_line.with_point(s, a.num("db")).ok_or_else(|| refused("there is a gain point there already"))?;
            set_line(t, item, line)
        }),
        edit("item.move_gain_point", "Move gain point", TIMELINE, MOVE, always, |t, a| {
            let item = audio_item(t, a)?;
            let from = source_of(&item, a.num("from"))?;
            let i = item.gain_line.nearest(from, GAIN_POINT_GAP).ok_or_else(|| refused("there is no gain point there"))?;
            let to = a.num("to").clamp(item.start, item.end());
            let to = source_of(&item, to)?;
            let line = item.gain_line.moved(i, to, a.num("db"));
            set_line(t, item, line)
        }),
        edit("item.remove_gain_point", "Remove gain point", TIMELINE, AT, always, |t, a| {
            let item = audio_item(t, a)?;
            let s = source_of(&item, a.num("at"))?;
            let i = item.gain_line.nearest(s, GAIN_POINT_GAP).ok_or_else(|| refused("there is no gain point there"))?;
            let line = item.gain_line.without(i);
            set_line(t, item, line)
        }),
        edit("item.set_gain_line", "Set the gain line", TIMELINE, SET, always, |t, a| {
            let item = audio_item(t, a)?;
            let line = parse_points(a.text("points"))?;
            set_line(t, item, line)
        }),
        edit("item.raise_gain_over", "Change the gain over a stretch", TIMELINE, RAISE, always, |t, a| {
            let by = a.num("db");
            if !by.is_finite() {
                return Err(refused("a level is a number of dB"));
            }
            over(t, a, RAMP, |db| db + by)
        }),
        edit("item.reset_gain_over", "Put the gain back to 0 dB over a stretch", TIMELINE, OVER, always, |t, a| {
            over(t, a, RAMP, |_| 0.0)
        }),
        edit("item.mute_gain_over", "Mute a stretch with the gain line", TIMELINE, OVER, always, |t, a| {
            over(t, a, MUTE_RAMP, |_| GAIN_LINE_RANGE.0)
        }),
        edit("item.clear_gain_line", "Clear the gain line", TIMELINE, &[], has_lined, |t, _| {
            let items: Vec<Item> = t.selected_items().into_iter().map(|p| p.item).filter(|i| !i.gain_line.is_empty()).collect();
            if items.is_empty() {
                return Err(refused("none of the selected items has a gain line"));
            }
            for item in items {
                t.apply(Op::SetItem(Item { gain_line: GainLine::default(), ..item }))?;
            }
            Ok(())
        }),
    ]
}

fn always(_: &Session) -> bool {
    true
}

fn has_lined(s: &Session) -> bool {
    let selected = &s.view().selection.items;
    selected.iter().any(|id| s.project().item(*id).is_some_and(|f| !f.item.gain_line.is_empty()))
}

fn refused(why: &str) -> Error {
    Error::Refused(why.into())
}

/// The audio item the arguments name.
fn audio_item(t: &Txn, a: &Args) -> Result<Item, Error> {
    let text = a.text("item");
    let id: ItemId = text.parse().map_err(|_| Error::Refused(format!("\"{text}\" is not an item id")))?;
    let found = t.project().item(id).ok_or_else(|| refused("there is no such item"))?;
    match found.item.source() {
        Some(_) => Ok(found.item.clone()),
        None => Err(refused("only audio items have a gain line")),
    }
}

/// The source second `item` plays at `t` on the timeline.
fn source_of(item: &Item, t: f64) -> Result<f64, Error> {
    if !t.is_finite() {
        return Err(refused("a time is a number of seconds"));
    }
    item.source_at(t).ok_or_else(|| refused("only audio items have a gain line"))
}

/// As `source_of`, for a time that must be inside the item.
fn source_inside(item: &Item, t: f64) -> Result<f64, Error> {
    if t < item.start || t > item.end() {
        return Err(refused("a gain point goes inside the item"));
    }
    source_of(item, t)
}

/// Sets the gain line of the item the arguments name over its stretch `from` to `to`
/// with `f`, ramped over `ramp`, leaving out the points that then change nothing.
fn over(t: &mut Txn, a: &Args, ramp: f64, f: impl Fn(f64) -> f64) -> Result<(), Error> {
    let item = audio_item(t, a)?;
    let (from, to) = (a.num("from"), a.num("to"));
    if !from.is_finite() || !to.is_finite() {
        return Err(refused("a time is a number of seconds"));
    }
    let (from, to) = (from.min(to).max(item.start), from.max(to).min(item.end()));
    if to - from < GAIN_POINT_GAP {
        return Err(refused("the stretch is not inside the item"));
    }
    let (x, y) = (source_of(&item, from)?, source_of(&item, to)?);
    let line = item.gain_line.over(x.min(y), x.max(y), ramp, f).tidy();
    if line == item.gain_line {
        return Err(refused("the gain line is like that there already"));
    }
    set_line(t, item, line)
}

/// A line written as `second:dB` pairs (or `second:dB:bend`), in any order.
fn parse_points(text: &str) -> Result<GainLine, Error> {
    let mut points = Vec::new();
    for pair in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let numbers: Vec<Option<f64>> = pair.split(':').map(|n| n.trim().parse::<f64>().ok().filter(|n| n.is_finite())).collect();
        let (s, db, bend) = match numbers[..] {
            [Some(s), Some(db)] => (s, db, 0.0),
            [Some(s), Some(db), Some(bend)] => (s, db, bend),
            _ => return Err(Error::Refused(format!("\"{pair}\" is not a second of the source and a level, as 1.2:-6"))),
        };
        let (lo, hi) = GAIN_LINE_RANGE;
        points.push(AutoPoint { bend, ..AutoPoint::new(s, db.clamp(lo, hi)) });
    }
    points.sort_by(|p, q| p.t.total_cmp(&q.t));
    if points.windows(2).any(|w| w[1].t - w[0].t < GAIN_POINT_GAP) {
        return Err(refused("two points are at one place"));
    }
    Ok(GainLine(points))
}

fn set_line(t: &mut Txn, item: Item, gain_line: GainLine) -> Result<(), Error> {
    t.apply(Op::SetItem(Item { gain_line, ..item }))?;
    Ok(())
}

/// The points of `item`'s gain line that are heard inside it, as times on the timeline
/// with the level each sets, in the order they are heard: what the window draws.
pub fn gain_points(item: &Item) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> =
        item.gain_line.points().iter().filter_map(|p| item.time_of_source(p.t).map(|t| (t, p.v))).collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}
