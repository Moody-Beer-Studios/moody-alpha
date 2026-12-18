//! MIDI files of what plays (I-7, N-6): a track's `.mid` holds what the engine plays to its
//! instrument (checked against the test synth's ears: windows, trims, mutes, gain, overlap,
//! a comp across takes); a range is cut and rebased with its controllers chased and the
//! tempo map from it; a render job writes `.mid` files under the names it shows, beside or
//! instead of the audio; an exported file passes a structural check written here.

use crate::midi::{Song as Keys, synth_slot};
use moody_engine::render::smf::{Part, Song};
use moody_engine::render::{
    FileKind, Job, MidiFiles, Outcome, Progress, Range, Scope, Settings, Source, file_names, run, song as song_of, song_of_route,
};
use moody_engine::{Media, Rack};
use moody_model::*;
use std::sync::Arc;

/// At 120 bpm a tick is 1/1920 s: 25 frames at 48 kHz.
const FRAMES_PER_TICK: u64 = 25;

fn note(at: i64, len: i64, pitch: u8, vel: u8) -> Note {
    Note::new(at, len, pitch, vel)
}

fn cc(at: i64, n: u8, value: u16) -> Control {
    Control { at, ch: 0, kind: ControlKind::Cc(n), value }
}

/// The messages of a part as (frame, bytes) at 120 bpm, sorted.
fn messages(clip: &Clip) -> Vec<(u64, Vec<u8>)> {
    let mut out = Vec::new();
    for n in &clip.notes {
        out.push((n.at as u64 * FRAMES_PER_TICK, vec![0x90 | n.ch, n.pitch, n.vel]));
        out.push((n.end() as u64 * FRAMES_PER_TICK, vec![0x80 | n.ch, n.pitch, n.off_vel]));
    }
    for c in &clip.controls {
        for m in smf::control_messages(c) {
            out.push((c.at as u64 * FRAMES_PER_TICK, m));
        }
    }
    out.sort();
    out
}

/// What the synth heard, as (frame, bytes), sorted; two-byte messages without their pad.
fn heard(keys: &Keys) -> Vec<(u64, Vec<u8>)> {
    let mut out: Vec<(u64, Vec<u8>)> = keys
        .log()
        .into_iter()
        .map(|(frame, b)| (frame, if matches!(b[0] & 0xf0, 0xc0 | 0xd0) { b[..2].to_vec() } else { b.to_vec() }))
        .collect();
    out.sort();
    out
}

fn track_of(keys: &Keys) -> &Track {
    keys.project.track(keys.track).unwrap()
}

#[test]
fn a_tracks_file_holds_what_its_instrument_hears() {
    let mut keys = Keys::new();
    // An item at 0.3 s (beat 0.6), two beats long, 6 dB down: a note on its first beat, one
    // cut by its end, one past its end that is not heard, and controllers.
    let clip = Clip::new(
        vec![note(0, PPQ, 60, 100), note(PPQ + PPQ / 2, 2 * PPQ, 62, 90), note(3 * PPQ, PPQ, 64, 80)],
        vec![cc(0, 7, 90), Control { at: PPQ, ch: 0, kind: ControlKind::Program { bank: Some(129) }, value: 3 }],
    );
    let a = keys.item(clip, 0.3, 1.0);
    let mut item = keys.project.item(a).unwrap().item.clone();
    item.gain_db = -6.0;
    Op::SetItem(item).apply(&mut keys.project).unwrap();
    // A muted item: not heard.
    let muted = keys.item(Clip::new(vec![note(0, PPQ, 70, 100)], vec![]), 1.5, 0.5);
    let mut item = keys.project.item(muted).unwrap().item.clone();
    item.mute = true;
    Op::SetItem(item).apply(&mut keys.project).unwrap();
    // Trimmed: its clip's origin half a second before its start, so its first note is cut
    // away and its second plays.
    let trimmed = keys.item(Clip::new(vec![note(0, PPQ / 2, 72, 100), note(PPQ, PPQ / 2, 74, 100)], vec![]), 2.5, 1.0);
    let mut item = keys.project.item(trimmed).unwrap().item.clone();
    let Content::Midi(midi) = &mut item.content else { unreachable!() };
    midi.offset = 0.5;
    Op::SetItem(item).apply(&mut keys.project).unwrap();
    // Overlapping it by half a second: MIDI does not crossfade, so the cut is in the middle
    // of the overlap, and the note on the later item's start is picked up there.
    keys.item(Clip::new(vec![note(0, PPQ, 76, 50)], vec![cc(PPQ / 4, 64, 127)]), 3.0, 1.0);

    let project = &keys.project;
    let tempo = &project.props.tempo;
    let part = moody_engine::render::midifile::played(track_of(&keys), tempo, 0.0, 5.0);
    let pitches: Vec<(i64, i64, u8, u8)> = part.notes.iter().map(|n| (n.at, n.len, n.pitch, n.vel)).collect();
    assert_eq!(
        pitches,
        vec![
            (576, 960, 60, 50),                // 100 at −6 dB
            (576 + 1440, 1920 - 1440, 62, 45), // cut at the item's end (beat 2.6)
            (4800, 480, 74, 100),              // the trimmed item's second note
            (6240, 480, 76, 50),               // the item over it, from the cut
        ]
    );
    let _ = keys.render(5.0);
    assert_eq!(heard(&keys), messages(&part), "the file holds what the instrument heard");
}

