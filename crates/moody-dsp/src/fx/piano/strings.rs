use super::{
    Config, Scale,
    action::Action,
    voicing::{Response, Voicing},
};
use std::f64::consts::{PI, TAU};

const SUB: usize = 4;
const NO_SLOT: u16 = u16::MAX;

/// One sample of a run of modes. The branches are chosen once per run, not per mode, so
/// that the loop over the modes stays plain arithmetic.
struct Sweep<'a> {
    damper: f64,
    slope2: &'a mut [f64; 3],
    q: Option<&'a mut [f64]>,
}

impl Sweep<'_> {
    /// The bridge force and the output of `modes` after one step: (sum, output).
    fn modes(&mut self, modes: &mut [Mode], drive: f64, striking: bool, measure: bool) -> (f64, f64) {
        match (striking, measure) {
            (true, false) => self.run::<false, false>(modes, drive),
            (true, true) => self.run::<false, true>(modes, drive),
            (false, false) => self.run::<true, false>(modes, drive),
            (false, true) => self.run::<true, true>(modes, drive),
        }
    }

    #[inline(always)]
    fn run<const FREE: bool, const MEASURE: bool>(&mut self, modes: &mut [Mode], drive: f64) -> (f64, f64) {
        let (mut sum, mut output) = (0., 0.);
        for m in modes {
            let x = m.x - m.bridge * drive;
            let r = 1. - self.damper * m.damper;
            if FREE {
                let Rotation { c, s } = m.full;
                m.x = r * (c * x + s * m.v);
                m.v = r * (c * m.v - s * x);
            } else {
                // While the hammer is on the wires, the contact's substeps turned them.
                m.x = x * r;
                m.v *= r;
            }
            if MEASURE {
                let slope = m.x * m.slope;
                self.slope2[m.wire as usize] += slope * slope;
                if m.slot != NO_SLOT
                    && let Some(q) = self.q.as_deref_mut()
                {
                    q[usize::from(m.slot)] = slope;
                }
            }
            let b = m.x * m.bridge;
            sum += b;
            output += b * m.pickup;
        }
        (sum, output)
    }
}
const STRETCH_FLOOR: f64 = 3e-6;
/// Samples between measures of the stretch, and turns of the rotations to follow it.
const BEND_EVERY: u8 = 32;
const PAIR_PARTIALS_HZ: f64 = 3000.;
fn seed(midi: u8) -> u64 {
    0x9e37_79b9_7f4a_7c15 ^ u64::from(midi).wrapping_mul(0xbf58_476d_1ce4_e5b9)
}
/// Uniform in [-1, 1], fixed by the key, the partial and `salt`.
fn hash(midi: u8, n: usize, salt: u64) -> f64 {
    let mut z = seed(midi) ^ (n as u64).wrapping_mul(0x94d0_49bb_1331_11eb) ^ salt.wrapping_mul(0xd6e8_feb8_6659_fd93);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 52) as f64 - 1.
}

/// Extra detune of each wire of a unison at partial `n`, in cents, summing to zero so that the
/// pair's pitch centre stays. Real wires differ in stiffness and in how they sit on the bridge,
/// so their beats differ from partial to partial; one offset in cents for every partial makes
/// the beats sweep down through the partials like a flanger.
/// Only the wound pairs for now: in the plain trichords the recordings beat slowly and the
/// same offsets made them beat faster.
fn unison_scatter(midi: u8, n: usize, wires: usize) -> [f64; 3] {
    if n < 2 || wires != 2 {
        return [0.; 3];
    }
    let a = hash(midi, n, 1) * (0.35 + 0.03 * n as f64).min(0.9);
    [a, -a, 0.]
}

#[derive(Clone, Copy)]
struct Rotation {
    c: f64,
    s: f64,
}
impl Rotation {
    fn new(hz: f64, loss: f64, dt: f64) -> Self {
        let (s, c) = (TAU * hz * dt).sin_cos();
        let r = (-dt * loss).exp();
        Self { c: c * r, s: s * r }
    }
}
// x = sqrt(modal mass) * omega * displacement, v = sqrt(modal mass) * velocity.
// Energy is (x^2 + v^2)/2. Each free step is a scaled rotation.
// Only what every sample reads is here: the hammer's share of each mode is in `Voice`, so
// that the loop over the modes walks half the memory.
struct Mode {
    x: f64,
    v: f64,
    full: Rotation,
    bridge: f64,
    pickup: f64,
    damper: f64,
    // v4: what the nonlinear string needs to know about each mode.
    wire: u8,
    /// Index in the slope buffer of the longitudinal pair sums, or NO_SLOT.
    slot: u16,
    /// Converts x to the wire's slope at the bridge: (n pi / L) / (sqrt(m) omega).
    slope: f64,
}

