//! A wah: a resonant peak swept up and down the middle of the sound, as a foot rocks the
//! pedal. Pedal moves it by the pedal row (to automate, or to tie to a controller); Auto by
//! how hard the string is hit, the harder the higher; Note by a slow sweep on the tempo. The
//! peak is a state-variable filter's band (Zavalishin's, so that it may move every sample
//! without a click), with a little of its low-pass under it, as the pedal's own circuit has.

use super::delay::NOTES;
use super::lfo::{Lfo, shape_at};
use super::{Fx, Glide, ParamDesc, Readout, Unit, flush, pole};
use crate::midi::Transport;
use std::sync::Arc;

pub const MODE: u32 = 0;
pub const PEDAL: u32 = 1;
pub const RANGE: u32 = 2;
pub const PEAK: u32 = 3;
pub const SENSE: u32 = 4;
pub const SPEED: u32 = 5;
pub const NOTE: u32 = 6;
pub const MIX: u32 = 7;

pub const MODES: &[&str] = &["Pedal", "Auto", "Note"];
pub const RANGES: &[&str] = &["350 Hz – 2.2 kHz", "450 Hz – 1.6 kHz", "250 Hz – 3.2 kHz"];
/// Each range's ends, Hz.
pub const RANGE_HZ: [(f64, f64); 3] = [(350.0, 2200.0), (450.0, 1600.0), (250.0, 3200.0)];

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(MODE, "mode", "Mode", 0.0, 2.0, 0.0, Unit::Choice(MODES)),
    ParamDesc::new(PEDAL, "pedal", "Pedal", 0.0, 100.0, 60.0, Unit::Percent),
    ParamDesc::new(RANGE, "range", "Range", 0.0, 2.0, 0.0, Unit::Choice(RANGES)),
    ParamDesc::new(PEAK, "peak", "Peak", 1.0, 15.0, 8.0, Unit::Q),
    ParamDesc::new(SENSE, "sense", "Sense", 0.0, 100.0, 50.0, Unit::Percent),
    ParamDesc::new(SPEED, "speed", "Speed", 5.0, 1000.0, 120.0, Unit::Ms),
    ParamDesc::new(NOTE, "note", "Note", 1.0, 12.0, 9.0, Unit::Choice(NOTES)),
    ParamDesc::new(MIX, "mix", "Mix", 0.0, 100.0, 100.0, Unit::Percent),
];

/// The readout: where the peak is now, Hz.
pub const PEAK_HZ: usize = 0;

/// The peak's pitch at a place `p` (0 to 1) of the range: in octaves, as a foot moves it.
pub fn peak_hz(range: usize, p: f64) -> f64 {
    let (lo, hi) = RANGE_HZ[range.min(RANGE_HZ.len() - 1)];
    lo * (hi / lo).powf(p.clamp(0.0, 1.0))
}

/// A state-variable filter that may move every sample (the topology-preserving transform):
/// gives (low, band, high).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Tpt {
    s1: f32,
    s2: f32,
}

impl Tpt {
    /// One sample at pitch `hz` and damping `k` (1/Q) at `rate`.
    #[inline]
    pub fn tick(&mut self, x: f32, hz: f64, k: f32, rate: f64) -> (f32, f32, f32) {
        let g = (std::f64::consts::PI * hz.min(0.45 * rate) / rate).tan() as f32;
        let h = (x - (k + g) * self.s1 - self.s2) / (1.0 + g * (k + g));
        let band = g * h + self.s1;
        self.s1 = flush(g * h + band);
        let low = g * band + self.s2;
        self.s2 = flush(g * band + low);
        (low, band, h)
    }
}

pub struct Wah {
    rate: f64,
    values: [f64; 8],
    lfo: Lfo,
    filters: [Tpt; 2],
    /// Where the pedal is, 0 to 1, followed at the speed.
    place: f64,
    follow: f64,
    level: f32,
    level_poles: (f32, f32),
    mix: Glide,
    readout: Arc<Readout>,
}

impl Default for Wah {
    fn default() -> Self {
        let mut w = Self {
            rate: 48_000.0,
            values: std::array::from_fn(|i| PARAMS[i].default),
            lfo: Lfo::default(),
            filters: [Tpt::default(); 2],
            place: 0.6,
            follow: 0.0,
            level: 0.0,
            level_poles: (0.0, 0.0),
            mix: Glide::new(1.0),
            readout: Arc::new(Readout::new(1, 0)),
        };
        w.prepare(48_000.0, 0);
        w
    }
}

impl Wah {
    fn value(&self, id: u32) -> f64 {
        self.values[id as usize]
    }
}

impl Fx for Wah {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        self.lfo.prepare(rate);
        self.lfo.set_note(self.value(NOTE));
        self.mix.prepare(rate);
        self.level_poles = (pole(0.002, rate), pole(0.15, rate));
        self.follow = pole(self.value(SPEED) / 1000.0 / 3.0, rate) as f64;
        self.reset();
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let mode = self.value(MODE).round() as usize;
        let range = self.value(RANGE).round() as usize;
        let k = (1.0 / self.value(PEAK).clamp(1.0, 15.0)) as f32;
        let pedal = self.value(PEDAL) / 100.0;
        let sense = self.value(SENSE) / 100.0;
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            let a = x.abs().max(y.abs());
            let kk = if a > self.level { self.level_poles.0 } else { self.level_poles.1 };
            self.level = flush(a + kk * (self.level - a));
            let phase = self.lfo.tick();
            let target = match mode {
                // −40 dB at sense 50 % is the bottom, 40 dB over it the top.
                1 => {
                    let db = 20.0 * (self.level as f64).max(1e-6).log10();
                    let floor = -60.0 + 40.0 * (1.0 - sense);
                    ((db - floor) / 40.0).clamp(0.0, 1.0)
                }
                2 => 0.5 - 0.5 * shape_at(1, phase + 0.25),
                _ => pedal,
            };
            self.place = target + (self.place - target) * self.follow;
            let hz = peak_hz(range, self.place);
            let mix = self.mix.next();
            for (s, f) in [&mut *x, &mut *y].into_iter().zip(self.filters.iter_mut()) {
                let (low, band, _) = f.tick(*s, hz, k, self.rate);
                // The band is Q times as loud at its peak: k brings it to the sound's level, and
                // the peak sings 6 dB over it.
                let wet = 2.0 * k * band + 0.2 * low;
                *s = (1.0 - mix) * *s + mix * wet;
            }
        }
        self.readout.set(PEAK_HZ, peak_hz(range, self.place) as f32);
    }

    fn reset(&mut self) {
        self.filters = [Tpt::default(); 2];
        self.level = 0.0;
        self.place = if self.value(MODE).round() as usize == 0 { self.value(PEDAL) / 100.0 } else { 0.0 };
        self.mix.snap();
    }

    fn set_param(&mut self, id: u32, value: f64) {
        if let Some(v) = self.values.get_mut(id as usize) {
            *v = value;
        }
        match id {
            NOTE => self.lfo.set_note(value),
            SPEED => self.follow = pole(value.max(1.0) / 1000.0 / 3.0, self.rate) as f64,
            MIX => self.mix.set((value / 100.0).clamp(0.0, 1.0) as f32),
            _ => {}
        }
    }

    fn transport(&mut self, transport: &Transport) {
        self.lfo.transport(transport);
    }

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }
}
