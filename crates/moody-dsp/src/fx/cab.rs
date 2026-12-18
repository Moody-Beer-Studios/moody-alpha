//! A guitar cabinet and its microphone, played from an impulse response: two of them, A and
//! B, blended (two microphones on one cab, or two cabs). Each is one of Moody's own cabs,
//! made from a chain of filters when it is prepared, or the slot's file (its first channel:
//! what a cab IR pack holds). Both sides of the sound go through the same response.
//!
//! Without latency, as the Convolution: the first `HEAD` samples of a response are a
//! direct convolution, the rest one uniformly partitioned in the frequency domain, whose
//! blocks start as late as they are long. A response changed fades its way out over 20 ms,
//! is made anew and fades in.

use super::convolution::Stage;
use super::svf::{Coefs, FilterKind, Svf};
use super::{Fx, Glide, ParamDesc, Readout, Unit, flush};
use std::f64::consts::{FRAC_1_SQRT_2, TAU};
use std::sync::Arc;

pub const RESPONSE_A: u32 = 0;
pub const RESPONSE_B: u32 = 1;
pub const BLEND: u32 = 2;
pub const LOW_CUT: u32 = 3;
pub const HIGH_CUT: u32 = 4;
pub const MIX: u32 = 5;

pub const CABS: &[&str] = &["1×12 open", "2×12 open", "4×12 closed", "2×10 tweed", "File"];
/// The response that is the slot's file.
pub const FILE: usize = 4;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(RESPONSE_A, "response_a", "Response A", 0.0, 4.0, 1.0, Unit::Choice(CABS)),
    ParamDesc::new(RESPONSE_B, "response_b", "Response B", 0.0, 4.0, 2.0, Unit::Choice(CABS)),
    ParamDesc::new(BLEND, "blend", "Blend", 0.0, 100.0, 30.0, Unit::Percent),
    ParamDesc::new(LOW_CUT, "low_cut", "Low cut", 20.0, 500.0, 80.0, Unit::Hz),
    ParamDesc::new(HIGH_CUT, "high_cut", "High cut", 2000.0, 20_000.0, 7000.0, Unit::Hz),
    ParamDesc::new(MIX, "mix", "Mix", 0.0, 100.0, 100.0, Unit::Percent),
];

/// The readout: each response's level across pitch, `POINTS` from 40 Hz to 20 kHz in dB (A
/// first), and whether the file was read (1) or there is none (0).
pub const POINTS: usize = 64;
pub const CURVE_A: usize = 0;
pub const CURVE_B: usize = POINTS;
pub const HAS_FILE: usize = 2 * POINTS;

/// The pitch of point `k` of a curve.
pub fn point_hz(k: usize) -> f64 {
    40.0 * 500f64.powf(k as f64 / (POINTS - 1) as f64)
}

const HEAD: usize = 128;
const BLOCK: usize = 128;
/// Moody's own are this long; a file is cut to the longest, faded over its last tenth.
const OWN_SECS: f64 = 0.05;
const MOST_SECS: f64 = 0.5;

/// A cab as a chain of filters: (high-pass, its Q), the thump (Hz, dB, Q), the boxy dip,
/// the presence, the top (two low-passes), and the reflection off the floor or the open
/// back (ms, gain).
struct Shape {
    high_pass: (f64, f64),
    thump: (f64, f64, f64),
    dip: (f64, f64, f64),
    presence: (f64, f64, f64),
    top: f64,
    reflection: (f64, f64),
}

const SHAPES: [Shape; 4] = [
    Shape {
        high_pass: (80.0, 0.8),
        thump: (115.0, 3.0, 1.2),
        dip: (420.0, -3.0, 1.0),
        presence: (2600.0, 5.0, 1.6),
        top: 5500.0,
        reflection: (1.3, -0.35),
    },
    Shape {
        high_pass: (72.0, 0.9),
        thump: (105.0, 4.0, 1.2),
        dip: (520.0, -2.5, 1.0),
        presence: (2200.0, 4.5, 1.4),
        top: 5000.0,
        reflection: (0.9, -0.3),
    },
    Shape {
        high_pass: (65.0, 1.1),
        thump: (92.0, 7.0, 1.5),
        dip: (640.0, -4.0, 1.2),
        presence: (2900.0, 4.0, 1.8),
        top: 4400.0,
        reflection: (0.5, 0.2),
    },
    Shape {
        high_pass: (95.0, 0.7),
        thump: (145.0, 2.5, 1.0),
        dip: (380.0, -1.5, 1.0),
        presence: (3300.0, 6.0, 1.3),
        top: 6800.0,
        reflection: (1.1, -0.25),
    },
];

