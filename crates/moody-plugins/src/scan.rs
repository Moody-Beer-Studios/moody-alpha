//! Finding plug-ins, CLAP and VST3: bundles are opened one per helper process (`moody-scan`) with a time
//! limit, on a background thread, and the results cached by path, size and modification time
//! so that a start-up with nothing new opens nothing.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::bundle;
use crate::{PluginFormat, PluginInfo};

const CACHE_FILE: &str = "clap-scan.json";
const CACHE_VERSION: u32 = 1;

/// What opening one bundle gave. Also what `moody-scan` prints, as one line of JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Plugins(Vec<PluginInfo>),
    /// It failed, crashed or hung; the reason says which.
    Bad(String),
}

/// One bundle's scan, with the key that decides whether the cache still holds for it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BundleScan {
    pub path: PathBuf,
    pub size: u64,
    /// Nanoseconds since the Unix epoch.
    pub modified: u64,
    pub outcome: Outcome,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScanReport {
    pub bundles: Vec<BundleScan>,
    /// Helper processes this scan started: none when everything came from the cache.
    pub helpers_spawned: usize,
}

impl ScanReport {
    /// Every plug-in found, effects or not.
    pub fn plugins(&self) -> impl Iterator<Item = &PluginInfo> {
        self.bundles
            .iter()
            .filter_map(|b| match &b.outcome {
                Outcome::Plugins(p) => Some(p.iter()),
                Outcome::Bad(_) => None,
            })
            .flatten()
    }

    /// Bundles that failed, with the reason.
    pub fn bad(&self) -> impl Iterator<Item = (&Path, &str)> {
        self.bundles.iter().filter_map(|b| match &b.outcome {
            Outcome::Bad(why) => Some((b.path.as_path(), why.as_str())),
            Outcome::Plugins(_) => None,
        })
    }

    /// The plug-in with this id, of either format, from whichever bundle has it.
    pub fn find(&self, id: &str) -> Option<&PluginInfo> {
        self.plugins().find(|p| p.id == id)
    }

    /// The plug-in of this format with this id: the same plug-in is often installed as both.
    pub fn get(&self, format: PluginFormat, id: &str) -> Option<&PluginInfo> {
        self.plugins().find(|p| p.format == format && p.id == id)
    }
}

#[derive(Debug, Clone)]
pub struct ScanConfig {
    /// Directories searched, in order; see `default_dirs`.
    pub dirs: Vec<PathBuf>,
    /// Where the cache file lives.
    pub cache_dir: PathBuf,
    /// The program that opens one bundle, and what it is given before the bundle's path;
    /// see `default_helper`.
    pub helper: PathBuf,
    pub helper_args: Vec<OsString>,
    /// How long one bundle may take to load before it counts as hung.
    pub timeout: Duration,
    /// Helpers run at once.
    pub jobs: usize,
    /// Open bundles again that the cache says are bad, though they have not changed.
    pub retry_bad: bool,
}

impl ScanConfig {
    pub fn new(dirs: Vec<PathBuf>, cache_dir: impl Into<PathBuf>) -> ScanConfig {
        let helper = default_helper();
        let (helper, helper_args) = match std::env::current_exe() {
            Ok(exe) if !helper.is_file() => (exe, vec![SERVE_SCAN.into()]),
            _ => (helper, Vec::new()),
        };
        ScanConfig {
            dirs,
            cache_dir: cache_dir.into(),
            helper,
            helper_args,
            timeout: Duration::from_secs(10),
            jobs: 4,
            retry_bad: false,
        }
    }
}

