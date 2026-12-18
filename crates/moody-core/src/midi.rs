//! MIDI in the core (I-1): instrument tracks, empty MIDI items for the Draw tool, and the
//! note edits the editors are built on. A note is named by its item and its place in the
//! item's notes (`Clip::notes`, kept in order); each action selects the notes it leaves,
//! by their new places, in `Selection::notes`, so that the next edit goes on from there.
//! Copied and cut notes are kept by the session (`Txn::note_clip`), counted from the first
//! one's start, so that they can be pasted into any item.
//!
//! Positions in the note actions are in beats from the item's start (the clip is counted
//! from there, `fit`), rounded to whole ticks (`PPQ`).

use crate::Error;
use crate::actions::{ActionDef, GLOBAL, TIMELINE, edit, new_track_slot};
use crate::args::{Args, Param};
use crate::session::{Session, Txn};
use moody_model::{
    Clip, Content, FxKind, FxSlot, Item, ItemId, Key, KeyChange, Midi, MidiIn, Note, Op, PPQ, PluginFormat, Project, Scale,
    TempoMap, Track, TrackId, TrackSlot,
};
use std::collections::{BTreeMap, BTreeSet};

/// The shortest note a resize leaves, ticks: a 64th.
const MIN_NOTE: i64 = PPQ / 16;

