//! A tuner: what passes is listened to for its pitch, which the window shows as a note and
//! cents off it. The sum of the sides is filtered and decimated to about 12 kHz (enough for a
//! guitar's or a voice's fundamental, and a quarter of the work), and every 30 ms the last
//! 85 ms of it are searched by YIN (de Cheveigné and Kawahara, JASA 111(4), 2002): the
//! difference of the sound with itself a lag later, normalised by its running mean, whose
//! first dip under a threshold is the period, refined between lags by a parabola. All on the
//! audio thread into buffers made beforehand: a search is a few hundred thousand
//! multiplications, a fraction of a millisecond.

use super::svf::{Coefs, FilterKind, Svf};
use super::{Fx, ParamDesc, Readout, Unit};
use std::sync::Arc;

pub const REFERENCE: u32 = 0;
pub const MUTE: u32 = 1;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(REFERENCE, "reference", "Reference", 415.0, 466.0, 440.0, Unit::Hz),
    ParamDesc::new(MUTE, "mute", "Mute", 0.0, 1.0, 0.0, Unit::Toggle),
];

/// The readout's values: the pitch heard, Hz (0 while none is), how clearly (0 to 1), and
/// the level it heard, dB.
pub const HZ: usize = 0;
pub const CLARITY: usize = 1;
pub const LEVEL: usize = 2;

/// The range it finds: a five-string bass's low B to above a soprano.
pub const LOWEST_HZ: f64 = 30.0;
pub const HIGHEST_HZ: f64 = 1500.0;
/// The rate it listens at, roughly: the decimation is the nearest whole factor.
const LISTEN_RATE: f64 = 12_000.0;
/// The stretch compared with itself, and how often a search is made, seconds.
const WINDOW_SECS: f64 = 0.085;
const EVERY_SECS: f64 = 0.03;
/// A dip under this is a period; with none, the deepest under `LOOSE` is taken as one heard
/// less clearly.
const THRESHOLD: f32 = 0.15;
const LOOSE: f32 = 0.35;
/// Under this level, dB, nothing is heard.
const SILENCE_DB: f32 = -60.0;

/// The note `hz` is nearest to, as a MIDI number (69 is A4), and how far off it is, cents.
pub fn note_of(hz: f64, reference: f64) -> (i32, f64) {
    let midi = 69.0 + 12.0 * (hz / reference).log2();
    let note = midi.round();
    (note as i32, (midi - note) * 100.0)
}

/// The pitch of MIDI note `note` at `reference`.
pub fn hz_of(note: i32, reference: f64) -> f64 {
    reference * 2f64.powf((note - 69) as f64 / 12.0)
}

/// A note's name and its octave: 40 is E and 2.
pub fn name_of(note: i32) -> (&'static str, i32) {
    const NAMES: [&str; 12] = ["C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B"];
    (NAMES[note.rem_euclid(12) as usize], note.div_euclid(12) - 1)
}

/// The pitch of `x` at `rate`, and how clearly it was heard (1 − the dip's depth), or None:
/// YIN over all of `x` but the longest lag, with `d` as room for the differences (at least
/// as long as the longest lag + 2).
pub fn yin(x: &[f32], rate: f64, d: &mut [f32]) -> Option<(f64, f32)> {
    let shortest = (rate / HIGHEST_HZ).floor().max(2.0) as usize;
    let longest = (rate / LOWEST_HZ).ceil() as usize;
    let window = x.len().checked_sub(longest + 1)?;
    if window < longest || d.len() < longest + 2 {
        return None;
    }
    // The difference and its cumulative mean normalisation (YIN's steps 2 and 3).
    d[0] = 1.0;
    let mut sum = 0.0f32;
    for tau in 1..=longest + 1 {
        let (a, b) = (&x[..window], &x[tau..tau + window]);
        let diff: f32 = a.iter().zip(b).map(|(p, q)| (p - q) * (p - q)).sum();
        sum += diff;
        d[tau] = if sum > 0.0 { diff * tau as f32 / sum } else { 1.0 };
    }
    // The first dip under the threshold, followed down to its foot (step 4); else the deepest.
    let mut found = None;
    let mut tau = shortest;
    while tau <= longest {
        if d[tau] < THRESHOLD {
            while tau < longest && d[tau + 1] < d[tau] {
                tau += 1;
            }
            found = Some(tau);
            break;
        }
        tau += 1;
    }
    let tau = match found {
        Some(tau) => tau,
        None => {
            let deepest = (shortest..=longest).min_by(|a, b| d[*a].total_cmp(&d[*b]))?;
            if d[deepest] > LOOSE {
                return None;
            }
            deepest
        }
    };
    // Between lags, by a parabola through the dip and its neighbours in the raw difference
    // (step 5), which the normalisation would bend.
    let raw = |t: usize| -> f64 { x[..window].iter().zip(&x[t..t + window]).map(|(p, q)| ((p - q) * (p - q)) as f64).sum() };
    let (a, b, c) = (raw(tau - 1), raw(tau), raw(tau + 1));
    let bend = a - 2.0 * b + c;
    let shift = if bend > 0.0 { (0.5 * (a - c) / bend).clamp(-1.0, 1.0) } else { 0.0 };
    Some((rate / (tau as f64 + shift), (1.0 - d[tau]).clamp(0.0, 1.0)))
}

