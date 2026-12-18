//! `moody import-reaper` as a user runs it: the built binary on moody-reaper's fixtures,
//! read where they are, into a project in a temporary folder.

use moody_core::Store;
use moody_engine::{Audio, freeze};
use std::path::Path;
use std::process::Command;

#[test]
fn a_track_frozen_in_reaper_is_frozen_on_reapers_render_with_its_items_and_fx_kept() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../moody-reaper/tests/files/reaper");
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("song");
    let o = Command::new(env!("CARGO_BIN_EXE_moody"))
        .arg("import-reaper")
        .arg(fixtures.join("song.rpp"))
        .arg(&folder)
        .output()
        .unwrap();
    assert!(o.status.success(), "{o:?}");
    let report = String::from_utf8_lossy(&o.stdout);
    assert!(!report.contains("Frozen track is frozen"), "{report}");

    let (store, project) = Store::open(&folder.join("song.moody")).unwrap();
    let t = project.all_tracks().into_iter().find(|t| t.props.name == "Frozen track").unwrap();
    let f = t.props.freeze.as_ref().expect("frozen");
    // Keyed as Moody keys its own freezes: the track plays its file, not live.
    assert_eq!(f.key, freeze::key(&project, t));
    assert_eq!(t.props.fx.len(), 1);
    assert_eq!(t.items().map(|i| i.start).collect::<Vec<_>>(), [7.0]);

    // Reaper's render starts with the item; Moody's file starts with the song.
    let render = Audio::load_wav(&fixtures.join("Audio/frozen-track.wav")).unwrap();
    let file = Audio::load_wav(&freeze::path(&store.freeze_dir(), f.id)).unwrap();
    let at = 7 * render.rate as usize;
    assert_eq!(file.rate, render.rate);
    assert!(file.channels[0][..at].iter().all(|x| *x == 0.0));
    assert_eq!(file.channels[0][at..], render.channels[0][..]);
    assert_eq!(file.channels[1][at..], render.channels[1][..]);
}

/// A Reaper project of one track whose items play `files` from the project's folder, one a
/// second, as Reaper writes a video's: `<SOURCE VIDEO`.
fn video_project(files: &[&str]) -> String {
    let items: String = files
        .iter()
        .enumerate()
        .map(|(n, file)| {
            format!(
                "    <ITEM\n      POSITION {n}\n      LENGTH 1\n      NAME \"{file}\"\n      <SOURCE VIDEO\n        FILE \"{file}\"\n      >\n    >\n"
            )
        })
        .collect();
    format!("<REAPER_PROJECT 0.1 \"7.86/macOS-arm64\" 0 0\n  <TRACK\n    NAME Voice\n{items}  >\n>\n")
}

#[test]
fn the_sound_of_a_video_source_comes_across_converted_into_the_projects_audio_and_unreadable_ones_are_reported() {
    let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../moody-engine/tests/files");
    let dir = tempfile::tempdir().unwrap();
    let reaper = dir.path().join("reaper");
    std::fs::create_dir_all(&reaper).unwrap();
    // WhatsApp names its sound `.mpeg` whatever it is: here an MP3, on macOS also MPEG-4.
    std::fs::copy(engine.join("tone.mp3"), reaper.join("WhatsApp Audio.mpeg")).unwrap();
    std::fs::copy(engine.join("tone-mpeg1.mpg"), reaper.join("Film.mpg")).unwrap();
    std::fs::copy(engine.join("tone.mp4"), reaper.join("WhatsApp Audio 2.mpeg")).unwrap();
    std::fs::write(reaper.join("Broken.mpeg"), b"no sound in here").unwrap();
    let names = ["WhatsApp Audio.mpeg", "Film.mpg", "WhatsApp Audio 2.mpeg", "Broken.mpeg"];
    std::fs::write(reaper.join("voice.rpp"), video_project(&names)).unwrap();

    let folder = dir.path().join("voice");
    let o = Command::new(env!("CARGO_BIN_EXE_moody"))
        .arg("import-reaper")
        .arg(reaper.join("voice.rpp"))
        .arg(&folder)
        .output()
        .unwrap();
    assert!(o.status.success(), "{o:?}");
    let report = String::from_utf8_lossy(&o.stdout);
    assert!(!report.contains("VIDEO"), "{report}");
    assert!(report.contains("Broken.mpeg cannot be used"), "{report}");
    let mp4 = report.contains("WhatsApp Audio 2.mpeg cannot be used");
    assert_eq!(mp4, !cfg!(target_os = "macos"), "MPEG-4 sound is read on macOS alone: {report}");

    let (store, project) = Store::open(&folder.join("voice.moody")).unwrap();
    let mut paths: Vec<&str> = project.sources.iter().map(|s| s.path.as_str()).collect();
    paths.sort();
    let mut want = vec!["audio/Film.wav", "audio/WhatsApp Audio.wav"];
    if cfg!(target_os = "macos") {
        want.push("audio/WhatsApp Audio 2.wav");
    }
    want.sort();
    assert_eq!(paths, want, "inside the project, as WAV");
    for source in &project.sources {
        let audio = Audio::load_wav(&store.resolve(&source.path)).unwrap();
        assert_eq!((audio.rate, audio.frames() as u64), (source.rate, source.frames));
        assert!((1.0..1.1).contains(&source.secs()), "{}: {} s", source.path, source.secs());
    }
    let t = project.all_tracks().into_iter().find(|t| t.props.name == "Voice").unwrap();
    assert_eq!(
        t.items().map(|i| i.start).collect::<Vec<_>>(),
        if cfg!(target_os = "macos") { vec![0.0, 1.0, 2.0] } else { vec![0.0, 1.0] }
    );
}

#[test]
fn importing_a_filename_in_the_working_directory_keeps_its_converted_audio_portable() {
    let dir = tempfile::tempdir().unwrap();
    let mp3 = Path::new(env!("CARGO_MANIFEST_DIR")).join("../moody-engine/tests/files/tone.mp3");
    std::fs::copy(mp3, dir.path().join("voice.mp3")).unwrap();
    std::fs::write(dir.path().join("demo.rpp"), video_project(&["voice.mp3"])).unwrap();

    let result = Command::new(env!("CARGO_BIN_EXE_moody"))
        .current_dir(dir.path())
        .args(["import-reaper", "demo.rpp", "Mix"])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    let (store, project) = Store::open(&dir.path().join("Mix")).unwrap();
    let [source] = project.sources.as_slice() else { panic!("expected one imported source") };
    assert_eq!(source.path, "audio/voice.wav");
    assert_eq!(Audio::load_wav(&store.resolve(&source.path)).unwrap().frames() as u64, source.frames);
}
