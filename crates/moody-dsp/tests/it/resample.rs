use moody_dsp::resample::{Kernel, Quality};
use moody_dsp::{db_to_gain, gain_to_db};
use std::f64::consts::TAU;

fn sine(rate: f64, hz: f64, secs: f64) -> Vec<f32> {
    (0..(rate * secs) as usize).map(|i| (TAU * hz * i as f64 / rate).sin() as f32).collect()
}

/// Reads a sine from a `src` rate source on a `dst` rate engine and returns the worst
/// error against the ideal sine, in dB, away from the edges of the data.
fn error_db(src: f64, dst: f64, hz: f64, quality: Quality) -> f64 {
    let data = sine(src, hz, 1.0);
    let kernel = Kernel::new(src, dst, quality);
    let frames = (0.8 * dst) as usize;
    let worst = (0..frames)
        .map(|i| {
            let t = 0.1 + i as f64 / dst;
            (kernel.sample(&data, t * src) as f64 - (TAU * hz * t).sin()).abs()
        })
        .fold(0.0, f64::max);
    20.0 * worst.max(1e-12).log10()
}

#[test]
fn realtime_kernel_is_clean_in_the_audible_band() {
    for (src, dst) in [(44_100.0, 48_000.0), (48_000.0, 44_100.0), (96_000.0, 48_000.0), (44_100.0, 96_000.0)] {
        for hz in [100.0, 1_000.0, 10_000.0] {
            let db = error_db(src, dst, hz, Quality::Realtime);
            assert!(db < -80.0, "{src} → {dst} at {hz} Hz: {db:.1} dB");
        }
    }
}

#[test]
fn offline_kernel_is_better_than_realtime() {
    for (src, dst) in [(44_100.0, 48_000.0), (96_000.0, 44_100.0)] {
        let offline = error_db(src, dst, 10_000.0, Quality::Offline);
        assert!(offline < -100.0, "{src} → {dst}: {offline:.1} dB");
        assert!(offline < error_db(src, dst, 10_000.0, Quality::Realtime));
    }
}

#[test]
fn downsampling_removes_what_the_engine_cannot_carry() {
    // 30 kHz exists at 96 kHz but not at 44.1 kHz; it must not fold back as an alias.
    let data = sine(96_000.0, 30_000.0, 0.5);
    let kernel = Kernel::new(96_000.0, 44_100.0, Quality::Offline);
    let worst = (0..10_000).map(|i| kernel.sample(&data, (0.1 + i as f64 / 44_100.0) * 96_000.0).abs()).fold(0.0, f32::max);
    assert!(gain_to_db(worst) < -120.0, "{:.1} dB", gain_to_db(worst));
}

#[test]
fn outside_the_data_is_silence() {
    let kernel = Kernel::new(44_100.0, 48_000.0, Quality::Realtime);
    let data = vec![1.0f32; 100];
    assert_eq!(kernel.sample(&data, -1_000.0), 0.0);
    assert_eq!(kernel.sample(&data, 5_000.0), 0.0);
    assert!((kernel.sample(&data, 50.3) - 1.0).abs() < 1e-3);
}

#[test]
fn decibels() {
    assert_eq!(db_to_gain(0.0), 1.0);
    assert_eq!(db_to_gain(f64::NEG_INFINITY), 0.0);
    assert!((db_to_gain(-6.0) - 0.5012).abs() < 1e-4);
    assert!((gain_to_db(db_to_gain(-12.5)) + 12.5).abs() < 1e-5);
}
