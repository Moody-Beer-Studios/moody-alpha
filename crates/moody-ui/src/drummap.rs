//! Drum maps (I-2): the names of the rows of the drum grid, a small text file each in the
//! config folder's `drum-maps/` (ARCHITECTURE §12), next to `device-maps/`, which name a
//! device's controllers. General MIDI's is built in. A track says which map its MIDI is
//! edited with (`TrackProps::drum_map`); the grid shows the map's rows in its order.
//!
//! ```toml
//! # drum-maps/studio-kit.toml
//! name = "Studio kit"   # optional: else the file's name
//!
//! [[note]]
//! pitch = 36
//! name = "Kick"
//!
//! [[note]]
//! pitch = 38
//! name = "Snare"
//!
//! [pads]                # the trackpad's pads (`trackpad/`): the layout chosen, and
//! layout = "2x4"        # what each pad of a layout plays, by its row's name, the
//! "2x4" = ["Kick", "Snare", "Low tom", "High tom", "Closed HH", "Open HH", "Ride", ""]
//! ```                   # nearest row first, left to right; "" plays nothing
//!
//! A file with mistakes is used as far as it goes: a note that cannot be used is left out
//! and reported with its place, a file that cannot be read at all is left out and reported,
//! beside the keymap's and the macros' problems. Nothing in one stops the window.

use crate::trackpad::Layout;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use toml_edit::{Array, ArrayOfTables, Document, DocumentMut, Item, Table, value};

/// The built-in map's name, as a track names it.
pub(crate) const GENERAL_MIDI: &str = "General MIDI";

/// What a new map file starts with, the format and a short example.
pub(crate) const EXAMPLE: &str = "\
# A Moody drum map: the rows of the drum grid, top to bottom. The file is read again
# whenever it changes.
name = \"Studio kit\"

[[note]]
pitch = 36      # 0 to 127; 60 is middle C (C4)
name = \"Kick\"

[[note]]
pitch = 38
name = \"Snare\"
";

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DrumMap {
    pub name: String,
    /// The rows, top to bottom: a pitch and what it plays.
    pub notes: Vec<(u8, String)>,
    /// The file it was read from; None for the built-in General MIDI.
    pub file: Option<PathBuf>,
    /// The trackpad's pads, as chosen; what is not is found from the rows' names.
    pub pads: MapPads,
}

/// The trackpad's pads a map keeps: the layout chosen, and per layout what each pad plays,
/// by its row's name ("" for nothing), the pads counted along the nearest row first.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct MapPads {
    pub layout: Option<Layout>,
    pub set: Vec<(Layout, Vec<String>)>,
}

impl DrumMap {
    pub fn new(name: impl Into<String>, notes: Vec<(u8, String)>, file: Option<PathBuf>) -> DrumMap {
        DrumMap { name: name.into(), notes, file, pads: MapPads::default() }
    }

    pub fn name_of(&self, pitch: u8) -> Option<&str> {
        self.notes.iter().find(|(p, _)| *p == pitch).map(|(_, n)| n.as_str())
    }

    /// The layout the trackpad is cut into: 2 × 4 until one is chosen.
    pub fn pad_layout(&self) -> Layout {
        self.pads.layout.unwrap_or(Layout::TwoByFour)
    }

    /// What each pad of `layout` plays: as chosen, else found from the rows' names (kick at
    /// the near left, the snare beside it, toms to the right, hats and cymbals far away).
    pub fn pad_pitches(&self, layout: Layout) -> Vec<Option<u8>> {
        if let Some((_, names)) = self.pads.set.iter().find(|(l, _)| *l == layout) {
            let pitch = |name: &String| self.notes.iter().find(|(_, n)| n == name).map(|(p, _)| *p);
            return (0..layout.pads()).map(|i| names.get(i).and_then(pitch)).collect();
        }
        let found = crate::editor::kit_pairs(self);
        layout.defaults().iter().map(|gm| gm.and_then(|gm| found.iter().find(|(g, _)| *g == gm).map(|(_, k)| *k))).collect()
    }

