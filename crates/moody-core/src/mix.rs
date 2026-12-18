//! Actions on what flows through the mix: polarity, fx chains, sends and the master
//! (DESIGN §6, §11). Fx and sends are named by their ids, so a script or a strip can
//! address one without counting.

use crate::Error;
use crate::actions::{ActionDef, GLOBAL, always, each_track, edit, has_tracks, toggle_tracks};
use crate::args::{Args, Param};
use crate::session::Txn;
use moody_dsp::fx::{BUILTINS, amp, builtin, cab, convolution};
use moody_model::{AutoOwner, AutoTarget, ChannelFormat, FxId, FxKind, FxSlot, Op, Output, Parent, Send, SendId, TrackId};

pub(crate) fn actions() -> Vec<ActionDef> {
    const TARGET: &str = "A track's id, or \"master\"; empty is the selected tracks";
    const ADD: &[Param] = &[
        Param::text(
            "kind",
            "A built-in processor, such as \"utility\", or an installed plug-in, \"clap:<id>\" or \"vst3:<class id>\"",
            None,
        ),
        Param::text("track", TARGET, Some("")),
        Param::num("index", "Place in the chain, from 0; negative is last", Some(-1.0)),
    ];
    const FX: &[Param] = &[Param::text("fx", "An fx's id", None)];
    const TRACK: &[Param] = &[Param::text("track", "A track's id; empty is the selected tracks", Some(""))];
    const MOVE: &[Param] = &[
        Param::text("fx", "An fx's id", None),
        Param::num("index", "Place in the chain, from 0; negative is last", None),
        Param::text("track", "A track's id or \"master\" to move it to; empty keeps it in its chain", Some("")),
    ];
    const COPY: &[Param] = &[
        Param::text("fx", "An fx's id", None),
        Param::num("index", "Place of the copy in the chain, from 0; negative is last", Some(-1.0)),
        Param::text("track", "A track's id or \"master\" to copy it to; empty is its own chain", Some("")),
    ];
    const PARAM: &[Param] = &[
        Param::text("fx", "An fx's id", None),
        Param::text("param", "The parameter's name, such as \"gain\"", None),
        Param::num("value", "Its value, in its unit; held to its range", None),
    ];
    const PARAMS: &[Param] = &[
        Param::text("fx", "An fx's id", None),
        Param::text("values", "Parameters and values as name=value, apart by spaces, such as \"freq_2=1000 gain_2=3\"", None),
    ];
    const FILE: &[Param] = &[
        Param::text("fx", "An fx's id", None),
        Param::text("path", "A sound file's path (a WAV file, a .nam capture for an amp); empty takes the file away", None),
        Param::num("node", "On a pedal board: the node's number (0: the fx itself)", Some(0.0)),
    ];
    const SEND_ADD: &[Param] = &[
        Param::text("to", "The id of the track that receives it", None),
        Param::num("db", "Level in decibels", Some(0.0)),
        Param::flag("pre", "Taken before the fader, pan and mute", Some(false)),
    ];
    const SEND: &[Param] = &[Param::text("send", "A send's id", None)];
    const SEND_LEVEL: &[Param] = &[Param::text("send", "A send's id", None), Param::num("db", "Level in decibels", None)];
    const DB: &[Param] = &[Param::num("db", "Level in decibels", None)];
    const OUTPUT: &[Param] = &[
        Param::text(
            "to",
            "Device outputs, counted from 1: a pair as \"3-4\", one as \"3\"; \"master\" puts a track back on the master, and the master on 1-2",
            None,
        ),
        Param::text("track", TARGET, Some("")),
    ];
    const FORMAT: &[Param] = &[
        Param::text("format", "\"mono\" or \"stereo\"", None),
        Param::text("track", "A track's id; empty is the selected tracks", Some("")),
    ];
    vec![
        edit("track.set_format", "Set track channel format", GLOBAL, FORMAT, always, set_format),
        edit("track.toggle_phase", "Invert or restore track polarity", GLOBAL, &[], has_tracks, |t, _| {
            toggle_tracks(t, |p| &mut p.phase)
        }),
        edit("track.unfreeze", "Unfreeze tracks", GLOBAL, TRACK, any_frozen, unfreeze),
        edit("fx.add", "Add fx", GLOBAL, ADD, always, add_fx),
        edit("fx.remove", "Remove fx", GLOBAL, FX, always, |t, a| {
            let (chain, at) = find_fx(t, a.text("fx"))?;
            let mut fx = chain_of(t, chain);
            let gone = fx.remove(at).id;
            set_chain(t, chain, fx)?;
            crate::automation::drop_targets(t, |target| target.fx() == Some(gone))
        }),
        edit("fx.move", "Move fx", GLOBAL, MOVE, always, move_fx),
        edit("fx.copy", "Copy fx", GLOBAL, COPY, always, copy_fx),
        edit("fx.toggle_bypass", "Bypass fx or turn it back on", GLOBAL, FX, always, |t, a| {
            let (chain, at) = find_fx(t, a.text("fx"))?;
            let mut fx = chain_of(t, chain);
            fx[at].bypass = !fx[at].bypass;
            set_chain(t, chain, fx)
        }),
        edit("fx.toggle_chain_bypass", "Bypass a track's whole fx chain or turn it back on", GLOBAL, TRACK, always, bypass_chain),
        edit("fx.set_param", "Set fx parameter", GLOBAL, PARAM, always, set_param),
        edit("fx.set_params", "Set fx parameters", GLOBAL, PARAMS, always, set_param_list),
        edit("fx.set_file", "Set the file an fx plays", GLOBAL, FILE, always, set_file),
        edit("send.add", "Add send", GLOBAL, SEND_ADD, has_tracks, add_send),
        edit("send.remove", "Remove send", GLOBAL, SEND, always, |t, a| {
            let mut gone = None;
            edit_send(t, a, |sends, at| gone = Some(sends.remove(at).id))?;
            crate::automation::drop_targets(t, |target| matches!(target, AutoTarget::Send { send } if Some(*send) == gone))
        }),
        edit("send.set_level", "Set send level", GLOBAL, SEND_LEVEL, always, |t, a| {
            let db = a.num("db");
            edit_send(t, a, |sends, at| sends[at].gain_db = db)
        }),
        edit("send.toggle_pre", "Take send before or after the fader", GLOBAL, SEND, always, |t, a| {
            edit_send(t, a, |sends, at| sends[at].pre = !sends[at].pre)
        }),
        edit("send.toggle_mute", "Mute or unmute send", GLOBAL, SEND, always, |t, a| {
            edit_send(t, a, |sends, at| sends[at].mute = !sends[at].mute)
        }),
        edit("track.set_output", "Set the outputs tracks play to", GLOBAL, OUTPUT, always, set_output),
        edit("master.set_gain", "Set master gain", GLOBAL, DB, always, |t, a| {
            let mut props = t.project().props.clone();
            props.master.gain_db = a.num("db");
            if props == t.project().props {
                return Ok(());
            }
            t.apply(Op::SetProject { props })
        }),
    ]
}