pub struct Tuner {
    rate: f64,
    mute: bool,
    /// Every how many frames one is kept, and the filter before that.
    factor: usize,
    lowpass: Coefs,
    filters: [Svf; 2],
    phase: usize,
    /// The decimated sound, a ring, and how many have come since the last search.
    ring: Vec<f32>,
    at: usize,
    since: usize,
    every: usize,
    window: Vec<f32>,
    d: Vec<f32>,
    readout: Arc<Readout>,
}

impl Default for Tuner {
    fn default() -> Self {
        let mut t = Self {
            rate: 48_000.0,
            mute: false,
            factor: 4,
            lowpass: Coefs::THROUGH,
            filters: [Svf::default(); 2],
            phase: 0,
            ring: Vec::new(),
            at: 0,
            since: 0,
            every: 1,
            window: Vec::new(),
            d: Vec::new(),
            readout: Arc::new(Readout::new(3, 0)),
        };
        t.prepare(48_000.0, 0);
        t
    }
}

impl Tuner {
    fn listen_rate(&self) -> f64 {
        self.rate / self.factor as f64
    }

    fn search(&mut self) {
        let len = self.window.len();
        for (k, slot) in self.window.iter_mut().enumerate() {
            *slot = self.ring[(self.at + self.ring.len() - len + 1 + k) % self.ring.len()];
        }
        let mean_square = self.window.iter().map(|x| x * x).sum::<f32>() / len as f32;
        let level = 10.0 * mean_square.max(1e-20).log10();
        self.readout.set(LEVEL, level);
        let heard = if level < SILENCE_DB { None } else { yin(&self.window, self.listen_rate(), &mut self.d) };
        let (hz, clarity) = heard.map_or((0.0, 0.0), |(hz, c)| (hz as f32, c));
        self.readout.set(HZ, hz);
        self.readout.set(CLARITY, clarity);
    }
}

impl Tuner {
    /// One sample to listen to (what the Synth uses it for).
    #[inline]
    pub(crate) fn listen(&mut self, s: f32) {
        // Two sections: 24 dB an octave above 0.4 of the rate it listens at.
        let s = self.filters[0].tick(&self.lowpass, s);
        let s = self.filters[1].tick(&self.lowpass, s);
        self.phase += 1;
        if self.phase < self.factor {
            return;
        }
        self.phase = 0;
        let mask = self.ring.len() - 1;
        self.at = (self.at + 1) & mask;
        self.ring[self.at] = s;
        self.since += 1;
        if self.since >= self.every {
            self.since = 0;
            self.search();
        }
    }

    /// The pitch last heard, Hz, 0 while none is.
    pub(crate) fn heard(&self) -> f32 {
        self.readout.get(HZ)
    }
}

impl Fx for Tuner {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        self.factor = ((rate / LISTEN_RATE).round() as usize).max(1);
        let listen = self.listen_rate();
        self.lowpass = if self.factor > 1 {
            Coefs::new(FilterKind::Lowpass, 0.4 * listen, std::f64::consts::FRAC_1_SQRT_2, 0.0, rate)
        } else {
            Coefs::THROUGH
        };
        let longest = (listen / LOWEST_HZ).ceil() as usize;
        let window = (WINDOW_SECS * listen) as usize + longest + 1;
        self.window = vec![0.0; window];
        self.ring = vec![0.0; window.next_power_of_two()];
        self.d = vec![0.0; longest + 2];
        self.every = ((EVERY_SECS * listen) as usize).max(1);
        self.reset();
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        for (x, y) in l.iter().zip(r.iter()) {
            self.listen(0.5 * (x + y));
        }
        if self.mute {
            l.fill(0.0);
            r.fill(0.0);
        }
    }

    fn reset(&mut self) {
        self.filters = [Svf::default(); 2];
        self.ring.fill(0.0);
        self.phase = 0;
        self.since = 0;
        self.readout.set(HZ, 0.0);
        self.readout.set(CLARITY, 0.0);
        self.readout.set(LEVEL, -200.0);
    }

    fn idle(&mut self) {
        self.readout.set(HZ, 0.0);
        self.readout.set(LEVEL, -200.0);
    }

    fn set_param(&mut self, id: u32, value: f64) {
        if id == MUTE {
            self.mute = value >= 0.5;
        }
    }

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }
}
