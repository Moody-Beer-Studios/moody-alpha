//! A small player to hear the engine on a real device, driven through the same actions
//! the app will use.
//!
//!   cargo run --release -p moody-engine --example play -- A.wav B.wav ...
//!
//! Each file becomes a track with one item at time zero. Type a command and press Enter:
//!
//!   (empty)       status
//!   p             play / stop
//!   seek S        move the transport to S seconds
//!   loop          repeat the whole project, or stop repeating
//!   rate HZ       ask the device for a sample rate ("rate auto" for its own)
//!   mute N        mute or unmute track N          solo N likewise
//!   gain N DB     set the fader of track N
//!   split         split every item under the playhead
//!   undo, redo
//!   rec PATH      record input 1 to a WAV file; "rec" alone stops and says where it belongs
//!   render PATH   offline render of the whole project to a WAV file
//!   q             quit

#![allow(clippy::unit_arg)]

use moody_core::Session;
use moody_engine::{Audio, Engine, Event, KernelCache, Media, Quality, TakeSpec, compile, render, save_wav};
use moody_model::{Item, Op, Parent, Project, Source, SourceId, Track, TrackId, TrackSlot};
use serde_json::{Value, json};
use std::error::Error;
use std::path::Path;
use std::sync::{Arc, mpsc};
use std::time::Duration;

// Debug builds abort if the audio callback allocates or frees (B-5).
#[cfg(debug_assertions)]
#[global_allocator]
static ALLOC: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

type Res<T> = Result<T, Box<dyn Error>>;

fn main() -> Res<()> {
    let files: Vec<String> = std::env::args().skip(1).collect();
    if files.is_empty() {
        return Err("give one or more WAV files, for example spikes/sound/media/*.wav".into());
    }
    let mut session = Session::new(Project::new());
    let mut media = Media::new();
    let root = Parent::Root;
    for (index, file) in files.iter().enumerate() {
        let path = Path::new(file);
        let audio = Audio::load_wav(path)?;
        let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        println!("track {}: {name}, {} Hz, {} ch, {:.2} s", index + 1, audio.rate, audio.channels.len(), audio.secs());
        let source = Source {
            id: SourceId::new(),
            path: file.clone(),
            hash: String::new(),
            rate: audio.rate,
            channels: audio.channels.len() as u16,
            frames: audio.frames() as u64,
        };
        let track = Track::new(name);
        let item = Item::new(source.id, 0.0, audio.secs(), 0.0);
        media.insert(source.id, audio);
        session.edit("Import", |t| {
            let lane = track.lanes[0].id;
            t.apply(Op::AddSource(source))?;
            t.apply(Op::InsertTrack { slot: TrackSlot { parent: root, index }, track })?;
            t.apply(Op::InsertItem { lane, item })
        })?;
    }

    let mut engine = Engine::new();
    engine.set_project(session.project(), &media);
    report(&engine.open()?);
    engine.play();
    println!("playing; Enter for status, q to quit");

    let (lines_tx, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            if lines_tx.send(line).is_err() {
                break;
            }
        }
    });

    let mut looping = false;
    loop {
        engine.tick().iter().for_each(report);
        let line = match lines.recv_timeout(Duration::from_millis(20)) {
            Ok(line) => line,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let words: Vec<&str> = line.split_whitespace().collect();
        let revision = session.revision();
        let number = |i: usize| words.get(i).and_then(|w| w.parse::<f64>().ok());
        let result: Res<()> = match words.as_slice() {
            [] => Ok(status(&engine, &session)),
            ["q"] => break,
            ["p"] if engine.playing() => Ok(engine.stop()),
            ["p"] => Ok(engine.play()),
            ["seek", _] => number(1).map(|s| engine.seek(s)).ok_or("seek to how many seconds?".into()),
            ["loop"] => {
                looping = !looping;
                let end = session.project().end();
                engine.set_loop(looping.then_some((0.0, end)));
                Ok(println!("{}", if looping { format!("repeating 0 to {end:.2} s") } else { "playing straight on".into() }))
            }
            ["rate", hz] => engine.set_rate(hz.parse().ok()).map(|e| report(&e)).map_err(Into::into),
            ["mute", _] => on_track(&mut session, number(1), "track.toggle_mute", Value::Null),
            ["solo", _] => on_track(&mut session, number(1), "track.toggle_solo", Value::Null),
            ["gain", _, _] => match number(2) {
                Some(db) => on_track(&mut session, number(1), "track.set_gain", json!({ "db": db })),
                None => Err("gain of which track, to how many dB?".into()),
            },
            ["split"] => (|| {
                session.run("cursor.set", json!({ "seconds": engine.pos() }))?;
                session.run("select.none", Value::Null)?;
                Ok(session.run("item.split_at_cursor", Value::Null)?)
            })(),
            ["undo"] => session.run("edit.undo", Value::Null).map_err(Into::into),
            ["redo"] => session.run("edit.redo", Value::Null).map_err(Into::into),
            ["rec", path] => engine
                .record(vec![TakeSpec { path: path.into(), first: 0, count: 1 }])
                .map(|_| println!("recording input 1 of {:?}; \"rec\" to stop", engine.input()))
                .map_err(Into::into),
            ["rec"] => Ok(for take in engine.finish() {
                match take {
                    Ok(t) => println!(
                        "{}: {:.2} s at {} Hz, first frame belongs at {:?} s, round trip {:.2} ms, {} frames lost, input peak {:.1} dBFS",
                        t.path.display(),
                        t.frames as f64 / t.rate as f64,
                        t.rate,
                        t.start,
                        t.round_trip * 1e3,
                        t.lost,
                        20.0 * engine.take_input_peak().max(1e-6).log10(),
                    ),
                    Err(e) => println!("{e}"),
                }
            }),
            ["render", path] => offline(&session, &media, engine.rate().unwrap_or(48_000), Path::new(path)),
            _ => Err("unknown command".into()),
        };
        if let Err(e) = result {
            println!("{e}");
        }
        if session.revision() != revision {
            // The document changed: hand the engine the new state. Playback carries on.
            engine.set_project(session.project(), &media);
            let items = session.project().all_tracks().iter().map(|t| t.items().count()).sum::<usize>();
            println!("ok ({items} items; undo would take back \"{}\")", session.undo_title().unwrap_or("nothing"));
        }
    }
    Ok(())
}

