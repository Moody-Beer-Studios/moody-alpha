//! What the assistant is told, as text: the song, what a conversation is on, and an
//! analysis of the audio and the MIDI there. Never the audio itself. The same words answer
//! the tools `describe` and `analyse`, here and in `moody mcp`.

use moody_core::Session;
use moody_model::{Content, Item, Project, Target, TempoMap, Track, key_at_bar};
use std::fmt::Write;

/// The most of each kind listed: hits, notes. A long item says how many more there are.
const MOST: usize = 48;
/// Hits weaker than this are left out, as the timeline's markers leave them out.
const STRENGTH: f32 = 0.35;
/// The grid the hits are measured against: sixteenths.
const GRID: f64 = 4.0;

/// Where `secs` is, as a musician counts: "bar 5 beat 2.50".
pub fn bar_beat(tempo: &TempoMap, secs: f64) -> String {
    let (bar, within) = tempo.bar_at(tempo.beat_at(secs.max(0.0)));
    format!("bar {} beat {:.2}", bar + 1, within + 1.0)
}

fn bars(tempo: &TempoMap, start: f64, end: f64) -> String {
    let bar = |secs: f64| tempo.bar_at_secs(secs).floor() as u32 + 1;
    match (bar(start), bar((end - 1e-6).max(start))) {
        (p, q) if q > p => format!("bars {p}–{q}"),
        (p, _) => format!("bar {p}"),
    }
}

/// "A3", "C#4": MIDI pitch 60 is C4.
pub fn pitch_name(pitch: i32) -> String {
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    format!("{}{}", NAMES[pitch.rem_euclid(12) as usize], pitch.div_euclid(12) - 1)
}

/// The song: its length, tempo, signature, key, sections and tracks.
pub fn song(session: &Session) -> String {
    let project = session.project();
    let tempo = &project.props.tempo;
    let mut out = String::new();
    let end = project.end();
    let _ = writeln!(out, "The song is {:.1} s long, {} bars.", end, tempo.bar_at_secs(end).ceil() as u32);
    let points = tempo.points();
    match points {
        [one] => _ = writeln!(out, "Tempo: {:.1} BPM throughout.", one.bpm),
        _ => {
            let listed: Vec<String> =
                points.iter().map(|p| format!("{:.1} BPM from {}", p.bpm, bar_beat(tempo, tempo.secs_at(p.beat)))).collect();
            let _ = writeln!(out, "Tempo: {}.", listed.join(", "));
        }
    }
    let signatures: Vec<String> =
        tempo.signatures().iter().map(|s| format!("{}/{} from bar {}", s.beats_per_bar, s.beat_unit, s.bar + 1)).collect();
    let _ = writeln!(out, "Signature: {}.", signatures.join(", "));
    if !project.props.keys.is_empty() {
        let keys: Vec<String> = project.props.keys.iter().map(|k| format!("{} from bar {}", k.key.name(), k.bar + 1)).collect();
        let _ = writeln!(out, "Key: {}.", keys.join(", "));
    }
    if !project.props.sections.is_empty() {
        let _ = writeln!(out, "Sections:");
        for s in &project.props.sections {
            let _ = writeln!(out, "- {} ({})", s.name, bars(tempo, s.start, s.end()));
        }
    }
    let _ = writeln!(out, "Tracks:");
    for (track, depth) in project.tracks_flat() {
        let items: Vec<&Item> = track.lanes.iter().flat_map(|l| l.items.iter()).collect();
        let kind = if !track.children.is_empty() {
            "folder"
        } else if items.iter().any(|i| i.is_midi()) {
            "MIDI"
        } else {
            "audio"
        };
        let _ = writeln!(
            out,
            "{}- {} ({kind}, {} item{}, fader {:+.1} dB{}{})",
            "  ".repeat(depth),
            track.props.name,
            items.len(),
            if items.len() == 1 { "" } else { "s" },
            track.props.gain_db,
            if track.props.mute { ", muted" } else { "" },
            if track.props.solo { ", soloed" } else { "" },
        );
    }
    out
}

/// What `on` is, in a few words: "the track \"Gtr\"", "bars 3–6", "the item \"Vox 1\" (id …) on \"Vox\"".
pub fn what(session: &Session, on: &Target) -> String {
    let project = session.project();
    let tempo = &project.props.tempo;
    match on {
        Target::Song => "the song as a whole".into(),
        Target::Track { track } => {
            project.track(*track).map_or("a track that was deleted".into(), |t| format!("the track \"{}\"", t.props.name))
        }
        Target::Section { section } => match project.props.sections.iter().find(|s| s.id == *section) {
            Some(s) => format!("the section \"{}\" ({})", s.name, bars(tempo, s.start, s.end())),
            None => "a section that was removed".into(),
        },
        Target::Bar { at } => bar_beat(tempo, moody_core::secs_at(tempo, *at)),
        Target::Stretch { start, end } => bars(tempo, moody_core::secs_at(tempo, *start), moody_core::secs_at(tempo, *end)),
        Target::Items { items } => {
            let named: Vec<String> = items
                .iter()
                .map(|id| match project.item(*id) {
                    Some(f) => {
                        let name = f.item.name.clone().unwrap_or_else(|| f.track.props.name.clone());
                        format!(
                            "the item \"{name}\" (id {id}) on \"{}\", {}",
                            f.track.props.name,
                            bars(tempo, f.item.start, f.item.end())
                        )
                    }
                    None => "an item that was deleted".into(),
                })
                .collect();
            named.join("; ")
        }
    }
}

