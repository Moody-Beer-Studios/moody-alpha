//! Sources read from disk (`media.rs`, `reader.rs`): mapped, not decoded into memory, and
//! in memory before the audio thread reads them.

use moody_engine::{Audio, AudioCache, Drive, Engine, KernelCache, Media, Quality, compile, render};
use moody_model::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const RATE: u32 = moody_engine::sim::RATE;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("moody-disk-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Sample `n` of channel `c` of the test sound: a tone a channel, never the same twice.
fn sound(c: usize, n: usize, rate: u32) -> f64 {
    let t = n as f64 / rate as f64;
    0.6 * (std::f64::consts::TAU * (220.0 + 110.0 * c as f64) * t).sin() + 0.2 * (n as f64 * 0.37 + c as f64).sin()
}

fn write_wav(path: &Path, rate: u32, channels: u16, bits: u16, float: bool, secs: f64) {
    let format = if float { hound::SampleFormat::Float } else { hound::SampleFormat::Int };
    let spec = hound::WavSpec { channels, sample_rate: rate, bits_per_sample: bits, sample_format: format };
    let mut writer = hound::WavWriter::create(path, spec).unwrap();
    let peak = ((1i64 << (bits - 1)) - 1) as f64;
    for n in 0..(secs * rate as f64) as usize {
        for c in 0..channels as usize {
            match float {
                true => writer.write_sample(sound(c, n, rate) as f32).unwrap(),
                false => writer.write_sample((sound(c, n, rate) * peak).round() as i32).unwrap(),
            }
        }
    }
    writer.finalize().unwrap();
}

/// A project with a track for each file of `dir` named, playing it from the start.
fn project_of(dir: &Path, files: &[&str]) -> Project {
    let mut project = Project::new();
    for name in files {
        let path = dir.join(name);
        let audio = Audio::load(&path).unwrap();
        let source = Source {
            id: SourceId::new(),
            path: name.to_string(),
            hash: moody_analysis::content_hash(&path).unwrap(),
            rate: audio.rate,
            channels: audio.channels.len() as u16,
            frames: audio.frames() as u64,
        };
        let track = Track::new(*name);
        let lane = track.lanes[0].id;
        let item = Item::new(source.id, 0.0, audio.secs(), 0.0);
        Op::AddSource(source).apply(&mut project).unwrap();
        Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: project.tracks.len() }, track }
            .apply(&mut project)
            .unwrap();
        Op::InsertItem { lane, item }.apply(&mut project).unwrap();
    }
    project
}

/// The files of every kind a source may be, written into `dir`.
fn every_kind(dir: &Path, secs: f64) -> Vec<&'static str> {
    write_wav(&dir.join("16.wav"), 44_100, 2, 16, false, secs);
    write_wav(&dir.join("24.wav"), RATE, 1, 24, false, secs);
    write_wav(&dir.join("float.wav"), RATE, 2, 32, true, secs);
    write_wav(&dir.join("take.wav"), 44_100, 1, 32, true, secs);
    vec!["16.wav", "24.wav", "float.wav", "take.wav"]
}

fn cached(cache_dir: &Path) -> usize {
    std::fs::read_dir(cache_dir.join("audio")).map_or(0, |d| d.count())
}

#[test]
fn a_project_opened_twice_decodes_nothing_the_second_time() {
    let dir = scratch("twice");
    let files = every_kind(&dir, 1.0);
    let project = project_of(&dir, &files);
    let cache_dir = dir.join("cache");

    let first = AudioCache::new(&cache_dir);
    let mut media = Media::new();
    assert!(media.open(&project, &dir, &first).is_empty());
    // The mono float WAV needs no decoding at all.
    assert_eq!(first.decoded(), 3);
    assert_eq!(cached(&cache_dir), 3, "only whole files are left in the cache");

    let second = AudioCache::new(&cache_dir);
    let mut again = Media::new();
    assert!(again.open(&project, &dir, &second).is_empty());
    assert_eq!(second.decoded(), 0, "everything is in the cache");
    for source in &project.sources {
        let (a, b) = (media.get(source.id).unwrap(), again.get(source.id).unwrap());
        assert!(a.mapped() && b.mapped(), "{} is not held in memory", source.path);
        assert!(a.channels == b.channels, "{} reads the same both times", source.path);
    }
}