fn any_frozen(s: &crate::Session) -> bool {
    s.project().all_tracks().iter().any(|t| t.props.freeze.is_some())
}

/// Brings frozen tracks back to life (T-7): their items and fx play again, their plug-ins
/// are made with the settings the document kept. The frozen file stays in the cache, so
/// an undo freezes them again at once.
fn unfreeze(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let mut any = false;
    for chain in chains(t, a.text("track"))? {
        let Chain::Track(id) = chain else { continue };
        let Some(track) = t.project().track(id).filter(|t| t.props.freeze.is_some()) else { continue };
        let props = moody_model::TrackProps { freeze: None, ..track.props.clone() };
        t.apply(Op::SetTrack { id, props })?;
        any = true;
    }
    match any {
        true => Ok(()),
        false => Err(Error::Refused("no track to unfreeze: none of them is frozen".into())),
    }
}

/// Takes the whole chain of each track named out of the sound, or puts it back when all
/// of them are out. Each fx keeps its own bypass. A track without fx has nothing to bypass.
fn bypass_chain(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let tracks: Vec<TrackId> = chains(t, a.text("track"))?
        .into_iter()
        .filter_map(|chain| if let Chain::Track(id) = chain { Some(id) } else { None })
        .filter(|id| t.project().track(*id).is_some_and(|track| !track.props.fx.is_empty()))
        .collect();
    if tracks.is_empty() {
        return Err(Error::Refused("no fx to bypass: the chain is empty".into()));
    }
    let all_on = tracks.iter().filter_map(|id| t.project().track(*id)).all(|track| track.props.fx_bypass);
    for id in tracks {
        each_one(t, id, |props| props.fx_bypass = !all_on)?;
    }
    Ok(())
}

