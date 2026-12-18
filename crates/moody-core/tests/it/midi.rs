//! MIDI items in the core (I-1): every item action does the right thing with notes or says
//! why not, the note actions with their undo, and instrument tracks.

use moody_core::{InstalledPlugin, Session};
use moody_model::*;
use serde_json::json;

/// 120 bpm: a beat is half a second.
const BEAT: f64 = 0.5;

struct Song {
    s: Session,
    track: TrackId,
    lane: LaneId,
}

/// A quarter note on each beat from 0, rising a semitone each: C, C#, D, D#.
fn scale(n: i64) -> Clip {
    Clip::new((0..n).map(|i| Note::new(i * PPQ, PPQ, 60 + i as u8, 100)).collect(), Vec::new())
}

impl Song {
    fn new() -> Self {
        let mut s = Session::new(Project::new());
        s.run("track.add_instrument", json!({ "kind": "", "name": "Keys" })).unwrap();
        let track = *s.view().selection.tracks.iter().next().unwrap();
        let lane = s.project().track(track).unwrap().lanes[0].id;
        Self { s, track, lane }
    }

    /// A MIDI item of `clip` from `start`, `len` seconds long, selected alone.
    fn item(&mut self, clip: Clip, start: f64, len: f64) -> ItemId {
        let item = Item::new_midi(clip, start, len);
        let (id, lane) = (item.id, self.lane);
        self.s.edit("Add", |t| t.apply(Op::InsertItem { lane, item })).unwrap();
        self.s.view_mut().selection.items = [id].into();
        id
    }

    fn get(&self, id: ItemId) -> Item {
        self.s.project().item(id).unwrap().item.clone()
    }

    fn tempo(&self) -> TempoMap {
        self.s.project().props.tempo.clone()
    }

    /// (on, off, pitch) of what an item plays, seconds rounded to the microsecond.
    fn heard(&self, id: ItemId) -> Vec<(f64, f64, u8)> {
        let item = self.get(id);
        let round = |t: f64| (t * 1e6).round() / 1e6;
        item.midi()
            .unwrap()
            .heard(item.start, item.end(), &self.tempo())
            .iter()
            .map(|(a, b, n)| (round(*a), round(*b), n.pitch))
            .collect()
    }

    fn items(&self) -> Vec<Item> {
        self.s.project().track(self.track).unwrap().lanes[0].items.clone()
    }

    fn refused(&mut self, action: &str, args: serde_json::Value) -> String {
        let before = self.s.project().clone();
        let e = self.s.run(action, args).unwrap_err().to_string();
        assert_eq!(*self.s.project(), before, "{action} changed nothing");
        e
    }
}

#[test]
fn a_drum_instrument_s_track_is_edited_in_the_drum_grid_from_the_start() {
    let mut s = Session::new(Project::new());
    let plugin = |id: &str, drums| InstalledPlugin {
        format: PluginFormat::Vst3,
        id: id.into(),
        name: id.into(),
        vendor: "Moody".into(),
        instrument: true,
        drums,
    };
    s.set_installed(vec![plugin("kit", true), plugin("keys", false)]);
    s.run("track.add_instrument", json!({ "kind": "vst3:kit" })).unwrap();
    assert_eq!(s.project().tracks[0].props.drum_map.as_deref(), Some("General MIDI"));
    s.run("track.add_instrument", json!({ "kind": "vst3:keys" })).unwrap();
    assert_eq!(s.project().tracks[1].props.drum_map, None, "a synth keeps the piano roll");
    // As an fx on an audio track, which it makes a MIDI track.
    s.run("track.add", json!({})).unwrap();
    let plain = *s.view().selection.tracks.iter().next().unwrap();
    s.run("fx.add", json!({ "kind": "vst3:kit", "track": plain.to_string() })).unwrap();
    assert_eq!(s.project().track(plain).unwrap().props.drum_map.as_deref(), Some("General MIDI"));
}

#[test]
fn keys_are_set_from_a_bar_on_moved_removed_and_undone() {
    let mut s = Session::new(Project::new());
    let keys = |s: &Session| s.project().props.keys.iter().map(|c| format!("{} {}", c.bar + 1, c.key.name())).collect::<Vec<_>>();
    assert!(keys(&s).is_empty());
    s.run("key.set", json!({ "root": "a", "scale": "minor", "at_bar": 1 })).unwrap();
    // A root alone keeps the scale in force; a scale is named however it is cased.
    s.run("key.set", json!({ "root": "Bb", "at_bar": 5 })).unwrap();
    s.run("key.set", json!({ "root": "E", "scale": "LYDIAN", "at_bar": 3 })).unwrap();
    assert_eq!(keys(&s), ["1 A Minor", "3 E Lydian", "5 A# Minor"]);
    assert!(s.run("key.set", json!({ "root": "H" })).is_err());
    assert!(s.run("key.set", json!({ "root": "A", "scale": "jazz" })).is_err());
    // The cursor's bar when none is given.
    s.run("cursor.set", json!({ "seconds": 4.5 })).unwrap();
    s.run("key.set", json!({ "root": "E", "scale": "major" })).unwrap();
    assert_eq!(keys(&s), ["1 A Minor", "3 E Major", "5 A# Minor"]);
    s.run("key.move", json!({ "from_bar": 3, "to_bar": 9 })).unwrap();
    assert_eq!(keys(&s), ["1 A Minor", "5 A# Minor", "9 E Major"]);
    assert!(s.run("key.move", json!({ "from_bar": 9, "to_bar": 5 })).is_err(), "one change a bar");
    // "none" takes away the change in force at the bar, wherever in its stretch.
    s.run("key.set", json!({ "root": "none", "at_bar": 7 })).unwrap();
    assert_eq!(keys(&s), ["1 A Minor", "9 E Major"]);
    s.run("key.remove", json!({ "at_bar": 9 })).unwrap();
    assert!(s.run("key.remove", json!({ "at_bar": 4 })).is_err());
    assert_eq!(keys(&s), ["1 A Minor"]);
    assert!(s.undo());
    assert_eq!(keys(&s), ["1 A Minor", "9 E Major"]);
}

