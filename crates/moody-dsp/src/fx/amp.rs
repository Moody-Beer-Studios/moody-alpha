//! A guitar amp: Moody's own voices, or a capture played from a `.nam` file (neural amp
//! modeller, through nam-rs).
//!
//! A voice is a preamp of one to three gain stages at twice the rate (tanh leaning to one
//! side, as a triode clips unevenly, a coupling high-pass and a little darkening between
//! them), a tone stack (bass, mid, treble), and a power stage: presence lifts its top, and
//! sag lowers its gain while it is played hard and lets it come back, as a rectifier whose
//! supply droops. Clean is one stage and clips only when hit; Crunch two; Lead three, with
//! the lows cut tighter before them.
//!
//! A capture is played by nam-rs, made off the audio thread when the slot's file is read.
//! Gain is the level into it (±12 dB about 50 %) and the tone stack follows it; sag is the
//! capture's own. A capture made at another rate than the engine's is played through a
//! short resampler each way, about 0.7 ms, which is reported as latency; Moody's voices are
//! then held back as long, so that the latency stays what it was when prepared.

use super::oversample::Oversampler;
use super::svf::{Coefs, FilterKind, Svf};
use super::{Fx, Glide, ParamDesc, Readout, Unit, flush, pole};
use crate::db_to_gain;
use crate::resample::{Kernel, Quality};
use nam_rs::{Model, NamModel};
use std::f64::consts::{FRAC_1_SQRT_2, TAU};
use std::sync::Arc;

pub const MODEL: u32 = 0;
pub const GAIN: u32 = 1;
pub const BASS: u32 = 2;
pub const MID: u32 = 3;
pub const TREBLE: u32 = 4;
pub const PRESENCE: u32 = 5;
pub const SAG: u32 = 6;
pub const OUTPUT: u32 = 7;

pub const MODELS: &[&str] = &["Moody Clean", "Moody Crunch", "Moody Lead", "Moody Bass", "Capture"];
/// The model that is the slot's `.nam` file.
pub const CAPTURE: usize = 4;

pub const PARAMS: &[ParamDesc] = &[
    ParamDesc::new(MODEL, "model", "Model", 0.0, 4.0, 1.0, Unit::Choice(MODELS)),
    ParamDesc::new(GAIN, "gain", "Gain", 0.0, 100.0, 55.0, Unit::Percent),
    ParamDesc::new(BASS, "bass", "Bass", 0.0, 100.0, 50.0, Unit::Percent),
    ParamDesc::new(MID, "mid", "Mid", 0.0, 100.0, 60.0, Unit::Percent),
    ParamDesc::new(TREBLE, "treble", "Treble", 0.0, 100.0, 55.0, Unit::Percent),
    ParamDesc::new(PRESENCE, "presence", "Presence", 0.0, 100.0, 40.0, Unit::Percent),
    ParamDesc::new(SAG, "sag", "Sag", 0.0, 100.0, 30.0, Unit::Percent),
    ParamDesc::new(OUTPUT, "output", "Output", -24.0, 12.0, 0.0, Unit::Db),
];

/// The readout: how far sag has pulled the power stage down now (dB, 0 or under); whether
/// a capture was read (1) or not (0), its rate, and its kind (`KINDS`).
pub const SAG_DB: usize = 0;
pub const HAS_CAPTURE: usize = 1;
pub const CAPTURE_RATE: usize = 2;
pub const CAPTURE_KIND: usize = 3;
pub const KINDS: &[&str] = &["WaveNet", "LSTM", "Linear", "Slimmable", "Sequential"];

/// The kind of a capture by its architecture's name, as `KINDS` has it.
fn kind_of(architecture: &str) -> usize {
    match architecture {
        "WaveNet" => 0,
        "LSTM" => 1,
        "Linear" => 2,
        "SlimmableContainer" => 3,
        _ => 4,
    }
}

/// The capture's input is moved this far either way by gain, dB.
const CAPTURE_REACH_DB: f64 = 12.0;
/// A block at most this long goes through a capture at once.
const CHUNK: usize = 512;

