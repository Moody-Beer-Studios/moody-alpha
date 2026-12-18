//! The commands that bring a REAPER user's keys over, and the report of what came.

use super::{Brought, Import, Left, SCRIPT, read, translate};
use crate::app::App;
use crate::keymap::{self, NewBind};
use moody_core::Context;
use serde_json::Value;
use std::fmt::Write as _;
use std::path::PathBuf;

/// The names the script and its file have on the Desktop.
const SCRIPT_NAME: &str = "Export keys for Moody.lua";
const DUMP_NAME: &str = "REAPER keys for Moody.txt";
/// The report, next to `keymap.toml`.
pub(crate) const REPORT: &str = "from-reaper.txt";

fn desktop() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Desktop")
}

fn given(args: &Value, name: &str) -> Option<PathBuf> {
    args[name].as_str().filter(|path| !path.trim().is_empty()).map(|path| PathBuf::from(path.trim()))
}

/// What came over, in the keymap's words, and why the rest did not.
pub(crate) struct Outcome {
    pub written: Vec<Brought>,
    /// Keys that already did in Moody what they did in REAPER.
    pub same: Vec<Brought>,
    pub left: Vec<Left>,
    pub elsewhere: usize,
}

impl App {
    /// Saves the script REAPER runs to list its keys.
    pub(crate) fn save_reaper_script(&mut self, args: &Value) {
        let folder = given(args, "folder").unwrap_or_else(desktop);
        let path = folder.join(SCRIPT_NAME);
        self.message = match std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&path, SCRIPT)) {
            Ok(()) => {
                format!("Saved {}: run it in REAPER (Actions → Show action list → New action → Load ReaScript)", path.display())
            }
            Err(e) => format!("{}: {e}", path.display()),
        };
    }

    /// Reads what REAPER's script wrote and binds the keys whose actions Moody has, in
    /// `keymap.toml`, over what the file and the built-in keys had on them. What did not
    /// come over is written to `from-reaper.txt` beside it.
    pub(crate) fn keys_from_reaper(&mut self, args: &Value) {
        let path = given(args, "path").unwrap_or_else(|| desktop().join(DUMP_NAME));
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) => return self.message = format!("{}: {e}", path.display()),
        };
        let dump = match read(&text) {
            Ok(dump) => dump,
            Err(why) => return self.message = format!("{}: {why}", path.display()),
        };
        let outcome = self.sort_out(translate(&dump));
        let binds: Vec<NewBind> =
            outcome.written.iter().map(|b| NewBind { chord: b.chord, when: b.when, action: b.action, args: &b.args }).collect();
        let heading = format!("From REAPER {} ({}): {} keys", dump.version, path.display(), binds.len());
        if let Err(why) = keymap::write_binds(&self.keymap_path, &binds, &heading) {
            return self.message = why;
        }
        self.load_keymap();
        let report = self.keymap_path.with_file_name(REPORT);
        let _ = std::fs::write(&report, report_text(&dump.version, &outcome));
        self.message = format!(
            "From REAPER: {} keys bound, {} were Moody's already; {} have no Moody action yet (see {REPORT})",
            outcome.written.len(),
            outcome.same.len(),
            outcome.left.len()
        );
        self.reaper_import = Some(outcome);
    }

    /// Splits what came over into what the keymap needs and what Moody does on those keys
    /// already; an action this window cannot run is left with why.
    fn sort_out(&self, import: Import) -> Outcome {
        let defaults = self.keymap.defaults();
        let mut outcome = Outcome { written: Vec::new(), same: Vec::new(), left: import.left, elsewhere: import.elsewhere };
        for brought in import.brought {
            if let Err(why) = self.check_bound(brought.action, &brought.args) {
                outcome.left.push(Left { keys: brought.chord.to_string(), title: brought.from.clone(), why });
                continue;
            }
            let context = brought.when.unwrap_or(Context::Timeline);
            match defaults.lookup(brought.chord, context) {
                Some(bind) if bind.action == brought.action && bind.args == brought.args => outcome.same.push(brought),
                _ => outcome.written.push(brought),
            }
        }
        outcome
    }
}

/// The report, as `from-reaper.txt` has it.
fn report_text(version: &str, outcome: &Outcome) -> String {
    let mut text = format!("Keys brought over from REAPER {version}\n\n");
    let line = |text: &mut String, b: &Brought| {
        let place = if b.when.is_some() { " (in the Editor)" } else { "" };
        let note = if b.note.is_empty() { String::new() } else { format!(" — {}", b.note) };
        let _ = writeln!(text, "  {}{place}: {} → {}{note}", b.chord, b.from, b.action);
    };
    let _ = writeln!(text, "Bound in keymap.toml ({}):", outcome.written.len());
    outcome.written.iter().for_each(|b| line(&mut text, b));
    let _ = writeln!(text, "\nThe same in Moody already ({}):", outcome.same.len());
    outcome.same.iter().for_each(|b| line(&mut text, b));
    let _ = writeln!(text, "\nNot brought over ({}):", outcome.left.len());
    for left in &outcome.left {
        let _ = writeln!(text, "  {}: {} — {}", left.keys, left.title, left.why);
    }
    if outcome.elsewhere > 0 {
        let _ = writeln!(
            text,
            "\n{} more are REAPER's event list, inline editor and media explorer's, which Moody has nothing like.",
            outcome.elsewhere
        );
    }
    text
}
