//! Key bindings (A-3). The built-in bindings can be added to and replaced from a text
//! file, `keymap.toml`:
//!
//! ```toml
//! [[bind]]
//! key = "cmd+shift+d"
//! action = "item.duplicate"
//! ```
//!
//! Keys are matched by where they are on the keyboard, named as on a US layout, so that
//! a modifier never changes which binding a key belongs to (`[` stays `[` with ⇧ held).
//! Anything in the file that cannot be used is reported, never passed over.

use eframe::egui::{Key, Modifiers};
use moody_core::Context;
use serde_json::{Value, json};
use std::fmt;
use std::path::Path;
use toml_edit::{DocumentMut, Item, Table};

/// What a new keymap file starts with.
pub(crate) const HEADER: &str = "\
# Moody key bindings. These are added to the built-in ones. A key bound here replaces
# its built-in binding, and action = \"none\" turns a key off. The file is read again
# whenever it changes.
#
# [[bind]]
# key = \"cmd+shift+d\"         # cmd, ctrl, alt, shift + a key, named as on a US keyboard
# action = \"item.duplicate\"   # the palette (cmd+K) shows every action's id
# args = { }                  # optional
# when = \"timeline\"           # optional
";

/// What the Control key of a Mac is in a built-in binding. Elsewhere Ctrl is the command
/// key, where ⌃T and ⌘T would be one key, so what a Mac has on ⌃ is on Alt+Shift, which no
/// other built-in binding of those keys holds. Not Ctrl+Alt: that opens a terminal on
/// Ubuntu (Ctrl+Alt+T), and on Windows it is AltGr, which types characters.
pub(crate) const CONTROL: &str = if cfg!(target_os = "macos") { "ctrl" } else { "alt+shift" };

/// A key with the modifiers held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Chord {
    /// ⌘ on a Mac, Ctrl elsewhere.
    pub cmd: bool,
    /// The Control key of a Mac. Elsewhere Ctrl is `cmd`.
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: Key,
}

/// The key a binding is looked up under. Events carry the physical key; where one does
/// not, what ⇧ made of the key is undone.
pub(crate) fn base(key: Key) -> Key {
    match key {
        Key::OpenCurlyBracket => Key::OpenBracket,
        Key::CloseCurlyBracket => Key::CloseBracket,
        Key::Plus => Key::Equals,
        Key::Colon => Key::Semicolon,
        Key::Pipe => Key::Backslash,
        Key::Questionmark => Key::Slash,
        Key::Exclamationmark => Key::Num1,
        key => key,
    }
}

/// Shift, Control and the like, which arrive as keys of their own.
pub(crate) fn is_modifier(key: Key) -> bool {
    ["Shift", "Control", "Alt", "Super"].iter().any(|m| key.name().starts_with(m))
}

impl Chord {
    pub fn of(modifiers: Modifiers, key: Key) -> Self {
        Self {
            cmd: modifiers.command,
            // Where Ctrl is the command key, it is not a second modifier.
            ctrl: modifiers.ctrl && modifiers.mac_cmd == modifiers.command,
            alt: modifiers.alt,
            shift: modifiers.shift,
            key: base(key),
        }
    }

    /// Reads `"cmd+shift+l"`.
    pub fn parse(spec: &str) -> Result<Self, String> {
        let mut chord = Self { cmd: false, ctrl: false, alt: false, shift: false, key: Key::Space };
        let mut parts: Vec<&str> = spec.split('+').map(str::trim).collect();
        let name = parts.pop().filter(|name| !name.is_empty()).ok_or("no key is named (write = for the + key)")?;
        for part in parts {
            match part.to_lowercase().as_str() {
                "cmd" | "command" => chord.cmd = true,
                "ctrl" | "control" if cfg!(target_os = "macos") => chord.ctrl = true,
                "ctrl" | "control" => chord.cmd = true,
                "alt" | "option" | "opt" => chord.alt = true,
                "shift" => chord.shift = true,
                other => return Err(format!("\"{other}\" is not a modifier (cmd, ctrl, alt, shift)")),
            }
        }
        let named = |key: &&Key| key.name().eq_ignore_ascii_case(name) || key.symbol_or_name().eq_ignore_ascii_case(name);
        let key = Key::from_name(name).or_else(|| Key::ALL.iter().find(named).copied());
        chord.key = base(key.ok_or_else(|| format!("there is no key \"{name}\""))?);
        if chord.key == Key::Escape {
            return Err("Escape always cancels and cannot be bound".into());
        }
        if is_modifier(chord.key) {
            return Err(format!("\"{name}\" is a modifier, not a key"));
        }
        Ok(chord)
    }

