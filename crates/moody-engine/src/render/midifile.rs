//! What a `.mid` of a track or of the project holds (I-7, N-6): what plays, as playback
//! has it (`crate::midi::plan`), in the model's ticks counted from the range's start.
//!
//! - A track plays what `Track::played_midi` says it plays, which is what the engine's plan
//!   reads too: without takes each item's notes that start in it, each ended at its end at
//!   the latest; where pieces of takes meet, what playback does at the cut
//!   (`moody_model::played`): a held note ends on it, a note the incoming take played
//!   early within the pickup window is picked up on it, the controllers are chased into
//!   the incoming take's state, and a pedal down on both sides is lifted and pressed
//!   again. Muted items are left out; items that overlap are cut in the middle of the
//!   overlap (MIDI does not crossfade). An item's gain is heard as velocity, scaled as
//!   playback scales it.
//! - Every event is on the project's tick nearest to where it plays: for a note of an
//!   item that is the tick its item has it on, counted from the item's origin.
//! - A range is cut and counted from its start: a note starting before it is not heard (it
//!   is not chased, as playback does not), one running past its end ends there. The
//!   controllers, pitch bend, pressure and program (with its bank) last set before the start
//!   are written at tick 0, as playback chases them on a seek; one the range itself sets
//!   at its start is written instead.
//! - Track mute and solo are the mix's, not the part's: a track's `.mid` has its notes
//!   whether or not the track is muted.
//! - The conductor has the tempo in force at the range's start and the changes in it (a
//!   ramp as steps a 32nd note apart, each at the average tempo of its stretch, so every
//!   step lands at its time), the signature in force and those in it, and the sections and
//!   markers that begin in it, by name.

use moody_model::smf::{Part, Song};
use moody_model::{Clip, Control, ControlKind, Note, PPQ, Project, TempoMap, Track};

/// The ticks of a ramp's steps: a 32nd note.
const RAMP_STEP: f64 = PPQ as f64 / 8.0;

/// The tick of a time on the timeline, from the song's start.
fn tick_of(tempo: &TempoMap, secs: f64) -> i64 {
    (tempo.beat_at(secs) * PPQ as f64).round() as i64
}

/// Whether a track has MIDI to export: a MIDI item on any lane, or a controller lane with
/// something in it (I-4: a pedal's programs and snapshots with no notes at all).
pub fn has_midi(track: &Track) -> bool {
    track.items().any(|i| i.is_midi())
        || track.automation.lanes.iter().any(|l| l.target.control().is_some() && !l.points.is_empty() && !l.bypass)
}

/// `clip`, what the items of `track` play from `from` to `to`, with what the track's
/// controller lanes send there (as playback sends it: `midi_lanes`), their last values
/// before the range at its start; and, for a track that plays to a hardware port, every
/// event on the port's channel, as it is sent there.
fn with_lanes(mut clip: Clip, track: &Track, tempo: &TempoMap, from: f64, to: f64) -> Clip {
    let (lo, hi) = (tick_of(tempo, from), tick_of(tempo, to));
    let (mut notes, mut controls) = (clip.notes.clone(), clip.controls.clone());
    let control = |at: i64, kind: ControlKind, value: u32| match kind {
        ControlKind::Program { .. } => {
            let (bank, program) = moody_model::midi::program_of(value as f64);
            Control { at, ch: 0, kind: ControlKind::Program { bank }, value: program as u16 }
        }
        kind => Control { at, ch: 0, kind, value: value.min(Control::max(kind) as u32) as u16 },
    };
    let mut chased: Vec<Control> = Vec::new();
    let mut inside: Vec<Control> = Vec::new();
    for (secs, kind, value) in crate::midi_lanes::values(&track.automation) {
        let at = tick_of(tempo, secs);
        let c = control((at - lo).max(0), kind, value);
        if at >= hi {
            continue;
        } else if at >= lo {
            inside.push(c);
        } else {
            chased.retain(|k| slot(k) != slot(&c));
            chased.push(c);
        }
    }
    // What a lane sets at the range's start is written instead of what it held before.
    chased.retain(|k| !inside.iter().any(|c| c.at == 0 && slot(c) == slot(k)));
    // Where an item's event and a lane set the same thing at the same tick, playback sends
    // the item's and then the lane's, which wins: the file holds the winner alone, since a
    // clip keeps no order within a tick.
    controls.retain(|c| !chased.iter().chain(&inside).any(|l| l.at == c.at && slot(l) == (0, slot(c).1, slot(c).2)));
    controls.extend(chased);
    controls.extend(inside);
    if let Some(out) = &track.props.midi_out {
        notes.iter_mut().for_each(|n| n.ch = out.channel & 15);
        controls.iter_mut().for_each(|c| c.ch = out.channel & 15);
    }
    if notes == clip.notes && controls == clip.controls {
        return clip;
    }
    controls.sort_by_key(|c| c.at);
    clip = Clip::new(notes, controls);
    clip
}

