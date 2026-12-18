//! The drum map changed in the grid (the design page's `drum-maps`): the rows the drum
//! grid shows are where they are changed. A drag of a drum's name moves its row, a double
//! click renames it, its right click menu changes its pitch, adds a row and removes one;
//! the map's name in the Editor's line is a menu of the maps, making, renaming and deleting
//! them. A change is written to the map's file at once, and every track that uses the map
//! shows it. General MIDI's is built in: the first change to it makes "General MIDI copy"
//! and puts the track on it.
//!
//! A map is not part of the project, yet a change to one is a step of the history like any
//! other (`Session::record_outside`): undoing it writes the file back as it was.

use crate::app::App;
use crate::context::Target;
use crate::drummap::{self, DrumMap, DrumMaps};
use crate::menu::MenuItem;
use moody_model::ItemId;
use serde_json::{Value, json};
use std::path::PathBuf;

pub(crate) const MOVE_ROW: &str = "drum_map.move_row";
pub(crate) const RENAME_ROW: &str = "drum_map.rename_row";
pub(crate) const SET_PITCH: &str = "drum_map.set_pitch";
pub(crate) const ADD_ROW: &str = "drum_map.add_row";
pub(crate) const REMOVE_ROW: &str = "drum_map.remove_row";
pub(crate) const COPY: &str = "drum_map.new_copy";
pub(crate) const FROM_NOTES: &str = "drum_map.new_from_notes";
pub(crate) const RENAME: &str = "drum_map.rename";
pub(crate) const DELETE: &str = "drum_map.delete";
/// Every action of the map in use: the Editor runs them on its item's track.
pub(crate) const ACTIONS: [&str; 9] = [MOVE_ROW, RENAME_ROW, SET_PITCH, ADD_ROW, REMOVE_ROW, COPY, FROM_NOTES, RENAME, DELETE];
/// What the first change to General MIDI makes.
const GM_COPY: &str = "General MIDI copy";

/// A change to a map's file, as the history keeps it: the file, and its text before and
/// after (None: there was none, or it was deleted).
pub(crate) struct MapStep {
    file: PathBuf,
    before: Option<String>,
    after: Option<String>,
}

/// A pitch as typed: a number 0 to 127, or a note's name such as C1, F#2 or Bb-1 (C4 is 60).
pub(crate) fn parse_pitch(text: &str) -> Option<u8> {
    let text = text.trim();
    if let Ok(n) = text.parse::<i64>() {
        return u8::try_from(n).ok().filter(|n| *n <= 127);
    }
    let mut chars = text.chars();
    let base = match chars.next()?.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest: String = chars.collect();
    let (shift, octave) = match rest.chars().next() {
        Some('#' | '♯') => (1, &rest[rest.chars().next()?.len_utf8()..]),
        Some('b' | '♭') => (-1, &rest[rest.chars().next()?.len_utf8()..]),
        _ => (0, rest.as_str()),
    };
    let octave: i64 = octave.trim().parse().ok()?;
    let pitch = (octave + 1) * 12 + base + shift;
    u8::try_from(pitch).ok().filter(|p| *p <= 127)
}

