//! A spectrum analyser: the sound passes untouched, and what passes is left in the
//! readout's ring for the window, which makes the spectrum (`crate::spectrum`). Its
//! parameters are the picture's (slope, averaging, peak hold): kept in the document, so
//! they are saved and undone as any other, and the audio thread ignores them.

use super::{Fx, ParamDesc, Readout, Unit};
use std::sync::Arc;

pub const SLOPE: u32 = 0;
pub const AVERAGING: u32 = 1;
pub const PEAK_HOLD: u32 = 2;

pub const AVERAGES: &[&str] = &["Off", "Fast", "Medium", "Slow"];

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(SLOPE, "slope", "Slope", 0.0, 6.0, 4.5, Unit::DbPerOctave),
    ParamDesc::new(AVERAGING, "averaging", "Averaging", 0.0, 3.0, 2.0, Unit::Choice(AVERAGES)),
    ParamDesc::new(PEAK_HOLD, "peak_hold", "Peak hold", 0.0, 1.0, 1.0, Unit::Toggle),
];

/// The time constant of each averaging, seconds.
pub fn average_secs(choice: f64) -> f64 {
    [0.0, 0.08, 0.3, 1.0][(choice.round().max(0.0) as usize).min(3)]
}

/// The readout's value: the rate of the ring's samples.
pub const RATE: usize = 0;
const RING: usize = 16_384;

pub struct Analyser {
    readout: Arc<Readout>,
}

impl Default for Analyser {
    fn default() -> Self {
        let readout = Arc::new(Readout::new(1, RING));
        readout.set(RATE, 48_000.0);
        Self { readout }
    }
}

impl Fx for Analyser {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.readout.set(RATE, rate as f32);
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        self.readout.push(l.iter().zip(r.iter()).map(|(a, b)| 0.5 * (a + b)));
    }

    fn only_measures(&self) -> bool {
        true
    }

    fn reset(&mut self) {}

    fn set_param(&mut self, _id: u32, _value: f64) {}

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }
}
