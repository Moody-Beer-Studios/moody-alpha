//! Moody's log file: what happened in a run, kept so that when something goes wrong there is
//! more to go on than the tester's memory of it.
//!
//! A run of the window writes `moody.log` in `default_dir()`; the runs before it are kept as
//! `moody.1.log` (the last) to `moody.4.log`. The first line says which Moody, on which system,
//! and when. What Moody says goes in through the `log` crate's macros (`log::info!`, `warn!`,
//! `error!`): Moody's own crates from info up, the rest (wgpu, winit) from warnings up.
//!
//! Started from Finder, Moody's stderr goes nowhere, so it is led into the file: a panic's
//! message, what a plug-in prints and what the plug-in helpers print (they inherit it) land
//! there too. Run from a terminal, stderr stays the terminal and each line goes to both.
//!
//! Never log on the audio thread: a line allocates and takes a lock.

use log::{Level, LevelFilter, Log, Metadata, Record};
use std::fs::{self, File, OpenOptions};
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// The file of this run, and the runs before it kept beside it.
pub const NAME: &str = "moody.log";
pub const KEPT: usize = 5;

/// The file this run writes, once `start` has opened it.
static FILE: OnceLock<PathBuf> = OnceLock::new();

/// Where the logs are kept: where each system keeps an app's logs.
pub fn default_dir() -> PathBuf {
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = var("HOME").or_else(|| var("USERPROFILE")).unwrap_or_default();
    if cfg!(target_os = "macos") {
        home.join("Library").join("Logs").join("Moody")
    } else if cfg!(windows) {
        var("LOCALAPPDATA").unwrap_or(home).join("Moody").join("Logs")
    } else {
        var("XDG_STATE_HOME").unwrap_or_else(|| home.join(".local").join("state")).join("moody")
    }
}

/// The file this run writes; None when no log is kept (the tests, the commands without a window).
pub fn file() -> Option<&'static Path> {
    FILE.get().map(PathBuf::as_path)
}

/// Starts the log of this run in `dir`, `app` (name and version) on its first line. Once only:
/// a second call, or another logger already set, is an error.
pub fn start(dir: &Path, app: &str) -> io::Result<PathBuf> {
    open(dir, app, true)
}

/// `start`, with stderr led into the file only when `lead` (a test keeps its own).
fn open(dir: &Path, app: &str, lead: bool) -> io::Result<PathBuf> {
    if FILE.get().is_some() {
        return Err(io::Error::other("the log has started already"));
    }
    fs::create_dir_all(dir)?;
    rotate(dir);
    let path = dir.join(NAME);
    // Appended to, as the helpers write into it at the same time (they inherit it as stderr).
    File::create(&path)?;
    let mut file = OpenOptions::new().append(true).open(&path)?;
    writeln!(file, "{app} · {} · started {}", system(), stamp(SystemTime::now(), true))?;
    let terminal = io::stderr().is_terminal();
    if lead && !terminal {
        lead_stderr(&file);
    }
    let logger = Logger { file: Mutex::new(file), terminal };
    log::set_boxed_logger(Box::new(logger)).map_err(io::Error::other)?;
    log::set_max_level(LevelFilter::Info);
    let _ = FILE.set(path.clone());
    Ok(path)
}

/// The last `lines` lines of this run's log, for a report.
pub fn tail(lines: usize) -> Option<String> {
    let text = fs::read_to_string(file()?).ok()?;
    let all: Vec<&str> = text.lines().collect();
    Some(all[all.len().saturating_sub(lines)..].join("\n"))
}

/// The system Moody runs on, as a person would say it: "macOS 15.1 (arm64)".
pub fn system() -> String {
    let arch = std::env::consts::ARCH;
    let name = if cfg!(target_os = "macos") {
        // Read from the file rather than by running `sw_vers`: no process at start-up.
        let plist = fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist").unwrap_or_default();
        let version = plist_value(&plist, "ProductVersion").unwrap_or("?");
        format!("macOS {version}")
    } else if cfg!(target_os = "linux") {
        let release = fs::read_to_string("/etc/os-release").unwrap_or_default();
        let pretty = release.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).map(|v| v.trim_matches('"').to_owned());
        pretty.unwrap_or_else(|| "Linux".into())
    } else {
        std::env::consts::OS.to_owned()
    };
    format!("{name} ({arch})")
}

/// The string after `<key>key</key>` in a property list.
fn plist_value<'a>(plist: &'a str, key: &str) -> Option<&'a str> {
    let after = &plist[plist.find(&format!("<key>{key}</key>"))?..];
    let start = after.find("<string>")? + "<string>".len();
    let end = after[start..].find("</string>")?;
    Some(after[start..start + end].trim())
}

/// `moody.log` becomes `moody.1.log`, that one `moody.2.log`, and the oldest goes.
fn rotate(dir: &Path) {
    let name = |n: usize| if n == 0 { dir.join(NAME) } else { dir.join(format!("moody.{n}.log")) };
    let _ = fs::remove_file(name(KEPT - 1));
    for n in (0..KEPT - 1).rev() {
        let _ = fs::rename(name(n), name(n + 1));
    }
}