fn report(event: &Event) {
    match event {
        Event::Opening => println!("opening the output"),
        Event::Opened { device, rate, channels } => println!("output: \"{device}\" at {rate} Hz, {channels} ch"),
        Event::Changed => println!("the output device changed; reopening"),
        Event::Failed(why) => println!("no output yet ({why}); retrying"),
        Event::InputLost => println!("the input device went away"),
        Event::InputOpened { device, rate, channels } => println!("input: \"{device}\" at {rate} Hz, {channels} ch"),
        Event::InputFailed(why) => println!("no input yet ({why}); retrying"),
        Event::Broken => println!("the audio stopped after an internal error"),
    }
}

fn status(engine: &Engine, session: &Session) {
    let db = |v: f32| 20.0 * v.max(1e-6).log10();
    let (load, peak) = (engine.load(), engine.take_peak());
    println!(
        "{} at {:.2} s | {} Hz | peak L {:.1} R {:.1} dBFS | load {:.1}%, worst callback {:.2} ms, buffer {} frames, {} xruns",
        if engine.playing() { "playing" } else { "stopped" },
        engine.pos(),
        engine.rate().unwrap_or(0),
        db(peak[0]),
        db(peak[1]),
        load.average * 100.0,
        load.worst * 1e3,
        load.buffer,
        load.xruns,
    );
    for (n, track) in session.project().all_tracks().iter().enumerate() {
        let p = &track.props;
        let flags = format!("{}{}", if p.mute { " muted" } else { "" }, if p.solo { " solo" } else { "" });
        println!("  {} {} {:+.1} dB{flags}, {} items", n + 1, p.name, p.gain_db, track.items().count());
    }
}

/// Runs a track action on track number `n`, counted from 1.
fn on_track(session: &mut Session, n: Option<f64>, action: &str, args: Value) -> Res<()> {
    let ids: Vec<TrackId> = session.project().all_tracks().iter().map(|t| t.id).collect();
    let id = n.and_then(|n| ids.get((n as usize).wrapping_sub(1))).ok_or("there is no such track")?;
    session.view_mut().selection.tracks = [*id].into();
    Ok(session.run(action, args)?)
}

fn offline(session: &Session, media: &Media, rate: u32, path: &Path) -> Res<()> {
    let started = std::time::Instant::now();
    let plan = Arc::new(compile(session.project(), media, rate as f64, Quality::Offline, &mut KernelCache::default()));
    let end = plan.end;
    let out = render(plan, 0.0, end);
    save_wav(path, rate, &out)?;
    let took = started.elapsed().as_secs_f64();
    Ok(println!("rendered {end:.2} s at {rate} Hz to {} in {took:.2} s ({:.0}× real time)", path.display(), end / took.max(1e-9)))
}