/// What a strike needs to re-voice a mode; kept apart from the state the sample loop walks.
struct Voice {
    sub: Rotation,
    at_hammer: f64,
    shape: f64,
    loss_x: f64,
    loss_v: f64,
    send: f64,
    loss_send: f64,
    compliance: f64,
    n: u16,
    hz: f64,
    /// Hammer projection without the strike-position factor.
    reach: f64,
    lateral: bool,
    wire: u8,
    /// The free step at the wire's rest tension; `Mode::full` is this turned by the stretch.
    base: Rotation,
    /// Phase advance per sample for one unit of relative tension change.
    glide: f64,
}

/// One longitudinal mode of a wire, driven by the square of the transverse slope.
/// State is (displacement, velocity / omega), advanced by a damped rotation.
struct Longitudinal {
    xi: f64,
    w: f64,
    rot: Rotation,
    omega: f64,
    /// Modal force per unit of the pair sum D_k.
    gain: f64,
    /// Tension at the bridge per unit of modal displacement: EA (-1)^k k pi / L.
    bridge: f64,
}

/// Rear duplex segment: a short length of wire beyond the bridge, ringing at its own pitch.
struct Duplex {
    re: f64,
    im: f64,
    c: f64,
    s: f64,
    feed: f64,
    gain: f64,
}

pub(crate) struct Course {
    pub design: Scale,
    pub down: bool,
    pub latched: bool,
    modes: Vec<Mode>,
    voices: Vec<Voice>,
    hammer: Action,
    contact_height: [f64; 3],
    pressure: f64,
    travel: usize,
    close_rate: f64,
    full_steps: usize,
    damped_seconds: f64,
    force: f64,
    shared: f64,
    low: usize,
    dt: f64,
    pub pan: f64,
    body_drive: f64,
    pub reaction: f64,
    // v4 state
    ea: f64,
    tension: f64,
    stretch: f64,
    relative: [f64; 3],
    nq: usize,
    q: Vec<f64>,
    long: Vec<Longitudinal>,
    long_out: f64,
    long_base: f64,
    long_active: bool,
    hp: [f64; 2],
    hp_coef: f64,
    duplex: Vec<Duplex>,
    rng: u64,
    ratio: f64,
    variation: f64,
    /// How hard the felt meets each wire this strike: a hammer is never quite level.
    wire_felt: [f64; 3],
    tick: u8,
    /// Every mode is at rest, and nothing of the last strike remains.
    still: bool,
    /// The wires' mean extra tension when it was last measured, newtons.
    mean: f64,
    /// The modes in play: those under the ceiling of `set_ceiling`, and never fewer than `low`.
    cut: usize,
    /// The relative stretch each wire's rotations were last turned by, followed smoothly.
    bent: [f64; 3],
    /// How far `bent` moves towards the measured stretch at each turn.
    bend_rate: f64,
    /// The modes of the first partial, which lead `modes`.
    first: usize,
    /// How much of the upper partials a strike holds back at first, and for how long it has.
    attack_gain: f64,
    attack_age: f64,
}

