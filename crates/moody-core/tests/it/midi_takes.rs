//! Takes of MIDI in the core (C-7): MIDI is recorded, chosen, moved and heard alone as
//! audio is, with the model's rules at a cut (`played.rs`); and an edit group of a MIDI
//! track and an audio track (a trigger beside its mic) is comped as one.

use moody_core::{Recorded, RecordedMidi, Session, add_captures_with_midi, add_recordings_with_midi};
use moody_model::*;
use serde_json::{Value, json};

/// 120 bpm: a tick is this long, and a beat half a second.
const TICK: f64 = 0.5 / PPQ as f64;

struct Song {
    s: Session,
    track: TrackId,
}

/// Eight quarter notes from beat 0, a semitone apart, from `pitch`.
fn phrase(pitch: u8) -> Clip {
    Clip::new((0..8).map(|i| Note::new(i * PPQ, PPQ, pitch + i as u8, 100)).collect(), Vec::new())
}

fn midi_take(track: TrackId, clip: &Clip, start: f64, len: f64) -> RecordedMidi {
    let secs = |tick: i64| start + tick as f64 * TICK;
    let notes = clip.notes.iter().map(|n| (secs(n.at), secs(n.end()), *n)).collect();
    let controls = clip.controls.iter().map(|c| (secs(c.at), *c)).collect();
    RecordedMidi { track, notes, controls, from: start, until: start + len }
}

impl Song {
    /// An instrument track with nothing on it.
    fn empty() -> Self {
        let mut s = Session::new(Project::new());
        s.run("track.add_instrument", json!({ "kind": "", "name": "Keys" })).unwrap();
        let track = *s.view().selection.tracks.iter().next().unwrap();
        Self { s, track }
    }

    /// An instrument track with three takes from 0 to 4 s, their notes from C3, C4 and C5,
    /// each on its lane: take 1 plays to 1 s, take 2 to 2 s and take 3 from there.
    fn new() -> Self {
        let mut song = Self::empty();
        for pitch in [48, 60, 72] {
            song.record(&phrase(pitch), 0.0, 4.0);
        }
        song.swipe(0, 0.0, 1.0);
        song.swipe(1, 1.0, 2.0);
        song
    }

    fn record(&mut self, clip: &Clip, start: f64, len: f64) -> ItemId {
        add_recordings_with_midi(&mut self.s, vec![], vec![midi_take(self.track, clip, start, len)]).unwrap()[0]
    }

    fn track(&self) -> &Track {
        self.s.project().track(self.track).unwrap()
    }

    fn lane(&self, n: usize) -> String {
        self.track().lanes[n].id.to_string()
    }

    fn swipe(&mut self, lane: usize, start: f64, end: f64) {
        self.s.run("lanes.activate", json!({ "lane": self.lane(lane), "start": start, "end": end })).unwrap();
    }

    /// Each lane's items as (start, end, plays).
    fn shape(&self) -> Vec<Vec<(f64, f64, bool)>> {
        self.track().lanes.iter().map(|l| l.items.iter().map(|i| (i.start, i.end(), !i.mute)).collect()).collect()
    }

    fn tempo(&self) -> TempoMap {
        self.s.project().props.tempo.clone()
    }

    /// What the track plays: (on, off, pitch, velocity), milliseconds rounded.
    fn played(&self) -> Vec<(i64, i64, u8, u8)> {
        played(self.track(), None, &self.tempo())
    }

    /// Runs `action`, which is one undo step that brings back what was played.
    fn step(&mut self, action: &str, args: Value) {
        let (before, played) = (self.s.project().clone(), self.played());
        self.s.run(action, args).unwrap_or_else(|e| panic!("{action}: {e}"));
        let after = self.s.project().clone();
        assert!(self.s.undo(), "{action} is an undo step");
        assert_eq!(*self.s.project(), before, "{action} is one undo step");
        assert_eq!(self.played(), played);
        assert!(self.s.redo());
        assert_eq!(*self.s.project(), after);
    }
}

fn played(track: &Track, audition: Option<LaneId>, tempo: &TempoMap) -> Vec<(i64, i64, u8, u8)> {
    let ms = |t: f64| (t * 1e3).round() as i64;
    track.played_midi(audition, tempo).notes.iter().map(|n| (ms(n.on), ms(n.off), n.note.pitch, n.vel)).collect()
}

