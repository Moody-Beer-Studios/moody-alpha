//! The Piano: a grand modelled from its parts, with no recordings. A key throws a hammer at
//! two or three wires, each a set of partials; the wires stretch as they swing (a loud note
//! starts a little sharp, and longitudinal motion adds the metallic "phantom" partials),
//! pass their motion through the bridge to the soundboard, and the board sounds in a room
//! heard by a pair of microphones. Each strike differs a little, as a real action's does.
//! The sustain, sostenuto and soft pedals (CC 64, 66 and 67) work as on the instrument.
//!
//! The string and radiation coefficients (`regulation.rs`, `voicing.rs`) were fitted offline
//! to measurements of recorded notes: the University of Iowa Electronic Music Studios'
//! Steinway B and the Salamander Grand Piano V3 by Alexander Holm (CC BY 3.0). No recording
//! is part of Moody; only the fitted numbers are.

mod acoustics;
mod action;
mod model;
mod regulation;
mod scale;
mod strings;
mod trim;
mod voicing;
mod wood;

use super::{Fx, ParamDesc, Readout, Unit};
use crate::db_to_gain;
use crate::midi::MidiEvent;
use model::{Config, Piano as Model};
use scale::Scale;
use std::sync::Arc;

pub const HARDNESS: u32 = 0;
pub const ROOM: u32 = 1;
pub const SYMPATHETIC: u32 = 2;
pub const PHANTOMS: u32 = 3;
pub const STRETCH: u32 = 4;
pub const VARIATION: u32 = 5;
pub const NOISE: u32 = 6;
pub const LEVEL: u32 = 7;

/// In the order the face shows them, under their group's heading (design page `#piano`).
pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(HARDNESS, "hardness", "Hardness", 25.0, 200.0, 100.0, Unit::Percent).in_group("Touch"),
    ParamDesc::new(VARIATION, "variation", "Variation", 0.0, 200.0, 100.0, Unit::Percent).in_group("Touch"),
    ParamDesc::new(NOISE, "noise", "Action noise", 0.0, 300.0, 100.0, Unit::Percent).in_group("Touch"),
    ParamDesc::new(SYMPATHETIC, "sympathetic", "Sympathetic", 0.0, 100.0, 19.0, Unit::Percent).in_group("Strings"),
    ParamDesc::new(PHANTOMS, "phantoms", "Phantoms", 0.0, 200.0, 100.0, Unit::Percent).in_group("Strings"),
    ParamDesc::new(STRETCH, "stretch", "Stretch", 0.0, 200.0, 100.0, Unit::Percent).in_group("Strings"),
    ParamDesc::new(ROOM, "room", "Room", 0.0, 100.0, 84.0, Unit::Percent).in_group("Room"),
    ParamDesc::new(LEVEL, "level", "Level", -24.0, 12.0, 0.0, Unit::Db).in_group("Room"),
];

/// The readout the face is drawn from: how loud each key's strings sound (0 to 1, a key's
/// lit), each key's state (`KEY_DOWN` and `DAMPER_UP` added), the three pedals.
pub const KEYS: usize = 88;
pub const LEVELS: usize = 0;
pub const STATES: usize = KEYS;
pub const SUSTAIN: usize = 2 * KEYS;
pub const SOSTENUTO: usize = SUSTAIN + 1;
pub const SOFT: usize = SUSTAIN + 2;
pub const KEY_DOWN: f32 = 1.0;
pub const DAMPER_UP: f32 = 2.0;
/// A course's bridge signal at this level lights its key fully; `LIT_RANGE` dB under it, not at all.
const LIT_FULL_DB: f32 = 0.0;
const LIT_RANGE_DB: f32 = 50.0;

/// Frames rendered at a time between events.
const CHUNK: usize = 256;
/// Under this level for `SLEEP_SECS` with no key down, it stops working until the next
/// event: 88 keys and a room cost a share of a core even in silence.
const QUIET: f32 = 1e-7;
const SLEEP_SECS: f64 = 1.0;
/// The model's own level puts a loud pedalled chord over full scale: at 0 dB on its Level a
/// big chord peaks near −3 dBFS and a single mezzo-forte note near −24, as other instruments.
const TRIM_DB: f64 = -8.0;

pub struct Piano {
    values: [f64; PARAMS.len()],
    model: Option<Box<Model>>,
    events: Vec<MidiEvent>,
    chunk: [[f32; 2]; CHUNK],
    quiet: usize,
    sleep_after: usize,
    readout: Arc<Readout>,
}

