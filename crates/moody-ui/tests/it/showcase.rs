//! The showcase video's frames and sound, made from the real window driven through a
//! storyboard. Not a test of anything: it is ignored, and run on its own with
//!
//! ```text
//! cargo test --release -p moody-ui --test it showcase -- --ignored --nocapture
//! swift tools/showcase/assemble.swift
//! ```
//!
//! It synthesises a short song (a WAV per instrument), opens it on the simulated devices
//! with the test plug-ins installed, and drives `App::frame` with a pointer and keys that
//! move as a person's would. Every frame is rendered offscreen, a cursor and a caption are
//! drawn over it on a layer of its own, and it is written as a PNG of 1920 × 1200 to
//! `target/showcase/frames/`; what the simulated output played during each frame is laid
//! end to end in `target/showcase/moody-showcase.wav`. Nothing is played aloud, and no
//! device, window or screen is used.

use crate::rig::*;
use eframe::egui::{self, Color32, Event, Key, Modifiers, PointerButton, Pos2, Rect, Stroke, pos2, vec2};
use moody_engine::SimSpec;
use moody_ui::{App, Options};
use serde_json::json;
use std::f64::consts::TAU;
use std::path::{Path, PathBuf};
use std::time::Instant;

// ---- the song ------------------------------------------------------------------------

const SR: usize = 48_000;
const BEAT: f64 = 0.5; // 120 bpm
const BAR: f64 = 4.0 * BEAT;
const BARS: usize = 16;
const SONG: f64 = BARS as f64 * BAR;

/// A small random number generator, so the song is the same on every run.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }
}

fn hz(midi: f64) -> f64 {
    440.0 * 2f64.powf((midi - 69.0) / 12.0)
}

/// The chord of bar `bar` (from 0): Am, F, C, G, and Am to end on.
fn chord(bar: usize) -> [f64; 3] {
    if bar == BARS - 1 {
        return [57.0, 60.0, 64.0];
    }
    [[57.0, 60.0, 64.0], [53.0, 57.0, 60.0], [55.0, 60.0, 64.0], [55.0, 59.0, 62.0]][bar % 4]
}

fn root(bar: usize) -> f64 {
    if bar == BARS - 1 {
        return 33.0;
    }
    [33.0, 29.0, 36.0, 31.0][bar % 4]
}

/// A track's audio: one buffer per channel, the length of the song.
struct Part(Vec<Vec<f64>>);

impl Part {
    fn new(channels: usize) -> Self {
        Part(vec![vec![0.0; (SONG * SR as f64) as usize]; channels])
    }

    /// Adds `sound` to channel `ch` from `at` seconds.
    fn add(&mut self, ch: usize, at: f64, sound: &[f64]) {
        let start = (at * SR as f64).round() as usize;
        let buf = &mut self.0[ch];
        for (i, s) in sound.iter().enumerate() {
            if let Some(x) = buf.get_mut(start + i) {
                *x += s;
            }
        }
    }

    fn add_all(&mut self, at: f64, sound: &[f64]) {
        for ch in 0..self.0.len() {
            self.add(ch, at, sound);
        }
    }

    /// Scaled so its loudest sample is at `peak`, faded out over its last half second.
    fn finish(mut self, peak: f64) -> Self {
        let max = self.0.iter().flatten().fold(0f64, |m, x| m.max(x.abs())).max(1e-9);
        let len = self.0[0].len();
        let fade = SR / 2;
        for buf in &mut self.0 {
            for (i, x) in buf.iter_mut().enumerate() {
                *x *= peak / max;
                if i + fade > len {
                    *x *= (len - i) as f64 / fade as f64;
                }
            }
        }
        self
    }

    /// Writes it as a 32-bit float WAV of as many channels as it has.
    fn write(&self, path: &Path) {
        let channels = self.0.len();
        let mut data = Vec::with_capacity(self.0[0].len() * channels * 4);
        for i in 0..self.0[0].len() {
            for buf in &self.0 {
                data.extend_from_slice(&(buf[i] as f32).to_le_bytes());
            }
        }
        write_wav(path, channels as u16, &data);
    }
}

/// A WAV file of 32-bit float samples at 48 kHz, `data` already interleaved as bytes.
fn write_wav(path: &Path, channels: u16, data: &[u8]) {
    let mut out = Vec::with_capacity(data.len() + 44);
    let block = channels as u32 * 4;
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&(SR as u32).to_le_bytes());
    out.extend_from_slice(&(SR as u32 * block).to_le_bytes());
    out.extend_from_slice(&(block as u16).to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    std::fs::write(path, out).unwrap();
}

/// Samples of `secs` seconds made by `f(t)`.
fn sound(secs: f64, mut f: impl FnMut(f64) -> f64) -> Vec<f64> {
    (0..(secs * SR as f64) as usize).map(|i| f(i as f64 / SR as f64)).collect()
}

fn kick(noise: &mut Noise) -> Vec<f64> {
    let mut phase = 0.0;
    sound(0.45, |t| {
        phase += TAU * (46.0 + 95.0 * (-t * 32.0).exp()) / SR as f64;
        let click = if t < 0.004 { noise.next() * 0.25 * (1.0 - t / 0.004) } else { 0.0 };
        phase.sin() * (-t * 6.5).exp() + click
    })
}

fn snare(noise: &mut Noise) -> Vec<f64> {
    let mut last = 0.0;
    sound(0.32, |t| {
        let n = noise.next();
        let hp = n - last;
        last = n;
        (TAU * 188.0 * t).sin() * (-t * 28.0).exp() * 0.6 + hp * 0.45 * (-t * 15.0).exp()
    })
}

fn hat(noise: &mut Noise, open: bool) -> Vec<f64> {
    let (mut a, mut b) = (0.0, 0.0);
    let decay = if open { 11.0 } else { 60.0 };
    sound(if open { 0.35 } else { 0.08 }, |t| {
        let n = noise.next();
        let hp1 = n - a;
        a = n;
        let hp2 = hp1 - b;
        b = hp1;
        hp2 * (-t * decay).exp()
    })
}

/// Two one-pole low passes in a row.
struct LowPass(f64, f64);

impl LowPass {
    fn run(&mut self, x: f64, cutoff: f64) -> f64 {
        let a = 1.0 - (-TAU * cutoff / SR as f64).exp();
        self.0 += a * (x - self.0);
        self.1 += a * (self.0 - self.1);
        self.1
    }
}

fn bass_note(midi: f64, len: f64) -> Vec<f64> {
    let f = hz(midi);
    let mut lp = LowPass(0.0, 0.0);
    let mut phase = 0.0f64;
    sound(len, |t| {
        phase = (phase + f / SR as f64).fract();
        let saw = 2.0 * phase - 1.0;
        let square = if phase < 0.5 { 0.6 } else { -0.6 };
        let y = lp.run(saw * 0.7 + square * 0.5, 160.0 + 1100.0 * (-t * 14.0).exp());
        let env = (t / 0.004).min(1.0) * ((len - t) / 0.02).clamp(0.0, 1.0);
        y * env
    })
}