/// One of Moody's own cabs at `rate`.
pub fn own(cab: usize, rate: f64) -> Vec<f32> {
    let s = &SHAPES[cab.min(SHAPES.len() - 1)];
    let n = (OWN_SECS * rate) as usize;
    let chain = [
        Coefs::new(FilterKind::Highpass, s.high_pass.0, s.high_pass.1, 0.0, rate),
        Coefs::new(FilterKind::Bell, s.thump.0, s.thump.2, s.thump.1, rate),
        Coefs::new(FilterKind::Bell, s.dip.0, s.dip.2, s.dip.1, rate),
        Coefs::new(FilterKind::Bell, s.presence.0, s.presence.2, s.presence.1, rate),
        Coefs::new(FilterKind::Lowpass, s.top, 0.7, 0.0, rate),
        Coefs::new(FilterKind::Lowpass, s.top * 1.2, 0.6, 0.0, rate),
    ];
    let mut states = [Svf::default(); 6];
    let back = (s.reflection.0 / 1000.0 * rate).round() as usize;
    (0..n)
        .map(|i| {
            let mut v = if i == 0 {
                1.0
            } else if i == back {
                s.reflection.1 as f32
            } else {
                0.0
            };
            for (st, c) in states.iter_mut().zip(&chain) {
                v = st.tick(c, v);
            }
            v
        })
        .collect()
}

/// A file's first channel at `rate`, cut to `MOST_SECS` and faded there.
fn from_file(channels: &[Vec<f32>], from: f64, rate: f64) -> Vec<f32> {
    let Some(first) = channels.first() else { return Vec::new() };
    let ratio = from / rate;
    let whole = (first.len() as f64 / ratio) as usize;
    let n = whole.min((MOST_SECS * rate) as usize);
    (0..n)
        .map(|i| {
            let pos = i as f64 * ratio;
            let k = pos.floor() as usize;
            let t = (pos - k as f64) as f32;
            let a = first.get(k).copied().unwrap_or(0.0);
            let b = first.get(k + 1).copied().unwrap_or(0.0);
            let end = if n < whole { ((n - i) as f32 / (0.1 * n as f32)).min(1.0) } else { 1.0 };
            (a + (b - a) * t) * end
        })
        .collect()
}

/// A response's level at `hz`, dB, by its transform there.
pub fn level_db(h: &[f32], hz: f64, rate: f64) -> f64 {
    let w = TAU * hz / rate;
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in h.iter().enumerate() {
        re += *v as f64 * (w * i as f64).cos();
        im -= *v as f64 * (w * i as f64).sin();
    }
    10.0 * (re * re + im * im).max(1e-20).log10()
}

/// Scales `h` so that its level from 150 Hz to 4 kHz is 0 dB on average (in dB, on a scale
/// of octaves): a cab changed is about as loud, whatever its thump.
pub fn normalise(h: &mut [f32], rate: f64) {
    if h.is_empty() {
        return;
    }
    let mean = (0..24).map(|k| level_db(h, 150.0 * (4000.0f64 / 150.0).powf(k as f64 / 23.0), rate)).sum::<f64>() / 24.0;
    if mean > -200.0 {
        let g = 10f64.powf(-mean / 20.0) as f32;
        h.iter_mut().for_each(|v| *v *= g);
    }
}

/// One response, played without latency.
struct Ir {
    head: [f32; HEAD],
    history: [[f32; 2]; HEAD],
    stage: Stage,
    out: Vec<[f32; 2]>,
    now: usize,
}

