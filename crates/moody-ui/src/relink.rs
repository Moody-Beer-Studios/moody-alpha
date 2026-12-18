//! The file work behind relink and collect (S-7, S-8), on a thread of its own so the
//! window never waits for a disk: looking through a folder for files that moved, and
//! copying the files a project uses into its folder. Both can be cancelled and say how far
//! they are. Neither changes the document: the window does that with what they found, in
//! one undo step.
//!
//! A file is taken for a missing one when it has the same name and the same rate, channels
//! and length (all in its header), or, under any name, the same content hash (the hash the
//! project keeps for its peaks). Of several, one with the same hash wins. A file of the
//! same name and length whose bytes differ (rewritten by another program, say) is taken
//! too, and said so; its new hash is kept.

use moody_analysis::content_hash;
use moody_engine::Audio;
use moody_model::{Source, SourceId};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The most files a search looks at: a search started on `/` ends instead of taking hours.
const MAX_FILES: usize = 200_000;
/// How deep into folders a search goes.
const MAX_DEPTH: usize = 12;

/// Files by what their header says: rate, channels and length in frames.
type ByHeader<'a> = HashMap<(u32, u16, u64), Vec<&'a PathBuf>>;

/// How a file was found for a missing one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// The same name and the same content.
    Same,
    /// The same name, rate, channels and length; other bytes.
    Length,
    /// Another name, the same content.
    Renamed,
    /// Chosen by hand for it, with the same rate, channels and length.
    Chosen,
}

impl How {
    pub fn text(self) -> &'static str {
        match self {
            How::Same => "same file",
            How::Length => "same name and length, other bytes",
            How::Renamed => "renamed, same content",
            How::Chosen => "chosen, same length",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub source: SourceId,
    pub file: PathBuf,
    pub hash: String,
    pub how: How,
}

/// How a job ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// What a search found; the rest it did not.
    Found(Vec<Found>),
    /// What a find found, every file that fits each missing one, to be chosen from.
    Offered(Vec<Found>),
    /// Where each collected source's copy is now, and how many were already there.
    Collected {
        copies: Vec<(SourceId, PathBuf)>,
        reused: usize,
    },
    Cancelled,
    Failed(String),
}

/// How far a job is, read from any thread.
#[derive(Default)]
pub struct Progress {
    done: AtomicU64,
    total: AtomicU64,
    cancel: AtomicBool,
}

impl Progress {
    pub fn fraction(&self) -> f32 {
        let total = self.total.load(Relaxed);
        if total == 0 { 0.0 } else { (self.done.load(Relaxed) as f64 / total as f64).min(1.0) as f32 }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Relaxed);
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Relaxed)
    }
}

/// A search or a collect running on its own thread.
pub struct Task {
    pub label: String,
    progress: Arc<Progress>,
    done: Receiver<Outcome>,
    thread: Option<JoinHandle<()>>,
    pub outcome: Option<Outcome>,
}

impl Task {
    fn spawn(label: String, work: impl FnOnce(&Progress) -> Outcome + Send + 'static) -> Task {
        let progress = Arc::new(Progress::default());
        let (tx, done) = channel();
        let shared = progress.clone();
        let thread = std::thread::Builder::new()
            .name("moody-media".into())
            .spawn(move || {
                let _ = tx.send(work(&shared));
            })
            .ok();
        if thread.is_none() {
            progress.cancel();
        }
        Task { label, progress, done, thread, outcome: None }
    }

    pub fn progress(&self) -> &Progress {
        &self.progress
    }

    pub fn cancel(&self) {
        self.progress.cancel();
    }

    /// The outcome, once there is one; it is taken only once.
    pub fn poll(&mut self) -> Option<Outcome> {
        if self.outcome.is_some() {
            return None;
        }
        let outcome = match self.done.try_recv() {
            Ok(outcome) => outcome,
            // A thread that could not start, or ended without a word.
            Err(TryRecvError::Disconnected) => Outcome::Cancelled,
            Err(TryRecvError::Empty) => return None,
        };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        self.outcome = Some(outcome.clone());
        Some(outcome)
    }

    pub fn is_done(&self) -> bool {
        self.outcome.is_some()
    }
}

