//! Moody.
//!
//!   moody [PROJECT] [FILE.wav ...]
//!   moody render PROJECT [options]
//!   moody mcp PROJECT
//!   moody import-reaper SONG.rpp [FOLDER]
//!   moody bench PROJECT [options]
//!   moody help [COMMAND]
//!
//! Opens the window. A project folder or `.moody` document is opened; each audio file
//! becomes a track. With no project, a new idea is started. `render` renders a project to
//! files with no window and no audio device (see `render.rs`); `mcp` serves it to an assistant
//! outside over the Model Context Protocol (see `mcp.rs`); `import-reaper` makes a project
//! from a Reaper one (see `reaper.rs`). `-h`, `--help` and `help` print what is in `USAGE`.

// A window and no console on Windows; what is printed goes to the console it was run from.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod bench;
mod mcp;
mod reaper;
mod render;

use std::path::PathBuf;
use std::time::Instant;

const USAGE: &str = "\
usage: moody [PROJECT] [FILE.wav ...]
       moody COMMAND [ARGS]

Opens Moody's window. PROJECT, a project folder or its .moody document, is opened; each
audio file becomes a track of it. With no project, a new idea is started.

Commands, which run without a window:
  render PROJECT [options]         render a project to files, as the Render panel would
  mcp PROJECT [options]            serve a project to an assistant over the Model Context Protocol
  import-reaper SONG.rpp [FOLDER]  make a Moody project from a Reaper project
  bench PROJECT [options]          play a project on the simulated device and say how hard the
                                   audio callback worked
  help [COMMAND]                   this help, or a command's options

  -h, --help                       this help; `moody COMMAND --help` for a command's
  -V, --version                    Moody's version

Environment:
  MOODY_DEVICE=sim                 play on a simulated audio device instead of a real one
  MOODY_PLUGIN_HOST=process        host plug-ins in Moody's own process instead of helpers
  MOODY_STARTUP=1                  print how long each step of starting up took, and the
                                   frames drawn while the audio loaded
";

/// A command's `main`: its arguments in, the exit code out.
type Run = fn(&[String]) -> i32;

/// What the arguments ask for, before any of them is read as a path.
enum Asked {
    Window,
    Help,
    Version,
    /// A command, and its arguments.
    Command(Run, Vec<String>),
    Unknown(String),
}

const COMMANDS: [(&str, Run); 4] =
    [("render", render::main), ("mcp", mcp::main), ("import-reaper", reaper::main), ("bench", bench::main)];

fn command(name: &str) -> Option<Run> {
    COMMANDS.iter().find(|(n, _)| *n == name).map(|&(_, run)| run)
}

fn asked(args: &[String]) -> Asked {
    let Some(first) = args.first() else { return Asked::Window };
    if let Some(run) = command(first) {
        return Asked::Command(run, args[1..].to_vec());
    }
    match first.as_str() {
        "-h" | "--help" => Asked::Help,
        "-V" | "--version" => Asked::Version,
        "help" => match args.get(1) {
            None => Asked::Help,
            // `moody help render` is `moody render --help`.
            Some(name) => match command(name) {
                Some(run) => Asked::Command(run, vec!["--help".to_owned()]),
                None => Asked::Unknown(name.clone()),
            },
        },
        // Single-dash flags are left alone: macOS may hand an app some of its own (`-psn_…`).
        a if a.starts_with("--") => Asked::Unknown(a.to_owned()),
        _ => Asked::Window,
    }
}

// Debug builds abort if the audio callback allocates or frees (B-5).
#[cfg(debug_assertions)]
#[global_allocator]
static ALLOC: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

fn main() {
    #[cfg(windows)]
    attach_console();
    // Started as the plug-in scan's helper when there is no `moody-scan` beside it.
    moody_plugins::serve_scan_if_asked();
    // Or as the helper that hosts one plug-in: the app is its own.
    moody_plugins::serve_host_if_asked();
    let started = Instant::now();
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    // Or as the helper that installs an update once the Moody that started it has quit.
    if let Some(code) = moody_update::install::helper(&args, &moody_update::default_dir()) {
        std::process::exit(code);
    }
    match asked(&args) {
        Asked::Window => {}
        Asked::Help => {
            print!("{USAGE}");
            return;
        }
        Asked::Version => {
            println!("moody {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Asked::Command(run, args) => std::process::exit(run(&args)),
        Asked::Unknown(what) => {
            eprintln!("moody: no option or command {what}\n\n{USAGE}");
            std::process::exit(2);
        }
    }
    start_log();
    // Kept for the whole run: a panic from here on is kept as a report, unless the settings
    // say never.
    let _reports = (moody_ui::crash_reports(&moody_ui::config_dir()) != "never").then(start_reports);
    // The first start of a version just installed, or the third that failed: then the one
    // before is back, started in this one's place.
    let had = match moody_update::on_start(&moody_update::default_dir()) {
        moody_update::Start::WentBack => {
            log::warn!("this version did not start twice: the one before is back");
            return;
        }
        moody_update::Start::Updated { had } => {
            log::info!("updated from {had}");
            Some(had)
        }
        moody_update::Start::Plain => None,
    };
    let paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let options =
        moody_ui::Options { updates: Some(moody_ui::Updates::standard(had)), ..moody_ui::Options::standard(paths, started) };
    if let Err(e) = moody_ui::run(options) {
        log::error!("the window could not run: {e}");
        eprintln!("moody: {e}");
        std::process::exit(1);
    }
}

/// Starts the log of this run (`moody_log`): the window's runs only, as a command prints what
/// it has to say. A log that cannot be written is no reason not to open the window.
fn start_log() {
    // Set by GitHub Actions in the release build: which commit a report came from.
    let commit = option_env!("GITHUB_SHA").map_or(String::new(), |sha| format!(" ({})", &sha[..sha.len().min(10)]));
    let app = format!("Moody {}{commit}", env!("CARGO_PKG_VERSION"));
    if let Err(e) = moody_log::start(&moody_log::default_dir(), &app) {
        eprintln!("moody: no log is kept: {e}");
    }
}

/// Keeps crash reports from here on (`moody_report`), and turns the system's reports of a crash
/// of the run before into reports too. None is sent until the person says so.
fn start_reports() -> moody_report::Guard {
    let reports = moody_ui::Reports::standard();
    let guard = moody_report::start(&reports.dir, env!("CARGO_PKG_VERSION"));
    let before = moody_log::default_dir().join("moody.1.log");
    let found = moody_report::pick_up_system_crashes(&reports.dir, Some(&before));
    if found > 0 {
        log::info!("the system reported {found} crash(es) since the last run");
    }
    guard
}

/// Prints to the console Moody was run from, if any: a program of the window subsystem gets
/// none of its own. Output already led elsewhere (a pipe, as the scan's) is left there.
#[cfg(windows)]
fn attach_console() {
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
        fn GetStdHandle(which: u32) -> *mut std::ffi::c_void;
    }
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    // SAFETY: plain Win32 calls with their documented constants.
    unsafe {
        if GetStdHandle(STD_OUTPUT_HANDLE).is_null() {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}
