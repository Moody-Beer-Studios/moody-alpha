use super::model::{Config, Room};
use std::f64::consts::{PI, TAU};

/// A peak-normalised resonant band of the spruce plate.
struct Band {
    b: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
    side: f64,
}
impl Band {
    fn new(hz: f64, q: f64, gain: f64, side: f64, fs: f64) -> Self {
        let (s, c) = (TAU * hz / fs).sin_cos();
        let alpha = s / (2. * q);
        Self { b: gain * alpha / (1. + alpha), a1: 2. * c / (1. + alpha), a2: (alpha - 1.) / (1. + alpha), z1: 0., z2: 0., side }
    }
    fn clear(&mut self) {
        self.z1 = 0.;
        self.z2 = 0.;
    }
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b * x + self.z1;
        self.z1 = self.a1 * y + self.z2;
        self.z2 = self.a2 * y - self.b * x;
        y
    }
}
/// The bridge's own mobility: the plate's modes and the rear duplex, driven by the strings' force and read
/// back into them, so the board keeps exciting open wires after a strike. From the other model's v4.
pub(super) struct Bridge {
    modes: Vec<Band>,
    duplex: Vec<Band>,
    pub radiation: [f64; 2],
}
impl Bridge {
    pub fn new(cfg: &Config) -> Self {
        let fs = cfg.sample_rate as f64;
        let mut modes = Board::new(cfg).modes;
        for b in &mut modes {
            b.b *= 0.42;
        }
        let duplex = (55..=88)
            .map(|k| {
                let f = cfg.a4 * 2f64.powf((k as f64 - 69.) / 12.);
                let ratio = 5.1 - 0.051 * (k - 55) as f64 + 0.065 * (k as f64 * 1.93).cos();
                Band::new(f * ratio, 170., 0.17, if k % 2 == 0 { 1. } else { -1. }, fs)
            })
            .collect();
        Self { modes, duplex, radiation: [0.; 2] }
    }
    pub fn clear(&mut self) {
        self.modes.iter_mut().chain(&mut self.duplex).for_each(Band::clear);
        self.radiation = [0.; 2];
    }
    /// The force the strings feel back for `force` from them.
    pub fn step(&mut self, force: f64) -> f64 {
        let (mut velocity, mut edge) = (0., 0.);
        for b in self.modes.iter_mut().chain(&mut self.duplex) {
            let v = b.run(force);
            velocity += v;
            edge += v * b.side;
        }
        self.radiation = [0.13 * (velocity + edge), 0.13 * (velocity - edge)];
        0.70 * force + 0.60 * velocity
    }
}
struct Board {
    modes: Vec<Band>,
    hp: [f64; 2],
    lp: [f64; 2],
    bass: f64,
    treble: f64,
}
impl Board {
    fn new(cfg: &Config) -> Self {
        let fs = cfg.sample_rate as f64;
        let mut modes = Vec::new();
        // Simply supported orthotropic plate with effective rib reinforcement.
        let h = cfg.board_thickness_mm * 0.001;
        let rigidity = h.powi(3) / 12.;
        let dx = 11.2e9 * rigidity;
        let dy = 2.1e9 * rigidity;
        let shear = 0.73 * (dx * dy).sqrt();
        let mass = 455. * h + 1.35;
        for i in 1..=12 {
            for j in 1..=10 {
                let x = PI * i as f64 / 1.53;
                let y = PI * j as f64 / 1.09;
                let w2 = (dx * x.powi(4) + 2. * shear * x * x * y * y + dy * y.powi(4)) / mass;
                let hz = (w2.sqrt() / TAU).hypot(73.);
                if hz > 1900. {
                    continue;
                }
                let side = if i % 2 == 0 { -1. } else { 1. };
                let gain = (x * 0.57).sin().powi(2) * (y * 0.43).sin().powi(2);
                modes.push(Band::new(hz, 14. + 6. * (x + y).cos(), gain * 1.22 / (1. + (hz / 850.).powi(2)), side, fs));
            }
        }
        Self { modes, hp: [0.; 2], lp: [0.; 2], bass: coef(78., fs), treble: coef(3700., fs) }
    }
    fn step(&mut self, input: [f64; 2]) -> [f64; 2] {
        let mut out = input;
        for m in &mut self.modes {
            let u = m.run(input[0] + m.side * input[1]);
            out[0] += u;
            out[1] += m.side * u;
        }
        for (i, s) in out.iter_mut().enumerate() {
            self.hp[i] += self.bass * (*s - self.hp[i]);
            self.lp[i] += self.treble * (*s - self.hp[i] - self.lp[i]);
            *s = self.lp[i];
        }
        out
    }
}
fn coef(f: f64, fs: f64) -> f64 {
    1. - (-TAU * f / fs).exp()
}

