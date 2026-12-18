//! The tempo map, the signature, the project rate, sections and markers.

use super::*;

pub(super) fn actions() -> Vec<ActionDef> {
    vec![
        edit("tempo.set", "Set tempo", TIMELINE, TEMPO, always, |t, a| {
            let (bpm, ramp, bar) = (a.num("bpm"), a.flag("ramp"), bar_arg(t, a)?);
            let per_second = ramp && a.flag("per_second");
            retime(t, |map| map.set_point(TempoPoint { beat: map.beat_of_bar(bar), bpm, ramp, per_second }))
        }),
        edit("tempo.remove_point", "Remove tempo change", TIMELINE, AT_BAR, always, |t, a| {
            let bar = bar_arg(t, a)?;
            retime(t, |map| map.remove_point(map.beat_of_bar(bar)).map(drop))
        }),
        edit("tempo.move_point", "Move tempo change", TIMELINE, MOVE_POINT, always, |t, a| {
            let bar = |name: &str| match a.num(name) {
                n if n >= 1.0 && n.fract() == 0.0 && n <= u32::MAX as f64 => Ok(n as u32 - 1),
                _ => Err(Error::Refused("bars are counted in whole numbers from 1".into())),
            };
            let (from, to, bpm) = (bar("from_bar")?, bar("to_bar")?, a.num("bpm"));
            retime(t, |map| {
                let beat = map.beat_of_bar(from);
                let point = *map
                    .points()
                    .iter()
                    .find(|p| p.beat == beat)
                    .ok_or_else(|| moody_model::Error::Invalid(format!("there is no tempo point at bar {}", from + 1)))?;
                let to_beat = map.beat_of_bar(to);
                if from != to {
                    // As with signatures, one bar holds one point: moving onto another would swallow it.
                    if beat == 0.0 || map.points().iter().any(|p| p.beat == to_beat) {
                        return Err(moody_model::Error::Invalid(match beat == 0.0 {
                            true => "the first tempo point stays at the start".into(),
                            false => format!("there is already a tempo point at bar {}", to + 1),
                        }));
                    }
                    map.remove_point(beat)?;
                }
                map.set_point(TempoPoint { beat: to_beat, bpm, ..point })
            })
        }),
        edit("tempo.set_signature", "Set time signature", TIMELINE, SIGNATURE, always, |t, a| {
            let bar = bar_arg(t, a)?;
            let (beats_per_bar, beat_unit) = (a.num("beats_per_bar"), a.num("beat_unit"));
            if beats_per_bar.fract() != 0.0 || beat_unit.fract() != 0.0 || beats_per_bar < 1.0 || beat_unit < 1.0 {
                return Err(Error::Refused("a signature is two whole numbers".into()));
            }
            let signature = Signature { bar, beats_per_bar: beats_per_bar.min(1e6) as u32, beat_unit: beat_unit.min(1e6) as u32 };
            retime(t, |map| map.set_signature(signature))
        }),
        edit("tempo.remove_signature", "Remove time signature", TIMELINE, AT_BAR, always, |t, a| {
            let bar = bar_arg(t, a)?;
            retime(t, |map| map.remove_signature(bar).map(drop))
        }),
        edit("tempo.move_signature", "Move time signature", TIMELINE, MOVE_SIGNATURE, always, |t, a| {
            let bar = |name: &str| match a.num(name) {
                n if n >= 1.0 && n.fract() == 0.0 && n <= u32::MAX as f64 => Ok(n as u32 - 1),
                _ => Err(Error::Refused("bars are counted in whole numbers from 1".into())),
            };
            let (from, to) = (bar("from_bar")?, bar("to_bar")?);
            retime(t, |map| {
                // One bar holds one signature: moving onto another would swallow it.
                if from != to && map.signatures().iter().any(|s| s.bar == to) {
                    return Err(moody_model::Error::Invalid(format!("there is already a signature at bar {}", to + 1)));
                }
                let signature = map.remove_signature(from)?;
                map.set_signature(Signature { bar: to, ..signature })
            })
        }),
        edit("project.set_rate", "Set the project's sample rate", GLOBAL, PROJECT_RATE, always, |t, a| {
            let rate = project_rate_arg(a.text("rate"))?;
            if rate == t.project().record_rate {
                return Ok(());
            }
            t.apply(Op::SetRecordRate(rate))
        }),
        edit("project.keep_history", "Keep the undo history with the project", GLOBAL, KEEP_HISTORY, always, |t, a| {
            let steps = match a.text("steps").trim() {
                "default" | "" => None,
                "off" | "no" | "none" => Some(0),
                n => Some(
                    n.replace([' ', ',', '_'], "")
                        .parse::<u32>()
                        .map_err(|_| Error::Refused(format!("“{n}” is not a number of steps, \"off\" or \"default\"")))?,
                ),
            };
            if steps == t.project().props.keep_history {
                return Ok(());
            }
            let mut props = t.project().props.clone();
            props.keep_history = steps;
            t.apply(Op::SetProject { props })
        }),
        edit("section.add", "Add section", TIMELINE, SECTION_ADD, always, add_section),
        edit("marker.add", "Add marker", TIMELINE, MARKER_ADD, always, |t, a| {
            let name = match a.text("name").trim() {
                "" => format!("Marker {}", t.project().props.sections.iter().filter(|s| s.is_marker()).count() + 1),
                name => name.to_string(),
            };
            let marker = Section::new(name, t.view.cursor, 0.0);
            edit_sections(t, |list| list.push(marker))
        }),
        edit("section.rename", "Rename section", TIMELINE, SECTION_NAME, always, |t, a| {
            let name = a.text("name").trim().to_string();
            if name.is_empty() {
                return Err(Error::Refused("a section needs a name".into()));
            }
            let id = section_target(t, a.text("id"))?.id;
            edit_sections(t, |list| list.iter_mut().filter(|s| s.id == id).for_each(|s| s.name = name.clone()))
        }),
        edit("section.set_colour", "Set section colour", TIMELINE, SECTION_COLOUR, always, |t, a| {
            let colour = match a.text("colour").trim() {
                "none" => None,
                text => Some(parse_colour(text).ok_or_else(|| Error::Refused(format!("not a colour: \"{text}\"")))?),
            };
            let id = section_target(t, a.text("id"))?.id;
            edit_sections(t, |list| list.iter_mut().filter(|s| s.id == id).for_each(|s| s.colour = colour))
        }),
        edit("section.remove", "Remove section", TIMELINE, SECTION, always, |t, a| {
            let id = section_target(t, a.text("id"))?.id;
            edit_sections(t, |list| list.retain(|s| s.id != id))
        }),
        edit("section.move", "Move section", TIMELINE, SECTION_MOVE, always, |t, a| {
            let section = section_target(t, a.text("id"))?;
            // Regions may overlap, so only the start of the song stops it.
            let start = a.num("start").max(0.0);
            edit_sections(t, |list| list.iter_mut().filter(|s| s.id == section.id).for_each(|s| s.start = start))
        }),
        edit("section.resize", "Resize section", TIMELINE, SECTION_RESIZE, always, |t, a| {
            let section = section_target(t, a.text("id"))?;
            if section.is_marker() {
                return Err(Error::Refused("a marker has no length; move it instead".into()));
            }
            let end = a.num("start") + a.num("len").max(0.0);
            let start = a.num("start").min(end - MIN_ITEM_LEN).max(0.0);
            let len = (end - start).max(MIN_ITEM_LEN);
            edit_sections(t, |list| list.iter_mut().filter(|s| s.id == section.id).for_each(|s| (s.start, s.len) = (start, len)))
        }),
        ActionDef {
            id: "cursor.next_section",
            title: "Move cursor to next section",
            also: "",
            contexts: TIMELINE,
            params: &[],
            enabled: |s| section_stop(s, true).is_some(),
            run: Run::Edit(|t, _| {
                t.view.cursor = section_stop_from(&t.project().props.sections, t.view.cursor, true).unwrap_or(t.view.cursor);
                Ok(())
            }),
        },
        ActionDef {
            id: "cursor.previous_section",
            title: "Move cursor to previous section",
            also: "",
            contexts: TIMELINE,
            params: SECTION_GRACE,
            enabled: |s| section_stop(s, false).is_some(),
            run: Run::Edit(|t, a| {
                // Within the grace time after a section's start the cursor counts as on it:
                // during playback it has always moved on a little, and a step back would
                // otherwise never get past the section it is in.
                let from = t.view.cursor - a.num("grace").max(0.0);
                t.view.cursor = section_stop_from(&t.project().props.sections, from, false).unwrap_or(t.view.cursor);
                Ok(())
            }),
        },
    ]
}

