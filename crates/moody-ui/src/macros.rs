//! Macros (A-4) as the window has them: read from `macros.toml` in the config folder,
//! listed in the palette, bound to keys as `macro.<name>`, run as one undo step.
//!
//! ```toml
//! [macro.short_fades]
//! title = "Short fades on the selected items"
//! steps = [
//!   { action = "item.set_fade_in", args = { seconds = 0.005 } },
//!   { action = "item.set_fade_out", args = { seconds = 0.005 } },
//! ]
//! ```
//!
//! A step is an action of the session or another macro. The window's own commands
//! (transport, panels, settings) are not edits of the project and cannot be steps:
//! a macro is one undo step, and they have nothing to undo. Anything in the file that
//! cannot be used is reported with its line, and the rest is used.

use crate::app::App;
use crate::commands::{COMMANDS, Entry};
use crate::settings;
use moody_core::{MACRO_PREFIX, Macro, MacroStep, Macros, Session};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use toml_edit::{Document, Table};

/// What a new macros file starts with: how to write one, and two that work.
pub(crate) const HEADER: &str = "\
# Moody macros. A macro runs its steps in order as one undo step; if a step cannot run,
# none of them is kept and the status line says which step and why. Each macro is in the
# palette (cmd+K) under its title, and can be bound to a key in keymap.toml as
# action = \"macro.<name>\". The file is read again whenever it changes.
#
# [macro.<name>]                # letters, digits and _
# title = \"What it does\"        # optional: the name, with spaces for _
# steps = [
#   { action = \"item.split_at_cursor\" },              # the palette shows every action's id
#   { action = \"item.set_gain\", args = { db = -3 } },  # args as the palette asks for them
#   { action = \"macro.<other>\" },                     # another macro
# ]
#
# A step is an edit of the project. The window's own commands (play, record, panels,
# zoom, settings) cannot be steps, nor can undo and redo.

