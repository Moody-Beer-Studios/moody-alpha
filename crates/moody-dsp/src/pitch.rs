//! Pitch (D-15): finding the pitch of a monophonic sound (a voice, a bass, a lead) and
//! changing it with the length and the formants kept. Moody's own, as the stretcher is,
//! and the base of the pitch editing of a later milestone.
//!
//! Three steps, each a module, each off the audio thread but the last:
//!
//! - `detect` reads the sound into a `Track`: every few milliseconds a frequency or
//!   "unvoiced", and how sure it is. In the spirit of pYIN: the YIN difference function,
//!   several candidate periods a frame, and one path chosen through them over time.
//! - `marks` puts a mark on every period of the voiced stretches, at its main peak.
//! - `psola` plans grains from the marks and a curve of semitones over time, and plays
//!   them (TD-PSOLA). Playing is stateless, as the stretcher's is: what is heard at a
//!   frame depends on the plan and that frame only.
//!
//! They live here and not in `moody-analysis` because the shifter plays from the
//! detector's types and this crate cannot depend on that one; a cache of tracks belongs
//! there.

pub mod detect;
pub mod marks;
pub mod psola;

pub use detect::{Settings, Track, detect, detect_reporting};
pub use marks::{Voiced, marks};
pub use psola::{Grain, Grains, Input, Psola, Shifter, Taps};

use crate::resample::{Kernel, Quality};

/// The interval from `from` to `to`, both Hz, in semitones.
pub fn semitones(from: f64, to: f64) -> f64 {
    12.0 * (to / from).log2()
}

/// The whole chain at once, for a sound in memory: `x` at `rate` with its voiced
/// stretches shifted by `curve` (seconds to semitones), as long as it was.
pub fn shift(x: &[f32], rate: f64, settings: &Settings, curve: &dyn Fn(f64) -> f64) -> Vec<f32> {
    let track = detect(x, rate, settings);
    let voiced = marks(x, &track);
    let grains = Psola.plan(&Input { track: &track, voiced: &voiced, len: x.len(), curve, formant: None });
    let mut out = vec![0.0; x.len()];
    grains.play(x, &Kernel::new(rate, rate, Quality::Offline), 0, &mut out);
    out
}
