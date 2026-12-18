//! A sample project shaped like the mock of the track header (Track Headers Compared,
//! `#try`): folders three deep, a bus fed by sends, fx, takes, automation, an edit group,
//! a hidden track and the Keys as MIDI through the Modular, on the showcase's synthesised song. Not a test of anything: it is
//! ignored, and run on its own with
//!
//! ```text
//! cargo test -p moody-ui --test it sample -- --ignored
//! ```
//!
//! The project is written to `target/sample/Header sample`, its audio inside it, so the
//! folder can be copied anywhere and opened.

use crate::rig::*;
use crate::showcase::{id_of, run_on, take, write_song};
use serde_json::json;
use std::path::{Path, PathBuf};

fn out() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/sample")
}

/// The song's files under the names the mock's tracks have, in the mock's order.
fn files(dir: &Path) -> Vec<PathBuf> {
    let song = write_song(&dir.join("song"));
    let from =
        |name: &str| song.iter().find(|p| p.file_stem().unwrap() == name).cloned().unwrap_or_else(|| dir.join("song").join(name));
    let named = [
        ("Kick", from("Kick")),
        ("Snare", from("Snare")),
        ("Overheads", from("Hats")),
        ("Guitar L", from("Guitar")),
        ("Guitar R", from("Guitar")),
        ("Lead", from("Lead")),
        ("Bass", from("Bass")),
        ("Vocal", dir.join("song/Lead take 2.wav")),
        ("Scratch vocal", dir.join("song/Lead take 3.wav")),
    ];
    let media = dir.join("media");
    std::fs::create_dir_all(&media).unwrap();
    named
        .iter()
        .map(|(name, file)| {
            let to = media.join(format!("{name}.wav"));
            std::fs::copy(file, &to).unwrap();
            to
        })
        .collect()
}

pub(crate) fn run(rig: &mut Rig, action: &str, args: serde_json::Value) {
    rig.app.session_mut().run(action, args).unwrap_or_else(|e| panic!("{action}: {e}"));
}

#[test]
#[ignore = "writes the sample project: run it on its own"]
fn sample() {
    let dir = out();
    let _ = std::fs::remove_dir_all(&dir);
    let mut rig = song("sample", &dir);
    let media = dir.join("media");
    rig.look("sample");
    rig.app.write();
    let idea = rig.app.store().unwrap().dir().to_path_buf();
    drop(rig);
    // The idea's folder under a name of its own, its audio inside it and named from there,
    // so that the folder opens wherever it is copied to.
    let project = dir.join(NAME);
    std::fs::rename(&idea, &project).unwrap();
    let file = project.join(format!("{NAME}.moody"));
    std::fs::rename(project.join(format!("{}.moody", idea.file_name().unwrap().to_string_lossy())), &file).unwrap();
    let mut text = std::fs::read_to_string(&file).unwrap();
    for wav in std::fs::read_dir(&media).unwrap() {
        let wav = wav.unwrap().path();
        let name = wav.file_name().unwrap().to_string_lossy().into_owned();
        std::fs::copy(&wav, project.join("audio").join(&name)).unwrap();
        // Two spellings: the paths the window was opened with, and those the takes were given.
        for at in [dir.canonicalize().unwrap().join("media"), media.clone()] {
            text = text.replace(&format!("\"{}/{name}\"", at.display()), &format!("\"audio/{name}\""));
        }
    }
    assert!(!text.contains("/target/"), "a path still leaves the project's folder");
    std::fs::write(&file, text).unwrap();
    // It opens from another place, with every track and all its audio.
    let moved = scratch("sample-moved").join(NAME);
    let _ = std::fs::remove_dir_all(&moved);
    copy_dir(&project, &moved);
    let mut rig = Rig::simulated("sample-moved", vec![moved]);
    rig.wait(0.2);
    assert_eq!(rig.app.session().project().tracks_flat().len(), 14);
    assert!(rig.texts().iter().all(|t| !t.1.contains("missing")), "a file went missing");
    rig.look("moved");
    println!("the project is in {}", project.display());
}

