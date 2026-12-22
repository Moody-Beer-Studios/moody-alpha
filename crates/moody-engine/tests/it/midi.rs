//! MIDI through the engine (I-1): an offline render of a MIDI item through a test
//! instrument has the right pitches at the right frames; tempo moves the notes; no note is
//! left sounding on stop, seek, loop, mute or a plan swap; controllers and programs are
//! chased; the transport reaches the fx. Everything runs under the no-allocation check.

use moody_dsp::midi::{MidiEvent, Transport};
use moody_engine::{Cmd, builtin};
use moody_engine::{Fx, FxFactory, KernelCache, Media, Plan, Processor, Quality, Rack, compile_in, render};
use moody_model::*;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

pub const RATE: u32 = 48_000;

/// What the test instrument heard, read by the test.
#[derive(Default)]
pub struct Heard {
    /// Notes sounding now.
    pub sounding: AtomicUsize,
    /// Every message, with the transport frame it fell on (`base` + its frame).
    pub log: Mutex<Vec<(u64, [u8; 3])>>,
    /// The tempo and beat it was last told, as f64 bits.
    pub bpm: AtomicU64,
    pub beat: AtomicU64,
}

/// A voice per note: a cosine at the note's frequency from the note-on's frame (so the
/// onset sample is its peak), a quarter of the velocity, ended at the note-off's frame.
pub struct Synth {
    voices: Vec<(u8, u8, f64, f32)>,
    rate: f64,
    pending: Vec<MidiEvent>,
    from: u32,
    /// Frames played: those of a stopped transport (a render's warm-up) are not counted.
    frames: u64,
    playing: bool,
    heard: Arc<Heard>,
}

impl Synth {
    pub fn new(heard: Arc<Heard>) -> Self {
        Self {
            voices: Vec::with_capacity(128),
            rate: RATE as f64,
            pending: Vec::with_capacity(8192),
            from: 0,
            frames: 0,
            playing: true,
            heard,
        }
    }
}

pub fn hz(pitch: u8) -> f64 {
    440.0 * 2f64.powf((pitch as f64 - 69.0) / 12.0)
}

impl Fx for Synth {
    fn prepare(&mut self, rate: f64, _: usize) {
        self.rate = rate;
    }
    fn takes_notes(&self) -> bool {
        true
    }
    fn notes(&mut self, events: &[MidiEvent], from: u32) {
        self.pending.clear();
        self.pending.extend(events.iter().take(self.pending.capacity()));
        self.from = from;
    }
    fn transport(&mut self, t: &Transport) {
        self.playing = t.playing;
        self.heard.bpm.store(t.bpm.to_bits(), Relaxed);
        self.heard.beat.store(t.beat.to_bits(), Relaxed);
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len();
        let (from, to) = (self.from as usize, self.from as usize + n);
        let mut next = self.pending.iter().filter(|e| (from..to).contains(&(e.frame as usize))).peekable();
        for i in 0..n {
            while let Some(e) = next.next_if(|e| e.frame as usize - from == i) {
                if let Ok(mut log) = self.heard.log.try_lock()
                    && log.len() < log.capacity()
                {
                    log.push((self.frames + i as u64, e.bytes));
                }
                let (ch, pitch) = (e.channel(), e.bytes[1]);
                if e.is_note_on() {
                    if self.voices.len() < self.voices.capacity() {
                        self.voices.push((ch, pitch, 0.0, e.bytes[2] as f32 / 127.0 * 0.25));
                    }
                } else if e.is_note_off() {
                    self.voices.retain(|v| !(v.0 == ch && v.1 == pitch));
                }
            }
            let mut x = 0.0;
            for v in &mut self.voices {
                x += v.3 * v.2.cos() as f32;
                v.2 += std::f64::consts::TAU * hz(v.1) / self.rate;
            }
            l[i] = x;
            r[i] = x;
        }
        self.pending.clear();
        if self.playing {
            self.frames += n as u64;
        }
        self.heard.sounding.store(self.voices.len(), Relaxed);
    }
    fn reset(&mut self) {}
    fn set_param(&mut self, _: u32, _: f64) {}
}