/// Where a controller event's value is kept in a chase: by channel and what it sets.
fn slot(c: &Control) -> (u8, u8, u8) {
    match c.kind {
        ControlKind::Cc(n) => (c.ch, 0, n),
        ControlKind::PitchBend => (c.ch, 1, 0),
        ControlKind::Pressure => (c.ch, 2, 0),
        ControlKind::Program { .. } => (c.ch, 3, 0),
    }
}

/// What `track` plays from `from` to `to` seconds, in ticks from `from`'s.
pub fn played(track: &Track, tempo: &TempoMap, from: f64, to: f64) -> Clip {
    let (lo, hi) = (tick_of(tempo, from), tick_of(tempo, to));
    let played = track.played_midi(None, tempo);
    // The range is cut in ticks, as `Played::range` cuts in seconds: an event a rounding
    // error before the range's start is on its tick all the same.
    let mut notes: Vec<Note> = Vec::new();
    for n in &played.notes {
        let (on, off) = (tick_of(tempo, n.on), tick_of(tempo, n.off).min(hi));
        if on >= lo && on < hi {
            notes.push(Note { at: on - lo, len: (off - on).max(1), vel: n.vel, ..n.note });
        }
    }
    // In order of time, and in one tick the order they are played in.
    let controls: Vec<(i64, Control)> = played.controls.iter().map(|c| (tick_of(tempo, c.at), c.control)).collect();
    // The last value of each before the range.
    let mut chased: Vec<Control> = Vec::new();
    for (_, c) in controls.iter().filter(|(at, _)| *at < lo) {
        match chased.iter_mut().find(|k| slot(k) == slot(c)) {
            Some(k) => *k = Control { at: 0, ..*c },
            None => chased.push(Control { at: 0, ..*c }),
        }
    }
    let inside = controls.iter().filter(|(at, _)| *at >= lo && *at < hi).map(|(at, c)| Control { at: at - lo, ..*c });
    let inside: Vec<Control> = inside.collect();
    chased.retain(|k| !inside.iter().any(|c| c.at == 0 && slot(c) == slot(k)));
    Clip::new(notes, chased.into_iter().chain(inside).collect())
}

/// The tempo as a list of steps, beat and bpm: a step point as it is, a ramp cut into steps
/// a 32nd note apart, each at the tempo that takes it from its start to its end in the time
/// the ramp does.
fn steps(tempo: &TempoMap) -> Vec<(f64, f64)> {
    let points = tempo.points();
    let mut out = Vec::new();
    for (n, p) in points.iter().enumerate() {
        match points.get(n + 1).filter(|_| p.ramp) {
            Some(next) => {
                let span = next.beat - p.beat;
                let count = ((span * PPQ as f64) / RAMP_STEP).ceil().max(1.0) as usize;
                for k in 0..count {
                    let (b0, b1) = (p.beat + span * k as f64 / count as f64, p.beat + span * (k + 1) as f64 / count as f64);
                    let secs = tempo.secs_at(b1) - tempo.secs_at(b0);
                    out.push((b0, if secs > 0.0 { 60.0 * (b1 - b0) / secs } else { p.bpm }));
                }
            }
            None => out.push((p.beat, p.bpm)),
        }
    }
    out
}

/// What a `.mid` of `tracks` of `project` from `from` to `to` seconds holds, under the
/// title `title`.
pub fn song(project: &Project, tracks: &[&Track], title: &str, from: f64, to: f64) -> Song {
    let tempo = &project.props.tempo;
    let (b0, b1) = (tempo.beat_at(from), tempo.beat_at(to));
    let lo = (b0 * PPQ as f64).round() as i64;
    let tick = |beat: f64| (beat * PPQ as f64).round() as i64 - lo;
    let near = 1e-9;

    let mut out = Song { title: title.to_string(), len: tick(b1), ..Song::default() };
    for (beat, bpm) in steps(tempo) {
        if beat <= b0 + near {
            out.tempo = vec![(0, bpm)];
        } else if beat < b1 - near && out.tempo.last().is_none_or(|t| t.1 != bpm) {
            out.tempo.push((tick(beat), bpm));
        }
    }
    for sig in tempo.signatures() {
        let beat = tempo.beat_of_bar(sig.bar);
        if beat <= b0 + near {
            out.signatures = vec![(0, sig.beats_per_bar, sig.beat_unit)];
        } else if beat < b1 - near {
            out.signatures.push((tick(beat), sig.beats_per_bar, sig.beat_unit));
        }
    }
    for s in project.props.sections.iter().filter(|s| s.start >= from - near && s.start < to - near) {
        out.markers.push((tick(tempo.beat_at(s.start)).max(0), s.name.clone()));
    }
    let part = |t: &&Track| Part { name: t.props.name.clone(), clip: with_lanes(played(t, tempo, from, to), t, tempo, from, to) };
    out.tracks = tracks.iter().map(part).collect();
    out
}