pub(crate) fn actions() -> Vec<ActionDef> {
    const INSTRUMENT: &[Param] = &[
        Param::text(
            "kind",
            "The instrument plug-in, \"clap:<id>\" or \"vst3:<class id>\"; empty for a track that only records MIDI",
            None,
        ),
        Param::text("name", "Name; empty names it after the instrument", Some("")),
    ];
    const MIDI_IN: &[Param] = &[
        Param::text("port", "The MIDI input port by name; empty for every port", Some("")),
        Param::num("channel", "The channel, 1 to 16; 0 for every channel", Some(0.0)),
    ];
    const ADD_ITEM: &[Param] = &[
        Param::text("track", "A track's id; empty is the first selected track", Some("")),
        Param::num("start", "Where it starts, seconds", None),
        Param::num("len", "How long it is, seconds; 0 is one bar", Some(0.0)),
    ];
    const ITEM: Param =
        Param::text("item", "A MIDI item's id; empty is the item of the selected notes, or the selected MIDI item", Some(""));
    const NOTES: Param = Param::text(
        "notes",
        "Which notes, by their places in the item counted from 0, by commas; empty is the selected notes; \"all\"",
        Some(""),
    );
    const ADD: &[Param] = &[
        ITEM,
        Param::num("beat", "Where it starts, beats from the item's start", None),
        Param::num("pitch", "0 to 127; 60 is middle C", None),
        Param::num("beats", "How long it is, beats", Some(1.0)),
        Param::num("velocity", "1 to 127", Some(100.0)),
        Param::num("channel", "1 to 16", Some(1.0)),
    ];
    const WHICH: &[Param] = &[ITEM, NOTES];
    const MOVE: &[Param] = &[
        ITEM,
        NOTES,
        Param::num("beats", "How far, beats; negative is earlier", Some(0.0)),
        Param::num("pitch", "Semitones; negative is lower. With rows: how many rows up", Some(0.0)),
        Param::text("rows", "The rows of a drum grid, as pitches by commas from the top one down; empty is semitones", Some("")),
    ];
    const RESIZE: &[Param] = &[
        ITEM,
        NOTES,
        Param::num("start", "Beats to move their starts; negative lengthens", Some(0.0)),
        Param::num("end", "Beats to move their ends; positive lengthens", Some(0.0)),
    ];
    const VELOCITY: &[Param] = &[
        ITEM,
        NOTES,
        Param::num("velocity", "1 to 127; 0 keeps each note's own and only adds `by`", Some(0.0)),
        Param::num("by", "Added to each velocity", Some(0.0)),
    ];
    // What the palette asks comes first: it starts in the first field.
    const BY: &[Param] = &[Param::num("by", "Added to each velocity; negative lowers", None), ITEM, NOTES];
    const LEVEL: &[Param] =
        &[Param::num("amount", "How far toward their mean, percent: 100 makes them all alike", Some(100.0)), ITEM, NOTES];
    const TILT: &[Param] = &[
        Param::num(
            "by",
            "Added to the last note and taken from the first, evenly between by when they start; negative tilts down",
            None,
        ),
        ITEM,
        NOTES,
    ];
    const STRETCH: &[Param] = &[
        Param::num("factor", "2 is twice as long, 0.5 half", None),
        Param::num(
            "anchor",
            "The beat that stays in place, from the item's start; absent is the first note's start",
            Some(f64::NAN),
        ),
        ITEM,
        NOTES,
    ];
    // What the palette asks comes first.
    const STRUM: &[Param] = &[
        Param::num(
            "by",
            "Beats added to each chord's strum: positive plays it from low to high, negative from high to low",
            None,
        ),
        ITEM,
        NOTES,
        Param::flag("ends", "Strums the notes' ends, the starts staying", Some(false)),
    ];
    const QUANTIZE: &[Param] = &[
        ITEM,
        NOTES,
        Param::num("grid", "The grid, beats: 1 a quarter note, 0.5 an eighth, 1/3 an eighth triplet", Some(0.25)),
        Param::num("strength", "How far toward the grid, percent", Some(100.0)),
        Param::flag("ends", "Their ends too, keeping at least one grid step", Some(false)),
    ];
    const TRANSPOSE: &[Param] = &[ITEM, NOTES, Param::num("semitones", "Negative is lower", None)];
    // What the palette asks comes first.
    const CHANNEL: &[Param] = &[Param::num("channel", "1 to 16", None), ITEM, NOTES];
    const COPY: &[Param] = &[
        ITEM,
        NOTES,
        Param::num("beats", "How far from the notes, beats; negative is earlier", Some(0.0)),
        Param::num("pitch", "Semitones from the notes; negative is lower", Some(0.0)),
    ];
    const SPLIT: &[Param] =
        &[ITEM, NOTES, Param::num("beat", "Where to cut, beats from the item's start; absent is the cursor", Some(f64::NAN))];
    const PASTE: &[Param] = &[
        ITEM,
        Param::num("beat", "Where the first note goes, beats from the item's start; absent is the cursor", Some(f64::NAN)),
    ];
    const ADD_MANY: &[Param] = &[
        ITEM,
        Param::text("beats", "Where they start, beats from the item's start, by commas", None),
        Param::num("pitch", "0 to 127; 60 is middle C", None),
        Param::num("len", "How long each is, beats", Some(0.25)),
        Param::num("velocity", "1 to 127", Some(100.0)),
        Param::num("channel", "1 to 16", Some(1.0)),
    ];
    const STEP: &[Param] = &[
        ITEM,
        NOTES,
        Param::num("beat", "Where the step starts, beats from the item's start", Some(0.0)),
        Param::num("beats", "How long the step is, beats", Some(0.25)),
        Param::text("pitches", "The notes of the step, 0 to 127 by commas: one, or a chord", Some("")),
        Param::text("velocities", "Their velocities, 1 to 127 by commas, in the same order; one more is the last's", Some("100")),
        Param::num("channel", "1 to 16", Some(1.0)),
        Param::num("tie", "Instead of notes: beats to lengthen the selected notes by (the last step's, tied)", Some(0.0)),
    ];
    const DRUM_MAP: &[Param] = &[
        Param::text(
            "map",
            "The drum map by name (\"General MIDI\" is built in); empty edits the tracks' MIDI in a piano roll",
            Some(""),
        ),
        Param::text("track", "A track's id; empty is the selected tracks", Some("")),
    ];
    const PADS: &[Param] = &[
        Param::text("track", "A track's id; empty is the selected tracks", Some("")),
        Param::text("layout", "strip, octaves, fourths or chords; empty keeps it", Some("")),
        Param::num("octave", "The octave of the lowest pad's root, 0 to 7 (C4 is middle C); absent keeps it", Some(f64::NAN)),
        Param::num("octave_by", "Octaves to move the pads up (or down, negative)", Some(0.0)),
        Param::text("held", "What a held finger does: sustain, repeat or arpeggio; empty keeps it", Some("")),
        Param::text("moves", "What a held finger moved up sends: off, mod_wheel, brightness or bend; empty keeps it", Some("")),
    ];
    const KEY: &[Param] = &[
        Param::text("root", "The root: \"A\", \"F#\", \"Bb\"; \"none\" takes away the key in force at the bar", None),
        Param::text(
            "scale",
            "Major, Minor, Dorian, Phrygian, Lydian, Mixolydian, Locrian, Harmonic minor, Melodic minor, Major pentatonic, \
             Minor pentatonic or Blues; empty keeps the scale in force (Major when there is none)",
            Some(""),
        ),
        Param::num("at_bar", "The bar it holds from, counted from 1; 0 is the bar of the cursor", Some(0.0)),
    ];
    const KEY_AT: &[Param] =
        &[Param::num("at_bar", "The bar of the key change, counted from 1; 0 is the bar of the cursor", Some(0.0))];
    const KEY_MOVE: &[Param] = &[
        Param::num("from_bar", "The bar the key change is at, counted from 1", None),
        Param::num("to_bar", "The bar it goes to, counted from 1", None),
    ];
    vec![
        edit("track.add_instrument", "Add instrument track", GLOBAL, INSTRUMENT, always, add_instrument),
        edit("track.set_midi_input", "Set the MIDI tracks hear", GLOBAL, MIDI_IN, crate::actions::has_tracks, set_midi_input),
        edit("item.add_midi", "Add an empty MIDI item", TIMELINE, ADD_ITEM, always, add_item),
        edit("note.add", "Add a note", TIMELINE, ADD, always, add_note),
        edit("note.select", "Select notes", TIMELINE, WHICH, always, |t, a| {
            let (id, notes) = target(t, a)?;
            select(t, id, notes);
            Ok(())
        }),
        edit("note.delete", "Delete notes", TIMELINE, WHICH, has_notes, |t, a| {
            change(t, a, |_, clip, chosen| {
                remove(clip, chosen);
                Ok(Vec::new())
            })
        }),
        edit("note.cut", "Cut notes", TIMELINE, WHICH, has_notes, |t, a| {
            let mut taken = Vec::new();
            change(t, a, |_, clip, chosen| {
                taken = chosen.iter().filter_map(|n| clip.notes.get(*n).copied()).collect();
                remove(clip, chosen);
                Ok(Vec::new())
            })?;
            keep(t, taken);
            Ok(())
        }),
        edit("note.copy", "Copy notes", TIMELINE, WHICH, has_notes, |t, a| {
            let (id, chosen) = target(t, a)?;
            let midi = t.project().item(id).and_then(|p| p.item.midi().cloned()).expect("the target is MIDI");
            let taken: Vec<Note> = chosen.iter().filter_map(|n| midi.clip.notes.get(*n).copied()).collect();
            if taken.is_empty() {
                return Err(Error::Refused("no notes are selected".into()));
            }
            keep(t, taken);
            Ok(())
        }),
        edit("note.paste", "Paste notes", TIMELINE, PASTE, has_note_clip, paste),
        edit("note.duplicate", "Duplicate notes", TIMELINE, WHICH, has_notes, |t, a| {
            change_in(t, a, Some("copies"), |_, clip, chosen| {
                let notes: Vec<Note> = chosen.iter().filter_map(|n| clip.notes.get(*n).copied()).collect();
                let from = notes.iter().map(|n| n.at).min().unwrap_or(0);
                // As items are duplicated: by the length of the selection, so the copies follow on.
                let by = notes.iter().map(Note::end).max().unwrap_or(0) - from;
                let copies: Vec<Note> = notes.iter().map(|n| Note { at: n.at + by, ..*n }).collect();
                clip.notes.extend(copies.iter().copied());
                Ok(copies)
            })
        }),
        edit("note.glue", "Glue notes", TIMELINE, WHICH, has_notes, |t, a| {
            change(t, a, |_, clip, chosen| {
                // The chosen notes of each pitch and channel, earliest first as the clip keeps them.
                let mut keys: BTreeMap<(u8, u8), Vec<usize>> = BTreeMap::new();
                for &n in chosen {
                    if let Some(note) = clip.notes.get(n) {
                        keys.entry((note.pitch, note.ch)).or_default().push(n);
                    }
                }
                if keys.values().all(|places| places.len() < 2) {
                    return Err(Error::Refused("select two or more notes of one pitch to glue".into()));
                }
                let (mut left, mut gone) = (Vec::new(), BTreeSet::new());
                for places in keys.values() {
                    let end = places.iter().map(|n| clip.notes[*n].end()).max().expect("it has a note");
                    let first = &mut clip.notes[places[0]];
                    first.len = end - first.at;
                    left.push(*first);
                    gone.extend(places[1..].iter().copied());
                }
                remove(clip, &gone);
                Ok(left)
            })
        }),
        edit("note.toggle_mute", "Mute or unmute notes", TIMELINE, WHICH, has_notes, |t, a| {
            change(t, a, |_, clip, chosen| {
                // As items: all muted unmutes, else all are muted.
                let on = !chosen.iter().filter_map(|n| clip.notes.get(*n)).all(|n| n.mute);
                edit_notes(clip, chosen, |n| Ok(Note { mute: on, ..n }))
            })
        }),
        edit("note.move", "Move notes", TIMELINE, MOVE, has_notes, |t, a| {
            let (by, up) = (ticks(a.num("beats")), whole(a.num("pitch"), "pitch")?);
            // A drum grid's rows are in the order of its map, not of their pitches.
            let rows: Vec<i64> = a.text("rows").split(',').filter_map(|p| p.trim().parse().ok()).collect();
            change(t, a, |_, clip, chosen| {
                edit_notes(clip, chosen, |n| {
                    let pitch = match rows.iter().position(|p| *p == n.pitch as i64) {
                        Some(row) => {
                            let to = usize::try_from(row as i64 - up).ok().and_then(|to| rows.get(to));
                            *to.ok_or_else(|| Error::Refused("that would take a hit past the top or bottom row".into()))?
                        }
                        None if !rows.is_empty() && up != 0 => {
                            return Err(Error::Refused(format!("pitch {} has no row to move from", n.pitch)));
                        }
                        None => n.pitch as i64 + up,
                    };
                    if !(0..=127).contains(&pitch) {
                        return Err(Error::Refused("that would take a note past the highest or lowest pitch".into()));
                    }
                    Ok(Note { at: n.at + by, pitch: pitch as u8, ..n })
                })
            })
        }),
        edit("note.resize", "Resize notes", TIMELINE, RESIZE, has_notes, |t, a| {
            let (ds, de) = (ticks(a.num("start")), ticks(a.num("end")));
            change(t, a, |_, clip, chosen| {
                edit_notes(clip, chosen, |n| {
                    let end = (n.end() + de).max(n.at + MIN_NOTE);
                    let at = (n.at + ds).min(end - MIN_NOTE);
                    Ok(Note { at, len: end - at, ..n })
                })
            })
        }),
        edit("note.set_velocity", "Set note velocity", TIMELINE, VELOCITY, has_notes, |t, a| {
            let (to, by) = (whole(a.num("velocity"), "velocity")?, whole(a.num("by"), "velocity")?);
            if !(0..=127).contains(&to) {
                return Err(Error::Refused("a velocity is 1 to 127".into()));
            }
            change(t, a, |_, clip, chosen| {
                edit_notes(clip, chosen, |n| {
                    let base = if to == 0 { n.vel as i64 } else { to };
                    Ok(Note { vel: (base + by).clamp(1, 127) as u8, ..n })
                })
            })
        }),
        edit("note.adjust_velocity", "Raise or lower note velocities", TIMELINE, BY, has_notes, |t, a| {
            let by = whole(a.num("by"), "velocity")?;
            change(t, a, |_, clip, chosen| {
                edit_notes(clip, chosen, |n| Ok(Note { vel: velocity(n.vel as f64 + by as f64), ..n }))
            })
        }),
        edit("note.level_velocity", "Level note velocities", TIMELINE, LEVEL, has_notes, |t, a| {
            let amount = a.num("amount");
            if !(0.0..=100.0).contains(&amount) {
                return Err(Error::Refused("the amount is 0 to 100 percent".into()));
            }
            change(t, a, |_, clip, chosen| {
                let all: Vec<f64> = chosen.iter().filter_map(|n| clip.notes.get(*n)).map(|n| n.vel as f64).collect();
                let mean = all.iter().sum::<f64>() / all.len().max(1) as f64;
                edit_notes(clip, chosen, |n| {
                    Ok(Note { vel: velocity(n.vel as f64 + (mean - n.vel as f64) * amount / 100.0), ..n })
                })
            })
        }),
        edit("note.tilt_velocity", "Tilt note velocities", TIMELINE, TILT, has_notes, |t, a| {
            let by = a.num("by");
            if !(-126.0..=126.0).contains(&by) {
                return Err(Error::Refused("a tilt is by at most 126 either way".into()));
            }
            change(t, a, |_, clip, chosen| {
                let starts = || chosen.iter().filter_map(|n| clip.notes.get(*n)).map(|n| n.at);
                let (first, last) = (starts().min().unwrap_or(0), starts().max().unwrap_or(0));
                if first == last {
                    return Err(Error::Refused(
                        "the selected notes start together: there is no first and last to tilt between".into(),
                    ));
                }
                // The middle of the time between them stays: −by at the first, +by at the last.
                let lean = |at: i64| 2.0 * (at - first) as f64 / (last - first) as f64 - 1.0;
                edit_notes(clip, chosen, |n| Ok(Note { vel: velocity(n.vel as f64 + by * lean(n.at)), ..n }))
            })
        }),
        edit("note.stretch", "Stretch notes", TIMELINE, STRETCH, has_notes, |t, a| {
            let (factor, anchor) = (a.num("factor"), a.num("anchor"));
            if !(factor > 0.0 && factor <= 64.0) {
                return Err(Error::Refused("a stretch is by more than 0 and at most 64: 2 is twice as long".into()));
            }
            change(t, a, |first, clip, chosen| {
                let start = chosen.iter().filter_map(|n| clip.notes.get(*n)).map(|n| n.at).min().unwrap_or(0);
                let anchor = if anchor.is_nan() { start } else { first.round() as i64 + ticks(anchor) };
                // Starts and ends are scaled, so notes that touched still touch.
                let scaled = |tick: i64| anchor + ((tick - anchor) as f64 * factor).round() as i64;
                edit_notes(clip, chosen, |n| {
                    let at = scaled(n.at);
                    Ok(Note { at, len: (scaled(n.end()) - at).max(1), ..n })
                })
            })
        }),
        edit("note.strum", "Strum notes", TIMELINE, STRUM, has_notes, |t, a| {
            let (by, ends) = (a.num("by"), a.flag("ends"));
            if by.is_nan() || by.abs() > 16.0 {
                return Err(Error::Refused("a strum is at most 16 beats either way".into()));
            }
            change(t, a, |_, clip, chosen| strum(clip, chosen, ticks(by), ends))
        }),
        edit("note.quantize", "Quantize notes", TIMELINE, QUANTIZE, has_notes, |t, a| {
            let (grid, strength, ends) = (a.num("grid"), a.num("strength"), a.flag("ends"));
            if !(grid > 0.0 && grid <= 16.0) {
                return Err(Error::Refused("a grid is more than 0 and at most 16 beats".into()));
            }
            if !(0.0..=100.0).contains(&strength) {
                return Err(Error::Refused("the strength is 0 to 100 percent".into()));
            }
            let (grid, strength) = (grid * PPQ as f64, strength / 100.0);
            change(t, a, |first, clip, chosen| edit_notes(clip, chosen, |n| Ok(quantize(n, first, grid, strength, ends))))
        }),
        edit("note.transpose", "Transpose notes", TIMELINE, TRANSPOSE, has_notes, |t, a| {
            let up = whole(a.num("semitones"), "semitones")?;
            change(t, a, |_, clip, chosen| {
                edit_notes(clip, chosen, |n| {
                    let pitch = n.pitch as i64 + up;
                    if !(0..=127).contains(&pitch) {
                        return Err(Error::Refused("that would take a note past the highest or lowest pitch".into()));
                    }
                    Ok(Note { pitch: pitch as u8, ..n })
                })
            })
        }),
        edit("note.set_channel", "Set the channel of notes", TIMELINE, CHANNEL, has_notes, |t, a| {
            let ch = whole(a.num("channel"), "channel")?;
            if !(1..=16).contains(&ch) {
                return Err(Error::Refused("a channel is 1 to 16".into()));
            }
            change(t, a, |_, clip, chosen| edit_notes(clip, chosen, |n| Ok(Note { ch: (ch - 1) as u8, ..n })))
        }),
        edit("note.duplicate_to", "Duplicate notes", TIMELINE, COPY, has_notes, |t, a| {
            let (by, up) = (ticks(a.num("beats")), whole(a.num("pitch"), "pitch")?);
            change(t, a, |_, clip, chosen| {
                let mut copies = Vec::new();
                for n in chosen.iter().filter_map(|n| clip.notes.get(*n)) {
                    let pitch = n.pitch as i64 + up;
                    if !(0..=127).contains(&pitch) {
                        return Err(Error::Refused("that would take a note past the highest or lowest pitch".into()));
                    }
                    copies.push(Note { at: n.at + by, pitch: pitch as u8, ..*n });
                }
                clip.notes.extend(copies.iter().copied());
                Ok(copies)
            })
        }),
        edit("note.split", "Split notes", TIMELINE, SPLIT, has_notes, |t, a| {
            let beat = a.num("beat");
            let at_cursor = if beat.is_nan() { Some(cursor_tick(t, a)?) } else { None };
            change(t, a, |first, clip, chosen| {
                let cut = at_cursor.unwrap_or_else(|| first.round() as i64 + ticks(beat));
                let mut pieces = Vec::new();
                for &n in chosen {
                    let Some(note) = clip.notes.get(n).copied().filter(|n| n.at < cut && cut < n.end()) else { continue };
                    clip.notes[n] = Note { len: cut - note.at, ..note };
                    pieces.extend([clip.notes[n], Note { at: cut, len: note.end() - cut, ..note }]);
                }
                if pieces.is_empty() {
                    return Err(Error::Refused("no selected note is held across that place".into()));
                }
                clip.notes.extend(pieces.iter().skip(1).step_by(2).copied());
                Ok(pieces)
            })
        }),
        edit("note.add_many", "Add notes", TIMELINE, ADD_MANY, always, add_notes),
        edit("note.step", "Write a step", TIMELINE, STEP, always, step),
        // Always: the Editor names the track of the item it shows, selected or not.
        edit("track.set_drum_map", "Set the drum map", GLOBAL, DRUM_MAP, always, set_drum_map),
        edit("track.set_pads", "Set the trackpad's notes", GLOBAL, PADS, always, set_pads),
        edit("key.set", "Set the key", GLOBAL, KEY, always, set_key),
        edit("key.remove", "Remove key change", GLOBAL, KEY_AT, has_keys, |t, a| {
            let bar = crate::actions::bar_arg(t, a)?;
            edit_keys(t, |keys| match keys.iter().position(|c| c.bar == bar) {
                Some(n) => {
                    keys.remove(n);
                    Ok(())
                }
                None => Err(Error::Refused(format!("no key starts at bar {}", bar + 1))),
            })
        }),
        edit("key.move", "Move key change", GLOBAL, KEY_MOVE, has_keys, |t, a| {
            let bar = |name: &str| match a.num(name) {
                n if n >= 1.0 && n.fract() == 0.0 && n <= u32::MAX as f64 => Ok(n as u32 - 1),
                _ => Err(Error::Refused("bars are counted in whole numbers from 1".into())),
            };
            let (from, to) = (bar("from_bar")?, bar("to_bar")?);
            edit_keys(t, |keys| {
                let Some(n) = keys.iter().position(|c| c.bar == from) else {
                    return Err(Error::Refused(format!("no key starts at bar {}", from + 1)));
                };
                // One bar holds one change: moving onto another would swallow it.
                if from != to && keys.iter().any(|c| c.bar == to) {
                    return Err(Error::Refused(format!("there is already a key change at bar {}", to + 1)));
                }
                let key = keys.remove(n).key;
                moody_model::set_key(keys, to, key);
                Ok(())
            })
        }),
    ]
}

