//! MIDI to a hardware port (I-5) and controller lanes (I-4, I-6) through the processor:
//! exact messages and the times they are to leave, on a clock of 240-frame buffers (5 ms at
//! 48 kHz, so every time here is whole nanoseconds). Everything runs under the
//! no-allocation check.

use moody_engine::sim::OUTPUT_LATENCY_NS;
use moody_engine::{Cmd, Drive, Engine, KernelCache, Media, Plan, Processor, Quality, Rack, SIM_INPUT, SIM_OUTPUT};
use moody_engine::{compile_in, port_key, render};
use moody_model::midi::program_value;
use moody_model::*;
use std::sync::Arc;

const RATE: f64 = 48_000.0;
const BUFFER: usize = 240;
const PORT: &str = "Pedal";
const LATENCY: u64 = 7_000_000;

fn ns(secs: f64) -> u64 {
    (secs * 1e9).round() as u64
}

/// A track with no instrument whose MIDI goes to `PORT` on channel 3.
pub struct Rig {
    pub project: Project,
    pub track: TrackId,
    lane: LaneId,
    rack: Rack,
    processor: Processor,
    control: moody_engine::Control,
    /// The device's clock, frames.
    clock: u64,
    latency: u64,
}

impl Rig {
    fn new() -> Self {
        let mut project = Project::new();
        let mut track = Track::new("Pedal");
        track.props.midi_out = Some(MidiOut { port: PORT.into(), channel: 2 });
        let (id, lane) = (track.id, track.lanes[0].id);
        let slot = TrackSlot { parent: Parent::Root, index: 0 };
        Op::InsertTrack { slot, track }.apply(&mut project).unwrap();
        let mut rack = Rack::default();
        let (processor, control) = Processor::new(plan(&project, &mut rack));
        Self { project, track: id, lane, rack, processor, control, clock: 0, latency: LATENCY }
    }

    /// `project` as it is, `track` playing to `PORT` on channel 3.
    fn of(mut project: Project, track: TrackId) -> Self {
        let mut props = project.track(track).unwrap().props.clone();
        props.midi_out = Some(MidiOut { port: PORT.into(), channel: 2 });
        Op::SetTrack { id: track, props }.apply(&mut project).unwrap();
        let lane = project.track(track).unwrap().lanes[0].id;
        let mut rack = Rack::default();
        let (processor, control) = Processor::new(plan(&project, &mut rack));
        Self { project, track, lane, rack, processor, control, clock: 0, latency: LATENCY }
    }

    fn item(&mut self, clip: Clip, start: f64, len: f64) -> ItemId {
        let item = Item::new_midi(clip, start, len);
        let id = item.id;
        Op::InsertItem { lane: self.lane, item }.apply(&mut self.project).unwrap();
        id
    }

    fn lane(&mut self, lane: AutoLane) {
        let mut automation = self.project.track(self.track).unwrap().automation.clone();
        automation.lanes.push(lane);
        Op::SetAutomation { owner: AutoOwner::Track(self.track), automation }.apply(&mut self.project).unwrap();
    }

    fn props(&mut self, change: impl FnOnce(&mut TrackProps)) {
        let mut props = self.project.track(self.track).unwrap().props.clone();
        change(&mut props);
        Op::SetTrack { id: self.track, props }.apply(&mut self.project).unwrap();
    }

    /// Sends the project as it is now to the processor.
    fn swap(&mut self) {
        let plan = plan(&self.project, &mut self.rack);
        self.control.send(Cmd::Plan(plan));
    }

    fn send(&mut self, cmd: Cmd) {
        self.control.send(cmd);
    }

    /// The device's time now, nanoseconds.
    fn now(&self) -> u64 {
        ns(self.clock as f64 / RATE)
    }

    fn run(&mut self, secs: f64) {
        let mut out = vec![0.0f32; BUFFER * 2];
        for _ in 0..(secs * RATE / BUFFER as f64).round() as usize {
            self.processor.stamp(self.now(), self.latency);
            self.processor.process(&mut out, 2);
            self.clock += BUFFER as u64;
        }
        self.control.collect_garbage();
    }