/// What a `.mid` of an arrangement holds (O-9): the song of each stretch of `route`, one
/// after another. Each stretch is cut as a range is, so a note held at a jump ends there,
/// and what the controllers and the program were set to before a stretch is written at
/// its start, as playback chases them at a jump. The tempo and the signature in force are
/// written where a stretch begins when they differ from what went before.
pub fn song_of_route(project: &Project, tracks: &[&Track], title: &str, route: &[(f64, f64)]) -> Song {
    let mut out = Song { title: title.to_string(), ..Song::default() };
    out.tracks = tracks.iter().map(|t| Part { name: t.props.name.clone(), clip: Clip::new(Vec::new(), Vec::new()) }).collect();
    let mut clips: Vec<(Vec<Note>, Vec<Control>)> = vec![(Vec::new(), Vec::new()); tracks.len()];
    for (from, to) in route {
        let part = song(project, tracks, title, *from, *to);
        let at = out.len;
        for (tick, bpm) in part.tempo {
            if out.tempo.last().is_none_or(|t| t.1 != bpm) {
                out.tempo.push((at + tick, bpm));
            }
        }
        for (tick, beats, unit) in part.signatures {
            if out.signatures.last().is_none_or(|s| (s.1, s.2) != (beats, unit)) {
                out.signatures.push((at + tick, beats, unit));
            }
        }
        out.markers.extend(part.markers.into_iter().map(|(tick, name)| (at + tick, name)));
        for (clip, track) in clips.iter_mut().zip(part.tracks) {
            clip.0.extend(track.clip.notes.iter().map(|n| Note { at: n.at + at, ..*n }));
            clip.1.extend(track.clip.controls.iter().map(|c| Control { at: c.at + at, ..*c }));
        }
        out.len += part.len;
    }
    for (part, (notes, controls)) in out.tracks.iter_mut().zip(clips) {
        part.clip = Clip::new(notes, controls);
    }
    out
}

/// The tracks a source's `.mid` holds: those with MIDI among `root` and all under it, in
/// the order of the tree.
pub fn tracks_under(root: &[Track]) -> Vec<&Track> {
    let mut out = Vec::new();
    fn walk<'a>(tracks: &'a [Track], out: &mut Vec<&'a Track>) {
        for t in tracks {
            if has_midi(t) {
                out.push(t);
            }
            walk(&t.children, out);
        }
    }
    walk(root, &mut out);
    out
}

/// Whether a track has no sound of its own to render: it has MIDI but nothing here to play
/// it (it plays to a hardware port, `midi_out`, whatever is in its chain: its instrument
/// gets none of its MIDI then; or no plug-in in its chain is not bypassed: there is no
/// built-in instrument, so it plays nowhere), and no audio, click, children or sends into
/// it that could sound instead. Its cell writes a `.mid` and no audio, rather than a file
/// of silence.
pub fn no_audio(project: &Project, track: &Track) -> bool {
    let plugin = track.props.midi_out.is_none()
        && track.props.fx.iter().any(|s| !track.props.fx_out(s) && matches!(s.kind, moody_model::FxKind::Plugin { .. }));
    let sound = track.items().any(|i| !i.is_midi());
    let fed = project.tracks_flat().iter().any(|(t, _)| t.props.sends.iter().any(|s| s.to == track.id));
    has_midi(track) && !plugin && !sound && track.children.is_empty() && !fed && track.props.freeze.is_none()
}

/// The tracks the `.mid` of `source` holds (`tracks_under`): every track with MIDI for the
/// master, the track and those under it for a track.
pub fn tracks_of(project: &Project, source: super::Source) -> Vec<&Track> {
    match source {
        super::Source::Master => tracks_under(&project.tracks),
        super::Source::Track(id) => {
            let flat = project.tracks_flat();
            flat.into_iter().find(|(t, _)| t.id == id).map_or_else(Vec::new, |(t, _)| tracks_under(std::slice::from_ref(t)))
        }
    }
}