impl Ir {
    fn new(most: usize) -> Self {
        let parts = most.saturating_sub(HEAD).div_ceil(BLOCK).max(1);
        Self {
            head: [0.0; HEAD],
            history: [[0.0; 2]; HEAD],
            stage: Stage::new(BLOCK, HEAD, parts),
            out: vec![[0.0; 2]; (2 * BLOCK + HEAD).next_power_of_two() * 2],
            now: 0,
        }
    }

    fn make(&mut self, h: &[f32]) {
        let at = |n: usize| (h.get(n).copied().unwrap_or(0.0), 0.0);
        self.head = std::array::from_fn(|k| at(k).0);
        let parts = h.len().saturating_sub(HEAD).div_ceil(BLOCK).min(self.stage.most);
        for j in 0..self.stage.most {
            if j < parts {
                self.stage.make(j, &at);
            }
            self.stage.gains[j] = if j < parts { 1.0 } else { 0.0 };
        }
        self.stage.count = parts;
        self.clear();
    }

    fn clear(&mut self) {
        self.history = [[0.0; 2]; HEAD];
        self.stage.clear();
        self.out.fill([0.0; 2]);
    }

    #[inline]
    fn tick(&mut self, x: [f32; 2]) -> [f32; 2] {
        let i = self.now % HEAD;
        self.history[i] = x;
        let mut y = [0.0f32; 2];
        for k in 0..HEAD {
            let v = self.history[(i + HEAD - k) % HEAD];
            y[0] += self.head[k] * v[0];
            y[1] += self.head[k] * v[1];
        }
        let now = self.now;
        if self.stage.count > 0 {
            self.stage.push_pair(x, now, &mut self.out);
        }
        let mask = self.out.len() - 1;
        let later = std::mem::take(&mut self.out[now & mask]);
        self.now = self.now.wrapping_add(1);
        [flush(y[0] + later[0]), flush(y[1] + later[1])]
    }
}

pub struct Cab {
    rate: f64,
    file: Option<(Vec<Vec<f32>>, f64)>,
    /// Each response at the rate, the file's last (empty without one), and its curve: made
    /// when prepared, so that a change while it plays only makes partitions.
    responses: Vec<Vec<f32>>,
    curves: Vec<[f32; POINTS]>,
    chosen: [usize; 2],
    playing: [usize; 2],
    irs: [Ir; 2],
    open: [Glide; 2],
    blend: Glide,
    mix: Glide,
    low_cut: f64,
    high_cut: f64,
    cuts: [Coefs; 2],
    cut_state: [[Svf; 2]; 2],
    readout: Arc<Readout>,
}

impl Default for Cab {
    fn default() -> Self {
        let value = |id: u32| PARAMS[id as usize].default;
        let most = (MOST_SECS * 48_000.0) as usize;
        let mut c = Self {
            rate: 48_000.0,
            file: None,
            responses: Vec::new(),
            curves: Vec::new(),
            chosen: [value(RESPONSE_A) as usize, value(RESPONSE_B) as usize],
            playing: [usize::MAX; 2],
            irs: [Ir::new(most), Ir::new(most)],
            open: [Glide::new(1.0); 2],
            blend: Glide::new((value(BLEND) / 100.0) as f32),
            mix: Glide::new((value(MIX) / 100.0) as f32),
            low_cut: value(LOW_CUT),
            high_cut: value(HIGH_CUT),
            cuts: [Coefs::THROUGH; 2],
            cut_state: Default::default(),
            readout: Arc::new(Readout::new(HAS_FILE + 1, 0)),
        };
        c.prepare(48_000.0, 0);
        c
    }
}

impl Cab {
    /// Makes side `s`'s response anew, and shows its curve.
    fn make(&mut self, s: usize) {
        let which = self.chosen[s].min(CABS.len() - 1);
        self.irs[s].make(&self.responses[which]);
        self.playing[s] = which;
        let at = if s == 0 { CURVE_A } else { CURVE_B };
        for (k, db) in self.curves[which].iter().enumerate() {
            self.readout.set(at + k, *db);
        }
        self.open[s].set(1.0);
    }

