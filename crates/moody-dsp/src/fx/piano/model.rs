//! The instrument: 88 courses of wires, the room and the microphones. Built off the audio
//! thread; `midi` and `render` never allocate. The setters at the end change what can
//! change while it plays.
use super::acoustics::{Acoustics, Bridge};
use super::scale::Scale;
use super::strings::Course;

/// Spaced pair. Height is measured above the soundboard. Angle is the included angle.
#[derive(Clone, Copy, Debug)]
pub(super) struct Mics {
    pub spacing_m: f64,
    pub distance_m: f64,
    pub height_m: f64,
    pub angle_deg: f64,
    /// 0 for omnidirectional, 1 for cardioid.
    pub cardioid: f64,
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Room {
    pub dimensions_m: [f64; 3],
    pub rt60: f64,
    pub absorption: f64,
    pub mix: f64,
}
impl Room {
    pub const RECITAL: Self = Self { dimensions_m: [9.5, 13., 5.6], rt60: 1.75, absorption: 0.47, mix: 0.84 };
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Config {
    pub sample_rate: u32,
    pub a4: f64,
    pub hardness: f64,
    pub unison: f64,
    pub coupling: f64,
    pub board_thickness_mm: f64,
    pub mechanical: f64,
    /// Scales the bridge force of longitudinal string motion (phantom partials), 0 to 2.
    pub longitudinal: f64,
    /// Scales the pitch rise from the stretch of a loud wire, 0 to 2.
    pub tension_modulation: f64,
    /// Scales the differences between wires and between strikes, 0 to 2.
    pub variation: f64,
    /// Scales the ring of the rear duplex segments, 0 to 2.
    pub duplex: f64,
    pub mics: Mics,
    pub room: Room,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            sample_rate: 48000,
            a4: 440.,
            hardness: 1.,
            unison: 1.0,
            coupling: 0.19,
            board_thickness_mm: 8.5,
            mechanical: 1.,
            longitudinal: 1.,
            tension_modulation: 1.,
            variation: 1.,
            duplex: 1.,
            mics: Mics { spacing_m: 0.175, distance_m: 0.83, height_m: 0.77, angle_deg: 75., cardioid: 0.82 },
            room: Room::RECITAL,
        }
    }
}
impl Config {
    fn valid(self) -> bool {
        let m = self.mics;
        let r = self.room;
        (32000..=192000).contains(&self.sample_rate)
            && (400.0..=480.).contains(&self.a4)
            && (0.25..=2.).contains(&self.hardness)
            && (0.0..=3.).contains(&self.unison)
            && (0.0..=1.).contains(&self.coupling)
            && (5.0..=14.).contains(&self.board_thickness_mm)
            && (0.0..=3.).contains(&self.mechanical)
            && (0.0..=2.).contains(&self.longitudinal)
            && (0.0..=2.).contains(&self.tension_modulation)
            && (0.0..=2.).contains(&self.variation)
            && (0.0..=2.).contains(&self.duplex)
            && (0.0..=1.5).contains(&m.spacing_m)
            && (0.0..=r.dimensions_m[1] * 0.42).contains(&m.distance_m)
            && (0.15..=r.dimensions_m[2] - 1.).contains(&m.height_m)
            && (0.0..=180.).contains(&m.angle_deg)
            && (0.0..=1.).contains(&m.cardioid)
            && r.dimensions_m.iter().all(|v| (2.5..=50.).contains(v))
            && (0.1..=8.).contains(&r.rt60)
            && (0.0..=1.).contains(&r.mix)
            && (0.0..=1.).contains(&r.absorption)
    }
}