    /// What went to the port since the last call, with when it was to leave.
    fn sent(&mut self) -> Vec<(u64, [u8; 3])> {
        let ring = self.control.midi_out.as_mut().unwrap();
        let mut out = Vec::new();
        while let Ok(m) = ring.pop() {
            assert_eq!(m.port, port_key(PORT));
            out.push((m.at_ns, m.bytes));
        }
        out
    }
}

fn plan(project: &Project, rack: &mut Rack) -> Arc<Plan> {
    let mut kernels = KernelCache::default();
    Arc::new(compile_in(project, &Media::new(), RATE, Quality::Offline, &mut kernels, rack))
}

fn stepped(target: AutoTarget, name: &str, max: f64, points: &[(f64, f64)]) -> AutoLane {
    let mut lane = AutoLane::controller(target, name, true, 0.0, max);
    lane.points = points.iter().map(|(t, v)| AutoPoint::new(*t, *v)).collect();
    lane
}

#[test]
fn a_port_track_sends_its_notes_controllers_bend_and_program_with_bank_on_its_channel_when_they_are_heard() {
    let mut rig = Rig::new();
    let controls = vec![
        Control { at: 0, ch: 0, kind: ControlKind::Cc(7), value: 100 },
        Control { at: PPQ / 8, ch: 5, kind: ControlKind::PitchBend, value: 10000 },
        Control { at: 2 * PPQ, ch: 0, kind: ControlKind::Program { bank: Some(129) }, value: 5 },
    ];
    rig.item(Clip::new(vec![Note::new(PPQ, PPQ / 2, 60, 100)], controls), 0.0, 4.0);
    rig.swap();
    rig.send(Cmd::Play);
    let start = rig.now();
    rig.run(1.5);
    // At 120 bpm: a beat is 0.5 s. Every message on channel 3, heard a latency later.
    let at = |secs: f64| start + LATENCY + ns(secs);
    assert_eq!(
        rig.sent(),
        [
            (at(0.0), [0xb2, 7, 100]),
            (at(0.0625), [0xe2, (10000u16 & 127) as u8, (10000u16 >> 7) as u8]),
            (at(0.5), [0x92, 60, 100]),
            (at(0.75), [0x82, 60, 64]),
            (at(1.0), [0xb2, 0, 1]),
            (at(1.0), [0xb2, 32, 1]),
            (at(1.0), [0xc2, 5, 0]),
        ]
    );
}

#[test]
fn what_is_sent_waits_for_the_output_latency_and_the_latency_of_the_mix() {
    let mut rig = Rig::new();
    rig.item(Clip::new(vec![Note::new(PPQ, PPQ, 64, 90)], vec![]), 0.0, 4.0);
    // A limiter on the master delays the whole mix: the pedal waits for it too.
    let mut props = rig.project.props.clone();
    props.master.fx.push(FxSlot::new(FxKind::builtin("limiter")));
    Op::SetProject { props }.apply(&mut rig.project).unwrap();
    let delay = plan(&rig.project, &mut Rack::default()).latency;
    assert!(delay > 0);
    rig.latency = 3_000_000;
    rig.swap();
    rig.send(Cmd::Play);
    let start = rig.now();
    rig.run(0.6);
    let sent = rig.sent();
    assert_eq!(sent.len(), 1);
    let frames = (0.5 * RATE) as u64 + delay as u64;
    // The block the note falls in and the frames into it, as the processor counts them.
    let block = frames / BUFFER as u64 * BUFFER as u64;
    let expected = start + 3_000_000 + ns(block as f64 / RATE) + ns((frames - block) as f64 / RATE);
    assert!(sent[0].0.abs_diff(expected) <= 1, "{} against {expected}", sent[0].0);
    assert_eq!(sent[0].1, [0x92, 64, 90]);
}

