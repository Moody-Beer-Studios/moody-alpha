//! The Sampler: one sound over the keys. A key plays it faster or slower by how far it is
//! from the root (as tape does), or at its own length with its pitch moved (Keep length:
//! two overlapping grains, each read at the key's speed, laid along the sound as it plays
//! at its own pace, each begun where it best matches the one it takes over from, so that
//! the two add up in phase), through an envelope and a low pass. It plays once whatever the note's
//! length, while the key is held, or round a loop while held.

use super::wah::Tpt;
use super::{Fx, ParamDesc, Readout, Unit, flush, pole};
use crate::db_to_gain;
use crate::midi::MidiEvent;
use std::sync::Arc;

pub const ROOT: u32 = 0;
pub const TUNE: u32 = 1;
pub const PLAYS: u32 = 2;
pub const START: u32 = 3;
pub const END: u32 = 4;
pub const LOOP_START: u32 = 5;
pub const LOOP_END: u32 = 6;
pub const ATTACK: u32 = 7;
pub const DECAY: u32 = 8;
pub const SUSTAIN: u32 = 9;
pub const RELEASE: u32 = 10;
pub const FILTER: u32 = 11;
pub const RESONANCE: u32 = 12;
pub const GLIDE: u32 = 13;
pub const VOICES: u32 = 14;
pub const VELOCITY: u32 = 15;
pub const LEVEL: u32 = 16;
pub const PITCH: u32 = 17;

pub const PLAYS_AS: &[&str] = &["One shot", "While held", "Loop"];
pub const ONE_SHOT: usize = 0;
pub const HELD: usize = 1;
pub const LOOP: usize = 2;
pub const VOICE_COUNTS: &[&str] = &["1", "2", "4", "8", "16"];
pub const PITCH_AS: &[&str] = &["Repitch", "Keep length"];
pub const KEEP_LENGTH: usize = 1;
/// How long a grain of Keep length lasts, seconds: two overlap at any time.
const GRAIN_SECS: f64 = 0.03;
/// How far a grain may start from where the sound is to match the grain it takes over
/// from, seconds: half the period of the lowest note kept in phase (about 80 Hz), as the
/// stretcher's (`stretch::TOLERANCE`).
const SLIDE_SECS: f64 = crate::stretch::TOLERANCE;
/// How much of the two grains is compared to find that start, source frames, and how
/// sparsely.
const MATCH_FRAMES: usize = 384;
const MATCH_STRIDE: usize = 4;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(ROOT, "root", "Root", 0.0, 127.0, 60.0, Unit::Note),
    ParamDesc::new(TUNE, "tune", "Tune", -24.0, 24.0, 0.0, Unit::Semitones),
    ParamDesc::new(PLAYS, "plays", "Plays", 0.0, 2.0, 1.0, Unit::Choice(PLAYS_AS)),
    ParamDesc::new(START, "start", "Start", 0.0, 100.0, 0.0, Unit::Percent).in_picture(),
    ParamDesc::new(END, "end", "End", 0.0, 100.0, 100.0, Unit::Percent).in_picture(),
    ParamDesc::new(LOOP_START, "loop_start", "Loop start", 0.0, 100.0, 40.0, Unit::Percent).in_picture(),
    ParamDesc::new(LOOP_END, "loop_end", "Loop end", 0.0, 100.0, 70.0, Unit::Percent).in_picture(),
    ParamDesc::new(ATTACK, "attack", "Attack", 0.0, 5000.0, 2.0, Unit::Ms),
    ParamDesc::new(DECAY, "decay", "Decay", 1.0, 10_000.0, 1000.0, Unit::Ms),
    ParamDesc::new(SUSTAIN, "sustain", "Sustain", -60.0, 0.0, 0.0, Unit::Db),
    ParamDesc::new(RELEASE, "release", "Release", 1.0, 10_000.0, 300.0, Unit::Ms),
    ParamDesc::new(FILTER, "filter", "Filter", 40.0, 20_000.0, 20_000.0, Unit::Hz),
    ParamDesc::new(RESONANCE, "resonance", "Resonance", 0.0, 100.0, 0.0, Unit::Percent),
    ParamDesc::new(GLIDE, "glide", "Glide", 0.0, 2000.0, 0.0, Unit::Ms),
    ParamDesc::new(VOICES, "voices", "Voices", 0.0, 4.0, 4.0, Unit::Choice(VOICE_COUNTS)),
    ParamDesc::new(VELOCITY, "velocity", "Velocity", 0.0, 100.0, 60.0, Unit::Percent),
    ParamDesc::new(LEVEL, "level", "Level", -24.0, 12.0, 0.0, Unit::Db),
    ParamDesc::new(PITCH, "pitch", "Pitch", 0.0, 1.0, 0.0, Unit::Choice(PITCH_AS)),
];

