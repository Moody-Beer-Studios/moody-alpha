//! The undo history kept with the project (#history on the design page): `.moody/history`,
//! deflated JSON, written at each save and read when the project opens. It belongs to the
//! document by the document's length and hash, as the crash journal does: a document
//! changed since (on another computer, by a sync, by a crash recovered) drops it. Losing
//! the file loses the history, never the project.

use crate::journal::fingerprint;
use crate::session::Session;
use crate::store::{Store, StoreError, io};
use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use serde_json::{Value, json};
use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;

const VERSION: u64 = 1;

/// The steps undo can take back that are kept with the project, the newest; the rest are
/// forgotten when it is saved.
pub const KEPT_STEPS: usize = 2000;

fn path(store: &Store) -> PathBuf {
    store.dir().join(".moody").join("history")
}

/// Writes the session's history for the document as it is on disk now: call it after
/// `Store::save` succeeded. Written aside and renamed into place, so that a crash leaves
/// the old history or the new one.
pub fn save_history(store: &Store, session: &mut Session) -> Result<(), StoreError> {
    let path = path(store);
    let steps = kept_steps(session);
    if steps == 0 {
        // Not kept: what was kept before goes.
        return match fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io(&path)(e)),
            _ => Ok(()),
        };
    }
    let (len, hash) = fingerprint(&store.document())?;
    let mut history = session.history_json(steps);
    history["history"] = json!(VERSION);
    history["len"] = json!(len);
    history["hash"] = json!(hash);
    let dir = path.parent().expect("the history is inside a folder");
    fs::create_dir_all(dir).map_err(io(dir))?;
    let scratch = dir.join("history.tmp");
    let mut out = DeflateEncoder::new(Vec::new(), Compression::default());
    out.write_all(history.to_string().as_bytes()).map_err(io(&scratch))?;
    let bytes = out.finish().map_err(io(&scratch))?;
    fs::write(&scratch, bytes).map_err(io(&scratch))?;
    fs::rename(&scratch, &path).map_err(io(&path))
}

/// How many steps the project keeps, as its setting says (Settings › Project).
pub fn kept_steps(session: &Session) -> usize {
    session.project().props.keep_history.map_or(KEPT_STEPS, |n| n as usize)
}

/// What reading the history found.
#[derive(Debug, PartialEq)]
pub enum Kept {
    /// There was none.
    None,
    /// It was for another version of the document, and was dropped.
    Stale,
    /// This many steps were put back.
    Steps(usize),
}

/// Puts the history kept with the project back into `session`, which must hold the
/// document as `Store::open` read it, before anything is changed. A file that cannot be
/// read is an error, and the session's history stays empty.
pub fn load_history(store: &Store, session: &mut Session) -> Result<Kept, StoreError> {
    if kept_steps(session) == 0 {
        return Ok(Kept::None);
    }
    let path = path(store);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Kept::None),
        Err(e) => return Err(io(&path)(e)),
    };
    let mut text = String::new();
    DeflateDecoder::new(&bytes[..]).read_to_string(&mut text).map_err(io(&path))?;
    let bad = |why: String| StoreError(format!("{}: {why}", path.display()));
    let history: Value = serde_json::from_str(&text).map_err(|e| bad(e.to_string()))?;
    if history["history"].as_u64() != Some(VERSION) {
        return Ok(Kept::Stale);
    }
    let (len, hash) = fingerprint(&store.document())?;
    if history["len"].as_u64() != Some(len) || history["hash"].as_str() != Some(hash.as_str()) {
        return Ok(Kept::Stale);
    }
    session.restore_history(&history).map(Kept::Steps).map_err(bad)
}