#[test]
fn deleting_time_takes_the_key_changes_in_it_and_moves_the_later_ones() {
    let mut s = Session::new(Project::new());
    for (root, bar) in [("A", 1), ("C", 3), ("E", 7)] {
        s.run("key.set", json!({ "root": root, "at_bar": bar })).unwrap();
    }
    // Bars 3 and 4, at 120 bpm.
    s.run("range.set", json!({ "start": 4.0, "end": 8.0 })).unwrap();
    s.run("range.delete_time", json!({})).unwrap();
    let keys: Vec<(u32, String)> = s.project().props.keys.iter().map(|c| (c.bar + 1, c.key.name())).collect();
    assert_eq!(keys, [(1, "A Major".to_string()), (5, "E Major".to_string())]);
}

#[test]
fn an_instrument_track_hears_every_midi_input_and_holds_its_instrument() {
    let mut s = Session::new(Project::new());
    s.set_installed(vec![InstalledPlugin {
        format: PluginFormat::Clap,
        id: "moody.test.synth".into(),
        name: "Test Synth".into(),
        vendor: "Moody".into(),
        instrument: true,
        drums: false,
    }]);
    s.run("track.add_instrument", json!({ "kind": "clap:moody.test.synth" })).unwrap();
    let track = s.project().tracks[0].clone();
    assert_eq!(track.props.name, "Test Synth");
    assert_eq!(track.props.midi_in, Some(MidiIn::default()));
    assert!(track.takes_midi());
    assert!(matches!(&track.props.fx[0].kind, FxKind::Plugin { id, .. } if id == "moody.test.synth"));
    assert_eq!(s.undo_title(), Some("Add instrument track"));
    let e = s.run("track.add_instrument", json!({ "kind": "clap:nothing" })).unwrap_err().to_string();
    assert!(e.contains("no installed instrument"), "{e}");
    // An instrument added to a track as an fx gives it a MIDI input in the same step.
    s.run("track.add", json!({})).unwrap();
    let plain = *s.view().selection.tracks.iter().next().unwrap();
    s.run("fx.add", json!({ "kind": "clap:moody.test.synth", "track": plain.to_string() })).unwrap();
    assert!(s.project().track(plain).unwrap().takes_midi());
    s.undo();
    assert!(!s.project().track(plain).unwrap().takes_midi());
    // A port and a channel; and back to every one.
    s.view_mut().selection.tracks = [plain].into();
    s.run("track.set_midi_input", json!({ "port": "Keys", "channel": 2 })).unwrap();
    let input = s.project().track(plain).unwrap().props.midi_in.clone().unwrap();
    assert_eq!(input.label(), "Keys · ch 2");
    assert!(input.hears("Keys", 1) && !input.hears("Keys", 0) && !input.hears("Pads", 1));
}

#[test]
fn the_draw_tool_s_empty_item_is_a_bar_of_midi_on_the_track() {
    let mut g = Song::new();
    g.s.run("item.add_midi", json!({ "start": 1.0 })).unwrap();
    let items = g.items();
    assert_eq!(items.len(), 1);
    assert!(items[0].is_midi() && items[0].midi().unwrap().clip.is_empty());
    assert!((items[0].len - 4.0 * BEAT).abs() < 1e-9, "a bar of 4/4 at 120");
    assert_eq!(g.s.view().selection.items.iter().next(), Some(&items[0].id));
}

#[test]
fn a_split_cuts_a_held_note_and_glue_gives_it_back_whole() {
    let mut g = Song::new();
    // A half note from beat 1 to 3 across the split at beat 2.
    let clip =
        Clip::new(vec![Note::new(0, PPQ, 60, 100), Note::new(PPQ, 2 * PPQ, 62, 90), Note::new(3 * PPQ, PPQ, 64, 80)], vec![]);
    let id = g.item(clip, 0.0, 4.0 * BEAT);
    g.s.run("item.split_at", json!({ "seconds": 2.0 * BEAT })).unwrap();
    let items = g.items();
    assert_eq!(items.len(), 2);
    assert_eq!(g.heard(items[0].id), [(0.0, 0.5, 60), (0.5, 1.0, 62)], "the left piece ends the note at the cut");
    assert_eq!(g.heard(items[1].id), [(1.5, 2.0, 64)], "the right one does not sound it again");
    // Each piece counts from its own start: the right one's clip has moved.
    assert!(items[1].midi().unwrap().offset.abs() < 1e-9);
    assert_eq!(items[1].midi().unwrap().clip.notes.iter().find(|n| n.pitch == 64).unwrap().at, PPQ);
    g.s.view_mut().selection.items = items.iter().map(|i| i.id).collect();
    g.s.run("item.glue", json!({})).unwrap();
    let items = g.items();
    assert_eq!(items.len(), 1);
    assert_eq!(g.heard(items[0].id), [(0.0, 0.5, 60), (0.5, 1.5, 62), (1.5, 2.0, 64)]);
    assert_eq!(items[0].id, id);
}