/// An fx chain: a track's, or the master's.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Chain {
    Track(TrackId),
    Master,
}

/// The chains `text` names: a track, the master, or (empty) the selected tracks.
fn chains(t: &Txn, text: &str) -> Result<Vec<Chain>, Error> {
    match text.trim() {
        "master" => Ok(vec![Chain::Master]),
        "" => {
            let selected = &t.view.selection.tracks;
            let tracks = t.project().tracks_flat();
            let chains: Vec<Chain> = tracks
                .iter()
                .filter(|(track, _)| selected.contains(&track.id))
                .map(|(track, _)| Chain::Track(track.id))
                .collect();
            if chains.is_empty() {
                return Err(Error::Refused("select a track, or name one".into()));
            }
            Ok(chains)
        }
        text => Ok(vec![Chain::Track(track_arg(t, text)?)]),
    }
}

fn track_arg(t: &Txn, text: &str) -> Result<TrackId, Error> {
    let id: TrackId = text.trim().parse().map_err(|_| Error::Refused(format!("not a track id: \"{text}\"")))?;
    match t.project().tracks_flat().iter().any(|(track, _)| track.id == id) {
        true => Ok(id),
        false => Err(Error::Refused(format!("there is no track {id} here"))),
    }
}

pub(crate) fn chain_of(t: &Txn, chain: Chain) -> Vec<FxSlot> {
    match chain {
        Chain::Track(id) => t.project().track(id).map(|track| track.props.fx.clone()).unwrap_or_default(),
        Chain::Master => t.project().props.master.fx.clone(),
    }
}

pub(crate) fn set_chain(t: &mut Txn, chain: Chain, fx: Vec<FxSlot>) -> Result<(), Error> {
    if fx == chain_of(t, chain) {
        return Ok(());
    }
    match chain {
        Chain::Track(id) => each_one(t, id, |props| props.fx = fx),
        Chain::Master => {
            let mut props = t.project().props.clone();
            props.master.fx = fx;
            t.apply(Op::SetProject { props })
        }
    }
}

/// Changes the props of one track.
fn each_one(t: &mut Txn, id: TrackId, change: impl FnOnce(&mut moody_model::TrackProps)) -> Result<(), Error> {
    let Some(track) = t.project().track(id) else { return Err(Error::Refused(format!("there is no track {id}"))) };
    let mut props = track.props.clone();
    change(&mut props);
    if props == track.props {
        return Ok(());
    }
    t.apply(Op::SetTrack { id, props })
}

/// The chain the fx is in, and where in it.
pub(crate) fn find_fx(t: &Txn, text: &str) -> Result<(Chain, usize), Error> {
    let id: FxId = text.trim().parse().map_err(|_| Error::Refused(format!("not an fx id: \"{text}\"")))?;
    let tracks = t.project().tracks_flat();
    let on_track = tracks
        .iter()
        .find_map(|(track, _)| track.props.fx.iter().position(|slot| slot.id == id).map(|at| (Chain::Track(track.id), at)));
    let on_master = || t.project().props.master.fx.iter().position(|slot| slot.id == id).map(|at| (Chain::Master, at));
    on_track.or_else(on_master).ok_or_else(|| Error::Refused(format!("there is no fx {id} here")))
}