struct Path {
    /// Gain before the room's mix; the mix scales the reflections only.
    base: f64,
    reflected: bool,
    channel: usize,
    tap: usize,
    frac: f64,
    gain: f64,
    alpha: f64,
    air: f64,
}
struct Emitter {
    samples: Vec<f64>,
    cursor: usize,
    paths: Vec<Path>,
}
impl Emitter {
    fn new(side: f64, cfg: &Config) -> Self {
        let fs = cfg.sample_rate as f64;
        let [w, d, h] = cfg.room.dimensions_m;
        let source = [0.49 * w + side * 0.50, 0.44 * d, 0.95];
        let mut paths = Vec::new();
        let mut size = 2;
        for channel in 0..2 {
            let sign = 2. * channel as f64 - 1.;
            let mic = [0.49 * w + sign * cfg.mics.spacing_m * 0.5, source[1] - cfg.mics.distance_m, 0.95 + cfg.mics.height_m];
            for reflection in 0..7 {
                let mut image = source;
                if reflection != 0 {
                    let axis = (reflection - 1) / 2;
                    let wall = if reflection % 2 == 1 { 0. } else { [w, d, h][axis] };
                    image[axis] = 2. * wall - source[axis];
                }
                let [x, y, z] = [image[0] - mic[0], image[1] - mic[1], image[2] - mic[2]];
                let dist = (x * x + y * y + z * z).sqrt();
                let angle = cfg.mics.angle_deg.to_radians() * 0.5;
                let tilt = cfg.mics.height_m.atan2(cfg.mics.distance_m);
                let dot = ((x * sign * angle.sin() + y * angle.cos()) * tilt.cos() - z * tilt.sin()) / dist;
                let pattern = 1. - cfg.mics.cardioid * 0.5 * (1. - dot);
                let (wall, hz) = match reflection {
                    0 => (1., 17000.),
                    5 => (0.53, 6200.),
                    _ => (0.65, 4500. * (1. - 0.65 * cfg.room.absorption)),
                };
                let delay = fs * dist / 343.;
                size = size.max(delay as usize + 2);
                paths.push(Path {
                    base: wall * pattern / dist,
                    reflected: reflection != 0,
                    channel,
                    tap: delay as usize,
                    frac: delay.fract(),
                    gain: wall * pattern / dist * if reflection == 0 { 1. } else { cfg.room.mix },
                    alpha: coef(hz, fs),
                    air: 0.,
                });
            }
        }
        Self { samples: vec![0.; size.next_power_of_two()], cursor: 0, paths }
    }
    fn step(&mut self, input: f64, out: &mut [f64; 2]) {
        let mask = self.samples.len() - 1;
        self.samples[self.cursor] = input;
        for p in &mut self.paths {
            let i = self.cursor.wrapping_sub(p.tap) & mask;
            let x = self.samples[i] + p.frac * (self.samples[i.wrapping_sub(1) & mask] - self.samples[i]);
            p.air += p.alpha * (x - p.air);
            out[p.channel] += p.gain * p.air;
        }
        self.cursor = (self.cursor + 1) & mask;
    }
}

struct Line {
    buf: Vec<f64>,
    pos: usize,
    gain: f64,
    low: f64,
}
struct Field {
    lines: [Line; 8],
    alpha: f64,
    mix: f64,
}
impl Field {
    fn new(room: Room, fs: f64) -> Self {
        let volume = room.dimensions_m.iter().product::<f64>();
        let lengths = [31.1, 37.7, 41.3, 47.9, 53.3, 59.9, 67.1, 73.7];
        let lines = lengths.map(|ms| {
            let s = ms * 0.001 * (volume / 360.).cbrt();
            let len = (s * fs) as usize | 1;
            Line { buf: vec![0.; len], pos: 0, gain: 10f64.powf(-3. * len as f64 / (fs * room.rt60)), low: 0. }
        });
        Self { lines, alpha: coef(13500. - 11500. * room.absorption, fs), mix: room.mix * 0.21 }
    }
    fn step(&mut self, src: [f64; 2], out: &mut [f64; 2]) {
        // Eight-line FDN. I - 2uuᵀ is orthogonal for unit u.
        let mut sum = 0.;
        let mut taps = [0.; 8];
        for (l, t) in self.lines.iter_mut().zip(&mut taps) {
            l.low += self.alpha * (l.buf[l.pos] - l.low);
            *t = l.low * l.gain;
            sum += *t;
        }
        for (i, l) in self.lines.iter_mut().enumerate() {
            l.buf[l.pos] = taps[i] - 0.25 * sum + if i & 2 == 0 { src[i & 1] } else { -src[i & 1] };
            out[i & 1] += self.mix * taps[i] * if i & 4 == 0 { 1. } else { -1. };
            l.pos += 1;
            if l.pos == l.buf.len() {
                l.pos = 0;
            }
        }
    }
}