#[test]
fn a_trim_hides_notes_and_a_trim_back_shows_them_again() {
    let mut g = Song::new();
    let id = g.item(scale(4), 0.0, 4.0 * BEAT);
    g.s.run("item.trim_by", json!({ "start": BEAT, "end": -BEAT })).unwrap();
    assert_eq!(g.heard(id), [(0.5, 1.0, 61), (1.0, 1.5, 62)]);
    assert_eq!(g.get(id).midi().unwrap().clip.notes.len(), 4, "nothing is deleted");
    g.s.run("item.trim_by", json!({ "start": -2.0 * BEAT, "end": 2.0 * BEAT })).unwrap();
    assert_eq!(g.heard(id), [(0.0, 0.5, 60), (0.5, 1.0, 61), (1.0, 1.5, 62), (1.5, 2.0, 63)], "stopped at time zero only");
    assert!((g.get(id).len - 5.0 * BEAT).abs() < 1e-9, "past the last note is silence");
}

#[test]
fn moved_duplicated_and_slipped_items_keep_their_notes_and_a_copy_is_its_own() {
    let mut g = Song::new();
    let id = g.item(scale(2), 0.0, 2.0 * BEAT);
    g.s.run("item.move_by", json!({ "seconds": 1.0 })).unwrap();
    assert_eq!(g.heard(id), [(1.0, 1.5, 60), (1.5, 2.0, 61)]);
    g.s.run("item.duplicate", json!({})).unwrap();
    let copy = *g.s.view().selection.items.iter().next().unwrap();
    assert_eq!(g.heard(copy), [(2.0, 2.5, 60), (2.5, 3.0, 61)]);
    g.s.run("note.transpose", json!({ "item": copy.to_string(), "notes": "all", "semitones": 12 })).unwrap();
    assert_eq!(g.heard(copy)[0].2, 72);
    assert_eq!(g.heard(id)[0].2, 60, "the original keeps its notes");
    // Slip: the notes go later inside the item, which stays where it is.
    g.s.view_mut().selection.items = [id].into();
    g.s.run("item.slip_by", json!({ "seconds": BEAT })).unwrap();
    assert_eq!(g.heard(id), [(1.5, 2.0, 60)]);
    assert!((g.get(id).start - 1.0).abs() < 1e-9);
    g.s.run("item.toggle_mute", json!({})).unwrap();
    assert!(g.get(id).mute);
    g.s.run("item.delete", json!({})).unwrap();
    assert!(g.s.project().item(id).is_none());
}

#[test]
fn what_a_midi_item_has_not_is_refused_in_words() {
    let mut g = Song::new();
    g.item(scale(2), 0.0, 1.0);
    assert!(g.refused("item.set_fade_in", json!({ "seconds": 0.1 })).contains("no fades"));
    assert!(g.refused("item.set_fade_out", json!({ "seconds": 0.1 })).contains("no fades"));
    assert!(g.refused("item.toggle_reverse", json!({})).contains("audio"));
    assert!(g.refused("item.set_timebase", json!({ "timebase": "absolute" })).contains("follow the tempo"));
    assert!(g.refused("item.crossfade", json!({})).len() > 3);
}

#[test]
fn a_tempo_change_keeps_notes_and_item_ends_on_their_beats() {
    let mut g = Song::new();
    let id = g.item(scale(4), 2.0 * BEAT, 4.0 * BEAT);
    g.s.run("tempo.set", json!({ "bpm": 60.0, "at_bar": 1 })).unwrap();
    // At 60 a beat is a second: the item from beat 2 for four beats.
    let item = g.get(id);
    assert!((item.start - 2.0).abs() < 1e-9 && (item.len - 4.0).abs() < 1e-9, "{} {}", item.start, item.len);
    assert_eq!(g.heard(id), [(2.0, 3.0, 60), (3.0, 4.0, 61), (4.0, 5.0, 62), (5.0, 6.0, 63)]);
}

#[test]
fn a_range_cut_takes_the_notes_out_with_the_time() {
    let mut g = Song::new();
    let id = g.item(scale(4), 0.0, 4.0 * BEAT);
    g.s.run("range.set", json!({ "start": BEAT, "end": 2.0 * BEAT })).unwrap();
    g.s.run("range.delete_time", json!({})).unwrap();
    let items = g.items();
    assert_eq!(items.len(), 2);
    assert_eq!(g.heard(id), [(0.0, 0.5, 60)]);
    assert_eq!(g.heard(items[1].id), [(0.5, 1.0, 62), (1.0, 1.5, 63)]);
}

#[test]
fn note_actions_edit_select_and_undo_in_one_step_each() {
    let mut g = Song::new();
    let id = g.item(Clip::default(), 0.0, 4.0 * BEAT);
    g.s.run("note.add", json!({ "beat": 1.0, "pitch": 64, "beats": 0.5 })).unwrap();
    g.s.run("note.add", json!({ "beat": 0.0, "pitch": 60 })).unwrap();
    assert_eq!(g.s.view().selection.notes.iter().collect::<Vec<_>>(), [&(id, 0)], "the new note, first in order");
    assert_eq!(g.heard(id), [(0.0, 0.5, 60), (0.5, 0.75, 64)]);
    g.s.run("note.move", json!({ "beats": 2.0, "pitch": 2 })).unwrap();
    assert_eq!(g.heard(id), [(0.5, 0.75, 64), (1.0, 1.5, 62)]);
    assert_eq!(g.s.view().selection.notes.iter().collect::<Vec<_>>(), [&(id, 1)], "it follows its note");
    assert_eq!(g.s.undo_title(), Some("Move notes"));
    g.s.undo();
    assert_eq!(g.heard(id), [(0.0, 0.5, 60), (0.5, 0.75, 64)]);
    g.s.run("note.resize", json!({ "notes": "1", "end": 0.5 })).unwrap();
    assert_eq!(g.heard(id)[1], (0.5, 1.0, 64));
    g.s.run("note.set_velocity", json!({ "notes": "all", "velocity": 30, "by": 5 })).unwrap();
    assert!(g.get(id).midi().unwrap().clip.notes.iter().all(|n| n.vel == 35));
    g.s.run("note.delete", json!({ "notes": "0" })).unwrap();
    assert_eq!(g.heard(id), [(0.5, 1.0, 64)]);
    assert!(g.refused("note.transpose", json!({ "notes": "all", "semitones": 100 })).contains("highest"));
    assert!(g.refused("note.move", json!({ "notes": "7" })).contains("counted from 0"));
}