/// The way into a capture made at another rate and back: windowed-sinc reads of what came
/// in at the capture's rate, and of what it gave at the engine's, each from a buffer that
/// keeps what the next reads need.
struct Stream {
    /// The capture's rate over the engine's.
    ratio: f64,
    into: Kernel,
    back: Kernel,
    input: Vec<f32>,
    /// The engine's frame that `input[0]` is.
    in_origin: i64,
    /// The capture's frames made.
    made: i64,
    output: Vec<f32>,
    /// The capture's frame that `output[0]` is.
    out_origin: i64,
    /// The engine's frames given.
    given: i64,
    latency: usize,
    block: Vec<f32>,
}

impl Stream {
    fn new(capture_rate: f64, rate: f64) -> Self {
        let ratio = capture_rate / rate;
        let into = Kernel::new(rate, capture_rate, Quality::Realtime);
        let back = Kernel::new(capture_rate, rate, Quality::Realtime);
        // A frame given at j reads the capture at (j − latency)·ratio and needs it made up to
        // half the back kernel past that; it is made up to half the in kernel before j.
        let latency = into.half_width() + ((back.half_width() + 2) as f64 / ratio).ceil() as usize + 1;
        let room = 4 * CHUNK + 8 * (into.half_width() + back.half_width()) + 64;
        Self {
            ratio,
            into,
            back,
            input: Vec::with_capacity(room),
            in_origin: 0,
            made: 0,
            output: Vec::with_capacity((room as f64 * ratio.max(1.0)) as usize + 64),
            out_origin: 0,
            given: 0,
            latency,
            block: Vec::with_capacity((CHUNK as f64 * ratio) as usize + 8),
        }
    }

    fn clear(&mut self) {
        self.input.clear();
        self.output.clear();
        (self.in_origin, self.made, self.out_origin, self.given) = (0, 0, 0, 0);
    }

    /// Plays `io` (at most `CHUNK` frames) through `model`, in place.
    fn run(&mut self, model: &mut Model, io: &mut [f32]) {
        self.input.extend_from_slice(io);
        let end = self.in_origin + self.input.len() as i64;
        let half_in = self.into.half_width() as i64;
        self.block.clear();
        loop {
            let at = self.made as f64 / self.ratio;
            if at.floor() as i64 + half_in >= end || self.block.len() == self.block.capacity() {
                break;
            }
            self.block.push(self.into.sample(&self.input, at - self.in_origin as f64));
            self.made += 1;
        }
        model.process_buffer(&mut self.block);
        self.output.extend_from_slice(&self.block);
        for (i, x) in io.iter_mut().enumerate() {
            let j = self.given + i as i64 - self.latency as i64;
            *x = if j < 0 { 0.0 } else { self.back.sample(&self.output, j as f64 * self.ratio - self.out_origin as f64) };
        }
        self.given += io.len() as i64;
        // What the next reads no longer need.
        let keep_in = (self.made as f64 / self.ratio).floor() as i64 - half_in - 2;
        let drop_in = (keep_in - self.in_origin).clamp(0, self.input.len() as i64) as usize;
        self.input.drain(..drop_in);
        self.in_origin += drop_in as i64;
        let next = ((self.given - self.latency as i64) as f64 * self.ratio).floor() as i64;
        let keep_out = next - self.back.half_width() as i64 - 2;
        let drop_out = (keep_out - self.out_origin).clamp(0, self.output.len() as i64) as usize;
        self.output.drain(..drop_out);
        self.out_origin += drop_out as i64;
    }
}

/// A capture, as it is played.
struct Capture {
    model: Box<Model>,
    rate: f64,
    kind: usize,
    stream: Option<Stream>,
}

/// A voice: the low cut before it (Hz), each stage's share of the gain, the gain at 0 and
/// 100 % (dB), and how far each stage leans.
struct Voice {
    low_cut: f64,
    stages: &'static [f64],
    gain_db: (f64, f64),
    lean: f64,
}

