//! A `.mid` dropped on the window or imported (I-7's other half): a MIDI item for each of
//! its tracks with notes or controllers, from where it was dropped (the playhead when not
//! over a lane), rescaled from the file's ticks to the model's.
//!
//! The first track goes onto the track it was dropped on when that track takes MIDI; the
//! others, and all of them otherwise, onto new tracks hearing every MIDI port, named after
//! the file's tracks, under it. One undo step.
//!
//! A file with a tempo map or signatures of its own that differ from the project's is
//! asked about (`import::ask_tempo`): kept, the notes are placed on the project's beats, as
//! a part played into it would be; used, the file's map overwrites the project's from the
//! bar of the import on (every tempo change and signature of the project from there is
//! gone), in the same undo step, and what is already there follows its
//! beats as for any change of tempo (`moody_core::retime`). Only onto a bar line: a file's
//! bars start on one.
//! A project still on the tempo map it was made with, with nothing at or after the place,
//! is not asked: the file's map is taken, and the status line says so.
//!
//! Where the project goes on after the place, the file can also be inserted as new time
//! (the setlist case: a song put in between two others): everything from there on moves
//! later by the file's length, as under `range.insert_silence`, and the file's tempo and
//! signatures hold in the stretch only (`moody_core::insert_time`), in the same undo step.
//! The stretch is the file's length rounded up to a whole bar of its own, or exact.

use crate::app::App;
use crate::import::{Landing, Onto};
use moody_model::smf::Song;
use moody_model::{Colour, Item, MidiIn, Op, PPQ, Parent, Signature, TempoMap, TempoPoint, Track, TrackId, TrackSlot};
use std::path::Path;

/// Whether `path` is a file to import as MIDI, by its extension.
pub(crate) fn is_midi_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mid") || e.eq_ignore_ascii_case("midi") || e.eq_ignore_ascii_case("smf"))
}

/// The song in the MIDI file at `path`, or why it cannot be imported.
pub(crate) fn read_song(path: &Path) -> Result<Song, String> {
    let file = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let song = std::fs::read(path)
        .map_err(|e| e.to_string())
        .and_then(|bytes| Song::from_bytes(&bytes))
        .map_err(|why| format!("“{file}” cannot be read: {why}"))?;
    match song.tracks.is_empty() {
        true => Err(format!("“{file}” has no notes or controllers")),
        false => Ok(song),
    }
}

/// How a MIDI file goes in, as the question about it is answered.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Tempo {
    /// On the project's tempo and signatures, over what is there.
    Project,
    /// Its own overwriting the project's from the bar of the import on.
    File,
    /// As `File`, unasked: the project had no tempo of its own and nothing after the place.
    Own,
    /// As new time with its own tempo and signatures: rounded up to whole bars, or `exact`.
    Insert { exact: bool },
}

impl Tempo {
    /// As the action's `tempo` names it.
    pub(crate) fn parse(name: &str) -> Option<Tempo> {
        match name {
            "project" => Some(Tempo::Project),
            "file" => Some(Tempo::File),
            "insert" => Some(Tempo::Insert { exact: false }),
            "insert-exact" => Some(Tempo::Insert { exact: true }),
            _ => None,
        }
    }
}

/// The new time a file takes when it is inserted.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stretch {
    /// The file's own map from its start; the project's tempo and signature at the place
    /// for a file that has none.
    pub map: TempoMap,
    /// The file's length in beats, and rounded up to a whole bar of `map`.
    pub exact: f64,
    pub whole: f64,
    /// How many bars `whole` is.
    pub bars: u32,
}

impl Stretch {
    pub(crate) fn beats(&self, exact: bool) -> f64 {
        if exact { self.exact } else { self.whole }
    }

    /// Whether the file is whole bars long as it is.
    pub(crate) fn is_whole(&self) -> bool {
        (self.whole - self.exact).abs() < 1e-6
    }