/// A place typed as "17" or "17.3" (or "17 3", "17:3"), as a bar and a beat in it, both
/// counted from 0.
pub(super) fn bar_and_beat(typed: &str) -> Result<(u32, u32), Error> {
    let refused = || Error::Refused(format!("\"{typed}\" is not a bar or a bar.beat such as 17 or 17.3"));
    let counted = |part: &str| part.parse::<u32>().ok().filter(|n| *n >= 1).map(|n| n - 1).ok_or_else(refused);
    let parts: Vec<&str> = typed.split(['.', ':', ' ']).filter(|part| !part.is_empty()).collect();
    match parts[..] {
        [bar] => Ok((counted(bar)?, 0)),
        [bar, beat] => Ok((counted(bar)?, counted(beat)?)),
        _ => Err(refused()),
    }
}

const SECTION_GRACE: &[Param] =
    &[Param::num("grace", "Moving back, how many seconds past the start of a section still count as on it", Some(0.0))];

/// Positions closer than this are the same place.
pub(super) const NEAR: f64 = 1e-9;

/// What `project.set_rate` was given: a rate in Hz or kHz ("48000", "44.1", "96k"), or
/// none of its own ("files", or nothing).
pub(super) fn project_rate_arg(text: &str) -> Result<Option<u32>, Error> {
    let typed = text.trim().to_lowercase();
    if typed.is_empty() || ["files", "own", "none"].contains(&typed.as_str()) {
        return Ok(None);
    }
    let number = typed.trim_end_matches("hz").trim_end_matches('k').trim().replace(',', ".");
    let hz = number.parse::<f64>().ok().map(|n| if n < 1000.0 { n * 1000.0 } else { n });
    match hz.filter(|hz| (8_000.0..=768_000.0).contains(hz)) {
        Some(hz) => Ok(Some(hz.round() as u32)),
        None => Err(Error::Refused(format!("not a sample rate: \"{text}\""))),
    }
}

