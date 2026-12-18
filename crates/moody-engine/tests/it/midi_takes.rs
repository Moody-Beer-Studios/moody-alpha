//! Takes of MIDI as they are heard (C-7): a choice across MIDI takes rendered through the
//! test instrument. A note held into a cut ends there, the incoming take's early note is
//! picked up, controllers are chased into the incoming take's state, and no note is left
//! sounding, whatever is chosen, moved and muted.

use crate::midi::{Heard, RATE, factory, frequency, hz, onset, synth_slot};
use moody_core::{RecordedMidi, Session, add_recordings_with_midi};
use moody_engine::{KernelCache, Media, Quality, Rack, compile_in, render};
use moody_model::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

/// 120 bpm: a tick is this long, and a beat half a second.
const TICK: f64 = 0.5 / PPQ as f64;

fn frame(secs: f64) -> usize {
    (secs * RATE as f64).round() as usize
}

fn cc(at: i64, n: u8, value: u16) -> Control {
    Control { at, ch: 0, kind: ControlKind::Cc(n), value }
}

fn bend(at: i64, value: u16) -> Control {
    Control { at, ch: 0, kind: ControlKind::PitchBend, value }
}

pub struct Takes {
    pub s: Session,
    pub track: TrackId,
    pub heard: Arc<Heard>,
}

impl Takes {
    /// An instrument track playing the test synth.
    pub fn new() -> Self {
        let mut s = Session::new(Project::new());
        s.run("track.add_instrument", json!({ "kind": "", "name": "Keys" })).unwrap();
        let track = *s.view().selection.tracks.iter().next().unwrap();
        let mut props = s.project().track(track).unwrap().props.clone();
        props.fx = vec![synth_slot()];
        s.edit("Synth", |t| t.apply(Op::SetTrack { id: track, props })).unwrap();
        let heard = Arc::new(Heard::default());
        heard.log.lock().unwrap().reserve(1 << 16);
        Self { s, track, heard }
    }

    /// Records `clip`, its ticks counted from `start`, as an item from `start`, `len`
    /// seconds long: each lands on a lane free there and plays.
    pub fn record(&mut self, clip: &Clip, start: f64, len: f64) -> ItemId {
        let secs = |tick: i64| start + tick as f64 * TICK;
        let notes = clip.notes.iter().map(|n| (secs(n.at), secs(n.end()), *n)).collect();
        let controls = clip.controls.iter().map(|c| (secs(c.at), *c)).collect();
        let take = RecordedMidi { track: self.track, notes, controls, from: start, until: start + len };
        add_recordings_with_midi(&mut self.s, vec![], vec![take]).unwrap()[0]
    }

    /// Three takes from 0 to 4 s, each on its lane, the last one playing.
    pub fn of(clips: [&Clip; 3]) -> Self {
        let mut takes = Self::new();
        for clip in clips {
            takes.record(clip, 0.0, 4.0);
        }
        takes
    }

    pub fn track(&self) -> &Track {
        self.s.project().track(self.track).unwrap()
    }

    /// The lane of take `n`, from 1.
    pub fn lane(&self, n: usize) -> LaneId {
        self.track().lanes[n - 1].id
    }

    pub fn run(&mut self, action: &str, args: Value) {
        self.s.run(action, args).unwrap_or_else(|e| panic!("{action}: {e}"));
    }

    pub fn swipe(&mut self, take: usize, start: f64, end: f64) {
        self.run("lanes.activate", json!({ "lane": self.lane(take).to_string(), "start": start, "end": end }));
    }

    /// The left channel of `secs` of `project` from 0, and every message the instrument got.
    pub fn render_of(&self, project: &Project, secs: f64) -> (Vec<f32>, Vec<(u64, [u8; 3])>) {
        self.heard.log.lock().unwrap().clear();
        let mut rack = Rack::new(factory(self.heard.clone()));
        let mut kernels = KernelCache::default();
        let plan = compile_in(project, &Media::new(), RATE as f64, Quality::Offline, &mut kernels, &mut rack);
        let out = render(Arc::new(plan), 0.0, secs);
        let log = self.heard.log.lock().unwrap().clone();
        assert_eq!(self.heard.sounding.load(Relaxed), 0, "no note is left sounding");
        no_hanging(&log);
        (out.iter().step_by(2).copied().collect(), log)
    }

    pub fn render(&self, secs: f64) -> (Vec<f32>, Vec<(u64, [u8; 3])>) {
        self.render_of(self.s.project(), secs)
    }
}

