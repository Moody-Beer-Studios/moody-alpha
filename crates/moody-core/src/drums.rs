//! The Drum machine's pads and the Sampler's sound (the design page's `sampler`). A pad's
//! key and name are the track's drum map: the drum grid's rows are the pads.

use crate::Error;
use crate::actions::{ActionDef, GLOBAL, TIMELINE, always, edit};
use crate::args::{Args, Param};
use crate::mix::{chain_of, find_fx, set_chain};
use crate::session::{Session, Txn};
use moody_dsp::fx::drums::{Kit, PADS, Voice};
use moody_model::{Clip, FxKind, FxSlot, Item, MidiIn, Note, Op, PPQ, Pad, PadSound, Track, TrackSlot};

/// What `track.add_instrument` and the document call the Drum machine and the Sampler.
pub const DRUMS: &str = "drums";
pub const SAMPLER: &str = "sampler";
/// What `track.add_instrument` and the document call Moody's modelled Piano.
pub const PIANO: &str = "piano";
/// The name a Drum machine's track gives as its drum map: its pads are its rows.
pub const KIT_MAP: &str = "Drum machine";

pub(crate) const ALSO: &[(&str, &str)] = &[
    ("drums.set_pad_sound", "pad, drum machine, sample, kit, drum sound, kick, snare, hat"),
    ("drums.rename_pad", "pad, drum machine, name, row"),
    ("drums.set_pad_key", "pad, drum machine, note, pitch, key"),
    ("drums.set_pad_choke", "pad, drum machine, choke, hi-hat, mute group"),
    ("drums.clear_pad", "pad, drum machine, empty, remove sound"),
    ("drums.fill_pads", "drop samples, drum machine, pads, kit, load samples"),
    ("drums.pad_to_track", "multi out, separate out, own track, individual output, pad out, routing"),
    ("drums.pad_to_kit", "back to kit, multi out, own track, pad out"),
    ("drums.set_kit", "kit, drum kit, load kit, analog, boom, punch, tick, classic drum machine, preset"),
    ("item.slice_to_pads", "slice, chop, drum machine, pads, beat, loop, transients, sampler, mpc"),
];

pub(crate) fn actions() -> Vec<ActionDef> {
    const FILL: &[Param] = &[
        Param::text("fx", "A Drum machine's id", None),
        Param::num("pad", "The first pad, from 1 to 16", None),
        Param::text("paths", "Sound files' paths, a line each: the first on that pad, the rest on the empty pads after it", None),
    ];
    const SLICE: &[Param] =
        &[Param::text("folder", "The project's folder, where the paths of its files start; the window gives it", Some(""))];
    const KIT: &[Param] =
        &[Param::text("fx", "A Drum machine's id", None), Param::text("kit", "The kit: moody, boom, punch or tick", None)];
    const FX_PAD: [Param; 2] = [Param::text("fx", "A Drum machine's id", None), Param::num("pad", "The pad, from 1 to 16", None)];
    const SOUND: &[Param] = &[
        FX_PAD[0],
        FX_PAD[1],
        Param::text("sound", "A sound Moody makes (\"kick\", \"snare\", \"open_hat\"…) or a sound file's path", None),
    ];
    const NAME: &[Param] = &[FX_PAD[0], FX_PAD[1], Param::text("name", "Its name, which is its row's in the drum grid", None)];
    const KEY: &[Param] = &[FX_PAD[0], FX_PAD[1], Param::num("key", "The key that plays it, 0 to 127", None)];
    const CHOKE: &[Param] = &[FX_PAD[0], FX_PAD[1], Param::num("choke", "Its choke group, 1 to 4, 0 for none", None)];
    vec![
        edit("drums.set_pad_sound", "Set the sound of a pad", GLOBAL, SOUND, always, set_pad),
        edit("drums.rename_pad", "Rename a pad", GLOBAL, NAME, always, set_pad),
        edit("drums.set_pad_key", "Set the key of a pad", GLOBAL, KEY, always, set_pad),
        edit("drums.set_pad_choke", "Set the choke group of a pad", GLOBAL, CHOKE, always, set_pad),
        edit("drums.clear_pad", "Empty a pad", GLOBAL, &FX_PAD, always, |t, a| {
            change_pad(t, a, |pad| {
                pad.sound = None;
                Ok(())
            })
        }),
        edit("drums.fill_pads", "Put sound files on a drum machine's pads", GLOBAL, FILL, always, fill_pads),
        edit("drums.pad_to_track", "Play a pad on a track of its own", GLOBAL, &FX_PAD, always, pad_to_track),
        edit("drums.pad_to_kit", "Play a pad in its kit again", GLOBAL, &FX_PAD, always, pad_to_kit),
        edit("drums.set_kit", "Load a kit into a drum machine", GLOBAL, KIT, always, set_kit),
        edit("item.slice_to_pads", "Slice to a drum machine", TIMELINE, SLICE, has_audio, slice_to_pads),
    ]
}