/// The other names of the MIDI actions (see `ActionDef::also`).
pub(crate) const ALSO: &[(&str, &str)] = &[
    (
        "track.add_instrument",
        "synth, instrument, midi track, new track, software instrument, vsti, keys, drums, drum machine, sampler, piano, grand piano",
    ),
    ("track.set_midi_input", "midi input, keyboard, controller, channel, midi port"),
    ("item.add_midi", "new midi item, empty item, pattern, part, region, clip"),
    ("note.add", "draw note, insert note, midi"),
    ("note.delete", "remove notes, erase notes, midi"),
    ("note.move", "drag notes, shift notes, nudge notes, midi"),
    ("note.resize", "note length, lengthen, shorten, legato, midi"),
    ("note.set_velocity", "dynamics, loudness, accent, midi"),
    ("note.adjust_velocity", "louder, softer, quieter, dynamics, accent, midi"),
    ("note.level_velocity", "even out, flatten, same velocity, compress dynamics, average, midi"),
    ("note.tilt_velocity", "crescendo, diminuendo, ramp, slope, fade notes, dynamics, midi"),
    ("note.stretch", "scale notes, double time, half time, lengthen, shorten, compress, expand, midi"),
    ("note.strum", "strum chord, arpeggiate, roll, spread chord, down strum, up strum, guitar, midi"),
    ("note.quantize", "snap notes, timing, fix timing, groove, grid, midi"),
    ("note.transpose", "pitch, octave, key, semitone, midi"),
    ("note.set_channel", "midi channel, move to channel, voice, part, midi"),
    ("note.select", "pick notes, midi"),
    ("note.duplicate_to", "copy notes to, clone notes, alt drag, midi"),
    ("note.split", "slice notes, cut notes in two, midi"),
    ("note.cut", "clipboard, remove notes, midi"),
    ("note.copy", "clipboard, midi"),
    ("note.paste", "clipboard, insert notes, midi"),
    ("note.duplicate", "repeat notes, clone notes, copy after, midi"),
    ("note.glue", "join notes, merge notes, tie, legato, midi"),
    ("note.toggle_mute", "silence notes, disable notes, ghost notes, midi"),
    ("note.add_many", "draw notes, paint hits, drum pattern, step, midi"),
    ("note.step", "step input, step entry, step record, write notes one at a time, chord, tie, rest, midi"),
    ("track.set_drum_map", "drum grid, drum editor, kit, piano roll, note names, gm drums, midi"),
    ("track.set_pads", "trackpad notes, pads, strip, chords, fourths, octave, arpeggio, repeat, mod wheel, bend, figure"),
    ("key.set", "scale, mode, tonality, key signature, key change, modulation, minor, major, lydian, dorian, piano roll, midi"),
    ("key.remove", "delete key change, scale, modulation"),
    ("key.move", "drag key change, scale, modulation, shift bar"),
];