/// Makes a `Synth` for a built-in called `test.synth`, the rest as the engine does.
pub fn factory(heard: Arc<Heard>) -> FxFactory {
    Rc::new(move |slot: &FxSlot| {
        let FxKind::Builtin { name, .. } = &slot.kind else { return None };
        match name.as_str() {
            "test.synth" => Some(Box::new(Synth::new(heard.clone())) as Box<dyn Fx>),
            _ => builtin(name).map(|b| b.make()),
        }
    })
}

pub fn synth_slot() -> FxSlot {
    FxSlot::new(FxKind::builtin("test.synth"))
}

pub struct Song {
    pub project: Project,
    pub heard: Arc<Heard>,
    pub track: TrackId,
    pub lane: LaneId,
}

impl Song {
    pub fn new() -> Self {
        let mut project = Project::new();
        let mut track = Track::new("Keys");
        track.props.midi_in = Some(MidiIn::default());
        track.props.fx = vec![synth_slot()];
        let (id, lane) = (track.id, track.lanes[0].id);
        let slot = TrackSlot { parent: Parent::Root, index: 0 };
        Op::InsertTrack { slot, track }.apply(&mut project).unwrap();
        let heard = Arc::new(Heard::default());
        heard.log.lock().unwrap().reserve(4096);
        Self { project, heard, track: id, lane }
    }

    pub fn item(&mut self, clip: Clip, start: f64, len: f64) -> ItemId {
        let item = Item::new_midi(clip, start, len);
        let id = item.id;
        Op::InsertItem { lane: self.lane, item }.apply(&mut self.project).unwrap();
        id
    }

    pub fn plan_in(&self, rack: &mut Rack) -> Arc<Plan> {
        let mut kernels = KernelCache::default();
        Arc::new(compile_in(&self.project, &Media::new(), RATE as f64, Quality::Offline, &mut kernels, rack))
    }

    pub fn render(&self, secs: f64) -> Vec<f32> {
        let out = render(self.plan_in(&mut Rack::new(factory(self.heard.clone()))), 0.0, secs);
        out.iter().step_by(2).copied().collect()
    }

    pub fn log(&self) -> Vec<(u64, [u8; 3])> {
        self.heard.log.lock().unwrap().clone()
    }

    pub fn clear_log(&self) {
        self.heard.log.lock().unwrap().clear();
    }
}

/// The first frame from `from` that is not silent.
pub fn onset(x: &[f32], from: usize) -> Option<usize> {
    x[from..].iter().position(|s| s.abs() > 1e-6).map(|i| i + from)
}

/// The frequency of what sounds in `x` from `a` to `b`, by its rising zero crossings,
/// placed between samples.
pub fn frequency(x: &[f32], a: usize, b: usize) -> f64 {
    let mut first = None;
    let (mut last, mut count) = (0.0, 0);
    for i in a + 1..b {
        if x[i - 1] < 0.0 && x[i] >= 0.0 {
            let at = i as f64 - 1.0 + x[i - 1] as f64 / (x[i - 1] - x[i]) as f64;
            first.get_or_insert(at);
            last = at;
            count += 1;
        }
    }
    (count - 1) as f64 * RATE as f64 / (last - first.unwrap())
}

fn frame(secs: f64) -> usize {
    (secs * RATE as f64).round() as usize
}

#[test]
fn a_midi_item_rendered_through_an_instrument_has_its_pitches_where_its_notes_are() {
    let mut song = Song::new();
    // At 120 bpm: A4 on beat 1, E5 on beat 3 for half a beat, in an item from 0.5 s.
    let clip = Clip::new(vec![Note::new(0, PPQ, 69, 127), Note::new(2 * PPQ, PPQ / 2, 76, 64)], vec![]);
    song.item(clip, 0.5, 2.0);
    let x = song.render(3.0);
    assert_eq!(onset(&x, 0), Some(frame(0.5)), "on its sample");
    assert!((x[frame(0.5)] - 0.25).abs() < 1e-6, "the first sample is the voice's peak: velocity 127");
    let f = frequency(&x, frame(0.55), frame(0.95));
    assert!((f - 440.0).abs() < 0.05, "{f}");
    assert!(x[frame(1.0)..frame(1.5)].iter().all(|s| *s == 0.0), "the note ends on its beat");
    assert_eq!(onset(&x, frame(1.0)), Some(frame(1.5)));
    let f = frequency(&x, frame(1.52), frame(1.74));
    assert!((f - hz(76)).abs() < 0.1, "{f}");
    assert!((x[frame(1.5)] - 0.25 * 64.0 / 127.0).abs() < 1e-6, "velocity is level");
    assert!(x[frame(1.75)..].iter().all(|s| *s == 0.0));
}