#[test]
fn a_mono_float_wav_is_mapped_without_a_cache_file() {
    let dir = scratch("direct");
    write_wav(&dir.join("take.wav"), RATE, 1, 32, true, 1.0);
    write_wav(&dir.join("pair.wav"), RATE, 2, 32, true, 1.0);
    let cache_dir = dir.join("cache");
    let cache = AudioCache::new(&cache_dir);

    let take = cache.open(&dir.join("take.wav"), "", true).unwrap();
    assert!(take.mapped());
    assert_eq!((cache.decoded(), cached(&cache_dir)), (0, 0), "a mono take is read as it lies");
    assert!(take.channels == Audio::load_wav(&dir.join("take.wav")).unwrap().channels);

    // Two channels lie frame by frame in a WAV, and are read a channel after the other.
    let pair = cache.open(&dir.join("pair.wav"), "", true).unwrap();
    assert!(pair.mapped());
    assert_eq!((cache.decoded(), cached(&cache_dir)), (1, 1));
    assert!(pair.channels == Audio::load_wav(&dir.join("pair.wav")).unwrap().channels);
}

#[test]
fn a_mono_float_wav_outside_the_project_is_read_through_the_cache() {
    let dir = scratch("outside");
    write_wav(&dir.join("take.wav"), RATE, 1, 32, true, 1.0);
    let cache_dir = dir.join("cache");
    let cache = AudioCache::new(&cache_dir);
    // Another program's file (a REAPER project's, opened in place) may be rewritten or cut
    // short while mapped: it is copied into the cache rather than mapped as it lies.
    let take = cache.open(&dir.join("take.wav"), "", false).unwrap();
    assert!(take.mapped());
    assert_eq!((cache.decoded(), cached(&cache_dir)), (1, 1));
    assert!(take.channels == Audio::load_wav(&dir.join("take.wav")).unwrap().channels);
}

#[test]
fn only_a_path_inside_the_project_is_its_own() {
    assert!(moody_engine::own_source("audio/take.wav"));
    assert!(moody_engine::own_source("./take.wav"));
    assert!(!moody_engine::own_source("../Audio/take.wav"));
    assert!(!moody_engine::own_source("audio/../../take.wav"));
    #[cfg(unix)]
    assert!(!moody_engine::own_source("/Users/someone/Reaper/take.wav"));
    #[cfg(windows)]
    assert!(!moody_engine::own_source(r"C:\Reaper\take.wav"));
}

#[test]
fn a_cache_file_cut_short_is_decoded_again() {
    let dir = scratch("short");
    write_wav(&dir.join("16.wav"), RATE, 2, 16, false, 1.0);
    let cache = AudioCache::new(&dir.join("cache"));
    let whole = cache.open(&dir.join("16.wav"), "key", true).unwrap();
    let file = cache.file("key").unwrap();
    let bytes = std::fs::read(&file).unwrap();
    drop(whole);
    std::fs::write(&file, &bytes[..bytes.len() / 2]).unwrap();
    let again = cache.open(&dir.join("16.wav"), "key", true).unwrap();
    assert_eq!(cache.decoded(), 2);
    assert!(again.channels == Audio::load_wav(&dir.join("16.wav")).unwrap().channels);
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
}

#[test]
fn a_render_of_mapped_sources_is_that_of_decoded_ones_to_the_bit() {
    let dir = scratch("render");
    let files = every_kind(&dir, 1.5);
    for name in files {
        let mut project = project_of(&dir, &[name]);
        // A stretch from inside the file too, so that not only its start is read.
        let (lane, source) = (project.tracks[0].lanes[0].id, project.sources[0].id);
        Op::InsertItem { lane, item: Item::new(source, 1.6, 0.7, 0.45) }.apply(&mut project).unwrap();
        let mut decoded = Media::new();
        decoded.insert(source, Audio::load(&dir.join(name)).unwrap());
        let mut mapped = Media::new();
        assert!(mapped.open(&project, &dir, &AudioCache::new(&dir.join("cache"))).is_empty());
        assert!(mapped.get(source).unwrap().mapped() && !decoded.get(source).unwrap().mapped());
        let hear = |media: &Media| {
            let plan = compile(&project, media, RATE as f64, Quality::Realtime, &mut KernelCache::default());
            render(Arc::new(plan), 0.0, 2.5)
        };
        let (a, b) = (hear(&decoded), hear(&mapped));
        assert!(a.iter().any(|x| x.abs() > 0.1), "{name} is heard");
        assert!(a.iter().zip(&b).all(|(a, b)| a.to_bits() == b.to_bits()), "{name} renders otherwise when it is mapped");
    }
}