fn always(_: &Session) -> bool {
    true
}

fn has_notes(s: &Session) -> bool {
    !s.view().selection.notes.is_empty() || selected_midi(s.project(), &s.view().selection.items).is_some()
}

fn has_note_clip(s: &Session) -> bool {
    s.note_clip().is_some()
}

/// The one selected item that is MIDI, if there is exactly one.
fn selected_midi(project: &Project, items: &BTreeSet<ItemId>) -> Option<ItemId> {
    let mut midi = items.iter().filter(|id| project.item(**id).is_some_and(|p| p.item.is_midi()));
    match (midi.next(), midi.next()) {
        (Some(id), None) => Some(*id),
        _ => None,
    }
}

/// A velocity worked out as a number, as a note holds it: whole, 1 to 127.
fn velocity(v: f64) -> u8 {
    v.round().clamp(1.0, 127.0) as u8
}

/// Beats as whole ticks.
fn ticks(beats: f64) -> i64 {
    (beats * PPQ as f64).round() as i64
}

fn whole(n: f64, what: &str) -> Result<i64, Error> {
    if n.fract() != 0.0 || n.abs() > 1e6 {
        return Err(Error::Refused(format!("the {what} is a whole number")));
    }
    Ok(n as i64)
}

/// The edits that count every MIDI item `ops` changed from its own start again, so that a
/// move afterwards keeps its notes on their beats (`Midi::rebased`). What is heard does
/// not change.
pub(crate) fn rebase(project: &Project, ops: &[Op]) -> Vec<Op> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for op in ops {
        let id = match op {
            Op::SetItem(item) | Op::InsertItem { item, .. } if item.is_midi() => item.id,
            _ => continue,
        };
        if !seen.insert(id) {
            continue;
        }
        let Some(placed) = project.item(id) else { continue };
        let Some(midi) = placed.item.midi() else { continue };
        let tempo = project.props.tempo.clone();
        if !midi.based(placed.item.start, &tempo) {
            let rebased = midi.rebased(placed.item.start, &tempo);
            out.push(Op::SetItem(Item { content: Content::Midi(rebased), ..placed.item.clone() }));
        }
    }
    out
}

/// Makes `whole`, about to take in `next` right after it (glue), hold the notes of both:
/// its own that start before its end, and those of `next` that start from its start on,
/// moved into its count. A split glued again is whole: a note it cut sounds to its end.
pub(crate) fn join(tempo: &TempoMap, whole: &mut Item, next: &Item) {
    let (start, end) = (whole.start, whole.end());
    let (Content::Midi(a), Content::Midi(b)) = (&mut whole.content, &next.content) else { return };
    let (_, a_end) = a.window(start, end, tempo);
    let (b_from, _) = b.window(next.start, next.end(), tempo);
    let shift = ((b.origin_beat(next.start, tempo) - a.origin_beat(start, tempo)) * PPQ as f64).round() as i64;
    let mut clip = Clip::new(
        a.clip.notes.iter().filter(|n| (n.at as f64) < a_end - 1e-6).copied().collect(),
        a.clip.controls.iter().filter(|c| (c.at as f64) < a_end - 1e-6).copied().collect(),
    );
    clip.notes.extend(b.clip.notes.iter().filter(|n| n.at as f64 >= b_from - 1e-6).map(|n| Note { at: n.at + shift, ..*n }));
    clip.controls.extend(
        b.clip.controls.iter().filter(|c| c.at as f64 >= b_from - 1e-6).map(|c| moody_model::Control { at: c.at + shift, ..*c }),
    );
    clip.sort();
    a.clip = std::sync::Arc::new(clip);
}

/// A refusal when every one of `items` is MIDI, for what MIDI items do not have.
pub(crate) fn refuse_all_midi<'a>(items: impl IntoIterator<Item = &'a Item>, why: &str) -> Result<(), Error> {
    let mut items = items.into_iter().peekable();
    if items.peek().is_some() && items.all(Item::is_midi) {
        return Err(Error::Refused(why.into()));
    }
    Ok(())
}

pub(crate) const NO_FADES: &str = "MIDI items have no fades: their notes' velocities say how loud they play";
pub(crate) const ALWAYS_MUSICAL: &str = "MIDI items always follow the tempo";