/// Where plug-ins are installed: `CLAP_PATH` first, then the platform's standard places for
/// CLAP, then those for VST3.
pub fn default_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("CLAP_PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let env = |name: &str| std::env::var_os(name).map(PathBuf::from);
    if cfg!(target_os = "macos") {
        dirs.extend(home.as_ref().map(|h| h.join("Library/Audio/Plug-Ins/CLAP")));
        dirs.push("/Library/Audio/Plug-Ins/CLAP".into());
        dirs.extend(home.map(|h| h.join("Library/Audio/Plug-Ins/VST3")));
        dirs.push("/Library/Audio/Plug-Ins/VST3".into());
    } else if cfg!(windows) {
        dirs.extend(env("LOCALAPPDATA").map(|d| d.join("Programs").join("Common").join("CLAP")));
        dirs.extend(env("COMMONPROGRAMFILES").map(|d| d.join("CLAP")));
        dirs.extend(env("LOCALAPPDATA").map(|d| d.join("Programs").join("Common").join("VST3")));
        dirs.extend(env("COMMONPROGRAMFILES").map(|d| d.join("VST3")));
    } else {
        dirs.extend(home.as_ref().map(|h| h.join(".clap")));
        dirs.push("/usr/lib/clap".into());
        dirs.extend(home.map(|h| h.join(".vst3")));
        dirs.push("/usr/lib/vst3".into());
        dirs.push("/usr/local/lib/vst3".into());
    }
    dirs
}

/// `moody-scan` beside the running binary, where cargo and the app bundle both put it, or
/// one folder up from a test binary in `deps`. Where there is none, `ScanConfig::new` has
/// the running binary scan, as one that calls `serve_scan_if_asked` can.
pub fn default_helper() -> PathBuf {
    beside("moody-scan")
}

/// The helper program `name` beside the running binary, or, for a test binary, in the
/// profile folder above it; where there is neither, the path beside it all the same.
pub(crate) fn beside(name: &str) -> PathBuf {
    let name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let exe = std::env::current_exe().ok();
    let dir = exe.as_deref().and_then(Path::parent);
    let beside = dir.map(|d| d.join(&name));
    let above = dir.and_then(profile_of_test).map(|d| d.join(&name));
    beside.iter().chain(above.iter()).find(|p| p.is_file()).cloned().or(beside).unwrap_or_else(|| name.into())
}

/// The profile folder (`target/debug`) of a test binary in `dir`: cargo puts them in its
/// `deps`, or since 1.100 in `build/<package>/<hash>/out`.
fn profile_of_test(dir: &Path) -> Option<&Path> {
    if dir.ends_with("deps") {
        return dir.parent();
    }
    let build = dir.ancestors().nth(3).filter(|_| dir.ends_with("out"))?;
    build.ends_with("build").then(|| build.parent()).flatten()
}

/// What a binary is passed to scan one bundle when it serves as its own helper.
pub const SERVE_SCAN: &str = "--moody-scan";

/// Call first thing in `main`: when the process was started to scan a bundle (`moody
/// --moody-scan <bundle>`), scans it, prints the result and exits. So `cargo run -p moody`
/// can scan though it does not build `moody-scan`.
pub fn serve_scan_if_asked() {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|a| a == SERVE_SCAN) {
        let Some(path) = args.next() else {
            eprintln!("usage: {SERVE_SCAN} <path to .clap or .vst3>");
            std::process::exit(2);
        };
        scan_and_exit(path.as_ref());
    }
}

/// Opens one bundle, prints what it holds as one line of JSON and exits: what a helper
/// process does.
pub fn scan_and_exit(path: &Path) -> ! {
    use std::io::Write;
    let outcome = match crate::describe_bundle(path) {
        Ok(plugins) => Outcome::Plugins(plugins),
        Err(e) => Outcome::Bad(e.0),
    };
    let line = serde_json::to_string(&outcome).expect("plug-in info is always JSON");
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
    // Exit without unloading: some plug-ins crash in their teardown, which is no reason to
    // call a bundle that listed fine bad.
    std::process::exit(if matches!(outcome, Outcome::Bad(_)) { 1 } else { 0 })
}

