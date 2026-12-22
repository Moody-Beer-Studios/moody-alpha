//! Signal processing that knows nothing about projects or devices.

#![forbid(unsafe_code)]

pub mod complex;
pub mod fx;
pub mod loudness;
pub mod midi;
pub mod pitch;
pub mod resample;
pub mod spectrum;
pub mod stretch;
pub mod vocoder;

/// Decibels to a linear factor. Minus infinity is silence.
pub fn db_to_gain(db: f64) -> f32 {
    if db == f64::NEG_INFINITY { 0.0 } else { 10f64.powf(db / 20.0) as f32 }
}

/// A linear factor to decibels.
pub fn gain_to_db(gain: f32) -> f64 {
    20.0 * (gain as f64).log10()
}