/// The pads a new Drum machine starts with: the Moody kit, then empty pads.
pub fn moody_kit() -> Vec<Pad> {
    kit_pads(Kit::Moody)
}

/// The pads of `kit`, then empty pads to 16.
pub fn kit_pads(kit: Kit) -> Vec<Pad> {
    let mut pads: Vec<Pad> = kit
        .pads()
        .into_iter()
        .map(|(key, name, voice, choke)| Pad {
            key,
            name: name.into(),
            sound: Some(PadSound::Voice(voice.name().into())),
            choke,
            out: None,
        })
        .collect();
    let first = pads.len();
    pads.extend(kit.spare_keys().into_iter().enumerate().map(|(i, key)| Pad {
        key,
        name: format!("Pad {}", first + i + 1),
        sound: None,
        choke: 0,
        out: None,
    }));
    pads
}

/// Whether `slot` is a Drum machine.
pub fn is_drums(slot: &FxSlot) -> bool {
    matches!(&slot.kind, FxKind::Builtin { name, .. } if name == DRUMS)
}

/// Whether `slot` is a Sampler.
pub fn is_sampler(slot: &FxSlot) -> bool {
    matches!(&slot.kind, FxKind::Builtin { name, .. } if name == SAMPLER)
}

/// A Drum machine's pads: its own, or the Moody kit where it has none.
pub fn pads_of(slot: &FxSlot) -> Vec<Pad> {
    if slot.pads.is_empty() { moody_kit() } else { slot.pads.clone() }
}

/// A new slot of the Drum machine, with the Moody kit.
pub fn drum_machine() -> FxSlot {
    drum_machine_with(Kit::Moody)
}

/// A new slot of the Drum machine, with `kit`.
pub fn drum_machine_with(kit: Kit) -> FxSlot {
    FxSlot { pads: kit_pads(kit), ..FxSlot::new(FxKind::builtin(DRUMS)) }
}

/// The sound a pad's `sound` argument names.
fn sound_of(text: &str) -> Result<Option<PadSound>, Error> {
    if text == "none" {
        return Ok(None);
    }
    if let Some(voice) = Voice::of(text) {
        return Ok(Some(PadSound::Voice(voice.name().into())));
    }
    if !std::path::Path::new(text).is_file() {
        let voices: Vec<&str> = Voice::ALL.iter().map(|v| v.name()).collect();
        return Err(Error::Refused(format!(
            "there is no file \"{text}\", nor a sound Moody makes of that name ({})",
            voices.join(", ")
        )));
    }
    Ok(Some(PadSound::File(text.into())))
}

/// The name a pad takes from a file: its name without the extension.
fn file_name(path: &str) -> String {
    std::path::Path::new(path).file_stem().map_or_else(|| path.to_string(), |s| s.to_string_lossy().into_owned())
}

fn pad_index(a: &Args) -> Result<usize, Error> {
    let pad = a.num("pad");
    if pad.fract() != 0.0 || !(1.0..=PADS as f64).contains(&pad) {
        return Err(Error::Refused(format!("a pad is 1 to {PADS}, not {pad}")));
    }
    Ok(pad as usize - 1)
}

