//! Gain, width, mono and polarity per channel (DESIGN §11).

use super::{Fx, Glide, ParamDesc, Unit};
use crate::db_to_gain;

pub const GAIN: u32 = 0;
pub const WIDTH: u32 = 1;
pub const MONO: u32 = 2;
pub const PHASE_LEFT: u32 = 3;
pub const PHASE_RIGHT: u32 = 4;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(GAIN, "gain", "Gain", -60.0, 24.0, 0.0, Unit::Db),
    ParamDesc::new(WIDTH, "width", "Width", 0.0, 200.0, 100.0, Unit::Percent),
    ParamDesc::new(MONO, "mono", "Mono", 0.0, 1.0, 0.0, Unit::Toggle),
    ParamDesc::new(PHASE_LEFT, "phase_left", "Invert left", 0.0, 1.0, 0.0, Unit::Toggle),
    ParamDesc::new(PHASE_RIGHT, "phase_right", "Invert right", 0.0, 1.0, 0.0, Unit::Toggle),
];

/// Polarity first, then width (mid and side, where mono is width 0), then gain. Gain
/// and width glide; mono and polarity switch at once.
pub struct Utility {
    gain: Glide,
    width: Glide,
    mono: bool,
    flip: [bool; 2],
}

impl Default for Utility {
    fn default() -> Self {
        Self { gain: Glide::new(1.0), width: Glide::new(1.0), mono: false, flip: [false; 2] }
    }
}

impl Fx for Utility {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.gain.prepare(rate);
        self.width.prepare(rate);
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let sign = |flip: bool| if flip { -1.0 } else { 1.0 };
        let (sl, sr) = (sign(self.flip[0]), sign(self.flip[1]));
        let unit = self.gain.still() && self.width.still() && self.gain.now == 1.0 && self.width.now == 1.0;
        if unit && !self.mono {
            if sl < 0.0 {
                l.iter_mut().for_each(|x| *x = -*x);
            }
            if sr < 0.0 {
                r.iter_mut().for_each(|x| *x = -*x);
            }
            return;
        }
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            let (a, b) = (sl * *x, sr * *y);
            let (gain, width) = (self.gain.next(), self.width.next());
            let width = if self.mono { 0.0 } else { width };
            let (mid, side) = (0.5 * (a + b), 0.5 * (a - b) * width);
            *x = gain * (mid + side);
            *y = gain * (mid - side);
        }
    }

    fn reset(&mut self) {
        self.gain.snap();
        self.width.snap();
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            GAIN => self.gain.set(db_to_gain(value)),
            WIDTH => self.width.set((value / 100.0).max(0.0) as f32),
            MONO => self.mono = value >= 0.5,
            PHASE_LEFT => self.flip[0] = value >= 0.5,
            PHASE_RIGHT => self.flip[1] = value >= 0.5,
            _ => {}
        }
    }
}