    /// As written in the keymap file.
    pub fn spec(&self) -> String {
        let symbol = self.key.symbol_or_name();
        let key = if symbol.is_ascii() { symbol } else { self.key.name() }.to_lowercase();
        let held = [(self.cmd, "cmd+"), (self.ctrl, "ctrl+"), (self.alt, "alt+"), (self.shift, "shift+")];
        held.iter().filter(|(on, _)| *on).map(|(_, name)| *name).collect::<String>() + &key
    }
}

/// As shown to the user: `⇧⌘L` and `⌥⏵` on a Mac, `Ctrl+Shift+L` and `Alt+Right` elsewhere,
/// where the arrows are named as is usual there, and as fonts without ⏴⏵⏶⏷ can draw.
impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let held = if cfg!(target_os = "macos") {
            [(self.ctrl, "⌃"), (self.alt, "⌥"), (self.shift, "⇧"), (self.cmd, "⌘")]
        } else {
            [(self.cmd, "Ctrl+"), (self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")]
        };
        for (_, name) in held.iter().filter(|(on, _)| *on) {
            f.write_str(name)?;
        }
        let key = match self.key {
            _ if cfg!(target_os = "macos") => self.key.symbol_or_name(),
            Key::ArrowLeft => "Left",
            Key::ArrowRight => "Right",
            Key::ArrowUp => "Up",
            Key::ArrowDown => "Down",
            key => key.symbol_or_name(),
        };
        f.write_str(key)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Bind {
    pub chord: Chord,
    /// The context the binding is limited to; None is everywhere.
    pub when: Option<Context>,
    pub action: String,
    pub args: Value,
}

pub(crate) struct Keymap {
    /// From the file. These are looked at before the built-in ones.
    user: Vec<Bind>,
    builtin: Vec<Bind>,
    /// What in the file could not be used, and why.
    pub problems: Vec<String>,
}

/// Turns a key off in the file.
const NONE: &str = "none";

/// A built-in binding as written for a Mac, with its ⌃ where it is on this system
/// (`CONTROL`).
fn on_this_system(spec: &str) -> String {
    spec.split('+').map(|part| if part == "ctrl" { CONTROL } else { part }).collect::<Vec<_>>().join("+")
}

fn builtin() -> Vec<Bind> {
    written()
        .into_iter()
        .map(|key| Bind {
            chord: Chord::parse(&on_this_system(&key.spec)).expect("the built-in keys are well formed"),
            when: key.editor.then_some(Context::MidiEditor),
            action: key.action,
            args: key.args,
        })
        .collect()
}

/// A built-in key as it is written here, the Mac's way (`cmd+shift+s`, `ctrl` for ⌃), for
/// the site's page of keys (`tests/it/site.rs`), which shows it the Mac's way and the others'.
#[derive(Clone, Debug)]
pub struct WrittenKey {
    pub spec: String,
    /// Only while the Editor has the keys.
    pub editor: bool,
    pub action: String,
    pub args: Value,
}

/// Every built-in key, in the order written.
pub fn written() -> Vec<WrittenKey> {
    let mut binds: Vec<(String, String, Value)> = Vec::new();
    let fixed = [
        ("space", "transport.toggle_play", Value::Null),
        ("enter", "transport.stop_and_return", Value::Null),
        ("r", "transport.toggle_record", Value::Null),
        ("shift+r", "transport.capture", Value::Null),
        ("l", "transport.toggle_loop", Value::Null),
        ("cmd+s", "project.save", Value::Null),
        ("cmd+shift+s", "project.save_as", Value::Null),
        ("cmd+alt+s", "project.save_version", Value::Null),
        ("cmd+n", "project.new", Value::Null),
        ("cmd+o", "project.open", Value::Null),
        ("cmd+shift+o", "project.open_recent", Value::Null),
        ("cmd+k", "palette.open", Value::Null),
        ("cmd+,", "settings.open", Value::Null),
        ("cmd+shift+l", "audio.measure_latency", Value::Null),
        ("cmd+z", "edit.undo", Value::Null),
        ("cmd+shift+z", "edit.redo", Value::Null),
        ("cmd+alt+z", crate::historywindow::TOGGLE, Value::Null),
        ("cmd+d", "item.duplicate", Value::Null),
        ("cmd+x", "range.cut", Value::Null),
        ("cmd+c", "range.copy", Value::Null),
        ("cmd+v", "range.paste", Value::Null),
        ("shift+backspace", "range.delete_time", Value::Null),
        ("cmd+shift+e", "range.insert_silence", Value::Null),
        ("cmd+alt+d", "range.duplicate", Value::Null),
        ("cmd+shift+d", "track.duplicate_empty", Value::Null),
        ("cmd+a", "select.all_items", Value::Null),
        ("cmd+t", "track.add", Value::Null),
        ("alt+up", "track.select_previous", Value::Null),
        ("alt+down", "track.select_next", Value::Null),
        ("cmd+i", crate::properties::PROPERTIES, Value::Null),
        ("i", crate::inspector::COMMAND, Value::Null),
        ("cmd+1", "view.toggle_mixer", Value::Null),
        ("cmd+2", "view.toggle_editor", Value::Null),
        // The system's own key for it on macOS; F11 where that is the custom.
        (if cfg!(target_os = "macos") { "cmd+ctrl+f" } else { "f11" }, "view.toggle_full_screen", Value::Null),
        ("cmd+3", "render.panel", Value::Null),
        ("cmd+4", "arrangement.panel", Value::Null),
        ("cmd+5", crate::commentlist::WINDOW, Value::Null),
        // The take lanes and folders of what is selected; ⇧ every track's lanes.
        ("t", "track.toggle_open", Value::Null),
        ("shift+t", "lanes.toggle_all", Value::Null),
        ("a", "automation.toggle", Value::Null),
        ("s", "item.split_at_cursor", Value::Null),
        ("alt+s", "item.split_at_cursor", json!({ "exact": true })),
        ("shift+s", "item.split_at_range", Value::Null),
        ("shift+w", "item.add_warp_marker", Value::Null),
        ("g", "item.glue", Value::Null),
        ("shift+f", "item.flatten", Value::Null),
        ("m", "item.toggle_mute", Value::Null),
        ("v", crate::mixer::TOGGLE_WINDOWS, Value::Null),
        ("c", "click.toggle", Value::Null),
        ("backspace", "item.delete", Value::Null),
        ("delete", "item.delete", Value::Null),
        ("[", "cursor.move_by_bars", json!({ "bars": -1 })),
        ("]", "cursor.move_by_bars", json!({ "bars": 1 })),
        ("shift+[", "cursor.move_by_bars", json!({ "bars": -4 })),
        ("shift+]", "cursor.move_by_bars", json!({ "bars": 4 })),
        ("alt+[", "cursor.previous_section", Value::Null),
        ("alt+]", "cursor.next_section", Value::Null),
        ("alt+m", "marker.add", Value::Null),
        ("alt+c", "comment.add", Value::Null),
        // Moving about, as REAPER's keys do it (the design page's `reaper-missing`).
        ("home", "cursor.set", json!({ "seconds": 0 })),
        ("end", "cursor.to_end", Value::Null),
        // With an item or automation point selected, the arrows go to the one beside;
        // with none, ← and → step the playhead (REAPER's arrows).
        ("left", crate::commands::SELECT_STEP, json!({ "to": "left" })),
        ("right", crate::commands::SELECT_STEP, json!({ "to": "right" })),
        ("up", crate::commands::SELECT_STEP, json!({ "to": "up" })),
        ("down", crate::commands::SELECT_STEP, json!({ "to": "down" })),
        ("shift+up", crate::commands::SELECT_STEP, json!({ "to": "up", "add": true })),
        ("shift+down", crate::commands::SELECT_STEP, json!({ "to": "down", "add": true })),
        ("alt+left", crate::commands::STEP, json!({ "steps": -1, "by": "pixel" })),
        ("alt+right", crate::commands::STEP, json!({ "steps": 1, "by": "pixel" })),
        ("shift+left", crate::commands::SELECT_STEP, json!({ "to": "left", "add": true })),
        ("shift+right", crate::commands::SELECT_STEP, json!({ "to": "right", "add": true })),
        ("alt+,", "cursor.previous_edge", Value::Null),
        ("alt+.", "cursor.next_edge", Value::Null),
        ("'", crate::commands::TO_CURSOR, Value::Null),
        ("alt+i", "range.start_here", Value::Null),
        ("alt+o", "range.end_here", Value::Null),
        ("shift+,", "range.shift", json!({ "lengths": -1 })),
        ("shift+.", "range.shift", json!({ "lengths": 1 })),
        ("alt+shift+up", "track.select_previous", json!({ "add": true })),
        ("alt+shift+down", "track.select_next", json!({ "add": true })),
        ("tab", "cursor.next_transient", Value::Null),
        ("shift+tab", "cursor.previous_transient", Value::Null),
        ("alt+t", "transients.toggle", Value::Null),
        ("n", "snap.toggle", Value::Null),
        ("alt+r", "item.toggle_reverse", Value::Null),
        ("cmd+[", "cursor.glide", json!({ "speed": -0.3 })),
        ("cmd+]", "cursor.glide", json!({ "speed": 0.3 })),
        ("cmd+shift+[", "cursor.glide", json!({ "speed": -0.9 })),
        ("cmd+shift+]", "cursor.glide", json!({ "speed": 0.9 })),
        ("cmd+=", "view.zoom_in", Value::Null),
        ("cmd+shift+=", "view.zoom_in", Value::Null),
        ("cmd+-", "view.zoom_out", Value::Null),
        ("cmd+alt+=", "view.zoom_tracks_in", Value::Null),
        ("cmd+alt+-", "view.zoom_tracks_out", Value::Null),
        ("cmd+0", crate::commands::ZOOM_TO, json!({ "to": "song" })),
        ("cmd+shift+0", crate::commands::ZOOM_TO, json!({ "to": "selection" })),
        ("cmd+alt+0", crate::commands::TRACK_HEIGHTS, json!({ "to": "focus" })),
        ("cmd+j", "cursor.to_bar", Value::Null),
        ("ctrl+h", "track.hide", Value::Null),
        ("ctrl+t", crate::tracklist::COMMAND, Value::Null),
        ("ctrl+g", crate::lanes::TOGGLE_ALL, Value::Null),
        ("ctrl+0", "track.show_all", Value::Null),
        ("cmd+alt+v", "set.save", Value::Null),
        ("cmd+g", "group.toggle", Value::Null),
        ("cmd+shift+g", "group.toggle_suspended", Value::Null),
    ];
    binds.extend(fixed.into_iter().map(|(key, action, args)| (key.to_string(), action.to_string(), args)));
    // A section by its place in the song, once the one playing ends.
    let queued = (1..=9).map(|n| (format!("alt+{n}"), crate::commands::QUEUE.to_string(), json!({ "n": n })));
    binds.extend(queued);
    // The visibility sets by their place (T-8).
    let sets = (1..=9).map(|n| (format!("ctrl+{n}"), "set.recall".to_string(), json!({ "set": n.to_string() })));
    binds.extend(sets);
    let mut binds: Vec<WrittenKey> =
        binds.into_iter().map(|(spec, action, args)| WrittenKey { spec, editor: false, action, args }).collect();
    // In the editor, the keys that edit notes rather than items (DESIGN §10).
    let editor = [
        ("backspace", "note.delete", Value::Null),
        ("delete", "note.delete", Value::Null),
        ("up", "note.move", json!({ "pitch": 1 })),
        ("down", "note.move", json!({ "pitch": -1 })),
        ("shift+up", "note.move", json!({ "pitch": 12 })),
        ("shift+down", "note.move", json!({ "pitch": -12 })),
        ("alt+up", "note.adjust_velocity", json!({ "by": 1 })),
        ("alt+down", "note.adjust_velocity", json!({ "by": -1 })),
        ("alt+shift+up", "note.adjust_velocity", json!({ "by": 10 })),
        ("alt+shift+down", "note.adjust_velocity", json!({ "by": -10 })),
        ("left", "editor.nudge", json!({ "steps": -1 })),
        ("right", "editor.nudge", json!({ "steps": 1 })),
        ("shift+left", "editor.nudge", json!({ "bars": -1 })),
        ("shift+right", "editor.nudge", json!({ "bars": 1 })),
        ("cmd+left", "editor.nudge", json!({ "fine": -1 })),
        ("cmd+right", "editor.nudge", json!({ "fine": 1 })),
        ("alt+left", "editor.select_previous", Value::Null),
        ("alt+right", "editor.select_next", Value::Null),
        ("cmd+a", "editor.select_all", Value::Null),
        ("q", "editor.quantize", Value::Null),
        // The Pitch view's Vibrato and Ends; elsewhere these keys are the timeline's.
        ("v", "editor.vibrato", Value::Null),
        ("e", "editor.ends", Value::Null),
        // These are the notes' while notes are selected (a paste: while notes were copied
        // last), else the timeline's as everywhere: `App::editor_takes`.
        ("cmd+x", "note.cut", Value::Null),
        ("cmd+c", "note.copy", Value::Null),
        ("cmd+v", "note.paste", Value::Null),
        ("cmd+d", "note.duplicate", Value::Null),
        ("s", "note.split", Value::Null),
        ("g", "note.glue", Value::Null),
        ("m", "note.toggle_mute", Value::Null),
        // Of the item it shows; with none they are the timeline's.
        ("i", crate::editor::INSERT_NOTE, Value::Null),
        ("cmd+shift+i", crate::editor::INVERT, Value::Null),
        ("home", crate::editor::TO_ITEM, Value::Null),
        ("end", crate::editor::TO_ITEM, json!({ "end": true })),
        ("pageup", crate::editor::ZOOM_PITCH, json!({ "by": 1 })),
        ("pagedown", crate::editor::ZOOM_PITCH, json!({ "by": -1 })),
        ("alt+n", crate::editor::NEXT_ITEM, Value::Null),
        ("alt+shift+n", crate::editor::PREVIOUS_ITEM, Value::Null),
    ];
    binds.extend(editor.into_iter().map(|(spec, action, args)| WrittenKey {
        spec: spec.to_string(),
        editor: true,
        action: action.to_string(),
        args,
    }));
    binds
}

/// A TOML value as the JSON that actions take their arguments in.
fn to_json(item: &Item) -> Option<Value> {
    if let Some(table) = item.as_table_like() {
        return table
            .iter()
            .map(|(name, item)| Some((name.to_string(), to_json(item)?)))
            .collect::<Option<_>>()
            .map(Value::Object);
    }
    let value = item.as_value()?;
    None.or_else(|| value.as_str().map(Value::from))
        .or_else(|| value.as_integer().map(Value::from))
        .or_else(|| value.as_float().map(Value::from))
        .or_else(|| value.as_bool().map(Value::from))
}

fn when(name: &str) -> Result<Option<Context>, String> {
    match name {
        "global" => Ok(None),
        "timeline" => Ok(Some(Context::Timeline)),
        "editor" | "midi_editor" => Ok(Some(Context::MidiEditor)),
        other => Err(format!("there is no context \"{other}\" (global, timeline, editor)")),
    }
}

/// One `[[bind]]` of the file.
fn read_bind(table: &Table, check: &dyn Fn(&str, &Value) -> Result<(), String>) -> Result<Bind, String> {
    if let Some((unknown, _)) = table.iter().find(|(name, _)| !["key", "action", "args", "when"].contains(name)) {
        return Err(format!("\"{unknown}\" is not part of a binding (key, action, args, when)"));
    }
    let text = |name: &str| match table.get(name) {
        Some(item) => item.as_str().map(Some).ok_or(format!("{name} must be text")),
        None => Ok(None),
    };
    let chord = Chord::parse(text("key")?.ok_or("there is no key")?)?;
    let action = text("action")?.ok_or("there is no action")?.to_string();
    let args = match table.get("args") {
        Some(item) => to_json(item).filter(Value::is_object).ok_or("args must be a table of numbers, texts and true or false")?,
        None => Value::Null,
    };
    let when = text("when")?.map(when).transpose()?.flatten();
    if action != NONE {
        check(&action, &args)?;
    }
    Ok(Bind { chord, when, action, args })
}

impl Keymap {
    /// The built-in bindings alone.
    pub fn builtin() -> Self {
        Self { user: Vec::new(), builtin: builtin(), problems: Vec::new() }
    }

    /// The built-in bindings with those of the file at `path` over them. `check` says
    /// whether an action exists and takes the arguments given.
    pub fn load(path: &Path, check: &dyn Fn(&str, &Value) -> Result<(), String>) -> Self {
        let mut keymap = Self::builtin();
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return keymap,
            Err(e) => {
                keymap.problems.push(e.to_string());
                return keymap;
            }
        };
        let doc = match text.parse::<DocumentMut>() {
            Ok(doc) => doc,
            Err(e) => {
                let line = e.span().map_or(1, |span| text[..span.start.min(text.len())].lines().count().max(1));
                keymap.problems.push(format!("line {line}: {}", e.message()));
                return keymap;
            }
        };
        for (name, item) in doc.iter() {
            let Some(tables) = item.as_array_of_tables().filter(|_| name == "bind") else {
                keymap.problems.push(format!("\"{name}\" is not understood: bindings are written as [[bind]]"));
                continue;
            };
            for (n, table) in tables.iter().enumerate() {
                // The tools are gone (design page `#tools`): a key bound to one is let go.
                if table.get("action").and_then(Item::as_str).is_some_and(|a| a.starts_with("tool.")) {
                    continue;
                }
                let key = table.get("key").and_then(Item::as_str).unwrap_or("no key");
                match read_bind(table, check) {
                    Ok(bind) => match keymap.user.iter().find(|b| b.chord == bind.chord && b.when == bind.when) {
                        Some(first) => keymap.problems.push(format!(
                            "bind {} ({key}): the key is bound twice; it stays {}",
                            n + 1,
                            first.action
                        )),
                        None => keymap.user.push(bind),
                    },
                    Err(why) => keymap.problems.push(format!("bind {} ({key}): {why}", n + 1)),
                }
            }
        }
        keymap
    }

    /// What `chord` does in `context`. A binding for the context wins over one for
    /// everywhere, and the file wins over the built-in bindings.
    pub fn lookup(&self, chord: Chord, context: Context) -> Option<&Bind> {
        let found = [&self.user, &self.builtin].into_iter().find_map(|binds| {
            let of = |when: Option<Context>| binds.iter().find(|b| b.chord == chord && b.when == when);
            of(Some(context)).or_else(|| of(None))
        });
        found.filter(|bind| bind.action != NONE)
    }

    /// The key that runs `action` with exactly `args`, if one does.
    pub fn key_with(&self, action: &str, args: &Value, context: Context) -> Option<Chord> {
        let mut binds = self.user.iter().chain(&self.builtin).filter(|b| b.action == action && b.args == *args);
        binds.find(|b| self.lookup(b.chord, context).is_some_and(|found| std::ptr::eq(found, *b))).map(|b| b.chord)
    }

    /// The binding that runs `action` with no arguments in `context`, if one does.
    fn bind_for(&self, action: &str, context: Context) -> Option<&Bind> {
        let mut binds = self.user.iter().chain(&self.builtin).filter(|b| b.action == action && plain(&b.args));
        binds.find(|b| self.lookup(b.chord, context).is_some_and(|found| std::ptr::eq(found, *b)))
    }

    /// The key that runs `action` with no arguments, if one does.
    pub fn key_for(&self, action: &str, context: Context) -> Option<Chord> {
        self.bind_for(action, context).map(|b| b.chord)
    }

    /// The key to show for `action`: the timeline's, else the one it has only in the
    /// editor, with the context it is limited to.
    pub fn shown(&self, action: &str) -> Option<(Chord, Option<Context>)> {
        let bind = self.bind_for(action, Context::Timeline).or_else(|| self.bind_for(action, Context::MidiEditor))?;
        Some((bind.chord, bind.when))
    }

    /// This keymap without the file: what "default" means for a key.
    pub fn defaults(&self) -> Keymap {
        Keymap { user: Vec::new(), builtin: self.builtin.clone(), problems: Vec::new() }
    }

    /// The keys `action` has without the file, with no arguments.
    pub fn default_keys(&self, action: &str) -> Vec<(Chord, Option<Context>)> {
        self.builtin.iter().filter(|b| b.action == action && plain(&b.args)).map(|b| (b.chord, b.when)).collect()
    }

    /// Whether the file binds `chord` in `when`.
    pub fn in_file(&self, chord: Chord, when: Option<Context>) -> bool {
        self.user.iter().any(|b| b.chord == chord && b.when == when)
    }
}

/// Whether a binding gives its action no arguments.
fn plain(args: &Value) -> bool {
    args.as_object().is_none_or(|args| args.is_empty())
}

/// The key and context of a `[[bind]]` of the file, when they can be read.
fn place(table: &Table) -> Option<(Chord, Option<Context>)> {
    let chord = Chord::parse(table.get("key").and_then(Item::as_str)?).ok()?;
    let context = match table.get("when").and_then(Item::as_str) {
        Some(name) => when(name).ok()?,
        None => None,
    };
    Some((chord, context))
}

/// Takes the bindings that `drop` names out of the file at `path` and adds `add` at its
/// end. The rest of the file, comments included, is kept.
fn rewrite(path: &Path, drop: &dyn Fn(&Table) -> bool, add: Option<String>) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => HEADER.to_string(),
        Err(e) => return Err(fail(e)),
    };
    let mut doc =
        text.parse::<DocumentMut>().map_err(|e| format!("the keymap file has an error to fix first: {}", e.message()))?;
    if let Some(tables) = doc.get_mut("bind").and_then(Item::as_array_of_tables_mut)
        && tables.iter().any(drop)
    {
        tables.retain(|table| !drop(table));
        text = doc.to_string();
    }
    if let Some(add) = add {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text += &add;
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    std::fs::write(path, text).map_err(fail)
}