/// A place in a chain of `len`: as asked, or last when negative or past the end.
fn place(index: f64, len: usize) -> usize {
    if index < 0.0 { len } else { (index as usize).min(len) }
}

/// What `kind` names: a built-in, with its parameters at their defaults, or an installed
/// plug-in (`clap:<id>`, `vst3:<class id>`), in the state it starts in.
pub(crate) fn fx_kind(t: &Txn, kind: &str) -> Result<FxKind, Error> {
    if let Some((format, id)) = kind.split_once(':') {
        let installed = t.installed.iter().find(|p| p.format.prefix() == format && p.id == id);
        return match installed {
            Some(plugin) => Ok(FxKind::plugin(plugin.format, id, plugin.name.clone())),
            None => Err(Error::Refused(format!("no installed plug-in is called \"{kind}\""))),
        };
    }
    if builtin(kind).is_none() {
        let names: Vec<&str> = BUILTINS.iter().map(|b| b.name).collect();
        return Err(Error::Refused(format!(
            "the built-in fx are {}, and a plug-in is \"clap:<id>\" or \"vst3:<class id>\", not \"{kind}\"",
            names.join(", ")
        )));
    }
    Ok(FxKind::builtin(kind))
}

/// Adds a built-in or a plug-in to each chain named.
fn add_fx(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let kind = fx_kind(t, a.text("kind").trim())?;
    for chain in chains(t, a.text("track"))? {
        insert_fx(t, chain, a.num("index"), FxSlot::new(kind.clone()))?;
    }
    Ok(())
}