/// The chain holding Drum machine `fx`, where it is, and its pads.
fn kit(t: &Txn, a: &Args) -> Result<(crate::mix::Chain, usize, Vec<FxSlot>), Error> {
    let (chain, at) = find_fx(t, a.text("fx"))?;
    let fx = chain_of(t, chain);
    if !is_drums(&fx[at]) {
        return Err(Error::Refused("that fx is not a drum machine".into()));
    }
    Ok((chain, at, fx))
}

/// Changes pad `pad` of Drum machine `fx` by `change`, which may refuse.
fn change_pad(t: &mut Txn, a: &Args, change: impl FnOnce(&mut Pad) -> Result<(), Error>) -> Result<(), Error> {
    let (chain, at, mut fx) = kit(t, a)?;
    let index = pad_index(a)?;
    let mut pads = pads_of(&fx[at]);
    change(&mut pads[index])?;
    fx[at].pads = pads;
    set_chain(t, chain, fx)
}

/// What an argument says, where the action has it: empty text or a negative number keeps
/// what the pad has.
fn text_arg<'a>(a: &'a Args, name: &str) -> Option<&'a str> {
    a.has(name).then(|| a.text(name).trim()).filter(|t| !t.is_empty())
}

fn num_arg(a: &Args, name: &str) -> Option<f64> {
    a.has(name).then(|| a.num(name)).filter(|n| *n >= 0.0)
}

fn set_pad(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let index = pad_index(a)?;
    let key = match num_arg(a, "key") {
        Some(key) if key.fract() != 0.0 || key > 127.0 => return Err(Error::Refused(format!("a key is 0 to 127, not {key}"))),
        Some(key) => {
            let (_, at, fx) = kit(t, a)?;
            if pads_of(&fx[at]).iter().enumerate().any(|(i, p)| i != index && p.key == key as u8) {
                return Err(Error::Refused(format!("another pad is played by key {key}")));
            }
            Some(key as u8)
        }
        None => None,
    };
    let choke = match num_arg(a, "choke") {
        Some(c) if c.fract() != 0.0 || c > 4.0 => return Err(Error::Refused(format!("a choke group is 0 to 4, not {c}"))),
        c => c.map(|c| c as u8),
    };
    let sound = text_arg(a, "sound").map(sound_of).transpose()?;
    let name = text_arg(a, "name").map(str::to_string);
    change_pad(t, a, |pad| {
        if let Some(sound) = sound {
            // A file takes its own name, unless one is given.
            if let Some(PadSound::File(path)) = &sound {
                pad.name = file_name(path);
            }
            pad.sound = sound;
        }
        if let Some(name) = name {
            pad.name = name;
        }
        if let Some(key) = key {
            pad.key = key;
        }
        if let Some(choke) = choke {
            pad.choke = choke;
        }
        Ok(())
    })
}

fn fill_pads(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (chain, at, mut fx) = kit(t, a)?;
    let first = pad_index(a)?;
    let mut pads = pads_of(&fx[at]);
    let paths: Vec<&str> = a.text("paths").lines().map(str::trim).filter(|p| !p.is_empty()).collect();
    if paths.is_empty() {
        return Err(Error::Refused("no sound files to put on the pads".into()));
    }
    // The pad first, then the empty pads after it: a kit's sounds are not replaced.
    let free = pads[first..].iter_mut().enumerate().filter(|(n, p)| *n == 0 || p.sound.is_none()).map(|(_, p)| p);
    for (pad, path) in free.zip(&paths) {
        pad.sound = sound_of(path)?;
        pad.name = file_name(path);
    }
    fx[at].pads = pads;
    set_chain(t, chain, fx)
}

/// The key of a slice's pad: up from the kick's, one a pad.
const FIRST_SLICE_KEY: u8 = 36;

fn has_audio(s: &Session) -> bool {
    let selected = &s.view().selection.items;
    s.project()
        .all_tracks()
        .iter()
        .flat_map(|t| &t.lanes)
        .flat_map(|l| &l.items)
        .any(|i| selected.contains(&i.id) && i.source().is_some())
}