/// (on, off, pitch) of quarter notes on the beats `beats`, from `pitch` at beat 0.
fn quarters(pitch: u8, beats: std::ops::Range<i64>) -> Vec<(i64, i64, u8, u8)> {
    beats.map(|b| (b * 500, (b + 1) * 500, pitch + b as u8, 100)).collect()
}

fn all(parts: &[Vec<(i64, i64, u8, u8)>]) -> Vec<(i64, i64, u8, u8)> {
    parts.concat()
}

#[test]
fn recording_midi_over_midi_lands_each_take_on_a_lane_and_the_last_plays() {
    let mut song = Song::empty();
    song.record(&phrase(48), 0.0, 4.0);
    assert!(!song.track().has_takes(), "the first is an ordinary item");
    song.record(&phrase(60), 0.0, 4.0);
    song.record(&phrase(72), 1.0, 2.0);
    let names: Vec<&str> = song.track().lanes.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["Take 1", "Take 2", "Take 3"]);
    assert_eq!(song.shape()[0], [(0.0, 4.0, false)], "the first take never played after the second: it is whole");
    assert_eq!(song.shape()[1], [(0.0, 1.0, true), (1.0, 3.0, false), (3.0, 4.0, true)]);
    // The third take's notes are counted from 1 s: its C on beat 2.
    assert_eq!(song.played(), all(&[quarters(60, 0..2), quarters(70, 2..6), quarters(60, 6..8)]));
    assert_eq!(song.s.undo_title(), Some("Record"));
}

#[test]
fn captured_passes_of_midi_land_in_the_order_played_and_the_last_plays() {
    let mut song = Song::empty();
    let track = song.track;
    // Three times round a loop from 0 to 2 s, as the capture hands the passes out (the
    // engine's side of it is in its `midi_input` tests): the first pass's last note was
    // still held when the loop went round, and ends with its pass.
    let held = Clip::new(vec![Note::new(0, PPQ, 48, 100), Note::new(3 * PPQ, PPQ, 50, 100)], vec![]);
    let passes =
        vec![midi_take(track, &held, 0.0, 2.0), midi_take(track, &phrase(60), 0.0, 2.0), midi_take(track, &phrase(72), 0.0, 2.0)];
    add_captures_with_midi(&mut song.s, vec![], passes).unwrap();
    assert_eq!(song.s.undo_title(), Some("Capture"));
    assert_eq!(song.shape(), [[(0.0, 2.0, false)], [(0.0, 2.0, false)], [(0.0, 2.0, true)]], "a lane each");
    assert_eq!(song.played(), quarters(72, 0..4));
    let first = played(song.track(), Some(song.track().lanes[0].id), &song.tempo());
    assert_eq!(first, [(0, 500, 48, 100), (1500, 2000, 50, 100)], "the held note ends with its pass");
    let second = played(song.track(), Some(song.track().lanes[1].id), &song.tempo());
    assert_eq!(second, quarters(60, 0..4), "and is not played again at the start of the next");
}

#[test]
fn a_swipe_makes_a_midi_take_play_over_the_stretch_and_back_heals_the_cuts() {
    let mut song = Song::new();
    assert_eq!(song.played(), all(&[quarters(48, 0..2), quarters(60, 2..4), quarters(72, 4..8)]));
    let before = song.shape();
    song.step("lanes.activate", json!({ "lane": song.lane(0), "start": 1.5, "end": 3.0 }));
    assert_eq!(song.played(), all(&[quarters(48, 0..2), quarters(60, 2..3), quarters(48, 3..6), quarters(72, 6..8)]));
    // A swipe never reaches past the take's item, as on audio.
    song.s.run("lanes.activate", json!({ "lane": song.lane(1), "start": 3.5, "end": 9.0 })).unwrap();
    assert_eq!(song.shape()[1].last(), Some(&(3.5, 4.0, true)));
    assert_eq!(song.played()[7..], quarters(60, 7..8)[..]);
    // Back to what played before: the cuts that say nothing are gone again.
    song.s.run("lanes.activate", json!({ "lane": song.lane(2), "start": 3.0, "end": 4.0 })).unwrap();
    song.s.run("lanes.activate", json!({ "lane": song.lane(1), "start": 1.5, "end": 2.0 })).unwrap();
    song.s.run("lanes.activate", json!({ "lane": song.lane(2), "start": 2.0, "end": 3.0 })).unwrap();
    assert_eq!(song.played(), all(&[quarters(48, 0..2), quarters(60, 2..4), quarters(72, 4..8)]));
    assert_eq!(song.shape(), before);
}