/// A chord tone of the pad, `cents` out of tune, held for `len` with a slow attack and a tail.
fn pad_note(midi: f64, cents: f64, len: f64) -> Vec<f64> {
    let f = hz(midi) * 2f64.powf(cents / 1200.0);
    let mut lp = LowPass(0.0, 0.0);
    let mut phase = 0.0f64;
    let tail = 0.7;
    sound(len + tail, |t| {
        phase = (phase + f / SR as f64).fract();
        let y = lp.run(2.0 * phase - 1.0, 1300.0 + 300.0 * (TAU * 0.25 * t).sin());
        let env = (t / 0.35).min(1.0) * if t > len { 1.0 - (t - len) / tail } else { 1.0 };
        y * env
    })
}

/// A plucked string (Karplus-Strong).
fn pluck(noise: &mut Noise, midi: f64, len: f64) -> Vec<f64> {
    let n = (SR as f64 / hz(midi)).round() as usize;
    let mut buf: Vec<f64> = (0..n).map(|_| noise.next()).collect();
    for i in 1..n {
        buf[i] = 0.5 * (buf[i] + buf[i - 1]);
    }
    let mut i = 0;
    sound(len, |t| {
        let out = buf[i % n];
        buf[i % n] = 0.5 * (buf[i % n] + buf[(i + 1) % n]) * 0.997;
        i += 1;
        out * ((len - t) / 0.05).clamp(0.0, 1.0)
    })
}

fn lead_note(midi: f64, len: f64) -> Vec<f64> {
    let f = hz(midi);
    let mut phase = 0.0f64;
    sound(len + 0.08, |t| {
        let vibrato = if t > 0.15 { 1.0 + 0.006 * (TAU * 5.5 * t).sin() } else { 1.0 };
        phase += TAU * f * vibrato / SR as f64;
        let y = phase.sin() + 0.28 * (2.0 * phase).sin() + 0.12 * (3.0 * phase).sin();
        let env = (t / 0.015).min(1.0) * if t > len { 1.0 - (t - len) / 0.08 } else { 1.0 };
        y * env
    })
}

/// The lead's melody over the chorus (bars 9 to 12): midi note, beat from the chorus' start
/// and length in beats. `take` gives the three takes their differences.
fn melody(take: usize) -> Vec<(f64, f64, f64)> {
    let mut notes = vec![
        (76.0, 0.0, 1.0),
        (74.0, 1.5, 0.5),
        (72.0, 2.0, 1.0),
        (69.0, 3.0, 1.0),
        (72.0, 4.0, 1.5),
        (74.0, 5.5, 0.5),
        (72.0, 6.0, 0.5),
        (69.0, 6.5, 1.5),
        (76.0, 8.0, 1.0),
        (79.0, 9.0, 1.0),
        (76.0, 10.0, 0.5),
        (74.0, 10.5, 0.5),
        (72.0, 11.0, 1.0),
        (74.0, 12.0, 1.5),
        (76.0, 13.5, 0.5),
        (74.0, 14.0, 2.0),
    ];
    match take {
        1 => {
            notes[4] = (76.0, 4.0, 1.5);
            notes[9] = (81.0, 9.0, 1.0);
        }
        2 => {
            notes[1] = (76.0, 1.5, 0.5);
            notes[13] = (79.0, 12.0, 1.5);
        }
        _ => {}
    }
    notes
}

fn lead_part(take: usize, from_bar: usize) -> Part {
    let mut part = Part::new(1);
    for (midi, beat, len) in melody(take) {
        part.add(0, from_bar as f64 * BAR + beat * BEAT, &lead_note(midi, len * BEAT * 0.92));
    }
    part
}

/// Writes the song's parts to `dir`, one file per track, and returns them in track order.
pub(crate) fn write_song(dir: &Path) -> Vec<PathBuf> {
    std::fs::create_dir_all(dir).unwrap();
    let mut noise = Noise(0x9E37_79B9_7F4A_7C15);
    let (k, s) = (kick(&mut noise), snare(&mut noise));
    let mut kick_part = Part::new(1);
    let mut snare_part = Part::new(1);
    let mut hats = Part::new(2);
    let mut bass = Part::new(1);
    let mut keys = Part::new(2);
    let mut guitar = Part::new(1);
    for bar in 0..BARS {
        let t0 = bar as f64 * BAR;
        if bar < 14 {
            for beat in [0.0, 2.0] {
                kick_part.add(0, t0 + beat * BEAT, &k);
            }
            if bar % 2 == 1 && bar >= 4 {
                kick_part.add(0, t0 + 2.5 * BEAT, &k);
            }
        }
        if (4..14).contains(&bar) {
            for beat in [1.0, 3.0] {
                snare_part.add(0, t0 + beat * BEAT, &s);
            }
            if bar == 7 || bar == 11 {
                for sixteenth in [3.25, 3.5, 3.75] {
                    snare_part.add(0, t0 + sixteenth * BEAT, &s.iter().map(|x| x * 0.6).collect::<Vec<_>>());
                }
            }
        }
        for eighth in 0..8 {
            let open = eighth == 7 && bar % 2 == 1;
            let level = if eighth % 2 == 0 { 0.7 } else { 1.0 };
            for ch in 0..2 {
                let h: Vec<f64> = hat(&mut noise, open).iter().map(|x| x * level).collect();
                hats.add(ch, t0 + eighth as f64 * BEAT / 2.0, &h);
            }
        }
        if (2..BARS).contains(&bar) {
            let r = root(bar);
            let pattern = [0.0, 0.0, 12.0, 0.0, 0.0, 12.0, 0.0, 7.0];
            for (eighth, step) in pattern.iter().enumerate() {
                if bar == BARS - 1 && eighth > 0 {
                    break;
                }
                let len = if bar == BARS - 1 { BAR } else { BEAT * 0.45 };
                bass.add(0, t0 + eighth as f64 * BEAT / 2.0, &bass_note(r + step, len));
            }
        }
        for (n, note) in chord(bar).iter().enumerate() {
            let len = if bar == BARS - 1 { BAR * 0.8 } else { BAR };
            let spread = [-7.0, 2.0, 9.0][n];
            keys.add(0, t0, &pad_note(*note, -spread, len));
            keys.add(1, t0, &pad_note(*note, spread, len));
            keys.add_all(t0, &pad_note(*note - 12.0, 0.0, len).iter().map(|x| x * 0.4).collect::<Vec<_>>());
        }
        if bar >= 4 {
            let tones = chord(bar);
            for (eighth, n) in [0usize, 1, 2, 1, 0, 1, 2, 1].iter().enumerate() {
                if bar == BARS - 1 && eighth > 2 {
                    break;
                }
                let at = t0 + eighth as f64 * BEAT / 2.0;
                guitar.add(0, at, &pluck(&mut noise, tones[*n] + 12.0, 0.9));
            }
        }
    }
    let parts = [
        ("Kick", kick_part.finish(0.48)),
        ("Snare", snare_part.finish(0.35)),
        ("Hats", hats.finish(0.135)),
        ("Bass", bass.finish(0.34)),
        ("Keys", keys.finish(0.2)),
        ("Guitar", guitar.finish(0.26)),
        ("Lead", lead_part(0, 8).finish(0.23)),
    ];
    let mut paths = Vec::new();
    for (name, part) in parts {
        let path = dir.join(format!("{name}.wav"));
        part.write(&path);
        paths.push(path);
    }
    for take in [1, 2] {
        lead_part(take, 8).finish(0.23).write(&dir.join(format!("Lead take {}.wav", take + 1)));
    }
    paths
}

