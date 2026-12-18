//! Hearing what the engine plays from a test, for ears and for eyes. `hear` writes a
//! stretch of sound to `target/tmp/listen/<test>/<name>.wav`, to be listened to, and a
//! picture of it beside it (`<name>.png`): its waveform over its spectrogram, on which a
//! click is a line from top to bottom and a tail a smear that fades to the right. The
//! paths are printed.
//!
//! The measures say the same in numbers, for a test to assert on a sound whose outcome can
//! be told beforehand: a steady tone has nothing far above its pitch, so whatever shows
//! there (`splatter_db`) was put there by a cut or a jump.
//!
//! Reading the picture: time runs left to right, with a tick every tenth of a second and a
//! long one every second (every second and every ten when it is longer than five). The
//! spectrogram runs from 40 Hz at the bottom to half the rate, each octave as tall, with a
//! faint line at 100 Hz, 1 kHz and 10 kHz; black is under −110 dB, then blue, purple, red,
//! orange and yellow up to white at full scale.

use image::{Rgb, RgbImage};
use moody_dsp::complex::Complex;
use moody_dsp::spectrum::Fft;
use std::path::PathBuf;

const FFT: usize = 1024;
/// The picture: at most this wide, a waveform this tall over a spectrogram this tall.
const WIDTH: usize = 800;
const WAVE: usize = 72;
const SPEC: usize = 240;
const TICKS: usize = 8;
const LOWEST_HZ: f64 = 40.0;
const FLOOR_DB: f64 = -110.0;

/// The left and right of interleaved stereo, summed and halved.
pub fn mono(interleaved: &[f32]) -> Vec<f32> {
    interleaved.as_chunks::<2>().0.iter().map(|f| 0.5 * (f[0] + f[1])).collect()
}

/// The level of every bin of the frame of `x` that starts at `at`, in dB where a sine at
/// full scale reads 0, through a Hann window. Only whole frames are asked for: where `x`
/// ends is not a cut that was heard, and would read as one.
fn frame_db(fft: &Fft, x: &[f32], at: usize, out: &mut [f64]) {
    let mut buf = [Complex::default(); FFT];
    for (i, c) in buf.iter_mut().enumerate() {
        let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / FFT as f64).cos();
        c.re = w * x[at + i] as f64;
    }
    fft.run(&mut buf);
    // The window passes half of a sine's amplitude, which the transform spreads over two bins.
    let full = FFT as f64 / 4.0;
    for (bin, level) in out.iter_mut().enumerate() {
        *level = 20.0 * (buf[bin].norm() / full).max(1e-9).log10();
    }
}

/// The loudest anything above `above_hz` gets in `x`, in dB where a sine at full scale
/// reads 0: the most of any bin there in any frame. Under a steady tone well below
/// `above_hz` this is the floor (under −100 dB); a jump in level reads tens of dB over it.
pub fn splatter_db(x: &[f32], rate: u32, above_hz: f64) -> f64 {
    let fft = Fft::new(FFT);
    let first = (above_hz * FFT as f64 / rate as f64).ceil() as usize;
    let mut levels = [0.0; FFT / 2 + 1];
    let mut most = f64::NEG_INFINITY;
    for at in (0..x.len().saturating_sub(FFT - 1)).step_by(FFT / 4) {
        frame_db(&fft, x, at, &mut levels);
        most = levels[first..].iter().fold(most, |a, l| a.max(*l));
    }
    most
}

/// The level of `x` in dB: its root mean square, where a sine at full scale reads −3.
pub fn rms_db(x: &[f32]) -> f64 {
    let sum: f64 = x.iter().map(|s| (*s as f64).powi(2)).sum();
    10.0 * (sum / x.len().max(1) as f64).max(1e-18).log10()
}

fn colour(db: f64) -> Rgb<u8> {
    const STOPS: [(f64, [f64; 3]); 7] = [
        (-110.0, [0.0, 0.0, 0.0]),
        (-90.0, [20.0, 20.0, 110.0]),
        (-70.0, [110.0, 30.0, 150.0]),
        (-50.0, [200.0, 40.0, 60.0]),
        (-30.0, [240.0, 140.0, 20.0]),
        (-15.0, [250.0, 230.0, 60.0]),
        (0.0, [255.0, 255.0, 255.0]),
    ];
    let db = db.clamp(FLOOR_DB, 0.0);
    let i = STOPS.windows(2).position(|w| db <= w[1].0).unwrap_or(STOPS.len() - 2);
    let ((a, from), (b, to)) = (STOPS[i], STOPS[i + 1]);
    let t = (db - a) / (b - a);
    Rgb(std::array::from_fn(|c| (from[c] + t * (to[c] - from[c])) as u8))
}