#[test]
fn an_instrument_in_a_bypassed_chain_is_sent_nothing_and_makes_no_sound() {
    let mut song = Song::new();
    song.item(Clip::new(vec![Note::new(0, PPQ, 69, 127)], vec![]), 0.5, 2.0);
    assert!(onset(&song.render(3.0), 0).is_some());
    let key = moody_engine::freeze::key(&song.project, song.project.track(song.track).unwrap());
    song.clear_log();
    let mut props = song.project.track(song.track).unwrap().props.clone();
    props.fx_bypass = true;
    Op::SetTrack { id: song.track, props }.apply(&mut song.project).unwrap();
    // As with the instrument's own bypass: nothing plays the notes.
    assert_eq!(onset(&song.render(3.0), 0), None);
    assert!(song.log().is_empty(), "{:?}", song.log());
    // A file frozen with the chain on no longer fits.
    assert_ne!(moody_engine::freeze::key(&song.project, song.project.track(song.track).unwrap()), key);
}

#[test]
fn a_note_past_the_item_end_is_cut_there_and_one_before_its_start_is_not_heard() {
    let mut song = Song::new();
    // Origin at 0, the item shows beats 1 to 3: the first note started before, the second
    // runs past the end.
    let clip = Clip::new(vec![Note::new(0, 2 * PPQ, 60, 100), Note::new(2 * PPQ, 4 * PPQ, 64, 100)], vec![]);
    let id = song.item(clip, 0.0, 4.0);
    let mut item = song.project.item(id).unwrap().item.clone();
    item = item.trimmed(0.0, 0.5, 1.5);
    Op::SetItem(item).apply(&mut song.project).unwrap();
    let x = song.render(3.0);
    assert_eq!(onset(&x, 0), Some(frame(1.0)));
    assert!(x[frame(1.5)..].iter().all(|s| *s == 0.0));
}

#[test]
fn a_tempo_change_moves_the_notes_and_item_gain_is_velocity() {
    let mut song = Song::new();
    let id = song.item(Clip::new(vec![Note::new(PPQ, PPQ, 69, 100)], vec![]), 0.0, 4.0);
    let mut props = song.project.props.clone();
    props.tempo = TempoMap::constant(60.0, 4, 4).unwrap();
    Op::SetProject { props }.apply(&mut song.project).unwrap();
    let mut item = song.project.item(id).unwrap().item.clone();
    item.gain_db = -6.0;
    Op::SetItem(item).apply(&mut song.project).unwrap();
    let x = song.render(3.0);
    assert_eq!(onset(&x, 0), Some(frame(1.0)), "beat 2 at 60 bpm");
    let vel = (100.0 * moody_dsp::db_to_gain(-6.0)).round();
    assert!((x[frame(1.0)] - 0.25 * vel / 127.0).abs() < 1e-6);
    assert!(x[frame(2.0)..].iter().all(|s| *s == 0.0), "and a beat long");
}

/// A processor playing `song` with the instrument's rack kept, as the engine does.
struct Live {
    song: Song,
    rack: Rack,
    processor: Processor,
    control: moody_engine::Control,
}

impl Live {
    fn new(song: Song) -> Self {
        let mut rack = Rack::new(factory(song.heard.clone()));
        let (processor, control) = Processor::new(song.plan_in(&mut rack));
        Self { song, rack, processor, control }
    }

