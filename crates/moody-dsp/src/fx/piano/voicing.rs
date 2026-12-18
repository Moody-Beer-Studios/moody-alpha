//! Empirical response curves fitted by register. All coefficients are built
//! at initialisation. No recordings are used for synthesis or loaded at runtime.
use super::scale::curve;

/// How much of the board's peaks and dips the bass partials take on: in how fast each dies,
/// and in how loud it starts (fitted to the spread of both in the Salamander Grand's bass).
const DECAY_BUMPS: f64 = 3.;
const LEVEL_BUMPS: f64 = 1.5;

pub(super) struct Voicing {
    midi: u8,
    /// The board's modes as the bass bridge feels them at this key: (Hz, Q, weight). Empty above B2.
    board: Vec<(f64, f64, f64)>,
    f: f64,
    intrinsic: f64,
    leakage: f64,
    level: f64,
    pub body_drive: f64,
}

pub(super) struct Response {
    pub loss: f64,
    pub radiation: f64,
    pub pickup: f64,
    pub compliance: f64,
}

/// The plate's modes (the same orthotropic plate as `acoustics::Board`), weighted by their shape
/// squared where this key's string crosses the bass bridge: each key meets its own peaks and dips.
fn board_modes(midi: u8, board_mm: f64) -> Vec<(f64, f64, f64)> {
    use std::f64::consts::{PI, TAU};
    let h = board_mm * 0.001;
    let rigidity = h.powi(3) / 12.;
    let (dx, dy) = (11.2e9 * rigidity, 2.1e9 * rigidity);
    let shear = 0.73 * (dx * dy).sqrt();
    let mass = 455. * h + 1.35;
    // Along the bass bridge, A0 near the tail end, B2 towards the middle of the board.
    let t = (f64::from(midi) - 21.) / 26.;
    let (u, v) = (0.13 + 0.2 * t, 0.62 - 0.22 * t);
    let mut modes = vec![];
    for i in 1..=12 {
        for j in 1..=10 {
            let x = PI * i as f64 / 1.53;
            let y = PI * j as f64 / 1.09;
            let w2 = (dx * x.powi(4) + 2. * shear * x * x * y * y + dy * y.powi(4)) / mass;
            let hz = (w2.sqrt() / TAU).hypot(73.);
            if hz > 2400. {
                continue;
            }
            let shape = (PI * i as f64 * u).sin() * (PI * j as f64 * v).sin();
            modes.push((hz, 14. + 6. * (x + y).cos(), shape * shape));
        }
    }
    modes
}

impl Voicing {
    /// The bridge's conductance at `freq` against its average over an octave around it: above one
    /// a partial meets a mode of the board, radiates more and dies sooner. One elsewhere.
    fn bumps(&self, freq: f64) -> f64 {
        if self.board.is_empty() || freq > 1600. {
            return 1.;
        }
        let g = |f: f64| {
            self.board
                .iter()
                .map(|&(hz, q, w)| {
                    let r = f / hz;
                    // Re of j r / (1 - r^2 + j r / q).
                    let (re, im) = (1. - r * r, r / q);
                    w * r * im / (re * re + im * im)
                })
                .sum::<f64>()
                .max(1e-12)
        };
        let mean = ((-6..=6).map(|k| g(freq * 2f64.powf(f64::from(k) / 12.)).ln()).sum::<f64>() / 13.).exp();
        let ratio = (g(freq) / mean).clamp(0.1, 10.);
        // Fade out above 1.2 kHz, where the partials meet many modes at once.
        let fade = ((1600. - freq) / 400.).clamp(0., 1.);
        ratio.powf(fade)
    }

    pub fn new(midi: u8, f: f64, board_mm: f64) -> Self {
        let lin = |data: &[(u8, f64)]| curve(midi, data);
        let leakage = lin(&[
            (21, 0.12),
            (33, 0.20),
            (39, 0.36),
            (48, 0.46),
            (54, 0.57),
            (60, 1.33),
            (68, 1.57),
            (73, 1.65),
            (84, 1.47),
            (96, 1.26),
            (108, 2.3),
        ]);
        let intrinsic = lin(&[(21, 0.13), (36, 0.19), (48, 0.22), (60, 0.14), (69, 0.12), (84, 0.25), (96, 0.38), (108, 0.85)]);
        let level = lin(&[
            (21, 0.56),
            (32, 0.76),
            (41, 0.98),
            (48, 0.86),
            (60, 0.86),
            (72, 1.18),
            (78, 1.03),
            (86, 0.82),
            (96, 0.72),
            (108, 0.62),
        ]);

        Self {
            midi,
            board: if midi < 48 { board_modes(midi, board_mm) } else { vec![] },
            f,
            intrinsic,
            leakage,
            level,
            body_drive: lin(&[(21, 0.0015), (48, 0.0043), (60, 0.008), (72, 0.0085), (84, 0.013), (96, 0.016), (108, 0.013)]),
        }
    }