/// Binds `chord` to `action` in the file at `path`, in place of what the file had on
/// that key. The rest of the file, comments included, is kept.
pub(crate) fn write_bind(path: &Path, chord: Chord, action: &str) -> Result<(), String> {
    let same = |table: &Table| place(table) == Some((chord, None));
    rewrite(path, &same, Some(format!("\n[[bind]]\nkey = {:?}\naction = {action:?}\n", chord.spec())))
}

/// A binding to write: its key, context, action and arguments.
pub(crate) struct NewBind<'a> {
    pub chord: Chord,
    pub when: Option<Context>,
    pub action: &'a str,
    pub args: &'a Value,
}

/// The `when` line of a context, as the file has it.
fn when_line(context: Option<Context>) -> &'static str {
    match context {
        Some(Context::MidiEditor) => "when = \"editor\"\n",
        Some(_) => "when = \"timeline\"\n",
        None => "",
    }
}

/// Arguments as a TOML inline table: `{ bars = 1 }`.
fn inline(args: &Value) -> Option<String> {
    let args = args.as_object().filter(|args| !args.is_empty())?;
    let pairs: Vec<String> = args.iter().map(|(name, value)| format!("{name} = {value}")).collect();
    Some(format!("{{ {} }}", pairs.join(", ")))
}