/// What `on` is, with an analysis of what is there.
pub fn on(session: &Session, on: &Target) -> String {
    let project = session.project();
    let tempo = &project.props.tempo;
    match on {
        Target::Song => format!("The conversation is on the song as a whole.\n\n{}", song(session)),
        Target::Track { track } => match project.track(*track) {
            Some(t) => {
                let mut out = format!("The conversation is on the track \"{}\".\n", t.props.name);
                for item in t.lanes.iter().flat_map(|l| l.items.iter()).filter(|i| !i.mute) {
                    out.push('\n');
                    out.push_str(&self::item(session, t, item));
                }
                out
            }
            None => "The conversation is on a track that was deleted.".into(),
        },
        Target::Section { section } => match project.props.sections.iter().find(|s| s.id == *section) {
            Some(s) => format!(
                "The conversation is on the section \"{}\", {}.\n\n{}",
                s.name,
                bars(tempo, s.start, s.end()),
                stretch(session, s.start, s.end())
            ),
            None => "The conversation is on a section that was removed.".into(),
        },
        Target::Bar { at } => {
            let secs = moody_core::secs_at(tempo, *at);
            let bar = tempo.bar_at_secs(secs).floor().max(0.0) as u32;
            let (start, end) = (tempo.bar_start_secs(bar), tempo.bar_start_secs(bar + 1));
            format!("The conversation is on a place in the song: {}.\n\n{}", bar_beat(tempo, secs), stretch(session, start, end))
        }
        Target::Stretch { start, end } => {
            let (a, b) = (moody_core::secs_at(tempo, *start), moody_core::secs_at(tempo, *end));
            format!("The conversation is on {} ({a:.2} s to {b:.2} s).\n\n{}", bars(tempo, a, b), stretch(session, a, b))
        }
        Target::Items { items } => {
            let mut out = String::from("The conversation is on these items:\n");
            for id in items {
                match project.item(*id) {
                    Some(found) => {
                        out.push('\n');
                        out.push_str(&item(session, found.track, found.item));
                    }
                    None => out.push_str("\n(an item that was deleted)\n"),
                }
            }
            out
        }
    }
}

/// What plays from `start` to `end`: the items of every track there, each analysed.
pub fn stretch(session: &Session, start: f64, end: f64) -> String {
    let project = session.project();
    let mut out = String::from("What plays there:\n");
    let mut any = false;
    for (track, _) in project.tracks_flat() {
        for item in track.lanes.iter().flat_map(|l| l.items.iter()) {
            if item.mute || item.end() <= start || item.start >= end {
                continue;
            }
            any = true;
            out.push('\n');
            out.push_str(&within(session, track, item, start.max(item.start), end.min(item.end())));
        }
    }
    if !any {
        out.push_str("Nothing.\n");
    }
    out
}

/// An item, analysed whole.
pub fn item(session: &Session, track: &Track, item: &Item) -> String {
    within(session, track, item, item.start, item.end())
}

/// An item, analysed from `from` to `to` on the timeline.
fn within(session: &Session, track: &Track, item: &Item, from: f64, to: f64) -> String {
    let project = session.project();
    let tempo = &project.props.tempo;
    let mut out = String::new();
    let name = item.name.clone().unwrap_or_else(|| match &item.content {
        Content::Audio { source, .. } => {
            project.source(*source).map_or("audio".into(), |s| file_name(std::path::Path::new(&s.path)))
        }
        Content::Midi(_) => "MIDI".into(),
        Content::Click(_) => "click".into(),
    });
    let kind = match &item.content {
        Content::Audio { .. } => "audio",
        Content::Midi(_) => "MIDI",
        Content::Click(_) => "click",
    };
    let _ = writeln!(
        out,
        "Item \"{name}\" (id {}) on track \"{}\": {kind}, {} to {} ({:.2} s), gain {:+.1} dB.",
        item.id,
        track.props.name,
        bar_beat(tempo, item.start),
        bar_beat(tempo, item.end()),
        item.len,
        item.gain_db
    );
    let mut marks = Vec::new();
    if item.fade_in.len > 0.0 {
        marks.push(format!("fade in {:.0} ms", item.fade_in.len * 1e3));
    }
    if item.fade_out.len > 0.0 {
        marks.push(format!("fade out {:.0} ms", item.fade_out.len * 1e3));
    }
    if !item.warp.is_empty() {
        marks.push("warped".into());
    }
    if item.reversed {
        marks.push("reversed".into());
    }
    if !marks.is_empty() {
        let _ = writeln!(out, "It has {}.", marks.join(", "));
    }
    match &item.content {
        Content::Audio { source, .. } => audio(session, item, *source, from, to, &mut out),
        Content::Midi(midi) => {
            let heard = midi.heard(item.start, item.end(), tempo);
            let notes: Vec<_> = heard.iter().filter(|(on, _, _)| *on >= from - 1e-9 && *on < to).collect();
            let _ = writeln!(out, "{} notes heard here (place, pitch, velocity, length):", notes.len());
            for (on, off, note) in notes.iter().take(MOST) {
                let _ = writeln!(
                    out,
                    "- {} {} vel {} {:.0} ms",
                    bar_beat(tempo, *on),
                    pitch_name(note.pitch as i32),
                    note.vel,
                    (off - on) * 1e3
                );
            }
            more(&mut out, notes.len());
        }
        Content::Click(_) => {}
    }
    out
}