// ---- the window ------------------------------------------------------------------------

/// Where the showcase writes: `target/showcase`.
fn out_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/showcase")
}

/// The window on the song: simulated devices (the default one stereo, an interface with
/// eight outputs), the test plug-ins installed and scanned, the tracks arranged and two more
/// takes of the lead recorded. The project is saved and opened again, as a person would
/// find it the next day, so the takes' audio is read as any other's.
fn open_song(test: &str) -> Rig {
    let paths = write_song(&out_dir().join("song"));
    let home = scratch(&format!("{test}-home"));
    let found = [test_plugin_named(&home.join("CLAP"), "moody-test"), test_vst3_plugin(&home.join("CLAP"))]
        .into_iter()
        .map(|bundle| {
            let plugins = moody_plugins::describe_bundle(&bundle).unwrap();
            (bundle, moody_plugins::Outcome::Plugins(plugins))
        })
        .collect();
    moody_plugins::prime_cache(&home.join("Cache"), found).unwrap();
    let open = |paths: Vec<PathBuf>, tracks: usize| {
        let options = Options {
            paths,
            started: Instant::now(),
            audio: true,
            simulated: Some(moody_engine::Drive::Stepped),
            ideas_dir: home.join("Ideas"),
            cache_dir: home.join("Cache"),
            machine_path: home.join("settings.json"),
            settings_path: home.join("settings.toml"),
            themes_dir: home.join("themes"),
            keymap_path: home.join("keymap.toml"),
            plugin_dirs: vec![home.join("CLAP")],
            finder: false,
            title_bar: false,
            assistant: Some(crate::rig::stand_in()),
            reports: None,
            updates: None,
        };
        let mut app = App::new(options);
        app.simulate_devices(vec![SimSpec::new("MacBook Speakers", 2, 1), SimSpec::new("Studio Interface", 8, 8)]);
        let mut rig = Rig::with_app(test, app);
        // As the real window: ⌘- and ⌘= are the timeline's, not egui's zoom of everything.
        rig.ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let deadline = Instant::now() + std::time::Duration::from_secs(20);
        while rig.app.loading() > 0 || rig.tracks().len() < tracks {
            assert!(Instant::now() < deadline, "the audio never finished loading");
            std::thread::sleep(std::time::Duration::from_millis(2));
            rig.frame(vec![], NONE);
        }
        rig.wait(0.1);
        rig
    };
    let mut rig = open(paths, 7);
    arrange(&mut rig);
    let dir = out_dir().join("song");
    take(&mut rig, "Lead", &dir.join("Lead take 2.wav"), 16.0, 24.0);
    take(&mut rig, "Lead", &dir.join("Lead take 3.wav"), 16.0, 24.0);
    rig.wait(0.1);
    rig.app.write();
    let project = rig.app.store().unwrap().dir().to_path_buf();
    drop(rig);
    let mut rig = open(vec![project], 9);
    // The whole song in sight.
    while rig.app.layout().pps * SONG > rig.app.layout().lanes.width() as f64 {
        rig.key(Key::Minus, CMD);
    }
    rig.app.session_mut().view_mut().selection = Default::default();
    rig.wait(0.1);
    rig
}

pub(crate) fn id_of(rig: &Rig, name: &str) -> moody_model::TrackId {
    let project = rig.app.session().project();
    let tracks = project.tracks_flat();
    tracks.iter().find(|(t, _)| t.props.name == name).unwrap_or_else(|| panic!("no track {name}")).0.id
}

pub(crate) fn run_on(rig: &mut Rig, names: &[&str], action: &str, args: serde_json::Value) {
    let ids: Vec<_> = names.iter().map(|n| id_of(rig, n)).collect();
    let session = rig.app.session_mut();
    session.view_mut().selection.tracks = ids.into_iter().collect();
    session.run(action, args).unwrap_or_else(|e| panic!("{action}: {e}"));
}

/// The drums in a folder, a reverb return fed by sends, pans, and the song's sections.
fn arrange(rig: &mut Rig) {
    run_on(rig, &["Kick"], "track.add", json!({ "name": "Drums" }));
    run_on(rig, &["Drums"], "track.move_to", json!({ "index": 0 }));
    for name in ["Kick", "Snare", "Hats"] {
        let folder = id_of(rig, "Drums").to_string();
        run_on(rig, &[name], "track.move_into", json!({ "parent": folder }));
    }
    run_on(rig, &["Lead"], "track.add", json!({ "name": "Reverb" }));
    let reverb = id_of(rig, "Reverb").to_string();
    rig.app.session_mut().run("fx.add", json!({ "kind": "reverb", "track": reverb })).unwrap();
    for (name, db) in [("Keys", -9.0), ("Snare", -16.0), ("Lead", -7.0)] {
        run_on(rig, &[name], "send.add", json!({ "to": reverb, "db": db }));
    }
    for (name, pan) in [("Hats", 0.25), ("Guitar", -0.4), ("Lead", 0.12)] {
        run_on(rig, &[name], "track.set_pan", json!({ "pan": pan }));
    }
    for (name, db) in [("Kick", -1.0), ("Hats", -3.0), ("Keys", -2.0)] {
        run_on(rig, &[name], "track.set_gain", json!({ "db": db }));
    }
    for (name, bar) in [("Intro", 1), ("Verse", 5), ("Chorus", 9), ("Outro", 13)] {
        rig.app.session_mut().run("section.add", json!({ "name": name, "at_bar": bar, "bars": 4 })).unwrap();
    }
    rig.app.session_mut().view_mut().selection.tracks.clear();
    rig.wait(0.1);
    rig.wait(0.1);
}

// ---- the camera ------------------------------------------------------------------------

const FPS: f64 = 30.0;
/// The window is written at 1920 × 1200, with the caption band of 80 under it.
const VIDEO_W: u32 = 1920;
const WINDOW_H: u32 = 1200;
const BAND_H: u32 = 80;
const AMBER: Color32 = Color32::from_rgb(240, 168, 58);