/// Every note-on that reached the instrument has its note-off, and no key is played
/// again while it sounds.
pub fn no_hanging(log: &[(u64, [u8; 3])]) {
    let mut sounding = [[false; 128]; 16];
    for (at, b) in log {
        let (ch, pitch) = ((b[0] & 15) as usize, (b[1] & 127) as usize);
        match b[0] & 0xf0 {
            0x90 if b[2] > 0 => {
                assert!(!sounding[ch][pitch], "key {pitch} played again at frame {at} while it sounds: {log:?}");
                sounding[ch][pitch] = true;
            }
            0x80 | 0x90 => sounding[ch][pitch] = false,
            _ => {}
        }
    }
    let left: Vec<usize> = (0..128).filter(|p| sounding.iter().any(|ch| ch[*p])).collect();
    assert!(left.is_empty(), "notes left sounding: {left:?}");
}

/// The messages at `frame`, in the order the instrument got them.
fn at(log: &[(u64, [u8; 3])], frame: usize) -> Vec<[u8; 3]> {
    log.iter().filter(|(f, _)| *f == frame as u64).map(|(_, b)| *b).collect()
}

fn note(at: i64, len: i64, pitch: u8) -> Note {
    Note::new(at, len, pitch, 100)
}

#[test]
fn a_note_held_into_a_cut_ends_there_and_the_incoming_take_plays_from_it() {
    // Take 1 holds C for 3 beats; take 2 plays G on beat 2 and held E from beat 0.
    let a = Clip::new(vec![note(0, 3 * PPQ, 60)], vec![]);
    let b = Clip::new(vec![note(0, 4 * PPQ, 64), note(2 * PPQ, 2 * PPQ, 67)], vec![]);
    let mut t = Takes::of([&a, &b, &Clip::default()]);
    t.swipe(1, 0.0, 1.0);
    t.swipe(2, 1.0, 2.0);
    let (x, log) = t.render(3.0);
    assert_eq!(onset(&x, 0), Some(0));
    assert!((frequency(&x, frame(0.1), frame(0.9)) - hz(60)).abs() < 0.5, "take 1's C up to the cut");
    assert!((frequency(&x, frame(1.1), frame(1.9)) - hz(67)).abs() < 0.5, "then take 2's G alone: its held E began before");
    assert_eq!(at(&log, frame(1.0)), [[0x80, 60, 64], [0x90, 67, 100]], "the C ends on the cut, before the G begins");
    assert!(x[frame(2.0)..].iter().all(|s| *s == 0.0), "take 3, empty, from 2 s");
    assert_eq!(log.len(), 4, "{log:?}");
}

#[test]
fn a_note_held_across_a_cut_between_pieces_that_carry_on_is_played_once_and_whole() {
    // C held for three beats under the pedal; the take is cut on beat 1 and on beat 2.
    let a = Clip::new(vec![note(0, 3 * PPQ, 60), note(PPQ, PPQ, 64)], vec![cc(0, 64, 127)]);
    let mut t = Takes::new();
    let id = t.record(&a, 0.0, 4.0);
    let (_, whole) = t.render(3.0);
    t.s.view_mut().selection.items = [id].into();
    t.run("item.split_at", json!({ "seconds": 0.5 }));
    t.run("item.split_at", json!({ "seconds": 1.0 }));
    assert_eq!(t.track().items().count(), 3);
    let (_, log) = t.render(3.0);
    assert_eq!(log, whole, "the cuts are not heard: no note-off, no pedal lifted, nothing chased");
    assert_eq!(log.iter().filter(|(_, b)| b[0] == 0x90 && b[1] == 60).count(), 1);
    // Another take chosen for the middle and the first again: the cuts stay out of what is heard.
    t.record(&Clip::new(vec![note(0, PPQ, 72)], vec![]), 0.5, 0.5);
    assert!(t.render(3.0).1 != whole);
    let middle = t.track().lanes[0].items.iter().find(|i| i.mute).unwrap().id;
    t.run("lanes.choose", json!({ "item": middle.to_string() }));
    assert_eq!(t.render(3.0).1, whole);
}