const VOICES: [Voice; 4] = [
    Voice { low_cut: 60.0, stages: &[1.0], gain_db: (-6.0, 18.0), lean: 0.1 },
    Voice { low_cut: 90.0, stages: &[0.55, 0.45], gain_db: (6.0, 38.0), lean: 0.2 },
    Voice { low_cut: 140.0, stages: &[0.4, 0.3, 0.3], gain_db: (18.0, 58.0), lean: 0.25 },
    // A bass amp: the lows kept whole, one stage that only growls when pushed.
    Voice { low_cut: 30.0, stages: &[1.0], gain_db: (-6.0, 24.0), lean: 0.05 },
];
const MOST_STAGES: usize = 3;
/// What comes out of a voice played all the way into its power stage, at 0 dB output: −12 dB.
const TRIM: f64 = 0.25;
/// The tone stack's turning points, Hz, and how far each knob reaches, dB either way.
const BASS_HZ: f64 = 120.0;
const MID_HZ: f64 = 650.0;
const TREBLE_HZ: f64 = 2500.0;
const PRESENCE_HZ: f64 = 4000.0;
const REACH_DB: f64 = 12.0;
/// How far sag at 100 % pulls the power stage down at most, and how quickly.
const MOST_SAG_DB: f64 = 9.0;
const SAG_SECS: (f64, f64) = (0.03, 0.25);

/// The tone stack and presence at these values (0 to 100 %), as coefficients.
pub fn tone_coefs(bass: f64, mid: f64, treble: f64, presence: f64, rate: f64) -> [Coefs; 4] {
    let db = |v: f64| (v / 100.0 - 0.5) * 2.0 * REACH_DB;
    [
        Coefs::new(FilterKind::LowShelf, BASS_HZ, FRAC_1_SQRT_2, db(bass), rate),
        Coefs::new(FilterKind::Bell, MID_HZ, 0.8, db(mid), rate),
        Coefs::new(FilterKind::HighShelf, TREBLE_HZ, FRAC_1_SQRT_2, db(treble), rate),
        Coefs::new(FilterKind::HighShelf, PRESENCE_HZ, FRAC_1_SQRT_2, presence / 100.0 * 8.0, rate),
    ]
}

/// One gain stage's state at twice the rate: its coupling high-pass and its darkening.
#[derive(Clone, Copy, Debug, Default)]
struct Stage {
    hp_in: f32,
    hp_out: f32,
    lp: f32,
}

pub struct Amp {
    rate: f64,
    values: [f64; 8],
    model: usize,
    gains: [Glide; MOST_STAGES],
    stages: [Stage; MOST_STAGES],
    lean: f32,
    lean_tanh: f32,
    low_cut: Coefs,
    low_state: Svf,
    tone: [Coefs; 4],
    tone_state: [Svf; 4],
    over: Oversampler,
    /// The coupling high-pass and the darkening at twice the rate.
    hp_pole: f32,
    lp_pole: f32,
    sag: f32,
    sag_level: f32,
    sag_poles: (f32, f32),
    output: Glide,
    /// The capture as read, and as made to play.
    nam: Option<NamModel>,
    capture: Option<Capture>,
    capture_gain: Glide,
    mono: Vec<f32>,
    /// The voices held back by the capture's latency, and where in it.
    held: Vec<f32>,
    held_at: usize,
    readout: Arc<Readout>,
}

impl Default for Amp {
    fn default() -> Self {
        let mut a = Self {
            rate: 48_000.0,
            values: std::array::from_fn(|i| PARAMS[i].default),
            model: 1,
            gains: [Glide::new(1.0); MOST_STAGES],
            stages: [Stage::default(); MOST_STAGES],
            lean: 0.0,
            lean_tanh: 0.0,
            low_cut: Coefs::THROUGH,
            low_state: Svf::default(),
            tone: [Coefs::THROUGH; 4],
            tone_state: [Svf::default(); 4],
            over: Oversampler::default(),
            hp_pole: 0.0,
            lp_pole: 0.0,
            sag: 0.0,
            sag_level: 0.0,
            sag_poles: (0.0, 0.0),
            output: Glide::new(1.0),
            nam: None,
            capture: None,
            capture_gain: Glide::new(1.0),
            mono: vec![0.0; CHUNK],
            held: Vec::new(),
            held_at: 0,
            readout: Arc::new(Readout::new(CAPTURE_KIND + 1, 0)),
        };
        a.prepare(48_000.0, 0);
        a
    }
}

