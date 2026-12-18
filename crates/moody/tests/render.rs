//! `moody render` as a user runs it: the built binary on a project in a temporary folder,
//! with no window and no audio device, and plug-ins looked for only in an empty folder.

use moody_core::Store;
use moody_engine::render::{Job, Outcome, Progress, Range, Scope, Source as From, file_names, run};
use moody_engine::{Audio, Media, Rack, save_wav};
use moody_model::*;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;

const RATE: u32 = 48_000;

struct Song {
    _dir: tempfile::TempDir,
    store: Store,
    project: Project,
    plugins: PathBuf,
    cache: PathBuf,
}

/// A saved project of two tracks and a folder over two seconds, with two sections.
fn song() -> Song {
    let dir = tempfile::tempdir().unwrap();
    let root = moody_core::canonical(dir.path()).unwrap();
    let store = Store::create(&root.join("Night Bus")).unwrap();
    let mut project = Project::new();
    let audio = store.audio_dir();
    std::fs::create_dir_all(&audio).unwrap();
    let mut source = |name: &str, hz: f64| {
        let path = audio.join(format!("{name}.wav"));
        let samples: Vec<f32> = (0..2 * RATE as usize)
            .flat_map(|i| [(0.3 * (std::f64::consts::TAU * hz * i as f64 / RATE as f64).sin()) as f32; 2])
            .collect();
        save_wav(&path, RATE, &samples).unwrap();
        let source = Source {
            id: SourceId::new(),
            path: store.source_path(&path),
            hash: String::new(),
            rate: RATE,
            channels: 2,
            frames: 2 * RATE as u64,
        };
        let id = source.id;
        Op::AddSource(source).apply(&mut project).unwrap();
        id
    };
    let (low, high) = (source("low", 110.0), source("high", 880.0));
    let mut add = |name: &str, parent: Parent, index: usize, source: Option<SourceId>| {
        let track = Track::new(name);
        let (id, lane) = (track.id, track.lanes[0].id);
        Op::InsertTrack { slot: TrackSlot { parent, index }, track }.apply(&mut project).unwrap();
        if let Some(source) = source {
            Op::InsertItem { lane, item: Item::new(source, 0.0, 2.0, 0.0) }.apply(&mut project).unwrap();
        }
        id
    };
    let band = add("Band", Parent::Root, 0, None);
    add("Bass", Parent::Track(band), 0, Some(low));
    add("Keys", Parent::Root, 1, Some(high));
    let sections = &mut project.props.sections;
    sections.push(Section::new("Verse", 0.0, 1.0));
    sections.push(Section::new("Chorus", 1.0, 1.0));
    store.save(&project).unwrap();
    let plugins = root.join("plug-ins");
    std::fs::create_dir_all(&plugins).unwrap();
    let cache = root.join("cache");
    Song { _dir: dir, store, project, plugins, cache }
}

impl Song {
    fn render(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_moody"))
            .arg("render")
            .arg(self.store.document())
            .args(args)
            .arg("--plugin-dir")
            .arg(&self.plugins)
            .arg("--cache-dir")
            .arg(&self.cache)
            .env("HOME", self.store.dir().parent().unwrap())
            .current_dir(self.store.dir().parent().unwrap())
            .output()
            .unwrap()
    }
}

/// The files a run says it wrote, one a line on its standard output.
fn written(out: &Output) -> Vec<PathBuf> {
    String::from_utf8_lossy(&out.stdout).lines().map(PathBuf::from).collect()
}

fn frames(path: &Path) -> usize {
    Audio::load_wav(path).unwrap().frames()
}

#[test]
fn moody_render_writes_the_master_with_no_window_and_says_where() {
    let song = song();
    let out = song.render(&[]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let renders = song.store.dir().join("Renders");
    assert_eq!(written(&out), vec![renders.join("Night Bus - Master - Song.wav")]);
    let wav = hound::WavReader::open(&written(&out)[0]).unwrap();
    assert_eq!((wav.spec().bits_per_sample, wav.spec().sample_rate, wav.duration()), (24, RATE, 2 * RATE));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("rendering 1 file with the command line: 24-bit WAV at 48000 Hz"), "{stderr}");
    // Again: never over the first.
    let again = song.render(&[]);
    assert_eq!(written(&again), vec![renders.join("Night Bus - Master - Song 2.wav")]);
}