    /// How long it is, as the question and the status line say it.
    pub(crate) fn says(&self, exact: bool) -> String {
        if !exact || self.is_whole() {
            return format!("{} bar{}", self.bars, if self.bars == 1 { "" } else { "s" });
        }
        let beats = format!("{:.2}", self.exact);
        let beats = beats.trim_end_matches('0').trim_end_matches('.');
        format!("{beats} beat{}", if beats == "1" { "" } else { "s" })
    }
}

/// The bar (from 0) that starts at `at` seconds; none off a bar line.
pub(crate) fn bar_line(project: &TempoMap, at: f64) -> Option<u32> {
    let (bar, within) = project.bar_at(project.beat_at(at));
    if (within - project.signature_at_bar(bar).bar_beats()).abs() < 1e-6 {
        Some(bar + 1)
    } else {
        (within.abs() <= 1e-6).then_some(bar)
    }
}

/// How far a part of `song` reaches, ticks: to the file's end, or at least a beat.
fn part_ticks(song: &Song, part: &moody_model::smf::Part) -> i64 {
    let clip = &part.clip;
    let last = clip.notes.iter().map(|n| n.end()).chain(clip.controls.iter().map(|c| c.at + 1)).max().unwrap_or(0);
    last.max(song.len).max(PPQ)
}

/// The new time `song` takes inserted at `at` seconds, or why it cannot be inserted there.
pub(crate) fn stretch(song: &Song, project: &TempoMap, at: f64) -> Result<Stretch, String> {
    let Some(bar) = bar_line(project, at) else { return Err("it is not imported onto a bar line".into()) };
    let map = if song.tempo.is_empty() && song.signatures.is_empty() {
        let s = project.signature_at_bar(bar);
        TempoMap::constant(project.bpm_at(project.beat_of_bar(bar)), s.beats_per_bar, s.beat_unit).map_err(|e| e.to_string())?
    } else {
        match file_tempo(song, &TempoMap::default(), 0.0) {
            FileTempo::Differs { map, .. } => map,
            FileTempo::Nothing => TempoMap::default(),
            FileTempo::Refused(why) => return Err(why),
        }
    };
    let ticks = song.tracks.iter().map(|part| part_ticks(song, part)).max().unwrap_or(PPQ);
    let exact = ticks as f64 / PPQ as f64;
    let (last, within) = map.bar_at(exact);
    let bars = if within > 1e-6 { last + 1 } else { last };
    Ok(Stretch { whole: map.beat_of_bar(bars), map, exact, bars })
}

/// What a file's tempo map would do to the project's, imported at a time.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum FileTempo {
    /// The file has no tempo and no signature, or they are the project's there already.
    Nothing,
    /// The project's map with the file's from `bar` on (counted from 0); `moved` of the
    /// file's signatures stood inside a bar and went to the nearest bar line.
    Differs { map: TempoMap, bar: u32, moved: usize },
    /// It cannot be used there, and why.
    Refused(String),
}

/// The tempo a file means by one of its own. A file holds whole microseconds a beat, so
/// 90 bpm comes back as 89.99995: of the tempos that the file would write the same way,
/// the one with the fewest decimals is taken, which is the one the program that wrote it
/// had (and that audio exported beside it runs at). Nothing the file can tell apart is
/// lost: the tempo taken writes back to the same microseconds.
pub(crate) fn file_bpm(bpm: f64) -> f64 {
    let us = |bpm: f64| (60_000_000.0 / bpm).round();
    let stored = us(bpm);
    (0..=6)
        .map(|decimals| 10f64.powi(decimals))
        .map(|scale| (bpm * scale).round() / scale)
        .find(|&round| us(round) == stored)
        .unwrap_or(bpm)
}

