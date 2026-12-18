//! Replacing an fx where it stands (the design page's `replace`): another fx takes its place
//! in the chain, as one undo step, instead of an Add fx, a drag up the chain and a cross.
//! The new one keeps the old one's place and bypass; between built-ins, a parameter of the
//! same name and unit keeps its value and its automation. An instrument is replaced only
//! by an instrument, so the track's notes, the MIDI it hears and its drum map stay.

use crate::Error;
use crate::actions::{ActionDef, GLOBAL, always, edit};
use crate::args::{Args, Param};
use crate::mix::{Chain, chain_of, find_fx, fx_kind, set_chain};
use crate::session::InstalledPlugin;
use crate::session::Txn;
use moody_dsp::fx::builtin;
use moody_model::{AutoOwner, AutoTarget, FxKind, FxSlot, Op};

pub(crate) const ALSO: &[(&str, &str)] =
    &[("fx.replace", "swap effect, swap plugin, change effect, other effect, exchange, substitute, replace instrument")];

pub(crate) fn actions() -> Vec<ActionDef> {
    const REPLACE: &[Param] = &[
        Param::text("fx", "An fx's id", None),
        Param::text(
            "kind",
            "What takes its place: a built-in, such as \"tape\", or an installed plug-in, \"clap:<id>\" or \"vst3:<class id>\"; for an instrument, an instrument",
            None,
        ),
    ];
    vec![edit("fx.replace", "Replace fx", GLOBAL, REPLACE, always, replace)]
}

/// Whether `slot` plays notes: an instrument plug-in, Moody's Piano, Drum machine or
/// Sampler, or a Modular (a pedal board that takes notes).
pub fn plays_notes(installed: &[InstalledPlugin], slot: &FxSlot) -> bool {
    match &slot.kind {
        FxKind::Plugin { format, id, .. } => installed.iter().any(|p| p.format == *format && p.id == *id && p.instrument),
        FxKind::Builtin { name, .. } => {
            matches!(name.as_str(), crate::drums::DRUMS | crate::drums::SAMPLER | crate::drums::PIANO)
                || (crate::board::is_board(slot) && slot.board.as_ref().is_some_and(|b| b.takes_notes()))
        }
    }
}

/// The instruments `fx.replace` takes besides the installed ones, as `track.add_instrument`
/// names them: the Piano, the Drum machine (with a kit: "drums:boom"), the Sampler and the
/// Modular.
fn instrument_slot(t: &Txn, kind: &str) -> Result<FxSlot, Error> {
    if let Some(kit) = kind.split_once(':').filter(|(own, _)| *own == crate::drums::DRUMS).map(|(_, kit)| kit) {
        let kit = moody_dsp::fx::drums::Kit::of(kit).ok_or_else(|| Error::Refused(format!("there is no kit \"{kit}\"")))?;
        return Ok(crate::drums::drum_machine_with(kit));
    }
    match kind {
        crate::drums::DRUMS => Ok(crate::drums::drum_machine_with(moody_dsp::fx::drums::Kit::Moody)),
        crate::drums::SAMPLER | crate::drums::PIANO => Ok(FxSlot::new(FxKind::builtin(kind))),
        crate::board::MODULAR => Ok(FxSlot {
            board: Some(Box::new(crate::board::modular_patch())),
            ..FxSlot::new(FxKind::builtin(moody_model::board::BOARD))
        }),
        kind => crate::midi::instrument(t, kind).map(FxSlot::new),
    }
}

fn replace(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (chain, at) = find_fx(t, a.text("fx"))?;
    if let Chain::Track(id) = chain {
        let frozen = t.project().track(id).is_some_and(|track| track.props.freeze.is_some());
        if frozen {
            return Err(Error::Refused("the track is frozen: unfreeze it to change its fx".into()));
        }
    }
    let mut fx = chain_of(t, chain);
    let old = fx[at].clone();
    let kind = a.text("kind").trim();
    let instrument = plays_notes(t.installed, &old);
    let mut slot = match instrument {
        true => instrument_slot(t, kind)?,
        false => FxSlot::new(fx_kind(t, kind)?),
    };
    match (instrument, plays_notes(t.installed, &slot)) {
        (true, false) => return Err(Error::Refused("an instrument is replaced by an instrument".into())),
        (false, true) => return Err(Error::Refused("an fx is replaced by an fx: an instrument goes first in a chain".into())),
        _ => {}
    }
    // The one already there: nothing changes.
    if slot.kind.key() == old.kind.key() && slot.board.is_none() && slot.pads.is_empty() {
        return Ok(());
    }
    slot.bypass = old.bypass;
    let kept = carry_values(&old, &mut slot);
    let (new, drums) = (slot.id, crate::drums::is_drums(&slot));
    fx[at] = slot;
    set_chain(t, chain, fx)?;
    // The old one's lanes go with it, but those of a value the new one kept, which move to it.
    let owner = match chain {
        Chain::Track(id) => AutoOwner::Track(id),
        Chain::Master => AutoOwner::Master,
    };
    let mut automation = crate::automation::automation_of(t, owner);
    automation.lanes.retain_mut(|lane| match &lane.target {
        AutoTarget::Param { fx, param } if *fx == old.id => match kept.contains(param) {
            true => {
                lane.target = AutoTarget::Param { fx: new, param: param.clone() };
                true
            }
            false => false,
        },
        _ => true,
    });
    crate::automation::set(t, owner, automation)?;
    crate::automation::drop_targets(t, |target| target.fx() == Some(old.id))?;
    // A Drum machine's pads are its track's drum map.
    if let Chain::Track(id) = chain {
        let track = t.project().track(id).expect("the chain's track exists");
        if drums && track.props.drum_map.is_none() {
            let props = moody_model::TrackProps { drum_map: Some(crate::drums::KIT_MAP.to_string()), ..track.props.clone() };
            t.apply(Op::SetTrack { id, props })?;
        }
    }
    Ok(())
}

/// Between built-ins, the values of the parameters both have under one name and in one
/// unit go over to `new`; the names that did.
fn carry_values(old: &FxSlot, new: &mut FxSlot) -> Vec<String> {
    let (FxKind::Builtin { name: from, params }, FxKind::Builtin { name: to, params: into }) = (&old.kind, &mut new.kind) else {
        return Vec::new();
    };
    let (Some(from), Some(to)) = (builtin(from), builtin(to)) else { return Vec::new() };
    let shared: Vec<String> =
        from.params.iter().filter(|p| to.param(p.name).is_some_and(|q| q.unit == p.unit)).map(|p| p.name.to_string()).collect();
    for name in &shared {
        if let Some(value) = params.get(name) {
            let q = to.param(name).expect("shared");
            into.insert(name.clone(), value.clamp(q.min, q.max));
        }
    }
    shared
}