#[test]
fn moody_render_takes_sources_ranges_and_settings_from_flags() {
    let song = song();
    let out = song.render(&[
        "--source",
        "all-stems",
        "--source",
        "track:bass",
        "--range",
        "sections",
        "--format",
        "flac",
        "--bits",
        "16",
        "--rate",
        "44100",
        "--tail",
        "0.5",
        "--mono",
        "--pattern",
        "{source} {range} {rate}",
        "--out",
        "elsewhere",
    ]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let names: Vec<String> = written(&out).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!(
        names,
        [
            "Band Verse 44.1k.flac",
            "Band Chorus 44.1k.flac",
            "Keys Verse 44.1k.flac",
            "Keys Chorus 44.1k.flac",
            "Bass Verse 44.1k.flac",
            "Bass Chorus 44.1k.flac"
        ]
    );
    for path in written(&out) {
        assert!(path.starts_with(song.store.dir().parent().unwrap().join("elsewhere")), "{}", path.display());
        let flac = claxon_free::read(&path);
        assert_eq!((flac.rate, flac.channels, flac.bits), (44_100, 1, 16));
        assert_eq!(flac.frames, (1.5 * 44_100.0) as u64);
    }
}

/// The few fields of a FLAC file's STREAMINFO, read by hand: enough to check what the
/// encoder said, without a decoder in this crate.
mod claxon_free {
    pub struct Info {
        pub rate: u32,
        pub channels: u32,
        pub bits: u32,
        pub frames: u64,
    }

    pub fn read(path: &std::path::Path) -> Info {
        let bytes = std::fs::read(path).unwrap();
        assert_eq!(&bytes[..4], b"fLaC");
        // The block header (4 bytes), then min/max block (4) and frame sizes (6).
        let s = &bytes[8 + 10..8 + 18];
        let v = u64::from_be_bytes(s.try_into().unwrap());
        Info {
            rate: (v >> 44) as u32,
            channels: ((v >> 41) & 0x7) as u32 + 1,
            bits: ((v >> 36) & 0x1f) as u32 + 1,
            frames: v & 0xf_ffff_ffff,
        }
    }
}

#[test]
fn moody_render_runs_a_preset_of_the_project_and_writes_what_the_window_would() {
    let song = song();
    let presets = song.store.dir().join("presets").join("render");
    std::fs::create_dir_all(&presets).unwrap();
    std::fs::write(
        presets.join("Ann.toml"),
        "sources = [\"all-stems\"]\nranges = [\"section:chorus\"]\nbits = 16\npattern = \"{source}\"\nthrough_master = true\n",
    )
    .unwrap();
    let out = song.render(&["--preset", "ann"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let files = written(&out);
    assert_eq!(files.len(), 2);
    // The same job run here, as the window runs it, writes the same bytes (N-8).
    let here = tempfile::tempdir().unwrap();
    let settings =
        moody_engine::render::Preset::load(&presets.join("Ann.toml"), moody_engine::render::Place::Project).unwrap().settings;
    let scope = Scope { project: &song.project, selection: None, name: "Night Bus", date: "", rate: RATE };
    let chorus = song.project.props.sections[1].id;
    let tracks = &song.project.tracks;
    let cells = [(From::Track(tracks[0].id), Range::Section(chorus)), (From::Track(tracks[1].id), Range::Section(chorus))];
    let mut media = Media::new();
    media.load(&song.project, song.store.dir());
    let files_here = file_names(&scope, &settings, &cells, here.path()).into_iter().map(Result::unwrap).collect();
    let job = Job { project: song.project.clone(), media, settings: settings.clone(), rate: RATE, files: files_here };
    let plan = Arc::new(job.compile(&mut Rack::default()));
    let mut results = Vec::new();
    run(&job, &plan, &Progress::default(), &[], |_, r| results.push(r));
    for (cli, mine) in files.iter().zip(&results) {
        assert_eq!(mine.outcome, Outcome::Wrote);
        assert_eq!(std::fs::read(cli).unwrap(), std::fs::read(&mine.path).unwrap(), "{}", cli.display());
        assert_eq!(frames(cli), RATE as usize);
    }
}

#[test]
fn moody_render_writes_an_mp3_at_the_bitrate_asked_for() {
    let song = song();
    let out = song.render(&["--format", "mp3", "--bitrate", "192k"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let files = written(&out);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].extension().unwrap(), "mp3");
    let bytes = std::fs::read(&files[0]).unwrap();
    // The first frame's header: MPEG-1 Layer III, 192 kbps (index 11), 48 kHz (index 1).
    assert_eq!((bytes[0], bytes[1] & 0xfe, bytes[2] >> 4, (bytes[2] >> 2) & 3), (0xff, 0xfa, 11, 1));
}

#[test]
fn moody_render_fails_for_what_is_not_there_and_says_why() {
    let song = song();
    let out = song.render(&["--range", "section:Bridge"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("there is no section \"Bridge\""));
    let out = song.render(&["--preset", "Nope"]);
    assert_eq!(out.status.code(), Some(2));
    let out = song.render(&["--format", "ogg"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("not a format: ogg"));
    let out = song.render(&["--format", "mp3", "--bitrate", "300"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("not an MP3 bitrate: 300"));
    // The selection is the window's: there is none here, so that file is not written.
    let out = song.render(&["--range", "selection,song"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(written(&out).len(), 1);
    assert!(String::from_utf8_lossy(&out.stderr).contains("there is no time selection"));
}

#[test]
fn moody_render_renders_a_missing_plugin_dry_unless_strict() {
    let song = song();
    let mut project = song.project.clone();
    let slot = FxSlot::new(FxKind::plugin(PluginFormat::Clap, "com.nowhere.verb", "Nowhere Verb"));
    project.tracks[1].props.fx.push(slot);
    song.store.save(&project).unwrap();
    let out = song.render(&[]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stderr).contains("“Nowhere Verb” is not installed; rendered dry"));
    let out = song.render(&["--strict"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(written(&out).is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("failed: Night Bus - Master - Song"));
}

#[test]
fn moody_render_plays_a_frozen_track_from_its_file_without_its_plugins_and_live_when_the_file_is_lost() {
    let song = song();
    let mut project = song.project.clone();
    let keys = project.tracks[1].id;
    let limiter = FxSlot::new(FxKind::Builtin { name: "limiter".into(), params: [("input".to_string(), 12.0)].into() });
    let missing = FxSlot::new(FxKind::plugin(PluginFormat::Clap, "com.nowhere.verb", "Nowhere Verb"));
    let mut props = project.track(keys).unwrap().props.clone();
    props.fx = vec![limiter, missing];
    Op::SetTrack { id: keys, props: props.clone() }.apply(&mut project).unwrap();
    // Frozen as the window freezes it, the missing plug-in passing the sound.
    let mut media = Media::new();
    media.load(&project, song.store.dir());
    let id = SourceId::new();
    let job = moody_engine::freeze::job(&project, keys, id, &song.store.freeze_dir(), RATE, &media).unwrap();
    let plan = Arc::new(job.compile(&mut Rack::default()));
    let mut results = Vec::new();
    run(&job, &plan, &Progress::default(), &[], |_, r| results.push(r));
    assert_eq!(results[0].outcome, Outcome::Wrote);
    let key = moody_engine::freeze::key(&project, project.track(keys).unwrap());
    props.freeze = Some(Freeze::new(id, key));
    Op::SetTrack { id: keys, props }.apply(&mut project).unwrap();
    song.store.save(&project).unwrap();

    // Strict, as the plug-in it does not need is not looked for.
    let out = song.render(&["--strict"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let frozen = Audio::load_wav(&written(&out)[0]).unwrap();
    assert!(frozen.channels[0].iter().any(|x| x.abs() > 0.1));

    std::fs::remove_dir_all(song.store.freeze_dir()).unwrap();
    let out = song.render(&[]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("“Keys” is frozen, but its frozen audio cannot be read"), "{stderr}");
    assert!(stderr.contains("it renders live") && stderr.contains("“Nowhere Verb” is not installed"), "{stderr}");
    let live = Audio::load_wav(&written(&out)[0]).unwrap();
    // 24-bit files of the same mix: live and frozen differ by no more than their last bit.
    let diff = frozen.channels[0].iter().zip(&live.channels[0]).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(diff < 1e-6, "frozen and live renders differ by {diff}");
}
