//! An item's own controller events (the design page's `editor`, "the lane shows velocity
//! or a controller"): what a recording caught of the mod wheel, the pedal and the bend, or
//! a .mid brought, beside the notes. They move, copy, split and glue with the item, as a
//! performance does; a controller lane of the track (`controllers.rs`) is the other place
//! a controller is written, and the two are never turned into each other here.
//!
//! An event is named by its item and its place among the item's events (`Clip::controls`,
//! kept in order), as a note is; each action selects the events it leaves, by their new
//! places, in `Selection::controls`. Positions are in beats from the item's start, values
//! as sent: 0–127, the pitch bend 0–16383.

use crate::Error;
use crate::actions::{ActionDef, TIMELINE, edit};
use crate::args::{Args, Param};
use crate::session::{Session, Txn};
use moody_model::{Clip, Content, Control, ControlKind, ItemId, Midi, Op, PPQ};
use std::collections::BTreeSet;

pub(crate) fn actions() -> Vec<ActionDef> {
    const ITEM: Param =
        Param::text("item", "A MIDI item's id; empty is the item of the selected events, or the selected MIDI item", Some(""));
    const EVENTS: Param = Param::text(
        "events",
        "Which events, by their places among the item's events counted from 0, by commas; empty is the selected events; \
         \"all\"",
        Some(""),
    );
    const KIND: Param = Param::text("kind", "What they set: \"cc1\" to \"cc127\" (or \"cc0\"), \"bend\" or \"pressure\"", None);
    const CHANNEL: Param = Param::num("channel", "1 to 16", Some(1.0));
    const ADD: &[Param] = &[
        ITEM,
        KIND,
        Param::num("beat", "Where it is, beats from the item's start", None),
        Param::num("value", "0 to 127; a pitch bend 0 to 16383, 8192 the centre", None),
        CHANNEL,
    ];
    const DRAW: &[Param] = &[
        ITEM,
        KIND,
        Param::text("beats", "Where they are, beats from the item's start, by commas", None),
        Param::text("values", "Their values, by commas, one for each beat", None),
        CHANNEL,
    ];
    const WHICH: &[Param] = &[ITEM, EVENTS];
    const MOVE: &[Param] = &[
        ITEM,
        EVENTS,
        Param::num("beats", "How far, beats; negative is earlier", Some(0.0)),
        Param::num("by", "Added to each value; negative lowers", Some(0.0)),
    ];
    const VALUE: &[Param] = &[
        ITEM,
        EVENTS,
        Param::num("value", "What each is set to; -1 keeps each one's own and only adds `by`", Some(-1.0)),
        Param::num("by", "Added to each value", Some(0.0)),
    ];
    const PASTE: &[Param] = &[
        ITEM,
        Param::num("beat", "Where the first event goes, beats from the item's start; absent is the cursor", Some(f64::NAN)),
    ];
    const CONVERT: &[Param] = &[ITEM, KIND];
    const TO_ITEMS: &[Param] =
        &[Param::text("lane", "A controller row's id: its points in the selected items of its track", None)];
    vec![
        edit("control.to_automation", "Controller to track automation", TIMELINE, CONVERT, always, to_automation),
        edit("automation.to_items", "Automation to items", TIMELINE, TO_ITEMS, has_items, to_items),
        edit("control.cut", "Cut controller events", TIMELINE, WHICH, has_events, |t, a| {
            let mut taken = Vec::new();
            change(t, a, |clip, chosen, _| {
                taken = chosen.iter().filter_map(|n| clip.controls.get(*n).copied()).collect();
                let mut at = 0;
                clip.controls.retain(|_| {
                    at += 1;
                    !chosen.contains(&(at - 1))
                });
                Ok(Some(Vec::new()))
            })?;
            keep(t, taken);
            Ok(())
        }),
        edit("control.copy", "Copy controller events", TIMELINE, WHICH, has_events, |t, a| {
            let (id, chosen) = target(t, a)?;
            let midi = t.project().item(id).and_then(|p| p.item.midi().cloned()).expect("the target is MIDI");
            let taken: Vec<Control> = chosen.iter().filter_map(|n| midi.clip.controls.get(*n).copied()).collect();
            if taken.is_empty() {
                return Err(Error::Refused("no controller events are selected".into()));
            }
            keep(t, taken);
            Ok(())
        }),
        edit("control.paste", "Paste controller events", TIMELINE, PASTE, has_control_clip, paste),
        edit("control.add", "Add a controller event", TIMELINE, ADD, always, |t, a| {
            let beat = a.num("beat");
            draw(t, a, &[beat], &[a.num("value")])
        }),
        edit("control.draw", "Draw controller events", TIMELINE, DRAW, always, |t, a| {
            let beats = numbers(a.text("beats"), "beat")?;
            let values = numbers(a.text("values"), "value")?;
            if beats.len() != values.len() {
                return Err(Error::Refused(format!("{} beats and {} values: one value a beat", beats.len(), values.len())));
            }
            draw(t, a, &beats, &values)
        }),
        edit("control.select", "Select controller events", TIMELINE, WHICH, always, |t, a| {
            let (id, events) = target(t, a)?;
            select(t, id, events);
            Ok(())
        }),
        edit("control.delete", "Delete controller events", TIMELINE, WHICH, has_events, |t, a| {
            change(t, a, |clip, chosen, _| {
                let mut at = 0;
                clip.controls.retain(|_| {
                    at += 1;
                    !chosen.contains(&(at - 1))
                });
                Ok(Some(Vec::new()))
            })
        }),
        edit("control.move", "Move controller events", TIMELINE, MOVE, has_events, |t, a| {
            let (by, up) = (ticks(a.num("beats")), whole(a.num("by"))?);
            change(t, a, |clip, chosen, window| {
                edit_events(clip, chosen, |c| {
                    let at = c.at + by;
                    if !Midi::starts_in(at, window) {
                        return Err(Error::Refused("that would take an event out of the item".into()));
                    }
                    Ok(Control { at, value: (c.value as i64 + up).clamp(0, Control::max(c.kind) as i64) as u16, ..c })
                })
            })
        }),
        edit("control.set_value", "Set controller values", TIMELINE, VALUE, has_events, |t, a| {
            let (to, by) = (whole(a.num("value"))?, whole(a.num("by"))?);
            change(t, a, |clip, chosen, _| {
                edit_events(clip, chosen, |c| {
                    let most = Control::max(c.kind) as i64;
                    if to > most {
                        return Err(Error::Refused(format!("this controller's values are 0 to {most}")));
                    }
                    let base = if to < 0 { c.value as i64 } else { to };
                    Ok(Control { value: (base + by).clamp(0, most) as u16, ..c })
                })
            })
        }),
    ]
}

