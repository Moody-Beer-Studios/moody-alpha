//! Items: splitting, moving, copying, gluing, trimming, their gain and fades.

use super::*;

pub(super) fn actions() -> Vec<ActionDef> {
    vec![
        edit("item.split_at_cursor", "Split items at cursor", TIMELINE, EXACT, can_split, |t, a| {
            split(t, t.view.cursor, a.flag("exact"))
        }),
        edit("item.split_at", "Split items at time", TIMELINE, SPLIT_AT, has_selection, |t, a| {
            split(t, a.num("seconds"), a.flag("exact"))
        }),
        edit("item.split_at_range", "Split items at the range", TIMELINE, EXACT, can_split_range, split_at_range),
        edit("item.delete", "Delete items", TIMELINE, &[], has_selection, |t, _| {
            for p in t.selected_items() {
                t.apply(Op::RemoveItem(p.item.id))?;
            }
            Ok(())
        }),
        edit("item.move_by", "Move items", TIMELINE, MOVE, has_selection, move_by),
        edit("item.duplicate", "Duplicate items", TIMELINE, DUPLICATE, has_selection, duplicate),
        edit("item.duplicate_to", "Duplicate items", TIMELINE, COPY, has_selection, duplicate_to),
        edit("item.glue", "Glue items", TIMELINE, &[], has_selection, glue),
        edit("item.trim_start_to_cursor", "Trim item start to cursor", TIMELINE, CROSSFADE, has_items, |t, a| {
            let at = t.view.cursor;
            trim(t, a, |item| (at, item.end()))
        }),
        edit("item.trim_end_to_cursor", "Trim item end to cursor", TIMELINE, CROSSFADE, has_items, |t, a| {
            let at = t.view.cursor;
            trim(t, a, |item| (item.start, at))
        }),
        edit("item.trim_by", "Trim items", TIMELINE, TRIM, has_items, |t, a| {
            let (ds, de) = (a.num("start"), a.num("end"));
            trim(t, a, |item| (item.start + ds, item.end() + de))
        }),
        edit("item.slip_by", "Slip item contents", TIMELINE, SECONDS, has_items, |t, a| {
            let by = a.num("seconds");
            each_item(t, |item, source_secs| {
                // Positive moves the audio later, so the item shows earlier source material.
                // Clicks sit on the tempo map and cannot slip.
                // A reversed item shows its source backwards, so moving the audio later
                // shows later source material.
                let (len, by) = (item.len, if item.reversed { -by } else { by });
                match &mut item.content {
                    Content::Audio { offset, .. } => *offset = (*offset - by).min(source_secs - len).max(0.0),
                    // Notes have no file to run out of.
                    Content::Midi(midi) => midi.offset -= by,
                    Content::Click(_) => {}
                }
            })
        }),
        edit("item.set_gain", "Set item gain", TIMELINE, DB, has_items, |t, a| {
            let db = a.num("db");
            each_item(t, |item, _| item.gain_db = db)
        }),
        edit("item.set_gains", "Set the gain of each item", TIMELINE, GAINS, always, set_gains),
        edit("item.adjust_gain", "Adjust item gain", TIMELINE, DB, has_items, |t, a| {
            let db = a.num("db");
            each_item(t, |item, _| item.gain_db = adjusted_gain(item.gain_db, db))
        }),
        edit("item.set_fade_in", "Set fade in", TIMELINE, FADE, has_items, |t, a| {
            let (len, shape, bend) = (a.num("seconds"), fade_shape(a.text("shape"))?, fade_bend(a));
            crate::midi::refuse_all_midi(
                &t.selected_items().iter().map(|p| p.item.clone()).collect::<Vec<_>>(),
                crate::midi::NO_FADES,
            )?;
            each_item(t, |item, _| {
                if !item.is_midi() {
                    item.fade_in = fade_of(item.fade_in, len.clamp(0.0, item.len - item.fade_out.len), shape, bend)
                }
            })
        }),
        edit("item.set_fade_out", "Set fade out", TIMELINE, FADE, has_items, |t, a| {
            let (len, shape, bend) = (a.num("seconds"), fade_shape(a.text("shape"))?, fade_bend(a));
            crate::midi::refuse_all_midi(
                &t.selected_items().iter().map(|p| p.item.clone()).collect::<Vec<_>>(),
                crate::midi::NO_FADES,
            )?;
            each_item(t, |item, _| {
                if !item.is_midi() {
                    item.fade_out = fade_of(item.fade_out, len.clamp(0.0, item.len - item.fade_in.len), shape, bend)
                }
            })
        }),
        edit("item.toggle_mute", "Mute or unmute items", TIMELINE, &[], has_selection, |t, _| {
            let items = t.selected_items();
            let on = !items.iter().all(|p| p.item.mute);
            if on {
                for p in items.into_iter().filter(|p| !p.item.mute) {
                    t.apply(Op::SetItem(Item { mute: true, ..p.item }))?;
                }
                return Ok(());
            }
            // An item that is unmuted plays where it lies, as a take that is chosen does:
            // what played there is cut at its ends and muted (DESIGN §7).
            let mut tracks: Vec<TrackId> = Vec::new();
            for p in &items {
                if !tracks.contains(&p.track) {
                    tracks.push(p.track);
                }
            }
            let max = t.view.crossfade_max;
            for track in tracks {
                let ids: Vec<ItemId> = items.iter().filter(|p| p.track == track).map(|p| p.item.id).collect();
                crate::takes::on_track(t, track, max, |track, reach| track.unmute(&ids, reach))?;
            }
            Ok(())
        }),
        edit("item.rename", "Rename items", TIMELINE, NAME, has_items, |t, a| {
            let name = Some(a.text("name").trim()).filter(|n| !n.is_empty()).map(String::from);
            each_item(t, |item, _| item.name = name.clone())
        }),
        edit("item.set_timebase", "Set item timebase", TIMELINE, TIMEBASE, has_items, |t, a| {
            let timebase = match a.text("timebase") {
                "musical" => Timebase::Musical,
                "absolute" => Timebase::Absolute,
                other => return Err(Error::Refused(format!("a timebase is \"musical\" or \"absolute\", not \"{other}\""))),
            };
            if timebase == Timebase::Absolute {
                let items: Vec<Item> = t.selected_items().into_iter().map(|p| p.item).collect();
                crate::midi::refuse_all_midi(&items, crate::midi::ALWAYS_MUSICAL)?;
            }
            each_item(t, |item, _| {
                if !item.is_midi() {
                    item.timebase = timebase
                }
            })
        }),
    ]
}

