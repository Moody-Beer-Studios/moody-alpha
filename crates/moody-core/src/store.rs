//! A project on disk: a folder holding the document, the recordings and a disposable
//! working directory (ARCHITECTURE §9).
//!
//! ```text
//! Night Bus/
//! ├─ Night Bus.moody    the document: JSON with a stable order
//! ├─ audio/             recordings, never rewritten
//! └─ .moody/            disposable
//! ```

use moody_model::Project;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

pub const EXTENSION: &str = "moody";

#[derive(Debug)]
pub struct StoreError(pub String);

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for StoreError {}

pub(crate) fn io(path: &Path) -> impl Fn(std::io::Error) -> StoreError + '_ {
    move |e| StoreError(format!("{}: {e}", path.display()))
}

/// The folder of one project.
#[derive(Clone, Debug, PartialEq)]
pub struct Store {
    document: PathBuf,
}

fn named_document(dir: &Path) -> PathBuf {
    let mut name = dir.file_name().unwrap_or(std::ffi::OsStr::new("Project")).to_owned();
    name.push(format!(".{EXTENSION}"));
    dir.join(name)
}

fn documents(dir: &Path) -> Result<Vec<PathBuf>, StoreError> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).map_err(io(dir))? {
        let path = entry.map_err(io(dir))?.path();
        if path.extension().is_some_and(|ext| ext == EXTENSION) && path.is_file() {
            found.push(path);
        }
    }
    Ok(found)
}

impl Store {
    /// Makes a new project folder at `dir`, which must not hold a project yet.
    pub fn create(dir: &Path) -> Result<Store, StoreError> {
        fs::create_dir_all(dir).map_err(io(dir))?;
        let dir = canonical(dir).map_err(io(dir))?;
        if named_document(&dir).exists() || !documents(&dir)?.is_empty() {
            return Err(StoreError(format!("{} already holds a project", dir.display())));
        }
        let store = Store { document: named_document(&dir) };
        fs::create_dir_all(store.audio_dir()).map_err(io(&dir))?;
        Ok(store)
    }

    /// Opens the project at `path`: a project folder, or the document inside one. A
    /// document in an older format that is still read (`migrate::OLDEST`) is migrated, and
    /// the original is first copied to `<name>.v<format>.moody.bak` beside it (S-6); the
    /// next save writes the new format. One older than that is refused, and not touched.
    pub fn open(path: &Path) -> Result<(Store, Project), StoreError> {
        let document = if path.is_dir() {
            Self::find_document(&canonical(path).map_err(io(path))?)?
        } else {
            canonical_parent(path).map_err(io(path))?.join(path.file_name().unwrap_or_default())
        };
        let text = fs::read_to_string(&document).map_err(io(&document))?;
        let (project, old) =
            Project::from_json_reporting(&text).map_err(|e| StoreError(format!("{}: {e}", document.display())))?;
        if let Some(old) = old {
            let stem = document.file_stem().unwrap_or_default().to_string_lossy();
            let backup = document.with_file_name(format!("{stem}.v{old}.{EXTENSION}.bak"));
            // One already there is the first original; opening again without saving
            // would only copy the same file over it.
            if !backup.exists() {
                fs::copy(&document, &backup).map_err(io(&backup))?;
            }
        }
        Ok((Store { document }, project))
    }

    /// Whether `path` looks like a project: a document, or a folder with one in it.
    pub fn is_project(path: &Path) -> bool {
        if path.is_dir() {
            documents(path).is_ok_and(|found| !found.is_empty())
        } else {
            path.extension().is_some_and(|e| e == EXTENSION)
        }
    }

    fn find_document(dir: &Path) -> Result<PathBuf, StoreError> {
        let named = named_document(dir);
        if named.is_file() {
            return Ok(named);
        }
        // The folder was renamed: take the only document in it.
        let mut documents = documents(dir)?;
        match documents.len() {
            1 => Ok(documents.remove(0)),
            0 => Err(StoreError(format!("{} holds no project", dir.display()))),
            _ => Err(StoreError(format!("{} holds more than one project document", dir.display()))),
        }
    }

    pub fn dir(&self) -> &Path {
        self.document.parent().expect("a project document belongs to a folder")
    }

    /// The project's name: that of its folder.
    pub fn name(&self) -> String {
        self.dir().file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Project".into())
    }

    pub fn document(&self) -> PathBuf {
        self.document.clone()
    }

    /// Where recordings go.
    pub fn audio_dir(&self) -> PathBuf {
        self.dir().join("audio")
    }