/// Every `.clap` and `.vst3` under the directories, without looking inside bundles.
pub fn find_bundles(dirs: &[PathBuf]) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let mut entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        entries.sort();
        for path in entries {
            if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("clap") || e.eq_ignore_ascii_case("vst3")) {
                out.push(path);
            } else if depth > 0 && path.is_dir() {
                walk(&path, depth - 1, out);
            }
        }
    }
    let mut out = Vec::new();
    for dir in dirs {
        walk(dir, 6, &mut out);
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|p| seen.insert(p.clone()));
    out
}

/// The cache's key for a bundle: its binary's size and modification time.
fn key(path: &Path) -> Option<(u64, u64)> {
    let meta = std::fs::metadata(bundle::binary(path)).or_else(|_| std::fs::metadata(path)).ok()?;
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos() as u64;
    Some((meta.len(), modified))
}

#[derive(Serialize, Deserialize)]
struct CacheFile {
    version: u32,
    bundles: Vec<BundleScan>,
}

/// The last scan's results, read at once: what start-up shows while a new scan runs.
pub fn load_cache(cache_dir: &Path) -> Option<ScanReport> {
    let text = std::fs::read_to_string(cache_dir.join(CACHE_FILE)).ok()?;
    let file: CacheFile = serde_json::from_str(&text).ok()?;
    let mut bundles = file.bundles;
    // Cached before instruments were hosted (M5): they were judged unusable for it alone.
    for bundle in &mut bundles {
        if let Outcome::Plugins(plugins) = &mut bundle.outcome {
            for p in plugins
                .iter_mut()
                .filter(|p| p.not_an_effect.as_deref().is_some_and(|w| w.contains("instruments are not hosted")))
            {
                p.not_an_effect = None;
            }
        }
    }
    (file.version == CACHE_VERSION).then_some(ScanReport { bundles, helpers_spawned: 0 })
}

/// Leaves the cache a scan that found `outcomes` would, so that the next scan of those
/// bundles, unchanged, opens none: for tests that have no helper to run.
pub fn prime_cache(cache_dir: &Path, outcomes: Vec<(PathBuf, Outcome)>) -> std::io::Result<()> {
    let bundles: Vec<BundleScan> = outcomes
        .into_iter()
        .map(|(path, outcome)| {
            let (size, modified) = key(&path).unwrap_or_default();
            BundleScan { path, size, modified, outcome }
        })
        .collect();
    save_cache(cache_dir, &bundles)
}

fn save_cache(cache_dir: &Path, bundles: &[BundleScan]) -> std::io::Result<()> {
    std::fs::create_dir_all(cache_dir)?;
    let file = CacheFile { version: CACHE_VERSION, bundles: bundles.to_vec() };
    let tmp = cache_dir.join(format!("{CACHE_FILE}.tmp"));
    std::fs::write(&tmp, serde_json::to_vec(&file)?)?;
    std::fs::rename(tmp, cache_dir.join(CACHE_FILE))
}

/// How far a scan has got.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Progress {
    /// Bundles finished, from the cache or a helper.
    pub done: usize,
    pub total: usize,
    /// The bundle a helper opened most recently.
    pub current: Option<PathBuf>,
    pub finished: bool,
}

enum Message {
    Total(usize),
    Started(PathBuf),
    Done,
    Finished(ScanReport),
}

/// A scan running on its own thread. Poll it each frame; nothing here blocks but `wait`.
pub struct Scan {
    rx: Receiver<Message>,
    progress: Progress,
    report: Option<ScanReport>,
}

impl Scan {
    pub fn start(config: ScanConfig) -> Scan {
        let (tx, rx) = channel();
        std::thread::Builder::new()
            .name("plug-in scan".into())
            .spawn(move || {
                let report = run(&config, &tx);
                let _ = tx.send(Message::Finished(report));
            })
            .expect("cannot start the scan thread");
        Scan { rx, progress: Progress::default(), report: None }
    }