    fn run(&mut self, secs: f64) -> Vec<f32> {
        let mut out = vec![0.0f32; frame(secs) * 2];
        for block in out.chunks_mut(512) {
            self.processor.process(block, 2);
        }
        self.control.collect_garbage();
        out.iter().step_by(2).copied().collect()
    }

    fn send(&mut self, cmd: Cmd) {
        self.control.send(cmd);
    }

    fn swap(&mut self) {
        let plan = self.song.plan_in(&mut self.rack);
        self.send(Cmd::Plan(plan));
    }

    fn sounding(&self) -> usize {
        self.song.heard.sounding.load(Relaxed)
    }
}

/// A long note from 0.5 s to 2.5 s on an armed track, so that the graph runs while the
/// transport stands and a note left on would be heard.
fn held() -> Live {
    let mut song = Song::new();
    song.item(Clip::new(vec![Note::new(PPQ, 4 * PPQ, 69, 100)], vec![]), 0.0, 4.0);
    let track = song.track;
    let mut props = song.project.track(track).unwrap().props.clone();
    props.armed = true;
    Op::SetTrack { id: track, props }.apply(&mut song.project).unwrap();
    let mut live = Live::new(song);
    live.send(Cmd::Play);
    live.run(1.0);
    assert_eq!(live.sounding(), 1);
    live
}

#[test]
fn stopping_ends_a_note_that_sounds() {
    let mut live = held();
    live.send(Cmd::Stop);
    let x = live.run(0.1);
    assert_eq!(live.sounding(), 0);
    assert!(x[1..].iter().all(|s| *s == 0.0), "silent at once");
}

#[test]
fn a_seek_ends_a_note_that_sounds_and_does_not_start_one_it_lands_in() {
    let mut live = held();
    live.send(Cmd::Seek(2.0));
    let x = live.run(0.2);
    assert_eq!(live.sounding(), 0);
    assert!(x[1..].iter().all(|s| *s == 0.0));
}

#[test]
fn a_loop_going_round_ends_the_note_and_plays_it_again() {
    let mut live = held();
    live.send(Cmd::Loop(Some((0.25, 1.25))));
    live.song.clear_log();
    live.run(0.75);
    let log = live.song.log();
    let offs = log.iter().filter(|(_, b)| b[0] & 0xf0 == 0x80).count();
    let ons = log.iter().filter(|(_, b)| b[0] & 0xf0 == 0x90).count();
    assert_eq!((offs, ons), (1, 1), "{log:?}");
    assert_eq!(live.sounding(), 1, "played again from its start in the loop");
}

#[test]
fn a_jump_of_a_route_ends_the_note_and_the_end_of_the_route_leaves_none_sounding() {
    // Held at 1 s; the stretch ends at 1.25 s and the next begins after the note.
    let mut live = held();
    live.send(Cmd::Route(Some(Box::new(moody_engine::Route(vec![(0.0, 1.25), (3.0, 3.5)])))));
    live.song.clear_log();
    live.run(0.5);
    let kinds = |log: &[(u64, [u8; 3])]| log.iter().map(|(_, b)| b[0] & 0xf0).collect::<Vec<u8>>();
    assert_eq!(kinds(&live.song.log()), [0x80], "ended at the jump, and none begins where it lands");
    assert_eq!(live.sounding(), 0);

    // A jump back to before the note plays it again, and the end of the route ends it.
    let mut live = held();
    live.send(Cmd::Route(Some(Box::new(moody_engine::Route(vec![(0.0, 1.25), (0.25, 1.0)])))));
    live.song.clear_log();
    live.run(0.75);
    assert_eq!(kinds(&live.song.log()), [0x80, 0x90]);
    assert_eq!(live.sounding(), 1);
    live.run(0.5);
    assert_eq!(live.sounding(), 0, "the route ended at 1 s, under the note");
    assert!(!live.processor.playing());
}