#[test]
fn set_channel_moves_the_chosen_notes_to_a_channel_in_one_step() {
    let mut g = Song::new();
    let id = g.item(Clip::new(vec![Note::new(0, PPQ, 60, 100), Note::new(PPQ, PPQ, 62, 100)], vec![]), 0.0, 2.0);
    g.s.run("note.set_channel", json!({ "item": id.to_string(), "notes": "1", "channel": 2 })).unwrap();
    let chs: Vec<u8> = g.get(id).midi().unwrap().clip.notes.iter().map(|n| n.ch).collect();
    assert_eq!(chs, [0, 1], "channel 2 is 1 counted from 0");
    assert_eq!(g.s.undo_title(), Some("Set the channel of notes"));
    assert!(g.refused("note.set_channel", json!({ "notes": "all", "channel": 17 })).contains("1 to 16"));
    g.s.undo();
    assert!(g.get(id).midi().unwrap().clip.notes.iter().all(|n| n.ch == 0));
}

#[test]
fn quantize_moves_notes_toward_the_grid_by_its_strength() {
    let mut g = Song::new();
    // Played late by a 16th and early by a 32nd against an eighth grid.
    let id =
        g.item(Clip::new(vec![Note::new(PPQ / 4, PPQ, 60, 100), Note::new(PPQ - PPQ / 8, PPQ / 3, 62, 100)], vec![]), 0.0, 2.0);
    g.s.run("note.quantize", json!({ "notes": "all", "grid": 0.5, "strength": 50 })).unwrap();
    let at: Vec<i64> = g.get(id).midi().unwrap().clip.notes.iter().map(|n| n.at).collect();
    // A 16th is between two eighths: it rounds to the later and goes half way.
    assert_eq!(at, [PPQ / 4 + PPQ / 8, PPQ - PPQ / 16]);
    g.s.run("note.quantize", json!({ "notes": "all", "grid": 0.5, "ends": true })).unwrap();
    let notes = g.get(id).midi().unwrap().clip.notes.clone();
    assert_eq!(notes.iter().map(|n| (n.at, n.end())).collect::<Vec<_>>(), [(PPQ / 2, 3 * PPQ / 2), (PPQ, 3 * PPQ / 2)]);
    // Triplets land on whole ticks.
    g.s.run("note.quantize", json!({ "notes": "all", "grid": 1.0 / 3.0 })).unwrap();
    assert!(g.get(id).midi().unwrap().clip.notes.iter().all(|n| n.at % (PPQ / 3) == 0));
}

#[test]
fn midi_content_is_written_a_line_a_note_and_reads_back() {
    let clip = Clip::new(
        vec![Note { ch: 9, off_vel: 20, ..Note::new(0, 240, 36, 127) }, Note::new(480, 480, 60, 64)],
        vec![
            Control { at: 0, ch: 0, kind: ControlKind::Program { bank: Some(130) }, value: 5 },
            Control { at: 10, ch: 0, kind: ControlKind::Cc(74), value: 64 },
            Control { at: 20, ch: 1, kind: ControlKind::PitchBend, value: 16383 },
            Control { at: 30, ch: 0, kind: ControlKind::Pressure, value: 3 },
        ],
    );
    let item = Item::new_midi(clip, 1.0, 2.0);
    let text = serde_json::to_string_pretty(&item).unwrap();
    for line in [
        "\"0 240 36 127 ch10 off20\"",
        "\"480 480 60 64\"",
        "\"0 program 5 bank 130\"",
        "\"10 cc74 64\"",
        "\"20 bend 16383 ch2\"",
        "\"30 pressure 3\"",
    ] {
        assert!(text.contains(line), "{line} in {text}");
    }
    let back: Item = serde_json::from_str(&text).unwrap();
    assert_eq!(back, item);
    for bad in ["\"0 0 60 64\"", "\"0 10 200 64\"", "\"0 10 60 64 ch17\"", "\"x\""] {
        let doc = text.replace("\"480 480 60 64\"", bad);
        assert!(serde_json::from_str::<Item>(&doc).is_err(), "{bad} is refused");
    }
}

#[test]
fn recorded_midi_becomes_an_item_with_its_pre_roll_hidden_and_a_take_over_what_was_there() {
    use moody_core::{RecordedMidi, add_recordings_with_midi};
    let mut g = Song::new();
    let old = g.item(scale(2), 1.0, 2.0);
    // Played from 0.5 s, the take from 1 s to 2 s: the first note is in the pre-roll.
    let notes = vec![(0.5, 0.75, Note::new(0, 1, 50, 90)), (1.25, 1.5, Note::new(0, 1, 52, 80))];
    let controls = vec![(1.0, Control { at: 0, ch: 0, kind: ControlKind::Cc(64), value: 127 })];
    let take = RecordedMidi { track: g.track, notes, controls, from: 1.0, until: 2.0 };
    let added = add_recordings_with_midi(&mut g.s, vec![], vec![take]).unwrap();
    assert_eq!(g.s.undo_title(), Some("Record"));
    assert_eq!(g.heard(added[0]), [(1.25, 1.5, 52)], "the pre-roll's note is behind the left edge");
    let midi = g.get(added[0]).midi().unwrap().clone();
    assert_eq!(midi.clip.notes[0].at, -PPQ, "a beat before the start");
    assert_eq!(midi.clip.controls[0].at, 0);
    let track = g.s.project().track(g.track).unwrap();
    assert!(track.has_takes(), "recorded over an item, it lands on a lane of its own");
    let under = track.lanes[0].items.iter().find(|i| i.id == old).expect("what was there is where it was");
    assert!(under.mute, "and does not play any more");
    // Trimmed outward, the pre-roll's note is there.
    g.s.view_mut().selection.items = [added[0]].into();
    g.s.run("item.trim_by", json!({ "start": -0.5 })).unwrap();
    assert_eq!(g.heard(added[0])[0], (0.5, 0.75, 50));
}