    /// A new file in `audio/` for a recording on the track called `track`, named after
    /// the track and the current date and time. Makes the folder if it is not there.
    pub fn recording_path(&self, track: &str) -> Result<PathBuf, StoreError> {
        let dir = self.audio_dir();
        fs::create_dir_all(&dir).map_err(io(&dir))?;
        let clean: String = track.trim().chars().map(|c| if c.is_control() || "/\\:".contains(c) { '-' } else { c }).collect();
        let base = format!("{} {}", if clean.is_empty() { "Take" } else { &clean }, local_stamp());
        let mut path = dir.join(format!("{base}.wav"));
        let mut n = 2;
        while path.exists() {
            path = dir.join(format!("{base} ({n}).wav"));
            n += 1;
        }
        Ok(path)
    }

    /// Where frozen tracks' files are (T-7): in the cache, as they can be made again.
    pub fn freeze_dir(&self) -> PathBuf {
        self.dir().join(".moody").join("freeze")
    }

    /// Where the window keeps the view of this project (zoom, scroll).
    pub fn view_file(&self) -> PathBuf {
        self.dir().join(".moody").join("view.json")
    }

    /// The lock file: who has the project open (see `Lock`).
    pub fn lock_file(&self) -> PathBuf {
        self.dir().join(".moody").join("lock")
    }

    /// Where the window that has the project open says how `moody mcp` reaches it.
    pub fn door_file(&self) -> PathBuf {
        self.dir().join(".moody").join("window.json")
    }

    /// The comments (O-1, O-2): beside the document, as they travel with the folder.
    pub fn comments_file(&self) -> PathBuf {
        self.dir().join("comments.jsonl")
    }