#[test]
fn muting_the_item_or_moving_the_note_ends_it_at_the_swap() {
    let mut live = held();
    let id = live.song.project.track(live.song.track).unwrap().lanes[0].items[0].id;
    let mut item = live.song.project.item(id).unwrap().item.clone();
    item.mute = true;
    Op::SetItem(item.clone()).apply(&mut live.song.project).unwrap();
    live.swap();
    live.run(0.1);
    assert_eq!(live.sounding(), 0, "muted");
    // Unmuted with the note moved elsewhere: nothing restarts mid-note either.
    item.mute = false;
    if let Content::Midi(midi) = &mut item.content {
        midi.clip_mut().notes[0].at = 6 * PPQ;
    }
    Op::SetItem(item).apply(&mut live.song.project).unwrap();
    live.swap();
    live.run(0.1);
    assert_eq!(live.sounding(), 0);
    // A swap that changes nothing of the track's leaves its notes alone.
    let mut live = held();
    live.swap();
    live.run(0.1);
    assert_eq!(live.sounding(), 1);
}

#[test]
fn muting_the_track_ends_the_note_too() {
    let mut live = held();
    let track = live.song.track;
    let mut props = live.song.project.track(track).unwrap().props.clone();
    props.mute = true;
    Op::SetTrack { id: track, props }.apply(&mut live.song.project).unwrap();
    live.swap();
    live.run(0.1);
    assert_eq!(live.sounding(), 0);
}

#[test]
fn starting_in_the_middle_chases_controllers_and_the_program_with_its_bank() {
    let mut song = Song::new();
    let controls = vec![
        Control { at: 0, ch: 0, kind: ControlKind::Cc(74), value: 20 },
        Control { at: 100, ch: 0, kind: ControlKind::Cc(74), value: 90 },
        Control { at: 200, ch: 1, kind: ControlKind::Program { bank: Some(129) }, value: 7 },
        Control { at: 300, ch: 0, kind: ControlKind::PitchBend, value: 10000 },
        Control { at: 4 * PPQ, ch: 0, kind: ControlKind::Cc(74), value: 1 },
    ];
    song.item(Clip::new(vec![], controls), 0.0, 4.0);
    let mut live = Live::new(song);
    live.send(Cmd::Seek(1.0));
    live.send(Cmd::Play);
    live.run(0.1);
    let log = live.song.log();
    let at_start: Vec<[u8; 3]> = log.iter().filter(|(_, b)| b[0] & 0xf0 != 0x80).map(|(_, b)| *b).collect();
    assert_eq!(
        at_start,
        [[0xb0, 74, 90], [0xe0, (10000u16 & 127) as u8, (10000u16 >> 7) as u8], [0xb1, 0, 1], [0xb1, 32, 1], [0xc1, 7, 0]],
        "the last values, a bank before its program"
    );
    assert!(log.iter().all(|(at, _)| *at == 0), "at the start");
}

#[test]
fn the_transport_reaches_the_fx() {
    let mut song = Song::new();
    song.item(Clip::default(), 0.0, 4.0);
    let mut live = Live::new(song);
    live.send(Cmd::Seek(1.0));
    live.send(Cmd::Play);
    live.run(0.5);
    let bpm = f64::from_bits(live.song.heard.bpm.load(Relaxed));
    let beat = f64::from_bits(live.song.heard.beat.load(Relaxed));
    assert_eq!(bpm, 120.0);
    assert!(beat > 2.9 && beat < 3.0, "{beat}");
}

/// Renders a job's files through the test instrument; their left channels.
fn run_job(job: &moody_engine::render::Job, heard: Arc<Heard>) -> Vec<Vec<f32>> {
    use moody_engine::render::{Outcome, Progress, run};
    let plan = Arc::new(job.compile(&mut Rack::new(factory(heard))));
    let mut out = Vec::new();
    run(job, &plan, &Progress::default(), &[], |_, r| out.push(r));
    out.into_iter()
        .map(|r| {
            assert_eq!(r.outcome, Outcome::Wrote, "{r:?}");
            moody_engine::Audio::load_wav(&r.path).unwrap().channels[0].to_vec()
        })
        .collect()
}