#[test]
fn copy_split_and_add_many_are_one_step_each_and_select_what_they_made() {
    let mut g = Song::new();
    let id = g.item(scale(2), 0.0, 8.0 * BEAT);
    g.s.run("note.duplicate_to", json!({ "notes": "0", "beats": 2.0, "pitch": 12 })).unwrap();
    assert_eq!(g.heard(id), [(0.0, 0.5, 60), (0.5, 1.0, 61), (1.0, 1.5, 72)], "the copy an octave up two beats on");
    assert_eq!(g.s.view().selection.notes.iter().collect::<Vec<_>>(), [&(id, 2)], "the copy is selected");
    assert_eq!(g.s.undo_title(), Some("Duplicate notes"));
    g.s.undo();
    assert_eq!(g.heard(id).len(), 2);

    g.s.run("note.split", json!({ "notes": "0,1", "beat": 0.25 })).unwrap();
    assert_eq!(g.heard(id), [(0.0, 0.125, 60), (0.125, 0.5, 60), (0.5, 1.0, 61)], "only the note held across is cut");
    assert_eq!(g.s.view().selection.notes.len(), 2, "both pieces");
    assert!(g.refused("note.split", json!({ "notes": "2", "beat": 3.0 })).contains("held across"));
    g.s.undo();

    g.s.run("note.add_many", json!({ "beats": "4, 4.5, 5, 4", "pitch": 36, "len": 0.25, "velocity": 90 })).unwrap();
    let heard = g.heard(id);
    assert_eq!(&heard[2..], [(2.0, 2.125, 36), (2.25, 2.375, 36), (2.5, 2.625, 36)], "once each, in order");
    assert_eq!(g.s.view().selection.notes.len(), 3);
    assert_eq!(g.s.undo_title(), Some("Add notes"));
    assert!(g.refused("note.add_many", json!({ "beats": "x", "pitch": 36 })).contains("not a place"));
}

#[test]
fn a_track_s_drum_map_is_set_undone_and_saved() {
    let mut g = Song::new();
    g.s.run("track.set_drum_map", json!({ "map": "General MIDI" })).unwrap();
    assert_eq!(g.s.project().track(g.track).unwrap().props.drum_map.as_deref(), Some("General MIDI"));
    assert_eq!(g.s.undo_title(), Some("Set the drum map"));
    let text = g.s.project().to_json();
    assert!(text.contains("\"drum_map\": \"General MIDI\""), "written");
    assert_eq!(Project::from_json(&text).unwrap().track(g.track).unwrap().props.drum_map.as_deref(), Some("General MIDI"));
    g.s.run("track.set_drum_map", json!({ "map": "" })).unwrap();
    assert_eq!(g.s.project().track(g.track).unwrap().props.drum_map, None, "a piano roll again");
    assert!(!g.s.project().to_json().contains("drum_map"), "not written when unset");
    g.s.undo();
    g.s.undo();
    assert_eq!(g.s.project().track(g.track).unwrap().props.drum_map, None);
}

/// (beat, beats, pitch) of every note of an item, by its clip.
fn notes_of(g: &Song, id: ItemId) -> Vec<(f64, f64, u8)> {
    let beats = |ticks: i64| ticks as f64 / PPQ as f64;
    g.get(id).midi().unwrap().clip.notes.iter().map(|n| (beats(n.at), beats(n.len), n.pitch)).collect()
}

fn selected(g: &Song) -> Vec<(ItemId, usize)> {
    g.s.view().selection.notes.iter().copied().collect()
}

#[test]
fn notes_are_copied_and_cut_and_pasted_at_the_cursor_of_another_item() {
    let mut g = Song::new();
    let a = g.item(scale(4), 0.0, 8.0 * BEAT);
    let b = g.item(Clip::default(), 8.0 * BEAT, 8.0 * BEAT);
    // The second and fourth notes of the first item, a beat apart with a gap.
    g.s.run("note.copy", json!({ "item": a.to_string(), "notes": "1,3" })).unwrap();
    assert_eq!(g.s.undo_title(), Some("Add"), "a copy is no step");
    assert_eq!(g.s.note_clip().map(|c| c.iter().map(|n| (n.at, n.pitch)).collect()), Some(vec![(0, 61), (2 * PPQ, 63)]));
    // Into the other item, at the cursor: its second beat.
    g.s.view_mut().cursor = 9.0 * BEAT;
    g.s.run("note.paste", json!({ "item": b.to_string() })).unwrap();
    assert_eq!(notes_of(&g, b), [(1.0, 1.0, 61), (3.0, 1.0, 63)], "pitches and distances kept, the first at the cursor");
    assert_eq!(selected(&g), [(b, 0), (b, 1)], "what was pasted is selected");
    assert_eq!(g.s.undo_title(), Some("Paste notes"));
    // At a beat, for a macro; again, since a paste leaves the clipboard as it is.
    g.s.run("note.paste", json!({ "item": b.to_string(), "beat": 0.0 })).unwrap();
    assert_eq!(notes_of(&g, b).len(), 4);
    assert_eq!(notes_of(&g, b)[0], (0.0, 1.0, 61));
    g.s.undo();
    g.s.undo();
    assert!(notes_of(&g, b).is_empty(), "one step each");
    // Before the item the notes would be hidden: refused.
    g.s.view_mut().cursor = 2.0 * BEAT;
    assert!(g.refused("note.paste", json!({ "item": b.to_string() })).contains("inside the item or after it"));

    // A cut takes them out and keeps them.
    g.s.run("note.cut", json!({ "item": a.to_string(), "notes": "0" })).unwrap();
    assert_eq!(notes_of(&g, a).len(), 3);
    assert_eq!(g.s.undo_title(), Some("Cut notes"));
    assert!(selected(&g).is_empty());
    g.s.view_mut().cursor = 2.5 * BEAT;
    g.s.run("note.paste", json!({ "item": a.to_string() })).unwrap();
    assert!(notes_of(&g, a).contains(&(2.5, 1.0, 60)));
    assert!(g.refused("note.copy", json!({ "item": b.to_string() })).contains("no notes are selected"));
}