/// Scales a picture of 3w × 3h pixels to 2w × 2h, each pixel the mean of the area it covers,
/// and writes it as RGB into `out`.
fn shrink(image: &image::RgbaImage, out: &mut [u8]) {
    let (w, h) = (image.width() as usize, image.height() as usize);
    let ow = w * 2 / 3;
    let src = image.as_raw();
    // Across first, into sums of three weights.
    let mut across = vec![0u16; ow * h * 3];
    for y in 0..h {
        let row = &src[y * w * 4..(y + 1) * w * 4];
        let dst = &mut across[y * ow * 3..(y + 1) * ow * 3];
        for k in 0..w / 3 {
            for c in 0..3 {
                let (a, b, d) = (row[k * 12 + c] as u16, row[k * 12 + 4 + c] as u16, row[k * 12 + 8 + c] as u16);
                dst[k * 6 + c] = 2 * a + b;
                dst[k * 6 + 3 + c] = b + 2 * d;
            }
        }
    }
    for k in 0..h / 3 {
        let (a, b, d) = (&across[3 * k * ow * 3..], &across[(3 * k + 1) * ow * 3..], &across[(3 * k + 2) * ow * 3..]);
        let (top, rest) = out[2 * k * ow * 3..(2 * k + 2) * ow * 3].split_at_mut(ow * 3);
        for i in 0..ow * 3 {
            top[i] = ((2 * a[i] as u32 + b[i] as u32 + 4) / 9) as u8;
            rest[i] = ((b[i] as u32 + 2 * d[i] as u32 + 4) / 9) as u8;
        }
    }
}

/// Writes frames on worker threads: shrunk, the band put under the window, as PNG.
struct Saver {
    send: Option<std::sync::mpsc::SyncSender<(u64, image::RgbaImage, image::RgbaImage)>>,
    workers: Vec<std::thread::JoinHandle<()>>,
}

impl Saver {
    fn new(dir: PathBuf) -> Self {
        let (send, receive) = std::sync::mpsc::sync_channel::<(u64, image::RgbaImage, image::RgbaImage)>(12);
        let receive = std::sync::Arc::new(std::sync::Mutex::new(receive));
        let workers = (0..6)
            .map(|_| {
                let (receive, dir) = (receive.clone(), dir.clone());
                std::thread::spawn(move || {
                    loop {
                        let job = receive.lock().unwrap().recv();
                        let Ok((n, window, band)) = job else { break };
                        let mut rgb = vec![0u8; (VIDEO_W * (WINDOW_H + BAND_H) * 3) as usize];
                        let split = (VIDEO_W * WINDOW_H * 3) as usize;
                        let (top, bottom) = rgb.split_at_mut(split);
                        shrink(&window, top);
                        shrink(&band, bottom);
                        let file = std::fs::File::create(dir.join(format!("f{n:05}.png"))).unwrap();
                        let encoder = image::codecs::png::PngEncoder::new_with_quality(
                            std::io::BufWriter::new(file),
                            image::codecs::png::CompressionType::Fast,
                            image::codecs::png::FilterType::Sub,
                        );
                        image::ImageEncoder::write_image(
                            encoder,
                            &rgb,
                            VIDEO_W,
                            WINDOW_H + BAND_H,
                            image::ExtendedColorType::Rgb8,
                        )
                        .unwrap();
                    }
                })
            })
            .collect();
        Saver { send: Some(send), workers }
    }

    fn finish(&mut self) {
        self.send = None;
        for worker in self.workers.drain(..) {
            worker.join().unwrap();
        }
    }
}

/// The band under the window: what is being shown, and the keys pressed.
struct Band {
    ctx: egui::Context,
    renderer: egui_kittest::LazyRenderer,
    output: egui::FullOutput,
}

impl Band {
    fn new() -> Self {
        let ctx = egui::Context::default();
        ctx.add_font_provider(std::sync::Arc::new(egui_system_font_provider::SystemFontProvider::new()));
        ctx.set_missing_glyph_policy(egui::MissingGlyphPolicy::Panic);
        moody_ui::add_fonts(&ctx);
        Band { ctx, renderer: Default::default(), output: Default::default() }
    }

    fn draw(&mut self, time: f64, caption: &str, caption_age: f32, badge: Option<(&str, f32)>) {
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440.0, BAND_H as f32 / 4.0 * 3.0))),
            time: Some(time),
            focused: true,
            ..Default::default()
        };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(PIXELS_PER_POINT);
        let mut output = self.ctx.run_ui(input, |ui| {
            let p = ui.painter();
            let full = ui.ctx().content_rect();
            p.rect_filled(full, 0.0, Color32::from_rgb(17, 18, 22));
            p.line_segment([full.left_top(), full.right_top()], Stroke::new(1.0, Color32::from_rgb(48, 50, 58)));
            let fade = (caption_age / 0.3).clamp(0.0, 1.0);
            let slide = (1.0 - fade) * 8.0;
            let mid = full.center().y;
            p.rect_filled(Rect::from_min_size(pos2(24.0, mid - 13.0), vec2(4.0, 26.0)), 2.0, AMBER.gamma_multiply(fade));
            let galley = p.layout_no_wrap(
                caption.to_string(),
                egui::FontId::proportional(21.0),
                Color32::from_rgb(236, 236, 240).gamma_multiply(fade),
            );
            p.galley(pos2(40.0 + slide, mid - galley.size().y / 2.0), galley, Color32::WHITE);
            let mark = p.layout_no_wrap("Moody".into(), egui::FontId::proportional(15.0), Color32::from_rgb(110, 112, 122));
            let mark_x = full.right() - 24.0 - mark.size().x;
            p.galley(pos2(mark_x, mid - mark.size().y / 2.0), mark, Color32::WHITE);
            if let Some((keys, age)) = badge {
                let a = (1.0 - ((age - 1.4) / 0.3).clamp(0.0, 1.0)) * (age / 0.1).clamp(0.0, 1.0);
                let text = p.layout_no_wrap(
                    keys.into(),
                    egui::FontId::proportional(20.0),
                    Color32::from_rgb(20, 20, 24).gamma_multiply(a),
                );
                let size = text.size() + vec2(22.0, 10.0);
                let rect = Rect::from_min_size(pos2(mark_x - 24.0 - size.x, mid - size.y / 2.0), size);
                p.rect_filled(rect, 6.0, Color32::from_rgb(232, 232, 236).gamma_multiply(a));
                p.rect_filled(
                    Rect::from_min_max(pos2(rect.left(), rect.bottom() - 3.0), rect.right_bottom()),
                    egui::CornerRadius { nw: 0, ne: 0, sw: 6, se: 6 },
                    Color32::from_rgb(170, 170, 178).gamma_multiply(a),
                );
                p.galley(rect.min + vec2(11.0, 4.0), text, Color32::BLACK);
            }
        });
        egui_kittest::TestRenderer::handle_delta(&mut self.renderer, &mut output.textures_delta);
        self.output = output;
    }

    fn render(&mut self) -> image::RgbaImage {
        egui_kittest::TestRenderer::render(&mut self.renderer, &self.ctx, &self.output).unwrap()
    }
}

/// What is drawn over the window: the pointer, and rings where it clicked.
#[derive(Clone)]
struct Overlay {
    pointer: Pos2,
    down: bool,
    rings: Vec<(Pos2, f32)>,
}