impl Drop for Task {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// The name of a source's file, from the path the document keeps (forward slashes inside
/// the project, the system's outside it).
pub fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

/// Starts looking for `wanted` in `place`: a folder, or a file, which is taken for
/// `chosen` (or the wanted one of its name) and whose folder is then looked through for
/// the rest.
pub fn search(place: PathBuf, wanted: Vec<Source>, chosen: Option<SourceId>) -> Task {
    let shown = place.file_name().map_or_else(|| place.display().to_string(), |n| n.to_string_lossy().into_owned());
    Task::spawn(format!("Looking in {shown}"), move |progress| find(&place, &wanted, chosen, progress))
}

fn find(place: &Path, wanted: &[Source], chosen: Option<SourceId>, progress: &Progress) -> Outcome {
    progress.total.store(wanted.len() as u64 + 1, Relaxed);
    let mut found: Vec<Found> = Vec::new();
    let header = |file: &Path| Audio::probe_wav(file).ok();
    let fits = |s: &Source, h: Option<(u32, u16, u64)>| h == Some((s.rate, s.channels, s.frames));
    let folder = if place.is_dir() {
        place.to_path_buf()
    } else {
        // A file: for the one chosen, or the one of its name.
        let name = place.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        let target = wanted
            .iter()
            .find(|s| Some(s.id) == chosen)
            .or_else(|| wanted.iter().find(|s| file_name(&s.path).to_lowercase() == name));
        let Some(target) = target else {
            return Outcome::Failed(format!("no missing file is called {name}; choose its line first"));
        };
        let probed = header(place);
        if !fits(target, probed) {
            let secs = |(rate, _, frames): (u32, u16, u64)| frames as f64 / rate as f64;
            let what = probed.map_or("not a WAV file".to_string(), |p| format!("{:.2} s, {} Hz, {} ch", secs(p), p.0, p.1));
            return Outcome::Failed(format!(
                "{} is {what}; {} was {:.2} s, {} Hz, {} ch",
                place.display(),
                file_name(&target.path),
                target.secs(),
                target.rate,
                target.channels
            ));
        }
        let Ok(hash) = content_hash(place) else { return Outcome::Failed(format!("cannot read {}", place.display())) };
        let how = if hash == target.hash { How::Same } else { How::Chosen };
        found.push(Found { source: target.id, file: place.to_path_buf(), hash, how });
        place.parent().map(Path::to_path_buf).unwrap_or_default()
    };

    let mut files = Vec::new();
    if walk(&folder, MAX_DEPTH, progress, None, &mut files) {
        return Outcome::Cancelled;
    }
    files.sort();
    progress.done.store(1, Relaxed);
    let Some(all) = candidates(&files, wanted, progress, None) else { return Outcome::Cancelled };
    // The best of each, a file taken once: of two missing files of one name, one is found.
    for source in wanted {
        if found.iter().any(|f| f.source == source.id) {
            continue;
        }
        let pick = all.iter().find(|f| f.source == source.id && !found.iter().any(|g| g.file == f.file));
        if let Some(f) = pick {
            found.push(f.clone());
        }
    }
    Outcome::Found(found)
}

/// Adds every WAV file under `folder`, `depth` folders deep, to `files`; whether it was
/// cancelled. It stops at `MAX_FILES`, or at `until`.
fn walk(folder: &Path, depth: usize, progress: &Progress, until: Option<Instant>, files: &mut Vec<PathBuf>) -> bool {
    let mut stack = vec![(folder.to_path_buf(), 0)];
    while let Some((dir, level)) = stack.pop() {
        if progress.cancelled() {
            return true;
        }
        if files.len() > MAX_FILES || until.is_some_and(|u| Instant::now() > u) {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        // In the order of their names, which the file system does not promise: what is
        // found, and so what is offered first, is the same on every computer.
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        let mut dirs = Vec::new();
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            // Not hidden files, and not links, which can loop.
            let Ok(kind) = entry.file_type() else { continue };
            if name.starts_with('.') || kind.is_symlink() {
                continue;
            }
            if kind.is_dir() && level < depth {
                dirs.push((entry.path(), level + 1));
            } else if kind.is_file() && is_wav(&name) {
                files.push(entry.path());
            }
        }
        stack.extend(dirs.into_iter().rev());
    }
    false
}

fn is_wav(name: &str) -> bool {
    Path::new(name).extension().is_some_and(|e| e.eq_ignore_ascii_case("wav"))
}

/// Every file of `files` that could stand for each of `wanted`, best first: of the same
/// content (by name, then under another), or, when none is, of the same name and length.
/// None when cancelled; at `until` it ends with what it has.
fn candidates(files: &[PathBuf], wanted: &[Source], progress: &Progress, until: Option<Instant>) -> Option<Vec<Found>> {
    let header = |file: &Path| Audio::probe_wav(file).ok();
    let fits = |s: &Source, h: Option<(u32, u16, u64)>| h == Some((s.rate, s.channels, s.frames));
    let mut by_name: HashMap<String, Vec<&PathBuf>> = HashMap::new();
    for file in files {
        let name = file.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        by_name.entry(name).or_default().push(file);
    }
    let mut hashes: HashMap<PathBuf, Option<String>> = HashMap::new();
    let mut hash_of = |file: &PathBuf| hashes.entry(file.clone()).or_insert_with(|| content_hash(file).ok()).clone();
    let mut headers: Option<ByHeader> = None;
    let mut all = Vec::new();
    for source in wanted {
        if progress.cancelled() {
            return None;
        }
        if until.is_some_and(|u| Instant::now() > u) {
            break;
        }
        progress.done.fetch_add(1, Relaxed);
        let named = by_name.get(&file_name(&source.path).to_lowercase()).cloned().unwrap_or_default();
        let (mut same, mut other) = (Vec::new(), Vec::new());
        for file in named {
            if !fits(source, header(file)) {
                continue;
            }
            match hash_of(file) {
                Some(hash) if hash == source.hash => {
                    same.push(Found { source: source.id, file: file.clone(), hash, how: How::Same })
                }
                Some(hash) => other.push(Found { source: source.id, file: file.clone(), hash, how: How::Length }),
                None => {}
            }
        }
        if same.is_empty() {
            let index = headers.get_or_insert_with(|| {
                let mut index: ByHeader = HashMap::new();
                for file in files {
                    if let Some(h) = header(file) {
                        index.entry(h).or_default().push(file);
                    }
                }
                index
            });
            let name = file_name(&source.path).to_lowercase();
            let same_length = index.get(&(source.rate, source.channels, source.frames)).cloned().unwrap_or_default();
            for file in same_length {
                if progress.cancelled() {
                    return None;
                }
                let renamed = file.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase() != name);
                if renamed && hash_of(file).is_some_and(|hash| hash == source.hash) {
                    same.push(Found { source: source.id, file: file.clone(), hash: source.hash.clone(), how: How::Renamed });
                }
            }
        }
        all.extend(if same.is_empty() { other } else { same });
    }
    Some(all)
}