    /// Sets what pad `pad` of `layout` plays (None: nothing), keeping the others as they
    /// play now.
    pub fn set_pad(&mut self, layout: Layout, pad: usize, pitch: Option<u8>) {
        let mut names: Vec<String> = self
            .pad_pitches(layout)
            .into_iter()
            .map(|p| p.and_then(|p| self.name_of(p)).unwrap_or_default().to_string())
            .collect();
        if let Some(name) = names.get_mut(pad) {
            *name = pitch.and_then(|p| self.name_of(p)).unwrap_or_default().to_string();
        }
        self.pads.set.retain(|(l, _)| *l != layout);
        self.pads.set.push((layout, names));
    }
}

/// General MIDI's percussion keys, a kit's usual parts first.
pub(crate) fn general_midi() -> DrumMap {
    const ROWS: [(u8, &str); 47] = [
        (36, "Kick"),
        (35, "Kick 2"),
        (38, "Snare"),
        (40, "Snare 2"),
        (37, "Side stick"),
        (39, "Clap"),
        (42, "Closed HH"),
        (44, "Pedal HH"),
        (46, "Open HH"),
        (50, "High tom"),
        (48, "High-mid tom"),
        (47, "Low-mid tom"),
        (45, "Low tom"),
        (43, "High floor tom"),
        (41, "Low floor tom"),
        (49, "Crash"),
        (57, "Crash 2"),
        (55, "Splash"),
        (52, "China"),
        (51, "Ride"),
        (59, "Ride 2"),
        (53, "Ride bell"),
        (54, "Tambourine"),
        (56, "Cowbell"),
        (58, "Vibraslap"),
        (60, "High bongo"),
        (61, "Low bongo"),
        (62, "Mute high conga"),
        (63, "Open high conga"),
        (64, "Low conga"),
        (65, "High timbale"),
        (66, "Low timbale"),
        (67, "High agogo"),
        (68, "Low agogo"),
        (69, "Cabasa"),
        (70, "Maracas"),
        (71, "Short whistle"),
        (72, "Long whistle"),
        (73, "Short guiro"),
        (74, "Long guiro"),
        (75, "Claves"),
        (76, "High wood block"),
        (77, "Low wood block"),
        (78, "Mute cuica"),
        (79, "Open cuica"),
        (80, "Mute triangle"),
        (81, "Open triangle"),
    ];
    DrumMap::new(GENERAL_MIDI, ROWS.iter().map(|(p, n)| (*p, n.to_string())).collect(), None)
}

/// The line of the first thing written at or after the byte `at` of `text`: a table's span
/// begins with the line break before it.
fn line_of(text: &str, at: usize) -> usize {
    let at = at.min(text.len());
    let at = text[at..].find(|c: char| !c.is_whitespace()).map_or(text.len(), |n| at + n);
    text[..at].matches('\n').count() + 1
}

