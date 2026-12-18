//! A feed-forward compressor, stereo-linked, after Giannoulis, Massberg and Reiss,
//! "Digital Dynamic Range Compressor Design — A Tutorial and Analysis" (JAES 60(6), 2012):
//! the level in dB, the static curve with a quadratic soft knee (their eq. 4), and the
//! gain reduction smoothed in dB by a branching one-pole detector (their "smooth
//! branching" peak detector, eq. 17), so that attack and release are the time constants
//! of the reduction itself. The detector hears the sum's louder channel, through an
//! optional high-pass, as a peak or as an RMS over 10 ms.

use super::svf::{Coefs, FilterKind, Svf};
use super::{Fx, Glide, ParamDesc, Readout, Unit, level_db, pole};
use crate::db_to_gain;
use std::sync::Arc;

pub const THRESHOLD: u32 = 0;
pub const RATIO: u32 = 1;
pub const ATTACK: u32 = 2;
pub const RELEASE: u32 = 3;
pub const KNEE: u32 = 4;
pub const MAKEUP: u32 = 5;
pub const AUTO_MAKEUP: u32 = 6;
pub const MIX: u32 = 7;
pub const SIDECHAIN_HP: u32 = 8;
pub const DETECTION: u32 = 9;

/// The detector's high-pass is off at its lowest setting.
pub const SIDECHAIN_OFF_HZ: f64 = 20.0;
const RMS_SECS: f64 = 0.01;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(THRESHOLD, "threshold", "Threshold", -60.0, 0.0, -18.0, Unit::Db),
    ParamDesc::new(RATIO, "ratio", "Ratio", 1.0, 20.0, 4.0, Unit::Ratio),
    ParamDesc::new(ATTACK, "attack", "Attack", 0.1, 200.0, 10.0, Unit::Ms),
    ParamDesc::new(RELEASE, "release", "Release", 5.0, 2000.0, 120.0, Unit::Ms),
    ParamDesc::new(KNEE, "knee", "Knee", 0.0, 24.0, 6.0, Unit::Db),
    ParamDesc::new(MAKEUP, "makeup", "Make-up", 0.0, 24.0, 0.0, Unit::Db),
    ParamDesc::new(AUTO_MAKEUP, "auto_makeup", "Auto make-up", 0.0, 1.0, 0.0, Unit::Toggle),
    ParamDesc::new(MIX, "mix", "Mix", 0.0, 100.0, 100.0, Unit::Percent),
    ParamDesc::new(SIDECHAIN_HP, "sidechain_hp", "Detector high-pass", SIDECHAIN_OFF_HZ, 500.0, SIDECHAIN_OFF_HZ, Unit::Hz),
    ParamDesc::new(DETECTION, "detection", "Detection", 0.0, 1.0, 0.0, Unit::Choice(&["Peak", "RMS"])),
];

/// The readout's values: the gain reduction now (dB, 0 or below) and the level the
/// detector hears (dB).
pub const REDUCTION: usize = 0;
pub const INPUT: usize = 1;

/// The static curve: the output level for an input level, in dB.
pub fn curve(x: f64, threshold: f64, ratio: f64, knee: f64) -> f64 {
    let over = x - threshold;
    if 2.0 * over < -knee {
        x
    } else if 2.0 * over.abs() <= knee && knee > 0.0 {
        x + (1.0 / ratio - 1.0) * (over + knee / 2.0).powi(2) / (2.0 * knee)
    } else {
        threshold + over / ratio
    }
}

/// What auto make-up adds: half of what the curve takes off a full-scale level. All of it
/// (the paper's rule) is louder than the input for most material.
pub fn auto_makeup(threshold: f64, ratio: f64, knee: f64) -> f64 {
    -0.5 * (curve(0.0, threshold, ratio, knee) - 0.0)
}

pub struct Compressor {
    rate: f64,
    threshold: f64,
    ratio: f64,
    knee: f64,
    attack_ms: f64,
    release_ms: f64,
    makeup_db: f64,
    auto: bool,
    rms: bool,
    hp_hz: f64,
    attack: f32,
    release: f32,
    rms_pole: f32,
    makeup: Glide,
    mix: Glide,
    hp: Coefs,
    hp_state: [Svf; 2],
    /// The gain reduction in dB, as a positive number, and the RMS detector's mean square.
    reduction: f32,
    mean_square: f32,
    readout: Arc<Readout>,
}