/// Where a find looks.
#[derive(Clone, Debug, PartialEq)]
pub enum Scope {
    /// The project's folder, the folders its other files are in, and where each missing
    /// file would be had the folders above the project moved with it.
    Near { project: PathBuf, others: Vec<PathBuf> },
    /// A folder chosen, and what is under it.
    Folder(PathBuf),
    /// The system's index of files by name, or the home folder where there is none.
    Everywhere,
}

impl Scope {
    pub fn text(&self) -> String {
        match self {
            Scope::Near { .. } => "near the project".into(),
            Scope::Folder(dir) => {
                format!("in {}", dir.file_name().map_or_else(|| dir.display().to_string(), |n| n.to_string_lossy().into_owned()))
            }
            Scope::Everywhere => "everywhere".into(),
        }
    }
}

/// Starts looking for `wanted` in `scope`, for at most `limit`: what it finds is offered
/// (`Outcome::Offered`), every file that fits, and nothing is taken.
pub fn look(scope: Scope, wanted: Vec<Source>, limit: Option<Duration>) -> Task {
    let label = format!("Looking {}", scope.text());
    Task::spawn(label, move |progress| {
        let until = limit.map(|l| Instant::now() + l);
        progress.total.store(wanted.len() as u64 + 1, Relaxed);
        let mut files = Vec::new();
        let cancelled = match &scope {
            Scope::Near { project, others } => {
                let mut cancelled = walk(project, MAX_DEPTH, progress, until, &mut files);
                for dir in others {
                    cancelled = cancelled || walk(dir, 0, progress, until, &mut files);
                }
                files.extend(moved_with(project, &wanted));
                cancelled
            }
            Scope::Folder(dir) => walk(dir, MAX_DEPTH, progress, until, &mut files),
            Scope::Everywhere => everywhere(&wanted, progress, until, &mut files),
        };
        if cancelled {
            return Outcome::Cancelled;
        }
        // Each file once, in the order found: the project's own first.
        let mut seen = std::collections::HashSet::new();
        files.retain(|f| seen.insert(f.clone()));
        progress.done.store(1, Relaxed);
        match candidates(&files, &wanted, progress, until) {
            Some(found) => Outcome::Offered(found),
            None => Outcome::Cancelled,
        }
    })
}