/// Adds a track that plays MIDI through an instrument: the plug-in in its chain, hearing
/// every MIDI port and channel, selected. With no instrument it records MIDI and is silent.
fn add_instrument(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let kind = a.text("kind").trim();
    // A Modular that plays itself, and a second it plays, hearing its MIDI out.
    if kind == crate::board::MODULAR_SEQUENCER {
        let board = |patch: moody_model::board::Board| FxSlot {
            board: Some(Box::new(patch)),
            ..FxSlot::new(FxKind::builtin(moody_model::board::BOARD))
        };
        let mut sequencer = Track::new("Sequencer");
        sequencer.props.midi_in = Some(MidiIn::default());
        sequencer.props.fx = vec![board(crate::board::sequencer_patch())];
        let mut played = Track::new("Bass");
        played.props.midi_in = Some(MidiIn { track: Some(sequencer.id), ..MidiIn::default() });
        played.props.fx = vec![board(crate::board::modular_patch())];
        let slot = new_track_slot(t);
        let (first, second) = (sequencer.id, played.id);
        t.apply(Op::InsertTrack { slot, track: sequencer })?;
        t.apply(Op::InsertTrack { slot: TrackSlot { index: slot.index + 1, ..slot }, track: played })?;
        t.view.selection.tracks = [first, second].into();
        return Ok(());
    }
    // Moody's own Drum machine, with the Moody kit or another ("drums:boom"); its pads are
    // its drum map.
    let kit = match kind.split_once(':') {
        Some((crate::drums::DRUMS, name)) => {
            Some(moody_dsp::fx::drums::Kit::of(name).ok_or_else(|| Error::Refused(format!("there is no kit \"{name}\"")))?)
        }
        _ => (kind == crate::drums::DRUMS).then_some(moody_dsp::fx::drums::Kit::Moody),
    };
    if kit.is_some() || kind == crate::drums::SAMPLER || kind == crate::drums::PIANO {
        let drums = kit.is_some();
        let mut track = Track::new(match a.text("name").trim() {
            "" if drums => "Drums",
            "" if kind == crate::drums::PIANO => "Piano",
            "" => "Sampler",
            name => name,
        });
        track.props.midi_in = Some(MidiIn::default());
        if drums {
            track.props.fx = vec![crate::drums::drum_machine_with(kit.unwrap_or(moody_dsp::fx::drums::Kit::Moody))];
            track.props.drum_map = Some(crate::drums::KIT_MAP.to_string());
        } else {
            track.props.fx = vec![FxSlot::new(FxKind::builtin(kind))];
        }
        let slot = new_track_slot(t);
        t.view.selection.tracks = [track.id].into();
        return t.apply(Op::InsertTrack { slot, track });
    }
    // Moody's own Modular is a pedal board that takes notes, started from a patch.
    if kind == crate::board::MODULAR {
        let mut track = Track::new(match a.text("name").trim() {
            "" => "Modular",
            name => name,
        });
        track.props.midi_in = Some(MidiIn::default());
        let board = Some(Box::new(crate::board::modular_patch()));
        track.props.fx = vec![FxSlot { board, ..FxSlot::new(FxKind::builtin(moody_model::board::BOARD)) }];
        let slot = new_track_slot(t);
        t.view.selection.tracks = [track.id].into();
        return t.apply(Op::InsertTrack { slot, track });
    }
    let fx = match kind {
        "" => None,
        kind => Some(instrument(t, kind)?),
    };
    let name = match (a.text("name").trim(), &fx) {
        ("", Some(fx)) => fx.name().to_string(),
        ("", None) => format!("MIDI {}", t.project().tracks_flat().len() + 1),
        (name, _) => name.to_string(),
    };
    let mut track = Track::new(name);
    track.props.midi_in = Some(MidiIn::default());
    track.props.drum_map = fx.as_ref().filter(|fx| plays_drums(t, fx)).map(|_| GENERAL_MIDI.to_string());
    track.props.fx = fx.into_iter().map(FxSlot::new).collect();
    let slot = new_track_slot(t);
    t.view.selection.tracks = [track.id].into();
    t.apply(Op::InsertTrack { slot, track })
}

/// The built-in drum map's name, as a track names it.
pub(crate) const GENERAL_MIDI: &str = "General MIDI";

/// Whether the plug-in says it plays drums (`InstalledPlugin::drums`).
pub(crate) fn plays_drums(t: &Txn, kind: &FxKind) -> bool {
    matches!(kind, FxKind::Plugin { format, id, .. }
        if t.installed.iter().any(|p| p.format == *format && p.id == *id && p.drums))
}

/// The installed instrument `kind` names.
pub(crate) fn instrument(t: &Txn, kind: &str) -> Result<FxKind, Error> {
    let found = kind
        .split_once(':')
        .and_then(|(format, id)| t.installed.iter().find(|p| p.format.prefix() == format && p.id == id && p.instrument));
    match found {
        Some(p) => Ok(FxKind::plugin(p.format, p.id.clone(), p.name.clone())),
        None => {
            let formats = [PluginFormat::Clap, PluginFormat::Vst3].map(|f| f.prefix()).join(":<id>\" or \"");
            Err(Error::Refused(format!("no installed instrument is called \"{kind}\" (\"{formats}:<id>\")")))
        }
    }
}

fn set_midi_input(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let channel = a.num("channel");
    if channel.fract() != 0.0 || !(0.0..=16.0).contains(&channel) {
        return Err(Error::Refused("a MIDI channel is 1 to 16, or 0 for every channel".into()));
    }
    let port = Some(a.text("port").trim()).filter(|p| !p.is_empty()).map(String::from);
    // Another track's MIDI out, named as `track:<id>`.
    let from = match port.as_deref().and_then(|p| p.strip_prefix(moody_model::TRACK_PORT_PREFIX)) {
        Some(id) => {
            let id: TrackId = id.parse().map_err(|_| Error::Refused(format!("not a track: \"{id}\"")))?;
            let sends = t
                .project()
                .track(id)
                .is_some_and(|tr| tr.props.fx.iter().any(|f| f.board.as_ref().is_some_and(|b| b.sends_midi())));
            if !sends {
                return Err(Error::Refused("that track has no Modular with a MIDI out".into()));
            }
            if t.view.selection.tracks.contains(&id) {
                return Err(Error::Refused("a track does not hear its own MIDI out".into()));
            }
            Some(id)
        }
        None => None,
    };
    let port = if from.is_some() { None } else { port };
    let input = MidiIn { port, channel: (channel > 0.0).then(|| channel as u8 - 1), track: from };
    let tracks: Vec<TrackId> = t.view.selection.tracks.iter().copied().collect();
    for id in tracks {
        let Some(track) = t.project().track(id) else { continue };
        if track.is_click() {
            continue;
        }
        let mut props = track.props.clone();
        (props.midi_in, props.no_input) = (Some(input.clone()), false);
        if props != track.props {
            t.apply(Op::SetTrack { id, props })?;
        }
    }
    Ok(())
}

/// An empty MIDI item on a track, selected alone: what the Draw tool makes. It lands as a
/// recording does (R-5): beside what is there on the first lane, over it on the first lane
/// free there, and what played under it is cut and muted.
fn add_item(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let track = match a.text("track").trim() {
        "" => t.view.selection.tracks.iter().copied().find(|id| t.project().track(*id).is_some()),
        text => t.project().tracks_flat().into_iter().map(|(track, _)| track.id).find(|id| id.to_string() == text),
    };
    let Some(track) = track.and_then(|id| t.project().track(id)) else {
        return Err(Error::Refused("select the track to put the MIDI item on".into()));
    };
    if track.is_click() {
        return Err(Error::Refused("a click track holds clicks, not notes".into()));
    }
    let tempo = &t.project().props.tempo;
    let start = a.num("start").max(0.0);
    let len = match a.num("len") {
        len if len > 0.0 => len,
        _ => {
            tempo.bar_start_secs(tempo.bar_at_secs(start).floor() as u32 + 1)
                - tempo.bar_start_secs(tempo.bar_at_secs(start).floor() as u32)
        }
    };
    let item = Item::new_midi(Clip::default(), start, len.max(moody_model::MIN_ITEM_LEN));
    let track = track.id;
    t.view.selection.items = [item.id].into();
    t.view.selection.notes.clear();
    crate::takes::land(t, track, item)
}