#[test]
fn a_note_played_just_before_a_cut_is_picked_up_and_one_of_the_outgoing_take_there_is_not_played() {
    // 19 ticks are just under 10 ms, 58 ticks 30 ms.
    let a = Clip::new(vec![note(0, PPQ, 60), note(2 * PPQ - 10, PPQ, 62)], vec![]);
    let b = Clip::new(vec![note(2 * PPQ - 58, 40, 65), note(2 * PPQ - 19, PPQ, 67)], vec![]);
    let mut t = Takes::of([&a, &b, &Clip::default()]);
    t.swipe(1, 0.0, 1.0);
    t.swipe(2, 1.0, 2.0);
    let (x, log) = t.render(3.0);
    let ons: Vec<(u64, u8)> = log.iter().filter(|(_, b)| b[0] == 0x90).map(|(f, b)| (*f, b[1])).collect();
    assert_eq!(
        ons,
        [(0, 60), (frame(1.0) as u64, 67)],
        "the G, 10 ms early, from the cut; the D, 5 ms before it, not; the F, 30 ms early, neither"
    );
    assert!((frequency(&x, frame(1.05), frame(1.45)) - hz(67)).abs() < 0.5);
    let off = log.iter().find(|(_, b)| *b == [0x80, 67, 64]).unwrap().0;
    assert_eq!(off, frame(1.0 + (PPQ - 19) as f64 * TICK) as u64, "it ends where it was let go");

    // Where the two pieces overlap, the overlap before the cut is the window: the cut
    // made a crossfade of 100 ms picks the F up too, for as long as it was held.
    let cut = *t.track().cuts().iter().find(|c| (c.at - 1.0).abs() < 1e-9).unwrap();
    t.run("lanes.set_cut_fade", json!({ "left": cut.left.to_string(), "right": cut.right.to_string(), "seconds": 0.1 }));
    let (_, log) = t.render(3.0);
    let b: Vec<(u64, [u8; 3])> = log.into_iter().filter(|(f, _)| *f >= frame(1.0) as u64).collect();
    assert_eq!(b[..2], [(frame(1.0) as u64, [0x90, 65, 100]), (frame(1.0) as u64, [0x90, 67, 100])]);
    assert_eq!(b[2], (frame(1.0 + 40.0 * TICK) as u64, [0x80, 65, 64]), "the F keeps its 40 ticks");
}

#[test]
fn controllers_are_chased_into_the_incoming_take_at_a_cut() {
    // Take 1 presses the pedal, bends up, turns the filter and the modulation wheel.
    let a = Clip::new(vec![note(0, 3 * PPQ, 60)], vec![cc(PPQ, 64, 127), bend(PPQ, 12000), cc(PPQ, 74, 50), cc(PPQ, 1, 90)]);
    // Take 2 set its own bend before the cut and nothing else.
    let b = Clip::new(vec![note(2 * PPQ, PPQ, 67)], vec![bend(0, 9000)]);
    let mut t = Takes::of([&a, &b, &Clip::default()]);
    t.swipe(1, 0.0, 1.0);
    t.swipe(2, 1.0, 2.0);
    let (_, log) = t.render(3.0);
    assert_eq!(
        at(&log, frame(1.0)),
        [[0x80, 60, 64], [0xb0, 1, 0], [0xb0, 64, 0], [0xe0, (9000 & 127) as u8, (9000 >> 7) as u8], [0x90, 67, 100]],
        "the note ends, the wheel and the pedal go back to rest, the bend to take 2's; the filter is left"
    );
    // Into take 3, which set nothing: the bend goes back to the centre.
    assert_eq!(at(&log, frame(2.0)), [[0xe0, 0, 64]]);
}

#[test]
fn a_pedal_down_on_both_sides_is_lifted_and_pressed_again_so_the_outgoing_notes_end() {
    let a = Clip::new(vec![note(0, 3 * PPQ, 60)], vec![cc(0, 64, 127)]);
    let b = Clip::new(vec![note(2 * PPQ, PPQ, 67)], vec![cc(10, 64, 127)]);
    let mut t = Takes::of([&a, &b, &Clip::default()]);
    t.swipe(1, 0.0, 1.0);
    t.swipe(2, 1.0, 2.0);
    let (_, log) = t.render(3.0);
    assert_eq!(at(&log, frame(1.0)), [[0x80, 60, 64], [0xb0, 64, 0], [0xb0, 64, 127], [0x90, 67, 100]]);
}

#[test]
fn a_program_with_its_bank_is_chased_into_the_incoming_take() {
    let program = |at: i64, bank: u16, value: u16| Control { at, ch: 0, kind: ControlKind::Program { bank: Some(bank) }, value };
    let a = Clip::new(vec![], vec![program(0, 1, 5)]);
    let b = Clip::new(vec![], vec![program(0, 130, 9)]);
    let mut t = Takes::of([&a, &b, &Clip::default()]);
    t.swipe(1, 0.0, 1.0);
    t.swipe(2, 1.0, 2.0);
    let (_, log) = t.render(3.0);
    assert_eq!(at(&log, 0), [[0xb0, 0, 0], [0xb0, 32, 1], [0xc0, 5, 0]]);
    assert_eq!(at(&log, frame(1.0)), [[0xb0, 0, 1], [0xb0, 32, 2], [0xc0, 9, 0]], "take 2's program, set before the cut");
    assert_eq!(at(&log, frame(2.0)), [] as [[u8; 3]; 0], "take 3 has none: the program is left");
}