/// Puts a new slot into a chain, at `index` as `place` reads it.
fn insert_fx(t: &mut Txn, chain: Chain, index: f64, slot: FxSlot) -> Result<(), Error> {
    let instrument = matches!(&slot.kind, FxKind::Plugin { format, id, .. }
        if t.installed.iter().any(|p| p.format == *format && p.id == *id && p.instrument));
    let kind = slot.kind.clone();
    let mut fx = chain_of(t, chain);
    fx.insert(place(index, fx.len()), slot);
    set_chain(t, chain, fx)?;
    // An instrument plays what the track hears of MIDI: give it every port.
    match chain {
        Chain::Master if instrument => return Err(Error::Refused("an instrument goes on a track, not on the master".into())),
        Chain::Track(id) if instrument => {
            let track = t.project().track(id).expect("the chain's track exists");
            if track.props.midi_in.is_none() {
                // A drum instrument's notes are edited in the drum grid.
                let drum_map = match crate::midi::plays_drums(t, &kind) {
                    true => Some(crate::midi::GENERAL_MIDI.to_string()),
                    false => track.props.drum_map.clone(),
                };
                let midi_in = Some(moody_model::MidiIn::default());
                let props = moody_model::TrackProps { midi_in, drum_map, ..track.props.clone() };
                t.apply(Op::SetTrack { id, props })?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Copies an fx as it stands (its kind, its parameters or its plug-in's state, bypass) into
/// its chain or another, as a slot of its own and so an instance of its own. The source's
/// automation lanes stay the source's.
fn copy_fx(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (from, at) = find_fx(t, a.text("fx"))?;
    let to = match a.text("track").trim() {
        "" => from,
        text => match chains(t, text)?.as_slice() {
            [one] => *one,
            _ => unreachable!("a named chain is one chain"),
        },
    };
    let mut slot = chain_of(t, from).remove(at);
    slot.id = FxId::new();
    insert_fx(t, to, a.num("index"), slot)
}

/// Moves an fx within its chain, or to another chain, keeping its id and so its instance.
fn move_fx(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (from, at) = find_fx(t, a.text("fx"))?;
    let to = match a.text("track").trim() {
        "" => from,
        text => match chains(t, text)?.as_slice() {
            [one] => *one,
            _ => unreachable!("a named chain is one chain"),
        },
    };
    let mut fx = chain_of(t, from);
    let slot = fx.remove(at);
    if to == from {
        fx.insert(place(a.num("index"), fx.len()), slot);
        return set_chain(t, from, fx);
    }
    // Out of the old chain first, so that the id is never in two at once.
    let id = slot.id;
    set_chain(t, from, fx)?;
    let mut fx = chain_of(t, to);
    fx.insert(place(a.num("index"), fx.len()), slot);
    set_chain(t, to, fx)?;
    // Its lanes go with it.
    crate::automation::move_fx_lanes(t, id, owner(from), owner(to))
}

fn owner(chain: Chain) -> AutoOwner {
    match chain {
        Chain::Track(id) => AutoOwner::Track(id),
        Chain::Master => AutoOwner::Master,
    }
}

/// Sets one parameter of a built-in, held to its range. A built-in Moody does not know
/// (from a newer build) takes any number.
fn set_param(t: &mut Txn, a: &Args) -> Result<(), Error> {
    set_params(t, a.text("fx"), &[(a.text("param").trim().to_string(), a.num("value"))])
}

/// `fx.set_params`: several parameters of one fx in one step, written `name=value`
/// apart by spaces or commas, as a drag on an EQ's curve sets a band's frequency and gain.
fn set_param_list(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let mut values = Vec::new();
    for pair in a.text("values").split([' ', ',', ';']).filter(|p| !p.trim().is_empty()) {
        let parsed = pair.split_once('=').and_then(|(name, value)| Some((name.trim().to_string(), value.trim().parse().ok()?)));
        let Some((name, value)) = parsed else {
            return Err(Error::Refused(format!("not a name=value pair: \"{pair}\"")));
        };
        values.push((name, value));
    }
    set_params(t, a.text("fx"), &values)
}

fn set_params(t: &mut Txn, fx_id: &str, values: &[(String, f64)]) -> Result<(), Error> {
    let (chain, at) = find_fx(t, fx_id)?;
    let mut fx = chain_of(t, chain);
    if crate::board::is_board(&fx[at]) {
        for (key, value) in values {
            if !value.is_finite() {
                return Err(Error::Refused(format!("not a number for \"{key}\"")));
            }
            crate::board::set_value(&mut fx[at], key, *value)?;
        }
        return set_chain(t, chain, fx);
    }
    let FxKind::Builtin { name, params } = &mut fx[at].kind else {
        return Err(Error::Refused("a plug-in's parameters are set in the plug-in, and kept in its state".into()));
    };
    for (param, value) in values {
        let mut value = *value;
        if !value.is_finite() {
            return Err(Error::Refused(format!("not a number for \"{param}\"")));
        }
        if let Some(known) = builtin(name) {
            let Some(desc) = known.param(param) else {
                let names: Vec<&str> = known.params.iter().map(|p| p.name).collect();
                return Err(Error::Refused(format!("{} has the parameters {}, not \"{param}\"", known.title, names.join(", "))));
            };
            value = value.clamp(desc.min, desc.max);
            if desc.unit.stepped() {
                value = value.round();
            }
        }
        params.insert(param.clone(), value);
    }
    set_chain(t, chain, fx)
}

/// `fx.set_file`: the sound file a convolution or a cab plays as its response (a cab's
/// Response A), or the `.nam` capture an amp plays, which it then plays; an empty path
/// takes it away, and the values that were the file go back to their defaults.
fn set_file(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (chain, at) = find_fx(t, a.text("fx"))?;
    let mut fx = chain_of(t, chain);
    let node = a.num("node") as u32;
    if node != 0 {
        // A node of a pedal board: its own kind and file.
        let slot = &mut fx[at];
        if !crate::board::is_board(slot) {
            return Err(Error::Refused("that fx is not a pedal board".into()));
        }
        let mut board = slot.board().into_owned();
        let n = board.node_mut(node).ok_or_else(|| Error::Refused(format!("the board has no node {node}")))?;
        let mut own = FxSlot { file: n.file.clone(), ..FxSlot::new(n.kind.clone()) };
        set_file_of(&mut own, a.text("path"))?;
        (n.kind, n.file) = (own.kind, own.file);
        slot.board = Some(Box::new(board));
        return set_chain(t, chain, fx);
    }
    set_file_of(&mut fx[at], a.text("path"))?;
    set_chain(t, chain, fx)
}

/// Sets the file `slot` plays from `path`, or takes it away when `path` is empty.
fn set_file_of(slot: &mut FxSlot, path: &str) -> Result<(), Error> {
    let refused = || Error::Refused("only a convolution, a cab, an amp or a sampler plays a file".into());
    let FxKind::Builtin { name, params } = &mut slot.kind else { return Err(refused()) };
    // A sampler plays any sound file Moody reads.
    if name == crate::drums::SAMPLER {
        let path = path.trim();
        if !path.is_empty() && !std::path::Path::new(path).is_file() {
            return Err(Error::Refused(format!("there is no file \"{path}\"")));
        }
        slot.file = (!path.is_empty()).then(|| path.to_string());
        return Ok(());
    }
    // The values that can be the file, the one a file dropped sets, and what it is.
    let (choices, file_value, what, kind): (&[&str], usize, &str, &str) = match name.as_str() {
        "convolution" => (&["response"], convolution::FILE, "a convolution reads its response from", "wav"),
        "cab" => (&["response_a", "response_b"], cab::FILE, "a cab reads its response from", "wav"),
        "amp" => (&["model"], amp::CAPTURE, "an amp plays a capture from", "nam"),
        _ => return Err(refused()),
    };
    let path = path.trim();
    if path.is_empty() {
        slot.file = None;
        for choice in choices {
            if params.get(*choice).is_some_and(|r| *r as usize == file_value) {
                params.remove(*choice);
            }
        }
    } else {
        let file = std::path::Path::new(path);
        if !file.extension().is_some_and(|e| e.eq_ignore_ascii_case(kind)) {
            let named = if kind == "wav" { "a WAV file" } else { "a .nam file" };
            return Err(Error::Refused(format!("{what} {named}, not \"{path}\"")));
        }
        if !file.is_file() {
            return Err(Error::Refused(format!("there is no file \"{path}\"")));
        }
        params.insert(choices[0].into(), file_value as f64);
        slot.file = Some(path.to_string());
    }
    Ok(())
}

/// Adds a send from each selected track to `to`. A send that would bring a track's signal
/// back to itself is refused.
fn add_send(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let to = track_arg(t, a.text("to"))?;
    let (db, pre) = (a.num("db"), a.flag("pre"));
    let project = t.project();
    let name =
        |id: TrackId| project.tracks_flat().iter().find(|(t, _)| t.id == id).map_or(String::new(), |(t, _)| t.props.name.clone());
    for from in t.view.selection.tracks.iter().copied() {
        if from == to {
            return Err(Error::Refused(format!("\"{}\" cannot send to itself", name(to))));
        }
        if project.reaches(to, from) {
            return Err(Error::Refused(format!("\"{}\" already feeds \"{}\", so a send back would loop", name(to), name(from))));
        }
    }
    each_track(t, |props| props.sends.push(Send { pre, ..Send::new(to, db) }))
}

/// Changes the send `a` names on the track it is on.
fn edit_send(t: &mut Txn, a: &Args, change: impl FnOnce(&mut Vec<Send>, usize)) -> Result<(), Error> {
    let text = a.text("send");
    let id: SendId = text.trim().parse().map_err(|_| Error::Refused(format!("not a send id: \"{text}\"")))?;
    let tracks = t.project().tracks_flat();
    let found = tracks.iter().find_map(|(track, _)| track.props.sends.iter().position(|s| s.id == id).map(|at| (track.id, at)));
    let Some((track, at)) = found else { return Err(Error::Refused(format!("there is no send {id} here"))) };
    each_one(t, track, |props| change(&mut props.sends, at))
}

/// What `track.set_output` was given: device outputs, or none of its own ("master").
fn output_arg(text: &str) -> Result<Option<Output>, Error> {
    let text = text.trim();
    if text.is_empty() || ["master", "main", "mix"].contains(&text.to_lowercase().as_str()) {
        return Ok(None);
    }
    let number = |s: &str| s.trim().parse::<u16>().ok().filter(|n| (1..=1024).contains(n));
    let bad = || Error::Refused(format!("outputs are a pair such as \"3-4\", or one such as \"3\", not \"{text}\""));
    match text.split_once(['-', '–']) {
        Some((a, b)) => match (number(a), number(b)) {
            (Some(a), Some(b)) if b == a + 1 => Ok(Some(Output::pair(a))),
            (Some(_), Some(_)) => Err(Error::Refused("a pair is two outputs side by side, such as \"3-4\"".into())),
            _ => Err(bad()),
        },
        None => number(text).map(|first| Some(Output { first, count: 1 })).ok_or_else(bad),
    }
}

/// `track.set_output` (T-5): a top-level track to device outputs of its own instead of
/// the master, or back; the master to other outputs than 1–2. A track inside a folder
/// plays through it, so it is refused: the folder is what gets an output.
fn set_output(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let output = output_arg(a.text("to"))?;
    for chain in chains(t, a.text("track"))? {
        match chain {
            Chain::Master => {
                let mut props = t.project().props.clone();
                props.master.output = output.filter(|o| *o != Output::MAIN);
                if props != t.project().props {
                    t.apply(Op::SetProject { props })?;
                }
            }
            Chain::Track(id) => {
                let folder = match t.project().slot_of(id).map(|s| s.parent) {
                    Some(Parent::Track(folder)) => t.project().track(folder).map(|f| f.props.name.clone()),
                    _ => None,
                };
                if let Some(folder) = folder {
                    let name = t.project().track(id).map_or(String::new(), |t| t.props.name.clone());
                    return Err(Error::Refused(format!(
                        "\"{name}\" plays through its folder \"{folder}\"; give the folder an output instead"
                    )));
                }
                each_one(t, id, |props| props.output = output)?;
            }
        }
    }
    Ok(())
}

/// What `track.set_format` was given.
fn format_arg(text: &str) -> Result<ChannelFormat, Error> {
    let wider = || Error::Refused("tracks wider than stereo are not there yet: a track is mono or stereo".into());
    match text.trim().to_lowercase().as_str() {
        "mono" | "1" => Ok(ChannelFormat::Mono),
        "stereo" | "2" => Ok(ChannelFormat::Stereo),
        "multi" | "surround" | "quad" | "5.1" | "7.1" => Err(wider()),
        n if n.parse::<u32>().is_ok_and(|n| n > 2) => Err(wider()),
        _ => Err(Error::Refused(format!("a track is \"mono\" or \"stereo\", not \"{}\"", text.trim()))),
    }
}

/// `track.set_format` (E-8): the channels a track's bus carries. Its fx stay as they are:
/// the engine runs them on the new format (a plug-in that offers it is laid out again).
fn set_format(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let format = format_arg(a.text("format"))?;
    let text = a.text("track").trim();
    if text == "master" {
        return Err(Error::Refused("the master is stereo".into()));
    }
    let ids = match text {
        "" => {
            let selected = &t.view.selection.tracks;
            let ids: Vec<TrackId> =
                t.project().tracks_flat().iter().map(|(track, _)| track.id).filter(|id| selected.contains(id)).collect();
            if ids.is_empty() {
                return Err(Error::Refused("select a track, or name one".into()));
            }
            ids
        }
        text => vec![track_arg(t, text)?],
    };
    for id in ids {
        each_one(t, id, |props| props.format = format)?;
    }
    Ok(())
}