/// Split works on the selected items, or on everything under the cursor when nothing is
/// selected: every lane is cut there, for an exact edge. Of each item cut, only the later
/// piece ends up selected.
pub(super) fn can_split(s: &Session) -> bool {
    let (view, at) = (s.view(), s.view().cursor);
    let any_selected = !view.selection.items.is_empty();
    let tracks = s.project().tracks_flat();
    let mut items = tracks.iter().flat_map(|(t, _)| t.items());
    items.any(|i| i.can_split_at(at) && (!any_selected || view.selection.items.contains(&i.id)))
}

const GAINS: &[Param] =
    &[Param::text("gains", "Each item's id and its gain in dB, as 12=-3.5, 14=2 (normalising writes these)", None)];

/// `item.set_gains`: a gain for each item named, as one step.
fn set_gains(t: &mut Txn, a: &crate::Args) -> Result<(), Error> {
    let text = a.text("gains");
    for pair in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let bad = || Error::Refused(format!("\"{pair}\" is not an item's id and a gain, as 12=-3.5"));
        let (id, db) = pair.split_once('=').ok_or_else(bad)?;
        let id: ItemId = id.trim().parse().map_err(|_| bad())?;
        let db: f64 = db.trim().parse().ok().filter(|d: &f64| d.is_finite()).ok_or_else(bad)?;
        let found = t.project().item(id).ok_or_else(|| Error::Refused(format!("there is no item {id}")))?;
        let item = Item { gain_db: db, ..found.item.clone() };
        if item != *found.item {
            t.apply(Op::SetItem(item))?;
        }
    }
    Ok(())
}

