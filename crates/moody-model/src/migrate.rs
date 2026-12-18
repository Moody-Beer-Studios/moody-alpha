//! Bringing older documents up to the current format (S-6). Each step takes the JSON of
//! one format to the next, so a document of any older format this build still reads goes
//! through every step after it. Steps work on plain JSON because the types of old formats
//! no longer exist.

use crate::{Error, FORMAT};
use serde_json::{Value, json};

/// Takes a document one format on, or says why it cannot.
type Step = fn(&mut Value) -> Result<(), String>;

/// The oldest format this build reads. Format 6 made takes lanes of ordinary items, with
/// no comp (format 5 kept a comp as ranges that name a lane; the formats before it kept
/// the timeline in a list of compositions). Nothing was released before it, so the formats
/// before it have no way in.
pub const OLDEST: u32 = 6;

/// The step from format `n` to `n + 1` is `STEPS[n - OLDEST]`.
const STEPS: &[Step] = &[];

/// Migrates `doc` to `FORMAT` in place. Returns the format it was in when that was older,
/// and refuses a format newer than this build knows or older than it reads.
pub fn migrate(doc: &mut Value) -> Result<Option<u32>, Error> {
    let format = doc.get("format").and_then(Value::as_u64).ok_or_else(|| Error::Format("it has no format version".into()))?;
    if format > FORMAT as u64 {
        return Err(Error::Format(format!(
            "it is in format {format}, made by a newer Moody; this one reads up to format {FORMAT}"
        )));
    }
    if format < OLDEST as u64 {
        return Err(Error::Format(format!(
            "it is in format {format}, from before takes were lanes without a comp; this Moody reads format {OLDEST} and later"
        )));
    }
    let from = format as u32;
    for (n, step) in STEPS.iter().enumerate().skip((from - OLDEST) as usize) {
        let (was, next) = (OLDEST as usize + n, OLDEST as usize + n + 1);
        step(doc).map_err(|e| Error::Format(format!("moving it from format {was} to {next}: {e}")))?;
        doc["format"] = json!(next);
    }
    Ok((from < FORMAT).then_some(from))
}
