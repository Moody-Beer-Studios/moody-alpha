//! Scale design, in SI units. Anchor points describe a hypothetical large grand.
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug)]
pub struct Scale {
    pub midi: u8,
    pub wires: usize,
    pub damper: bool,
    pub fundamental_hz: f64,
    pub length_m: f64,
    pub core_m: f64,
    pub kg_per_m: f64,
    pub tension_n: f64,
    pub inharmonicity: f64,
    pub hammer_kg: f64,
    pub strike_fraction: f64,
    pub felt_exponent: f64,
    /// Force per contacted string at half a millimetre of compression.
    pub felt_n: f64,
}

pub(crate) fn curve(k: u8, points: &[(u8, f64)]) -> f64 {
    for w in points.windows(2) {
        let [(a, y), (b, z)] = [w[0], w[1]];
        if k <= b {
            return y + (z - y) * f64::from(k - a) / f64::from(b - a);
        }
    }
    points.last().unwrap().1
}

impl Scale {
    pub fn grand(k: u8, a4: f64) -> Option<Self> {
        if !(21..=108).contains(&k) || !(400.0..=480.0).contains(&a4) {
            return None;
        }
        let wires = match k {
            21..=30 => 1,
            31..=47 => 2,
            _ => 3,
        };
        let cents =
            curve(k, &[(21, -28.), (36, -12.), (48, -5.), (60, -1.7), (69, 0.), (81, 3.8), (93, 11.), (105, 29.), (108, 39.)]);
        let fundamental_hz = a4 * 2f64.powf((f64::from(k) - 69. + cents / 100.) / 12.);
        let core_m = 0.001
            * curve(
                k,
                &[
                    (21, 1.58),
                    (30, 1.37),
                    (31, 1.24),
                    (47, 1.00),
                    (48, 1.09),
                    (60, 1.00),
                    (72, 0.94),
                    (84, 0.87),
                    (96, 0.82),
                    (108, 0.775),
                ],
            );
        let outer_m = if k >= 48 {
            core_m
        } else {
            0.001 * curve(k, &[(21, 4.76), (26, 3.82), (30, 3.30), (31, 2.77), (36, 2.25), (42, 1.80), (47, 1.42)])
        };
        // Helical round copper winding, allowing for voids and bare ends.
        let kg_per_m = PI / 4. * (7850. * core_m.powi(2) + 8960. * 0.765 * (outer_m.powi(2) - core_m.powi(2)));
        let length_m = if k < 48 {
            curve(k, &[(21, 2.03), (26, 1.95), (30, 1.86), (31, 1.83), (36, 1.68), (42, 1.49), (47, 1.39)])
        } else {
            // fitted lengths interpolated logarithmically
            let anchors = [(48, 1.245_f64), (60, 0.682), (72, 0.365), (84, 0.193), (96, 0.102), (108, 0.052)];
            curve(k, &anchors.map(|(n, l)| (n, l.ln()))).exp()
        };
        // The core alone left the wound strings 2-3 times too harmonic against the Salamander
        // Grand (issue #276), while the plain ones matched: the winding stiffens them too.
        let winding = if k < 48 { curve(k, &[(21, 2.7), (30, 2.2), (36, 2.0), (47, 2.05)]) } else { 1. };
        let ei = winding * 2.05e11 * PI * core_m.powi(4) / 64.;
        let flex = PI.powi(2) * ei / length_m.powi(2);
        // Solve the stiff-string fundamental for tension, including bending.
        let tension_n = kg_per_m * (2. * fundamental_hz * length_m).powi(2) - flex;
        Some(Self {
            midi: k,
            wires,
            damper: k < 90,
            fundamental_hz,
            length_m,
            core_m,
            kg_per_m,
            tension_n,
            inharmonicity: flex / tension_n,
            hammer_kg: 0.001 * curve(k, &[(21, 11.8), (36, 10.6), (60, 6.4), (84, 3.8), (108, 2.8)]),
            strike_fraction: curve(
                k,
                &[(21, 0.127), (48, 0.119), (60, 0.126), (72, 0.120), (84, 0.105), (96, 0.091), (108, 0.084)],
            ),
            felt_exponent: curve(k, &[(21, 2.2), (48, 2.4), (72, 2.65), (108, 3.1)]),
            felt_n: curve(k, &[(21, 18.), (36, 20.), (48, 21.), (60, 62.), (72, 149.), (84, 380.), (96, 985.), (108, 2250.)]),
        })
    }

    pub fn partial_hz(&self, n: usize) -> f64 {
        let n = n as f64;
        n * self.fundamental_hz * ((1. + self.inharmonicity * n * n) / (1. + self.inharmonicity)).sqrt()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wound_strings_are_as_inharmonic_as_a_recorded_grand_and_meet_the_plain_ones() {
        let b = |k| Scale::grand(k, 440.).unwrap().inharmonicity;
        // Salamander Grand V3, fitted over partials 1-20: A0 2.7e-4, A2 8.2e-5 (issue #276).
        assert!((2.3e-4..3.2e-4).contains(&b(21)), "A0 {}", b(21));
        assert!((6.5e-5..1.0e-4).contains(&b(45)), "A2 {}", b(45));
        let step = b(48) / b(47);
        assert!((0.6..1.8).contains(&step), "B2 to C3 {step}");
    }
}