#[test]
fn starting_at_the_chorus_puts_the_pedal_on_the_chorus_preset_and_snapshot() {
    // Verse from 0 s on preset 1 (bank 0) snapshot Clean, chorus from 8 s on preset 2
    // snapshot Lead, with a crunchy bridge in between at 4 s.
    let mut rig = Rig::new();
    let (p1, p2) = (program_value(Some(0), 1), program_value(Some(0), 2));
    rig.lane(stepped(AutoTarget::Program, "Program", program_value(Some(0), 127), &[(0.0, p1), (8.0, p2)]));
    rig.lane(stepped(AutoTarget::Cc { number: 69 }, "Snapshot", 2.0, &[(0.0, 0.0), (4.0, 1.0), (8.0, 2.0)]));
    rig.swap();
    rig.run(0.01);
    rig.send(Cmd::Seek(8.5));
    rig.send(Cmd::Play);
    let start = rig.now();
    rig.run(0.5);
    assert_eq!(
        rig.sent(),
        [
            (start + LATENCY, [0xb2, 0, 0]),
            (start + LATENCY, [0xb2, 32, 0]),
            (start + LATENCY, [0xc2, 2, 0]),
            (start + LATENCY, [0xb2, 69, 2])
        ],
        "the preset first, then its snapshot, as the song has them there"
    );
    // From the start the verse's, then at 4 s the change of snapshot alone.
    rig.send(Cmd::Seek(0.0));
    let start = rig.now();
    rig.run(4.5);
    let sent = rig.sent();
    assert_eq!(
        &sent[..4],
        [
            (start + LATENCY, [0xb2, 0, 0]),
            (start + LATENCY, [0xb2, 32, 0]),
            (start + LATENCY, [0xc2, 1, 0]),
            (start + LATENCY, [0xb2, 69, 0])
        ]
    );
    assert_eq!(&sent[4..], [(start + LATENCY + ns(4.0), [0xb2, 69, 1])]);
}

#[test]
fn a_loop_going_round_chases_the_pedal_back() {
    let mut rig = Rig::new();
    rig.lane(stepped(AutoTarget::Cc { number: 69 }, "Snapshot", 2.0, &[(0.0, 0.0), (1.0, 2.0)]));
    rig.swap();
    rig.send(Cmd::Loop(Some((0.5, 1.5))));
    rig.send(Cmd::Seek(0.5));
    rig.send(Cmd::Play);
    let start = rig.now();
    rig.run(1.1);
    let values: Vec<(u64, u8)> = rig.sent().iter().map(|(at, b)| (*at - start - LATENCY, b[2])).collect();
    assert_eq!(values, [(0, 0), (ns(0.5), 2), (ns(1.0), 0)], "round the loop it is set back");
}

/// A note from 0.5 s to 2.5 s, played for a second: it sounds on the port.
fn held() -> Rig {
    let mut rig = Rig::new();
    rig.item(Clip::new(vec![Note::new(PPQ, 4 * PPQ, 69, 100)], vec![]), 0.0, 4.0);
    rig.swap();
    rig.send(Cmd::Play);
    rig.run(1.0);
    assert_eq!(rig.sent().iter().map(|(_, b)| *b).collect::<Vec<_>>(), [[0x92, 69, 100]]);
    rig
}

#[test]
fn stopping_ends_the_note_on_the_port_and_sends_nothing_else() {
    let mut rig = held();
    rig.send(Cmd::Stop);
    let when = rig.now();
    rig.run(0.2);
    assert_eq!(rig.sent(), [(when + LATENCY, [0x82, 69, 0])], "a note-off where the listener hears the stop");
    rig.run(0.2);
    assert_eq!(rig.sent(), []);
}

#[test]
fn a_seek_ends_the_note_and_does_not_start_one_it_lands_in() {
    let mut rig = held();
    rig.send(Cmd::Seek(2.0));
    let when = rig.now();
    rig.run(0.2);
    assert_eq!(rig.sent(), [(when + LATENCY, [0x82, 69, 0])]);
}

