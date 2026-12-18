//! Layouts (the design page, section `model`): a name for what is open and where. A layout
//! holds what the left zone shows, what the lower zone shows and how
//! high, the Mixer and the Editor in windows of their own, and what the mixer shows; not
//! the task windows, the zoom or anything of the project. Layouts are the user's, kept in
//! `layouts.toml` in the config folder so that each member of a band keeps their own
//! window; a project's view keeps only the name of the one chosen last. A layout is applied
//! when it is chosen, never when a project opens. Changing the window does not change it:
//! the status line's chip then says "changed", and `view.update_layout` keeps what is open.

use crate::app::App;
use crate::inspector::Left;
use crate::mixer::Shows;
use crate::palette::Choice;
use crate::panel::Lower;
use eframe::egui::{Pos2, Vec2, pos2, vec2};
use serde_json::{Value, json};
use std::path::PathBuf;

/// Chooses a layout by its name: its menu, the palette, a key.
pub(crate) const CHOOSE: &str = "view.layout";
pub(crate) const SAVE: &str = "view.save_layout";
pub(crate) const UPDATE: &str = "view.update_layout";
pub(crate) const DELETE: &str = "view.delete_layout";
/// Puts Record, Edit and Mix back as they came, beside the layouts of one's own.
pub(crate) const RESTORE: &str = "view.restore_layouts";

/// What a new layouts file starts with, before the layouts.
const HEADER: &str = "\
# Moody layouts: what is open in the window, and where. Choose one with the status line's
# chip or the palette (cmd+K, \"Layout\"); \"Update\" keeps what is open now under its name.
# The file is written by Moody and read when it starts.
#
# [[layout]]
# name = \"Edit\"
# left = \"inspector\"      # \"\", inspector or tracks
# below = \"editor\"        # \"\", mixer or editor
# height = 360            # the lower zone's height in points
# mixer = \"shown\"         # what the mixer shows: shown or path
# windows = [{ panel = \"mixer\", x = 176, y = 128, width = 790, height = 352 }]
";

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Layout {
    pub name: String,
    pub left: Option<Left>,
    pub below: Option<Lower>,
    pub below_h: f32,
    /// The Mixer and the Editor in windows of their own: where, if it was known, and how big.
    pub windows: Vec<(Lower, Option<Pos2>, Vec2)>,
    pub shows: Shows,
}

impl Layout {
    /// Whether the window as `now` has it is what this layout opens. Where a window is and
    /// how big do not count, nor the lower zone's height while nothing is in it.
    fn holds(&self, now: &Layout) -> bool {
        let panels = |l: &Layout| l.windows.iter().map(|w| w.0).collect::<Vec<_>>();
        let height = self.below.is_none() || (self.below_h - now.below_h).abs() < 0.5;
        self.left == now.left && self.below == now.below && panels(self) == panels(now) && self.shows == now.shows && height
    }
}

/// The three Moody comes with, as the design page's table has them.
pub(crate) fn built_in() -> Vec<Layout> {
    let layout = |name: &str, left, below, below_h| Layout {
        name: name.into(),
        left,
        below: Some(below),
        below_h,
        windows: Vec::new(),
        shows: Shows::Shown,
    };
    vec![
        layout("Record", None, Lower::Mixer, 360.0),
        layout("Edit", Some(Left::Inspector), Lower::Editor, 360.0),
        layout("Mix", None, Lower::Mixer, 470.0),
    ]
}

/// The layouts, what in their file could not be used, and the one chosen last.
#[derive(Default)]
pub(crate) struct Layouts {
    pub list: Vec<Layout>,
    pub problems: Vec<String>,
    pub in_use: Option<String>,
}

fn text(value: &toml_edit::Value) -> Option<&str> {
    value.as_str()
}

fn number(value: &toml_edit::Value) -> Option<f32> {
    value.as_float().map(|f| f as f32).or_else(|| value.as_integer().map(|i| i as f32))
}

/// A panel in a window, from `{ panel = "mixer", x = …, y = …, width = …, height = … }`.
fn read_window(value: &toml_edit::Value) -> Result<(Lower, Option<Pos2>, Vec2), String> {
    let table = value.as_inline_table().ok_or("a window is written { panel = \"mixer\", width = …, height = … }")?;
    let name = table.get("panel").and_then(text).unwrap_or_default();
    let panel = Lower::named(name)
        .filter(|lower| matches!(lower, Lower::Mixer | Lower::Editor))
        .ok_or(format!("the panels in windows are \"mixer\" and \"editor\", not \"{name}\""))?;
    let pos = table.get("x").and_then(number).zip(table.get("y").and_then(number)).map(|(x, y)| pos2(x, y));
    let w = table.get("width").and_then(number).ok_or("a window needs its width")?;
    let h = table.get("height").and_then(number).ok_or("a window needs its height")?;
    Ok((panel, pos, vec2(w, h)))
}