/// Points stderr at the log file, so that what is printed rather than logged is kept too.
#[cfg(unix)]
fn lead_stderr(file: &File) {
    use std::os::fd::AsRawFd;
    // SAFETY: both are open descriptors; stderr is replaced, the file stays open as well.
    unsafe { libc::dup2(file.as_raw_fd(), libc::STDERR_FILENO) };
}

#[cfg(not(unix))]
fn lead_stderr(_: &File) {}

struct Logger {
    file: Mutex<File>,
    /// Also to stderr, which is then a terminal rather than the file.
    terminal: bool,
}

impl Log for Logger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        let ours = metadata.target().starts_with("moody");
        metadata.level() <= if ours { Level::Info } else { Level::Warn }
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = line(SystemTime::now(), record.level(), record.target(), &record.args().to_string());
        if let Ok(mut file) = self.file.lock() {
            let _ = file.write_all(line.as_bytes());
        }
        if self.terminal {
            let _ = io::stderr().write_all(line.as_bytes());
        }
    }

    fn flush(&self) {}
}

/// A line of the log: the time of day, how bad, where from, and what.
fn line(at: SystemTime, level: Level, target: &str, message: &str) -> String {
    let level = match level {
        Level::Error => "error",
        Level::Warn => "warning",
        Level::Info => "info",
        Level::Debug => "debug",
        Level::Trace => "trace",
    };
    // `moody_ui::app::project` reads better as `ui::app::project`.
    let target = target.strip_prefix("moody_").unwrap_or(target);
    format!("{} {level} {target}: {message}\n", stamp(at, false))
}

/// The time in UTC (a tester's report may come from any time zone): the date too when `date`,
/// to the millisecond.
fn stamp(at: SystemTime, date: bool) -> String {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    let (days, secs) = (since.as_secs() / 86_400, since.as_secs() % 86_400);
    let time = format!("{:02}:{:02}:{:02}.{:03}", secs / 3600, secs / 60 % 60, secs % 60, since.subsec_millis());
    if !date {
        return time;
    }
    let (y, m, d) = civil(days as i64);
    format!("{y:04}-{m:02}-{d:02} {time} UTC")
}

/// The date `days` after 1970-01-01 (Howard Hinnant's `civil_from_days`).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_stamp_reads_as_the_date_and_time_in_utc() {
        let at = UNIX_EPOCH + Duration::from_millis(1_796_148_000_123);
        assert_eq!(stamp(at, true), "2026-12-01 18:00:00.123 UTC");
        assert_eq!(stamp(UNIX_EPOCH + Duration::from_secs(951_782_400), true), "2000-02-29 00:00:00.000 UTC");
    }

    #[test]
    fn a_line_names_its_level_and_where_it_came_from_without_the_prefix() {
        let line = line(UNIX_EPOCH + Duration::from_secs(61), Level::Warn, "moody_plugins::remote", "gone");
        assert_eq!(line, "00:01:01.000 warning plugins::remote: gone\n");
    }

    #[test]
    fn only_the_last_runs_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        for run in 0..KEPT + 2 {
            rotate(dir.path());
            fs::write(dir.path().join(NAME), format!("run {run}")).unwrap();
        }
        let mut names: Vec<String> =
            fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names, ["moody.1.log", "moody.2.log", "moody.3.log", "moody.4.log", "moody.log"]);
        assert_eq!(fs::read_to_string(dir.path().join("moody.log")).unwrap(), format!("run {}", KEPT + 1));
        assert_eq!(fs::read_to_string(dir.path().join("moody.4.log")).unwrap(), format!("run {}", KEPT - 3));
    }

    #[test]
    fn a_value_is_read_from_a_property_list() {
        let plist = "<dict>\n\t<key>ProductName</key>\n\t<string>macOS</string>\n\t<key>ProductVersion</key>\n\t<string>15.1</string>\n</dict>";
        assert_eq!(plist_value(plist, "ProductVersion"), Some("15.1"));
        assert_eq!(plist_value(plist, "BuildVersion"), None);
    }

    #[test]
    fn a_run_writes_who_it_is_then_what_it_says_and_starts_only_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = open(dir.path(), "Moody 9.9.9", false).unwrap();
        log::info!(target: "moody_ui::app", "opened a project");
        log::info!(target: "wgpu_core", "chatter that is left out");
        log::warn!(target: "wgpu_core", "a warning that is kept");
        assert_eq!(file(), Some(path.as_path()));
        let text = fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines[0].starts_with(&format!("Moody 9.9.9 · {} · started ", system())), "{}", lines[0]);
        assert!(lines[1].ends_with(" info ui::app: opened a project"), "{}", lines[1]);
        assert!(lines[2].ends_with(" warning wgpu_core: a warning that is kept"), "{}", lines[2]);
        assert_eq!(lines.len(), 3);
        assert!(tail(2).unwrap().starts_with(lines[1]));
        assert!(open(dir.path(), "Moody 9.9.9", false).is_err());
    }

    #[test]
    fn the_system_is_named_with_its_architecture() {
        assert!(system().ends_with(&format!("({})", std::env::consts::ARCH)), "{}", system());
    }
}