impl Default for Compressor {
    fn default() -> Self {
        let value = |id: u32| PARAMS[id as usize].default;
        let mut c = Self {
            rate: 48_000.0,
            threshold: value(THRESHOLD),
            ratio: value(RATIO),
            knee: value(KNEE),
            attack_ms: value(ATTACK),
            release_ms: value(RELEASE),
            makeup_db: 0.0,
            auto: false,
            rms: false,
            hp_hz: SIDECHAIN_OFF_HZ,
            attack: 0.0,
            release: 0.0,
            rms_pole: 0.0,
            makeup: Glide::new(1.0),
            mix: Glide::new(1.0),
            hp: Coefs::THROUGH,
            hp_state: [Svf::default(); 2],
            reduction: 0.0,
            mean_square: 0.0,
            readout: Arc::new(Readout::new(2, 0)),
        };
        c.prepare(48_000.0, 0);
        c
    }
}

impl Compressor {
    fn makeup_gain(&self) -> f32 {
        let auto = if self.auto { auto_makeup(self.threshold, self.ratio, self.knee) } else { 0.0 };
        db_to_gain(self.makeup_db + auto)
    }

    fn update(&mut self) {
        self.attack = pole(self.attack_ms / 1000.0, self.rate);
        self.release = pole(self.release_ms / 1000.0, self.rate);
        self.rms_pole = pole(RMS_SECS, self.rate);
        self.hp = if self.hp_hz > SIDECHAIN_OFF_HZ + 0.5 {
            Coefs::new(FilterKind::Highpass, self.hp_hz, std::f64::consts::FRAC_1_SQRT_2, 0.0, self.rate)
        } else {
            Coefs::THROUGH
        };
        self.makeup.set(self.makeup_gain());
    }
}

impl Fx for Compressor {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        self.makeup.prepare(rate);
        self.mix.prepare(rate);
        self.update();
        self.makeup.snap();
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let (t, ratio, knee) = (self.threshold as f32, self.ratio as f32, self.knee as f32);
        let slope = 1.0 / ratio - 1.0;
        let filtered = self.hp != Coefs::THROUGH;
        let (mut most, mut loudest) = (0.0f32, -200.0f32);
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            let (a, b) =
                if filtered { (self.hp_state[0].tick(&self.hp, *x), self.hp_state[1].tick(&self.hp, *y)) } else { (*x, *y) };
            let level = if self.rms {
                let louder = (a * a).max(b * b);
                self.mean_square = super::flush(self.rms_pole * self.mean_square + (1.0 - self.rms_pole) * louder);
                10.0 * self.mean_square.max(1e-20).log10()
            } else {
                level_db(a.abs().max(b.abs()))
            };
            // The static curve's reduction for this level (eq. 4), as a positive number.
            let over = level - t;
            let wanted = if 2.0 * over < -knee {
                0.0
            } else if 2.0 * over.abs() <= knee && knee > 0.0 {
                -slope * (over + knee * 0.5) * (over + knee * 0.5) / (2.0 * knee)
            } else {
                -slope * over
            };
            let k = if wanted > self.reduction { self.attack } else { self.release };
            self.reduction = super::flush(k * self.reduction + (1.0 - k) * wanted);
            let (makeup, mix) = (self.makeup.next(), self.mix.next());
            let gain = if self.reduction > 0.0 { makeup * 10f32.powf(-self.reduction / 20.0) } else { makeup };
            let g = 1.0 - mix + mix * gain;
            *x *= g;
            *y *= g;
            most = most.max(self.reduction);
            loudest = loudest.max(level);
        }
        self.readout.set(REDUCTION, -most);
        self.readout.set(INPUT, loudest);
    }

    fn reset(&mut self) {
        self.hp_state = [Svf::default(); 2];
        self.reduction = 0.0;
        self.mean_square = 0.0;
        self.makeup.snap();
        self.mix.snap();
    }

    fn idle(&mut self) {
        self.readout.set(REDUCTION, 0.0);
        self.readout.set(INPUT, -200.0);
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            THRESHOLD => self.threshold = value.clamp(-100.0, 0.0),
            RATIO => self.ratio = value.max(1.0),
            ATTACK => self.attack_ms = value.max(0.0),
            RELEASE => self.release_ms = value.max(0.0),
            KNEE => self.knee = value.max(0.0),
            MAKEUP => self.makeup_db = value,
            AUTO_MAKEUP => self.auto = value >= 0.5,
            MIX => self.mix.set((value / 100.0).clamp(0.0, 1.0) as f32),
            SIDECHAIN_HP => self.hp_hz = value,
            DETECTION => self.rms = value >= 0.5,
            _ => return,
        }
        self.update();
    }

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }
}