fn read_layout(table: &toml_edit::Table) -> Result<Layout, String> {
    let value = |key: &str| table.get(key).and_then(toml_edit::Item::as_value);
    let name = value("name").and_then(text).map(str::trim).filter(|n| !n.is_empty()).ok_or("a layout needs a name")?;
    let known = ["name", "left", "below", "height", "mixer", "windows"];
    // A file written before 2026-12-15 names a set of headers: there are none any more.
    if let Some((key, _)) = table.iter().find(|(key, _)| !known.contains(key) && *key != "headers") {
        return Err(format!("{name}: \"{key}\" is not part of a layout ({})", known.join(", ")));
    }
    let word = |key: &str| value(key).and_then(text).unwrap_or_default();
    let left = match word("left") {
        "" => None,
        left => Some(Left::from_name(left).ok_or(format!("{name}: left is \"\", inspector or tracks, not \"{left}\""))?),
    };
    let below = match word("below") {
        "" => None,
        below => Some(
            Lower::named(below)
                .filter(|lower| matches!(lower, Lower::Mixer | Lower::Editor))
                .ok_or(format!("{name}: below is \"\", mixer or editor, not \"{below}\""))?,
        ),
    };
    let shows = match word("mixer") {
        "" => Shows::Shown,
        shows => Shows::named(shows).ok_or(format!("{name}: mixer is shown or path, not \"{shows}\""))?,
    };
    let windows = match value("windows") {
        None => Vec::new(),
        Some(list) => {
            let list = list.as_array().ok_or(format!("{name}: windows is a list, [{{ panel = … }}, …]"))?;
            list.iter().map(read_window).collect::<Result<_, _>>().map_err(|why| format!("{name}: {why}"))?
        }
    };
    let below_h = value("height").and_then(number).unwrap_or(crate::panel::LOWER_H);
    Ok(Layout { name: name.to_string(), left, below, below_h, windows, shows })
}

/// The layouts of the file's text, and what in it could not be used. A file with none
/// is as good as no file: the three built in.
fn read(text: &str) -> (Vec<Layout>, Vec<String>) {
    let document = match text.parse::<toml_edit::DocumentMut>() {
        Ok(document) => document,
        Err(e) => return (built_in(), vec![e.message().to_string()]),
    };
    let Some(tables) = document.get("layout").and_then(toml_edit::Item::as_array_of_tables) else {
        return (built_in(), Vec::new());
    };
    let (mut list, mut problems) = (Vec::new(), Vec::new());
    for table in tables {
        match read_layout(table) {
            Ok(layout) if list.iter().any(|l: &Layout| l.name == layout.name) => {
                problems.push(format!("{}: there are two layouts of that name; the first is used", layout.name))
            }
            Ok(layout) => list.push(layout),
            Err(why) => problems.push(why),
        }
    }
    (list, problems)
}

/// The file's text for `list`.
fn write(list: &[Layout]) -> String {
    let quoted = |s: &str| toml_edit::Value::from(s).to_string();
    let mut out = String::from(HEADER);
    for layout in list {
        out.push_str("\n[[layout]]\n");
        out.push_str(&format!("name = {}\n", quoted(&layout.name)));
        out.push_str(&format!("left = \"{}\"\n", layout.left.map_or("", Left::name)));
        out.push_str(&format!("below = \"{}\"\n", layout.below.map_or("", Lower::name)));
        out.push_str(&format!("height = {}\n", layout.below_h.round()));
        out.push_str(&format!("mixer = \"{}\"\n", layout.shows.name()));
        let windows: Vec<String> = layout
            .windows
            .iter()
            .map(|(panel, pos, size)| {
                let at = pos.map_or(String::new(), |p| format!(", x = {}, y = {}", p.x.round(), p.y.round()));
                format!("{{ panel = \"{}\"{at}, width = {}, height = {} }}", panel.name(), size.x.round(), size.y.round())
            })
            .collect();
        out.push_str(&format!("windows = [{}]\n", windows.join(", ")));
    }
    out
}

impl App {
    pub fn layouts_path(&self) -> PathBuf {
        self.config_dir().join("layouts.toml")
    }

    /// Reads the layouts file; with none, the three built in.
    pub(crate) fn load_layouts(&mut self) {
        (self.layouts.list, self.layouts.problems) = match std::fs::read_to_string(self.layouts_path()) {
            Ok(text) => read(&text),
            Err(_) => (built_in(), Vec::new()),
        };
    }

