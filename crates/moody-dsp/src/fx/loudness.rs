//! A loudness meter (EBU R 128): the sound passes untouched, and what passes is measured
//! by `crate::loudness`, the readings left in the readout every 100 ms.
//!
//! When it starts again: every reset of the graph, which is every start of the transport
//! and every seek, clears it, as it clears every other processor's state; so does the
//! window's Reset. The integrated loudness and range are therefore of what was played
//! since the last start, seek or Reset, and an edit while playing does not disturb them.

use super::{Fx, ParamDesc, Readout};
use crate::loudness::{Loudness, NONE};
use std::sync::Arc;

pub const PARAMS: &[ParamDesc] = &[];

/// The readout's values. A reading that does not exist yet is minus infinity.
pub const MOMENTARY: usize = 0;
pub const SHORT_TERM: usize = 1;
pub const INTEGRATED: usize = 2;
pub const RANGE: usize = 3;
pub const TRUE_PEAK: usize = 4;
const VALUES: usize = 5;

pub struct LoudnessMeter {
    meter: Loudness,
    readout: Arc<Readout>,
    resets: u32,
}

impl Default for LoudnessMeter {
    fn default() -> Self {
        let meter = Self { meter: Loudness::new(48_000.0), readout: Arc::new(Readout::new(VALUES, 0)), resets: 0 };
        meter.show();
        meter
    }
}

impl LoudnessMeter {
    fn show(&self) {
        let m = &self.meter;
        for (at, value) in [
            (MOMENTARY, m.momentary()),
            (SHORT_TERM, m.short_term()),
            (INTEGRATED, m.integrated()),
            (RANGE, m.range()),
            (TRUE_PEAK, m.true_peak()),
        ] {
            self.readout.set(at, value as f32);
        }
    }

    fn reset_if_asked(&mut self) {
        if self.readout.reset_requested(&mut self.resets) {
            self.meter.clear();
            self.show();
        }
    }
}

impl Fx for LoudnessMeter {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        if rate != self.meter.rate() {
            self.meter = Loudness::new(rate);
        }
        self.show();
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        self.reset_if_asked();
        if self.meter.add(l, r) {
            self.show();
        }
    }

    fn idle(&mut self) {
        self.reset_if_asked();
    }

    fn only_measures(&self) -> bool {
        true
    }

    fn reset(&mut self) {
        self.meter.clear();
        self.show();
    }

    fn set_param(&mut self, _id: u32, _value: f64) {}

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }
}

/// Whether a reading is there: not minus infinity.
pub fn measured(value: f32) -> bool {
    value > NONE as f32
}
