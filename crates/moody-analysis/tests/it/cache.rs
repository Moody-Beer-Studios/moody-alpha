use moody_analysis::{PeakCache, content_hash};
use std::fs;
use std::path::{Path, PathBuf};

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn peaks_come_back_from_the_cache_unchanged() {
    let dir = scratch("cache");
    let cache = PeakCache::new(&dir);
    let channels = vec![(0..96_000).map(|i| (i as f32 * 0.01).sin()).collect::<Vec<f32>>()];
    let (built, cached) = cache.get("abc", 48_000, &channels);
    assert!(!cached);
    // The second time nothing is computed: a file with other content would give
    // other peaks, yet the cached ones are returned.
    let (again, cached) = cache.get("abc", 48_000, &[vec![0.0; 10]]);
    assert!(cached && again == built);
    assert_eq!(again.range(48_000, &channels, 0.0, 2.0), built.range(48_000, &channels, 0.0, 2.0));
    assert!(!cache.get("other", 48_000, &channels).1);

    // No hash, no caching. A damaged file counts as missing and is replaced.
    assert!(!cache.get("", 48_000, &channels).1 && !cache.get("", 48_000, &channels).1);
    fs::write(dir.join("peaks/abc.peaks"), b"MDPEAKS2 truncated").unwrap();
    assert!(cache.load("abc").is_none());
    assert!(!cache.get("abc", 48_000, &channels).1 && cache.get("abc", 48_000, &channels).1);

    // A file of the old layout (one merged channel) is rebuilt, not misread.
    fs::write(dir.join("peaks/abc.peaks"), [b"MDPEAKS1".as_slice(), &2u64.to_le_bytes(), &[0u8; 16]].concat()).unwrap();
    assert!(cache.load("abc").is_none());
}

#[test]
fn every_channel_comes_back_from_the_cache() {
    let dir = scratch("cache_stereo");
    let cache = PeakCache::new(&dir);
    let channels = vec![vec![0.5; 4800], vec![-0.25; 4800]];
    let (built, _) = cache.get("st", 48_000, &channels);
    let (loaded, cached) = cache.get("st", 48_000, &[] as &[Vec<f32>]);
    assert!(cached && loaded == built && loaded.channel_count() == 2);
    assert_eq!(loaded.range_channel(1, 48_000, &channels, 0.0, 0.1), (-0.25, 0.0));
}

#[test]
fn the_hash_follows_the_content_not_the_name() {
    let dir = scratch("hash");
    fs::write(dir.join("a.wav"), b"same bytes").unwrap();
    fs::write(dir.join("b.wav"), b"same bytes").unwrap();
    fs::write(dir.join("c.wav"), b"other bytes").unwrap();
    let hash = |name: &str| content_hash(&dir.join(name)).unwrap();
    assert_eq!(hash("a.wav"), hash("b.wav"));
    assert_ne!(hash("a.wav"), hash("c.wav"));
    assert_eq!(hash("a.wav").len(), 64);
    assert!(content_hash(&dir.join("missing.wav")).is_err());
}