/// The project's map `project` overwritten by the file's from the bar at `at` seconds on:
/// every tempo change and signature of the project from there is gone, and the file's take
/// their place (what a file leaves out is its default, 120 bpm in 4/4).
pub(crate) fn file_tempo(song: &Song, project: &TempoMap, at: f64) -> FileTempo {
    if song.tempo.is_empty() && song.signatures.is_empty() {
        return FileTempo::Nothing;
    }
    let Some(bar) = bar_line(project, at) else { return FileTempo::Refused("it is not imported onto a bar line".into()) };
    let start = project.beat_of_bar(bar);
    let mut points: Vec<TempoPoint> = project.points().iter().copied().filter(|p| p.beat < start - 1e-9).collect();
    let mut signatures: Vec<Signature> = project.signatures().iter().copied().filter(|s| s.bar < bar).collect();
    // Each of the file's signatures at its bar, counted in the bars before it; until the
    // first, a file is in 4/4.
    if song.signatures.first().is_none_or(|s| s.0 > 0) {
        signatures.push(Signature { bar, beats_per_bar: 4, beat_unit: 4 });
    }
    // A bar's signature replaces one already at that bar.
    let push = |signatures: &mut Vec<Signature>, s: Signature| {
        if signatures.last().is_some_and(|last| last.bar == s.bar) {
            signatures.pop();
        }
        signatures.push(s);
    };
    // A signature starts a bar, and a file may hold one inside a bar (a program whose first
    // bar is a pickup writes them all so). It goes to the nearest bar line of the file's
    // bars so far, half a bar going on, as Reaper takes it (`tools/reaper_midi_tempo.py`):
    // no bar is cut short.
    let (mut tick, mut at_bar, mut ticks_per_bar, mut moved) = (0, 0, 4 * PPQ, 0);
    // Where each signature of the file went: its own tick, and the bar line's.
    let mut lines: Vec<(i64, i64)> = Vec::new();
    for &(at_tick, beats_per_bar, beat_unit) in &song.signatures {
        if beat_unit == 0 || beats_per_bar == 0 {
            return FileTempo::Refused("a signature of the file has no beats".into());
        }
        let gone = at_tick - tick;
        let bars = (2 * gone + ticks_per_bar) / (2 * ticks_per_bar);
        moved += usize::from(gone % ticks_per_bar != 0);
        at_bar += bars as u32;
        push(&mut signatures, Signature { bar: bar + at_bar, beats_per_bar, beat_unit });
        tick += bars * ticks_per_bar;
        lines.push((at_tick, tick));
        ticks_per_bar = (beats_per_bar as i64 * 4 * PPQ / beat_unit as i64).max(1);
    }
    // The tempo changes, as Reaper takes them too: one that stands on a signature goes
    // with it to the bar line; one on its own keeps its time in seconds, as the file's own
    // map has it, so after a signature that moved it is on another beat. Until its first
    // tempo, a file goes at 120 bpm.
    let bpm = file_bpm;
    // The last change: its tick and seconds in the file, its beat and seconds here, its tempo.
    let (mut file, mut here, mut pace) = ((0, 0.0), (0.0, 0.0), 120.0);
    if song.tempo.first().is_none_or(|t| t.0 > 0) {
        points.push(TempoPoint::new(start, pace, false));
    }
    for &(at_tick, b) in &song.tempo {
        let secs = file.1 + (at_tick - file.0) as f64 / PPQ as f64 * 60.0 / pace;
        let beat = match lines.iter().find(|line| line.0 == at_tick) {
            Some(line) => line.1 as f64 / PPQ as f64,
            None => here.0 + (secs - here.1) * pace / 60.0,
        };
        // A signature that went back past changes before it takes their place.
        while points.last().is_some_and(|last| last.beat >= start + beat - 1e-9) {
            points.pop();
        }
        let beat = beat.max(0.0);
        here = (beat, here.1 + (beat - here.0) * 60.0 / pace);
        file = (at_tick, secs);
        pace = bpm(b);
        points.push(TempoPoint::new(start + beat, pace, false));
    }
    // What only repeats the tempo or the signature that holds there already changes nothing.
    let mut steady: Option<f64> = None;
    points.retain(|p| {
        let repeats = p.beat >= start - 1e-9 && !p.ramp && steady == Some(p.bpm);
        steady = (!p.ramp).then_some(p.bpm);
        !repeats
    });
    let mut held = None;
    signatures.retain(|s| {
        let repeats = s.bar >= bar && held == Some((s.beats_per_bar, s.beat_unit));
        held = Some((s.beats_per_bar, s.beat_unit));
        !repeats
    });
    let map = match TempoMap::new(points, signatures) {
        Ok(map) => map,
        Err(e) => return FileTempo::Refused(e.to_string()),
    };
    // A ramp into a change the file's map takes away would move the bar itself.
    if (map.secs_at(start) - project.secs_at(start)).abs() > 1e-6 {
        return FileTempo::Refused(format!("a tempo ramp runs into bar {}", bar + 1));
    }
    match map == *project {
        true => FileTempo::Nothing,
        false => FileTempo::Differs { map, bar, moved },
    }
}