/// The sample song open in a window on the simulated devices, its files written in `dir`:
/// what `sample` saves, and what the site's pictures are taken of (`site.rs`).
pub(crate) fn song(test: &str, dir: &Path) -> Rig {
    // Devices with names a person would have, for the pictures.
    let devices =
        vec![moody_engine::SimSpec::new("MacBook Pro Speakers", 2, 1), moody_engine::SimSpec::new("Studio Interface", 8, 8)];
    let mut rig = Rig::with_devices(test, files(dir), devices);
    // The folders and the bus, then everything into its place, top to bottom as the mock.
    for name in ["Drums", "Guitars", "Rhythm", "Room"] {
        run(&mut rig, "track.add", json!({ "name": name }));
    }
    let id = |rig: &Rig, name: &str| id_of(rig, name).to_string();
    for (name, parent) in [
        ("Kick", "Drums"),
        ("Snare", "Drums"),
        ("Overheads", "Drums"),
        ("Rhythm", "Guitars"),
        ("Guitar L", "Rhythm"),
        ("Guitar R", "Rhythm"),
        ("Lead", "Guitars"),
    ] {
        let parent = id(&rig, parent);
        run_on(&mut rig, &[name], "track.move_into", json!({ "parent": parent }));
    }
    // The Keys are MIDI through Moody's own instrument, the Modular: the song's chords, a bar each.
    run(&mut rig, "track.add_instrument", json!({ "kind": "modular", "name": "Keys" }));
    let keys = id_of(&rig, "Keys").to_string();
    run(&mut rig, "item.add_midi", json!({ "track": keys, "start": 8.0, "len": 24.0 }));
    let item = rig.app.session().project().track(id_of(&rig, "Keys")).unwrap().lanes[0].items[0].id.to_string();
    let chords = [[57, 60, 64], [53, 57, 60], [55, 60, 64], [55, 59, 62]];
    for pitch in [53, 55, 57, 59, 60, 62, 64] {
        let bars = (0..12).filter(|bar| chords[bar % 4].contains(&pitch));
        let beats = bars.map(|bar| (bar * 4).to_string()).collect::<Vec<_>>().join(",");
        run(&mut rig, "note.add_many", json!({ "item": item, "beats": beats, "pitch": pitch, "len": 3.5, "velocity": 90 }));
    }
    for (at, name) in ["Drums", "Guitars", "Bass", "Vocal", "Keys", "Scratch vocal", "Room"].iter().enumerate() {
        run_on(&mut rig, &[name], "track.move_to", json!({ "index": at }));
    }
    for (name, kinds) in [
        ("Drums", &["compressor"][..]),
        ("Kick", &["gate", "eq"]),
        ("Snare", &["gate", "eq", "compressor"]),
        ("Overheads", &["eq"]),
        ("Guitars", &["eq"]),
        ("Guitar L", &["amp"]),
        ("Guitar R", &["amp"]),
        ("Lead", &["amp", "delay"]),
        ("Vocal", &["eq", "compressor", "limiter"]),
        ("Keys", &["chorus"]),
        ("Scratch vocal", &["eq"]),
        ("Room", &["reverb", "eq"]),
    ] {
        let track = id(&rig, name);
        for kind in kinds {
            run(&mut rig, "fx.add", json!({ "kind": kind, "track": track }));
        }
    }
    let room = id(&rig, "Room");
    for (name, db) in
        [("Snare", -12.0), ("Overheads", -18.0), ("Guitar L", -14.0), ("Guitar R", -14.0), ("Vocal", -9.0), ("Keys", -16.0)]
    {
        run_on(&mut rig, &[name], "send.add", json!({ "to": room, "db": db }));
    }
    // Guitar R's send is there and switched off, as in the mock.
    let send = rig.app.session().project().track(id_of(&rig, "Guitar R")).unwrap().props.sends[0].id.to_string();
    run(&mut rig, "send.toggle_mute", json!({ "send": send }));
    for (name, pan) in [("Guitar L", -0.8), ("Guitar R", 0.8)] {
        run_on(&mut rig, &[name], "track.set_pan", json!({ "pan": pan }));
    }
    for (name, db) in [("Drums", -1.0), ("Vocal", -2.5), ("Keys", -6.0), ("Room", -10.0), ("Guitars", -4.0), ("Bass", -4.0)] {
        run_on(&mut rig, &[name], "track.set_gain", json!({ "db": db }));
    }
    for (name, first, count) in [
        ("Kick", 5, 1),
        ("Snare", 6, 1),
        ("Overheads", 7, 2),
        ("Guitar L", 3, 1),
        ("Guitar R", 4, 1),
        ("Lead", 3, 1),
        ("Bass", 1, 1),
        ("Vocal", 2, 1),
        ("Scratch vocal", 2, 1),
    ] {
        run_on(&mut rig, &[name], "track.set_input", json!({ "first": first, "count": count }));
    }
    // The bus is a return: nothing is recorded on it.
    run_on(&mut rig, &["Room"], "track.set_no_input", json!({}));
    for name in ["Kick", "Snare", "Guitar L", "Guitar R", "Lead", "Bass", "Vocal", "Scratch vocal"] {
        let track = id(&rig, name);
        run(&mut rig, "track.set_format", json!({ "format": "mono", "track": track }));
    }
    // Takes on Guitar L and Vocal, from the song's other lead takes.
    let media = dir.join("media");
    take(&mut rig, "Guitar L", &media.join("Lead.wav"), 16.0, 24.0);
    take(&mut rig, "Guitar L", &media.join("Scratch vocal.wav"), 16.0, 24.0);
    take(&mut rig, "Vocal", &media.join("Lead.wav"), 16.0, 24.0);
    // Automation: the Vocal's volume and its EQ, the Guitar L's pan.
    let lane = |rig: &mut Rig, name: &str, target: String| {
        let track = id(rig, name);
        run(rig, "automation.add", json!({ "target": target, "track": track }));
        let lanes = &rig.app.session().project().track(id_of(rig, name)).unwrap().automation.lanes;
        lanes.last().unwrap().id.to_string()
    };
    let volume = lane(&mut rig, "Vocal", "gain".into());
    for (seconds, value) in [(0.0, -4.0), (8.0, -4.0), (10.0, 0.0), (18.0, 0.0), (20.0, -9.0), (26.0, -3.0), (32.0, -4.0)] {
        run(&mut rig, "automation.add_point", json!({ "lane": volume, "seconds": seconds, "value": value }));
    }
    let pan = lane(&mut rig, "Guitar L", "pan".into());
    for (seconds, value) in [(0.0, -0.8), (16.0, -0.8), (20.0, -0.3), (32.0, -0.8)] {
        run(&mut rig, "automation.add_point", json!({ "lane": pan, "seconds": seconds, "value": value }));
    }
    // The kit edited as one, the Vocal and the Keys an edit group, the scratch vocal hidden.
    run_on(&mut rig, &["Drums"], "track.toggle_edit_as_one", json!({}));
    run_on(&mut rig, &["Vocal", "Keys"], "group.toggle", json!({}));
    run_on(&mut rig, &["Scratch vocal"], "track.hide", json!({}));
    for (name, bar) in [("Intro", 1), ("Verse", 5), ("Chorus", 9), ("Outro", 13)] {
        run(&mut rig, "section.add", json!({ "name": name, "at_bar": bar, "bars": 4 }));
    }
    rig.app.session_mut().view_mut().selection = Default::default();
    rig.analysed();
    rig.wait(0.2);
    rig
}

const NAME: &str = "Header sample";

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap().path();
        let to = to.join(entry.file_name().unwrap());
        if entry.is_dir() { copy_dir(&entry, &to) } else { std::fs::copy(&entry, &to).map(|_| ()).unwrap() }
    }
}
