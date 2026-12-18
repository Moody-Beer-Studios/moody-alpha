//! A synthetic voice to find the pitch and the notes of (as moody-engine's listening pack
//! sings it): what was sung is known, so what is found can be held against it.

pub const RATE: u32 = 48_000;

/// The pitch of a vibrato of ±35 cents at 5.5 Hz about `hz`.
pub fn vib(hz: f64) -> impl Fn(f64) -> f64 {
    move |t: f64| hz * 2f64.powf(0.35 / 12.0 * (std::f64::consts::TAU * 5.5 * t).sin())
}

/// A voice on "ah" whose pitch at a time is `hz`: its harmonics up to 5 kHz, each as loud
/// as three formants make it. Nothing above 5 kHz.
pub fn sung(secs: f64, hz: impl Fn(f64) -> f64) -> Vec<f32> {
    let rate = RATE as f64;
    let formants = [(700.0, 90.0, 1.0), (1200.0, 110.0, 0.6), (2600.0, 160.0, 0.3)];
    let loud = |f: f64| formants.iter().map(|(at, w, l)| l / (1.0 + ((f - at) / (w * 0.5)).powi(2)).sqrt()).sum::<f64>();
    let mut phase = 0.0f64;
    let len = (secs * rate) as usize;
    (0..len)
        .map(|i| {
            let f = hz(i as f64 / rate);
            phase += f / rate;
            let mut sum = 0.0;
            let mut k = 1.0;
            while k * f < 5000.0 {
                sum += loud(k * f) * (std::f64::consts::TAU * k * phase).sin();
                k += 1.0;
            }
            // 30 ms in and out, as a singer starts and ends a note.
            let edge = (i.min(len - 1 - i) as f64 / (0.03 * rate)).min(1.0);
            (0.25 * sum * f / 1000.0 * edge) as f32
        })
        .collect()
}

/// A breath: soft noise, `secs` long.
pub fn breath(secs: f64, seed: &mut u64) -> Vec<f32> {
    (0..(secs * RATE as f64) as usize)
        .map(|_| {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 7;
            *seed ^= *seed << 17;
            ((*seed >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * 0.02
        })
        .collect()
}

/// Where each note of `phrase` is sung, seconds, and at what pitch, Hz.
pub const PHRASE: [(f64, f64, f64); 3] = [(0.0, 0.7, 196.0), (0.85, 1.55, 220.0), (1.7, 2.6, 255.0)];

/// Three sung notes with vibrato and a breath between them: G3, A3, a slightly flat C4.
pub fn phrase() -> Vec<f32> {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut x = sung(0.7, vib(196.0));
    x.extend(breath(0.15, &mut seed));
    x.extend(sung(0.7, vib(220.0)));
    x.extend(breath(0.15, &mut seed));
    x.extend(sung(0.9, vib(255.0)));
    x
}