pub(crate) const ALSO: &[(&str, &str)] = &[
    ("control.to_automation", "convert controller, cc to automation, move events to the track, midi"),
    ("automation.to_items", "convert automation, automation to cc, write into the items, midi"),
    ("control.cut", "clipboard, remove controller events, cc, midi"),
    ("control.copy", "clipboard, cc, controller, midi"),
    ("control.paste", "clipboard, insert controller events, cc, midi"),
    ("control.add", "cc, controller, mod wheel, pedal, pitch bend, aftertouch, midi"),
    ("control.draw", "cc, controller, draw controller, mod wheel, pedal, pitch bend, midi"),
    ("control.select", "pick controller events, cc, midi"),
    ("control.delete", "remove controller events, erase cc, midi"),
    ("control.move", "drag controller events, cc, midi"),
    ("control.set_value", "cc value, controller value, midi"),
];

fn always(_: &Session) -> bool {
    true
}

fn has_items(s: &Session) -> bool {
    !s.view().selection.items.is_empty()
}

/// Whether an event of kind `event` is one a lane of `kind` shows: a program of any bank
/// is a program.
pub fn of_kind(event: ControlKind, kind: ControlKind) -> bool {
    match (event, kind) {
        (ControlKind::Program { .. }, ControlKind::Program { .. }) => true,
        _ => event == kind,
    }
}