/// Where each of `wanted` would be now had a folder above it moved with the project:
/// a tail of its old path under each folder above the project.
fn moved_with(project: &Path, wanted: &[Source]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for source in wanted {
        let old = Path::new(&source.path);
        if !old.is_absolute() {
            continue;
        }
        let parts: Vec<_> = old.components().skip(1).collect();
        for above in project.ancestors() {
            for from in 0..parts.len() {
                let file = parts[from..].iter().fold(above.to_path_buf(), |p, c| p.join(c));
                if file != old && file.is_file() {
                    files.push(file);
                }
            }
        }
    }
    files
}

/// The files named as one of `wanted` that the system's index knows (Spotlight's on the
/// Mac); where it has none, those under the home folder. Whether it was cancelled.
fn everywhere(wanted: &[Source], progress: &Progress, until: Option<Instant>, files: &mut Vec<PathBuf>) -> bool {
    let names: std::collections::BTreeSet<String> = wanted.iter().map(|s| file_name(&s.path)).collect();
    #[cfg(target_os = "macos")]
    {
        let mut asked = true;
        for name in &names {
            if progress.cancelled() {
                return true;
            }
            match std::process::Command::new("/usr/bin/mdfind").arg("-name").arg(name).output() {
                Ok(out) if out.status.success() => {
                    let lower = name.to_lowercase();
                    for line in String::from_utf8_lossy(&out.stdout).lines() {
                        let file = PathBuf::from(line);
                        if file.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase() == lower) && file.is_file() {
                            files.push(file);
                        }
                    }
                }
                _ => asked = false,
            }
        }
        if asked {
            return false;
        }
    }
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return false };
    let mut under = Vec::new();
    let cancelled = walk(&home, MAX_DEPTH, progress, until, &mut under);
    let names: std::collections::HashSet<String> = names.iter().map(|n| n.to_lowercase()).collect();
    files
        .extend(under.into_iter().filter(|f| f.file_name().is_some_and(|n| names.contains(&n.to_string_lossy().to_lowercase()))));
    cancelled
}

/// One file to collect: its source, where it is, and its content hash.
pub struct ToCollect {
    pub source: SourceId,
    pub from: PathBuf,
    pub hash: String,
}

/// Starts copying `files` into `audio` (the project's `audio/`): each under its own name,
/// or the next free one ("Bass 2.wav"); one already there with the same content is used as
/// it is. Copies are written under a hidden name and given theirs only when whole; a
/// cancel or a failure removes every copy this job made.
pub fn collect(audio: PathBuf, files: Vec<ToCollect>) -> Task {
    let label = format!("Collecting {} file{}", files.len(), if files.len() == 1 { "" } else { "s" });
    Task::spawn(label, move |progress| {
        let mut made: Vec<PathBuf> = Vec::new();
        let outcome = copy_all(&audio, &files, progress, &mut made);
        if !matches!(outcome, Outcome::Collected { .. }) {
            for file in made {
                let _ = fs::remove_file(file);
            }
        }
        outcome
    })
}

