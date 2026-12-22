//! `moody import-reaper`: makes a Moody project from a Reaper project, with no window, as the
//! window's *Open…* does (`moody_ui::bring_over`). What did not come across is printed.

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
    let brought = moody_ui::bring_over(path, folder)?;
    let report = if brought.report.is_empty() {
        "Everything came across.\n".to_owned()
    } else {
        brought.report.iter().map(|l| format!("{l}\n")).collect()
    };
    println!("{}\n{report}", brought.document.display());
    Ok(())
}