    fn write_layouts(&mut self) -> bool {
        let path = self.layouts_path();
        let written = std::fs::create_dir_all(self.config_dir()).and_then(|()| std::fs::write(&path, write(&self.layouts.list)));
        if let Err(e) = written {
            self.message = format!("layouts.toml: {e}");
        }
        self.layouts.problems.clear();
        self.message.is_empty() || !self.message.starts_with("layouts.toml")
    }

    /// What is open now, as a layout named `name`.
    pub(crate) fn layout_now(&self, name: &str) -> Layout {
        let windows = [Lower::Mixer, Lower::Editor].into_iter().filter_map(|panel| {
            let out = self.out.of(panel).filter(|out| out.open)?;
            Some((panel, out.pos, out.size))
        });
        Layout {
            name: name.to_string(),
            left: self.inspector.shows,
            below: self.lower.filter(|lower| self.out.of(*lower).is_none() && !lower.task()),
            below_h: self.lower_h,
            windows: windows.collect(),
            shows: self.mixer.shows,
        }
    }

    /// The layout chosen last, if there is still one of its name.
    pub(crate) fn layout_in_use(&self) -> Option<&Layout> {
        let name = self.layouts.in_use.as_deref()?;
        self.layouts.list.iter().find(|l| l.name == name)
    }

    /// The chip's words: the layout in use and whether the window has changed from it.
    pub fn layout_chip(&self) -> (String, bool) {
        match self.layout_in_use() {
            Some(layout) => (layout.name.clone(), !layout.holds(&self.layout_now(&layout.name))),
            None => ("Layout".into(), false),
        }
    }

    /// Puts everything where the layout named `name` says, at once.
    pub(crate) fn choose_layout(&mut self, name: &str) {
        let Some(layout) = self.layouts.list.iter().find(|l| l.name == name).cloned() else {
            return self.message = format!("there is no layout \"{name}\"");
        };
        if self.inspector.shows != layout.left {
            match layout.left {
                Some(left) => self.toggle_left(left),
                None => self.toggle_left(self.inspector.shows.unwrap_or(Left::Inspector)),
            }
        }
        if self.mixer.shows != layout.shows {
            self.set_mixer_shows(layout.shows);
        }
        for panel in [Lower::Mixer, Lower::Editor] {
            let place = layout.windows.iter().find(|w| w.0 == panel).map(|(_, pos, size)| (*pos, *size));
            self.put_panel(panel, place);
        }
        // A panel that could not have a window of its own is drawn below in its place.
        let below = layout.below.or_else(|| layout.windows.first().map(|w| w.0).filter(|p| self.out.of(*p).is_none()));
        let below = below.filter(|lower| self.out.of(*lower).is_none());
        if self.lower != below {
            self.lower = below;
            self.zone.grip = crate::panel::Grip::default();
            self.mixer.press = crate::mixer::MixPress::None;
            self.mixer.filtering = false;
            self.editor_fresh();
        }
        self.lower_h = layout.below_h;
        self.layouts.in_use = Some(layout.name.clone());
        self.message = format!("Layout: {}", layout.name);
    }

    /// `view.update_layout`: the layout in use keeps what is open now.
    pub(crate) fn update_layout(&mut self) {
        let Some(name) = self.layout_in_use().map(|l| l.name.clone()) else {
            return self.message = "choose a layout first: Update keeps what is open under its name".into();
        };
        let now = self.layout_now(&name);
        if let Some(layout) = self.layouts.list.iter_mut().find(|l| l.name == name) {
            *layout = now;
        }
        if self.write_layouts() {
            self.message = format!("Updated the layout “{name}”");
        }
    }