/// Puts a second take, of `clip` from 0 to 4 s, on a lane of its own under the track's
/// first, and has it play from `from` to `to`, as a swipe does.
fn second_take(keys: &mut Keys, clip: Clip, from: f64, to: f64) {
    let tempo = keys.project.props.tempo.clone();
    let track = keys.project.tracks.iter_mut().find(|t| t.id == keys.track).unwrap();
    let mut lane = Lane::new("Take 2");
    lane.items.push(Item { mute: true, ..Item::new_midi(clip, 0.0, 4.0) });
    let id = lane.id;
    track.lanes.push(lane);
    let reach = Reach { secs: &|_| 0.0, tempo: &tempo, overhang: 0.0 };
    track.activate(id, from, to, true, true, &reach);
}

#[test]
fn a_choice_across_takes_exports_what_plays() {
    let mut keys = Keys::new();
    // The first lane plays C on every beat for 4 s, the take plays G; the take is chosen
    // from 1.2 s to 2.2 s (beats 2.4 to 4.4, between the notes).
    let beats = |pitch| Clip::new((0..8).map(|b| note(b * PPQ, PPQ / 4, pitch, 100)).collect(), vec![]);
    keys.item(beats(60), 0.0, 4.0);
    second_take(&mut keys, beats(67), 1.2, 2.2);
    let tempo = keys.project.props.tempo.clone();
    let part = moody_engine::render::midifile::played(track_of(&keys), &tempo, 0.0, 4.0);
    let pitches: Vec<(i64, u8)> = part.notes.iter().map(|n| (n.at / PPQ, n.pitch)).collect();
    assert_eq!(pitches, vec![(0, 60), (1, 60), (2, 60), (3, 67), (4, 67), (5, 60), (6, 60), (7, 60)]);
    let _ = keys.render(4.0);
    assert_eq!(heard(&keys), messages(&part), "as the instrument heard it");

    // A cut on a note: it belongs to the piece that plays at its start, once, as in
    // playback.
    let track = keys.project.tracks.iter_mut().find(|t| t.id == keys.track).unwrap();
    let cut = *track.cuts().iter().find(|c| (c.at - 1.2).abs() < 1e-9).unwrap();
    track.move_cut(cut.left, cut.right, 1.0, &Reach { secs: &|_| 0.0, tempo: &tempo, overhang: 0.0 });
    let part = moody_engine::render::midifile::played(track_of(&keys), &tempo, 0.0, 4.0);
    let at_two: Vec<u8> = part.notes.iter().filter(|n| n.at == 2 * PPQ).map(|n| n.pitch).collect();
    assert_eq!(at_two, vec![67]);
    keys.clear_log();
    let _ = keys.render(4.0);
    assert_eq!(heard(&keys), messages(&part), "as the instrument heard it");
}

#[test]
fn a_file_across_a_cut_between_takes_holds_the_pickup_and_the_chase_the_instrument_hears() {
    let mut keys = Keys::new();
    // Both takes hold the sustain pedal. The first lane plays C on every beat; the take plays
    // G a little before beat 2 (1 s), inside the cut's 20 ms pickup window, and sets
    // the volume at its start, which the cut chases.
    let beats = Clip::new((0..8).map(|b| note(b * PPQ, PPQ / 4, 60, 100)).collect(), vec![cc(0, 64, 127)]);
    keys.item(beats, 0.0, 4.0);
    let early = Clip::new(vec![note(2 * PPQ - 20, PPQ, 67, 100)], vec![cc(0, 64, 127), cc(0, 7, 90)]);
    second_take(&mut keys, early, 1.0, 2.2);
    let tempo = keys.project.props.tempo.clone();
    let part = moody_engine::render::midifile::played(track_of(&keys), &tempo, 0.0, 4.0);
    let _ = keys.render(4.0);
    assert_eq!(messages(&part), heard(&keys), "the file holds what the instrument heard");
    let at_boundary: Vec<(u8, u8)> = part.notes.iter().filter(|n| n.at == 2 * PPQ).map(|n| (n.pitch, n.vel)).collect();
    assert_eq!(at_boundary, vec![(67, 100)], "the early note is picked up on the cut");
    let pedal: Vec<u16> =
        part.controls.iter().filter(|c| c.at == 2 * PPQ && c.kind == ControlKind::Cc(64)).map(|c| c.value).collect();
    assert_eq!(pedal, vec![0, 127], "the pedal is lifted and pressed again");
    assert!(part.controls.contains(&cc(2 * PPQ, 7, 90)), "the take's volume is chased: {:?}", part.controls);
}