impl Default for Piano {
    fn default() -> Self {
        let mut values = [0.0; PARAMS.len()];
        for d in PARAMS {
            values[d.id as usize] = d.default;
        }
        Self {
            values,
            model: None,
            events: Vec::with_capacity(crate::midi::MOST_EVENTS),
            chunk: [[0.0; 2]; CHUNK],
            quiet: 0,
            sleep_after: 48_000,
            readout: Arc::new(Readout::new(SOFT + 1, 0)),
        }
    }
}

impl Piano {
    fn apply(&mut self, id: u32) {
        let v = self.values[id as usize];
        let Some(m) = self.model.as_deref_mut() else { return };
        match id {
            HARDNESS => m.set_hardness(v / 100.0),
            ROOM => m.set_room_mix(v / 100.0),
            SYMPATHETIC => m.set_coupling(v / 100.0),
            PHANTOMS => m.set_longitudinal(v / 100.0),
            STRETCH => m.set_tension_modulation(v / 100.0),
            VARIATION => m.set_variation(v / 100.0),
            NOISE => m.set_mechanical(v / 100.0),
            _ => {}
        }
    }

    /// What the face shows, after each block: every key's level and state, the pedals.
    fn publish(&mut self) {
        let Some(m) = self.model.as_deref_mut() else { return };
        let readout = &self.readout;
        m.take_keys(|n, heard, down, open| {
            let db = 20.0 * heard.max(1e-12).log10();
            readout.set(LEVELS + n, ((db - LIT_FULL_DB + LIT_RANGE_DB) / LIT_RANGE_DB).clamp(0.0, 1.0));
            let state = if down { KEY_DOWN } else { 0.0 } + if open { DAMPER_UP } else { 0.0 };
            readout.set(STATES + n, state);
        });
        let (sustain, sostenuto, soft) = m.pedals();
        readout.set(SUSTAIN, sustain as f32);
        readout.set(SOSTENUTO, if sostenuto { 1.0 } else { 0.0 });
        readout.set(SOFT, if soft { 1.0 } else { 0.0 });
    }

    fn render(&mut self, l: &mut [f32], r: &mut [f32]) {
        let Some(m) = self.model.as_deref_mut() else { return };
        if self.quiet >= self.sleep_after {
            return;
        }
        let gain = db_to_gain(self.values[LEVEL as usize] + TRIM_DB);
        for (l, r) in l.chunks_mut(CHUNK).zip(r.chunks_mut(CHUNK)) {
            let frames = &mut self.chunk[..l.len()];
            m.render(frames);
            for ((a, b), f) in l.iter_mut().zip(r.iter_mut()).zip(frames.iter()) {
                *a = f[0] * gain;
                *b = f[1] * gain;
                if f[0].abs().max(f[1].abs()) < QUIET {
                    self.quiet += 1;
                } else {
                    self.quiet = 0;
                }
            }
        }
    }
}

impl Piano {
    #[doc(hidden)]
    pub fn ceiling(&mut self, hz: f64) {
        if let Some(m) = self.model.as_deref_mut() {
            m.set_ceiling(hz);
        }
    }
}

impl Fx for Piano {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        // The model holds 32–192 kHz; outside that it plays off pitch rather than not at all.
        let cfg = Config { sample_rate: (rate.round() as u32).clamp(32_000, 192_000), ..Config::default() };
        self.model = Model::new(cfg).ok().map(Box::new);
        self.sleep_after = (SLEEP_SECS * rate) as usize;
        self.quiet = 0;
        for d in PARAMS {
            self.apply(d.id);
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
            if let Some(m) = self.model.as_deref_mut() {
                let [status, key, value] = ev.bytes;
                m.midi(status, key, value);
                self.quiet = 0;
            }
        }
        self.render(&mut l[at..], &mut r[at..]);
        self.events = events;
        self.events.clear();
        self.publish();
    }

    fn tail(&self) -> f64 {
        // The undamped treble and the hall ring on after the last key is let go.
        4.0
    }

    fn reset(&mut self) {
        if let Some(m) = self.model.as_deref_mut() {
            m.reset();
        }
        self.events.clear();
        self.quiet = 0;
        self.publish();
    }

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }

    fn set_param(&mut self, id: u32, value: f64) {
        if let Some(v) = self.values.get_mut(id as usize) {
            *v = value;
            self.apply(id);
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
}

/// The pitch of each key as the model tunes it (stretched octaves), for a test or a picture.
pub fn key_hz(key: u8) -> Option<f64> {
    Scale::grand(key, 440.0).map(|s| s.fundamental_hz)
}

/// Whether `key` has a damper: the top keys of a grand have none and ring on.
pub fn has_damper(key: u8) -> bool {
    Scale::grand(key, 440.0).is_some_and(|s| s.damper)
}