/// What a lane's point is for an event: a program with its bank as the program row has it.
fn point_value(c: &Control) -> f64 {
    match c.kind {
        ControlKind::Program { bank } => moody_model::midi::program_value(bank, c.value as u8),
        _ => c.value as f64,
    }
}

/// `control.to_automation`: the item's events of a kind become the points of its track's
/// row for that controller over the item's time, and leave the item. Each value holds to
/// the next, as it did: a continuous row jumps at each event.
fn to_automation(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let kind = kind_of(a.text("kind"))?;
    let (id, _) = target(t, a)?;
    let tempo = t.project().props.tempo.clone();
    let placed = t.project().item(id).expect("the target exists");
    let track = placed.track.id;
    let mut item = placed.item.clone();
    let (start, end) = (item.start, item.end());
    let Content::Midi(midi) = &mut item.content else { unreachable!("the target is MIDI") };
    let window = midi.window(start, end, &tempo);
    let shown = |c: &Control| of_kind(c.kind, kind) && Midi::starts_in(c.at, window);
    let events: Vec<Control> = midi.clip.controls.iter().copied().filter(|c| shown(c)).collect();
    if events.is_empty() {
        return Err(Error::Refused("the item has no events of that controller to move to the track".into()));
    }
    let target = moody_model::AutoTarget::of_control(kind);
    let owner = moody_model::AutoOwner::Track(track);
    let mut automation = crate::automation::automation_of(t, owner);
    if automation.of(&target).is_none() {
        automation.lanes.push(crate::controllers::lane(t, track, &target));
    }
    let lane = automation.lanes.iter_mut().find(|l| l.target == target).expect("added");
    let mut points: Vec<moody_model::AutoPoint> = Vec::new();
    for c in &events {
        let (at, v) = (midi.secs_of(start, c.at as f64, &tempo).max(start), lane.clamp(point_value(c)));
        if let Some(last) = points.last().map(|p| p.v).filter(|_| !lane.stepped()) {
            points.push(moody_model::AutoPoint::new(at, last));
        }
        points.push(moody_model::AutoPoint::new(at, v));
    }
    if let Some(last) = points.last().map(|p| p.v).filter(|_| !lane.stepped()) {
        points.push(moody_model::AutoPoint::new(end, last));
    }
    lane.points = lane.written(start, end, &points);
    midi.clip_mut().controls.retain(|c| !shown(c));
    t.apply(Op::SetItem(item))?;
    crate::automation::set(t, owner, automation)?;
    t.view.selection.controls.clear();
    Ok(())
}