    /// Takes in what happened since the last poll, without waiting.
    pub fn poll(&mut self) -> &Progress {
        while let Ok(message) = self.rx.try_recv() {
            self.take(message);
        }
        &self.progress
    }

    /// The results, once finished.
    pub fn report(&mut self) -> Option<&ScanReport> {
        self.poll();
        self.report.as_ref()
    }

    /// Blocks until the scan is done.
    pub fn wait(mut self) -> ScanReport {
        while self.report.is_none() {
            match self.rx.recv() {
                Ok(message) => self.take(message),
                Err(_) => break,
            }
        }
        self.report.unwrap_or_default()
    }

    fn take(&mut self, message: Message) {
        match message {
            Message::Total(n) => self.progress.total = n,
            Message::Started(path) => self.progress.current = Some(path),
            Message::Done => self.progress.done += 1,
            Message::Finished(report) => {
                self.progress.finished = true;
                self.progress.current = None;
                self.report = Some(report);
            }
        }
    }
}

fn run(config: &ScanConfig, tx: &Sender<Message>) -> ScanReport {
    let cached = load_cache(&config.cache_dir).map(|r| r.bundles).unwrap_or_default();
    let paths = find_bundles(&config.dirs);
    let _ = tx.send(Message::Total(paths.len()));
    let mut slots: Vec<Option<BundleScan>> = Vec::with_capacity(paths.len());
    let mut todo = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        let (size, modified) = key(path).unwrap_or_default();
        let hit = cached.iter().find(|c| {
            c.path == *path
                && c.size == size
                && c.modified == modified
                && !(config.retry_bad && matches!(c.outcome, Outcome::Bad(_)))
        });
        if let Some(hit) = hit {
            slots.push(Some(hit.clone()));
            let _ = tx.send(Message::Done);
        } else {
            slots.push(None);
            todo.push((i, size, modified));
        }
    }
    let spawned = todo.len();
    let slots = Mutex::new(slots);
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..config.jobs.clamp(1, 16).min(todo.len()) {
            let tx = tx.clone();
            s.spawn(|| {
                let tx = tx;
                while let Some(&(i, size, modified)) = todo.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let path = &paths[i];
                    let _ = tx.send(Message::Started(path.clone()));
                    let outcome = run_helper(&config.helper, &config.helper_args, path, config.timeout);
                    slots.lock().unwrap_or_else(|e| e.into_inner())[i] =
                        Some(BundleScan { path: path.clone(), size, modified, outcome });
                    let _ = tx.send(Message::Done);
                }
            });
        }
    });
    let bundles: Vec<BundleScan> = slots.into_inner().unwrap_or_else(|e| e.into_inner()).into_iter().flatten().collect();
    if (spawned > 0 || bundles.len() != cached.len())
        && let Err(e) = save_cache(&config.cache_dir, &bundles)
    {
        eprintln!("cannot write the plug-in scan cache in {}: {e}", config.cache_dir.display());
    }
    ScanReport { bundles, helpers_spawned: spawned }
}

/// Opens one bundle in a helper process and waits for it, at most `timeout`.
pub(crate) fn run_helper(helper: &Path, args: &[OsString], bundle: &Path, timeout: Duration) -> Outcome {
    let child =
        Command::new(helper).args(args).arg(bundle).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => return Outcome::Bad(format!("the scan helper {} could not start: {e}", helper.display())),
    };
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Outcome::Bad(format!("it did not finish loading within {} s", timeout.as_secs_f64()));
            }
            Err(_) => break None,
        }
    };
    // The pipes may stay open after the helper is gone: held by a process a plug-in started,
    // or by one spawned from another thread at the moment they were made. What the helper
    // wrote is in them all the same, so lines are taken as they come, for a while.
    let grace = Instant::now() + Duration::from_millis(500);
    let stdout = collect(&stdout, grace);
    let stderr = collect(&stderr, grace);
    // The last line that is JSON: a plug-in may print to stdout itself.
    if let Some(outcome) =
        stdout.iter().rev().filter(|l| l.starts_with('{')).find_map(|l| serde_json::from_str::<Outcome>(l).ok())
    {
        return outcome;
    }
    let mut why = status.map_or("the helper could not be waited for".to_owned(), describe_exit);
    if let Some(last) = stderr.iter().rev().map(|l| l.trim()).find(|l| !l.is_empty()) {
        why = format!("{why}; it said: {}", last.chars().take(200).collect::<String>());
    }
    Outcome::Bad(why)
}

