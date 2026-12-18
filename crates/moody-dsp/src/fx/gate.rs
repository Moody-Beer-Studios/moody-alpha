//! A noise gate, stereo-linked. The key (the louder channel, through an optional high-pass
//! and low-pass) is followed by a peak envelope; the gate opens when it rises over the
//! threshold and closes when it falls under the threshold less the hysteresis and the hold
//! has run out, so that a note dying on the threshold does not chatter. The gain moves
//! between 1 and the range's by one-pole smoothing in dB, attack opening and release
//! closing, so that a closing gate fades as a decay would.

use super::svf::{Coefs, FilterKind, Svf};
use super::{Fx, ParamDesc, Readout, Unit, level_db, pole};
use std::sync::Arc;

pub const THRESHOLD: u32 = 0;
pub const HYSTERESIS: u32 = 1;
pub const RANGE: u32 = 2;
pub const ATTACK: u32 = 3;
pub const HOLD: u32 = 4;
pub const RELEASE: u32 = 5;
pub const KEY_HP: u32 = 6;
pub const KEY_LP: u32 = 7;

/// The key's filters are off at these ends.
pub const HP_OFF_HZ: f64 = 20.0;
pub const LP_OFF_HZ: f64 = 20_000.0;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(THRESHOLD, "threshold", "Threshold", -80.0, 0.0, -40.0, Unit::Db),
    ParamDesc::new(HYSTERESIS, "hysteresis", "Hysteresis", 0.0, 12.0, 4.0, Unit::Db),
    ParamDesc::new(RANGE, "range", "Range", -80.0, 0.0, -80.0, Unit::Db),
    ParamDesc::new(ATTACK, "attack", "Attack", 0.05, 50.0, 0.5, Unit::Ms),
    ParamDesc::new(HOLD, "hold", "Hold", 1.0, 500.0, 30.0, Unit::Ms),
    ParamDesc::new(RELEASE, "release", "Release", 5.0, 2000.0, 120.0, Unit::Ms),
    ParamDesc::new(KEY_HP, "key_hp", "Key high-pass", HP_OFF_HZ, 4000.0, HP_OFF_HZ, Unit::Hz),
    ParamDesc::new(KEY_LP, "key_lp", "Key low-pass", 200.0, LP_OFF_HZ, LP_OFF_HZ, Unit::Hz),
];

/// The readout's values: the gain now (dB, 0 or below), the key's level (dB), and whether
/// it is open (1) or closed (0).
pub const GAIN: usize = 0;
pub const LEVEL: usize = 1;
pub const OPEN: usize = 2;
/// The history in the readout's ring: pairs of the key's loudest level (dB) and the
/// gain's lowest (dB) over a stretch of `HISTORY_SECS`, oldest first.
pub const HISTORY_SECS: f64 = 0.025;
/// Pairs the ring holds: 3 s and some.
pub const HISTORY: usize = 128;
/// The envelope's release, so that the key's level is a level rather than a waveform.
const ENVELOPE_SECS: f64 = 0.01;

pub struct Gate {
    rate: f64,
    threshold: f32,
    hysteresis: f32,
    range: f32,
    attack_ms: f64,
    hold_ms: f64,
    release_ms: f64,
    hp_hz: f64,
    lp_hz: f64,
    attack: f32,
    release: f32,
    fall: f32,
    hold_frames: u32,
    hp: Coefs,
    lp: Coefs,
    key: [Svf; 4],
    envelope: f32,
    open: bool,
    held: u32,
    /// The gain now, in dB.
    gain_db: f32,
    /// The stretch of history being gathered: frames in it, loudest key, lowest gain.
    gathered: u32,
    loudest: f32,
    lowest: f32,
    readout: Arc<Readout>,
}

impl Default for Gate {
    fn default() -> Self {
        let value = |id: u32| PARAMS[id as usize].default;
        let mut g = Self {
            rate: 48_000.0,
            threshold: value(THRESHOLD) as f32,
            hysteresis: value(HYSTERESIS) as f32,
            range: value(RANGE) as f32,
            attack_ms: value(ATTACK),
            hold_ms: value(HOLD),
            release_ms: value(RELEASE),
            hp_hz: HP_OFF_HZ,
            lp_hz: LP_OFF_HZ,
            attack: 0.0,
            release: 0.0,
            fall: 0.0,
            hold_frames: 0,
            hp: Coefs::THROUGH,
            lp: Coefs::THROUGH,
            key: [Svf::default(); 4],
            envelope: 0.0,
            open: false,
            held: 0,
            gain_db: value(RANGE) as f32,
            gathered: 0,
            loudest: -200.0,
            lowest: 0.0,
            readout: Arc::new(Readout::new(3, 2 * HISTORY)),
        };
        g.prepare(48_000.0, 0);
        g
    }
}