#[test]
fn muting_the_track_or_taking_it_off_the_port_ends_the_note_there() {
    let mut rig = held();
    rig.props(|p| p.mute = true);
    rig.swap();
    rig.run(0.1);
    assert_eq!(rig.sent().iter().map(|(_, b)| *b).collect::<Vec<_>>(), [[0x82, 69, 0]]);
    let mut rig = held();
    rig.props(|p| p.midi_out = None);
    rig.swap();
    rig.run(0.1);
    assert_eq!(rig.sent().iter().map(|(_, b)| *b).collect::<Vec<_>>(), [[0x82, 69, 0]], "gone from the plan, still ended");
    // Another channel: ended on the one it sounds on.
    let mut rig = held();
    rig.props(|p| p.midi_out = Some(MidiOut { port: PORT.into(), channel: 9 }));
    rig.swap();
    rig.run(0.1);
    assert_eq!(rig.sent().iter().map(|(_, b)| *b).collect::<Vec<_>>(), [[0x82, 69, 0]]);
}

#[test]
fn a_continuous_lane_is_thinned_to_one_message_per_5_ms_and_never_repeats_a_value() {
    let mut rig = Rig::new();
    let mut sweep = AutoLane::controller(AutoTarget::Cc { number: 11 }, "Expression", false, 0.0, 127.0);
    sweep.points =
        vec![AutoPoint::new(0.0, 0.0), AutoPoint::new(0.1, 127.0), AutoPoint::new(1.0, 127.0), AutoPoint::new(2.0, 0.0)];
    rig.lane(sweep);
    rig.swap();
    rig.send(Cmd::Play);
    rig.run(2.5);
    let sent = rig.sent();
    assert!(sent.iter().all(|(_, b)| b[0] == 0xb2 && b[1] == 11));
    // 0.1 s up: read every 5 ms, 21 values; held for 0.9 s: nothing; a second down: each
    // of the 127 values below once.
    assert_eq!(sent.len(), 21 + 127, "{sent:?}");
    for w in sent.windows(2) {
        assert!(w[1].0 - w[0].0 >= 4_999_999, "{w:?}");
        assert_ne!(w[0].1[2], w[1].1[2]);
    }
}

#[test]
fn a_lane_on_a_track_that_reads_no_automation_sends_nothing() {
    let mut rig = Rig::new();
    rig.lane(stepped(AutoTarget::Cc { number: 69 }, "Snapshot", 2.0, &[(0.0, 1.0)]));
    let mut automation = rig.project.track(rig.track).unwrap().automation.clone();
    automation.mode = AutoMode::Off;
    Op::SetAutomation { owner: AutoOwner::Track(rig.track), automation }.apply(&mut rig.project).unwrap();
    rig.swap();
    rig.send(Cmd::Play);
    rig.run(0.5);
    assert_eq!(rig.sent(), []);
}

#[test]
fn an_offline_render_of_a_port_track_is_silent_and_sends_nothing() {
    let mut rig = Rig::new();
    rig.item(Clip::new(vec![Note::new(0, PPQ, 60, 100)], vec![]), 0.0, 1.0);
    let out = render(plan(&rig.project, &mut Rack::default()), 0.0, 1.0);
    assert!(out.iter().all(|s| *s == 0.0));
    assert_eq!(rig.sent(), []);
}