    fn update_cuts(&mut self) {
        let rate = self.rate;
        self.cuts = [
            if self.low_cut > 20.5 {
                Coefs::new(FilterKind::Highpass, self.low_cut, FRAC_1_SQRT_2, 0.0, rate)
            } else {
                Coefs::THROUGH
            },
            if self.high_cut < 19_999.5 {
                Coefs::new(FilterKind::Lowpass, self.high_cut.min(0.45 * rate), FRAC_1_SQRT_2, 0.0, rate)
            } else {
                Coefs::THROUGH
            },
        ];
    }
}

impl Fx for Cab {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        let most = (MOST_SECS * rate) as usize;
        self.irs = [Ir::new(most), Ir::new(most)];
        self.responses = (0..FILE).map(|c| own(c, rate)).collect();
        self.responses.push(self.file.as_ref().map_or_else(Vec::new, |(channels, from)| from_file(channels, *from, rate)));
        for h in &mut self.responses {
            normalise(h, rate);
        }
        self.curves = self
            .responses
            .iter()
            .map(|h| std::array::from_fn(|k| if h.is_empty() { -200.0 } else { level_db(h, point_hz(k), rate) as f32 }))
            .collect();
        self.readout.set(HAS_FILE, if self.responses[FILE].is_empty() { 0.0 } else { 1.0 });
        for g in self.open.iter_mut().chain([&mut self.blend, &mut self.mix]) {
            g.prepare(rate);
        }
        self.make(0);
        self.make(1);
        self.update_cuts();
        self.reset();
    }

    fn take_file(&mut self, channels: Vec<Vec<f32>>, rate: f64) {
        self.file = Some((channels, rate));
    }

    fn tail(&self) -> f64 {
        if self.chosen.contains(&FILE) { self.responses[FILE].len() as f64 / self.rate } else { OWN_SECS }
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        for s in 0..2 {
            if self.chosen[s] != self.playing[s] && self.open[s].still() {
                if self.open[s].now > 0.0 {
                    self.open[s].set(0.0);
                } else {
                    self.make(s);
                }
            }
        }
        let low = self.cuts[0] != Coefs::THROUGH;
        let high = self.cuts[1] != Coefs::THROUGH;
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            let (blend, mix) = (self.blend.next(), self.mix.next());
            let (a, b) = (self.open[0].next(), self.open[1].next());
            let ya = self.irs[0].tick([*x, *y]);
            let yb = self.irs[1].tick([*x, *y]);
            let mut w = [(1.0 - blend) * a * ya[0] + blend * b * yb[0], (1.0 - blend) * a * ya[1] + blend * b * yb[1]];
            for (side, v) in w.iter_mut().enumerate() {
                if low {
                    *v = self.cut_state[0][side].tick(&self.cuts[0], *v);
                }
                if high {
                    *v = self.cut_state[1][side].tick(&self.cuts[1], *v);
                }
            }
            *x = (1.0 - mix) * *x + mix * w[0];
            *y = (1.0 - mix) * *y + mix * w[1];
        }
    }

    fn reset(&mut self) {
        for s in 0..2 {
            if self.chosen[s] != self.playing[s] {
                self.make(s);
            }
            self.irs[s].clear();
            self.open[s].snap();
        }
        self.cut_state = Default::default();
        self.blend.snap();
        self.mix.snap();
    }

    fn set_param(&mut self, id: u32, value: f64) {
        match id {
            RESPONSE_A | RESPONSE_B => self.chosen[id as usize] = value.round().clamp(0.0, (CABS.len() - 1) as f64) as usize,
            BLEND => self.blend.set((value / 100.0).clamp(0.0, 1.0) as f32),
            LOW_CUT => {
                self.low_cut = value;
                self.update_cuts();
            }
            HIGH_CUT => {
                self.high_cut = value;
                self.update_cuts();
            }
            MIX => self.mix.set((value / 100.0).clamp(0.0, 1.0) as f32),
            _ => {}
        }
    }

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }
}