impl Amp {
    fn voice(&self) -> &'static Voice {
        &VOICES[self.model.min(VOICES.len() - 1)]
    }

    fn update(&mut self) {
        let v = &self.values;
        self.model = v[MODEL as usize].round().clamp(0.0, (MODELS.len() - 1) as f64) as usize;
        let voice = self.voice();
        let gain = (v[GAIN as usize] / 100.0).clamp(0.0, 1.0);
        let total = voice.gain_db.0 + (voice.gain_db.1 - voice.gain_db.0) * gain;
        for (k, g) in self.gains.iter_mut().enumerate() {
            let share = voice.stages.get(k).copied().unwrap_or(0.0);
            g.set(db_to_gain(total * share));
        }
        self.lean = voice.lean as f32;
        self.lean_tanh = self.lean.tanh();
        self.low_cut = Coefs::new(FilterKind::Highpass, voice.low_cut, FRAC_1_SQRT_2, 0.0, self.rate);
        self.tone = tone_coefs(v[BASS as usize], v[MID as usize], v[TREBLE as usize], v[PRESENCE as usize], self.rate);
        self.sag = (v[SAG as usize] / 100.0).clamp(0.0, 1.0) as f32;
        let trim = if self.model == CAPTURE { 1.0 } else { TRIM as f32 };
        self.output.set(trim * db_to_gain(v[OUTPUT as usize]));
        self.capture_gain.set(db_to_gain((gain - 0.5) * 2.0 * CAPTURE_REACH_DB));
    }

    /// The capture's way: its input's level, the capture (at its rate), the tone stack.
    fn play_capture(&mut self, l: &mut [f32], r: &mut [f32]) {
        let Some(capture) = self.capture.as_mut() else {
            l.fill(0.0);
            r.fill(0.0);
            return;
        };
        for (cl, cr) in l.chunks_mut(CHUNK).zip(r.chunks_mut(CHUNK)) {
            let mono = &mut self.mono[..cl.len()];
            for ((m, x), y) in mono.iter_mut().zip(cl.iter()).zip(cr.iter()) {
                *m = 0.5 * (x + y) * self.capture_gain.next();
            }
            match capture.stream.as_mut() {
                Some(stream) => stream.run(&mut capture.model, mono),
                None => capture.model.process_buffer(mono),
            }
            for ((m, x), y) in mono.iter().zip(cl.iter_mut()).zip(cr.iter_mut()) {
                let mut s = *m;
                for (st, c) in self.tone_state.iter_mut().zip(&self.tone) {
                    s = st.tick(c, s);
                }
                let out = flush(s) * self.output.next();
                *x = out;
                *y = out;
            }
        }
    }

    /// The preamp's stages on one sample at twice the rate.
    #[inline]
    fn preamp(&mut self, mut x: f32, stages: usize, gains: &[f32; MOST_STAGES]) -> f32 {
        let (hp, lp, lean, lean_tanh) = (self.hp_pole, self.lp_pole, self.lean, self.lean_tanh);
        for (st, g) in self.stages.iter_mut().zip(gains).take(stages) {
            let y = (g * x + lean).tanh() - lean_tanh;
            // The coupling capacitor: what it leans by is no sound.
            let h = y - st.hp_in + hp * st.hp_out;
            st.hp_in = y;
            st.hp_out = flush(h);
            st.lp = flush(h + lp * (st.lp - h));
            x = st.lp;
        }
        x
    }
}

