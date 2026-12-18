//! A shimmer: the reverb's network ([`Space`]) whose wet sound is fed back into it shifted
//! up in pitch, so each pass round comes back a step higher, later and quieter: a tail
//! that climbs. The shift is outside the network, not in its lines: inside, the pitch
//! would climb with every echo, tens of times a second.
//!
//! The pitch shifter is the delay-line one (two taps sweeping through a short line, each
//! faded by a sin² window so their sum is always whole), as in Dattorro, "Effect Design
//! Part 2: Delay-Line Modulation and Chorus" (J. AES 45/10, 1997). It smears transients,
//! which a tail does not mind. The feedback is scaled by how much the network keeps (its
//! decay over its lines' length) so that the loop never gains, a high-pass (a shift leaves
//! DC where it is, and the network keeps DC for its whole decay, so DC alone would build
//! up), and a soft clip, so that nothing set or automated can run away.

use super::reverb::{Line, Space, default_of};
use super::svf::{Coefs, FilterKind, Svf};
use super::{Fx, Glide, ParamDesc, Unit};

pub const SIZE: u32 = 0;
pub const DECAY: u32 = 1;
pub const DAMPING: u32 = 2;
pub const PITCH: u32 = 3;
pub const SHIMMER: u32 = 4;
pub const MODULATION: u32 = 5;
pub const LOW_CUT: u32 = 6;
pub const HIGH_CUT: u32 = 7;
pub const WIDTH: u32 = 8;
pub const MIX: u32 = 9;
pub const FREEZE: u32 = 10;

/// The steps it shifts by, semitones, as the pitch row offers them.
pub const STEPS: [f64; 6] = [-12.0, 5.0, 7.0, 12.0, 19.0, 24.0];
const STEP_NAMES: &[&str] = &["−12 st", "+5 st", "+7 st", "+12 st", "+19 st", "+24 st"];

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(SIZE, "size", "Size", 0.0, 100.0, 80.0, Unit::Percent),
    ParamDesc::new(DECAY, "decay", "Decay", 0.5, 30.0, 6.0, Unit::Seconds),
    ParamDesc::new(DAMPING, "damping", "Damping", 0.0, 100.0, 30.0, Unit::Percent),
    ParamDesc::new(PITCH, "pitch", "Pitch", 0.0, 5.0, 3.0, Unit::Choice(STEP_NAMES)),
    ParamDesc::new(SHIMMER, "shimmer", "Shimmer", 0.0, 100.0, 45.0, Unit::Percent),
    ParamDesc::new(MODULATION, "modulation", "Modulation", 0.0, 100.0, 40.0, Unit::Percent),
    ParamDesc::new(LOW_CUT, "low_cut", "Low cut", 20.0, 1000.0, 200.0, Unit::Hz),
    ParamDesc::new(HIGH_CUT, "high_cut", "High cut", 1000.0, 20_000.0, 9000.0, Unit::Hz),
    ParamDesc::new(WIDTH, "width", "Width", 0.0, 100.0, 100.0, Unit::Percent),
    ParamDesc::new(MIX, "mix", "Mix", 0.0, 100.0, 35.0, Unit::Percent),
    ParamDesc::new(FREEZE, "freeze", "Freeze", 0.0, 1.0, 0.0, Unit::Toggle),
];

/// The shift of the pitch row's `value`, as a ratio of frequencies.
pub fn ratio(value: f64) -> f64 {
    let step = STEPS[(value.round().max(0.0) as usize).min(STEPS.len() - 1)];
    2f64.powf(step / 12.0)
}

/// The shifter's window, seconds: long enough to keep a low note whole, short enough not
/// to be heard as an echo.
const WINDOW_SECS: f64 = 0.06;
/// A little pre-delay, so the first shifted pass does not land on the sound.
const PREDELAY_MS: f64 = 20.0;
/// The lines' mean length at size 100 %, seconds (the network's own), for the loss.
const MEAN_LINE_SECS: f64 = 0.0477;
/// The network gives out at most about this much power for what goes in, over what one
/// pass keeps (1 − g²): measured on noise, from 2 to 30 s of decay (it gives out less than
/// that the longer the decay).
const SPACE_GAIN: f64 = 0.15;
/// Shimmer 100 % is a loop that keeps this much of the power each time round.
const MOST_LOOP: f64 = 0.85;
/// What the loop keeps from below, Hz.
const LOOP_LOW_CUT: f64 = 60.0;

/// A pitch shifter of two taps sweeping through a line (the Pitch delay's too).
pub(crate) struct Shifter {
    line: Line,
    window: f64,
    phase: f64,
}

impl Shifter {
    pub(crate) fn new(rate: f64) -> Self {
        let window = WINDOW_SECS * rate;
        Self { line: Line::new(window as usize + 8), window, phase: 0.0 }
    }

    pub(crate) fn tick(&mut self, x: f32, ratio: f64) -> f32 {
        self.line.write(x);
        // A tap whose delay shrinks by (ratio − 1) a sample plays `ratio` times as fast.
        self.phase = (self.phase + (ratio - 1.0) / self.window).rem_euclid(1.0);
        let other = (self.phase + 0.5).fract();
        let fade = (std::f64::consts::PI * self.phase).sin().powi(2) as f32;
        let read = |phase: f64| self.line.read(2.0 + self.window * (1.0 - phase));
        read(self.phase) * fade + read(other) * (1.0 - fade)
    }