    /// Reads the comments; a project without the file has none.
    pub fn read_comments(&self) -> Result<moody_model::Comments, StoreError> {
        let path = self.comments_file();
        match fs::read_to_string(&path) {
            Ok(text) => Ok(moody_model::Comments::read(&text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(moody_model::Comments::default()),
            Err(e) => Err(io(&path)(e)),
        }
    }

    /// Adds lines to the comments' file, made if it is not there. Each line goes in one
    /// write in append mode, so lines that another computer adds through a synced folder
    /// at the same time are not torn apart on this one.
    pub fn append_comments(&self, events: &[moody_model::Event]) -> Result<(), StoreError> {
        use std::io::Write;
        if events.is_empty() {
            return Ok(());
        }
        let path = self.comments_file();
        let mut file = fs::OpenOptions::new().create(true).append(true).open(&path).map_err(io(&path))?;
        for event in events {
            let line = format!("{}\n", moody_model::Comments::line(event));
            file.write_all(line.as_bytes()).map_err(io(&path))?;
        }
        file.sync_data().map_err(io(&path))
    }

    /// Writes the document. The old one is replaced in a single step, so a crash while
    /// saving leaves either the old or the new document, never half of one.
    pub fn save(&self, project: &Project) -> Result<(), StoreError> {
        fs::create_dir_all(self.dir()).map_err(io(self.dir()))?;
        let document = self.document();
        let scratch = document.with_added_extension("tmp");
        fs::write(&scratch, project.to_json()).map_err(io(&scratch))?;
        fs::rename(&scratch, &document).map_err(io(&document))
    }

    /// How a source at `file` is written in the document: relative to the project folder
    /// with forward slashes when it is inside it, absolute otherwise.
    pub fn source_path(&self, file: &Path) -> String {
        match file.strip_prefix(self.dir()) {
            Ok(inside) => inside.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"),
            Err(_) => file.to_string_lossy().to_string(),
        }
    }

    /// The file a source path from the document points at.
    pub fn resolve(&self, source_path: &str) -> PathBuf {
        let path = Path::new(source_path);
        if path.is_absolute() { path.to_path_buf() } else { self.dir().join(path) }
    }
}

/// `fs::canonicalize`, without the `\\?\` Windows puts before the path it gives back where a
/// plain one does as well: a file the user chose has none, and would not lie inside a
/// project folder that had it.
pub fn canonical(path: &Path) -> std::io::Result<PathBuf> {
    let path = fs::canonicalize(path)?;
    #[cfg(windows)]
    if let Some(plain) = path.to_str().and_then(|p| p.strip_prefix(r"\\?\"))
        // A drive path that fits in MAX_PATH; others (UNC, longer) need the prefix.
        && plain.as_bytes().get(1) == Some(&b':')
        && plain.len() < 260
    {
        return Ok(PathBuf::from(plain));
    }
    Ok(path)
}

/// The absolute folder containing a filename supplied to a command. A bare name belongs
/// to the current folder, including when its parent is the empty path.
pub fn canonical_parent(file: &Path) -> std::io::Result<PathBuf> {
    canonical(&file.parent().unwrap_or(file).join("."))
}

/// What `Store::copy_to_sibling` did with the audio of the project.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Copied {
    /// Files of `audio/` hard-linked into the copy: no bytes are copied.
    pub linked: usize,
    /// Files that could not be linked, which the copy refers to in the original's folder.
    pub referred: usize,
}

impl Store {
    /// Writes `project` (this project's document as it is now, which may hold changes not
    /// saved) as a new project in a folder beside this one, named "<name> copy" and, when
    /// that is taken, "<name> copy 2" and on. Recordings never change after they are
    /// written, so those inside the project folder are hard-linked rather than copied: the
    /// copy is whole and costs no disk. Where a link cannot be made (another disk, a file
    /// system without them) the copy refers to the original's file by its absolute path
    /// instead; gigabytes are never copied silently. Sources outside the folder stay as
    /// they were. Notes, presets and the view come along; `.moody/` (journal, lock) does not.
    /// The original is not touched.
    pub fn copy_to_sibling(&self, project: &Project) -> Result<(Store, Copied), StoreError> {
        let parent =
            self.dir().parent().ok_or_else(|| StoreError(format!("{} has no folder around it", self.dir().display())))?;
        let base = format!("{} copy", self.name());
        let mut dir = parent.join(&base);
        let mut n = 2;
        while dir.exists() {
            dir = parent.join(format!("{base} {n}"));
            n += 1;
        }
        self.copy_to(&dir, project)
    }

    /// As `copy_to_sibling`, into `dir`, which must not be there yet.
    pub fn copy_to(&self, dir: &Path, project: &Project) -> Result<(Store, Copied), StoreError> {
        if let Some(parent) = dir.parent() {
            fs::create_dir_all(parent).map_err(io(parent))?;
        }
        // Only the writer that creates the folder may fill it or remove a failed copy.
        match fs::create_dir(dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(StoreError(format!("{} is there already", dir.display())));
            }
            Err(e) => return Err(io(dir)(e)),
        }
        let result = Store::create(dir).and_then(|copy| self.fill_copy(&copy, project).map(|copied| (copy, copied)));
        if result.is_err() {
            // Nothing half-made is left where it was to go.
            let _ = fs::remove_dir_all(dir);
        }
        result
    }

    /// The folder of this project's next version, beside it: "Song" is followed by
    /// "Song 2", "Song 2" by "Song 3", skipping what is there already.
    pub fn next_version(&self) -> PathBuf {
        let name = self.name();
        let (base, n) = match name.rsplit_once(' ') {
            Some((base, n)) if !base.is_empty() && n.parse::<u32>().is_ok() => (base.to_string(), n.parse::<u32>().unwrap_or(1)),
            _ => (name.clone(), 1),
        };
        let parent = self.dir().parent().map(Path::to_path_buf).unwrap_or_default();
        (n + 1..).map(|n| parent.join(format!("{base} {n}"))).find(|dir| !dir.exists()).unwrap_or_else(|| parent.join(&name))
    }

    fn fill_copy(&self, copy: &Store, project: &Project) -> Result<Copied, StoreError> {
        let mut project = project.clone();
        let mut copied = Copied::default();
        for source in &mut project.sources {
            if Path::new(&source.path).is_absolute() {
                continue;
            }
            let (from, to) = (self.resolve(&source.path), copy.resolve(&source.path));
            if let Some(dir) = to.parent() {
                fs::create_dir_all(dir).map_err(io(dir))?;
            }
            match fs::hard_link(&from, &to) {
                Ok(()) => copied.linked += 1,
                Err(_) => {
                    source.path = from.to_string_lossy().to_string();
                    copied.referred += 1;
                }
            }
        }
        copy.save(&project)?;
        // Small files that belong to the project; a missing one is simply not there.
        let comments = self.dir().join("comments.jsonl");
        if comments.is_file() {
            fs::copy(&comments, copy.dir().join("comments.jsonl")).map_err(io(&comments))?;
        }
        let presets = self.dir().join("presets");
        if presets.is_dir() {
            copy_dir(&presets, &copy.dir().join("presets"))?;
        }
        // Frozen tracks stay frozen in the copy: their files are linked as recordings
        // are, or copied; one that is missing is made again there by freezing again.
        let frozen = project.all_tracks().into_iter().filter_map(|t| t.props.freeze.as_ref());
        for id in frozen.flat_map(|f| f.files()) {
            let name = format!("{id}.wav");
            let (from, to) = (self.freeze_dir().join(&name), copy.freeze_dir().join(&name));
            if from.is_file() {
                fs::create_dir_all(copy.freeze_dir()).map_err(io(&to))?;
                if fs::hard_link(&from, &to).is_err() {
                    fs::copy(&from, &to).map_err(io(&from))?;
                }
            }
        }
        let view = self.view_file();
        if view.is_file() {
            let to = copy.view_file();
            if let Some(dir) = to.parent() {
                fs::create_dir_all(dir).map_err(io(dir))?;
            }
            fs::copy(&view, &to).map_err(io(&view))?;
        }
        Ok(copied)
    }
}

impl Store {
    /// Moves the whole project folder to `to`, which must not be there yet, and names the
    /// document after its new folder: an idea given its place (S-11). On one disk it is a
    /// rename; across disks it is copied and the original removed once the copy is whole.
    /// The caller lets go of the lock and the journal first, and takes them again after.
    pub fn move_to(&self, to: &Path) -> Result<Store, StoreError> {
        if to.exists() {
            return Err(StoreError(format!("{} is there already", to.display())));
        }
        let document = self.document();
        fs::metadata(&document).map_err(io(&document))?;
        let next_name = named_document(to);
        let next_name = next_name.file_name().expect("the new document has a name");
        let taken = self.dir().join(next_name);
        if taken.exists() && canonical(&taken).map_err(io(&taken))? != canonical(&document).map_err(io(&document))? {
            return Err(StoreError(format!("{} is there already", taken.display())));
        }
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(io(parent))?;
        }
        if let Err(e) = fs::rename(self.dir(), to) {
            if e.kind() != std::io::ErrorKind::CrossesDevices {
                return Err(io(to)(e));
            }
            if let Err(e) = copy_dir(self.dir(), to) {
                // Nothing half-made is left; the original is whole.
                let _ = fs::remove_dir_all(to);
                return Err(e);
            }
            fs::remove_dir_all(self.dir()).map_err(io(self.dir()))?;
        }
        let store = Store { document: canonical(to).map_err(io(to))?.join(next_name) };
        let moved = store.dir().join(document.file_name().unwrap_or_default());
        if moved != store.document() {
            fs::rename(&moved, store.document()).map_err(io(&moved))?;
        }
        Ok(store)
    }
}

/// Copies the files of `from` and its folders into `to`.
fn copy_dir(from: &Path, to: &Path) -> Result<(), StoreError> {
    fs::create_dir_all(to).map_err(io(to))?;
    for entry in fs::read_dir(from).map_err(io(from))? {
        let entry = entry.map_err(io(from))?;
        let (path, target) = (entry.path(), to.join(entry.file_name()));
        if path.is_dir() { copy_dir(&path, &target)? } else { fs::copy(&path, &target).map(|_| ()).map_err(io(&path))? }
    }
    Ok(())
}

/// A folder for a new untitled project inside `ideas`, named after the current date and
/// time (R-9). Nothing is created on disk.
pub fn new_idea_dir(ideas: &Path) -> PathBuf {
    let base = format!("Idea {}", local_stamp());
    let mut dir = ideas.join(&base);
    let mut n = 2;
    while dir.exists() {
        dir = ideas.join(format!("{base} ({n})"));
        n += 1;
    }
    dir
}

/// The local date and time as `2026-11-11 14.32.05`.
fn local_stamp() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let (year, month, day, hour, minute, second) = local_time(secs);
    format!("{year:04}-{month:02}-{day:02} {hour:02}.{minute:02}.{second:02}")
}

/// The local year, month, day, hour, minute and second of `secs` since 1970.
#[cfg(unix)]
pub fn local_time(secs: i64) -> (i32, u32, u32, u32, u32, u32) {
    // SAFETY: `localtime_r` writes only into the struct it is given, which is valid for
    // the call, and reads the time through a pointer to a local.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        let time = secs as libc::time_t;
        libc::localtime_r(&time, &mut tm);
        tm
    };
    (tm.tm_year + 1900, tm.tm_mon as u32 + 1, tm.tm_mday as u32, tm.tm_hour as u32, tm.tm_min as u32, tm.tm_sec as u32)
}

/// Without a local time zone to ask for, UTC.
#[cfg(not(unix))]
pub fn local_time(secs: i64) -> (i32, u32, u32, u32, u32, u32) {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400) as u32;
    // Civil date from a day count (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = (yoe + era * 400 + if month <= 2 { 1 } else { 0 }) as i32;
    (year, month, day, rem / 3_600, rem % 3_600 / 60, rem % 60)
}