/// Whether the range has an end that cuts an item `split` would cut there.
fn can_split_range(s: &Session) -> bool {
    let Some((start, end)) = s.view().range else { return false };
    let view = s.view();
    let any_selected = !view.selection.items.is_empty();
    let tracks = s.project().tracks_flat();
    let mut items = tracks.iter().flat_map(|(t, _)| t.items());
    items.any(|i| (i.can_split_at(start) || i.can_split_at(end)) && (!any_selected || view.selection.items.contains(&i.id)))
}

/// Cuts at both ends of the range, as `split` cuts at one: the pieces inside it end up
/// selected when items were.
fn split_at_range(t: &mut Txn, a: &crate::Args) -> Result<(), Error> {
    let Some((start, end)) = t.view.range else { return Err(Error::Disabled("item.split_at_range")) };
    let chosen = t.view.selection.items.clone();
    split(t, end, a.flag("exact"))?;
    // The pieces before the end are the ones to cut at the start.
    t.view.selection.items = chosen;
    split(t, start, a.flag("exact"))
}

/// The range a level that is dragged stays in, decibels (DESIGN §7).
pub const ITEM_GAIN_DB: (f64, f64) = (-60.0, 24.0);

/// `gain` changed by `db`, each piece of a selection for itself: no further than the
/// range a single piece is dragged in. One that was set outside it by number is not
/// pulled in by a change away from it.
pub(super) fn adjusted_gain(gain: f64, db: f64) -> f64 {
    let (low, high) = ITEM_GAIN_DB;
    match db >= 0.0 {
        true => (gain + db).min(high.max(gain)),
        false => (gain + db).max(low.min(gain)),
    }
}

/// Whether a split cuts exactly where it is asked to, rather than between notes.
const EXACT_PARAM: Param = Param::flag(
    "exact",
    "Cut exactly there; otherwise a cut near the attack of a note goes just before it, so that no note is cut in two",
    Some(false),
);
const EXACT: &[Param] = &[EXACT_PARAM];
const SPLIT_AT: &[Param] = &[Param::num("seconds", "Position on the timeline", None), EXACT_PARAM];

/// Cuts the selected items at `at`, or every item there when none is selected. Unless
/// `exact`, a cut near where a note begins in an audio item goes just before its attack
/// (D-17), as a take's seams do (R-10): a cut on the grid lands between notes, the player
/// being a little early or late. The later pieces then meet the grid where the cut was
/// asked for, as their anchor, so that a snapped move keeps them in time.
pub(super) fn split(t: &mut Txn, at: f64, exact: bool) -> Result<(), Error> {
    let selected: Vec<Placed> = t.selected_items();
    let from_selection = !selected.is_empty();
    let mut targets = if from_selection { selected } else { t.items() };
    targets.retain(|p| p.item.can_split_at(at));
    let asked = at;
    let at = match exact {
        true => at,
        false => lands(t.analysis, &t.project().props.tempo, &targets.iter().map(|p| &p.item).collect::<Vec<_>>(), at),
    };
    let chosen = targets.len();
    over_the_cut(t, &mut targets, at);
    for (n, p) in targets.into_iter().enumerate() {
        let (left, mut right) = p.item.split_at(at);
        if at != asked {
            right.anchor = Some(asked - at);
        }
        if from_selection && n < chosen {
            // Only the later piece stays selected, so the next edit goes on from there.
            t.view.selection.items.remove(&left.id);
            t.view.selection.items.insert(right.id);
        }
        t.apply(Op::SetItem(left))?;
        t.apply(Op::InsertItem { lane: p.lane, item: right })?;
    }
    Ok(())
}