#[test]
fn one_clipboard_holds_notes_or_time_whichever_was_copied_last() {
    let mut g = Song::new();
    let id = g.item(scale(2), 0.0, 8.0 * BEAT);
    g.s.run("note.copy", json!({ "notes": "0" })).unwrap();
    assert!(g.s.note_clip().is_some());
    g.s.view_mut().range = Some((0.0, BEAT));
    g.s.run("range.copy", json!({})).unwrap();
    assert!(g.s.note_clip().is_none() && g.s.clipboard().is_some(), "time was copied last");
    assert!(matches!(g.s.run("note.paste", json!({ "item": id.to_string() })), Err(moody_core::Error::Disabled(_))));
    g.s.run("note.copy", json!({ "item": id.to_string(), "notes": "0" })).unwrap();
    assert!(g.s.note_clip().is_some() && g.s.clipboard().is_none(), "notes were copied last");
}

#[test]
fn duplicate_puts_the_copies_right_after_the_selection_and_selects_them() {
    let mut g = Song::new();
    let id = g.item(scale(2), 0.0, 8.0 * BEAT);
    g.s.run("note.duplicate", json!({ "notes": "all" })).unwrap();
    assert_eq!(notes_of(&g, id), [(0.0, 1.0, 60), (1.0, 1.0, 61), (2.0, 1.0, 60), (3.0, 1.0, 61)]);
    assert_eq!(selected(&g), [(id, 2), (id, 3)], "the copies");
    assert_eq!(g.s.undo_title(), Some("Duplicate notes"));
    // Again, from the copies: it follows on.
    g.s.run("note.duplicate", json!({})).unwrap();
    assert_eq!(notes_of(&g, id)[4..], [(4.0, 1.0, 60), (5.0, 1.0, 61)]);
    g.s.undo();
    g.s.run("note.duplicate", json!({ "notes": "all" })).unwrap();
    assert_eq!(notes_of(&g, id).len(), 8, "the item is full");
    assert_eq!(g.get(id).len, 8.0 * BEAT);
}

#[test]
fn a_duplicate_or_a_paste_past_the_item_s_end_lengthens_the_item_to_the_bar_in_the_same_step() {
    let mut g = Song::new();
    // Seven eighths of a bar-long item: the copies start on the eighth and run into the next bar.
    let hats = Clip::new((0..7).map(|i| Note::new(i * PPQ / 2, PPQ / 2, 42, 100)).collect(), Vec::new());
    let id = g.item(hats, 0.0, 4.0 * BEAT);
    g.s.run("note.duplicate", json!({ "notes": "all" })).unwrap();
    assert_eq!(g.get(id).len, 8.0 * BEAT, "to the end of the bar the last copy ends in");
    assert_eq!(g.heard(id).len(), 14, "every copy is heard");
    assert_eq!(selected(&g).len(), 7);
    g.s.undo();
    assert_eq!((g.get(id).len, notes_of(&g, id).len()), (4.0 * BEAT, 7), "one step");
    // A paste at the cursor past the end, two beats into the next bar.
    g.s.run("note.copy", json!({ "notes": "0,1" })).unwrap();
    g.s.view_mut().cursor = 6.0 * BEAT;
    g.s.run("note.paste", json!({ "item": id.to_string() })).unwrap();
    assert_eq!(g.get(id).len, 8.0 * BEAT);
    assert_eq!(notes_of(&g, id)[7..], [(6.0, 0.5, 42), (6.5, 0.5, 42)]);
    g.s.undo();
    assert_eq!(g.get(id).len, 4.0 * BEAT);
}

#[test]
fn the_next_item_on_the_track_limits_how_far_a_duplicate_lengthens_and_refuses_what_would_not_fit() {
    let mut g = Song::new();
    let next = g.item(scale(1), 6.0 * BEAT, 4.0 * BEAT);
    let id = g.item(scale(2), 0.0, 2.0 * BEAT);
    // Two beats of notes: the copies fit before the next bar.
    g.s.run("note.duplicate", json!({ "notes": "all" })).unwrap();
    assert_eq!(g.get(id).len, 4.0 * BEAT);
    // The copies' copies end at beat 6, in a bar that ends at 8: the item goes as far as the next one.
    g.s.run("note.duplicate", json!({})).unwrap();
    assert_eq!(g.get(id).len, 6.0 * BEAT, "up to the next item");
    assert_eq!(g.heard(id).len(), 6);
    g.s.undo();
    g.s.undo();
    // Four beats of notes copied at once start at beat 4 and 5, 6 and 7: two past the next item.
    g.s.run("note.duplicate", json!({ "notes": "all" })).unwrap();
    let why = g.refused("note.duplicate", json!({ "notes": "all" }));
    assert!(why.contains("no room for the copies: the next item"), "{why}");
    assert_eq!(g.get(next).start, 6.0 * BEAT);
    // A paste at a cursor past the next item's start has no room either.
    g.s.run("note.copy", json!({ "notes": "0" })).unwrap();
    g.s.view_mut().cursor = 7.0 * BEAT;
    let why = g.refused("note.paste", json!({ "item": id.to_string() }));
    assert!(why.contains("no room for the pasted notes"), "{why}");
}

