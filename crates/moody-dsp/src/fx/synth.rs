//! A guitar synth: the string's pitch is heard (by the Tuner's search) and played again by an
//! oscillator, one note at a time, through a resonant low-pass that opens as the string is
//! hit and closes as it dies away. The note sounds while the string does: its level is the
//! string's, held a little longer by the release. The oscillator is band-limited (PolyBLEP),
//! so a high note does not fold back down; the pitch glides from note to note.
//!
//! The pitch is heard a few tens of milliseconds late, as with any guitar synth: a note's
//! first moment is played at the last pitch heard, which the glide makes a small swoop.

use super::tuner::Tuner;
use super::wah::Tpt;
use super::{Fx, Glide, ParamDesc, Readout, Unit, flush, pole};
use crate::db_to_gain;
use std::sync::Arc;

pub const WAVE: u32 = 0;
pub const OCTAVE: u32 = 1;
pub const GLIDE: u32 = 2;
pub const CUTOFF: u32 = 3;
pub const RESONANCE: u32 = 4;
pub const ENVELOPE: u32 = 5;
pub const RELEASE: u32 = 6;
pub const DRY: u32 = 7;
pub const LEVEL: u32 = 8;

pub const WAVES: &[&str] = &["Saw", "Square", "Sub"];
pub const OCTAVES: &[&str] = &["−2", "−1", "0", "+1"];

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(WAVE, "wave", "Wave", 0.0, 2.0, 0.0, Unit::Choice(WAVES)),
    ParamDesc::new(OCTAVE, "octave", "Octave", 0.0, 3.0, 1.0, Unit::Choice(OCTAVES)),
    ParamDesc::new(GLIDE, "glide", "Glide", 0.0, 500.0, 20.0, Unit::Ms),
    ParamDesc::new(CUTOFF, "cutoff", "Cutoff", 100.0, 8000.0, 1200.0, Unit::Hz),
    ParamDesc::new(RESONANCE, "resonance", "Resonance", 0.0, 100.0, 35.0, Unit::Percent),
    ParamDesc::new(ENVELOPE, "envelope", "Envelope", 0.0, 100.0, 60.0, Unit::Percent),
    ParamDesc::new(RELEASE, "release", "Release", 10.0, 2000.0, 200.0, Unit::Ms),
    ParamDesc::new(DRY, "dry", "Dry", 0.0, 100.0, 0.0, Unit::Percent),
    ParamDesc::new(LEVEL, "level", "Level", -24.0, 12.0, 0.0, Unit::Db),
];

/// The readout: the pitch played now, Hz (0 while silent), and the pitch heard, Hz.
pub const PLAYED_HZ: usize = 0;
pub const HEARD_HZ: usize = 1;

/// Under this level the note stops, dB.
const GATE_DB: f32 = -50.0;
/// How far the envelope opens the filter at 100 %, octaves.
const OPENS_OCTAVES: f64 = 4.0;

/// The octave choice's factor on the pitch heard.
pub fn octave_factor(choice: f64) -> f64 {
    2f64.powi(choice.round().clamp(0.0, 3.0) as i32 - 2)
}

/// The correction PolyBLEP subtracts at a step, `t` the phase (0 to 1) and `dt` its step.
#[inline]
fn blep(t: f64, dt: f64) -> f64 {
    if t < dt {
        let t = t / dt;
        t + t - t * t - 1.0
    } else if t > 1.0 - dt {
        let t = (t - 1.0) / dt;
        t * t + t + t + 1.0
    } else {
        0.0
    }
}

pub struct Synth {
    rate: f64,
    values: [f64; 9],
    tuner: Tuner,
    /// The pitch played, Hz, gliding to the one heard; and its pole.
    hz: f64,
    glide: f64,
    phase: f64,
    sub_phase: f64,
    /// The string's level, followed, and the note's, held by the release.
    follow: f32,
    follow_poles: (f32, f32),
    env: f32,
    release: f32,
    filter: Tpt,
    dry: Glide,
    level: Glide,
    readout: Arc<Readout>,
}

impl Default for Synth {
    fn default() -> Self {
        let values: [f64; 9] = std::array::from_fn(|i| PARAMS[i].default);
        let mut s = Self {
            rate: 48_000.0,
            values,
            tuner: Tuner::default(),
            hz: 0.0,
            glide: 0.0,
            phase: 0.0,
            sub_phase: 0.0,
            follow: 0.0,
            follow_poles: (0.0, 0.0),
            env: 0.0,
            release: 0.0,
            filter: Tpt::default(),
            dry: Glide::new(0.0),
            level: Glide::new(1.0),
            readout: Arc::new(Readout::new(2, 0)),
        };
        s.prepare(48_000.0, 0);
        s
    }
}

impl Synth {
    fn value(&self, id: u32) -> f64 {
        self.values[id as usize]
    }