fn audio(session: &Session, item: &Item, source: moody_model::SourceId, from: f64, to: f64, out: &mut String) {
    let project = session.project();
    let tempo = &project.props.tempo;
    let Some(analysis) = session.analysis(source) else {
        let _ = writeln!(out, "Its analysis is not done yet.");
        return;
    };
    let rate = analysis.rate as f64;
    let frame = |t: f64| item.source_at(t).map(|s| s * rate);
    let gain = 10f64.powf(item.gain_db / 20.0);

    // The level bar by bar, as heard through the item's gain.
    let first = tempo.bar_at_secs(from).floor().max(0.0) as u32;
    let mut levels = Vec::new();
    let mut bar = first;
    while tempo.bar_start_secs(bar) < to && levels.len() < MOST {
        let (a, b) = (tempo.bar_start_secs(bar).max(from), tempo.bar_start_secs(bar + 1).min(to));
        if let (Some(fa), Some(fb)) = (frame(a), frame(b)) {
            let (lo, hi) = if fa <= fb { (fa, fb) } else { (fb, fa) };
            let lufs = analysis.levels.loudness(lo, hi, |_| gain);
            levels.push(if lufs > -70.0 { format!("bar {} {lufs:.1}", bar + 1) } else { format!("bar {} silent", bar + 1) });
        }
        bar += 1;
    }
    if !levels.is_empty() {
        let _ = writeln!(out, "Loudness by bar, LUFS: {}.", levels.join(", "));
    }

    // The hits, and how far each lies from the nearest sixteenth.
    let hits: Vec<(f64, f64)> = analysis
        .onsets
        .iter()
        .filter(|o| o.strength >= STRENGTH)
        .filter_map(|o| item.time_of_source(o.frame as f64 / rate))
        .filter(|t| *t >= from && *t < to)
        .map(|t| {
            let beat = tempo.beat_at(t);
            let grid = (beat * GRID).round() / GRID;
            (t, (t - tempo.secs_at(grid)) * 1e3)
        })
        .collect();
    if !hits.is_empty() {
        let mut offs: Vec<f64> = hits.iter().map(|(_, ms)| *ms).collect();
        offs.sort_by(f64::total_cmp);
        let median = offs[offs.len() / 2];
        let mean_abs = offs.iter().map(|ms| ms.abs()).sum::<f64>() / offs.len() as f64;
        let _ = writeln!(
            out,
            "{} hits against the sixteenth grid: median {:+.0} ms (late is +), on average {:.0} ms off. Each (place, ms off):",
            hits.len(),
            median,
            mean_abs
        );
        for (t, ms) in hits.iter().take(MOST) {
            let _ = writeln!(out, "- {} {ms:+.0}", bar_beat(tempo, *t));
        }
        more(out, hits.len());
    }

    // The notes sung, where the pitch was found.
    if let Some(sung) = session.sung(source) {
        let notes: Vec<_> = sung
            .notes
            .iter()
            .filter_map(|n| item.time_of_source(n.from).map(|t| (t, n)))
            .filter(|(t, _)| *t >= from && *t < to)
            .collect();
        if !notes.is_empty() {
            let _ = writeln!(out, "{} sung notes (place, pitch, cents off it, length):", notes.len());
            for (t, n) in notes.iter().take(MOST) {
                let pitch = n.centre.round();
                let _ = writeln!(
                    out,
                    "- {} {} {:+.0} c {:.0} ms",
                    bar_beat(tempo, *t),
                    pitch_name(pitch as i32),
                    (n.centre - pitch) * 100.0,
                    (n.to - n.from) * 1e3
                );
            }
            more(out, notes.len());
        }
    } else if session.pitch(source).is_none() {
        let _ = writeln!(out, "Its pitch has not been found (the Editor's Pitch view finds it).");
    }
    let _ = project;
}

fn more(out: &mut String, count: usize) {
    if count > MOST {
        let _ = writeln!(out, "… and {} more.", count - MOST);
    }
}

fn file_name(path: &std::path::Path) -> String {
    path.file_stem().map_or_else(|| "audio".into(), |s| s.to_string_lossy().into_owned())
}

/// The key in force at `secs`, if the song has one.
pub fn key_at(project: &Project, secs: f64) -> Option<String> {
    let bar = project.props.tempo.bar_at_secs(secs).floor().max(0.0) as u32;
    key_at_bar(&project.props.keys, bar).map(|k| k.key.name())
}