/// The readout: where the latest voice reads, 0 to 1 of the sample (−1 while silent), the
/// sample's length in seconds (0 while it has none), then its peaks in `PEAKS` steps, the
/// loudest 1, for its picture.
pub const PLAYHEAD: usize = 0;
pub const SECS: usize = 1;
pub const PEAKS_AT: usize = 2;
pub const PEAKS: usize = 128;

const MOST_VOICES: usize = 16;
/// Seconds over which a voice taken for a new note fades out.
const STEAL_SECS: f64 = 0.004;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Stage {
    #[default]
    Off,
    Attack,
    Decay,
    Release,
}

#[derive(Clone, Copy, Debug, Default)]
struct Voice {
    stage: Stage,
    key: u8,
    held: bool,
    pos: f64,
    step: f64,
    target: f64,
    env: f32,
    gain: f32,
    fade: f32,
    stolen: bool,
    filters: [Tpt; 2],
    age: u64,
    /// Frames played, for the grains of Keep length; where each of its two grains began
    /// reading, source frames, and which of its turns it is on.
    played: u64,
    grains: [f64; 2],
    turns: [u64; 2],
}

pub struct Sampler {
    rate: f64,
    values: [f64; 18],
    channels: Vec<Vec<f32>>,
    from: f64,
    voices: [Voice; MOST_VOICES],
    events: Vec<MidiEvent>,
    age: u64,
    readout: Arc<Readout>,
}

impl Default for Sampler {
    fn default() -> Self {
        let mut values = [0.0; 18];
        for d in PARAMS {
            values[d.id as usize] = d.default;
        }
        Self {
            rate: 48_000.0,
            values,
            channels: Vec::new(),
            from: 48_000.0,
            voices: [Voice::default(); MOST_VOICES],
            events: Vec::with_capacity(crate::midi::MOST_EVENTS),
            age: 0,
            readout: Arc::new(Readout::new(PEAKS_AT + PEAKS, 0)),
        }
    }
}

impl Sampler {
    fn len(&self) -> f64 {
        self.channels.first().map_or(0, Vec::len) as f64
    }

    fn at(&self, value: u32) -> f64 {
        (self.values[value as usize] / 100.0).clamp(0.0, 1.0) * self.len()
    }

    fn count(&self) -> usize {
        1 << (self.values[VOICES as usize].round().clamp(0.0, 4.0) as usize)
    }

    fn step_of(&self, key: u8) -> f64 {
        let semis = key as f64 - self.values[ROOT as usize] + self.values[TUNE as usize];
        2f64.powf(semis / 12.0) * self.from / self.rate
    }

    fn on(&mut self, key: u8, velocity: u8) {
        if self.channels.is_empty() {
            return;
        }
        let sens = self.values[VELOCITY as usize] / 100.0;
        let gain = (1.0 - sens * (1.0 - velocity as f64 / 127.0)) as f32;
        let step = self.step_of(key);
        let count = self.count();
        self.age += 1;
        // One voice that glides: the note playing moves to the new one.
        if count == 1
            && self.values[GLIDE as usize] > 0.0
            && let Some(v) = self.voices.iter_mut().find(|v| v.stage != Stage::Off && !v.stolen && v.held)
        {
            v.key = key;
            v.target = step;
            v.gain = gain;
            v.age = self.age;
            return;
        }
        let playing = self.voices[..count].iter().filter(|v| v.stage != Stage::Off && !v.stolen).count();
        if playing >= count
            && let Some(oldest) = self.voices[..count].iter_mut().filter(|v| v.stage != Stage::Off).min_by_key(|v| v.age)
        {
            oldest.stolen = true;
        }
        let start = self.at(START);
        let at = self.age;
        // A free voice among the first `count`, or one past them while they fade.
        let slot = self.voices.iter().position(|v| v.stage == Stage::Off);
        if let Some(slot) = slot {
            self.voices[slot] = Voice {
                stage: Stage::Attack,
                key,
                held: true,
                pos: start,
                step,
                target: step,
                env: 0.0,
                gain,
                fade: 1.0,
                stolen: false,
                filters: [Tpt::default(); 2],
                age: at,
                played: 0,
                grains: [start; 2],
                turns: [0; 2],
            };
        }
    }