/// Changes the sections of the project. Nothing happens when `change`
/// leaves them as they were.
pub(super) fn edit_sections(t: &mut Txn, change: impl FnOnce(&mut Vec<Section>)) -> Result<(), Error> {
    let mut props = t.project().props.clone();
    change(&mut props.sections);
    if props == t.project().props {
        return Ok(());
    }
    t.apply(Op::SetProject { props })
}

/// The section with the given id, or, when `id` is empty, the one under the cursor: a
/// marker standing on it, else the region it is inside (the innermost of several).
pub(super) fn section_target(t: &Txn, id: &str) -> Result<Section, Error> {
    let sections = &t.project().props.sections;
    if !id.is_empty() {
        let id: SectionId = id.parse().map_err(|_| Error::Refused(format!("\"{id}\" is not a section id")))?;
        return sections.iter().find(|s| s.id == id).cloned().ok_or_else(|| Error::Refused(format!("there is no section {id}")));
    }
    let at = t.view.cursor;
    let marker = sections.iter().find(|s| s.is_marker() && (s.start - at).abs() < 1e-6);
    marker
        .or(moody_model::region_at(sections, at))
        .cloned()
        .ok_or_else(|| Error::Refused("there is no section under the cursor".into()))
}

/// The start of the next section or marker after (or before) `from`.
pub(super) fn section_stop_from(sections: &[Section], from: f64, forward: bool) -> Option<f64> {
    let starts = sections.iter().map(|s| s.start);
    match forward {
        true => starts.filter(|s| *s > from + 1e-6).min_by(f64::total_cmp),
        false => starts.filter(|s| *s < from - 1e-6).max_by(f64::total_cmp),
    }
}

pub(super) fn section_stop(s: &Session, forward: bool) -> Option<f64> {
    let project = s.project();
    section_stop_from(&project.props.sections, s.view().cursor, forward)
}