/// `item.slice_to_pads`: the earliest selected audio item cut at its transients (the
/// strongest 16), each slice a pad of a new Drum machine on a track under the item's, with a
/// MIDI item where the item is that plays them as recorded. The item is muted, so the song
/// sounds the same until a note is moved. One undo step.
fn slice_to_pads(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let placed =
        t.selected_items().into_iter().filter(|p| p.item.source().is_some()).min_by(|x, y| x.item.start.total_cmp(&y.item.start));
    let Some(placed) = placed else { return Err(Error::Refused("select an audio item to slice".into())) };
    let item = placed.item.clone();
    if item.reversed {
        return Err(Error::Refused("a reversed item has no attacks to slice at".into()));
    }
    let source = item.source().expect("filtered above");
    let analysis =
        t.analysis.get(&source).ok_or_else(|| Error::Refused("its file is still being looked at for its hits".into()))?;
    let file = t.project().source(source).ok_or_else(|| Error::Refused("its file is not in the project".into()))?.clone();
    let path = match std::path::Path::new(&file.path) {
        p if p.is_absolute() => p.to_path_buf(),
        p if !a.text("folder").trim().is_empty() => std::path::Path::new(a.text("folder").trim()).join(p),
        _ => return Err(Error::Refused("the project's folder is needed to find the item's file".into())),
    };
    // The strongest 16 attacks, in order.
    let mut hits = crate::transients::hits_of_item(analysis, &item);
    hits.sort_by(|x, y| y.1.total_cmp(&x.1));
    hits.truncate(PADS);
    let mut starts: Vec<f64> = hits.into_iter().map(|(at, _)| at).collect();
    starts.sort_by(f64::total_cmp);
    if starts.is_empty() {
        return Err(Error::Refused("the item has no transients to slice at; lower its sensitivity".into()));
    }
    let end = item.end();
    let rate = file.rate as f64;
    let frame = |at: f64| (item.source_at(at).unwrap_or(0.0) * rate).round().max(0.0) as u64;
    let name = item.name.clone().unwrap_or_else(|| file_name(&file.path));
    let pads: Vec<Pad> = (0..PADS)
        .map(|n| {
            let key = FIRST_SLICE_KEY + n as u8;
            match starts.get(n) {
                Some(&from) => {
                    let to = starts.get(n + 1).copied().unwrap_or(end);
                    let sound = PadSound::Slice { file: path.to_string_lossy().into_owned(), from: frame(from), to: frame(to) };
                    Pad { key, name: format!("Slice {}", n + 1), sound: Some(sound), choke: 0, out: None }
                }
                None => Pad { key, name: format!("Pad {}", n + 1), sound: None, choke: 0, out: None },
            }
        })
        .collect();
    let mut track = Track::new(format!("{name} slices"));
    track.props.midi_in = Some(MidiIn::default());
    track.props.fx = vec![FxSlot { pads, ..drum_machine() }];
    track.props.drum_map = Some(KIT_MAP.to_string());
    let id = track.id;
    let slot = match t.project().slot_of(placed.track) {
        Some(slot) => TrackSlot { index: slot.index + 1, ..slot },
        None => crate::actions::new_track_slot(t),
    };
    t.apply(Op::InsertTrack { slot, track })?;
    // The notes, on the beats the attacks are on: they follow the tempo as notes do.
    let tempo = &t.project().props.tempo;
    let tick = |at: f64| ((tempo.beat_at(at) - tempo.beat_at(item.start)) * PPQ as f64).round() as i64;
    let notes = starts
        .iter()
        .enumerate()
        .map(|(n, &at)| {
            let to = starts.get(n + 1).copied().unwrap_or(end);
            Note::new(tick(at), tick(to) - tick(at), FIRST_SLICE_KEY + n as u8, 127)
        })
        .collect();
    let mut part = Item::new_midi(Clip::new(notes, Vec::new()), item.start, item.len);
    part.name = Some(format!("{name} slices"));
    let part_id = part.id;
    crate::takes::land(t, id, part)?;
    t.apply(Op::SetItem(Item { mute: true, ..item }))?;
    t.view.selection.items = [part_id].into();
    t.view.selection.tracks = [id].into();
    Ok(())
}