fn copy_all(audio: &Path, files: &[ToCollect], progress: &Progress, made: &mut Vec<PathBuf>) -> Outcome {
    let sizes: Vec<u64> = files.iter().map(|f| fs::metadata(&f.from).map_or(0, |m| m.len())).collect();
    progress.total.store(sizes.iter().sum::<u64>().max(1), Relaxed);
    if let Err(e) = fs::create_dir_all(audio) {
        return Outcome::Failed(format!("{}: {e}", audio.display()));
    }
    let mut copies = Vec::new();
    let mut reused = 0;
    for (file, size) in files.iter().zip(sizes) {
        if progress.cancelled() {
            return Outcome::Cancelled;
        }
        let name = file.from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Audio.wav".into());
        let (stem, ext) = match name.rsplit_once('.') {
            Some((stem, ext)) => (stem.to_string(), format!(".{ext}")),
            None => (name.clone(), String::new()),
        };
        let mut n = 1;
        let target = loop {
            let candidate = audio.join(if n == 1 { name.clone() } else { format!("{stem} {n}{ext}") });
            n += 1;
            if made.contains(&candidate) {
                continue;
            }
            if !candidate.exists() {
                break candidate;
            }
            let same = fs::metadata(&candidate).is_ok_and(|m| m.len() == size)
                && content_hash(&candidate).is_ok_and(|hash| hash == file.hash);
            if same {
                reused += 1;
                progress.done.fetch_add(size, Relaxed);
                copies.push((file.source, candidate.clone()));
                break PathBuf::new();
            }
        };
        if target.as_os_str().is_empty() {
            continue;
        }
        let part = audio.join(format!(".{}.part", target.file_name().unwrap_or_default().to_string_lossy()));
        made.push(part.clone());
        if let Err(why) = copy_one(&file.from, &part, progress) {
            return why;
        }
        // Never over a file that turned up meanwhile.
        if target.exists() {
            return Outcome::Failed(format!("{} turned up while it was being collected", target.display()));
        }
        if let Err(e) = fs::rename(&part, &target) {
            return Outcome::Failed(format!("{}: {e}", target.display()));
        }
        made.pop();
        made.push(target.clone());
        copies.push((file.source, target));
    }
    Outcome::Collected { copies, reused }
}

fn copy_one(from: &Path, to: &Path, progress: &Progress) -> Result<(), Outcome> {
    let fail = |path: &Path, e: std::io::Error| Outcome::Failed(format!("{}: {e}", path.display()));
    let mut input = fs::File::open(from).map_err(|e| fail(from, e))?;
    let mut output = fs::File::create(to).map_err(|e| fail(to, e))?;
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        if progress.cancelled() {
            return Err(Outcome::Cancelled);
        }
        let n = input.read(&mut buffer).map_err(|e| fail(from, e))?;
        if n == 0 {
            break;
        }
        output.write_all(&buffer[..n]).map_err(|e| fail(to, e))?;
        progress.done.fetch_add(n as u64, Relaxed);
    }
    output.sync_all().map_err(|e| fail(to, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty folder of this test inside the system's temp folder.
    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moody-relink-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_cancelled_collect_leaves_no_copy_and_no_part_file_behind() {
        let dir = temp("cancel");
        let from = dir.join("take.wav");
        fs::write(&from, vec![7u8; 3 << 20]).unwrap();
        let audio = dir.join("audio");
        let files = vec![ToCollect { source: SourceId::new(), from, hash: String::new() }];
        let progress = Progress::default();
        progress.cancel();
        let mut made = Vec::new();
        assert_eq!(copy_all(&audio, &files, &progress, &mut made), Outcome::Cancelled);
        // What `collect` does with what was made before the cancel.
        for file in made {
            let _ = fs::remove_file(file);
        }
        assert_eq!(fs::read_dir(&audio).unwrap().count(), 0);

        // Not cancelled, the copy is whole and under its own name.
        let mut task = collect(audio.clone(), files);
        while task.poll().is_none() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(matches!(task.outcome, Some(Outcome::Collected { reused: 0, .. })));
        assert_eq!(fs::read(audio.join("take.wav")).unwrap().len(), 3 << 20);
        assert_eq!(fs::read_dir(&audio).unwrap().count(), 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
