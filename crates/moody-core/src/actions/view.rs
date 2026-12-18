//! Undo and redo, the cursor, the range and the selection.

use super::*;

pub(super) fn actions() -> Vec<ActionDef> {
    vec![
        ActionDef {
            id: "edit.undo",
            title: "Undo",
            also: "",
            contexts: GLOBAL,
            params: &[],
            enabled: |s| s.undo_title().is_some(),
            run: Run::Direct(|s, _| s.undo().then_some(()).ok_or(Error::Disabled("edit.undo"))),
        },
        ActionDef {
            id: "edit.undo_steps",
            title: "Undo several steps",
            also: "",
            contexts: GLOBAL,
            params: STEPS,
            enabled: |s| s.undo_title().is_some(),
            run: Run::Direct(|s, a| {
                let steps = a.num("steps").max(1.0) as usize;
                let done = (0..steps).take_while(|_| s.undo()).count();
                (done > 0).then_some(()).ok_or(Error::Disabled("edit.undo_steps"))
            }),
        },
        ActionDef {
            id: "edit.go_to_step",
            title: "Go to a step of the undo history",
            also: "",
            contexts: GLOBAL,
            params: GO_TO_STEP,
            enabled: |s| s.history_len().0 > 0,
            run: Run::Direct(|s, a| {
                let step = a.num("step").max(0.0) as usize;
                s.go_to_step(step).then_some(()).ok_or(Error::Disabled("edit.go_to_step"))
            }),
        },
        ActionDef {
            id: "edit.undo_alone",
            title: "Undo one step alone",
            also: "",
            contexts: GLOBAL,
            params: UNDO_ALONE,
            enabled: |s| s.undo_title().is_some(),
            run: Run::Direct(|s, a| {
                let step = a.num("step").max(1.0) as usize - 1;
                s.undo_alone(step, a.flag("later"))
            }),
        },
        ActionDef {
            id: "edit.redo",
            title: "Redo",
            also: "",
            contexts: GLOBAL,
            params: &[],
            enabled: |s| s.redo_title().is_some(),
            run: Run::Direct(|s, _| s.redo().then_some(()).ok_or(Error::Disabled("edit.redo"))),
        },
        edit("cursor.set", "Move cursor to time", TIMELINE, AT, always, |t, a| {
            t.view.cursor = a.num("seconds").max(0.0);
            Ok(())
        }),
        edit("cursor.move_by", "Move cursor by time", TIMELINE, SECONDS, always, |t, a| {
            t.view.cursor = (t.view.cursor + a.num("seconds")).max(0.0);
            Ok(())
        }),
        edit("cursor.to_end", "Move cursor to the end", TIMELINE, &[], always, |t, _| {
            let sections = t.project().props.sections.iter().map(|s| s.end()).fold(0.0, f64::max);
            t.view.cursor = t.project().end().max(sections);
            Ok(())
        }),
        edit("cursor.to_section", "Move cursor to section number", TIMELINE, NTH, always, |t, a| {
            let mut starts: Vec<f64> = t.project().props.sections.iter().map(|s| s.start).collect();
            starts.sort_by(f64::total_cmp);
            let n = a.num("n");
            match starts.get((n as usize).wrapping_sub(1)).filter(|_| n >= 1.0 && n.fract() == 0.0) {
                Some(start) => t.view.cursor = *start,
                None => return Err(Error::Refused(format!("there is no section {n} ({} in the song)", starts.len()))),
            }
            Ok(())
        }),
        edit("cursor.next_edge", "Move cursor to the next item edge", TIMELINE, &[], always, |t, _| to_edge(t, true)),
        edit("cursor.previous_edge", "Move cursor to the previous item edge", TIMELINE, &[], always, |t, _| to_edge(t, false)),
        edit("range.start_here", "Start the range at the cursor", TIMELINE, &[], always, |t, _| {
            let cursor = t.view.cursor;
            let end = match t.view.range {
                Some((_, end)) if end > cursor + 1e-6 => end,
                _ => cursor + bar_secs(t, cursor),
            };
            t.view.range = Some((cursor, end));
            t.view.range_off = None;
            Ok(())
        }),
        edit("range.end_here", "End the range at the cursor", TIMELINE, &[], always, |t, _| {
            let cursor = t.view.cursor;
            let start = match t.view.range {
                Some((start, _)) if start < cursor - 1e-6 => start,
                _ => (cursor - bar_secs(t, cursor)).max(0.0),
            };
            if cursor <= start + 1e-6 {
                return Err(Error::Refused("the range cannot end at the start of the song".into()));
            }
            t.view.range = Some((start, cursor));
            t.view.range_off = None;
            Ok(())
        }),
        edit("range.shift", "Shift the range", TIMELINE, SHIFT_RANGE, has_range, |t, a| {
            let Some((start, end)) = t.view.range else { return Err(Error::Disabled("range.shift")) };
            let by = (end - start) * a.num("lengths") + a.num("seconds");
            // At the start of the song it stops, keeping its length.
            let by = by.max(-start);
            t.view.range = Some((start + by, end + by));
            Ok(())
        }),
        edit("cursor.to_range_start", "Move cursor to range start", TIMELINE, &[], has_range, |t, _| {
            t.view.cursor = t.view.range.map_or(t.view.cursor, |(start, _)| start);
            Ok(())
        }),
        edit("range.set", "Set time range", TIMELINE, RANGE, always, |t, a| {
            let (start, end) = (a.num("start"), a.num("end"));
            if !(start.is_finite() && end.is_finite() && start >= 0.0 && end > start) {
                return Err(Error::Refused("a range runs from a time to a later one".into()));
            }
            t.view.range = Some((start, end));
            t.view.range_off = None;
            Ok(())
        }),
        edit("range.clear", "Clear time range", TIMELINE, &[], has_range, |t, _| {
            t.view.range = None;
            t.view.range_off = None;
            Ok(())
        }),
        edit("range.toggle", "Turn the time range on or off", TIMELINE, &[], has_any_range, |t, _| {
            // Off keeps the range, so that the same one comes back.
            (t.view.range, t.view.range_off) = (t.view.range_off, t.view.range);
            Ok(())
        }),
        edit("range.from_selection", "Set range to selected items", TIMELINE, &[], has_items, |t, _| {
            let items = t.selected_items();
            let start = items.iter().map(|p| p.item.start).fold(f64::INFINITY, f64::min);
            let end = items.iter().map(|p| p.item.end()).fold(0.0, f64::max);
            t.view.range = Some((start, end));
            Ok(())
        }),
        edit("range.from_section", "Set range to section", TIMELINE, SECTION, always, |t, a| {
            let section = section_target(t, a.text("id"))?;
            if section.is_marker() {
                return Err(Error::Refused("a marker has no length to set the range to".into()));
            }
            t.view.range = Some((section.start, section.end()));
            Ok(())
        }),
        // With tracks selected, everything on them, on every lane: a comp as a whole
        // (DESIGN §7). Where they hold nothing, or none is selected, everything there is.
        edit("select.all_items", "Select all items", TIMELINE, &[], always, |t, _| {
            let tracks = &t.view.selection.tracks;
            let all = t.items();
            let on: std::collections::BTreeSet<ItemId> =
                all.iter().filter(|p| tracks.contains(&p.track)).map(|p| p.item.id).collect();
            t.view.selection.items = if on.is_empty() { all.into_iter().map(|p| p.item.id).collect() } else { on };
            Ok(())
        }),
        edit("select.none", "Select nothing", TIMELINE, &[], always, |t, _| {
            t.view.selection.items.clear();
            t.view.selection.tracks.clear();
            Ok(())
        }),
        edit("track.select_next", "Select the next track", GLOBAL, ADD, always, |t, a| step_track(t, true, a.flag("add"))),
        edit("track.select_previous", "Select the previous track", GLOBAL, ADD, always, |t, a| {
            step_track(t, false, a.flag("add"))
        }),
        edit("cursor.move_by_bars", "Move cursor by bars", TIMELINE, BARS, always, |t, a| {
            let tempo = &t.project().props.tempo;
            let (cursor, bars) = (t.view.cursor, a.num("bars"));
            // From inside a bar, one step back lands on its start and one forward on the
            // next. Within the grace time after a bar line, a step back treats the cursor
            // as still on that line: during playback the cursor has always moved on a
            // little, and stepping back would otherwise never get past the current bar.
            let here = tempo.bar_at_secs(cursor).max(0.0) as u32;
            let bar = tempo.bar_start_secs(here + 1) - tempo.bar_start_secs(here);
            let grace = a.num("grace").clamp(0.0, bar * 0.5);
            let snapped = match bars < 0.0 {
                true => (tempo.bar_at_secs((cursor - grace).max(0.0)) - 1e-9).ceil(),
                false => (tempo.bar_at_secs(cursor) + 1e-9).floor(),
            };
            t.view.cursor = tempo.bar_start_secs((snapped + bars).max(0.0) as u32);
            Ok(())
        }),
        edit("cursor.to_bar", "Move cursor to bar", TIMELINE, TO_BAR, always, |t, a| {
            let (bar, beat) = bar_and_beat(a.text("bar"))?;
            let tempo = &t.project().props.tempo;
            // A beat is the signature's own: an eighth in 6/8.
            let beats = tempo.signature_at_bar(bar);
            if beat >= beats.beats_per_bar {
                return Err(Error::Refused(format!("bar {} has {} beats", bar + 1, beats.beats_per_bar)));
            }
            let quarters = tempo.beat_of_bar(bar) + beat as f64 * 4.0 / beats.beat_unit as f64;
            t.view.cursor = tempo.secs_at(quarters).max(0.0);
            Ok(())
        }),
    ]
}