fn paint_overlay(ctx: &egui::Context, o: &Overlay) {
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Debug, egui::Id::unique("showcase-pointer")));
    for (at, age) in &o.rings {
        let p = (age / 0.45).clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - p) * (1.0 - p);
        painter.add(egui::Shape::circle_stroke(*at, 5.0 + 17.0 * ease, Stroke::new(2.5, AMBER.gamma_multiply(1.0 - p))));
    }
    if o.down {
        painter.add(egui::Shape::circle_filled(o.pointer, 10.0, AMBER.gamma_multiply(0.45)));
    }
    let s = 1.35;
    let shape = [(0.0, 0.0), (0.0, 17.0), (4.2, 13.2), (7.2, 19.6), (9.8, 18.5), (6.9, 12.3), (12.2, 12.2)];
    let points = |off: egui::Vec2| shape.iter().map(|(x, y)| o.pointer + off + vec2(*x, *y) * s).collect::<Vec<_>>();
    let mesh = |pts: &[Pos2], colour: Color32| {
        let mut mesh = egui::Mesh::default();
        for p in pts {
            mesh.colored_vertex(*p, colour);
        }
        for [a, b, c] in [[0, 1, 2], [0, 2, 5], [0, 5, 6], [2, 3, 4], [2, 4, 5]] {
            mesh.add_triangle(a, b, c);
        }
        egui::Shape::mesh(mesh)
    };
    painter.add(mesh(&points(vec2(1.2, 2.0)), Color32::from_black_alpha(70)));
    let pts = points(vec2(0.0, 0.0));
    painter.add(mesh(&pts, Color32::WHITE));
    painter.add(egui::Shape::closed_line(pts, Stroke::new(1.3, Color32::BLACK)));
}

/// The window being filmed.
struct Show {
    rig: Rig,
    overlay: Overlay,
    clicks: Vec<(Pos2, u64)>,
    mods: Modifiers,
    caption: (String, u64),
    badge: Option<(String, u64)>,
    frame: u64,
    audio: Vec<f32>,
    band: Band,
    saver: Saver,
    /// Every how many frames one is written: 1 for the video, more for a quick look.
    every: u64,
    scenes: Vec<(u64, String)>,
}

impl Show {
    fn secs(&self) -> f64 {
        self.frame as f64 / FPS
    }

    /// One frame of the video: the device plays a frame's worth, the window draws with
    /// `events`, and the picture and the sound are kept.
    fn step(&mut self, mut events: Vec<Event>) {
        let mut heard = self.rig.app.hear_device(1.0 / FPS);
        heard.resize(2 * (SR as f64 / FPS) as usize, 0.0);
        self.audio.extend(heard);
        events.insert(0, Event::ModifiersChanged(self.mods));
        events.insert(1, Event::PointerMoved(self.overlay.pointer));
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0))),
            time: Some(self.rig.time),
            events,
            focused: true,
            ..Default::default()
        };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(PIXELS_PER_POINT);
        self.rig.time += 1.0 / FPS;
        let now = self.frame;
        self.clicks.retain(|(_, at)| now - at < 20);
        self.overlay.rings = self.clicks.iter().map(|(p, at)| (*p, (now - at) as f32 / FPS as f32)).collect();
        let overlay = self.overlay.clone();
        let app = &mut self.rig.app;
        let mut output = self.rig.ctx.run_ui(input, |ui| {
            app.frame(ui);
            paint_overlay(ui.ctx(), &overlay);
        });
        egui_kittest::TestRenderer::handle_delta(&mut self.rig.renderer, &mut output.textures_delta);
        self.rig.output = output;
        let age = |since: u64| (now - since) as f32 / FPS as f32;
        let badge = self.badge.as_ref().map(|(k, since)| (k.as_str(), age(*since))).filter(|(_, a)| *a < 1.8);
        self.band.draw(self.rig.time, &self.caption.0, age(self.caption.1), badge);
        if now.is_multiple_of(self.every) {
            let window = self.rig.render();
            let band = self.band.render();
            self.saver.send.as_ref().unwrap().send((now / self.every, window, band)).unwrap();
        }
        self.frame += 1;
    }

    fn hold(&mut self, secs: f64) {
        for _ in 0..(secs * FPS).round() as usize {
            self.step(vec![]);
        }
    }

    fn say(&mut self, caption: &str) {
        self.caption = (caption.to_string(), self.frame);
        eprintln!("{:6.2}s  {caption}", self.secs());
    }

    fn scene(&mut self, name: &str) {
        self.scenes.push((self.frame, name.to_string()));
        eprintln!("{:6.2}s  == {name} (frame {})", self.secs(), self.frame);
    }

    /// Moves the pointer to `to` along an eased path.
    fn glide(&mut self, to: Pos2) {
        let from = self.overlay.pointer;
        let distance = (to - from).length();
        if distance < 0.5 {
            return;
        }
        let secs = (0.28 + distance as f64 / 1400.0).min(0.85);
        let n = (secs * FPS).round().max(2.0) as usize;
        // A slight arc, as a hand moves.
        let normal = vec2(-(to - from).y, (to - from).x) / distance.max(1.0);
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let e = if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 };
            let arc = (t * std::f32::consts::PI).sin() * distance.min(400.0) * 0.06;
            self.overlay.pointer = from + (to - from) * e + normal * arc;
            self.step(vec![]);
        }
        self.overlay.pointer = to;
    }

    fn button(&mut self, pressed: bool) {
        let event =
            Event::PointerButton { pos: self.overlay.pointer, button: PointerButton::Primary, pressed, modifiers: self.mods };
        if pressed {
            self.clicks.push((self.overlay.pointer, self.frame));
        }
        self.overlay.down = pressed;
        self.step(vec![event]);
    }

    fn click_with(&mut self, at: Pos2, mods: Modifiers) {
        let held = self.mods;
        self.glide(at);
        self.hold(0.12);
        self.mods = mods;
        self.button(true);
        self.button(false);
        self.mods = held;
        self.hold(0.25);
    }

    /// A click with the keys held down (`hold_down`), if any.
    fn click(&mut self, at: Pos2) {
        self.click_with(at, self.mods);
    }

    /// Holds `mods` down for the clicks and drags that follow, until `let_go` (the beat
    /// video's, built on macOS only).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    fn hold_down(&mut self, mods: Modifiers, label: &str) {
        self.badge = Some((label.to_string(), self.frame));
        self.mods = mods;
        self.hold(0.2);
    }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    fn let_go(&mut self) {
        self.mods = NONE;
        self.step(vec![]);
    }

    /// Presses at `from`, moves to `to` in `secs` while held, and lets go.
    fn drag(&mut self, from: Pos2, to: Pos2, secs: f64) {
        self.drag_path(from, &[to], secs);
    }

    /// As `drag`, through each of `to` in turn.
    fn drag_path(&mut self, from: Pos2, to: &[Pos2], secs: f64) {
        self.glide(from);
        self.hold(0.12);
        self.button(true);
        let each = secs / to.len() as f64;
        for target in to {
            let start = self.overlay.pointer;
            let n = (each * FPS).round().max(2.0) as usize;
            for i in 1..=n {
                let t = i as f32 / n as f32;
                let e = t * t * (3.0 - 2.0 * t);
                self.overlay.pointer = start + (*target - start) * e;
                self.step(vec![]);
            }
        }
        self.hold(0.1);
        self.button(false);
        self.hold(0.25);
    }

    fn key_with(&mut self, key: Key, mods: Modifiers, label: &str) {
        self.badge = Some((label.to_string(), self.frame));
        self.mods = mods;
        for pressed in [true, false] {
            self.step(vec![Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: mods }]);
        }
        self.mods = NONE;
        self.hold(0.2);
    }

    fn key(&mut self, key: Key, label: &str) {
        self.key_with(key, NONE, label);
    }

    fn cmd(&mut self, key: Key, label: &str) {
        self.key_with(key, CMD, label);
    }

    fn type_text(&mut self, text: &str) {
        for letter in text.chars() {
            self.step(vec![Event::Text(letter.to_string())]);
            self.step(vec![]);
        }
        self.hold(0.15);
    }

    /// Frames until `done`, for at most `secs` of video.
    fn until(&mut self, secs: f64, done: impl Fn(&Rig) -> bool) -> bool {
        for _ in 0..(secs * FPS) as usize {
            if done(&self.rig) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
            self.step(vec![]);
        }
        done(&self.rig)
    }

    // ---- where things are

    fn id(&self, name: &str) -> moody_model::TrackId {
        id_of(&self.rig, name)
    }

    fn row(&self, name: &str) -> usize {
        let id = self.id(name);
        let view = self.rig.app.session().view();
        let project = &self.rig.app.session().project();
        view.visible_tracks(project).iter().position(|(t, _)| t.id == id).unwrap_or_else(|| panic!("{name} is not shown"))
    }

    fn at(&self, secs: f64, name: &str, part: f32) -> Pos2 {
        self.rig.at(secs, self.row(name), part)
    }

    fn ruler(&self, secs: f64) -> Pos2 {
        self.rig.on_ruler(secs, 0.25)
    }

    fn strip(&self, name: &str) -> moody_ui::StripLayout {
        let id = self.id(name);
        self.rig.mixer().strip(Some(id)).cloned().unwrap_or_else(|| panic!("no strip for {name}"))
    }

    fn param_row(&self, name: &str) -> Rect {
        let params = self.rig.mixer().params.expect("no fx panel is open");
        params.rows.iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("no row {name}: {:?}", params.rows)).1
    }

    fn fx_row(&self, track: &str, n: usize) -> Rect {
        self.strip(track).fx[n].1
    }

    /// The fx chain of track `name`, or of the master.
    fn chain(&self, name: Option<&str>) -> Vec<moody_model::FxId> {
        let project = self.rig.app.session().project();
        let chain = match name {
            Some(name) => &project.track(self.id(name)).unwrap().props.fx,
            None => &project.props.master.fx,
        };
        chain.iter().map(|f| f.id).collect()
    }

    /// Opens the panel of the last fx of `name`'s chain (the master's), when it is not open.
    fn open_last(&mut self, name: Option<&str>) {
        let Some(fx) = self.chain(name).last().copied() else { return };
        let strip = match name {
            Some(name) => self.strip(name),
            None => self.master(),
        };
        let Some((_, row)) = strip.fx.iter().find(|(id, _)| *id == fx).copied() else { return };
        if self.rig.app.open_fx() == Some(fx) {
            // Open already: the pointer only shows where it is.
            self.glide(row.center() + vec2(row.width() * 0.3, 0.0));
        } else {
            self.click(row.center());
        }
    }

    fn master(&self) -> moody_ui::StripLayout {
        self.rig.master()
    }

    fn finish(mut self) {
        self.saver.finish();
        let wav = out_dir().join("moody-showcase.wav");
        moody_engine::save_wav(&wav, SR as u32, &self.audio).unwrap();
        let mut log = String::new();
        for (frame, name) in &self.scenes {
            log.push_str(&format!("{:02}:{:05.2}  {name}\n", frame / (60 * 30), (*frame % (60 * 30)) as f64 / FPS));
        }
        log.push_str(&format!("frames {} · {:.2} s\n", self.frame, self.secs()));
        std::fs::write(out_dir().join("storyboard.txt"), &log).unwrap();
        eprintln!("{log}");
    }
}