/// A project at 120 bpm, then 90 from beat 4, 4/4 then 3/4 from bar 2 (beat 4); a track
/// "Keys" with an item over the first eight beats; the section "Verse" from beat 2 to beat
/// 6 and a marker "Hit" on beat 3.
fn range_project() -> (Project, SectionId) {
    let mut keys = Keys::new();
    let tempo = TempoMap::new(
        vec![TempoPoint::new(0.0, 120.0, false), TempoPoint::new(4.0, 90.0, false)],
        vec![Signature { bar: 0, beats_per_bar: 4, beat_unit: 4 }, Signature { bar: 1, beats_per_bar: 3, beat_unit: 4 }],
    )
    .unwrap();
    keys.project.props.tempo = tempo.clone();
    let clip = Clip::new(
        vec![
            note(PPQ + PPQ / 2, PPQ + PPQ / 2, 50, 100), // starts before the range: not heard
            note(2 * PPQ, PPQ, 60, 100),                 // on the range's start
            note(5 * PPQ + PPQ / 2, 2 * PPQ, 62, 100),   // cut at its end
            note(6 * PPQ, PPQ, 64, 100),                 // after it
        ],
        vec![
            cc(0, 7, 50),
            Control { at: 0, ch: 0, kind: ControlKind::Program { bank: Some(3) }, value: 4 },
            cc(PPQ, 7, 80),
            cc(PPQ, 10, 99),
            Control { at: PPQ + PPQ / 2, ch: 0, kind: ControlKind::PitchBend, value: 0 },
            cc(2 * PPQ, 10, 20), // set by the range at its start: written instead of 99
            cc(3 * PPQ, 7, 127),
            cc(7 * PPQ, 7, 1), // after it
        ],
    );
    keys.item(clip, 0.0, tempo.secs_at(8.0));
    let (from, to) = (tempo.secs_at(2.0), tempo.secs_at(6.0));
    let verse = Section::new("Verse", from, to - from);
    let id = verse.id;
    keys.project.props.sections = vec![verse, Section::new("Hit", tempo.secs_at(3.0), 0.0)];
    (keys.project, id)
}

#[test]
fn a_range_is_cut_and_rebased_with_its_controllers_chased_and_its_own_tempo_map() {
    let (project, verse) = range_project();
    let track = &project.tracks[0];
    let section = project.props.sections.iter().find(|s| s.id == verse).unwrap();
    let song = song_of(&project, &[track], "Night Bus", section.start, section.end());
    assert_eq!(song.title, "Night Bus");
    assert_eq!(song.len, 4 * PPQ);
    assert_eq!(song.tempo, vec![(0, 120.0), (2 * PPQ, 90.0)], "the tempo at its start, then its change");
    assert_eq!(song.signatures, vec![(0, 4, 4), (2 * PPQ, 3, 4)]);
    assert_eq!(song.markers, vec![(0, "Verse".to_string()), (PPQ, "Hit".to_string())]);
    let part = &song.tracks[0];
    assert_eq!(part.name, "Keys");
    let notes: Vec<(i64, i64, u8)> = part.clip.notes.iter().map(|n| (n.at, n.len, n.pitch)).collect();
    assert_eq!(notes, vec![(0, PPQ, 60), (3 * PPQ + PPQ / 2, PPQ / 2, 62)]);
    let program = Control { at: 0, ch: 0, kind: ControlKind::Program { bank: Some(3) }, value: 4 };
    let bend = Control { at: 0, ch: 0, kind: ControlKind::PitchBend, value: 0 };
    assert_eq!(part.clip.controls, Clip::new(vec![], vec![cc(0, 7, 80), cc(0, 10, 20), bend, program, cc(PPQ, 7, 127)]).controls);

    // From the start of the song nothing is chased, and the map is whole.
    let whole = song_of(&project, &[track], "", 0.0, project.end());
    assert_eq!(whole.tempo, vec![(0, 120.0), (4 * PPQ, 90.0)]);
    assert_eq!(whole.signatures, vec![(0, 4, 4), (4 * PPQ, 3, 4)]);
    assert_eq!(whole.tracks[0].clip.controls.len(), 8);
    assert_eq!(whole.tracks[0].clip.notes.len(), 4);
}