#[test]
fn a_note_played_a_little_early_is_picked_up_at_a_hard_cut_between_takes() {
    let mut song = Song::new();
    // Take 2's piece from 1 to 2 s, with a note 10 ms before the cut: 19 ticks behind its edge.
    let piece = song.track().lanes[1].items[1].clone();
    assert_eq!((piece.start, piece.mute), (1.0, false));
    let early = |ticks: i64| {
        let clip = Clip::new(vec![Note::new(-ticks, PPQ, 90, 100)], vec![]);
        Item { content: Content::Midi(Midi::new(clip)), ..piece.clone() }
    };
    song.s.edit("Early", |t| t.apply(Op::SetItem(early(19)))).unwrap();
    assert_eq!(song.played()[2], (1000, 1490, 90, 100), "picked up: played from the cut to where it was let go");
    // The window is 20 ms: a note 30 ms early is not the downbeat played early.
    song.s.edit("Earlier", |t| t.apply(Op::SetItem(early(58)))).unwrap();
    assert!(song.played().iter().all(|n| n.2 != 90));
}

#[test]
fn a_midi_take_moves_and_copies_among_the_lanes() {
    let mut song = Song::new();
    let id = song.track().lanes[2].items[2].id;
    let whole = all(&[quarters(48, 0..2), quarters(60, 2..4), quarters(72, 4..8)]);
    // To a lane of its own: heard as before.
    song.step("lane.move_item", json!({ "item": id.to_string(), "lane": "new" }));
    assert_eq!(song.track().lanes.len(), 4);
    assert_eq!(song.played(), whole);
    // A copy of a piece that plays, a second later, plays where it lands.
    song.step("lane.copy_item", json!({ "item": id.to_string(), "lane": "new", "seconds": 2.0 }));
    assert_eq!(song.track().lanes.len(), 5);
    let moved: Vec<_> = quarters(72, 4..8).iter().map(|n| (n.0 + 2000, n.1 + 2000, n.2, n.3)).collect();
    assert_eq!(song.played(), all(&[whole, moved]));
    // In time on its own lane, over nothing that plays: its notes go with it.
    song.step("lane.move_item", json!({ "item": id.to_string(), "lane": song.lane(3), "seconds": -0.5 }));
    assert!(song.played().contains(&(1500, 2000, 76, 100)), "{:?}", song.played());
}

#[test]
fn midi_lanes_are_renamed_reordered_and_heard_alone() {
    let mut song = Song::new();
    song.step("lane.rename", json!({ "lane": song.lane(1), "name": "Verse" }));
    assert_eq!(song.track().lanes[1].name, "Verse");
    let whole = all(&[quarters(48, 0..2), quarters(60, 2..4), quarters(72, 4..8)]);
    song.step("lane.move", json!({ "lane": song.lane(1), "by": 1 }));
    assert_eq!(song.track().lanes[2].name, "Verse");
    assert_eq!(song.played(), whole, "the order of the lanes means nothing");
    // Heard alone: all of the lane, muted pieces too, and no undo step.
    let lane = song.track().lanes[2].id;
    let steps = song.s.undo_title().map(String::from);
    song.s.run("lane.audition", json!({ "lane": lane.to_string() })).unwrap();
    assert_eq!(song.s.view().audition, Some(lane));
    assert_eq!(song.s.undo_title().map(String::from), steps);
    assert_eq!(played(song.track(), song.s.view().audition, &song.tempo()), quarters(60, 0..8));
    song.s.run("lane.audition", json!({ "lane": lane.to_string() })).unwrap();
    assert_eq!(song.s.view().audition, None);
}

/// A trigger track of MIDI and a mic track of audio, each with three takes from 0 to 4 s,
/// in one edit group.
struct Kit {
    s: Session,
    trigger: TrackId,
    mic: TrackId,
}