#[test]
fn the_simulated_output_port_keeps_what_an_armed_track_plays_thru_and_what_the_song_sends() {
    let mut project = Project::new();
    let mut track = Track::new("Pedal");
    track.props.midi_in = Some(MidiIn::default());
    track.props.midi_out = Some(MidiOut { port: SIM_OUTPUT.into(), channel: 0 });
    track.props.armed = true;
    let lane = track.lanes[0].id;
    let slot = TrackSlot { parent: Parent::Root, index: 0 };
    Op::InsertTrack { slot, track }.apply(&mut project).unwrap();
    let item = Item::new_midi(Clip::new(vec![Note::new(PPQ, PPQ, 72, 80)], vec![]), 0.0, 2.0);
    Op::InsertItem { lane, item }.apply(&mut project).unwrap();
    let mut engine = Engine::simulated(Drive::Stepped);
    engine.set_project(&project, &Media::new());
    engine.open().unwrap();
    engine.open_midi();
    engine.advance(0.1);
    // Thru, while stopped: it leaves at once, at the buffer after it came in.
    assert!(engine.sim_midi(SIM_INPUT, 0.0, [0x91, 40, 99]));
    engine.advance(0.05);
    let sent = engine.sent_midi();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].bytes, [0x90, 40, 99], "on the port's channel");
    let came = ns(0.1);
    assert!(sent[0].at_ns >= came && sent[0].at_ns <= came + ns(256.0 / RATE), "{} {came}", sent[0].at_ns);
    engine.sim_midi(SIM_INPUT, 0.0, [0x81, 40, 0]);
    engine.advance(0.05);
    assert_eq!(engine.sent_midi().iter().map(|s| s.bytes).collect::<Vec<_>>(), [[0x80, 40, 0]]);
    // The song's note, half a second in, an output latency late.
    engine.play();
    engine.advance(1.2);
    let sent = engine.sent_midi();
    let notes: Vec<[u8; 3]> = sent.iter().map(|s| s.bytes).collect();
    assert_eq!(notes, [[0x90, 72, 80], [0x80, 72, 64]]);
    let gap = sent[1].at_ns - sent[0].at_ns;
    assert!(gap.abs_diff(ns(0.5)) <= 1, "{gap}");
    let _ = OUTPUT_LATENCY_NS;
}

#[test]
fn a_track_that_plays_to_a_port_that_is_not_there_sends_it_nothing() {
    let mut project = Project::new();
    let mut track = Track::new("Pedal");
    track.props.midi_out = Some(MidiOut { port: "Unplugged".into(), channel: 0 });
    let lane = track.lanes[0].id;
    let slot = TrackSlot { parent: Parent::Root, index: 0 };
    Op::InsertTrack { slot, track }.apply(&mut project).unwrap();
    let item = Item::new_midi(Clip::new(vec![Note::new(0, PPQ, 72, 80)], vec![]), 0.0, 2.0);
    Op::InsertItem { lane, item }.apply(&mut project).unwrap();
    let mut engine = Engine::simulated(Drive::Stepped);
    engine.set_project(&project, &Media::new());
    engine.open().unwrap();
    engine.play();
    engine.advance(1.0);
    assert_eq!(engine.sent_midi(), []);
}

#[test]
fn a_cc_lane_on_an_instrument_track_reaches_the_instrument() {
    let mut song = crate::midi::Song::new();
    let mut lane = AutoLane::controller(AutoTarget::Cc { number: 74 }, "CC 74", false, 0.0, 127.0);
    lane.points = vec![AutoPoint::new(0.0, 10.0), AutoPoint::new(0.25, 10.0), AutoPoint::new(0.25, 40.0)];
    let mut automation = song.project.track(song.track).unwrap().automation.clone();
    automation.lanes.push(lane);
    Op::SetAutomation { owner: AutoOwner::Track(song.track), automation }.apply(&mut song.project).unwrap();
    song.render(0.5);
    assert_eq!(
        song.log(),
        [(0, [0xb0, 74, 10]), (12_000, [0xb0, 74, 40])],
        "on the instrument's first channel, on their samples"
    );
}

#[test]
fn drawing_a_controller_lane_while_a_note_sounds_leaves_the_note_alone() {
    let mut rig = held();
    rig.lane(stepped(AutoTarget::Cc { number: 69 }, "Snapshot", 2.0, &[(0.0, 0.0), (1.2, 1.0)]));
    rig.swap();
    rig.run(0.5);
    let sent: Vec<[u8; 3]> = rig.sent().iter().map(|(_, b)| *b).collect();
    assert_eq!(sent, [[0xb2, 69, 1]], "only the snapshot as it comes; the note sounds on");
}