/// The item an action names and the places of the notes it works on.
fn target(t: &Txn, a: &Args) -> Result<(ItemId, BTreeSet<usize>), Error> {
    let selection = &t.view.selection;
    let id = match a.text("item").trim() {
        "" => {
            let of_notes: BTreeSet<ItemId> = selection.notes.iter().map(|(id, _)| *id).collect();
            match of_notes.len() {
                1 => of_notes.into_iter().next(),
                0 => selected_midi(t.project(), &selection.items),
                _ => return Err(Error::Refused("the selected notes are in more than one item: name the item".into())),
            }
        }
        text => t.project().all_tracks().into_iter().flat_map(|tr| tr.items()).map(|i| i.id).find(|id| id.to_string() == text),
    };
    let Some(id) = id else { return Err(Error::Refused("select a MIDI item, or name one".into())) };
    let Some(midi) = t.project().item(id).and_then(|p| p.item.midi().cloned()) else {
        return Err(Error::Refused("that is not a MIDI item".into()));
    };
    let count = midi.clip.notes.len();
    let which = if a.has("notes") { a.text("notes").trim() } else { "" };
    let notes: BTreeSet<usize> = match which {
        "all" => (0..count).collect(),
        "" => selection.notes.iter().filter(|(i, _)| *i == id).map(|(_, n)| *n).collect(),
        text => {
            let mut out = BTreeSet::new();
            for word in text.split(',') {
                match word.trim().parse::<usize>() {
                    Ok(n) if n < count => out.insert(n),
                    _ => {
                        return Err(Error::Refused(format!(
                            "the item has {count} notes, counted from 0; not \"{}\"",
                            word.trim()
                        )));
                    }
                };
            }
            out
        }
    };
    Ok((id, notes))
}

/// The item an action names, with the tempo map it is on.
fn item_of(t: &Txn, a: &Args) -> Result<(Item, TempoMap), Error> {
    let (id, _) = target(t, a)?;
    let placed = t.project().item(id).expect("the target exists");
    Ok((placed.item.clone(), t.project().props.tempo.clone()))
}

/// The edit cursor as a tick of the item an action names.
fn cursor_tick(t: &Txn, a: &Args) -> Result<i64, Error> {
    let (item, tempo) = item_of(t, a)?;
    Ok(item.midi().expect("the target is MIDI").tick_at(item.start, t.view.cursor, &tempo).round() as i64)
}

/// Takes the notes at `places` out of the clip.
fn remove(clip: &mut Clip, places: &BTreeSet<usize>) {
    let mut at = 0;
    clip.notes.retain(|_| {
        at += 1;
        !places.contains(&(at - 1))
    });
}

/// Puts `notes` on the clipboard, counted from the first one's start, in place of what was
/// there: time that was copied too, so that a paste is of what was copied last.
fn keep(t: &mut Txn, mut notes: Vec<Note>) {
    let first = notes.iter().map(|n| n.at).min().unwrap_or(0);
    notes.iter_mut().for_each(|n| n.at -= first);
    *t.note_clip = Some(notes);
    *t.clipboard = None;
    *t.control_clip = None;
}

/// Puts the notes copied into an item, the first at a beat or at the cursor (where the
/// timeline pastes too), and selects them. Pitches, lengths and velocities are kept.
fn paste(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let Some(notes) = t.note_clip.clone() else { return Err(Error::Refused("there are no notes copied to paste".into())) };
    let (id, _) = target(t, a)?;
    let (mut item, tempo) = item_of(t, a)?;
    let (start, end, cursor, beat) = (item.start, item.end(), t.view.cursor, a.num("beat"));
    let Content::Midi(midi) = &mut item.content else { unreachable!("the target is MIDI") };
    let at = match beat.is_nan() {
        true => midi.tick_at(start, cursor, &tempo).round() as i64,
        false => midi.tick_at(start, start, &tempo).round() as i64 + ticks(beat),
    };
    // Before the item they would be hidden as soon as they were there; past its end it is
    // lengthened to hold them.
    if (at as f64) < midi.window(start, end, &tempo).0 - 1e-6 {
        return Err(Error::Refused("notes are pasted inside the item or after it: put the cursor there".into()));
    }
    let added: Vec<Note> = notes.iter().map(|n| Note { at: at + n.at, ..*n }).collect();
    let clip = midi.clip_mut();
    clip.notes.extend(added.iter().copied());
    clip.sort();
    make_room(t.project(), &mut item, &tempo, &added, "pasted notes")?;
    let clip = &item.midi().expect("the target is MIDI").clip;
    let mut places = Vec::new();
    for note in &added {
        if let Some(at) = clip.notes.iter().enumerate().position(|(i, n)| n == note && !places.contains(&i)) {
            places.push(at);
        }
    }
    t.apply(Op::SetItem(item))?;
    select(t, id, places);
    Ok(())
}

/// Selects `notes` of `id`, and nothing else among the notes.
fn select(t: &mut Txn, id: ItemId, notes: impl IntoIterator<Item = usize>) {
    t.view.selection.notes = notes.into_iter().map(|n| (id, n)).collect();
    t.view.selection.controls.clear();
}

/// Changes the notes chosen by the arguments of the item they name, in one step, and
/// selects what `edit` says it left (by the notes it returns, found again after sorting),
/// or the chosen notes as they were when it returns none. `edit` gets the item's first
/// tick (in its own count), the clip, and the places of the chosen notes.
fn change(
    t: &mut Txn,
    a: &Args,
    edit: impl FnOnce(f64, &mut Clip, &BTreeSet<usize>) -> Result<Vec<Note>, Error>,
) -> Result<(), Error> {
    change_in(t, a, None, edit)
}

/// Lengthens `item` to hold the notes `added` to it (`what` they are, for a refusal) when
/// they reach past its end: to the bar line at or after the last one's end, as an item is
/// made a bar long, or as far as the next item on its lane leaves room. Refused when one
/// would start past that: it would be hidden as soon as it was there.
fn make_room(project: &Project, item: &mut Item, tempo: &TempoMap, added: &[Note], what: &str) -> Result<(), Error> {
    let midi = item.midi().expect("the target is MIDI");
    let (last, end) = (added.iter().map(|n| n.at).max().unwrap_or(0), added.iter().map(Note::end).max().unwrap_or(0));
    if end as f64 <= midi.window(item.start, item.end(), tempo).1 + 1e-6 {
        return Ok(());
    }
    let wanted = tempo.bar_at_secs(midi.secs_of(item.start, end as f64, tempo));
    let bar = tempo.bar_start_secs((wanted - 1e-6).ceil().max(0.0) as u32);
    let lane = project.item(item.id).map(|p| p.lane.items.as_slice()).unwrap_or_default();
    let next = lane.iter().filter(|o| o.id != item.id && o.start > item.start).map(|o| o.start).min_by(f64::total_cmp);
    let room = next.map_or(bar, |next| bar.min(next)).max(item.end());
    if !Midi::starts_in(last, midi.window(item.start, room, tempo)) {
        return Err(Error::Refused(match next {
            Some(_) => format!("there is no room for the {what}: the next item on the track starts before they do"),
            None => format!("the {what} would start past the item's end"),
        }));
    }
    *item = item.trimmed(0.0, item.start, room);
    Ok(())
}