/// The tempo and signature a map starts `bar` with, as the question shows them.
pub(crate) fn tempo_summary(map: &TempoMap, bar: u32) -> String {
    let s = map.signature_at_bar(bar);
    let bpm = map.bpm_at(map.beat_of_bar(bar));
    let more = map.points().iter().filter(|p| p.beat > map.beat_of_bar(bar)).count()
        + map.signatures().iter().filter(|g| g.bar > bar).count();
    let bpm = if bpm.fract().abs() < 0.005 { format!("{bpm:.0}") } else { format!("{bpm:.2}") };
    match more {
        0 => format!("{bpm} bpm · {}/{}", s.beats_per_bar, s.beat_unit),
        n => format!("{bpm} bpm · {}/{} · {n} change{} after", s.beats_per_bar, s.beat_unit, if n == 1 { "" } else { "s" }),
    }
}

impl App {
    /// Imports the MIDI file at `path` as `how` says: on the project's tempo, with its own
    /// map when there is one to use, or as new time. Inserted, says where its time ends:
    /// where a file inserted after it goes.
    pub(crate) fn import_midi(&mut self, path: &Path, at: f64, onto: Option<TrackId>, how: Tempo) -> Option<f64> {
        let file = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let song = match read_song(path) {
            Ok(song) => song,
            Err(why) => {
                self.message = why;
                return None;
            }
        };
        let at = at.max(0.0);
        let project = self.tempo();
        // New time: the map as the splice will leave it, which the items' lengths go by.
        let mut inserted = None;
        if let Tempo::Insert { exact } = how {
            let beat = project.beat_at(at);
            let found = stretch(&song, &project, at).and_then(|stretch| {
                let beats = stretch.beats(exact);
                let spliced = project.spliced(beat, 0.0, Some(&stretch.map.slice(0.0, beats))).map_err(|e| e.to_string())?;
                Ok((stretch, beats, spliced.tempo))
            });
            match found {
                Ok(found) => inserted = Some(found),
                // Never over what is there instead: that is not what was asked for.
                Err(why) => {
                    self.message = format!("“{file}” is not inserted: {why}");
                    return None;
                }
            }
        }
        let (tempo, said) = match (how, file_tempo(&song, &project, at)) {
            (Tempo::Insert { exact }, _) => {
                let (stretch, _, map) = inserted.as_ref().expect("found above");
                let bar = bar_line(&project, at).unwrap_or(0);
                (Some(map.clone()), format!(", inserted as {} of new time at bar {}", stretch.says(exact), bar + 1))
            }
            (Tempo::File | Tempo::Own, FileTempo::Differs { map, bar, moved }) => {
                let said = match how {
                    Tempo::Own => format!(", with its tempo and signatures: {}", tempo_summary(&map, bar)),
                    _ => format!(", its tempo and signatures overwriting the project's from bar {}", bar + 1),
                };
                // Said, since the file's bars are not quite the program's that wrote it.
                let moved = match moved {
                    0 => String::new(),
                    1 => "; a signature inside a bar went to the nearest bar line".into(),
                    n => format!("; {n} signatures inside a bar went to the nearest bar line"),
                };
                (Some(map), said + &moved)
            }
            (_, FileTempo::Refused(why)) => (None, format!("; its tempo and signatures are left out: {why}")),
            _ => (None, String::new()),
        };
        let landings = self.midi_landings(path, &song, at, onto, tempo.as_ref());
        // New tracks go under the one dropped on, or at the end.
        let under = landings.iter().find_map(|l| match l.onto {
            Onto::New { under, .. } => under,
            Onto::Track(_) => None,
        });
        let mut slot = under.and_then(|id| self.session.project().slot_of(id)).map(|s| TrackSlot { index: s.index + 1, ..s });
        let count = self.session.project().tracks.len();
        let colours = self.theme.tracks.clone();
        let parts = song.tracks.len();
        let result = self.session.edit("Import MIDI", |t| {
            // First, so that what is there moves and the new items do not.
            if let Some((stretch, beats, _)) = &inserted {
                moody_core::insert_time(t, at, &stretch.map, *beats)?;
            } else if let Some(map) = tempo {
                moody_core::retime(t, |old| {
                    *old = map;
                    Ok(())
                })?;
            }
            for (n, (part, landing)) in song.tracks.into_iter().zip(landings).enumerate() {
                let item = Item::new_midi(part.clip, landing.start, landing.len);
                let lane = match landing.onto {
                    // On a track that is there it lands as a recording does (R-5).
                    Onto::Track(id) => {
                        moody_core::land(t, id, item)?;
                        continue;
                    }
                    Onto::New { name, .. } => {
                        let mut track = Track::new(name);
                        let index = slot.map_or(count + n, |s| s.index);
                        let [r, g, b] = colours[index % colours.len()];
                        track.props.colour = Some(Colour(r, g, b));
                        track.props.midi_in = Some(MidiIn::default());
                        let lane = track.lanes[0].id;
                        let here = slot.unwrap_or(TrackSlot { parent: Parent::Root, index: count + n });
                        t.apply(Op::InsertTrack { slot: here, track })?;
                        slot = Some(TrackSlot { index: here.index + 1, ..here });
                        lane
                    }
                };
                t.apply(Op::InsertItem { lane, item })?;
            }
            Ok(())
        });
        match result {
            Ok(()) => {
                let s = if parts == 1 { "" } else { "s" };
                // What the splice had to say (a bar of another length at the join) too.
                let note = self.session.view_mut().note.take().map_or_else(String::new, |note| format!("; {note}"));
                self.message = format!("imported “{file}”: {parts} MIDI item{s}{said}{note}");
                let (_, beats, _) = inserted?;
                let tempo = self.tempo();
                Some(tempo.secs_at(moody_model::ripple::tidy_beat(tempo.beat_at(at) + beats)))
            }
            Err(e) => {
                self.message = e.to_string();
                None
            }
        }
    }

