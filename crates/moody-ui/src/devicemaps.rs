//! Device maps (I-4) as the window has them: Moody's own two, and the user's files in
//! `device-maps/` in the config folder, read again whenever one is saved, added or
//! removed. A file with mistakes is used as far as it goes: each controller or program
//! that cannot be used is left out and reported with its line, beside the keymap's and
//! macros' problems. Tables this reader does not know (a drum map's rows) are passed over.
//!
//! ```toml
//! name = "Example pedal"
//! channel = 1                 # where the device listens, 1-16 (optional)
//!
//! [[controller]]
//! cc = 69                     # or message = "bend" / "pressure"
//! name = "Snapshot"
//! kind = "stepped"            # "continuous" (the default), "stepped" or "toggle"
//! values = { 0 = "Clean", 1 = "Crunch", 2 = "Lead" }   # or ["Clean", "Crunch", "Lead"]
//! # min = 0, max = 127        # the range, when it is not the message's whole one
//!
//! [[program]]
//! number = 12                 # 0-127, as sent
//! bank = 0                    # optional: bank select MSB x 128 + LSB, sent before it
//! name = "Big Lead"
//! ```

use crate::app::App;
use moody_model::{ControlKind, Controller, ControllerKind, DeviceMap, ProgramName};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use toml_edit::{Document, Item, Table};

/// The controllers every General MIDI instrument knows (GM and its recommended practice);
/// no programs.
pub(crate) const GENERAL_MIDI: &str = r#"# The controllers of General MIDI. Moody's own: a file of yours called
# general-midi.toml in device-maps/ takes its place.
name = "General MIDI controllers"

[[controller]]
cc = 1
name = "Modulation"

[[controller]]
cc = 2
name = "Breath"

[[controller]]
cc = 4
name = "Foot controller"

[[controller]]
cc = 5
name = "Portamento time"

[[controller]]
cc = 7
name = "Volume"

[[controller]]
cc = 8
name = "Balance"

[[controller]]
cc = 10
name = "Pan"

[[controller]]
cc = 11
name = "Expression"

[[controller]]
cc = 64
name = "Sustain"
kind = "toggle"

[[controller]]
cc = 65
name = "Portamento"
kind = "toggle"

[[controller]]
cc = 66
name = "Sostenuto"
kind = "toggle"

[[controller]]
cc = 67
name = "Soft pedal"
kind = "toggle"

[[controller]]
cc = 91
name = "Reverb send"

[[controller]]
cc = 93
name = "Chorus send"

[[controller]]
message = "bend"
name = "Pitch bend"

[[controller]]
message = "pressure"
name = "Channel pressure"
"#;

/// How a map is written, with numbers of no real device: to copy and fill in from a
/// pedal's manual.
pub(crate) const EXAMPLE_PEDAL: &str = r#"# An example, not a real device: copy it to device-maps/<your pedal>.toml and put in
# the numbers from your pedal's manual.
name = "Example pedal"
channel = 1

[[controller]]
cc = 69
name = "Snapshot"
kind = "stepped"
values = { 0 = "Clean", 1 = "Crunch", 2 = "Lead" }

[[controller]]
cc = 11
name = "Expression"

[[controller]]
cc = 80
name = "Drive"
kind = "toggle"

[[program]]
number = 0
name = "Clean Rig"

[[program]]
number = 1
name = "Crunch Rig"

[[program]]
number = 12
name = "Big Lead"
"#;

const BUILT_IN: [(&str, &str); 2] = [("general-midi", GENERAL_MIDI), ("example-pedal", EXAMPLE_PEDAL)];

/// The maps there are and what in the files could not be used.
#[derive(Default)]
pub(crate) struct DeviceMapFiles {
    pub list: Vec<DeviceMap>,
    pub problems: Vec<String>,
    /// The files and when each was last changed, as of the last look, and when that was.
    seen: Vec<(PathBuf, Option<SystemTime>)>,
    checked: f64,
}

/// The line of byte `at` of `text`, counted from 1.
fn line(text: &str, at: Option<std::ops::Range<usize>>) -> usize {
    at.map_or(1, |span| text[..span.start.min(text.len())].matches('\n').count() + 1)
}