/// The picture of `x`, mono at `rate`: see the module's comment.
pub fn picture(x: &[f32], rate: u32) -> RgbImage {
    let hop = x.len().div_ceil(WIDTH).max(1);
    let width = x.len().div_ceil(hop).max(1);
    let mut image = RgbImage::from_pixel(width as u32, (WAVE + SPEC + TICKS) as u32, Rgb([0, 0, 0]));
    let fft = Fft::new(FFT);
    let nyquist = rate as f64 / 2.0;
    // The bins of each row, from the top one down: equal steps of pitch.
    let hz = |row: usize| LOWEST_HZ * (nyquist / LOWEST_HZ).powf(1.0 - row as f64 / SPEC as f64);
    let bin = |hz: f64| ((hz * FFT as f64 / rate as f64).round() as usize).min(FFT / 2);
    let lines = [100.0, 1000.0, 10_000.0]
        .map(|f: f64| ((1.0 - (f / LOWEST_HZ).ln() / (nyquist / LOWEST_HZ).ln()) * SPEC as f64) as usize);
    let (mut levels, mut most) = ([0.0; FFT / 2 + 1], [0.0; FFT / 2 + 1]);
    for col in 0..width {
        let (a, b) = (col * hop, ((col + 1) * hop).min(x.len()));
        // The waveform: the column's lowest and highest sample, about the middle.
        let (lo, hi) = x[a..b].iter().fold((0.0f32, 0.0f32), |(lo, hi), s| (lo.min(*s), hi.max(*s)));
        let y = |s: f32| ((0.5 - 0.5 * s.clamp(-1.0, 1.0)) * (WAVE - 1) as f32).round() as u32;
        for row in y(hi)..=y(lo) {
            image.put_pixel(col as u32, row, Rgb([120, 220, 160]));
        }
        // The spectrogram: the most of every frame that the column's samples are the middle of.
        most.fill(f64::NEG_INFINITY);
        for at in (a..b).step_by(FFT / 4) {
            let at = at.saturating_sub(FFT / 2).min(x.len().saturating_sub(FFT));
            if at + FFT <= x.len() {
                frame_db(&fft, x, at, &mut levels);
                most.iter_mut().zip(&levels).for_each(|(m, l)| *m = m.max(*l));
            }
        }
        for row in 0..SPEC {
            let (from, to) = (bin(hz(row + 1)), bin(hz(row)).max(bin(hz(row + 1)) + 1));
            let level = most[from..to.min(FFT / 2 + 1)].iter().fold(f64::NEG_INFINITY, |m, l| m.max(*l));
            let Rgb(mut c) = colour(level);
            if lines.contains(&row) {
                c = c.map(|v| v.saturating_add(45));
            }
            image.put_pixel(col as u32, (WAVE + row) as u32, Rgb(c));
        }
    }
    // The ticks of time.
    let secs = x.len() as f64 / rate as f64;
    let step = if secs > 5.0 { 1.0 } else { 0.1 };
    for n in 0..=(secs / step) as usize {
        let col = ((n as f64 * step * rate as f64) / hop as f64) as u32;
        let tall = if n % 10 == 0 { TICKS } else { TICKS / 2 };
        for row in 0..tall {
            if col < width as u32 {
                image.put_pixel(col, (WAVE + SPEC + row) as u32, Rgb([230, 230, 230]));
            }
        }
    }
    image
}

/// Writes `interleaved` stereo at `rate` as `<name>.wav` and its picture as `<name>.png`
/// in the folder of `test`, and returns the picture's path.
pub fn hear(test: &str, name: &str, interleaved: &[f32], rate: u32) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("listen").join(test);
    std::fs::create_dir_all(&dir).unwrap();
    let spec = hound::WavSpec { channels: 2, sample_rate: rate, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut writer = hound::WavWriter::create(dir.join(format!("{name}.wav")), spec).unwrap();
    for s in interleaved {
        writer.write_sample(*s).unwrap();
    }
    writer.finalize().unwrap();
    let path = dir.join(format!("{name}.png"));
    picture(&mono(interleaved), rate).save(&path).unwrap();
    println!("listen: {}", path.with_extension("wav").display());
    path
}