    /// Where each track of `song`, from `path`, lands at `at`: the first on `onto` when it
    /// takes MIDI, the others (all of them otherwise) on new tracks under it, or at the end.
    /// Its length is by `tempo`, the map it is imported with, else the project's.
    pub(crate) fn midi_landings(
        &self,
        path: &Path,
        song: &Song,
        at: f64,
        onto: Option<TrackId>,
        tempo: Option<&TempoMap>,
    ) -> Vec<Landing> {
        let stem = path.file_stem().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let at = at.max(0.0);
        let tempo = tempo.cloned().unwrap_or_else(|| self.tempo());
        let beat = tempo.beat_at(at);
        let onto = onto.filter(|id| self.session.project().track(*id).is_some_and(Track::takes_midi));
        let parts = song.tracks.len();
        let landing = |(n, part): (usize, &moody_model::smf::Part)| {
            let ticks = part_ticks(song, part);
            let len = tempo.secs_at(beat + ticks as f64 / PPQ as f64) - at;
            let onto = match (n, onto) {
                (0, Some(id)) => Onto::Track(id),
                _ => {
                    let name = match part.name.trim() {
                        "" if parts == 1 => stem.clone(),
                        "" => format!("{stem} {}", n + 1),
                        name => name.to_string(),
                    };
                    Onto::New { name, under: onto }
                }
            };
            Landing { start: at, len, onto }
        };
        song.tracks.iter().enumerate().map(landing).collect()
    }
}