/// `example-pedal` as a title: "Example pedal".
fn title_of(id: &str) -> String {
    let words = id.replace(['-', '_'], " ");
    let mut letters = words.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

fn whole(item: &Item, what: &str, lo: i64, hi: i64) -> Result<i64, String> {
    match item.as_integer() {
        Some(n) if (lo..=hi).contains(&n) => Ok(n),
        _ => Err(format!("{what} is a whole number from {lo} to {hi}")),
    }
}

fn text_of(item: &Item, what: &str) -> Result<String, String> {
    match item.as_str().map(str::trim) {
        Some(t) if !t.is_empty() => Ok(t.to_string()),
        _ => Err(format!("{what} is a text in quotes")),
    }
}

/// One `[[controller]]`.
fn read_controller(table: &Table) -> Result<Controller, String> {
    const KEYS: [&str; 7] = ["cc", "message", "name", "kind", "values", "min", "max"];
    if let Some((unknown, _)) = table.iter().find(|(k, _)| !KEYS.contains(k)) {
        return Err(format!("\"{unknown}\" is not part of a controller ({})", KEYS.join(", ")));
    }
    let control = match (table.get("cc"), table.get("message")) {
        (Some(cc), None) => ControlKind::Cc(whole(cc, "cc", 0, 127)? as u8),
        (None, Some(m)) => match m.as_str().map(str::trim) {
            Some("bend") => ControlKind::PitchBend,
            Some("pressure") => ControlKind::Pressure,
            _ => return Err("message is \"bend\" or \"pressure\" (a CC is written cc = <number>)".into()),
        },
        (Some(_), Some(_)) => return Err("a controller is a cc or a message, not both".into()),
        (None, None) => return Err("a controller says its cc = <number> (or message = \"bend\")".into()),
    };
    let name = text_of(table.get("name").ok_or("a controller has a name")?, "name")?;
    let kind = match table.get("kind").map(|k| k.as_str().map(str::trim)) {
        None => ControllerKind::Continuous,
        Some(Some("continuous")) => ControllerKind::Continuous,
        Some(Some("stepped")) => ControllerKind::Stepped,
        Some(Some("toggle")) => ControllerKind::Toggle,
        Some(_) => return Err("kind is \"continuous\", \"stepped\" or \"toggle\"".into()),
    };
    let most = if control == ControlKind::PitchBend { 16383 } else { 127 };
    let min = table.get("min").map(|v| whole(v, "min", 0, most)).transpose()?.unwrap_or(0) as u16;
    let max = table.get("max").map(|v| whole(v, "max", 0, most)).transpose()?.unwrap_or(most) as u16;
    if min >= max {
        return Err("min is below max".into());
    }
    let mut values = Vec::new();
    match table.get("values") {
        None => {}
        Some(item) => {
            if let Some(list) = item.as_array() {
                for (n, v) in list.iter().enumerate() {
                    let label = v.as_str().map(str::trim).filter(|t| !t.is_empty()).ok_or("values are texts in quotes")?;
                    values.push((min + n as u16, label.to_string()));
                }
            } else if let Some(table) = item.as_inline_table() {
                for (k, v) in table.iter() {
                    let value: u16 = k
                        .parse()
                        .ok()
                        .filter(|v| (*v as i64) <= most)
                        .ok_or(format!("\"{k}\" is not a value from 0 to {most}"))?;
                    let label = v.as_str().map(str::trim).filter(|t| !t.is_empty()).ok_or("values are texts in quotes")?;
                    values.push((value, label.to_string()));
                }
            } else {
                return Err("values are written { 0 = \"Clean\", 1 = \"Lead\" } or [\"Clean\", \"Lead\"]".into());
            }
        }
    }
    if values.iter().any(|(v, _)| *v < min || *v > max) {
        return Err(format!("its values are from {min} to {max}"));
    }
    values.sort_by_key(|(v, _)| *v);
    Ok(Controller { control, name, kind, min, max, values })
}

/// One `[[program]]`.
fn read_program(table: &Table) -> Result<ProgramName, String> {
    const KEYS: [&str; 3] = ["number", "bank", "name"];
    if let Some((unknown, _)) = table.iter().find(|(k, _)| !KEYS.contains(k)) {
        return Err(format!("\"{unknown}\" is not part of a program ({})", KEYS.join(", ")));
    }
    let number = whole(table.get("number").ok_or("a program has a number, 0 to 127 as sent")?, "number", 0, 127)? as u8;
    let bank = table.get("bank").map(|b| whole(b, "bank", 0, 16383)).transpose()?.map(|b| b as u16);
    let name = text_of(table.get("name").ok_or("a program has a name")?, "name")?;
    Ok(ProgramName { bank, number, name })
}

/// The map in `text`, the file `id`.toml, and what in it could not be used, each with its
/// line. None when the file holds no device map at all (a drum map, say).
pub(crate) fn parse(id: &str, text: &str) -> (Option<DeviceMap>, Vec<String>) {
    let doc = match Document::parse(text) {
        Ok(doc) => doc,
        Err(e) => return (None, vec![format!("line {}: {}", line(text, e.span()), e.message().trim())]),
    };
    let root = doc.as_item().as_table().expect("a document is a table");
    let mut problems = Vec::new();
    let mut map = DeviceMap { id: id.to_string(), name: title_of(id), ..DeviceMap::default() };
    let here = |key: &str| line(text, root.get_key_value(key).and_then(|(k, _)| k.span()));
    match root.get("name").map(|n| text_of(n, "name")) {
        Some(Ok(name)) => map.name = name,
        Some(Err(why)) => problems.push(format!("line {}: {why}", here("name"))),
        None => {}
    }
    match root.get("channel").map(|c| whole(c, "channel", 1, 16)) {
        Some(Ok(c)) => map.channel = Some(c as u8 - 1),
        Some(Err(why)) => problems.push(format!("line {}: {why}", here("channel"))),
        None => {}
    }
    let tables = |key: &str| -> Result<Vec<&Table>, String> {
        match root.get(key) {
            None => Ok(Vec::new()),
            Some(item) => match item.as_array_of_tables() {
                Some(list) => Ok(list.iter().collect()),
                None => Err(format!("line {}: each {key} is a table of its own: [[{key}]]", here(key))),
            },
        }
    };
    match tables("controller") {
        Ok(list) => {
            for (n, table) in list.into_iter().enumerate() {
                match read_controller(table) {
                    Ok(c) if map.controllers.iter().any(|o| o.control == c.control) => problems.push(format!(
                        "line {}: controller {}: {} is there twice",
                        line(text, table.span()),
                        n + 1,
                        c.name
                    )),
                    Ok(c) => map.controllers.push(c),
                    Err(why) => problems.push(format!("line {}: controller {}: {why}", line(text, table.span()), n + 1)),
                }
            }
        }
        Err(why) => problems.push(why),
    }
    match tables("program") {
        Ok(list) => {
            for (n, table) in list.into_iter().enumerate() {
                match read_program(table) {
                    Ok(p) => map.programs.push(p),
                    Err(why) => problems.push(format!("line {}: program {}: {why}", line(text, table.span()), n + 1)),
                }
            }
        }
        Err(why) => problems.push(why),
    }
    // Other tables (a drum map's) are someone else's.
    let has = root.contains_key("name") || !map.controllers.is_empty() || !map.programs.is_empty();
    (has.then_some(map), problems)
}

/// Moody's maps, then those of `dir` in the order of their names; a file of the user's
/// with the id of one of Moody's takes its place. Problems are "file: line n: why".
pub(crate) fn load(dir: &Path) -> (Vec<DeviceMap>, Vec<String>) {
    let mut maps: Vec<DeviceMap> = BUILT_IN.iter().filter_map(|(id, text)| parse(id, text).0).collect();
    let mut problems = Vec::new();
    for path in files(dir) {
        let Some(id) = path.file_stem().and_then(|s| s.to_str()).map(str::to_string) else { continue };
        let file = format!("device-maps/{id}.toml");
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) => {
                problems.push(format!("{file}: {e}"));
                continue;
            }
        };
        let (map, found) = parse(&id, &text);
        problems.extend(found.into_iter().map(|p| format!("{file}: {p}")));
        if let Some(map) = map {
            maps.retain(|m| m.id != map.id);
            maps.push(map);
        }
    }
    (maps, problems)
}

