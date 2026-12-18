//! The time budgets of SPEC §1, checked against the real window code, headless.

use eframe::egui::{self, Pos2, vec2};
use moody_core::Store;
use moody_model::{Item, Op, Parent, Project, Source, SourceId, Track, TrackSlot};
use moody_ui::{App, Options};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const RATE: u32 = 48_000;
const SECONDS: u32 = 180;
const FILES: usize = 6;
const TRACKS: usize = 60;
const ITEMS: usize = 30;

/// A mono 16-bit WAV of `SECONDS` of a tone, written by hand: the engine's writer is
/// stereo float, which would be four times the size. Kept between runs.
fn wav(dir: &Path, n: usize) -> PathBuf {
    let path = dir.join(format!("tone-{n}.wav"));
    let frames = RATE * SECONDS;
    let bytes = frames * 2;
    if std::fs::metadata(&path).is_ok_and(|m| m.len() == bytes as u64 + 44) {
        return path;
    }
    let mut out = Vec::with_capacity(bytes as usize + 44);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(bytes + 36).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&bytes.to_le_bytes());
    for i in 0..frames {
        let swell = ((i as f32 / RATE as f32) * 0.7 + n as f32).sin().abs();
        let s = (i as f32 * (0.02 + n as f32 * 0.01)).sin() * swell * 12_000.0;
        out.extend_from_slice(&(s as i16).to_le_bytes());
    }
    std::fs::write(&path, out).unwrap();
    path
}

/// A project folder of `TRACKS` tracks with `ITEMS` items each, on a few long files.
fn project(root: &Path) -> PathBuf {
    let media = root.join("media");
    std::fs::create_dir_all(&media).unwrap();
    let files: Vec<PathBuf> = (0..FILES).map(|n| wav(&media, n)).collect();
    let dir = root.join("Big Night");
    let _ = std::fs::remove_dir_all(&dir);
    let store = Store::create(&dir).unwrap();
    let mut project = Project::new();
    let root = Parent::Root;
    let sources: Vec<SourceId> = files
        .iter()
        .enumerate()
        .map(|(n, file)| {
            let source = Source {
                id: SourceId::new(),
                path: file.to_string_lossy().to_string(),
                hash: format!("budget-{n}"),
                rate: RATE,
                channels: 1,
                frames: (RATE * SECONDS) as u64,
            };
            let id = source.id;
            Op::AddSource(source).apply(&mut project).unwrap();
            id
        })
        .collect();
    for t in 0..TRACKS {
        let track = Track::new(format!("Track {}", t + 1));
        let lane = track.lanes[0].id;
        Op::InsertTrack { slot: TrackSlot { parent: root, index: t }, track }.apply(&mut project).unwrap();
        for i in 0..ITEMS {
            let source = sources[(t + i) % FILES];
            let item = Item::new(source, i as f64 * 6.0, 5.0, ((t * 7 + i * 13) % 170) as f64);
            Op::InsertItem { lane, item }.apply(&mut project).unwrap();
        }
    }
    store.save(&project).unwrap();
    dir
}

fn frame(ctx: &egui::Context, app: &mut App, time: f64) {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0))),
        time: Some(time),
        focused: true,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| app.frame(ui));
    output.textures_delta.clear();
}

#[test]
fn a_sixty_track_project_shows_its_timeline_within_two_seconds() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("budget");
    let dir = project(&root);
    let home = root.join("home");
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let options = Options {
        paths: vec![dir],
        started: Instant::now(),
        audio: false,
        simulated: None,
        ideas_dir: home.join("Ideas"),
        cache_dir: home.join("Cache"),
        machine_path: home.join("settings.json"),
        settings_path: home.join("settings.toml"),
        themes_dir: home.join("themes"),
        keymap_path: home.join("keymap.toml"),
        plugin_dirs: Vec::new(),
        finder: false,
        title_bar: false,
        assistant: Some(crate::rig::stand_in()),
        reports: None,
        updates: None,
    };

    // From launch to the frame after the project has been opened and drawn.
    let begin = Instant::now();
    let ctx = egui::Context::default();
    moody_ui::add_fonts(&ctx);
    let mut app = App::new(options);
    app.set_mcp_enabled(false);
    for n in 0..3 {
        frame(&ctx, &mut app, n as f64 / 60.0);
    }
    let shown = begin.elapsed();
    assert_eq!(app.session().project().all_tracks().len(), TRACKS);
    assert!(app.loading() > 0, "the audio is still loading when the timeline is first shown");
    println!("60 tracks shown after {shown:?}, {} files still loading", app.loading());
    // SPEC B-4 allows 2 s. Debug builds take 0.15 to 0.35 s alone, but over 1 s on CI's
    // macOS runner beside the other tests: the SPEC's own limit is what does not flake.
    assert!(shown < Duration::from_secs(2), "opening took {shown:?}");

    // The peaks fill in afterwards.
    let deadline = Instant::now() + Duration::from_secs(120);
    while app.loading() > 0 {
        assert!(Instant::now() < deadline, "the audio never finished loading");
        std::thread::sleep(Duration::from_millis(5));
        frame(&ctx, &mut app, 1.0);
    }
    println!("peaks all there after {:?}", begin.elapsed());
}