#[test]
fn a_ramp_is_written_as_steps_that_keep_its_time() {
    let mut project = Project::new();
    let tempo = TempoMap::new(
        vec![TempoPoint::new(0.0, 100.0, true), TempoPoint::new(4.0, 140.0, false)],
        vec![Signature { bar: 0, beats_per_bar: 4, beat_unit: 4 }],
    )
    .unwrap();
    project.props.tempo = tempo.clone();
    let song = song_of(&project, &[], "", 0.0, tempo.secs_at(8.0));
    assert_eq!(song.tempo.len(), 4 * 8 + 1, "a step every 32nd note, then the point after it");
    // The steps add up to the ramp's time, within a microsecond a step (the file's unit).
    let secs: f64 = song.tempo.windows(2).map(|w| (w[1].0 - w[0].0) as f64 / PPQ as f64 * 60.0 / w[0].1).sum();
    assert!((secs - tempo.secs_at(4.0)).abs() < 1e-4, "{secs}");
    let back = Song::from_bytes(&song.to_bytes()).unwrap();
    for ((a, x), (b, y)) in back.tempo.iter().zip(&song.tempo) {
        assert_eq!(a, b);
        assert!((x - y).abs() < 1e-3, "{x} {y}");
    }
}

#[test]
fn a_project_through_a_file_and_back_is_the_same_notes_controllers_and_tempo() {
    let (project, _) = range_project();
    let tracks: Vec<&Track> = project.tracks.iter().collect();
    let song = song_of(&project, &tracks, "Night Bus", 0.0, project.end());
    let back = Song::from_bytes(&song.to_bytes()).unwrap();
    assert_same(&back, &song);
    // And what was read is what the item holds, on the song's ticks.
    let Content::Midi(midi) = &project.tracks[0].lanes[0].items[0].content else { unreachable!() };
    assert_eq!(back.tracks[0].clip, *midi.clip);
    assert_eq!(back.tracks, vec![Part { name: "Keys".into(), clip: (*midi.clip).clone() }]);
}

/// Two songs alike, their tempos within what a file holds (a whole microsecond a quarter
/// note: 90 bpm is 666 667 µs, read back as 89.99995).
fn assert_same(a: &Song, b: &Song) {
    assert_eq!(a.tempo.len(), b.tempo.len(), "{:?} {:?}", a.tempo, b.tempo);
    for ((t, x), (u, y)) in a.tempo.iter().zip(&b.tempo) {
        assert!(t == u && (x - y).abs() < 1e-4, "{:?} {:?}", a.tempo, b.tempo);
    }
    assert_eq!(Song { tempo: Vec::new(), ..a.clone() }, Song { tempo: Vec::new(), ..b.clone() });
}

/// The scope of a project as a render reads it.
fn scope<'a>(project: &'a Project, selection: Option<(f64, f64)>) -> Scope<'a> {
    Scope { project, selection, name: "Night Bus", date: "2026-11-14", rate: 48_000 }
}

fn add(project: &mut Project, track: Track) -> TrackId {
    let id = track.id;
    let slot = TrackSlot { parent: Parent::Root, index: project.tracks.len() };
    Op::InsertTrack { slot, track }.apply(project).unwrap();
    id
}

/// "Keys" with an instrument, "Pedal" playing to hardware with no instrument, "Guitar" of
/// audio only; each with an item over the first two seconds.
fn three_tracks() -> (Project, [TrackId; 3]) {
    let mut project = Project::new();
    let mut keys = Track::new("Keys");
    keys.props.midi_in = Some(MidiIn::default());
    keys.props.fx = vec![FxSlot::new(FxKind::Plugin {
        format: PluginFormat::Clap,
        id: "com.example.synth".into(),
        name: "Synth".into(),
        state: None,
    })];
    keys.lanes[0].items.push(Item::new_midi(Clip::new(vec![note(0, PPQ, 60, 100)], vec![]), 0.0, 2.0));
    let mut pedal = Track::new("Pedal");
    pedal.props.midi_in = Some(MidiIn::default());
    pedal.props.midi_out = Some(MidiOut { port: "Helix".into(), channel: 0 });
    pedal.lanes[0].items.push(Item::new_midi(Clip::new(vec![], vec![cc(0, 69, 2)]), 0.0, 2.0));
    let source = moody_model::Source {
        id: SourceId::new(),
        path: "gtr.wav".into(),
        hash: "x".into(),
        rate: 48_000,
        channels: 1,
        frames: 96_000,
    };
    let mut guitar = Track::new("Guitar");
    guitar.lanes[0].items.push(Item::new(source.id, 0.0, 2.0, 0.0));
    project.sources.push(source);
    let ids = [add(&mut project, keys), add(&mut project, pedal), add(&mut project, guitar)];
    (project, ids)
}