/// Where a cut asked for at `at` in `targets` lands, not exact: just before the attack of a
/// note near it, when every one of them can be cut there; else at `at`.
pub(crate) fn lands(
    analysis: &std::collections::HashMap<moody_model::SourceId, std::sync::Arc<moody_analysis::Analysis>>,
    tempo: &TempoMap,
    targets: &[&Item],
    at: f64,
) -> f64 {
    const NEAR: f64 = 1e-6;
    let attack = crate::attacks::seam(analysis, tempo, targets.iter().copied(), at);
    attack.filter(|to| (to - at).abs() > NEAR && targets.iter().all(|i| i.can_split_at(*to))).unwrap_or(at)
}

/// Adds to `targets`, items about to be cut at `at`, the pieces that play there in their
/// place: a piece that lies wholly inside an item that plays is heard instead of it (C-5),
/// and the later half of that item, starting inside the piece, would be heard instead of
/// the piece from the cut on. Cut there as well, the piece goes on playing: a split
/// changes nothing that is heard.
pub(super) fn over_the_cut(t: &Txn, targets: &mut Vec<Placed>, at: f64) {
    const NEAR: f64 = 1e-6;
    let audio = |i: &Item| matches!(i.content, Content::Audio { .. });
    let plays = |i: &Item| !i.mute && (audio(i) || i.is_midi());
    let mut n = 0;
    while n < targets.len() {
        let under = targets[n].clone();
        n += 1;
        if !plays(&under.item) {
            continue;
        }
        let Some(track) = t.project().track(under.track) else { continue };
        for lane in &track.lanes {
            for item in &lane.items {
                let inside = item.start > under.item.start + NEAR && item.end() < under.item.end() - NEAR;
                let same_kind = audio(item) == audio(&under.item);
                if plays(item) && same_kind && inside && item.can_split_at(at) && targets.iter().all(|p| p.item.id != item.id) {
                    targets.push(Placed { track: under.track, lane: lane.id, item: item.clone() });
                }
            }
        }
    }
}

/// The rows of the track list as the window shows them: a folded folder hides what is in it,
/// and a hidden track is not there.
/// A drag counts the rows it crosses, so these are what it must count too.
pub(super) struct Shown {
    order: Vec<TrackId>,
    /// The row of every track; a hidden one has the row of the folder that hides it.
    row: std::collections::BTreeMap<TrackId, usize>,
}

impl Shown {
    fn of(t: &Txn) -> Shown {
        fn walk(tracks: &[Track], view: &crate::View, hidden_in: Option<usize>, out: &mut Shown) {
            // A hidden track has no row, nor what is in it: nothing on it is selected.
            for track in tracks.iter().filter(|t| !view.hidden.contains(&t.id)) {
                let row = hidden_in.unwrap_or(out.order.len());
                if hidden_in.is_none() {
                    out.order.push(track.id);
                }
                out.row.insert(track.id, row);
                walk(&track.children, view, hidden_in.or(view.folded.contains(&track.id).then_some(row)), out);
            }
        }
        let mut shown = Shown { order: Vec::new(), row: Default::default() };
        walk(&t.project().tracks, t.view, None, &mut shown);
        shown
    }

    fn row(&self, id: TrackId) -> i64 {
        self.row[&id] as i64
    }
}

/// How far a block move of the selected items can go: the seconds and whole rows asked
/// for, held back where the first item reaches time zero or the outermost item reaches
/// the first or last row. Also the rows shown.
pub(super) fn block_move(t: &Txn, items: &[Placed], args: &Args) -> (f64, i64, Shown) {
    let shown = Shown::of(t);
    let earliest = items.iter().map(|p| p.item.start).fold(f64::INFINITY, f64::min);
    // A hidden track has no row: only its items an edit group reaches are moved, in time only.
    let rows_of = items.iter().filter_map(|p| shown.row.get(&p.track)).map(|row| *row as i64);
    let (top, bottom) = rows_of.fold((i64::MAX, i64::MIN), |(a, b), row| (a.min(row), b.max(row)));
    let seconds = args.num("seconds").max(-earliest);
    let mut rows = match top <= bottom {
        true => (args.num("tracks").round() as i64).clamp(-top, shown.order.len() as i64 - 1 - bottom),
        false => 0,
    };
    rows = crate::groups::in_time_only(t, rows);
    (seconds, rows, shown)
}