    pub(crate) fn clear(&mut self) {
        self.line.clear();
        self.phase = 0.0;
    }

    /// How long it holds what it is given, on average, frames: its taps sweep from 2 to
    /// 2 + the window.
    pub(crate) fn mean_delay(&self) -> f64 {
        2.0 + 0.5 * self.window
    }
}

/// tanh, near enough (a Padé approximant) and far cheaper: whole at low levels, never past
/// ±1.
fn soft(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

pub struct Shimmer {
    space: Space,
    shifters: [Shifter; 2],
    ratio: f64,
    amount: f64,
    /// What comes back, after the loss is taken into account.
    feedback: Glide,
    back: (f32, f32),
    low_cut: Coefs,
    low_state: [Svf; 2],
    width: Glide,
    mix: Glide,
    rate: f64,
}

impl Default for Shimmer {
    fn default() -> Self {
        let value = |id: u32| default_of(PARAMS, id);
        let mut space = Space::new(value(SIZE), value(DECAY), value(DAMPING), PREDELAY_MS, value(LOW_CUT), value(HIGH_CUT));
        space.modulation = value(MODULATION) / 100.0;
        let mut shimmer = Self {
            space,
            shifters: [Shifter::new(48_000.0), Shifter::new(48_000.0)],
            ratio: ratio(value(PITCH)),
            amount: value(SHIMMER) / 100.0,
            feedback: Glide::new(0.0),
            back: (0.0, 0.0),
            low_cut: Coefs::THROUGH,
            low_state: Default::default(),
            width: Glide::new(1.0),
            mix: Glide::new((value(MIX) / 100.0) as f32),
            rate: 48_000.0,
        };
        shimmer.prepare(48_000.0, 0);
        shimmer
    }
}

impl Shimmer {
    /// The feedback for the shimmer row, the size and the decay: the power of one pass
    /// round the loop is the network's gain times this squared, at most `MOST_LOOP`.
    fn target_feedback(&self) -> f32 {
        let size = 0.3 + 0.7 * (self.space.size / 100.0).clamp(0.0, 1.0);
        let g = 10f64.powf(-3.0 * MEAN_LINE_SECS * size / self.space.decay.max(0.05));
        let keeps = (1.0 - g * g) / SPACE_GAIN;
        (self.amount.clamp(0.0, 1.0) * (MOST_LOOP * keeps).sqrt()) as f32
    }
}

impl Fx for Shimmer {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        self.shifters = [Shifter::new(rate), Shifter::new(rate)];
        self.low_cut = Coefs::new(FilterKind::Highpass, LOOP_LOW_CUT, std::f64::consts::FRAC_1_SQRT_2, 0.0, rate);
        self.feedback.prepare(rate);
        self.width.prepare(rate);
        self.mix.prepare(rate);
        self.space.prepare(rate);
        self.reset();
    }

    fn tail(&self) -> f64 {
        // Each pass round is quieter by the loop's gain: a full shimmer rings for longer.
        self.space.tail() * (1.0 + 2.0 * self.amount.clamp(0.0, 1.0))
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        if self.mix.still() && self.mix.now == 0.0 {
            return;
        }
        let n = l.len().min(r.len());
        for i in 0..n {
            let (dry_l, dry_r) = (l[i], r[i]);
            let (wl, wr) = self.space.tick(dry_l + self.back.0, dry_r + self.back.1);
            let feedback = self.feedback.next();
            self.back = if feedback == 0.0 {
                (0.0, 0.0)
            } else {
                let (a, b) = (self.shifters[0].tick(wl, self.ratio), self.shifters[1].tick(wr, self.ratio));
                let (a, b) = (self.low_state[0].tick(&self.low_cut, a), self.low_state[1].tick(&self.low_cut, b));
                (soft(a * feedback), soft(b * feedback))
            };
            let (width, mix) = (self.width.next(), self.mix.next());
            let (mid, side) = (0.5 * (wl + wr), 0.5 * (wl - wr) * width);
            l[i] = dry_l * (1.0 - mix) + (mid + side) * mix;
            r[i] = dry_r * (1.0 - mix) + (mid - side) * mix;
        }
    }

    fn reset(&mut self) {
        self.space.reset();
        self.shifters.iter_mut().for_each(Shifter::clear);
        self.back = (0.0, 0.0);
        self.low_state = Default::default();
        self.feedback.set(self.target_feedback());
        self.feedback.snap();
        self.width.snap();
        self.mix.snap();
    }

    fn set_param(&mut self, id: u32, value: f64) {
        let space = &mut self.space;
        match id {
            SIZE => space.size = value,
            DECAY => space.decay = value.max(0.05),
            DAMPING => space.damping = value,
            PITCH => self.ratio = ratio(value),
            SHIMMER => self.amount = value / 100.0,
            MODULATION => space.modulation = value / 100.0,
            LOW_CUT => space.set_cuts(value, space.high_cut()),
            HIGH_CUT => space.set_cuts(space.low_cut(), value),
            WIDTH => self.width.set((value / 100.0).clamp(0.0, 1.0) as f32),
            MIX => self.mix.set((value / 100.0).clamp(0.0, 1.0) as f32),
            FREEZE => space.freeze(value >= 0.5),
            _ => return,
        }
        if matches!(id, SIZE | DECAY | DAMPING) {
            self.space.update();
        }
        if matches!(id, SIZE | DECAY | SHIMMER) {
            self.feedback.set(self.target_feedback());
        }
    }
}