fn kit() -> Kit {
    let mut s = Session::new(Project::new());
    s.run("track.add_instrument", json!({ "kind": "", "name": "Trigger" })).unwrap();
    let trigger = *s.view().selection.tracks.iter().next().unwrap();
    s.run("track.add", json!({ "name": "Kick" })).unwrap();
    let mic = *s.view().selection.tracks.iter().next().unwrap();
    assert_ne!(trigger, mic);
    s.view_mut().selection.tracks = [trigger, mic].into();
    s.run("group.toggle", Value::Null).unwrap();
    for (n, pitch) in [36u8, 38, 40].into_iter().enumerate() {
        let source = Source {
            id: SourceId::new(),
            path: format!("kick{n}.wav"),
            hash: format!("kick{n}"),
            rate: 48_000,
            channels: 1,
            frames: 480_000,
        };
        let audio = Recorded { track: mic, source, file_start: -1.0, from: 0.0, until: 4.0 };
        add_recordings_with_midi(&mut s, vec![audio], vec![midi_take(trigger, &phrase(pitch), 0.0, 4.0)]).unwrap();
    }
    Kit { s, trigger, mic }
}

impl Kit {
    fn track(&self, id: TrackId) -> &Track {
        self.s.project().track(id).unwrap()
    }

    fn lane(&self, id: TrackId, n: usize) -> String {
        self.track(id).lanes[n].id.to_string()
    }

    /// Each lane's items as (start, end, plays), to the microsecond.
    fn shape(&self, id: TrackId) -> Vec<Vec<(f64, f64, bool)>> {
        let us = |t: f64| (t * 1e6).round() / 1e6;
        self.track(id).lanes.iter().map(|l| l.items.iter().map(|i| (us(i.start), us(i.end()), !i.mute)).collect()).collect()
    }

    fn same(&self, why: &str) {
        assert_eq!(self.shape(self.trigger), self.shape(self.mic), "{why}");
    }

    /// The pieces that meet at the cut at `at` on a track, as the arguments name them.
    fn cut(&self, id: TrackId, at: f64) -> Value {
        let cut = *self.track(id).cuts().iter().find(|c| (c.at - at).abs() < 1e-6).unwrap();
        json!({ "left": cut.left.to_string(), "right": cut.right.to_string() })
    }
}

#[test]
fn a_midi_track_grouped_with_an_audio_track_is_comped_with_it_lane_for_lane() {
    let mut k = kit();
    assert_eq!(k.s.project().props.groups.len(), 1);
    k.same("as recorded");
    assert_eq!(k.shape(k.mic), [[(0.0, 4.0, false)], [(0.0, 4.0, false)], [(0.0, 4.0, true)]]);
    // A swipe on the MIDI track's lane makes the mic's lane play over the same stretch.
    k.s.run("lanes.activate", json!({ "lane": k.lane(k.trigger, 0), "start": 0.0, "end": 1.0 })).unwrap();
    assert_eq!(k.shape(k.mic)[0], [(0.0, 1.0, true), (1.0, 4.0, false)]);
    k.same("a swipe on the trigger");
    assert!(k.s.undo());
    k.same("one undo step");
    assert!(k.s.redo());
    // And one on the mic's lane makes the trigger's play.
    k.s.run("lanes.activate", json!({ "lane": k.lane(k.mic, 1), "start": 1.0, "end": 2.0 })).unwrap();
    assert_eq!(k.shape(k.trigger)[1], [(0.0, 1.0, false), (1.0, 2.0, true), (2.0, 4.0, false)]);
    k.same("a swipe on the mic");
    // A click on a piece of one switches the same stretch on the other.
    let under = k.track(k.mic).lanes[2].items[1].id;
    k.s.run("lanes.choose", json!({ "item": under.to_string() })).unwrap();
    assert!(!k.track(k.trigger).lanes[2].items[1].mute);
    k.same("a click on the mic");
    assert!(k.s.undo());
    // A cut moved on one moves on the other, and so does its crossfade.
    let mut args = k.cut(k.trigger, 1.0);
    args["to"] = json!(1.25);
    k.s.run("lanes.move_cut", args).unwrap();
    assert_eq!(k.shape(k.mic)[0][0], (0.0, 1.25, true));
    k.same("a cut moved");
    let mut args = k.cut(k.mic, 1.25);
    args["seconds"] = json!(0.1);
    k.s.run("lanes.set_cut_fade", args).unwrap();
    assert_eq!(k.shape(k.trigger)[0][0], (0.0, 1.3, true));
    k.same("a crossfade set");
    // Clean up on one track of the group cleans up both.
    k.s.view_mut().selection.tracks = [k.trigger].into();
    k.s.run("lanes.clean_up", Value::Null).unwrap();
    assert!(k.track(k.mic).items().all(|i| !i.mute));
    k.same("cleaned up");
}