/// `change`; with `grow` (what the notes left are, for a refusal) the item is lengthened
/// to hold them (`make_room`).
fn change_in(
    t: &mut Txn,
    a: &Args,
    grow: Option<&str>,
    edit: impl FnOnce(f64, &mut Clip, &BTreeSet<usize>) -> Result<Vec<Note>, Error>,
) -> Result<(), Error> {
    let (id, chosen) = target(t, a)?;
    if chosen.is_empty() {
        return Err(Error::Refused("no notes are selected".into()));
    }
    let placed = t.project().item(id).expect("the target exists");
    let tempo = t.project().props.tempo.clone();
    let before = placed.item.clone();
    let mut item = before.clone();
    let Content::Midi(midi) = &mut item.content else { unreachable!("the target is MIDI") };
    let first = midi.tick_at(item.start, item.start, &tempo);
    let clip = midi.clip_mut();
    let kept: Vec<Note> = chosen.iter().filter_map(|n| clip.notes.get(*n).copied()).collect();
    let changed = edit(first, clip, &chosen)?;
    let leave = if changed.is_empty() { kept } else { changed };
    clip.sort();
    let mut places = Vec::new();
    for note in &leave {
        if let Some(at) = clip.notes.iter().enumerate().position(|(i, n)| n == note && !places.contains(&i)) {
            places.push(at);
        }
    }
    if let Some(what) = grow {
        make_room(t.project(), &mut item, &tempo, &leave, what)?;
    }
    let after = item.clone();
    if after != before {
        t.apply(Op::SetItem(after))?;
    }
    select(t, id, places);
    Ok(())
}

/// Applies `f` to each chosen note; returns the notes as they are now, to be selected.
fn edit_notes(clip: &mut Clip, chosen: &BTreeSet<usize>, f: impl Fn(Note) -> Result<Note, Error>) -> Result<Vec<Note>, Error> {
    let mut out = Vec::new();
    for &n in chosen {
        let Some(note) = clip.notes.get_mut(n) else { continue };
        *note = f(*note)?;
        out.push(*note);
    }
    Ok(out)
}

/// The chosen notes' chords (`Clip::chords`) strummed `by` ticks further (#strum): `by` is added
/// to each chord's own strum (`Clip::strum`) and its notes spread evenly again from the earliest,
/// by pitch. A start keeps the note's end and at least a 64th; an end stays after its start.
fn strum(clip: &mut Clip, chosen: &BTreeSet<usize>, by: i64, ends: bool) -> Result<Vec<Note>, Error> {
    let chords = clip.chords(chosen.iter().copied());
    if chords.is_empty() {
        return Err(Error::Refused("no chord is selected: notes that start together are strummed".into()));
    }
    for chord in chords {
        let (from, now) = clip.strum(&chord, ends);
        // Starts never pass the earliest end, less the shortest note a strum leaves.
        let room = match ends {
            true => i64::MAX / 4,
            false => (chord.iter().map(|n| clip.notes[*n].end()).min().unwrap_or(0) - from - MIN_NOTE).max(0),
        };
        let to = (now + by).clamp(-room, room);
        let last = chord.len() as i64 - 1;
        for (k, n) in chord.iter().enumerate() {
            let k = if to >= 0 { k as i64 } else { last - k as i64 };
            let at = from + (to.abs() * k + last / 2) / last;
            let note = &mut clip.notes[*n];
            if ends {
                note.len = (at - note.at).max(1);
            } else {
                note.len = note.end() - at;
                note.at = at;
            }
        }
    }
    Ok(chosen.iter().filter_map(|n| clip.notes.get(*n).copied()).collect())
}

/// A note moved toward the grid (counted from the item's start, `first`) by `strength`;
/// with `ends`, its end too, keeping at least a grid step.
fn quantize(n: Note, first: f64, grid: f64, strength: f64, ends: bool) -> Note {
    let snap = |tick: i64| {
        let from_start = tick as f64 - first;
        let target = (from_start / grid).round() * grid + first;
        (tick as f64 + (target - tick as f64) * strength).round() as i64
    };
    let at = snap(n.at);
    let end = if ends { snap(n.end()).max(at + (grid * strength).round().max(1.0) as i64) } else { at + n.len };
    Note { at, len: (end - at).max(1), ..n }
}

/// The pitch, velocity and channel (0-based) an adding action names, checked.
fn note_args(a: &Args) -> Result<(u8, u8, u8), Error> {
    let (pitch, vel, ch) =
        (whole(a.num("pitch"), "pitch")?, whole(a.num("velocity"), "velocity")?, whole(a.num("channel"), "channel")?);
    if !(0..=127).contains(&pitch) || !(1..=127).contains(&vel) || !(1..=16).contains(&ch) {
        return Err(Error::Refused("a note has a pitch of 0 to 127, a velocity of 1 to 127 and a channel of 1 to 16".into()));
    }
    Ok((pitch as u8, vel as u8, (ch - 1) as u8))
}

/// Notes of one pitch and length at several places (a drum row painted along), selected.
fn add_notes(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (pitch, vel, ch) = note_args(a)?;
    let len = ticks(a.num("len"));
    if len < 1 {
        return Err(Error::Refused("a note is longer than nothing".into()));
    }
    let mut beats = Vec::new();
    for word in a.text("beats").split(',').map(str::trim).filter(|w| !w.is_empty()) {
        match word.parse::<f64>() {
            Ok(beat) if beat.is_finite() => beats.push(ticks(beat)),
            _ => return Err(Error::Refused(format!("not a place in beats: \"{word}\""))),
        }
    }
    beats.sort_unstable();
    beats.dedup();
    if beats.is_empty() {
        return Err(Error::Refused("say where the notes start, in beats by commas".into()));
    }
    let (id, _) = target(t, a)?;
    let placed = t.project().item(id).expect("the target exists");
    let tempo = t.project().props.tempo.clone();
    let mut item = placed.item.clone();
    let Content::Midi(midi) = &mut item.content else { unreachable!("the target is MIDI") };
    let first = midi.tick_at(item.start, item.start, &tempo).round() as i64;
    let added: Vec<Note> = beats.iter().map(|at| Note { ch, ..Note::new(first + at, len, pitch, vel) }).collect();
    let clip = midi.clip_mut();
    clip.notes.extend(added.iter().copied());
    clip.sort();
    let mut places = Vec::new();
    for note in &added {
        if let Some(at) = clip.notes.iter().enumerate().position(|(i, n)| n == note && !places.contains(&i)) {
            places.push(at);
        }
    }
    t.apply(Op::SetItem(item))?;
    select(t, id, places);
    Ok(())
}

/// A step of step input: a note or a chord at one place, one length, selected; or, with
/// `tie`, the selected notes lengthened. The item grows to hold what is written past its end.
fn step(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let tie = ticks(a.num("tie"));
    let (id, chosen) = target(t, a)?;
    let placed = t.project().item(id).expect("the target exists");
    let tempo = t.project().props.tempo.clone();
    let mut item = placed.item.clone();
    let Content::Midi(midi) = &mut item.content else { unreachable!("the target is MIDI") };
    let first = midi.tick_at(item.start, item.start, &tempo).round() as i64;
    let written: Vec<Note> = if tie > 0 {
        let clip = midi.clip_mut();
        let mut tied = Vec::new();
        for &n in &chosen {
            let Some(note) = clip.notes.get_mut(n) else { continue };
            note.len += tie;
            tied.push(*note);
        }
        if tied.is_empty() {
            return Err(Error::Refused("no step to tie: write one first".into()));
        }
        tied
    } else {
        let len = ticks(a.num("beats"));
        if len < 1 {
            return Err(Error::Refused("a step is longer than nothing".into()));
        }
        let ch = whole(a.num("channel"), "channel")?;
        let mut pitches = Vec::new();
        for word in a.text("pitches").split(',').map(str::trim).filter(|w| !w.is_empty()) {
            match word.parse::<u8>() {
                Ok(p) if p <= 127 && !pitches.contains(&p) => pitches.push(p),
                Ok(p) if p <= 127 => {}
                _ => return Err(Error::Refused(format!("not a pitch of 0 to 127: \"{word}\""))),
            }
        }
        let mut velocities = Vec::new();
        for word in a.text("velocities").split(',').map(str::trim).filter(|w| !w.is_empty()) {
            match word.parse::<u8>() {
                Ok(v) if (1..=127).contains(&v) => velocities.push(v),
                _ => return Err(Error::Refused(format!("not a velocity of 1 to 127: \"{word}\""))),
            }
        }
        if pitches.is_empty() {
            return Err(Error::Refused("say the step's notes, pitches by commas".into()));
        }
        if !(1..=16).contains(&ch) {
            return Err(Error::Refused("a note has a channel of 1 to 16".into()));
        }
        let at = first + ticks(a.num("beat"));
        let vel = |n: usize| velocities.get(n).or(velocities.last()).copied().unwrap_or(100);
        let notes: Vec<Note> =
            pitches.iter().enumerate().map(|(n, p)| Note { ch: (ch - 1) as u8, ..Note::new(at, len, *p, vel(n)) }).collect();
        midi.clip_mut().notes.extend(notes.iter().copied());
        notes
    };
    let clip = midi.clip_mut();
    clip.sort();
    // The item grows to the end of what was written.
    let last = written.iter().map(Note::end).max().unwrap_or(first) as f64;
    let end = midi.secs_of(item.start, last, &tempo);
    item.len = item.len.max(end - item.start);
    let clip = midi.clip_mut();
    let mut places = Vec::new();
    for note in &written {
        if let Some(at) = clip.notes.iter().enumerate().position(|(i, n)| n == note && !places.contains(&i)) {
            places.push(at);
        }
    }
    t.apply(Op::SetItem(item))?;
    select(t, id, places);
    Ok(())
}