[macro.short_fades]
title = \"Short fades on the selected items\"
steps = [
  { action = \"item.set_fade_in\", args = { seconds = 0.005 } },
  { action = \"item.set_fade_out\", args = { seconds = 0.005 } },
]

[macro.muted_copy]
title = \"Keep a muted copy of the selected tracks\"
steps = [
  { action = \"track.duplicate\" },
  { action = \"track.toggle_mute\" },
]
";

/// The macros of the file and what in it could not be used.
#[derive(Default)]
pub(crate) struct MacroFile {
    pub list: Macros,
    pub problems: Vec<String>,
    /// When the file was last changed, as of the last look, and when that was.
    seen: Option<SystemTime>,
    checked: f64,
}

/// A TOML value as the JSON that actions take their arguments in.
fn to_json(value: &toml_edit::Value) -> Option<Value> {
    if let Some(table) = value.as_inline_table() {
        let fields = table.iter().map(|(name, value)| Some((name.to_string(), to_json(value)?)));
        return fields.collect::<Option<_>>().map(Value::Object);
    }
    None.or_else(|| value.as_str().map(Value::from))
        .or_else(|| value.as_integer().map(Value::from))
        .or_else(|| value.as_float().map(Value::from))
        .or_else(|| value.as_bool().map(Value::from))
}

/// The line of byte `at` of `text`, counted from 1.
fn line(text: &str, at: Option<std::ops::Range<usize>>) -> usize {
    at.map_or(1, |span| text[..span.start.min(text.len())].matches('\n').count() + 1)
}

/// `short_fades` as a title: "Short fades".
fn title_of(name: &str) -> String {
    let words = name.replace('_', " ");
    let mut letters = words.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// Whether `id` is one of the window's own commands rather than an action of the session.
fn is_command(id: &str) -> bool {
    COMMANDS.iter().any(|c| c.id == id) || settings::by_id(id).is_some()
}

/// One `{ action = …, args = … }` of a macro's steps.
fn read_step(value: &toml_edit::Value) -> Result<MacroStep, String> {
    let table = value.as_inline_table().ok_or("a step is written { action = \"…\", args = { … } }")?;
    if let Some((unknown, _)) = table.iter().find(|(name, _)| !["action", "args"].contains(name)) {
        return Err(format!("\"{unknown}\" is not part of a step (action, args)"));
    }
    let action = table.get("action").ok_or("there is no action")?.as_str().ok_or("action must be text")?;
    if is_command(action) {
        return Err(format!(
            "\"{action}\" is a command of the window, not an edit of the project; a macro holds edits only, so that it is one undo step"
        ));
    }
    let args = match table.get("args") {
        Some(args) => to_json(args).filter(Value::is_object).ok_or("args must be a table of numbers, texts and true or false")?,
        None => Value::Null,
    };
    Ok(MacroStep { action: action.to_string(), args })
}

/// One `[macro.<name>]`.
fn read_macro(name: &str, table: &Table, text: &str, here: usize) -> Result<Macro, (usize, String)> {
    if let Some((unknown, item)) = table.iter().find(|(name, _)| !["title", "steps"].contains(name)) {
        return Err((line(text, item.span()), format!("\"{unknown}\" is not part of a macro (title, steps)")));
    }
    if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return Err((here, "a macro's name is letters, digits and _".into()));
    }
    let title = match table.get("title") {
        Some(title) => title.as_str().ok_or((here, "title must be text".to_string()))?.trim().to_string(),
        None => title_of(name),
    };
    let steps = table.get("steps").ok_or((here, "there are no steps".to_string()))?;
    let steps =
        steps.as_array().ok_or((line(text, steps.span()), "steps are written steps = [ { action = \"…\" }, … ]".into()))?;
    if steps.is_empty() {
        return Err((here, "there are no steps".into()));
    }
    let steps = steps
        .iter()
        .enumerate()
        .map(|(n, value)| read_step(value).map_err(|why| (line(text, value.span()), format!("step {}: {why}", n + 1))));
    Ok(Macro { id: format!("{MACRO_PREFIX}{name}"), title, steps: steps.collect::<Result<_, _>>()? })
}

/// The macros of the file at `path`, checked against the actions of `session`, and what
/// could not be used, each with its line. A macro with a problem is left out whole: run
/// in part it would do something else.
pub(crate) fn load(path: &Path, session: &Session) -> (Macros, Vec<String>) {
    let mut problems = Vec::new();
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Macros::default(), problems),
        Err(e) => return (Macros::default(), vec![e.to_string()]),
    };
    let doc = match Document::parse(text.as_str()) {
        Ok(doc) => doc,
        Err(e) => return (Macros::default(), vec![format!("line {}: {}", line(&text, e.span()), e.message())]),
    };
    let root = doc.as_item().as_table().expect("a document is a table");
    let mut macros = Vec::new();
    let mut lines = Vec::new();
    for (name, item) in root.iter() {
        let Some(table) = item.as_table().filter(|_| name == "macro") else {
            let at = root.get_key_value(name).and_then(|(key, _)| key.span());
            problems
                .push(format!("line {}: \"{name}\" is not understood: macros are written as [macro.<name>]", line(&text, at)));
            continue;
        };
        for (name, item) in table.iter() {
            let at = line(&text, table.get_key_value(name).and_then(|(key, _)| key.span()));
            let read = item.as_table().ok_or((at, "a macro is a table: [macro.<name>]".to_string()));
            match read.and_then(|t| read_macro(name, t, &text, at)) {
                Ok(m) => {
                    lines.push((m.id.clone(), at));
                    macros.push(m);
                }
                Err((at, why)) => problems.push(format!("line {at}: macro.{name}: {why}")),
            }
        }
    }
    // What the steps name, and macros that call each other, can only be checked once all
    // are read.
    let mut macros = Macros::new(macros);
    let broken: Vec<(String, String)> =
        macros.iter().filter_map(|m| macros.expand(session, &m.id).err().map(|e| (m.id.clone(), e.to_string()))).collect();
    for (id, why) in &broken {
        let at = lines.iter().find(|(m, _)| m == id).map_or(1, |(_, at)| *at);
        problems.push(format!("line {at}: {id}: {why}"));
    }
    macros.retain(|m| broken.iter().all(|(id, _)| *id != m.id));
    problems.sort_by_key(|p| p.trim_start_matches("line ").split(':').next().and_then(|n| n.parse::<usize>().ok()));
    (macros, problems)
}

impl App {
    pub(crate) fn macros_path(&self) -> PathBuf {
        self.config_dir().join("macros.toml")
    }

    /// Reads the macros file, again or for the first time. The keymap is read after it,
    /// since a key may be bound to a macro.
    pub(crate) fn load_macros(&mut self) {
        let path = self.macros_path();
        self.macros.seen = std::fs::metadata(&path).and_then(|file| file.modified()).ok();
        (self.macros.list, self.macros.problems) = load(&path, &self.session);
    }

    /// The macros file is applied as soon as it is saved, as the keymap is.
    pub(crate) fn watch_macros(&mut self, now: f64) {
        if (now - self.macros.checked).abs() >= 0.5 {
            self.macros.checked = now;
            if std::fs::metadata(self.macros_path()).and_then(|file| file.modified()).ok() != self.macros.seen {
                self.load_macros();
                self.load_keymap();
            }
        }
    }

    /// Runs a macro: every step, or none and a message that says why.
    pub(crate) fn run_macro(&mut self, id: &str) {
        let before = self.cursor();
        self.store_plugin_states();
        let Some(title) = self.macros.list.get(id).map(|m| m.title.clone()) else {
            return self.message = format!("there is no macro \"{id}\"");
        };
        let result = self.macros.list.expand(&self.session, id).map_err(|e| moody_core::Error::Refused(format!("{title}: {e}")));
        let result = result.and_then(|mut plan| {
            for step in &mut plan {
                step.args = self.with_settings(&step.action, std::mem::take(&mut step.args));
            }
            self.session.run_plan(&title, &plan)
        });
        self.settle(result, before);
    }

    /// A line of the palette for each macro.
    pub(crate) fn macro_entries(&self) -> Vec<Entry> {
        let keep = crate::plugins::keep;
        let entries = self.macros.list.iter().map(|m| Entry {
            id: keep(m.id.clone()),
            title: keep(m.title.clone()),
            also: "macro",
            params: &[],
            enabled: self.macros.list.enabled(&self.session, &m.id),
            via: None,
        });
        entries.collect()
    }

    pub(crate) fn open_macros_file(&mut self) {
        let path = self.macros_path();
        self.open_text_file(path, HEADER, "macros");
    }

    /// What in the macros file could not be used.
    pub fn macro_problems(&self) -> &[String] {
        &self.macros.problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_examples_a_new_file_starts_with_load_and_run() {
        let dir = std::env::temp_dir().join(format!("moody-macros-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("macros.toml");
        std::fs::write(&path, HEADER).unwrap();
        let session = Session::new(moody_model::Project::new());
        let (macros, problems) = load(&path, &session);
        assert_eq!(problems, Vec::<String>::new());
        let ids: Vec<&str> = macros.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["macro.short_fades", "macro.muted_copy"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_name_becomes_a_title() {
        assert_eq!(title_of("short_fades"), "Short fades");
        assert_eq!(title_of("x"), "X");
    }
}
