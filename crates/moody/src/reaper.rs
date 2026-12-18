//! `moody import-reaper`: makes a Moody project from a Reaper project, with no window. The
//! Reaper file is only read. What did not come across is printed and kept beside the new
//! project as `reaper-import.txt`.

use moody_core::Store;
use moody_engine::{Audio, decode, freeze};
use moody_model::{Track, TrackId};
use moody_reaper::{Media, Rpp};
use std::path::{Path, PathBuf};

pub const USAGE: &str = "\
usage: moody import-reaper SONG.rpp [FOLDER]

Makes a Moody project in FOLDER (by default `SONG` beside SONG.rpp) from the Reaper
project: tracks and folders, items with their takes and lanes, fades, play rates and
stretch markers, the mix and its sends and effects, the tempo map, markers and regions,
MIDI, and frozen tracks on Reaper's renders. The audio stays where Reaper keeps it; the
sound of MPEG files (MP3, video) is converted to WAV in the project's `audio/`.
";

pub fn main(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{USAGE}");
        return 0;
    }
    let (rpp, folder) = match args {
        [rpp] if !rpp.starts_with('-') => (PathBuf::from(rpp), None),
        [rpp, folder] => (PathBuf::from(rpp), Some(PathBuf::from(folder))),
        _ => {
            eprint!("{USAGE}");
            return 2;
        }
    };
    match run(&rpp, folder) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("moody import-reaper: {e}");
            1
        }
    }
}

fn run(path: &Path, folder: Option<PathBuf>) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let rpp = Rpp::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let dir = moody_core::canonical_parent(path).map_err(|e| e.to_string())?;
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let folder = folder.unwrap_or_else(|| dir.join(&stem));
    let store = Store::create(&folder).map_err(|e| e.to_string())?;
    let mut probe = |file: &Path| probe(file, &store);
    let mut imported = moody_reaper::import(&rpp, &dir, &mut probe);
    for source in &mut imported.project.sources {
        source.path = store.source_path(Path::new(&source.path));
    }
    renders(&mut imported, &store);
    store.save(&imported.project).map_err(|e| e.to_string())?;
    let report = if imported.report.is_empty() {
        "Everything came across.\n".to_owned()
    } else {
        imported.report.iter().map(|l| format!("{l}\n")).collect()
    };
    let kept = store.dir().join("reaper-import.txt");
    std::fs::write(&kept, format!("From {}\n\n{report}", path.display())).map_err(|e| format!("{}: {e}", kept.display()))?;
    println!("{}\n{report}", store.document().display());
    Ok(())
}

/// What `file` is. A WAV stays where Reaper keeps it; the sound of an MPEG file (a video,
/// an MP3) is converted to a WAV in the project's `audio/`, as the window's import does,
/// and the source plays that.
fn probe(file: &Path, store: &Store) -> Result<Media, String> {
    if decode::kind(file).is_none() {
        let (rate, channels, frames) = Audio::probe_wav(file).map_err(|e| e.to_string())?;
        let hash = moody_analysis::content_hash(file).map_err(|e| e.to_string())?;
        return Ok(Media { rate, channels, frames, hash, file: None });
    }
    let dir = store.audio_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let to = decode::wav_path(&dir, file);
    let format = decode::convert(file, &to).map_err(|e| e.to_string())?;
    let hash = moody_analysis::content_hash(&to).map_err(|e| e.to_string())?;
    Ok(Media { rate: format.rate, channels: format.channels, frames: format.frames, hash, file: Some(to) })
}

/// Puts Reaper's render of each track frozen there in the project's freeze folder, and keys
/// it; a track that cannot have its render plays live instead, its items and fx being there.
fn renders(imported: &mut moody_reaper::Imported, store: &Store) {
    let project = &imported.project;
    let made: Vec<(TrackId, Result<String, String>)> = std::mem::take(&mut imported.renders)
        .into_iter()
        .filter_map(|render| {
            let t = project.track(render.track)?;
            let id = t.props.freeze.as_ref()?.id;
            let made = match freeze::refusal(project, t.id) {
                Some(why) => Err(why),
                None => place(&render, &freeze::path(&store.freeze_dir(), id)).map(|()| freeze::key(project, t)),
            };
            Some((t.id, made))
        })
        .collect();
    fn each(tracks: &mut [Track], f: &mut dyn FnMut(&mut Track)) {
        for t in tracks {
            f(t);
            each(&mut t.children, f);
        }
    }
    let report = &mut imported.report;
    each(&mut imported.project.tracks, &mut |t| {
        let Some((_, made)) = made.iter().find(|(id, _)| *id == t.id) else { return };
        match (made, &mut t.props.freeze) {
            (Ok(key), Some(f)) => f.key = key.clone(),
            (Err(why), _) => {
                t.props.freeze = None;
                report.push(format!("{} is frozen in Reaper but plays live in Moody: {why}.", t.props.name));
            }
            _ => {}
        }
    });
}

/// Reaper's render as Moody's frozen file: stereo, from the song's start.
fn place(render: &moody_reaper::Render, to: &Path) -> Result<(), String> {
    let audio = Audio::load_wav(&render.file).map_err(|e| format!("its render cannot be read ({e})"))?;
    let skip = (-render.at * audio.rate as f64).round().max(0.0) as usize;
    let lead = (render.at * audio.rate as f64).round().max(0.0) as usize;
    let side = |n: usize| &audio.channels[n.min(audio.channels.len() - 1)];
    let (l, r) = (side(0), side(1));
    let mut out = vec![0.0f32; 2 * lead];
    out.extend(l.iter().zip(r).skip(skip).flat_map(|(l, r)| [*l, *r]));
    std::fs::create_dir_all(to.parent().unwrap_or(Path::new("."))).map_err(|e| e.to_string())?;
    moody_engine::save_wav(to, audio.rate, &out).map_err(|e| e.to_string())
}