    pub fn partial(&self, n: usize, freq: f64) -> Response {
        let Self { midi, f, level, intrinsic, leakage, .. } = *self;
        let lin = |data: &[(u8, f64)]| curve(midi, data);
        let khz = freq * 0.001;
        let loss = intrinsic + 0.075 * khz + 0.038 * khz.powi(2) + 0.05 * ((n as f64).sqrt() - 1.);
        let mobility = 1. + 0.16 * (freq * 0.036).sin();
        let bumps = self.bumps(freq);
        let radiation = (leakage + 0.21 * khz + 0.018 * khz.powi(2)) * mobility * bumps.powf(DECAY_BUMPS).clamp(0.2, 5.);
        // Keep spectral balance independent of the overall speed of radiation.
        let nominal = (0.27 + 0.43 * khz + 0.085 * khz.powi(2)) * mobility * bumps.powf(LEVEL_BUMPS);
        let treble = (f / 440.).powf(0.82).clamp(1., 5.8);
        let low_mode = 1. + 0.7 / (n as f64).powi(2) / (1. + (f / 300.).powi(4));
        let highpass = (1. + (60. / freq).powi(6)).sqrt().recip();
        let rolloff = 1.
            / (1.
                + (freq / lin(&[(21, 3760.), (42, 3650.), (55, 2760.), (69, 2460.), (80, 2200.), (96, 2450.), (108, 4200.)]))
                    .powi(8))
            .sqrt();
        let bass = 1. / (1. + (freq / 565.).powi(4)).sqrt();
        let rolloff = rolloff * (1. + lin(&[(21, 0.78), (32, 0.72), (40, 0.), (108, 0.)]) * (bass - 1.));
        let color = if n == 1 {
            lin(&[(21, 1.), (48, 1.), (54, 0.89), (60, 2.12), (68, 1.40), (75, 1.), (108, 1.)])
        } else if n == 2 {
            lin(&[(21, 1.), (54, 1.), (60, 0.64), (65, 0.96), (68, 0.88), (72, 0.36), (80, 0.42), (96, 0.6), (108, 1.)])
        } else {
            lin(&[
                (21, 0.9),
                (38, 1.),
                (48, 1.18),
                (56, 1.74),
                (60, 0.94),
                (64, 1.56),
                (67, 1.44),
                (72, 0.6),
                (80, 0.50),
                (108, 1.),
            ])
        };
        let body = 1.
            + lin(&[(21, 0.), (43, 0.), (53, 0.82), (61, 1.48), (67, 1.05), (72, 0.), (108, 0.)])
                * (-((freq - 1430.) / 620.).powi(2)).exp();
        let compliance = (((freq - f).max(0.) / 930.).min(1.)).sqrt()
            * lin(&[(21, 0.22), (35, 0.4), (46, 0.87), (60, 1.), (72, 1.0), (86, 0.52), (108, 0.12)]);
        let presence = 1.
            + 0.7
                * (-((freq - 2250.) / 550.).powi(2)).exp()
                * lin(&[(21, 0.), (36, 0.54), (60, 1.), (70, 0.53), (76, 0.), (108, 0.)]);
        // Keep the low-order upper-register partials present as the note decays.
        let treble_support = if n == 1 { 1. } else { lin(&[(21, 1.), (66, 1.), (72, 1.37), (82, 1.94), (94, 2.), (108, 1.)]) };
        let pickup = treble_support
            * presence
            * (0.72 * compliance).exp()
            * body
            * treble
            * low_mode
            * level
            * color
            * highpass
            * rolloff
            * (nominal / radiation).sqrt();
        Response { loss, radiation, pickup, compliance }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_bass_key_meets_the_boards_peaks_and_dips_its_own_way() {
        let a0 = Voicing::new(21, 27.5, 8.5);
        let bumps: Vec<f64> = (1..=15).map(|n| a0.bumps(27.5 * n as f64)).collect();
        let (lo, hi) = bumps.iter().fold((f64::MAX, 0f64), |(l, h), &b| (l.min(b), h.max(b)));
        assert!(lo < 0.8 && hi > 1.5, "A0 meets peaks and dips: {bumps:?}");
        let d1 = Voicing::new(27, 38.9, 8.5);
        assert!((1..=15).any(|n| (d1.bumps(38.9 * n as f64) - a0.bumps(38.9 * n as f64)).abs() > 0.2));
        // Above the bass bridge, and high up, nothing changes.
        assert_eq!(Voicing::new(48, 130.8, 8.5).bumps(261.6), 1.);
        assert_eq!(a0.bumps(2000.), 1.);
    }
}