#[test]
fn glue_joins_the_selected_notes_of_each_pitch_into_one() {
    let mut g = Song::new();
    // C: two that touch, then one after a gap; D over them, alone; a C on another channel.
    let c = |at: i64, len: i64, vel: u8| Note::new(at, len, 60, vel);
    let other = Note { ch: 1, ..Note::new(0, PPQ, 60, 50) };
    let clip = Clip::new(vec![c(0, PPQ, 90), c(PPQ, PPQ, 40), c(3 * PPQ, PPQ, 70), Note::new(0, PPQ, 62, 80), other], Vec::new());
    let id = g.item(clip, 0.0, 8.0 * BEAT);
    assert!(g.refused("note.glue", json!({ "notes": "0,1" })).contains("two or more notes of one pitch"), "a C on each channel");
    g.s.run("note.glue", json!({ "notes": "all" })).unwrap();
    let notes = g.get(id).midi().unwrap().clip.notes.clone();
    let seen: Vec<_> = notes.iter().map(|n| (n.at, n.len, n.pitch, n.vel, n.ch)).collect();
    assert_eq!(seen, [(0, 4 * PPQ, 60, 90, 0), (0, PPQ, 60, 50, 1), (0, PPQ, 62, 80, 0)], "over the gap, the first's velocity");
    assert_eq!(selected(&g).len(), 3, "what is left is selected");
    assert_eq!(g.s.undo_title(), Some("Glue notes"));
    g.s.undo();
    assert_eq!(g.get(id).midi().unwrap().clip.notes.len(), 5);
}

#[test]
fn a_muted_note_is_kept_and_saved_and_not_heard() {
    let mut g = Song::new();
    let id = g.item(scale(3), 0.0, 8.0 * BEAT);
    g.s.run("note.toggle_mute", json!({ "notes": "1" })).unwrap();
    assert_eq!(g.s.undo_title(), Some("Mute or unmute notes"));
    assert_eq!(g.heard(id), [(0.0, 0.5, 60), (1.0, 1.5, 62)], "the item does not play it");
    let track = g.s.project().track(g.track).unwrap();
    assert_eq!(track.played_midi(None, &g.tempo()).notes.len(), 2, "nor the track");
    assert_eq!(notes_of(&g, id).len(), 3, "it is still there");
    assert_eq!(selected(&g), [(id, 1)], "and selected, to go on with");
    // Saved as a word on its line.
    let text = g.s.project().to_json();
    assert!(text.contains("\"960 960 61 100 muted\""), "{text}");
    let read = Project::from_json(&text).unwrap();
    assert!(read.item(id).unwrap().item.midi().unwrap().clip.notes[1].mute);
    // It is edited as any note, and stays muted.
    g.s.run("note.move", json!({ "beats": 0.5, "pitch": 2 })).unwrap();
    let note = g.get(id).midi().unwrap().clip.notes[1];
    assert!((note.at, note.pitch, note.mute) == (PPQ + PPQ / 2, 63, true));
    // Some muted and some not: all muted; all muted: all play.
    g.s.run("note.toggle_mute", json!({ "notes": "all" })).unwrap();
    assert!(g.heard(id).is_empty());
    g.s.run("note.toggle_mute", json!({ "notes": "all" })).unwrap();
    assert_eq!(g.heard(id).len(), 3);
}

#[test]
fn split_without_a_beat_cuts_at_the_cursor() {
    let mut g = Song::new();
    // The item begins a beat in: the cursor is on the timeline, not in the item's count.
    let id = g.item(scale(2), BEAT, 8.0 * BEAT);
    g.s.view_mut().cursor = 1.5 * BEAT;
    g.s.run("note.split", json!({ "notes": "all" })).unwrap();
    assert_eq!(notes_of(&g, id), [(0.0, 0.5, 60), (0.5, 0.5, 60), (1.0, 1.0, 61)]);
    assert_eq!(selected(&g), [(id, 0), (id, 1)], "both pieces");
}

fn velocities(g: &Song, id: ItemId) -> Vec<u8> {
    g.get(id).midi().unwrap().clip.notes.iter().map(|n| n.vel).collect()
}

#[test]
fn several_notes_stretch_together_from_the_first_note_s_start_or_an_anchor() {
    let mut g = Song::new();
    let id = g.item(scale(4), 0.0, 16.0 * BEAT);
    g.s.run("note.stretch", json!({ "notes": "1,2,3", "factor": 2.0 })).unwrap();
    assert_eq!(
        notes_of(&g, id),
        [(0.0, 1.0, 60), (1.0, 2.0, 61), (3.0, 2.0, 62), (5.0, 2.0, 63)],
        "starts and lengths doubled from the first selected note's start"
    );
    assert_eq!(selected(&g), [(id, 1), (id, 2), (id, 3)]);
    assert_eq!(g.s.undo_title(), Some("Stretch notes"));
    // Toward their end, which stays: the anchor is a beat of the item.
    g.s.run("note.stretch", json!({ "factor": 0.5, "anchor": 7.0 })).unwrap();
    assert_eq!(notes_of(&g, id)[1..], [(4.0, 1.0, 61), (5.0, 1.0, 62), (6.0, 1.0, 63)]);
    g.s.undo();
    g.s.undo();
    assert_eq!(notes_of(&g, id), [(0.0, 1.0, 60), (1.0, 1.0, 61), (2.0, 1.0, 62), (3.0, 1.0, 63)], "one step each");
    assert!(g.refused("note.stretch", json!({ "notes": "all", "factor": 0.0 })).contains("more than 0"));
    // However small, a note keeps a length.
    g.s.run("note.stretch", json!({ "notes": "all", "factor": 0.0001 })).unwrap();
    assert!(g.get(id).midi().unwrap().clip.notes.iter().all(|n| n.len >= 1));
}