/// The lane `item` goes to on the track `rows` below the one `from` is on, in the rows
/// shown: its first lane for a piece that plays, which then lands (`settle_move`), and
/// for a muted one the first lane free where it lies, a new one if none is, so that it
/// comes to lie under what plays and not over it. A folded folder's row is the folder's
/// own track.
pub(super) fn lane_below(t: &mut Txn, shown: &Shown, from: TrackId, rows: i64, item: &Item) -> Result<LaneId, Error> {
    let target = shown.order[(shown.row(from) + rows) as usize];
    match item.mute {
        true => crate::takes::free_lane(t, target, item.start, item.end()),
        false => Ok(t.project().track(target).expect("the track is in the project").lanes[0].id),
    }
}

/// Moves the selection as one block: it stops when the first item reaches time zero or
/// the outermost item reaches the first or last row. An item that comes to lie over
/// something that plays lands there as a recording does (`crossfade::settle_move`).
pub(super) fn move_by(t: &mut Txn, args: &Args) -> Result<(), Error> {
    let mut items = t.selected_items();
    let placed = items.clone();
    let (seconds, rows, shown) = block_move(t, &items, args);
    if seconds == 0.0 && rows == 0 {
        return Ok(());
    }
    // What plays first: the muted pieces find their lanes under it (`lane_below`).
    items.sort_by_key(|p| p.item.mute);
    let mut moved = Vec::new();
    for p in items {
        let mut item = p.item;
        moved.push((item.id, (rows == 0).then_some((item.start, item.end()))));
        item.start += seconds;
        if rows == 0 {
            t.apply(Op::SetItem(item))?;
        } else {
            let lane = lane_below(t, &shown, p.track, rows, &item)?;
            t.apply(Op::RemoveItem(item.id))?;
            t.apply(Op::InsertItem { lane, item })?;
        }
    }
    if rows == 0 && args.flag("automation") {
        follow_items(t, &placed, seconds, false)?;
    }
    crate::crossfade::settle_move(t, &moved, args.num("crossfade_max"))
}

/// The automation of each track goes with its items, moved or copied `seconds` along it
/// (DESIGN §8): the stretches they cover, merged, the latest first when they go later, so
/// that none lands on one still to go.
pub(super) fn follow_items(t: &mut Txn, items: &[Placed], seconds: f64, copy: bool) -> Result<(), Error> {
    if seconds == 0.0 {
        return Ok(());
    }
    let mut by_track: std::collections::BTreeMap<TrackId, Vec<(f64, f64)>> = Default::default();
    for p in items {
        by_track.entry(p.track).or_default().push((p.item.start, p.item.end()));
    }
    for (track, mut spans) in by_track {
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut merged: Vec<(f64, f64)> = Vec::new();
        for (start, end) in spans {
            match merged.last_mut() {
                Some(last) if start <= last.1 => last.1 = last.1.max(end),
                _ => merged.push((start, end)),
            }
        }
        if seconds > 0.0 {
            merged.reverse();
        }
        crate::automation::follow(t, track, &merged, seconds, copy)?;
    }
    Ok(())
}

/// Copies the selection as one block, moved like `item.move_by` would, and selects the
/// copies. The originals stay.
pub(super) fn duplicate_to(t: &mut Txn, args: &Args) -> Result<(), Error> {
    let items = t.selected_items();
    let (seconds, rows, shown) = block_move(t, &items, args);
    if rows == 0 && args.flag("automation") {
        follow_items(t, &items, seconds, true)?;
    }
    copy_selection(t, items, seconds, |t, p, copy| match rows {
        0 => Ok(p.lane),
        _ => lane_below(t, &shown, p.track, rows, copy),
    })
}

