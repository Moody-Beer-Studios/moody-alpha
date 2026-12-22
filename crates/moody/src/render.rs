//! `moody render`: renders a project to files without a window or an audio device, as the
//! Render panel would with the same preset (N-8). This reads the arguments; the rest is
//! `moody_plugins::headless`, which the window's tests hold to what the window writes.
//! Plug-ins load as in the window, from the scan's cache; a slot whose plug-in is missing
//! renders dry and is reported, unless `--strict`.

use moody_engine::render::{Depth, Format, MP3_BITRATES, MidiFiles, Normalize, Outcome, RangeSpec, SourceSpec};
use moody_plugins::Headless;
use std::path::PathBuf;

pub const USAGE: &str = "\
usage: moody render PROJECT [options]

Renders PROJECT (a project folder or its .moody document) to files: every source over
every range, each a file. Without a preset or sources, the master over the whole song.

  --preset NAME          a preset of the project's or the global ones (\"Master\", \"Stems\")
  --source SOURCE        master, all-stems, click or track:<name>; again for more
  --range RANGE          song (or all), sections, section:<name>, arrangements or
                         arrangement:<name>; again for more
  --format FORMAT        wav, flac or mp3
  --bits BITS            16, 24 or 32 (float, WAV only)
  --bitrate KBPS         an MP3's: 128, 192, 256 or 320 (the default), or another of MP3's
  --rate RATE            44100, 48000, 88200, 96000 or project (an MP3 is at most 48000:
                         88200 and 96000 are halved)
  --dither on|off        on by default for 16-bit
  --tail SECONDS         rendered past each range; auto takes it from the fx
  --through-master       stems go through the master's fx and fader
  --stem-fx on|off       off: stems without their own fx (an instrument still plays)
  --normalize HOW        off, peak[:dBTP] (-1 by default) or lufs[:LUFS] (-14 by default,
                         its peak kept under -1 dBTP)
  --normalize-each       each file to the target; by default the stems as a set, one gain
  --mono                 one channel instead of two
  --midi no|also|only    MIDI tracks write a .mid beside their audio, or alone
  --pattern PATTERN      the files' names: {project} {source} {range} {date} {rate} {bits} {format} {n}
  --out FOLDER           where the files go (default: Renders in the project's folder)
  --strict               a missing plug-in fails the render instead of leaving its slot dry
  --settle SECONDS       how long each plug-in's memory must hold still once it is loaded
                         before the render starts, so that a sampler has its samples in
                         (default: the plugin_settle setting, 0.25 unless changed)
  --plugin-dir DIR       look for plug-ins here instead of the usual folders; again for more
  --cache-dir DIR        the plug-in scan's cache (default: Moody's cache folder)
";