    fn off(&mut self, key: u8) {
        let one_shot = self.values[PLAYS as usize].round() as usize == ONE_SHOT;
        for v in self.voices.iter_mut().filter(|v| v.stage != Stage::Off && v.key == key && v.held) {
            v.held = false;
            if !one_shot {
                v.stage = Stage::Release;
            }
        }
    }

    fn render(&mut self, l: &mut [f32], r: &mut [f32]) {
        if self.channels.is_empty() {
            return;
        }
        let rate = self.rate;
        let ms = |v: f64| (v / 1000.0).max(1e-4);
        let attack_step = (1.0 / (ms(self.values[ATTACK as usize]) * rate)) as f32;
        let decay_pole = pole(ms(self.values[DECAY as usize]) / 4.0, rate);
        let release_pole = pole(ms(self.values[RELEASE as usize]) / 4.0, rate);
        let sustain = db_to_gain(self.values[SUSTAIN as usize]);
        let glide = pole(ms(self.values[GLIDE as usize]) / 2.0, rate) as f64;
        let plays = self.values[PLAYS as usize].round() as usize;
        let (end, lo, hi) = (self.at(END).min(self.len() - 1.0), self.at(LOOP_START), self.at(LOOP_END));
        let looping = plays == LOOP && hi - lo > 16.0;
        let cutoff = self.values[FILTER as usize];
        let k = (2.0 - 1.9 * self.values[RESONANCE as usize] / 100.0) as f32;
        let filtered = cutoff < 19_000.0;
        let steal = (1.0 / (STEAL_SECS * rate)) as f32;
        let level = db_to_gain(self.values[LEVEL as usize]);
        let (left, right) = (&self.channels[0], self.channels.get(1).unwrap_or(&self.channels[0]));
        let keep = self.values[PITCH as usize].round() as usize == KEEP_LENGTH;
        // The sound's own pace, source frames an output frame.
        let base = self.from / rate;
        let grain = (GRAIN_SECS * rate).max(2.0);
        let read = |p: f64| {
            if p < 0.0 || p >= left.len() as f64 - 1.0 {
                return (0.0, 0.0);
            }
            let i = p as usize;
            let f = (p - i as f64) as f32;
            (left[i] + (left[i + 1] - left[i]) * f, right[i] + (right[i + 1] - right[i]) * f)
        };
        let mut newest = (0u64, -1.0f32);
        for v in self.voices.iter_mut().filter(|v| v.stage != Stage::Off) {
            for (a, b) in l.iter_mut().zip(r.iter_mut()) {
                if v.stolen {
                    v.fade -= steal;
                    if v.fade <= 0.0 {
                        v.stage = Stage::Off;
                        break;
                    }
                }
                match v.stage {
                    Stage::Attack => {
                        v.env += attack_step;
                        if v.env >= 1.0 {
                            v.env = 1.0;
                            v.stage = Stage::Decay;
                        }
                    }
                    Stage::Decay => v.env = sustain + (v.env - sustain) * decay_pole,
                    Stage::Release => {
                        v.env *= release_pole;
                        if v.env < 1e-4 {
                            v.stage = Stage::Off;
                            break;
                        }
                    }
                    Stage::Off => break,
                }
                if looping && v.pos >= hi && (v.held || v.stage == Stage::Release) {
                    v.pos = lo + (v.pos - hi);
                }
                if v.pos >= end {
                    v.stage = Stage::Off;
                    break;
                }
                let (mut x, mut y) = match keep {
                    // Two grains half a grain apart, each begun where the sound was and read
                    // at the key's speed since; their windows add up to one.
                    true => {
                        let mut sum = (0.0, 0.0);
                        for g in 0..2 {
                            let at = v.played as f64 / grain + 0.5 * g as f64;
                            let elapsed = at.fract() * grain;
                            if at as u64 != v.turns[g] || v.played == 0 {
                                // A new turn: begun near where the sound is now, where it best
                                // matches what the other grain reads on with.
                                let other = 1 - g;
                                let theirs =
                                    v.grains[other] + ((v.played as f64 / grain + 0.5 * other as f64).fract() * grain) * v.step;
                                v.grains[g] = match v.played {
                                    // Both start on the note's first frame.
                                    0 => (v.pos - elapsed * v.step).max(0.0),
                                    _ => matched(left, v.pos, theirs, SLIDE_SECS * self.from),
                                };
                                v.turns[g] = at as u64;
                            }
                            let w = (std::f64::consts::PI * at.fract()).sin().powi(2) as f32;
                            let (gx, gy) = read(v.grains[g] + elapsed * v.step);
                            sum = (sum.0 + gx * w, sum.1 + gy * w);
                        }
                        sum
                    }
                    false => read(v.pos),
                };
                let pace = if keep { base } else { v.step };
                // A short fade before the end, so that a stop there does not click.
                let near = ((end - v.pos) / (0.003 * rate * pace.max(1e-6))).min(1.0) as f32;
                if filtered {
                    x = v.filters[0].tick(x, cutoff, k, rate).0;
                    y = v.filters[1].tick(y, cutoff, k, rate).0;
                }
                let g = v.env * v.gain * v.fade * level * if looping { 1.0 } else { near };
                *a += x * g;
                *b += y * g;
                v.step = v.target + (v.step - v.target) * glide;
                v.pos += pace;
                v.played += 1;
            }
            if v.stage != Stage::Off && v.age >= newest.0 {
                newest = (v.age, (v.pos / self.channels[0].len() as f64) as f32);
            }
        }
        self.readout.set(PLAYHEAD, newest.1);
    }
}