#[test]
fn an_instrument_track_freezes_and_renders_in_place_through_its_instrument() {
    let mut song = Song::new();
    song.item(Clip::new(vec![Note::new(0, PPQ, 69, 127)], vec![]), 1.0, 1.0);
    let dir = tempfile::tempdir().unwrap();
    let job = moody_engine::freeze::job(&song.project, song.track, SourceId::new(), dir.path(), RATE, &Media::new()).unwrap();
    let x = run_job(&job, song.heard.clone()).remove(0);
    assert_eq!(onset(&x, 0), Some(frame(1.0)), "the frozen file has the note where it plays");
    assert!((frequency(&x, frame(1.05), frame(1.45)) - 440.0).abs() < 0.05);
    let t = song.project.track(song.track).unwrap().clone();
    let runs = moody_engine::inplace::runs(&t, &[(1.0, 2.0)]);
    let paths = vec![dir.path().join("in place.wav")];
    let job = moody_engine::inplace::job(&song.project, song.track, &runs, &paths, RATE, &Media::new()).unwrap();
    let x = run_job(&job, song.heard.clone()).remove(0);
    assert_eq!(onset(&x, 0), Some(0), "a run's file starts with the run");
    assert!(x[frame(0.5) + 1..].iter().all(|s| *s == 0.0), "and the note ends with the item");
}

#[test]
fn a_bypassed_controller_lane_sends_nothing_and_is_not_exported() {
    let mut song = Song::new();
    song.item(Clip::new(vec![Note::new(0, PPQ, 69, 127)], vec![]), 1.0, 1.0);
    let mut bend = AutoLane::controller(AutoTarget::Bend, "Pitch bend", true, 0.0, 16383.0);
    bend.points = vec![AutoPoint::new(0.0, 8192.0), AutoPoint::new(1.25, 12000.0)];
    let bends = |song: &Song| song.log().into_iter().filter(|(_, b)| b[0] == 0xe0).count();
    let set = |song: &mut Song, bypass: bool| {
        let lanes = vec![AutoLane { bypass, ..bend.clone() }];
        let automation = Automation { lanes, ..Automation::default() };
        Op::SetAutomation { owner: AutoOwner::Track(song.track), automation }.apply(&mut song.project).unwrap();
        song.clear_log();
        song.render(2.0);
    };
    set(&mut song, false);
    assert_eq!(bends(&song), 2);
    set(&mut song, true);
    assert_eq!(bends(&song), 0, "the instrument stays where it is");
    // Alone on a track, it leaves nothing to write as MIDI.
    let mut alone = song.project.track(song.track).unwrap().clone();
    alone.lanes[0].items.clear();
    assert!(!moody_engine::render::midifile::has_midi(&alone));
    alone.automation.lanes[0].bypass = false;
    assert!(moody_engine::render::midifile::has_midi(&alone));
}

#[test]
fn a_frozen_or_rendered_instrument_hears_the_controller_lanes_of_its_track() {
    let mut song = Song::new();
    song.item(Clip::new(vec![Note::new(0, PPQ, 69, 127)], vec![]), 1.0, 1.0);
    let lanes = |project: &mut Project, track: TrackId, value: f64| {
        let mut bend = AutoLane::controller(AutoTarget::Bend, "Pitch bend", true, 0.0, 16383.0);
        bend.points = vec![AutoPoint::new(0.0, 8192.0), AutoPoint::new(1.25, value)];
        // The fader's lane plays after the file and is not in it.
        let mut gain = AutoLane::mix(AutoTarget::Gain, "Gain");
        gain.points = vec![AutoPoint::new(0.0, -6.0)];
        let automation = Automation { lanes: vec![bend, gain], ..project.track(track).unwrap().automation.clone() };
        Op::SetAutomation { owner: AutoOwner::Track(track), automation }.apply(project).unwrap();
    };
    lanes(&mut song.project, song.track, 12000.0);
    let bends = |song: &Song| -> Vec<(u64, [u8; 3])> { song.log().into_iter().filter(|(_, b)| b[0] == 0xe0).collect() };
    let dir = tempfile::tempdir().unwrap();
    let job = moody_engine::freeze::job(&song.project, song.track, SourceId::new(), dir.path(), RATE, &Media::new()).unwrap();
    let x = run_job(&job, song.heard.clone()).remove(0);
    assert!((x[frame(1.0)] - 0.25).abs() < 1e-6, "at unity: the fader's lane is not in the file");
    let bent = [0xe0, (12000u16 & 127) as u8, (12000u16 >> 7) as u8];
    assert_eq!(bends(&song), [(0, [0xe0, 0, 64]), (frame(1.25) as u64, bent)], "the frozen file was bent as the track is");
    // A run rendered in place starts at 1 s: the bend chased, then its change a quarter second in.
    song.clear_log();
    let t = song.project.track(song.track).unwrap().clone();
    let runs = moody_engine::inplace::runs(&t, &[(1.0, 2.0)]);
    let paths = vec![dir.path().join("in place.wav")];
    let job = moody_engine::inplace::job(&song.project, song.track, &runs, &paths, RATE, &Media::new()).unwrap();
    run_job(&job, song.heard.clone());
    assert_eq!(bends(&song), [(0, [0xe0, 0, 64]), (frame(0.25) as u64, bent)]);
    // Another bend is another file.
    let key = moody_engine::freeze::key(&song.project, song.project.track(song.track).unwrap());
    lanes(&mut song.project, song.track, 9000.0);
    assert_ne!(moody_engine::freeze::key(&song.project, song.project.track(song.track).unwrap()), key);
}