/// The lines a pipe gives, one by one, as they are read.
fn drain(pipe: Option<impl Read + Send + 'static>) -> Receiver<String> {
    let (tx, rx) = channel();
    if let Some(pipe) = pipe {
        std::thread::spawn(move || {
            let mut reader = std::io::BufReader::new(pipe);
            let mut line = Vec::new();
            while std::io::BufRead::read_until(&mut reader, b'\n', &mut line).is_ok_and(|n| n > 0) {
                if tx.send(String::from_utf8_lossy(&line).trim_end().to_owned()).is_err() {
                    break;
                }
                line.clear();
            }
        });
    }
    rx
}

/// The lines read until the pipe closes, or until `until` if it stays open.
fn collect(lines: &Receiver<String>, until: Instant) -> Vec<String> {
    let mut out = Vec::new();
    while let Ok(line) = lines.recv_timeout(until.saturating_duration_since(Instant::now())) {
        out.push(line);
    }
    out
}

fn describe_exit(status: ExitStatus) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            let name = match signal {
                4 => " (SIGILL)",
                6 => " (SIGABRT)",
                9 => " (SIGKILL)",
                10 if cfg!(target_os = "macos") => " (SIGBUS)",
                7 if cfg!(target_os = "linux") => " (SIGBUS)",
                11 => " (SIGSEGV)",
                _ => "",
            };
            return format!("it crashed the scan: signal {signal}{name}");
        }
    }
    // A crash on Windows is an exit code that is an NTSTATUS error.
    #[cfg(windows)]
    if let Some(code) = status.code().map(|c| c as u32)
        && code >= 0xC000_0000
    {
        let name = match code {
            0xC000_0005 => " (access violation)",
            0xC000_001D => " (illegal instruction)",
            0xC000_00FD => " (stack overflow)",
            // A fast fail, which is how `abort` ends a process.
            0xC000_0409 => " (abort)",
            _ => "",
        };
        return format!("it crashed the scan: 0x{code:08X}{name}");
    }
    match status.code() {
        Some(code) => format!("the scan ended with code {code} and no result"),
        None => "the scan ended with no result".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundles_are_found_in_subfolders_but_not_inside_bundles() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("Vendor/A.clap/Contents/MacOS")).unwrap();
        std::fs::create_dir_all(root.join("Vendor/A.clap/Contents/Inner.clap")).unwrap();
        std::fs::create_dir_all(root.join("Vendor/C.vst3/Contents/Resources/Inner.vst3")).unwrap();
        std::fs::write(root.join("B.clap"), b"").unwrap();
        std::fs::write(root.join("D.VST3"), b"").unwrap();
        std::fs::write(root.join("notes.txt"), b"").unwrap();
        let found = find_bundles(&[root.to_owned(), root.join("missing")]);
        assert_eq!(found, vec![root.join("B.clap"), root.join("D.VST3"), root.join("Vendor/A.clap"), root.join("Vendor/C.vst3")]);
    }

    #[test]
    fn a_missing_helper_marks_the_bundle_bad_with_the_reason() {
        let outcome = run_helper(Path::new("/nonexistent/moody-scan"), &[], Path::new("/x.clap"), Duration::from_secs(1));
        assert!(matches!(outcome, Outcome::Bad(why) if why.contains("could not start")));
    }
}