fn names(planned: &[Result<moody_engine::render::Planned, moody_engine::render::Refused>]) -> Vec<String> {
    planned
        .iter()
        .map(|p| match p {
            Ok(p) => match &p.note {
                Some(note) => format!("{} ({note})", p.name),
                None => p.name.clone(),
            },
            Err((_, why)) => format!("refused: {why}"),
        })
        .collect()
}

#[test]
fn a_midi_tracks_cell_names_a_mid_beside_its_audio_and_a_hardware_track_a_mid_alone() {
    let (project, [keys, pedal, guitar]) = three_tracks();
    let dir = tempfile::tempdir().unwrap();
    let cells: Vec<(Source, Range)> = [Source::Master, Source::Track(keys), Source::Track(pedal), Source::Track(guitar)]
        .into_iter()
        .map(|s| (s, Range::Song))
        .collect();
    let scope = scope(&project, None);

    // Audio only: the hardware track has no audio, so it writes its .mid, and says why.
    let planned = file_names(&scope, &Settings::default(), &cells, dir.path());
    assert_eq!(
        names(&planned),
        [
            "Night Bus - Master - Song.wav",
            "Night Bus - Keys - Song.wav",
            "Night Bus - Pedal - Song.mid (plays to hardware: no audio)",
            "Night Bus - Guitar - Song.wav",
        ]
    );
    // Also: a .mid beside each audio file whose source has MIDI; the master's holds them all.
    let also = Settings { midi: MidiFiles::Also, pattern: "{n} {source} {format}".into(), ..Settings::default() };
    let planned = file_names(&scope, &also, &cells, dir.path());
    assert_eq!(
        names(&planned),
        [
            "01 Master wav.wav",
            "01 Master mid.mid",
            "02 Keys wav.wav",
            "02 Keys mid.mid",
            "03 Pedal mid.mid (plays to hardware: no audio)",
            "04 Guitar wav.wav",
        ]
    );
    let Ok(master) = &planned[1] else { panic!() };
    assert_eq!(master.kind, FileKind::Midi { title: "Night Bus".into() });
    assert_eq!(scope.midi_tracks(Source::Master), vec![keys, pedal]);
    // Only: no audio, and a source with no MIDI says so.
    let only = Settings { midi: MidiFiles::Only, ..Settings::default() };
    let planned = file_names(&scope, &only, &cells, dir.path());
    assert_eq!(
        names(&planned),
        [
            "Night Bus - Master - Song.mid",
            "Night Bus - Keys - Song.mid",
            "Night Bus - Pedal - Song.mid (plays to hardware: no audio)",
            "refused: no MIDI to write",
        ]
    );

    // A .mid name that is taken, on disk or by another file of the job, gets the next number.
    std::fs::write(dir.path().join("Night Bus - Keys - Song.mid"), b"mine").unwrap();
    let twice = Settings { pattern: "{project}".into(), ..only.clone() };
    let planned = file_names(&scope, &twice, &cells[..3], dir.path());
    assert_eq!(names(&planned)[..2], ["Night Bus.mid", "Night Bus 2.mid"]);
    let planned = file_names(&scope, &only, &cells[1..2], dir.path());
    assert_eq!(names(&planned), ["Night Bus - Keys - Song 2.mid"]);
}