/// `drums.pad_to_track`: pad `pad` of Drum machine `fx` played on a new track under the
/// kit's, which hears the kit's MIDI (`MidiIn::track`) and has a Drum machine of that pad
/// alone, its values too: its own fader, fx and sends. The kit passes the pad's notes on
/// instead of playing them.
/// Every pad of the machine becomes the kit's, its values as new; a pad that played on a
/// track of its own takes that track away. The drum grid's rows follow the pads' names.
fn set_kit(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let name = a.text("kit").trim().to_lowercase();
    let chosen = Kit::of(&name).ok_or_else(|| {
        let kits: Vec<&str> = Kit::ALL.iter().map(|k| k.name()).collect();
        Error::Refused(format!("there is no kit \"{name}\" ({})", kits.join(", ")))
    })?;
    let (chain, at, mut fx) = kit(t, a)?;
    let own: Vec<_> = pads_of(&fx[at]).iter().filter_map(|p| p.out).collect();
    fx[at].pads = kit_pads(chosen);
    if let FxKind::Builtin { params, .. } = &mut fx[at].kind {
        params.retain(|k, _| !k.starts_with("pad"));
    }
    set_chain(t, chain, fx)?;
    for id in own {
        if t.project().track(id).is_some() {
            t.apply(Op::RemoveTrack(id))?;
        }
    }
    Ok(())
}

/// The pad plays in its kit again, and the track it played on goes (undo brings it back).
fn pad_to_kit(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let mut out = None;
    change_pad(t, a, |pad| match pad.out.take() {
        Some(id) => {
            out = Some(id);
            Ok(())
        }
        None => Err(Error::Refused("that pad plays in its kit already".into())),
    })?;
    match out.filter(|id| t.project().track(*id).is_some()) {
        Some(id) => t.apply(Op::RemoveTrack(id)),
        None => Ok(()),
    }
}

fn pad_to_track(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (chain, at, fx) = kit(t, a)?;
    let index = pad_index(a)?;
    let crate::mix::Chain::Track(kit_track) = chain else {
        return Err(Error::Refused("only a track's Drum machine can send a pad to a track".into()));
    };
    let pads = pads_of(&fx[at]);
    let pad = pads[index].clone();
    if pad.out.is_some_and(|id| t.project().track(id).is_some()) {
        return Err(Error::Refused(format!("{} plays on a track of its own already", pad.name)));
    }
    if pad.sound.is_none() {
        return Err(Error::Refused("an empty pad has nothing to play".into()));
    }
    // The new machine: the pad where it was, with its values, the others empty.
    let mut own = drum_machine();
    own.pads = pads
        .iter()
        .enumerate()
        .map(|(n, p)| match n == index {
            true => Pad { out: None, ..p.clone() },
            false => Pad { sound: None, choke: 0, out: None, ..p.clone() },
        })
        .collect();
    if let (FxKind::Builtin { params: from, .. }, FxKind::Builtin { params: to, .. }) = (&fx[at].kind, &mut own.kind) {
        let prefix = format!("pad{}_", index + 1);
        to.extend(from.iter().filter(|(k, _)| k.starts_with(&prefix)).map(|(k, v)| (k.clone(), *v)));
    }
    let mut track = Track::new(pad.name.clone());
    track.props.midi_in = Some(MidiIn { track: Some(kit_track), ..MidiIn::default() });
    track.props.fx = vec![own];
    track.props.drum_map = Some(KIT_MAP.to_string());
    let id = track.id;
    let slot = match t.project().slot_of(kit_track) {
        Some(slot) => TrackSlot { index: slot.index + 1, ..slot },
        None => crate::actions::new_track_slot(t),
    };
    t.apply(Op::InsertTrack { slot, track })?;
    change_pad(t, a, |p| {
        p.out = Some(id);
        Ok(())
    })
}
