//! Controller lanes, device maps and MIDI out in the core (I-4, I-5, I-6).
//!
//! A controller lane is an automation lane of the track whose target is a MIDI message (a
//! CC, the pitch bend, the pressure, the program): it lives on the track, not in an item,
//! so a pedal's snapshot per song section needs no MIDI item at all, and it goes through
//! every automation action, the Range tool and the range operations as any lane does. It
//! is named and scaled from the track's device map when it is added, and can be renamed;
//! its values are labelled from the map when drawn, so editing the map relabels it.

use crate::Error;
use crate::actions::{ActionDef, GLOBAL, edit, has_tracks};
use crate::args::{Args, Param};
use crate::session::Txn;
use moody_model::midi::program_value;
use moody_model::{AutoLane, AutoOwner, AutoTarget, ControlKind, DeviceMap, MidiOut, Op, TrackId, TrackProps};

pub(crate) fn actions() -> Vec<ActionDef> {
    const OUTPUT: &[Param] = &[
        Param::text("port", "The MIDI output port by name; empty plays to the track's instrument", None),
        Param::num("channel", "The channel, 1 to 16; 0 keeps the track's, or its device map's, or 1", Some(0.0)),
    ];
    const MAP: &[Param] = &[Param::text("map", "A device map's id (its file's name without .toml); empty is none", None)];
    const RENAME: &[Param] = &[
        Param::text("lane", "An automation lane's id", None),
        Param::text("name", "What it is called; empty names it after what it moves again", Some("")),
    ];
    const NAME: &[Param] = &[
        Param::text("control", "The controller: cc0 to cc127, bend or pressure", None),
        Param::text("name", "What it is called on the tracks; empty gives the device map's, or the usual one, back", Some("")),
    ];
    vec![
        edit("track.name_controller", "Name a controller of the tracks", GLOBAL, NAME, has_tracks, name_controller),
        edit("track.set_midi_output", "Set where the tracks' MIDI goes", GLOBAL, OUTPUT, has_tracks, set_output),
        edit("track.set_device_map", "Set the tracks' device map", GLOBAL, MAP, has_tracks, set_map),
        edit("automation.rename", "Rename automation lane", GLOBAL, RENAME, crate::actions::always, rename),
    ]
}

pub(crate) const ALSO: &[(&str, &str)] = &[
    ("track.set_midi_output", "midi out, hardware, port, channel, pedal, synth, external, helix"),
    ("track.set_device_map", "device map, controller names, instrument definition, patch names, pedal"),
    ("automation.rename", "name lane, controller name, cc name"),
    ("track.name_controller", "controller name, cc name, rename controller, cutoff, editor lane"),
];

/// The map `id` names, of those there are.
pub fn map<'a>(maps: &'a [DeviceMap], id: Option<&str>) -> Option<&'a DeviceMap> {
    let id = id?;
    maps.iter().find(|m| m.id == id)
}

/// A new controller lane of `target` on `track`, named and scaled after its device map.
pub(crate) fn lane(t: &Txn, track: TrackId, target: &AutoTarget) -> AutoLane {
    let device = map(t.device_maps, t.project().track(track).and_then(|tr| tr.props.device_map.as_deref()));
    let generic = target.midi_name().unwrap_or_default();
    if *target == AutoTarget::Program {
        // Up to the highest program the map names, with its bank; else 0–127 of any bank.
        let most = device.and_then(|m| m.programs.iter().map(|p| program_value(p.bank, p.number)).reduce(f64::max));
        return AutoLane::controller(target.clone(), generic, true, 0.0, most.unwrap_or(127.0).max(127.0));
    }
    let called = t.project().track(track).map_or_else(|| named(device, target), |tr| called(device, &tr.props, target));
    match device.and_then(|m| m.controller(target)) {
        Some(c) => {
            let (lo, hi) = c.range();
            AutoLane::controller(target.clone(), called, c.stepped(), lo as f64, hi.max(lo + 1) as f64)
        }
        None => {
            let most = if *target == AutoTarget::Bend { 16383.0 } else { 127.0 };
            AutoLane::controller(target.clone(), called, false, 0.0, most)
        }
    }
}

/// How `control_names` names `kind`: "cc74", "bend", "pressure", "program".
pub fn control_key(kind: ControlKind) -> String {
    match kind {
        ControlKind::Cc(n) => format!("cc{n}"),
        ControlKind::PitchBend => "bend".into(),
        ControlKind::Pressure => "pressure".into(),
        ControlKind::Program { .. } => "program".into(),
    }
}

/// What a controller row of `target` on a track with `props` is called: the name typed for
/// it on the track, else the device map's, else what it sends.
fn called(map: Option<&DeviceMap>, props: &TrackProps, target: &AutoTarget) -> String {
    let own = target.control().and_then(|k| props.control_names.get(&control_key(k)));
    match own {
        Some(name) => format!("{} · {name}", target.midi_name().unwrap_or_default()),
        None => named(map, target),
    }
}