/// Walks a file as a reader that knows nothing of Moody would: the header, every chunk's
/// length adding up to the file, every event of every track read to its end (running status
/// allowed), deltas as variable-length numbers of at most four bytes, every note-on with
/// its note-off and none left over, every track ending in an end-of-track at its last byte,
/// all at the same tick.
fn check_structure(bytes: &[u8]) -> (u16, Vec<String>) {
    assert_eq!(&bytes[..8], b"MThd\0\0\0\x06", "the header and its length");
    let tracks = u16::from_be_bytes([bytes[10], bytes[11]]);
    let ppq = u16::from_be_bytes([bytes[12], bytes[13]]);
    assert!(ppq > 0 && ppq & 0x8000 == 0);
    let mut at = 14;
    let (mut names, mut ends, mut chunks) = (Vec::new(), Vec::new(), 0);
    while at < bytes.len() {
        assert_eq!(&bytes[at..at + 4], b"MTrk", "chunk {chunks} at byte {at}");
        let len = u32::from_be_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
        let body = &bytes[at + 8..at + 8 + len];
        at += 8 + len;
        chunks += 1;
        let (mut i, mut tick, mut status, mut ended) = (0, 0u64, 0u8, false);
        let mut held = std::collections::HashMap::<(u8, u8), i32>::new();
        let number = |i: &mut usize| {
            let mut n = 0u64;
            for k in 0.. {
                assert!(k < 4, "a number longer than four bytes");
                let b = body[*i];
                *i += 1;
                n = n << 7 | (b & 0x7f) as u64;
                if b & 0x80 == 0 {
                    break;
                }
            }
            n
        };
        while i < body.len() {
            assert!(!ended, "events after the end of the track");
            tick += number(&mut i);
            match body[i] {
                0xff => {
                    let kind = body[i + 1];
                    i += 2;
                    let len = number(&mut i) as usize;
                    if kind == 0x03 && names.len() < chunks {
                        names.push(String::from_utf8(body[i..i + len].to_vec()).unwrap());
                    }
                    if kind == 0x2f {
                        assert_eq!(len, 0);
                        ended = true;
                        ends.push(tick);
                    }
                    i += len;
                }
                0xf0 | 0xf7 => {
                    i += 1;
                    let len = number(&mut i) as usize;
                    i += len;
                }
                b => {
                    if b & 0x80 != 0 {
                        status = b;
                        i += 1;
                    }
                    assert!(status & 0x80 != 0, "data with no status");
                    let data = if matches!(status & 0xf0, 0xc0 | 0xd0) { 1 } else { 2 };
                    assert!(body[i..i + data].iter().all(|d| d & 0x80 == 0), "data bytes under 128");
                    let key = (status & 15, body[i]);
                    match status & 0xf0 {
                        0x90 if body[i + 1] > 0 => *held.entry(key).or_default() += 1,
                        0x80 | 0x90 => {
                            let n = held.entry(key).or_default();
                            *n -= 1;
                            assert!(*n >= 0, "a note-off with no note-on: {key:?} at {tick}");
                        }
                        _ => {}
                    }
                    i += data;
                }
            }
        }
        assert!(ended && i == body.len(), "a track ends with its end-of-track, at its last byte");
        assert!(held.values().all(|n| *n == 0), "a note left on: {held:?}");
    }
    assert_eq!(at, bytes.len(), "the chunks add up to the file");
    assert_eq!(chunks, tracks as usize, "the header counts the chunks");
    assert!(ends.windows(2).all(|w| w[0] == w[1]), "every track ends at once: {ends:?}");
    (ppq, names)
}

#[test]
fn a_render_writes_the_mid_files_it_names_and_they_read_back_as_what_plays() {
    let (mut project, verse) = range_project();
    // A second track with MIDI, on another channel, and an instrument-less third.
    let mut bass = Track::new("Bass");
    bass.props.midi_in = Some(MidiIn::default());
    bass.props.fx = vec![synth_slot()];
    let bass_notes = Clip::new(vec![Note { ch: 1, ..note(2 * PPQ, PPQ, 36, 110) }], vec![]);
    bass.lanes[0].items.push(Item::new_midi(bass_notes, 0.0, 4.0));
    add(&mut project, bass);
    let dir = tempfile::tempdir().unwrap();
    let settings = Settings { midi: MidiFiles::Only, ..Settings::default() };
    let cells = [(Source::Master, Range::Song), (Source::Master, Range::Section(verse))];
    let scope = scope(&project, None);
    let files: Vec<_> = file_names(&scope, &settings, &cells, dir.path()).into_iter().map(Result::unwrap).collect();
    let job = Job { project: project.clone(), media: Media::new(), settings, rate: 48_000, files };
    let plan = Arc::new(job.compile(&mut Rack::new(crate::midi::factory(Default::default()))));
    let mut results = Vec::new();
    run(&job, &plan, &Progress::default(), &[], |_, r| results.push(r));
    assert!(results.iter().all(|r| r.outcome == Outcome::Wrote), "{results:?}");
    assert_eq!(results[0].name, "Night Bus - Master - Song.mid");
    assert_eq!(results[1].name, "Night Bus - Master - Verse.mid");
    let left: Vec<String> =
        std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into()).collect();
    assert!(left.iter().all(|n| !n.ends_with(".part")), "{left:?}");

    for (result, (from, to)) in results.iter().zip([(0.0, project.end()), {
        let s = project.props.sections.iter().find(|s| s.id == verse).unwrap();
        (s.start, s.end())
    }]) {
        let bytes = std::fs::read(&result.path).unwrap();
        let (ppq, names) = check_structure(&bytes);
        assert_eq!(ppq, 960);
        assert_eq!(names, ["Night Bus", "Keys", "Bass"]);
        let tracks: Vec<&Track> = project.tracks.iter().collect();
        assert_same(&Song::from_bytes(&bytes).unwrap(), &song_of(&project, &tracks, "Night Bus", from, to));
        assert_eq!(bytes, song_of(&project, &tracks, "Night Bus", from, to).to_bytes(), "the same bytes every time");
    }
}