/// The length of the bar `at` is in, seconds: what a range gets when only one end is given.
fn bar_secs(t: &Txn, at: f64) -> f64 {
    let tempo = &t.project().props.tempo;
    let bar = tempo.bar_at_secs(at).max(0.0) as u32;
    tempo.bar_start_secs(bar + 1) - tempo.bar_start_secs(bar)
}

/// The cursor to the nearest start or end of an item after it (`forward`) or before it: of
/// the selected items, else of the items on the selected tracks, else of all.
fn to_edge(t: &mut Txn, forward: bool) -> Result<(), Error> {
    let items = t.items();
    let selected = &t.view.selection;
    let chosen: Vec<_> = items.iter().filter(|p| selected.items.contains(&p.item.id)).collect();
    let on_tracks: Vec<_> = items.iter().filter(|p| selected.tracks.contains(&p.track)).collect();
    let pool = match (chosen.is_empty(), on_tracks.is_empty()) {
        (false, _) => chosen,
        (true, false) => on_tracks,
        (true, true) => items.iter().collect(),
    };
    let cursor = t.view.cursor;
    let edges = pool.iter().flat_map(|p| [p.item.start, p.item.end()]);
    let to = match forward {
        true => edges.filter(|e| *e > cursor + 1e-6).min_by(f64::total_cmp),
        false => edges.filter(|e| *e < cursor - 1e-6).max_by(f64::total_cmp),
    };
    t.view.cursor =
        to.ok_or_else(|| Error::Refused(format!("no item edge {} the cursor", if forward { "after" } else { "before" })))?;
    Ok(())
}