impl Course {
    pub fn new(design: Scale, cfg: &Config) -> Self {
        let k = f64::from(design.midi);
        let dt = 1. / cfg.sample_rate as f64;
        let mut modes = Vec::new();
        let mut voices = Vec::new();
        let f = design.fundamental_hz;
        let mass = 0.5 * design.length_m * design.kg_per_m;
        let idx = usize::from(design.midi - 21);
        let [spread, asym, split_scale, intrinsic_scale, leakage_scale, upper_scale] = super::regulation::COUPLING[idx];
        let deviations = match design.wires {
            1 => [0.; 3],
            2 => [-0.41, 0.41, 0.],
            _ => [-0.77 - 0.5 * asym, 0.11 + asym, 0.66 - 0.5 * asym],
        };
        // Unison spread in cents narrows towards the high treble.
        let width = (1. + 0.13 * (k * 2.39).sin()) * cfg.unison * spread * (310. / f).min(1.38);
        let voicing = Voicing::new(design.midi, f, cfg.board_thickness_mm);
        let ratio = design.strike_fraction * (0.968 + 0.026 * (1.73 * k).cos());
        let b = design.inharmonicity;
        // No two wires are drawn exactly alike: a few percent of stiffness each,
        // so the upper partials of a unison drift apart faster than the low ones.
        let stiffness = [0usize, 1, 2].map(|j| {
            let j = j as f64;
            1. + cfg.variation * 0.035 * (k * 2.13 + j * 2.41).sin() * (0.6 + 0.4 * (k * 0.37 + j).cos())
        });
        let ea = 2.05e11 * PI * design.core_m.powi(2) / 4.;
        let tension = design.tension_n;
        let pi_l = PI / design.length_m;
        let mut pickups = vec![];
        for n in 1..=144 {
            let freq = design.partial_hz(n);
            if freq > 14500. {
                break;
            }
            let a = PI * n as f64;
            let footprint = 0.0024 / design.length_m;
            let shape = (ratio * a).sin() * (-0.5 * (a * footprint).powi(2)).exp() / mass.sqrt();
            let damper = 0.32 + 0.92 * ((0.159 + 0.011 * (k * 0.143).cos()) * a).sin().powi(2);
            let Response { loss, radiation, pickup, compliance } = voicing.partial(n, freq);
            // Only the first four bands participated in the coupled decay fit.
            let (loss, radiation, pickup) = if n <= 4 {
                let damp = leakage_scale * if n == 1 { 1. } else { upper_scale };
                (loss * intrinsic_scale, radiation * damp, pickup / damp.sqrt())
            } else {
                (loss * 0.83, radiation * 0.74, pickup / 0.74_f64.sqrt())
            };
            let gain = super::regulation::PICKUP[idx].get(n - 1).copied().unwrap_or(1.);
            let pickup = pickup * gain;
            let trim = super::trim::TRIM[idx].get(n - 1).copied().unwrap_or(1.);
            if (300.0..3000.).contains(&freq) || n == 1 {
                // Output per metre of slope at the bridge, to scale the longitudinal force.
                let per_q = (2. * radiation / design.wires as f64).sqrt() * pickup * mass.sqrt() * TAU * freq;
                pickups.push((freq, per_q / (tension * n as f64 * pi_l), pickup));
            }
            let sign = if n % 2 == 1 { 1. } else { -1. };
            let bridge = sign * (2. * radiation / design.wires as f64).sqrt();
            // The first four partials have a second, more weakly radiating
            // transverse polarisation. Project the hammer onto both axes.
            // A small frequency split produces a slow transfer into the tail.
            let axes = if n <= 4 { 2 } else { 1 };
            let scatter = unison_scatter(design.midi, n, design.wires);
            let skew = 0.30 + 0.056 * (k * 1.7).sin();
            for axis in 0..axes {
                let lateral = axis == 1;
                let projection = if axes == 1 {
                    1.
                } else if lateral {
                    skew.sin()
                } else {
                    skew.cos()
                };
                let bridge = if lateral { bridge * 0.32 } else { bridge };
                let loss = if lateral { loss * 0.82 } else { loss };
                let split = if lateral { split_scale * (0.68 + 0.05 * k.sin()) * (1731. / f).min(4.0) } else { 0. };
                for (j, dev) in deviations.iter().take(design.wires).enumerate() {
                    let nn = (n * n) as f64;
                    let stiff = ((1. + b * stiffness[j] * nn) / (1. + b * nn) * (1. + b) / (1. + b * stiffness[j])).sqrt();
                    let hz = freq * stiff * 2f64.powf((dev * width + split + cfg.unison * scatter[j]) / 1200.);
                    let reach = projection * (-0.5 * (a * footprint).powi(2)).exp() / mass.sqrt();
                    voices.push(Voice {
                        sub: Rotation::new(hz, loss, dt / SUB as f64),
                        at_hammer: projection * shape / (TAU * hz),
                        shape: projection * shape,
                        loss_x: 0.,
                        loss_v: 0.,
                        send: 1.,
                        loss_send: 0.,
                        compliance,
                        n: n as u16,
                        hz,
                        reach,
                        lateral,
                        wire: j as u8,
                        base: Rotation::new(hz, loss, dt),
                        glide: TAU * hz * dt / (2. * (1. + b * nn)),
                    });
                    modes.push(Mode {
                        wire: j as u8,
                        slot: NO_SLOT,
                        slope: n as f64 * pi_l / (mass.sqrt() * TAU * hz),
                        x: 0.,
                        v: 0.,
                        full: Rotation::new(hz, loss, dt),
                        // The trim shapes what is heard of the partial, not the phantoms it drives.
                        pickup: pickup * trim,
                        bridge: bridge * (1. + 0.017 * (j as f64 - 1.)),
                        damper,
                    });
                }
            }
        }
        let low = modes.len().min(design.wires * 8);
        let count = modes.len();
        // Longitudinal modes: wave speed from the steel core's stiffness and the whole wire's mass.
        let fl = (ea / design.kg_per_m).sqrt() / (2. * design.length_m);
        let fs = 1. / dt;
        let long = (1..=16)
            .map(|kk| kk as f64)
            .take_while(|kk| kk * fl < (0.45 * fs).min(2. * PAIR_PARTIALS_HZ))
            .map(|kk| {
                let hz = kk * fl;
                let omega = TAU * hz;
                // Q of a few hundred: the clank dies within a fraction of a second.
                let loss = PI * hz / 380. + 3.;
                Longitudinal {
                    xi: 0.,
                    w: 0.,
                    rot: Rotation::new(hz, loss, dt),
                    omega,
                    // The pair sums run over slopes s_n = (n pi / L) q_n, hence (L / pi)^2.
                    gain: -ea * kk * PI.powi(3) / (4. * design.kg_per_m * design.length_m.powi(3))
                        * (design.length_m / PI).powi(2)
                        * design.wires as f64,
                    bridge: ea * kk * pi_l * if (kk as usize).is_multiple_of(2) { 1. } else { -1. },
                }
            })
            .collect::<Vec<_>>();
        // Partials taking part in the longitudinal pair sums.
        // Only the first wire's slopes enter the pair sums; the others are nearly the
        // same shape, so its result is counted once per wire.
        let mut nq = 0;
        for (m, v) in modes.iter_mut().zip(&voices) {
            if !v.lateral && v.wire == 0 && v.hz < PAIR_PARTIALS_HZ {
                m.slot = v.n - 1;
                nq = nq.max(usize::from(v.n));
            }
        }
        let per_slope = if pickups.is_empty() { 0. } else { pickups.iter().map(|p| p.1).sum::<f64>() / pickups.len() as f64 };
        let pickup_at = |hz: f64| pickups.iter().min_by(|a, b| (a.0 - hz).abs().total_cmp(&(b.0 - hz).abs())).map_or(0., |p| p.2);
        let duplex = if design.midi >= 52 && cfg.duplex > 0. {
            [(3., 0.013 * (k * 2.3).sin()), (4., 0.017 * (k * 1.1).cos())]
                .iter()
                .filter(|(r, _)| r * f < 12000.)
                .map(|&(r, off)| {
                    let hz = r * f * (1. + off);
                    let rot = Rotation::new(hz, 2.6 + hz * 0.0012, dt);
                    let decay = (-dt * (2.6 + hz * 0.0012)).exp();
                    Duplex { re: 0., im: 0., c: rot.c, s: rot.s, feed: 1. - decay, gain: cfg.duplex * 0.16 * pickup_at(hz) }
                })
                .collect()
        } else {
            vec![]
        };
        Self {
            ea,
            tension,
            stretch: cfg.tension_modulation,
            relative: [0.; 3],
            nq,
            q: vec![0.; nq],
            long,
            long_out: cfg.longitudinal * 0.3 * per_slope,
            long_base: 0.3 * per_slope,
            long_active: false,
            hp: [0.; 2],
            hp_coef: (-TAU * 35. * dt).exp(),
            duplex,
            rng: seed(design.midi),
            ratio,
            variation: cfg.variation,
            wire_felt: [1.; 3],
            tick: 0,
            still: true,
            mean: 0.,
            cut: count,
            bent: [0.; 3],
            bend_rate: 1. - (-f64::from(BEND_EVERY) * dt / 0.004).exp(),
            first: voices.iter().position(|v| v.n > 1).unwrap_or(voices.len()),
            attack_gain: 0.,
            attack_age: 0.,
            design,
            voices,
            down: false,
            latched: false,
            modes,
            hammer: Action::default(),
            contact_height: if design.wires == 1 { [0.; 3] } else { [0., 9e-6 * (k * 2.7).sin(), -13e-6 * (k * 3.43).cos()] },
            pressure: if design.damper { 1. } else { 0. },
            travel: 0,
            close_rate: dt * 125.,
            full_steps: 0,
            damped_seconds: 0.,
            force: 0.,
            shared: 0.,
            low,
            dt,
            body_drive: voicing.body_drive,
            reaction: 0.,
            pan: ((k - 25.) / 78.).clamp(0., 1.),
        }
    }
    pub fn clear(&mut self) {
        self.down = false;
        self.latched = false;
        self.hammer = Action::default();
        self.reaction = 0.;
        for m in &mut self.modes {
            m.x = 0.;
            m.v = 0.;
        }
        self.pressure = if self.design.damper { 1. } else { 0. };
        self.travel = 0;
        self.close_rate = self.dt * 125.;
        self.full_steps = 0;
        self.damped_seconds = 0.;
        self.force = 0.;
        self.shared = 0.;
        self.clear_v4();
        self.still = true;
        // A reset replays the same strikes, so a seek renders the same audio.
        self.rng = seed(self.design.midi);
    }
    fn clear_v4(&mut self) {
        self.relative = [0.; 3];
        self.q.fill(0.);
        for l in &mut self.long {
            l.xi = 0.;
            l.w = 0.;
        }
        for d in &mut self.duplex {
            d.re = 0.;
            d.im = 0.;
        }
        self.long_active = false;
        self.mean = 0.;
        self.hp = [0.; 2];
        self.tick = 0;
        self.attack_gain = 0.;
        self.attack_age = 0.;
        if self.bent != [0.; 3] {
            self.bent = [0.; 3];
            for (m, v) in self.modes.iter_mut().zip(&self.voices) {
                m.full = v.base;
            }
        }
    }
    /// Uniform in [-1, 1], repeatable from the key number.
    fn jitter(&mut self) -> f64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 11) as f64 / (1u64 << 52) as f64 - 1.
    }
    pub fn strike(&mut self, velocity: u8, soft: bool, hardness: f64) {
        self.down = true;
        self.pressure = 0.;
        self.damped_seconds = 0.;
        self.full_steps = (21. / self.dt) as usize;
        let contacts = if soft { self.design.wires.saturating_sub(1).max(1) } else { self.design.wires };
        // Each throw of the hammer differs a little: speed, the felt's state, where on
        // the wire it lands, and which of the unison wires it meets first.
        let v = self.variation;
        let scatter = 1. + v * 0.015 * (self.jitter() + self.jitter()) * 0.5;
        let felt_state = 1. + v * 0.035 * self.jitter();
        let ratio = self.ratio * (1. + v * 0.005 * self.jitter());
        if self.design.wires > 1 {
            let k = f64::from(self.design.midi);
            let base = [0., 9e-6 * (k * 2.7).sin(), -13e-6 * (k * 3.43).cos()];
            for (j, h) in self.contact_height.iter_mut().enumerate() {
                *h = base[j];
            }
            for j in 0..3 {
                let d = v * 5e-6 * self.jitter();
                self.contact_height[j] += d;
                // A fixed tilt of the hammer per key, and the felt's grooves shifting a little each time.
                let tilt = 0.06 * (k * 1.91 + j as f64 * 2.2).sin();
                self.wire_felt[j] = 1. + v * (tilt + 0.04 * self.jitter());
            }
        }
        for v in &mut self.voices {
            let shape = v.reach * (ratio * PI * f64::from(v.n)).sin();
            v.shape = shape;
            v.at_hammer = shape / (TAU * v.hz);
        }
        let felt = self.design.felt_n * hardness * felt_state * if soft { 0.55 } else { 1. };
        let touch = (f64::from(velocity) - 72.) / 36.;
        // The loss branch stores the non-radiating part of this strike.
        // Squared projections sum to one, keeping total contact mobility
        // independent of brightness. Re-striking preserves the wire state.
        // Soft blows lose less of the treble's brightness (the other model's v4).
        let k = f64::from(self.design.midi);
        let treble = ((k - 72.) / 15.).clamp(0., 1.);
        let loss = (0.72
            - if touch < 0. { (1.31 - 0.30 * treble - 0.73 * ((k - 52.) / 21.).clamp(0., 1.)) * touch } else { 0.59 * touch })
        .max(0.);
        for v in &mut self.voices {
            v.send = (-v.compliance * loss).exp();
            v.loss_send = (1. - v.send * v.send).sqrt();
            v.loss_x = 0.;
            v.loss_v = 0.;
        }
        // In the upper half the first partial leads, and the upper ones come in over a quarter
        // second, most at a medium touch (the other model's v4, from the recordings).
        let high = ((k - 62.) / 14.).clamp(0., 1.);
        let top = ((k - 89.) / 11.).clamp(0., 1.);
        self.attack_gain = high * (1. - top) * (0.45 - 0.38 * touch.abs()).clamp(0., 0.45);
        self.attack_age = 0.;
        self.hammer.strike(velocity, self.dt, contacts, felt, scatter);
        // Look at the stretch from the first sample of contact.
        self.tick = BEND_EVERY - 1;
    }
    /// Leaves out the partials above `hz`: they cost the most and are heard the least. The
    /// ones left out are put at rest, so that raising it again brings nothing stale back.
    pub fn set_ceiling(&mut self, hz: f64) {
        let w = self.design.wires;
        let under = self.voices.iter().position(|v| v.hz > hz).unwrap_or(self.voices.len());
        // Whole rows of wires, so that the contact's rows stay aligned.
        self.cut = (under / w * w).max(self.low);
        for (m, v) in self.modes[self.cut..].iter_mut().zip(&mut self.voices[self.cut..]) {
            m.x = 0.;
            m.v = 0.;
            m.full = v.base;
            v.loss_x = 0.;
            v.loss_v = 0.;
        }
    }
    pub fn set_longitudinal(&mut self, scale: f64) {
        self.long_out = scale * self.long_base;
    }
    pub fn set_stretch(&mut self, scale: f64) {
        self.stretch = scale;
    }
    /// Only the differences between strikes; each wire's stiffness was set when it was made.
    pub fn set_variation(&mut self, scale: f64) {
        self.variation = scale;
    }
    pub fn release(&mut self, velocity: u8) {
        self.down = false;
        self.travel = ((0.026 - 0.00015 * f64::from(velocity)) / self.dt) as usize;
        self.close_rate = self.dt * (60. + f64::from(velocity));
    }
    pub fn shared(&self) -> f64 {
        self.shared
    }
    /// Damped, at rest and untouched: a step would change nothing and give nothing.
    pub fn dormant(&self, pedal: f64) -> bool {
        self.still
            && self.pressure == 1.
            && pedal == 0.
            && self.full_steps == 0
            && self.travel == 0
            && !self.down
            && !self.latched
            && self.reaction == 0.
            && self.hammer.idle()
    }
    pub fn step(&mut self, pedal: f64, global: f64) -> (f64, f64) {
        if self.travel > 0 {
            self.travel -= 1;
        }
        let open = self.down || self.latched || self.travel > 0 || !self.design.damper;
        let goal = if open { 0. } else { (1. - pedal) * (1. - pedal) };
        self.pressure += (goal - self.pressure).clamp(-self.dt * 230., self.close_rate);
        let damper = self.pressure * self.dt * (20. + 0.53 * f64::from(self.design.midi));
        if self.full_steps > 0 {
            self.full_steps -= 1;
            self.damped_seconds += self.pressure * self.dt;
            if self.damped_seconds > 0.55 {
                self.full_steps = 0;
            }
            if self.full_steps == 0 {
                for m in &mut self.modes[self.low..] {
                    m.x = 0.;
                    m.v = 0.;
                }
                self.force = self.shared;
            }
        }
        if self.full_steps == 0 && self.pressure == 1. {
            if self.force != 0. || self.shared != 0. {
                for m in &mut self.modes {
                    m.x = 0.;
                    m.v = 0.;
                }
                self.force = 0.;
                self.shared = 0.;
                self.clear_v4();
            }
            self.still = true;
            self.reaction = 0.;
            return (0., 0.);
        }
        let last = if self.full_steps == 0 { self.low } else { self.cut };
        let mut impact = 0.;
        let (striking, knock) = self.hammer.advance(self.dt);
        // An open wire at rest stays at rest until something drives it: under the sustain
        // pedal most of the keyboard is open and still.
        if self.still && !striking && global == 0. {
            self.reaction = 0.;
            return (0., knock);
        }
        self.still = false;
        if striking {
            for _ in 0..SUB {
                impact += self.contact();
            }
        }
        // Rank-one loss at each bridge and a second one across open courses.
        // Apply both to the same previous state, then compute the next force.
        let local = self.dt * self.force;
        let common = self.dt * global;
        let most = self.relative.iter().fold(0f64, |a, &b| a.max(b));
        // Below this stretch the phantoms have faded far under the note: skip the pair sums,
        // and let the longitudinal modes ring down on their own.
        let collect = self.long_out != 0. && !self.long.is_empty() && most > STRETCH_FLOOR;
        let ringing = collect || (self.long_out != 0. && self.long_active);
        // The stretch moves with the note's envelope, so between pair sums it is measured
        // every BEND_EVERY samples and the pitch follows that.
        self.tick = (self.tick + 1) % BEND_EVERY;
        let measure = collect || self.tick == 0;
        if collect {
            self.q.fill(0.);
        }
        let mut slope2 = [0.; 3];
        let q = if collect { Some(&mut self.q[..]) } else { None };
        let mut run = Sweep { damper, slope2: &mut slope2, q };
        // The low modes also take the drive shared by every open course.
        let (low, high) = self.modes[..last].split_at_mut(self.low.min(last));
        let (low_first, low_rest) = low.split_at_mut(self.first.min(low.len()));
        let (first_sum, first_out) = run.modes(low_first, local + common, striking, measure);
        let (rest_sum, rest_out) = run.modes(low_rest, local + common, striking, measure);
        let (high_sum, high_out) = run.modes(high, local, striking, measure);
        let shared = first_sum + rest_sum;
        let sum = shared + high_sum;
        let mut upper = rest_out + high_out;
        if self.full_steps > 0 && self.attack_gain > 0. {
            self.attack_age += self.dt;
            upper *= 1. - self.attack_gain * (-self.attack_age / 0.26).exp();
        }
        let mut output = first_out + upper;
        if !measure {
            if ringing {
                output += self.longitudinal(self.mean, false);
            }
            return self.finish(sum, shared, output, impact, knock);
        }
        // Mean extra tension of each wire: EA/4 sum (n pi/L)^2 q_n^2.
        let mut stretch_force = 0.;
        for (r, s2) in self.relative.iter_mut().zip(slope2).take(self.design.wires) {
            let dt_j = 0.25 * self.ea * s2;
            stretch_force += dt_j;
            *r = dt_j / self.tension;
        }
        self.mean = stretch_force;
        if self.tick == 0 {
            self.bend();
        }
        if ringing {
            output += self.longitudinal(stretch_force, collect);
        }
        self.finish(sum, shared, output, impact, knock)
    }

    /// Stretching raises the tension of the whole wire, and with it every partial: turns each
    /// mode's rotation a little further (to first order in the small angle), following the
    /// stretch smoothly. Only every BEND_EVERY samples: the glide is slow, the loop is not.
    fn bend(&mut self) {
        let mut moved = false;
        for (b, r) in self.bent.iter_mut().zip(self.relative) {
            let goal = r * self.stretch;
            let next = *b + (goal - *b) * self.bend_rate;
            // Under a thousandth of a cent the glide is not worth the turn.
            let next = if next.abs() < 1e-9 && goal.abs() < 1e-9 { 0. } else { next };
            moved |= next != *b;
            *b = next;
        }
        if !moved {
            return;
        }
        for (m, v) in self.modes[..self.cut].iter_mut().zip(&self.voices) {
            let d = v.glide * self.bent[v.wire as usize];
            m.full = Rotation { c: v.base.c - v.base.s * d, s: v.base.s + v.base.c * d };
        }
    }

    fn finish(&mut self, sum: f64, shared: f64, mut output: f64, impact: f64, knock: f64) -> (f64, f64) {
        self.force = sum;
        self.shared = shared;
        for d in &mut self.duplex {
            let re = d.c * d.re - d.s * d.im + d.feed * sum;
            d.im = d.s * d.re + d.c * d.im;
            d.re = re;
            output += d.gain * d.re;
        }
        // Impulse accumulated over all contact substeps -> average force.
        self.reaction = impact / self.dt * self.body_drive;
        (output, knock)
    }

    /// Tension at the bridge from longitudinal motion, in output units.
    /// The squared slope drives longitudinal mode k through pairs of partials whose
    /// numbers differ (or sum) by k: the phantom partials at f_m + f_n.
    fn longitudinal(&mut self, mean: f64, pairs: bool) -> f64 {
        let nq = self.nq;
        let dt = self.dt;
        let mut force = mean;
        let mut energy = 0.;
        for (idx, l) in self.long.iter_mut().enumerate() {
            let k = idx + 1;
            let d = if pairs {
                let s = &self.q;
                let diff: f64 = s.iter().zip(s.iter().skip(k)).map(|(a, b)| a * b).sum();
                let mut sum = 0.;
                for m in 1..k {
                    if m <= nq && k - m <= nq {
                        sum += s[m - 1] * s[k - m - 1];
                    }
                }
                2. * diff + sum
            } else {
                0.
            };
            let drive = l.gain * d;
            l.w += dt * drive / l.omega;
            let xi = l.rot.c * l.xi + l.rot.s * l.w;
            l.w = l.rot.c * l.w - l.rot.s * l.xi;
            l.xi = xi;
            // Only the dynamic part: the static part of every mode sums to the mean tension.
            force += l.bridge * (l.xi - drive / (l.omega * l.omega));
            energy += l.xi * l.xi + l.w * l.w;
        }
        self.long_active = energy > 1e-26;
        // A one-pole high-pass removes the slow swell of the mean tension.
        let y = self.hp_coef * (self.hp[1] + force - self.hp[0]);
        self.hp = [force, y];
        y * self.long_out
    }

    fn contact(&mut self) -> f64 {
        let h = &mut self.hammer;
        let w = self.design.wires;
        let dt = self.dt / SUB as f64;
        let mut pos = [0.; 3];
        let mut vel = [0.; 3];
        for (row, voices) in self.modes[..self.cut].chunks_exact(w).zip(self.voices.chunks_exact(w)) {
            for (j, (m, c)) in row.iter().zip(voices).enumerate() {
                pos[j] += (m.x * c.send + c.loss_x * c.loss_send) * c.at_hammer;
                vel[j] += (m.v * c.send + c.loss_v * c.loss_send) * c.shape;
            }
        }
        let mut impulse = [0.; 3];
        for j in 0..h.contacts {
            // Minute wire-height differences keep unisons from being struck in exact lockstep.
            let c = (h.y - pos[j] - self.contact_height[j]) * 2000.;
            if c > 0. {
                // Compression-only felt with velocity-dependent hysteresis.
                let viscous = (1. + 0.085 * (h.speed - vel[j])).clamp(0., 2.);
                impulse[j] = dt * h.felt * self.wire_felt[j] * c.powf(self.design.felt_exponent) * viscous;
            }
        }
        let total = impulse[0] + impulse[1] + impulse[2];
        h.impulse(dt, total, self.design.hammer_kg);
        for (row, voices) in self.modes[..self.cut].chunks_exact_mut(w).zip(self.voices.chunks_exact_mut(w)) {
            for (j, (m, c)) in row.iter_mut().zip(voices).enumerate() {
                let inc = impulse[j] * c.shape;
                let b = c.loss_v + inc * c.loss_send;
                let u = c.loss_x;
                c.loss_x = c.sub.c * u + c.sub.s * b;
                c.loss_v = c.sub.c * b - c.sub.s * u;
                let v = m.v + inc * c.send;
                let x = m.x;
                m.x = c.sub.c * x + c.sub.s * v;
                m.v = c.sub.c * v - c.sub.s * x;
            }
        }
        total
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn course(k: u8) -> Course {
        Course::new(Scale::grand(k, 440.).unwrap(), &Config::default())
    }
    fn energy(c: &Course) -> f64 {
        c.modes.iter().map(|m| 0.5 * (m.x * m.x + m.v * m.v)).sum()
    }
    #[test]
    fn a_wound_pair_detunes_each_partial_its_own_way_around_a_steady_centre() {
        // D#2, two wires: the offsets cancel, leave the fundamental and differ between partials.
        assert_eq!(unison_scatter(39, 1, 2), [0.; 3]);
        let offsets: Vec<f64> = (2..20).map(|n| unison_scatter(39, n, 2)[0]).collect();
        for n in 2..20 {
            let [a, b, c] = unison_scatter(39, n, 2);
            assert!((a + b + c).abs() < 1e-12 && a.abs() <= 0.9);
        }
        let flips = offsets.windows(2).filter(|w| w[0].signum() != w[1].signum()).count();
        assert!(flips >= 4, "the sign changes along the partials: {offsets:?}");
        // One wire, and the plain trichords, stay as they were.
        assert_eq!(unison_scatter(27, 5, 1), [0.; 3]);
        assert_eq!(unison_scatter(60, 5, 3), [0.; 3]);
    }

    #[test]
    fn sympathetic_octave_rings_when_lifted() {
        let mut bass = course(48);
        let mut octave = course(60);
        let mut unrelated = course(61);
        let mut closed = course(60);
        bass.strike(95, false, 1.);
        let mut shared = 0.;
        for _ in 0..9600 {
            bass.step(0., shared);
            octave.step(1., shared);
            unrelated.step(1., shared);
            closed.step(0., shared);
            shared = 0.19 * (bass.shared() + octave.shared() + unrelated.shared());
        }
        assert!(energy(&octave) > 10. * energy(&unrelated));
        assert!(energy(&octave) > 1e-10);
        assert_eq!(energy(&closed), 0.);
    }
    #[test]
    fn restrike_keeps_wire_state_and_free_hammer_rebounds() {
        for k in [21, 40, 60, 74, 96, 108] {
            let mut c = course(k);
            c.strike(80, false, 1.);
            let available = 0.5 * c.design.hammer_kg * c.hammer.speed.powi(2);
            for _ in 0..1000 {
                c.step(0., 0.);
            }
            let e = energy(&c);
            assert!(e > 1e-8 && e < available, "key {k}: {e} / {available}");
            assert!(c.hammer.speed < 0.);
            c.release(75);
            c.strike(64, false, 1.);
            assert_eq!(energy(&c), e);
        }
    }
}