#[test]
fn the_mid_of_an_arrangement_is_its_sections_one_after_another() {
    let (mut project, verse) = range_project();
    let tempo = project.props.tempo.clone();
    // The verse (beats 2 to 6, across the tempo change) twice, then the bar before it.
    let intro = Section::new("Intro", 0.0, tempo.secs_at(2.0));
    let live = Arrangement::new("Live", vec![verse, verse, intro.id]);
    let range = Range::Arrangement(live.id);
    project.props.sections.push(intro);
    project.props.arrangements.push(live);
    let dir = tempfile::tempdir().unwrap();
    let settings = Settings { midi: MidiFiles::Only, ..Settings::default() };
    let scope = scope(&project, None);
    let files: Vec<_> =
        file_names(&scope, &settings, &[(Source::Master, range)], dir.path()).into_iter().map(Result::unwrap).collect();
    assert_eq!(files[0].name, "Night Bus - Master - Live.mid");
    let job = Job { project: project.clone(), media: Media::new(), settings, rate: 48_000, files };
    let plan = Arc::new(job.compile(&mut Rack::new(crate::midi::factory(Default::default()))));
    let mut results = Vec::new();
    run(&job, &plan, &Progress::default(), &[], |_, r| results.push(r));
    assert_eq!(results[0].outcome, Outcome::Wrote, "{results:?}");
    let bytes = std::fs::read(&results[0].path).unwrap();
    check_structure(&bytes);
    let read = Song::from_bytes(&bytes).unwrap();
    let tracks: Vec<&Track> = project.tracks.iter().collect();
    let (from, to) = (tempo.secs_at(2.0), tempo.secs_at(6.0));
    assert_same(&read, &song_of_route(&project, &tracks, "Night Bus", &[(from, to), (from, to), (0.0, from)]));

    // Each stretch is the verse's own file, moved to where it plays.
    let one = song_of(&project, &tracks, "Night Bus", from, to);
    let (len, verse_notes) = (one.len, &one.tracks[0].clip.notes);
    assert_eq!(read.len, 2 * len + 2 * PPQ);
    let notes = &read.tracks[0].clip.notes;
    let at = |shift: i64| verse_notes.iter().map(|n| (n.at + shift, n.len, n.pitch)).collect::<Vec<_>>();
    let got: Vec<_> = notes.iter().map(|n| (n.at, n.len, n.pitch)).collect();
    assert_eq!(got[..2 * verse_notes.len()], [at(0), at(len)].concat(), "the verse, and the verse again");
    // The note held at the end of the verse ends at each jump; the one of the bar before follows.
    assert!(notes.iter().all(|n| n.at + n.len <= read.len));
    assert_eq!(got.last().map(|n| (n.0, n.2)), Some((2 * len + PPQ + PPQ / 2, 50)));
    // The tempo is said where it changes: 120 into the verse, 90 from its third beat, and
    // back at each jump.
    let bpms: Vec<(i64, f64)> = read.tempo.iter().map(|(t, b)| (*t, b.round())).collect();
    let two = 2 * PPQ;
    assert_eq!(bpms, [(0, 120.0), (two, 90.0), (len, 120.0), (len + two, 90.0), (2 * len, 120.0)]);
}

// Where the export meets hardware output and controller lanes (I-4, I-5, I-6).

/// The channel messages of the second chunk of a file written here (no running status, as
/// the writer writes), with their ticks.
fn channel_messages(bytes: &[u8]) -> Vec<(i64, Vec<u8>)> {
    // Past the header and the conductor's chunk.
    let conductor = u32::from_be_bytes(bytes[18..22].try_into().unwrap()) as usize;
    let start = 22 + conductor + 8;
    let chunk = &bytes[start..];
    let (mut i, mut tick, mut out) = (0, 0i64, Vec::new());
    while i < chunk.len() {
        let mut delta = 0i64;
        loop {
            let b = chunk[i];
            i += 1;
            delta = (delta << 7) | (b & 127) as i64;
            if b & 128 == 0 {
                break;
            }
        }
        tick += delta;
        let status = chunk[i];
        if status == 0xff {
            let len = chunk[i + 2] as usize;
            i += 3 + len;
            continue;
        }
        let len = if matches!(status & 0xf0, 0xc0 | 0xd0) { 2 } else { 3 };
        out.push((tick, chunk[i..i + len].to_vec()));
        i += len;
    }
    out
}

/// A track "Rig" that plays to a port on channel 4 with no items: a program lane (a
/// banked program from 4 s) and a snapshot lane, as a live rig's pedal track has them.
fn rig_track() -> Track {
    use moody_model::midi::program_value;
    let mut rig = Track::new("Rig");
    rig.props.midi_out = Some(MidiOut { port: "Helix".into(), channel: 3 });
    let mut program = AutoLane::controller(AutoTarget::Program, "Program", true, 0.0, program_value(Some(300), 127));
    program.points = vec![AutoPoint::new(0.0, 5.0), AutoPoint::new(4.0, program_value(Some(300), 12))];
    let mut snapshot = AutoLane::controller(AutoTarget::Cc { number: 69 }, "Snapshot", true, 0.0, 2.0);
    snapshot.points = vec![AutoPoint::new(0.0, 0.0), AutoPoint::new(2.0, 1.0), AutoPoint::new(4.0, 2.0)];
    rig.automation.lanes = vec![program, snapshot];
    rig
}