fn text_arg(args: &Value, name: &str) -> String {
    match args.get(name) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

impl App {
    /// The map the Editor's drum grid shows, and its item.
    fn map_in_use(&self) -> Option<(ItemId, DrumMap)> {
        let item = self.editor_item()?;
        Some((item, self.drum_map_of(item)?.clone()))
    }

    /// Writes `text` (None: takes the file away) to `file` and reads the maps again.
    fn put_map_file(&mut self, file: &std::path::Path, text: Option<&str>) -> Result<(), String> {
        let done = match text {
            Some(text) => file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(file, text)),
            None => {
                std::fs::remove_file(file).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
            }
        };
        self.editor.maps = DrumMaps::load(&self.drum_maps_dir());
        done.map_err(|e| format!("the drum map's file could not be written: {e}"))
    }

    /// Writes `after` to `file` as a step of the history titled `title`.
    fn map_step(&mut self, title: &str, file: PathBuf, after: Option<String>) -> bool {
        let before = std::fs::read_to_string(&file).ok();
        if let Err(why) = self.put_map_file(&file, after.as_deref()) {
            self.message = why;
            return false;
        }
        let n = self.session.record_outside(title);
        self.editor.map_steps.insert(n, MapStep { file, before, after });
        true
    }

    /// The map steps undone or redone since last asked for: their files written back.
    pub(crate) fn cross_map_steps(&mut self) {
        for (n, redo) in self.session.take_outside() {
            let Some(step) = self.editor.map_steps.get(&n) else { continue };
            let (file, text) = (step.file.clone(), if redo { step.after.clone() } else { step.before.clone() });
            if let Err(why) = self.put_map_file(&file, text.as_deref()) {
                self.message = why;
            }
        }
    }

    /// Changes the map in use by `change`, as a step titled `what` (“Move row”): written to
    /// its file. General MIDI's is copied first, and the track put on the copy.
    pub(crate) fn change_map(&mut self, what: &str, change: impl FnOnce(&mut DrumMap) -> Result<(), String>) -> bool {
        let Some((item, mut map)) = self.map_in_use() else {
            self.message = "the Editor shows no drum grid: its drum map is changed there".into();
            return false;
        };
        if let Err(why) = change(&mut map) {
            self.message = why;
            return false;
        }
        let built_in = map.file.is_none();
        if built_in {
            map.name = self.free_map_name(GM_COPY);
            map.file = Some(drummap::new_file(&self.drum_maps_dir(), &map.name));
        }
        let Some(file) = map.file.clone() else { return false };
        let old = std::fs::read_to_string(&file).ok();
        let text = drummap::write(&map, old.as_deref());
        if !self.map_step(&format!("{what} in “{}”", map.name), file, Some(text)) {
            return false;
        }
        if built_in {
            self.put_track_on_map(item, &map.name);
            self.message = format!("General MIDI is built in: the change made “{}”, which the track uses now", map.name);
        }
        true
    }

    /// Starts typing the name of the row of `pitch` in place, over its name.
    pub(crate) fn start_row_rename(&mut self, pitch: u8) {
        let Some((item, map)) = self.map_in_use() else { return };
        let Some(name) = map.name_of(pitch) else { return };
        let Some(track) = self.session.project().item(item).map(|p| p.track.id) else { return };
        let text = crate::field::TextField::selected(name.to_string());
        self.rename = Some(crate::app::Rename { track, text, lane: None, control: None, drum: Some(pitch) });
        self.message = "Type what the row plays: Enter keeps it, Tab goes on to the next row, Escape leaves it".into();
    }

    /// The row after the row of `pitch` in the map in use, by its pitch.
    pub(crate) fn row_after(&self, pitch: u8) -> Option<u8> {
        let (_, map) = self.map_in_use()?;
        let n = map.notes.iter().position(|(p, _)| *p == pitch)?;
        map.notes.get(n + 1).map(|(p, _)| *p)
    }

    /// The box a row's name is typed in, over its name.
    pub(super) fn row_field(&self, layout: &super::EditorLayout) -> Option<eframe::egui::Rect> {
        let pitch = self.rename.as_ref()?.drum?;
        let row = layout.row(pitch)?;
        Some(
            eframe::egui::Rect::from_min_max(row.key.min, eframe::egui::pos2(row.key.right() + 60.0, row.key.max.y))
                .expand2(eframe::egui::vec2(0.0, 2.0)),
        )
    }

    /// A press in the Editor while a row's name is typed: in the box it is the text's,
    /// anywhere else it keeps the name and goes on. Whether the press was the box's.
    pub(super) fn press_row_rename(&mut self, p: eframe::egui::Pos2, layout: &super::EditorLayout) -> bool {
        if self.rename.as_ref().is_none_or(|r| r.drum.is_none()) {
            return false;
        }
        if self.row_field(layout).is_some_and(|r| r.contains(p)) {
            self.press_on(crate::gestures::editor::LANE_FIELD);
            return true;
        }
        self.finish_rename(true);
        false
    }

    fn put_track_on_map(&mut self, item: ItemId, name: &str) {
        let Some(track) = self.session.project().item(item).map(|p| p.track.id.to_string()) else { return };
        self.act("track.set_drum_map", json!({ "track": track, "map": name }));
    }

    /// `name`, or `name 2`, … when a map is called that already.
    fn free_map_name(&self, name: &str) -> String {
        let taken = |n: &str| self.editor.maps.list.iter().any(|m| m.name == n);
        (1..).map(|n| if n == 1 { name.to_string() } else { format!("{name} {n}") }).find(|n| !taken(n)).unwrap_or_default()
    }

    /// The row an action names by its pitch, by its place in the map.
    fn row_of(map: &DrumMap, args: &Value) -> Result<usize, String> {
        let text = text_arg(args, "row");
        let pitch = parse_pitch(&text).ok_or_else(|| format!("“{text}” is no pitch: 0 to 127, or a note such as C1"))?;
        map.notes.iter().position(|(p, _)| *p == pitch).ok_or_else(|| format!("“{}” has no row for pitch {pitch}", map.name))
    }

    /// The drum map's actions, on the map of the Editor's track.
    pub(crate) fn map_command(&mut self, id: &str, args: &Value) {
        match id {
            MOVE_ROW => {
                let to = args.get("to").and_then(Value::as_f64).unwrap_or(-1.0);
                _ = self.change_map("Move row", |map| {
                    let from = Self::row_of(map, args)?;
                    if to < 0.0 || to.fract() != 0.0 || to as usize >= map.notes.len() {
                        return Err(format!("a row goes to a place 0 to {}", map.notes.len().saturating_sub(1)));
                    }
                    let row = map.notes.remove(from);
                    map.notes.insert(to as usize, row);
                    Ok(())
                })
            }
            RENAME_ROW => {
                let name = text_arg(args, "name");
                if name.is_empty() {
                    let row = parse_pitch(&text_arg(args, "row"));
                    match row {
                        Some(pitch) => self.start_row_rename(pitch),
                        None => self.message = "which row: give its pitch".into(),
                    }
                    return;
                }
                _ = self.change_map("Rename row", |map| {
                    let n = Self::row_of(map, args)?;
                    if name.is_empty() {
                        return Err("a row needs a name".into());
                    }
                    // The pads name their rows: they keep playing it.
                    let was = std::mem::replace(&mut map.notes[n].1, name.clone());
                    for (_, names) in &mut map.pads.set {
                        names.iter_mut().filter(|n| **n == was).for_each(|n| *n = name.clone());
                    }
                    Ok(())
                })
            }
            SET_PITCH => {
                let text = text_arg(args, "pitch");
                _ = self.change_map("Change pitch", |map| {
                    let n = Self::row_of(map, args)?;
                    let to = parse_pitch(&text).ok_or_else(|| format!("“{text}” is no pitch: 0 to 127, or a note such as C1"))?;
                    if let Some((_, other)) = map.notes.iter().find(|(p, _)| *p == to).filter(|(p, _)| *p != map.notes[n].0) {
                        return Err(format!("pitch {to} is “{other}” already"));
                    }
                    map.notes[n].0 = to;
                    Ok(())
                })
            }
            ADD_ROW => {
                let text = text_arg(args, "pitch");
                let name = text_arg(args, "name");
                let below = text_arg(args, "below");
                let typed = !name.is_empty();
                let added = self.change_map("Add row", |map| {
                    let to = parse_pitch(&text).ok_or_else(|| format!("“{text}” is no pitch: 0 to 127, or a note such as C1"))?;
                    if let Some((_, other)) = map.notes.iter().find(|(p, _)| *p == to) {
                        return Err(format!("pitch {to} is “{other}” already"));
                    }
                    let at = parse_pitch(&below)
                        .and_then(|b| map.notes.iter().position(|(p, _)| *p == b))
                        .map_or(map.notes.len(), |n| n + 1);
                    let name = if name.is_empty() { super::pitch_name(to) } else { name };
                    map.notes.insert(at, (to, name));
                    Ok(())
                });
                // A row added without a name is named in place.
                if let (true, false, Some(pitch)) = (added, typed, parse_pitch(&text)) {
                    self.start_row_rename(pitch);
                }
            }
            REMOVE_ROW => {
                _ = self.change_map("Remove row", |map| {
                    let n = Self::row_of(map, args)?;
                    if map.notes.len() == 1 {
                        return Err("a map keeps at least one row: delete the map instead".into());
                    }
                    map.notes.remove(n);
                    Ok(())
                })
            }
            COPY | FROM_NOTES => self.new_map(id == FROM_NOTES, &text_arg(args, "name")),
            RENAME => {
                let name = text_arg(args, "name");
                let Some((item, map)) = self.map_in_use() else { return };
                if map.file.is_none() {
                    self.message =
                        "General MIDI is built in and keeps its name: New map from this one… makes one of your own".into();
                    return;
                }
                if name.is_empty() || self.editor.maps.list.iter().any(|m| m.name == name) {
                    self.message = if name.is_empty() {
                        "a map needs a name".into()
                    } else {
                        format!("a map is called “{name}” already")
                    };
                    return;
                }
                let old_name = map.name.clone();
                if !self.change_map("Rename map", |map| {
                    map.name = name.clone();
                    Ok(())
                }) {
                    return;
                }
                // The tracks of this project that used it follow it.
                let tracks: Vec<String> = self
                    .session
                    .project()
                    .all_tracks()
                    .into_iter()
                    .filter(|t| t.props.drum_map.as_deref() == Some(old_name.as_str()))
                    .map(|t| t.id.to_string())
                    .collect();
                for track in tracks {
                    self.act("track.set_drum_map", json!({ "track": track, "map": name }));
                }
                let _ = item;
            }
            DELETE => {
                let Some((_, map)) = self.map_in_use() else { return };
                let Some(file) = map.file.clone() else {
                    self.message = "General MIDI is built in and cannot be deleted".into();
                    return;
                };
                if self.map_step(&format!("Delete map “{}”", map.name), file, None) {
                    self.message = format!(
                        "Deleted “{}”: its tracks show General MIDI until another map is chosen; ⌘Z brings it back",
                        map.name
                    );
                }
            }
            _ => {}
        }
    }

    /// A new map called `name`: a copy of the one in use, or a row for each pitch the item
    /// plays. The track is put on it.
    fn new_map(&mut self, from_notes: bool, name: &str) {
        let Some(item) = self.editor_item() else {
            self.message = "the Editor has no MIDI item to make a drum map for".into();
            return;
        };
        let Some(placed) = self.session.project().item(item).map(|p| p.item.clone()) else { return };
        let name = if name.is_empty() { self.free_map_name(if from_notes { "Kit" } else { GM_COPY }) } else { name.to_string() };
        if self.editor.maps.list.iter().any(|m| m.name == name) {
            self.message = format!("a map is called “{name}” already");
            return;
        }
        let notes = if from_notes {
            let mut pitches: Vec<u8> = placed.midi().map_or(Vec::new(), |m| m.clip.notes.iter().map(|n| n.pitch).collect());
            pitches.sort_unstable();
            pitches.dedup();
            let known = self.drum_map_of(item).cloned().unwrap_or_else(drummap::general_midi);
            let rows: Vec<(u8, String)> =
                pitches.into_iter().map(|p| (p, known.name_of(p).map_or_else(|| super::pitch_name(p), str::to_string))).collect();
            if rows.is_empty() {
                self.message = "the item has no notes to make rows of".into();
                return;
            }
            rows
        } else {
            self.drum_map_of(item).cloned().unwrap_or_else(drummap::general_midi).notes
        };
        let file = drummap::new_file(&self.drum_maps_dir(), &name);
        let map = DrumMap::new(name.clone(), notes, Some(file.clone()));
        if self.map_step(&format!("New map “{name}”"), file, Some(drummap::write(&map, None))) {
            self.put_track_on_map(item, &name);
            self.message = format!("“{name}” is the track's drum map now");
        }
    }

    /// Opens the menu of the map's name under its button.
    pub(crate) fn open_map_menu(&mut self, button: eframe::egui::Rect) {
        self.open_context_on(eframe::egui::pos2(button.left(), button.bottom() + 2.0), Target::DrumMaps);
    }

    /// The menu of the map's name: the maps, the one in use ticked, General MIDI marked
    /// built in; then making a map, renaming, deleting it and showing its file.
    pub(crate) fn map_lines(&self) -> Vec<(MenuItem, Value)> {
        let Some((item, map)) = self.map_in_use() else { return Vec::new() };
        let track = self.session.project().item(item).map(|p| p.track.id.to_string()).unwrap_or_default();
        let line = |id: &'static str, title: String, shortcut: Option<String>, enabled: bool, args: Value| {
            (MenuItem::Action { id, title, shortcut, enabled }, args)
        };
        let mut lines = Vec::new();
        for m in &self.editor.maps.list {
            let title = if m.name == map.name { format!("✓ {}", m.name) } else { m.name.clone() };
            let note = m.file.is_none().then(|| "built in".to_string());
            lines.push(line("track.set_drum_map", title, note, true, json!({ "track": track, "map": m.name })));
        }
        lines.push((MenuItem::Separator, Value::Null));
        lines.push(line(COPY, "New map from this one…".into(), None, true, Value::Null));
        lines.push(line(FROM_NOTES, "New map from the notes in this item…".into(), None, true, Value::Null));
        lines.push((MenuItem::Separator, Value::Null));
        let own = map.file.is_some();
        lines.push(line(RENAME, "Rename map…".into(), None, own, Value::Null));
        lines.push(line(DELETE, "Delete map".into(), None, own, Value::Null));
        lines.push(line("drum_maps.open_file", "Show the file".into(), None, own, Value::Null));
        lines
    }

    /// The right click menu of the row of `pitch`.
    pub(crate) fn row_lines(&self, pitch: u8) -> Vec<(MenuItem, Value)> {
        let Some((_, map)) = self.map_in_use() else { return Vec::new() };
        let line = |id: &'static str, title: &str, enabled: bool, args: Value| {
            (MenuItem::Action { id, title: title.into(), shortcut: None, enabled }, args)
        };
        let row = pitch.to_string();
        if map.name_of(pitch).is_none() {
            // A pitch the map leaves out: it can only be added.
            let args = json!({ "pitch": row, "name": "" });
            return vec![line(ADD_ROW, "Add to the map", true, args)];
        }
        vec![
            line(RENAME_ROW, "Rename row", true, json!({ "row": row, "name": "" })),
            line(SET_PITCH, "Change pitch…", true, json!({ "row": row })),
            line(ADD_ROW, "Add row below…", true, json!({ "below": row })),
            line(REMOVE_ROW, "Remove row", map.notes.len() > 1, json!({ "row": row })),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pitch_is_typed_as_a_number_or_a_note() {
        assert_eq!(parse_pitch("36"), Some(36));
        assert_eq!(parse_pitch("C1"), Some(24));
        assert_eq!(parse_pitch("c4"), Some(60));
        assert_eq!(parse_pitch("F#1"), Some(30));
        assert_eq!(parse_pitch("Bb-1"), Some(10));
        assert_eq!(parse_pitch("128"), None);
        assert_eq!(parse_pitch("H2"), None);
    }
}