impl Gate {
    fn update(&mut self) {
        self.attack = pole(self.attack_ms / 1000.0, self.rate);
        self.release = pole(self.release_ms / 1000.0, self.rate);
        self.fall = pole(ENVELOPE_SECS, self.rate);
        self.hold_frames = (self.hold_ms / 1000.0 * self.rate) as u32;
        let q = std::f64::consts::FRAC_1_SQRT_2;
        self.hp = if self.hp_hz > HP_OFF_HZ + 0.5 {
            Coefs::new(FilterKind::Highpass, self.hp_hz, q, 0.0, self.rate)
        } else {
            Coefs::THROUGH
        };
        self.lp = if self.lp_hz < LP_OFF_HZ - 0.5 {
            Coefs::new(FilterKind::Lowpass, self.lp_hz, q, 0.0, self.rate)
        } else {
            Coefs::THROUGH
        };
    }

    fn history_frames(&self) -> u32 {
        ((HISTORY_SECS * self.rate) as u32).max(1)
    }
}

impl Fx for Gate {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        self.update();
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let filtered = (self.hp != Coefs::THROUGH, self.lp != Coefs::THROUGH);
        let (open_at, close_at) = (self.threshold, self.threshold - self.hysteresis);
        let stretch = self.history_frames();
        let mut level = -200.0f32;
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            let (mut a, mut b) = (*x, *y);
            if filtered.0 {
                a = self.key[0].tick(&self.hp, a);
                b = self.key[1].tick(&self.hp, b);
            }
            if filtered.1 {
                a = self.key[2].tick(&self.lp, a);
                b = self.key[3].tick(&self.lp, b);
            }
            // A peak envelope: up at once, down over `ENVELOPE_SECS`.
            let peak = a.abs().max(b.abs());
            self.envelope = if peak > self.envelope { peak } else { super::flush(self.fall * self.envelope) };
            level = level_db(self.envelope);
            if level >= open_at {
                self.open = true;
                self.held = self.hold_frames;
            } else if self.open && level < close_at {
                if self.held > 0 {
                    self.held -= 1;
                } else {
                    self.open = false;
                }
            } else if self.open {
                self.held = self.hold_frames;
            }
            let (target, k) = if self.open { (0.0, self.attack) } else { (self.range, self.release) };
            self.gain_db = k * self.gain_db + (1.0 - k) * target;
            // Within half a dB of closed is closed: at −80 that is silence, not −79.9.
            if !self.open && self.gain_db < self.range + 0.5 {
                self.gain_db = self.range;
            }
            let gain = if self.gain_db <= -79.5 { 0.0 } else { 10f32.powf(self.gain_db / 20.0) };
            *x *= gain;
            *y *= gain;
            self.loudest = self.loudest.max(level);
            self.lowest = self.lowest.min(self.gain_db);
            self.gathered += 1;
            if self.gathered >= stretch {
                self.readout.push([self.loudest, self.lowest].into_iter());
                self.gathered = 0;
                self.loudest = -200.0;
                self.lowest = 0.0;
            }
        }
        self.readout.set(GAIN, self.gain_db.min(0.0));
        self.readout.set(LEVEL, level);
        self.readout.set(OPEN, if self.open { 1.0 } else { 0.0 });
    }

    fn reset(&mut self) {
        self.key = [Svf::default(); 4];
        self.envelope = 0.0;
        self.open = false;
        self.held = 0;
        self.gain_db = self.range;
    }

    fn idle(&mut self) {
        self.readout.set(LEVEL, -200.0);
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            THRESHOLD => self.threshold = value.clamp(-100.0, 0.0) as f32,
            HYSTERESIS => self.hysteresis = value.max(0.0) as f32,
            RANGE => self.range = value.clamp(-80.0, 0.0) as f32,
            ATTACK => self.attack_ms = value.max(0.0),
            HOLD => self.hold_ms = value.max(0.0),
            RELEASE => self.release_ms = value.max(0.0),
            KEY_HP => self.hp_hz = value,
            KEY_LP => self.lp_hz = value,
            _ => return,
        }
        self.update();
    }

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }
}