#[test]
fn velocities_of_the_selected_notes_are_raised_levelled_and_tilted() {
    let mut g = Song::new();
    let mut clip = scale(4);
    for (note, vel) in clip.notes.iter_mut().zip([40, 80, 120, 100]) {
        note.vel = vel;
    }
    let id = g.item(clip, 0.0, 8.0 * BEAT);
    g.s.run("note.adjust_velocity", json!({ "notes": "all", "by": 10 })).unwrap();
    assert_eq!(velocities(&g, id), [50, 90, 127, 110], "raised, and held at 127");
    assert_eq!(g.s.undo_title(), Some("Raise or lower note velocities"));
    g.s.run("note.adjust_velocity", json!({ "by": -200 })).unwrap();
    assert_eq!(velocities(&g, id), [1, 1, 1, 1], "a note is never lowered to nothing");
    g.s.undo();
    g.s.undo();
    // Levelled: toward the mean of the three, all the way or part of it.
    g.s.run("note.level_velocity", json!({ "notes": "0,1,2", "amount": 50 })).unwrap();
    assert_eq!(velocities(&g, id), [60, 80, 100, 100]);
    g.s.run("note.level_velocity", json!({})).unwrap();
    assert_eq!(velocities(&g, id), [80, 80, 80, 100], "the fourth was not selected");
    assert_eq!(g.s.undo_title(), Some("Level note velocities"));
    // Tilted: the first down and the last up by as much, evenly between by time.
    g.s.run("note.tilt_velocity", json!({ "notes": "all", "by": 30 })).unwrap();
    assert_eq!(velocities(&g, id), [50, 70, 90, 127], "100 + 30 is held at 127");
    assert_eq!(g.s.undo_title(), Some("Tilt note velocities"));
    g.s.undo();
    g.s.run("note.tilt_velocity", json!({ "notes": "0,1,2", "by": -20 })).unwrap();
    assert_eq!(velocities(&g, id), [100, 80, 60, 100], "the other way: a slope down, about the middle note");
    // Notes that start together have no slope to take.
    let chord = g.item(Clip::new(vec![Note::new(0, PPQ, 60, 90), Note::new(0, PPQ, 64, 70)], Vec::new()), 8.0 * BEAT, 4.0 * BEAT);
    let why = g.refused("note.tilt_velocity", json!({ "item": chord.to_string(), "notes": "all", "by": 10 }));
    assert!(why.contains("start together"), "{why}");
}

fn two_chords() -> Clip {
    let chord = |at: i64| [60, 64, 67].map(|p| Note::new(at * PPQ, 2 * PPQ, p, 100));
    Clip::new([chord(0), chord(2)].concat(), Vec::new())
}

#[test]
fn chords_are_strummed_low_to_high_or_high_to_low_and_back_together() {
    let mut g = Song::new();
    let id = g.item(two_chords(), 0.0, 8.0 * BEAT);
    g.s.run("note.strum", json!({ "notes": "all", "by": 0.25 })).unwrap();
    let down = [(0.0, 2.0, 60), (0.125, 1.875, 64), (0.25, 1.75, 67)];
    let again = down.map(|(at, len, p)| (at + 2.0, len, p));
    assert_eq!(notes_of(&g, id), [down, again].concat(), "each chord from its lowest note, the ends staying");
    assert_eq!(g.s.undo_title(), Some("Strum notes"));
    // Added to the strum each has: a quarter back the other way is high to low.
    g.s.run("note.strum", json!({ "notes": "all", "by": -0.5 })).unwrap();
    assert_eq!(notes_of(&g, id)[..3], [(0.0, 2.0, 67), (0.125, 1.875, 64), (0.25, 1.75, 60)]);
    g.s.run("note.strum", json!({ "notes": "all", "by": 0.25 })).unwrap();
    assert_eq!(notes_of(&g, id), two_chords().notes.iter().map(|n| (n.at as f64 / PPQ as f64, 2.0, n.pitch)).collect::<Vec<_>>());
    assert_eq!(selected(&g).len(), 6, "the notes stay selected");
}

#[test]
fn strummed_ends_let_go_one_after_another_and_starts_keep_a_length() {
    let mut g = Song::new();
    let id = g.item(two_chords(), 0.0, 8.0 * BEAT);
    g.s.run("note.strum", json!({ "notes": "0,1,2", "by": 0.5, "ends": true })).unwrap();
    assert_eq!(notes_of(&g, id)[..3], [(0.0, 2.0, 60), (0.0, 2.25, 64), (0.0, 2.5, 67)], "the starts stay");
    // A start strum stops a 64th before the chord's earliest end.
    g.s.run("note.strum", json!({ "notes": "3,4,5", "by": 8.0 })).unwrap();
    assert_eq!(notes_of(&g, id)[5], (3.9375, 0.0625, 67));
    assert!(g.refused("note.strum", json!({ "notes": "0,3", "by": 0.25 })).contains("no chord"));
}