/// Adds a section over the time range when one is set and no bar or length is given, else
/// from the start of a bar to the next edge of a section, or for a given number of bars (or
/// 8). Sections may overlap: inside one, the new one is nested in it.
pub(super) fn add_section(t: &mut Txn, args: &Args) -> Result<(), Error> {
    let by_range = if args.num("at_bar") == 0.0 && args.num("bars") == 0.0 { t.view.range } else { None };
    let (start, end) = match by_range {
        Some((start, end)) => (start, end),
        None => {
            let bar = bar_arg(t, args)?;
            let bars = args.num("bars");
            if bars < 0.0 || bars.fract() != 0.0 || bars > 10_000.0 {
                return Err(Error::Refused("a section is a whole number of bars long".into()));
            }
            let tempo = &t.project().props.tempo;
            let sections = &t.project().props.sections;
            let start = tempo.bar_start_secs(bar);
            // With no length given it fills the room there is: up to where the next region
            // starts or the one it is in ends.
            let edges = sections.iter().filter(|s| !s.is_marker()).flat_map(|s| [s.start, s.end()]);
            let next = edges.filter(|edge| *edge > start + NEAR).fold(f64::INFINITY, f64::min);
            let wanted = tempo.bar_start_secs(bar + if bars == 0.0 { 8 } else { bars as u32 });
            (start, if bars == 0.0 && next.is_finite() { next } else { wanted })
        }
    };
    let colour = match args.text("colour").trim() {
        "" => None,
        text => Some(parse_colour(text).ok_or_else(|| Error::Refused(format!("not a colour: \"{text}\"")))?),
    };
    let sections = &t.project().props.sections;
    if by_range.is_some() && start < 0.0 {
        return Err(Error::Refused("a section cannot start before the beginning".into()));
    }
    let name = match args.text("name").trim() {
        "" => format!("Section {}", sections.iter().filter(|s| !s.is_marker()).count() + 1),
        name => name.to_string(),
    };
    let mut section = Section::new(name, start, end - start);
    section.colour = colour;
    edit_sections(t, |list| list.push(section))
}

/// Changes the tempo map and, in the same step, moves every musical item of the
/// project so that it starts on the beat it started on before, and every section so
/// that its start and end stay on theirs. Lengths and source offsets stay: the audio is
/// not stretched.
pub fn retime(t: &mut Txn, change: impl FnOnce(&mut TempoMap) -> Result<(), moody_model::Error>) -> Result<(), Error> {
    let mut props = t.project().props.clone();
    let old = props.tempo.clone();
    change(&mut props.tempo).map_err(|e| Error::Refused(e.to_string()))?;
    let new = props.tempo.clone();
    if new == old {
        return Ok(());
    }
    let on_beat = |secs: f64| new.secs_at(old.beat_at(secs)).max(0.0);
    for s in &mut props.sections {
        let (start, end) = (on_beat(s.start), on_beat(s.end()));
        // As with items, what the change does not reach keeps its exact position.
        let moved = (start - s.start).abs() > NEAR || (end - s.end()).abs() > NEAR;
        if moved {
            (s.start, s.len) = (start, end - start);
        }
    }
    t.apply(Op::SetProject { props })?;
    for p in t.items().into_iter().filter(|p| p.item.timebase == Timebase::Musical || p.item.is_midi()) {
        let mut item = p.item.clone();
        let was = item.start;
        item.start = new.secs_at(old.beat_at(was)).max(0.0);
        // Notes are in beats: a MIDI item keeps the beats of its origin and its end too.
        let (start, end) = (item.start, new.secs_at(old.beat_at(was + item.len)));
        if let Content::Midi(midi) = &mut item.content {
            midi.offset = start - new.secs_at(old.beat_at(was - midi.offset));
            item.len = (end - start).max(MIN_ITEM_LEN);
        }
        // Items the change does not reach would otherwise drift by rounding errors.
        let stretched = item.is_midi() && (item.len - p.item.len).abs() > 1e-9;
        if (item.start - was).abs() > 1e-9 || stretched {
            t.apply(Op::SetItem(item))?;
        }
    }
    Ok(())
}