/// The map in the file `stem`.toml holding `text`, as far as it can be used, and what could
/// not be. None when nothing of it can be.
pub(crate) fn parse(stem: &str, text: &str) -> (Option<DrumMap>, Vec<String>) {
    let mut problems = Vec::new();
    // Parsed keeping spans, so that a problem can say its line.
    let doc = match Document::parse(text) {
        Ok(doc) => doc,
        Err(e) => {
            let line = e.span().map_or(1, |span| text[..span.start.min(text.len())].lines().count().max(1));
            return (None, vec![format!("line {line}: {}", e.message())]);
        }
    };
    let mut name = stem.to_string();
    let mut notes: Vec<(u8, String)> = Vec::new();
    let mut pads = MapPads::default();
    let place = |item: &Item| item.span().map(|s| format!("line {}", line_of(text, s.start)));
    for (key, item) in doc.iter() {
        match key {
            "name" => match item.as_str().map(str::trim) {
                Some(n) if !n.is_empty() => name = n.to_string(),
                _ => problems.push("\"name\" is the map's name, as text".to_string()),
            },
            "note" => {
                let Some(tables) = item.as_array_of_tables() else {
                    problems.push("notes are written as [[note]], with a pitch and a name".into());
                    continue;
                };
                for (n, table) in tables.iter().enumerate() {
                    let at =
                        table.span().map(|s| format!("line {}", line_of(text, s.start))).unwrap_or(format!("note {}", n + 1));
                    if let Some((unknown, _)) = table.iter().find(|(k, _)| !["pitch", "name"].contains(k)) {
                        problems.push(format!("{at}: \"{unknown}\" is not part of a note (pitch, name)"));
                    }
                    let pitch = table.get("pitch").and_then(Item::as_integer);
                    let label = table.get("name").and_then(Item::as_str).map(str::trim).filter(|n| !n.is_empty());
                    match (pitch, label) {
                        (Some(p), Some(label)) if (0..=127).contains(&p) => {
                            if let Some((_, first)) = notes.iter().find(|(q, _)| *q == p as u8) {
                                problems.push(format!("{at}: pitch {p} is named twice; it stays \"{first}\""));
                            } else {
                                notes.push((p as u8, label.to_string()));
                            }
                        }
                        (Some(p), Some(_)) => problems.push(format!("{at}: a pitch is 0 to 127, not {p}")),
                        (None, _) => problems.push(format!("{at}: a note needs a pitch, a whole number 0 to 127")),
                        (_, None) => problems.push(format!("{at}: a note needs a name")),
                    }
                }
            }
            "pads" => {
                let at = place(item).map(|p| format!("{p}: ")).unwrap_or_default();
                let Some(table) = item.as_table() else {
                    problems.push(format!("{at}the pads are a table, [pads]"));
                    continue;
                };
                for (key, value) in table.iter() {
                    if key == "layout" {
                        match value.as_str().and_then(Layout::from_key) {
                            Some(l) => pads.layout = Some(l),
                            None => problems.push(format!("{at}the pads' layout is one of 3c, 2x3, 2x4, 3x4")),
                        }
                        continue;
                    }
                    let Some(layout) = Layout::from_key(key) else {
                        problems.push(format!("{at}\"{key}\" is not a layout of the pads (3c, 2x3, 2x4, 3x4)"));
                        continue;
                    };
                    let names: Option<Vec<String>> =
                        value.as_array().map(|a| a.iter().map(|v| v.as_str().unwrap_or("").trim().to_string()).collect());
                    match names {
                        Some(names) => pads.set.push((layout, names)),
                        None => problems.push(format!("{at}the pads of {key} are a list of rows' names")),
                    }
                }
            }
            other => {
                let at = place(item).map(|p| format!("{p}: ")).unwrap_or_default();
                problems.push(format!("{at}\"{other}\" is not understood (name, [[note]], [pads])"));
            }
        }
    }
    if notes.is_empty() {
        problems.push("it names no notes, so it is left out".into());
        return (None, problems);
    }
    (Some(DrumMap { name, notes, file: None, pads }), problems)
}