/// Waits until `done`, or fails after a few seconds.
fn until(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(5), "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn the_reader_keeps_ahead_of_a_playback_with_a_seek() {
    let dir = scratch("reader");
    for name in ["a.wav", "b.wav"] {
        write_wav(&dir.join(name), RATE, 2, 16, false, 20.0);
    }
    write_wav(&dir.join("take.wav"), RATE, 1, 32, true, 20.0);
    let project = project_of(&dir, &["a.wav", "b.wav", "take.wav"]);
    let mut media = Media::new();
    assert!(media.open(&project, &dir, &AudioCache::new(&dir.join("cache"))).is_empty());

    let mut engine = Engine::simulated(Drive::RealTime);
    assert_eq!(engine.read_ahead(), None, "nothing is read for a plan with no mapped source");
    engine.set_project(&project, &media);
    engine.open().unwrap();
    engine.play();
    // At every look the song is in memory well past the playhead.
    let ahead = |engine: &Engine| engine.read_ahead().unwrap_or(0.0);
    until("the song never played", || engine.pos() > 0.3);
    for _ in 0..8 {
        assert!(ahead(&engine) > 1.0, "{} s ahead at {}", ahead(&engine), engine.pos());
        std::thread::sleep(Duration::from_millis(50));
    }
    // A seek waits for its place: it is read before the transport is there.
    engine.seek(12.0);
    until("the seek never came", || engine.pos() >= 12.0);
    for _ in 0..8 {
        assert!(ahead(&engine) > 1.0, "{} s ahead at {}", ahead(&engine), engine.pos());
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(engine.pos() > 12.3 && engine.pos() < 14.0, "{}", engine.pos());
    assert_eq!(engine.load().late_reads, 0, "the playhead was never past what was read");
    engine.close();
}

#[test]
fn a_device_stepped_by_hand_is_read_for_as_it_is_stepped() {
    let dir = scratch("stepped");
    write_wav(&dir.join("a.wav"), RATE, 2, 16, false, 20.0);
    let project = project_of(&dir, &["a.wav"]);
    let mut media = Media::new();
    assert!(media.open(&project, &dir, &AudioCache::new(&dir.join("cache"))).is_empty());
    let mut engine = Engine::simulated(Drive::Stepped);
    engine.set_project(&project, &media);
    engine.open().unwrap();
    engine.play();
    let heard = engine.advance_heard(3.0);
    assert!(heard.iter().any(|x| x.abs() > 0.1));
    engine.seek(15.0);
    engine.set_loop(Some((15.0, 16.0)));
    engine.advance(4.0);
    assert!(engine.read_ahead().is_some_and(|s| s > 1.0), "{:?}", engine.read_ahead());
    assert_eq!(engine.load().late_reads, 0);
}

/// Resident memory of this process, megabytes (Linux; 0 elsewhere).
fn resident_mb() -> f64 {
    let statm = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
    statm.split_whitespace().nth(1).and_then(|p| p.parse::<f64>().ok()).unwrap_or(0.0) * 4096.0 / 1e6
}

/// Not a check but a measure, for the report of a change to how sources are read:
/// `cargo test -p moody-engine --test it disk::measure -- --ignored --nocapture`.
/// Twenty four-minute stereo files, opened mapped (the first time, and again) and decoded
/// into memory as they were before: the time each takes and what stays resident.
#[test]
#[ignore = "writes three gigabytes and takes a while: a measure, run by hand"]
fn measure_opening_twenty_long_sources() {
    let dir = scratch("measure");
    let names: Vec<String> = (0..20).map(|n| format!("{n}.wav")).collect();
    write_wav(&dir.join(&names[0]), RATE, 2, 16, false, 240.0);
    for name in &names[1..] {
        // Other contents, so another hash: each has a cache file of its own.
        let mut bytes = std::fs::read(dir.join(&names[0])).unwrap();
        let at = bytes.len() - 2;
        bytes[at] = name.len() as u8 + name.as_bytes()[0];
        std::fs::write(dir.join(name), bytes).unwrap();
    }
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let project = project_of(&dir, &names);
    let play = |media: &Media| {
        let plan = compile(&project, media, RATE as f64, Quality::Realtime, &mut KernelCache::default());
        render(Arc::new(plan), 60.0, 70.0);
    };
    let base = resident_mb();
    for pass in ["mapped, first open", "mapped, second open"] {
        let start = Instant::now();
        let mut media = Media::new();
        assert!(media.open(&project, &dir, &AudioCache::new(&dir.join("cache"))).is_empty());
        let (took, opened) = (start.elapsed(), resident_mb() - base);
        play(&media);
        println!(
            "{pass}: {:.2} s, {opened:.0} MB resident, {:.0} MB after playing 10 s",
            took.as_secs_f64(),
            resident_mb() - base
        );
    }
    let base = resident_mb();
    let start = Instant::now();
    let mut media = Media::new();
    assert!(media.load(&project, &dir).is_empty());
    let (took, opened) = (start.elapsed(), resident_mb() - base);
    play(&media);
    println!(
        "decoded into memory: {:.2} s, {opened:.0} MB resident, {:.0} MB after playing 10 s",
        took.as_secs_f64(),
        resident_mb() - base
    );
}