#[test]
fn an_item_gain_is_heard_as_velocity_and_a_muted_piece_is_silent() {
    let a = Clip::new(vec![note(0, PPQ, 60)], vec![]);
    let b = Clip::new(vec![note(2 * PPQ, PPQ, 67)], vec![]);
    let mut t = Takes::of([&a, &b, &Clip::default()]);
    t.swipe(1, 0.0, 1.0);
    t.swipe(2, 1.0, 2.0);
    t.s.view_mut().selection.items = t.track().items().filter(|i| !i.mute).map(|i| i.id).collect();
    t.run("item.set_gain", json!({ "db": -6.0 }));
    let (_, log) = t.render(3.0);
    let vel = (100.0 * moody_dsp::db_to_gain(-6.0)).round() as u8;
    assert_eq!(at(&log, 0), [[0x90, 60, vel]]);
    assert_eq!(at(&log, frame(1.0)), [[0x90, 67, vel]]);
    let second = t.track().lanes[1].items.iter().find(|i| !i.mute).unwrap().id;
    t.s.view_mut().selection.items = [second].into();
    t.run("item.toggle_mute", Value::Null);
    let (x, log) = t.render(3.0);
    assert_eq!(log.len(), 2, "take 1's note alone: {log:?}");
    assert!(x[frame(1.0)..].iter().all(|s| *s == 0.0));
}

/// A small generator, so that the run is the same every time.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn unit(&mut self) -> f64 {
        (self.next() % 1_000_000) as f64 / 1e6
    }
}

/// A take of up to `n` notes and some controller moves, by `rng`.
fn random_take(rng: &mut Rng, n: usize) -> Clip {
    let mut notes = Vec::new();
    for _ in 0..n {
        let at = rng.below(8 * PPQ as u64) as i64;
        let len = 20 + rng.below(2 * PPQ as u64) as i64;
        let note = Note::new(at, len, 48 + rng.below(30) as u8, 30 + rng.below(90) as u8);
        // A key cannot be played while it is held.
        if notes.iter().all(|n: &Note| n.pitch != note.pitch || n.end() <= note.at || note.end() <= n.at) {
            notes.push(note);
        }
    }
    let mut controls = Vec::new();
    for _ in 0..12 {
        let at = rng.below(8 * PPQ as u64) as i64;
        controls.push(match rng.below(5) {
            0 => cc(at, 64, if rng.below(2) == 0 { 0 } else { 127 }),
            1 => bend(at, rng.below(16384) as u16),
            2 => cc(at, 1, rng.below(128) as u16),
            3 => cc(at, 7, rng.below(128) as u16),
            _ => Control {
                at,
                ch: 0,
                kind: ControlKind::Program { bank: Some(rng.below(300) as u16) },
                value: rng.below(128) as u16,
            },
        });
    }
    Clip::new(notes, controls)
}

/// The instrument got a note-on for every note the model says the track plays, and no
/// other (`Track::played_midi`); `render` itself checks that none is left sounding and
/// that no key is played again while it sounds.
fn plays_what_the_model_says(t: &Takes, why: &str) {
    let (_, log) = t.render(5.0);
    let ons = log.iter().filter(|(_, b)| b[0] & 0xf0 == 0x90 && b[2] > 0).count();
    let played = t.track().played_midi(None, &t.s.project().props.tempo);
    let heard = played.notes.iter().filter(|n| n.on < 5.0).count();
    assert_eq!(ons, heard, "{why}");
}