/// `automation.to_items`: a controller row's points over the selected MIDI items of its
/// track become events in them, in place of their events of that kind, and leave the row.
/// The value at an item's start is an event there; a ramp is written a sixteenth at a time.
fn to_items(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (owner, mut automation, at) = crate::automation::lane_arg(t, a.text("lane"))?;
    let moody_model::AutoOwner::Track(track) = owner else {
        return Err(Error::Refused("the master has no items: a controller row of a track".into()));
    };
    let lane = automation.lanes[at].clone();
    let Some(kind) = lane.target.control() else {
        return Err(Error::Refused(format!("“{}” sends no MIDI: a controller row", lane.name)));
    };
    let tempo = t.project().props.tempo.clone();
    let items: Vec<moody_model::Item> = t
        .view
        .selection
        .items
        .iter()
        .filter_map(|id| t.project().item(*id))
        .filter(|p| p.track.id == track && p.item.midi().is_some())
        .map(|p| p.item.clone())
        .collect();
    if items.is_empty() {
        return Err(Error::Refused("select the MIDI items of the row's track to write it into".into()));
    }
    let most = Control::max(kind) as f64;
    let event = |at: i64, v: f64| match kind {
        ControlKind::Program { .. } => {
            let (bank, program) = moody_model::midi::program_of(v);
            Control { at, ch: 0, kind: ControlKind::Program { bank }, value: program as u16 }
        }
        _ => Control { at, ch: 0, kind, value: v.round().clamp(0.0, most) as u16 },
    };
    for mut item in items {
        let (start, end) = (item.start, item.end());
        let Content::Midi(midi) = &mut item.content else { continue };
        let window = midi.window(start, end, &tempo);
        let tick = |secs: f64| midi.tick_at(start, secs, &tempo).round() as i64;
        let mut added: Vec<Control> = Vec::new();
        let mut put = |c: Control| {
            added.retain(|e| e.at != c.at);
            added.push(c);
        };
        if let Some(v) = lane.value_at(start) {
            put(event(tick(start), v));
        }
        let inside: Vec<moody_model::AutoPoint> = lane.points.iter().copied().filter(|p| p.t >= start && p.t < end).collect();
        let step = PPQ / 4;
        for (i, p) in inside.iter().enumerate() {
            put(event(tick(p.t), p.v));
            // A ramp to the next point, or to the item's end, a sixteenth at a time.
            let next = lane.points.iter().find(|q| q.t > p.t).copied();
            let Some(q) = next.filter(|q| !lane.stepped() && q.v != p.v) else { continue };
            let till = tick(q.t.min(end));
            let mut k = tick(p.t) + step;
            while k < till && inside.get(i + 1).is_none_or(|n| tick(n.t) > k) {
                if let Some(v) = lane.value_at(midi.secs_of(start, k as f64, &tempo)) {
                    put(event(k, v));
                }
                k += step;
            }
        }
        added.retain(|c| Midi::starts_in(c.at, window));
        let clip = midi.clip_mut();
        clip.controls.retain(|c| !of_kind(c.kind, kind) || !Midi::starts_in(c.at, window));
        clip.controls.extend(added);
        clip.sort();
        automation.lanes[at].points.retain(|p| p.t < start || p.t > end);
        t.apply(Op::SetItem(item))?;
    }
    crate::automation::set(t, owner, automation)
}

fn has_control_clip(s: &Session) -> bool {
    s.control_clip().is_some()
}

/// Puts `events` on the clipboard, counted from the first one's tick, in place of what
/// was there: notes or time that were copied too.
fn keep(t: &mut Txn, mut events: Vec<Control>) {
    let first = events.iter().map(|c| c.at).min().unwrap_or(0);
    events.iter_mut().for_each(|c| c.at -= first);
    *t.control_clip = Some(events);
    *t.note_clip = None;
    *t.clipboard = None;
}

/// Puts the events copied into an item, the first at a beat or at the cursor, over the
/// events of their kinds and channels between the first and the last, and selects them.
/// Those that would fall past the item's end are left out.
fn paste(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let Some(events) = t.control_clip.clone() else {
        return Err(Error::Refused("there are no controller events copied to paste".into()));
    };
    let (id, _) = target(t, a)?;
    let tempo = t.project().props.tempo.clone();
    let mut item = t.project().item(id).expect("the target exists").item.clone();
    let (start, end, cursor, beat) = (item.start, item.end(), t.view.cursor, a.num("beat"));
    let Content::Midi(midi) = &mut item.content else { unreachable!("the target is MIDI") };
    let window = midi.window(start, end, &tempo);
    let at = match beat.is_nan() {
        true => midi.tick_at(start, cursor, &tempo).round() as i64,
        false => midi.tick_at(start, start, &tempo).round() as i64 + ticks(beat),
    };
    if !Midi::starts_in(at, window) {
        return Err(Error::Refused("controller events are pasted inside the item: put the cursor there".into()));
    }
    let added: Vec<Control> =
        events.iter().map(|c| Control { at: at + c.at, ..*c }).filter(|c| Midi::starts_in(c.at, window)).collect();
    let to = added.iter().map(|c| c.at).max().unwrap_or(at);
    let clip = midi.clip_mut();
    clip.controls.retain(|c| !added.iter().any(|e| e.kind == c.kind && e.ch == c.ch) || c.at < at || c.at > to);
    clip.controls.extend(added.iter().copied());
    clip.sort();
    let places = places_of(clip, &added);
    t.apply(Op::SetItem(item))?;
    select(t, id, places);
    Ok(())
}