/// The `.toml` files of `dir`, by name.
fn files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<PathBuf> =
        entries.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "toml")).collect();
    out.sort();
    out
}

fn stamps(dir: &Path) -> Vec<(PathBuf, Option<SystemTime>)> {
    files(dir).into_iter().map(|p| (p.clone(), std::fs::metadata(&p).and_then(|m| m.modified()).ok())).collect()
}

impl App {
    pub(crate) fn device_maps_dir(&self) -> PathBuf {
        self.config_dir().join("device-maps")
    }

    /// Reads the device maps, again or for the first time, and tells the session.
    pub(crate) fn load_device_maps(&mut self) {
        let dir = self.device_maps_dir();
        self.device_maps.seen = stamps(&dir);
        let (list, problems) = load(&dir);
        self.device_maps.list = list.clone();
        self.device_maps.problems = problems;
        self.session.set_device_maps(list);
    }

    /// The maps are applied as soon as one is saved, added or taken away.
    pub(crate) fn watch_device_maps(&mut self, now: f64) {
        if (now - self.device_maps.checked).abs() >= 0.5 {
            self.device_maps.checked = now;
            if stamps(&self.device_maps_dir()) != self.device_maps.seen {
                self.load_device_maps();
            }
        }
    }

    /// The map track `track` names, when there is one.
    pub(crate) fn device_map_of(&self, track: moody_model::TrackId) -> Option<&DeviceMap> {
        let id = self.session.project().track(track)?.props.device_map.as_deref()?;
        self.device_maps.list.iter().find(|m| m.id == id)
    }

    /// The maps there are, for tests.
    pub fn device_maps(&self) -> &[DeviceMap] {
        &self.device_maps.list
    }

    /// What in the device map files could not be used: "device-maps/<file>: line n: why".
    pub fn device_map_problems(&self) -> &[String] {
        &self.device_maps.problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moodys_own_maps_read_without_a_problem() {
        for (id, text) in BUILT_IN {
            let (map, problems) = parse(id, text);
            assert_eq!(problems, Vec::<String>::new(), "{id}");
            assert!(map.is_some_and(|m| !m.controllers.is_empty()), "{id}");
        }
    }

    #[test]
    fn a_name_becomes_a_title() {
        assert_eq!(title_of("example-pedal"), "Example pedal");
    }
}