#[test]
fn after_any_run_of_choices_and_edits_no_note_hangs_and_the_instrument_gets_what_plays() {
    for seed in [0x9e37_79b9_7f4a_7c15u64, 0x1234_5678_9abc_def1, 0x0bad_cafe_f00d_d00d] {
        let mut rng = Rng(seed);
        let mut t = Takes::new();
        t.record(&random_take(&mut rng, 30), 0.0, 4.0);
        t.record(&random_take(&mut rng, 30), 0.0171, 3.9);
        t.record(&random_take(&mut rng, 30), 0.25, 3.7);
        plays_what_the_model_says(&t, "as recorded");
        let mut made = 0;
        for step in 0..30 {
            let track = t.track().clone();
            let place = rng.below(track.lanes.len() as u64) as usize;
            let lane = track.lanes[place].id.to_string();
            let (a, b) = (rng.unit() * 4.0, rng.unit() * 4.0);
            let cuts = track.cuts();
            let cut = cuts.get(rng.below(cuts.len().max(1) as u64) as usize).copied();
            let ends = |cut: Cut| json!({ "left": cut.left.to_string(), "right": cut.right.to_string() });
            let items = &track.lanes[place].items;
            let item = items.get(rng.below(items.len().max(1) as u64) as usize).map(|i| i.id);
            let (action, mut args) = match (rng.below(10), cut, item) {
                (0..=3, _, _) => ("lanes.activate", json!({ "lane": lane, "start": a.min(b), "end": a.max(b) + 0.05 })),
                (4, Some(cut), _) => ("lanes.move_cut", ends(cut)),
                (5, Some(cut), _) => ("lanes.set_cut_fade", ends(cut)),
                (6, _, Some(id)) => ("lanes.choose", json!({ "item": id.to_string() })),
                (7 | 8, _, Some(id)) => {
                    t.s.view_mut().selection.items = [id].into();
                    match rng.below(3) {
                        0 => ("item.toggle_mute", Value::Null),
                        1 => ("item.set_gain", json!({ "db": -12.0 + rng.unit() * 18.0 })),
                        _ => ("item.move_by", json!({ "seconds": rng.unit() * 0.4 - 0.2 })),
                    }
                }
                (_, _, Some(id)) => {
                    let to = track.lanes[rng.below(track.lanes.len() as u64) as usize].id.to_string();
                    ("lane.move_item", json!({ "item": id.to_string(), "lane": to, "seconds": rng.unit() * 0.3 - 0.1 }))
                }
                _ => continue,
            };
            match action {
                "lanes.move_cut" => args["to"] = json!(a),
                "lanes.set_cut_fade" => args["seconds"] = json!(rng.unit() * 0.08),
                _ => {}
            }
            // Some of them are refused (a cut that is gone by now): then nothing changed.
            let done = t.s.run(action, args.clone()).is_ok();
            made += done as usize;
            plays_what_the_model_says(&t, &format!("seed {seed:x} step {step}: {action} {args} (done: {done})"));
        }
        eprintln!("seed {seed:x}: {made} of 30 edits made, {} lanes left", t.track().lanes.len());
        assert!(made >= 15, "most of the edits are made: {made}");
    }
}

#[test]
fn a_note_held_across_the_loop_point_ends_with_its_pass_and_is_not_played_again_in_the_next() {
    use moody_engine::{Drive, Engine, SIM_INPUT};
    let mut song = crate::midi::Song::new();
    let mut props = song.project.track(song.track).unwrap().props.clone();
    props.armed = true;
    Op::SetTrack { id: song.track, props }.apply(&mut song.project).unwrap();
    let mut engine = Engine::simulated(Drive::Stepped);
    engine.set_fx_factory(factory(song.heard.clone()));
    engine.set_project(&song.project, &Media::new());
    engine.open().unwrap();
    engine.open_midi();
    engine.set_midi_capture(300.0, vec![(song.track, MidiIn::default())]);
    // Round a loop from 1 s to 2 s: a note played 0.3 s before the loop point and let go
    // 0.2 s after it, then one wholly in the second pass.
    engine.set_loop(Some((1.0, 2.0)));
    engine.seek(1.0);
    engine.play();
    engine.advance(0.5);
    let now = engine.pos();
    let to_loop = 2.0 - now;
    engine.sim_midi(SIM_INPUT, to_loop - 0.3, [0x90, 60, 100]);
    engine.sim_midi(SIM_INPUT, to_loop + 0.2, [0x80, 60, 0]);
    engine.sim_midi(SIM_INPUT, to_loop + 0.4, [0x90, 64, 100]);
    engine.sim_midi(SIM_INPUT, to_loop + 0.6, [0x80, 64, 0]);
    engine.advance(to_loop + 0.8);
    let takes = engine.capture_midi();
    assert_eq!(takes.len(), 2, "a take for each pass: {takes:?}");
    let latency = moody_engine::sim::OUTPUT_LATENCY_NS as f64 / 1e9;
    let (on, off, n) = takes[0].notes[0];
    assert_eq!((takes[0].notes.len(), n.pitch), (1, 60));
    assert!((on - (1.7 - latency)).abs() < 0.002, "{on}");
    assert!((off - 2.0).abs() < 1e-6 && (takes[0].until - 2.0).abs() < 1e-6, "it ends where its pass ended: {off}");
    let second: Vec<u8> = takes[1].notes.iter().map(|(_, _, n)| n.pitch).collect();
    assert_eq!(second, [64], "and is not played again at the start of the next pass");
}