/// `track.name_controller`: a name of the tracks' own for a controller, which their
/// automation row for it takes too; an empty one gives the map's back.
fn name_controller(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let kind = crate::item_controls::kind_of(a.text("control"))?;
    let (key, name) = (control_key(kind), a.text("name").trim().to_string());
    let target = AutoTarget::of_control(kind);
    let tracks: Vec<TrackId> = t.view.selection.tracks.iter().copied().collect();
    for id in tracks {
        let Some(track) = t.project().track(id).cloned() else { continue };
        let mut props = track.props.clone();
        match name.is_empty() {
            true => _ = props.control_names.remove(&key),
            false => _ = props.control_names.insert(key.clone(), name.clone()),
        }
        if props == track.props {
            continue;
        }
        t.apply(Op::SetTrack { id, props: props.clone() })?;
        let device = map(t.device_maps, props.device_map.as_deref()).cloned();
        let mut automation = crate::automation::automation_of(t, AutoOwner::Track(id));
        let before = automation.clone();
        for l in automation.lanes.iter_mut().filter(|l| l.target == target) {
            l.name = called(device.as_ref(), &props, &target);
        }
        if automation != before {
            crate::automation::set(t, AutoOwner::Track(id), automation)?;
        }
    }
    Ok(())
}

fn set_output(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let channel = a.num("channel");
    if channel.fract() != 0.0 || !(0.0..=16.0).contains(&channel) {
        return Err(Error::Refused("a MIDI channel is 1 to 16, or 0 to keep the one it has".into()));
    }
    let port = a.text("port").trim().to_string();
    let tracks: Vec<TrackId> = t.view.selection.tracks.iter().copied().collect();
    for id in tracks {
        let Some(track) = t.project().track(id) else { continue };
        if track.is_click() {
            continue;
        }
        let mut props = track.props.clone();
        props.midi_out = match port.is_empty() {
            true => None,
            false => {
                let hint = map(t.device_maps, props.device_map.as_deref()).and_then(|m| m.channel);
                let kept = props.midi_out.as_ref().map(|o| o.channel);
                let channel = if channel > 0.0 { channel as u8 - 1 } else { kept.or(hint).unwrap_or(0) };
                Some(MidiOut { port: port.clone(), channel })
            }
        };
        if props != track.props {
            t.apply(Op::SetTrack { id, props })?;
        }
    }
    Ok(())
}

fn set_map(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let id = a.text("map").trim().to_string();
    let chosen = match id.is_empty() {
        true => None,
        false => {
            let found = map(t.device_maps, Some(&id)).ok_or_else(|| {
                let ids: Vec<&str> = t.device_maps.iter().map(|m| m.id.as_str()).collect();
                Error::Refused(format!("there is no device map \"{id}\" (there are {})", ids.join(", ")))
            })?;
            Some(found.clone())
        }
    };
    let tracks: Vec<TrackId> = t.view.selection.tracks.iter().copied().collect();
    for track in tracks {
        let Some(found) = t.project().track(track).cloned() else { continue };
        let mut props = found.props.clone();
        // Its channel stays: it was chosen. The map's is where a port chosen later starts.
        props.device_map = chosen.as_ref().map(|m| m.id.clone());
        if props != found.props {
            t.apply(Op::SetTrack { id: track, props })?;
        }
        // Lanes named after the map before are named after this one.
        let before = map(t.device_maps, found.props.device_map.as_deref()).cloned();
        let mut automation = crate::automation::automation_of(t, AutoOwner::Track(track));
        for l in automation.lanes.iter_mut().filter(|l| l.target.control().is_some()) {
            if l.name == named(before.as_ref(), &l.target) {
                l.name = named(chosen.as_ref(), &l.target);
            }
        }
        crate::automation::set(t, AutoOwner::Track(track), automation)?;
    }
    Ok(())
}

/// What a controller lane of `target` is called after `map`.
fn named(map: Option<&DeviceMap>, target: &AutoTarget) -> String {
    let generic = target.midi_name().unwrap_or_default();
    match map.and_then(|m| m.controller(target)) {
        Some(c) if *target != AutoTarget::Program => format!("{generic} · {}", c.name),
        _ => generic,
    }
}

fn rename(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (owner, mut automation, at) = crate::automation::lane_arg(t, a.text("lane"))?;
    let name = a.text("name").trim();
    let target = automation.lanes[at].target.clone();
    automation.lanes[at].name = match name.is_empty() {
        false => name.to_string(),
        true => crate::automation::scale(t, owner, &target)?.name,
    };
    crate::automation::set(t, owner, automation)
}
