//! The loudness of a file in 10 ms steps, and of stretches of it, and the cache that keeps
//! a file's analysis.

use moody_analysis::{Analysis, AnalysisCache, Levels};
use std::f32::consts::TAU;
use std::fs;
use std::path::Path;

const RATE: u32 = 48_000;

fn sine(level: f32, secs: f32) -> Vec<f32> {
    (0..(secs * RATE as f32) as usize).map(|i| level * (TAU * 997.0 * i as f32 / RATE as f32).sin()).collect()
}

#[test]
fn a_sine_reads_its_level_as_heard_in_both_channels() {
    // BS.1770: a 997 Hz sine at −20 dBFS in both channels reads −20 LUFS; a mono file is
    // heard in both, so it reads the same as the stereo file.
    let mono = Levels::measure(RATE, &[sine(0.1, 3.0)]);
    let stereo = Levels::measure(RATE, &[sine(0.1, 3.0), sine(0.1, 3.0)]);
    let whole = |l: &Levels| l.loudness(0.0, 3.0 * RATE as f64, |_| 1.0);
    assert!((whole(&mono) + 20.0).abs() < 0.1, "{}", whole(&mono));
    assert!((whole(&stereo) - whole(&mono)).abs() < 0.01);
    // A short stretch, under a block, is the mean of what is in it.
    let short = mono.loudness(0.5 * RATE as f64, 0.7 * RATE as f64, |_| 1.0);
    assert!((short + 20.0).abs() < 0.1, "{short}");
    // Heard at half the level, 6 dB down.
    let half = mono.loudness(0.0, 3.0 * RATE as f64, |_| 0.5);
    assert!((half + 26.02).abs() < 0.1, "{half}");
}

#[test]
fn silence_in_a_stretch_is_gated_out() {
    // One second of a sine and two of silence read about as the second of sine does (the
    // blocks that straddle its end pull it down a little), not 4.8 dB lower as a plain
    // mean would.
    let mut x = sine(0.1, 1.0);
    x.extend(vec![0.0; 2 * RATE as usize]);
    let levels = Levels::measure(RATE, &[x]);
    let all = levels.loudness(0.0, 3.0 * RATE as f64, |_| 1.0);
    assert!((all + 20.0).abs() < 1.0, "{all}");
    assert_eq!(levels.loudness(1.2 * RATE as f64, 3.0 * RATE as f64, |_| 1.0), f64::NEG_INFINITY);
}

#[test]
fn an_analysis_comes_back_from_the_cache_and_a_damaged_one_is_made_again() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("analysis_cache");
    let _ = fs::remove_dir_all(&dir);
    let cache = AnalysisCache::new(&dir);
    let mut x = vec![0.0f32; RATE as usize];
    x[10_000] = 0.8;
    x[30_000] = 0.8;
    let (made, cached) = cache.get("abc", RATE, &[x.clone()]);
    assert!(!cached && made.onsets.len() == 2, "{:?}", made.onsets);
    // The second time nothing is analysed: other audio under the same hash gives the first.
    let (again, cached) = cache.get("abc", RATE, &[vec![0.0; 10]]);
    assert!(cached && again == made);
    assert_eq!(made, Analysis::of(RATE, &[x.clone()]));
    fs::write(dir.join("analysis/abc.analysis"), b"MDANLYS1 cut short").unwrap();
    assert!(cache.load("abc").is_none());
    assert!(!cache.get("abc", RATE, &[x.clone()]).1 && cache.get("abc", RATE, &[x]).1);
    // No hash, no cache.
    assert!(cache.load("").is_none());
}