/// Copies `items` (the selection) `seconds` later, each onto the lane `lane` gives, and
/// selects the copies. A copy that plays lands as a recording does where it comes to lie
/// over something that plays.
pub(super) fn copy_selection(
    t: &mut Txn,
    items: Vec<Placed>,
    seconds: f64,
    lane: impl Fn(&mut Txn, &Placed, &Item) -> Result<LaneId, Error>,
) -> Result<(), Error> {
    t.view.selection.items.clear();
    let mut copies = Vec::new();
    // What plays first: on another track the muted pieces find their lanes under it.
    let mut items = items;
    items.sort_by_key(|p| p.item.mute);
    for p in items {
        let mut copy = p.item.clone();
        copy.id = ItemId::new();
        copy.start += seconds;
        copies.push((copy.id, None));
        t.view.selection.items.insert(copy.id);
        let lane = lane(t, &p, &copy)?;
        t.apply(Op::InsertItem { lane, item: copy })?;
    }
    let max = t.view.crossfade_max;
    crate::crossfade::settle_move(t, &copies, max)
}

/// Whether `next` carries on exactly where `item` stops, on the timeline and in the
/// content, at the same level and with no fade between them: joining them changes
/// nothing that is heard.
pub(super) fn continues(item: &Item, next: &Item) -> bool {
    const NEAR: f64 = 1e-6;
    let same_content = match (&item.content, &next.content) {
        // Pitch edits differ when one piece was tuned after a split: each keeps its own (`glue`).
        (Content::Audio { .. }, Content::Audio { .. }) => item.runs_into(&Item { pitch: item.pitch.clone(), ..next.clone() }),
        // Clicks sit on the tempo map, so equal patterns always continue each other; the
        // bars of their own each keeps are joined (`join_bars`).
        (Content::Click(a), Content::Click(b)) => a.same_but_bars(b),
        // Notes are merged when glued (`midi::join`), so any two that touch go together.
        (Content::Midi(_), Content::Midi(_)) => true,
        _ => false,
    };
    same_content
        && (next.start - item.end()).abs() < NEAR
        && item.gain_db == next.gain_db
        && item.mute == next.mute
        && item.fade_out.len == 0.0
        && next.fade_in.len == 0.0
}

/// Joins selected items that continue one another back into one: the reverse of a split.
/// With a single item selected, it is joined with the pieces on either side of it.
pub(super) fn glue(t: &mut Txn, _: &Args) -> Result<(), Error> {
    let selected = t.selected_items();
    let chosen: std::collections::BTreeSet<ItemId> = selected.iter().map(|p| p.item.id).collect();
    let single = t.view.selection.items.len() == 1;
    let joins = |a: ItemId, b: ItemId| match single {
        true => chosen.contains(&a) || chosen.contains(&b),
        false => chosen.contains(&a) && chosen.contains(&b),
    };
    let mut lanes = Vec::new();
    for p in &selected {
        if !lanes.contains(&p.lane) {
            lanes.push(p.lane);
        }
    }
    let mut ops = Vec::new();
    for lane in lanes {
        let items = t.project().lane(lane).map(|(_, l)| l.items.clone()).unwrap_or_default();
        // The item being grown, the id of its last piece, and whether it has grown.
        let mut head: Option<(Item, ItemId, bool)> = None;
        let flush = |head: Option<(Item, ItemId, bool)>, ops: &mut Vec<Op>| {
            if let Some((mut item, _, true)) = head {
                item.fit_fades();
                ops.push(Op::SetItem(item));
            }
        };
        for item in items {
            if let Some((whole, last, grown)) = &mut head
                && continues(whole, &item)
                && joins(*last, item.id)
            {
                // Where the two meet in the source: the end of the piece first in the source.
                if let Some(at) = item.offset().map(|o| if whole.reversed { o + item.len } else { o }) {
                    whole.pitch = whole.pitch.joined(&item.pitch, whole.warp.source(at), !whole.reversed);
                }
                join_bars(&t.project().props.tempo, whole, &item);
                crate::midi::join(&t.project().props.tempo, whole, &item);
                whole.len += item.len;
                // Reversed, the later piece plays the earlier part of the source.
                if let (true, Content::Audio { offset, .. }, Some(from)) = (whole.reversed, &mut whole.content, item.offset()) {
                    *offset = from;
                }
                whole.fade_out = item.fade_out;
                (*last, *grown) = (item.id, true);
                let items = &mut t.view.selection.items;
                if items.remove(&item.id) || (single && items.contains(&whole.id)) {
                    items.insert(whole.id);
                }
                ops.push(Op::RemoveItem(item.id));
                continue;
            }
            flush(head.take(), &mut ops);
            head = Some((item.clone(), item.id, false));
        }
        flush(head, &mut ops);
    }
    if ops.is_empty() {
        return Err(Error::Refused(
            "only pieces that were split from one item, and still sit together, can be glued so far".into(),
        ));
    }
    for op in ops {
        t.apply(op)?;
    }
    Ok(())
}