fn has_events(s: &Session) -> bool {
    !s.view().selection.controls.is_empty()
}

/// What an argument names: `cc74` (or `74`), `bend`, `pressure`.
pub fn kind_of(text: &str) -> Result<ControlKind, Error> {
    let text = text.trim().to_lowercase();
    let number = text.strip_prefix("cc").unwrap_or(&text).trim();
    Ok(match text.as_str() {
        "bend" | "pitch bend" | "pitchbend" => ControlKind::PitchBend,
        "program" | "pc" | "program change" => ControlKind::Program { bank: None },
        "pressure" | "aftertouch" | "channel pressure" => ControlKind::Pressure,
        _ => match number.parse::<u8>() {
            Ok(n) if n <= 127 => ControlKind::Cc(n),
            _ => return Err(Error::Refused(format!("“{text}” is no controller: cc0 to cc127, bend, pressure or program"))),
        },
    })
}

fn ticks(beats: f64) -> i64 {
    (beats * PPQ as f64).round() as i64
}

fn whole(n: f64) -> Result<i64, Error> {
    match n.is_finite() {
        true => Ok(n.round() as i64),
        false => Err(Error::Refused("a value is a number".into())),
    }
}

fn numbers(text: &str, what: &str) -> Result<Vec<f64>, Error> {
    let words = text.split(',').map(str::trim).filter(|w| !w.is_empty());
    words.map(|w| w.parse::<f64>().map_err(|_| Error::Refused(format!("“{w}” is no {what}")))).collect()
}

/// The MIDI item an action names: by its id, or the one of the selected events, or the
/// selected MIDI item; and the places of the events it works on.
fn target(t: &Txn, a: &Args) -> Result<(ItemId, BTreeSet<usize>), Error> {
    let selection = &t.view.selection;
    let id = match a.text("item").trim() {
        "" => {
            let of_events: BTreeSet<ItemId> = selection.controls.iter().map(|(id, _)| *id).collect();
            match of_events.len() {
                1 => of_events.into_iter().next(),
                0 => selection.items.iter().copied().find(|id| t.project().item(*id).is_some_and(|p| p.item.midi().is_some())),
                _ => return Err(Error::Refused("the selected events are in more than one item: name the item".into())),
            }
        }
        text => t.project().all_tracks().into_iter().flat_map(|tr| tr.items()).map(|i| i.id).find(|id| id.to_string() == text),
    };
    let Some(id) = id else { return Err(Error::Refused("select a MIDI item, or name one".into())) };
    let Some(midi) = t.project().item(id).and_then(|p| p.item.midi().cloned()) else {
        return Err(Error::Refused("that is not a MIDI item".into()));
    };
    let count = midi.clip.controls.len();
    let which = if a.has("events") { a.text("events").trim() } else { "" };
    let events = match which {
        "all" => (0..count).collect(),
        "" => selection.controls.iter().filter(|(i, _)| *i == id).map(|(_, n)| *n).collect(),
        text => {
            let mut out = BTreeSet::new();
            for word in text.split(',') {
                match word.trim().parse::<usize>() {
                    Ok(n) if n < count => _ = out.insert(n),
                    _ => {
                        return Err(Error::Refused(format!(
                            "the item has {count} controller events, counted from 0; not \"{}\"",
                            word.trim()
                        )));
                    }
                }
            }
            out
        }
    };
    Ok((id, events))
}

/// Selects `events` of `id`, and no notes.
fn select(t: &mut Txn, id: ItemId, events: impl IntoIterator<Item = usize>) {
    t.view.selection.controls = events.into_iter().map(|n| (id, n)).collect();
    t.view.selection.notes.clear();
}