#[test]
fn a_muted_note_is_not_played_frozen_or_exported_and_muting_it_is_another_freeze() {
    let mut song = Song::new();
    // A4 on beat 1, muted; E5 on beat 3.
    let muted = Note { mute: true, ..Note::new(0, PPQ, 69, 127) };
    let id = song.item(Clip::new(vec![muted, Note::new(2 * PPQ, PPQ, 76, 100)], vec![]), 0.0, 2.0);
    let x = song.render(2.5);
    assert_eq!(onset(&x, 0), Some(frame(1.0)), "nothing sounds before the note that plays");
    let pitches = |song: &Song| -> Vec<u8> { song.log().iter().map(|(_, b)| b[1]).collect() };
    assert_eq!(pitches(&song), [76, 76], "the instrument is sent its on and off, and nothing of the muted note");
    // A freeze is of what plays.
    song.clear_log();
    let dir = tempfile::tempdir().unwrap();
    let job = moody_engine::freeze::job(&song.project, song.track, SourceId::new(), dir.path(), RATE, &Media::new()).unwrap();
    let x = run_job(&job, song.heard.clone()).remove(0);
    assert_eq!(onset(&x, 0), Some(frame(1.0)));
    assert_eq!(pitches(&song), [76, 76]);
    // And so is a `.mid`.
    let track = song.project.track(song.track).unwrap();
    let tempo = &song.project.props.tempo;
    let part = moody_engine::render::midifile::played(track, tempo, 0.0, 2.0);
    assert_eq!(part.notes.iter().map(|n| n.pitch).collect::<Vec<_>>(), [76]);
    // Unmuted, the frozen file no longer fits.
    let key = moody_engine::freeze::key(&song.project, track);
    let mut item = song.project.item(id).unwrap().item.clone();
    let Content::Midi(midi) = &mut item.content else { unreachable!() };
    midi.clip_mut().notes[0].mute = false;
    Op::SetItem(item).apply(&mut song.project).unwrap();
    assert_ne!(moody_engine::freeze::key(&song.project, song.project.track(song.track).unwrap()), key);
    song.clear_log();
    song.render(2.5);
    assert_eq!(pitches(&song), [69, 69, 76, 76]);
}

/// The song with a second track whose Modular sequences in `key` and sends its notes out;
/// the test instrument's track hears it.
fn sequenced(key: Option<Key>) -> Live {
    let mut song = Song::new();
    let mut sequencer = Track::new("Sequencer");
    sequencer.props.midi_in = Some(MidiIn::default());
    let board = moody_core::board::sequencer_patch();
    sequencer.props.fx = vec![FxSlot { board: Some(Box::new(board)), ..FxSlot::new(FxKind::builtin("board")) }];
    let from = sequencer.id;
    Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 1 }, track: sequencer }.apply(&mut song.project).unwrap();
    let mut props = song.project.track(song.track).unwrap().props.clone();
    props.midi_in = Some(MidiIn { track: Some(from), ..MidiIn::default() });
    Op::SetTrack { id: song.track, props }.apply(&mut song.project).unwrap();
    song.project.props.keys = key.map(|key| KeyChange { bar: 0, key }).into_iter().collect();
    Live::new(song)
}