/// Sets how the tracks' notes lie on the trackpad (`#trackpad-notes`): what is not named is
/// kept, from `NotePads::for_track` the first time.
fn set_pads(t: &mut Txn, a: &Args) -> Result<(), Error> {
    use moody_model::{Held, Moves, NoteLayout, NotePads, pads::OCTAVES};
    let pick = |name: &str, parse: &dyn Fn(&str) -> bool, what: &str| {
        let text = a.text(name).trim().to_string();
        if !text.is_empty() && !parse(&text) {
            return Err(Error::Refused(format!("“{text}” is no {what}")));
        }
        Ok(text)
    };
    let layout = pick("layout", &|s| NoteLayout::from_key(s).is_some(), "layout: strip, octaves, fourths or chords")?;
    let held = pick("held", &|s| Held::from_key(s).is_some(), "way to hold: sustain, repeat or arpeggio")?;
    let moves = pick("moves", &|s| Moves::from_key(s).is_some(), "move: off, mod_wheel, brightness or bend")?;
    let octave = a.num("octave");
    if !octave.is_nan() && (octave.fract() != 0.0 || !OCTAVES.contains(&(octave as i8)) || octave.abs() > 100.0) {
        return Err(Error::Refused(format!("the lowest pad's octave is {} to {}", OCTAVES.start(), OCTAVES.end())));
    }
    let by = a.num("octave_by");
    let by = if by.is_nan() { 0 } else { by.round().clamp(-10.0, 10.0) as i8 };
    let tracks: Vec<TrackId> = match a.text("track").trim() {
        "" => t.view.selection.tracks.iter().copied().collect(),
        text => match t.project().all_tracks().into_iter().map(|tr| tr.id).find(|id| id.to_string() == text) {
            Some(id) => vec![id],
            None => return Err(Error::Refused(format!("there is no track \"{text}\""))),
        },
    };
    if tracks.is_empty() {
        return Err(Error::Refused("select a track to set its trackpad's notes".into()));
    }
    for id in tracks {
        let Some(track) = t.project().track(id) else { continue };
        let mut pads = track.props.pads.unwrap_or_else(|| NotePads::for_track(&track.props.name));
        if let Some(l) = NoteLayout::from_key(&layout) {
            pads.layout = l;
        }
        if let Some(h) = Held::from_key(&held) {
            pads.held = h;
        }
        if let Some(m) = Moves::from_key(&moves) {
            pads.moves = m;
        }
        if !octave.is_nan() {
            pads.octave = octave as i8;
        }
        pads.octave = (pads.octave + by).clamp(*OCTAVES.start(), *OCTAVES.end());
        if track.props.pads != Some(pads) {
            let props = moody_model::TrackProps { pads: Some(pads), ..track.props.clone() };
            t.apply(Op::SetTrack { id, props })?;
        }
    }
    Ok(())
}

/// Sets which drum map the selected tracks' MIDI is edited with, or none: a piano roll.
fn set_drum_map(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let map = Some(a.text("map").trim()).filter(|m| !m.is_empty()).map(String::from);
    let tracks: Vec<TrackId> = match a.text("track").trim() {
        "" => t.view.selection.tracks.iter().copied().collect(),
        text => match t.project().all_tracks().into_iter().map(|tr| tr.id).find(|id| id.to_string() == text) {
            Some(id) => vec![id],
            None => return Err(Error::Refused(format!("there is no track \"{text}\""))),
        },
    };
    if tracks.is_empty() {
        return Err(Error::Refused("select a track to set its drum map".into()));
    }
    for id in tracks {
        let Some(track) = t.project().track(id) else { continue };
        if track.is_click() {
            continue;
        }
        if track.props.drum_map != map {
            let props = moody_model::TrackProps { drum_map: map.clone(), ..track.props.clone() };
            t.apply(Op::SetTrack { id, props })?;
        }
    }
    Ok(())
}

fn has_keys(s: &Session) -> bool {
    !s.project().props.keys.is_empty()
}

/// Changes the key changes of the project.
fn edit_keys(t: &mut Txn, change: impl FnOnce(&mut Vec<KeyChange>) -> Result<(), Error>) -> Result<(), Error> {
    let mut props = t.project().props.clone();
    change(&mut props.keys)?;
    if props == t.project().props {
        return Ok(());
    }
    t.apply(Op::SetProject { props })
}

/// Sets the key from a bar on, until the next change; "none" takes away the change in
/// force there.
fn set_key(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let bar = crate::actions::bar_arg(t, a)?;
    let root = a.text("root").trim().to_string();
    let scale = a.text("scale").trim().to_string();
    edit_keys(t, |keys| {
        let was = moody_model::key_at_bar(keys, bar);
        if root.is_empty() || root.eq_ignore_ascii_case("none") {
            keys.retain(|c| Some(c.bar) != was.map(|w| w.bar));
            return Ok(());
        }
        let Some(root) = Key::parse_root(&root) else {
            return Err(Error::Refused(format!("\"{root}\" is not a root: say one like A, F# or Bb, or none")));
        };
        let scale = match scale.as_str() {
            "" => was.map_or(Scale::Major, |c| c.key.scale),
            name => Scale::parse(name).ok_or_else(|| {
                let all: Vec<&str> = Scale::ALL.iter().map(|s| s.name()).collect();
                Error::Refused(format!("\"{name}\" is not a scale: there are {}", all.join(", ")))
            })?,
        };
        moody_model::set_key(keys, bar, Key::new(root, scale));
        Ok(())
    })
}

fn add_note(t: &mut Txn, a: &Args) -> Result<(), Error> {
    let (pitch, vel, ch) = note_args(a)?;
    let len = ticks(a.num("beats"));
    if len < 1 {
        return Err(Error::Refused("a note is longer than nothing".into()));
    }
    let (id, _) = target(t, a)?;
    let placed = t.project().item(id).expect("the target exists");
    let tempo = t.project().props.tempo.clone();
    let mut item = placed.item.clone();
    let Content::Midi(midi) = &mut item.content else { unreachable!("the target is MIDI") };
    let first = midi.tick_at(item.start, item.start, &tempo).round() as i64;
    let note = Note { ch, ..Note::new(first + ticks(a.num("beat")), len, pitch, vel) };
    let clip = midi.clip_mut();
    clip.notes.push(note);
    clip.sort();
    let at = clip.notes.iter().position(|n| *n == note).expect("just added");
    t.apply(Op::SetItem(item))?;
    select(t, id, [at]);
    Ok(())
}