/// Changes the item an action names in one step, its clip by `edit` (given the places of
/// the chosen events and the ticks the item shows), and selects what `edit` says it left,
/// found again after sorting: the chosen events as they were when it says `None`.
fn change(
    t: &mut Txn,
    a: &Args,
    edit: impl FnOnce(&mut Clip, &BTreeSet<usize>, (f64, f64)) -> Result<Option<Vec<Control>>, Error>,
) -> Result<(), Error> {
    let (id, chosen) = target(t, a)?;
    if chosen.is_empty() {
        return Err(Error::Refused("no controller events are selected".into()));
    }
    let tempo = t.project().props.tempo.clone();
    let mut item = t.project().item(id).expect("the target exists").item.clone();
    let (start, end) = (item.start, item.end());
    let Content::Midi(midi) = &mut item.content else { unreachable!("the target is MIDI") };
    let window = midi.window(start, end, &tempo);
    let clip = midi.clip_mut();
    let kept: Vec<Control> = chosen.iter().filter_map(|n| clip.controls.get(*n).copied()).collect();
    let leave = edit(clip, &chosen, window)?.unwrap_or(kept);
    clip.sort();
    let places = places_of(clip, &leave);
    t.apply(Op::SetItem(item))?;
    select(t, id, places);
    Ok(())
}

/// Applies `f` to each chosen event; returns them as they are now, to be selected.
fn edit_events(
    clip: &mut Clip,
    chosen: &BTreeSet<usize>,
    f: impl Fn(Control) -> Result<Control, Error>,
) -> Result<Option<Vec<Control>>, Error> {
    let mut out = Vec::new();
    for &n in chosen {
        let Some(event) = clip.controls.get_mut(n) else { continue };
        *event = f(*event)?;
        out.push(*event);
    }
    Ok(Some(out))
}

/// Where `events` are among the clip's, each found once.
fn places_of(clip: &Clip, events: &[Control]) -> Vec<usize> {
    let mut places = Vec::new();
    for event in events {
        if let Some(at) = clip.controls.iter().enumerate().position(|(i, c)| c == event && !places.contains(&i)) {
            places.push(at);
        }
    }
    places
}

/// Writes an event of the named kind at each beat, over what there was: the events of
/// that kind and channel from the first beat to the last are taken out first, so a stroke
/// drawn over a stroke replaces it. Every beat is inside the item.
fn draw(t: &mut Txn, a: &Args, beats: &[f64], values: &[f64]) -> Result<(), Error> {
    if beats.is_empty() {
        return Err(Error::Refused("no beats to draw at".into()));
    }
    let kind = kind_of(a.text("kind"))?;
    let channel = whole(a.num("channel"))?;
    if !(1..=16).contains(&channel) {
        return Err(Error::Refused("a MIDI channel is 1 to 16".into()));
    }
    let ch = (channel - 1) as u8;
    let most = Control::max(kind) as i64;
    let (id, _) = target(t, a)?;
    let tempo = t.project().props.tempo.clone();
    let mut item = t.project().item(id).expect("the target exists").item.clone();
    let (start, end) = (item.start, item.end());
    let Content::Midi(midi) = &mut item.content else { unreachable!("the target is MIDI") };
    let window = midi.window(start, end, &tempo);
    let first = midi.tick_at(start, start, &tempo).round() as i64;
    let mut added = Vec::new();
    for (beat, value) in beats.iter().zip(values) {
        let value = whole(*value)?;
        if !(0..=most).contains(&value) {
            return Err(Error::Refused(format!("this controller's values are 0 to {most}")));
        }
        let at = first + ticks(*beat);
        if !Midi::starts_in(at, window) {
            return Err(Error::Refused("controller events are drawn inside the item".into()));
        }
        // Two beats that round to one tick leave the later value.
        added.retain(|c: &Control| c.at != at);
        added.push(Control { at, ch, kind, value: value as u16 });
    }
    let (from, to) = (added.iter().map(|c| c.at).min().unwrap_or(0), added.iter().map(|c| c.at).max().unwrap_or(0));
    let clip = midi.clip_mut();
    clip.controls.retain(|c| c.kind != kind || c.ch != ch || c.at < from || c.at > to);
    clip.controls.extend(added.iter().copied());
    clip.sort();
    let places = places_of(clip, &added);
    t.apply(Op::SetItem(item))?;
    select(t, id, places);
    Ok(())
}