/// Adds a recording of `file` on track `name` from `from` to `until`, as the window does
/// when the transport stops: the take lanes are made from it.
pub(crate) fn take(rig: &mut Rig, name: &str, file: &Path, from: f64, until: f64) {
    let track = id_of(rig, name);
    let source = moody_model::Source {
        id: moody_model::SourceId::new(),
        path: file.to_string_lossy().into_owned(),
        hash: moody_analysis::content_hash(file).unwrap(),
        rate: SR as u32,
        channels: 1,
        frames: (SONG * SR as f64) as u64,
    };
    let take = moody_core::Recorded { track, source, file_start: 0.0, from, until };
    moody_core::add_recordings(rig.app.session_mut(), vec![take]).unwrap();
}

#[test]
#[ignore = "makes the showcase video's frames: run it on its own"]
fn showcase() {
    let every = std::env::var("SHOWCASE_EVERY").ok().and_then(|n| n.parse().ok()).unwrap_or(1);
    let frames = out_dir().join("frames");
    let _ = std::fs::remove_dir_all(&frames);
    std::fs::create_dir_all(&frames).unwrap();
    let rig = open_song("showcase");
    let mut show = Show {
        overlay: Overlay { pointer: pos2(1000.0, 600.0), down: false, rings: vec![] },
        rig,
        clicks: vec![],
        mods: NONE,
        caption: (String::new(), 0),
        badge: None,
        frame: 0,
        audio: vec![],
        band: Band::new(),
        saver: Saver::new(frames),
        every,
        scenes: vec![],
    };
    let started = Instant::now();
    storyboard(&mut show);
    eprintln!("made in {:.0} s", started.elapsed().as_secs_f64());
    show.finish();
}

