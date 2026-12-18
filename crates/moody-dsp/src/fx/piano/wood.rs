//! Short, dispersive paths from the back and rim of the piano. Opposite
//! edge radiation is allowed to cancel in mono. The direct path stays intact.
use super::model::Config;

struct Scatter {
    buf: Box<[f64]>,
    cursor: usize,
    reflect: f64,
}
impl Scatter {
    fn new(ms: f64, fs: f64, reflect: f64) -> Self {
        Self { buf: vec![0.; (ms * 0.001 * fs).round() as usize].into_boxed_slice(), cursor: 0, reflect }
    }
    fn step(&mut self, x: f64) -> f64 {
        let delayed = self.buf[self.cursor];
        let y = delayed - self.reflect * x;
        self.buf[self.cursor] = x + self.reflect * y;
        self.cursor += 1;
        if self.cursor == self.buf.len() {
            self.cursor = 0
        }
        y
    }
}

pub(super) struct Wood {
    paths: [Scatter; 6],
    width: f64,
    low: f64,
    alpha: f64,
}
impl Wood {
    pub fn new(cfg: &Config) -> Self {
        let fs = cfg.sample_rate as f64;
        let m = cfg.mics;
        let incidence = m.cardioid * (m.angle_deg.to_radians() * 0.5).sin();
        let width = (1.52 * m.spacing_m + 0.33 * incidence).min(0.61);
        let speed = (8.5 / cfg.board_thickness_mm).sqrt();
        let paths = [(0.87, 0.), (1.63, 0.51), (2.93, -0.59), (3.89, 0.57), (5.27, -0.49), (7.13, 0.46)]
            .map(|(ms, r)| Scatter::new(ms * speed, fs, r));
        Self { paths, width, low: 0., alpha: 1. - (-std::f64::consts::TAU * 4600. / fs).exp() }
    }
    pub fn radiate(&mut self, direct: [f64; 2]) -> [f64; 2] {
        let mid = 0.5 * (direct[0] + direct[1]);
        self.low += self.alpha * (mid - self.low);
        let mut scattered = self.low;
        for path in &mut self.paths {
            scattered = path.step(scattered);
        }
        let side = self.width * scattered;
        let body = 0.16 * scattered;
        [0.86 * direct[0] + body + side, 0.86 * direct[1] + body - side]
    }
    pub fn clear(&mut self) {
        self.low = 0.;
        for path in &mut self.paths {
            path.buf.fill(0.);
            path.cursor = 0;
        }
    }
}