/// The text of `map`'s file, written over `old` (the file as it was) so that its comments
/// stay: those at the top, and a row's own where its pitch is still in the map.
pub(crate) fn write(map: &DrumMap, old: Option<&str>) -> String {
    let mut doc: DocumentMut = old.and_then(|t| t.parse().ok()).unwrap_or_default();
    if doc.get("name").and_then(Item::as_str) != Some(map.name.as_str()) {
        doc["name"] = value(map.name.clone());
    }
    let was: Vec<Table> =
        doc.get("note").and_then(Item::as_array_of_tables).map(|a| a.iter().cloned().collect()).unwrap_or_default();
    let mut notes = ArrayOfTables::new();
    for (pitch, name) in &map.notes {
        let kept = was.iter().find(|t| t.get("pitch").and_then(Item::as_integer) == Some(*pitch as i64)).cloned();
        let mut table = kept.unwrap_or_else(|| {
            let mut t = Table::new();
            t["pitch"] = value(*pitch as i64);
            t
        });
        if table.get("name").and_then(Item::as_str) != Some(name.as_str()) {
            table["name"] = value(name.clone());
        }
        notes.push(table);
    }
    doc["note"] = Item::ArrayOfTables(notes);
    if map.pads == MapPads::default() {
        doc.remove("pads");
    } else {
        let mut table = doc.get("pads").and_then(Item::as_table).cloned().unwrap_or_default();
        match map.pads.layout {
            Some(l) if table.get("layout").and_then(Item::as_str) != Some(l.key()) => table["layout"] = value(l.key()),
            Some(_) => {}
            None => {
                table.remove("layout");
            }
        }
        for layout in Layout::ALL {
            match map.pads.set.iter().find(|(l, _)| *l == layout) {
                Some((_, names)) => {
                    let list: Array = names.iter().map(String::as_str).collect();
                    let same = table.get(layout.key()).and_then(Item::as_array).is_some_and(|a| {
                        a.len() == names.len() && a.iter().zip(names).all(|(v, n)| v.as_str() == Some(n.as_str()))
                    });
                    if !same {
                        table[layout.key()] = value(list);
                    }
                }
                None => {
                    table.remove(layout.key());
                }
            }
        }
        doc["pads"] = Item::Table(table);
    }
    doc.to_string()
}

/// The file a new map called `name` goes in, in `dir`: its name in small letters and
/// dashes, numbered when that is taken.
pub(crate) fn new_file(dir: &Path, name: &str) -> PathBuf {
    let slug: String = name.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    let slug = slug.split('-').filter(|s| !s.is_empty()).collect::<Vec<_>>().join("-");
    let slug = if slug.is_empty() { "kit".to_string() } else { slug };
    let mut n = 1;
    loop {
        let file = dir.join(if n == 1 { format!("{slug}.toml") } else { format!("{slug}-{n}.toml") });
        if !file.exists() {
            return file;
        }
        n += 1;
    }
}

/// The maps there are: the files', then General MIDI unless a file takes its name; what
/// could not be used of them; and the files as they were when read, to read them again
/// once one changes.
pub(crate) struct DrumMaps {
    pub list: Vec<DrumMap>,
    /// The maps of the tracks that play a Drum machine: its pads, the last first, as the
    /// grid lists rows top to bottom. Made again each frame from the project (`sync_kits`).
    pub kits: Vec<(moody_model::TrackId, DrumMap)>,
    pub problems: Vec<String>,
    seen: Option<Vec<(PathBuf, Option<SystemTime>)>>,
    checked: f64,
}

impl Default for DrumMaps {
    /// General MIDI's alone, until the folder is read.
    fn default() -> Self {
        DrumMaps { list: vec![general_midi()], kits: Vec::new(), problems: Vec::new(), seen: None, checked: 0.0 }
    }
}