/// Binds every one of `binds` in the file at `path`, in place of what the file had on
/// those keys, under the comment `heading`. The rest of the file, comments included, is
/// kept.
pub(crate) fn write_binds(path: &Path, binds: &[NewBind], heading: &str) -> Result<(), String> {
    let places: Vec<(Chord, Option<Context>)> = binds.iter().map(|b| (b.chord, b.when)).collect();
    let taken = |table: &Table| place(table).is_some_and(|place| places.contains(&place));
    let mut add = format!("\n# {heading}\n");
    for bind in binds {
        add += &format!("[[bind]]\nkey = {:?}\n{}action = {:?}\n", bind.chord.spec(), when_line(bind.when), bind.action);
        if let Some(args) = inline(bind.args) {
            add += &format!("args = {args}\n");
        }
    }
    rewrite(path, &taken, Some(add))
}

/// Takes `chord` in `context` out of the file at `path`. With `off`, a built-in binding
/// is left on the key, and a line that turns it off is written in its place.
pub(crate) fn remove_bind(path: &Path, chord: Chord, context: Option<Context>, off: bool) -> Result<(), String> {
    let same = |table: &Table| place(table) == Some((chord, context));
    let limit = when_line(context);
    let none = format!("\n[[bind]]\nkey = {:?}\n{limit}action = {NONE:?}\n", chord.spec());
    rewrite(path, &same, off.then_some(none))
}