/// What the command line asks for.
#[derive(Default)]
struct Args {
    project: Option<PathBuf>,
    preset: Option<String>,
    sources: Vec<SourceSpec>,
    ranges: Vec<RangeSpec>,
    format: Option<Format>,
    bits: Option<Depth>,
    bitrate: Option<u32>,
    rate: Option<Option<u32>>,
    dither: Option<bool>,
    tail: Option<Option<f64>>,
    through_master: bool,
    stem_fx: Option<bool>,
    normalize: Option<Normalize>,
    normalize_each: bool,
    mono: bool,
    midi: Option<MidiFiles>,
    pattern: Option<String>,
    out: Option<PathBuf>,
    strict: bool,
    settle: Option<f64>,
    plugin_dirs: Vec<PathBuf>,
    cache_dir: Option<PathBuf>,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut out = Args::default();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = || it.next().cloned().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--preset" => out.preset = Some(value()?),
            "--source" => {
                for s in value()?.split(',') {
                    out.sources.push(SourceSpec::parse(s)?);
                }
            }
            "--range" => {
                for r in value()?.split(',') {
                    out.ranges.push(RangeSpec::parse(r)?);
                }
            }
            "--format" => {
                let v = value()?;
                out.format = Some(Format::parse(&v).ok_or(format!("not a format: {v} (wav, flac or mp3)"))?);
            }
            "--bits" => {
                let v = value()?;
                out.bits = Some(v.parse().ok().and_then(Depth::from_bits).ok_or(format!("bits are 16, 24 or 32, not {v}"))?);
            }
            "--bitrate" => {
                let v = value()?;
                let ok = |b: &u32| MP3_BITRATES.contains(b);
                out.bitrate = Some(v.trim_end_matches('k').parse().ok().filter(ok).ok_or(format!("not an MP3 bitrate: {v}"))?);
            }
            "--rate" => {
                let v = value()?;
                out.rate = Some(match v.as_str() {
                    "project" => None,
                    _ => Some(v.parse().ok().filter(|r| (8_000..=384_000).contains(r)).ok_or(format!("not a rate: {v}"))?),
                });
            }
            "--dither" => {
                out.dither = Some(match value()?.as_str() {
                    "on" | "yes" | "true" => true,
                    "off" | "no" | "false" => false,
                    v => return Err(format!("--dither is on or off, not {v}")),
                })
            }
            "--tail" => {
                let v = value()?;
                out.tail = Some(match v.as_str() {
                    "auto" => None,
                    _ => Some(v.parse().ok().filter(|t: &f64| t.is_finite() && *t >= 0.0).ok_or(format!("not a tail: {v}"))?),
                });
            }
            "--through-master" => out.through_master = true,
            "--stem-fx" => {
                out.stem_fx = Some(match value()?.as_str() {
                    "on" | "yes" | "true" => true,
                    "off" | "no" | "false" => false,
                    v => return Err(format!("--stem-fx is on or off, not {v}")),
                })
            }
            "--normalize" => {
                let v = value()?;
                out.normalize = Some(Normalize::parse(&v).ok_or(format!("--normalize is off, peak:-1 or lufs:-14, not {v}"))?);
            }
            "--normalize-each" => out.normalize_each = true,
            "--mono" => out.mono = true,
            "--midi" => {
                let v = value()?;
                out.midi = Some(MidiFiles::parse(&v).ok_or(format!("--midi is no, also or only, not {v}"))?);
            }
            "--pattern" => out.pattern = Some(value()?),
            "--out" => out.out = Some(PathBuf::from(value()?)),
            "--strict" => out.strict = true,
            "--settle" => {
                let v = value()?;
                let ok = |s: &f64| s.is_finite() && (0.0..=600.0).contains(s);
                out.settle = Some(v.parse().ok().filter(ok).ok_or(format!("not a number of seconds: {v}"))?);
            }
            "--plugin-dir" => out.plugin_dirs.push(PathBuf::from(value()?)),
            "--cache-dir" => out.cache_dir = Some(PathBuf::from(value()?)),
            "-h" | "--help" => return Err(String::new()),
            flag if flag.starts_with('-') => return Err(format!("unknown option {flag}")),
            path if out.project.is_none() => out.project = Some(PathBuf::from(path)),
            extra => return Err(format!("one project at a time ({extra})")),
        }
    }
    if out.project.is_none() {
        return Err("which project?".into());
    }
    Ok(out)
}

/// Runs `moody render` with the arguments after `render`. Returns the exit code: 0 when
/// every file was written, 1 when one was not, 2 when the command could not start.
pub fn main(args: &[String]) -> i32 {
    let args = match parse(args) {
        Ok(args) => args,
        Err(why) if why.is_empty() => {
            print!("{USAGE}");
            return 0;
        }
        Err(why) => {
            eprintln!("moody render: {why}\n\n{USAGE}");
            return 2;
        }
    };
    match render(args) {
        Ok(code) => code,
        Err(why) => {
            eprintln!("moody render: {why}");
            2
        }
    }
}

fn render(args: Args) -> Result<i32, String> {
    let out = match &args.out {
        Some(out) => Some(std::env::current_dir().map_err(|e| e.to_string())?.join(out)),
        None => None,
    };
    let config_dir = moody_ui::config_dir();
    let settle = args.settle.map(std::time::Duration::from_secs_f64).unwrap_or_else(|| moody_ui::render_settle(&config_dir));
    let ask = Headless {
        project: args.project.expect("parse asks for it"),
        preset: args.preset,
        sources: args.sources,
        ranges: args.ranges,
        format: args.format,
        bits: args.bits,
        bitrate: args.bitrate,
        rate: args.rate,
        dither: args.dither,
        tail: args.tail,
        through_master: args.through_master,
        stem_fx: args.stem_fx,
        normalize: args.normalize,
        normalize_each: args.normalize_each.then_some(true),
        mono: args.mono,
        midi: args.midi,
        pattern: args.pattern,
        out,
        strict: args.strict,
        plugin_dirs: args.plugin_dirs,
        cache_dir: args.cache_dir.unwrap_or_else(moody_analysis::default_cache_dir),
        config_dir,
        hosting: moody_plugins::Hosting::from_env(),
        settle: Some(settle),
    };
    let results = moody_plugins::headless(&ask, &mut |line| eprintln!("{line}"))?;
    let mut failed = 0;
    for result in &results {
        match &result.outcome {
            Outcome::Wrote => println!("{}", result.path.display()),
            // Said before the render began.
            Outcome::Failed(_) if result.path.as_os_str().is_empty() => failed += 1,
            Outcome::Failed(why) => {
                eprintln!("failed: {}: {why}", result.name);
                failed += 1;
            }
            Outcome::Cancelled => {
                eprintln!("cancelled: {}", result.name);
                failed += 1;
            }
        }
    }
    Ok(if failed == 0 { 0 } else { 1 })
}
