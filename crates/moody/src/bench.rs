//! `moody bench`: plays a project on the simulated device, which keeps time with the wall
//! clock as a real one would, with its plug-ins as the window loads them, and says how hard
//! the audio callback worked. No window and no real audio device: what it measures is the
//! work, not the device. For comparing thread counts, anticipation and plug-in hosting on
//! one machine and one project.

use moody_core::{Session, Store};
use moody_engine::{AudioCache, Drive, Engine, Media, Threads};
use moody_plugins::{Plugins, ScanConfig};
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub const USAGE: &str = "\
usage: moody bench PROJECT [options]

Plays PROJECT (a project folder or its .moody document) from the start on the simulated
audio device, in real time, with its plug-ins, and prints each second how long the audio
callback took and what each plug-in in a helper cost; then a summary line.

  --buffer FRAMES        the device's block (default 64)
  --secs SECONDS         how long to play (default 20)
  --from SECONDS         where to start (default 0)
  --threads N            audio threads, the device's own among them (default: the fast cores)
  --anticipate MS        render tracks nobody plays live this far ahead (default 0, off)
  --cache-dir DIR        the plug-in scan's and audio cache (default: Moody's cache folder)

MOODY_PLUGIN_HOST=process hosts the plug-ins in this process instead of helpers.
";

struct Args {
    project: PathBuf,
    buffer: u32,
    secs: f64,
    from: f64,
    threads: Option<usize>,
    anticipate: u32,
    cache_dir: Option<PathBuf>,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut out =
        Args { project: PathBuf::new(), buffer: 64, secs: 20.0, from: 0.0, threads: None, anticipate: 0, cache_dir: None };
    let mut project = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = || it.next().cloned().ok_or(format!("{arg} needs a value"));
        let number = |v: String| v.parse::<f64>().ok().filter(|x| x.is_finite() && *x >= 0.0).ok_or(format!("not a number: {v}"));
        match arg.as_str() {
            "--buffer" => out.buffer = number(value()?)? as u32,
            "--secs" => out.secs = number(value()?)?,
            "--from" => out.from = number(value()?)?,
            "--threads" => out.threads = Some(number(value()?)?.max(1.0) as usize),
            "--anticipate" => out.anticipate = number(value()?)? as u32,
            "--cache-dir" => out.cache_dir = Some(PathBuf::from(value()?)),
            "-h" | "--help" => return Err(String::new()),
            flag if flag.starts_with('-') => return Err(format!("unknown option {flag}")),
            path if project.is_none() => project = Some(PathBuf::from(path)),
            extra => return Err(format!("one project at a time ({extra})")),
        }
    }
    out.project = project.ok_or("which project?")?;
    Ok(out)
}

/// Runs `moody bench` with the arguments after `bench`.
pub fn main(args: &[String]) -> i32 {
    match parse(args) {
        Ok(args) => match bench(args) {
            Ok(()) => 0,
            Err(why) => {
                eprintln!("moody bench: {why}");
                2
            }
        },
        Err(why) if why.is_empty() => {
            print!("{USAGE}");
            0
        }
        Err(why) => {
            eprintln!("moody bench: {why}\n\n{USAGE}");
            2
        }
    }
}

fn bench(args: Args) -> Result<(), String> {
    let cache = args.cache_dir.clone().unwrap_or_else(moody_analysis::default_cache_dir);
    let (store, project) = Store::open(&args.project).map_err(|e| e.to_string())?;
    let mut media = Media::new();
    let audio = AudioCache::new(&cache);
    for source in &project.sources {
        match audio.open(&store.resolve(&source.path), &source.hash, moody_engine::own_source(&source.path)) {
            Ok(a) => media.insert(source.id, a),
            Err(e) => eprintln!("{e}: it plays as silence"),
        }
    }
    let live = moody_engine::freeze::load(&project, &store.freeze_dir(), &mut media);
    let live: Vec<_> = live.into_iter().map(|(t, _)| t).collect();
    let heard = moody_engine::freeze::heard(&project, &live).into_owned();

    let mut plugins = Plugins::new(ScanConfig::new(moody_plugins::default_dirs(), cache));
    plugins.set_hosting(moody_plugins::Hosting::from_env());
    plugins.wait_for_scan();
    let mut session = Session::new(heard.clone());
    let mut engine = Engine::simulated(Drive::Device);
    engine.set_fx_factory(plugins.factory());
    if let Some(count) = args.threads {
        engine.set_threads(Threads { count, ..Threads::default() });
    }
    engine.set_anticipate(args.anticipate);
    engine.set_buffer(Some(args.buffer)).map_err(|e| e.to_string())?;
    engine.set_project(session.project(), &media);
    // The plug-ins load as in the window: a frame at a time until none is left.
    let started = Instant::now();
    loop {
        engine.tick();
        let said = plugins.tick(&mut session, &mut engine);
        said.iter().for_each(|s| eprintln!("{s}"));
        if plugins.loading().is_none() && started.elapsed() > Duration::from_millis(500) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    eprintln!(
        "moody bench: {} tracks, blocks of {} frames, {} audio threads, anticipation {} ms, plug-ins {}, loaded in {:.1} s",
        heard.tracks_flat().len(),
        args.buffer,
        args.threads.map_or("default".to_owned(), |n| n.to_string()),
        args.anticipate,
        if std::env::var("MOODY_PLUGIN_HOST").as_deref() == Ok("process") { "in process" } else { "in helpers" },
        started.elapsed().as_secs_f64()
    );
    engine.seek(args.from);
    engine.play();
    let _ = plugins.host_log(&engine);
    let start = engine.load();
    let began = Instant::now();
    let mut next = Duration::from_secs(1);
    while began.elapsed().as_secs_f64() < args.secs {
        engine.tick();
        plugins.tick(&mut session, &mut engine);
        if began.elapsed() >= next {
            plugins.host_log(&engine).iter().for_each(|l| println!("{l}"));
            next += Duration::from_secs(1);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let end = engine.load();
    let blocks = end.callbacks.saturating_sub(start.callbacks);
    let busy = end.busy - start.busy;
    let played = end.played - start.played;
    println!(
        "moody bench: summary: {blocks} blocks of {} frames, {:.1}% of the time, {:.0} µs a block on average, worst {:.0} µs, \
         {:.0} µs of time per block, {} dropouts, {} missed blocks of tracks rendered ahead",
        args.buffer,
        if played > 0.0 { busy / played * 100.0 } else { 0.0 },
        if blocks > 0 { busy / blocks as f64 * 1e6 } else { 0.0 },
        end.worst * 1e6,
        args.buffer as f64 / engine.rate().unwrap_or(48_000) as f64 * 1e6,
        end.xruns.saturating_sub(start.xruns),
        end.misses.saturating_sub(start.misses),
    );
    engine.stop();
    Ok(())
}