/// The map files in `dir`, in order of name, with when each was last changed.
fn files(dir: &Path) -> Vec<(PathBuf, Option<SystemTime>)> {
    let mut out: Vec<(PathBuf, Option<SystemTime>)> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "toml"))
                .map(|p| {
                    let modified = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
                    (p, modified)
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

impl DrumMaps {
    /// Reads every map in `dir`.
    pub fn load(dir: &Path) -> Self {
        let seen = files(dir);
        let (mut list, mut problems) = (Vec::new(), Vec::new());
        for (path, _) in &seen {
            let file = path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
            let stem = path.file_stem().map_or(String::new(), |n| n.to_string_lossy().into_owned());
            let text = match std::fs::read_to_string(path) {
                Ok(text) => text,
                Err(e) => {
                    problems.push(format!("drum-maps/{file}: {e}"));
                    continue;
                }
            };
            let (map, found) = parse(&stem, &text);
            problems.extend(found.into_iter().map(|p| format!("drum-maps/{file}: {p}")));
            if let Some(mut map) = map {
                map.file = Some(path.clone());
                if list.iter().any(|m: &DrumMap| m.name == map.name) {
                    problems.push(format!("drum-maps/{file}: another map is called \"{}\"; it is left out", map.name));
                } else {
                    list.push(map);
                }
            }
        }
        if !list.iter().any(|m| m.name == GENERAL_MIDI) {
            list.insert(0, general_midi());
        }
        DrumMaps { list, kits: Vec::new(), problems, seen: Some(seen), checked: 0.0 }
    }

    /// Reads the maps again when a file in `dir` was added, changed or taken away; looked at
    /// twice a second at most. Whether they were read.
    pub fn watch(&mut self, dir: &Path, now: f64) -> bool {
        if self.seen.is_some() && (now - self.checked).abs() < 0.5 {
            return false;
        }
        self.checked = now;
        if self.seen.as_ref() == Some(&files(dir)) {
            return false;
        }
        let kits = std::mem::take(&mut self.kits);
        *self = DrumMaps { checked: now, kits, ..DrumMaps::load(dir) };
        true
    }

    /// Makes the maps of the tracks that play a Drum machine and name its map, from their
    /// pads: an empty pad has no row.
    pub fn sync_kits(&mut self, project: &moody_model::Project) {
        self.kits.clear();
        for track in project.all_tracks() {
            if track.props.drum_map.as_deref() != Some(moody_core::drums::KIT_MAP) {
                continue;
            }
            let Some(slot) = track.props.fx.iter().find(|s| moody_core::drums::is_drums(s)) else { continue };
            let pads = moody_core::drums::pads_of(slot);
            let notes = pads.iter().rev().filter(|p| p.sound.is_some()).map(|p| (p.key, p.name.clone())).collect();
            self.kits.push((track.id, DrumMap::new(moody_core::drums::KIT_MAP, notes, None)));
        }
    }

    /// The map `track` is edited with: its Drum machine's pads, or the map it names.
    pub fn of_track(&self, track: &moody_model::Track) -> Option<&DrumMap> {
        let name = track.props.drum_map.as_deref()?;
        if name == moody_core::drums::KIT_MAP
            && let Some((_, map)) = self.kits.iter().find(|(id, _)| *id == track.id)
        {
            return Some(map);
        }
        Some(self.named(name))
    }

    /// The map called `name`, or General MIDI's when there is none of that name.
    pub fn named(&self, name: &str) -> &DrumMap {
        let gm = || self.list.iter().find(|m| m.name == GENERAL_MIDI);
        self.list.iter().find(|m| m.name == name).or_else(gm).or(self.list.first()).expect("General MIDI is always there")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_map_names_its_rows_in_the_order_of_the_file() {
        let (map, problems) = parse(
            "kit",
            "name = \"Studio kit\"\n[[note]]\npitch = 38\nname = \"Snare\"\n[[note]]\npitch = 36\nname = \"Kick\"\n",
        );
        let map = map.unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(map.name, "Studio kit");
        assert_eq!(map.notes, [(38, "Snare".to_string()), (36, "Kick".to_string())]);
        assert_eq!(map.name_of(36), Some("Kick"));
        let (map, _) = parse("my-kit", "[[note]]\npitch = 36\nname = \"Kick\"\n");
        assert_eq!(map.unwrap().name, "my-kit", "named after its file without a name");
    }

    #[test]
    fn a_map_with_mistakes_is_used_as_far_as_it_goes_and_says_where() {
        let text = "colour = 3\n[[note]]\npitch = 36\nname = \"Kick\"\n[[note]]\npitch = 300\nname = \"Big\"\n[[note]]\nname = \"No pitch\"\n[[note]]\npitch = 36\nname = \"Again\"\nvelocity = 3\n";
        let (map, problems) = parse("kit", text);
        assert_eq!(map.unwrap().notes, [(36, "Kick".to_string())]);
        assert_eq!(problems.len(), 5, "{problems:#?}");
        assert!(problems[0].contains("line 1") && problems[0].contains("\"colour\""), "{problems:?}");
        assert!(problems.iter().any(|p| p.contains("line 5") && p.contains("not 300")), "{problems:?}");
        assert!(problems.iter().any(|p| p.contains("needs a pitch")), "{problems:?}");
        assert!(problems.iter().any(|p| p.contains("named twice") && p.contains("Kick")), "{problems:?}");
        assert!(problems.iter().any(|p| p.contains("\"velocity\" is not part")), "{problems:?}");
    }

    #[test]
    fn a_file_that_cannot_be_read_is_left_out_with_its_line() {
        let (map, problems) = parse("kit", "[[note]]\npitch = = 3\n");
        assert!(map.is_none());
        assert!(problems[0].starts_with("line 2"), "{problems:?}");
        let (map, problems) = parse("kit", "name = \"Empty\"\n");
        assert!(map.is_none() && problems[0].contains("no notes"), "{problems:?}");
    }

    #[test]
    fn general_midi_is_always_there_and_a_file_of_its_name_takes_its_place() {
        let dir = std::env::temp_dir().join(format!("moody-drum-maps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let maps = DrumMaps::load(&dir);
        assert_eq!(maps.list.len(), 1);
        assert_eq!(maps.named("anything").name, GENERAL_MIDI);
        assert_eq!(maps.named(GENERAL_MIDI).name_of(42), Some("Closed HH"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("gm.toml"), "name = \"General MIDI\"\n[[note]]\npitch = 36\nname = \"Bass drum\"\n").unwrap();
        std::fs::write(dir.join("broken.toml"), "[[note]\n").unwrap();
        let mut maps = maps;
        assert!(maps.watch(&dir, 1.0), "read again once the folder has files");
        assert_eq!(maps.list.len(), 1);
        assert_eq!(maps.named(GENERAL_MIDI).notes, [(36, "Bass drum".to_string())]);
        assert!(maps.problems.iter().any(|p| p.starts_with("drum-maps/broken.toml: line 1")), "{:?}", maps.problems);
        assert!(!maps.watch(&dir, 2.0), "nothing changed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_pads_are_found_by_name_until_chosen_and_kept_in_the_file_by_name() {
        let gm = general_midi();
        assert_eq!(gm.pad_layout(), Layout::TwoByFour);
        assert_eq!(gm.pad_pitches(Layout::Three), [Some(36), Some(38), Some(42)]);
        let text = "name = \"Kit\"\n# my kit\n[[note]]\npitch = 24\nname = \"Kick\"\n[[note]]\npitch = 26\nname = \"Snare\"\n";
        let (map, problems) = parse("kit", text);
        let mut map = map.unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(
            map.pad_pitches(Layout::TwoByThree),
            [Some(24), Some(26), None, None, None, None],
            "what the map lacks is empty"
        );
        map.set_pad(Layout::Three, 2, Some(24));
        map.pads.layout = Some(Layout::Three);
        let written = write(&map, Some(text));
        assert!(written.contains("# my kit"), "{written}");
        assert!(written.contains("[pads]\nlayout = \"3c\"\n3c = [\"Kick\", \"Snare\", \"Kick\"]"), "{written}");
        let (again, problems) = parse("kit", &written);
        assert!(problems.is_empty(), "{problems:?}");
        let again = again.unwrap();
        assert_eq!(again, DrumMap { file: None, ..map.clone() });
        assert_eq!(again.pad_layout(), Layout::Three);
        assert_eq!(again.pad_pitches(Layout::Three), [Some(24), Some(26), Some(24)]);
        // Taking the choice away takes the table away.
        map.pads = MapPads::default();
        assert!(!write(&map, Some(&written)).contains("pads"));
        let (_, problems) = parse("kit", "[[note]]\npitch = 36\nname = \"Kick\"\n[pads]\nlayout = \"9x9\"\n5x5 = []\n");
        assert_eq!(problems.len(), 2, "{problems:?}");
    }
}