pub(super) struct Piano {
    config: Config,
    keys: Vec<Course>,
    space: Acoustics,
    sustain: f64,
    soft: bool,
    sostenuto: bool,
    shared: f64,
    bridge: Bridge,
    /// The loudest each course has put through its bridge since `take_keys` last read it:
    /// the face's keys are lit by it.
    heard: Vec<f32>,
}
impl Piano {
    pub fn new(config: Config) -> Result<Self, &'static str> {
        if !config.valid() {
            return Err("invalid piano, microphone or room parameters");
        }
        let keys = (21..=108).map(|k| Course::new(Scale::grand(k, config.a4).expect("validated scale"), &config)).collect();
        Ok(Self {
            config,
            keys,
            space: Acoustics::new(&config),
            sustain: 0.,
            soft: false,
            sostenuto: false,
            shared: 0.,
            bridge: Bridge::new(&config),
            heard: vec![0.; 88],
        })
    }

    /// Drop every voice and reflection, for example when seeking.
    /// No reallocation. This also resets controller positions.
    pub fn reset(&mut self) {
        self.shared = 0.;
        self.bridge.clear();
        self.sustain = 0.;
        self.sostenuto = false;
        self.soft = false;
        self.space.clear();
        self.heard.fill(0.);
        for c in &mut self.keys {
            c.clear();
        }
    }

    /// MIDI 1.0 channel voice messages. All channels play the same keyboard.
    pub fn midi(&mut self, status: u8, key: u8, value: u8) {
        if value > 127 {
            return;
        }
        if status & 0xf0 == 0xb0 {
            match key {
                64 => {
                    let depth = f64::from(value) / 127.;
                    self.space.noise(0.030 * (depth - self.sustain).abs(), 0.48);
                    self.sustain = depth;
                }
                66 => {
                    let down = value >= 64;
                    if down != self.sostenuto {
                        for c in &mut self.keys {
                            c.latched = down && c.down;
                        }
                        self.sostenuto = down;
                    }
                }
                67 => self.soft = value >= 64,
                120 => self.reset(),
                123 => {
                    for c in &mut self.keys {
                        if c.down {
                            c.release(64);
                        }
                    }
                }
                _ => {}
            }
            return;
        }
        let Some(c) = self.keys.get_mut(key.wrapping_sub(21) as usize) else {
            return;
        };
        match status & 0xf0 {
            0x90 if value > 0 => {
                c.strike(value, self.soft, self.config.hardness);
            }
            0x80 | 0x90 if c.down => {
                c.release(value);
                self.space.noise(0.004 + 0.00009 * f64::from(value), c.pan);
            }
            _ => {}
        }
    }

    /// Each key from A0, for the face: the loudest its course sounded since the last call
    /// (then forgotten), whether the key is down, and whether its damper is off the strings
    /// by the key or the sostenuto (or it has none). Allocates nothing.
    pub fn take_keys(&mut self, mut each: impl FnMut(usize, f32, bool, bool)) {
        for (n, (c, heard)) in self.keys.iter().zip(self.heard.iter_mut()).enumerate() {
            each(n, std::mem::take(heard), c.down, c.down || c.latched || !c.design.damper);
        }
    }

    /// The pedals as they stand: the sustain's depth from 0 to 1, the sostenuto, the soft.
    pub fn pedals(&self) -> (f64, bool, bool) {
        (self.sustain, self.sostenuto, self.soft)
    }

    /// Felt hardness, from 0.25 to 2, for the next strikes.
    pub fn set_hardness(&mut self, v: f64) {
        self.config.hardness = v.clamp(0.25, 2.);
    }
    /// How much open strings take up from each other, 0 to 1.
    pub fn set_coupling(&mut self, v: f64) {
        self.config.coupling = v.clamp(0., 1.);
    }
    pub fn set_room_mix(&mut self, v: f64) {
        self.space.set_mix(v.clamp(0., 1.));
    }
    pub fn set_mechanical(&mut self, v: f64) {
        self.space.mechanical = v.clamp(0., 3.);
    }
    /// The version 4 additions, each from 0 (left out) to 2.
    /// The highest partial played, Hz.
    pub fn set_ceiling(&mut self, hz: f64) {
        self.keys.iter_mut().for_each(|c| c.set_ceiling(hz));
    }
    pub fn set_longitudinal(&mut self, v: f64) {
        self.keys.iter_mut().for_each(|c| c.set_longitudinal(v.clamp(0., 2.)));
    }
    pub fn set_tension_modulation(&mut self, v: f64) {
        self.keys.iter_mut().for_each(|c| c.set_stretch(v.clamp(0., 2.)));
    }
    pub fn set_variation(&mut self, v: f64) {
        self.keys.iter_mut().for_each(|c| c.set_variation(v.clamp(0., 2.)));
    }
    /// Overwrites stereo frames. No allocation, locks, I/O or peak limiting.
    pub fn render(&mut self, frames: &mut [[f32; 2]]) {
        for frame in frames {
            let mut input = [0.; 2];
            let mut reaction = [0.; 2];
            let mut next = 0.;
            for (c, heard) in self.keys.iter_mut().zip(self.heard.iter_mut()) {
                if c.dormant(self.sustain) {
                    continue;
                }
                let (b, knock) = c.step(self.sustain, self.shared);
                *heard = heard.max(b.abs() as f32);
                if knock != 0. {
                    self.space.noise(knock, c.pan);
                }
                reaction[0] += c.reaction * (1. - c.pan);
                reaction[1] += c.reaction * c.pan;
                next += c.shared();
                input[0] += b * (1. - c.pan);
                input[1] += b * c.pan;
            }
            self.shared = self.config.coupling * self.bridge.step(next);
            input[0] += self.bridge.radiation[0];
            input[1] += self.bridge.radiation[1];
            *frame = self.space.step(input, reaction).map(|x| (x * 0.32) as f32);
        }
    }
}