fn storyboard(s: &mut Show) {
    // ---- the song
    s.scene("Opening: the song");
    s.say("Moody, a DAW written in Rust: milestone 3, “Mix it”, is done");
    s.hold(2.0);
    s.say("A song: drums in a folder, sections, signature and tempo lanes");
    let sections = s.rig.app.layout().sections;
    s.glide(pos2(sections.left() + 300.0, sections.center().y));
    s.glide(pos2(sections.left() + 640.0, sections.center().y));
    s.glide(s.rig.triangle(0) + vec2(30.0, 0.0));
    s.hold(0.8);
    s.say("Space plays: the playhead runs, each track's meter moves");
    s.glide(s.at(9.0, "Bass", 0.5));
    s.key(Key::Space, "Space");
    s.glide(s.at(12.0, "Keys", 0.2));
    s.hold(3.5);

    // ---- editing
    s.scene("Editing");
    s.say("Click an item to select it; S splits it at the playhead");
    s.key(Key::Space, "Space");
    s.click(s.ruler(24.0));
    s.click(s.at(19.0, "Guitar", 0.6));
    s.hold(0.3);
    s.key(Key::S, "S");
    s.hold(0.6);
    s.say("Drag a piece to move it: it snaps to the grid");
    s.drag(s.at(27.0, "Guitar", 0.6), s.at(28.0, "Guitar", 0.6), 0.8);
    s.hold(0.6);
    s.say("⌘Z undoes each edit, a gesture at a time");
    s.cmd(Key::Z, "⌘Z");
    s.hold(0.5);
    s.cmd(Key::Z, "⌘Z");
    s.hold(0.6);
    s.say("⌘K: every action, found by typing");
    s.cmd(Key::K, "⌘K");
    s.type_text("tempo");
    s.hold(1.0);
    s.key(Key::Escape, "esc");

    s.say("Fold a folder; two more takes of the lead were recorded over the chorus");
    s.click(s.rig.triangle(0));
    s.hold(0.6);
    s.say("T shows the lanes; a drag along a take swipes over the best parts, and they play");
    s.glide(s.at(20.0, "Lead", 0.5));
    s.key(Key::T, "T");
    s.hold(0.6);
    let lane = |s: &Show, lane: usize, secs: f64| {
        let l = s.rig.app.layout();
        let (top, h) = l.rows[s.row("Lead")];
        pos2(s.rig.at(secs, 0, 0.0).x, l.lanes.top() + top + h + (lane as f32 + 0.5) * l.sub_h)
    };
    s.drag(lane(s, 1, 16.1), lane(s, 1, 19.9), 0.9);
    s.drag(lane(s, 0, 20.1), lane(s, 0, 23.9), 0.9);
    s.say("The track plays what was chosen; every piece is an item like any other");
    s.click(s.ruler(16.0));
    s.key(Key::Space, "Space");
    s.hold(2.2);
    s.key(Key::T, "T");
    s.click(s.rig.triangle(0));
    s.hold(0.3);

    // ---- the mixer
    s.scene("The mixer");
    s.say("A drag in the lower half of the ruler marks the verse and chorus; L loops them");
    // The lower half of the ruler, where a drag draws the range.
    let low = |s: &Show, secs: f64| s.rig.on_ruler(secs, 0.8);
    s.drag(low(s, 8.0), low(s, 24.0), 1.0);
    s.key(Key::L, "L");
    s.click(s.ruler(8.0));
    s.hold(0.6);
    s.say("⌘1 opens the mixer: a strip per track, the drums grouped in their folder");
    s.cmd(Key::Num1, "⌘1");
    s.hold(1.2);
    s.say("Faders, pan, mute and solo, all heard as you move them");
    let bass = s.strip("Bass");
    s.drag(s.rig.fader_cap(&bass, 0.0), s.rig.fader_cap(&bass, 4.0), 0.8);
    s.hold(0.5);
    s.drag(s.rig.fader_cap(&bass, 4.0), s.rig.fader_cap(&bass, -2.0), 0.8);
    let pan = s.strip("Keys").pan.unwrap();
    s.drag(pan.center(), pan.center() + vec2(-7.0, 0.0), 0.6);
    let drums = s.strip("Drums").buttons.unwrap();
    s.click(drums[2].center());
    s.hold(1.5);
    s.click(drums[2].center());
    let keys = s.strip("Keys").buttons.unwrap();
    s.click(keys[1].center());
    s.hold(1.0);
    s.click(keys[1].center());
    s.say("Sends: the guitar into the reverb return");
    s.click(s.strip("Guitar").send_add.unwrap().center());
    s.hold(0.5);
    s.type_text("rev");
    s.key(Key::Enter, "Return");
    let send = s.strip("Guitar").sends[0].1;
    s.drag(send.center(), send.center() - vec2(22.0, 0.0), 0.7);
    s.hold(0.8);

    // ---- built-ins
    s.scene("Built-in effects");
    s.say("A click on a strip's EQ thumbnail adds an EQ and opens it");
    s.click(s.strip("Keys").eq.center());
    s.hold(0.8);
    s.say("Drag the EQ's handles while it plays: the spectrum runs behind the curve");
    let handle = s.rig.app.eq_handle(1).expect("band 2 has a handle");
    s.drag_path(handle, &[handle + vec2(60.0, -45.0), handle + vec2(140.0, -30.0), handle + vec2(110.0, 35.0)], 2.6);
    s.hold(0.6);
    s.say("The + row offers Moody's own effects: a compressor on the drums bus");
    s.click(s.strip("Drums").fx_add.center());
    s.hold(0.4);
    s.type_text("comp");
    s.key(Key::Enter, "Return");
    s.open_last(Some("Drums"));
    s.hold(0.5);
    s.say("Lower its threshold: the gain reduction moves with the drums");
    let threshold = s.param_row("threshold");
    s.drag(threshold.center(), threshold.center() - vec2(70.0, 0.0), 1.0);
    s.hold(1.5);
    s.say("The reverb on the return, its decay longer");
    s.click(s.fx_row("Reverb", 0).center());
    s.hold(0.4);
    let decay = s.param_row("decay");
    s.drag(decay.center(), decay.center() + vec2(40.0, 0.0), 0.8);
    s.hold(0.8);
    s.say("An analyser on the bass");
    s.click(s.strip("Bass").fx_add.center());
    s.type_text("analy");
    s.key(Key::Enter, "Return");
    s.open_last(Some("Bass"));
    s.hold(1.3);
    s.say("A limiter on the master, and a loudness meter after it");
    s.click(s.master().fx_add.center());
    s.type_text("lim");
    s.key(Key::Enter, "Return");
    s.open_last(None);
    s.hold(0.3);
    let ceiling = s.param_row("ceiling");
    s.drag(ceiling.center(), ceiling.center() - vec2(40.0, 0.0), 0.8);
    s.hold(1.2);
    s.click(s.master().fx_add.center());
    s.type_text("loud");
    s.key(Key::Enter, "Return");
    s.open_last(None);
    s.hold(2.2);

    // ---- plug-ins
    s.scene("Plug-ins");
    s.say("CLAP and VST3 plug-ins, scanned in the background, are offered beside them");
    s.click(s.strip("Guitar").fx_add.center());
    s.hold(1.5);
    s.type_text("gain");
    s.rig.app.plugins().pause_loads(true);
    s.key(Key::Enter, "Return");
    s.say("A plug-in loads in the background; its slot plays dry until it runs");
    let fx = s.rig.tracks().iter().find(|t| t.props.name == "Guitar").unwrap().props.fx[0].id;
    s.open_last(Some("Guitar"));
    s.hold(1.3);
    s.rig.app.plugins().pause_loads(false);
    s.until(5.0, |rig| rig.app.plugins().is_running(fx));
    s.say("Its parameters are in the mixer, and its own editor opens in a window");
    s.hold(0.5);
    if let Some(params) = s.rig.mixer().params
        && let Some((_, gain)) = params.plugin_rows.first().copied()
    {
        s.drag(gain.center(), gain.center() - vec2(gain.width() * 0.08, 0.0), 0.7);
    }
    s.hold(0.8);
    s.say("The guitar is a mono source: a click on “stereo” makes its track mono");
    s.click(s.strip("Guitar").format.unwrap().center());
    s.glide(s.strip("Guitar").format.unwrap().center() + vec2(30.0, 60.0));
    s.hold(1.3);

    // ---- freeze
    s.scene("Freeze");
    s.say("Freeze a track from its header: it renders in the background");
    s.cmd(Key::Num1, "⌘1");
    s.hold(0.3);
    let guitar = s.id("Guitar");
    // Freezing is in the header's right-click menu.
    s.rig.select_no_tracks();
    let name = s.rig.head(s.row("Guitar")).name.center();
    s.glide(name);
    s.hold(0.12);
    for pressed in [true, false] {
        let button = PointerButton::Secondary;
        s.step(vec![Event::PointerButton { pos: name, button, pressed, modifiers: s.mods }]);
    }
    s.hold(0.5);
    let freeze = s.rig.menu_row("Freeze track");
    s.click(freeze);
    s.glide(freeze + vec2(40.0, 30.0));
    s.until(1.5, |rig| rig.app.freeze_state(guitar) == moody_ui::FreezeState::Frozen);
    s.say("Frozen, it plays its file and sounds the same: its plug-in is unloaded");
    s.hold(1.5);
    s.cmd(Key::Num1, "⌘1");
    s.open_last(Some("Guitar"));
    s.hold(2.2);
    s.key(Key::Escape, "esc");

    // ---- click
    s.scene("Click patterns");
    s.say("C adds a click track, an ordinary track that plays a pattern");
    s.cmd(Key::Num1, "⌘1");
    s.key(Key::C, "C");
    s.hold(1.5);
    s.say("The Click panel edits it bar by bar: accent a beat, silence others");
    s.cmd(Key::K, "⌘K");
    s.type_text("click per bar");
    s.key(Key::Enter, "Return");
    s.hold(0.6);
    let cell = |s: &Show, bar: u32, n: usize, up: f32| {
        let panel = s.rig.app.click_layout().expect("the Click panel is shown");
        let c = panel.bar(bar).unwrap_or_else(|| panic!("bar {bar} is not shown: {:?}", panel.bars.len())).cells[n];
        pos2(c.center().x, c.bottom() - c.height() * up)
    };
    let (a, b, c) = (cell(s, 5, 1, 0.05), cell(s, 5, 2, 0.05), cell(s, 5, 3, 0.95));
    s.drag_path(a, &[b, c], 1.0);
    s.hold(0.4);
    let (a, b) = (cell(s, 6, 0, 0.95), cell(s, 6, 2, 0.95));
    s.drag(a, b, 0.7);
    s.hold(2.0);

    // ---- devices, outputs and the monitor section
    s.scene("Devices, outputs, monitoring");
    s.say("Audio, in the settings window: choose the interface, with eight outputs");
    s.cmd(Key::K, "⌘K");
    s.type_text("audio devices");
    s.key(Key::Enter, "Return");
    s.hold(0.6);
    let output = s.rig.settings_row("audio.output").control;
    s.click(output.center());
    s.hold(0.5);
    let menu = s.rig.app.settings_layout().expect("the settings window is shown").menu.clone();
    let interface = menu.iter().find(|(_, title)| title == "Studio Interface").expect("the interface is offered").0;
    s.click(interface.center());
    s.hold(1.4);
    s.key(Key::Escape, "Esc");
    s.say("The click goes to outputs 3–4, for the drummer's headphones");
    s.cmd(Key::Num1, "⌘1");
    let click = s.rig.tracks().iter().find(|t| t.is_click()).expect("a click track").props.name.clone();
    s.click(s.strip(&click).output.center());
    s.hold(0.5);
    s.type_text("outputs 3");
    s.key(Key::Enter, "Return");
    s.hold(1.2);
    s.say("The monitor section: Dim, Mono, Swap, Mute, heard here and never rendered");
    let monitor = s.rig.mixer().monitor;
    s.click(monitor.buttons[0].center());
    s.hold(1.3);
    s.click(monitor.buttons[0].center());
    s.click(monitor.buttons[1].center());
    s.hold(1.1);
    s.click(monitor.buttons[1].center());
    s.say("Monitor FX: an EQ for this room's speakers, kept for this machine alone");
    s.click(s.rig.mixer().monitor.fx_add.center());
    s.type_text("eq");
    s.key(Key::Enter, "Return");
    s.hold(0.5);
    if let Some(handle) = s.rig.app.eq_handle(5) {
        s.drag(handle, handle + vec2(-15.0, -10.0), 0.8);
    }
    s.hold(0.8);
    s.key(Key::Escape, "esc");

    // ---- render
    s.scene("Render");
    s.say("⌘3 Render: sources down, the song, the selection and each section across");
    s.cmd(Key::Num3, "⌘3");
    s.hold(1.5);
    s.say("Tick the master and every stem of the chorus, and render");
    let panel = s.rig.app.render_layout().expect("the Render panel is shown");
    let column = |name: &str| {
        let id = s.rig.sections().iter().find(|x| x.name == name).unwrap().id;
        panel.column(moody_engine::render::Range::Section(id)).unwrap().center()
    };
    let chorus = column("Chorus");
    s.click(chorus);
    s.hold(1.0);
    let render = s.rig.app.render_layout().unwrap().render;
    s.click(render.center());
    s.until(6.0, |rig| !rig.app.rendering());
    s.say("Rendered in the background, each file listed when it is written");
    s.hold(2.0);

    // ---- themes
    s.scene("Themes");
    s.cmd(Key::Num1, "⌘1");
    s.say("Themes: dark and light built in, chosen in the settings file");
    let settings = Rig::home("showcase").join("settings.toml");
    let write = |text: &str| {
        std::fs::write(&settings, text).unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        std::fs::File::options().write(true).open(&settings).unwrap().set_modified(later).unwrap();
    };
    write("theme = \"light\"\n");
    s.until(2.0, |rig| rig.app.theme_name() == "light");
    s.hold(3.0);
    write("theme = \"dark\"\n");
    s.until(2.0, |rig| rig.app.theme_name() == "dark");

    // ---- the end
    s.scene("End");
    s.cmd(Key::Num1, "⌘1");
    s.say("Moody: record, edit and mix a song in one window");
    s.glide(pos2(1300.0, 700.0));
    s.hold(4.0);
    s.key(Key::Space, "Space");
    s.hold(1.0);
}

/// The beat video's storyboard, run by `tests/beat.rs`, a binary of its own: its plug-ins
/// want the main thread. Here it is only compiled.
#[cfg(target_os = "macos")]
#[allow(dead_code)]
#[path = "beat.rs"]
pub(crate) mod beat;