#[test]
fn a_pedal_track_of_controller_lanes_alone_writes_them_to_its_mid_on_its_port_s_channel() {
    // Beside tracks with items, as a song has: lanes alone give a song no length.
    let (mut project, _) = three_tracks();
    let id = add(&mut project, rig_track());
    let scope = scope(&project, None);
    assert_eq!(scope.midi_tracks(Source::Track(id)), vec![id], "lanes are MIDI to write");
    let dir = tempfile::tempdir().unwrap();
    let planned = file_names(&scope, &Settings::default(), &[(Source::Track(id), Range::Song)], dir.path());
    assert_eq!(names(&planned), ["Night Bus - Rig - Song.mid (plays to hardware: no audio)"]);
    // What the port is sent: at 120 bpm a second is 1920 ticks.
    let track = project.track(id).unwrap();
    let song = song_of(&project, &[track], "Rig", 0.0, 8.0);
    // As the file has them, read back: the writer orders a tick as playback does.
    let back = Song::from_bytes(&song.to_bytes()).unwrap();
    assert_eq!(back.tracks[0].clip.controls.len(), song.tracks[0].clip.controls.len());
    let sent = channel_messages(&song.to_bytes());
    assert_eq!(
        sent,
        [
            (0, vec![0xc3, 5]),
            (0, vec![0xb3, 69, 0]),
            (3840, vec![0xb3, 69, 1]),
            (7680, vec![0xb3, 0, 2]),
            (7680, vec![0xb3, 32, 44]),
            (7680, vec![0xc3, 12]),
            (7680, vec![0xb3, 69, 2]),
        ],
        "the bank and its program before the snapshot, on channel 4"
    );
    // A range from the bridge on starts on the bridge's program and snapshot.
    let song = song_of(&project, &[track], "Rig", 3.0, 8.0);
    let sent: Vec<(i64, u16)> = song.tracks[0].clip.controls.iter().map(|c| (c.at, c.value)).collect();
    assert_eq!(sent, [(0, 1), (0, 5), (1920, 2), (1920, 12)], "in the clip's order; the writer puts the program first");
    // With its automation off the track sends none of them, and has nothing to write.
    let mut off = project.clone();
    let automation = Automation { mode: AutoMode::Off, ..track.automation.clone() };
    Op::SetAutomation { owner: AutoOwner::Track(id), automation }.apply(&mut off).unwrap();
    let silent = song_of(&off, &[off.track(id).unwrap()], "Rig", 0.0, 8.0);
    assert!(silent.tracks[0].clip.controls.is_empty());
}

#[test]
fn a_hardware_track_with_an_effect_in_its_chain_still_writes_no_file_of_silence() {
    let (mut project, [_, pedal, _]) = three_tracks();
    let mut props = project.track(pedal).unwrap().props.clone();
    props.fx = vec![FxSlot::new(FxKind::Plugin {
        format: PluginFormat::Clap,
        id: "com.example.reverb".into(),
        name: "Reverb".into(),
        state: None,
    })];
    Op::SetTrack { id: pedal, props }.apply(&mut project).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let planned = file_names(&scope(&project, None), &Settings::default(), &[(Source::Track(pedal), Range::Song)], dir.path());
    assert_eq!(names(&planned), ["Night Bus - Pedal - Song.mid (plays to hardware: no audio)"]);
}

#[test]
fn an_item_s_events_go_out_on_the_port_s_channel_and_a_lane_s_wins_at_the_same_tick() {
    let mut rig = rig_track();
    // A note and a snapshot of its own at 2 s, where the lane sets another.
    let event = Control { at: 0, ch: 9, kind: ControlKind::Cc(69), value: 7 };
    rig.lanes[0].items.push(Item::new_midi(Clip::new(vec![note(0, PPQ, 60, 100)], vec![event]), 2.0, 1.0));
    let mut project = Project::new();
    let id = add(&mut project, rig);
    let track = project.track(id).unwrap();
    let song = song_of(&project, &[track], "Rig", 0.0, 8.0);
    let clip = &song.tracks[0].clip;
    assert!(clip.notes.iter().all(|n| n.ch == 3) && clip.controls.iter().all(|c| c.ch == 3), "everything on channel 4");
    let at_two: Vec<u16> = clip.controls.iter().filter(|c| c.at == 3840).map(|c| c.value).collect();
    assert_eq!(at_two, [1], "the lane's: on the port it is sent after the item's, and the later message wins");
}
