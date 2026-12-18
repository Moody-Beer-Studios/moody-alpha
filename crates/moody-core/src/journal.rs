//! The crash journal (SPEC S-5): every change made since the document was last saved, so
//! that after a crash nothing is lost. It lives in `.moody/journal` as JSON lines. The
//! first line names the saved document the entries build on; each other line is one
//! `Change`, as primitive edits, which replay without any view state.
//!
//! Wiring: `Journal::recover` when a project opens (then save, and start anew), `append`
//! the session's `take_changes()` after every frame, `restart` after every `Store::save`.

use crate::session::Change;
use crate::store::{Store, StoreError, io};
use moody_model::{Op, Project};
use serde_json::{Value, json};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

const VERSION: u64 = 1;

pub struct Journal {
    path: PathBuf,
    file: File,
}

/// Length and FNV-1a hash of the document's bytes. Only has to tell one file from another,
/// not resist anyone, so it needs no dependency.
pub(crate) fn fingerprint(document: &Path) -> Result<(u64, String), StoreError> {
    let bytes = match fs::read(document) {
        Ok(bytes) => bytes,
        // A project that was never saved has an empty base.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(io(document)(e)),
    };
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3));
    Ok((bytes.len() as u64, format!("{hash:016x}")))
}

fn header(store: &Store) -> Result<String, StoreError> {
    let (len, hash) = fingerprint(&store.document())?;
    Ok(json!({ "journal": VERSION, "len": len, "hash": hash }).to_string())
}

impl Journal {
    fn path(store: &Store) -> PathBuf {
        store.dir().join(".moody").join("journal")
    }

    /// Starts a journal for the document as it is on disk now, replacing any old one.
    /// The header is written aside and renamed into place, so a crash leaves the old
    /// journal or the new one.
    pub fn start(store: &Store) -> Result<Journal, StoreError> {
        let path = Self::path(store);
        let dir = path.parent().expect("the journal is inside a folder");
        fs::create_dir_all(dir).map_err(io(dir))?;
        let scratch = dir.join("journal.tmp");
        let mut file = File::create(&scratch).map_err(io(&scratch))?;
        writeln!(file, "{}", header(store)?).map_err(io(&scratch))?;
        file.sync_data().map_err(io(&scratch))?;
        drop(file);
        fs::rename(&scratch, &path).map_err(io(&path))?;
        let file = OpenOptions::new().append(true).open(&path).map_err(io(&path))?;
        Ok(Journal { path, file })
    }

    /// Call after `Store::save` succeeded: what was journalled is in the document now.
    pub fn restart(&mut self, store: &Store) -> Result<(), StoreError> {
        *self = Journal::start(store)?;
        Ok(())
    }

    /// Writes the changes and forces them to disk before returning.
    pub fn append(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        if changes.is_empty() {
            return Ok(());
        }
        let mut text = String::new();
        for change in changes {
            text.push_str(&json!({ "title": change.title, "ops": change.ops }).to_string());
            text.push('\n');
        }
        self.file.write_all(text.as_bytes()).map_err(io(&self.path))?;
        self.file.sync_data().map_err(io(&self.path))
    }

    /// Applies what a crash left in the journal to `project`, which must be the document
    /// as `Store::open` read it, and returns how many changes that was. A journal that
    /// belongs to another version of the document is ignored. Reading stops at the first
    /// entry that is torn, unreadable or does not apply; the entries before it are kept.
    /// The recovered project is unsaved: save it, then start a new journal.
    pub fn recover(store: &Store, project: &mut Project) -> Result<usize, StoreError> {
        let path = Self::path(store);
        let text = match fs::read(&path) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(e) => return Err(io(&path)(e)),
        };
        let mut lines = text.lines();
        if lines.next() != Some(header(store)?.as_str()) {
            return Ok(0);
        }
        let mut applied = 0;
        for line in lines {
            let Some(ops) = parse(line) else { break };
            if !apply_all(ops, project) {
                break;
            }
            applied += 1;
        }
        Ok(applied)
    }
}

fn parse(line: &str) -> Option<Vec<Op>> {
    let entry: Value = serde_json::from_str(line).ok()?;
    serde_json::from_value(entry.get("ops")?.clone()).ok()
}

/// Applies the edits as one unit: if one fails, the ones before it are taken back.
fn apply_all(ops: Vec<Op>, project: &mut Project) -> bool {
    let mut inverses = Vec::with_capacity(ops.len());
    for op in ops {
        match op.apply(project) {
            Ok(inverse) => inverses.push(inverse),
            Err(_) => {
                for inverse in inverses.into_iter().rev() {
                    inverse.apply(project).expect("an inverse always applies to the state it was recorded on");
                }
                return false;
            }
        }
    }
    true
}