// Where the port meets the rest of M5 and M4.

/// Whether every note started on the port was ended there, in order.
fn nothing_hangs(sent: &[(u64, [u8; 3])]) {
    let mut sounding: Vec<u8> = Vec::new();
    for (_, b) in sent {
        match b[0] & 0xf0 {
            0x90 => sounding.push(b[1]),
            0x80 => {
                let i = sounding.iter().position(|p| *p == b[1]).unwrap_or_else(|| panic!("a note-off for no note: {b:?}"));
                sounding.remove(i);
            }
            _ => {}
        }
    }
    assert!(sounding.is_empty(), "left sounding on the port: {sounding:?}");
}

#[test]
fn a_choice_of_takes_on_a_port_track_sends_what_plays_with_its_chase_and_no_note_left() {
    use moody_core::{RecordedMidi, Session, add_recordings_with_midi};
    use serde_json::json;
    // Take 1 holds a pedal and a note across 1 s; take 2 plays another note early of it.
    let mut s = Session::new(Project::new());
    s.run("track.add_instrument", json!({ "kind": "", "name": "Pedal" })).unwrap();
    let track = *s.view().selection.tracks.iter().next().unwrap();
    let tick = 0.5 / PPQ as f64;
    let record = |s: &mut Session, clip: Clip| {
        let notes = clip.notes.iter().map(|n| (n.at as f64 * tick, n.end() as f64 * tick, *n)).collect();
        let controls = clip.controls.iter().map(|c| (c.at as f64 * tick, *c)).collect();
        let take = RecordedMidi { track, notes, controls, from: 0.0, until: 2.0 };
        add_recordings_with_midi(s, vec![], vec![take]).unwrap();
    };
    let pedal = Control { at: PPQ / 2, ch: 0, kind: ControlKind::Cc(64), value: 127 };
    record(&mut s, Clip::new(vec![Note::new(PPQ, 2 * PPQ, 60, 100)], vec![pedal]));
    record(&mut s, Clip::new(vec![Note::new(2 * PPQ - 10, PPQ, 67, 90), Note::new(3 * PPQ, PPQ / 2, 72, 80)], vec![]));
    // Take 1 plays up to 1 s, take 2 from there.
    let first = s.project().track(track).unwrap().lanes[0].id.to_string();
    s.run("lanes.activate", json!({ "lane": first, "start": 0.0, "end": 1.0 })).unwrap();
    let mut rig = Rig::of(s.project().clone(), track);
    let tempo = rig.project.props.tempo.clone();
    let played = rig.project.track(track).unwrap().played_midi(None, &tempo);
    assert!(played.notes.iter().any(|n| n.cut) && played.controls.iter().any(|c| c.chased), "a cut worth the name");
    rig.swap();
    rig.send(Cmd::Play);
    let start = rig.now();
    rig.run(2.5);
    let sent = rig.sent();
    nothing_hangs(&sent);
    // Every message the track plays, on the port's channel, when it is heard (to the frame).
    let mut want: Vec<(f64, [u8; 3])> = Vec::new();
    for n in &played.notes {
        want.push((n.on, [0x92, n.note.pitch, n.vel]));
        want.push((n.off, [0x82, n.note.pitch, n.note.off_vel]));
    }
    for c in &played.controls {
        let ControlKind::Cc(number) = c.control.kind else { panic!("only the pedal here") };
        want.push((c.at, [0xb2, number, c.control.value as u8]));
    }
    let mut got = sent.clone();
    got.sort_by_key(|(at, b)| (*at, *b));
    want.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let frame = ns(1.0 / RATE);
    assert_eq!(got.len(), want.len(), "{got:?} for {want:?}");
    let mut got_bytes: Vec<[u8; 3]> = got.iter().map(|(_, b)| *b).collect();
    let mut want_bytes: Vec<[u8; 3]> = want.iter().map(|(_, b)| *b).collect();
    got_bytes.sort();
    want_bytes.sort();
    assert_eq!(got_bytes, want_bytes);
    for (secs, bytes) in &want {
        let at = start + LATENCY + ns(*secs);
        assert!(got.iter().any(|(t, b)| b == bytes && t.abs_diff(at) <= frame), "{bytes:?} at {secs} s in {got:?}");
    }
    // At the boundary: the held note ends, the pedal take 2 never pressed is lifted, and
    // only then does take 2's early note sound.
    let at_boundary: Vec<[u8; 3]> =
        sent.iter().filter(|(at, _)| at.abs_diff(start + LATENCY + ns(1.0)) <= frame).map(|(_, b)| *b).collect();
    assert_eq!(at_boundary, [[0x82, 60, 64], [0xb2, 64, 0], [0x92, 67, 90]]);
}