    fn update(&mut self) {
        self.glide = pole(self.value(GLIDE).max(0.0) / 1000.0 / 3.0, self.rate) as f64;
        self.release = pole(self.value(RELEASE) / 1000.0 / 3.0, self.rate);
        self.dry.set((self.value(DRY) / 100.0) as f32);
        self.level.set(db_to_gain(self.value(LEVEL)));
    }

    #[inline]
    fn oscillator(&mut self, wave: usize, hz: f64) -> f32 {
        let dt = (hz / self.rate).min(0.5);
        let t = self.phase;
        let saw = 2.0 * t - 1.0 - blep(t, dt);
        let square = |t: f64| {
            let naive = if t < 0.5 { 1.0 } else { -1.0 };
            naive + blep(t, dt) - blep((t + 0.5).fract(), dt)
        };
        let out = match wave {
            0 => saw,
            1 => square(t),
            // A square and one an octave under it.
            _ => {
                let st = self.sub_phase;
                let sdt = 0.5 * dt;
                let sub = (if st < 0.5 { 1.0 } else { -1.0 }) + blep(st, sdt) - blep((st + 0.5).fract(), sdt);
                0.5 * square(t) + 0.7 * sub
            }
        };
        self.phase += dt;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        self.sub_phase += 0.5 * dt;
        if self.sub_phase >= 1.0 {
            self.sub_phase -= 1.0;
        }
        out as f32
    }
}

impl Fx for Synth {
    fn prepare(&mut self, rate: f64, max_block: usize) {
        self.rate = rate;
        self.tuner.prepare(rate, max_block);
        self.dry.prepare(rate);
        self.level.prepare(rate);
        self.follow_poles = (pole(0.002, rate), pole(0.05, rate));
        self.update();
        self.reset();
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let wave = self.value(WAVE).round() as usize;
        let factor = octave_factor(self.value(OCTAVE));
        let cutoff = self.value(CUTOFF);
        let opens = OPENS_OCTAVES * self.value(ENVELOPE) / 100.0;
        // Resonance 100 % is a Q of 12, just short of singing on its own.
        let k = (2.0 - 1.92 * self.value(RESONANCE) / 100.0) as f32;
        let gate = db_to_gain(GATE_DB as f64);
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            let mono = 0.5 * (*x + *y);
            self.tuner.listen(mono);
            let a = mono.abs();
            let kf = if a > self.follow { self.follow_poles.0 } else { self.follow_poles.1 };
            self.follow = flush(a + kf * (self.follow - a));
            let heard = self.tuner.heard() as f64;
            // A note starts once a pitch is heard and the string is loud enough; it ends when the
            // string falls under the gate, by the release.
            let sounding = heard > 0.0 && self.follow > gate;
            let target = if sounding { self.follow } else { 0.0 };
            self.env = if target > self.env { target } else { flush(target + self.release * (self.env - target)) };
            if heard > 0.0 {
                let to = heard * factor;
                self.hz = if self.hz <= 0.0 { to } else { to + (self.hz - to) * self.glide };
            }
            let mut out = 0.0;
            if self.env > 0.0 && self.hz > 0.0 {
                let osc = self.oscillator(wave, self.hz);
                // The envelope as a share of full level: a hard hit opens the filter the most.
                let open = (self.env.min(1.0) as f64).sqrt();
                let hz = (cutoff * 2f64.powf(opens * open)).min(18_000.0);
                let (low, _, _) = self.filter.tick(osc, hz, k, self.rate);
                // The note at the string's level, the saw's peak brought to it.
                out = low * self.env * 1.4;
            }
            let (dry, level) = (self.dry.next(), self.level.next());
            *x = level * (out + dry * *x);
            *y = level * (out + dry * *y);
        }
        let played = if self.env > gate * 0.5 { self.hz } else { 0.0 };
        self.readout.set(PLAYED_HZ, played as f32);
        self.readout.set(HEARD_HZ, self.tuner.heard());
    }

    fn reset(&mut self) {
        self.tuner.reset();
        self.hz = 0.0;
        self.phase = 0.0;
        self.sub_phase = 0.0;
        self.follow = 0.0;
        self.env = 0.0;
        self.filter = Tpt::default();
        self.dry.snap();
        self.level.snap();
        self.readout.set(PLAYED_HZ, 0.0);
        self.readout.set(HEARD_HZ, 0.0);
    }

    fn idle(&mut self) {
        self.readout.set(PLAYED_HZ, 0.0);
        self.readout.set(HEARD_HZ, 0.0);
    }

    fn tail(&self) -> f64 {
        self.value(RELEASE) / 1000.0
    }

    fn set_param(&mut self, id: u32, value: f64) {
        if let Some(v) = self.values.get_mut(id as usize) {
            *v = value;
        }
        self.update();
    }

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }
}
