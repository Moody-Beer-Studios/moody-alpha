//! The click sounds (M-4), synthesised at the engine rate when a plan is compiled: a few
//! milliseconds each, so a click region costs nothing like a rendered buffer would.

use moody_model::ClickSound;
use std::f64::consts::TAU;

/// How long every click sound lasts, seconds.
const LEN: f64 = 0.03;

/// How much higher an accent sounds that has no pitch of its own.
const ACCENT: f64 = 1.5;

/// One click as it sounds: its sound, pitch and whether it is an accent, which is louder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Voice {
    pub sound: ClickSound,
    pub accent: bool,
    /// Semitones from the sound's own pitch; None as the accent has it.
    pub pitch: Option<i8>,
}

/// How long every click lasts at `rate`, seconds: whole samples of it.
pub(crate) fn secs(rate: f64) -> f64 {
    (LEN * rate).round() / rate
}

/// The samples of a click.
pub(crate) fn synth(Voice { sound, accent, pitch }: Voice, rate: f64) -> Vec<f32> {
    let peak = if accent { 0.8 } else { 0.55 };
    let pitch = match pitch {
        Some(semitones) => (semitones as f64 / 12.0).exp2(),
        None if accent => ACCENT,
        None => 1.0,
    };
    let frames = (LEN * rate).round() as usize;
    // A fixed noise sequence, so every render of the rim is the same.
    let mut noise = 0x2545_f491_u32;
    let mut white = move || {
        noise ^= noise << 13;
        noise ^= noise >> 17;
        noise ^= noise << 5;
        noise as f64 / u32::MAX as f64 * 2.0 - 1.0
    };
    let mut out: Vec<f64> = (0..frames)
        .map(|i| {
            let t = i as f64 / rate;
            let decay = |tau: f64| (-t / tau).exp();
            let sine = |hz: f64| (TAU * hz * pitch * t).sin();
            match sound {
                ClickSound::Beep => sine(1000.0) * decay(0.006),
                ClickSound::Block => (sine(800.0) + 0.4 * sine(2150.0)) * decay(0.008),
                ClickSound::Rim => 0.7 * white() * decay(0.002) + 0.5 * sine(1700.0) * decay(0.006),
            }
        })
        .collect();
    // A short rise and a fall to zero over the last fifth: no step at either end.
    let rise = (0.0005 * rate).max(1.0);
    let fall = frames as f64 * 0.2;
    for (i, x) in out.iter_mut().enumerate() {
        *x *= (i as f64 / rise).min(1.0) * ((frames - i) as f64 / fall).min(1.0);
    }
    let max = out.iter().fold(0.0f64, |m, x| m.max(x.abs())).max(1e-9);
    out.iter().map(|x| (x / max * peak) as f32).collect()
}