/// Takes out of the file at `path` what keeps `action` from its built-in `keys`: its own
/// bindings without arguments, and whatever the file has on those keys.
pub(crate) fn reset_binds(path: &Path, action: &str, keys: &[(Chord, Option<Context>)]) -> Result<(), String> {
    let drop = |table: &Table| {
        let bare = table.get("args").and_then(Item::as_table_like).is_none_or(|args| args.is_empty());
        let own = table.get("action").and_then(Item::as_str) == Some(action) && bare;
        own || place(table).is_some_and(|place| keys.contains(&place))
    };
    rewrite(path, &drop, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(action: &str, args: &Value) -> Result<(), String> {
        match (action, args.get("bars").is_some() || args.is_null()) {
            ("item.split_at_cursor" | "item.glue" | "cursor.move_by_bars", true) => Ok(()),
            (_, false) => Err("unknown argument".into()),
            _ => Err(format!("there is no action \"{action}\"")),
        }
    }

    fn file(test: &str, text: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("moody-keymap-{}-{test}", std::process::id())).join("keymap.toml");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn no_two_built_in_bindings_share_a_key() {
        let binds = builtin();
        let mut clashes = Vec::new();
        for (n, a) in binds.iter().enumerate() {
            for b in &binds[n + 1..] {
                if a.chord == b.chord && a.when == b.when {
                    clashes.push(format!("{}: {} and {}", a.chord.spec(), a.action, b.action));
                }
            }
        }
        assert!(clashes.is_empty(), "{clashes:?}");
    }

    #[test]
    fn arrows_are_shown_as_symbols_on_a_mac_and_by_name_elsewhere() {
        let chord = Chord::parse("alt+shift+right").unwrap();
        let shown = if cfg!(target_os = "macos") { "⌥⇧⏵" } else { "Alt+Shift+Right" };
        assert_eq!(chord.to_string(), shown);
    }

    #[test]
    fn chords_are_read_and_written_the_same_way() {
        let chord = Chord::parse("Cmd+Shift+L").unwrap();
        assert_eq!(chord, Chord { cmd: true, ctrl: false, alt: false, shift: true, key: Key::L });
        for spec in ["cmd+shift+l", "space", "alt+[", "shift+left", "f5", "cmd+=", "backspace", "\\", "3"] {
            assert_eq!(Chord::parse(spec).map(|chord| chord.spec()), Ok(spec.to_string()));
        }
        // What ⇧ makes of a key is still that key.
        assert_eq!(Chord::parse("shift+{").unwrap(), Chord::parse("shift+[").unwrap());
        assert_eq!(Chord::of(Modifiers::SHIFT, Key::OpenCurlyBracket), Chord::parse("shift+[").unwrap());
        assert!(Chord::parse("hyper+l").unwrap_err().contains("not a modifier"));
        assert!(Chord::parse("cmd+doubleclick").unwrap_err().contains("no key"));
        assert!(Chord::parse("escape").is_err());
        assert!(Chord::parse("cmd+").is_err());
    }

    #[test]
    fn the_file_is_laid_over_the_built_in_bindings() {
        let path = file(
            "over",
            "[[bind]]\nkey = \"x\"\naction = \"item.split_at_cursor\"\n\n[[bind]]\nkey = \"s\"\naction = \"none\"\n\n\
             [[bind]]\nkey = \"g\"\nwhen = \"timeline\"\naction = \"cursor.move_by_bars\"\nargs = { bars = 2 }\n",
        );
        let keymap = Keymap::load(&path, &known);
        assert_eq!(keymap.problems, Vec::<String>::new());
        let action = |key: &str| keymap.lookup(Chord::parse(key).unwrap(), Context::Timeline).map(|b| b.action.as_str());
        assert_eq!(action("x"), Some("item.split_at_cursor"));
        assert_eq!(action("s"), None);
        assert_eq!(action("g"), Some("cursor.move_by_bars"));
        assert_eq!(action("m"), Some("item.toggle_mute"));
        assert_eq!(keymap.key_for("item.split_at_cursor", Context::Timeline), Chord::parse("x").ok());
        // Glue lost its key to another action, and bindings with arguments are not an
        // action's shortcut.
        assert_eq!(keymap.key_for("item.glue", Context::Timeline), None);
        assert_eq!(keymap.key_for("cursor.move_by_bars", Context::Timeline), None);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn what_cannot_be_used_is_reported() {
        let path = file(
            "problems",
            "[[bind]]\nkey = \"x\"\naction = \"item.split\"\n\n[[bind]]\nkey = \"y\"\naction = \"item.glue\"\n\n\
             [[bind]]\nkey = \"y\"\naction = \"item.split_at_cursor\"\n\n[[bind]]\nkey = \"hyper+y\"\naction = \"item.glue\"\n\n\
             [[bind]]\nkey = \"z\"\naction = \"item.glue\"\nargs = { loud = true }\n\n\
             [[bind]]\nkey = \"q\"\nactoin = \"item.glue\"\n\n[[bind]]\nkey = \"w\"\nwhen = \"mixer\"\naction = \"item.glue\"\n\n\
             [macro]\nname = 1\n",
        );
        let keymap = Keymap::load(&path, &known);
        let expected = [
            "bind 1 (x): there is no action \"item.split\"",
            "bind 3 (y): the key is bound twice; it stays item.glue",
            "bind 4 (hyper+y): \"hyper\" is not a modifier (cmd, ctrl, alt, shift)",
            "bind 5 (z): unknown argument",
            "bind 6 (q): \"actoin\" is not part of a binding (key, action, args, when)",
            "bind 7 (w): there is no context \"mixer\" (global, timeline, editor)",
            "\"macro\" is not understood: bindings are written as [[bind]]",
        ];
        assert_eq!(keymap.problems, expected);
        assert_eq!(keymap.lookup(Chord::parse("y").unwrap(), Context::Timeline).map(|b| b.action.as_str()), Some("item.glue"));

        std::fs::write(&path, "[[bind]]\nkey = \"x\"\n\n[[bind\nkey = 3\n").unwrap();
        let broken = Keymap::load(&path, &known);
        assert_eq!(broken.problems.len(), 1);
        assert!(broken.problems[0].starts_with("line 4: "), "{}", broken.problems[0]);
        // A file that cannot be read leaves the built-in bindings in place.
        assert!(broken.lookup(Chord::parse("s").unwrap(), Context::Timeline).is_some());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn many_keys_are_bound_at_once_over_what_the_file_had_on_them() {
        let path = file(
            "many",
            "[[bind]]\nkey = \"x\"\naction = \"item.glue\"\n\n# mine\n[[bind]]\nkey = \"k\"\naction = \"item.glue\"\n",
        );
        let bars = json!({ "bars": -1 });
        let binds = [
            NewBind { chord: Chord::parse("x").unwrap(), when: None, action: "item.split_at_cursor", args: &Value::Null },
            NewBind {
                chord: Chord::parse("[").unwrap(),
                when: Some(Context::MidiEditor),
                action: "cursor.move_by_bars",
                args: &bars,
            },
        ];
        write_binds(&path, &binds, "From REAPER").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("# mine") && text.contains("# From REAPER\n"), "{text}");
        let keymap = Keymap::load(&path, &known);
        assert_eq!(keymap.problems, Vec::<String>::new());
        let action =
            |key: &str, context| keymap.lookup(Chord::parse(key).unwrap(), context).map(|b| (b.action.as_str(), b.args.clone()));
        assert_eq!(action("x", Context::Timeline), Some(("item.split_at_cursor", Value::Null)));
        assert_eq!(action("k", Context::Timeline), Some(("item.glue", Value::Null)));
        assert_eq!(action("[", Context::MidiEditor), Some(("cursor.move_by_bars", bars.clone())));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn binding_a_key_keeps_the_rest_of_the_file() {
        let path = file("write", "");
        std::fs::remove_file(&path).unwrap();
        write_bind(&path, Chord::parse("j").unwrap(), "item.glue").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with(HEADER) && text.ends_with("[[bind]]\nkey = \"j\"\naction = \"item.glue\"\n"), "{text}");

        std::fs::write(&path, "# mine\n[[bind]]\nkey = \"J\" # old\naction = \"item.split_at_cursor\"\n\n# kept\n[[bind]]\nkey = \"k\"\naction = \"item.glue\"\n").unwrap();
        write_bind(&path, Chord::parse("j").unwrap(), "item.glue").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("# kept\n[[bind]]\nkey = \"k\"") && !text.contains("old"), "{text}");
        let keymap = Keymap::load(&path, &known);
        assert_eq!(keymap.problems, Vec::<String>::new());
        assert_eq!(keymap.lookup(Chord::parse("j").unwrap(), Context::Timeline).map(|b| b.action.as_str()), Some("item.glue"));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