impl Fx for Sampler {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
    }

    fn take_file(&mut self, mut channels: Vec<Vec<f32>>, rate: f64) {
        channels.truncate(2);
        if channels.first().is_some_and(|c| c.len() > 1) {
            let len = channels[0].len();
            let peak = |p: usize| {
                let range = p * len / PEAKS..((p + 1) * len / PEAKS).max(p * len / PEAKS + 1).min(len);
                channels.iter().flat_map(|c| c[range.clone()].iter()).fold(0.0f32, |m, x| m.max(x.abs()))
            };
            let peaks: Vec<f32> = (0..PEAKS).map(peak).collect();
            let loudest = peaks.iter().copied().fold(1e-6f32, f32::max);
            for (p, v) in peaks.iter().enumerate() {
                self.readout.set(PEAKS_AT + p, v / loudest);
            }
            self.readout.set(SECS, (len as f64 / rate) as f32);
            self.channels = channels;
            self.from = rate;
        }
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len();
        l.fill(0.0);
        r.fill(0.0);
        let mut at = 0usize;
        let events = std::mem::take(&mut self.events);
        for ev in &events {
            let frame = (ev.frame as usize).min(n);
            if frame > at {
                self.render(&mut l[at..frame], &mut r[at..frame]);
                at = frame;
            }
            if ev.is_note_on() {
                self.on(ev.bytes[1], ev.bytes[2]);
            } else if ev.is_note_off() {
                self.off(ev.bytes[1]);
            }
        }
        if at < n {
            self.render(&mut l[at..], &mut r[at..]);
        }
        self.events = events;
        self.events.clear();
        for x in l.iter_mut().chain(r.iter_mut()) {
            *x = flush(*x);
        }
    }

    fn tail(&self) -> f64 {
        self.values[RELEASE as usize] / 1000.0 + 0.1
    }

    fn reset(&mut self) {
        self.voices = [Voice::default(); MOST_VOICES];
        self.events.clear();
    }

    fn set_param(&mut self, id: u32, value: f64) {
        if let Some(v) = self.values.get_mut(id as usize) {
            *v = value;
        }
    }

    fn takes_notes(&self) -> bool {
        true
    }

    fn notes(&mut self, events: &[MidiEvent], from: u32) {
        self.events.clear();
        for ev in events.iter().filter(|e| e.frame >= from) {
            if self.events.len() < crate::midi::MOST_EVENTS {
                self.events.push(MidiEvent { frame: ev.frame - from, bytes: ev.bytes });
            }
        }
    }

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }
}

/// Where near `near` (within `slide` frames) the sound in `x` best matches what it holds
/// from `theirs` on: the start of a grain that adds up in phase with the one it takes over
/// from. Compared sparsely and over a short stretch, as it runs on the audio thread.
fn matched(x: &[f32], near: f64, theirs: f64, slide: f64) -> f64 {
    let n = x.len() as i64;
    let at = |i: i64| if (0..n).contains(&i) { x[i as usize] } else { 0.0 };
    let (centre, theirs) = (near.round() as i64, theirs.round() as i64);
    let slide = slide.round() as i64;
    let mut best = (f32::MIN, centre);
    for s in (centre - slide..=centre + slide).step_by(2) {
        let score: f32 = (0..MATCH_FRAMES).step_by(MATCH_STRIDE).map(|m| at(s + m as i64) * at(theirs + m as i64)).sum();
        if score > best.0 {
            best = (score, s);
        }
    }
    best.1.max(0) as f64
}