#[test]
fn a_lane_and_an_item_s_event_on_one_controller_at_one_time_send_the_item_s_then_the_lane_s() {
    let mut rig = Rig::new();
    let event = Control { at: PPQ, ch: 0, kind: ControlKind::Cc(69), value: 1 };
    rig.item(Clip::new(vec![], vec![event]), 0.0, 4.0);
    rig.lane(stepped(AutoTarget::Cc { number: 69 }, "Snapshot", 2.0, &[(0.0, 0.0), (0.5, 2.0)]));
    for _ in 0..3 {
        rig.swap();
        rig.send(Cmd::Seek(0.25));
        rig.send(Cmd::Play);
        rig.run(0.5);
        rig.send(Cmd::Stop);
        rig.run(0.05);
        let sent: Vec<[u8; 3]> = rig.sent().iter().map(|(_, b)| *b).collect();
        assert_eq!(sent, [[0xb2, 69, 0], [0xb2, 69, 1], [0xb2, 69, 2]], "the later message wins: the lane's, every time");
    }
}

#[test]
fn a_tempo_change_moves_what_the_port_is_sent_and_a_solo_elsewhere_silences_it() {
    let mut rig = Rig::new();
    rig.item(Clip::new(vec![Note::new(PPQ, PPQ, 60, 100)], vec![]), 0.0, 8.0);
    // At 60 bpm the second beat is a second in.
    let mut props = rig.project.props.clone();
    props.tempo = TempoMap::constant(60.0, 4, 4).unwrap();
    Op::SetProject { props }.apply(&mut rig.project).unwrap();
    rig.swap();
    rig.send(Cmd::Play);
    let start = rig.now();
    rig.run(2.5);
    assert_eq!(rig.sent(), [(start + LATENCY + ns(1.0), [0x92, 60, 100]), (start + LATENCY + ns(2.0), [0x82, 60, 64])]);
    // Another track soloed: the pedal's track is not heard, so nothing is sent.
    let mut other = Track::new("Solo");
    other.props.solo = true;
    let slot = TrackSlot { parent: Parent::Root, index: 1 };
    Op::InsertTrack { slot, track: other }.apply(&mut rig.project).unwrap();
    rig.swap();
    rig.send(Cmd::Seek(0.0));
    rig.run(2.5);
    assert_eq!(rig.sent(), []);
}

#[test]
fn a_muted_note_is_not_sent_to_the_port() {
    let mut rig = Rig::new();
    let muted = Note { mute: true, ..Note::new(0, PPQ / 2, 60, 100) };
    rig.item(Clip::new(vec![muted, Note::new(PPQ, PPQ / 2, 62, 100)], vec![]), 0.0, 4.0);
    rig.swap();
    rig.send(Cmd::Play);
    let start = rig.now();
    rig.run(1.5);
    let at = |secs: f64| start + LATENCY + ns(secs);
    assert_eq!(rig.sent(), [(at(0.5), [0x92, 62, 100]), (at(0.75), [0x82, 62, 64])]);
}
