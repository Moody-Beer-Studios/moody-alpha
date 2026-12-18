//! The pitch of a file, found once and kept in the analysis cache by its content hash.

use crate::voice::*;
use moody_analysis::{Pitch, PitchCache};
use std::fs;
use std::path::{Path, PathBuf};

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Every number of a pitch, as bits.
fn bits(pitch: &Pitch) -> Vec<u32> {
    let track = &pitch.track;
    (0..track.len())
        .flat_map(|i| {
            [track.hz(i).map_or(0, |hz| (hz as f32).to_bits()), track.confidence(i).to_bits(), pitch.level_db[i].to_bits()]
        })
        .collect()
}

#[test]
fn the_pitch_comes_back_from_the_cache_to_the_bit() {
    let dir = scratch("pitch_cache");
    let cache = PitchCache::new(&dir);
    let x = vec![phrase()];
    let (found, cached) = cache.get("abc", RATE, &x, &mut |_| {});
    assert!(!cached && found.track.voiced().len() == 3);
    assert!(dir.join("analysis/abc.pitch").exists());
    let loaded = cache.load("abc").expect("cached");
    assert!(loaded == found && bits(&loaded) == bits(&found));
    assert_eq!((loaded.track.rate(), loaded.track.hop()), (found.track.rate(), found.track.hop()));

    // The second time nothing is found: other channels would give another pitch.
    let mut reports = Vec::new();
    let (again, cached) = cache.get("abc", RATE, &[vec![0.0; 10]], &mut |p| reports.push(p));
    assert!(cached && again == found && reports == [1.0]);
    // Another rate, another hash or no hash is found again.
    assert!(!cache.get("abc", 44_100, &x, &mut |_| {}).1);
    assert!(!cache.get("other", RATE, &x, &mut |_| {}).1);
    assert!(!cache.get("", RATE, &x, &mut |_| {}).1 && !cache.get("", RATE, &x, &mut |_| {}).1);
}

#[test]
fn a_damaged_or_foreign_cache_file_counts_as_not_cached() {
    let dir = scratch("pitch_damaged");
    let cache = PitchCache::new(&dir);
    let x = vec![sung(0.3, |_| 220.0)];
    let (found, _) = cache.get("abc", RATE, &x, &mut |_| {});
    let file = dir.join("analysis/abc.pitch");
    let whole = fs::read(&file).unwrap();

    fs::write(&file, &whole[..whole.len() - 3]).unwrap();
    assert!(cache.load("abc").is_none(), "truncated");
    fs::write(&file, [whole.as_slice(), &[0]].concat()).unwrap();
    assert!(cache.load("abc").is_none(), "too long");
    fs::write(&file, [b"MDPITCH0".as_slice(), &whole[8..]].concat()).unwrap();
    assert!(cache.load("abc").is_none(), "another version");
    fs::write(&file, [b"MDANLYS1".as_slice(), &whole[8..]].concat()).unwrap();
    assert!(cache.load("abc").is_none(), "another kind");
    // And is replaced by what is found again.
    assert!(!cache.get("abc", RATE, &x, &mut |_| {}).1);
    assert_eq!(cache.load("abc"), Some(found));
}

#[test]
fn the_channels_are_mixed_and_each_frame_has_its_level() {
    let x = sung(0.5, |_| 220.0);
    let mono = Pitch::of(RATE, std::slice::from_ref(&x), &mut |_| {});
    let stereo = Pitch::of(RATE, &[x.clone(), x.clone()], &mut |_| {});
    assert_eq!(mono, stereo);
    assert_eq!(mono.level_db.len(), mono.track.len());
    // A full-scale sine reads −3 dB, digital silence far under anything.
    let sine: Vec<f32> = (0..RATE as usize / 2).map(|i| (i as f32 * 220.0 / RATE as f32 * std::f32::consts::TAU).sin()).collect();
    let pitch = Pitch::of(RATE, &[sine, vec![0.0; RATE as usize / 2]], &mut |_| {});
    let middle = pitch.level_db[pitch.track.len() / 2];
    assert!((middle + 9.03).abs() < 0.1, "a full-scale sine in one channel of two: {middle} dB");
    let silent = Pitch::of(RATE, &[vec![0.0; 4800]], &mut |_| {});
    assert!(silent.level_db.iter().all(|l| *l < -150.0));
    // Nothing to find in nothing, and it says it is done.
    let mut reports = Vec::new();
    let none = Pitch::of(RATE, &[] as &[Vec<f32>], &mut |p| reports.push(p));
    assert!(none.track.is_empty() && none.level_db.is_empty() && reports == [1.0]);
}