    /// `view.save_layout`: what is open now, under `name`; one of that name is replaced.
    pub(crate) fn save_layout(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return self.message = "a layout needs a name".into();
        }
        let now = self.layout_now(name);
        match self.layouts.list.iter_mut().find(|l| l.name == name) {
            Some(layout) => *layout = now,
            None => self.layouts.list.push(now),
        }
        self.layouts.in_use = Some(name.to_string());
        if self.write_layouts() {
            self.message = format!("Saved the layout “{name}”");
        }
    }

    /// `view.delete_layout`: the layout goes; the window stays as it is.
    pub(crate) fn delete_layout(&mut self, name: &str) {
        let name = if name.is_empty() { self.layouts.in_use.clone().unwrap_or_default() } else { name.to_string() };
        let before = self.layouts.list.len();
        self.layouts.list.retain(|l| l.name != name);
        if self.layouts.list.len() == before {
            return self.message = format!("there is no layout \"{name}\"");
        }
        if self.layouts.in_use.as_deref() == Some(name.as_str()) {
            self.layouts.in_use = None;
        }
        if self.write_layouts() {
            self.message = format!("Deleted the layout “{name}”");
        }
    }

    /// `view.restore_layouts`: the three built in come back as they came, missing or
    /// changed; layouts of other names are kept.
    pub(crate) fn restore_layouts(&mut self) {
        for layout in built_in() {
            match self.layouts.list.iter_mut().find(|l| l.name == layout.name) {
                Some(kept) => *kept = layout,
                None => self.layouts.list.push(layout),
            }
        }
        if self.write_layouts() {
            self.message = "Put back the layouts Record, Edit and Mix".into();
        }
    }

    pub(crate) fn layout_command(&mut self, id: &str, args: &Value) {
        let given = |key: &str| args.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        match id {
            CHOOSE => self.choose_layout(&given("layout")),
            SAVE => self.save_layout(&given("name")),
            UPDATE => self.update_layout(),
            DELETE => self.delete_layout(&given("layout")),
            RESTORE => self.restore_layouts(),
            _ => {}
        }
    }

    /// What the palette offers for a layout an action asks for.
    pub(crate) fn layout_choices(&self, id: &str, param: &str) -> Option<Vec<Choice>> {
        match (id, param) {
            (CHOOSE | DELETE, "layout") => {
                let in_use = self.layouts.in_use.as_deref();
                let line = |l: &Layout| {
                    let note = if in_use == Some(l.name.as_str()) { "in use" } else { "" };
                    Choice::new(l.name.clone(), l.name.clone()).noted(note)
                };
                Some(self.layouts.list.iter().map(line).collect())
            }
            _ => None,
        }
    }

    /// The layout chip's menu: a line per layout, ticked while it is in use, then Update,
    /// Save layout as…, Delete and the putting back of the three built in.
    pub(crate) fn layout_lines(&self) -> Vec<(crate::menu::MenuItem, Value)> {
        use crate::menu::MenuItem;
        let in_use = self.layouts.in_use.as_deref();
        let line = |l: &Layout| {
            let title = if in_use == Some(l.name.as_str()) { format!("✓ {}", l.name) } else { l.name.clone() };
            let item = MenuItem::Action { id: CHOOSE, title, shortcut: None, enabled: true };
            (item, json!({ "layout": l.name }))
        };
        let mut lines: Vec<_> = self.layouts.list.iter().map(line).collect();
        lines.push((MenuItem::Separator, Value::Null));
        let named =
            |id, title: String, enabled| (MenuItem::Action { id, title, shortcut: self.key_label(id), enabled }, Value::Null);
        let name = in_use.unwrap_or("the layout");
        lines.push(named(UPDATE, format!("Update “{name}”"), in_use.is_some()));
        lines.push(named(SAVE, "Save layout as…".into(), true));
        let delete = (
            MenuItem::Action { id: DELETE, title: format!("Delete “{name}”"), shortcut: None, enabled: in_use.is_some() },
            json!({ "layout": in_use.unwrap_or_default() }),
        );
        lines.push(delete);
        lines.push((MenuItem::Separator, Value::Null));
        lines.push(named(RESTORE, "Put back Record, Edit and Mix".into(), true));
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_written_reads_back_as_it_was() {
        let mut list = built_in();
        list.push(Layout {
            name: "Two \"screens\"".into(),
            left: Some(Left::Tracks),
            below: Some(Lower::Editor),
            below_h: 300.0,
            windows: vec![
                (Lower::Mixer, Some(pos2(176.0, 128.0)), vec2(790.0, 352.0)),
                (Lower::Editor, None, vec2(800.0, 400.0)),
            ],
            shows: Shows::Path,
        });
        let (read, problems) = read(&write(&list));
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(read, list);
    }

    #[test]
    fn a_file_that_still_names_a_set_of_headers_reads_without_a_problem_and_is_written_without_it() {
        let text = "[[layout]]\nname = \"Old\"\nheaders = \"compact\"\nleft = \"tracks\"\nbelow = \"mixer\"\n";
        let (list, problems) = read(text);
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!((list[0].name.as_str(), list[0].left, list[0].below), ("Old", Some(Left::Tracks), Some(Lower::Mixer)));
        assert!(!write(&list).contains("headers"), "{}", write(&list));
    }

    #[test]
    fn what_cannot_be_used_is_said_and_the_rest_is_kept() {
        let text = "[[layout]]\nname = \"A\"\nbelow = \"render\"\n\n[[layout]]\nname = \"B\"\nleft = \"tracks\"\n\n[[layout]]\nleft = \"tracks\"\n";
        let (list, problems) = read(text);
        assert_eq!(list.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["B"]);
        assert_eq!(problems, ["A: below is \"\", mixer or editor, not \"render\"", "a layout needs a name"]);
        assert_eq!(read("").0, built_in(), "no layouts: the three built in");
    }
}