/// Gives the click region `whole`, about to take in `next` after it, the bars of their own
/// that each plays: its own up to where `next` starts, those of `next` from there. A
/// split gives both halves all bars, and a bar edited since is edited where it is heard.
pub(super) fn join_bars(tempo: &TempoMap, whole: &mut Item, next: &Item) {
    let (Content::Click(a), Content::Click(b)) = (&mut whole.content, &next.content) else { return };
    let from = tempo.bar_at_secs(next.start).floor().max(0.0) as u32;
    let mut bars: Vec<BarClick> = a.bars.iter().filter(|bar| bar.bar < from).cloned().collect();
    bars.extend(b.bars.iter().filter(|bar| bar.bar >= from).cloned());
    a.bars = bars;
}

/// Copies the selection to directly after itself and selects the copies.
pub(super) fn duplicate(t: &mut Txn, args: &Args) -> Result<(), Error> {
    let items = t.selected_items();
    let start = items.iter().map(|p| p.item.start).fold(f64::INFINITY, f64::min);
    let end = items.iter().map(|p| p.item.end()).fold(0.0, f64::max);
    if args.flag("automation") {
        follow_items(t, &items, end - start, true)?;
    }
    copy_selection(t, items, end - start, |_, p, _| Ok(p.lane))
}

/// The length of an audio item's source, seconds; 0 for other items.
pub(crate) fn source_secs(t: &Txn, item: &Item) -> f64 {
    item.source().and_then(|id| t.project().source(id)).map_or(0.0, |s| s.secs())
}

/// Moves the edges of each selected item to where `edges` says, within its content.
pub(super) fn trim(t: &mut Txn, args: &Args, edges: impl Fn(&Item) -> (f64, f64)) -> Result<(), Error> {
    let mut moved = Vec::new();
    for p in t.selected_items() {
        let source_secs = source_secs(t, &p.item);
        let (start, end) = edges(&p.item);
        let trimmed = p.item.trimmed(source_secs, start, end);
        if trimmed != p.item {
            moved.push((p.item.id, Some((p.item.start, p.item.end()))));
            t.apply(Op::SetItem(trimmed))?;
        }
    }
    settle(t, &moved, args.num("crossfade_max"))
}

/// Changes each selected item; `change` also gets the length of the item's source.
pub(super) fn each_item(t: &mut Txn, change: impl Fn(&mut Item, f64)) -> Result<(), Error> {
    for p in t.selected_items() {
        let source_secs = source_secs(t, &p.item);
        let mut item = p.item.clone();
        change(&mut item, source_secs);
        if item != p.item {
            t.apply(Op::SetItem(item))?;
        }
    }
    Ok(())
}
