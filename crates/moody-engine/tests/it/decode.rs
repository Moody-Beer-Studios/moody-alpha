//! The sound of MPEG files, converted to WAV for an import. The files in `tests/files` are
//! a second of a 440 Hz sine at an eighth of full scale, made stereo (-3 dB a side), written by ffmpeg: MP3,
//! the MP2 of an MPEG-1 and an MPEG-2 program stream beside 32 × 32 video, and AAC in MP4
//! and QuickTime beside the same video.

use moody_engine::Audio;
use moody_engine::decode::{self, Kind};
use std::path::{Path, PathBuf};

fn file(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files").join(name)
}

/// Converts `name` and checks the WAV holds the sine: a second long (give or take the
/// decoder's delay and its last frame), at the level and pitch it was made at.
fn converts_to_the_sine(name: &str, rate: u32) {
    let dir = tempfile::tempdir().unwrap();
    let to = decode::wav_path(dir.path(), &file(name));
    let format = decode::convert(&file(name), &to).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!((format.rate, format.channels), (rate, 2), "{name}");
    assert!((0.98..1.1).contains(&format.secs()), "{name}: {} s", format.secs());
    assert_eq!(decode::probe(&file(name)).unwrap().rate, rate, "{name}");
    assert!(!to.with_extension("wav.part").exists(), "{name}: the part file is left");

    let audio = Audio::load_wav(&to).unwrap();
    assert_eq!(audio.rate, rate);
    assert_eq!(audio.frames() as u64, format.frames, "{name}: the WAV is as long as said");
    // The middle half, away from the decoder's delay and the ends.
    let left = &audio.channels[0];
    let middle = &left[left.len() / 4..left.len() * 3 / 4];
    let rms = (middle.iter().map(|s| s * s).sum::<f32>() / middle.len() as f32).sqrt();
    let db = 20.0 * rms.log10();
    // ffmpeg reads the files at -24.1 to -24.7 dB.
    assert!((-25.0..-23.5).contains(&db), "{name}: {db:.1} dB, the sine is at -24");
    let crossings = middle.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f64;
    let hz = crossings / (middle.len() as f64 / rate as f64);
    assert!((hz - 440.0).abs() < 3.0, "{name}: {hz:.1} Hz");
    let apart = audio.channels[0].iter().zip(&audio.channels[1]).map(|(l, r)| (l - r).abs()).fold(0.0, f32::max);
    assert!(apart < 0.01, "{name}: the channels differ by {apart}, where both carry the sine");
}

#[test]
fn an_mp3_converts_to_a_wav_of_its_sound() {
    converts_to_the_sine("tone.mp3", 44_100);
}

#[test]
fn the_sound_of_mpeg_1_and_mpeg_2_video_converts_and_the_video_is_left_out() {
    converts_to_the_sine("tone-mpeg1.mpg", 44_100);
    converts_to_the_sine("tone-mpeg2.vob", 48_000);
}

#[test]
fn the_sound_of_mpeg_4_and_quicktime_video_converts_on_macos_and_is_refused_elsewhere() {
    for name in ["tone.mp4", "tone.mov"] {
        assert_eq!(decode::kind(&file(name)), Some(Kind::Mpeg4));
        if cfg!(target_os = "macos") {
            converts_to_the_sine(name, 44_100);
        } else {
            let e = decode::probe(&file(name)).unwrap_err();
            assert!(e.0.contains("only on macOS"), "{e}");
        }
    }
}

#[test]
fn files_that_are_not_what_their_name_says_are_refused_and_leave_nothing_behind() {
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("Plain.wav");
    moody_engine::save_wav(&wav, 44_100, &[0.0; 64]).unwrap();
    assert_eq!(decode::kind(&wav), None, "a WAV is read as it is");

    let fake = dir.path().join("Holiday.mpg");
    std::fs::write(&fake, b"not a program stream at all").unwrap();
    let to = dir.path().join("Holiday.wav");
    let e = decode::convert(&fake, &to).unwrap_err();
    assert_eq!(e.0, "“Holiday.mpg” is not an MPEG program stream");
    assert!(!to.exists() && !to.with_extension("wav.part").exists());

    // A transport stream: packets of 188 bytes, each from 0x47.
    let ts = dir.path().join("Camera.mpg");
    std::fs::write(&ts, [0x47u8; 376]).unwrap();
    assert!(decode::probe(&ts).unwrap_err().0.contains("transport stream"));

    let silent = dir.path().join("Silent.mp3");
    std::fs::write(&silent, [0u8; 4096]).unwrap();
    assert_eq!(decode::probe(&silent).unwrap_err().0, "“Silent.mp3” has no sound Moody can read");
}

#[test]
fn a_converted_file_takes_a_free_name_beside_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let source = file("tone.mp3");
    let first = decode::wav_path(dir.path(), &source);
    assert_eq!(first.file_name().unwrap(), "tone.wav");
    let format = decode::convert(&source, &first).unwrap();
    let second = decode::wav_path(dir.path(), &source);
    assert_eq!(second.file_name().unwrap(), "tone (2).wav");
    assert_eq!(Audio::probe_wav(&first).unwrap(), (format.rate, format.channels, format.frames));
}