fn note_ons(live: &Live) -> Vec<(u64, u8)> {
    live.song.log().into_iter().filter(|(_, b)| b[0] & 0xf0 == 0x90 && b[2] > 0).map(|(f, b)| (f, b[1])).collect()
}

#[test]
fn a_modular_s_midi_out_plays_another_track_a_note_each_sixteenth_in_the_song_s_key() {
    let key = Key::new(2, Scale::Minor);
    let mut live = sequenced(Some(key));
    live.send(Cmd::Play);
    live.run(2.0);
    let ons = note_ons(&live);
    // 120 bpm: a sixteenth is 0.125 s; two of the first sixteen steps rest.
    assert!(ons.len() >= 12, "{ons:?}");
    assert!(ons.iter().all(|(_, p)| key.has(*p)), "{ons:?}");
    let sixteenth = RATE as u64 / 8;
    // Swing puts every second step late, by under half a step; each pair takes two steps.
    for pair in ons.windows(2) {
        let gap = pair[1].0 - pair[0].0;
        assert!(gap > sixteenth / 2 && gap < 3 * sixteenth, "{gap} {ons:?}");
    }
    assert!(ons[0].0 < sixteenth / 4, "the first step starts with the song: {ons:?}");
}

#[test]
fn a_song_in_another_key_moves_the_sequenced_notes_onto_it() {
    let ons = |key: Option<Key>| {
        let mut live = sequenced(key);
        live.send(Cmd::Play);
        live.run(2.0);
        note_ons(&live).into_iter().map(|(_, p)| p).collect::<Vec<_>>()
    };
    let (c_major, f_sharp) = (ons(None), ons(Some(Key::new(6, Scale::Major))));
    assert!(c_major.iter().all(|p| Key::new(0, Scale::Major).has(*p)), "{c_major:?}");
    assert!(f_sharp.iter().all(|p| Key::new(6, Scale::Major).has(*p)), "{f_sharp:?}");
    assert_ne!(c_major, f_sharp);
}

#[test]
fn a_track_that_hears_a_modular_hears_nothing_from_the_midi_ports() {
    let midi = MidiIn { track: Some(TrackId::new()), ..MidiIn::default() };
    assert!(!midi.hears("Keys", 0));
}

#[test]
fn a_stem_without_its_fx_still_plays_through_its_instrument() {
    let mut song = Song::new();
    song.item(Clip::new(vec![Note::new(0, PPQ, 69, 127)], vec![]), 1.0, 1.0);
    let mut props = song.project.track(song.track).unwrap().props.clone();
    let params = std::collections::BTreeMap::from([("gain".to_string(), -12.0)]);
    props.fx.push(FxSlot::new(FxKind::Builtin { name: "utility".into(), params }));
    Op::SetTrack { id: song.track, props }.apply(&mut song.project).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut job = moody_engine::freeze::job(&song.project, song.track, SourceId::new(), dir.path(), RATE, &Media::new()).unwrap();
    // The track's stem, not the mix of it alone that a freeze writes.
    job.files[0].source = render::Source::Track(song.track);
    let wet = run_job(&job, song.heard.clone()).remove(0);
    job.settings.stem_fx = false;
    let dry = run_job(&job, song.heard.clone()).remove(0);
    let peak = |x: &[f32]| x.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    assert!((peak(&dry) - 0.25).abs() < 1e-3, "the instrument plays, the gain after it does not: {}", peak(&dry));
    assert!((peak(&wet) / peak(&dry) - moody_dsp::db_to_gain(-12.0) as f32).abs() < 1e-3);
    assert_eq!(onset(&dry, 0), onset(&wet, 0), "in time");
}