pub(crate) struct Acoustics {
    board: Board,
    wood: super::wood::Wood,
    frame: [Band; 17],
    emitters: [Emitter; 2],
    field: Field,
    rng: u32,
    action: [f64; 2],
    decay: f64,
    knock: Band,
    rustle: Band,
    pub mechanical: f64,
}
impl Acoustics {
    pub fn new(cfg: &Config) -> Self {
        let fs = cfg.sample_rate as f64;
        Self {
            board: Board::new(cfg),
            wood: super::wood::Wood::new(cfg),
            // Approximate impact transmission through the frame into the board.
            // (resonance Hz, Q, signed gain, symmetric/antisymmetric)
            frame: [
                (131., 20., -0.86, 1.),
                (186., 27., 0.81, -1.),
                (295., 44., -0.93, 1.),
                (408., 59., 0.87, -1.),
                (105., 9., 0.33, 1.),
                (149., 12., 0.4, 1.),
                (203., 21., -0.35, -1.),
                (246., 27., 0.46, 1.),
                (337., 37., -0.39, 1.),
                (472., 50., 0.36, -1.),
                (278., 13., 0.78, -1.),
                (318., 17., 1., 1.),
                (387., 18., 0.64, -1.),
                (431., 19., 1., 1.),
                (561., 22., -0.8, -1.),
                (729., 23., -0.9, 1.),
                (988., 24., 0.4, -1.),
            ]
            .map(|(f, q, g, s)| Band::new(f, q, g, s, fs)),
            emitters: [-1., 1.].map(|s| Emitter::new(s, cfg)),
            field: Field::new(cfg.room, fs),
            rng: 2129,
            action: [0.; 2],
            decay: (-1. / (0.024 * fs)).exp(),
            knock: Band::new(167., 1.8, 1., 1., fs),
            rustle: Band::new(1750., 1.1, 0.185, 1., fs),
            mechanical: cfg.mechanical,
        }
    }
    /// The level of the reflections and the diffuse tail, 0 to 1. The direct paths stay.
    pub fn set_mix(&mut self, mix: f64) {
        for e in &mut self.emitters {
            for p in &mut e.paths {
                p.gain = if p.reflected { p.base * mix } else { p.base };
            }
        }
        self.field.mix = mix * 0.21;
    }
    pub fn clear(&mut self) {
        for band in self.board.modes.iter_mut().chain(&mut self.frame).chain([&mut self.knock, &mut self.rustle]) {
            band.z1 = 0.;
            band.z2 = 0.;
        }
        self.wood.clear();
        self.board.hp = [0.; 2];
        self.board.lp = [0.; 2];
        for e in &mut self.emitters {
            e.cursor = 0;
            e.samples.fill(0.);
            for p in &mut e.paths {
                p.air = 0.;
            }
        }
        for l in &mut self.field.lines {
            l.buf.fill(0.);
            l.pos = 0;
            l.low = 0.;
        }
        self.action = [0.; 2];
        self.rng = 2129;
    }
    pub fn noise(&mut self, strength: f64, pan: f64) {
        self.action[0] += strength * (1. - pan);
        self.action[1] += strength * pan;
    }
    pub fn step(&mut self, mut src: [f64; 2], reaction: [f64; 2]) -> [f64; 2] {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        let noise = (self.rng as i32 as f64) / 2147483648.;
        let r = self.mechanical * (self.knock.run(noise) + self.rustle.run(noise));
        for (x, a) in src.iter_mut().zip(&mut self.action) {
            *x += r * *a;
            *a *= self.decay;
        }
        for mode in &mut self.frame {
            let v = mode.run(reaction[0] + mode.side * reaction[1]);
            src[0] += v;
            src[1] += mode.side * v;
        }
        let board = self.board.step(src);
        let mut out = [0.; 2];
        for (emitter, s) in self.emitters.iter_mut().zip(board) {
            emitter.step(s, &mut out);
        }
        let mut out = self.wood.radiate(out);
        self.field.step(board, &mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bridge_rings_on_after_its_drive_stops_and_a_clear_silences_it() {
        let mut bridge = Bridge::new(&Config::default());
        bridge.step(1.);
        let first = (0..480).map(|_| bridge.step(0.).powi(2)).sum::<f64>();
        for _ in 0..24000 {
            bridge.step(0.);
        }
        let last = (0..480).map(|_| bridge.step(0.).powi(2)).sum::<f64>();
        assert!(first > 1e-7 && last < 1e-4 * first, "{first} then {last}");
        bridge.clear();
        assert_eq!(bridge.step(0.), 0.);
        assert_eq!(bridge.radiation, [0.; 2]);
    }
}