impl Fx for Amp {
    fn prepare(&mut self, rate: f64, _max_block: usize) {
        self.rate = rate;
        for g in self.gains.iter_mut().chain([&mut self.output, &mut self.capture_gain]) {
            g.prepare(rate);
        }
        // The capture is made anew for the rate: a model of its own, settled.
        self.capture = self.nam.as_ref().and_then(|nam| {
            let model = Model::from_nam(nam).ok()?;
            let capture_rate = model.expected_sample_rate();
            let stream = ((capture_rate - rate).abs() > 0.5).then(|| Stream::new(capture_rate, rate));
            Some(Capture { model: Box::new(model), rate: capture_rate, kind: kind_of(&nam.architecture), stream })
        });
        let latency = self.capture.as_ref().and_then(|c| c.stream.as_ref()).map_or(0, |s| s.latency);
        self.held = vec![0.0; latency];
        self.held_at = 0;
        self.readout.set(HAS_CAPTURE, if self.capture.is_some() { 1.0 } else { 0.0 });
        self.readout.set(CAPTURE_RATE, self.capture.as_ref().map_or(0.0, |c| c.rate as f32));
        self.readout.set(CAPTURE_KIND, self.capture.as_ref().map_or(0.0, |c| c.kind as f32));
        let twice = 2.0 * rate;
        self.hp_pole = pole(1.0 / (TAU * 25.0), twice);
        self.lp_pole = (-TAU * 9000.0 / twice).exp() as f32;
        self.sag_poles = (pole(SAG_SECS.0, rate), pole(SAG_SECS.1, rate));
        self.update();
        self.reset();
    }

    fn latency(&self) -> usize {
        self.held.len()
    }

    fn take_bytes(&mut self, bytes: Vec<u8>) {
        self.nam = NamModel::from_slice(&bytes).ok();
    }

    fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        if self.model == CAPTURE {
            self.play_capture(l, r);
            return;
        }
        let stages = self.voice().stages.len();
        let most_sag = self.sag * MOST_SAG_DB as f32 / 20.0 * std::f32::consts::LN_10;
        let mut deepest = 0.0f32;
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            let gains: [f32; MOST_STAGES] = std::array::from_fn(|k| self.gains[k].next());
            let output = self.output.next();
            // An amp has one input: both sides, as one.
            let input = self.low_state.tick(&self.low_cut, 0.5 * (*x + *y));
            let [a, b] = self.over.up(input);
            let (a, b) = (self.preamp(a, stages, &gains), self.preamp(b, stages, &gains));
            let mut s = self.over.down([a, b]);
            for (st, c) in self.tone_state.iter_mut().zip(&self.tone) {
                s = st.tick(c, s);
            }
            // The power stage: pulled down by sag as it is played harder, then clipped softly.
            let down = (-most_sag * self.sag_level).exp();
            deepest = deepest.max(1.0 - down);
            let p = (1.5 * s * down).tanh();
            let level = p.abs();
            let k = if level > self.sag_level { self.sag_poles.0 } else { self.sag_poles.1 };
            self.sag_level = flush(level + k * (self.sag_level - level));
            let mut out = p * output;
            if !self.held.is_empty() {
                std::mem::swap(&mut out, &mut self.held[self.held_at]);
                self.held_at = (self.held_at + 1) % self.held.len();
            }
            *x = out;
            *y = out;
        }
        self.readout.set(SAG_DB, 20.0 * (1.0 - deepest).max(1e-6).log10());
    }

    fn reset(&mut self) {
        self.stages = [Stage::default(); MOST_STAGES];
        self.low_state = Svf::default();
        self.tone_state = [Svf::default(); 4];
        self.over.reset();
        self.sag_level = 0.0;
        self.held.fill(0.0);
        if let Some(capture) = self.capture.as_mut() {
            capture.model.reset();
            if let Some(stream) = capture.stream.as_mut() {
                stream.clear();
            }
        }
        for g in self.gains.iter_mut().chain([&mut self.output, &mut self.capture_gain]) {
            g.snap();
        }
    }

    fn idle(&mut self) {
        self.readout.set(SAG_DB, 0.0);
    }

    fn set_param(&mut self, id: u32, value: f64) {
        if let Some(v) = self.values.get_mut(id as usize) {
            *v = value;
            self.update();
        }
    }

    fn readout(&self) -> Option<Arc<Readout>> {
        Some(self.readout.clone())
    }
}
